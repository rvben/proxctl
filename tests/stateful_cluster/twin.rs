//! A Proxmox VE cluster that remembers what it was told.
//!
//! It holds guests and firewall rules: a write changes them and later reads
//! show the result, so a test can run several commands and check where the
//! cluster ended up. Routes, parameter names and the `{"data": ...}` envelope
//! follow the Proxmox VE API viewer, except that `cluster/nextid` answers
//! with a string, as Proxmox VE 9.1.5 does where the viewer declares an
//! integer. None of the following has been checked
//! against a real cluster:
//!
//! - `pve1` is listed first by `/nodes`.
//! - A guest addressed on the wrong node or as the wrong type gets a 500.
//! - A config or rule PUT merges the parameters it is given.
//! - A new firewall rule is inserted at position 0.
//! - Tasks and power changes finish before the request is answered.
//! - A parameter sent twice is refused, as the server decodes it into an array
//!   (`decode_urlencoded` in pve-http-server).

use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Map, Value, json};
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const TOKEN: &str = "root@pam!test=00000000-0000-4000-8000-000000000000";
const NODES: [&str; 2] = ["pve1", "pve2"];

#[derive(Clone, Debug, PartialEq)]
pub struct Guest {
    pub vmid: u32,
    pub node: String,
    /// `qemu` or `lxc`.
    pub kind: String,
    pub status: String,
    pub config: Map<String, Value>,
    /// Power actions received, in order.
    pub power: Vec<String>,
}

pub fn guest(vmid: u32, node: &str, kind: &str, status: &str, config: Value) -> Guest {
    Guest {
        vmid,
        node: node.into(),
        kind: kind.into(),
        status: status.into(),
        config: config.as_object().expect("config object").clone(),
        power: Vec::new(),
    }
}

#[derive(Default)]
struct State {
    guests: Vec<Guest>,
    /// Rules per list path, such as `cluster/firewall/rules`.
    rules: std::collections::BTreeMap<String, Vec<Map<String, Value>>>,
    /// Every request that was not a GET, as `METHOD path`.
    writes: Vec<String>,
    /// Requests for routes the twin does not implement.
    unhandled: Vec<String>,
    /// Answer the guest listing with this status instead.
    listing_status: Option<u16>,
}

pub struct Cluster {
    server: MockServer,
    state: Arc<Mutex<State>>,
    home: tempfile::TempDir,
}

impl Cluster {
    pub async fn start() -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let server = MockServer::start().await;
        Mock::given(any())
            .respond_with(Handler(state.clone()))
            .mount(&server)
            .await;
        Self {
            server,
            state,
            home: tempfile::tempdir().expect("temporary home"),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("twin state")
    }

    pub fn seed(&self, guest: Guest) {
        self.state().guests.push(guest);
    }

    pub fn seed_rules(&self, list: &str, rules: Value) {
        let rules = rules.as_array().expect("rule array");
        let rules = rules
            .iter()
            .map(|r| r.as_object().expect("rule object").clone())
            .collect();
        self.state().rules.insert(list.into(), rules);
    }

    pub fn guest(&self, vmid: u32) -> Guest {
        let state = self.state();
        let found = state.guests.iter().find(|g| g.vmid == vmid);
        found.unwrap_or_else(|| panic!("no guest {vmid}")).clone()
    }

    pub fn guests(&self) -> Vec<Guest> {
        self.state().guests.clone()
    }

    pub fn rules(&self, list: &str) -> Value {
        json!(self.state().rules.get(list).cloned().unwrap_or_default())
    }

    /// Change stored records behind the CLI's back.
    pub fn drift(&self, change: impl FnOnce(&mut Vec<Guest>)) {
        change(&mut self.state().guests);
    }

    pub fn fail_listing(&self, status: u16) {
        self.state().listing_status = Some(status);
    }

    pub fn writes(&self) -> Vec<String> {
        self.state().writes.clone()
    }

    /// Write a manifest into the isolated home and return its path.
    pub fn file(&self, name: &str, content: &str) -> String {
        let path = self.home.path().join(name);
        std::fs::write(&path, content).expect("write manifest");
        path.to_str().expect("utf-8 path").to_string()
    }

    /// Run the real binary against this cluster, isolated from the
    /// developer's own configuration and credentials.
    fn run(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_proxctl"));
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("PROXMOX_") {
                command.env_remove(key);
            }
        }
        let output = command
            .env("HOME", self.home.path())
            .env("XDG_CONFIG_HOME", self.home.path())
            .env("APPDATA", self.home.path())
            .args(["--host", &self.server.uri(), "--token", TOKEN])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("run the proxctl binary");
        let unhandled = self.state().unhandled.clone();
        assert!(
            unhandled.is_empty(),
            "`{}` used routes the twin does not implement: {unhandled:?}",
            args.join(" ")
        );
        output
    }

    /// Run a command that must fail and return its error output.
    pub fn fails(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(!output.status.success(), "`{}` succeeded", args.join(" "));
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    /// Run a command that must succeed and return what it printed.
    pub fn ok(&self, args: &[&str]) -> String {
        self.ok_with_stderr(args).0
    }

    /// Like `ok`, also returning what went to stderr.
    pub fn ok_with_stderr(&self, args: &[&str]) -> (String, String) {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "`{}`: {}{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        (
            String::from_utf8(output.stdout).expect("utf-8 output"),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }
}

struct Handler(Arc<Mutex<State>>);

impl Respond for Handler {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut state = self.0.lock().expect("twin state");
        let method = request.method.as_str();
        let path = request.url.path();
        if method != "GET" {
            state.writes.push(format!("{method} {path}"));
        }
        let expected = format!("PVEAPIToken={TOKEN}");
        if request.headers.get("authorization").map(|v| v.as_bytes()) != Some(expected.as_bytes()) {
            return ResponseTemplate::new(401);
        }
        // A form body is encoded like a query string.
        let mut form = request.url.clone();
        form.set_query(Some(&String::from_utf8_lossy(&request.body)));
        let mut params = Map::new();
        for (k, v) in form.query_pairs() {
            let repeated = params.insert(k.into_owned(), Value::String(v.into_owned()));
            if repeated.is_some() {
                return ResponseTemplate::new(400).set_body_string("type check ('string') failed");
            }
        }
        let route = path.strip_prefix("/api2/json/").unwrap_or_default();
        if route == "cluster/resources"
            && let Some(status) = state.listing_status
        {
            return ResponseTemplate::new(status);
        }
        match state.route(method, route, params) {
            Some(Ok(data)) => ResponseTemplate::new(200).set_body_json(json!({"data": data})),
            Some(Err(message)) => ResponseTemplate::new(500).set_body_string(message),
            None => {
                state.unhandled.push(format!("{method} {path}"));
                ResponseTemplate::new(501)
            }
        }
    }
}

type Answer = Option<Result<Value, String>>;

impl State {
    fn route(&mut self, method: &str, route: &str, params: Map<String, Value>) -> Answer {
        let parts: Vec<&str> = route.split('/').collect();
        match (method, parts.as_slice()) {
            ("GET", ["cluster", "resources"]) => Some(Ok(self.resources())),
            ("GET", ["cluster", "nextid"]) => {
                let free = (100..).find(|id| self.guests.iter().all(|g| g.vmid != *id));
                Some(Ok(json!(free.expect("free vmid").to_string())))
            }
            ("POST", ["nodes", node, "vzdump"]) => {
                let vmid = params.get("vmid").and_then(Value::as_str);
                let vmid: u32 = vmid.and_then(|v| v.parse().ok()).unwrap_or_default();
                if !self
                    .guests
                    .iter()
                    .any(|g| g.vmid == vmid && g.node == *node)
                {
                    return Some(Err(format!("unable to find VM '{vmid}'")));
                }
                Some(Ok(upid(node, "vzdump", vmid)))
            }
            ("GET", ["nodes"]) => Some(Ok(json!(
                NODES.map(|n| json!({"node": n, "status": "online"}))
            ))),
            ("GET", ["nodes", _, "tasks", _, "status"]) => {
                Some(Ok(json!({"status": "stopped", "exitstatus": "OK"})))
            }
            (_, ["cluster", "firewall", "rules", pos @ ..]) => {
                self.rule(method, "cluster/firewall/rules".into(), pos, params)
            }
            (_, ["nodes", node, "firewall", "rules", pos @ ..]) => {
                let list = format!("nodes/{node}/firewall/rules");
                self.rule(method, list, pos, params)
            }
            (_, ["nodes", node, kind @ ("qemu" | "lxc")]) if method == "POST" => {
                Some(self.create(node, kind, params))
            }
            ("POST", ["nodes", node, kind @ ("qemu" | "lxc"), vmid, "clone"]) => {
                Some(self.clone_guest(node, kind, vmid.parse().ok()?, params))
            }
            (_, ["nodes", node, kind @ ("qemu" | "lxc"), vmid, rest @ ..]) => {
                let vmid: u32 = vmid.parse().ok()?;
                let index = self
                    .guests
                    .iter()
                    .position(|g| g.vmid == vmid && g.node == *node && g.kind == *kind);
                let Some(index) = index else {
                    return Some(Err(format!(
                        "Configuration file '{node}/{kind}/{vmid}' does not exist"
                    )));
                };
                if let ["firewall", "rules", pos @ ..] = rest {
                    let list = format!("nodes/{node}/{kind}/{vmid}/firewall/rules");
                    return self.rule(method, list, pos, params);
                }
                self.guest(method, index, rest, params)
            }
            _ => None,
        }
    }

    fn resources(&self) -> Value {
        self.guests
            .iter()
            .map(|g| {
                let key = if g.kind == "qemu" { "name" } else { "hostname" };
                json!({
                    "id": format!("{}/{}", g.kind, g.vmid),
                    "type": g.kind,
                    "vmid": g.vmid,
                    "node": g.node,
                    "name": g.config.get(key),
                    "status": g.status,
                })
            })
            .collect()
    }

    fn create(
        &mut self,
        node: &str,
        kind: &str,
        mut params: Map<String, Value>,
    ) -> Result<Value, String> {
        let vmid: u32 = params
            .remove("vmid")
            .and_then(|v| v.as_str().and_then(|s| s.parse().ok()))
            .ok_or("vmid: property is missing")?;
        if !NODES.contains(&node) || self.guests.iter().any(|g| g.vmid == vmid) {
            return Err(format!("unable to create VM {vmid} on {node}"));
        }
        self.guests
            .push(guest(vmid, node, kind, "stopped", Value::Object(params)));
        Ok(upid(node, "create", vmid))
    }

    fn clone_guest(
        &mut self,
        node: &str,
        kind: &str,
        source: u32,
        mut params: Map<String, Value>,
    ) -> Result<Value, String> {
        let found = self
            .guests
            .iter()
            .find(|g| g.vmid == source && g.node == node && g.kind == kind);
        let mut config = found.ok_or("source does not exist")?.config.clone();
        let newid = params.remove("newid").ok_or("newid: property is missing")?;
        let target = params.remove("target");
        let target = target.as_ref().and_then(Value::as_str).unwrap_or(node);
        params.remove("full");
        config.extend(params);
        config.insert("vmid".into(), newid);
        self.create(target, kind, config)
    }

    fn guest(
        &mut self,
        method: &str,
        index: usize,
        rest: &[&str],
        params: Map<String, Value>,
    ) -> Answer {
        let guest = &mut self.guests[index];
        let data = match (method, rest) {
            ("GET", ["config"]) => {
                let mut config = guest.config.clone();
                config.insert("digest".into(), json!("0".repeat(40)));
                Value::Object(config)
            }
            ("PUT", ["config"]) => {
                guest.config.extend(params);
                Value::Null
            }
            ("GET", ["status", "current"]) => json!({"status": guest.status, "vmid": guest.vmid}),
            ("POST", ["status", action @ ("start" | "stop" | "shutdown")]) => {
                let running = *action == "start";
                guest.status = if running { "running" } else { "stopped" }.into();
                guest.power.push(action.to_string());
                upid(&guest.node, action, guest.vmid)
            }
            ("DELETE", []) => {
                let gone = self.guests.remove(index);
                upid(&gone.node, "destroy", gone.vmid)
            }
            _ => return None,
        };
        Some(Ok(data))
    }

    fn rule(
        &mut self,
        method: &str,
        list: String,
        pos: &[&str],
        params: Map<String, Value>,
    ) -> Answer {
        if params.contains_key("ipversion") {
            return Some(Err("property is not defined in schema".into()));
        }
        let rules = self.rules.entry(list).or_default();
        let data = match (method, pos) {
            ("GET", []) => rules
                .iter()
                .enumerate()
                .map(|(i, rule)| {
                    let mut rule = rule.clone();
                    // The server derives this from the addresses and lists it,
                    // but does not accept it back.
                    if rule.contains_key("source") || rule.contains_key("dest") {
                        rule.insert("ipversion".into(), json!(4));
                    }
                    rule.insert("pos".into(), json!(i));
                    Value::Object(rule)
                })
                .collect(),
            ("POST", []) => {
                if !params.contains_key("type") || !params.contains_key("action") {
                    return Some(Err("type and action are required".into()));
                }
                let direction = params.get("type").and_then(Value::as_str);
                if !matches!(direction, Some("in" | "out" | "group")) {
                    return Some(Err("type: value is not in the enumeration".into()));
                }
                // Like the server: a new rule goes on top whatever `pos` says,
                // and is disabled unless the request enables it.
                let mut rule = params;
                rule.remove("pos");
                rule.remove("digest");
                rule.entry("enable").or_insert(json!("0"));
                rules.insert(0, rule);
                Value::Null
            }
            ("PUT", [pos]) => {
                rules.get_mut(pos.parse::<usize>().ok()?)?.extend(params);
                Value::Null
            }
            _ => return None,
        };
        Some(Ok(data))
    }
}

fn upid(node: &str, task: &str, vmid: u32) -> Value {
    json!(format!(
        "UPID:{node}:00000001:00000001:00000001:{task}:{vmid}:root@pam!test:"
    ))
}
