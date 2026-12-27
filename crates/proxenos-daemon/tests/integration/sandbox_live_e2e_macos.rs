// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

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
//!   cargo test -p proxenos-daemon --test integration sandbox_live_e2e_macos -- --nocapture

#![cfg(target_os = "macos")]

use crate::common::*;
use anyhow::{Context, Result, anyhow};
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_capabilities::{
    CapabilityGrant, CredentialOperation, DnsHostPattern, EgressGroup, NetworkPolicy, Protocol,
    encode_grant,
};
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

/// Skip unless on Apple Silicon AND opted-in via `PROXENOS_LIVE_AVF_TESTS`: this
/// suite boots real microVMs, so the default `nextest`/`gate.sh` run skips it for a
/// fast inner loop, and `PROXENOS_LIVE_AVF_TESTS=1` runs it (at final validation, or
/// when touching sandbox/AVF/recipe paths). CI self-skips regardless via the empty
/// embedded guest image. The remaining prerequisites (a signed `proxd`, a non-empty
/// embedded guest image) still surface as a `SandboxCreate` failure and self-skip.
fn macos_skip_reason() -> Option<&'static str> {
    if !cfg!(target_arch = "aarch64") {
        return Some("AVF requires Apple Silicon (aarch64)");
    }
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        return Some("opt-in: set PROXENOS_LIVE_AVF_TESTS=1 to run the live AVF microVM suite");
    }
    None
}

/// A macOS sandbox spec with a read-only `/workspace` bind mount (carried over
/// virtio-fs) plus a credential env var resolved post-handshake. The AVF guest
/// reaches the daemon over vsock (not a bind-mounted socket), so there is no
/// `DaemonSocket` mount; the credential arrives via the post-handshake
/// `CredentialEnv` control frame. Exercising both in one spec proves virtio-fs
/// RO reads AND the credential-ordering fix in a single create→exec.
fn macos_workspace_credential_spec(workspace: &std::path::Path, handle_id: &str) -> Vec<u8> {
    sbx::SandboxSpecProto {
        kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
        limits: Some(minimal_limits()),
        mounts: vec![bind_mount(workspace, "/workspace", true)],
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
        label: "live-e2e macos workspace+credential".into(),
        recipe_content_hash: String::new(),
        recipe_id: String::new(),
        name_hint: "live-macos-ws-cred".into(),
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
///
/// Also the runtime proof that virtio-fs RO bind mounts work: the script `cat`s
/// a read-only `/workspace` file and the test asserts the exact bytes come back,
/// so a regression that drops the bind mount surfaces as a failed read.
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

    // A read-only workspace the guest reads back over virtio-fs.
    let workspace = tempfile::tempdir().context("workspace tempdir")?;
    let file_bytes = b"proxenos virtio-fs workspace payload\n";
    std::fs::write(workspace.path().join("data.txt"), file_bytes)
        .context("write workspace data.txt")?;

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

        let spec = macos_workspace_credential_spec(workspace.path(), &handle_id);
        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap, "").await {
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

        // Read the RO workspace file (its bytes land on stdout), then compare the
        // credential's EXACT value (sha256), never echoing the secret. Exit 0
        // requires BOTH the virtio-fs read and the credential to be correct.
        let script = format!(
            "cat /workspace/data.txt && \
             test \"$(printf %s \"${SECRET_ENV}\" | sha256sum | cut -d' ' -f1)\" = \"{secret_hash}\""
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
            "exec should succeed (workspace read + injected $SECRET matches); stderr: {stderr}"
        );
        assert_eq!(
            &report.stdout[..],
            &file_bytes[..],
            "stdout should be the workspace file bytes (virtio-fs RO read)"
        );

        // Prove the Bun donor stage landed in the guest rootdisk (commit
        // 8b13f12): `bun` runs in-guest. Invoked by absolute path —
        // /usr/local/bin is NOT on a bare exec's default PATH (only recipe
        // launches set it), so /usr/local/bin tools resolve by full path here.
        // Readiness is already established by the exec above, so a plain
        // `sandbox_exec` suffices; a SEPARATE exec keeps that test's
        // exact-stdout assertion intact.
        let bun = sandbox_exec(
            &mut d,
            &created.sandbox_id,
            &sh_cmd("/usr/local/bin/bun --version"),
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
        eprintln!("live_macos_happy_path: in-guest bun {bun_version}");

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
// Mount enforcement — RO rootfs + RO virtio-fs bind (the AVF analogue of the
// Linux landlock-escape test).
// =============================================================================

/// The AVF guest is read-only EVERYWHERE except declared writable mounts. This
/// proves the read-only surfaces: the rootdisk (`root=/dev/vda ro`) denies a
/// write to `/etc` with EROFS, and a read-only `/workspace` bind (a virtio-fs
/// share created `read_only`) denies a write with EROFS while still serving
/// reads. On AVF the VM boundary + RO rootdisk + RO virtio-fs shares are the
/// enforcement (EROFS at the mount/device layer), in place of Linux's
/// shared-kernel landlock/seccomp (which would deny with EACCES) — landlock is
/// deliberately not applied in the guest (redundant behind the RO mounts; see
/// `docs/architecture/sandboxing.md`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_mount_enforcement() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_mount_enforcement: {reason}");
        return Ok(());
    }
    let workspace = tempfile::tempdir().context("workspace tempdir")?;
    let file_bytes = b"read-only workspace payload\n";
    std::fs::write(workspace.path().join("data.txt"), file_bytes)
        .context("write workspace data.txt")?;

    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![bind_mount(workspace.path(), "/workspace", true)],
        vec![],
        minimal_limits(),
        "live-macos-mount",
        "live_macos_mount_enforcement",
    )
    .await?
    else {
        return Ok(());
    };

    // Establish readiness, then probe the read-only surfaces: the RO rootdisk
    // (/etc) and the RO virtio-fs bind (/workspace) both deny writes (EROFS).
    let _ = sandbox_exec_when_ready(&mut d, &sandbox_id, &sh_cmd("true"), &exec_cap).await?;
    for path in ["/etc/proxenos-escape", "/workspace/proxenos-escape"] {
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
            "{path} should be read-only; stderr={:?}",
            String::from_utf8_lossy(&r.stderr)
        );
    }
    // The RO bind still serves reads.
    let read = sandbox_exec(
        &mut d,
        &sandbox_id,
        &sh_cmd("cat /workspace/data.txt"),
        &exec_cap,
    )
    .await?;
    assert_eq!(
        &read.stdout[..],
        &file_bytes[..],
        "RO virtio-fs bind should be readable; stderr={:?}",
        String::from_utf8_lossy(&read.stderr)
    );

    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

// =============================================================================
// Writable tmpfs scratch
// =============================================================================

/// A `Tmpfs` mount gives the workload a writable scratch directory inside the
/// otherwise read-only guest. Proves the guest entrypoint mounts the tmpfs the
/// AVF backend declared on the cmdline and that writes + read-backs there
/// succeed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_writable_scratch() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_writable_scratch: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![tmpfs_mount("/scratch", 64 * 1024 * 1024)],
        vec![],
        minimal_limits(),
        "live-macos-scratch",
        "live_macos_writable_scratch",
    )
    .await?
    else {
        return Ok(());
    };

    let report = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &sh_cmd("echo proxenos-scratch-ok > /scratch/probe && cat /scratch/probe"),
        &exec_cap,
    )
    .await?;
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    assert_eq!(
        report.exit_code, 0,
        "writing + reading /scratch (tmpfs) should succeed; stderr: {stderr}"
    );
    assert_eq!(
        String::from_utf8_lossy(&report.stdout).trim(),
        "proxenos-scratch-ok",
        "scratch read-back mismatch; stderr: {stderr}"
    );

    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

// =============================================================================
// Writable virtio-fs bind — byzantion/9.2: the rw roundtrip twin. The RO
// enforcement test above proves EROFS; this proves the SHIPPED writable
// half in BOTH directions (guest-touch → host-observe AND host-touch →
// guest-observe) and decodes the 9.1 sandbox.created mount record
// (realization "virtiofs") — the suite's first SandboxCreatedPayload decode.
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_writable_bind_roundtrip() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_writable_bind_roundtrip: {reason}");
        return Ok(());
    }

    // Host workspace seeded with a file (the host-touch direction).
    let workspace = tempfile::tempdir().context("workspace tempdir")?;
    let seed_bytes = b"proxenos-9-2-host-seed\n";
    std::fs::write(workspace.path().join("host-seed.txt"), seed_bytes)
        .context("write host-seed.txt")?;

    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let sandbox_id;
    {
        let Some((id, exec_cap)) = create_live(
            &mut d,
            &lifecycle,
            vec![bind_mount(
                workspace.path(),
                "/workspace",
                /* readonly= */ false,
            )],
            vec![],
            minimal_limits(),
            "live-macos-rw-bind",
            "live_macos_writable_bind_roundtrip",
        )
        .await?
        else {
            return Ok(());
        };
        sandbox_id = id;

        // host-touch → guest-observe: the seeded file reads back in-guest.
        let report = sandbox_exec_when_ready(
            &mut d,
            &sandbox_id,
            &sh_cmd("cat /workspace/host-seed.txt"),
            &exec_cap,
        )
        .await?;
        let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        assert_eq!(
            report.exit_code, 0,
            "in-guest read of the host-seeded file failed; stderr: {stderr}"
        );
        assert_eq!(
            &report.stdout[..],
            &seed_bytes[..],
            "stdout should be the host-seeded bytes"
        );

        // guest-touch → host-observe: write in-guest, read it host-side.
        let report = sandbox_exec(
            &mut d,
            &sandbox_id,
            &sh_cmd("printf proxenos-9-2-from-guest > /workspace/from-guest.txt"),
            &exec_cap,
        )
        .await?;
        let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        assert_eq!(
            report.exit_code, 0,
            "in-guest write into the rw virtio-fs bind failed; stderr: {stderr}"
        );
        let host_read = std::fs::read(workspace.path().join("from-guest.txt"))
            .context("the guest-written file must appear host-side")?;
        assert_eq!(&host_read[..], b"proxenos-9-2-from-guest");

        sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    }

    // ---- Shutdown + the 9.1 mount record --------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    let created = audit
        .query(AuditQuery {
            event_kind: Some("sandbox.created".into()),
            ..Default::default()
        })
        .await?
        .into_iter()
        .filter_map(|e| audit_proto::SandboxCreatedPayload::decode(&e.payload[..]).ok())
        .find(|p| p.sandbox_id == sandbox_id)
        .expect("a sandbox.created payload for the rw-bind sandbox");
    // Backend truth: exactly the rw bind, realized as a virtio-fs share;
    // backend records carry no role.
    assert_eq!(
        created.mounts.len(),
        1,
        "exactly the bind record: {:?}",
        created.mounts
    );
    let m = &created.mounts[0];
    assert_eq!(m.guest_path, "/workspace");
    // The path without links: the scratch folder may lie behind one of the system.
    let resolved = std::fs::canonicalize(workspace.path()).unwrap();
    assert_eq!(m.host_path, resolved.to_string_lossy());
    assert!(m.read_write, "the record must say read_write");
    assert_eq!(m.realization, "virtiofs");
    assert!(m.role.is_empty(), "backend records carry no role");
    store.close().await;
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
        "live_macos_wall_clock_terminates",
    )
    .await?
    else {
        return Ok(());
    };

    // Poll for wall-clock termination rather than a fixed 7s sleep: return as soon
    // as the supervisor terminates the sandbox (a few seconds past its 3s wall-time
    // limit). A generous bound still FAILS with a clear message if termination
    // never fires — a broken wall-clock arm must surface as a failure, never a hang
    // or a silent pass.
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let summary = loop {
        let s = sandbox_get(&mut d, &sandbox_id).await?;
        if !s.terminated_at.is_empty() {
            break s;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "sandbox not terminated within 20s of its 3s wall-clock limit \
             (wall-clock termination appears broken); last summary: {s:?}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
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
        "live_macos_multi_user_isolation",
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
        "live_macos_daemon_restart_reconciles_orphan",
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

// =============================================================================
// Egress paths (v1.0/3.5–3.7) — the macOS/vsock analogue of the Linux Test H
// (`sandbox_live_e2e::live_dns_allow_list_egress_{denies,allows}`).
//
// Proves the macOS egress transport end to end: a `DnsAllowList` AVF sandbox
// brings `lo` up in-guest, the entrypoint relay binds `127.0.0.2:3128` and
// dials vsock 52001, the daemon's per-VM egress listener routes the CONNECT to
// the shared proxy, and the proxy enforces policy. As on Linux, two tests:
//   * `..._denies`: OUT-of-policy -> `destination_not_in_policy` (policy gate).
//   * `..._allows` (v1.0/3.7): IN-policy -> the per-connection capability
//     re-check PASSES (create registers the threaded `NetworkPolicy` capability,
//     not the SandboxLifecycle grant), the proxy splices the tunnel, and
//     `network.connection_allowed` (issued cap) + `network.connection_closed`
//     (bytes crossed) land.
//
// Unlike the Linux spec there is NO daemon-socket mount: the AVF guest reaches
// the daemon over vsock (ADR-0007), and egress rides vsock 52001 — not a
// `/run/proxenos` bind.
// =============================================================================

/// A `curl` exec that routes through the in-guest egress relay. `HTTPS_PROXY`
/// is set explicitly on the exec env; curl then issues `CONNECT <host>:<port>`
/// to the relay (`127.0.0.2:3128`), which forwards over vsock 52001 to the
/// daemon proxy for the policy + capability check.
///
/// `-k` (insecure): the guest image ships `curl` without a CA bundle (and the
/// allow-path echo upstream isn't a real TLS server anyway), so `-k` skips CA
/// loading and lets curl reach the handshake and push its ClientHello through
/// the tunnel. The allow-path proof is the bytes crossing + the `network.*`
/// audits, never a completed HTTPS request or curl's exit code.
fn curl_via_proxy(url: &str) -> sbx::ExecCommandProto {
    sbx::ExecCommandProto {
        argv: vec![
            "/usr/bin/curl".into(),
            "-sS".into(),
            "-k".into(),
            // Override the spec-injected NO_PROXY (v1.0/7.4): this fixture
            // deliberately proxies a loopback URL (the allowed destination
            // is a HOST-side echo server the daemon dials), which production
            // guests never do — real loopback targets bypass the relay.
            "--noproxy".into(),
            String::new(),
            "--max-time".into(),
            "10".into(),
            url.into(),
        ],
        env: vec![sbx::EnvEntryProto {
            name: "HTTPS_PROXY".into(),
            value: Some(sbx::EnvValueProto {
                value: Some(sbx::env_value_proto::Value::Literal(
                    "http://127.0.0.2:3128".into(),
                )),
            }),
        }],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 20_000,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_dns_allow_list_egress_denies() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_dns_allow_list_egress_denies: {reason}");
        return Ok(());
    }

    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    assert_eq!(open.bindings[0].role_id, "owner");

    let sandbox_id;
    {
        let caps = list_capabilities(&mut d, "session").await?;
        let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;

        // Policy: allow `example.com:443` (HTTPS) only. v1.0/3.7: a
        // DnsAllowList sandbox now REQUIRES a matching `NetworkPolicy`
        // capability — the create-time gate enforces `requested ⊆ grant` —
        // so mint one from the same policy the spec embeds.
        let (policy, policy_proto) = https_policy("example.com", 443);
        let np_cap = issue_network_policy(&mut d, policy, "live-macos-egress-deny-np").await?;

        // No daemon-socket mount: the AVF guest reaches the daemon (and the
        // egress proxy) over vsock, never a bind-mounted socket.
        let spec = sbx::SandboxSpecProto {
            kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
            limits: Some(minimal_limits()),
            mounts: vec![],
            env: vec![],
            networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
            wasm_module_id: String::new(),
            wasi_features: None,
            label: "live-e2e macos egress deny".into(),
            recipe_content_hash: String::new(),
            recipe_id: String::new(),
            name_hint: "live-macos-egress".into(),
            policy: Some(policy_proto),
        }
        .encode_to_vec();

        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap, &np_cap).await {
            Ok(c) => c,
            Err(e) => {
                eprintln!(
                    "skipping live_macos_dns_allow_list_egress_denies: SandboxCreate failed \
                     (proxd unsigned / no virtualization entitlement, empty embedded macOS \
                     guest image, or not Apple Silicon): {e}"
                );
                return Ok(());
            }
        };
        sandbox_id = created.sandbox_id.clone();
        assert_eq!(created.kind, "native_macos_vm");

        let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        };
        let exec_cap =
            issue_capability(&mut d, &encode_grant(&exec_grant), "live-macos-egress-exec").await?;

        // OUT-of-policy -> denied at the policy gate on the CONNECT host:port
        // string, before any DNS (so deterministic). The IN-policy ALLOW path
        // is proven live by `live_macos_dns_allow_list_egress_allows`.
        let out = sandbox_exec_when_ready(
            &mut d,
            &created.sandbox_id,
            &curl_via_proxy("https://blocked.invalid/"),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "out-of-policy curl: exit={} stderr={}",
            out.exit_code,
            String::from_utf8_lossy(&out.stderr)
        );

        sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );

    // All `network.connection_denied` reasons attributed to this sandbox.
    let reasons: Vec<String> = audit
        .query(AuditQuery::default())
        .await?
        .into_iter()
        .filter(|e| e.event_kind == "network.connection_denied")
        .filter(|e| e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone()))
        .filter_map(|e| audit_proto::NetworkConnectionDeniedPayload::decode(&e.payload[..]).ok())
        .map(|p| p.denial_reason)
        .collect();

    assert!(
        reasons.iter().any(|r| r == "destination_not_in_policy"),
        "expected a network.connection_denied/destination_not_in_policy for the \
         out-of-policy CONNECT (proves the in-guest relay reaches the daemon egress \
         proxy over vsock 52001 and the policy gate denies); reasons seen: {reasons:?}"
    );

    // v1.0/3.8: the denial is also mirrored into network_connections — a
    // terminal `denied` row (no close) carrying the policy reason.
    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows.iter().any(|(decision, reason, _up, closed)| {
            decision == "denied"
                && reason.as_deref() == Some("destination_not_in_policy")
                && !*closed
        }),
        "expected a denied network_connections row (destination_not_in_policy, no close); \
         rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

/// v1.0/3.7: the egress ALLOW path on macOS AVF, live. Mirrors the Linux
/// `live_dns_allow_list_egress_allows`: a `DnsAllowList` guest holding a real
/// `NetworkPolicy` capability reaches an in-policy destination through the
/// in-guest relay → vsock 52001 → daemon egress proxy. The destination is a
/// host-side echo server the daemon `connect`s to (the NIC-less guest cannot).
/// curl's TLS handshake against the non-TLS echo fails — we assert the AUDITS:
/// `network.connection_allowed` (authorized by the issued np cap) and
/// `network.connection_closed` with bytes that crossed the tunnel. Self-skips
/// in CI (the AVF manual gate — Apple Silicon + a signed `proxd`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_dns_allow_list_egress_allows() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_dns_allow_list_egress_allows: {reason}");
        return Ok(());
    }

    // future/0158: the egress proxy refuses a loopback upstream, so the
    // echo listens on this host's own non-loopback address and the policy
    // opts in to private addresses.
    let Some(lan) = primary_dialable_ipv4() else {
        eprintln!(
            "skipping live_macos_dns_allow_list_egress_allows: this host has no non-loopback IPv4 the egress proxy would dial (none, or link-local or 0/8 only)"
        );
        return Ok(());
    };
    let echo_port = spawn_echo_server(lan).await;

    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    assert_eq!(open.bindings[0].role_id, "owner");

    let sandbox_id;
    let np_cap;
    {
        let caps = list_capabilities(&mut d, "session").await?;
        let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;

        // Policy + matching capability: allow only the host-side echo server.
        let (policy, policy_proto) = lan_https_policy(&lan.to_string(), echo_port);
        np_cap = issue_network_policy(&mut d, policy, "live-macos-egress-allow-np").await?;

        let spec = sbx::SandboxSpecProto {
            kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
            limits: Some(minimal_limits()),
            mounts: vec![],
            env: vec![],
            networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
            wasm_module_id: String::new(),
            wasi_features: None,
            label: "live-e2e macos egress allow".into(),
            recipe_content_hash: String::new(),
            recipe_id: String::new(),
            name_hint: "live-macos-egress-allow".into(),
            policy: Some(policy_proto),
        }
        .encode_to_vec();

        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap, &np_cap).await {
            Ok(c) => c,
            Err(e) => {
                eprintln!(
                    "skipping live_macos_dns_allow_list_egress_allows: SandboxCreate failed \
                     (proxd unsigned / no virtualization entitlement, empty embedded macOS \
                     guest image, or not Apple Silicon): {e}"
                );
                return Ok(());
            }
        };
        sandbox_id = created.sandbox_id.clone();
        assert_eq!(created.kind, "native_macos_vm");

        let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        };
        let exec_cap = issue_capability(
            &mut d,
            &encode_grant(&exec_grant),
            "live-macos-egress-allow-exec",
        )
        .await?;

        // In-policy CONNECT to the echo server. curl's TLS handshake fails
        // against a non-TLS echo (non-zero exit, ignored) — the point is that
        // the tunnel OPENS and bytes cross it.
        let inn = sandbox_exec_when_ready(
            &mut d,
            &created.sandbox_id,
            &curl_via_proxy(&format!("https://{lan}:{echo_port}/")),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "in-policy curl: exit={} stderr={}",
            inn.exit_code,
            String::from_utf8_lossy(&inn.stderr)
        );

        sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let for_sandbox = |kind: &str| -> Vec<Vec<u8>> {
        entries
            .iter()
            .filter(|e| e.event_kind == kind)
            .filter(|e| {
                e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone())
            })
            .map(|e| e.payload.clone())
            .collect()
    };

    // The load-bearing proof: a `network.connection_allowed` authorized by the
    // issued NetworkPolicy capability (NOT the SandboxLifecycle pass).
    let allowed_caps: Vec<String> = for_sandbox("network.connection_allowed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionAllowedPayload::decode(&p[..]).ok())
        .map(|p| p.policy_capability_id)
        .collect();
    assert!(
        allowed_caps.contains(&np_cap),
        "expected network.connection_allowed authorized by the issued NetworkPolicy cap \
         {np_cap}; allow audits named: {allowed_caps:?}"
    );

    // Bytes crossed the tunnel (curl's TLS ClientHello), proving a live splice.
    let uploaded: u64 = for_sandbox("network.connection_closed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionClosedPayload::decode(&p[..]).ok())
        .map(|p| p.bytes_uploaded)
        .sum();
    assert!(
        uploaded > 0,
        "expected bytes to cross the egress tunnel; got 0 uploaded"
    );

    // v1.0/3.8: the same connection is mirrored into the queryable
    // `network_connections` table — an `allowed` row stamped closed with
    // bytes. Proves the real sandbox's egress reached the table, not just
    // the audit log.
    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows
            .iter()
            .any(|(decision, _reason, up, closed)| decision == "allowed" && *up > 0 && *closed),
        "expected an allowed+closed network_connections row with bytes; rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

/// v1.0/3.8 (the deferred manual gate), macOS AVF: the egress allow path against
/// the REAL internet with REAL TLS verification. The AVF analogue of
/// `live_real_internet_git_clone_allows` — a `DnsAllowList` guest holding a
/// `NetworkPolicy` capability for `github.com` shallow-clones a tiny public repo
/// over HTTPS through the in-guest relay → vsock 52001 → daemon egress proxy.
/// Asserts the clone SUCCEEDS (`exit 0` + `README` present), which requires the
/// guest's CA bundle (added to the guest image in v1.0/3.8) to validate github's
/// certificate through the spliced tunnel. Opt-in (`PROXENOS_LIVE_INTERNET_TESTS`)
/// AND the AVF manual gate (Apple Silicon + a signed `proxd` + a non-empty guest
/// image). Run here:
///   PROXENOS_LIVE_INTERNET_TESTS=1 cargo test -p proxenos-daemon \
///     --test integration real_internet -- --nocapture
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_real_internet_git_clone_allows() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping live_macos_real_internet_git_clone_allows: {reason}");
        return Ok(());
    }
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_real_internet_git_clone_allows: {reason}");
        return Ok(());
    }

    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    assert_eq!(open.bindings[0].role_id, "owner");

    let sandbox_id;
    let np_cap;
    {
        let caps = list_capabilities(&mut d, "session").await?;
        let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;

        let (policy, policy_proto) = github_clone_policy();
        np_cap = issue_network_policy(&mut d, policy, "live-macos-git-clone-np").await?;

        // No daemon-socket mount (the AVF guest reaches the daemon + egress over
        // vsock); a tmpfs at the pre-baked `/scratch` mountpoint gives git a
        // writable clone destination on the read-only rootdisk.
        let spec = sbx::SandboxSpecProto {
            kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
            limits: Some(minimal_limits()),
            mounts: vec![tmpfs_mount("/scratch", 64 * 1024 * 1024)],
            env: vec![],
            networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
            wasm_module_id: String::new(),
            wasi_features: None,
            label: "live-e2e macos real-internet git clone allow".into(),
            recipe_content_hash: String::new(),
            recipe_id: String::new(),
            name_hint: "live-macos-git-clone".into(),
            policy: Some(policy_proto),
        }
        .encode_to_vec();

        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap, &np_cap).await {
            Ok(c) => c,
            Err(e) => {
                eprintln!(
                    "skipping live_macos_real_internet_git_clone_allows: SandboxCreate failed \
                     (proxd unsigned / no virtualization entitlement, empty embedded macOS \
                     guest image, or not Apple Silicon): {e}"
                );
                return Ok(());
            }
        };
        sandbox_id = created.sandbox_id.clone();
        assert_eq!(created.kind, "native_macos_vm");

        let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        };
        let exec_cap = issue_capability(
            &mut d,
            &encode_grant(&exec_grant),
            "live-macos-git-clone-exec",
        )
        .await?;

        // The real clone over verified HTTPS. exit 0 is the proof that the
        // guest CA bundle validated github's cert through the spliced tunnel.
        let clone = sandbox_exec_when_ready(
            &mut d,
            &created.sandbox_id,
            &git_clone_cmd(HELLO_WORLD_REPO, "/scratch/hello"),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "git clone: exit={} stderr={}",
            clone.exit_code,
            String::from_utf8_lossy(&clone.stderr)
        );
        assert_eq!(
            clone.exit_code,
            0,
            "git clone of {HELLO_WORLD_REPO} should succeed over verified HTTPS; stderr: {}",
            String::from_utf8_lossy(&clone.stderr)
        );

        let checked = sandbox_exec(
            &mut d,
            &created.sandbox_id,
            &sh_check("test -f /scratch/hello/README"),
            &exec_cap,
        )
        .await?;
        assert_eq!(
            checked.exit_code,
            0,
            "cloned repo should contain README; stderr: {}",
            String::from_utf8_lossy(&checked.stderr)
        );

        sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let for_sandbox = |kind: &str| -> Vec<Vec<u8>> {
        entries
            .iter()
            .filter(|e| e.event_kind == kind)
            .filter(|e| {
                e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone())
            })
            .map(|e| e.payload.clone())
            .collect()
    };

    let allowed_caps: Vec<String> = for_sandbox("network.connection_allowed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionAllowedPayload::decode(&p[..]).ok())
        .map(|p| p.policy_capability_id)
        .collect();
    assert!(
        allowed_caps.contains(&np_cap),
        "expected network.connection_allowed authorized by the issued NetworkPolicy cap \
         {np_cap}; allow audits named: {allowed_caps:?}"
    );

    let uploaded: u64 = for_sandbox("network.connection_closed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionClosedPayload::decode(&p[..]).ok())
        .map(|p| p.bytes_uploaded)
        .sum();
    assert!(
        uploaded > 0,
        "expected bytes to cross the egress tunnel; got 0 uploaded"
    );

    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows
            .iter()
            .any(|(decision, _reason, up, closed)| decision == "allowed" && *up > 0 && *closed),
        "expected an allowed+closed network_connections row with bytes; rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

/// v1.0/3.8 (the deferred manual gate), macOS AVF: the egress deny path against
/// a real, resolvable, OUT-of-policy host. The AVF analogue of
/// `live_real_internet_git_clone_denies` — the policy allows only `github.com`;
/// a `gitlab.com` clone is 403'd by the proxy on the CONNECT host:port string
/// before any connection leaves the host, so git exits non-zero and the denial
/// is audited + mirrored. Opt-in + the AVF manual gate; pairs with the allow
/// test above.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_real_internet_git_clone_denies() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping live_macos_real_internet_git_clone_denies: {reason}");
        return Ok(());
    }
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_real_internet_git_clone_denies: {reason}");
        return Ok(());
    }

    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    assert_eq!(open.bindings[0].role_id, "owner");

    let sandbox_id;
    {
        let caps = list_capabilities(&mut d, "session").await?;
        let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;

        // Policy allows github.com only; the gitlab clone below is out of policy.
        let (policy, policy_proto) = github_clone_policy();
        let np_cap = issue_network_policy(&mut d, policy, "live-macos-git-deny-np").await?;

        let spec = sbx::SandboxSpecProto {
            kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
            limits: Some(minimal_limits()),
            mounts: vec![tmpfs_mount("/scratch", 64 * 1024 * 1024)],
            env: vec![],
            networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
            wasm_module_id: String::new(),
            wasi_features: None,
            label: "live-e2e macos real-internet git clone deny".into(),
            recipe_content_hash: String::new(),
            recipe_id: String::new(),
            name_hint: "live-macos-git-deny".into(),
            policy: Some(policy_proto),
        }
        .encode_to_vec();

        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap, &np_cap).await {
            Ok(c) => c,
            Err(e) => {
                eprintln!(
                    "skipping live_macos_real_internet_git_clone_denies: SandboxCreate failed \
                     (proxd unsigned / no virtualization entitlement, empty embedded macOS \
                     guest image, or not Apple Silicon): {e}"
                );
                return Ok(());
            }
        };
        sandbox_id = created.sandbox_id.clone();
        assert_eq!(created.kind, "native_macos_vm");

        let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        };
        let exec_cap = issue_capability(
            &mut d,
            &encode_grant(&exec_grant),
            "live-macos-git-deny-exec",
        )
        .await?;

        // Out-of-policy clone -> the proxy 403s the CONNECT, so git fails.
        let clone = sandbox_exec_when_ready(
            &mut d,
            &created.sandbox_id,
            &git_clone_cmd(GITLAB_OUT_OF_POLICY_REPO, "/scratch/blocked"),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "out-of-policy git clone: exit={} stderr={}",
            clone.exit_code,
            String::from_utf8_lossy(&clone.stderr)
        );
        assert_ne!(
            clone.exit_code,
            0,
            "git clone of an out-of-policy host must fail (proxy 403); stderr: {}",
            String::from_utf8_lossy(&clone.stderr)
        );

        sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );

    let reasons: Vec<String> = audit
        .query(AuditQuery::default())
        .await?
        .into_iter()
        .filter(|e| e.event_kind == "network.connection_denied")
        .filter(|e| e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone()))
        .filter_map(|e| audit_proto::NetworkConnectionDeniedPayload::decode(&e.payload[..]).ok())
        .map(|p| p.denial_reason)
        .collect();
    assert!(
        reasons.iter().any(|r| r == "destination_not_in_policy"),
        "expected a network.connection_denied/destination_not_in_policy for the \
         out-of-policy gitlab clone; reasons seen: {reasons:?}"
    );

    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows.iter().any(|(decision, reason, _up, closed)| {
            decision == "denied"
                && reason.as_deref() == Some("destination_not_in_policy")
                && !*closed
        }),
        "expected a denied network_connections row (destination_not_in_policy, no close); \
         rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

// =============================================================================
// Egress-group smoke tests (release-readiness F3, `future/0093`)
// =============================================================================

/// One smoke case: the groups whose union is the sandbox's whole policy, and
/// a script that installs a toolchain and a package through it.
struct GroupSmoke {
    id: &'static str,
    groups: &'static [EgressGroup],
    script: &'static str,
}

/// Every script works in `/scratch` (a tmpfs: the guest rootfs is read-only)
/// and prints its steps (`set -x`), so a failure names the command.
const GROUP_SMOKES: &[GroupSmoke] = &[
    GroupSmoke {
        id: "node",
        groups: &[EgressGroup::Node],
        script: r#"set -eux
export PATH=/usr/local/bin:$PATH HOME=/scratch TMPDIR=/scratch npm_config_cache=/scratch/.npm COREPACK_HOME=/scratch/corepack COREPACK_ENABLE_DOWNLOAD_PROMPT=0
mkdir -p /scratch/npm /scratch/pnpm /scratch/yarn1 /scratch/yarn4 /scratch/bun
cd /scratch/npm && npm init -y >/dev/null && npm install --no-audit --no-fund is-number
cd /scratch/pnpm && npm init -y >/dev/null && npm exec --yes -- pnpm@9 add is-odd
cd /scratch/yarn1 && npm init -y >/dev/null && npm exec --yes -- yarn@1 add is-even
cd /scratch/yarn4 && printf '{"name":"y4","packageManager":"yarn@4.5.3"}\n' > package.json && corepack yarn add is-number
cd /scratch/bun && npm init -y >/dev/null && bun add is-arrayish
# The sandbox's NODE_USE_ENV_PROXY=1 must still leave loopback direct (the
# brokered inference pump is 127.0.0.1:52002): proxied, the egress proxy
# would refuse this target and the fetch would fail.
node -e 'require("http").createServer((q,r)=>r.end("loopback-direct")).listen(18080,"127.0.0.1")' </dev/null >/dev/null 2>&1 &
srv=$!
sleep 1
got=$(timeout 20 node -e 'fetch("http://127.0.0.1:18080/").then(r=>r.text()).then(t=>process.stdout.write(t))') || true
kill "$srv"
test "$got" = loopback-direct
"#,
    },
    GroupSmoke {
        id: "python",
        groups: &[EgressGroup::Python],
        script: r#"set -eux
export HOME=/scratch TMPDIR=/scratch XDG_CACHE_HOME=/scratch/.cache XDG_DATA_HOME=/scratch/.local/share
curl -LsSf https://astral.sh/uv/install.sh -o /scratch/uv-install.sh
env UV_INSTALL_DIR=/scratch/bin UV_NO_MODIFY_PATH=1 sh /scratch/uv-install.sh
/scratch/bin/uv python install 3.12
/scratch/bin/uv venv --seed --python 3.12 /scratch/venv
/scratch/bin/uv pip install --python /scratch/venv/bin/python requests
/scratch/venv/bin/pip install six
/scratch/venv/bin/python -c 'import requests, six'
"#,
    },
    GroupSmoke {
        id: "rust",
        groups: &[EgressGroup::Rust],
        script: r#"set -eux
export HOME=/scratch TMPDIR=/scratch CARGO_HOME=/scratch/cargo RUSTUP_HOME=/scratch/rustup
curl --proto '=https' -sSf https://sh.rustup.rs -o /scratch/rustup-init.sh
sh /scratch/rustup-init.sh -y --profile minimal --no-modify-path
export PATH=/scratch/cargo/bin:$PATH
cargo new --vcs none /scratch/r
cd /scratch/r && cargo add itoa && cargo fetch
"#,
    },
    GroupSmoke {
        id: "go",
        groups: &[EgressGroup::Go],
        script: r#"set -eux
export HOME=/scratch TMPDIR=/scratch GOPATH=/scratch/gopath GOCACHE=/scratch/gocache GOTOOLCHAIN=local
case "$(uname -m)" in aarch64) a=arm64 ;; x86_64) a=amd64 ;; *) exit 2 ;; esac
v=$(curl -sSf 'https://go.dev/VERSION?m=text' | head -n 1)
curl -sSfL "https://go.dev/dl/$v.linux-$a.tar.gz" -o /scratch/go.tgz
tar -C /scratch -xzf /scratch/go.tgz
export PATH=/scratch/go/bin:$PATH
mkdir -p /scratch/g && cd /scratch/g && go mod init example.com/g && go get golang.org/x/text@latest
"#,
    },
    GroupSmoke {
        id: "github_api",
        groups: &[EgressGroup::GithubApi],
        script: r#"set -eux
curl -sSf https://api.github.com/repos/octocat/Hello-World -o /scratch/repo.json
"#,
    },
    GroupSmoke {
        id: "github_downloads",
        groups: &[EgressGroup::GithubDownloads],
        script: r#"set -eux
curl -sSfL https://codeload.github.com/octocat/Hello-World/tar.gz/refs/heads/master -o /scratch/a.tgz
curl -sSfL https://raw.githubusercontent.com/octocat/Hello-World/master/README -o /scratch/README
curl -sSfL https://github.com/BurntSushi/ripgrep/releases/download/14.1.1/ripgrep-14.1.1-x86_64-unknown-linux-musl.tar.gz.sha256 -o /scratch/rg.sha256
"#,
    },
];

/// The smoke cases `PROXENOS_EGRESS_GROUP_SMOKE` selects: a comma-separated
/// list of case ids, or `all`. Unset or empty: none.
fn selected_group_smokes() -> Vec<&'static GroupSmoke> {
    let Ok(sel) = std::env::var("PROXENOS_EGRESS_GROUP_SMOKE") else {
        return vec![];
    };
    let ids: Vec<&str> = sel
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    GROUP_SMOKES
        .iter()
        .filter(|c| ids.contains(&"all") || ids.contains(&c.id))
        .collect()
}

/// The egress-group smoke tests: per selected case, an AVF sandbox whose
/// policy is exactly the case's groups installs a toolchain and a package from
/// the real internet. It asserts the install succeeded and nothing outside
/// the policy was admitted, and prints one `EGRESS-SMOKE` line per case with
/// the hosts allowed, denied, and never contacted — the measurement each
/// group's host list is held to. Opt-in twice over: the live AVF gate and
/// `PROXENOS_EGRESS_GROUP_SMOKE` (it downloads hundreds of MB). Run:
///   PROXENOS_LIVE_AVF_TESTS=1 PROXENOS_EGRESS_GROUP_SMOKE=all cargo nextest run \
///     -p proxenos-daemon -E 'test(live_macos_egress_group_smoke)' --no-capture
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_egress_group_smoke() -> Result<()> {
    let _serial = serial_guard().await;
    let cases = selected_group_smokes();
    if cases.is_empty() {
        eprintln!(
            "skipping live_macos_egress_group_smoke: set PROXENOS_EGRESS_GROUP_SMOKE to case \
             ids or `all`"
        );
        return Ok(());
    }
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_egress_group_smoke: {reason}");
        return Ok(());
    }

    let mut d = LiveDaemon::spawn().await?;
    open_session(&mut d).await?;
    let caps = list_capabilities(&mut d, "session").await?;
    let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;

    let mut runs = Vec::new();
    let mut exec_failed = Vec::new();
    for case in &cases {
        let mut dests = Vec::new();
        for d in case.groups.iter().flat_map(|g| g.destinations()) {
            if !dests.contains(&d) {
                dests.push(d);
            }
        }
        let policy = NetworkPolicy::new(dests, false, false, None)?;
        let policy_proto = proxenos_capabilities::network_policy_to_proto(&policy);
        let np_cap = issue_network_policy(&mut d, policy.clone(), case.id).await?;
        let spec = sbx::SandboxSpecProto {
            kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
            limits: Some(sbx::ResourceLimitsProto {
                memory_bytes: 6 << 30,
                cpu_millicores: 2000,
                pids_max: 512,
                wall_time_ms: 40 * 60 * 1000,
                wasm_fuel: 0,
                wasm_epoch_deadline_ms: 0,
            }),
            mounts: vec![tmpfs_mount("/scratch", 4 << 30)],
            env: vec![],
            networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
            wasm_module_id: String::new(),
            wasi_features: None,
            label: format!("egress-group smoke {}", case.id),
            recipe_content_hash: String::new(),
            recipe_id: String::new(),
            name_hint: format!("egress-smoke-{}", case.id.replace('_', "-")),
            policy: Some(policy_proto),
        }
        .encode_to_vec();
        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap, &np_cap).await {
            Ok(c) => c,
            // Only the FIRST create can mean "this host cannot run AVF": once a
            // case has run, a skip would discard its result unasserted.
            Err(e) if runs.is_empty() => {
                eprintln!(
                    "skipping live_macos_egress_group_smoke: SandboxCreate failed (proxd \
                     unsigned, empty embedded macOS guest image, or not Apple Silicon): {e}"
                );
                return Ok(());
            }
            Err(e) => return Err(e.context(format!("SandboxCreate for case {}", case.id))),
        };
        // Every exit path destroys the VM: the exec half runs to its result,
        // the destroy runs whatever that was, and an exec error is recorded
        // for the case (the cases already run still report) instead of
        // returning past the destroy.
        let outcome: Result<sbx::ExecutionReportProto> = async {
            let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
            let exec_grant = CapabilityGrant::SandboxExec {
                sandbox_patterns: vec![summary.name.clone()],
            };
            let exec_cap = issue_capability(&mut d, &encode_grant(&exec_grant), case.id).await?;
            let mut cmd = sh_cmd(case.script);
            cmd.wall_time_ms = 30 * 60 * 1000;
            sandbox_exec_when_ready(&mut d, &created.sandbox_id, &cmd, &exec_cap).await
        }
        .await;
        let destroyed = sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await;
        match outcome {
            Ok(report) => runs.push((*case, policy, created.sandbox_id, report)),
            Err(e) => {
                eprintln!("EGRESS-SMOKE case={} exec error: {e:#}", case.id);
                exec_failed.push(case.id);
            }
        }
        destroyed.with_context(|| format!("destroying case {}'s sandbox", case.id))?;
    }

    let (store, _audit) = d.shutdown_and_open_audit().await?;
    let mut failed = Vec::new();
    for (case, policy, sandbox_id, report) in &runs {
        let rows = sqlx::query(
            "SELECT DISTINCT destination_host, destination_port, decision \
             FROM network_connections WHERE sandbox_id = ?",
        )
        .bind(sandbox_id)
        .fetch_all(store.pool())
        .await?;
        let mut allowed = std::collections::BTreeSet::new();
        let mut denied = std::collections::BTreeSet::new();
        for r in &rows {
            let host: String = sqlx::Row::get(r, "destination_host");
            let port: i64 = sqlx::Row::get(r, "destination_port");
            let decision: String = sqlx::Row::get(r, "decision");
            let port = u16::try_from(port)?;
            if decision == "allowed" {
                assert!(
                    policy.permits(&host, port, Protocol::Https),
                    "{}: {host}:{port} was admitted outside the policy",
                    case.id
                );
                allowed.insert(host);
            } else {
                denied.insert(format!("{host}:{port}"));
            }
        }
        let unused: Vec<String> = policy
            .allowed_destinations
            .iter()
            .filter_map(|d| match &d.host_pattern {
                DnsHostPattern::Exact(h) if !allowed.contains(h) => Some(h.clone()),
                _ => None,
            })
            .collect();
        eprintln!(
            "EGRESS-SMOKE case={} exit={} allowed={allowed:?} denied={denied:?} unused={unused:?}",
            case.id, report.exit_code
        );
        if report.exit_code != 0 {
            eprintln!(
                "EGRESS-SMOKE case={} stdout={}B stderr tail:\n{}",
                case.id,
                report.stdout.len(),
                String::from_utf8_lossy(&report.stderr)
                    .lines()
                    .rev()
                    .take(40)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            eprintln!(
                "EGRESS-SMOKE case={} stdout tail:\n{}",
                case.id,
                String::from_utf8_lossy(&report.stdout)
                    .lines()
                    .rev()
                    .take(20)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            failed.push(case.id);
        }
        // The measurement the group's host list is held to: the install
        // needed no host outside the group, and every group host was used.
        if !denied.is_empty() || !unused.is_empty() {
            failed.push(case.id);
        }
    }
    store.close().await;
    assert!(
        failed.is_empty() && exec_failed.is_empty(),
        "egress-group smoke failed: {failed:?} (install failed, a host denied or a group host \
         unused); exec errors: {exec_failed:?}"
    );
    Ok(())
}

// =============================================================================
// Guest init (T7 batch b): PID 1 reaps adopted orphans (future/0192) and
// applies the spec's pids_max around every exec (future/0195).
// =============================================================================

/// An exec of `argv` with no shell, so the probe itself forks nothing: it is
/// what must still start while a process tree holds the pids limit.
fn argv_cmd(argv: &[&str]) -> sbx::ExecCommandProto {
    sbx::ExecCommandProto {
        argv: argv.iter().map(|a| (*a).into()).collect(),
        ..sh_cmd("")
    }
}

/// One AVF guest, three facts:
/// - an orphan (a background child whose parent exited) is collected by
///   PID 1, so its `/proc` entry goes away instead of staying a zombie;
/// - the spec's `pids_max` reaches the guest: an exec's fork past it fails
///   (the pids controller's `max` event counts the refusals), and a new
///   exec still starts while the tree holds the limit;
/// - once the tree is killed and reaped, the slots come back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_guest_init_reaps_orphans_and_bounds_exec_pids() -> Result<()> {
    const TEST: &str = "live_macos_guest_init_reaps_orphans_and_bounds_exec_pids";
    const PIDS_MAX: u32 = 32;
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping {TEST}: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![],
        vec![],
        sbx::ResourceLimitsProto {
            pids_max: PIDS_MAX,
            ..minimal_limits()
        },
        "live-macos-guest-init",
        TEST,
    )
    .await?
    else {
        return Ok(());
    };

    // future/0192: the orphan outlives its parent by a second, then exits.
    let spawn = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &sh_cmd("sleep 1 </dev/null >/dev/null 2>&1 & echo $!"),
        &exec_cap,
    )
    .await?;
    let orphan = String::from_utf8_lossy(&spawn.stdout).trim().to_string();
    assert!(
        orphan.parse::<u32>().is_ok(),
        "the orphan's pid: {orphan:?}"
    );
    let probe = sandbox_exec(
        &mut d,
        &sandbox_id,
        &sh_cmd(&format!(
            "sleep 4; if [ -e /proc/{orphan} ]; then echo \"PRESENT $(cut -d' ' -f3 /proc/{orphan}/stat)\"; else echo GONE; fi"
        )),
        &exec_cap,
    )
    .await?;
    assert_eq!(
        String::from_utf8_lossy(&probe.stdout).trim(),
        "GONE",
        "orphan {orphan} must be reaped by PID 1 (a zombie keeps /proc/<pid> in state Z)"
    );

    // future/0195: the cgroup exists with the spec's limit, and this exec
    // is in it.
    let cg = sandbox_exec(
        &mut d,
        &sandbox_id,
        &sh_cmd("cat /sys/fs/cgroup/proxenos-exec/pids.max; cat /proc/self/cgroup"),
        &exec_cap,
    )
    .await?;
    let cg_out = String::from_utf8_lossy(&cg.stdout).into_owned();
    assert!(
        cg_out.starts_with(&format!("{PIDS_MAX}\n")) && cg_out.contains("0::/proxenos-exec"),
        "want pids.max = {PIDS_MAX} and the exec in /proxenos-exec: {cg_out:?}; stderr: {}",
        String::from_utf8_lossy(&cg.stderr)
    );

    // The memory ceiling rides the same cgroup: guest RAM less the reserve
    // the kernel and PID 1 keep (256 MiB, or an eighth under 2 GiB), so a
    // runaway is OOM-killed inside it instead of freezing the guest. The
    // kernel keeps memory.max in whole pages.
    let mem = sandbox_exec(
        &mut d,
        &sandbox_id,
        &sh_cmd(
            "read m < /sys/fs/cgroup/proxenos-exec/memory.max; \
             t=$(sed -n 's/^MemTotal: *\\([0-9]*\\) kB$/\\1/p' /proc/meminfo); \
             r=268435456; [ $(( t * 128 )) -lt $r ] && r=$(( t * 128 )); \
             echo \"$m $(( (t * 1024 - r) / 4096 * 4096 ))\"",
        ),
        &exec_cap,
    )
    .await?;
    let mem_out = String::from_utf8_lossy(&mem.stdout).trim().to_string();
    let mut pair = mem_out.split_whitespace();
    assert!(
        matches!((pair.next(), pair.next()), (Some(a), Some(b)) if a == b),
        "want memory.max = MemTotal - reserve, got {mem_out:?}; stderr {}",
        String::from_utf8_lossy(&mem.stderr)
    );

    // Fork past the limit: dash gives up at the first refused fork. The
    // held sleeps keep the tree at the limit after this exec returns.
    let bomb = sandbox_exec(
        &mut d,
        &sandbox_id,
        &sh_cmd(
            "i=0; while [ $i -lt 200 ]; do i=$((i+1)); sleep 60 </dev/null >/dev/null 2>&1 & done",
        ),
        &exec_cap,
    )
    .await?;
    let bomb_err = String::from_utf8_lossy(&bomb.stderr).into_owned();
    assert!(
        bomb.exit_code != 0 && bomb_err.contains("fork"),
        "a fork past pids.max must fail; exit {} stderr {bomb_err:?}",
        bomb.exit_code
    );

    // A new exec still starts while the tree holds the limit (PID 1 forks
    // outside the cgroup; joining it may exceed the limit, forking inside
    // may not), and the controller recorded the refusals.
    let held = sandbox_exec(
        &mut d,
        &sandbox_id,
        &argv_cmd(&[
            "/bin/cat",
            "/sys/fs/cgroup/proxenos-exec/pids.events",
            "/sys/fs/cgroup/proxenos-exec/pids.current",
        ]),
        &exec_cap,
    )
    .await?;
    let held_out = String::from_utf8_lossy(&held.stdout).into_owned();
    eprintln!("{TEST}: while held: {held_out:?}");
    assert_eq!(
        held.exit_code, 0,
        "an exec must start while the limit is held: {held:?}"
    );
    let refusals: u64 = held_out
        .lines()
        .find_map(|l| l.strip_prefix("max "))
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0);
    assert!(
        refusals > 0,
        "pids.events must count the refused forks: {held_out:?}"
    );

    // Kill the tree (a shell builtin: no fork) and let PID 1 reap it; the
    // slots come back.
    let kill = sandbox_exec(&mut d, &sandbox_id, &sh_cmd("kill -9 -1"), &exec_cap).await?;
    assert_eq!(kill.exit_code, 0, "kill -9 -1: {kill:?}");
    // The killed tasks exit and PID 1 collects them; until then their
    // slots are still charged. Poll with a fork-free exec: back to 1 (the
    // poll itself) within the bound.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut current = String::new();
    while tokio::time::Instant::now() < deadline {
        let r = sandbox_exec(
            &mut d,
            &sandbox_id,
            &argv_cmd(&["/bin/cat", "/sys/fs/cgroup/proxenos-exec/pids.current"]),
            &exec_cap,
        )
        .await?;
        current = String::from_utf8_lossy(&r.stdout).trim().to_string();
        if current == "1" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(
        current, "1",
        "the killed tree must be reaped and its slots released"
    );
    let after = sandbox_exec(
        &mut d,
        &sandbox_id,
        &sh_cmd("for i in 1 2 3 4 5 6 7 8; do sleep 0 & done; wait; echo forked-ok"),
        &exec_cap,
    )
    .await?;
    assert_eq!(
        String::from_utf8_lossy(&after.stdout).trim(),
        "forked-ok",
        "forks succeed again once the tree is reaped; stderr {}",
        String::from_utf8_lossy(&after.stderr)
    );

    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

/// future/0195: a recipe without `pids_max` still gets the exec cgroup's
/// memory ceiling on the macOS guest (a runaway cannot freeze it), with no
/// task limit.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_guest_without_pids_max_still_caps_exec_memory() -> Result<()> {
    const TEST: &str = "live_macos_guest_without_pids_max_still_caps_exec_memory";
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping {TEST}: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![],
        vec![],
        sbx::ResourceLimitsProto {
            pids_max: 0,
            ..minimal_limits()
        },
        "live-macos-no-pids",
        TEST,
    )
    .await?
    else {
        return Ok(());
    };
    let r = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &sh_cmd(
            "p=none; [ -e /sys/fs/cgroup/proxenos-exec/pids.max ] && read p < /sys/fs/cgroup/proxenos-exec/pids.max; \
             read m < /sys/fs/cgroup/proxenos-exec/memory.max; \
             t=$(sed -n 's/^MemTotal: *\\([0-9]*\\) kB$/\\1/p' /proc/meminfo); \
             r=268435456; [ $(( t * 128 )) -lt $r ] && r=$(( t * 128 )); \
             echo \"$p $m $(( (t * 1024 - r) / 4096 * 4096 ))\"; grep -c proxenos-exec /proc/self/cgroup",
        ),
        &exec_cap,
    )
    .await?;
    let o = String::from_utf8_lossy(&r.stdout).into_owned();
    let mut lines = o.lines();
    let first: Vec<&str> = lines.next().unwrap_or("").split_whitespace().collect();
    assert!(
        first.len() == 3
            && (first[0] == "none" || first[0] == "max")
            && first[1] == first[2]
            && lines.next() == Some("1"),
        "want no task limit, memory.max = MemTotal - reserve, the exec in the cgroup; got {o:?} \
         stderr {}",
        String::from_utf8_lossy(&r.stderr)
    );
    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

/// owed/release-readiness/t13/03 end to end on a real daemon: the shipped
/// CLI's sync exec (`sleep 120`, no wall time) is killed mid-run, and its
/// session closes within seconds (`common::assert_killed_cli_closes_its_session`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_killed_cli_closes_its_session() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_killed_cli_closes_its_session: {reason}");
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
        "live-macos-dead-cli",
        "live_macos_killed_cli_closes_its_session",
    )
    .await?
    else {
        return Ok(());
    };
    // The control channel is up before the CLI's exec (a VM boots first).
    sandbox_exec_when_ready(&mut d, &sandbox_id, &sh_check("true"), &exec_cap).await?;
    assert_killed_cli_closes_its_session(&mut d, &sandbox_id, "AVF").await
}
