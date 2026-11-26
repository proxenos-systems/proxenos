// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Phase 3 end-to-end test: walk the full credential lifecycle
//! through the IPC wire protocol against a real `proxd`
//! subprocess, plus a multi-user isolation check that pre-seeds a
//! second user directly via the store and confirms the calling
//! session cannot see or touch the other user's credentials.
//!
//! Daemon is launched with `--backend memory` so the test never
//! touches the user's macOS Keychain. The
//! `PROXENOS_SKIP_BACKEND_DOCTOR` env var is set on the spawn so
//! the doctor probe doesn't synthesize a probe entry on a backend
//! that gets reset on every test run.
//!
//! Coverage gap acknowledged: this e2e doesn't exercise
//! `Broker::use_handle` directly because Phase 3 has no
//! `UseHandle` IPC RPC (Phase 5+ adds it as part of the syscall
//! layer) and the daemon's `--backend memory` lives in the
//! daemon's address space — the test process can't reach it
//! without a side-door. The `use_handle` semantics are covered
//! exhaustively in `proxenos-credentials/tests/broker_handles.rs`
//! (19 tests covering every error path including post-issuance
//! capability revocation and concurrent-use-count limits).

use anyhow::{Context, Result, anyhow};
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{CapabilityGrant, CredentialOperation, encode_grant};
use proxenos_credentials::operation_str;
use proxenos_ipc::Connection;
use proxenos_proto::ipc as proto;
use proxenos_store::Store;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Pool, Sqlite};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::process::{Child, Command};
use tokio::time::Instant;
use uuid::Uuid;

#[tokio::test]
async fn credential_lifecycle_through_ipc() -> Result<()> {
    let (_state_parent, state_dir) = crate::isolated::state_tempdir().context("create tempdir")?;

    // Spawn the daemon with --backend memory. PROXENOS_SKIP_BACKEND_DOCTOR
    // is left UNSET on purpose: the memory backend's doctor probe is a
    // no-op (a put/get/delete round-trip on a fresh in-memory map),
    // and we want to confirm the boot sequence runs through doctor +
    // reconcile cleanly.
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
    // 30s timeout: see capabilities_e2e.rs for the rationale —
    // the daemon unpacks the embedded base/guest image at startup
    // which can take 5-10s on a fresh state_dir.
    let discovery = state_dir.join("socket-path");
    let socket_path = wait_for_discovery_file(&discovery, Duration::from_secs(30)).await?;

    let mut conn = Connection::connect(&socket_path)
        .await
        .with_context(|| format!("connect to {}", socket_path.display()))?;

    // ---- Open session ---------------------------------------------------
    let open_resp = send_open_session(&mut conn, 1).await?;
    assert_eq!(open_resp.bindings[0].role_id, "owner");
    assert_eq!(
        open_resp.capabilities_issued, 7,
        "expected SystemMetadata + CapabilityIssue + TaskManage + CredentialManage + SandboxLifecycle + PoolManage + RecipeManage"
    );

    // ---- Find the CredentialManage cap -----------------------------------
    let caps = send_list_capabilities(&mut conn, 2, "session").await?;
    let cred_manage_cap_id = caps
        .capabilities
        .iter()
        .find(|c| c.grant_kind == "credential_manage")
        .map(|c| c.id.clone())
        .ok_or_else(|| anyhow!("session caps missing credential_manage: {caps:?}"))?;

    // ---- Enroll a fake API token -----------------------------------------
    let secret_bytes = b"ghp_test_credential_e2e_token".to_vec();
    let enroll = send_enroll_credential(
        &mut conn,
        3,
        "github",
        "api_key",
        "personal-test",
        &["repo".to_string(), "read:user".to_string()],
        &secret_bytes,
        "",
        &cred_manage_cap_id,
    )
    .await?;
    assert!(!enroll.credential_id.is_empty());
    let cred_id = enroll.credential_id.clone();

    // ---- list_credentials returns the row --------------------------------
    let listed = send_list_credentials(&mut conn, 4).await?;
    let labels: Vec<&str> = listed
        .credentials
        .iter()
        .map(|c| c.label.as_str())
        .collect();
    assert!(
        labels.contains(&"personal-test"),
        "list missing the new credential: {labels:?}"
    );
    assert!(
        listed.credentials.iter().all(|c| !c.revoked),
        "fresh credential should not be revoked"
    );

    // ---- get_credential_metadata round-trip ------------------------------
    let got = send_get_credential_metadata(&mut conn, 5, &cred_id).await?;
    let meta = got
        .metadata
        .ok_or_else(|| anyhow!("get returned no metadata"))?;
    assert_eq!(meta.id, cred_id);
    assert_eq!(meta.provider, "github");
    assert_eq!(meta.kind, "api_key");
    assert_eq!(meta.label, "personal-test");
    assert!(!meta.revoked);

    // ---- Issue a CredentialUse capability --------------------------------
    // CredentialUse is NOT template-seeded (per PRD). We issue it
    // explicitly here so the broker has a cap to authorize the
    // handle.
    let use_grant = CapabilityGrant::CredentialUse {
        credential_ids: vec![proxenos_types::CredentialId(
            Uuid::parse_str(&cred_id).context("parse cred_id as UUID")?,
        )],
        operations: vec![CredentialOperation::HttpAuthBearer],
    };
    let issued = send_issue_capability(
        &mut conn,
        6,
        &encode_grant(&use_grant),
        "session",
        "test-cred-use",
    )
    .await?;
    let cred_use_cap_id = issued.capability_id;

    // ---- Issue a handle --------------------------------------------------
    let handle = send_issue_handle(
        &mut conn,
        7,
        &cred_id,
        "",
        &[operation_str(&CredentialOperation::HttpAuthBearer)],
        60,
        5,
        &cred_use_cap_id,
    )
    .await?;
    assert!(!handle.handle_id.is_empty());
    let handle_id = handle.handle_id.clone();

    // ---- Revoke the handle -----------------------------------------------
    send_revoke_handle(&mut conn, 8, &handle_id, "test-revoke").await?;

    // Re-revoking a revoked handle is a no-op (idempotent).
    send_revoke_handle(&mut conn, 9, &handle_id, "second-revoke").await?;

    // ---- Revoke the credential -------------------------------------------
    send_revoke_credential(&mut conn, 10, &cred_id, "test-revoke", &cred_manage_cap_id).await?;

    // After revocation, list_credentials excludes the row.
    let listed_post = send_list_credentials(&mut conn, 11).await?;
    assert!(
        listed_post
            .credentials
            .iter()
            .all(|c| c.label != "personal-test"),
        "revoked credential should not appear in active listing: {:?}",
        listed_post
            .credentials
            .iter()
            .map(|c| &c.label)
            .collect::<Vec<_>>()
    );

    // ---- Issuing a handle against the revoked credential fails -----------
    // The dispatch arm rejects with wire code "revoked".
    let err = send_issue_handle_expect_error(
        &mut conn,
        12,
        &cred_id,
        "",
        &[operation_str(&CredentialOperation::HttpAuthBearer)],
        60,
        0,
        &cred_use_cap_id,
    )
    .await?;
    assert_eq!(
        err.code, "revoked",
        "expected wire code 'revoked' for handle issue against revoked cred; got {err:?}"
    );

    // ---- Multi-user isolation pre-seed -----------------------------------
    let user_b_cred_id = pre_seed_user_b_credential(state_dir).await?;

    // User A's list does NOT include user B's credential.
    let listed_a = send_list_credentials(&mut conn, 13).await?;
    let listed_a_ids: HashSet<&str> = listed_a.credentials.iter().map(|c| c.id.as_str()).collect();
    assert!(
        !listed_a_ids.contains(user_b_cred_id.as_str()),
        "user A list leaked user B's credential: {listed_a_ids:?}"
    );

    // User A's get on B's id returns not_found (opacity rule).
    let err = send_get_credential_metadata_expect_error(&mut conn, 14, &user_b_cred_id).await?;
    assert_eq!(err.code, "not_found", "expected not_found; got {err:?}");

    // User A's revoke on B's id returns not_found too (no leak that the
    // row exists).
    let err = send_revoke_credential_expect_error(
        &mut conn,
        15,
        &user_b_cred_id,
        "x",
        &cred_manage_cap_id,
    )
    .await?;
    assert_eq!(err.code, "not_found", "expected not_found; got {err:?}");

    // ---- Close + SIGTERM -------------------------------------------------
    let _ = send_close_session(&mut conn, 16).await;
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

    // ---- Re-open audit log post-shutdown and verify chain ---------------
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

    // Spot-check that the Phase 3 audit kinds appear.
    let entries = audit_log.query(AuditQuery::default()).await?;
    let kinds: HashSet<&str> = entries.iter().map(|e| e.event_kind.as_str()).collect();
    for required in &[
        "credential.enrolled",
        "credential.revoked",
        "handle.issued",
        "handle.revoked",
    ] {
        assert!(
            kinds.contains(required),
            "missing {required} in audit kinds: {kinds:?}"
        );
    }
    store.close().await;
    Ok(())
}

// =============================================================================
// Multi-user pre-seed
// =============================================================================

/// Pre-seed user B with a single credential row so we can test
/// multi-user isolation. The whole chain (user, auth_method,
/// session, credential row, backend stub ref) goes through a
/// side-channel SQLite pool that does not take the daemon
/// lockfile. The credential's `backend_ref` is `cred-stub-ref` and
/// is intentionally not present in the daemon's MemoryBackend —
/// that's fine because the test never reads the secret; it only
/// inspects the metadata via IPC.
async fn pre_seed_user_b_credential(state_dir: &Path) -> Result<String> {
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

    let user_id = Uuid::new_v4();
    let auth_id = Uuid::new_v4();
    let cred_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, ?, ?, 'active', ?, ?)",
    )
    .bind(user_id.to_string())
    .bind("user-b-cred-fixture")
    .bind("User B (cred fixture)")
    .bind(&now)
    .bind(&now)
    .execute(&pool)
    .await?;

    sqlx::query(
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?, ?, 'local_os', ?, ?)",
    )
    .bind(auth_id.to_string())
    .bind(user_id.to_string())
    .bind(r#"{"uid_or_sid":"99999998"}"#)
    .bind(&now)
    .execute(&pool)
    .await?;

    sqlx::query(
        "INSERT INTO credentials (\
            id, owner_user, provider, kind, label, scopes, \
            backend_kind, backend_ref, created_at, last_used_at, \
            expires_at, revoked_at, revoke_reason) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, NULL, NULL, NULL)",
    )
    .bind(cred_id.to_string())
    .bind(user_id.to_string())
    .bind("github")
    .bind("api_key")
    .bind("user-b-token")
    .bind("[]")
    .bind("memory")
    .bind("cred-user-b-stub-ref")
    .bind(&now)
    .execute(&pool)
    .await?;

    pool.close().await;
    Ok(cred_id.to_string())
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
                client_name: "cred-e2e".into(),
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

async fn send_list_capabilities(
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

async fn send_issue_capability(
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

#[allow(clippy::too_many_arguments)]
async fn send_enroll_credential(
    conn: &mut Connection,
    request_id: u64,
    provider: &str,
    kind: &str,
    label: &str,
    scopes: &[String],
    secret: &[u8],
    expires_at: &str,
    manage_capability_id: &str,
) -> Result<proto::EnrollCredentialResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::EnrollCredential(
            proto::EnrollCredentialRequest {
                provider: provider.to_string(),
                kind: kind.to_string(),
                label: label.to_string(),
                scopes: scopes.to_vec(),
                secret: secret.to_vec(),
                expires_at: expires_at.to_string(),
                manage_capability_id: manage_capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "EnrollCredential").await? {
        proto::server_frame::Body::EnrollCredential(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_list_credentials(
    conn: &mut Connection,
    request_id: u64,
) -> Result<proto::ListCredentialsResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::ListCredentials(
            proto::ListCredentialsRequest {},
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "ListCredentials").await? {
        proto::server_frame::Body::ListCredentials(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_get_credential_metadata(
    conn: &mut Connection,
    request_id: u64,
    credential_id: &str,
) -> Result<proto::GetCredentialMetadataResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::GetCredentialMetadata(
            proto::GetCredentialMetadataRequest {
                credential_id: credential_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "GetCredentialMetadata").await? {
        proto::server_frame::Body::GetCredentialMetadata(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_get_credential_metadata_expect_error(
    conn: &mut Connection,
    request_id: u64,
    credential_id: &str,
) -> Result<proto::Error> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::GetCredentialMetadata(
            proto::GetCredentialMetadataRequest {
                credential_id: credential_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    let frame: proto::ServerFrame = conn.recv().await?.ok_or_else(|| anyhow!("daemon closed"))?;
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => Ok(e),
        other => Err(anyhow!("expected Error frame; got {other:?}")),
    }
}

async fn send_revoke_credential(
    conn: &mut Connection,
    request_id: u64,
    credential_id: &str,
    reason: &str,
    manage_capability_id: &str,
) -> Result<proto::RevokeCredentialResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::RevokeCredential(
            proto::RevokeCredentialRequest {
                credential_id: credential_id.to_string(),
                reason: reason.to_string(),
                manage_capability_id: manage_capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "RevokeCredential").await? {
        proto::server_frame::Body::RevokeCredential(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_revoke_credential_expect_error(
    conn: &mut Connection,
    request_id: u64,
    credential_id: &str,
    reason: &str,
    manage_capability_id: &str,
) -> Result<proto::Error> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::RevokeCredential(
            proto::RevokeCredentialRequest {
                credential_id: credential_id.to_string(),
                reason: reason.to_string(),
                manage_capability_id: manage_capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    let frame: proto::ServerFrame = conn.recv().await?.ok_or_else(|| anyhow!("daemon closed"))?;
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => Ok(e),
        other => Err(anyhow!("expected Error frame; got {other:?}")),
    }
}

#[allow(clippy::too_many_arguments)]
async fn send_issue_handle(
    conn: &mut Connection,
    request_id: u64,
    credential_id: &str,
    granted_to_task: &str,
    operations: &[String],
    ttl_seconds: u64,
    use_count_limit: u32,
    use_capability_id: &str,
) -> Result<proto::IssueHandleResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::IssueHandle(
            proto::IssueHandleRequest {
                credential_id: credential_id.to_string(),
                granted_to_task: granted_to_task.to_string(),
                allowed_operations: operations.to_vec(),
                ttl_seconds,
                use_count_limit,
                use_capability_id: use_capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "IssueHandle").await? {
        proto::server_frame::Body::IssueHandle(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

#[allow(clippy::too_many_arguments)]
async fn send_issue_handle_expect_error(
    conn: &mut Connection,
    request_id: u64,
    credential_id: &str,
    granted_to_task: &str,
    operations: &[String],
    ttl_seconds: u64,
    use_count_limit: u32,
    use_capability_id: &str,
) -> Result<proto::Error> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::IssueHandle(
            proto::IssueHandleRequest {
                credential_id: credential_id.to_string(),
                granted_to_task: granted_to_task.to_string(),
                allowed_operations: operations.to_vec(),
                ttl_seconds,
                use_count_limit,
                use_capability_id: use_capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    let frame: proto::ServerFrame = conn.recv().await?.ok_or_else(|| anyhow!("daemon closed"))?;
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => Ok(e),
        other => Err(anyhow!("expected Error frame; got {other:?}")),
    }
}

async fn send_revoke_handle(
    conn: &mut Connection,
    request_id: u64,
    handle_id: &str,
    reason: &str,
) -> Result<proto::RevokeHandleResponse> {
    let frame = proto::ClientFrame {
        request_id,
        body: Some(proto::client_frame::Body::RevokeHandle(
            proto::RevokeHandleRequest {
                handle_id: handle_id.to_string(),
                reason: reason.to_string(),
            },
        )),
    };
    conn.send(&frame).await?;
    match recv_body(conn, request_id, "RevokeHandle").await? {
        proto::server_frame::Body::RevokeHandle(r) => Ok(r),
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
