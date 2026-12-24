use std::collections::HashMap;

use crate::api::Error;
use crate::api::client::ProxmoxClient;

use super::manifest::{FirewallScope, Manifest, yaml_value_to_string};
use super::reconciler::{ConfigChange, ReconcileAction, ResourceState};

pub struct FirewallReconciler;

impl FirewallReconciler {
    /// Build the API path for firewall rules based on scope and target.
    fn rules_path(manifest: &Manifest, node: Option<&str>) -> Result<String, Error> {
        let scope = manifest
            .scope
            .as_ref()
            .ok_or_else(|| Error::Config("firewall rule missing scope".to_string()))?;
        match scope {
            FirewallScope::Cluster => Ok("/cluster/firewall/rules".to_string()),
            FirewallScope::Node => {
                let target = manifest.target.as_ref().ok_or_else(|| {
                    Error::Config("node-scoped firewall rule missing target".to_string())
                })?;
                Ok(format!("/nodes/{target}/firewall/rules"))
            }
            FirewallScope::Vm => {
                let target = manifest.target.as_ref().ok_or_else(|| {
                    Error::Config("vm-scoped firewall rule missing target".to_string())
                })?;
                let vmid: u32 = target
                    .parse()
                    .map_err(|_| Error::Config(format!("invalid vmid target: {target}")))?;
                let node = node.ok_or_else(|| {
                    Error::Config("cannot resolve node for vm-scoped firewall rule".to_string())
                })?;
                Ok(format!("/nodes/{node}/qemu/{vmid}/firewall/rules"))
            }
            FirewallScope::Container => {
                let target = manifest.target.as_ref().ok_or_else(|| {
                    Error::Config("container-scoped firewall rule missing target".to_string())
                })?;
                let vmid: u32 = target
                    .parse()
                    .map_err(|_| Error::Config(format!("invalid vmid target: {target}")))?;
                let node = node.ok_or_else(|| {
                    Error::Config(
                        "cannot resolve node for container-scoped firewall rule".to_string(),
                    )
                })?;
                Ok(format!("/nodes/{node}/lxc/{vmid}/firewall/rules"))
            }
        }
    }

    /// Resolve the node for vm/container scoped rules.
    async fn resolve_node_for_scope(
        client: &ProxmoxClient,
        manifest: &Manifest,
        global_node: Option<&str>,
    ) -> Result<Option<String>, Error> {
        let scope = manifest.scope.as_ref();
        match scope {
            Some(FirewallScope::Vm) | Some(FirewallScope::Container) => {
                if let Some(target) = &manifest.target {
                    let vmid: u32 = target
                        .parse()
                        .map_err(|_| Error::Config(format!("invalid vmid target: {target}")))?;
                    let node = client.resolve_node_for_vmid(vmid, global_node).await?;
                    Ok(Some(node))
                } else {
                    Ok(None)
                }
            }
            _ => Ok(None),
        }
    }
}

/// The settings a manifest asks for. `ipversion` is derived by the server from
/// the addresses and refused when sent; a full export includes it.
fn desired_config(manifest: &Manifest) -> HashMap<String, String> {
    manifest
        .config
        .iter()
        .filter(|(k, _)| k.as_str() != "ipversion")
        .map(|(k, v)| (k.clone(), yaml_value_to_string(v)))
        .collect()
}

fn rule_position(rule: &serde_json::Value) -> Option<u32> {
    rule.get("pos").and_then(|v| v.as_u64()).map(|p| p as u32)
}

/// The settings of a listed rule, without where it sits in the list.
fn rule_config(rule: &serde_json::Value) -> HashMap<String, String> {
    rule.as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| !matches!(k.as_str(), "pos" | "digest" | "ipversion"))
        .map(|(k, v)| {
            let val = match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Number(n) => n.to_string(),
                serde_json::Value::Bool(b) => if *b { "1" } else { "0" }.to_string(),
                other => other.to_string(),
            };
            (k.clone(), val)
        })
        .collect()
}

impl FirewallReconciler {
    /// Fetch the rule list a manifest writes to, and its API path.
    pub async fn list(
        client: &ProxmoxClient,
        manifest: &Manifest,
        global_node: Option<&str>,
    ) -> Result<(String, Vec<serde_json::Value>), Error> {
        let node = Self::resolve_node_for_scope(client, manifest, global_node).await?;
        let path = Self::rules_path(manifest, node.as_deref())?;
        let rules = client.get(&path).await?;
        Ok((path, rules))
    }

    pub fn diff(&self, current: Option<&ResourceState>, desired: &Manifest) -> ReconcileAction {
        let Some(current) = current else {
            return ReconcileAction::Create {
                params: desired_config(desired),
            };
        };

        let mut changes = Vec::new();
        for (key, desired_str) in desired_config(desired) {
            // Where the listed rule sat when it was exported is not a setting.
            if matches!(key.as_str(), "pos" | "digest") {
                continue;
            }
            let current_val = current.config.get(&key);
            match current_val {
                Some(cv) if *cv == desired_str => {}
                Some(cv) => changes.push(ConfigChange {
                    key,
                    old: Some(cv.clone()),
                    new: desired_str,
                }),
                None => changes.push(ConfigChange {
                    key,
                    old: None,
                    new: desired_str,
                }),
            }
        }

        if changes.is_empty() {
            ReconcileAction::NoOp
        } else {
            ReconcileAction::Update { changes }
        }
    }

    /// Add a rule. The server puts it on top of the list, whatever `pos` says.
    pub async fn create(
        client: &ProxmoxClient,
        path: &str,
        params: &HashMap<String, String>,
    ) -> Result<(), Error> {
        let params: Vec<(&str, &str)> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let _: serde_json::Value = client.post(path, &params).await?;
        Ok(())
    }

    /// Change the rule at `pos` in place.
    pub async fn update(
        client: &ProxmoxClient,
        path: &str,
        pos: u32,
        manifest: &Manifest,
    ) -> Result<(), Error> {
        let params: Vec<(String, String)> = desired_config(manifest).into_iter().collect();
        let params: Vec<(&str, &str)> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let _: serde_json::Value = client.put(&format!("{path}/{pos}"), &params).await?;
        Ok(())
    }
}

/// Decide which listed rule each manifest of one list stands for. A rule stands
/// for one manifest at most, so two identical entries mean two rules. `None`
/// means the manifest's rule has to be created.
pub fn match_rules(
    manifests: &[&Manifest],
    rules: &[serde_json::Value],
) -> Vec<Result<Option<ResourceState>, Error>> {
    let desired: Vec<HashMap<String, String>> = manifests
        .iter()
        .map(|manifest| {
            let mut config = desired_config(manifest);
            config.retain(|k, _| !matches!(k.as_str(), "pos" | "digest"));
            config
        })
        .collect();

    // Rules that are already there as written need no key to match them. They
    // are taken first, so that no other entry can claim them.
    let mut claimed = vec![false; rules.len()];
    // Every listed rule says whether it is enabled, which a manifest may leave
    // open. Entries are matched exactly first, so that an open one does not take
    // the rule another entry describes in full.
    let mut identical: Vec<Option<usize>> = vec![None; desired.len()];
    for any_enable in [false, true] {
        for (desired, found) in desired.iter().zip(&mut identical) {
            if found.is_some() {
                continue;
            }
            *found = (0..rules.len()).find(|&i| {
                let mut listed = rule_config(&rules[i]);
                if any_enable && !desired.contains_key("enable") {
                    listed.remove("enable");
                }
                !claimed[i] && listed == *desired
            });
            if let Some(index) = *found {
                claimed[index] = true;
            }
        }
    }

    desired
        .iter()
        .zip(identical)
        .map(|(entry, identical)| {
            let index = match identical {
                Some(index) => Some(index),
                None => rule_with_comment(entry, &desired, rules, &claimed)?,
            };
            Ok(index.map(|index| ResourceState {
                vmid: None,
                node: None,
                power_state: None,
                config: rule_config(&rules[index]),
                position: rule_position(&rules[index]),
            }))
        })
        .collect()
}

/// The rule a changed entry replaces. Its comment is the key, which works only
/// while one entry and one rule carry it; without a comment there is nothing to
/// update.
fn rule_with_comment(
    entry: &HashMap<String, String>,
    entries: &[HashMap<String, String>],
    rules: &[serde_json::Value],
    claimed: &[bool],
) -> Result<Option<usize>, Error> {
    let Some(comment) = entry.get("comment").filter(|c| !c.is_empty()) else {
        return Ok(None);
    };
    let matches: Vec<usize> = (0..rules.len())
        .filter(|&i| rules[i].get("comment").and_then(|v| v.as_str()) == Some(comment))
        .collect();
    if matches.iter().all(|&i| claimed[i]) {
        return Ok(None);
    }

    let sharing = entries
        .iter()
        .filter(|e| e.get("comment") == Some(comment))
        .count();
    match matches[..] {
        [index] if sharing == 1 => Ok(Some(index)),
        _ => {
            let positions: Vec<String> = matches
                .iter()
                .filter_map(|&i| rule_position(&rules[i]))
                .map(|p| p.to_string())
                .collect();
            Err(Error::Config(format!(
                "cannot tell which rule with comment '{comment}' to update: {sharing} manifest entries and the rules at positions {} carry it. Give the rules distinct comments.",
                positions.join(", ")
            )))
        }
    }
}

/// Warnings about where the new rules of one list end up. `creates` are the
/// settings of the rules to create, in manifest order; `existing` the listed
/// rules as they will be once the updates are done.
pub fn order_warnings(
    creates: &[&HashMap<String, String>],
    existing: &[HashMap<String, String>],
    dry_run: bool,
) -> Vec<String> {
    let creates: Vec<_> = creates.iter().copied().filter(|r| enabled(r)).collect();
    let mut warnings = Vec::new();

    // Every new rule lands above every existing one, and the first match wins.
    let overrides = creates.iter().any(|new| {
        existing
            .iter()
            .filter(|old| enabled(old))
            .any(|old| conflict(new, old))
    });
    if overrides {
        let are = if dry_run { "would be" } else { "are" };
        warnings.push(format!(
            "new rules {are} placed above existing rules and can override them, because the first matching rule applies. Check the order of the list."
        ));
    }

    // Rules are created from the last one up.
    let gap = creates.iter().enumerate().any(|(index, above)| {
        (is_group(above) || action(above) == Some("ACCEPT"))
            && creates[index + 1..].iter().any(|below| {
                matches!(action(below), Some("DROP" | "REJECT"))
                    && !is_group(below)
                    && same_direction(above, below)
            })
    });
    if gap {
        let (is, stays) = if dry_run {
            ("would be", "would stay")
        } else {
            ("is", "stays")
        };
        warnings.push(format!(
            "a DROP or REJECT rule {is} created before the rules that belong above it, so it is briefly in force without them, and {stays} so if the run is interrupted. To avoid that, disable the firewall for this scope during the restore; after an interruption, run apply again."
        ));
    }

    warnings
}

/// A rule without `enable` is disabled.
fn enabled(rule: &HashMap<String, String>) -> bool {
    rule.get("enable")
        .is_some_and(|e| !matches!(e.as_str(), "0" | "false"))
}

fn action(rule: &HashMap<String, String>) -> Option<&str> {
    rule.get("action").map(String::as_str)
}

/// A rule that applies a security group, which `action` then names.
fn is_group(rule: &HashMap<String, String>) -> bool {
    rule.get("type").is_some_and(|t| t == "group")
}

/// A security group may hold rules for both directions.
fn same_direction(a: &HashMap<String, String>, b: &HashMap<String, String>) -> bool {
    is_group(a) || is_group(b) || a.get("type") == b.get("type")
}

/// Whether swapping two rules can change what happens to a connection.
fn conflict(a: &HashMap<String, String>, b: &HashMap<String, String>) -> bool {
    if is_group(a) || is_group(b) {
        !(is_group(a) && is_group(b) && action(a) == action(b))
    } else {
        same_direction(a, b) && action(a) != action(b)
    }
}

/// The settings of the listed rules, with those in `changes` applied by position.
pub fn listed_after(
    rules: &[serde_json::Value],
    changes: &[(u32, &[ConfigChange])],
) -> Vec<HashMap<String, String>> {
    rules
        .iter()
        .map(|rule| {
            let mut config = rule_config(rule);
            let position = rule_position(rule);
            for (_, changes) in changes.iter().filter(|(pos, _)| Some(*pos) == position) {
                config.extend(changes.iter().map(|c| (c.key.clone(), c.new.clone())));
            }
            config
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::manifest::ResourceKind;
    use super::*;

    fn make_firewall_manifest(config: Vec<(&str, &str)>) -> Manifest {
        Manifest {
            kind: ResourceKind::FirewallRule,
            name: None,
            vmid: None,
            node: None,
            state: None,
            scope: Some(FirewallScope::Cluster),
            target: None,
            config: config
                .into_iter()
                .map(|(k, v)| (k.to_string(), serde_yaml::Value::String(v.to_string())))
                .collect(),
        }
    }

    #[test]
    fn diff_create_when_no_current() {
        let manifest = make_firewall_manifest(vec![
            ("action", "ACCEPT"),
            ("type", "in"),
            ("comment", "test"),
        ]);
        let reconciler = FirewallReconciler;
        let action = reconciler.diff(None, &manifest);
        match action {
            ReconcileAction::Create { params } => {
                assert_eq!(params.get("action").unwrap(), "ACCEPT");
            }
            _ => panic!("expected Create"),
        }
    }

    #[test]
    fn diff_noop_when_matching() {
        let current = ResourceState {
            vmid: None,
            node: None,
            power_state: None,
            config: [
                ("action".to_string(), "ACCEPT".to_string()),
                ("type".to_string(), "in".to_string()),
                ("comment".to_string(), "test".to_string()),
            ]
            .into(),
            position: Some(0),
        };
        let manifest = make_firewall_manifest(vec![
            ("action", "ACCEPT"),
            ("type", "in"),
            ("comment", "test"),
        ]);
        let reconciler = FirewallReconciler;
        assert!(reconciler.diff(Some(&current), &manifest).is_noop());
    }

    #[test]
    fn diff_update_when_different() {
        let current = ResourceState {
            vmid: None,
            node: None,
            power_state: None,
            config: [
                ("action".to_string(), "DROP".to_string()),
                ("type".to_string(), "in".to_string()),
                ("comment".to_string(), "test".to_string()),
            ]
            .into(),
            position: Some(0),
        };
        let manifest = make_firewall_manifest(vec![
            ("action", "ACCEPT"),
            ("type", "in"),
            ("comment", "test"),
        ]);
        let reconciler = FirewallReconciler;
        match reconciler.diff(Some(&current), &manifest) {
            ReconcileAction::Update { changes } => {
                assert_eq!(changes.len(), 1);
                assert_eq!(changes[0].key, "action");
            }
            other => panic!("expected Update, got {:?}", other),
        }
    }

    #[test]
    fn rules_path_cluster() {
        let m = make_firewall_manifest(vec![("action", "ACCEPT"), ("type", "in")]);
        let path = FirewallReconciler::rules_path(&m, None).unwrap();
        assert_eq!(path, "/cluster/firewall/rules");
    }

    #[test]
    fn rules_path_node() {
        let mut m = make_firewall_manifest(vec![("action", "ACCEPT"), ("type", "in")]);
        m.scope = Some(FirewallScope::Node);
        m.target = Some("pve1".to_string());
        let path = FirewallReconciler::rules_path(&m, None).unwrap();
        assert_eq!(path, "/nodes/pve1/firewall/rules");
    }

    #[test]
    fn rules_path_vm() {
        let mut m = make_firewall_manifest(vec![("action", "ACCEPT"), ("type", "in")]);
        m.scope = Some(FirewallScope::Vm);
        m.target = Some("100".to_string());
        let path = FirewallReconciler::rules_path(&m, Some("pve1")).unwrap();
        assert_eq!(path, "/nodes/pve1/qemu/100/firewall/rules");
    }
}
