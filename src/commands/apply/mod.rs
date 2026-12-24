pub mod container;
pub mod diff;
pub mod firewall;
pub mod manifest;
pub mod reconciler;
pub mod vm;

use clap::Args;

use crate::api::Error;
use crate::api::client::ProxmoxClient;
use crate::output::OutputConfig;

use firewall::{FirewallReconciler, listed_after, match_rules, order_warnings};
use manifest::{FirewallScope, SourcedManifest, load_manifests, validate_all};
use reconciler::{AnyReconciler, Reconciler, reconciler_for_kind};

#[derive(Args)]
pub struct ApplyCommand {
    /// Manifest file or directory (repeatable)
    #[arg(short = 'f', long = "file", required = true)]
    pub files: Vec<String>,

    /// Show what would change without applying
    #[arg(long)]
    pub dry_run: bool,

    /// Skip confirmation prompts for destructive changes
    #[arg(long, short = 'y')]
    pub yes: bool,
}

pub async fn run(
    client: &ProxmoxClient,
    output: OutputConfig,
    cmd: ApplyCommand,
    global_node: Option<&str>,
) -> Result<(), Error> {
    // Load and parse all manifests
    let manifests = load_manifests(&cmd.files)?;

    // Validate all manifests (fail fast)
    validate_all(&manifests)?;

    // Process each manifest; results are reported in manifest order.
    let mut results = vec![serde_json::Value::Null; manifests.len()];
    let mut any_failed = false;

    for (index, sm) in manifests.iter().enumerate() {
        let Some(reconciler) = reconciler_for_kind(&sm.manifest.kind) else {
            // All manifests for one rule list are matched against it together,
            // at the last of them, when everything before it exists.
            let list = rule_list(sm);
            if manifests[index + 1..].iter().any(|m| rule_list(m) == list) {
                continue;
            }
            let group: Vec<(usize, &SourcedManifest)> = manifests
                .iter()
                .enumerate()
                .filter(|(_, m)| rule_list(m) == list)
                .collect();
            for (index, result) in
                process_rule_list(client, &output, &cmd, &group, global_node).await
            {
                any_failed |= result.is_err();
                results[index] = result.unwrap_or_else(|failed| failed);
            }
            continue;
        };
        match process_manifest(client, &output, &cmd, &reconciler, sm, global_node).await {
            Ok(result) => results[index] = result,
            Err((json_result, _err)) => {
                results[index] = json_result;
                any_failed = true;
            }
        }
    }

    // Print JSON output
    if output.is_json() {
        output.print_data(&serde_json::to_string_pretty(&results).expect("serialize"));
    }

    if any_failed {
        Err(Error::Other("one or more resources failed".to_string()))
    } else {
        Ok(())
    }
}

/// Process a single manifest through the get_current -> diff -> apply pipeline.
/// Returns Ok(json_result) on success, Err((json_result, error)) on failure.
async fn process_manifest(
    client: &ProxmoxClient,
    output: &OutputConfig,
    cmd: &ApplyCommand,
    reconciler: &AnyReconciler,
    sm: &SourcedManifest,
    global_node: Option<&str>,
) -> Result<serde_json::Value, (serde_json::Value, Error)> {
    // Get current state
    let current = match get_current_state(reconciler, client, sm, global_node).await {
        Ok(c) => c,
        Err(e) => {
            let label = sm.label();
            if output.is_json() {
                let json = diff::result_json(
                    sm,
                    &reconciler::ReconcileAction::NoOp,
                    sm.manifest.vmid,
                    "error",
                    Some(&e.to_string()),
                );
                return Err((json, e));
            } else {
                eprintln!("ERR {label}: {e}");
                let json = diff::result_json(
                    sm,
                    &reconciler::ReconcileAction::NoOp,
                    sm.manifest.vmid,
                    "error",
                    Some(&e.to_string()),
                );
                return Err((json, e));
            }
        }
    };

    // Resolve vmid from current state for display and apply
    let resolved_vmid = current.as_ref().and_then(|c| c.vmid).or(sm.manifest.vmid);

    // Compute diff
    let action = compute_diff(reconciler, current.as_ref(), sm);

    // Display diff
    if !output.is_json() {
        diff::format_diff(sm, &action, resolved_vmid);
    }

    // Dry run: record and skip
    if cmd.dry_run {
        return Ok(diff::result_json(
            sm,
            &action,
            resolved_vmid,
            "planned",
            None,
        ));
    }

    // Skip noop
    if action.is_noop() {
        return Ok(diff::result_json(sm, &action, resolved_vmid, "ok", None));
    }

    // Build a manifest copy with resolved vmid for apply
    let mut apply_manifest = sm.manifest.clone();
    if apply_manifest.vmid.is_none() {
        apply_manifest.vmid = resolved_vmid;
    }

    let apply_result =
        apply_action(reconciler, client, &action, &apply_manifest, global_node).await;

    match apply_result {
        Ok(result) => {
            let final_vmid = result.vmid.or(resolved_vmid);
            Ok(diff::result_json(sm, &action, final_vmid, "ok", None))
        }
        Err(e) => {
            if !output.is_json() {
                eprintln!("ERR {}: {e}", sm.label());
            }
            let json = diff::result_json(sm, &action, resolved_vmid, "error", Some(&e.to_string()));
            Err((json, e))
        }
    }
}

/// Dispatch get_current to the appropriate reconciler variant.
async fn get_current_state(
    reconciler: &AnyReconciler,
    client: &ProxmoxClient,
    sm: &SourcedManifest,
    global_node: Option<&str>,
) -> Result<Option<reconciler::ResourceState>, Error> {
    match reconciler {
        AnyReconciler::Vm(r) => r.get_current(client, &sm.manifest, global_node).await,
        AnyReconciler::Container(r) => r.get_current(client, &sm.manifest, global_node).await,
    }
}

/// Dispatch diff to the appropriate reconciler variant.
fn compute_diff(
    reconciler: &AnyReconciler,
    current: Option<&reconciler::ResourceState>,
    sm: &SourcedManifest,
) -> reconciler::ReconcileAction {
    match reconciler {
        AnyReconciler::Vm(r) => r.diff(current, &sm.manifest),
        AnyReconciler::Container(r) => r.diff(current, &sm.manifest),
    }
}

/// Dispatch apply to the appropriate reconciler variant.
async fn apply_action(
    reconciler: &AnyReconciler,
    client: &ProxmoxClient,
    action: &reconciler::ReconcileAction,
    manifest: &manifest::Manifest,
    global_node: Option<&str>,
) -> Result<reconciler::ApplyResult, Error> {
    match reconciler {
        AnyReconciler::Vm(r) => r.apply(client, action, manifest, global_node).await,
        AnyReconciler::Container(r) => r.apply(client, action, manifest, global_node).await,
    }
}

/// The rule list a firewall manifest writes to.
fn rule_list(sm: &SourcedManifest) -> Option<(&FirewallScope, Option<&str>)> {
    let manifest = &sm.manifest;
    let scope = manifest.scope.as_ref()?;
    let target = match scope {
        FirewallScope::Cluster => None,
        _ => manifest.target.as_deref(),
    };
    Some((scope, target))
}

/// Run all manifests of one rule list through the pipeline. They are matched
/// against a single listing: rules are only told apart by their content, so two
/// manifests must not be able to claim the same one.
async fn process_rule_list(
    client: &ProxmoxClient,
    output: &OutputConfig,
    cmd: &ApplyCommand,
    group: &[(usize, &SourcedManifest)],
    global_node: Option<&str>,
) -> Vec<(usize, Result<serde_json::Value, serde_json::Value>)> {
    let failed = |sm: &SourcedManifest, action: &reconciler::ReconcileAction, e: &Error| {
        if !output.is_json() {
            eprintln!("ERR {}: {e}", sm.label());
        }
        diff::result_json(sm, action, None, "error", Some(&e.to_string()))
    };

    let listed = FirewallReconciler::list(client, &group[0].1.manifest, global_node).await;
    let (path, rules) = match listed {
        Ok(listed) => listed,
        Err(e) => {
            return group
                .iter()
                .map(|&(i, sm)| (i, Err(failed(sm, &reconciler::ReconcileAction::NoOp, &e))))
                .collect();
        }
    };

    let manifests: Vec<&manifest::Manifest> = group.iter().map(|(_, sm)| &sm.manifest).collect();
    let mut results = Vec::new();
    let mut planned = Vec::new();
    for (&(index, sm), current) in group.iter().zip(match_rules(&manifests, &rules)) {
        let current = match current {
            Ok(current) => current,
            Err(e) => {
                let noop = reconciler::ReconcileAction::NoOp;
                results.push((index, Err(failed(sm, &noop, &e))));
                continue;
            }
        };
        let action = FirewallReconciler.diff(current.as_ref(), &sm.manifest);
        if !output.is_json() {
            diff::format_diff(sm, &action, None);
        }
        let position = current.and_then(|c| c.position);
        planned.push((index, sm, action, position));
    }

    // Said before anything is written.
    let warnings = list_warnings(&group[0].1.manifest, &rules, &planned, cmd.dry_run);
    for warning in &warnings {
        eprintln!("warning: {warning}");
    }

    let mut updates = Vec::new();
    let mut creates = Vec::new();
    for (index, sm, action, position) in planned {
        let status = if cmd.dry_run { "planned" } else { "ok" };
        let done = diff::result_json(sm, &action, None, status, None);
        match &action {
            _ if cmd.dry_run => results.push((index, Ok(done))),
            reconciler::ReconcileAction::Update { .. } => {
                updates.push((index, sm, action, done, position));
            }
            reconciler::ReconcileAction::Create { .. } => {
                creates.push((index, sm, action, done));
            }
            _ => results.push((index, Ok(done))),
        }
    }

    // Updates go first: creating a rule shifts the positions below it.
    for (index, sm, action, done, position) in updates {
        let updated = match position {
            Some(pos) => FirewallReconciler::update(client, &path, pos, &sm.manifest).await,
            None => Err(Error::Other(
                "cannot update rule: position unknown".to_string(),
            )),
        };
        results.push((
            index,
            updated.map(|()| done).map_err(|e| failed(sm, &action, &e)),
        ));
    }

    // The server puts every new rule on top, so the last one is created first
    // and the new rules end up in manifest order. After a refused rule the
    // earlier ones are left out: created now, they would end up below it once
    // it is fixed.
    let mut refused: Option<String> = None;
    for (index, sm, action, done) in creates.into_iter().rev() {
        let reconciler::ReconcileAction::Create { params } = &action else {
            continue;
        };
        let created = match &refused {
            Some(label) => Err(Error::Other(format!(
                "not created: {label} comes after this rule and failed"
            ))),
            None => FirewallReconciler::create(client, &path, params).await,
        };
        if created.is_err() && refused.is_none() {
            refused = Some(sm.label());
        }
        results.push((
            index,
            created.map(|()| done).map_err(|e| failed(sm, &action, &e)),
        ));
    }

    // Warnings concern the list, so they go on its first result.
    if !warnings.is_empty() {
        for (index, result) in &mut results {
            if *index == group[0].0 {
                let (Ok(json) | Err(json)) = result;
                json["warnings"] = serde_json::json!(warnings);
            }
        }
    }

    results
}

/// The order warnings for one rule list, each naming the list.
fn list_warnings(
    manifest: &manifest::Manifest,
    rules: &[serde_json::Value],
    planned: &[(
        usize,
        &SourcedManifest,
        reconciler::ReconcileAction,
        Option<u32>,
    )],
    dry_run: bool,
) -> Vec<String> {
    let mut creates = Vec::new();
    let mut changes = Vec::new();
    for (_, _, action, position) in planned {
        match action {
            reconciler::ReconcileAction::Create { params } => creates.push(params),
            reconciler::ReconcileAction::Update { changes: changed } => {
                changes.extend(position.map(|pos| (pos, changed.as_slice())));
            }
            _ => {}
        }
    }

    let target = manifest.target.as_deref().unwrap_or_default();
    let list = match manifest.scope {
        Some(FirewallScope::Node) => format!("firewall of node {target}"),
        Some(FirewallScope::Vm) => format!("firewall of VM {target}"),
        Some(FirewallScope::Container) => format!("firewall of container {target}"),
        _ => "cluster firewall".to_string(),
    };
    order_warnings(&creates, &listed_after(rules, &changes), dry_run)
        .into_iter()
        .map(|warning| format!("{list}: {warning}"))
        .collect()
}
