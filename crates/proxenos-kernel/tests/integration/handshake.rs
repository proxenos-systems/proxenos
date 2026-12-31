// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! In-process exercise of [`proxenos_kernel::handle_connection`].
//!
//! Uses real `Listener::bind` + `Connection::connect` against a tempdir
//! socket — `Connection::from_parts` is `pub(crate)`, so a raw
//! `UnixStream::pair()` shortcut isn't available, and going through the
//! listener has the side benefit of exercising peer-cred verification.
//!
//! Whole-module `cfg(unix)` (the attach_channel.rs idiom): the UDS
//! `Listener::bind` / `Connection::connect` surface doesn't exist on
//! Windows, and the consolidated binary must still compile there.

#![cfg(unix)]

use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant, default_templates,
    encode_grant,
};
use proxenos_credentials::backend::MemoryBackend;
use proxenos_credentials::{Broker, BrokerImpl};
use proxenos_identity::{IdentityStore, SqliteIdentityStore};
use proxenos_ipc::{Connection, Listener};
use proxenos_kernel::{Kernel, error_codes, handle_connection};
use proxenos_proto::ipc as proto;
use proxenos_store::Store;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

/// This harness's transport `EndpointId`. Non-zero so a snapshot binding it is
/// distinguishable from an unset field.
const GRANT_LOCAL_ENDPOINT: [u8; 32] = [0x5e; 32];

// The harness and its wire helpers are pub(crate): the other integration
// modules of this one binary (credentials, pools, …) drive the same live
// kernel over the same UDS listener — ONE shared harness, extended here,
// rather than a per-module fork (the kernel-dispatch kickoff's option 1,
// decided at the first Part-B module).
pub(crate) struct Harness {
    _state: TempDir,
    _sock: TempDir,
    socket_path: PathBuf,
    listener_task: tokio::task::JoinHandle<()>,
    pub(crate) kernel: Arc<Kernel>,
    pub(crate) store: Option<Store>,
    pub(crate) shutdown: CancellationToken,
    /// The membership handle the grant plane reads, so a test can enrol the
    /// seat the way the mesh supervisor's install gate would. `None` unless a
    /// plane was installed.
    grant_membership: Option<Arc<std::sync::RwLock<proxenos_mesh_cert::AuthorizedSet>>>,
}

/// Optional fillings for the constructor slots the plain harness leaves
/// empty. The real SQLite registries need the store pool + audit that only
/// exist inside `start_inner`, so they are requested by flag; caller-built
/// fakes (a sandbox registry, backend adapters) are passed as objects.
#[derive(Default)]
pub(crate) struct HarnessSeams {
    /// Wrap the capability engine so `instantiate_session_capabilities`
    /// fails. The ONE deterministic way to drive `handle_connection` off the
    /// happy path AFTER `open_session` has created durable state (M10/R33) —
    /// the alternative, a client that vanishes mid-handshake, races the
    /// socket buffer.
    pub(crate) fail_session_capability_instantiation: bool,
    /// Park the first recipe-launch `issue` call (label `recipe_launch.*`)
    /// before it reaches the engine
    /// (`owed/release-readiness/t13/11`): a launch past its `RecipeManage`
    /// gate, at its first pre-issue, while the test closes its session.
    pub(crate) hold_first_issue: Option<IssueHold>,
    /// Park the session close's `revoke_session_capabilities` before it
    /// reaches the engine (`owed/release-readiness/t13/22`): the teardown has
    /// fired its jobs' stops (step 8a) but not yet sealed the session.
    pub(crate) hold_session_revoke: Option<IssueHold>,
    pub(crate) pool_registry: bool,
    pub(crate) recipe_registry: bool,
    pub(crate) route_alias_registry: bool,
    pub(crate) sandbox_registry: Option<Arc<dyn proxenos_sandbox::SandboxRegistry>>,
    pub(crate) backend_adapters: Vec<Box<dyn proxenos_backends::BackendAdapter>>,
}

impl Harness {
    pub(crate) async fn start() -> Self {
        Self::start_inner(false, None, HarnessSeams::default()).await
    }

    pub(crate) async fn start_with_seams(seams: HarnessSeams) -> Self {
        Self::start_inner(false, None, seams).await
    }

    /// The same harness with a live [`proxenos_kernel::GrantPlane`] installed,
    /// seeded with NO subject — the state of a seat whose `users` table was
    /// empty at boot, which is the only state in which the handshake's latch
    /// is observable.
    pub(crate) async fn start_with_grant_plane() -> Self {
        Self::start_inner(true, None, HarnessSeams::default()).await
    }

    /// The same, over an EXISTING state dir — so a test can restart the daemon
    /// against a `users` table it has arranged, which is the only way to reach
    /// the ambiguous-seat case: a second row makes `get_or_create_local_user`
    /// refuse outright unless the connecting uid's `auth_methods` row already
    /// exists, and that row is only created by a prior real connection.
    async fn start_with_grant_plane_at(state: TempDir) -> Self {
        Self::start_inner(true, Some(state), HarnessSeams::default()).await
    }

    async fn start_inner(
        with_grant_plane: bool,
        reuse: Option<TempDir>,
        seams: HarnessSeams,
    ) -> Self {
        let state = match reuse {
            Some(dir) => dir,
            None => TempDir::new().unwrap(),
        };
        let store = Store::open(state.path()).await.unwrap();
        let audit: Arc<dyn AuditLog> =
            Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
        let identity: Arc<dyn IdentityStore> = Arc::new(SqliteIdentityStore::new(
            store.pool().clone(),
            audit.clone(),
        ));
        let engine = CapabilityEngineImpl::new(store.pool().clone(), audit.clone());
        engine
            .seed_default_templates(default_templates())
            .await
            .unwrap();
        let capabilities: Arc<dyn CapabilityEngine> = if seams.fail_session_capability_instantiation
            || seams.hold_first_issue.is_some()
            || seams.hold_session_revoke.is_some()
        {
            Arc::new(SeamEngine {
                inner: Arc::new(engine),
                fail_instantiate: seams.fail_session_capability_instantiation,
                hold_first_issue: std::sync::Mutex::new(seams.hold_first_issue),
                hold_session_revoke: std::sync::Mutex::new(seams.hold_session_revoke),
            })
        } else {
            Arc::new(engine)
        };
        let broker: Arc<dyn Broker> = Arc::new(BrokerImpl::new(
            store.pool().clone(),
            Box::new(MemoryBackend::new()),
            Arc::clone(&capabilities),
            audit.clone(),
        ));
        let credential_resolver = Arc::new(proxenos_credentials::CredentialResolver::new(
            broker.clone(),
        ));
        let backend_adapters: Arc<[Box<dyn proxenos_backends::BackendAdapter>]> =
            Arc::from(seams.backend_adapters);
        let pool_registry = seams.pool_registry.then(|| {
            Arc::new(proxenos_pools::SqlitePoolRegistry::new(
                store.pool().clone(),
                audit.clone(),
            )) as Arc<dyn proxenos_pools::PoolRegistry>
        });
        let recipe_registry = seams.recipe_registry.then(|| {
            Arc::new(proxenos_recipes::SqliteRecipeRegistry::new(
                store.pool().clone(),
                audit.clone(),
            )) as Arc<dyn proxenos_recipes::RecipeRegistry>
        });
        let route_alias_registry = seams.route_alias_registry.then(|| {
            Arc::new(proxenos_routing::SqliteRouteAliasRegistry::new(
                store.pool().clone(),
                audit.clone(),
            )) as Arc<dyn proxenos_routing::RouteAliasRegistry>
        });
        let grant_membership = with_grant_plane.then(|| {
            Arc::new(std::sync::RwLock::new(
                proxenos_mesh_cert::AuthorizedSet::default(),
            ))
        });
        let grants = grant_membership.clone().map(|membership| {
            Arc::new(proxenos_kernel::GrantPlane::new(
                Arc::new(proxenos_kernel::SqliteGrantLedger::new(
                    store.pool().clone(),
                )),
                membership,
                GRANT_LOCAL_ENDPOINT,
                // The seat has no owner row yet — exactly what `main` reads out
                // of `IdentityStore::seat_user()` on a daemon that has never
                // accepted a client.
                None,
                proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
                proxenos_kernel::EnforcePosture::Off,
            ))
        });
        let kernel = Arc::new(Kernel::new(
            identity,
            audit,
            capabilities,
            broker,
            seams.sandbox_registry,
            pool_registry,
            recipe_registry,
            route_alias_registry,
            std::sync::Arc::new(proxenos_routing::RouterState::new()),
            backend_adapters,
            credential_resolver,
            proxenos_routing::PolicyPreset::PreferLocal,
            proxenos_types::NodeId::local(),
            "0.0.1-test",
            grants,
        ));

        let sock = TempDir::new().unwrap();
        let socket_path = sock.path().join("proxenos.sock");
        let discovery_path = sock.path().join("socket-path");
        let listener = Listener::bind(socket_path.clone(), discovery_path)
            .await
            .unwrap();

        let shutdown = CancellationToken::new();
        let kernel_clone = kernel.clone();
        let shutdown_clone = shutdown.clone();
        let cancel_for_loop = shutdown.clone();
        let listener_task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    _ = cancel_for_loop.cancelled() => return,
                    res = listener.accept() => match res {
                        Ok((_peer, conn)) => {
                            let k = kernel_clone.clone();
                            let s = shutdown_clone.clone();
                            tokio::spawn(async move {
                                let _ = handle_connection(k, conn, s).await;
                            });
                        }
                        Err(_) => return,
                    }
                }
            }
        });

        Self {
            _state: state,
            _sock: sock,
            socket_path,
            listener_task,
            kernel,
            store: Some(store),
            shutdown,
            grant_membership,
        }
    }

    pub(crate) async fn connect(&self) -> Connection {
        Connection::connect(&self.socket_path).await.unwrap()
    }

    pub(crate) async fn shutdown(mut self) {
        self.shutdown.cancel();
        let _ = self.listener_task.await;
        if let Some(store) = self.store.take() {
            store.close().await;
        }
    }

    /// Shut down and hand back the state dir, so a caller can arrange the
    /// `users` table and restart against it.
    async fn shutdown_keeping_state(mut self) -> TempDir {
        self.shutdown.cancel();
        let _ = self.listener_task.await;
        if let Some(store) = self.store.take() {
            store.close().await;
        }
        self._state
    }
}

/// The checkpoints of a parked `issue` ([`HarnessSeams::hold_first_issue`]):
/// `entered` once the call arrives, and it reaches the engine only after
/// `release`; `returned` once the engine answered, with the answer in
/// `outcome`.
#[derive(Clone, Default)]
pub(crate) struct IssueHold {
    pub(crate) entered: Arc<tokio::sync::Notify>,
    pub(crate) release: Arc<tokio::sync::Notify>,
    pub(crate) returned: Arc<tokio::sync::Notify>,
    /// The engine's answer: the minted id, or the error's `Debug` form.
    pub(crate) outcome: Arc<std::sync::Mutex<Option<Result<proxenos_types::CapabilityId, String>>>>,
}

/// A [`CapabilityEngine`] that delegates everything, with two test seams.
/// `fail_instantiate` makes `instantiate_session_capabilities` always fail
/// (M10/R33: the post-`open_session` failure made deterministic, where the
/// real-world trigger, a client dying between `OpenSession` and the response,
/// surfacing as EPIPE on the write, depends on socket-buffer timing).
/// `hold_first_issue` parks the first `issue` before the engine sees it;
/// `hold_session_revoke` parks the session close's revoke the same way.
struct SeamEngine {
    inner: Arc<dyn CapabilityEngine>,
    fail_instantiate: bool,
    hold_first_issue: std::sync::Mutex<Option<IssueHold>>,
    hold_session_revoke: std::sync::Mutex<Option<IssueHold>>,
}

#[async_trait::async_trait]
impl CapabilityEngine for SeamEngine {
    async fn issue(
        &self,
        grant: CapabilityGrant,
        binding: CapabilityBinding,
        owner: proxenos_types::UserId,
        issued_by: proxenos_types::SessionId,
        expires_at: Option<time::OffsetDateTime>,
        label: String,
    ) -> Result<proxenos_capabilities::Capability, proxenos_capabilities::CapabilityError> {
        // Only a launch's pre-issue parks, so an earlier unrelated mint can
        // never take the hold.
        let hold = if label.starts_with("recipe_launch.") {
            self.hold_first_issue.lock().unwrap().take()
        } else {
            None
        };
        let Some(hold) = hold else {
            return self
                .inner
                .issue(grant, binding, owner, issued_by, expires_at, label)
                .await;
        };
        hold.entered.notify_one();
        hold.release.notified().await;
        let got = self
            .inner
            .issue(grant, binding, owner, issued_by, expires_at, label)
            .await;
        *hold.outcome.lock().unwrap() =
            Some(got.as_ref().map(|c| c.id).map_err(|e| format!("{e:?}")));
        hold.returned.notify_one();
        got
    }

    async fn issue_from_template(
        &self,
        template_id: proxenos_types::CapabilityTemplateId,
        binding: CapabilityBinding,
        owner: proxenos_types::UserId,
        issued_by: proxenos_types::SessionId,
    ) -> Result<proxenos_capabilities::Capability, proxenos_capabilities::CapabilityError> {
        self.inner
            .issue_from_template(template_id, binding, owner, issued_by)
            .await
    }

    async fn attenuate(
        &self,
        parent_id: proxenos_types::CapabilityId,
        child_grant: CapabilityGrant,
        binding: CapabilityBinding,
        issued_by: proxenos_types::SessionId,
        expires_at: Option<time::OffsetDateTime>,
        label: String,
    ) -> Result<proxenos_capabilities::Capability, proxenos_capabilities::CapabilityError> {
        self.inner
            .attenuate(
                parent_id,
                child_grant,
                binding,
                issued_by,
                expires_at,
                label,
            )
            .await
    }

    async fn revoke(
        &self,
        id: proxenos_types::CapabilityId,
        reason: String,
        actor_session: proxenos_types::SessionId,
    ) -> Result<u32, proxenos_capabilities::CapabilityError> {
        self.inner.revoke(id, reason, actor_session).await
    }

    async fn check(
        &self,
        id: proxenos_types::CapabilityId,
        required: &CapabilityGrant,
        context: proxenos_capabilities::CheckContext,
    ) -> Result<proxenos_capabilities::CapabilityCheckPass, proxenos_capabilities::CapabilityError>
    {
        self.inner.check(id, required, context).await
    }

    async fn get(
        &self,
        id: proxenos_types::CapabilityId,
    ) -> Result<Option<proxenos_capabilities::Capability>, proxenos_capabilities::CapabilityError>
    {
        self.inner.get(id).await
    }

    async fn list_for_session(
        &self,
        session: proxenos_types::SessionId,
    ) -> Result<Vec<proxenos_capabilities::Capability>, proxenos_capabilities::CapabilityError>
    {
        self.inner.list_for_session(session).await
    }

    async fn list_for_task(
        &self,
        task: proxenos_types::TaskId,
    ) -> Result<Vec<proxenos_capabilities::Capability>, proxenos_capabilities::CapabilityError>
    {
        self.inner.list_for_task(task).await
    }

    async fn list_for_user(
        &self,
        user: proxenos_types::UserId,
    ) -> Result<Vec<proxenos_capabilities::Capability>, proxenos_capabilities::CapabilityError>
    {
        self.inner.list_for_user(user).await
    }

    async fn list_live_user_bound(
        &self,
        user: proxenos_types::UserId,
        grant_kinds: &[&str],
    ) -> Result<Vec<proxenos_capabilities::Capability>, proxenos_capabilities::CapabilityError>
    {
        self.inner.list_live_user_bound(user, grant_kinds).await
    }

    async fn find_session_template(
        &self,
        role_id: &str,
        grant_kind: &str,
    ) -> Result<
        Option<proxenos_capabilities::CapabilityTemplate>,
        proxenos_capabilities::CapabilityError,
    > {
        self.inner.find_session_template(role_id, grant_kind).await
    }

    async fn instantiate_session_capabilities(
        &self,
        role_ids: &[String],
        owner: proxenos_types::UserId,
        session: proxenos_types::SessionId,
    ) -> Result<Vec<proxenos_types::CapabilityId>, proxenos_capabilities::CapabilityError> {
        if self.fail_instantiate {
            return Err(proxenos_capabilities::CapabilityError::NotFound);
        }
        self.inner
            .instantiate_session_capabilities(role_ids, owner, session)
            .await
    }

    async fn revoke_session_capabilities(
        &self,
        session: proxenos_types::SessionId,
        reason: &str,
    ) -> Result<u32, proxenos_capabilities::CapabilityError> {
        let hold = self.hold_session_revoke.lock().unwrap().take();
        if let Some(hold) = hold {
            hold.entered.notify_one();
            hold.release.notified().await;
        }
        self.inner
            .revoke_session_capabilities(session, reason)
            .await
    }

    fn revocations(&self) -> tokio::sync::watch::Receiver<u64> {
        self.inner.revocations()
    }
}

pub(crate) fn open_session_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::OpenSession(
            proto::OpenSessionRequest {
                client_name: "test-client".into(),
                client_version: "0.0.1".into(),
                client_host: "localhost".into(),
            },
        )),
    }
}

/// The one sanctioned way for a test to read a response frame: bounded at
/// 5 s, so a mutated handler that silently stops responding fails the test
/// fast instead of hanging a mutation sweep (the 82d6946 rule).
pub(crate) async fn recv_frame(conn: &mut Connection) -> proto::ServerFrame {
    tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
        .await
        .expect("no response within 5s — a dispatch handler likely dropped the frame")
        .unwrap()
        .unwrap()
}

/// Open the session (request id 1) and hand back the response — every new
/// module's first step.
pub(crate) async fn open_session(conn: &mut Connection) -> proto::OpenSessionResponse {
    conn.send(&open_session_frame(1)).await.unwrap();
    let frame = recv_frame(conn).await;
    assert_eq!(frame.request_id, 1);
    match frame.body {
        Some(proto::server_frame::Body::OpenSession(r)) => r,
        other => panic!("expected OpenSession, got {other:?}"),
    }
}

/// Seed a SECOND user with their own auth method and open session, raw-SQL
/// style (the `capabilities_e2e.rs::pre_seed_user_b` technique over the
/// harness's own pool) — the only practical cross-user fixture without a
/// second real peer, used by the ownership-opacity tests. Returns B's ids;
/// rows B owns are then minted through the real engine/broker under them.
pub(crate) async fn seed_user_b(
    pool: &sqlx::SqlitePool,
) -> (proxenos_types::UserId, proxenos_types::SessionId) {
    use time::format_description::well_known::Rfc3339;
    let now = time::OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (time::OffsetDateTime::now_utc() + time::Duration::days(1))
        .format(&Rfc3339)
        .unwrap();
    let user_id = uuid::Uuid::new_v4();
    let auth_id = uuid::Uuid::new_v4();
    let session_id = uuid::Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, 'user-b-fixture', 'User B (opacity fixture)', 'active', ?, ?)",
    )
    .bind(user_id.to_string())
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();
    // A UID string the connecting OS user can never collide with.
    sqlx::query(
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?, ?, 'local_os', '{\"uid_or_sid\":\"99999999\"}', ?)",
    )
    .bind(auth_id.to_string())
    .bind(user_id.to_string())
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();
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
    .execute(pool)
    .await
    .unwrap();
    (
        proxenos_types::UserId(user_id),
        proxenos_types::SessionId(session_id),
    )
}

fn ping_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::Ping(proto::PingRequest {})),
    }
}

fn close_session_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::CloseSession(
            proto::CloseSessionRequest {},
        )),
    }
}

fn get_identity_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::GetIdentity(
            proto::GetIdentityRequest {},
        )),
    }
}

fn query_audit_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::QueryAudit(
            proto::QueryAuditLogRequest {
                since_sequence: None,
                limit: 0,
                event_kind_filter: String::new(),
            },
        )),
    }
}

#[tokio::test]
async fn first_frame_must_be_open_session() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;

    conn.send(&ping_frame(7)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 7);
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => {
            assert_eq!(e.code, error_codes::UNAUTHENTICATED);
        }
        other => panic!("expected Error, got {other:?}"),
    }
    h.shutdown().await;
}

/// gortyn/1.1 (ADR 0029): the handshake latches the grant plane's subject.
///
/// `main` seeds the plane from `IdentityStore::seat_user()`, which on a seat
/// that has never accepted a client is `None`. If nothing latches it
/// afterwards it stays `None` for the life of the process, a `VerifyCtx` would
/// carry no subject, and every verdict would deny `subject_user_unknown` until
/// a restart — fail-closed, but shaped like a total outage. This is the test
/// that the latch is actually WIRED, not merely written: it drives a real
/// handshake through `handle_connection` rather than calling `observe_subject`
/// directly, which is precisely the gap that let an unwired method ship.
#[tokio::test]
async fn the_handshake_latches_the_grant_plane_subject() {
    let h = Harness::start_with_grant_plane().await;
    let plane = h.kernel.grants.clone().expect("the harness installed one");
    assert_eq!(
        plane.subject_user(),
        None,
        "a seat with no owner row starts with no subject"
    );

    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    let resp = match frame.body {
        Some(proto::server_frame::Body::OpenSession(r)) => r,
        other => panic!("expected OpenSession, got {other:?}"),
    };

    assert_eq!(
        plane.subject_user().as_deref(),
        Some(resp.user_id.as_str()),
        "the plane's subject is the user peer-credential resolution produced"
    );

    // A second connection resolves the same OS user, so the latch is a no-op.
    // (The different-user branch cannot be reached through a real listener —
    // peer creds are this process's uid — and is covered at the plane.)
    let mut second = h.connect().await;
    second.send(&open_session_frame(1)).await.unwrap();
    let _: proto::ServerFrame = second.recv().await.unwrap().unwrap();
    assert_eq!(plane.subject_user().as_deref(), Some(resp.user_id.as_str()));

    h.shutdown().await;
}

/// The latch takes the seat's SOLE user, never the connecting one.
///
/// `seat_user()` answers `None` for an ambiguous `users` table exactly as it
/// does for an empty one, and its contract says why: "picking one of them would
/// silently bind every grant on the seat to whichever row sorted first."
/// Latching the connecting user would reintroduce that defect through a
/// different door — binding the plane to whoever dialled first — so an
/// unownable seat must keep no subject and authorize nothing.
///
/// Reaching the two-row state takes a restart: a second row makes
/// `get_or_create_local_user` refuse outright unless the connecting uid's
/// `auth_methods` row already exists, and only a prior real connection creates
/// that.
#[tokio::test]
async fn an_ambiguous_seat_latches_no_subject() {
    // Run 1: an ordinary first connection, which creates this uid's user and
    // its auth_methods row.
    let first = Harness::start().await;
    let mut conn = first.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    match frame.body {
        Some(proto::server_frame::Body::OpenSession(_)) => {}
        other => panic!("expected OpenSession, got {other:?}"),
    }
    drop(conn);
    let state = first.shutdown_keeping_state().await;

    // A second human appears on the seat. Auto-create can never produce this —
    // it is the state the `seat_user()` contract is defence in depth against.
    let store = Store::open(state.path()).await.unwrap();
    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, 'second', 'Second Operator', 'active', \
                 '2026-08-14T00:00:00Z', '2026-08-14T00:00:00Z')",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .execute(store.pool())
    .await
    .unwrap();
    store.close().await;

    // Run 2: the same uid reconnects. `get_or_create_local_user` resolves it
    // through the existing auth_methods row, so the handshake SUCCEEDS — and
    // the latch must still decline, because the seat now has no sole owner.
    let h = Harness::start_with_grant_plane_at(state).await;
    let plane = h.kernel.grants.clone().expect("the harness installed one");
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    match frame.body {
        Some(proto::server_frame::Body::OpenSession(_)) => {}
        other => panic!("the session must still open; only the latch declines: {other:?}"),
    }

    assert_eq!(
        plane.subject_user(),
        None,
        "an ambiguous seat authorizes nobody — latching the connecting user \
         would bind every grant on the seat to whoever dialled first"
    );

    h.shutdown().await;
}

/// A peer the transport admitted whose OS identity is not the store's owner
/// is refused `unauthenticated`, before any session, and the answer names
/// neither identity. It used to answer `internal` and log "should be
/// unreachable", which reads like a daemon bug (future/0132): LocalSystem can
/// open the Windows pipe, and a pre-R39 store's owner is keyed by `"0"`.
#[tokio::test]
async fn a_peer_that_is_not_the_owner_is_refused_unauthenticated() {
    // An owner keyed by an identity no test process can present.
    const OWNER: &str = "not-a-principal";
    let state = TempDir::new().unwrap();
    let store = Store::open(state.path()).await.unwrap();
    let owner = uuid::Uuid::new_v4().to_string();
    for sql in [
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?1, 'owner', 'Owner', 'active', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z')",
        "INSERT INTO role_bindings (id, user_id, role_id, scope, granted_at) \
         VALUES (?2, ?1, 'owner', '/**', '2026-08-01T00:00:00Z')",
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?3, ?1, 'local_os', ?4, '2026-08-01T00:00:00Z')",
    ] {
        sqlx::query(sql)
            .bind(&owner)
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(format!(r#"{{"uid_or_sid":"{OWNER}"}}"#))
            .execute(store.pool())
            .await
            .unwrap();
    }
    store.close().await;

    let h = Harness::start_with_grant_plane_at(state).await;
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let message = expect_error(&mut conn, 1, error_codes::UNAUTHENTICATED).await;
    assert!(
        !message.contains(OWNER),
        "the answer must not name the stored identity: {message}"
    );
    drop(conn);

    let state = h.shutdown_keeping_state().await;
    let store = Store::open(state.path()).await.unwrap();
    let (users, sessions): (i64, i64) =
        sqlx::query_as("SELECT (SELECT COUNT(*) FROM users), (SELECT COUNT(*) FROM sessions)")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(
        (users, sessions),
        (1, 0),
        "no user and no session was created"
    );
    store.close().await;
}

/// A ping says why no sandbox can start here, in the daemon's words, and leaves the
/// field out when the daemon gave no reason: absent, not empty.
#[tokio::test]
async fn a_ping_carries_the_reason_only_when_there_is_one() {
    for reason in [None, Some("/dev/kvm does not exist on this host")] {
        let h = Harness::start().await;
        if let Some(reason) = reason {
            h.kernel
                .sandbox_unavailable_reason
                .set(reason.into())
                .unwrap();
        }
        let mut conn = h.connect().await;
        conn.send(&open_session_frame(1)).await.unwrap();
        let _open: proto::ServerFrame = conn.recv().await.unwrap().unwrap();
        conn.send(&ping_frame(2)).await.unwrap();
        let frame: proto::ServerFrame =
            tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
                .await
                .expect("no response within 5s")
                .unwrap()
                .unwrap();
        let Some(proto::server_frame::Body::Ping(ping)) = frame.body else {
            panic!("expected Ping, got {:?}", frame.body);
        };
        assert_eq!(ping.sandbox_unavailable_reason.as_deref(), reason);
        drop(conn);
        h.shutdown().await;
    }
}

#[tokio::test]
async fn session_lifecycle_in_process() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;

    // OpenSession.
    conn.send(&open_session_frame(1)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 1);
    let session_resp = match frame.body {
        Some(proto::server_frame::Body::OpenSession(r)) => r,
        other => panic!("expected OpenSession, got {other:?}"),
    };
    assert!(!session_resp.session_id.is_empty());
    assert!(!session_resp.user_id.is_empty());
    assert!(!session_resp.user_handle.is_empty());
    assert_eq!(session_resp.bindings.len(), 1);
    assert_eq!(session_resp.bindings[0].role_id, "owner");

    // Ping.
    conn.send(&ping_frame(2)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 2);
    match frame.body {
        Some(proto::server_frame::Body::Ping(p)) => {
            assert_eq!(p.daemon_version, "0.0.1-test");
        }
        other => panic!("expected Ping, got {other:?}"),
    }

    // GetIdentity.
    conn.send(&get_identity_frame(3)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 3);
    match frame.body {
        Some(proto::server_frame::Body::GetIdentity(i)) => {
            assert_eq!(i.user_id, session_resp.user_id);
            assert_eq!(i.user_handle, session_resp.user_handle);
            assert_eq!(i.session_id, session_resp.session_id);
        }
        other => panic!("expected GetIdentity, got {other:?}"),
    }

    // QueryAudit (since_sequence = 0, no filter).
    conn.send(&query_audit_frame(4)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 4);
    match frame.body {
        Some(proto::server_frame::Body::QueryAudit(q)) => {
            assert!(
                q.entries.iter().any(|e| e.event_kind == "session.opened"),
                "expected session.opened in audit entries; got {:?}",
                q.entries.iter().map(|e| &e.event_kind).collect::<Vec<_>>()
            );
        }
        other => panic!("expected QueryAudit, got {other:?}"),
    }

    // CloseSession.
    conn.send(&close_session_frame(5)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 5);
    match frame.body {
        Some(proto::server_frame::Body::CloseSession(_)) => {}
        other => panic!("expected CloseSession, got {other:?}"),
    }

    // Drop the client connection so the server task records
    // session.closed, then verify the chain *before* the harness
    // closes the pool. Allow the server-side close_session to land.
    drop(conn);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let result = h.kernel.audit.verify_chain(false).await.unwrap();
    assert!(
        result.valid,
        "audit chain invalid at sequence {:?}",
        result.first_invalid_sequence
    );
    h.shutdown().await;
}

/// M10/R33 — the cleanup runs on a post-handshake failure too.
///
/// `handle_connection` had four `?`s between `open_session` (which creates a
/// durable `sessions` row AND emits `session.opened`) and its cleanup block.
/// Any of them returned with the row still open, the session's 7 session-bound
/// capabilities still live, and its async jobs undropped — while the module
/// doc claimed "on exit it always emits session.closed". Nothing collects the
/// leak afterwards: `close_session` and `revoke_session_capabilities` each
/// have exactly ONE production caller (this function), no query anywhere
/// selects `sessions` by `expires_at`, and `SessionExpiredPayload` is a
/// registered audit kind that no production code constructs.
#[tokio::test]
async fn a_failed_session_setup_still_closes_the_session_and_revokes_its_capabilities() {
    let h = Harness::start_with_seams(HarnessSeams {
        fail_session_capability_instantiation: true,
        ..HarnessSeams::default()
    })
    .await;
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();

    // The setup fails, so there is no OpenSessionResponse; the server drops
    // the connection. Read until EOF (or the 5 s guard) so the assertions run
    // after `handle_connection` has finished its cleanup.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while let Ok(Some(_)) = conn.recv::<proto::ServerFrame>().await {}
    })
    .await;
    drop(conn);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    // 1. Exactly one session was opened, and it is CLOSED in the durable row.
    let pool = h.store.as_ref().expect("harness keeps its store").pool();
    let rows: Vec<(String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT id, closed_at, close_reason FROM sessions")
            .fetch_all(pool)
            .await
            .unwrap();
    assert_eq!(rows.len(), 1, "the handshake opened exactly one session");
    let (session_id, closed_at, close_reason) = &rows[0];
    assert!(
        closed_at.is_some(),
        "a session whose setup failed is left OPEN forever — nothing sweeps it"
    );
    assert_eq!(
        close_reason.as_deref(),
        Some("session_setup_failed"),
        "the reason must distinguish a session that never opened for business \
         from one that served requests and ended"
    );

    // 2. The audit chain shows the matching close, not a dangling open.
    let opened = h
        .kernel
        .audit
        .query(AuditQuery {
            event_kind: Some("session.opened".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    let closed = h
        .kernel
        .audit
        .query(AuditQuery {
            event_kind: Some("session.closed".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(opened.len(), 1);
    assert_eq!(
        closed.len(),
        1,
        "every session.opened has its session.closed — the module doc's \
         'always' has to be true"
    );

    // 3. And no capability is left bound to the session. (This harness's
    //    engine refuses to INSTANTIATE, so the interesting assertion is that
    //    the revoke pass ran at all — it is the same pass that would strand
    //    7 live rows had the failure come one step later, at the response
    //    write.)
    let session = proxenos_types::SessionId(uuid::Uuid::parse_str(session_id).unwrap());
    let live: Vec<proxenos_capabilities::Capability> = h
        .kernel
        .capabilities
        .list_for_session(session)
        .await
        .unwrap()
        .into_iter()
        .filter(|c| c.revoked_at.is_none())
        .collect();
    assert!(live.is_empty(), "no capability outlives its session");

    let chain = h.kernel.audit.verify_chain(false).await.unwrap();
    assert!(chain.valid, "audit chain invalid: {chain:?}");
    h.shutdown().await;
}

#[tokio::test]
async fn shutdown_signals_unavailable() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;

    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();

    // Trigger shutdown while the dispatch loop is idle.
    h.shutdown.cancel();

    // The biased select! arm picks up cancellation first and emits an
    // UNAVAILABLE Error frame with request_id == 0.
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 0);
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => {
            assert_eq!(e.code, error_codes::UNAVAILABLE);
        }
        other => panic!("expected Error, got {other:?}"),
    }
    drop(conn);
    h.shutdown().await;
}

#[tokio::test]
async fn second_open_session_is_bad_request() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;

    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();

    conn.send(&open_session_frame(2)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 2);
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => {
            assert_eq!(e.code, error_codes::BAD_REQUEST);
        }
        other => panic!("expected Error, got {other:?}"),
    }
    drop(conn);
    h.shutdown().await;
}

#[tokio::test]
async fn missing_body_is_bad_request() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;

    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();

    let empty = proto::ClientFrame {
        request_id: 99,
        body: None,
    };
    conn.send(&empty).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 99);
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => {
            assert_eq!(e.code, error_codes::BAD_REQUEST);
        }
        other => panic!("expected Error, got {other:?}"),
    }
    drop(conn);
    h.shutdown().await;
}

/// ADR 0007: a `SandboxControlHello` arriving on the HOST socket is refused
/// by its own dedicated arm, whose message names the boundary — distinct
/// from the generic first-frame refusal, so a confused sandbox (or a probe)
/// reads the right diagnosis rather than "send OpenSession first".
#[tokio::test]
async fn control_hello_on_the_host_socket_is_refused_by_name() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    conn.send(&proto::ClientFrame {
        request_id: 7,
        body: Some(proto::client_frame::Body::SandboxControlHello(
            proto::SandboxControlHello {
                sandbox_id_bytes: vec![],
                nonce: vec![],
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 7, error_codes::UNAUTHENTICATED).await;
    assert_eq!(
        msg, "control handshakes are not accepted on the host socket",
        "the dedicated arm's message, not the generic first-frame one"
    );
    drop(conn);
    h.shutdown().await;
}

fn query_audit_filtered_frame(
    req_id: u64,
    since: Option<u64>,
    limit: u32,
    kind: &str,
) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::QueryAudit(
            proto::QueryAuditLogRequest {
                since_sequence: since,
                limit,
                event_kind_filter: kind.to_string(),
            },
        )),
    }
}

async fn expect_query_audit(conn: &mut Connection, req_id: u64) -> proto::QueryAuditLogResponse {
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, req_id);
    match frame.body {
        Some(proto::server_frame::Body::QueryAudit(q)) => q,
        other => panic!("expected QueryAudit, got {other:?}"),
    }
}

/// `query_audit_wire` forwards all three wire filters into the store query;
/// any one of them dropped from the `AuditQuery` expression silently widens
/// the result set.
#[tokio::test]
async fn query_audit_applies_since_limit_and_kind_filters() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();

    // The unfiltered baseline: template seeding + session.opened put several
    // entries of more than one kind on the chain before any test query.
    conn.send(&query_audit_filtered_frame(2, None, 0, ""))
        .await
        .unwrap();
    let all = expect_query_audit(&mut conn, 2).await;
    assert!(all.entries.len() >= 2, "several entries on the chain");
    let min_seq = all.entries.iter().map(|e| e.sequence).min().unwrap();
    let max_seq = all.entries.iter().map(|e| e.sequence).max().unwrap();
    assert!(min_seq < max_seq);
    assert!(
        all.entries.iter().any(|e| e.event_kind != "session.opened"),
        "more than one kind, so the kind filter below has something to drop"
    );

    // limit: exactly one row comes back.
    conn.send(&query_audit_filtered_frame(3, None, 1, ""))
        .await
        .unwrap();
    let one = expect_query_audit(&mut conn, 3).await;
    assert_eq!(one.entries.len(), 1, "limit = 1 caps the page");
    assert_eq!(
        one.entries[0].sequence, 0,
        "an absent cursor includes genesis"
    );

    // The next cursor is explicitly sequence zero, which must differ from
    // absence or a limit=1 pager repeats genesis forever.
    conn.send(&query_audit_filtered_frame(31, Some(0), 1, ""))
        .await
        .unwrap();
    let after_genesis = expect_query_audit(&mut conn, 31).await;
    assert_eq!(after_genesis.entries.len(), 1);
    assert!(
        after_genesis.entries[0].sequence > 0,
        "an explicit zero cursor advances past genesis"
    );

    // since_sequence is an EXCLUSIVE lower bound (`sequence > since_sequence`,
    // as `AuditQuery::since_sequence`'s doc says and as both app-side cursor
    // consumers assume; the store's SQL was inclusive until the
    // repo-correctness hardening pass, R10b). This assertion is deliberately
    // reading-agnostic — querying from min_seq + 1 excludes the earliest entry
    // either way — so it needed no change with the SQL fix.
    conn.send(&query_audit_filtered_frame(4, Some(min_seq + 1), 0, ""))
        .await
        .unwrap();
    let since = expect_query_audit(&mut conn, 4).await;
    assert!(
        since.entries.iter().all(|e| e.sequence > min_seq),
        "the earliest entry is excluded by the lower bound"
    );
    assert!(
        since.entries.iter().any(|e| e.sequence == max_seq),
        "the tail of the chain is still there"
    );

    // event_kind: only the named kind returns.
    conn.send(&query_audit_filtered_frame(5, None, 0, "session.opened"))
        .await
        .unwrap();
    let kinds = expect_query_audit(&mut conn, 5).await;
    assert!(
        !kinds.entries.is_empty(),
        "the session.opened entry matches"
    );
    assert!(
        kinds
            .entries
            .iter()
            .all(|e| e.event_kind == "session.opened"),
        "no other kind leaks through the filter"
    );

    drop(conn);
    h.shutdown().await;
}

/// Read the log to its end by `more`, as a client does. Returns every entry, and how
/// many answers it took. Any answer that says that rows follow holds one to go on from.
async fn read_to_the_end(conn: &mut Connection, kind: &str) -> (Vec<proto::AuditEntry>, usize) {
    let (mut entries, mut since) = (Vec::new(), None);
    for answers in 1..=20 {
        let req_id = 100 + answers as u64;
        conn.send(&query_audit_filtered_frame(req_id, since, 0, kind))
            .await
            .unwrap();
        let answer = expect_query_audit(conn, req_id).await;
        since = answer.entries.last().map(|last| last.sequence);
        entries.extend(answer.entries);
        match answer.more.expect("this daemon always says") {
            true => assert!(since.is_some(), "an empty answer leads nowhere"),
            false => return (entries, answers),
        }
    }
    panic!("the read does not end");
}

/// More entries than one frame holds come in several answers, each once and in order,
/// with a kind filter and without. An entry that no frame holds comes without its
/// payload and with its size, and the read goes on behind it.
#[tokio::test]
async fn an_audit_log_larger_than_a_frame_is_read_in_parts() {
    const MIB: usize = 1024 * 1024;
    let h = Harness::start().await;
    let mut written = Vec::new();
    for size in [6 * MIB, 6 * MIB, 6 * MIB, 17 * MIB, 10] {
        let event = proxenos_audit::AuditEvent {
            kind: "a.test".into(),
            actor_user: None,
            actor_session: None,
            actor_task: None,
            actor_sandbox: None,
            payload: vec![7; size],
        };
        let entry = h.kernel.audit.append(event).await.unwrap();
        written.push((entry.sequence, size));
    }
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame = conn.recv().await.unwrap().unwrap();

    for kind in ["a.test", ""] {
        let (entries, answers) = read_to_the_end(&mut conn, kind).await;
        assert!(answers > 1, "{kind:?}: one frame does not hold them");
        assert!(
            entries.is_sorted_by(|a, b| a.sequence < b.sequence),
            "{kind:?}: each entry once, in order"
        );
        let read: Vec<_> = entries
            .iter()
            .filter(|e| e.event_kind == "a.test")
            .map(|e| match e.payload_bytes_left_out {
                None => (e.sequence, e.payload.len()),
                Some(size) => {
                    assert!(e.payload.is_empty(), "{kind:?}");
                    assert_eq!(size as usize, 17 * MIB, "{kind:?}: only the largest");
                    (e.sequence, size as usize)
                }
            })
            .collect();
        assert_eq!(read, written, "{kind:?}");
    }

    // The caller's own limit ends an answer the same way.
    for (limit, more) in [(4, true), (5, false)] {
        conn.send(&query_audit_filtered_frame(50, None, limit, "a.test"))
            .await
            .unwrap();
        let first = expect_query_audit(&mut conn, 50).await;
        let since = first.entries.last().map(|last| last.sequence);
        let left = limit - first.entries.len() as u32;
        conn.send(&query_audit_filtered_frame(51, since, left, "a.test"))
            .await
            .unwrap();
        let second = expect_query_audit(&mut conn, 51).await;
        assert_eq!(first.more, Some(true));
        assert_eq!(second.more, Some(more), "limit {limit}");
        assert_eq!(first.entries.len() + second.entries.len(), limit as usize);
    }

    drop(conn);
    h.shutdown().await;
}

#[test]
fn legacy_query_without_optional_cursor_decodes_as_chain_start() {
    let request = proto::QueryAuditLogRequest::decode(&[][..]).unwrap();
    assert_eq!(request.since_sequence, None);
}

/// Find the session's seeded capability of `grant_kind` over the wire and
/// return its id (request id `req_id`).
pub(crate) async fn find_seeded_cap(
    conn: &mut Connection,
    req_id: u64,
    grant_kind: &str,
) -> String {
    conn.send(&proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: "session".to_string(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListCapabilities(l)) => l
            .capabilities
            .iter()
            .find(|c| c.grant_kind == grant_kind)
            .unwrap_or_else(|| panic!("the owner session holds {grant_kind}"))
            .id
            .clone(),
        other => panic!("expected ListCapabilities, got {other:?}"),
    }
}

/// Find the session's seeded capability of `grant_kind` over the wire and
/// revoke it. Uses request ids `req_id` and `req_id + 1`.
pub(crate) async fn revoke_seeded_grant(conn: &mut Connection, req_id: u64, grant_kind: &str) {
    let cap_id = find_seeded_cap(conn, req_id, grant_kind).await;
    conn.send(&proto::ClientFrame {
        request_id: req_id + 1,
        body: Some(proto::client_frame::Body::RevokeCapability(
            proto::RevokeCapabilityRequest {
                capability_id: cap_id,
                reason: "test".to_string(),
            },
        )),
    })
    .await
    .unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::RevokeCapability(_))
    ));
}

pub(crate) fn issue_capability_frame(
    req_id: u64,
    grant: &CapabilityGrant,
    binding: &str,
    expires_at: &str,
    label: &str,
) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::IssueCapability(
            proto::IssueCapabilityRequest {
                grant_payload: encode_grant(grant),
                binding: binding.to_string(),
                expires_at: expires_at.to_string(),
                label: label.to_string(),
            },
        )),
    }
}

/// The session-grant scan skips an EXPIRED capability. With the seeded
/// `CapabilityIssue` revoked and an already-expired replacement as the
/// session's only candidate, the issue door refuses `permission_denied`
/// (the not_held path) — an expiry comparison flipped to admit the past
/// would mint through a dead grant.
#[tokio::test]
async fn an_expired_session_grant_does_not_authorize() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    let (user, session) = match open.body {
        Some(proto::server_frame::Body::OpenSession(r)) => (
            proxenos_types::UserId(uuid::Uuid::parse_str(&r.user_id).unwrap()),
            proxenos_types::SessionId(uuid::Uuid::parse_str(&r.session_id).unwrap()),
        ),
        other => panic!("expected OpenSession, got {other:?}"),
    };

    revoke_seeded_grant(&mut conn, 2, "capability_issue").await;
    // Mint the replacement directly on the engine, already an hour dead —
    // the engine mints regardless; expiry is enforced where the grant is USED.
    h.kernel
        .capabilities
        .issue(
            CapabilityGrant::CapabilityIssue,
            CapabilityBinding::Session(session),
            user,
            session,
            Some(time::OffsetDateTime::now_utc() - time::Duration::hours(1)),
            "expired-capability-issue".to_string(),
        )
        .await
        .unwrap();

    conn.send(&issue_capability_frame(
        4,
        &CapabilityGrant::SystemMetadata,
        "session",
        "",
        "should-not-mint",
    ))
    .await
    .unwrap();
    expect_error(&mut conn, 4, error_codes::PERMISSION_DENIED).await;

    drop(conn);
    h.shutdown().await;
}

/// …and a NOT-yet-expired capability authorizes: the scan admits a grant
/// whose expiry is strictly in the future, so the same door succeeds. The
/// pair brackets the `expires_at > now` comparison from both sides.
#[tokio::test]
async fn a_future_expiry_session_grant_authorizes() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    let (user, session) = match open.body {
        Some(proto::server_frame::Body::OpenSession(r)) => (
            proxenos_types::UserId(uuid::Uuid::parse_str(&r.user_id).unwrap()),
            proxenos_types::SessionId(uuid::Uuid::parse_str(&r.session_id).unwrap()),
        ),
        other => panic!("expected OpenSession, got {other:?}"),
    };

    revoke_seeded_grant(&mut conn, 2, "capability_issue").await;
    h.kernel
        .capabilities
        .issue(
            CapabilityGrant::CapabilityIssue,
            CapabilityBinding::Session(session),
            user,
            session,
            Some(time::OffsetDateTime::now_utc() + time::Duration::hours(1)),
            "expiring-capability-issue".to_string(),
        )
        .await
        .unwrap();

    conn.send(&issue_capability_frame(
        4,
        &CapabilityGrant::SystemMetadata,
        "session",
        "",
        "minted-via-expiring-grant",
    ))
    .await
    .unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 4);
    assert!(
        matches!(
            frame.body,
            Some(proto::server_frame::Body::IssueCapability(_))
        ),
        "a valid future-expiry grant authorizes the mint"
    );

    drop(conn);
    h.shutdown().await;
}

// =============================================================================
// byzantion/3.2: the tag-96 outbound arm (query_peer_audit) — gate refusals,
// error mapping, and the mesh.stoa_requested attribution, hermetic + iroh-free
// (the mesh side is a stub PeerAuditDialer behind the kernel seam).
// =============================================================================

/// The devices of [`StubDialer`]: one that answers, one that refuses, one it does not know.
const DEV_REMOTE: &str = "00000000-0000-4000-8000-00000000000a";
const DEV_REFUSES: &str = "00000000-0000-4000-8000-00000000000b";
const DEV_UNKNOWN: &str = "00000000-0000-4000-8000-00000000000c";

fn query_peer_audit_frame(req_id: u64, device: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::QueryPeerAudit(
            proto::QueryPeerAuditLogRequest {
                peer_device_uuid: device.to_string(),
                since_sequence: None,
                limit: 0,
                event_kind_filter: String::new(),
            },
        )),
    }
}

/// A stub dialer: per-device outcomes, recorded calls (assertions run in the
/// test body — a panic inside the spawned handler task would just kill the
/// connection).
struct StubDialer {
    /// `Err(path)` = the keyless posture.
    ready: Result<(), String>,
    calls: std::sync::Mutex<Vec<(String, Vec<u8>, String)>>,
}

#[async_trait::async_trait]
impl proxenos_kernel::stoa::PeerAuditDialer for StubDialer {
    fn outbound_ready(&self) -> Result<(), proxenos_kernel::stoa::PeerAuditError> {
        match &self.ready {
            Ok(()) => Ok(()),
            Err(path) => {
                Err(proxenos_kernel::stoa::PeerAuditError::NoCapabilityKey { path: path.clone() })
            }
        }
    }

    async fn query_peer_audit(
        &self,
        peer_device_uuid: String,
        grant_payload: Vec<u8>,
        on_behalf_of: String,
        _since_sequence: Option<u64>,
        _limit: u32,
        _event_kind_filter: String,
    ) -> Result<proxenos_kernel::stoa::PeerAuditReply, proxenos_kernel::stoa::PeerAuditError> {
        self.calls
            .lock()
            .unwrap()
            .push((peer_device_uuid.clone(), grant_payload, on_behalf_of));
        match peer_device_uuid.as_str() {
            DEV_REFUSES => Err(proxenos_kernel::stoa::PeerAuditError::Refused(
                "insufficient_grant".to_string(),
            )),
            DEV_UNKNOWN => Err(proxenos_kernel::stoa::PeerAuditError::UnknownPeer(
                peer_device_uuid,
            )),
            _ => Ok(proxenos_kernel::stoa::PeerAuditReply {
                origin_device_uuid: peer_device_uuid,
                entries: vec![proto::AuditEntry {
                    id: "remote-1".to_string(),
                    sequence: 1,
                    ..Default::default()
                }],
                more: Some(true),
            }),
        }
    }
}

pub(crate) async fn expect_error(conn: &mut Connection, req_id: u64, code: &str) -> String {
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, req_id);
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => {
            assert_eq!(e.code, code, "message: {}", e.message);
            e.message
        }
        other => panic!("expected Error({code}), got {other:?}"),
    }
}

#[tokio::test]
async fn query_peer_audit_unavailable_without_mesh() {
    // No dialer installed (a mesh-less seat): the arm answers unavailable —
    // AFTER the session gate, so the wire surface is stable regardless of
    // build features.
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();

    conn.send(&query_peer_audit_frame(2, "dev-anywhere"))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 2, error_codes::UNAVAILABLE).await;
    assert!(
        msg.contains("not configured"),
        "the refusal names the posture: {msg}"
    );
    drop(conn);
    h.shutdown().await;
}

#[tokio::test]
async fn query_peer_audit_keyless_names_keyfile_and_leaves_no_phantom_audit() {
    // The phase-3 rider: a keyless seat refuses loudly NAMING the keyfile,
    // BEFORE mesh.stoa_requested — no phantom delegation record.
    let h = Harness::start().await;
    let stub = Arc::new(StubDialer {
        ready: Err("/state/mesh/capability.key".to_string()),
        calls: std::sync::Mutex::new(vec![]),
    });
    h.kernel.peer_audit.set(stub.clone()).ok().unwrap();
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();

    conn.send(&query_peer_audit_frame(2, "dev-b"))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 2, error_codes::UNAVAILABLE).await;
    assert!(
        msg.contains("/state/mesh/capability.key"),
        "the refusal names the keyfile: {msg}"
    );
    assert!(stub.calls.lock().unwrap().is_empty(), "no dial happened");

    // No phantom mesh.stoa_requested on the chain.
    conn.send(&query_audit_frame(3)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    match frame.body {
        Some(proto::server_frame::Body::QueryAudit(q)) => {
            assert!(
                q.entries
                    .iter()
                    .all(|e| e.event_kind != "mesh.stoa_requested"),
                "a keyless refusal must not record a delegation"
            );
        }
        other => panic!("expected QueryAudit, got {other:?}"),
    }
    drop(conn);
    h.shutdown().await;
}

/// The caller's text for the device goes into a permanent row, so only a device's id
/// gets there. Anything else is refused without a dial and without a row, and the
/// refusal does not repeat it.
#[tokio::test]
async fn query_peer_audit_refuses_a_text_that_is_no_device_id_and_leaves_no_row() {
    let h = Harness::start().await;
    let stub = Arc::new(StubDialer {
        ready: Ok(()),
        calls: std::sync::Mutex::new(vec![]),
    });
    h.kernel.peer_audit.set(stub.clone()).ok().unwrap();
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();

    let refused = [
        "x".repeat(100_000),
        "dev-remote".to_string(),
        DEV_REMOTE.to_uppercase(),
        DEV_REMOTE.replace('-', ""),
        format!("{DEV_REMOTE}\n"),
    ];
    for (req_id, text) in (2..).zip(&refused) {
        conn.send(&query_peer_audit_frame(req_id, text))
            .await
            .unwrap();
        let msg = expect_error(&mut conn, req_id, error_codes::BAD_REQUEST).await;
        assert!(!msg.contains(text.as_str()), "the text is repeated: {msg}");
    }
    assert!(stub.calls.lock().unwrap().is_empty(), "no dial happened");

    conn.send(&query_audit_frame(9)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    match frame.body {
        Some(proto::server_frame::Body::QueryAudit(q)) => {
            assert!(!q.entries.is_empty(), "the log itself was read");
            assert!(
                q.entries
                    .iter()
                    .all(|e| e.event_kind != "mesh.stoa_requested"),
                "a refused text must not leave a row"
            );
        }
        other => panic!("expected QueryAudit, got {other:?}"),
    }
    drop(conn);
    h.shutdown().await;
}

#[tokio::test]
async fn query_peer_audit_round_trips_and_maps_dialer_errors() {
    use prost::Message as _;

    let h = Harness::start().await;
    let stub = Arc::new(StubDialer {
        ready: Ok(()),
        calls: std::sync::Mutex::new(vec![]),
    });
    h.kernel.peer_audit.set(stub.clone()).ok().unwrap();
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    let session_id = match open.body {
        Some(proto::server_frame::Body::OpenSession(r)) => r.session_id,
        other => panic!("expected OpenSession, got {other:?}"),
    };

    // Empty device: bad_request, before any audit or dial.
    conn.send(&query_peer_audit_frame(2, "")).await.unwrap();
    expect_error(&mut conn, 2, error_codes::BAD_REQUEST).await;

    // The happy path: origin-tagged entries straight through.
    conn.send(&query_peer_audit_frame(3, DEV_REMOTE))
        .await
        .unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 3);
    match frame.body {
        Some(proto::server_frame::Body::QueryPeerAudit(r)) => {
            assert_eq!(r.origin_device_uuid, DEV_REMOTE);
            assert_eq!(r.entries.len(), 1);
            assert_eq!(r.entries[0].id, "remote-1");
            assert_eq!(r.more, Some(true), "as the serving seat gave it");
        }
        other => panic!("expected QueryPeerAudit, got {other:?}"),
    }

    // The serving seat's refusal maps to permission_denied with the
    // append-only reason in the message; an unknown peer maps to not_found.
    conn.send(&query_peer_audit_frame(4, DEV_REFUSES))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 4, error_codes::PERMISSION_DENIED).await;
    assert!(msg.contains("insufficient_grant"), "reason surfaced: {msg}");
    conn.send(&query_peer_audit_frame(5, DEV_UNKNOWN))
        .await
        .unwrap();
    expect_error(&mut conn, 5, error_codes::NOT_FOUND).await;

    // Every dial carried the pre-encoded SystemMetadata grant (the
    // mint-side half of the double refusal ran) + the calling session.
    {
        let calls = stub.calls.lock().unwrap();
        assert_eq!(calls.len(), 3);
        for (_, grant, on_behalf_of) in calls.iter() {
            let decoded = proxenos_capabilities::decode_grant(grant).unwrap();
            assert_eq!(
                decoded,
                proxenos_capabilities::CapabilityGrant::SystemMetadata
            );
            assert_eq!(on_behalf_of, &session_id);
        }
    }

    // mesh.stoa_requested rides REAL local actors — one per attempted
    // delegation (the empty-device bad_request produced none; the refused
    // and unknown dials still recorded the authorized intent).
    conn.send(&query_audit_frame(6)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    match frame.body {
        Some(proto::server_frame::Body::QueryAudit(q)) => {
            let requested: Vec<_> = q
                .entries
                .iter()
                .filter(|e| e.event_kind == "mesh.stoa_requested")
                .collect();
            assert_eq!(requested.len(), 3);
            for e in &requested {
                assert_eq!(e.actor_session, session_id, "real local actors");
                assert!(!e.actor_user.is_empty(), "real local actors");
                let payload =
                    proxenos_proto::audit::MeshStoaRequestedPayload::decode(e.payload.as_slice())
                        .unwrap();
                assert_eq!(payload.op, "query_audit");
                assert!(!payload.audience_device_uuid.is_empty());
            }
        }
        other => panic!("expected QueryAudit, got {other:?}"),
    }
    drop(conn);
    h.shutdown().await;
}

// =============================================================================
// byzantion/4.2: the tag-97 fleet-view read — gate refusals + the faithful
// origin-tagged, staleness-stamped render, hermetic + iroh-free (the view
// is mesh-free; the test installs the handle the daemon normally sets).
// =============================================================================

fn query_fleet_view_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::QueryFleetView(
            proto::QueryFleetViewRequest {},
        )),
    }
}

#[tokio::test]
async fn query_fleet_view_gates_and_renders_the_ram_view() {
    use proxenos_pools::{
        Acceleration, BackendKind, CostVector, CrossNodeBackendView, ModelFacts, PagingPolicy,
        Pool, Reachability, Residency, SovereigntyClass, TrustClassIsolation,
    };
    use std::str::FromStr as _;

    let h = Harness::start().await;
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();

    // Handle unset (kernel-level tests never install it): unavailable —
    // AFTER the session gate, so the wire surface is stable regardless of
    // build features (the tag-96 posture).
    conn.send(&query_fleet_view_frame(2)).await.unwrap();
    let msg = expect_error(&mut conn, 2, error_codes::UNAVAILABLE).await;
    assert!(msg.contains("not configured"), "names the posture: {msg}");

    // Install a view holding one ingested slice. route_merge stays false —
    // tag 97 reads the view regardless (the merge gate is routing's).
    let bid = proxenos_types::BackendInstanceId::from_str("00000000-0000-4000-8000-0000000000aa")
        .unwrap();
    let view = Arc::new(proxenos_pools::FleetView::new(
        std::time::Duration::from_secs(30),
    ));
    view.ingest(
        "dev-odin",
        vec![CrossNodeBackendView {
            id: bid,
            node: proxenos_types::NodeId::from_str("odin").unwrap(),
            kind: BackendKind::LmStudio,
            paging_policy: PagingPolicy::DemandPaged,
            sovereignty_default: SovereigntyClass::Local,
            trust_class_isolation: TrustClassIsolation::Shared,
            reachability: Reachability::Reachable,
            concurrency_budget: 2,
        }],
        vec![Pool {
            id: proxenos_types::PoolId::from_str("00000000-0000-4000-8000-0000000000bb").unwrap(),
            backend_instance: bid,
            node: proxenos_types::NodeId::from_str("odin").unwrap(),
            model_variant_id: "odin-model".to_string(),
            serving_variant: None,
            model_facts: ModelFacts {
                total_params: None,
                active_params: None,
                context_window: Some(32_768),
                modality: vec![],
                quantization: None,
                mtp_capable: false,
                family: None,
                size_bytes: None,
            },
            acceleration: Acceleration {
                mtp_active: false,
                draft_model: None,
            },
            cost_vector: CostVector {
                input_usd_per_mtok: 0.0,
                output_usd_per_mtok: 0.0,
                free_tier_quota_tok: None,
            },
            residency: Residency::Evictable,
            effective_throughput: None,
            enabled: true,
            last_probed_at: None,
        }],
        Some(12),
        time::OffsetDateTime::now_utc(),
    );
    assert!(
        h.kernel
            .fleet_view
            .set(proxenos_kernel::stoa::FleetViewHandle {
                view,
                route_merge: false,
            })
            .is_ok()
    );

    conn.send(&query_fleet_view_frame(3)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 3);
    match frame.body {
        Some(proto::server_frame::Body::QueryFleetView(q)) => {
            assert_eq!(q.peers.len(), 1);
            let p = &q.peers[0];
            assert_eq!(p.device_uuid, "dev-odin", "origin-tagged");
            assert!(p.present);
            assert_eq!(p.rtt_ms, 12);
            assert!(!p.fetched_at.is_empty(), "staleness-stamped");
            assert!(p.age_secs < 30, "a fresh slice reads a small age");
            assert_eq!(p.views.len(), 1);
            assert_eq!(p.pools.len(), 1);
            assert_eq!(p.pools[0].model_variant_id, "odin-model");
        }
        other => panic!("expected QueryFleetView, got {other:?}"),
    }

    // The gate arm: revoke the session's PoolManage capability over the
    // wire, then the read refuses permission_denied (require_session_grant
    // — the same grant the local pool read demands).
    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: "session".to_string(),
            },
        )),
    })
    .await
    .unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    let pool_manage_id = match frame.body {
        Some(proto::server_frame::Body::ListCapabilities(l)) => l
            .capabilities
            .iter()
            .find(|c| c.grant_kind == "pool_manage")
            .expect("the owner session holds PoolManage")
            .id
            .clone(),
        other => panic!("expected ListCapabilities, got {other:?}"),
    };
    conn.send(&proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::RevokeCapability(
            proto::RevokeCapabilityRequest {
                capability_id: pool_manage_id,
                reason: "test".to_string(),
            },
        )),
    })
    .await
    .unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::RevokeCapability(_))
    ));
    conn.send(&query_fleet_view_frame(6)).await.unwrap();
    expect_error(&mut conn, 6, error_codes::PERMISSION_DENIED).await;

    drop(conn);
    h.shutdown().await;
}

// =============================================================================
// byzantion/6.1 — the mesh-status read (tag 98): PoolManage-gated; mesh-off
// is `enabled = false` (a state, never an error); the report relays verbatim
// from the source; a supervisor gone mid-shutdown answers unavailable.
// Hermetic + iroh-free (the kernel seam is a trait; the test installs a fake
// source where the daemon normally wires the supervisor adapter).
// =============================================================================

fn query_mesh_status_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::QueryMeshStatus(
            proto::QueryMeshStatusRequest {},
        )),
    }
}

/// A canned tag-98 source: relays a fixed report until `fail` flips, then
/// errors like a supervisor gone mid-shutdown.
struct FakeMeshStatus {
    report: proto::QueryMeshStatusResponse,
    fail: std::sync::atomic::AtomicBool,
}

#[async_trait::async_trait]
impl proxenos_kernel::stoa::MeshStatusSource for FakeMeshStatus {
    async fn status(
        &self,
    ) -> Result<proto::QueryMeshStatusResponse, proxenos_kernel::stoa::MeshStatusError> {
        if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(proxenos_kernel::stoa::MeshStatusError {
                message: "the mesh supervisor stopped".to_string(),
            });
        }
        Ok(self.report.clone())
    }
}

#[tokio::test]
async fn query_mesh_status_gates_and_relays_the_report() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();

    // Handle unset = mesh off (no [mesh] config, a mesh-less build, or the
    // pre-wire window): the clean disabled shape — a SUCCESS response, so
    // the pane's empty state needs no error-code archaeology.
    conn.send(&query_mesh_status_frame(2)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 2);
    match frame.body {
        Some(proto::server_frame::Body::QueryMeshStatus(s)) => {
            assert!(!s.enabled, "mesh-off reads enabled = false");
            assert!(s.members.is_empty() && s.peers.is_empty(), "empty body");
            assert!(s.relays.is_none() && s.coordinator.is_none());
        }
        other => panic!("expected QueryMeshStatus, got {other:?}"),
    }

    // Install a canned source (the daemon's adapter seat) and read the
    // report back verbatim.
    let report = proto::QueryMeshStatusResponse {
        enabled: true,
        device_uuid: "dev-self".to_string(),
        endpoint_id: vec![0xaa; 32],
        local_capability_pubkey: vec![],
        bound_addrs: vec![],
        last_host_resume: None,
        installed_epoch: 3,
        members: vec![proto::MeshMemberProto {
            device_uuid: "dev-odin".to_string(),
            endpoint_id: vec![0xbb; 32],
            capability_pubkey: vec![0x04; 33],
            user_id: "operator".to_string(),
            not_after: "2027-01-01T00:00:00Z".to_string(),
        }],
        relays: Some(proto::MeshRelaysProto {
            authorized: vec![proto::MeshRelayAuthorizedProto {
                name: "fsn1".to_string(),
                url: "https://fsn1.relay.example".to_string(),
                roles: 1,
                region: "eu-fsn1".to_string(),
            }],
            selection_present: true,
            selection: vec!["fsn1".to_string()],
            effective: vec![proto::MeshRelayEffectiveProto {
                name: "fsn1".to_string(),
                url: "https://fsn1.relay.example".to_string(),
                // byzantion/10.5a's tail-append at its defaults: this fixture
                // is a pre-10.5a writer's shape, and "no health known" is
                // exactly what it should read as.
                ..Default::default()
            }],
            bootstrap_active: false,
            staged_rebind: true,
            // A pre-10.5a writer emits no bootstrap rows; empty is that
            // writer's faithful shape (the field itself is the 10.5a
            // as-built append — see MeshRelayBootstrapProto).
            bootstrap: vec![],
        }),
        peers: vec![proto::MeshPeerProto {
            device_uuid: "dev-odin".to_string(),
            endpoint_id: vec![0xbb; 32],
            presence: "gone".to_string(),
            gone_reason: "keepalive_timeout".to_string(),
            last_transition_at: "2026-07-11T00:00:00Z".to_string(),
            rtt_ms: 0,
            path_kind: "relay".to_string(),
            relay_url: "https://fsn1.relay.example".to_string(),
            advertises_inference: true,
        }],
        coordinator: Some(proto::MeshCoordinatorProto {
            serving: true,
            served_epoch: 3,
            connections: vec![proto::MeshCoordinatorConnProto {
                endpoint_id: vec![0xcc; 32],
                origin: "static".to_string(),
                connected: true,
                has_installed_list: Some(false),
            }],
        }),
    };
    let source = Arc::new(FakeMeshStatus {
        report: report.clone(),
        fail: std::sync::atomic::AtomicBool::new(false),
    });
    assert!(h.kernel.mesh_status.set(source.clone()).is_ok());

    conn.send(&query_mesh_status_frame(3)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 3);
    match frame.body {
        Some(proto::server_frame::Body::QueryMeshStatus(s)) => {
            assert_eq!(s, report, "the report relays verbatim");
        }
        other => panic!("expected QueryMeshStatus, got {other:?}"),
    }

    // The supervisor gone mid-shutdown: unavailable (the standing wire
    // codes — no new strings).
    source.fail.store(true, std::sync::atomic::Ordering::SeqCst);
    conn.send(&query_mesh_status_frame(4)).await.unwrap();
    let msg = expect_error(&mut conn, 4, error_codes::UNAVAILABLE).await;
    assert!(msg.contains("supervisor"), "names the failure: {msg}");

    // The gate arm: revoke the session's PoolManage (the tag-97 twin's
    // discipline — the same grant, the same refusal).
    conn.send(&proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: "session".to_string(),
            },
        )),
    })
    .await
    .unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    let pool_manage_id = match frame.body {
        Some(proto::server_frame::Body::ListCapabilities(l)) => l
            .capabilities
            .iter()
            .find(|c| c.grant_kind == "pool_manage")
            .expect("the owner session holds PoolManage")
            .id
            .clone(),
        other => panic!("expected ListCapabilities, got {other:?}"),
    };
    conn.send(&proto::ClientFrame {
        request_id: 6,
        body: Some(proto::client_frame::Body::RevokeCapability(
            proto::RevokeCapabilityRequest {
                capability_id: pool_manage_id,
                reason: "test".to_string(),
            },
        )),
    })
    .await
    .unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::RevokeCapability(_))
    ));
    conn.send(&query_mesh_status_frame(7)).await.unwrap();
    expect_error(&mut conn, 7, error_codes::PERMISSION_DENIED).await;

    drop(conn);
    h.shutdown().await;
}

// =============================================================================
// gortyn/1.1: the installed-grants read (tag 99)
// =============================================================================

/// The seat named in each RECORD's signed `seat_device_uuid`.
const GRANT_SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
/// What the SNAPSHOT binds this harness's endpoint to. Deliberately NOT
/// [`GRANT_SEAT`]: the response's `local_device_uuid` (live resolution) and a
/// record's `seat_device_uuid` (the phone's signed statement) are different
/// facts, and a projection that conflated them would be indistinguishable from
/// a correct one if the fixture used a single uuid for both.
pub(crate) const GRANT_LOCAL_SEAT: &str = "00000000-0000-4000-8000-0000000010ca";
const GRANT_PEER: &str = "00000000-0000-4000-8000-00000000bee2";
const GRANT_USER: &str = "123e4567-e89b-12d3-a456-426614174000";

/// Wall-clock seconds. The fixtures anchor to the REAL clock rather than to a
/// fixed constant, because the handler samples the real clock too — a frozen
/// fixture `NOW` would put every record's window on the wrong side of the
/// verdict the moment the constant drifted past the calendar.
pub(crate) fn grant_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// Enrol the harness's endpoint as [`GRANT_LOCAL_SEAT`] — what the mesh
/// supervisor's install gate does, so `sole_device_uuid_of` has something to
/// resolve and `local_device_uuid` can be non-empty.
pub(crate) fn enrol_harness_seat(h: &Harness, root: &proxenos_mesh_cert::MeshRoot, now: u64) {
    let cert = root
        .mint(proxenos_mesh_cert::CertPayload {
            format_version: 0,
            endpoint_id: GRANT_LOCAL_ENDPOINT.to_vec(),
            device_uuid: GRANT_LOCAL_SEAT.to_owned(),
            role: String::new(),
            allowed_routes: vec![],
            chain_depth: 1,
            not_after_unix: now + 86_400,
            capability_pubkey: vec![],
            transport_key_kind: 0,
            not_before_unix: now - 86_400,
            key_provenance: 0,
            issuer_key_sec1: vec![],
            user_id: String::new(),
        })
        .expect("mint cert");
    let snapshot = root.sign_snapshot(1, &[cert], &[]).expect("sign snapshot");
    *h.grant_membership
        .as_ref()
        .expect("the harness installed a plane")
        .write()
        .unwrap() = proxenos_mesh_cert::AuthorizedSet::from_snapshot(
        &snapshot,
        &root.root_public_sec1(),
        now,
        proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
    )
    .expect("snapshot");
}

fn installed_grants_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::QueryInstalledGrants(
            proto::QueryInstalledGrantsRequest {},
        )),
    }
}

/// Open a session and read tag 99 back over a real connection, asserting the
/// plane's latched subject is the user that handshake resolved. Checked HERE,
/// on every tag-99 test, because a projection that hardcoded the field empty
/// would otherwise satisfy every other assertion in this file.
async fn read_installed_grants(h: &Harness) -> proto::QueryInstalledGrantsResponse {
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    let session_user = match frame.body {
        Some(proto::server_frame::Body::OpenSession(r)) => r.user_id,
        other => panic!("expected OpenSession, got {other:?}"),
    };
    conn.send(&installed_grants_frame(2)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert_eq!(frame.request_id, 2);
    let resp = match frame.body {
        Some(proto::server_frame::Body::QueryInstalledGrants(r)) => r,
        other => panic!("expected QueryInstalledGrants, got {other:?}"),
    };
    assert_eq!(
        resp.latched_subject_user, session_user,
        "the plane's latched subject is the seat's sole user, which this \
         handshake just created and latched"
    );
    resp
}

/// One admission record. `empty_binding` exercises the signed-empty case the
/// mesh-cert layer admits (it bounds the binding's LENGTH, never its emptiness
/// — per-class decoding is what refuses it).
fn grant_record(
    root: &proxenos_mesh_cert::MeshRoot,
    grant_id: &str,
    window: (u64, u64),
    empty_binding: bool,
) -> proxenos_mesh_cert::GrantRecord {
    let binding = if empty_binding {
        Vec::new()
    } else {
        proxenos_grants::encode_binding(&proxenos_grants::Binding::SshAdmissionV1(
            proxenos_grants::binding::SshAdmissionBindingV1 {
                dialer_device_uuids: vec![GRANT_PEER.into()],
                target_services: vec!["ssh".into()],
            },
        ))
        .expect("fixture binding")
    };
    root.mint_grant_record(
        proxenos_mesh_cert::GRANT_SSH_ADMISSION_PROFILE_V1,
        proxenos_mesh_cert::GrantRecordPayload {
            format_version: proxenos_mesh_cert::GRANT_SSH_ADMISSION_PROFILE_V1.format_version(),
            grant_id: grant_id.to_owned(),
            subject_user: GRANT_USER.into(),
            seat_device_uuid: GRANT_SEAT.into(),
            class: proxenos_grants::GrantClass::SshAdmission.discriminant(),
            binding,
            not_before_unix: window.0,
            expires_at_unix: window.1,
            use_count: None,
            human_in_loop: false,
        },
    )
    .expect("mint record")
}

/// A seat with a plane and NO set answers a SUCCESS, not an error — and its
/// plane fields are populated anyway, because posture and ceiling are facts
/// about the plane, which exists on every seat including a mesh-less one.
#[tokio::test]
async fn installed_grants_answers_a_state_when_nothing_is_installed() {
    let h = Harness::start_with_grant_plane().await;
    let resp = read_installed_grants(&h).await;

    assert!(
        resp.installed_set.is_none(),
        "nothing installed is a STATE, carried by message absence rather than \
         by a bool that could contradict a populated record list"
    );
    assert_eq!(resp.posture, "off");
    assert_eq!(
        resp.configured_staleness_secs,
        proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS
    );
    assert_eq!(
        resp.local_device_uuid, "",
        "no snapshot binds this endpoint, so the seat names itself nothing"
    );
    assert!(resp.evaluated_at_unix > 0);
    h.shutdown().await;
}

/// `future/0102`: what the other members have comes with the read, one entry for each. A
/// kernel without the table, as on a seat without mesh, names none.
#[tokio::test]
async fn installed_grants_names_what_the_other_members_have() {
    use proxenos_kernel::EnforcePosture;
    use proxenos_kernel::seat_states::{Answer, Held, Outcome, SeatStates, Standing};
    const ANSWERS: &str = "00000000-0000-4000-8000-0000000000f1";
    const SILENT: &str = "00000000-0000-4000-8000-0000000000f2";
    let h = Harness::start_with_grant_plane().await;
    let now = grant_now();
    let root = proxenos_mesh_cert::MeshRoot::generate();
    let members = [
        (GRANT_LOCAL_ENDPOINT, GRANT_LOCAL_SEAT),
        ([0xf1; 32], ANSWERS),
        ([0xf2; 32], SILENT),
    ];
    let certs = members.map(|(endpoint_id, device_uuid)| {
        let payload = proxenos_mesh_cert::CertPayload {
            format_version: 0,
            endpoint_id: endpoint_id.to_vec(),
            device_uuid: device_uuid.to_owned(),
            role: String::new(),
            allowed_routes: vec![],
            chain_depth: 1,
            not_after_unix: now + 86_400,
            capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                .public_bytes()
                .to_vec(),
            transport_key_kind: 0,
            not_before_unix: now - 86_400,
            key_provenance: 0,
            issuer_key_sec1: vec![],
            user_id: String::new(),
        };
        root.mint(payload).expect("mint cert")
    });
    let list = proxenos_mesh_cert::AuthorizedSet::from_snapshot(
        &root.sign_snapshot(3, &certs, &[]).expect("sign snapshot"),
        &root.root_public_sec1(),
        now,
        proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
    )
    .expect("snapshot");
    *h.grant_membership.as_ref().unwrap().write().unwrap() = list.clone();
    assert_eq!(read_installed_grants(&h).await.members, []);

    let states = Arc::new(SeatStates::default());
    let hashes = list.hashes().unwrap();
    let answer = Answer {
        root_sha256: hashes.root,
        list: Some(Held {
            standing: Standing::InForce,
            seq: 3,
            payload_sha256: hashes.payload,
        }),
        set: Some(Held {
            standing: Standing::Refused(Some("bad_signature")),
            seq: 0,
            payload_sha256: [9; 32],
        }),
        posture: Some(EnforcePosture::Audit),
        serves_ssh: Some(false),
        serves_ssh_agent: Some(true),
        serves_signed_state: Some(false),
    };
    states.look(&list, &[[0xf1; 32]].into(), None, [false; 2]);
    let key = list.capability_pubkey_of(&[0xf1; 32]).unwrap();
    states.record([0xf1; 32], key, Outcome::Answered(answer), now);
    let _ = h.kernel.seat_states.set(states);
    let state = |state: &str, seq, reason: &str| {
        Some(proto::SignedArtifactStateProto {
            state: state.into(),
            seq,
            reason: reason.into(),
        })
    };
    // A 0 and a false that were said are not the same as nothing said.
    assert_eq!(
        read_installed_grants(&h).await.members,
        [
            proto::MemberSignedStateProto {
                device_uuid: ANSWERS.into(),
                connected: true,
                last_exchange_at_unix: Some(now),
                serves_signed_state: Some(false),
                older_build_suspected: false,
                posture: "audit".into(),
                serves_ssh: Some(false),
                serves_ssh_agent: Some(true),
                list: state("in_force", Some(3), ""),
                set: state("refused", Some(0), "bad_signature"),
            },
            proto::MemberSignedStateProto {
                device_uuid: SILENT.into(),
                list: state("not_confirmed", None, ""),
                set: state("not_confirmed", None, ""),
                ..Default::default()
            },
        ]
    );
    h.shutdown().await;
}

/// The read projects the WHOLE installed set — signed order, other seats'
/// records included — and pairs each record's window with its binding.
#[tokio::test]
async fn installed_grants_projects_the_whole_set_in_signed_order() {
    let h = Harness::start_with_grant_plane().await;
    let plane = h.kernel.grants.clone().expect("the harness installed one");
    let root = proxenos_mesh_cert::MeshRoot::generate();
    let now = grant_now();
    enrol_harness_seat(&h, &root, now);

    // Composed TWO HOURS ago, against a signer cadence of one hour. That
    // straddle is load-bearing: the set is stale under the signer's ceiling and
    // fresh under the 90-day local one, so `stale` can only be true if the
    // EFFECTIVE ceiling reached the predicate. A seconds-old fixture would be
    // fresh under both and would pass even if `set_freshness` were called with
    // the configured ceiling.
    let issued_at = now - 7200;

    // Three records, deliberately NOT in id order so "signed order" and
    // "sorted" are distinguishable: one live, one already expired, one whose
    // binding the signer left empty.
    let signed = root
        .sign_grant_set(
            proxenos_mesh_cert::GRANT_SET_PROFILE_V1,
            7,
            issued_at,
            None,
            Some(3600),
            vec![
                grant_record(&root, "g-zulu", (now - 60, now + 86_400), false),
                grant_record(&root, "g-alpha", (now - 7200, now - 3600), false),
                grant_record(&root, "g-mike", (now - 60, now + 86_400), true),
            ],
        )
        .expect("sign set");
    let verified =
        proxenos_mesh_cert::verify_grant_set(&signed, &root.root_public_sec1(), GRANT_SEAT)
            .expect("verify set");
    plane.install_if_greater(verified);

    let resp = read_installed_grants(&h).await;
    assert_eq!(
        resp.local_device_uuid, GRANT_LOCAL_SEAT,
        "the seat's LIVE resolution, from the snapshot binding this endpoint — \
         NOT any record's signed seat"
    );
    let set = resp.installed_set.expect("a set is installed");
    assert_eq!(set.seq, 7);
    assert_eq!(
        set.issued_at_unix, issued_at,
        "the signed value, echoed verbatim"
    );
    // Derived from the response's OWN clock sample, not the test's: the point
    // of a single `evaluated_at_unix` is that every read-time value agrees with
    // it, and a tolerance assertion would let a second sample slip in unseen.
    assert_eq!(
        set.age_secs,
        resp.evaluated_at_unix.saturating_sub(set.issued_at_unix),
        "age is exactly the response's own instant minus issuance"
    );
    assert_eq!(set.refresh_interval_secs, 3600, "the signer's own cadence");
    assert_eq!(
        set.effective_staleness_secs, 3600,
        "min(signer, configured): the signer is tighter than the 90-day default"
    );
    assert!(
        set.stale,
        "and the EFFECTIVE ceiling is what the PREDICATE received: two hours \
         old is stale under the signer's hour and FRESH under the local 90 \
         days, so this is false unless the min() actually reached set_freshness"
    );
    assert_eq!(set.scope_device_uuid, "", "absent scope = fleet-wide");
    assert_eq!(set.dropped_unverifiable, 0);
    assert!(set.dropped_duplicate_ids.is_empty());

    assert_eq!(
        set.records
            .iter()
            .map(|r| r.grant_id.as_str())
            .collect::<Vec<_>>(),
        vec!["g-zulu", "g-alpha", "g-mike"],
        "the SIGNER's order, verbatim — sorting would destroy the signer's own \
         ordering and make two seats render one artifact differently"
    );

    // The three binding cases, which `within_validity_window` — never
    // emptiness — is what distinguishes.
    let live = &set.records[0];
    assert!(live.within_validity_window);
    assert!(!live.binding.is_empty(), "current + bytes: decode it");
    assert_eq!(live.grant_class, "ssh-admission");
    assert_eq!(
        live.class_discriminant,
        proxenos_grants::GrantClass::SshAdmission.discriminant()
    );
    assert_eq!(live.subject_user, GRANT_USER, "the SIGNED subject");
    assert_eq!(live.seat_device_uuid, GRANT_SEAT, "the SIGNED seat");
    assert_eq!(live.use_count, 0, "absent use_count = uncounted");

    let expired = &set.records[1];
    assert!(!expired.within_validity_window);
    assert!(
        expired.binding.is_empty(),
        "outside its window the binding is WITHHELD — `valid_at` is the only \
         door to it, which is what makes a forgotten expiry check a \
         compile-time failure for every enforcement caller"
    );
    assert_eq!(
        expired.expires_at_unix,
        now - 3600,
        "and the window still renders, so a client can say WHY it is withheld"
    );

    let signed_empty = &set.records[2];
    assert!(signed_empty.within_validity_window);
    assert!(
        signed_empty.binding.is_empty(),
        "a signed-EMPTY binding verifies at the mesh-cert layer and fails only \
         at per-class decoding, so current+empty must render MALFORMED — and it \
         is distinguishable from `withheld` ONLY via within_validity_window"
    );

    h.shutdown().await;
}

/// The read is not a consequential operation, so it adds no `grant.*` kind —
/// but it IS attributed, and the capability gate's own row is what does that.
/// Both halves matter: a gate that silently stopped auditing would still pass
/// a test that only asserted absence.
#[tokio::test]
async fn installed_grants_adds_no_grant_kind_but_is_still_attributed() {
    let h = Harness::start_with_grant_plane().await;
    let before = h
        .kernel
        .audit
        .query(proxenos_audit::AuditQuery::default())
        .await
        .unwrap()
        .len();

    let _ = read_installed_grants(&h).await;

    let after = h
        .kernel
        .audit
        .query(proxenos_audit::AuditQuery::default())
        .await
        .unwrap();
    let delta: Vec<&str> = after
        .iter()
        .skip(before)
        .map(|e| e.event_kind.as_str())
        .collect();
    assert!(
        !delta.iter().any(|k| k.starts_with("grant.")),
        "a read is not a consequential operation: {delta:?}"
    );
    assert!(
        delta.contains(&"capability.checked"),
        "but it IS attributed — the gate records who read this seat's \
         authorization graph: {delta:?}"
    );
    h.shutdown().await;
}

/// The gate is real, and it is `SystemMetadata` — the `QueryAudit` twin.
/// Revoked through the wire, the tag-98 test's discipline.
#[tokio::test]
async fn installed_grants_refuses_a_session_without_system_metadata() {
    let h = Harness::start_with_grant_plane().await;
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();

    conn.send(&proto::ClientFrame {
        request_id: 2,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: "session".to_string(),
            },
        )),
    })
    .await
    .unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    let system_metadata_id = match frame.body {
        Some(proto::server_frame::Body::ListCapabilities(l)) => l
            .capabilities
            .iter()
            .find(|c| c.grant_kind == "system_metadata")
            .expect("the owner session holds SystemMetadata")
            .id
            .clone(),
        other => panic!("expected ListCapabilities, got {other:?}"),
    };

    // Held: the read answers.
    conn.send(&installed_grants_frame(3)).await.unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::QueryInstalledGrants(_))
    ));

    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::RevokeCapability(
            proto::RevokeCapabilityRequest {
                capability_id: system_metadata_id,
                reason: "test".to_string(),
            },
        )),
    })
    .await
    .unwrap();
    let frame: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::RevokeCapability(_))
    ));

    // Revoked: the binding graph is no longer readable.
    conn.send(&installed_grants_frame(5)).await.unwrap();
    expect_error(&mut conn, 5, error_codes::PERMISSION_DENIED).await;

    drop(conn);
    h.shutdown().await;
}

/// A kernel with NO plane is a wiring fault, not a seat state, and must not be
/// confused with "nothing installed" — which is a success.
#[tokio::test]
async fn installed_grants_is_unavailable_without_a_plane() {
    let h = Harness::start().await; // no grant plane
    let mut conn = h.connect().await;
    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame =
        tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
            .await
            .expect("no response within 5s — a dispatch handler likely dropped the frame")
            .unwrap()
            .unwrap();

    conn.send(&installed_grants_frame(2)).await.unwrap();
    let msg = expect_error(&mut conn, 2, error_codes::UNAVAILABLE).await;
    assert!(msg.contains("grant plane"), "names the failure: {msg}");

    drop(conn);
    h.shutdown().await;
}
