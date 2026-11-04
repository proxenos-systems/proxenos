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

/// A harness whose proxy lets a resolved loopback address past the address
/// floor (future/0158's `with_loopback_upstream_for_tests` seam), so the
/// tests tunnel to the `127.0.0.1` echo server. The floor's own pins use
/// [`build_floor_harness`] instead.
async fn build_harness() -> Harness {
    build_harness_inner(None, EgressProxy::with_loopback_upstream_for_tests).await
}

/// A harness whose proxy keeps the WHOLE address floor; `seams` adds only
/// what a floor pin needs (a scripted resolver, or the loopback seam for a
/// pin that needs a live upstream beside a refused address).
async fn build_floor_harness(seams: impl FnOnce(EgressProxy) -> EgressProxy) -> Harness {
    build_harness_inner(None, seams).await
}

/// A harness whose proxy carries test-sized connection limits (the
/// `with_limits_for_tests` seam): a millisecond head-read deadline and a
/// single-digit in-flight cap, so the bounds can be driven without a
/// 30-second sleep or a 257-socket fixture.
async fn build_harness_with_limits(head_read_deadline: Duration, inflight: usize) -> Harness {
    build_harness_inner(
        Some((head_read_deadline, inflight)),
        EgressProxy::with_loopback_upstream_for_tests,
    )
    .await
}

async fn build_harness_inner(
    limits: Option<(Duration, usize)>,
    seams: impl FnOnce(EgressProxy) -> EgressProxy,
) -> Harness {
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
    let mut proxy = seams(EgressProxy::new(
        engine.clone(),
        audit.clone(),
        attribution.clone(),
        sandbox_store.clone(),
    ));
    if let Some((head_read_deadline, inflight)) = limits {
        proxy = proxy.with_limits_for_tests(head_read_deadline, inflight);
    }
    let proxy = Arc::new(proxy);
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
    policy_for(&[port], &[Protocol::Https])
}

/// A one-destination policy over `localhost` declaring `ports` (empty =
/// the scheme default) under `protocols`.
fn policy_for(ports: &[u16], protocols: &[Protocol]) -> NetworkPolicy {
    NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("localhost").unwrap(),
                ports.to_vec(),
                protocols.to_vec(),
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

/// `connect_and_request` for a connection that may be REFUSED: the proxy can
/// drop it either before our write lands (EPIPE) or after (EOF on read), and
/// which one we see is a scheduling race, not a behavioural difference.
/// Returns the status line, or the empty string for either shape of refusal —
/// so an assertion can distinguish "refused" from "answered" without racing.
async fn connect_and_request_tolerant(socket: &std::path::Path, host: &str, port: u16) -> String {
    let mut client = UnixStream::connect(socket).await.unwrap();
    let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    if client.write_all(req.as_bytes()).await.is_err() {
        return String::new();
    }
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match client.read(&mut byte).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    text.lines().next().unwrap_or("").to_string()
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

/// Seed identity, issue a session-bound `NetworkPolicy` capability over
/// `echo_port`, register the sandbox's policy + this process's PID, and bind
/// the UDS listener. Returns the sandbox id and the accept-loop handle (drop
/// it to stop accepting).
async fn arm_one_sandbox(h: &Harness, echo_port: u16) -> (SandboxId, tokio::task::JoinHandle<()>) {
    let (sandbox_id, _user, accept) = arm_sandbox_with_policy(h, one_dest_policy(echo_port)).await;
    (sandbox_id, accept)
}

/// [`arm_one_sandbox`] over an arbitrary registered policy; also returns
/// the owning user so the `network_connections` mirror can be read back.
async fn arm_sandbox_with_policy(
    h: &Harness,
    policy: NetworkPolicy,
) -> (SandboxId, UserId, tokio::task::JoinHandle<()>) {
    let armed = arm_sandbox_with_dial(h, policy, None).await;
    (armed.sandbox, armed.user, armed.accept)
}

/// One armed sandbox: its ids and capabilities, and the accept loop.
struct Armed {
    sandbox: SandboxId,
    user: UserId,
    session: SessionId,
    network_policy: CapabilityId,
    ssh_dial: Option<CapabilityId>,
    accept: tokio::task::JoinHandle<()>,
}

/// [`arm_sandbox_with_policy`], plus the `.mesh` branch's pre-issued `SshDial`
/// over `dial_seats` (gortyn/5.3 P5-2b; `None` registers none), minted as
/// `recipe_launch` mints it: session-bound, for the sandbox's owner.
async fn arm_sandbox_with_dial(
    h: &Harness,
    policy: NetworkPolicy,
    dial_seats: Option<&[&str]>,
) -> Armed {
    let sandbox_id = SandboxId(Uuid::new_v4());
    let (user, session) = seed_user_session(&h.store).await;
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
    let ssh_dial = match dial_seats {
        None => None,
        Some(seats) => Some(
            h.engine
                .issue(
                    CapabilityGrant::SshDial {
                        target_device_uuids: seats.iter().map(|s| s.to_string()).collect(),
                    },
                    CapabilityBinding::Session(session),
                    user,
                    session,
                    None,
                    "egress-test.ssh_dial".into(),
                )
                .await
                .unwrap()
                .id,
        ),
    };
    seed_sandbox_row(&h.store, sandbox_id, user, session, cap.id).await;
    h.attribution
        .register_pid(std::process::id() as i32, sandbox_id)
        .await;
    h.proxy
        .register_sandbox_policy(
            sandbox_id,
            policy,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(cap.id),
                ssh_dial,
            },
            user,
            session,
            None,
            proxenos_sandbox::egress::EgressNotice::slot().0,
        )
        .await;
    let accept = h.proxy.bind_uds(&h.socket_path).await.unwrap();
    Armed {
        sandbox: sandbox_id,
        user,
        session,
        network_policy: cap.id,
        ssh_dial,
        accept,
    }
}

/// Wait (generously, on the TEST's own clock — never the proxy's) for the
/// proxy to close `client`, and report whether it did. A separate budget from
/// the deadline under test on purpose: this asserts that the close HAPPENS,
/// and the harness's limit is an order of magnitude larger so a slow machine
/// reports a real failure rather than a flake.
async fn closed_by_proxy(client: &mut UnixStream) -> bool {
    let mut buf = [0u8; 64];
    matches!(
        tokio::time::timeout(Duration::from_secs(10), client.read(&mut buf)).await,
        Ok(Ok(0))
    )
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
        .register_sandbox_policy(
            sandbox_id,
            policy,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(cap.id),
                ssh_dial: None,
            },
            user,
            session,
            None,
            proxenos_sandbox::egress::EgressNotice::slot().0,
        )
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
        .register_sandbox_policy(
            sandbox_id,
            policy,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(cap.id),
                ssh_dial: None,
            },
            user,
            session,
            None,
            proxenos_sandbox::egress::EgressNotice::slot().0,
        )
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

// -----------------------------------------------------------------------------
// ADR 0037 (gortyn/3.2): the proxy admits under the first DECLARED protocol
// that admits (host, port), in port-affine order, and labels every row of
// the connection with it. The proxy never classifies the stream.
// -----------------------------------------------------------------------------

/// A destination declared `Ssh` over an explicit port is admitted, tunnels
/// bytes, and every record of the connection — the attempt payload and the
/// `network_connections` mirror row — carries `ssh`, not `https`. Pre-ADR
/// 0037 the proxy pinned `Protocol::Https`, so this CONNECT was refused
/// `destination_not_in_policy`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ssh_destination_is_admitted_and_audited_as_ssh() {
    let h = build_harness().await;
    let echo_port = spawn_echo_server().await;
    let (sandbox_id, user, _accept) =
        arm_sandbox_with_policy(&h, policy_for(&[echo_port], &[Protocol::Ssh])).await;

    let (mut client, status) = connect_and_request(&h.socket_path, "localhost", echo_port).await;
    assert!(
        status.contains("200"),
        "expected 200 Connection established for a declared Ssh destination, got: {status:?}"
    );
    let payload = b"SSH-2.0-not-really-ssh\r\n";
    client.write_all(payload).await.unwrap();
    client.shutdown().await.unwrap();
    let mut echoed = Vec::new();
    client.read_to_end(&mut echoed).await.unwrap();
    assert_eq!(&echoed, payload, "echo round-trip mismatch");

    let attempted = wait_for_kind(&h.audit, "network.connection_attempted").await;
    let attempt =
        audit_proto::NetworkConnectionAttemptedPayload::decode(attempted[0].payload.as_slice())
            .unwrap();
    assert_eq!(attempt.sandbox_id, sandbox_id.0.to_string());
    assert_eq!(attempt.destination_port, u32::from(echo_port));
    assert_eq!(attempt.protocol, "ssh", "the label is the declaration");
    wait_for_kind(&h.audit, "network.connection_allowed").await;
    assert!(
        entries_of_kind(&h.audit, "network.connection_denied")
            .await
            .is_empty()
    );

    let rows = wait_for_settled_network_rows(&h.sandbox_store, user, 1).await;
    let row = rows
        .iter()
        .find(|r| r.decision == "allowed")
        .expect("an allowed row");
    assert_eq!(row.protocol, "ssh", "the mirror row carries the same label");
    assert_eq!(row.destination_port, echo_port);
}

/// A bare `Https` destination has effective ports `{443}`: a CONNECT to
/// `:22` is refused `destination_not_in_policy` before any upstream dial
/// (so nothing need listen on 22), and the refused rows are labeled by the
/// refusal macro — `ssh` for 22, `https` for 443, `tcp` otherwise. The
/// Http scheme default used by admission does not label a refused :80.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bare_https_refuses_port_22_and_labels_refusals_by_the_scheme_default() {
    let h = build_harness().await;
    let (sandbox_id, user, _accept) =
        arm_sandbox_with_policy(&h, policy_for(&[], &[Protocol::Https])).await;

    for (host, port) in [
        ("localhost", 22u16),
        ("localhost", 80),
        ("not-allowed.example", 443),
        ("localhost", 9418),
    ] {
        let (_client, status) = connect_and_request(&h.socket_path, host, port).await;
        assert!(
            status.contains("403"),
            "expected 403 Forbidden on :{port} under a bare Https destination, got: {status:?}"
        );
    }

    let denied = wait_for_kind(&h.audit, "network.connection_denied").await;
    for entry in &denied {
        let payload =
            audit_proto::NetworkConnectionDeniedPayload::decode(entry.payload.as_slice()).unwrap();
        assert_eq!(payload.denial_reason, "destination_not_in_policy");
    }
    assert!(
        entries_of_kind(&h.audit, "network.connection_allowed")
            .await
            .is_empty()
    );

    let rows = wait_for_settled_network_rows(&h.sandbox_store, user, 4).await;
    let label_for = |port: u16| {
        rows.iter()
            .find(|r| r.destination_port == port)
            .unwrap_or_else(|| panic!("a mirror row for :{port}"))
            .protocol
            .clone()
    };
    assert_eq!(label_for(22), "ssh", "the refusal macro labels :22");
    assert_eq!(label_for(80), "tcp", "a refused :80 is generic TCP");
    assert_eq!(label_for(443), "https", "the refusal macro labels :443");
    assert_eq!(
        label_for(9418),
        "tcp",
        "no scheme default ⇒ the generic label"
    );
    assert!(
        rows.iter()
            .all(|r| r.sandbox_id == sandbox_id && r.decision == "denied")
    );

    let attempted = entries_of_kind(&h.audit, "network.connection_attempted").await;
    let attempt_labels: Vec<(u32, String)> = attempted
        .iter()
        .map(|e| {
            let p = audit_proto::NetworkConnectionAttemptedPayload::decode(e.payload.as_slice())
                .unwrap();
            (p.destination_port, p.protocol)
        })
        .collect();
    assert!(attempt_labels.contains(&(22, "ssh".to_string())));
    assert!(attempt_labels.contains(&(80, "tcp".to_string())));
    assert!(attempt_labels.contains(&(443, "https".to_string())));
    assert!(attempt_labels.contains(&(9418, "tcp".to_string())));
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
        .register_sandbox_policy(
            sandbox_id,
            policy,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(cap.id),
                ssh_dial: None,
            },
            user,
            session,
            None,
            proxenos_sandbox::egress::EgressNotice::slot().0,
        )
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
        .register_sandbox_policy(
            sandbox_id,
            policy,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(cap.id),
                ssh_dial: None,
            },
            user,
            session,
            None,
            proxenos_sandbox::egress::EgressNotice::slot().0,
        )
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

// -----------------------------------------------------------------------------
// Connection hygiene: the head-read deadline and the in-flight cap
// -----------------------------------------------------------------------------

/// A client that connects and never sends is dropped once the head-read
/// deadline elapses. Pre-fix `read_head` awaits `client.read` forever —
/// `MAX_HEAD_BYTES` is a SIZE bound and is only consulted after a byte
/// arrives — so this hangs until the test's own 10 s budget expires.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn silent_client_is_dropped_at_the_head_read_deadline() {
    let h = build_harness_with_limits(Duration::from_millis(150), 8).await;
    let echo_port = spawn_echo_server().await;
    let (_sandbox, _accept) = arm_one_sandbox(&h, echo_port).await;

    let mut client = UnixStream::connect(&h.socket_path).await.unwrap();
    assert!(
        closed_by_proxy(&mut client).await,
        "a client that sends nothing must be dropped at the head-read deadline"
    );
}

/// The same deadline for a client that DRIPS: a partial head with no
/// terminator never reaches `MAX_HEAD_BYTES`, so only the deadline can end
/// it. This is the ordering the size cap structurally cannot cover.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn partial_head_without_terminator_is_dropped_at_the_deadline() {
    let h = build_harness_with_limits(Duration::from_millis(150), 8).await;
    let echo_port = spawn_echo_server().await;
    let (_sandbox, _accept) = arm_one_sandbox(&h, echo_port).await;

    let mut client = UnixStream::connect(&h.socket_path).await.unwrap();
    client.write_all(b"CONNECT localho").await.unwrap();
    assert!(
        closed_by_proxy(&mut client).await,
        "a partial CONNECT head must be dropped at the head-read deadline"
    );
}

/// The control for both cases above: a client that sends its head promptly is
/// served normally under the SAME millisecond deadline. Without this, a
/// `read_head` that simply always failed would satisfy the two tests above —
/// the deadline has to discriminate on head-read time, not on connecting.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prompt_client_is_served_under_the_same_deadline() {
    let h = build_harness_with_limits(Duration::from_millis(150), 8).await;
    let echo_port = spawn_echo_server().await;
    let (_sandbox, _accept) = arm_one_sandbox(&h, echo_port).await;

    let (mut client, status) = connect_and_request(&h.socket_path, "localhost", echo_port).await;
    assert!(
        status.contains("200"),
        "a prompt CONNECT must still be served, got: {status:?}"
    );
    // And the deadline does not later reap an established tunnel: it bounds
    // the head read alone, so the splice must survive well past it.
    tokio::time::sleep(Duration::from_millis(600)).await;
    client.write_all(b"still open").await.unwrap();
    client.shutdown().await.unwrap();
    let mut echoed = Vec::new();
    client.read_to_end(&mut echoed).await.unwrap();
    assert_eq!(&echoed, b"still open");
}

/// Two concurrent tunnels under a cap of two: the control arm. Both are
/// served, which is what makes the refusal below attributable to the cap
/// rather than to anything else about a second connection.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_connections_are_served_up_to_the_inflight_cap() {
    let h = build_harness_with_limits(Duration::from_secs(5), 2).await;
    let echo_port = spawn_echo_server().await;
    let (_sandbox, _accept) = arm_one_sandbox(&h, echo_port).await;

    let (_first, first_status) = connect_and_request(&h.socket_path, "localhost", echo_port).await;
    assert!(first_status.contains("200"), "first: {first_status:?}");
    let (_second, second_status) =
        connect_and_request(&h.socket_path, "localhost", echo_port).await;
    assert!(second_status.contains("200"), "second: {second_status:?}");
}

/// One permit, two connections: the first holds an established tunnel, so the
/// second is dropped before its head is read. Pre-fix every accepted
/// connection got a task and a descriptor with no bound at all, so the second
/// was served and this assertion fails on the 200.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connection_past_the_inflight_cap_is_refused() {
    let h = build_harness_with_limits(Duration::from_secs(5), 1).await;
    let echo_port = spawn_echo_server().await;
    let (_sandbox, _accept) = arm_one_sandbox(&h, echo_port).await;

    // Hold the only permit with an established tunnel.
    let (mut held, held_status) = connect_and_request(&h.socket_path, "localhost", echo_port).await;
    assert!(held_status.contains("200"), "held: {held_status:?}");

    // The next connection is accepted by the kernel but refused by the proxy:
    // no status line, immediate close.
    let refused_status = connect_and_request_tolerant(&h.socket_path, "localhost", echo_port).await;
    assert_eq!(
        refused_status, "",
        "a connection past the cap must be dropped without a status line"
    );

    // The permit is released when the connection ends, not leaked: close the
    // tunnel and the next connection is served again. Retried on the test's
    // own clock because the release trails `emit_closed`'s audit write.
    held.shutdown().await.unwrap();
    let mut drained = Vec::new();
    held.read_to_end(&mut drained).await.unwrap();
    drop(held);
    let mut served_again = false;
    for _ in 0..100 {
        let status = connect_and_request_tolerant(&h.socket_path, "localhost", echo_port).await;
        if status.contains("200") {
            served_again = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        served_again,
        "the in-flight permit must be released when the connection ends"
    );
}

// =============================================================================
// future/0089 — the shared accept loop's fault handling
// =============================================================================

/// Squeeze `RLIMIT_NOFILE` to zero free descriptors (nextest isolates each
/// test in its own process; callers self-skip without it). The in-crate twin
/// lives in `proxenos_sandbox::test_support`, which an integration test
/// cannot see. Returns the hogs (drop one to free one descriptor) and the
/// restore guard.
fn exhaust_descriptors() -> (Vec<std::fs::File>, impl Drop) {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    use std::os::fd::AsRawFd as _;
    struct RestoreLimit(Rlimit);
    impl Drop for RestoreLimit {
        fn drop(&mut self) {
            setrlimit(Resource::Nofile, self.0).expect("restore descriptor limit");
        }
    }
    let original = getrlimit(Resource::Nofile);
    let restore = RestoreLimit(original);
    let probe = std::fs::File::open("/dev/null").unwrap();
    let ceiling = (probe.as_raw_fd() as u64 + 8).min(original.current.unwrap_or(u64::MAX));
    drop(probe);
    setrlimit(
        Resource::Nofile,
        Rlimit {
            current: Some(ceiling),
            maximum: original.maximum,
        },
    )
    .unwrap();
    let mut hogs = Vec::new();
    loop {
        assert!(
            hogs.len() < 4096,
            "lowered descriptor limit must be exhaustible"
        );
        match std::fs::File::open("/dev/null") {
            Ok(file) => hogs.push(file),
            Err(error) => {
                assert_eq!(
                    error.raw_os_error(),
                    Some(rustix::io::Errno::MFILE.raw_os_error())
                );
                break;
            }
        }
    }
    (hogs, restore)
}

/// Wait for the proxy to ANSWER a peer that was connected synchronously
/// (its CONNECT already written) and return the status line. Under
/// descriptor exhaustion the answer is `502` — the peer was accepted (the
/// spare descriptor) but the upstream dial has no descriptor of its own —
/// and that answer is the signal: a peer the loop never accepted times out
/// here (Linux: it stays queued behind the spinning pre-fix loop), and a
/// peer the KERNEL closed on a failed accept reads EOF or a reset instead
/// (macOS: XNU drops a queued connection when `accept(2)` fails with
/// EMFILE). Reads through tokio so the current-thread runtime keeps
/// driving the accept loop while we wait.
async fn answered_by_proxy(stream: std::os::unix::net::UnixStream, what: &str) -> String {
    stream.set_nonblocking(true).unwrap();
    let mut client = UnixStream::from_std(stream).unwrap();
    let status = tokio::time::timeout(Duration::from_secs(5), read_status_line(&mut client))
        .await
        .expect(what);
    assert!(
        status.starts_with("HTTP/1.1 "),
        "{what}: expected a proxy answer, got {status:?}"
    );
    status
}

/// T5: the shared egress loop survives descriptor exhaustion the way the
/// IPC listener does — the reserve admits the first queued peer, the second
/// waits through the backoff, one freed descriptor recovers it, and a fresh
/// peer is served after the limit is restored. Every admitted peer is
/// ANSWERED by the proxy (see `answered_by_proxy`), which is what
/// distinguishes the fix from the pre-0089 loop that re-polled EMFILE
/// without a reserve or a pause and never accepted a queued peer.
/// Current-thread runtime on purpose: synchronous connects queue before
/// the loop runs.
#[tokio::test]
async fn egress_listener_recovers_descriptor_exhaustion_and_serves_the_queued_peer() {
    use std::io::Write as _;
    if std::env::var_os("NEXTEST").is_none() {
        eprintln!("skipping egress descriptor exhaustion: needs nextest process isolation");
        return;
    }
    let h = build_harness().await;
    let echo_port = spawn_echo_server().await;
    let (_sandbox, _user, accept) = arm_sandbox_with_policy(&h, one_dest_policy(echo_port)).await;
    tokio::task::yield_now().await;

    let req =
        format!("CONNECT localhost:{echo_port} HTTP/1.1\r\nHost: localhost:{echo_port}\r\n\r\n");
    let mut first_queued = std::os::unix::net::UnixStream::connect(&h.socket_path).unwrap();
    first_queued.write_all(req.as_bytes()).unwrap();
    let mut second_queued = std::os::unix::net::UnixStream::connect(&h.socket_path).unwrap();
    second_queued.write_all(req.as_bytes()).unwrap();
    let (mut hogs, restore) = exhaust_descriptors();

    answered_by_proxy(
        first_queued,
        "the reserve admits the queued egress peer at exhaustion",
    )
    .await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(
        !accept.is_finished(),
        "exhaustion must not end the egress accept loop"
    );
    drop(hogs.pop().expect("at least one descriptor was consumed"));
    answered_by_proxy(
        second_queued,
        "one free descriptor recovers the second queued peer",
    )
    .await;
    drop(hogs);
    drop(restore);
    let (mut fresh, status) = connect_and_request(&h.socket_path, "localhost", echo_port).await;
    assert!(
        status.contains("200"),
        "a fresh peer is served after recovery: {status:?}"
    );
    let payload = b"after recovery";
    fresh.write_all(payload).await.unwrap();
    fresh.shutdown().await.unwrap();
    let mut echoed = Vec::new();
    fresh.read_to_end(&mut echoed).await.unwrap();
    assert_eq!(&echoed, payload, "echo round-trip after recovery");
    assert!(!accept.is_finished());
    accept.abort();
}

/// T6: a FATAL accept fault ends the shared egress loop instead of spinning
/// on it. The fault is injected with a connected socket pair posing as the
/// listener (`accept(2)` ⇒ `EINVAL`, which `proxenos_ipc` classifies fatal).
/// Pre-0089 the loop `continue`d on every error, so the join never
/// completed. Two workers so a spinning pre-fix loop cannot starve the timer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn egress_accept_loop_ends_on_a_fatal_fault_instead_of_spinning() {
    use std::io::Write as _;
    let h = build_harness().await;
    let (ours, mut peer) = std::os::unix::net::UnixStream::pair().unwrap();
    let bogus = std::os::unix::net::UnixListener::from(std::os::fd::OwnedFd::from(ours));
    bogus.set_nonblocking(true).unwrap();
    let bogus = tokio::net::UnixListener::from_std(bogus).unwrap();
    let accept = h.proxy.spawn_accept_loop(bogus);
    peer.write_all(b"x").unwrap();
    tokio::time::timeout(Duration::from_secs(2), accept)
        .await
        .expect("a fatal accept fault must end the egress loop, not spin")
        .unwrap();
}

/// gortyn/5.1 P5-1b (decision 3): the ONE registration every backend runs
/// carries the owner and the pre-issued `SshDial` id into the proxy's entry
/// beside the network-policy capability — registration used to drop the
/// owner, and there was no slot for a second capability.
#[tokio::test]
async fn registration_carries_the_owner_and_the_ssh_dial_id() {
    let h = build_harness().await;
    let sandbox_id = SandboxId(Uuid::new_v4());
    let (user, session) = seed_user_session(&h.store).await;
    let (np, dial) = (
        proxenos_types::CapabilityId(Uuid::new_v4()),
        proxenos_types::CapabilityId(Uuid::new_v4()),
    );
    h.proxy
        .register_sandbox_policy(
            sandbox_id,
            one_dest_policy(443),
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np),
                ssh_dial: Some(dial),
            },
            user,
            session,
            None,
            proxenos_sandbox::egress::EgressNotice::slot().0,
        )
        .await;
    let entry = h
        .proxy
        .registered_policy(sandbox_id)
        .await
        .expect("registered");
    assert_eq!(entry.capability_id, np);
    assert_eq!(entry.ssh_dial_capability_id, Some(dial));
    assert_eq!(entry.owner, user);
    assert_eq!(entry.session, session);
}

// -----------------------------------------------------------------------------
// gortyn/5.1 P5-2a: the proxy claims the whole `.mesh` suffix. At 5.1 there is
// no dial seam, so a claimed CONNECT is refused before step 7 and NEVER reaches
// step 8's `TcpStream::connect` (the system resolver): row 5's whole-request
// check answers `destination_not_in_policy`, and a request that passes it
// answers `mesh_unavailable`. Each case registers a policy that ADMITS the
// request at the policy read (the shape rule lives at the doors, not in the
// constructors, so these rows build directly), which is what makes the claim
// — not the policy — the thing under test.
// -----------------------------------------------------------------------------

const MESH_SEAT: &str = "c41d6486-5f89-4b3e-9e51-357baef8e1da";

fn mesh_dest(host: &str, ports: &[u16], protocols: &[Protocol]) -> AllowedDestination {
    AllowedDestination::new(
        DnsHostPattern::parse(host).unwrap(),
        ports.to_vec(),
        protocols.to_vec(),
    )
    .unwrap()
}

/// What one `.mesh` CONNECT produced: the status line, the denial reason
/// (if denied), and how many `network.connection_allowed` /
/// `network.connection_closed` rows exist — both zero means step 7, and so
/// step 8's connect, was never reached.
struct MeshOutcome {
    status: String,
    denied: Option<String>,
    allowed_rows: usize,
    closed_rows: usize,
}

async fn mesh_connect(dests: Vec<AllowedDestination>, host: &str, port: u16) -> MeshOutcome {
    let h = build_harness().await;
    let policy = NetworkPolicy::new(dests, false, false, None).unwrap();
    // The seat's `SshDial`, as a launch pre-issues it, so a request that
    // passes row 5 also passes 6a and reaches the rung under test.
    let _armed = arm_sandbox_with_dial(&h, policy, Some(&[MESH_SEAT])).await;
    let (_client, status) = connect_and_request(&h.socket_path, host, port).await;
    let denied = if status.contains("403") {
        let rows = wait_for_kind(&h.audit, "network.connection_denied").await;
        Some(
            audit_proto::NetworkConnectionDeniedPayload::decode(rows[0].payload.as_slice())
                .unwrap()
                .denial_reason,
        )
    } else {
        None
    };
    // A 502 path writes its rows on the same task before returning; give a
    // splice that reached step 8 the chance to show them.
    tokio::time::sleep(Duration::from_millis(50)).await;
    MeshOutcome {
        status,
        denied,
        allowed_rows: entries_of_kind(&h.audit, "network.connection_allowed")
            .await
            .len(),
        closed_rows: entries_of_kind(&h.audit, "network.connection_closed")
            .await
            .len(),
    }
}

fn assert_refused(case: &str, outcome: &MeshOutcome, reason: &str) {
    assert!(
        outcome.status.contains("403"),
        "{case}: 403, never step 8's 502; got {:?}",
        outcome.status
    );
    assert_eq!(outcome.denied.as_deref(), Some(reason), "{case}");
    assert_eq!(
        (outcome.allowed_rows, outcome.closed_rows),
        (0, 0),
        "{case}: refused before step 7, so no connect was attempted"
    );
}

/// The resolver-never rows (P5-2a's first pin): a non-uuid `.mesh`, a
/// `.mesh:2222`, an `Https`-labelled `.mesh` host, and the trailing-dot forms
/// `<uuid>.mesh.` and `<UUID>.MESH.` that `matches` admits — each admitted by
/// its registered policy, each refused before any connect with its exact
/// reason. Without the claim every row reaches `TcpStream::connect`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mesh_connect_never_reaches_the_resolver() {
    let seat = format!("{MESH_SEAT}.mesh");
    let upper = format!("{}.MESH.", MESH_SEAT.to_ascii_uppercase());
    let cases: Vec<(&str, Vec<AllowedDestination>, String, u16, &str)> = vec![
        (
            "a non-uuid label",
            vec![mesh_dest("odin-dev.mesh", &[], &[Protocol::Ssh])],
            "odin-dev.mesh".into(),
            22,
            "destination_not_in_policy",
        ),
        (
            "port 2222",
            vec![mesh_dest(&seat, &[2222], &[Protocol::Ssh])],
            seat.clone(),
            2222,
            "destination_not_in_policy",
        ),
        (
            "an https label on 22",
            vec![mesh_dest(&seat, &[22], &[Protocol::Https])],
            seat.clone(),
            22,
            "destination_not_in_policy",
        ),
        (
            "the FQDN dot",
            vec![mesh_dest(&seat, &[], &[Protocol::Ssh])],
            format!("{seat}."),
            22,
            "mesh_unavailable",
        ),
        (
            "uppercase with the FQDN dot",
            vec![mesh_dest(&seat, &[], &[Protocol::Ssh])],
            upper,
            22,
            "mesh_unavailable",
        ),
        (
            "the canonical seat",
            vec![mesh_dest(&seat, &[22], &[Protocol::Ssh])],
            seat.clone(),
            22,
            "mesh_unavailable",
        ),
    ];
    for (case, dests, host, port, reason) in cases {
        let outcome = mesh_connect(dests, &host, port).await;
        assert_refused(case, &outcome, reason);
    }
}

/// Row 5 judges the WHOLE request and the WHOLE policy (the Codex review's
/// Q4): each row is admitted at the policy read yet refused with EXACTLY
/// `destination_not_in_policy` — a request that passed row 5 would answer
/// `mesh_unavailable`, so the reason discriminates a host-only check. A
/// policy holding ANY malformed `.mesh` row refuses every `.mesh` CONNECT,
/// the valid seat's included.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn row_five_refuses_a_mesh_request_short_of_the_whole_check() {
    let seat = format!("{MESH_SEAT}.mesh");
    let cases: Vec<(&str, Vec<AllowedDestination>, u16)> = vec![
        (
            "[Https] on 22",
            vec![mesh_dest(&seat, &[22], &[Protocol::Https])],
            22,
        ),
        (
            "[Ssh] on 2222",
            vec![mesh_dest(&seat, &[2222], &[Protocol::Ssh])],
            2222,
        ),
        (
            "a *.mesh glob admitting the seat",
            vec![mesh_dest("*.mesh", &[], &[Protocol::Ssh])],
            22,
        ),
        (
            "a valid seat beside a malformed row",
            vec![
                mesh_dest(&seat, &[], &[Protocol::Ssh]),
                mesh_dest("odin-dev.mesh", &[], &[Protocol::Ssh]),
            ],
            22,
        ),
    ];
    for (case, dests, port) in cases {
        let outcome = mesh_connect(dests, &seat, port).await;
        assert_refused(case, &outcome, "destination_not_in_policy");
    }
}

// -----------------------------------------------------------------------------
// gortyn/5.3 P5-2b: row 6a, the per-CONNECT `SshDial` re-check. Each refusal is
// a 403 before step 7 (a `denied` row, never `allowed`). A request that passes
// 6a reaches 6b, which answers `mesh_unavailable` in this rig (no seam is
// installed), so that reason is the rung's "admitted" marker here.
// -----------------------------------------------------------------------------

/// A second seat, for the exact-seat pins.
const MESH_SEAT_2: &str = "7e2b9c1d-3f4a-4b5c-8d6e-9f0a1b2c3d4e";

/// A policy declaring each seat as its own well-formed `[Ssh]` row.
fn seats_policy(seats: &[&str]) -> NetworkPolicy {
    NetworkPolicy::new(
        seats
            .iter()
            .map(|seat| mesh_dest(&format!("{seat}.mesh"), &[], &[Protocol::Ssh]))
            .collect(),
        false,
        false,
        None,
    )
    .unwrap()
}

/// One `.mesh` CONNECT on an ARMED harness: the status line, the NEWEST
/// denial's reason, and the running `allowed` count — so a test can drive
/// several CONNECTs through one sandbox.
async fn mesh_connect_on(h: &Harness, seat: &str) -> MeshOutcome {
    let denied_before = entries_of_kind(&h.audit, "network.connection_denied")
        .await
        .len();
    let (_client, status) = connect_and_request(&h.socket_path, &format!("{seat}.mesh"), 22).await;
    let denied = if status.contains("403") {
        let rows = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let rows = entries_of_kind(&h.audit, "network.connection_denied").await;
                if rows.len() > denied_before {
                    return rows;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the denial row lands");
        let newest = rows.iter().max_by_key(|e| e.sequence).unwrap();
        Some(
            audit_proto::NetworkConnectionDeniedPayload::decode(newest.payload.as_slice())
                .unwrap()
                .denial_reason,
        )
    } else {
        None
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    MeshOutcome {
        status,
        denied,
        allowed_rows: entries_of_kind(&h.audit, "network.connection_allowed")
            .await
            .len(),
        closed_rows: entries_of_kind(&h.audit, "network.connection_closed")
            .await
            .len(),
    }
}

/// No `SshDial` registered: the policy declares a seat that nothing
/// authorizes dialing — `policy_disagrees_with_capability`, before step 7.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn row_6a_refuses_a_seat_with_no_registered_ssh_dial() {
    let h = build_harness().await;
    let _armed = arm_sandbox_with_dial(&h, seats_policy(&[MESH_SEAT]), None).await;
    let outcome = mesh_connect_on(&h, MESH_SEAT).await;
    assert_refused(
        "no SshDial registered",
        &outcome,
        "policy_disagrees_with_capability",
    );
}

/// The required value is EXACTLY `SshDial{[that seat]}`: a policy declaring
/// K and K2, with the dial authority for K only, refuses K2 at 6a (the
/// engine's `grant_exceeded` → `policy_disagrees_with_capability`) and admits
/// K. An empty required set would pass K2 — every `SshDial` covers the
/// lattice bottom (the P4-34b red).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn row_6a_requires_exactly_the_requested_seat() {
    let h = build_harness().await;
    let _armed = arm_sandbox_with_dial(
        &h,
        seats_policy(&[MESH_SEAT, MESH_SEAT_2]),
        Some(&[MESH_SEAT]),
    )
    .await;
    let other = mesh_connect_on(&h, MESH_SEAT_2).await;
    assert_refused(
        "a dial authority for another seat",
        &other,
        "policy_disagrees_with_capability",
    );
    let own = mesh_connect_on(&h, MESH_SEAT).await;
    assert_refused("the declared seat passes 6a", &own, "mesh_unavailable");
}

/// A revoked `SshDial` refuses the NEXT CONNECT, with the `NetworkPolicy`
/// beside it still live: 6a is its own per-CONNECT re-check, never cached
/// from create or from the previous CONNECT. The engine's check carries the
/// sandbox (`calling_sandbox`), so the dial authority's `capability.checked`
/// row names it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn row_6a_refuses_the_next_connect_once_the_ssh_dial_is_revoked() {
    let h = build_harness().await;
    let policy = seats_policy(&[MESH_SEAT]);
    let armed = arm_sandbox_with_dial(&h, policy.clone(), Some(&[MESH_SEAT])).await;
    let dial = armed.ssh_dial.expect("minted");

    let before = mesh_connect_on(&h, MESH_SEAT).await;
    assert_refused("before the revocation", &before, "mesh_unavailable");
    let checked = entries_of_kind(&h.audit, "capability.checked").await;
    let dial_check = checked
        .iter()
        .find(|e| {
            audit_proto::CapabilityCheckedPayload::decode(e.payload.as_slice())
                .unwrap()
                .capability_id
                == dial.0.to_string()
        })
        .expect("6a checked the dial authority");
    assert_eq!(
        dial_check.actor_sandbox,
        Some(armed.sandbox),
        "calling_sandbox is set"
    );
    assert_eq!(dial_check.actor_session, Some(armed.session));

    h.engine
        .revoke(dial, "test revocation".into(), armed.session)
        .await
        .unwrap();
    let after = mesh_connect_on(&h, MESH_SEAT).await;
    assert_refused("after the revocation", &after, "capability_revoked");

    // The NetworkPolicy was never touched: row 6 still passes it.
    h.engine
        .check(
            armed.network_policy,
            &CapabilityGrant::NetworkPolicy(policy),
            proxenos_capabilities::CheckContext {
                calling_task: None,
                calling_session: Some(armed.session),
                calling_sandbox: Some(armed.sandbox),
                operation_summary: "the policy is still live".into(),
            },
        )
        .await
        .expect("the NetworkPolicy stays live");
}

// -----------------------------------------------------------------------------
// future/0158: the resolved-address floor. An admitted NAME is resolved once,
// after the policy and capability rows and before `allowed`; every answer is
// judged, and only the judged addresses are dialed.
// -----------------------------------------------------------------------------

/// The name the floor pins admit; the scripted resolver decides where it
/// points.
const FLOOR_HOST: &str = "upstream.test";

/// One `Https` destination over `host:port`, with the private-address
/// opt-in set to `private`.
fn floor_policy(host: &str, port: u16, private: bool) -> NetworkPolicy {
    NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse(host).unwrap(),
                vec![port],
                vec![Protocol::Https],
            )
            .unwrap()
            .with_private_addresses(private),
        ],
        false,
        false,
        None,
    )
    .unwrap()
}

/// A loopback echo server that counts the connections it accepts, so a pin
/// can prove an address was never dialed.
async fn spawn_counting_echo() -> (u16, Arc<std::sync::atomic::AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let accepted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = accepted.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            tokio::spawn(async move {
                let (mut r, mut w) = stream.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    (port, accepted)
}

fn metadata_address() -> std::net::IpAddr {
    "169.254.169.254".parse().unwrap() // private-address: fixture
}

fn loopback() -> std::net::IpAddr {
    std::net::Ipv4Addr::LOCALHOST.into()
}

/// A resolver seam that answers every name with `answer` (on the asked
/// port).
fn answering(
    answer: Vec<std::net::IpAddr>,
) -> impl Fn(String, u16) -> std::future::Ready<std::io::Result<Vec<std::net::SocketAddr>>>
+ Send
+ Sync
+ 'static {
    move |_host, port| {
        std::future::ready(Ok(answer
            .iter()
            .map(|ip| std::net::SocketAddr::new(*ip, port))
            .collect()))
    }
}

/// The CONNECT was refused with `reason` and never reached `allowed`.
async fn assert_denied_before_allowed(h: &Harness, status: &str, reason: &str) {
    // A resolution failure answers 502 (it may be transient, and clients
    // retry a 5xx); every other floor refusal is a final 403.
    let want = if reason == "dns_resolution_failed" {
        "502"
    } else {
        "403"
    };
    assert!(status.contains(want), "expected {want}, got {status:?}");
    let denied = wait_for_kind(&h.audit, "network.connection_denied").await;
    let payload =
        audit_proto::NetworkConnectionDeniedPayload::decode(denied[0].payload.as_slice()).unwrap();
    assert_eq!(payload.denial_reason, reason);
    assert!(
        entries_of_kind(&h.audit, "network.connection_allowed")
            .await
            .is_empty(),
        "a floor refusal never reads as allowed"
    );
}

/// The cloud-metadata address behind an admitted name is refused, audited
/// `destination_address_forbidden`, before `allowed`. Splice: removing the
/// floor call in `resolve_and_judge` reds it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_name_resolving_to_the_metadata_address_is_refused_before_allowed() {
    let h = build_floor_harness(|p| p.with_resolver_for_tests(answering(vec![metadata_address()])))
        .await;
    let (_sandbox, _user, _accept) =
        arm_sandbox_with_policy(&h, floor_policy(FLOOR_HOST, 443, false)).await;
    let (_client, status) = connect_and_request(&h.socket_path, FLOOR_HOST, 443).await;
    assert_denied_before_allowed(&h, &status, "destination_address_forbidden").await;
}

/// With the system resolver and no seam, `localhost` resolves to loopback and
/// the floor refuses it: the echo listening there is never dialed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn localhost_is_refused_by_the_floor_and_never_dialed() {
    let h = build_floor_harness(|p| p).await;
    let (echo_port, accepted) = spawn_counting_echo().await;
    let (_sandbox, _user, _accept) =
        arm_sandbox_with_policy(&h, floor_policy("localhost", echo_port, false)).await;
    let (_client, status) = connect_and_request(&h.socket_path, "localhost", echo_port).await;
    assert_denied_before_allowed(&h, &status, "destination_address_forbidden").await;
    assert_eq!(accepted.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// One forbidden address anywhere in the answer refuses the whole name,
/// whichever order the resolver gives (rr-egress-hardening-4): the live
/// loopback echo beside it (let past by the test seam) is never dialed.
/// Splice: judging only the first address reds the `[echo, forbidden]` order.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mixed_answer_is_refused_whole_in_either_order() {
    for forbidden_last in [true, false] {
        let answer = if forbidden_last {
            vec![loopback(), metadata_address()]
        } else {
            vec![metadata_address(), loopback()]
        };
        let h = build_floor_harness(move |p| {
            p.with_loopback_upstream_for_tests()
                .with_resolver_for_tests(answering(answer))
        })
        .await;
        let (echo_port, accepted) = spawn_counting_echo().await;
        let (_sandbox, _user, _accept) =
            arm_sandbox_with_policy(&h, floor_policy(FLOOR_HOST, echo_port, false)).await;
        let (_client, status) = connect_and_request(&h.socket_path, FLOOR_HOST, echo_port).await;
        assert_denied_before_allowed(&h, &status, "destination_address_forbidden").await;
        assert_eq!(
            accepted.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "forbidden_last = {forbidden_last}"
        );
    }
}

/// A private address is dialed only under the admitting destination's
/// opt-in: without it the name is refused `destination_address_private`;
/// with it the tunnel opens (to the loopback echo listed first).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_private_answer_needs_the_destinations_opt_in() {
    let lan: std::net::IpAddr = "10.0.0.1".parse().unwrap(); // private-address: fixture
    for private in [false, true] {
        let h = build_floor_harness(move |p| {
            p.with_loopback_upstream_for_tests()
                .with_resolver_for_tests(answering(vec![loopback(), lan]))
        })
        .await;
        let (echo_port, accepted) = spawn_counting_echo().await;
        let (_sandbox, _user, _accept) =
            arm_sandbox_with_policy(&h, floor_policy(FLOOR_HOST, echo_port, private)).await;
        let (_client, status) = connect_and_request(&h.socket_path, FLOOR_HOST, echo_port).await;
        if private {
            assert!(status.contains("200"), "opted in: {status:?}");
            wait_for_kind(&h.audit, "network.connection_allowed").await;
            assert_eq!(accepted.load(std::sync::atomic::Ordering::SeqCst), 1);
        } else {
            assert_denied_before_allowed(&h, &status, "destination_address_private").await;
            assert_eq!(accepted.load(std::sync::atomic::Ordering::SeqCst), 0);
        }
    }
}

/// A name with no answer, or a resolver error, is refused
/// `dns_resolution_failed` before `allowed` (it was recorded after `allowed`
/// before future/0158), and answers `502` as it did then, so a client that
/// retries on 5xx still retries a transient resolver failure.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unresolvable_name_is_refused_before_allowed() {
    for empty in [true, false] {
        let h = build_floor_harness(move |p| {
            p.with_resolver_for_tests(move |_host, _port| {
                std::future::ready(if empty {
                    Ok(Vec::new())
                } else {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "no such host",
                    ))
                })
            })
        })
        .await;
        let (_sandbox, _user, _accept) =
            arm_sandbox_with_policy(&h, floor_policy(FLOOR_HOST, 443, false)).await;
        let (_client, status) = connect_and_request(&h.socket_path, FLOOR_HOST, 443).await;
        assert_denied_before_allowed(&h, &status, "dns_resolution_failed").await;
    }
}

/// The #786 review's F6 (the operator's ruling rr-main-findings-2): a name
/// whose resolver never answers is refused `dns_resolution_failed` (`502`) at
/// the resolve deadline, and the lookup KEEPS the connection's in-flight
/// permit until the resolver returns, then releases it. Both orderings, on a
/// one-permit proxy:
/// - the deadline first: after the `502` and the connection's close, a second
///   connection is refused at the cap (the lookup holds the permit); once the
///   resolver returns, a connection is served again;
/// - the resolver first (it fails at once): the permit is free as soon as the
///   connection closes.
///
/// The stand-in resolver and the system one share the lookup task that
/// holds the permit (`resolve_and_judge`); the one line this pin does not
/// observe is the system branch's own future (`lookup_host`), which needs a
/// resolver that never answers.
///
/// Splices: the deadline removed (the first request never answers, red at
/// PATIENCE), and the lookup's share of the permit dropped (the second
/// connection is served while the lookup still runs, red).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_resolve_deadline_refuses_while_the_lookup_keeps_its_permit() {
    const PATIENCE: Duration = Duration::from_secs(10);
    for deadline_first in [true, false] {
        let release = Arc::new(tokio::sync::Notify::new());
        let on_release = release.clone();
        let first = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let h = build_harness_inner(Some((Duration::from_secs(5), 1)), move |p| {
            p.with_resolve_deadline_for_tests(Duration::from_millis(200))
                .with_resolver_for_tests(move |_host, _port| {
                    let hold =
                        deadline_first && first.swap(false, std::sync::atomic::Ordering::SeqCst);
                    let on_release = on_release.clone();
                    async move {
                        if hold {
                            on_release.notified().await;
                        }
                        Err(std::io::Error::other("no answer"))
                    }
                })
        })
        .await;
        let (_sandbox, _user, _accept) =
            arm_sandbox_with_policy(&h, floor_policy(FLOOR_HOST, 443, false)).await;

        let (mut client, status) = tokio::time::timeout(
            PATIENCE,
            connect_and_request(&h.socket_path, FLOOR_HOST, 443),
        )
        .await
        .unwrap_or_else(|_| panic!("deadline_first = {deadline_first}: no answer within PATIENCE"));
        assert_denied_before_allowed(&h, &status, "dns_resolution_failed").await;
        // The connection itself has ended: whatever holds the permit now is
        // the lookup.
        let mut rest = Vec::new();
        tokio::time::timeout(PATIENCE, client.read_to_end(&mut rest))
            .await
            .expect("the refused connection closes")
            .unwrap();
        drop(client);

        let next = connect_and_request_tolerant(&h.socket_path, FLOOR_HOST, 443).await;
        if deadline_first {
            assert_eq!(
                next, "",
                "the lookup the deadline gave up on still holds the only permit"
            );
            release.notify_one();
        } else {
            assert!(
                next.contains("502"),
                "a lookup that ended releases the permit with its connection: {next:?}"
            );
            continue;
        }
        let mut served_again = false;
        for _ in 0..100 {
            let status = connect_and_request_tolerant(&h.socket_path, FLOOR_HOST, 443).await;
            if status.contains("502") {
                served_again = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            served_again,
            "the permit is released once the lingering lookup returns"
        );
    }
}

/// THE ORDER PIN: a revocation that lands while the name resolves is
/// refused before `allowed` — the revocation receiver is subscribed before
/// row 6, and the re-check after resolution (row 6g) reads it. Splices: the
/// subscription moved below the resolution, or row 6g deleted, each red
/// (the first opens the tunnel; the second writes `allowed` before the cut).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_revocation_during_resolution_is_refused_before_allowed() {
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let (on_enter, on_release) = (entered.clone(), release.clone());
    let h = build_floor_harness(move |p| {
        p.with_loopback_upstream_for_tests()
            .with_resolver_for_tests(move |_host, port| {
                let (on_enter, on_release) = (on_enter.clone(), on_release.clone());
                async move {
                    on_enter.notify_one();
                    on_release.notified().await;
                    Ok(vec![std::net::SocketAddr::new(loopback(), port)])
                }
            })
    })
    .await;
    let (echo_port, accepted) = spawn_counting_echo().await;
    let armed = arm_sandbox_with_dial(&h, floor_policy(FLOOR_HOST, echo_port, false), None).await;
    let socket = h.socket_path.clone();
    let client =
        tokio::spawn(async move { connect_and_request(&socket, FLOOR_HOST, echo_port).await });
    entered.notified().await;
    h.engine
        .revoke(
            armed.network_policy,
            "revoked during resolution".into(),
            armed.session,
        )
        .await
        .unwrap();
    release.notify_one();
    let (_client, status) = client.await.unwrap();
    assert_denied_before_allowed(&h, &status, "capability_revoked").await;
    assert_eq!(accepted.load(std::sync::atomic::Ordering::SeqCst), 0);
}
