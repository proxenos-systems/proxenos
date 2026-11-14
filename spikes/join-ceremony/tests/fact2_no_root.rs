// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! PRD fact 2: a machine cannot state its identity before it holds a root key.
//!
//! Three real `proxd` starts on fresh state directories: no `[mesh]` table;
//! a `[mesh]` table and no root key; and (control) a `[mesh]` table with a
//! root key. What each makes, and whether it stays up. Demonstrations, run and
//! cited as run.

mod common;

use std::os::unix::fs::PermissionsExt as _;
use std::time::Duration;

use common::*;
use proxenos_mesh_cert::MeshRoot;

fn mode(path: &std::path::Path) -> Option<u32> {
    std::fs::metadata(path)
        .ok()
        .map(|m| m.permissions().mode() & 0o777)
}

fn report(label: &str, p: &Proxd, status: &str) {
    let mesh = p.state.join("mesh");
    let listing = std::fs::read_dir(&mesh)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let printed = p.printed();
    let lines: Vec<&str> = printed
        .lines()
        .filter(|l| {
            l.contains("mesh")
                || l.contains("root")
                || l.contains("capability")
                || l.contains("Error")
                || l.contains("error")
        })
        .collect();
    let lines = &lines[lines.len().saturating_sub(12)..];
    show(
        label,
        &format!(
            "status={status}\nmesh dir entries={listing:?}\ntransport.key mode={:?}\n\
             capability.key exists={}\n{}",
            mode(&mesh.join("transport.key")).map(|m| format!("{m:o}")),
            mesh.join("capability.key").exists(),
            lines.join("\n")
        ),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn no_mesh_table_makes_no_key_a_table_without_a_root_exits_after_the_transport_key() {
    // Arm A: no [mesh] table at all.
    let state = private_dir();
    std::fs::write(state.path().join("config.toml"), "").unwrap();
    let mut a = spawn_proxd(state, &[]);
    // proxd without a mesh prints no mesh line; give it time to come up,
    // then confirm it is still running.
    tokio::time::sleep(Duration::from_secs(8)).await;
    let a_running = a.child.try_wait().unwrap().is_none();
    report(
        "fact2 A: no [mesh] table",
        &a,
        &format!("running={a_running}"),
    );
    assert!(a_running, "proxd without a mesh table stays up");
    assert!(
        !a.state.join("mesh/transport.key").exists(),
        "no mesh table: no transport key"
    );
    assert!(!a.state.join("mesh/capability.key").exists());
    a.stop().await;

    // Arm B: a [mesh] table, no root key.
    let state = private_dir();
    std::fs::write(state.path().join("config.toml"), MESH_BASE).unwrap();
    let mut b = spawn_proxd(state, &[]);
    let status = b
        .wait_exit(Duration::from_secs(60))
        .await
        .expect("proxd exits");
    report("fact2 B: [mesh], no root", &b, &format!("{status:?}"));
    assert!(
        !status.success(),
        "a mesh table without a root refuses start"
    );
    assert!(
        b.state.join("mesh/transport.key").exists(),
        "the transport key is made before the root read"
    );
    assert_eq!(mode(&b.state.join("mesh/transport.key")), Some(0o600));
    assert!(
        !b.state.join("mesh/capability.key").exists(),
        "no capability key is ever made"
    );

    // Arm C (control): the same table WITH a root key comes up.
    let state = private_dir();
    std::fs::write(state.path().join("config.toml"), MESH_BASE).unwrap();
    let mesh = state.path().join("mesh");
    std::fs::create_dir(&mesh).unwrap();
    std::fs::set_permissions(&mesh, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(
        mesh.join("root-pub.sec1"),
        MeshRoot::generate().root_public_sec1(),
    )
    .unwrap();
    let mut c = spawn_proxd(state, &[]);
    let up = c
        .wait_for("mesh_started", Duration::from_secs(60))
        .await
        .expect("proxd answers");
    report(
        "fact2 C: [mesh] + root (control)",
        &c,
        &format!("mesh_started={up}"),
    );
    assert!(
        up,
        "with a root, the same table starts the mesh (deny-all, epoch 0)"
    );
    assert!(c.state.join("mesh/transport.key").exists());
    assert!(
        !c.state.join("mesh/capability.key").exists(),
        "even a running seat makes no capability key"
    );
    c.stop().await;
}
