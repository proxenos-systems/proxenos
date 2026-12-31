// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Live tests of raw sandbox creates on the Firecracker micro-VM tier, through a
//! real `proxd` subprocess. Without that tier each says so and passes, or fails
//! where it is required (`common::defer_firecracker_tier`). Here is what only this
//! tier has, and a credential's way into its guest; the scenarios that every system
//! has are in `sandbox_live_e2e.rs`, the recipe launches in `recipes_live_e2e.rs`.

#![cfg(target_os = "linux")]

use crate::common::*;
use anyhow::{Context, Result};
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_capabilities::{CapabilityGrant, CredentialOperation, encode_grant};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::capabilities as cap_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::sandbox as sbx;
use proxenos_types::CredentialId;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use uuid::Uuid;

/// create -> exec -> destroy through the daemon, with a shared folder and a brokered
/// credential: a program in the guest finds the credential's exact value in its
/// environment, though the value is on no command line (the daemon sends it after the
/// handshake), and the use is audited as this sandbox's.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_happy_path_create_exec_destroy() -> Result<()> {
    let _serial = serial_guard().await;

    // Host workspace with a known file.
    let workspace = TempDir::new()?;
    let file_bytes = b"proxenos-live-e2e-workspace-payload\n";
    std::fs::write(workspace.path().join("data.txt"), file_bytes)?;

    // The secret + its sha256, so the in-guest /bin/sh compares the EXACT
    // value without ever echoing it to stdout.
    let secret = b"s3cr3t-live-e2e-value";
    let secret_hash = sha256_hex(secret);

    let mut d = LiveDaemon::spawn().await?;
    open_session(&mut d).await?;

    // Resolve the owner's seeded caps; CredentialUse is NOT seeded, so mint it.
    let caps = list_capabilities(&mut d, "session").await?;
    let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;
    let manage_cap = find_cap(&caps, "credential_manage")?;

    // Enroll a credential, mint a CredentialUse cap covering it, issue a handle.
    let credential_id = enroll_credential(&mut d, secret, &manage_cap).await?;
    let cred_uuid = Uuid::parse_str(&credential_id).context("credential_id is a UUID")?;
    let use_grant = CapabilityGrant::CredentialUse {
        credential_ids: vec![CredentialId(cred_uuid)],
        operations: vec![CredentialOperation::EnvInject(SECRET_ENV.into())],
    };
    let use_cap = issue_capability(&mut d, &encode_grant(&use_grant), "live-cred-use").await?;
    let handle_id = issue_handle(
        &mut d,
        &credential_id,
        vec![format!("env_inject:{SECRET_ENV}")],
        &use_cap,
    )
    .await?;

    let credential = sbx::EnvEntryProto {
        name: SECRET_ENV.into(),
        value: Some(sbx::EnvValueProto {
            value: Some(sbx::env_value_proto::Value::Credential(
                sbx::EnvCredentialProto {
                    handle_id,
                    operation: Some(cap_proto::CredentialOperationProto {
                        op: Some(cap_proto::credential_operation_proto::Op::EnvInject(
                            SECRET_ENV.into(),
                        )),
                    }),
                },
            )),
        }),
    };
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle_cap,
        vec![
            daemon_socket_mount(),
            bind_mount(workspace.path(), "/workspace", /* readonly= */ false),
        ],
        vec![credential],
        minimal_limits(),
        "live-happy",
        "live_happy_path_create_exec_destroy",
    )
    .await?
    else {
        return Ok(());
    };
    ending_vms_on_failure(&mut d, async |d: &mut LiveDaemon| {
        // Exec a REAL dynamic binary that reads the workspace file and compares
        // the credential's EXACT value (via sha256, never echoing the secret).
        let script = format!(
            "cat /workspace/data.txt && test \"$(printf %s \"${SECRET_ENV}\" | sha256sum | cut -d' ' -f1)\" = \"{secret_hash}\""
        );
        let cmd = sbx::ExecCommandProto {
            argv: vec!["/bin/sh".into(), "-c".into(), script],
            env: vec![],
            cwd: String::new(),
            stdin: vec![],
            has_stdin: false,
            capture_stdout: true,
            capture_stderr: true,
            wall_time_ms: 15_000,
        };
        let report = sandbox_exec_when_ready(d, &sandbox_id, &cmd, &exec_cap).await?;
        assert!(
            report.has_exit_code,
            "exec produced no exit code: {report:?}"
        );
        let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        assert_eq!(
            report.exit_code, 0,
            "exec should succeed (exact secret + workspace read); stderr: {stderr}"
        );
        assert_eq!(
            &report.stdout[..],
            &file_bytes[..],
            "stdout should be the workspace file bytes"
        );

        // `bun` runs in-guest (the guest image's Bun donor stage). Invoked by
        // absolute path — /usr/local/bin is NOT on a bare exec's default PATH
        // (only recipe launches set it).
        // Readiness is already established above, so a plain `sandbox_exec`
        // suffices; a SEPARATE exec keeps the exact-stdout assertion intact.
        let bun = sandbox_exec(
            d,
            &sandbox_id,
            &recipe_sh("/usr/local/bin/bun --version", 15_000),
            &exec_cap,
        )
        .await?;
        assert!(
            bun.has_exit_code,
            "bun --version produced no exit code: {bun:?}"
        );
        let bun_stderr = String::from_utf8_lossy(&bun.stderr).into_owned();
        assert_eq!(
            bun.exit_code, 0,
            "`bun --version` should run in-guest (Bun donor stage); stderr: {bun_stderr}"
        );
        let bun_version = String::from_utf8_lossy(&bun.stdout).trim().to_string();
        assert!(
            !bun_version.is_empty(),
            "`bun --version` printed nothing; stderr: {bun_stderr}"
        );
        eprintln!("live_happy_path: in-guest bun {bun_version}");

        // An exec that takes twice the sandbox's memory is killed, by the limit the
        // spec carried over IPC, and the sandbox serves the next exec.
        let hog = r#"exec perl -e 'push @a, "a" x (1 << 22) for 1..128; print "all of it"'"#;
        let hog = sandbox_exec(d, &sandbox_id, &recipe_sh(hog, 30_000), &exec_cap).await?;
        assert_eq!(
            (hog.has_exit_code, hog.termination_reason.as_str()),
            (false, "killed:9"),
            "{hog:?}"
        );

        // A forking pipeline runs, and /dev/null takes a write.
        let pipe = recipe_sh("ls / | wc -l && : > /dev/null", 15_000);
        let pipe = sandbox_exec(d, &sandbox_id, &pipe, &exec_cap).await?;
        let lines = String::from_utf8_lossy(&pipe.stdout).trim().parse::<u32>();
        assert!(
            pipe.has_exit_code && pipe.exit_code == 0 && lines.is_ok_and(|n| n > 0),
            "{pipe:?}"
        );

        // Landlock refuses a new file in /dev, a file system that is writable: EACCES,
        // where a read-only mount would say EROFS and seccomp EPERM.
        let denied = recipe_sh("LC_ALL=C touch /dev/proxenos-probe", 15_000);
        let denied = sandbox_exec(d, &sandbox_id, &denied, &exec_cap).await?;
        assert!(
            denied.has_exit_code
                && denied.exit_code != 0
                && String::from_utf8_lossy(&denied.stderr).contains("Permission denied"),
            "{denied:?}"
        );

        // Destroy, which takes the micro-VM's own folder with it.
        let dir = d.state_dir.path().join("fc").join(&sandbox_id);
        assert!(dir.is_dir(), "INSTRUMENT: no {}", dir.display());
        sandbox_destroy(d, &sandbox_id, &lifecycle_cap).await?;
        assert!(!dir.exists(), "not cleaned: {}", dir.display());
        Ok(())
    })
    .await?;

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;

    let chain = audit.verify_chain(false).await.context("verify chain")?;
    assert!(
        chain.valid,
        "chain invalid at {:?}",
        chain.first_invalid_sequence
    );

    let entries = audit.query(AuditQuery::default()).await?;
    // handle.used with calling_sandbox == sandbox_id (resolved at handshake).
    let handle_used = entries
        .iter()
        .filter(|e| e.event_kind == "handle.used")
        .filter_map(|e| audit_proto::HandleUsedPayload::decode(&e.payload[..]).ok())
        .find(|p| p.calling_sandbox == sandbox_id);
    assert!(
        handle_used.is_some(),
        "expected a handle.used audit with calling_sandbox == {sandbox_id}; kinds present: {:?}",
        entries
            .iter()
            .map(|e| e.event_kind.as_str())
            .collect::<Vec<_>>()
    );
    // The lifecycle chain is present.
    let kinds: std::collections::HashSet<&str> =
        entries.iter().map(|e| e.event_kind.as_str()).collect();
    for k in [
        "sandbox.created",
        "sandbox.exec_started",
        "sandbox.exec_completed",
        "sandbox.destroyed",
    ] {
        assert!(
            kinds.contains(k),
            "missing audit kind {k}; present: {kinds:?}"
        );
    }
    // An exec that does not end with exit code 0 has an exec_failed row that says how it
    // ended: the killed one, then the refused one, and no other.
    let failed = entries
        .iter()
        .filter(|e| e.event_kind == "sandbox.exec_failed")
        .map(|e| {
            let p = audit_proto::SandboxExecFailedPayload::decode(&e.payload[..])?;
            Ok(format!("{} {}", p.reason, p.detail))
        })
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(failed, ["child_spawn signal=9", "child_spawn exit_code=1"]);

    store.close().await;
    Ok(())
}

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
    // Where a micro-VM starts, a ping gives no reason why none can.
    let id = d.req_id();
    let ping = proto::client_frame::Body::Ping(proto::PingRequest {});
    let answer = round_trip(&mut d.conn, id, ping).await?;
    anyhow::ensure!(
        matches!(&answer, proto::server_frame::Body::Ping(p) if p.sandbox_unavailable_reason.is_none()),
        "{answer:?}"
    );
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
