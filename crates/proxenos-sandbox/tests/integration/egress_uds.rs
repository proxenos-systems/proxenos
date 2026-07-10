// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// UDS + SO_PEERCRED/LOCAL_PEERPID — Unix-only. The Windows backend uses per-VM
// HvSocket listeners, not a shared UDS, so this loses no Windows coverage; the
// gate lets the consolidated test binary compile on `target_os = "windows"`.
#![cfg(unix)]

//! Integration tests for the daemon-side egress proxy over UDS
//! (v1.0/3.3).
//!
//! These are **hermetic**: unlike `native_linux.rs` they need no
//! cgroups, user namespaces, or root. The "sandbox" is simulated by
//! registering this test process's own PID in [`Attribution`] (the
//! proxy reads the peer PID off the UDS via `SO_PEERCRED` /
//! `LOCAL_PEERPID`, and a same-process connection's peer PID is our
//! own). A local `TcpListener` plays the role of the real destination,
//! echoing bytes — the proxy is CONNECT-style passthrough, so it never
//! inspects the tunnelled bytes regardless of whether they are real TLS.
//!
//! Each test runs its own harness/proxy/socket so the single
//! process-PID → sandbox attribution never collides across cases.

use std::sync::Arc;
use std::time::Duration;

use prost::Message;
use proxenos_audit::{AuditEntry, AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    AllowedDestination, CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
    DnsHostPattern, NetworkPolicy, Protocol,
};
use proxenos_proto::audit as audit_proto;
use proxenos_sandbox::egress::EgressProxy;
use proxenos_sandbox::{Attribution, NetworkConnectionRow, SandboxStore};
use proxenos_store::Store;
use proxenos_types::{CapabilityId, SandboxId, SessionId, UserId};
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UnixStream};
use uuid::Uuid;

// =============================================================================
// Harness
// =============================================================================

struct Harness {
    _tmp: TempDir,
    store: Store,
    audit: Arc<dyn AuditLog>,
    engine: Arc<dyn CapabilityEngine>,
    attribution: Arc<Attribution>,
    proxy: Arc<EgressProxy>,
    sandbox_store: Arc<SandboxStore>,
    socket_path: std::path::PathBuf,
}

async fn build_harness() -> Harness {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let engine = Arc::new(CapabilityEngineImpl::new(
        store.pool().clone(),
        audit.clone(),
    )) as Arc<dyn CapabilityEngine>;
    let attribution = Arc::new(Attribution::new());
    let sandbox_store = Arc::new(SandboxStore::new(store.pool().clone()));
    let proxy = Arc::new(EgressProxy::new(
        engine.clone(),
        audit.clone(),
        attribution.clone(),
        sandbox_store.clone(),
    ));
    let socket_path = tmp.path().join("egress.sock");
    Harness {
        _tmp: tmp,
        store,
        audit,
        engine,
        attribution,
        proxy,
        sandbox_store,
        socket_path,
    }
}

/// Insert the user/auth/session rows the capability FK constraints
/// require, returning the ids. Mirrors the fixture in the
/// `proxenos-capabilities` engine test.
async fn seed_user_session(store: &Store) -> (UserId, SessionId) {
    let pool = store.pool();
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (OffsetDateTime::now_utc() + time::Duration::days(1))
        .format(&Rfc3339)
        .unwrap();
    let user_id = Uuid::new_v4();
    let auth_id = Uuid::new_v4();
    let session_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, ?, ?, 'active', ?, ?)",
    )
    .bind(user_id.to_string())
    .bind(format!("user-{}", &user_id.to_string()[..8]))
    .bind("Egress Fixture")
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?, ?, 'local_os', ?, ?)",
    )
    .bind(auth_id.to_string())
    .bind(user_id.to_string())
    .bind(format!("{{\"uid_or_sid\":\"{auth_id}\"}}"))
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, \
            client_host, opened_at, expires_at) \
         VALUES (?, ?, ?, 'egress-fixture', '0.0.0', 'localhost', ?, ?)",
    )
    .bind(session_id.to_string())
    .bind(user_id.to_string())
    .bind(auth_id.to_string())
    .bind(&now)
    .bind(&later)
    .execute(pool)
    .await
    .unwrap();

    (UserId(user_id), SessionId(session_id))
}

/// Insert a minimal `sandboxes` row so that audit events attributed to
/// `sandbox` (via `actor_sandbox`, FK to `sandboxes(id)`) and the
/// engine's own `capability.checked`/`denied` rows can be appended. In
/// production this row is written by the sandbox-create path; the
/// hermetic test stands in a minimal one.
async fn seed_sandbox_row(
    store: &Store,
    sandbox: SandboxId,
    owner: UserId,
    session: SessionId,
    authorizing_capability: CapabilityId,
) {
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    sqlx::query(
        "INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, \
            authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, \
            created_at, label) \
         VALUES (?, 'native_linux', 'egress-test-sandbox', ?, ?, ?, ?, ?, 1000, ?, 'egress-test')",
    )
    .bind(sandbox.0.to_string())
    .bind(owner.0.to_string())
    .bind(session.0.to_string())
    .bind(authorizing_capability.0.to_string())
    .bind(Vec::<u8>::new())
    .bind(Vec::<u8>::new())
    .bind(&now)
    .execute(store.pool())
    .await
    .unwrap();
}

/// A localhost TCP echo server. Returns the bound port and a handle to
/// the accept task. Each accepted connection echoes bytes until the
/// peer half-closes, then drops (closing its side).
async fn spawn_echo_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let (mut r, mut w) = stream.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    port
}

fn one_dest_policy(port: u16) -> NetworkPolicy {
    NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("localhost").unwrap(),
                vec![port],
                vec![Protocol::Https],
            )
            .unwrap(),
        ],
        false,
        false,
        None,
    )
    .unwrap()
}

/// Connect to the proxy, send a `CONNECT localhost:<port>` line, and
/// return the proxy's status line (first line of the response).
async fn connect_and_request(
    socket: &std::path::Path,
    host: &str,
    port: u16,
) -> (UnixStream, String) {
    let mut client = UnixStream::connect(socket).await.unwrap();
    let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    client.write_all(req.as_bytes()).await.unwrap();
    let status = read_status_line(&mut client).await;
    (client, status)
}

/// Read the full response head (through the terminating CRLFCRLF, or to
/// EOF) and return the first line. Consuming the whole head leaves the
/// stream positioned at the start of the tunnel body, so a subsequent
/// `read_to_end` sees only echoed payload bytes.
async fn read_status_line(client: &mut UnixStream) -> String {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = client.read(&mut byte).await.unwrap();
        if n == 0 {
            break;
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    text.lines().next().unwrap_or("").to_string()
}

async fn entries_of_kind(audit: &Arc<dyn AuditLog>, kind: &str) -> Vec<AuditEntry> {
    audit
        .query(AuditQuery {
            event_kind: Some(kind.to_string()),
            ..Default::default()
        })
        .await
        .unwrap()
}

/// Poll until at least one entry of `kind` appears, or panic after a
/// short timeout. The proxy emits audit events on a spawned task, so a
/// freshly-completed connection may not have flushed its record yet.
async fn wait_for_kind(audit: &Arc<dyn AuditLog>, kind: &str) -> Vec<AuditEntry> {
    for _ in 0..100 {
        let entries = entries_of_kind(audit, kind).await;
        if !entries.is_empty() {
            return entries;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for audit kind {kind}");
}

// =============================================================================
// Tests
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn allowed_connection_tunnels_and_audits() {
    let h = build_harness().await;
    let store_pid = std::process::id() as i32;
    let sandbox_id = SandboxId(Uuid::new_v4());

    let echo_port = spawn_echo_server().await;

    // Seed identity, issue a session-bound NetworkPolicy capability,
    // and register the sandbox's policy + PID attribution.
    let (user, session) = seed_user_session(&h.store).await;
    let policy = one_dest_policy(echo_port);
    let cap = h
        .engine
        .issue(
            CapabilityGrant::NetworkPolicy(policy.clone()),
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "egress-test".into(),
        )
        .await
        .unwrap();

    seed_sandbox_row(&h.store, sandbox_id, user, session, cap.id).await;
    h.attribution.register_pid(store_pid, sandbox_id).await;
    h.proxy
        .register_sandbox_policy(sandbox_id, policy, cap.id, session, None)
        .await;
    let _accept = h.proxy.bind_uds(&h.socket_path).await.unwrap();

    // Open a tunnel and round-trip a payload through the echo server.
    let (mut client, status) = connect_and_request(&h.socket_path, "localhost", echo_port).await;
    assert!(
        status.contains("200"),
        "expected 200 Connection established, got: {status:?}"
    );
    let payload = b"hello through the proxy";
    client.write_all(payload).await.unwrap();
    client.shutdown().await.unwrap();
    let mut echoed = Vec::new();
    client.read_to_end(&mut echoed).await.unwrap();
    assert_eq!(&echoed, payload, "echo round-trip mismatch");

    // Audit: attempted, allowed, and closed all present and correlated
    // by event_id; closed carries the byte counts.
    let attempted = wait_for_kind(&h.audit, "network.connection_attempted").await;
    let allowed = wait_for_kind(&h.audit, "network.connection_allowed").await;
    let closed = wait_for_kind(&h.audit, "network.connection_closed").await;
    assert!(
        entries_of_kind(&h.audit, "network.connection_denied")
            .await
            .is_empty()
    );

    let attempt =
        audit_proto::NetworkConnectionAttemptedPayload::decode(attempted[0].payload.as_slice())
            .unwrap();
    assert_eq!(attempt.destination_host, "localhost");
    assert_eq!(attempt.destination_port, u32::from(echo_port));
    assert_eq!(attempt.protocol, "https");
    assert_eq!(attempt.sandbox_id, sandbox_id.0.to_string());
    let event_id = attempt.event_id;

    let allow = audit_proto::NetworkConnectionAllowedPayload::decode(allowed[0].payload.as_slice())
        .unwrap();
    assert_eq!(allow.event_id, event_id);
    assert_eq!(allow.policy_capability_id, cap.id.0.to_string());

    let close =
        audit_proto::NetworkConnectionClosedPayload::decode(closed[0].payload.as_slice()).unwrap();
    assert_eq!(close.event_id, event_id);
    assert!(close.clean_close, "expected a clean close");
    assert_eq!(close.bytes_uploaded, payload.len() as u64);
    assert_eq!(close.bytes_downloaded, payload.len() as u64);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn denied_when_destination_not_in_policy() {
    let h = build_harness().await;
    let store_pid = std::process::id() as i32;
    let sandbox_id = SandboxId(Uuid::new_v4());

    let echo_port = spawn_echo_server().await;
    let (user, session) = seed_user_session(&h.store).await;
    // Policy allows localhost only; the connection will target a
    // different host.
    let policy = one_dest_policy(echo_port);
    let cap = h
        .engine
        .issue(
            CapabilityGrant::NetworkPolicy(policy.clone()),
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "egress-test".into(),
        )
        .await
        .unwrap();
    seed_sandbox_row(&h.store, sandbox_id, user, session, cap.id).await;
    h.attribution.register_pid(store_pid, sandbox_id).await;
    h.proxy
        .register_sandbox_policy(sandbox_id, policy, cap.id, session, None)
        .await;
    let _accept = h.proxy.bind_uds(&h.socket_path).await.unwrap();

    let (_client, status) =
        connect_and_request(&h.socket_path, "not-allowed.example", echo_port).await;
    assert!(
        status.contains("403"),
        "expected 403 Forbidden, got: {status:?}"
    );

    let denied = wait_for_kind(&h.audit, "network.connection_denied").await;
    let payload =
        audit_proto::NetworkConnectionDeniedPayload::decode(denied[0].payload.as_slice()).unwrap();
    assert_eq!(payload.denial_reason, "destination_not_in_policy");
    // No outbound connection means no allowed/closed event.
    assert!(
        entries_of_kind(&h.audit, "network.connection_allowed")
            .await
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn denied_when_capability_revoked() {
    let h = build_harness().await;
    let store_pid = std::process::id() as i32;
    let sandbox_id = SandboxId(Uuid::new_v4());

    let echo_port = spawn_echo_server().await;
    let (user, session) = seed_user_session(&h.store).await;
    let policy = one_dest_policy(echo_port);
    let cap = h
        .engine
        .issue(
            CapabilityGrant::NetworkPolicy(policy.clone()),
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "egress-test".into(),
        )
        .await
        .unwrap();
    seed_sandbox_row(&h.store, sandbox_id, user, session, cap.id).await;
    h.attribution.register_pid(store_pid, sandbox_id).await;
    h.proxy
        .register_sandbox_policy(sandbox_id, policy, cap.id, session, None)
        .await;
    let _accept = h.proxy.bind_uds(&h.socket_path).await.unwrap();

    // Revoke the capability after registration — the per-connection
    // re-check must catch it even though the in-memory policy is intact.
    h.engine
        .revoke(cap.id, "test revocation".into(), session)
        .await
        .unwrap();

    let (_client, status) = connect_and_request(&h.socket_path, "localhost", echo_port).await;
    assert!(
        status.contains("403"),
        "expected 403 Forbidden after revoke, got: {status:?}"
    );

    let denied = wait_for_kind(&h.audit, "network.connection_denied").await;
    let payload =
        audit_proto::NetworkConnectionDeniedPayload::decode(denied[0].payload.as_slice()).unwrap();
    assert_eq!(payload.denial_reason, "capability_revoked");
}

/// Poll until at least `n` `network_connections` rows exist for `owner`
/// **and** every `allowed` row has been stamped closed (its finish-UPDATE
/// has landed), returning them. The proxy writes the queryable mirror on
/// a spawned task, so a freshly-completed connection may not have flushed
/// its INSERT/UPDATE yet — the same race [`wait_for_kind`] handles for the
/// audit log. (A `denied` row is terminal at insert, so it needs no
/// settling.) Also exercises the owner-scoped paging SELECT on the macOS
/// dev host, where the Linux live E2E can't run.
async fn wait_for_settled_network_rows(
    store: &Arc<SandboxStore>,
    owner: UserId,
    n: usize,
) -> Vec<NetworkConnectionRow> {
    for _ in 0..100 {
        let rows = store
            .list_recent_network_events(owner, None, None, 100)
            .await
            .unwrap();
        let allowed_all_closed = rows
            .iter()
            .filter(|r| r.decision == "allowed")
            .all(|r| r.ended_at.is_some());
        if rows.len() >= n && allowed_all_closed {
            return rows;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {n} settled network_connections rows");
}

/// The per-connection capability re-check catches a revoke **between**
/// connections on the same sandbox: the first CONNECT is allowed and
/// tunnels bytes, then the capability is revoked (the in-memory policy is
/// left registered, so it is the re-check — not a registry mutation —
/// that denies the next one), and the second CONNECT is denied. Both
/// outcomes land in the queryable `network_connections` mirror (v1.0/3.8):
/// one `allowed` row stamped closed with bytes, one terminal `denied` row.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revocation_between_connections_denies_next_and_records_both() {
    let h = build_harness().await;
    let store_pid = std::process::id() as i32;
    let sandbox_id = SandboxId(Uuid::new_v4());

    let echo_port = spawn_echo_server().await;
    let (user, session) = seed_user_session(&h.store).await;
    let policy = one_dest_policy(echo_port);
    let cap = h
        .engine
        .issue(
            CapabilityGrant::NetworkPolicy(policy.clone()),
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "egress-test".into(),
        )
        .await
        .unwrap();
    seed_sandbox_row(&h.store, sandbox_id, user, session, cap.id).await;
    h.attribution.register_pid(store_pid, sandbox_id).await;
    h.proxy
        .register_sandbox_policy(sandbox_id, policy, cap.id, session, None)
        .await;
    let _accept = h.proxy.bind_uds(&h.socket_path).await.unwrap();

    // 1. First connection: allowed, round-trips a payload.
    let (mut client, status) = connect_and_request(&h.socket_path, "localhost", echo_port).await;
    assert!(status.contains("200"), "expected 200, got: {status:?}");
    let payload = b"before revocation";
    client.write_all(payload).await.unwrap();
    client.shutdown().await.unwrap();
    let mut echoed = Vec::new();
    client.read_to_end(&mut echoed).await.unwrap();
    assert_eq!(&echoed, payload);

    // 2. Revoke — the in-memory policy stays registered, so only the
    //    per-connection re-check can catch this.
    h.engine
        .revoke(cap.id, "revoked between connections".into(), session)
        .await
        .unwrap();

    // 3. Second connection: denied by the re-check.
    let (_client2, status2) = connect_and_request(&h.socket_path, "localhost", echo_port).await;
    assert!(
        status2.contains("403"),
        "expected 403 after revoke, got: {status2:?}"
    );

    // 4. The queryable mirror reflects both decisions for this owner.
    let rows = wait_for_settled_network_rows(&h.sandbox_store, user, 2).await;

    let allowed = rows
        .iter()
        .find(|r| r.decision == "allowed")
        .expect("an allowed row");
    assert_eq!(allowed.sandbox_id, sandbox_id);
    assert_eq!(allowed.destination_host, "localhost");
    assert_eq!(allowed.destination_port, echo_port);
    assert_eq!(allowed.protocol, "https");
    assert!(allowed.reason.is_none());
    assert!(allowed.ended_at.is_some(), "allowed row should be closed");
    assert_eq!(allowed.bytes_uploaded, payload.len() as u64);
    assert_eq!(allowed.bytes_downloaded, payload.len() as u64);

    let denied = rows
        .iter()
        .find(|r| r.decision == "denied")
        .expect("a denied row");
    assert_eq!(denied.reason.as_deref(), Some("capability_revoked"));
    assert!(
        denied.ended_at.is_none(),
        "a denied connection never opens, so it has no close"
    );
    assert_eq!(denied.bytes_uploaded, 0);
    assert_eq!(denied.bytes_downloaded, 0);
}
