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
