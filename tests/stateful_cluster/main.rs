//! Commands run against a cluster that keeps what it is sent; see `twin`.

mod twin;

use serde_json::{Value, json};
use twin::{Cluster, guest};

/// A cluster holding one VM and one container, both on the second node.
async fn with_sources() -> Cluster {
    let cluster = Cluster::start().await;
    cluster.seed(guest(100, "pve2", "qemu", "stopped", json!({"name": "vm"})));
    cluster.seed(guest(
        101,
        "pve2",
        "lxc",
        "stopped",
        json!({"hostname": "ct"}),
    ));
    cluster
}

/// The command must add one guest, under the next free ID, and nothing else.
fn adds(cluster: &Cluster, args: &[&str], kind: &str, config: Value) {
    let before = cluster.guests();

    cluster.ok(args);

    let mut want = before;
    want.push(guest(102, "pve2", kind, "stopped", config));
    assert_eq!(cluster.guests(), want);
}

#[tokio::test(flavor = "multi_thread")]
async fn vm_create_takes_the_next_free_id() {
    let cluster = with_sources().await;
    adds(
        &cluster,
        &[
            "vm", "create", "--name", "new", "--memory", "1024", "--cores", "2", "--node", "pve2",
        ],
        "qemu",
        json!({"name": "new", "memory": "1024", "cores": "2"}),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn vm_clone_takes_the_next_free_id() {
    let cluster = with_sources().await;
    adds(
        &cluster,
        &["vm", "clone", "100", "--name", "copy"],
        "qemu",
        json!({"name": "copy"}),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn container_create_takes_the_next_free_id() {
    let cluster = with_sources().await;
    adds(
        &cluster,
        &[
            "container",
            "create",
            "--hostname",
            "new",
            "--ostemplate",
            "local:vztmpl/debian.tar.zst",
            "--storage",
            "local-lvm",
            "--memory",
            "512",
            "--cores",
            "1",
            "--node",
            "pve2",
        ],
        "lxc",
        json!({
            "hostname": "new",
            "ostemplate": "local:vztmpl/debian.tar.zst",
            "storage": "local-lvm",
            "memory": "512",
            "cores": "1",
        }),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn container_clone_takes_the_next_free_id() {
    let cluster = with_sources().await;
    adds(
        &cluster,
        &["container", "clone", "101", "--hostname", "copy"],
        "lxc",
        json!({"hostname": "copy"}),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn apply_creates_each_guest_where_and_how_the_manifest_says() {
    let cluster = Cluster::start().await;
    let manifests = cluster.file(
        "new.yaml",
        "kind: vm\nname: idle\nnode: pve2\nstate: stopped\nconfig:\n  memory: 1024\n\
         ---\nkind: vm\nname: busy\nnode: pve2\nstate: running\nconfig:\n  memory: 2048\n\
         ---\nkind: container\nname: dns\nnode: pve2\nstate: running\nconfig:\n  memory: 512\n\
         ---\nkind: vm\nname: spare\nnode: pve2\nconfig:\n  memory: 256\n\
         ---\nkind: container\nname: relay\nnode: pve2\nconfig:\n  memory: 128\n",
    );

    cluster.ok(&["apply", "-f", &manifests]);

    let stored: Vec<_> = cluster
        .guests()
        .into_iter()
        .map(|g| (g.kind, g.node, g.status, Value::Object(g.config)))
        .collect();
    let want = |kind: &str, status: &str, config: Value| {
        (
            kind.to_string(),
            "pve2".to_string(),
            status.to_string(),
            config,
        )
    };
    assert_eq!(
        stored,
        vec![
            want("qemu", "stopped", json!({"name": "idle", "memory": "1024"})),
            want("qemu", "running", json!({"name": "busy", "memory": "2048"})),
            want(
                "lxc",
                "running",
                json!({"hostname": "dns", "memory": "512"})
            ),
            want("qemu", "stopped", json!({"name": "spare", "memory": "256"})),
            want(
                "lxc",
                "stopped",
                json!({"hostname": "relay", "memory": "128"})
            ),
        ]
    );

    let writes = cluster.writes();
    cluster.ok(&["apply", "-f", &manifests]);
    assert_eq!(cluster.writes(), writes, "a second apply changes nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn apply_creates_each_guest_under_the_manifests_vmid() {
    let cluster = Cluster::start().await;
    let manifests = cluster.file(
        "pinned.yaml",
        "kind: vm\nvmid: 500\nname: a\nnode: pve2\nconfig:\n  memory: 512\n\
         ---\nkind: vm\nvmid: 501\nname: b\nnode: pve2\nstate: running\nconfig:\n  memory: 512\n\
         ---\nkind: container\nvmid: 502\nname: c\nnode: pve2\nconfig:\n  memory: 512\n\
         ---\nkind: container\nvmid: 503\nname: d\nnode: pve2\nstate: running\nconfig:\n  memory: 512\n",
    );

    cluster.ok(&["apply", "-f", &manifests]);
    let writes = cluster.writes();
    cluster.ok(&["apply", "-f", &manifests]);

    let stored: Vec<_> = cluster
        .guests()
        .into_iter()
        .map(|g| (g.vmid, g.kind, g.status))
        .collect();
    let want = |vmid, kind: &str, status: &str| (vmid, kind.to_string(), status.to_string());
    assert_eq!(
        stored,
        [
            want(500, "qemu", "stopped"),
            want(501, "qemu", "running"),
            want(502, "lxc", "stopped"),
            want(503, "lxc", "running"),
        ]
    );
    assert_eq!(cluster.writes(), writes, "a second apply changes nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn apply_creates_under_the_vmid_when_a_default_node_is_set() {
    let cluster = Cluster::start().await;
    let manifests = cluster.file(
        "pinned.yaml",
        "kind: vm\nvmid: 500\nconfig:\n  memory: 512\n\
         ---\nkind: container\nvmid: 501\nconfig:\n  memory: 512\n",
    );

    cluster.ok(&["--node", "pve2", "apply", "-f", &manifests]);
    cluster.ok(&["--node", "pve2", "apply", "-f", &manifests]);

    let stored: Vec<_> = cluster
        .guests()
        .into_iter()
        .map(|g| (g.vmid, g.node))
        .collect();
    assert_eq!(stored, [(500, "pve2".into()), (501, "pve2".into())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn apply_creates_nothing_when_the_guest_lookup_fails() {
    let cluster = Cluster::start().await;
    let manifests = cluster.file(
        "pinned.yaml",
        "kind: vm\nvmid: 500\nconfig:\n  memory: 512\n\
         ---\nkind: container\nvmid: 501\nconfig:\n  memory: 512\n",
    );

    for status in [401, 403, 500, 595] {
        cluster.fail_listing(status);
        for args in [&[][..], &["--node", "pve2"][..]] {
            let mut args = args.to_vec();
            args.extend(["apply", "-f", &manifests]);
            cluster.fails(&args);
        }
    }

    assert_eq!(cluster.writes(), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn apply_by_name_updates_only_that_vm() {
    let cluster = Cluster::start().await;
    // The container shares the VM's name, and the VM lives on the second node.
    cluster.seed(guest(
        100,
        "pve1",
        "lxc",
        "stopped",
        json!({"hostname": "web", "memory": "512"}),
    ));
    cluster.seed(guest(
        101,
        "pve2",
        "qemu",
        "stopped",
        json!({"name": "web", "memory": "2048", "cores": "2"}),
    ));
    let container = cluster.guest(100);
    let manifest = cluster.file(
        "web.yaml",
        "kind: vm\nname: web\nstate: running\nconfig:\n  memory: 4096\n",
    );

    cluster.ok(&["apply", "-f", &manifest]);

    let vm = cluster.guest(101);
    assert_eq!(vm.status, "running");
    assert_eq!(
        Value::Object(vm.config),
        json!({"name": "web", "memory": "4096", "cores": "2"})
    );
    assert_eq!(cluster.guest(100), container);

    let writes = cluster.writes();
    cluster.ok(&["apply", "-f", &manifest]);
    assert_eq!(cluster.writes(), writes, "a second apply changes nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn apply_stopped_shuts_a_container_down_cleanly() {
    let cluster = Cluster::start().await;
    cluster.seed(guest(
        105,
        "pve2",
        "lxc",
        "running",
        json!({"hostname": "db", "memory": "512"}),
    ));
    let manifest = cluster.file(
        "db.yaml",
        "kind: container\nvmid: 105\nstate: stopped\nconfig:\n  memory: 1024\n",
    );

    cluster.ok(&["apply", "-f", &manifest]);

    let container = cluster.guest(105);
    assert_eq!(container.status, "stopped");
    assert_eq!(container.power, ["shutdown"]);
    assert_eq!(container.config["memory"], "1024");
}

#[tokio::test(flavor = "multi_thread")]
async fn apply_firewall_rules_by_exact_comment_and_scope() {
    let cluster = Cluster::start().await;
    cluster.seed(guest(
        200,
        "pve2",
        "lxc",
        "running",
        json!({"hostname": "proxy"}),
    ));
    let admin = json!({"type": "in", "action": "ACCEPT", "comment": "web admin",
                       "dport": "8443", "enable": "0"});
    cluster.seed_rules("cluster/firewall/rules", json!([admin]));
    let manifests = cluster.file(
        "rules.yaml",
        "kind: firewall-rule\nscope: cluster\nconfig:\n  type: in\n  action: ACCEPT\n  comment: web\n  dport: 443\n\
         ---\nkind: firewall-rule\nscope: container\ntarget: \"200\"\nconfig:\n  type: in\n  action: DROP\n  comment: ssh\n  dport: 22\n",
    );

    cluster.ok(&["apply", "-f", &manifests]);

    let web =
        json!({"type": "in", "action": "ACCEPT", "comment": "web", "dport": "443", "enable": "0"});
    assert_eq!(cluster.rules("cluster/firewall/rules"), json!([web, admin]));
    let ssh =
        json!({"type": "in", "action": "DROP", "comment": "ssh", "dport": "22", "enable": "0"});
    assert_eq!(
        cluster.rules("nodes/pve2/lxc/200/firewall/rules"),
        json!([ssh])
    );

    // A changed manifest updates the matching rule in place.
    let narrowed = cluster.file(
        "narrowed.yaml",
        "kind: firewall-rule\nscope: cluster\nconfig:\n  type: in\n  action: DROP\n  comment: web admin\n",
    );
    cluster.ok(&["apply", "-f", &narrowed]);

    let mut dropped = admin.clone();
    dropped["action"] = "DROP".into();
    assert_eq!(
        cluster.rules("cluster/firewall/rules"),
        json!([web, dropped])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn exported_manifests_restore_what_was_changed() {
    let cluster = Cluster::start().await;
    cluster.seed(guest(
        100,
        "pve2",
        "qemu",
        "stopped",
        json!({"name": "app", "memory": "2048", "onboot": "0"}),
    ));
    cluster.seed(guest(
        101,
        "pve1",
        "lxc",
        "running",
        json!({"hostname": "cache", "memory": "256"}),
    ));
    let rule = json!({"type": "in", "action": "ACCEPT", "comment": "metrics", "enable": "0"});
    cluster.seed_rules("nodes/pve2/firewall/rules", json!([rule]));
    let original = cluster.guests();

    // Redirected stdout, as in `export ... > file.yaml`.
    let files = [
        ("vm.yaml", vec!["vm", "--all", "--include-state"]),
        ("ct.yaml", vec!["container", "cache", "--include-state"]),
        ("fw.yaml", vec!["firewall", "node", "pve2"]),
    ]
    .map(|(name, what)| {
        let mut args = vec!["export"];
        args.extend(what);
        cluster.file(name, &cluster.ok(&args))
    });

    let writes = cluster.writes();
    for file in &files {
        cluster.ok(&["apply", "-f", file]);
    }
    assert_eq!(
        cluster.writes(),
        writes,
        "an unchanged export changes nothing"
    );

    cluster.drift(|guests| {
        for g in guests {
            g.config.insert("memory".into(), "64".into());
        }
    });
    cluster.seed_rules(
        "nodes/pve2/firewall/rules",
        json!([{"type": "in", "action": "DROP", "comment": "metrics", "enable": "1"}]),
    );

    for file in &files {
        cluster.ok(&["apply", "-f", file]);
    }

    assert_eq!(cluster.guests(), original);
    assert_eq!(cluster.rules("nodes/pve2/firewall/rules"), json!([rule]));
}

#[tokio::test(flavor = "multi_thread")]
async fn direct_commands_act_on_the_guest_they_name() {
    let cluster = Cluster::start().await;
    cluster.seed(guest(
        100,
        "pve1",
        "qemu",
        "stopped",
        json!({"name": "a", "onboot": "0"}),
    ));
    cluster.seed(guest(
        101,
        "pve2",
        "qemu",
        "stopped",
        json!({"name": "b", "onboot": "0"}),
    ));
    let other = cluster.guest(100);

    cluster.ok(&["vm", "start", "101"]);
    cluster.ok(&["vm", "start", "101"]);
    cluster.ok(&["vm", "set", "101", "--memory", "4096", "--onboot", "true"]);

    let vm = cluster.guest(101);
    assert_eq!(vm.status, "running");
    assert_eq!(vm.power, ["start"], "a running VM is not started again");
    assert_eq!(
        Value::Object(vm.config),
        json!({"name": "b", "memory": "4096", "onboot": "1"})
    );
    assert_eq!(cluster.guest(100), other);

    cluster.ok(&["--yes", "vm", "destroy", "101"]);
    assert_eq!(cluster.guests(), [other]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_json_export_is_asked_for_and_applies() {
    let cluster = with_sources().await;
    let rule = json!({"type": "in", "action": "ACCEPT", "comment": "metrics"});
    cluster.seed_rules("cluster/firewall/rules", json!([rule]));

    for flags in [&["--json"][..], &["-o", "json"]] {
        for what in [&["vm", "--all"][..], &["firewall", "cluster"]] {
            let mut args = flags.to_vec();
            args.push("export");
            args.extend(what);
            let exported = cluster.ok(&args);
            let parsed: Value = serde_json::from_str(&exported).expect("JSON export");
            assert_eq!(parsed.as_array().map(Vec::len), Some(1));
            let file = cluster.file("export.json", &exported);
            cluster.ok(&["apply", "-f", &file]);
        }
    }

    let text = cluster.ok(&["-o", "text", "export", "vm", "100"]);
    assert!(text.starts_with("kind: vm\n"), "{text}");
    assert_eq!(cluster.writes(), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_json_export_is_an_empty_array() {
    let cluster = Cluster::start().await;

    let exported = cluster.ok(&["--json", "export", "vm", "--all"]);

    assert_eq!(exported.trim(), "[]");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_exported_guest_can_be_created_again() {
    let cluster = with_sources().await;
    let files = [("vm.yaml", "vm", "100"), ("ct.yaml", "container", "101")]
        .map(|(file, kind, id)| cluster.file(file, &cluster.ok(&["export", kind, id])));
    let original = cluster.guests();
    cluster.drift(Vec::clear);

    for file in &files {
        cluster.ok(&["apply", "-f", file]);
    }

    assert_eq!(cluster.guests(), original);
}

// `--node` (or PROXMOX_NODE) is a default, so it must not override where the
// cluster says an existing guest is.

#[tokio::test(flavor = "multi_thread")]
async fn apply_changes_a_guest_where_it_is_when_another_node_is_default() {
    let cluster = with_sources().await;
    let change = |kind: &str, vmid: u32, rest: &str| {
        cluster.file(
            "change.yaml",
            &format!("kind: {kind}\nvmid: {vmid}\n{rest}"),
        )
    };

    for (kind, vmid) in [("vm", 100), ("container", 101)] {
        // Config only, state only, then both at once.
        for rest in [
            "config:\n  memory: 1024\n",
            "state: running\nconfig:\n  memory: 1024\n",
            "state: stopped\nconfig:\n  memory: 2048\n",
        ] {
            let manifest = change(kind, vmid, rest);
            cluster.ok(&["--node", "pve1", "apply", "-f", &manifest]);
        }
        let changed = cluster.guest(vmid);
        assert_eq!(changed.node, "pve2");
        assert_eq!(changed.config["memory"], "2048");
        assert_eq!(changed.power, ["start", "shutdown"]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_commands_go_where_the_guest_is_when_another_node_is_default() {
    let cluster = with_sources().await;
    let rules = cluster.file(
        "rules.yaml",
        "kind: firewall-rule\nscope: vm\ntarget: \"100\"\n\
         config:\n  type: in\n  action: ACCEPT\n  comment: ssh\n",
    );

    for args in [
        &["vm", "start", "100"][..],
        &["container", "start", "101"],
        &["export", "vm", "100"],
        &["export", "container", "101"],
        &["backup", "create", "100"],
        &["apply", "-f", &rules],
        &["export", "firewall", "vm", "100"],
    ] {
        cluster.ok(&[&["--node", "pve1"], args].concat());
    }

    assert_eq!(cluster.guest(100).status, "running");
    assert_eq!(cluster.guest(101).status, "running");
    let ssh = json!({"type": "in", "action": "ACCEPT", "comment": "ssh", "enable": "0"});
    assert_eq!(
        cluster.rules("nodes/pve2/qemu/100/firewall/rules"),
        json!([ssh])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn apply_finds_a_guest_it_created_earlier_in_the_same_run() {
    let cluster = Cluster::start().await;
    let manifests = cluster.file(
        "guests.yaml",
        "kind: vm\nvmid: 500\nnode: pve2\nconfig:\n  memory: 512\n\
         ---\nkind: container\nvmid: 501\nnode: pve2\nconfig:\n  memory: 512\n\
         ---\nkind: firewall-rule\nscope: vm\ntarget: \"500\"\n\
         config:\n  type: in\n  action: ACCEPT\n  comment: ssh\n\
         ---\nkind: firewall-rule\nscope: container\ntarget: \"501\"\n\
         config:\n  type: in\n  action: DROP\n  comment: ssh\n",
    );

    cluster.ok(&["apply", "-f", &manifests]);

    for (list, action) in [("qemu/500", "ACCEPT"), ("lxc/501", "DROP")] {
        assert_eq!(
            cluster.rules(&format!("nodes/pve2/{list}/firewall/rules")),
            json!([{"type": "in", "action": action, "comment": "ssh", "enable": "0"}])
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn applying_an_exported_ruleset_changes_nothing() {
    let cluster = Cluster::start().await;
    let rules = json!([
        {"type": "in", "action": "ACCEPT", "dport": "22"},
        {"type": "in", "action": "ACCEPT", "comment": "web", "dport": "80"},
        {"type": "in", "action": "ACCEPT", "comment": "web", "dport": "443"},
        {"type": "in", "action": "DROP"},
    ]);
    cluster.seed_rules("cluster/firewall/rules", rules.clone());
    let exported = cluster.file(
        "rules.yaml",
        &cluster.ok(&["export", "firewall", "cluster"]),
    );

    cluster.ok(&["apply", "-f", &exported]);

    assert_eq!(cluster.writes(), Vec::<String>::new());
    assert_eq!(cluster.rules("cluster/firewall/rules"), rules);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_narrower_rule_does_not_stand_in_for_a_rule_without_a_comment() {
    let cluster = Cluster::start().await;
    let ssh = json!({"type": "in", "action": "ACCEPT", "dport": "22"});
    cluster.seed_rules("cluster/firewall/rules", json!([ssh]));
    let all = cluster.file(
        "all.yaml",
        "kind: firewall-rule\nscope: cluster\nconfig:\n  type: in\n  action: ACCEPT\n",
    );

    cluster.ok(&["apply", "-f", &all]);

    let every_port = json!({"type": "in", "action": "ACCEPT", "enable": "0"});
    assert_eq!(
        cluster.rules("cluster/firewall/rules"),
        json!([every_port, ssh])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_exported_address_rule_can_be_restored() {
    let cluster = Cluster::start().await;
    let rules = json!([
        {"type": "in", "action": "ACCEPT", "comment": "lan", "source": "192.0.2.0/24"},
    ]);
    cluster.seed_rules("cluster/firewall/rules", rules.clone());

    for args in [&[][..], &["--full"]] {
        let export = [&["export", "firewall", "cluster"], args].concat();
        let exported = cluster.file("rules.yaml", &cluster.ok(&export));
        cluster.seed_rules("cluster/firewall/rules", json!([]));

        cluster.ok(&["apply", "-f", &exported]);
        let writes = cluster.writes();
        cluster.ok(&["apply", "-f", &exported]);

        assert_eq!(cluster.writes(), writes, "a second apply changes nothing");
        let listed = cluster.rules("cluster/firewall/rules");
        assert_eq!(listed[0]["source"], "192.0.2.0/24");
    }
}

/// An enabled inbound rule carrying the `web` comment.
fn web_rule(port: &str) -> Value {
    json!({"type": "in", "action": "ACCEPT", "comment": "web", "proto": "tcp",
           "dport": port, "enable": "1"})
}

fn manifests(cluster: &Cluster, name: &str, rules: &[Value]) -> String {
    let docs: Vec<String> = rules
        .iter()
        .map(|rule| {
            format!(
                "{}\n",
                json!({"kind": "firewall-rule", "scope": "cluster", "config": rule})
            )
        })
        .collect();
    cluster.file(name, &docs.join("---\n"))
}

#[tokio::test(flavor = "multi_thread")]
async fn rules_sharing_a_comment_are_all_restored() {
    let cluster = Cluster::start().await;
    let rules = [web_rule("80"), web_rule("443")];
    cluster.seed_rules("cluster/firewall/rules", json!(rules));
    let exported = cluster.file(
        "rules.yaml",
        &cluster.ok(&["export", "firewall", "cluster"]),
    );
    cluster.seed_rules("cluster/firewall/rules", json!([]));

    cluster.ok(&["apply", "-f", &exported]);

    let listed = cluster.rules("cluster/firewall/rules");
    let listed = listed.as_array().expect("rule list");
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert!(rules.iter().all(|r| listed.contains(r)), "{listed:?}");
    let writes = cluster.writes();
    cluster.ok(&["apply", "-f", &exported]);
    assert_eq!(cluster.writes(), writes, "a second apply changes nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn identical_entries_are_separate_rules() {
    let cluster = Cluster::start().await;
    let file = manifests(&cluster, "twice.yaml", &[web_rule("80"), web_rule("80")]);

    cluster.ok(&["apply", "-f", &file]);

    let both = json!([web_rule("80"), web_rule("80")]);
    assert_eq!(cluster.rules("cluster/firewall/rules"), both);
    let writes = cluster.writes();
    cluster.ok(&["apply", "-f", &file]);
    assert_eq!(cluster.writes(), writes, "a second apply changes nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shared_comment_does_not_say_which_rule_to_update() {
    let cluster = Cluster::start().await;
    cluster.seed_rules("cluster/firewall/rules", json!([web_rule("22")]));
    let file = manifests(&cluster, "web.yaml", &[web_rule("80"), web_rule("443")]);

    let stderr = cluster.fails(&["-o", "text", "apply", "-f", &file]);

    assert!(stderr.contains("comment 'web'"), "{stderr}");
    assert_eq!(cluster.writes(), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restored_ruleset_keeps_its_order() {
    let cluster = Cluster::start().await;
    let drop = json!({"type": "in", "action": "DROP", "enable": "1"});
    let rules = json!([web_rule("80"), web_rule("443"), drop]);
    cluster.seed_rules("cluster/firewall/rules", rules.clone());
    let exported = cluster.file(
        "rules.yaml",
        &cluster.ok(&["export", "firewall", "cluster"]),
    );
    cluster.seed_rules("cluster/firewall/rules", json!([]));

    cluster.ok(&["apply", "-f", &exported]);

    assert_eq!(cluster.rules("cluster/firewall/rules"), rules);
    let writes = cluster.writes();
    cluster.ok(&["apply", "-f", &exported]);
    assert_eq!(cluster.writes(), writes, "a second apply changes nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn rules_that_are_not_in_the_files_keep_their_order() {
    let cluster = Cluster::start().await;
    let file = manifests(&cluster, "new.yaml", &[web_rule("80"), web_rule("443")]);
    cluster.seed_rules(
        "cluster/firewall/rules",
        json!([{"type": "in", "action": "DROP", "dport": "1", "enable": "1"},
               {"type": "in", "action": "DROP", "dport": "2", "enable": "1"}]),
    );

    cluster.ok(&["apply", "-f", &file]);

    assert_eq!(
        cluster.rules("cluster/firewall/rules"),
        json!([web_rule("80"), web_rule("443"),
               {"type": "in", "action": "DROP", "dport": "1", "enable": "1"},
               {"type": "in", "action": "DROP", "dport": "2", "enable": "1"}])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restore_that_stops_on_a_refused_rule_can_be_finished() {
    let cluster = Cluster::start().await;
    let first = json!({"type": "in", "action": "ACCEPT", "dport": "80", "enable": "1"});
    let refused = json!({"type": "inbound", "action": "ACCEPT", "dport": "443", "enable": "1"});
    let last = json!({"type": "in", "action": "DROP", "enable": "1"});
    let broken = manifests(
        &cluster,
        "broken.yaml",
        &[first.clone(), refused, last.clone()],
    );

    let stderr = cluster.fails(&["-o", "text", "apply", "-f", &broken]);

    assert_eq!(cluster.rules("cluster/firewall/rules"), json!([last]));
    assert!(stderr.contains("not created"), "{stderr}");

    let mut second = first.clone();
    second["dport"] = "443".into();
    let fixed = manifests(
        &cluster,
        "fixed.yaml",
        &[first.clone(), second.clone(), last.clone()],
    );
    cluster.ok(&["apply", "-f", &fixed]);

    assert_eq!(
        cluster.rules("cluster/firewall/rules"),
        json!([first, second, last])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_written_without_enable_is_not_added_twice() {
    let cluster = Cluster::start().await;
    let rule = json!({"type": "in", "action": "ACCEPT", "dport": "80"});
    let file = manifests(&cluster, "plain.yaml", std::slice::from_ref(&rule));
    cluster.ok(&["apply", "-f", &file]);
    let writes = cluster.writes();

    cluster.ok(&["apply", "-f", &file]);

    assert_eq!(cluster.writes(), writes, "a second apply changes nothing");

    // Enabling it elsewhere does not make it a different rule either.
    let enabled = json!([{"type": "in", "action": "ACCEPT", "dport": "80", "enable": "1"}]);
    cluster.seed_rules("cluster/firewall/rules", enabled.clone());
    cluster.ok(&["apply", "-f", &file]);

    assert_eq!(cluster.writes(), writes);
    assert_eq!(cluster.rules("cluster/firewall/rules"), enabled);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_entry_that_says_enable_takes_the_rule_in_that_state() {
    let cluster = Cluster::start().await;
    let off = json!({"type": "in", "action": "ACCEPT", "dport": "80", "enable": "0"});
    let on = json!({"type": "in", "action": "ACCEPT", "dport": "80", "enable": "1"});
    let rules = json!([on, off]);
    cluster.seed_rules("cluster/firewall/rules", rules.clone());
    let unspecified = json!({"type": "in", "action": "ACCEPT", "dport": "80"});
    let file = manifests(&cluster, "both.yaml", &[unspecified, on.clone()]);

    cluster.ok(&["apply", "-f", &file]);

    assert_eq!(cluster.writes(), Vec::<String>::new());
    assert_eq!(cluster.rules("cluster/firewall/rules"), rules);
}

/// An inbound rule without a comment, on a port of its own.
fn inbound(action: &str, port: &str, enable: Option<&str>) -> Value {
    let mut rule = json!({"type": "in", "action": action, "dport": port});
    if let Some(enable) = enable {
        rule["enable"] = enable.into();
    }
    rule
}

/// The warnings of an apply, checked to read the same on stderr and in the JSON
/// results, in text and JSON mode.
fn warnings(cluster: &Cluster, file: &str, dry_run: bool) -> Vec<String> {
    let mut args = vec!["apply", "-f", file];
    if dry_run {
        args.push("--dry-run");
    }
    let (stdout, stderr) = cluster.ok_with_stderr(&args);
    let results: Vec<Value> = serde_json::from_str(&stdout).expect("JSON results");
    let listed: Vec<String> = results
        .iter()
        .filter_map(|r| r.get("warnings"))
        .flat_map(|w| w.as_array().expect("warning list"))
        .map(|w| w.as_str().expect("warning text").to_string())
        .collect();
    let printed: Vec<String> = stderr
        .lines()
        .filter_map(|l| l.strip_prefix("warning: "))
        .map(str::to_string)
        .collect();
    assert_eq!(listed, printed, "{stderr}");
    listed
}

/// Dry-run and then apply `new` to a list holding `existing`.
async fn warnings_for(existing: &[Value], new: &[Value]) -> (Vec<String>, Vec<String>) {
    let cluster = Cluster::start().await;
    cluster.seed_rules("cluster/firewall/rules", json!(existing));
    let file = manifests(&cluster, "rules.yaml", new);
    let planned = warnings(&cluster, &file, true);
    assert_eq!(cluster.writes(), Vec::<String>::new());
    let applied = warnings(&cluster, &file, false);
    (planned, applied)
}

#[tokio::test(flavor = "multi_thread")]
async fn new_rules_that_can_override_existing_ones_are_warned_about() {
    let on = Some("1");
    let group = json!({"type": "group", "action": "web", "enable": "1"});
    let cases = [
        (vec![inbound("ACCEPT", "22", on)], inbound("DROP", "22", on)),
        (vec![inbound("DROP", "22", on)], inbound("ACCEPT", "22", on)),
        (vec![inbound("REJECT", "22", on)], inbound("DROP", "22", on)),
        (
            vec![group.clone()],
            json!({"type": "out", "action": "ACCEPT", "enable": "1"}),
        ),
        (vec![inbound("ACCEPT", "22", on)], group.clone()),
    ];
    for (existing, new) in cases {
        // Two such rules are still one warning.
        let mut second = new.clone();
        second["log"] = "info".into();

        let (planned, applied) = warnings_for(&existing, &[new.clone(), second]).await;

        assert_eq!(planned.len(), 1, "{existing:?} {new}: {planned:?}");
        assert!(planned[0].starts_with("cluster firewall: "), "{planned:?}");
        assert!(planned[0].contains("would be placed above"), "{planned:?}");
        assert_eq!(applied.len(), 1, "{existing:?} {new}: {applied:?}");
        assert!(applied[0].contains("are placed above"), "{applied:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn new_rules_that_cannot_change_an_outcome_are_not_warned_about() {
    let on = Some("1");
    let accept = inbound("ACCEPT", "22", on);
    let drop = inbound("DROP", "22", on);
    let group = json!({"type": "group", "action": "web", "enable": "1"});
    let outbound = json!({"type": "out", "action": "DROP", "enable": "1"});
    let cases = [
        // An empty list.
        (vec![], inbound("ACCEPT", "80", on)),
        // The same action as everything there.
        (
            vec![accept.clone(), inbound("ACCEPT", "23", on)],
            inbound("ACCEPT", "80", on),
        ),
        (
            vec![group.clone()],
            json!({"type": "group", "action": "web", "iface": "net0", "enable": "1"}),
        ),
        // The other direction.
        (vec![outbound], inbound("ACCEPT", "80", on)),
        // A new rule that is disabled, said or left out.
        (vec![accept.clone()], inbound("DROP", "80", Some("0"))),
        (vec![accept.clone()], inbound("DROP", "80", None)),
        // An existing rule that is disabled.
        (vec![inbound("ACCEPT", "22", Some("0"))], drop.clone()),
        // Nothing new.
        (vec![accept.clone(), drop.clone()], drop.clone()),
    ];
    for (existing, new) in cases {
        let (planned, applied) = warnings_for(&existing, std::slice::from_ref(&new)).await;

        assert_eq!((planned, applied), (vec![], vec![]), "{existing:?} {new}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_changed_in_the_same_run_counts_as_it_will_be() {
    let mut existing = web_rule("80");
    existing["action"] = "DROP".into();

    // The DROP becomes an ACCEPT before the new ACCEPT lands above it.
    let new = [web_rule("80"), inbound("ACCEPT", "22", Some("1"))];
    let (planned, applied) = warnings_for(&[existing], &new).await;

    assert_eq!((planned, applied), (vec![], vec![]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocking_rule_created_before_the_rules_above_it_is_warned_about() {
    let on = Some("1");
    let group = json!({"type": "group", "action": "web", "enable": "1"});
    for above in [inbound("ACCEPT", "22", on), group] {
        for blocker in ["DROP", "REJECT"] {
            let new = [
                above.clone(),
                inbound("ACCEPT", "80", on),
                inbound(blocker, "1:65535", on),
                inbound("DROP", "23", on),
            ];

            let (planned, applied) = warnings_for(&[], &new).await;

            assert_eq!(planned.len(), 1, "{planned:?}");
            assert!(
                planned[0].contains("would be created before"),
                "{planned:?}"
            );
            assert_eq!(applied.len(), 1, "{applied:?}");
            assert!(applied[0].contains("is created before"), "{applied:?}");
            assert!(applied[0].contains("disable the firewall"), "{applied:?}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocking_rule_that_opens_no_gap_is_not_warned_about() {
    let on = Some("1");
    let accept = inbound("ACCEPT", "22", on);
    let drop = inbound("DROP", "80", on);
    let cases = [
        // The blocking rule belongs above, so it is created last.
        [drop.clone(), accept.clone()],
        // It blocks the other direction.
        [
            accept.clone(),
            json!({"type": "out", "action": "DROP", "enable": "1"}),
        ],
        // One of the two is disabled.
        [accept.clone(), inbound("DROP", "80", None)],
        [inbound("ACCEPT", "22", None), drop.clone()],
    ];
    for new in cases {
        let (planned, applied) = warnings_for(&[], &new).await;

        assert_eq!((planned, applied), (vec![], vec![]), "{new:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn each_rule_list_is_warned_about_once_per_cause() {
    let cluster = Cluster::start().await;
    for list in ["cluster/firewall/rules", "nodes/pve1/firewall/rules"] {
        cluster.seed_rules(list, json!([inbound("ACCEPT", "443", Some("1"))]));
    }
    let docs: Vec<String> = [("cluster", None), ("node", Some("pve1"))]
        .iter()
        .flat_map(|(scope, target)| {
            [
                inbound("ACCEPT", "22", Some("1")),
                inbound("DROP", "80", Some("1")),
            ]
            .map(|config| {
                let mut doc = json!({"kind": "firewall-rule", "scope": scope, "config": config});
                if let Some(target) = target {
                    doc["target"] = (*target).into();
                }
                format!("{doc}\n")
            })
        })
        .collect();
    let file = cluster.file("two.yaml", &docs.join("---\n"));

    let warned = warnings(&cluster, &file, true);

    assert_eq!(warned.len(), 4, "{warned:?}");
    for list in ["cluster firewall: ", "firewall of node pve1: "] {
        assert_eq!(warned.iter().filter(|w| w.starts_with(list)).count(), 2);
    }

    let (_, stderr) = cluster.ok_with_stderr(&["-o", "text", "apply", "-f", &file]);
    assert_eq!(stderr.matches("warning: ").count(), 4, "{stderr}");
}
