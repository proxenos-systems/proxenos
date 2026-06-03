//! Milestone 4.9 (macOS half) LIVE end-to-end test: drive the sandbox
//! lifecycle through the host-facing IPC RPCs against a real `proxd`
//! subprocess that boots a REAL macOS AVF VM (Debian-trixie guest, reached
//! over vsock). The macOS analogue of `sandbox_live_e2e.rs`; the shared
//! backend-neutral harness lives in `tests/common/mod.rs`.
//!
//! Prerequisites (else the test self-skips, keeping `cargo test --workspace`
//! green): Apple Silicon (AVF); a `proxd` whose embedded macOS guest image is
//! non-empty (built on a host with the image present); and the `proxd` binary
//! ad-hoc-signed with `com.apple.security.virtualization` (the harness signs it
//! before spawn — see `common::LiveDaemon::spawn`). When any is missing,
//! `SandboxCreate` fails and the test self-skips with a clear message.
//!
//! To run it for real on this Apple-Silicon Mac:
//!   cargo test -p proxenos-daemon --test sandbox_live_e2e_macos -- --nocapture

#![cfg(target_os = "macos")]

mod common;

use anyhow::{Context, Result, anyhow};
use common::*;
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_capabilities::{CapabilityGrant, CredentialOperation, encode_grant};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::capabilities as cap_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::sandbox as sbx;
use proxenos_types::CredentialId;
use std::time::Duration;
use uuid::Uuid;

/// A `/bin/sh -c <script>` exec command (15s wall, capture both streams).
fn sh_cmd(script: &str) -> sbx::ExecCommandProto {
    sbx::ExecCommandProto {
        argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 15_000,
    }
}

/// AVF requires Apple Silicon. The other prerequisites (a signed `proxd`, a
/// non-empty embedded guest image) surface as a `SandboxCreate` failure and
/// self-skip at that point.
fn macos_skip_reason() -> Option<&'static str> {
    if !cfg!(target_arch = "aarch64") {
        return Some("AVF requires Apple Silicon (aarch64)");
    }
    None
}

/// A macOS sandbox spec injecting a credential env var, with NO mounts: the
/// AVF guest reaches the daemon over vsock (not a bind-mounted socket), and
/// the credential arrives via the post-handshake `CredentialEnv` control frame
/// — so this isolates the credential-ordering proof from the (separate)
/// host→VM bind-mount question.
fn macos_credential_spec(handle_id: &str) -> Vec<u8> {
    sbx::SandboxSpecProto {
        kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNative as i32,
        limits: Some(minimal_limits()),
        mounts: vec![],
        env: vec![sbx::EnvEntryProto {
            name: SECRET_ENV.into(),
            value: Some(sbx::EnvValueProto {
                value: Some(sbx::env_value_proto::Value::Credential(
                    sbx::EnvCredentialProto {
                        handle_id: handle_id.into(),
                        operation: Some(cap_proto::CredentialOperationProto {
                            op: Some(cap_proto::credential_operation_proto::Op::EnvInject(
                                SECRET_ENV.into(),
                            )),
                        }),
                    },
                )),
            }),
        }],
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: "live-e2e macos credential".into(),
        name_hint: "live-macos-cred".into(),
        policy: None,
    }
    .encode_to_vec()
}

// =============================================================================
// Test A (macOS) — happy-path lifecycle + the credential-ordering RUNTIME proof
// =============================================================================

/// Runtime proof of the macOS credential-ordering fix (`eeb040c`): the AVF
/// `accept_control_handshake` enqueues the post-handshake `CredentialEnv` frame
/// BEFORE exposing the control channel to `exec_in`, so an exec can never run
/// with `$SECRET` unset. The in-guest `/bin/sh` compares the EXACT value (via
/// sha256, never echoing the secret) — exec at the ready-gate + exact-value, so
/// a regression to expose-before-deliver would surface as `$SECRET` mismatch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_happy_path_create_exec_destroy() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_happy_path_create_exec_destroy: {reason}");
        return Ok(());
    }

    // The secret + its sha256, so the in-guest /bin/sh compares the EXACT value
    // without ever echoing it to stdout.
    let secret = b"s3cr3t-live-e2e-value";
    let secret_hash = sha256_hex(secret);

    let mut d = LiveDaemon::spawn().await?;

    let open = open_session(&mut d).await?;
    assert_eq!(open.bindings[0].role_id, "owner");
    let sandbox_id;

    {
        let caps = list_capabilities(&mut d, "session").await?;
        let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;
        let manage_cap = find_cap(&caps, "credential_manage")?;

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

        let spec = macos_credential_spec(&handle_id);
        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap).await {
            Ok(c) => c,
            Err(e) => {
                // proxd unsigned / no entitlement, empty embedded guest image,
                // or not Apple Silicon -> self-skip.
                eprintln!(
                    "skipping live_macos_happy_path_create_exec_destroy: SandboxCreate failed \
                     (proxd unsigned / no virtualization entitlement, empty embedded macOS \
                     guest image, or not Apple Silicon): {e}"
                );
                return Ok(());
            }
        };
        sandbox_id = created.sandbox_id.clone();
        assert_eq!(created.kind, "native_macos_vm");

        // Mint a SandboxExec cap naming this sandbox (by backend-assigned name).
        let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        };
        let exec_cap = issue_capability(&mut d, &encode_grant(&exec_grant), "live-exec").await?;

        // Exec compares the credential's EXACT value (sha256), never echoing it.
        let script = format!(
            "test \"$(printf %s \"${SECRET_ENV}\" | sha256sum | cut -d' ' -f1)\" = \"{secret_hash}\""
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
        let report = sandbox_exec_when_ready(&mut d, &created.sandbox_id, &cmd, &exec_cap).await?;
        assert!(
            report.has_exit_code,
            "exec produced no exit code: {report:?}"
        );
        let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        assert_eq!(
            report.exit_code, 0,
            "exec should succeed (injected $SECRET matches the exact value); stderr: {stderr}"
        );

        sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + audit asserts ---------------------------------------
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

    store.close().await;
    Ok(())
}

// =============================================================================
// Rootfs-RO confinement (the AVF analogue of the Linux landlock-escape test).
// =============================================================================

/// On AVF the guest boots its rootdisk read-only (`root=/dev/vda ro`) and the
/// entrypoint mounts no writable tmpfs, so the guest filesystem is ENTIRELY
/// read-only — writes are denied with EROFS everywhere, in the rootfs and at
/// `/tmp` alike. On AVF the VM boundary + a read-only guest fs are the
/// isolation, replacing Linux's shared-kernel landlock/seccomp. (Probe-based
/// seccomp/landlock/OOM parity AND a writable guest scratch fs are follow-up
/// work — AVF has no virtiofs / tmpfs yet; see
/// `docs/future/0011-macos-security-probe-parity.md`.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_rootfs_readonly() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_rootfs_readonly: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![],
        vec![],
        minimal_limits(),
        "live-macos-ro",
    )
    .await?
    else {
        return Ok(());
    };

    // The AVF guest fs is entirely read-only: writes to the rootfs AND to /tmp
    // are both denied (EROFS). Establish readiness, then probe both paths.
    let _ = sandbox_exec_when_ready(&mut d, &sandbox_id, &sh_cmd("true"), &exec_cap).await?;
    for path in ["/etc/proxenos-escape", "/tmp/proxenos-escape"] {
        let r = sandbox_exec(
            &mut d,
            &sandbox_id,
            &sh_cmd(&format!(
                "touch {path} 2>/dev/null && echo WRITABLE || echo denied"
            )),
            &exec_cap,
        )
        .await?;
        assert_eq!(
            String::from_utf8_lossy(&r.stdout).trim(),
            "denied",
            "{path} should be read-only (the AVF guest fs is fully RO); stderr={:?}",
            String::from_utf8_lossy(&r.stderr)
        );
    }

    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

// =============================================================================
// Wall-clock termination
// =============================================================================

/// A 3s-wall-time AVF sandbox terminates with `WallClockExceeded`. Exercises the
/// AVF supervisor's wall-clock arm live (backend-agnostic supervisor logic).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_wall_clock_terminates() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_wall_clock_terminates: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let mut limits = minimal_limits();
    limits.wall_time_ms = 3_000;
    let Some((sandbox_id, _exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![],
        vec![],
        limits,
        "live-macos-wall",
    )
    .await?
    else {
        return Ok(());
    };

    // Past 3s wall-time + the supervisor's grace.
    tokio::time::sleep(Duration::from_secs(7)).await;
    let summary = sandbox_get(&mut d, &sandbox_id).await?;
    assert!(
        !summary.terminated_at.is_empty(),
        "sandbox should be terminated after wall-clock; summary: {summary:?}"
    );
    assert_eq!(
        summary.termination_reason, "wall_clock_exceeded",
        "expected wall_clock_exceeded; got {:?}",
        summary.termination_reason
    );
    Ok(())
}

// =============================================================================
// Multi-user isolation (ownership opacity against a live AVF VM)
// =============================================================================

/// A second live IPC identity isn't obtainable from one test process
/// (SO_PEERCRED uid -> user), so we reassign a live sandbox's owner to a
/// side-channel-seeded user B and assert A can no longer see it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_multi_user_isolation() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_multi_user_isolation: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, _exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![],
        vec![],
        minimal_limits(),
        "live-macos-iso",
    )
    .await?
    else {
        return Ok(());
    };

    let summary = sandbox_get(&mut d, &sandbox_id).await?;
    assert_eq!(summary.id, sandbox_id);

    // Side-channel: seed user B and reassign the live sandbox's owner to B.
    {
        let pool = open_side_pool(d.state_dir.path()).await?;
        let user_b = seed_user_b(&pool).await?;
        reassign_owner(&pool, &sandbox_id, &user_b).await?;
        pool.close().await;
    }

    // A can no longer see B's sandbox: get -> not_found, list excludes it.
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
            sandbox_id: sandbox_id.clone(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::Error(e) => {
            assert_eq!(e.code, "not_found", "A must not see B's sandbox; got {e:?}")
        }
        other => return Err(anyhow!("expected not_found, got {other:?}")),
    }
    let lid = d.req_id();
    let list_body = round_trip(
        &mut d.conn,
        lid,
        proto::client_frame::Body::SandboxList(proto::SandboxListRequest {
            include_terminated: true,
        }),
    )
    .await?;
    let listed = expect_ok(list_body, |b| match b {
        proto::server_frame::Body::SandboxList(r) => Some(r),
        _ => None,
    })?;
    assert!(
        !listed.sandboxes.iter().any(|s| s.id == sandbox_id),
        "A's list leaked B's sandbox"
    );

    // Cleanup: reassign back to A and destroy.
    let owner_a = summary.owner_user.clone();
    {
        let pool = open_side_pool(d.state_dir.path()).await?;
        reassign_owner(&pool, &sandbox_id, &owner_a).await?;
        pool.close().await;
    }
    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

// =============================================================================
// Daemon-restart orphan reconciliation (simplified for AVF)
// =============================================================================

/// AVF VMs die with the daemon (in-process vCPUs) and AVF has no "list running
/// VMs" API, so after a hard `proxd` SIGKILL the restarted daemon orphans ALL
/// `native_macos_vm` rows at startup with reason `daemon_restart` — there is no
/// alive-survivor branch (unlike the Linux backend) and no PID/`/proc` liveness
/// check (`backend_handle = vm_<cid>`, the VM is already gone).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_daemon_restart_reconciles_orphan() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_daemon_restart_reconciles_orphan: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![],
        vec![],
        minimal_limits(),
        "live-macos-orphan",
    )
    .await?
    else {
        return Ok(());
    };

    // Ensure the VM is fully up (handshake complete) before the restart.
    let report =
        sandbox_exec_when_ready(&mut d, &sandbox_id, &sh_cmd("echo ready"), &exec_cap).await?;
    assert_eq!(report.exit_code, 0, "pre-restart readiness exec failed");

    // Hard restart: SIGKILL proxd (the AVF VM dies with it); a fresh proxd
    // reconciles the now-orphaned row at startup.
    d.restart().await?;

    open_session(&mut d).await?;
    let summary = sandbox_get(&mut d, &sandbox_id).await?;
    assert!(
        !summary.terminated_at.is_empty(),
        "reconciled sandbox should be terminated: {summary:?}"
    );
    assert_eq!(
        summary.termination_reason, "orphaned",
        "expected termination_reason 'orphaned'; got {:?}",
        summary.termination_reason
    );

    // Audit: sandbox.orphan_reconciled with reason `daemon_restart`.
    let (store, audit) = d.shutdown_and_open_audit().await?;
    let entries = audit.query(AuditQuery::default()).await?;
    let reconciled = entries
        .iter()
        .filter(|e| e.event_kind == "sandbox.orphan_reconciled")
        .filter_map(|e| audit_proto::SandboxOrphanReconciledPayload::decode(&e.payload[..]).ok())
        .find(|p| p.sandbox_id == sandbox_id)
        .expect("expected a sandbox.orphan_reconciled audit for the orphaned VM");
    assert_eq!(
        reconciled.reason, "daemon_restart",
        "macOS reconcile reason should be daemon_restart; got {:?}",
        reconciled.reason
    );
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    store.close().await;
    Ok(())
}
