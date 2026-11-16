// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! End-to-end test: spawn `proxd` as a subprocess, drive a
//! full session lifecycle over the real Unix-socket transport, send
//! `SIGTERM`, and re-verify the audit chain in the post-shutdown state
//! directory.
//!
//! This is the only test in the workspace that exercises the daemon as a
//! whole process — signal delivery, accept loop, drain, and pool-close
//! ordering all run end-to-end. The in-process happy/sad paths
//! (unauthenticated first frame, second `OpenSession`, missing body,
//! shutdown→unavailable) are already covered by
//! `proxenos-kernel/tests/handshake.rs`; duplicating them via
//! subprocess would only race over the per-UID default socket path.

use anyhow::{Context, Result, anyhow};
use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_ipc::Connection;
use proxenos_proto::ipc as proto;
use proxenos_store::Store;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::{Child, Command};
use tokio::time::Instant;

#[tokio::test]
async fn full_session_lifecycle_and_clean_shutdown() -> Result<()> {
    let (_state_parent, state_dir) = crate::isolated::state_tempdir().context("create tempdir")?;
    let daemon_bin = env!("CARGO_BIN_EXE_proxd");
    crate::common::link_shared_firecracker_guest(state_dir.path())?;

    // --backend memory so the test never touches the OS keychain /
    // Secret Service: this test exercises the session lifecycle, not
    // the credential backend, and the memory backend's startup doctor
    // probe is a no-op (a put/get/delete on a fresh in-memory map). On a
    // headless host the default keyring backend's probe would fail and
    // the daemon would exit before writing its discovery file.
    let mut child = Command::new(daemon_bin)
        .arg("--state-dir")
        .arg(state_dir.path())
        .arg("--log-level")
        .arg("info")
        .arg("--backend")
        .arg("memory")
        // Socket isolation: `default_socket_path` resolves XDG_RUNTIME_DIR
        // BEFORE TMPDIR, so both must point at the per-test state dir or the
        // test daemon shares (and on exit deletes) the per-uid socket of a live
        // dev daemon / a concurrent test daemon. See tests/common/mod.rs.
        .env("TMPDIR", state_dir.path())
        .env("XDG_RUNTIME_DIR", state_dir.path())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .context("spawn proxd")?;
    let pid = child.id().context("daemon child has no pid")?;

    // The whole test is wrapped in a result so the kill-on-drop guard
    // below can clean up even if an assertion panics or returns Err.
    let outcome = run_lifecycle(state_dir.path(), &mut child, pid).await;

    if outcome.is_err() {
        // Best-effort kill so a failing test doesn't leave a runaway daemon.
        let _ = std::process::Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
    }
    outcome
}

async fn run_lifecycle(state_dir: &Path, child: &mut Child, pid: u32) -> Result<()> {
    // 1. Wait for the discovery file (≤30 s, parity with the live-suite
    //    harness: a fresh state dir's first start unpacks the embedded
    //    guest image — >5s on macOS since the image gained Node at
    //    v1.0/4.4).
    let discovery = state_dir.join("socket-path");
    let socket_path = wait_for_discovery_file(&discovery, Duration::from_secs(30)).await?;

    // 2. Walk the lifecycle.
    let mut conn = Connection::connect(&socket_path)
        .await
        .with_context(|| format!("connect to {}", socket_path.display()))?;

    let open_resp = send_open_session(&mut conn, 1).await?;
    assert!(!open_resp.session_id.is_empty(), "session_id empty");
    assert!(!open_resp.user_id.is_empty(), "user_id empty");
    assert!(!open_resp.user_handle.is_empty(), "user_handle empty");
    assert_eq!(open_resp.bindings.len(), 1, "expected one role binding");
    assert_eq!(open_resp.bindings[0].role_id, "owner");
    // opening a session as `owner` instantiates the session-bound
    // templates: SystemMetadata + CapabilityIssue + TaskManage +
    // CredentialManage + SandboxLifecycle + PoolManage + RecipeManage
    // = 7. The owner.SystemMetadata.task template is task-bound and not
    // instantiated at session-open time.
    assert_eq!(
        open_resp.capabilities_issued, 7,
        "expected 7 session-bound caps for owner; got {}",
        open_resp.capabilities_issued
    );

    let ping = send_ping(&mut conn, 2).await?;
    assert_eq!(ping.daemon_version, env!("CARGO_PKG_VERSION"));

    let ident = send_get_identity(&mut conn, 3).await?;
    assert_eq!(ident.session_id, open_resp.session_id);
    assert_eq!(ident.user_id, open_resp.user_id);
    assert_eq!(ident.user_handle, open_resp.user_handle);

    let audit = send_query_audit(&mut conn, 4, None, 100, "").await?;
    let kinds: Vec<&str> = audit
        .entries
        .iter()
        .map(|e| e.event_kind.as_str())
        .collect();
    assert!(kinds.contains(&"genesis"), "missing genesis: {kinds:?}");
    assert!(
        kinds.contains(&"user.created"),
        "missing user.created: {kinds:?}"
    );
    assert!(
        kinds.contains(&"session.opened"),
        "missing session.opened: {kinds:?}"
    );
    // Each instantiated session-bound capability emits its own
    // capability.issued audit entry. Owner gets 7 session-bound caps
    // at session open (SystemMetadata, CapabilityIssue, TaskManage,
    // CredentialManage, SandboxLifecycle, PoolManage, RecipeManage).
    let issued_count = kinds.iter().filter(|k| **k == "capability.issued").count();
    assert_eq!(
        issued_count, 7,
        "expected 7 capability.issued entries for owner session; got {issued_count} in {kinds:?}"
    );
    // Phase 2.7: QueryAudit now requires SystemMetadata, so the call
    // we just made emitted exactly one capability.checked audit
    // entry (the daemon appends it before returning the rows, so
    // it's visible in this very response).
    let checked_count = kinds.iter().filter(|k| **k == "capability.checked").count();
    assert_eq!(
        checked_count, 1,
        "expected 1 capability.checked from QueryAudit; got {checked_count} in {kinds:?}"
    );

    let _close = send_close_session(&mut conn, 5).await?;
    drop(conn);

    // 3. SIGTERM and wait for clean exit.
    let kill_status = std::process::Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .context("invoke kill -TERM")?;
    assert!(kill_status.success(), "kill -TERM failed: {kill_status:?}");

    let exit = tokio::time::timeout(Duration::from_secs(10), child.wait())
        .await
        .context("daemon did not exit within 10 s")?
        .context("await daemon exit")?;
    assert!(exit.success(), "daemon exited non-zero: {exit:?}");

    // 4. Re-open the store and verify the audit chain post-shutdown.
    let store = Store::open(state_dir)
        .await
        .context("re-open store after shutdown")?;
    let audit_log = SqliteAuditLog::open(store.pool().clone())
        .await
        .context("open audit log post-shutdown")?;
    let chain = audit_log
        .verify_chain(false)
        .await
        .context("verify chain")?;
    assert!(
        chain.valid,
        "chain invalid at sequence {:?}",
        chain.first_invalid_sequence
    );
    assert!(
        chain.entries_checked >= 4,
        "expected ≥4 audit entries (genesis + user.created + \
         session.opened + session.closed), got {}",
        chain.entries_checked
    );
    // Phase 2 adds: 3 capability.issued, 3 capability.revoked (one per
    // session-bound cap revoked at session close). So the chain must
    // be at least 10 entries long when the session was driven through
    // a full lifecycle.
    assert!(
        chain.entries_checked >= 10,
        "expected ≥10 audit entries with Phase 2 capability lifecycle; got {}",
        chain.entries_checked
    );
    store.close().await;

    Ok(())
}

async fn wait_for_discovery_file(path: &Path, timeout: Duration) -> Result<PathBuf> {
    let deadline = Instant::now() + timeout;
    loop {
        if path.exists() {
            let raw = std::fs::read_to_string(path)
                .with_context(|| format!("read discovery file {}", path.display()))?;
            return Ok(PathBuf::from(raw.trim()));
        }
        if Instant::now() >= deadline {
            return Err(anyhow!(
                "discovery file {} did not appear within {timeout:?}",
                path.display()
            ));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn send_open_session(
    conn: &mut Connection,
    request_id: u64,
) -> Result<proto::OpenSessionResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::OpenSession(
            proto::OpenSessionRequest {
                client_name: "proxenos-e2e".into(),
                client_version: env!("CARGO_PKG_VERSION").into(),
                client_host: "test".into(),
            },
        )),
    };
    conn.send(&frame).await.context("send OpenSession")?;
    match recv_body(conn, request_id, "OpenSession").await? {
        proto::server_frame::Body::OpenSession(r) => Ok(r),
        other => Err(unexpected("OpenSession", other)),
    }
}

async fn send_ping(conn: &mut Connection, request_id: u64) -> Result<proto::PingResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::Ping(proto::PingRequest {})),
    };
    conn.send(&frame).await.context("send Ping")?;
    match recv_body(conn, request_id, "Ping").await? {
        proto::server_frame::Body::Ping(r) => Ok(r),
        other => Err(unexpected("Ping", other)),
    }
}

async fn send_get_identity(
    conn: &mut Connection,
    request_id: u64,
) -> Result<proto::GetIdentityResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::GetIdentity(
            proto::GetIdentityRequest {},
        )),
    };
    conn.send(&frame).await.context("send GetIdentity")?;
    match recv_body(conn, request_id, "GetIdentity").await? {
        proto::server_frame::Body::GetIdentity(r) => Ok(r),
        other => Err(unexpected("GetIdentity", other)),
    }
}

async fn send_query_audit(
    conn: &mut Connection,
    request_id: u64,
    since: Option<u64>,
    limit: u32,
    kind: &str,
) -> Result<proto::QueryAuditLogResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::QueryAudit(
            proto::QueryAuditLogRequest {
                since_sequence: since,
                limit,
                event_kind_filter: kind.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send QueryAudit")?;
    match recv_body(conn, request_id, "QueryAudit").await? {
        proto::server_frame::Body::QueryAudit(r) => Ok(r),
        other => Err(unexpected("QueryAudit", other)),
    }
}

async fn send_close_session(
    conn: &mut Connection,
    request_id: u64,
) -> Result<proto::CloseSessionResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::CloseSession(
            proto::CloseSessionRequest {},
        )),
    };
    conn.send(&frame).await.context("send CloseSession")?;
    match recv_body(conn, request_id, "CloseSession").await? {
        proto::server_frame::Body::CloseSession(r) => Ok(r),
        other => Err(unexpected("CloseSession", other)),
    }
}

async fn recv_body(
    conn: &mut Connection,
    expected_request_id: u64,
    ctx: &str,
) -> Result<proto::server_frame::Body> {
    let frame: proto::ServerFrame = conn
        .recv()
        .await
        .with_context(|| format!("recv response to {ctx}"))?
        .ok_or_else(|| anyhow!("daemon closed connection while awaiting {ctx}"))?;
    if frame.request_id != expected_request_id {
        return Err(anyhow!(
            "{ctx}: request_id mismatch: expected {expected_request_id}, got {}",
            frame.request_id
        ));
    }
    let body = frame
        .body
        .ok_or_else(|| anyhow!("{ctx}: server frame had no body"))?;
    if let proto::server_frame::Body::Error(e) = &body {
        return Err(anyhow!(
            "{ctx}: daemon error code={} message={}",
            e.code,
            e.message
        ));
    }
    Ok(body)
}

fn unexpected(expected: &str, body: proto::server_frame::Body) -> anyhow::Error {
    anyhow!("expected {expected} response, got {body:?}")
}
