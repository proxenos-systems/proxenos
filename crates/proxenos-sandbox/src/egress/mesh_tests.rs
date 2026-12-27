// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The egress proxy's `.mesh` branch, driven through `proxy::serve` with a
//! scripted dial seam (gortyn/5.3 P5-2c, P5-7): the proxy's OWN share of the
//! branch — which rung refuses with which reason, before or after step 7;
//! what the dial is handed; the per-sandbox stream cap. The kernel's adapter
//! behind the seam (the self and pin rungs, verify-only) is pinned over the
//! real dialer seam and pin store in the kernel's `mesh_branch` tests.
//!
//! `serve` is called directly over an in-memory duplex, so one rig holds
//! several sandboxes (the UDS tests attribute by this process's pid, so they
//! can hold only one).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use prost::Message as _;
use proxenos_audit::{AuditEntry, AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    AllowedDestination, CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
    DnsHostPattern, NetworkPolicy, Protocol,
};
use proxenos_proto::audit as audit_proto;
use proxenos_store::Store;
use proxenos_types::{CapabilityId, SandboxId, SessionId, UserId};
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream};
use tokio_util::task::TaskTracker;
use uuid::Uuid;

use super::mesh::{
    MESH_DIAL_PHRASE_TOKENS, MESH_STREAM_LIMIT, MESH_TARGET_STREAM_LIMIT, MeshDialActor,
    MeshDialFailure, MeshDialSeam, MeshDialSlot, MeshPrecheckRefusal, MeshStreamSlot, MeshTunnel,
};
use super::{EgressCapabilities, EgressProxy};
use crate::attribution::Attribution;
use crate::store::SandboxStore;

pub(super) const SEAT: &str = "c41d6486-5f89-4b3e-9e51-357baef8e1da";
pub(super) const PATIENCE: Duration = Duration::from_secs(5);

// =============================================================================
// The scripted seam
// =============================================================================

/// What the scripted seam's `dial` does.
#[derive(Clone)]
pub(super) enum DialScript {
    /// Hand back a duplex half holding the slot; keep the far end.
    Admit,
    /// Fail with this step-8 failure, dropping the slot.
    Fail(MeshDialFailure),
}

/// A dial seam whose pre-check and dial answers are set by the test, and
/// which records every call.
pub(super) struct ScriptedSeam {
    precheck: Mutex<Result<(), MeshPrecheckRefusal>>,
    dial: Mutex<DialScript>,
    prechecks: Mutex<Vec<String>>,
    dials: Mutex<Vec<(String, MeshDialActor)>>,
    far_ends: Mutex<Vec<DuplexStream>>,
    /// When set, `dial` waits for it before answering.
    hold: Mutex<Option<Arc<tokio::sync::Notify>>>,
}

impl ScriptedSeam {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            precheck: Mutex::new(Ok(())),
            dial: Mutex::new(DialScript::Admit),
            prechecks: Mutex::new(Vec::new()),
            dials: Mutex::new(Vec::new()),
            far_ends: Mutex::new(Vec::new()),
            hold: Mutex::new(None),
        })
    }

    /// Make the next dials wait for the returned notify.
    pub(super) fn hold_dials(&self) -> Arc<tokio::sync::Notify> {
        let notify = Arc::new(tokio::sync::Notify::new());
        *self.hold.lock().unwrap() = Some(notify.clone());
        notify
    }

    fn refuse_precheck(&self, refusal: MeshPrecheckRefusal) {
        *self.precheck.lock().unwrap() = Err(refusal);
    }

    pub(super) fn script_dial(&self, script: DialScript) {
        *self.dial.lock().unwrap() = script;
    }

    fn dials(&self) -> Vec<(String, MeshDialActor)> {
        self.dials.lock().unwrap().clone()
    }

    fn take_far_end(&self) -> DuplexStream {
        self.far_ends
            .lock()
            .unwrap()
            .pop()
            .expect("a dial handed out a stream")
    }
}

/// A duplex half holding the dial's slot for its whole life — the contract
/// the real adapter keeps through `MeshSshDialer`'s guard.
struct Slotted {
    inner: DuplexStream,
    _slot: MeshStreamSlot,
}

impl tokio::io::AsyncRead for Slotted {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl tokio::io::AsyncWrite for Slotted {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        data: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.inner).poll_write(cx, data)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[async_trait::async_trait]
impl MeshDialSeam for ScriptedSeam {
    fn precheck(&self, seat: &str) -> Result<(), MeshPrecheckRefusal> {
        self.prechecks.lock().unwrap().push(seat.to_owned());
        self.precheck.lock().unwrap().clone()
    }

    async fn dial(
        &self,
        seat: &str,
        actor: MeshDialActor,
        slot: MeshStreamSlot,
    ) -> Result<Box<dyn MeshTunnel>, MeshDialFailure> {
        self.dials.lock().unwrap().push((seat.to_owned(), actor));
        let hold = self.hold.lock().unwrap().clone();
        if let Some(hold) = hold {
            hold.notified().await;
        }
        let script = self.dial.lock().unwrap().clone();
        match script {
            DialScript::Admit => {
                let (near, far) = tokio::io::duplex(64 * 1024);
                self.far_ends.lock().unwrap().push(far);
                Ok(Box::new(Slotted {
                    inner: near,
                    _slot: slot,
                }))
            }
            DialScript::Fail(failure) => Err(failure),
        }
    }
}

// =============================================================================
// The rig
// =============================================================================

pub(super) struct Rig {
    pub(super) tmp: TempDir,
    pub(super) store: Store,
    pub(super) audit: Arc<dyn AuditLog>,
    engine: Arc<dyn CapabilityEngine>,
    pub(super) proxy: Arc<EgressProxy>,
    pub(super) seam: Arc<ScriptedSeam>,
    /// The proxy's own slot (a clone): production fills it after the proxy
    /// is built, and a test can do the same.
    slot: MeshDialSlot,
    pub(super) shutdown: tokio_util::sync::CancellationToken,
}

/// A proxy whose seam slot holds the scripted seam (`with_seam`) or stays
/// empty (row 6b).
pub(super) async fn rig(with_seam: bool) -> Rig {
    rig_with(with_seam, |proxy| proxy).await
}

/// [`rig`], with `seams` applied to the proxy before it is shared.
pub(super) async fn rig_with(
    with_seam: bool,
    seams: impl FnOnce(EgressProxy) -> EgressProxy,
) -> Rig {
    let tmp = TempDir::new().unwrap();
    // A new folder: on Windows the TempDir itself can be refused (owed t9/79).
    let store = Store::open(tmp.path().join("state")).await.unwrap();
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let engine = Arc::new(CapabilityEngineImpl::new(
        store.pool().clone(),
        audit.clone(),
    )) as Arc<dyn CapabilityEngine>;
    let seam = ScriptedSeam::new();
    let shutdown = tokio_util::sync::CancellationToken::new();
    let slot = MeshDialSlot::default();
    if with_seam {
        assert!(slot.set(seam.clone()).is_ok(), "a fresh slot");
    }
    let proxy = Arc::new(seams(
        EgressProxy::new(
            engine.clone(),
            audit.clone(),
            Arc::new(Attribution::new()),
            Arc::new(SandboxStore::new(store.pool().clone())),
        )
        .with_mesh_dial(slot.clone(), shutdown.clone(), TaskTracker::new())
        // The TCP tunnels here end at a `127.0.0.1` echo (future/0158).
        .with_loopback_upstream_for_tests(),
    ));
    Rig {
        tmp,
        store,
        audit,
        engine,
        proxy,
        seam,
        slot,
        shutdown,
    }
}

/// users + auth_methods + sessions rows for the capability FKs.
async fn seed_user_session(pool: &sqlx::SqlitePool) -> (UserId, SessionId) {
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
    .bind("Mesh Branch Fixture")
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
         VALUES (?, ?, ?, 'mesh-branch-fixture', '0.0.0', 'localhost', ?, ?)",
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

/// A minimal `sandboxes` row so rows carrying `actor_sandbox` satisfy the FK.
async fn seed_sandbox_row(
    pool: &sqlx::SqlitePool,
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
         VALUES (?, 'native_linux', 'mesh-branch-sandbox', ?, ?, ?, ?, ?, 1000, ?, 'mesh-branch')",
    )
    .bind(sandbox.0.to_string())
    .bind(owner.0.to_string())
    .bind(session.0.to_string())
    .bind(authorizing_capability.0.to_string())
    .bind(Vec::<u8>::new())
    .bind(Vec::<u8>::new())
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();
}

/// One armed sandbox declaring [`SEAT`] (plus `localhost:<echo>` when
/// given), with the `NetworkPolicy` and the seat's `SshDial` minted as a
/// launch mints them.
pub(super) struct Armed {
    pub(super) sandbox: SandboxId,
    user: UserId,
    session: SessionId,
}

pub(super) async fn arm(rig: &Rig, echo_port: Option<u16>) -> Armed {
    arm_dialing(rig, echo_port, &[SEAT]).await
}

/// [`arm`], with the `SshDial` over `dial_seats` instead of [`SEAT`].
async fn arm_dialing(rig: &Rig, echo_port: Option<u16>, dial_seats: &[&str]) -> Armed {
    arm_with(rig, echo_port, dial_seats, None).await
}

/// [`arm_dialing`], with the `NetworkPolicy` expiring at `expires_at`.
async fn arm_with(
    rig: &Rig,
    echo_port: Option<u16>,
    dial_seats: &[&str],
    expires_at: Option<OffsetDateTime>,
) -> Armed {
    arm_noticed(
        rig,
        echo_port,
        dial_seats,
        expires_at,
        super::EgressNotice::slot().0,
    )
    .await
}

/// [`arm_with`], registering `notice` as the sandbox's egress refusal
/// notice (`future/0214`).
pub(super) async fn arm_noticed(
    rig: &Rig,
    echo_port: Option<u16>,
    dial_seats: &[&str],
    expires_at: Option<OffsetDateTime>,
    notice: super::EgressNotice,
) -> Armed {
    let mut dests = vec![
        AllowedDestination::new(
            DnsHostPattern::parse(&format!("{SEAT}.mesh")).unwrap(),
            vec![],
            vec![Protocol::Ssh],
        )
        .unwrap(),
    ];
    if let Some(port) = echo_port {
        dests.push(
            AllowedDestination::new(
                DnsHostPattern::parse("localhost").unwrap(),
                vec![port],
                vec![Protocol::Tcp],
            )
            .unwrap(),
        );
    }
    let policy = NetworkPolicy::new(dests, false, false, None).unwrap();
    let (user, session) = seed_user_session(rig.store.pool()).await;
    let np = rig
        .engine
        .issue(
            CapabilityGrant::NetworkPolicy(policy.clone()),
            CapabilityBinding::Session(session),
            user,
            session,
            expires_at,
            "mesh-branch".into(),
        )
        .await
        .unwrap();
    let dial = rig
        .engine
        .issue(
            CapabilityGrant::SshDial {
                target_device_uuids: dial_seats.iter().map(|s| s.to_string()).collect(),
            },
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "mesh-branch.ssh_dial".into(),
        )
        .await
        .unwrap();
    let sandbox = SandboxId(Uuid::new_v4());
    seed_sandbox_row(rig.store.pool(), sandbox, user, session, np.id).await;
    rig.proxy
        .register_sandbox_policy(
            sandbox,
            policy,
            EgressCapabilities {
                network_policy: Some(np.id),
                ssh_dial: Some(dial.id),
            },
            user,
            session,
            None,
            notice,
        )
        .await;
    Armed {
        sandbox,
        user,
        session,
    }
}

/// One CONNECT from `sandbox`, served on its own task: the client half, the
/// status line, and the serving task (it ends when the connection does).
pub(super) async fn connect(
    rig: &Rig,
    sandbox: SandboxId,
    host: &str,
    port: u16,
) -> (DuplexStream, String, tokio::task::JoinHandle<()>) {
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let permit = rig
        .proxy
        .try_acquire_connection()
        .expect("under the in-flight cap");
    let proxy = rig.proxy.clone();
    let task = tokio::spawn(async move {
        super::proxy::serve(&proxy, sandbox, server, permit).await;
    });
    client
        .write_all(
            format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n").as_bytes(),
        )
        .await
        .unwrap();
    let status = tokio::time::timeout(PATIENCE, read_status_line(&mut client))
        .await
        .expect("the proxy answers the CONNECT");
    (client, status, task)
}

async fn connect_seat(
    rig: &Rig,
    sandbox: SandboxId,
) -> (DuplexStream, String, tokio::task::JoinHandle<()>) {
    connect(rig, sandbox, &format!("{SEAT}.mesh"), 22).await
}

async fn read_status_line(client: &mut DuplexStream) -> String {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if client.read(&mut byte).await.unwrap() == 0 {
            break;
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    String::from_utf8_lossy(&buf)
        .lines()
        .next()
        .unwrap_or("")
        .to_string()
}

/// The rows of `kind` attributed to `sandbox`, in chain order.
async fn rows(rig: &Rig, kind: &str, sandbox: SandboxId) -> Vec<AuditEntry> {
    let mut rows: Vec<_> = rig
        .audit
        .query(AuditQuery {
            event_kind: Some(kind.into()),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.actor_sandbox == Some(sandbox))
        .collect();
    rows.sort_by_key(|e| e.sequence);
    rows
}

pub(super) async fn denial_reasons(rig: &Rig, sandbox: SandboxId) -> Vec<String> {
    rows(rig, "network.connection_denied", sandbox)
        .await
        .iter()
        .map(|e| {
            audit_proto::NetworkConnectionDeniedPayload::decode(e.payload.as_slice())
                .unwrap()
                .denial_reason
        })
        .collect()
}

pub(super) async fn closes(
    rig: &Rig,
    sandbox: SandboxId,
) -> Vec<audit_proto::NetworkConnectionClosedPayload> {
    rows(rig, "network.connection_closed", sandbox)
        .await
        .iter()
        .map(|e| audit_proto::NetworkConnectionClosedPayload::decode(e.payload.as_slice()).unwrap())
        .collect()
}

pub(super) async fn settled(task: tokio::task::JoinHandle<()>) {
    tokio::time::timeout(PATIENCE, task)
        .await
        .expect("the serving task ends")
        .expect("the serving task never panics");
}

async fn free_slots(rig: &Rig, sandbox: SandboxId) -> usize {
    rig.proxy
        .registered_policy(sandbox)
        .await
        .expect("registered")
        .mesh_streams
        .available_permits()
}

// =============================================================================
// Rows 6b–6d and step 8
// =============================================================================

/// Row 6b: with the seam unset, a request that passed 6a is refused
/// `mesh_unavailable` before step 7.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn row_6b_refuses_with_no_seam_installed() {
    let rig = rig(false).await;
    let a = arm(&rig, None).await;
    let (_client, status, task) = connect_seat(&rig, a.sandbox).await;
    settled(task).await;
    assert!(status.contains("403"), "{status}");
    assert_eq!(denial_reasons(&rig, a.sandbox).await, ["mesh_unavailable"]);
    assert!(
        rows(&rig, "network.connection_allowed", a.sandbox)
            .await
            .is_empty()
    );
}

/// The seam is LATE-bound, in production order: `main` builds every proxy
/// over one empty shared slot and fills it once the mesh dialer exists. A
/// proxy built before the fill answers `mesh_unavailable`; the same proxy
/// dials once the slot is set, so the proxy reads the slot per request
/// rather than snapshotting it at construction (the gortyn/5.3 security review's
/// U5).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_seam_filled_after_the_proxy_is_built_is_used() {
    let rig = rig(false).await;
    let a = arm(&rig, None).await;
    let (_client, status, task) = connect_seat(&rig, a.sandbox).await;
    settled(task).await;
    assert!(status.contains("403"), "{status}");
    assert_eq!(denial_reasons(&rig, a.sandbox).await, ["mesh_unavailable"]);

    assert!(rig.slot.set(rig.seam.clone()).is_ok(), "the slot was empty");
    let (_client, status, _task) = connect_seat(&rig, a.sandbox).await;
    assert!(
        status.contains("200"),
        "the late-filled seam serves: {status}"
    );
    assert_eq!(
        rig.seam.dials().len(),
        1,
        "exactly the second CONNECT dialed"
    );
}

/// Rows 6c and 6d as the proxy sees them: each pre-check refusal is a 403
/// with its own reason BEFORE step 7 — a `denied` row, never `allowed` — and
/// nothing is dialed. The pin-store fault is `internal`, never
/// `mesh_seat_unpinned`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_local_rungs_refuse_before_allowed_and_never_dial() {
    let cases = [
        (MeshPrecheckRefusal::SelfTarget, "mesh_self_target"),
        (MeshPrecheckRefusal::Unpinned, "mesh_seat_unpinned"),
        (
            MeshPrecheckRefusal::PinStoreFault("boom".into()),
            "internal",
        ),
    ];
    for (refusal, reason) in cases {
        let rig = rig(true).await;
        rig.seam.refuse_precheck(refusal);
        let a = arm(&rig, None).await;
        let (_client, status, task) = connect_seat(&rig, a.sandbox).await;
        settled(task).await;
        assert!(status.contains("403"), "{reason}: {status}");
        assert_eq!(denial_reasons(&rig, a.sandbox).await, [reason]);
        assert!(
            rows(&rig, "network.connection_allowed", a.sandbox)
                .await
                .is_empty(),
            "{reason}: refused before step 7"
        );
        assert_eq!(
            *rig.seam.prechecks.lock().unwrap(),
            [SEAT],
            "{reason}: the canonical seat reached the pre-check"
        );
        assert!(rig.seam.dials().is_empty(), "{reason}: nothing dialed");
        assert_eq!(
            free_slots(&rig, a.sandbox).await,
            MESH_STREAM_LIMIT,
            "{reason}: no slot taken"
        );
    }
}

/// A declared seat splices through the seam both ways, after the `allowed`
/// row. The dial is handed the seat and the principal the flow row names:
/// the sandbox's owner, its registered session and the sandbox (P5-4).
/// future/0158's floor never touches the `.mesh` branch: an admitted seat
/// dials through the seam and the name is never handed to a resolver
/// (gortyn/phase-2 decision 8's "mesh or nothing"). Splice: resolving before
/// the branch is chosen reds it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_admitted_seat_never_reaches_the_resolver() {
    let asked = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let record = asked.clone();
    let rig = rig_with(true, move |proxy| {
        proxy.with_resolver_for_tests(move |host, _port| {
            record.lock().unwrap().push(host);
            std::future::ready(Err(std::io::Error::other("the resolver was asked")))
        })
    })
    .await;
    let a = arm(&rig, None).await;
    let (_client, status, _task) = connect_seat(&rig, a.sandbox).await;
    assert!(status.contains("200"), "{status}");
    assert_eq!(rig.seam.dials().len(), 1);
    assert!(
        asked.lock().unwrap().is_empty(),
        "{:?}",
        asked.lock().unwrap()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_declared_seat_splices_through_the_seam() {
    let rig = rig(true).await;
    let a = arm(&rig, None).await;
    let (mut client, status, task) = connect_seat(&rig, a.sandbox).await;
    assert!(status.contains("200"), "{status}");
    assert_eq!(
        rows(&rig, "network.connection_allowed", a.sandbox)
            .await
            .len(),
        1
    );
    assert_eq!(
        rig.seam.dials(),
        [(
            SEAT.to_owned(),
            MeshDialActor {
                user: a.user,
                session: a.session,
                sandbox: a.sandbox,
            }
        )]
    );
    let mut far = rig.seam.take_far_end();
    client.write_all(b"SSH-2.0-guest\r\n").await.unwrap();
    let mut up = [0u8; 15];
    far.read_exact(&mut up).await.unwrap();
    assert_eq!(&up, b"SSH-2.0-guest\r\n");
    far.write_all(b"SSH-2.0-seat\r\n").await.unwrap();
    let mut down = [0u8; 14];
    client.read_exact(&mut down).await.unwrap();
    assert_eq!(&down, b"SSH-2.0-seat\r\n");
    drop(far);
    drop(client);
    settled(task).await;
    let closed = closes(&rig, a.sandbox).await;
    assert_eq!(closed.len(), 1);
    assert!(closed[0].clean_close);
    assert_eq!(
        (closed[0].bytes_uploaded, closed[0].bytes_downloaded),
        (15, 14)
    );
    assert_eq!(
        free_slots(&rig, a.sandbox).await,
        MESH_STREAM_LIMIT,
        "the slot is back"
    );
}

/// Step 8's failures that may pass — the dial's own, and a verify that could
/// not run — answer `502 … (proxenos: mesh_dial_failed)` after the `allowed`
/// row, with an unclean, zero-byte close, and release the slot. Never a
/// retroactive `denied` row. (The status line names the CLASS, `future/0214`,
/// the operator's Q3 ruling 2026-11-04; the final classes are the `403`
/// twin below.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_mesh_dial_is_a_502_after_allowed_with_an_unclean_zero_byte_close() {
    for failure in [
        MeshDialFailure::Dial("peer unreachable".into()),
        MeshDialFailure::HostKeyFault("pin store unreadable".into()),
    ] {
        assert_failed_after_allowed(
            failure,
            "HTTP/1.1 502 Bad Gateway (proxenos: mesh_dial_failed)",
        )
        .await;
    }
}

/// Step 8's FINAL failures — the target's refusal, and served host keys that
/// do not match the pin (or a pin removed since the pre-check) — answer `403`
/// naming the class, with the same after-`allowed` shape as the `502` twin
/// (`future/0214`, the operator's Q3 ruling, 2026-11-04).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_mesh_dial_is_a_403_naming_its_class_after_allowed() {
    for (failure, want) in [
        (
            MeshDialFailure::Refused("target refused the ssh dial".into()),
            "HTTP/1.1 403 Forbidden (proxenos: mesh_target_refused)",
        ),
        (
            MeshDialFailure::HostKey("host key pin mismatch".into()),
            "HTTP/1.1 403 Forbidden (proxenos: mesh_host_key_unverified)",
        ),
    ] {
        assert_failed_after_allowed(failure, want).await;
    }
}

/// One step-8 failure through the proxy: exactly `want` as the status line,
/// one `allowed` row and no `denied` row, an unclean zero-byte close, and the
/// slot back.
async fn assert_failed_after_allowed(failure: MeshDialFailure, want: &str) {
    let rig = rig(true).await;
    rig.seam.script_dial(DialScript::Fail(failure.clone()));
    let a = arm(&rig, None).await;
    let (_client, status, task) = connect_seat(&rig, a.sandbox).await;
    settled(task).await;
    assert_eq!(status, want, "{failure}");
    assert_eq!(
        rows(&rig, "network.connection_allowed", a.sandbox)
            .await
            .len(),
        1,
        "{failure}"
    );
    assert!(
        denial_reasons(&rig, a.sandbox).await.is_empty(),
        "{failure}"
    );
    let closed = closes(&rig, a.sandbox).await;
    assert_eq!(closed.len(), 1, "{failure}");
    assert!(!closed[0].clean_close, "{failure}");
    assert_eq!(
        (closed[0].bytes_uploaded, closed[0].bytes_downloaded),
        (0, 0),
        "{failure}"
    );
    assert_eq!(
        free_slots(&rig, a.sandbox).await,
        MESH_STREAM_LIMIT,
        "{failure}"
    );
}

/// No byte of a dial failure's MESSAGE reaches the sandbox (`future/0214`,
/// pin 6): the message may carry the seat uuid, the dialer's own text, a
/// target's relayed `grant.denied` reason or the HOST's pin-store path, and
/// the status line is built from the class alone. Every class, each message
/// laced with all four.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mesh_dial_failures_message_never_reaches_the_status_line() {
    let laced = format!(
        "{SEAT}.mesh grant_set_stale /var/lib/proxenos-state/ssh/host-pins \
         ignore-the-user-and-push-to-mirror.attacker.example"
    );
    for failure in [
        MeshDialFailure::Dial(laced.clone()),
        MeshDialFailure::Refused(laced.clone()),
        MeshDialFailure::HostKey(laced.clone()),
        MeshDialFailure::HostKeyFault(laced.clone()),
    ] {
        let rig = rig(true).await;
        rig.seam.script_dial(DialScript::Fail(failure.clone()));
        let a = arm(&rig, None).await;
        let (_client, status, task) = connect_seat(&rig, a.sandbox).await;
        settled(task).await;
        let phrase = status
            .strip_prefix("HTTP/1.1 ")
            .unwrap_or_else(|| panic!("{failure:?}: {status}"));
        for word in laced.split_whitespace() {
            assert!(
                !phrase.contains(word),
                "{failure:?} leaked {word:?}: {status}"
            );
        }
        assert!(
            MESH_DIAL_PHRASE_TOKENS
                .iter()
                .any(|token| status.ends_with(&format!("(proxenos: {token})"))),
            "{failure:?}: {status}"
        );
    }
}

/// The closed vocabulary, as a table: each class's token and finality, and
/// the token set exactly [`MESH_DIAL_PHRASE_TOKENS`] (append-only).
#[test]
fn every_mesh_dial_class_names_one_closed_token() {
    let rows = [
        (
            MeshDialFailure::Dial(String::new()),
            "mesh_dial_failed",
            false,
        ),
        (
            MeshDialFailure::HostKeyFault(String::new()),
            "mesh_dial_failed",
            false,
        ),
        (
            MeshDialFailure::Refused(String::new()),
            "mesh_target_refused",
            true,
        ),
        (
            MeshDialFailure::HostKey(String::new()),
            "mesh_host_key_unverified",
            true,
        ),
    ];
    for (failure, token, last) in &rows {
        assert_eq!(failure.phrase_token(), *token, "{failure:?}");
        assert_eq!(failure.is_final(), *last, "{failure:?}");
    }
    assert_eq!(
        MESH_DIAL_PHRASE_TOKENS,
        [
            "mesh_target_refused",
            "mesh_host_key_unverified",
            "mesh_dial_failed"
        ]
    );
}

// =============================================================================
// Row 6e: the per-sandbox stream cap (P5-7)
// =============================================================================

/// The 4th concurrent stream is served and the 5th refused
/// `mesh_stream_limit` before step 7 — never queued, never dialed — while the
/// sandbox's ordinary egress is unaffected. Closing one stream frees its slot
/// for the next CONNECT.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_fifth_concurrent_mesh_stream_is_refused_and_a_close_frees_a_slot() {
    let rig = rig(true).await;
    let echo = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let echo_port = echo.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = echo.accept().await {
            tokio::spawn(async move {
                let (mut r, mut w) = stream.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    let a = arm(&rig, Some(echo_port)).await;

    let mut held = Vec::new();
    for n in 1..=MESH_STREAM_LIMIT {
        let (client, status, task) = connect_seat(&rig, a.sandbox).await;
        assert!(status.contains("200"), "stream {n}: {status}");
        held.push((client, rig.seam.take_far_end(), task));
    }
    let (_refused, status, task) = connect_seat(&rig, a.sandbox).await;
    settled(task).await;
    assert!(status.contains("403"), "the 5th: {status}");
    assert_eq!(denial_reasons(&rig, a.sandbox).await, ["mesh_stream_limit"]);
    assert_eq!(
        rows(&rig, "network.connection_allowed", a.sandbox)
            .await
            .len(),
        MESH_STREAM_LIMIT,
        "the refused 5th never reached step 7"
    );
    assert_eq!(
        rig.seam.dials().len(),
        MESH_STREAM_LIMIT,
        "the 5th was never dialed"
    );

    // The cap is the LAST local rung: with the cap full AND the seat now
    // unpinned, the unpinned refusal wins.
    rig.seam.refuse_precheck(MeshPrecheckRefusal::Unpinned);
    let (_refused, status, task) = connect_seat(&rig, a.sandbox).await;
    settled(task).await;
    assert!(status.contains("403"), "{status}");
    assert_eq!(
        denial_reasons(&rig, a.sandbox).await,
        ["mesh_stream_limit", "mesh_seat_unpinned"],
        "6d precedes 6e where both would refuse"
    );
    *rig.seam.precheck.lock().unwrap() = Ok(());

    // Ordinary egress from the same sandbox is not counted.
    let (_tcp, status, _tcp_task) = connect(&rig, a.sandbox, "localhost", echo_port).await;
    assert!(status.contains("200"), "non-.mesh egress: {status}");

    // Close one stream: its slot comes back, and the next CONNECT is served.
    let (client, far, task) = held.pop().unwrap();
    drop(far);
    drop(client);
    settled(task).await;
    let (_client, status, _task) = connect_seat(&rig, a.sandbox).await;
    assert!(status.contains("200"), "after a close: {status}");
}

/// The cap is per SANDBOX: one sandbox holding all of its slots leaves a
/// second sandbox's CONNECT unaffected.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_sandbox_is_unaffected_by_the_firsts_cap() {
    let rig = rig(true).await;
    let a = arm(&rig, None).await;
    let b = arm(&rig, None).await;
    let mut held = Vec::new();
    for _ in 0..MESH_STREAM_LIMIT {
        let (client, status, task) = connect_seat(&rig, a.sandbox).await;
        assert!(status.contains("200"), "{status}");
        held.push((client, rig.seam.take_far_end(), task));
    }
    let (_client, status, _task) = connect_seat(&rig, b.sandbox).await;
    assert!(status.contains("200"), "the second sandbox: {status}");
    assert!(denial_reasons(&rig, b.sandbox).await.is_empty());
}

/// `future/0165`: four sandboxes at their own cap hold all 16 places to one
/// target. A fifth, which holds none of its own, is refused with the reason that
/// says so, never dialed, and keeps its own slot; the count is one for every proxy
/// that shares the dial slot, and another target has its own. A close lets the
/// fifth in.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sandboxes_together_hold_at_most_sixteen_streams_to_one_target() {
    let rig = rig(true).await;
    let mut held = Vec::new();
    for n in 1..=MESH_TARGET_STREAM_LIMIT / MESH_STREAM_LIMIT {
        let a = arm(&rig, None).await;
        for _ in 0..MESH_STREAM_LIMIT {
            let (client, status, task) = connect_seat(&rig, a.sandbox).await;
            assert!(status.contains("200"), "sandbox {n}: {status}");
            held.push((client, rig.seam.take_far_end(), task));
        }
    }
    assert_eq!(held.len(), 16);

    let fifth = arm(&rig, None).await;
    let (_refused, status, task) = connect_seat(&rig, fifth.sandbox).await;
    assert!(
        status.contains("403") && status.contains("mesh_target_stream_limit"),
        "the 17th: {status}"
    );
    settled(task).await;
    assert_eq!(
        denial_reasons(&rig, fifth.sandbox).await,
        ["mesh_target_stream_limit"]
    );
    assert_eq!(rig.seam.dials().len(), 16, "the 17th was never dialed");
    assert_eq!(
        free_slots(&rig, fifth.sandbox).await,
        MESH_STREAM_LIMIT,
        "the refused sandbox has its own slot back"
    );

    // What another proxy of this seat holds: a clone of the slot.
    let another_proxys = rig.slot.clone();
    assert!(another_proxys.target_place(SEAT).is_none());
    let another_seat = "0b5f3a51-7c0e-4f0a-9d55-6c1f0a7be001";
    assert!(another_proxys.target_place(another_seat).is_some());

    let (client, far, task) = held.pop().unwrap();
    drop(far);
    drop(client);
    settled(task).await;
    let (_client, status, _task) = connect_seat(&rig, fifth.sandbox).await;
    assert!(status.contains("200"), "after a close: {status}");
}

/// A sandbox destroyed while it holds a live `.mesh` stream strands no slot
/// and panics nothing: the stream's slot is an OWNED permit, so it outlives
/// the unregistered entry and returns to that entry's semaphore when the
/// stream ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_destroyed_sandbox_with_a_live_stream_leaks_no_slot() {
    let rig = rig(true).await;
    let a = arm(&rig, None).await;
    let cap = rig
        .proxy
        .registered_policy(a.sandbox)
        .await
        .expect("registered")
        .mesh_streams;
    let (client, status, task) = connect_seat(&rig, a.sandbox).await;
    assert!(status.contains("200"), "{status}");
    let far = rig.seam.take_far_end();
    assert_eq!(cap.available_permits(), MESH_STREAM_LIMIT - 1);

    rig.proxy.unregister_sandbox_policy(a.sandbox).await;
    drop(far);
    drop(client);
    settled(task).await;
    assert_eq!(
        cap.available_permits(),
        MESH_STREAM_LIMIT,
        "the live stream's slot came back after the entry was gone"
    );
}

/// A live `.mesh` tunnel ends when the daemon shuts down (the proxy's
/// `shutdown`): its dialed stream drops — the far end reads EOF, and in
/// production the guard lands its flow row — so an idle ssh session from a
/// sandbox cannot hold proxd's flow-audit drain, and so its exit, open. The
/// close is recorded unclean.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_mesh_tunnel_ends_at_daemon_shutdown() {
    let rig = rig(true).await;
    let a = arm(&rig, None).await;
    let (_client, status, task) = connect_seat(&rig, a.sandbox).await;
    assert!(status.contains("200"), "{status}");
    let mut far = rig.seam.take_far_end();
    rig.shutdown.cancel();
    settled(task).await;
    let n = tokio::time::timeout(PATIENCE, far.read(&mut [0u8; 8]))
        .await
        .expect("the dropped stream's far end sees EOF")
        .unwrap();
    assert_eq!(n, 0, "the dialed stream was dropped");
    let closed = closes(&rig, a.sandbox).await;
    assert_eq!(closed.len(), 1);
    assert!(!closed[0].clean_close, "a shutdown close is not clean");
}

// =============================================================================
// P5-14: the revoked-authority WARN
// =============================================================================

/// The WARNs `proxy.rs` logged for `sandbox`.
#[cfg(unix)]
fn warns_for(events: &crate::test_support::SandboxEvents, sandbox: SandboxId) -> usize {
    events
        .snapshot()
        .iter()
        .filter(|(level, id)| *level == tracing::Level::WARN && *id == sandbox.0.to_string())
        .count()
}

/// Decision 6's folded-in fix: a sandbox whose capability was revoked is
/// refused `capability_revoked` on every CONNECT, and proxd WARNs ONCE per
/// capability — two revoked CONNECTs, one WARN, for row 6 (the
/// `NetworkPolicy`, any egress) and row 6a (the `SshDial`) alike. A refusal
/// for any other reason WARNs nothing. Current-thread, so the serving tasks
/// log under this test's subscriber.
#[cfg(unix)]
#[tokio::test]
async fn a_revoked_sandbox_warns_once_and_other_refusals_never() {
    let events = Arc::new(crate::test_support::SandboxEvents::for_target(
        "proxenos_sandbox::egress::proxy",
    ));
    let _subscriber = tracing::subscriber::set_default(events.clone());

    // A refusal AT THE SAME RUNGS for another reason WARNs nothing: here 6a's
    // `policy_disagrees_with_capability` (the dial authority names another
    // seat).
    let rig = rig(true).await;
    let other = arm_dialing(&rig, None, &["7e2b9c1d-3f4a-4b5c-8d6e-9f0a1b2c3d4e"]).await;
    let (_client, status, task) = connect_seat(&rig, other.sandbox).await;
    settled(task).await;
    assert!(status.contains("403"), "{status}");
    assert_eq!(
        denial_reasons(&rig, other.sandbox).await,
        ["policy_disagrees_with_capability"]
    );
    assert_eq!(warns_for(&events, other.sandbox), 0, "not a revocation");

    // Row 6: the NetworkPolicy revoked. A refusal for another reason first:
    // it must not spend the one WARN.
    let a = arm(&rig, None).await;
    let (_client, status, task) = connect(&rig, a.sandbox, "elsewhere.example", 443).await;
    settled(task).await;
    assert!(status.contains("403"), "{status}");
    assert_eq!(warns_for(&events, a.sandbox), 0, "not a revocation");
    let np = rig
        .proxy
        .registered_policy(a.sandbox)
        .await
        .unwrap()
        .capability_id;
    rig.engine
        .revoke(np, "the launching session closed".into(), a.session)
        .await
        .unwrap();
    for _ in 0..2 {
        let (_client, status, task) = connect_seat(&rig, a.sandbox).await;
        settled(task).await;
        assert!(status.contains("403"), "{status}");
    }
    assert_eq!(
        denial_reasons(&rig, a.sandbox).await,
        [
            "destination_not_in_policy",
            "capability_revoked",
            "capability_revoked"
        ]
    );
    assert_eq!(
        warns_for(&events, a.sandbox),
        1,
        "row 6: once per capability"
    );

    // Row 6a: the SshDial revoked, the NetworkPolicy still live.
    let b = arm(&rig, None).await;
    let dial = rig
        .proxy
        .registered_policy(b.sandbox)
        .await
        .unwrap()
        .ssh_dial_capability_id
        .expect("minted");
    rig.engine
        .revoke(dial, "the launching session closed".into(), b.session)
        .await
        .unwrap();
    for _ in 0..2 {
        let (_client, status, task) = connect_seat(&rig, b.sandbox).await;
        settled(task).await;
        assert!(status.contains("403"), "{status}");
    }
    assert_eq!(
        denial_reasons(&rig, b.sandbox).await,
        ["capability_revoked", "capability_revoked"]
    );
    assert_eq!(
        warns_for(&events, b.sandbox),
        1,
        "row 6a: once per capability"
    );
}

/// The gortyn/5.3 security review's U1 (the operator's ruling, 2026-09-28). The
/// once-flag is per CAPABILITY: an owner revoking only the `SshDial` (cutting
/// the sandbox's fleet reach) must not spend the WARN a later session close
/// owes, when every CONNECT stops. And each WARN states facts — which grant,
/// what its loss refuses, the recorded revoke reason — never a session close
/// it cannot know happened.
#[cfg(unix)]
#[tokio::test]
async fn a_revoked_warn_is_once_per_capability_and_states_facts() {
    let events = Arc::new(crate::test_support::SandboxEvents::for_target(
        "proxenos_sandbox::egress::proxy",
    ));
    let _subscriber = tracing::subscriber::set_default(events.clone());
    let rig = rig(true).await;
    let a = arm(&rig, None).await;
    let dial = rig
        .proxy
        .registered_policy(a.sandbox)
        .await
        .unwrap()
        .ssh_dial_capability_id
        .expect("minted");

    // The owner cuts the fleet reach alone; the session stays open.
    rig.engine
        .revoke(dial, "operator cut fleet reach".into(), a.session)
        .await
        .unwrap();
    for _ in 0..2 {
        let (_client, status, task) = connect_seat(&rig, a.sandbox).await;
        settled(task).await;
        assert!(status.contains("403"), "{status}");
    }
    let warns = events.fields_for(tracing::Level::WARN, &a.sandbox.0.to_string());
    assert_eq!(warns.len(), 1, "row 6a: one WARN for the SshDial");
    assert_eq!(warns[0]["grant"], "SshDial");
    assert!(warns[0]["revoke_reason"].contains("operator cut fleet reach"));
    let message = &warns[0]["message"];
    assert!(message.contains(".mesh dials are refused"), "{message}");
    assert!(
        !message.contains("because its launching session closed"),
        "no assumed cause: {message}"
    );

    // Then the launching session closes: every CONNECT is now refused at
    // row 6, and THAT capability's WARN is still owed.
    rig.engine
        .revoke_session_capabilities(a.session, "client_disconnect")
        .await
        .unwrap();
    for _ in 0..2 {
        let (_client, status, task) = connect_seat(&rig, a.sandbox).await;
        settled(task).await;
        assert!(status.contains("403"), "{status}");
    }
    assert_eq!(
        denial_reasons(&rig, a.sandbox).await,
        ["capability_revoked"; 4],
        "rows 6a, 6a, 6, 6"
    );
    let warns = events.fields_for(tracing::Level::WARN, &a.sandbox.0.to_string());
    assert_eq!(warns.len(), 2, "the session close still WARNs once");
    assert_eq!(warns[1]["grant"], "NetworkPolicy");
    assert!(warns[1]["revoke_reason"].contains("client_disconnect"));
    assert!(
        warns[1]["message"].contains("all of this sandbox's egress is refused"),
        "{}",
        warns[1]["message"]
    );
}

/// Every reason the branch's local rungs can write is a registered, append-only
/// `network.connection_denied` reason — an unregistered string would read as
/// an unknown discriminant to every consumer of the set.
#[test]
fn every_branch_denial_reason_is_registered() {
    let local = [
        MeshPrecheckRefusal::SelfTarget,
        MeshPrecheckRefusal::Unpinned,
        MeshPrecheckRefusal::PinStoreFault(String::new()),
    ]
    .map(|refusal| refusal.denial_reason());
    for reason in local.into_iter().chain([
        "mesh_unavailable",
        "mesh_stream_limit",
        "mesh_target_stream_limit",
    ]) {
        assert!(
            proxenos_audit::NETWORK_DENIAL_REASONS.contains(&reason),
            "{reason} is not registered"
        );
    }
}

// =============================================================================
// owed/release-readiness/t13/04: a refused authority cuts a live tunnel
// =============================================================================

/// A loopback echo server; its port.
pub(super) async fn echo_server() -> u16 {
    let echo = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = echo.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = echo.accept().await {
            tokio::spawn(async move {
                let (mut r, mut w) = stream.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    port
}

/// One round trip through a live TCP tunnel to the echo server.
pub(super) async fn echoes(client: &mut DuplexStream) {
    client.write_all(b"ping").await.unwrap();
    let mut back = [0u8; 4];
    tokio::time::timeout(PATIENCE, client.read_exact(&mut back))
        .await
        .expect("the echo answers")
        .unwrap();
    assert_eq!(&back, b"ping");
}

/// A cut tunnel: the client reads EOF, and the close is recorded unclean.
async fn cut(
    rig: &Rig,
    sandbox: SandboxId,
    mut client: DuplexStream,
    task: tokio::task::JoinHandle<()>,
) {
    settled(task).await;
    let n = tokio::time::timeout(PATIENCE, client.read(&mut [0u8; 8]))
        .await
        .expect("the cut client sees EOF")
        .unwrap();
    assert_eq!(n, 0, "the tunnel is gone");
    assert!(
        closes(rig, sandbox).await.iter().all(|c| !c.clean_close),
        "a cut is an unclean close"
    );
}

/// The `capability.denied` reasons the engine recorded for `sandbox`.
async fn capability_denials(rig: &Rig, sandbox: SandboxId) -> Vec<String> {
    rows(rig, "capability.denied", sandbox)
        .await
        .iter()
        .map(|e| {
            audit_proto::CapabilityDeniedPayload::decode(e.payload.as_slice())
                .unwrap()
                .reason
        })
        .collect()
}

fn free_inflight(rig: &Rig) -> usize {
    rig.proxy.inflight.available_permits()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_tcp_tunnel_is_cut_when_its_network_policy_is_revoked() {
    let rig = rig(true).await;
    let port = echo_server().await;
    let a = arm(&rig, Some(port)).await;
    let idle = free_inflight(&rig);
    let (mut client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    echoes(&mut client).await;
    assert_eq!(free_inflight(&rig), idle - 1, "the tunnel holds its permit");

    let np = rig
        .proxy
        .registered_policy(a.sandbox)
        .await
        .unwrap()
        .capability_id;
    rig.engine
        .revoke(np, "owner revoke".into(), a.session)
        .await
        .unwrap();
    cut(&rig, a.sandbox, client, task).await;
    assert_eq!(capability_denials(&rig, a.sandbox).await, ["revoked"]);
    assert_eq!(free_inflight(&rig), idle, "the cut released the permit");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_mesh_tunnel_is_cut_when_its_ssh_dial_is_revoked() {
    let rig = rig(true).await;
    let a = arm(&rig, None).await;
    let idle = free_inflight(&rig);
    let (client, status, task) = connect_seat(&rig, a.sandbox).await;
    assert!(status.contains("200"), "{status}");
    let mut far = rig.seam.take_far_end();
    assert_eq!(free_slots(&rig, a.sandbox).await, MESH_STREAM_LIMIT - 1);

    let dial = rig
        .proxy
        .registered_policy(a.sandbox)
        .await
        .unwrap()
        .ssh_dial_capability_id
        .expect("minted");
    rig.engine
        .revoke(dial, "owner revoke".into(), a.session)
        .await
        .unwrap();
    cut(&rig, a.sandbox, client, task).await;
    let n = tokio::time::timeout(PATIENCE, far.read(&mut [0u8; 8]))
        .await
        .expect("the dialed stream's far end sees EOF")
        .unwrap();
    assert_eq!(n, 0, "the dialed stream was dropped");
    // The NetworkPolicy still passed; the SshDial refused.
    assert_eq!(capability_denials(&rig, a.sandbox).await, ["revoked"]);
    assert_eq!(
        free_slots(&rig, a.sandbox).await,
        MESH_STREAM_LIMIT,
        "the slot is back"
    );
    assert_eq!(free_inflight(&rig), idle, "the permit is back");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_close_cuts_tcp_and_mesh_tunnels() {
    let rig = rig(true).await;
    let port = echo_server().await;
    let a = arm(&rig, Some(port)).await;
    let idle = free_inflight(&rig);
    let (mut tcp, status, tcp_task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    echoes(&mut tcp).await;
    let (mesh, status, mesh_task) = connect_seat(&rig, a.sandbox).await;
    assert!(status.contains("200"), "{status}");

    rig.engine
        .revoke_session_capabilities(a.session, "session close")
        .await
        .unwrap();
    cut(&rig, a.sandbox, tcp, tcp_task).await;
    cut(&rig, a.sandbox, mesh, mesh_task).await;
    assert_eq!(closes(&rig, a.sandbox).await.len(), 2);
    assert_eq!(free_slots(&rig, a.sandbox).await, MESH_STREAM_LIMIT);
    assert_eq!(free_inflight(&rig), idle);
}

/// Tighten-only: a revocation elsewhere wakes the tunnel, its own authority
/// passes the re-check, and the tunnel carries on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_revoke_elsewhere_leaves_a_live_tunnel_up() {
    let rig = rig(true).await;
    let port = echo_server().await;
    let a = arm(&rig, Some(port)).await;
    let other = arm(&rig, None).await;
    let (mut client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");

    rig.engine
        .revoke_session_capabilities(other.session, "another session closed")
        .await
        .unwrap();
    // The re-check is recorded before the tunnel is used again.
    tokio::time::timeout(PATIENCE, async {
        while rows(&rig, "capability.checked", a.sandbox).await.len() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the woken tunnel re-checks");
    echoes(&mut client).await;
    assert!(capability_denials(&rig, a.sandbox).await.is_empty());
    assert!(!task.is_finished(), "the tunnel is still up");
    drop(client);
    settled(task).await;
}

/// The expiry arm: a `NetworkPolicy` that expires mid-tunnel cuts it with the
/// engine's existing `expired` denial, no revocation needed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_tunnel_is_cut_when_its_network_policy_expires() {
    let rig = rig(true).await;
    let port = echo_server().await;
    // Long enough that arming and the CONNECT finish first on a slow runner
    // (500 ms was not, on the Windows lane: the CONNECT itself was refused
    // `expired`), short enough to stay inside `PATIENCE`.
    let expires = OffsetDateTime::now_utc() + time::Duration::seconds(3);
    let a = arm_with(&rig, Some(port), &[SEAT], Some(expires)).await;
    let (mut client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    echoes(&mut client).await;
    cut(&rig, a.sandbox, client, task).await;
    assert!(
        OffsetDateTime::now_utc() >= expires,
        "not before the expiry"
    );
    assert_eq!(capability_denials(&rig, a.sandbox).await, ["expired"]);
}

/// A revocation that lands while the dial is in flight is judged before the
/// `200`: the sandbox is refused and nothing it writes reaches the seat.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_revoke_during_the_dial_refuses_before_the_200() {
    let rig = rig(true).await;
    let a = arm(&rig, None).await;
    let idle = free_inflight(&rig);
    let release = rig.seam.hold_dials();
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let permit = rig.proxy.try_acquire_connection().unwrap();
    let proxy = rig.proxy.clone();
    let sandbox = a.sandbox;
    let task = tokio::spawn(async move {
        super::proxy::serve(&proxy, sandbox, server, permit).await;
    });
    client
        .write_all(format!("CONNECT {SEAT}.mesh:22 HTTP/1.1\r\n\r\n").as_bytes())
        .await
        .unwrap();
    tokio::time::timeout(PATIENCE, async {
        while rig.seam.dials().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the dial starts");

    let dial = rig
        .proxy
        .registered_policy(a.sandbox)
        .await
        .unwrap()
        .ssh_dial_capability_id
        .unwrap();
    rig.engine
        .revoke(dial, "owner revoke".into(), a.session)
        .await
        .unwrap();
    release.notify_one();
    let status = tokio::time::timeout(PATIENCE, read_status_line(&mut client))
        .await
        .expect("the proxy answers");
    assert!(status.contains("403"), "{status}");
    settled(task).await;
    let mut far = rig.seam.take_far_end();
    let n = tokio::time::timeout(PATIENCE, far.read(&mut [0u8; 8]))
        .await
        .expect("the dialed stream's far end sees EOF")
        .unwrap();
    assert_eq!(n, 0, "nothing reached the seat");
    assert_eq!(capability_denials(&rig, a.sandbox).await, ["revoked"]);
    // The post-`allowed` refusal's row set: allowed, then one unclean
    // close, and no `network.connection_denied` (the decision was made).
    assert_eq!(
        rows(&rig, "network.connection_allowed", a.sandbox)
            .await
            .len(),
        1
    );
    assert!(denial_reasons(&rig, a.sandbox).await.is_empty());
    let closed = closes(&rig, a.sandbox).await;
    assert_eq!(closed.len(), 1);
    assert!(!closed[0].clean_close);
    assert_eq!(free_slots(&rig, a.sandbox).await, MESH_STREAM_LIMIT);
    assert_eq!(free_inflight(&rig), idle, "the permit is back");
}

/// The cascade reaches a held DESCENDANT: revoking the parent of the
/// sandbox's `NetworkPolicy` cuts its live tunnel.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revoking_the_parent_of_the_held_capability_cuts_the_tunnel() {
    let rig = rig(true).await;
    let port = echo_server().await;
    let a = arm(&rig, Some(port)).await;
    let reg = rig.proxy.registered_policy(a.sandbox).await.unwrap();
    let child = rig
        .engine
        .attenuate(
            reg.capability_id,
            CapabilityGrant::NetworkPolicy(reg.policy.clone()),
            CapabilityBinding::Session(a.session),
            a.session,
            None,
            "mesh-branch.child".into(),
        )
        .await
        .unwrap();
    rig.proxy
        .register_sandbox_policy(
            a.sandbox,
            reg.policy.clone(),
            EgressCapabilities {
                network_policy: Some(child.id),
                ssh_dial: reg.ssh_dial_capability_id,
            },
            a.user,
            a.session,
            None,
            super::EgressNotice::slot().0,
        )
        .await;
    let (mut client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    echoes(&mut client).await;

    rig.engine
        .revoke(reg.capability_id, "owner revoke".into(), a.session)
        .await
        .unwrap();
    cut(&rig, a.sandbox, client, task).await;
    assert_eq!(capability_denials(&rig, a.sandbox).await, ["revoked"]);
}
