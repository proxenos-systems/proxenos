// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Live tests of raw sandbox creates on the Firecracker micro-VM tier, through a
//! real `proxd` subprocess. Without that tier each says so and passes, or fails
//! where it is required (`common::defer_firecracker_tier`). The recipe launches on
//! this tier are in `recipes_live_e2e.rs`.

#![cfg(target_os = "linux")]

use crate::common::*;
use anyhow::{Context, Result};
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_capabilities::{CapabilityGrant, encode_grant};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::sandbox as sbx;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// A folder shared with a micro-VM through a link of the system's, and one behind
/// a link of the user's own, on a real daemon. The create core's own tests use a
/// stand-in for the backend; here its look and the Firecracker share meet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_shares_a_folder_through_a_system_link_and_refuses_a_users_link() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_fc_shares_a_folder_through_a_system_link_and_refuses_a_users_link";

    // `/var/run` is root's link to `/run`; the user's own folder lies below it.
    let uid = rustix::process::getuid();
    let through_the_link = PathBuf::from(format!("/var/run/user/{}", uid.as_raw()));
    if uid.is_root() || std::fs::read_link("/var/run").is_err() || !through_the_link.is_dir() {
        defer_firecracker_tier(
            test_name,
            "it needs /var/run to be a link, and /var/run/user/<uid> of a user who is not root",
        );
        return Ok(());
    }
    let base = TempDir::new_in(&through_the_link)?;
    let resolved = std::fs::canonicalize(base.path())?;
    assert_ne!(base.path(), resolved, "INSTRUMENT: no link on the path");
    for name in ["shared", "real/sub"] {
        std::fs::create_dir_all(resolved.join(name))?;
    }
    std::fs::write(resolved.join("shared/from-host"), "host")?;
    std::os::unix::fs::symlink("real", resolved.join("link"))?;

    let mut d = LiveDaemon::spawn().await?;
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;
    let drive = drive_fc_share_by_links(&mut d, &lifecycle_cap, base.path(), &resolved);
    let drive = drive.await;
    // A VMM can outlive a killed daemon, so a failure ends its micro-VM first.
    if drive.is_err() {
        destroy_live_vms(&mut d).await;
    }
    let sandbox_id = match drive? {
        Ok(id) => id,
        Err(unavailable) => {
            defer_firecracker_tier(test_name, &unavailable);
            return Ok(());
        }
    };

    // The record names the folder by its path without links.
    let (store, audit) = d.shutdown_and_open_audit().await?;
    let created = audit
        .query(AuditQuery {
            event_kind: Some("sandbox.created".into()),
            ..Default::default()
        })
        .await?
        .into_iter()
        .filter_map(|e| audit_proto::SandboxCreatedPayload::decode(&e.payload[..]).ok())
        .find(|p| p.sandbox_id == sandbox_id)
        .context("a sandbox.created payload for the micro-VM")?;
    let recorded: Vec<&str> = created.mounts.iter().map(|m| &*m.host_path).collect();
    assert_eq!(recorded, [resolved.join("shared").to_string_lossy()]);
    store.close().await;
    Ok(())
}

/// The part of the test above that needs the daemon: the share `given`/shared, then
/// the refusal below `resolved`/link. The micro-VM's id, or, inside, why this host
/// has no Firecracker tier.
async fn drive_fc_share_by_links(
    d: &mut LiveDaemon,
    lifecycle_cap: &str,
    given: &Path,
    resolved: &Path,
) -> Result<std::result::Result<String, String>> {
    let spec = |host: &Path| {
        sbx::SandboxSpecProto {
            kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
            limits: Some(minimal_limits()),
            mounts: vec![
                daemon_socket_mount(),
                bind_mount(host, "/workspace", /* readonly= */ false),
            ],
            networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
            label: "live-e2e links".into(),
            name_hint: "live-fc-links".into(),
            ..Default::default()
        }
        .encode_to_vec()
    };

    let created = match sandbox_create(d, &spec(&given.join("shared")), lifecycle_cap, "").await {
        Ok(created) => created,
        Err(e)
            if e.to_string()
                .starts_with("SandboxCreate error unavailable:") =>
        {
            return Ok(Err(e.to_string()));
        }
        Err(e) => return Err(e),
    };
    let summary = sandbox_get(d, &created.sandbox_id).await?;
    anyhow::ensure!(summary.kind == "native_linux_vm", "{summary:?}");
    let exec_grant = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![summary.name],
    };
    let exec_cap = issue_capability(d, &encode_grant(&exec_grant), "live-exec").await?;
    // Both directions. The backend's open follows no link, not even the system's, so
    // there is a share at all only because the daemon handed over the resolved path.
    let report = sandbox_exec_when_ready(
        d,
        &created.sandbox_id,
        &recipe_sh(
            "cat /workspace/from-host && printf guest > /workspace/from-guest",
            15_000,
        ),
        &exec_cap,
    )
    .await?;
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0 && report.stdout == b"host",
        "the guest reads and writes the shared folder: {report:?}"
    );
    let written = std::fs::read(resolved.join("shared/from-guest"))
        .context("the file that the guest wrote")?;
    anyhow::ensure!(written == b"guest", "{written:?}");

    // The user's link stands above the folder. The daemon's own look refuses it: the
    // backend's refusal, which would come later, begins with "invalid sandbox spec".
    let rows = sandbox_rows(d).await?;
    let link = resolved.join("link");
    let behind = link.join("sub");
    let refusal = match sandbox_create(d, &spec(&behind), lifecycle_cap, "").await {
        Ok(vm) => anyhow::bail!("a share behind the user's link made {}", vm.sandbox_id),
        Err(e) => e.to_string(),
    };
    let expected = format!(
        "SandboxCreate error bad_request: cannot share \"{}\" with the sandbox: \"{}\" in it is \
         a link to \"{}\". Proxenos does not follow this link. If you made the link, share the \
         folder or file it points to. If you did not, check what put it there.",
        behind.display(),
        link.display(),
        resolved.join("real").display()
    );
    anyhow::ensure!(refusal == expected, "{refusal}\nnot\n{expected}");
    let after = sandbox_rows(d).await?;
    anyhow::ensure!(
        after == rows,
        "the refusal left a row: {rows}, then {after}"
    );

    sandbox_destroy(d, &created.sandbox_id, lifecycle_cap).await?;
    Ok(Ok(created.sandbox_id))
}

/// How many rows the daemon's `sandboxes` table has.
async fn sandbox_rows(d: &LiveDaemon) -> Result<i64> {
    let pool = open_side_pool(d.state_dir.path()).await?;
    let (rows,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sandboxes")
        .fetch_one(&pool)
        .await?;
    pool.close().await;
    Ok(rows)
}
