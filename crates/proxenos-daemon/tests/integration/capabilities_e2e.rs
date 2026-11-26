// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Phase 2 end-to-end test: walk the full capability lifecycle through
//! the IPC wire protocol against a real `proxd` subprocess,
//! plus a multi-user isolation check that pre-seeds a second user
//! directly via the store and confirms the calling session cannot see
//! or touch the other user's capabilities.

use anyhow::{Context, Result, anyhow};
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{CapabilityGrant, PathGlob, encode_grant, grant_kind_str};
use proxenos_ipc::Connection;
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use proxenos_store::Store;
use proxenos_types::CapabilityId;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Pool, Sqlite};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::process::{Child, Command};
use tokio::time::Instant;
use uuid::Uuid;

#[tokio::test]
async fn capability_lifecycle_through_ipc() -> Result<()> {
    let (_state_parent, state_dir) = crate::isolated::state_tempdir().context("create tempdir")?;

    // Spawn the daemon first; it auto-creates the OS user (user A) on
    // first connection. We pre-seed user B via a side-channel sqlx
    // connection AFTER the daemon is up — going through Store::open
    // again would deadlock on daemon.lock.
    // --backend memory so the test never touches the OS keychain /
    // Secret Service: this test exercises the capability lifecycle, not
    // the credential backend, and the memory backend's startup doctor
    // probe is a no-op (a put/get/delete on a fresh in-memory map). On a
    // headless host the default keyring backend's probe would fail and
    // the daemon would exit before writing its discovery file.
    let daemon_bin = env!("CARGO_BIN_EXE_proxd");
    crate::common::link_shared_firecracker_guest(state_dir.path())?;
    let mut child = Command::new(daemon_bin)
        .arg("--state-dir")
        .arg(state_dir.path())
        .arg("--log-level")
        .arg("info")
        .arg("--backend")
        .arg("memory")
        // Socket isolation (TMPDIR + the higher-precedence XDG_RUNTIME_DIR)
        // — see tests/common/mod.rs.
        .env("TMPDIR", state_dir.path())
        .env("XDG_RUNTIME_DIR", state_dir.path())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .context("spawn proxd")?;
    let pid = child.id().context("daemon child has no pid")?;

    let outcome = run_lifecycle(state_dir.path(), &mut child, pid).await;

    if outcome.is_err() {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
    }
    outcome
}

async fn run_lifecycle(state_dir: &Path, child: &mut Child, pid: u32) -> Result<()> {
    // Wait for the discovery file. The 4.5d/4.5e daemon unpacks the
    // embedded macOS guest image (~65MB compressed → ~196MB extracted)
    // at startup on macOS hosts, which can take 5-10s on a fresh
    // state_dir. The Linux base-image unpack is similar in magnitude.
    // 30s is generous headroom; the bottleneck is the test machine's
    // disk write speed, not anything in the daemon's hot path.
    let discovery = state_dir.join("socket-path");
    let socket_path = wait_for_discovery_file(&discovery, Duration::from_secs(30)).await?;

    let mut conn = Connection::connect(&socket_path)
        .await
        .with_context(|| format!("connect to {}", socket_path.display()))?;

    // ---- Open session (auto-creates user A on first connection) ----
    let open_resp = send_open_session(&mut conn, 1).await?;
    assert_eq!(open_resp.bindings[0].role_id, "owner");
    // owner gets SystemMetadata + CapabilityIssue + TaskManage +
    // CredentialManage + SandboxLifecycle + PoolManage + RecipeManage on
    // session open (task-bound SystemMetadata is not instantiated at
    // session time).
    assert_eq!(open_resp.capabilities_issued, 7);

    // ---- Pre-seed user B + cap directly via SQLite (side-channel,
    //      bypassing daemon.lock). Done after the daemon is up so the
    //      identity store doesn't refuse to auto-create A. ----
    let user_b_cap_id = pre_seed_user_b(state_dir).await?;

    // ---- ListCapabilities (session scope) ----
    let list = send_list(&mut conn, 2, "session").await?;
    // 7 session-bound caps for owner (SystemMetadata, CapabilityIssue,
    // TaskManage, CredentialManage, SandboxLifecycle, PoolManage,
    // RecipeManage).
    assert_eq!(list.capabilities.len(), 7);
    let session_kinds: Vec<&str> = list
        .capabilities
        .iter()
        .map(|c| c.grant_kind.as_str())
        .collect();
    assert!(
        session_kinds.contains(&grant_kind_str(&CapabilityGrant::SystemMetadata)),
        "session caps missing SystemMetadata: {session_kinds:?}"
    );

    // ---- ListCapabilities (user scope) — must NOT include user B's cap ----
    let user_list = send_list(&mut conn, 3, "user").await?;
    let user_ids: Vec<&str> = user_list
        .capabilities
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert!(
        !user_ids.contains(&user_b_cap_id.0.to_string().as_str()),
        "user B's capability leaked into A's list: {user_ids:?}"
    );

    // ---- Get on user B's cap → not_found (multi-user isolation) ----
    let err = send_get(&mut conn, 4, &user_b_cap_id.0.to_string())
        .await
        .expect_err("expected not_found for user B's cap");
    assert!(
        format!("{err}").contains("not_found"),
        "expected not_found, got: {err}"
    );

    // ---- Revoke on user B's cap → not_found ----
    let err = send_revoke(&mut conn, 5, &user_b_cap_id.0.to_string(), "attempt")
        .await
        .expect_err("expected not_found when revoking user B's cap");
    assert!(format!("{err}").contains("not_found"));

    // ---- QueryAudit succeeds while SystemMetadata is held ----
    let _audit_before = send_query_audit(&mut conn, 6).await?;

    // ---- Find SystemMetadata cap, revoke it ----
    let sysmeta = list
        .capabilities
        .iter()
        .find(|c| c.grant_kind == grant_kind_str(&CapabilityGrant::SystemMetadata))
        .expect("SystemMetadata cap present");
    let revoke_resp = send_revoke(&mut conn, 7, &sysmeta.id, "test_revoke").await?;
    assert_eq!(revoke_resp.cascade_count, 1);

    // ---- QueryAudit now fails permission_denied ----
    let err = send_query_audit(&mut conn, 8)
        .await
        .expect_err("expected permission_denied after revoking SystemMetadata");
    assert!(
        format!("{err}").contains("permission_denied"),
        "expected permission_denied, got: {err}"
    );

    // ---- Issue FilesystemRead{["/tmp/**"]} via IPC ----
    let parent_grant = CapabilityGrant::FilesystemRead {
        paths: vec![PathGlob::new("/tmp/**").unwrap()],
    };
    let parent_resp = send_issue(
        &mut conn,
        9,
        &encode_grant(&parent_grant),
        "session",
        "fs-read-tmp",
    )
    .await?;

    // ---- Attenuate down to ["/tmp/foo/x"] — succeeds ----
    let narrow_grant = CapabilityGrant::FilesystemRead {
        paths: vec![PathGlob::new("/tmp/foo/x").unwrap()],
    };
    let narrow_resp = send_attenuate(
        &mut conn,
        10,
        &parent_resp.capability_id,
        &encode_grant(&narrow_grant),
        "session",
        "fs-read-foo-x",
    )
    .await?;
    assert!(!narrow_resp.capability_id.is_empty());

    // ---- Attenuate widening — must fail bad_request (AttenuationOverreach) ----
    let widened_grant = CapabilityGrant::FilesystemRead {
        paths: vec![
            PathGlob::new("/tmp/**").unwrap(),
            PathGlob::new("/etc/**").unwrap(),
        ],
    };
    let err = send_attenuate(
        &mut conn,
        11,
        &parent_resp.capability_id,
        &encode_grant(&widened_grant),
        "session",
        "fs-read-widened",
    )
    .await
    .expect_err("expected attenuate-widening to fail");
    assert!(
        format!("{err}").contains("bad_request"),
        "expected bad_request for widened attenuate, got: {err}"
    );

    // ---- 3-level chain + cascade ----
    let root_grant = CapabilityGrant::FilesystemRead {
        paths: vec![PathGlob::new("/var/log/**").unwrap()],
    };
    let root_resp =
        send_issue(&mut conn, 12, &encode_grant(&root_grant), "session", "root").await?;
    let mid_grant = CapabilityGrant::FilesystemRead {
        paths: vec![PathGlob::new("/var/log/app/**").unwrap()],
    };
    let mid_resp = send_attenuate(
        &mut conn,
        13,
        &root_resp.capability_id,
        &encode_grant(&mid_grant),
        "session",
        "mid",
    )
    .await?;
    let leaf_grant = CapabilityGrant::FilesystemRead {
        paths: vec![PathGlob::new("/var/log/app/main.log").unwrap()],
    };
    let leaf_resp = send_attenuate(
        &mut conn,
        14,
        &mid_resp.capability_id,
        &encode_grant(&leaf_grant),
        "session",
        "leaf",
    )
    .await?;

    let cascade = send_revoke(&mut conn, 15, &root_resp.capability_id, "cascade-test").await?;
    assert_eq!(cascade.cascade_count, 3);

    // Confirm all three rows are revoked.
    for id in [
        &root_resp.capability_id,
        &mid_resp.capability_id,
        &leaf_resp.capability_id,
    ] {
        let summary = send_get(&mut conn, 16, id).await?;
        assert!(
            summary.summary.unwrap().revoked,
            "{id} should be marked revoked after cascade"
        );
    }

    // ---- Close + SIGTERM ----
    let _ = send_close_session(&mut conn, 17).await;
    drop(conn);
    let kill_status = std::process::Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .context("invoke kill -TERM")?;
    assert!(kill_status.success(), "kill -TERM failed");
    let exit = tokio::time::timeout(Duration::from_secs(10), child.wait())
        .await
        .context("daemon did not exit within 10 s")?
        .context("await daemon exit")?;
    assert!(exit.success(), "daemon exited non-zero");

    // ---- Re-open audit log post-shutdown and verify chain ----
    let store = Store::open(state_dir).await.context("re-open store")?;
    let audit_log = SqliteAuditLog::open(store.pool().clone())
        .await
        .context("open audit log post-shutdown")?;
    let chain = audit_log
        .verify_chain(false)
        .await
        .context("verify chain")?;
    assert!(
        chain.valid,
        "chain invalid at {:?}",
        chain.first_invalid_sequence
    );

    // Spot-check that the lifecycle audit kinds appear.
    let entries = audit_log.query(AuditQuery::default()).await?;
    let kinds: Vec<&str> = entries.iter().map(|e| e.event_kind.as_str()).collect();
    for required in &[
        "capability.issued",
        "capability.checked",
        "capability.denied",
        "capability.revoked",
    ] {
        assert!(
            kinds.contains(required),
            "missing {required} in audit kinds: {kinds:?}"
        );
    }

    // future/0156: the RevokeCapability door's row names the caller, the
    // owner it checked, and the session it came in on.
    let revoked = entries
        .iter()
        .find(|e| {
            e.event_kind == "capability.revoked"
                && audit_proto::CapabilityRevokedPayload::decode(e.payload.as_slice())
                    .is_ok_and(|p| p.capability_id == sysmeta.id && p.reason == "test_revoke")
        })
        .context("no capability.revoked row for the IPC revoke")?;
    assert_eq!(
        revoked.actor_user.map(|u| u.0.to_string()),
        Some(open_resp.user_id.clone()),
        "actor_user is the caller (the owner)"
    );
    assert_eq!(
        revoked.actor_session.map(|s| s.0.to_string()),
        Some(open_resp.session_id.clone()),
        "actor_session is the caller's session"
    );
    store.close().await;
    Ok(())
}

// =============================================================================
// Multi-user pre-seed
// =============================================================================

async fn pre_seed_user_b(state_dir: &Path) -> Result<CapabilityId> {
    // Open a side-channel SQLite pool that does NOT take the daemon
    // lockfile. The daemon is already running on this state-dir; we
    // just need a brief writer connection.
    let db_path = state_dir.join("state.db");
    let opts = SqliteConnectOptions::new()
        .filename(&db_path)
        .create_if_missing(false)
        .foreign_keys(true);
    let pool: Pool<Sqlite> = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .context("open side-channel sqlx pool")?;
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (OffsetDateTime::now_utc() + time::Duration::days(1))
        .format(&Rfc3339)
        .unwrap();

    let user_id = Uuid::new_v4();
    let auth_id = Uuid::new_v4();
    let session_id = Uuid::new_v4();
    let cap_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, ?, ?, 'active', ?, ?)",
    )
    .bind(user_id.to_string())
    .bind("user-b-fixture")
    .bind("User B (multi-user fixture)")
    .bind(&now)
    .bind(&now)
    .execute(&pool)
    .await?;

    // Use a UID string the OS user will not collide with.
    sqlx::query(
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?, ?, 'local_os', ?, ?)",
    )
    .bind(auth_id.to_string())
    .bind(user_id.to_string())
    .bind(r#"{"uid_or_sid":"99999999"}"#)
    .bind(&now)
    .execute(&pool)
    .await?;

    sqlx::query(
        "INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, \
            client_host, opened_at, expires_at) \
         VALUES (?, ?, ?, 'b-fixture', '0.0.0', 'localhost', ?, ?)",
    )
    .bind(session_id.to_string())
    .bind(user_id.to_string())
    .bind(auth_id.to_string())
    .bind(&now)
    .bind(&later)
    .execute(&pool)
    .await?;

    let grant = CapabilityGrant::SystemMetadata;
    let payload = encode_grant(&grant);
    let kind = grant_kind_str(&grant);
    sqlx::query(
        "INSERT INTO capabilities (\
            id, parent_id, grant_kind, grant_payload, owner_user, \
            bound_to_task, bound_to_session, issued_by_session, \
            issued_at, expires_at, revoked_at, revoke_reason, label) \
         VALUES (?, NULL, ?, ?, ?, NULL, ?, ?, ?, NULL, NULL, NULL, ?)",
    )
    .bind(cap_id.to_string())
    .bind(kind)
    .bind(payload)
    .bind(user_id.to_string())
    .bind(session_id.to_string())
    .bind(session_id.to_string())
    .bind(&now)
    .bind("user-b-system-metadata")
    .execute(&pool)
    .await?;
    pool.close().await;
    Ok(CapabilityId(cap_id))
}

// =============================================================================
// IPC helpers
// =============================================================================

async fn wait_for_discovery_file(path: &Path, timeout: Duration) -> Result<PathBuf> {
    let deadline = Instant::now() + timeout;
    loop {
        if path.exists() {
            let raw = std::fs::read_to_string(path)?;
            return Ok(PathBuf::from(raw.trim()));
        }
        if Instant::now() >= deadline {
            return Err(anyhow!("discovery file did not appear in {timeout:?}"));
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
                client_name: "cap-e2e".into(),
                client_version: env!("CARGO_PKG_VERSION").into(),
                client_host: "test".into(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "OpenSession").await? {
        proto::server_frame::Body::OpenSession(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_list(
    conn: &mut Connection,
    request_id: u64,
    scope: &str,
) -> Result<proto::ListCapabilitiesResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: scope.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "ListCapabilities").await? {
        proto::server_frame::Body::ListCapabilities(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_get(
    conn: &mut Connection,
    request_id: u64,
    cap_id: &str,
) -> Result<proto::GetCapabilityResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::GetCapability(
            proto::GetCapabilityRequest {
                capability_id: cap_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "GetCapability").await? {
        proto::server_frame::Body::GetCapability(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_issue(
    conn: &mut Connection,
    request_id: u64,
    grant_payload: &[u8],
    binding: &str,
    label: &str,
) -> Result<proto::IssueCapabilityResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::IssueCapability(
            proto::IssueCapabilityRequest {
                grant_payload: grant_payload.to_vec(),
                binding: binding.to_string(),
                expires_at: String::new(),
                label: label.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "IssueCapability").await? {
        proto::server_frame::Body::IssueCapability(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_attenuate(
    conn: &mut Connection,
    request_id: u64,
    parent_id: &str,
    child_grant_payload: &[u8],
    binding: &str,
    label: &str,
) -> Result<proto::AttenuateCapabilityResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::AttenuateCapability(
            proto::AttenuateCapabilityRequest {
                parent_id: parent_id.to_string(),
                child_grant_payload: child_grant_payload.to_vec(),
                binding: binding.to_string(),
                expires_at: String::new(),
                label: label.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "AttenuateCapability").await? {
        proto::server_frame::Body::AttenuateCapability(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_revoke(
    conn: &mut Connection,
    request_id: u64,
    cap_id: &str,
    reason: &str,
) -> Result<proto::RevokeCapabilityResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::RevokeCapability(
            proto::RevokeCapabilityRequest {
                capability_id: cap_id.to_string(),
                reason: reason.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "RevokeCapability").await? {
        proto::server_frame::Body::RevokeCapability(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_query_audit(
    conn: &mut Connection,
    request_id: u64,
) -> Result<proto::QueryAuditLogResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::QueryAudit(
            proto::QueryAuditLogRequest {
                since_sequence: None,
                limit: 100,
                event_kind_filter: String::new(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "QueryAudit").await? {
        proto::server_frame::Body::QueryAudit(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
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
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "CloseSession").await? {
        proto::server_frame::Body::CloseSession(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn recv_body(
    conn: &mut Connection,
    expected_request_id: u64,
    ctx: &str,
) -> Result<proto::server_frame::Body> {
    let frame: proto::ServerFrame = conn
        .recv()
        .await?
        .ok_or_else(|| anyhow!("daemon closed connection while awaiting {ctx}"))?;
    if frame.request_id != expected_request_id {
        return Err(anyhow!(
            "{ctx}: request_id mismatch: expected {expected_request_id}, got {}",
            frame.request_id
        ));
    }
    let body = frame.body.ok_or_else(|| anyhow!("{ctx}: empty body"))?;
    if let proto::server_frame::Body::Error(e) = &body {
        return Err(anyhow!(
            "{ctx}: daemon error code={} message={}",
            e.code,
            e.message
        ));
    }
    Ok(body)
}
