// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/4.3: the DIALING seat's side of the agent sink. Kept apart from
//! `tests.rs`, which is phase 3's local-door suite and whose behaviour this
//! milestone must not change (P4-31) — the only edit there is the one struct
//! field the compiler requires.
//!
//! gortyn/8.3: runs on the Windows lane too — the host door's authority tests
//! are P8-18's pin there. The driver is generic over its stream, so the
//! client end is a socket pair on Unix and an in-memory duplex on Windows
//! ([`stream_pair`]); the tests that drive the Unix-only per-sandbox LOCAL
//! door or the sandbox sink are gated `unix` one by one.

use super::*;
// On Unix these reach the suite through `super::*`; `agent.rs` imports them
// for its Unix-only local door, so the Windows lane names them here.
use proxenos_audit::SqliteAuditLog;
use proxenos_capabilities::CapabilityEngineImpl;
use proxenos_mesh_cert::{AuthorizedSet, CertPayload, MeshRoot, VerifierPolicy};
#[cfg(windows)]
use proxenos_proto::audit::AgentConnectionClosedPayload;
#[cfg(windows)]
use proxenos_ssh_agent_broker::connection::Connection;
use proxenos_store::Store;
use std::sync::RwLock;
use tempfile::TempDir;
use time::OffsetDateTime;
#[cfg(windows)]
use tokio::io::AsyncWrite;

const FORWARD_TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";

/// A broker with the two availability inputs set INDEPENDENTLY. The grant
/// plane is a real one over an empty membership because the type demands it —
/// `available` and `open_forward` never read it, which these tests rely on:
/// nothing here is a posture or a grant question.
async fn broker(upstream: bool, mesh_configured: bool) -> (TempDir, AgentBroker) {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let pool = store.pool().clone();
    let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
    let root = MeshRoot::generate();
    let now = now_unix();
    let endpoint = [1u8; 32];
    let cert = root
        .mint(CertPayload {
            endpoint_id: endpoint.to_vec(),
            device_uuid: SEAT.to_owned(),
            chain_depth: 1,
            not_before_unix: now - 60,
            not_after_unix: now + 3600,
            capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                .public_bytes()
                .to_vec(),
            ..Default::default()
        })
        .unwrap();
    let membership = AuthorizedSet::from_snapshot(
        &root.sign_snapshot(1, &[cert], &[]).unwrap(),
        &root.root_public_sec1(),
        now,
        VerifierPolicy::AllowDevSoftware,
    )
    .unwrap();
    let plane = Arc::new(GrantPlane::new(
        Arc::new(proxenos_kernel::SqliteGrantLedger::new(pool.clone())),
        Arc::new(RwLock::new(membership)),
        endpoint,
        None,
        proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
        EnforcePosture::Off,
    ));
    let broker = AgentBroker {
        capabilities: Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone())),
        shutdown: CancellationToken::new(),
        work: TaskTracker::new(),
        upstream: upstream.then(|| dir.path().join("upstream.sock")),
        mesh_configured,
        plane,
        // gortyn/6.4c: no helper, so no factor — this door never asks.
        #[cfg(unix)]
        approvals: Arc::new(crate::grants::signing::ask::Approvals::new(
            &crate::approval::Settings {
                timeout_secs: 30,
                prefer_factor: None,
            },
            crate::approval::Helpers::default(),
            dir.path(),
            0,
        )),
        #[cfg(unix)]
        sheets: Arc::new(crate::approval::sheet::SheetSources::new(
            proxenos_sandbox::SandboxStore::new(pool.clone()),
            Arc::new(proxenos_recipes::SqliteRecipeRegistry::new(
                pool.clone(),
                audit.clone(),
            )),
            Arc::new(proxenos_kernel::ssh::SshPinStore::new(dir.path())),
            Vec::new(),
        )),
        audit,
        pins: Arc::new(proxenos_kernel::ssh::SshPinStore::new(dir.path())),
    };
    (dir, broker)
}

/// P4-33 / P4-31, the whole 2x2: a LOCAL mount's answer is the local upstream
/// and NOTHING else — an upstream-less seat still refuses a local create even
/// with a mesh — while a FORWARDING mount's answer is the mesh and nothing
/// else, because the keys it reaches are the target seat's.
#[tokio::test]
async fn availability_answers_per_plane_and_never_crosses() {
    for (upstream, mesh) in [(false, false), (false, true), (true, false), (true, true)] {
        let (_dir, broker) = broker(upstream, mesh).await;
        assert_eq!(
            broker.available(None),
            upstream,
            "local mount, upstream={upstream} mesh={mesh}"
        );
        assert_eq!(
            broker.available(Some(FORWARD_TARGET)),
            mesh,
            "forwarding mount, upstream={upstream} mesh={mesh}"
        );
    }
}

/// The target is not consulted beyond its presence: `available` is a
/// configuration question, and per-target authority is the capability check's
/// job at the door. A seat-shaped answer here would be a second, unaudited
/// place for forwarding policy to live.
#[tokio::test]
async fn availability_does_not_judge_which_seat() {
    let (_dir, broker) = broker(false, true).await;
    for target in [
        FORWARD_TARGET,
        "0b1c2d3e-4f5a-4b6c-8d7e-9f0a1b2c3d4e",
        "not-even-a-uuid",
    ] {
        assert!(broker.available(Some(target)), "{target}");
    }
}

// =============================================================================
// The forwarding door (S4b): P4-35…43, P4-45
// =============================================================================

use super::forward::{
    AgentDoors, AgentForwarder, DOOR_AUTHORED_REASONS, ForwardError, ForwardOpenError, ForwardSlot,
    ForwardStream, ForwarderSlot, StreamGone, relayed_reason,
};
use proptest::strategy::Strategy as _;
use prost::Message as _;
use proxenos_audit::AuditQuery;
#[cfg(unix)]
use proxenos_sandbox::agent::AgentConnectionSink as _;
use proxenos_ssh_agent_broker::framing::encode_frame;
use proxenos_ssh_agent_broker::generators::{
    KeyAlgorithm, TestKey, encode_session_bind, encode_sign_request,
};
use proxenos_ssh_agent_broker::identities::{Identity, encode_identities_answer};
use proxenos_ssh_agent_broker::wire::Writer;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;
#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};

/// The test's end of one door connection. A socket pair on Unix, where the
/// doors' streams are sockets; an in-memory duplex on Windows, which has no
/// socketpair. The driver is generic over the stream, so either drives the
/// same code.
#[cfg(unix)]
type ClientStream = UnixStream;
#[cfg(windows)]
type ClientStream = tokio::io::DuplexStream;

/// One connected pair: the client's end and the door's.
#[cfg(unix)]
fn stream_pair() -> (ClientStream, UnixStream) {
    UnixStream::pair().unwrap()
}
#[cfg(windows)]
fn stream_pair() -> (ClientStream, tokio::io::DuplexStream) {
    tokio::io::duplex(1 << 16)
}

/// Another key-holding seat, for the K1-behind-K2 cases.
const OTHER_TARGET: &str = "0b1c2d3e-4f5a-4b6c-8d7e-9f0a1b2c3d4e";
const USER: &str = "123e4567-e89b-12d3-a456-426614174000";
const RECIPE_HASH: &str = "5f2c0e7a9b1d4c6e8f0a2b4c6d8e0f1a3b5c7d9e1f2a4b6c8d0e2f4a6b8c0d1e";
const FAILURE_BYTES: [u8; 5] = [0, 0, 0, 1, 5];

// ---- the counting fake -------------------------------------------------------

/// What the fake key-holding seat does with one request. Absent a script it
/// answers as an honest seat would.
#[derive(Clone)]
enum Answer {
    Reply(Vec<u8>),
    Refused(String),
    Lost,
    Violation,
    Hang,
}

#[derive(Clone, Copy)]
enum Kill {
    Lost,
    Violation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Opened {
    target: String,
    correlation_id: String,
    slot: Option<ForwardSlot>,
}

#[derive(Default)]
struct Seen {
    /// Every open ATTEMPT that reached the seam, refused ones included — the
    /// dial events of this rig.
    opens: Vec<Opened>,
    /// Every message put on any stream, in order: the mesh's frame counter.
    frames: Vec<Vec<u8>>,
    live: usize,
    peak: usize,
    resets: usize,
    /// Streams that ended WITHOUT a reset: the dialer's FIN.
    fins: usize,
}

/// The second implementer of the seam: a key-holding seat that counts. It is
/// what makes "ZERO frames on the mesh" and "zero dial events" assertions
/// about the door rather than about an iroh rig.
struct Fake {
    seen: Mutex<Seen>,
    refuse_open: Mutex<Option<ForwardOpenError>>,
    script: Mutex<VecDeque<Answer>>,
    kill: tokio::sync::watch::Sender<Option<Kill>>,
    /// The key-holding seat's per-peer stream bound, as this seat meets it.
    peer_stream_limit: usize,
    key: TestKey,
}

impl Fake {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            seen: Mutex::new(Seen::default()),
            refuse_open: Mutex::new(None),
            script: Mutex::new(VecDeque::new()),
            kill: tokio::sync::watch::channel(None).0,
            // `proxenos_mesh::AGENT_PEER_STREAM_LIMIT`, restated: this module
            // must build without the mesh crate. The adapter's const
            // assertion is what ties the door's bound to the real number.
            peer_stream_limit: 64,
            key: TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]),
        })
    }

    fn script(&self, answers: impl IntoIterator<Item = Answer>) {
        self.script.lock().unwrap().extend(answers);
    }

    /// An honest seat's identities answer, as its own filter leaves it: plain
    /// keys, each comment its fingerprint. `[type] ++ payload`, unframed.
    fn identities_message(&self) -> Vec<u8> {
        let blob = self.key.public_blob();
        let fingerprint = Fingerprint::of_blob(&blob);
        encode_identities_answer(&[Identity {
            blob: &blob,
            comment: fingerprint.as_str().as_bytes(),
        }])
        .unwrap()[4..]
            .to_vec()
    }

    fn sign_message() -> Vec<u8> {
        let mut w = Writer::new();
        w.put_string(b"a signature from the key-holding seat");
        encode_frame(14, &w.into_bytes()).unwrap()[4..].to_vec()
    }

    fn honest(&self, message: &[u8]) -> Answer {
        Answer::Reply(match message[0] {
            11 => self.identities_message(),
            13 => Self::sign_message(),
            27 => vec![6],
            other => panic!("a message of type {other} must never cross"),
        })
    }
}

/// `Arc<Fake>` is the forwarder, so a test keeps its handle on the counters.
struct FakeForwarder(Arc<Fake>);

#[async_trait::async_trait]
impl AgentForwarder for FakeForwarder {
    async fn open(
        &self,
        target_device_uuid: &str,
        correlation_id: &str,
        slot: Option<ForwardSlot>,
    ) -> Result<Box<dyn ForwardStream>, ForwardOpenError> {
        let fake = &self.0;
        let mut seen = fake.seen.lock().unwrap();
        seen.opens.push(Opened {
            target: target_device_uuid.to_owned(),
            correlation_id: correlation_id.to_owned(),
            slot,
        });
        if let Some(refusal) = fake.refuse_open.lock().unwrap().take() {
            return Err(refusal);
        }
        if seen.live >= fake.peer_stream_limit {
            return Err(ForwardOpenError::Refused("peer_stream_limit".into()));
        }
        seen.live += 1;
        seen.peak = seen.peak.max(seen.live);
        Ok(Box::new(FakeStream {
            fake: fake.clone(),
            kill: fake.kill.subscribe(),
            reset: false,
        }))
    }
}

struct FakeStream {
    fake: Arc<Fake>,
    kill: tokio::sync::watch::Receiver<Option<Kill>>,
    reset: bool,
}

impl Drop for FakeStream {
    fn drop(&mut self) {
        let mut seen = self.fake.seen.lock().unwrap();
        seen.live -= 1;
        if !self.reset {
            seen.fins += 1;
        }
    }
}

#[async_trait::async_trait]
impl ForwardStream for FakeStream {
    async fn request(
        &mut self,
        message: Zeroizing<Vec<u8>>,
    ) -> Result<Zeroizing<Vec<u8>>, ForwardError> {
        let answer = {
            self.fake.seen.lock().unwrap().frames.push(message.to_vec());
            let scripted = self.fake.script.lock().unwrap().pop_front();
            scripted.unwrap_or_else(|| self.fake.honest(&message))
        };
        match answer {
            Answer::Reply(reply) => Ok(Zeroizing::new(reply)),
            Answer::Refused(reason) => Err(ForwardError::Refused(reason)),
            Answer::Lost => Err(ForwardError::Gone(StreamGone::Lost("gap timeout".into()))),
            Answer::Violation => {
                // The client stream resets before it reports a violation.
                self.reset();
                Err(ForwardError::Gone(StreamGone::Violation(
                    "request arrived at the dialer".into(),
                )))
            }
            Answer::Hang => std::future::pending().await,
        }
    }

    async fn idle(&mut self) -> StreamGone {
        loop {
            match *self.kill.borrow_and_update() {
                Some(Kill::Lost) => return StreamGone::Lost("dead connection".into()),
                Some(Kill::Violation) => {
                    self.reset = true;
                    self.fake.seen.lock().unwrap().resets += 1;
                    return StreamGone::Violation("reply with nothing pending".into());
                }
                None => {}
            }
            if self.kill.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    fn reset(&mut self) {
        if !self.reset {
            self.reset = true;
            self.fake.seen.lock().unwrap().resets += 1;
        }
    }
}

// ---- the rig -------------------------------------------------------------------

struct DoorRig {
    doors: AgentDoors,
    fake: Arc<Fake>,
    scope: AgentScope,
    forward: AgentForwardScope,
    session: String,
    key: TestKey,
    host: TestKey,
    /// Message types this seat's OWN upstream agent was asked for. A
    /// forwarding door must leave it empty, always (P4-40).
    local_upstream: Arc<Mutex<Vec<u8>>>,
    upstream_task: tokio::task::JoinHandle<()>,
    pool: sqlx::SqlitePool,
    _dir: TempDir,
}

impl Drop for DoorRig {
    fn drop(&mut self) {
        self.upstream_task.abort();
    }
}

async fn insert_capability(
    pool: &sqlx::SqlitePool,
    session: &str,
    grant: &CapabilityGrant,
    kind: &str,
) -> proxenos_types::CapabilityId {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let id = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, ?, ?, ?, ?, ?, ?, 'forward-test')")
        .bind(id.to_string()).bind(kind).bind(proxenos_capabilities::encode_grant(grant))
        .bind(USER).bind(session).bind(session).bind(&now).execute(pool).await.unwrap();
    proxenos_types::CapabilityId(id)
}

/// gortyn/4.4: a USER-bound capability — both `bound_to_*` NULL, which is
/// what the host door's selector looks for. `issued_at` is explicit so the
/// "oldest wins" and "a stranger's pair is OLDER" cases can order rows.
async fn insert_user_capability(
    pool: &sqlx::SqlitePool,
    owner: &str,
    issuer_session: &str,
    grant: &CapabilityGrant,
    kind: &str,
    issued_at: OffsetDateTime,
) -> proxenos_types::CapabilityId {
    use time::format_description::well_known::Rfc3339;
    let id = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, issued_by_session, issued_at, label) VALUES (?, ?, ?, ?, ?, ?, 'ssh-agent-forward')")
        .bind(id.to_string()).bind(kind).bind(proxenos_capabilities::encode_grant(grant))
        .bind(owner).bind(issuer_session).bind(issued_at.format(&Rfc3339).unwrap())
        .execute(pool).await.unwrap();
    proxenos_types::CapabilityId(id)
}

/// A second human on this seat, with their own session to issue from.
async fn insert_stranger(pool: &sqlx::SqlitePool) -> (String, String) {
    use time::format_description::well_known::Rfc3339;
    let stamp = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let user = uuid::Uuid::new_v4().to_string();
    let auth = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO users (id, handle, display_name, created_at, updated_at) VALUES (?, 'stranger', 'Stranger', ?, ?)")
        .bind(&user).bind(&stamp).bind(&stamp).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) VALUES (?, ?, 'local_os', '{\"uid\":\"1\"}', ?)")
        .bind(&auth).bind(&user).bind(&stamp).execute(pool).await.unwrap();
    let session = uuid::Uuid::new_v4().to_string();
    let later = (OffsetDateTime::now_utc() + time::Duration::hours(1))
        .format(&Rfc3339)
        .unwrap();
    sqlx::query("INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, client_host, opened_at, expires_at) VALUES (?, ?, ?, 'forward-test', '0', 'localhost', ?, ?)")
        .bind(&session).bind(&user).bind(&auth).bind(&stamp).bind(&later).execute(pool).await.unwrap();
    (user, session)
}

async fn insert_session(pool: &sqlx::SqlitePool, auth: &str) -> String {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (OffsetDateTime::now_utc() + time::Duration::hours(1))
        .format(&Rfc3339)
        .unwrap();
    let session = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, client_host, opened_at, expires_at) VALUES (?, ?, ?, 'forward-test', '0', 'localhost', ?, ?)")
        .bind(&session).bind(USER).bind(auth).bind(&now).bind(&later).execute(pool).await.unwrap();
    session
}

/// One sandbox row under `session`, with its own presence capability — the
/// audit log's sandbox attribution is a foreign key.
async fn insert_sandbox(pool: &sqlx::SqlitePool, session: &str) -> AgentScope {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let lifecycle = insert_capability(
        pool,
        session,
        &CapabilityGrant::sandbox_lifecycle_any(),
        "sandbox_lifecycle",
    )
    .await;
    let sandbox = SandboxId(uuid::Uuid::new_v4());
    sqlx::query("INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, created_at, label) VALUES (?, 'native_linux', ?, ?, ?, ?, X'', X'', 1000, ?, 'forward-test')")
        .bind(sandbox.0.to_string()).bind(format!("forward-{}", sandbox.0)).bind(USER).bind(session)
        .bind(lifecycle.0.to_string()).bind(&now).execute(pool).await.unwrap();
    AgentScope {
        sandbox,
        session: proxenos_types::SessionId(session.parse().unwrap()),
        capability: insert_capability(
            pool,
            session,
            &CapabilityGrant::agent_brokering_presence(),
            "agent_brokering",
        )
        .await,
    }
}

impl DoorRig {
    /// A dialing seat named [`SEAT`], with NO grant set installed — so at
    /// `on` its LOCAL door refuses every sign — forwarding to `target` under
    /// a tag-29 capability minted for `capability_target`.
    async fn new(posture: EnforcePosture, target: &str, capability_target: &str) -> Self {
        use time::{OffsetDateTime, format_description::well_known::Rfc3339};
        let (dir, mut broker) = broker(true, true).await;
        // The shared fixture's plane is `Off`; this rig's is the caller's.
        let root = MeshRoot::generate();
        let now = now_unix();
        let endpoint = [1u8; 32];
        let cert = root
            .mint(CertPayload {
                endpoint_id: endpoint.to_vec(),
                device_uuid: SEAT.to_owned(),
                chain_depth: 1,
                not_before_unix: now - 60,
                not_after_unix: now + 3600,
                capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                    .public_bytes()
                    .to_vec(),
                ..Default::default()
            })
            .unwrap();
        let membership = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &[cert], &[]).unwrap(),
            &root.root_public_sec1(),
            now,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        let pool = store.pool().clone();
        broker.plane = Arc::new(GrantPlane::new(
            Arc::new(proxenos_kernel::SqliteGrantLedger::new(pool.clone())),
            Arc::new(RwLock::new(membership)),
            endpoint,
            Some(proxenos_types::UserId(USER.parse().unwrap())),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            posture,
        ));

        let stamp = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        let auth = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO users (id, handle, display_name, created_at, updated_at) VALUES (?, 'forward-test', 'Forward test', ?, ?)")
            .bind(USER).bind(&stamp).bind(&stamp).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) VALUES (?, ?, 'local_os', '{}', ?)")
            .bind(&auth).bind(USER).bind(&stamp).execute(&pool).await.unwrap();
        let session = insert_session(&pool, &auth).await;
        let scope = insert_sandbox(&pool, &session).await;
        let forward = AgentForwardScope {
            target_device_uuid: target.to_owned(),
            capability: insert_capability(
                &pool,
                &session,
                &CapabilityGrant::AgentForward {
                    target_device_uuids: vec![capability_target.to_owned()],
                },
                "agent_forward",
            )
            .await,
            recipe_content_hash: RECIPE_HASH.to_owned(),
        };

        // This seat's OWN agent. It records and refuses: a forwarding door
        // that ever reached it has already failed. Unix only: on Windows no
        // local driver exists to reach it (the per-sandbox local door is
        // Unix-only), so the recorder there stays empty by construction.
        let local_upstream = Arc::new(Mutex::new(Vec::new()));
        #[cfg(windows)]
        let upstream_task = tokio::spawn(async {});
        #[cfg(unix)]
        let listener = UnixListener::bind(dir.path().join("upstream.sock")).unwrap();
        #[cfg(unix)]
        let recorded = local_upstream.clone();
        #[cfg(unix)]
        let upstream_task = tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let recorded = recorded.clone();
                tokio::spawn(async move {
                    while let Ok(frame) = read_frame(&mut socket).await {
                        recorded.lock().unwrap().push(frame.kind());
                        if socket.write_all(&FAILURE_BYTES).await.is_err() {
                            break;
                        }
                    }
                });
            }
        });

        let fake = Fake::new();
        let forwarder = ForwarderSlot::default();
        assert!(forwarder.set(Arc::new(FakeForwarder(fake.clone()))).is_ok());
        drop(store);
        Self {
            doors: AgentDoors { broker, forwarder },
            fake,
            scope,
            forward,
            session,
            key: TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]),
            host: TestKey::from_seed(KeyAlgorithm::Ed25519, [3; 32]),
            local_upstream,
            upstream_task,
            pool,
            _dir: dir,
        }
    }

    async fn forwarding(posture: EnforcePosture) -> Self {
        Self::new(posture, FORWARD_TARGET, FORWARD_TARGET).await
    }

    fn connect(&self) -> (ClientStream, CancellationToken, tokio::task::JoinHandle<()>) {
        self.connect_as(self.scope, self.forward.clone())
    }

    fn connect_as(
        &self,
        scope: AgentScope,
        forward: AgentForwardScope,
    ) -> (ClientStream, CancellationToken, tokio::task::JoinHandle<()>) {
        let (client, socket) = stream_pair();
        let stop = CancellationToken::new();
        let child = stop.clone();
        let doors = self.doors.clone();
        let task = tokio::spawn(async move {
            doors.serve_forward(scope, &forward, socket, child).await;
        });
        (client, stop, task)
    }

    /// gortyn/4.4: arm this seat's HOST door for `seat`, as the owner would —
    /// two User-bound halves through the ordinary issue path's columns.
    /// Returns `(tag 28, tag 29)`.
    async fn arm_host_door(
        &self,
        seat: &str,
    ) -> (proxenos_types::CapabilityId, proxenos_types::CapabilityId) {
        let issuer = self.session.clone();
        let presence = insert_user_capability(
            &self.pool,
            USER,
            &issuer,
            &CapabilityGrant::agent_brokering_presence(),
            "agent_brokering",
            OffsetDateTime::now_utc(),
        )
        .await;
        let forward = insert_user_capability(
            &self.pool,
            USER,
            &issuer,
            &CapabilityGrant::AgentForward {
                target_device_uuids: vec![seat.to_owned()],
            },
            "agent_forward",
            OffsetDateTime::now_utc(),
        )
        .await;
        (presence, forward)
    }

    /// One client on the HOST door, over a socket pair. The door's own
    /// listener is P4-51; what this drives is the asker.
    fn connect_host(
        &self,
        door: Arc<super::host_door::HostDoor>,
    ) -> (ClientStream, CancellationToken, tokio::task::JoinHandle<()>) {
        let (client, socket) = stream_pair();
        let stop = CancellationToken::new();
        let child = stop.clone();
        let doors = self.doors.clone();
        let task = tokio::spawn(async move {
            doors.serve_host(&door, socket, child).await;
        });
        (client, stop, task)
    }

    /// Whole entries of one kind — the ACTOR columns, which is what P4-50 is
    /// about and what a decoded payload alone cannot show.
    async fn entries(&self, kind: &str) -> Vec<proxenos_audit::AuditEntry> {
        self.doors
            .broker
            .audit
            .query(AuditQuery {
                event_kind: Some(kind.into()),
                ..Default::default()
            })
            .await
            .unwrap()
    }

    async fn revoke(&self, capability: proxenos_types::CapabilityId) {
        sqlx::query(
            "UPDATE capabilities SET revoked_at = issued_at, revoke_reason = 'test' WHERE id = ?",
        )
        .bind(capability.0.to_string())
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn rows(&self) -> Vec<AgentRequestPayload> {
        self.doors
            .broker
            .audit
            .query(AuditQuery {
                event_kind: Some("agent.request".into()),
                ..Default::default()
            })
            .await
            .unwrap()
            .into_iter()
            .map(|entry| AgentRequestPayload::decode(entry.payload.as_slice()).unwrap())
            .collect()
    }

    async fn closes(&self) -> Vec<AgentConnectionClosedPayload> {
        self.doors
            .broker
            .audit
            .query(AuditQuery {
                event_kind: Some("agent.connection_closed".into()),
                ..Default::default()
            })
            .await
            .unwrap()
            .into_iter()
            .map(|entry| AgentConnectionClosedPayload::decode(entry.payload.as_slice()).unwrap())
            .collect()
    }

    fn seen<T>(&self, read: impl FnOnce(&Seen) -> T) -> T {
        read(&self.fake.seen.lock().unwrap())
    }

    fn bind(&self, forwarding: u8) -> Vec<u8> {
        let bind = encode_session_bind(
            &self.host.public_blob(),
            &[8; 32],
            &self.host.sign(&[8; 32]),
            forwarding,
        );
        encode_frame(27, &bind.bytes).unwrap()
    }

    fn sign(&self) -> Vec<u8> {
        sign_request(&self.key, &sshsig("git"))
    }
}

const IDENTITIES: [u8; 5] = [0, 0, 0, 1, 11];

fn sshsig(namespace: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_raw(b"SSHSIG")
        .put_string(namespace.as_bytes())
        .put_string(b"")
        .put_string(b"sha256")
        .put_string(&[7; 32]);
    w.into_bytes()
}

/// A host-bound userauth under session id `[8; 32]` — the one [`DoorRig::bind`]
/// proves.
fn userauth(key: &TestKey, host: &TestKey) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_string(&[8; 32])
        .put_u8(50)
        .put_string(b"git")
        .put_string(b"ssh-connection")
        .put_string(b"publickey-hostbound-v00@openssh.com")
        .put_u8(1)
        .put_string(b"ssh-ed25519")
        .put_string(&key.public_blob())
        .put_string(&host.public_blob());
    w.into_bytes()
}

fn sign_request(key: &TestKey, data: &[u8]) -> Vec<u8> {
    encode_frame(13, &encode_sign_request(&key.public_blob(), data, 0).bytes).unwrap()
}

/// One request, and the reply's RAW bytes — several pins are about exactly
/// which bytes the client is handed.
async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(socket: &mut S, request: &[u8]) -> Vec<u8> {
    tokio::time::timeout(Duration::from_secs(5), async {
        socket.write_all(request).await.unwrap();
        let mut header = [0u8; 4];
        socket.read_exact(&mut header).await.unwrap();
        let mut reply = header.to_vec();
        reply.resize(4 + u32::from_be_bytes(header) as usize, 0);
        socket.read_exact(&mut reply[4..]).await.unwrap();
        reply
    })
    .await
    .expect("the door must answer")
}

/// The serve task's end, bounded: a door that fails to CLOSE a connection it
/// must close is a red, not a hung run.
async fn ends(task: tokio::task::JoinHandle<()>) {
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("the door ends the connection")
        .unwrap();
}

async fn reads_eof<S: AsyncRead + Unpin>(socket: &mut S) -> bool {
    matches!(
        tokio::time::timeout(Duration::from_secs(5), socket.read(&mut [0u8; 1])).await,
        Ok(Ok(0))
    )
}

// ---- P4-35 ---------------------------------------------------------------------

/// P4-35: the forward capability is value-checked per request against EXACTLY
/// `{the door's target}`, and the engine re-validates its kind, holder and
/// coverage each time. The discriminating row is the first: a capability
/// minted for K1 behind a door targeting K2. An EMPTY requested set — the
/// lattice bottom — passes against it, which is the splice this pin reds on.
#[tokio::test]
async fn a_forward_capability_that_does_not_cover_the_doors_target_refuses_before_any_dial() {
    // (what the door is handed as its tag-29 capability, why it must refuse)
    for case in ["minted for another seat", "another kind", "another holder"] {
        let rig = DoorRig::new(EnforcePosture::Off, FORWARD_TARGET, OTHER_TARGET).await;
        let mut forward = rig.forward.clone();
        match case {
            "minted for another seat" => {}
            "another kind" => forward.capability = rig.scope.capability,
            "another holder" => {
                let auth: String = sqlx::query_scalar("SELECT id FROM auth_methods")
                    .fetch_one(&rig.pool)
                    .await
                    .unwrap();
                let stranger = insert_session(&rig.pool, &auth).await;
                forward.capability = insert_capability(
                    &rig.pool,
                    &stranger,
                    &CapabilityGrant::AgentForward {
                        target_device_uuids: vec![FORWARD_TARGET.to_owned()],
                    },
                    "agent_forward",
                )
                .await;
            }
            _ => unreachable!(),
        }
        let (mut client, _stop, task) = rig.connect_as(rig.scope, forward.clone());
        assert_eq!(
            exchange(&mut client, &IDENTITIES).await,
            FAILURE_BYTES,
            "{case}"
        );
        ends(task).await;
        assert!(
            reads_eof(&mut client).await,
            "{case}: the connection closes"
        );
        assert!(
            rig.seen(|s| s.opens.is_empty()),
            "{case}: refused BEFORE any mesh contact"
        );
        let rows = rig.rows().await;
        assert_eq!(rows.len(), 1, "{case}");
        assert_eq!(rows[0].reason, "capability_denied", "{case}");
        assert_eq!(
            rows[0].presence_capability,
            rig.scope.capability.0.to_string()
        );
        assert_eq!(
            rows[0].forward_capability,
            forward.capability.0.to_string(),
            "{case}: the row names the capability that refused"
        );
        assert_eq!(rows[0].direction, "dialed");
        assert_eq!(rows[0].request_index, None, "refused before forwarding");
        assert_eq!(rig.closes().await[0].reason, "capability_denied", "{case}");
    }
}

/// P4-35: revoking EITHER capability refuses an EXISTING connection at its
/// next request, before any mesh contact, and the row says which. A presence
/// denial leaves `forward_capability` empty — tag 29 was never reached.
#[tokio::test]
async fn revoking_either_capability_refuses_an_existing_connection_and_the_row_names_which() {
    for revoke_forward in [false, true] {
        let rig = DoorRig::forwarding(EnforcePosture::Off).await;
        let (mut client, _stop, task) = rig.connect();
        assert_eq!(exchange(&mut client, &IDENTITIES).await[4], 12);
        rig.revoke(if revoke_forward {
            rig.forward.capability
        } else {
            rig.scope.capability
        })
        .await;
        assert_eq!(exchange(&mut client, &rig.sign()).await, FAILURE_BYTES);
        ends(task).await;
        assert!(reads_eof(&mut client).await);
        assert_eq!(
            rig.seen(|s| s.frames.len()),
            1,
            "the refused sign never reached the mesh"
        );
        let rows = rig.rows().await;
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0].forward_capability,
            rig.forward.capability.0.to_string(),
            "a served row carries both checked capabilities"
        );
        assert_eq!(rows[1].reason, "capability_denied");
        assert_eq!(
            rows[1].presence_capability,
            rig.scope.capability.0.to_string()
        );
        assert_eq!(
            rows[1].forward_capability,
            if revoke_forward {
                rig.forward.capability.0.to_string()
            } else {
                String::new()
            },
            "forward_capability is set IFF tag 29 is the check that refused"
        );
        assert_eq!(
            rows[1].posture, "",
            "a forwarding door reports no enforcement mode"
        );
        // F-67: tag 28 is judged BEFORE tag 29. A swap still names only the
        // presence capability on the refused row, but it adds an engine
        // `capability.checked` row passing the FORWARD capability for a request
        // refused for presence. Only the served first request passes it.
        let forward_checks = rig
            .entries("capability.checked")
            .await
            .iter()
            .filter(|entry| {
                proxenos_proto::audit::CapabilityCheckedPayload::decode(entry.payload.as_slice())
                    .unwrap()
                    .capability_id
                    == rig.forward.capability.0.to_string()
            })
            .count();
        // (A revoked tag 29 writes `capability.denied`, not `checked`.)
        assert_eq!(
            forward_checks, 1,
            "revoke_forward={revoke_forward}: tag 29 passed on a request tag 28 refused"
        );
        let closes = rig.closes().await;
        assert_eq!(closes[0].reason, "capability_denied");
        assert_eq!(closes[0].direction, "dialed");
        assert_eq!(closes[0].peer_device_uuid, FORWARD_TARGET);
        assert_eq!(
            closes[0].correlation_id, rows[0].correlation_id,
            "the close row joins the stream the connection had opened"
        );
    }
}

/// P4-35: the capability site is POSTURE-BLIND. Both refusals — a tag-29
/// capability minted for another seat, and a revoked tag 28 — hold at `off`,
/// `audit` and `on` alike, before any mesh contact, and the row reports no
/// mode. Every other P4-35 pin runs at `off`, where a site that skipped its
/// checks at an EVALUATING mode stays green.
#[tokio::test]
async fn the_capability_site_refuses_at_every_posture() {
    for posture in [
        EnforcePosture::Off,
        EnforcePosture::Audit,
        EnforcePosture::On,
    ] {
        let mode = posture.as_str();
        let forward_refused = DoorRig::new(posture, FORWARD_TARGET, OTHER_TARGET).await;
        let presence_refused = DoorRig::forwarding(posture).await;
        presence_refused
            .revoke(presence_refused.scope.capability)
            .await;
        for (which, rig) in [("tag 29", &forward_refused), ("tag 28", &presence_refused)] {
            let (mut client, _stop, task) = rig.connect();
            assert_eq!(
                exchange(&mut client, &IDENTITIES).await,
                FAILURE_BYTES,
                "{mode}: {which} must refuse at every posture"
            );
            ends(task).await;
            assert!(
                rig.seen(|s| s.opens.is_empty()),
                "{mode}: {which} refused before any mesh contact"
            );
            let rows = rig.rows().await;
            assert_eq!(rows.len(), 1, "{mode}: {which}");
            assert_eq!(rows[0].reason, "capability_denied", "{mode}: {which}");
            assert_eq!(rows[0].posture, "", "{mode}: {which} reports no mode");
        }
    }
}

/// The denial is single-sited: ONE literal in the door's sources, in the one
/// capability site both doors call. A second producer would let one door's
/// refusal drift from the other's, and collapses the G1 rig's discrimination.
#[test]
fn the_capability_denial_has_exactly_one_producer() {
    let sources = door_sources();
    let literal = concat!("\"capability", "_denied\"");
    assert_eq!(
        sources
            .iter()
            .map(|s| s.matches(literal).count())
            .sum::<usize>(),
        1,
        "exactly one `capability_denied` literal, inside `check_request_capabilities`"
    );
    assert!(sources[0].contains("async fn check_request_capabilities"));
}

/// The door's six sources with `DOOR_AUTHORED_REASONS`' own declaration cut
/// out, so a scrape for a reason LITERAL sees only the sites that author one.
///
/// The const necessarily spells all five, and it is a classification, not a
/// producer: counting it would red `the_capability_denial_has_exactly_one_producer`
/// and would make the partition below compare a list against itself.
///
/// gortyn/4.4 appended `host_door.rs`. The host door is a second ASKER of the
/// same driver, so it shares this door's reason vocabulary and its
/// single-sited denial; leaving it out would have let a producer there narrow
/// the relay gate's justification with nothing going red. `agent.rs` stays
/// FIRST — `the_capability_denial_has_exactly_one_producer` asserts the site
/// lives in `sources[0]`.
fn door_sources() -> [String; 6] {
    let forward = include_str!("forward.rs");
    let anchor = concat!("const DOOR_AUTHORED", "_REASONS: &[&str] = &[");
    let (before, rest) = forward
        .split_once(anchor)
        .expect("DOOR_AUTHORED_REASONS not found — the scrape anchor moved");
    let after = rest
        .split_once("\n];")
        .expect("DOOR_AUTHORED_REASONS is unclosed")
        .1;
    [
        include_str!("../agent.rs").to_string(),
        format!("{before}{after}"),
        include_str!("mesh_forward.rs").to_string(),
        include_str!("host_door.rs").to_string(),
        // gortyn/6.2: the refusal notice's line. It CONSUMES a row's reason
        // and authors none; scraped anyway, so a reason literal ever added
        // there is classified like any other.
        include_str!("notice.rs").to_string(),
        // gortyn/8.1: the upstream client's one dial. It returns io errors
        // that the doors map to their own reasons, and authors none; scraped
        // for the same reason as the notice.
        include_str!("upstream.rs").to_string(),
    ]
}

/// Every file the door's code actually lives in is scraped. A module added
/// beside these and left out of [`door_sources`] would be invisible to BOTH
/// authorship pins at once — the failure mode gortyn/4.4 walked into and the
/// reason this test exists rather than a comment.
///
/// The per-module witness is read from DISK, not from an `include_str!`: a
/// counting check passes while a source is duplicated and a real one dropped,
/// which is exactly the splice that proved a first version of this test did
/// not discriminate.
#[test]
fn the_scrape_covers_every_source_the_door_is_made_of() {
    let declared = include_str!("../agent.rs");
    let modules: std::collections::BTreeSet<&str> = declared
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub(crate) mod "))
        .filter_map(|rest| rest.strip_suffix(';'))
        .collect();
    assert_eq!(
        modules,
        ["forward", "host_door", "mesh_forward", "notice", "upstream"]
            .into_iter()
            .collect(),
        "a module was added beside the door's; add its file to `door_sources` \
         (or say here why it authors no reason)"
    );
    let sources = door_sources();
    assert_eq!(sources.len(), modules.len() + 1, "+1 for agent.rs");

    // Each module's own doc headline is its witness: distinctive, on disk,
    // and unspliceable from inside this test.
    let mut witnesses: Vec<String> = Vec::new();
    for module in &modules {
        let path = format!("{}/src/agent/{module}.rs", env!("CARGO_MANIFEST_DIR"));
        let disk = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {path} for the scrape-coverage check: {e}"));
        let headline = disk
            .lines()
            .find(|line| line.starts_with("//! ") && line.len() > 20)
            .unwrap_or_else(|| panic!("{module}.rs has no module-doc headline to witness it by"))
            .to_owned();
        assert!(
            sources.iter().any(|s| s.contains(&headline)),
            "`door_sources` does not include {module}.rs — its authorship is unscraped"
        );
        witnesses.push(headline);
    }
    let distinct: std::collections::BTreeSet<&String> = witnesses.iter().collect();
    assert_eq!(
        distinct.len(),
        witnesses.len(),
        "two modules share a doc headline, so one could stand in for the other"
    );
}

/// R0 (gortyn/4.4): the excluded set is DECLARED once, beside the gate, and
/// proved here against what the door's sources actually author. Every
/// registered reason the door mentions is either authored by it — and so never
/// relayable from a remote — or carries an explicit reason why a mention is not
/// authorship. A sixth producer added without classifying it reds HERE rather
/// than silently narrowing the gate, which is the same no-silent-fail-open
/// property `proxenos-audit` keeps over its own broker/non-broker partition.
#[test]
fn the_relay_gate_excludes_exactly_the_reasons_this_door_authors() {
    /// Registered reasons the door's sources MENTION without authoring. Each
    /// entry carries why the mention is not a producer; a scrape cannot tell
    /// the difference, and a reader of the gate must not have to guess.
    const MENTIONED_BUT_NOT_AUTHORED: &[(&str, &str)] = &[(
        "tainted",
        "read, never written: `request_row` maps a reason of \"tainted\" onto \
         the payload's `tainted` bool",
    )];

    let sources = door_sources();
    let mentioned: std::collections::BTreeSet<&str> = proxenos_audit::AGENT_REQUEST_REASONS
        .iter()
        .copied()
        .filter(|reason| {
            let literal = format!("\"{reason}\"");
            sources.iter().any(|s| s.contains(&literal))
        })
        .collect();
    let classified: std::collections::BTreeSet<&str> = DOOR_AUTHORED_REASONS
        .iter()
        .copied()
        .chain(MENTIONED_BUT_NOT_AUTHORED.iter().map(|(reason, _)| *reason))
        .collect();
    assert_eq!(
        mentioned, classified,
        "every registered reason the dialing door's sources mention must be \
         classified: authored by this door (so never relayed from a remote), or \
         listed in MENTIONED_BUT_NOT_AUTHORED with the reason a mention is not \
         authorship"
    );
    // The two lists partition; an entry in both would make the gate's width
    // depend on which one a reader believed.
    for (reason, _) in MENTIONED_BUT_NOT_AUTHORED {
        assert!(
            !DOOR_AUTHORED_REASONS.contains(reason),
            "{reason} is both authored and excused"
        );
    }
    // The second exclusion list (gortyn/phase-6) is disjoint from this one, so
    // the subtraction below counts every refused reason exactly once.
    for reason in proxenos_audit::LOCAL_ONLY_REASONS {
        assert!(
            !DOOR_AUTHORED_REASONS.contains(reason),
            "{reason} is both door-authored and local-only"
        );
    }
    // The ruled width, stated once: the broker's 40, less the 4 local-only
    // approval outcomes, + the key-holding seat's 2.
    assert_eq!(
        proxenos_audit::AGENT_REQUEST_REASONS.len()
            - DOOR_AUTHORED_REASONS.len()
            - proxenos_audit::LOCAL_ONLY_REASONS.len(),
        38,
        "the relay gate accepts 38 reasons (36 RULED 2026-09-19, unchanged by \
         gortyn/phase-6's local-only four; target_service_unverified joined \
         with future/0284, no_capability_key with coordinator-roles part 1); \
         a registered append moves this and \
         needs a ruling, not a number bump"
    );
}

/// The two reasons the accepted set keeps BEYOND the broker's own vocabulary
/// are authored by the key-holding seat's serve path, not by this door — which
/// is what makes accepting them from a remote honest.
#[test]
fn the_two_key_holding_reasons_are_authored_by_the_serving_seat() {
    // `peer_stream_limit` is refused in the mesh layer's accept path, a
    // different CRATE from `sign_capacity`'s serve loop; `mesh_ssh_agent.rs` carries
    // only a doc comment explaining its absence. The audit crate's cross-crate
    // scrape mould (a built path + `read_to_string`) is what reaches it.
    let serving = [
        (
            "sign_capacity",
            concat!(env!("CARGO_MANIFEST_DIR"), "/src/mesh_ssh_agent.rs"),
        ),
        (
            "peer_stream_limit",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../proxenos-mesh/src/ssh_agent.rs"
            ),
        ),
    ];
    let door = door_sources();
    for (reason, path) in serving {
        let src = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("read {path} for the K-side authorship check: {e}"));
        // The SERVING seat's production code only: a test's literal, or one in
        // the mesh layer's dial plane, authors nothing on the key-holding seat.
        let serving = src
            .split("\n#[cfg(test)]\nmod tests")
            .next()
            .unwrap_or_default()
            .split("\n// The dial plane")
            .next()
            .unwrap_or_default();
        let literal = format!("\"{reason}\"");
        assert!(
            serving.contains(&literal),
            "{reason} must be authored at {path} — if its producer moved, the \
             relay gate's accept set needs re-justifying, not the path updating"
        );
        assert!(
            !door.iter().any(|s| s.contains(&literal)),
            "{reason} is accepted from a remote BECAUSE this door never authors \
             it; a producer in the door's sources breaks that justification"
        );
        assert_eq!(
            relayed_reason(reason),
            reason,
            "{reason} must relay verbatim"
        );
    }
}

// ---- P4-36 ---------------------------------------------------------------------

/// P4-36: the dialing seat is at `on` with NO grant set, where its LOCAL door
/// refuses every sign — shown first, so the contrast is measured and not
/// assumed. The forwarding door on the same seat serves the same sign,
/// because grants are the ENFORCING seat's and this door runs no verdict; it
/// hands the client the key-holding seat's identities answer byte for byte;
/// and its rows leave the three local-verdict fields EMPTY.
#[cfg(unix)]
#[tokio::test]
async fn a_door_at_on_with_no_grants_forwards_a_sign_and_relays_identities_unfiltered() {
    let rig = DoorRig::forwarding(EnforcePosture::On).await;

    let (mut local, socket) = UnixStream::pair().unwrap();
    let stop = CancellationToken::new();
    let (broker, scope, child) = (rig.doors.broker.clone(), rig.scope, stop.clone());
    let notice = proxenos_sandbox::agent::RefusalNotice::slot().0;
    let line = Arc::new(crate::grants::signing::ask::SandboxLine::new());
    let local_task =
        tokio::spawn(async move { broker.serve(scope, notice, line, socket, child).await });
    assert_eq!(exchange(&mut local, &rig.sign()).await, FAILURE_BYTES);
    stop.cancel();
    ends(local_task).await;
    let local_rows = rig.rows().await;
    assert_eq!(
        local_rows[0].reason, "key_not_covered",
        "the LOCAL door refuses here"
    );
    assert_eq!(local_rows[0].posture, "on");

    let (mut client, stop, task) = rig.connect();
    let identities = exchange(&mut client, &IDENTITIES).await;
    assert_eq!(
        identities[4..],
        rig.fake.identities_message()[..],
        "the client receives the key-holding seat's answer, not one filtered by local coverage"
    );
    let signed = exchange(&mut client, &rig.sign()).await;
    assert_eq!(signed[4..], Fake::sign_message()[..]);
    stop.cancel();
    ends(task).await;

    let rows = rig.rows().await;
    assert_eq!(rows.len(), 3);
    for row in &rows[1..] {
        assert_eq!(row.outcome, "served");
        assert_eq!(row.direction, "dialed");
        assert_eq!(row.peer_device_uuid, FORWARD_TARGET);
        assert_eq!(row.posture, "");
        assert_eq!(row.key_covered, None);
        assert_eq!(row.advisory_denial, "");
        assert_eq!(row.grant_id, "", "no local grant authorized this");
    }
    assert_eq!(rows[1].identities_answered, Some(1));
    assert_eq!(rows[1].identities_withheld, Some(0));
    assert!(rig.local_upstream.lock().unwrap().is_empty());
}

/// The structural half of P4-36 and P4-40, which no behaviour test can show
/// exhaustively: the door's source never reads the seat's enforcement mode,
/// never asks for a grant verdict or a covered-key set, and has no path to
/// this seat's own agent. The capability site's one mode read is in
/// `agent.rs`, for the LOCAL door's row only.
#[test]
fn the_forwarding_door_never_reads_the_seats_grants_or_its_own_agent() {
    let door = include_str!("forward.rs");
    for forbidden in [
        ".posture()",
        "signing_verdict",
        "covered_signing_keys",
        ".keys()",
        "round_trip",
        ".upstream",
        "UnixStream",
    ] {
        assert!(!door.contains(forbidden), "forward.rs names `{forbidden}`");
    }
    // And it names no mesh type: the no-mesh lane builds and tests it.
    assert!(!door.contains(concat!("proxenos", "_mesh")));
}

// ---- P4-37 ---------------------------------------------------------------------

/// P4-37: identities, a session-bind and a sign cross IN ORDER as the raw
/// messages the client sent (`[type] ++ payload`, no second length), on ONE
/// stream whose open carried the slot; `query`, which the core also answers
/// itself, does NOT cross; and `request_index` counts forwarded requests only.
#[tokio::test]
async fn the_crossing_set_crosses_in_order_as_raw_messages_with_the_slot() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    let (mut client, stop, task) = rig.connect();
    let bind = rig.bind(0);
    let sign = sign_request(&rig.key, &userauth(&rig.key, &rig.host));
    let mut query = Writer::new();
    query.put_string(b"query");
    let query = encode_frame(27, &query.into_bytes()).unwrap();

    assert_eq!(exchange(&mut client, &IDENTITIES).await[4], 12);
    assert_eq!(exchange(&mut client, &query).await[4], 29, "answered here");
    assert_eq!(exchange(&mut client, &bind).await, [0, 0, 0, 1, 6]);
    assert_eq!(
        exchange(&mut client, &sign).await[4..],
        Fake::sign_message()[..]
    );
    stop.cancel();
    ends(task).await;

    rig.seen(|seen| {
        assert_eq!(
            seen.frames,
            [
                IDENTITIES[4..].to_vec(),
                bind[4..].to_vec(),
                sign[4..].to_vec()
            ],
            "exactly the crossing set, in order, byte for byte"
        );
        assert_eq!(seen.opens.len(), 1, "one stream for the connection's life");
        assert_eq!(seen.opens[0].target, FORWARD_TARGET);
        assert_eq!(
            seen.opens[0].slot,
            Some(ForwardSlot {
                sandbox_id: rig.scope.sandbox.0.to_string(),
                recipe_content_hash: RECIPE_HASH.into(),
            }),
            "a sandbox door ALWAYS sends the slot"
        );
        let id = &seen.opens[0].correlation_id;
        assert_eq!(
            uuid::Uuid::parse_str(id).unwrap().to_string(),
            *id,
            "the correlation id is a canonical uuid"
        );
    });
    let rows = rig.rows().await;
    assert_eq!(
        rows.iter().map(|r| r.request_index).collect::<Vec<_>>(),
        [Some(0), None, Some(1), Some(2)],
        "the index counts FORWARDED requests; a local answer has none"
    );
    let correlation = rig.seen(|s| s.opens[0].correlation_id.clone());
    assert!(rows.iter().all(|r| r.correlation_id == correlation));
    assert_eq!(rows[2].bound_by, "session_bind");
    assert_eq!(rows[3].bind_attempt, "verified");
    // F-66: a sandbox forwarding door's rows name its SANDBOX and no user.
    let entries = rig.entries("agent.request").await;
    assert_eq!(entries.len(), 4);
    for entry in &entries {
        assert_eq!(entry.actor_sandbox, Some(rig.scope.sandbox), "the sandbox");
        assert_eq!(entry.actor_user, None, "and no user");
    }
}

/// P4-37: the crossing set crosses IN ORDER. The client PIPELINES identities,
/// a session-bind and a bound sign in ONE write, so the door holds all three
/// frames at once: they reach the mesh in the order the client sent them, and
/// the replies come back in that order. The sequential pin above cannot see
/// an order fault — each exchange waits for its reply before the next frame
/// exists — so a door that reordered a held batch stays green there.
#[tokio::test]
async fn a_pipelined_crossing_set_crosses_in_the_clients_order() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    let (mut client, stop, task) = rig.connect();
    let bind = rig.bind(0);
    let sign = sign_request(&rig.key, &userauth(&rig.key, &rig.host));
    let mut pipelined = IDENTITIES.to_vec();
    pipelined.extend_from_slice(&bind);
    pipelined.extend_from_slice(&sign);
    let replies = tokio::time::timeout(Duration::from_secs(5), async {
        client.write_all(&pipelined).await.unwrap();
        let mut replies = Vec::new();
        for _ in 0..3 {
            let mut header = [0u8; 4];
            client.read_exact(&mut header).await.unwrap();
            let mut reply = vec![0u8; u32::from_be_bytes(header) as usize];
            client.read_exact(&mut reply).await.unwrap();
            replies.push(reply);
        }
        replies
    })
    .await
    .expect("the door answers all three pipelined requests");
    stop.cancel();
    ends(task).await;

    rig.seen(|seen| {
        assert_eq!(
            seen.frames,
            [
                IDENTITIES[4..].to_vec(),
                bind[4..].to_vec(),
                sign[4..].to_vec()
            ],
            "the crossing set reaches the mesh in the client's order"
        );
        assert_eq!(seen.opens.len(), 1, "on one stream");
    });
    assert_eq!(
        replies.iter().map(|reply| reply[0]).collect::<Vec<_>>(),
        [12, 6, 14],
        "and each reply comes back in that order"
    );
    assert_eq!(replies[2], Fake::sign_message(), "K's answer to the sign");
    assert_eq!(
        rig.rows()
            .await
            .iter()
            .map(|r| r.request_index)
            .collect::<Vec<_>>(),
        [Some(0), Some(1), Some(2)]
    );
}

/// P4-37's other half: for a bind the local driver VERIFIED and would have
/// answered SUCCESS itself, the client receives the KEY-HOLDING seat's answer
/// — here a refusal. And a raw create's slot is still sent, with an empty hash.
#[tokio::test]
async fn the_client_receives_the_key_holding_seats_answer_to_a_bind() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    rig.fake
        .script([Answer::Refused("bind_signature_invalid".into())]);
    let mut raw_create = rig.forward.clone();
    raw_create.recipe_content_hash = String::new();
    let (mut client, stop, task) = rig.connect_as(rig.scope, raw_create);
    assert_eq!(exchange(&mut client, &rig.bind(0)).await, FAILURE_BYTES);
    // Refused per REQUEST: the stream and the connection stand.
    assert_eq!(exchange(&mut client, &IDENTITIES).await[4], 12);
    // The local driver still holds the bind K refused. Two userauths under
    // its session id: one host-bound, one plain.
    let hostbound = sign_request(&rig.key, &userauth(&rig.key, &rig.host));
    let mut plain = Writer::new();
    plain
        .put_string(&[8; 32])
        .put_u8(50)
        .put_string(b"git")
        .put_string(b"ssh-connection")
        .put_string(b"publickey")
        .put_u8(1)
        .put_string(b"ssh-ed25519")
        .put_string(&rig.key.public_blob());
    let plain = sign_request(&rig.key, &plain.into_bytes());
    for sign in [hostbound, plain] {
        assert_ne!(exchange(&mut client, &sign).await, FAILURE_BYTES);
    }
    // No later bind can reach K to be recorded, which is why the flag is
    // never cleared: the local driver already holds a verified bind, so a
    // second one is refused HERE (`already_bound`, EXTENSION_FAILURE) and
    // puts nothing on the mesh.
    assert_eq!(exchange(&mut client, &rig.bind(0)).await[4], 28);
    assert_eq!(
        rig.seen(|s| s.frames.len()),
        4,
        "bind, identities, two signs; the second bind never crossed"
    );
    stop.cancel();
    ends(task).await;
    let rows = rig.rows().await;
    assert_eq!(rows[0].outcome, "refused");
    assert_eq!(rows[0].reason, "bind_signature_invalid");
    assert_eq!(rows[0].request_index, Some(0));
    // F-23: every row states K's view — K recorded no bind — never the local
    // driver's verified one.
    assert_eq!(rows[0].bind_attempt, "refused", "the bind row");
    assert_eq!(rows[0].bound_by, "", "the bind row proved nothing K kept");
    assert_eq!(rows[0].destination_fingerprint, "");
    assert_eq!(rows[1].bind_attempt, "refused", "a later row");
    let host = Fingerprint::of_blob(&rig.host.public_blob()).to_string();
    assert_eq!(
        (
            rows[2].bound_by.as_str(),
            rows[2].destination_fingerprint.as_str()
        ),
        ("hostbound", host.as_str()),
        "the host-bound blob alone names the destination, as it does at K"
    );
    assert_eq!(
        (
            rows[3].bound_by.as_str(),
            rows[3].destination_fingerprint.as_str(),
            rows[3].client_capability.as_str(),
            rows[3].bind_attempt.as_str()
        ),
        ("none", "", "destination_unbound", "refused"),
        "a plain userauth names no destination K never recorded"
    );
    assert_eq!(
        (
            rows[4].reason.as_str(),
            rows[4].request_index,
            rows[4].bind_attempt.as_str()
        ),
        ("already_bound", None, "refused"),
        "the second bind is answered locally"
    );
    rig.seen(|seen| {
        assert_eq!(seen.opens.len(), 1);
        assert_eq!(
            seen.opens[0].slot,
            Some(ForwardSlot {
                sandbox_id: rig.scope.sandbox.0.to_string(),
                recipe_content_hash: String::new(),
            })
        );
    });
}

// ---- P4-38 ---------------------------------------------------------------------

/// P4-38: a forbidden type, a malformed to-be-signed blob and everything on a
/// tainted connection are refused HERE with zero frames on the mesh and zero
/// dial events; and a taint on a connection whose stream is already open
/// CLOSES that stream — a FIN, not a reset — and never opens another.
#[tokio::test]
async fn hygiene_refusals_put_nothing_on_the_mesh_and_a_taint_closes_an_open_stream() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    let malformed = sign_request(&rig.key, b"neither userauth nor SSHSIG");

    let (mut client, stop, task) = rig.connect();
    assert_eq!(
        exchange(&mut client, &[0, 0, 0, 1, 17]).await,
        FAILURE_BYTES
    );
    assert_eq!(exchange(&mut client, &malformed).await, FAILURE_BYTES);
    assert_eq!(exchange(&mut client, &rig.bind(1)).await[4], 28);
    for request in [IDENTITIES.to_vec(), rig.sign(), rig.bind(0)] {
        assert_eq!(exchange(&mut client, &request).await, FAILURE_BYTES);
    }
    stop.cancel();
    ends(task).await;
    rig.seen(|seen| {
        assert!(seen.frames.is_empty(), "ZERO frames: {:?}", seen.frames);
        assert!(seen.opens.is_empty(), "and no dial event");
    });
    let rows = rig.rows().await;
    assert_eq!(
        rows.iter().map(|r| r.reason.as_str()).collect::<Vec<_>>(),
        [
            "forbidden_type",
            "malformed",
            "bind_forwarding",
            "tainted",
            "tainted",
            "tainted"
        ]
    );
    assert!(rows.iter().all(|r| r.request_index.is_none()));
    assert!(
        rows.iter()
            .all(|r| r.direction == "dialed" && r.posture.is_empty())
    );

    // The same taint, on a connection that already holds a stream.
    let (mut client, stop, task) = rig.connect();
    assert_eq!(exchange(&mut client, &IDENTITIES).await[4], 12);
    assert_eq!(rig.seen(|s| (s.live, s.fins)), (1, 0));
    assert_eq!(exchange(&mut client, &rig.bind(1)).await[4], 28);
    assert_eq!(
        rig.seen(|s| (s.live, s.fins, s.resets)),
        (0, 1, 0),
        "the taint closed the stream with a FIN: a local taint is not a wire violation"
    );
    assert_eq!(exchange(&mut client, &rig.sign()).await, FAILURE_BYTES);
    rig.seen(|seen| {
        assert_eq!(seen.frames.len(), 1, "the tainting bind never crossed");
        assert_eq!(seen.opens.len(), 1, "and no second stream is ever opened");
    });
    stop.cancel();
    ends(task).await;
}

// ---- P4-39 ---------------------------------------------------------------------

/// P4-39: however the stream dies under a pending request, the client gets
/// the FAILURE byte and then EOF; the request row says `stream_lost`; the
/// close row says `mesh_closed` for a loss and `framing` for a violation; the
/// dead connection never opens a second stream — a request PIPELINED behind
/// the lost one is the probe — and the door keeps serving new connections.
#[tokio::test]
async fn a_lost_stream_fails_the_request_closes_the_connection_and_is_never_re_streamed() {
    for (name, answer, close, reset) in [
        (
            "a dead stream or a gap timeout",
            Answer::Lost,
            "mesh_closed",
            false,
        ),
        (
            "a violation the client stream saw",
            Answer::Violation,
            "framing",
            true,
        ),
        (
            "a reply of the wrong type, which only the door can see",
            Answer::Reply(vec![12, 0, 0, 0, 0]),
            "framing",
            true,
        ),
    ] {
        let rig = DoorRig::forwarding(EnforcePosture::Off).await;
        let (mut client, _stop, task) = rig.connect();
        assert_eq!(exchange(&mut client, &IDENTITIES).await[4], 12, "{name}");
        rig.fake.script([answer]);
        let mut pipelined = rig.sign();
        pipelined.extend_from_slice(&rig.sign());
        assert_eq!(
            exchange(&mut client, &pipelined).await,
            FAILURE_BYTES,
            "{name}"
        );
        ends(task).await;
        assert!(
            reads_eof(&mut client).await,
            "{name}: the connection CLOSES"
        );
        rig.seen(|seen| {
            assert_eq!(seen.opens.len(), 1, "{name}: never re-streamed");
            assert_eq!(
                seen.frames.len(),
                2,
                "{name}: the pipelined sign never crossed"
            );
            assert_eq!(
                seen.resets == 1,
                reset,
                "{name}: a violation is RESET, a loss is not"
            );
        });
        let rows = rig.rows().await;
        assert_eq!(rows.len(), 2, "{name}");
        assert_eq!(
            (rows[1].outcome.as_str(), rows[1].reason.as_str()),
            ("refused", "stream_lost")
        );
        assert_eq!(rows[1].detail, "", "{name}");
        assert_eq!(rows[1].request_index, Some(1), "{name}: it WAS forwarded");
        let closes = rig.closes().await;
        assert_eq!(closes[0].reason, close, "{name}");
        assert_eq!(closes[0].correlation_id, rows[1].correlation_id, "{name}");

        let (mut fresh, stop, task) = rig.connect();
        assert_eq!(
            exchange(&mut fresh, &rig.sign()).await[4],
            14,
            "{name}: the door keeps serving NEW connections"
        );
        assert_eq!(rig.seen(|s| s.opens.len()), 2);
        stop.cancel();
        ends(task).await;
    }
}

/// Accepted-idle liveness is the door's (ruled Q-A): a stream that dies with
/// NO request pending closes the local connection then, not at the client's
/// next sign — and writes no request row, because nothing was judged.
#[tokio::test]
async fn a_stream_that_dies_while_idle_closes_the_local_connection() {
    for (kill, close) in [(Kill::Lost, "mesh_closed"), (Kill::Violation, "framing")] {
        let rig = DoorRig::forwarding(EnforcePosture::Off).await;
        let (mut client, _stop, task) = rig.connect();
        assert_eq!(exchange(&mut client, &IDENTITIES).await[4], 12);
        rig.fake.kill.send_replace(Some(kill));
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the idle loss ends the connection")
            .unwrap();
        assert!(reads_eof(&mut client).await);
        assert_eq!(
            rig.rows().await.len(),
            1,
            "no row for a loss nobody was waiting on"
        );
        assert_eq!(rig.closes().await[0].reason, close);

        // P4-39: an idle loss ends THAT connection, never the door. The kill
        // is lifted first, so the fresh stream is not born dead.
        rig.fake.kill.send_replace(None);
        let (mut fresh, stop, task) = rig.connect();
        assert_eq!(
            exchange(&mut fresh, &rig.sign()).await[4],
            14,
            "{close}: the door keeps serving NEW connections after an idle loss"
        );
        assert_eq!(rig.seen(|s| s.opens.len()), 2, "{close}: on a new stream");
        stop.cancel();
        ends(task).await;
    }
}

/// Teardown while a forwarded request is PENDING: the biased stop arm drops
/// the forward mid-await. The stream ends with the connection (a FIN, so the
/// key-holding seat cancels the request), the close row is `sandbox_closed`
/// and carries the stream's correlation id, and there is no request row —
/// the local door's documented gap, inherited.
#[tokio::test]
async fn teardown_under_a_pending_forward_ends_the_stream_and_records_the_close() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    rig.fake.script([Answer::Hang]);
    let (mut client, stop, task) = rig.connect();
    client.write_all(&rig.sign()).await.unwrap();
    while rig.seen(|s| s.frames.is_empty()) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    stop.cancel();
    ends(task).await;
    assert_eq!(rig.seen(|s| (s.live, s.fins, s.resets)), (0, 1, 0));
    assert!(rig.rows().await.is_empty());
    let closes = rig.closes().await;
    assert_eq!(closes[0].reason, "sandbox_closed");
    assert_eq!(
        closes[0].correlation_id,
        rig.seen(|s| s.opens[0].correlation_id.clone())
    );
}

// ---- P4-40 / P4-41 / P4-42 -------------------------------------------------------

/// P4-40 + P4-41: a refusal is FINAL — one frame, no retry, no rewrite, and
/// never this seat's own agent, which is configured here and would answer. A
/// registered reason is recorded verbatim and an unregistered one as the one
/// fixed string; the client is handed exactly the FAILURE byte either way.
/// A per-request refusal leaves the stream and the connection up.
#[tokio::test]
async fn a_refusal_is_final_relayed_through_the_gate_and_never_falls_back() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    rig.fake.script([
        Answer::Refused("budget_exhausted".into()),
        Answer::Refused("a reason this build never registered\nagent.request forged".into()),
    ]);
    let (mut client, stop, task) = rig.connect();
    assert_eq!(exchange(&mut client, &rig.sign()).await, FAILURE_BYTES);
    assert_eq!(exchange(&mut client, &rig.sign()).await, FAILURE_BYTES);
    assert_eq!(
        exchange(&mut client, &rig.sign()).await[4],
        14,
        "the stream and the connection stood through both refusals"
    );
    stop.cancel();
    ends(task).await;
    rig.seen(|seen| {
        assert_eq!(seen.frames.len(), 3, "one frame per request: no retry");
        assert_eq!(seen.opens.len(), 1);
    });
    let rows = rig.rows().await;
    assert_eq!(
        rows.iter()
            .map(|r| (r.outcome.as_str(), r.reason.as_str(), r.detail.as_str()))
            .collect::<Vec<_>>(),
        [
            ("refused", "budget_exhausted", ""),
            ("refused", "unregistered_refusal_reason", ""),
            ("served", "", ""),
        ]
    );
    assert_eq!(
        rows.iter().map(|r| r.request_index).collect::<Vec<_>>(),
        [Some(0), Some(1), Some(2)]
    );
    assert!(
        rig.local_upstream.lock().unwrap().is_empty(),
        "a refusal never falls back to this seat's own agent"
    );
}

/// gortyn/phase-6 (P6-16), end to end through the door: a key-holding seat
/// that answers a forwarded sign with an APPROVAL outcome is lying or skewed —
/// its tenant never prompts — so the dialing seat records the fixed string,
/// never `approval_declined` (a human's decision nobody was asked for) nor
/// `approval_withdrawn`. A registered ordinary reason beside them still relays
/// verbatim, so the gate is what refuses them, not a dead stream.
#[tokio::test]
async fn a_remote_approval_outcome_is_recorded_as_unregistered_never_as_a_decision() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    rig.fake.script([
        Answer::Refused("approval_declined".into()),
        Answer::Refused("approval_withdrawn".into()),
        Answer::Refused("prompt_unavailable".into()),
    ]);
    let (mut client, stop, task) = rig.connect();
    for _ in 0..3 {
        assert_eq!(exchange(&mut client, &rig.sign()).await, FAILURE_BYTES);
    }
    stop.cancel();
    ends(task).await;
    let rows = rig.rows().await;
    assert_eq!(
        rows.iter()
            .map(|r| (r.outcome.as_str(), r.reason.as_str()))
            .collect::<Vec<_>>(),
        [
            ("refused", "unregistered_refusal_reason"),
            ("refused", "unregistered_refusal_reason"),
            ("refused", "prompt_unavailable"),
        ]
    );
}

/// Ruled Q-B: a refused or failed OPEN answers FAILURE, writes the request
/// row without an index — nothing was forwarded — and closes the local
/// connection; it is never retried. The close is `mesh_closed`, except a
/// wire violation on the key-holding seat's decision frame, which closes
/// `framing` (PRD: a wire violation closes under `framing`; its row reason
/// stays the path's — ruled 2026-09-23, gortyn/4.6 review F-17). P4-42: a
/// PATH failure is `peer_unreachable`, never an `upstream_*` fault of the
/// key-holding seat's agent, although the core terminal the pending is
/// resolved through says so.
#[tokio::test]
async fn a_failed_open_is_final_and_a_path_failure_is_never_an_upstream_fault() {
    for (name, refusal, reason, close) in [
        (
            "refused at open, registered",
            Some(ForwardOpenError::Refused("no_matching_grant".into())),
            "no_matching_grant",
            "mesh_closed",
        ),
        (
            "refused at open, unregistered",
            Some(ForwardOpenError::Refused("made up".into())),
            "unregistered_refusal_reason",
            "mesh_closed",
        ),
        (
            "unreachable",
            Some(ForwardOpenError::Unreachable("dial timed out".into())),
            "peer_unreachable",
            "mesh_closed",
        ),
        (
            "a violation on the decision frame",
            Some(ForwardOpenError::Violation("empty agent decision".into())),
            "peer_unreachable",
            "framing",
        ),
        (
            "no mesh seam landed",
            None,
            "peer_unreachable",
            "mesh_closed",
        ),
    ] {
        let mut rig = DoorRig::forwarding(EnforcePosture::Off).await;
        match refusal {
            Some(refusal) => *rig.fake.refuse_open.lock().unwrap() = Some(refusal),
            None => rig.doors.forwarder = ForwarderSlot::default(),
        }
        let (mut client, _stop, task) = rig.connect();
        assert_eq!(
            exchange(&mut client, &rig.sign()).await,
            FAILURE_BYTES,
            "{name}"
        );
        ends(task).await;
        assert!(reads_eof(&mut client).await, "{name}");
        let rows = rig.rows().await;
        assert_eq!(rows.len(), 1, "{name}");
        assert_eq!(
            (rows[0].outcome.as_str(), rows[0].reason.as_str()),
            ("refused", reason)
        );
        assert_eq!(rows[0].detail, "", "{name}");
        assert!(!rows[0].reason.starts_with("upstream_"), "{name}");
        assert_eq!(rows[0].request_index, None, "{name}: nothing was forwarded");
        assert!(
            !rows[0].key_fingerprint.is_empty(),
            "{name}: the parsed context stays"
        );
        assert_eq!(rig.closes().await[0].reason, close, "{name}");
        assert!(rig.seen(|s| s.opens.len()) <= 1, "{name}: never retried");
        assert!(rig.seen(|s| s.frames.is_empty()), "{name}");
        assert!(rig.local_upstream.lock().unwrap().is_empty(), "{name}");
    }
}

/// gortyn/4.6 review F-24: an open failure's detail can carry a peer's QUIC
/// close-reason bytes (noq's `ApplicationClose` Display writes them lossily,
/// unescaped), so the WARN logs it escaped: a newline in it cannot forge a
/// second log line, nor an escape byte reach the terminal.
#[tokio::test]
async fn an_open_failures_detail_cannot_forge_a_log_line() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(log.reopen().unwrap())
        .finish();
    let _subscriber = tracing::subscriber::set_default(subscriber);
    for refusal in [
        ForwardOpenError::Unreachable("x\nFAKE line\x1b[31m".into()),
        ForwardOpenError::Violation("x\nFAKE line\x1b[31m".into()),
    ] {
        let rig = DoorRig::forwarding(EnforcePosture::Off).await;
        *rig.fake.refuse_open.lock().unwrap() = Some(refusal);
        let (mut client, _stop, task) = rig.connect();
        assert_eq!(exchange(&mut client, &rig.sign()).await, FAILURE_BYTES);
        ends(task).await;
    }
    let output = std::fs::read_to_string(log.path()).unwrap();
    // Only the door's own lines: on a slow machine sqlx warns too, when it waits long for a connection.
    let warns: Vec<&str> = output
        .lines()
        .filter(|l| l.contains("WARN mesh:"))
        .collect();
    assert_eq!(warns.len(), 2, "one WARN per failed open: {output:?}");
    assert!(
        !output.lines().any(|l| l.starts_with("FAKE")),
        "the detail forged a log line: {output:?}"
    );
    assert!(
        !output.contains('\x1b'),
        "the detail reached the terminal raw"
    );
    assert!(
        warns.iter().all(|l| l.contains(r"x\nFAKE")),
        "the detail is still logged, escaped: {output:?}"
    );
}

/// P4-41 as amended at gortyn/4.4, the table: every ACCEPTED registered reason
/// relays as itself; each of the five this door authors becomes the fixed
/// string, exactly as junk does; and nothing else relays at all — near-misses,
/// padding, and a row-forging newline included.
#[test]
fn the_relay_gate_table() {
    for registered in proxenos_audit::AGENT_REQUEST_REASONS
        .iter()
        .chain(proxenos_audit::GRANT_DENIAL_REASONS)
    {
        if DOOR_AUTHORED_REASONS.contains(registered) {
            assert_eq!(
                relayed_reason(registered),
                "unregistered_refusal_reason",
                "{registered:?} is authored by this door and must not relay"
            );
        } else if proxenos_audit::LOCAL_ONLY_REASONS.contains(registered) {
            assert_eq!(
                relayed_reason(registered),
                "unregistered_refusal_reason",
                "{registered:?} only a local ask can author, so it must not relay"
            );
        } else {
            assert_eq!(relayed_reason(registered), *registered);
        }
    }
    // gortyn/phase-6 (P6-16), spelled out: the four approval outcomes are
    // registered here and still never relay from a remote.
    for local_only in [
        "approval_timeout",
        "approval_declined",
        "approval_failed",
        "approval_withdrawn",
    ] {
        assert!(proxenos_audit::AGENT_REQUEST_REASONS.contains(&local_only));
        assert_eq!(relayed_reason(local_only), "unregistered_refusal_reason");
    }
    // The ruling, spelled out, so a reader meets it without re-deriving it from
    // the const. Four of the five change behaviour here; the fifth is the
    // fallback itself, which maps to the same string accepted or refused.
    for authored in [
        "capability_denied",
        "peer_unreachable",
        "self_dial",
        "stream_lost",
        "unregistered_refusal_reason",
    ] {
        assert_eq!(relayed_reason(authored), "unregistered_refusal_reason");
    }
    // The two the KEY-HOLDING seat authors: the whole reason the accepted set
    // is 36 and not the broker's 34.
    assert_eq!(relayed_reason("peer_stream_limit"), "peer_stream_limit");
    assert_eq!(relayed_reason("sign_capacity"), "sign_capacity");
    // A broker hygiene reason the door MENTIONS but never authors still relays.
    assert_eq!(relayed_reason("tainted"), "tainted");
    for unregistered in [
        "",
        " ",
        "Budget_Exhausted",
        "budget_exhausted ",
        " budget_exhausted",
        "budget_exhausted\n",
        "stream_lost\nagent.request",
        "no_matching_grant\0",
        "unregistered",
        "a future reason",
    ] {
        assert_eq!(
            relayed_reason(unregistered),
            "unregistered_refusal_reason",
            "{unregistered:?}"
        );
    }
    assert_eq!(
        relayed_reason(&"x".repeat(1 << 20)),
        "unregistered_refusal_reason"
    );
}

// ---- P4-43 ---------------------------------------------------------------------

/// P4-43: a forwarding target equal to THIS seat never dials — zero dial
/// events on the seam — and is refused `self_dial`, closing the connection.
#[tokio::test]
async fn a_target_equal_to_this_seat_never_dials() {
    let rig = DoorRig::new(EnforcePosture::Off, SEAT, SEAT).await;
    let (mut client, _stop, task) = rig.connect();
    assert_eq!(exchange(&mut client, &IDENTITIES).await, FAILURE_BYTES);
    ends(task).await;
    assert!(reads_eof(&mut client).await);
    assert!(rig.seen(|s| s.opens.is_empty()), "ZERO dial events");
    let rows = rig.rows().await;
    assert_eq!(
        (rows[0].outcome.as_str(), rows[0].reason.as_str()),
        ("refused", "self_dial")
    );
    assert_eq!(rows[0].request_index, None);
    assert_eq!(rows[0].correlation_id, "", "no stream was ever attempted");
    assert_eq!(rig.closes().await[0].reason, "mesh_closed");
}

// ---- P4-45 ---------------------------------------------------------------------

/// P4-45 (ruled Q-C): the per-door cap is STRUCTURAL. A door drives at most
/// `AGENT_DRIVEN_LIMIT` connections, a queued connection holds no stream, and
/// the map is 1:1 — so a sandbox that fills its own door AND its queue with
/// signing clients holds `AGENT_DRIVEN_LIMIT` streams at the key-holding seat,
/// below that seat's per-peer bound, and a second door on the same seat still
/// opens. Un-cap the accept loop and the first door takes all 64.
#[cfg(unix)]
#[tokio::test]
async fn a_saturated_door_leaves_a_second_door_able_to_open() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    let greedy = rig.doors.open_forward(rig.scope, rig.forward.clone());
    let mut held = Vec::new();
    for wave in 0..2 {
        for _ in 0..AGENT_DRIVEN_LIMIT {
            let (mut client, door_side) = tokio::io::duplex(1 << 16);
            assert!(
                greedy.push(Box::new(door_side)),
                "wave {wave}: within the door's budget"
            );
            client.write_all(&IDENTITIES).await.unwrap();
            held.push(client);
        }
        if wave == 0 {
            // The first wave is DRIVEN: every client is answered.
            for client in &mut held {
                let mut reply = [0u8; 5];
                tokio::time::timeout(Duration::from_secs(10), client.read_exact(&mut reply))
                    .await
                    .expect("a driven connection is answered")
                    .unwrap();
                assert_eq!(reply[4], 12);
            }
        }
    }
    // The second wave is QUEUED: no task, so no stream, however long it waits.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        rig.seen(|s| (s.live, s.peak, s.opens.len())),
        (AGENT_DRIVEN_LIMIT, AGENT_DRIVEN_LIMIT, AGENT_DRIVEN_LIMIT),
        "one door holds exactly its driven limit at the key-holding seat"
    );

    let second_scope = insert_sandbox(&rig.pool, &rig.session).await;
    let second = rig.doors.open_forward(second_scope, rig.forward.clone());
    let (mut client, door_side) = tokio::io::duplex(1 << 16);
    assert!(second.push(Box::new(door_side)));
    assert_eq!(
        exchange(&mut client, &IDENTITIES).await[4],
        12,
        "a second door on the same seat still opens"
    );
    assert_eq!(rig.seen(|s| s.live), AGENT_DRIVEN_LIMIT + 1);
    drop((greedy, second, held));
}

// ---- gortyn/4.4: the HOST door (P4-49, P4-50) ------------------------------------

/// The host door's rig: an armed pair and a door pointed at `FORWARD_TARGET`.
async fn host_rig() -> (
    DoorRig,
    Arc<super::host_door::HostDoor>,
    proxenos_types::CapabilityId,
    proxenos_types::CapabilityId,
) {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    let (presence, forward) = rig.arm_host_door(FORWARD_TARGET).await;
    let door = Arc::new(super::host_door::HostDoor::new(FORWARD_TARGET.to_owned()));
    (rig, door, presence, forward)
}

/// P4-49 + P4-50, the happy path: the owner's User-bound pair arms the door,
/// the request crosses, and every row this seat writes names the OWNER with
/// no session and no sandbox — the attribution decision 14 specifies and the
/// one the whole milestone turns on.
#[tokio::test]
async fn the_owner_armed_pair_serves_and_its_rows_name_the_owner_with_no_sandbox() {
    let (rig, door, presence, forward) = host_rig().await;
    let (mut client, _stop, task) = rig.connect_host(door);
    assert_ne!(
        exchange(&mut client, &IDENTITIES).await,
        FAILURE_BYTES,
        "an armed host door serves"
    );
    drop(client);
    ends(task).await;

    let owner = proxenos_types::UserId(USER.parse().unwrap());
    let requests = rig.entries("agent.request").await;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].actor_user, Some(owner), "P4-50: the owner");
    assert_eq!(requests[0].actor_session, None, "no session");
    assert_eq!(requests[0].actor_sandbox, None, "no sandbox");

    let rows = rig.rows().await;
    assert_eq!(rows[0].sandbox_id, "", "EMPTY, never a nil uuid");
    assert_eq!(rows[0].direction, "dialed", "P4-50");
    assert_eq!(rows[0].peer_device_uuid, FORWARD_TARGET);
    assert_eq!(rows[0].presence_capability, presence.0.to_string());
    assert_eq!(rows[0].forward_capability, forward.0.to_string());
    assert_eq!(rows[0].posture, "", "no local grant verdict ran");

    // Decision 9's detection property: an ABSENT slot means host-side.
    assert_eq!(rig.seen(|s| s.opens.len()), 1);
    assert_eq!(rig.seen(|s| s.opens[0].slot.clone()), None, "no slot");

    let closes = rig.entries("agent.connection_closed").await;
    assert_eq!(closes[0].actor_user, Some(owner), "the close row agrees");
    assert_eq!(closes[0].actor_sandbox, None);
    let close = &rig.closes().await[0];
    assert_eq!(close.sandbox_id, "");
    // P4-50 names EVERY row the host door writes: the close row is `dialed`
    // and names the key-holding seat, as its request rows do.
    assert_eq!(close.direction, "dialed", "P4-50: the close row too");
    assert_eq!(close.peer_device_uuid, FORWARD_TARGET);
}

/// The escape this milestone exists to close: the engine passes a User-bound
/// capability for ANY caller (`check_binding` falls through), so ownership is
/// enforced in exactly one place — the store query's `owner_user` bind. The
/// stranger's pair is deliberately OLDER, so a selector that ignored
/// ownership would prefer it.
#[tokio::test]
async fn another_users_pair_never_arms_the_host_door() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    let (stranger, stranger_session) = insert_stranger(&rig.pool).await;
    let older = OffsetDateTime::now_utc() - time::Duration::hours(1);
    for (grant, kind) in [
        (
            CapabilityGrant::agent_brokering_presence(),
            "agent_brokering",
        ),
        (
            CapabilityGrant::AgentForward {
                target_device_uuids: vec![FORWARD_TARGET.to_owned()],
            },
            "agent_forward",
        ),
    ] {
        insert_user_capability(&rig.pool, &stranger, &stranger_session, &grant, kind, older).await;
    }
    let door = Arc::new(super::host_door::HostDoor::new(FORWARD_TARGET.to_owned()));
    let (mut client, _stop, task) = rig.connect_host(door);
    assert_eq!(exchange(&mut client, &IDENTITIES).await, FAILURE_BYTES);
    ends(task).await;
    assert!(rig.seen(|s| s.opens.is_empty()), "no mesh contact");
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].reason, "capability_denied");
    assert_eq!(rows[0].presence_capability, "", "nothing was judged");
    assert_eq!(rows[0].forward_capability, "");
}

/// S5b review F-I: a host connection that closes WITHOUT a request still names
/// the owner on its close row. All four actor columns `None` is the shape
/// decision 8 reserves for the key-holding seat's authority record, and any
/// process at this uid can connect and close as often as it likes.
#[tokio::test]
async fn a_host_connection_that_asks_nothing_still_names_the_owner_on_its_close_row() {
    let (rig, door, _presence, _forward) = host_rig().await;
    let (client, _stop, task) = rig.connect_host(door);
    drop(client);
    ends(task).await;

    assert!(
        rig.entries("agent.request").await.is_empty(),
        "nothing asked"
    );
    let closes = rig.entries("agent.connection_closed").await;
    assert_eq!(closes.len(), 1);
    assert_eq!(
        closes[0].actor_user,
        Some(proxenos_types::UserId(USER.parse().unwrap())),
        "a close row naming nobody"
    );
    assert_eq!(closes[0].actor_session, None);
    assert_eq!(closes[0].actor_sandbox, None);
    assert_eq!(rig.closes().await[0].requests, 0);
}

/// A session-bound pair of the right kinds — a `recipe_launch` leftover, say
/// — never arms the door, and it is refused BEFORE the engine: the query
/// excludes it, so no `capability.denied` row is written at all. The engine's
/// `binding_mismatch` is the backstop, not the gate.
#[tokio::test]
async fn a_session_bound_pair_never_arms_the_host_door_and_the_engine_judges_nothing() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    insert_capability(
        &rig.pool,
        &rig.session,
        &CapabilityGrant::agent_brokering_presence(),
        "agent_brokering",
    )
    .await;
    insert_capability(
        &rig.pool,
        &rig.session,
        &CapabilityGrant::AgentForward {
            target_device_uuids: vec![FORWARD_TARGET.to_owned()],
        },
        "agent_forward",
    )
    .await;
    let before = rig.entries("capability.denied").await.len();
    let door = Arc::new(super::host_door::HostDoor::new(FORWARD_TARGET.to_owned()));
    let (mut client, _stop, task) = rig.connect_host(door);
    assert_eq!(exchange(&mut client, &IDENTITIES).await, FAILURE_BYTES);
    ends(task).await;
    assert_eq!(
        rig.entries("capability.denied").await.len(),
        before,
        "an unarmed door fabricates no engine verdict"
    );
    assert_eq!(rig.rows().await[0].reason, "capability_denied");
}

/// A pair covering a DIFFERENT seat does not arm a door pointed here — the
/// coverage question is the engine's own lattice against exactly `{the
/// configured seat}`, never the empty set.
#[tokio::test]
async fn a_pair_for_another_seat_never_arms_this_door() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    rig.arm_host_door(OTHER_TARGET).await;
    let door = Arc::new(super::host_door::HostDoor::new(FORWARD_TARGET.to_owned()));
    let (mut client, _stop, task) = rig.connect_host(door);
    assert_eq!(exchange(&mut client, &IDENTITIES).await, FAILURE_BYTES);
    ends(task).await;
    assert!(rig.seen(|s| s.opens.is_empty()));
    assert_eq!(rig.rows().await[0].reason, "capability_denied");
    // F-66: an UNARMED refusal still names the owner the selector read — it
    // leaves the site before `row_actor`, so this is its only pin.
    let requests = rig.entries("agent.request").await;
    assert_eq!(
        requests[0].actor_user,
        Some(proxenos_types::UserId(USER.parse().unwrap())),
        "an unarmed refusal names the owner"
    );
    assert_eq!(requests[0].actor_session, None);
    assert_eq!(requests[0].actor_sandbox, None);
}

/// P4-49: revoking EITHER half refuses the next request on an ALREADY-OPEN
/// connection. Nothing is cached per connection, so there is no "armed" flag
/// to go stale — and the two `capability.checked` rows per served request are
/// the visible form of that.
#[tokio::test]
async fn revoking_either_half_refuses_the_next_request_on_an_open_connection() {
    for half in ["presence", "forward"] {
        let (rig, door, presence, forward) = host_rig().await;
        let (mut client, _stop, task) = rig.connect_host(door);
        assert_ne!(
            exchange(&mut client, &IDENTITIES).await,
            FAILURE_BYTES,
            "{half}: armed"
        );
        assert_eq!(
            rig.entries("capability.checked").await.len(),
            2,
            "{half}: both halves are judged, per request"
        );
        rig.revoke(if half == "presence" {
            presence
        } else {
            forward
        })
        .await;
        assert_eq!(
            exchange(&mut client, &IDENTITIES).await,
            FAILURE_BYTES,
            "{half}: the NEXT request on the SAME connection refuses"
        );
        ends(task).await;
        let rows = rig.rows().await;
        assert_eq!(rows.len(), 2, "{half}");
        assert_eq!(rows[1].reason, "capability_denied", "{half}");
    }
}

/// A deliberately issued SECOND pair keeps the door open after the first is
/// revoked — decision 14's "the door's authority is the SET of live
/// qualifying halves", which is also what makes A→B→A work.
#[tokio::test]
async fn a_second_deliberate_pair_keeps_the_door_open() {
    let (rig, door, presence, forward) = host_rig().await;
    rig.arm_host_door(FORWARD_TARGET).await;
    rig.revoke(presence).await;
    rig.revoke(forward).await;
    let (mut client, _stop, task) = rig.connect_host(door);
    assert_ne!(
        exchange(&mut client, &IDENTITIES).await,
        FAILURE_BYTES,
        "the second pair still arms the door"
    );
    drop(client);
    ends(task).await;
}

/// The same set, UNDER an open connection: the first pair serves, is revoked,
/// and the next request on that connection is served by the second — until it
/// too loses a half. The two tests above cannot see a door that latches the
/// pair it first picked and keeps asking the engine about it: the revoked
/// latched pair is refused exactly as they require, and the test above
/// revokes before the door has picked anything.
#[tokio::test]
async fn a_second_pair_serves_an_open_connection_after_the_first_is_revoked_until_it_too_is() {
    let (rig, door, presence, forward) = host_rig().await;
    let (presence_2, forward_2) = rig.arm_host_door(FORWARD_TARGET).await;
    let (mut client, _stop, task) = rig.connect_host(door);
    assert_ne!(
        exchange(&mut client, &IDENTITIES).await,
        FAILURE_BYTES,
        "armed twice"
    );
    rig.revoke(presence).await;
    rig.revoke(forward).await;
    assert_ne!(
        exchange(&mut client, &IDENTITIES).await,
        FAILURE_BYTES,
        "the second pair serves the SAME connection after the first is revoked"
    );
    rig.revoke(forward_2).await;
    assert_eq!(
        exchange(&mut client, &IDENTITIES).await,
        FAILURE_BYTES,
        "until it too is revoked"
    );
    ends(task).await;
    let rows = rig.rows().await;
    let judged: Vec<(&str, &str, &str)> = rows
        .iter()
        .map(|row| {
            (
                row.reason.as_str(),
                row.presence_capability.as_str(),
                row.forward_capability.as_str(),
            )
        })
        .collect();
    let (presence, forward) = (presence.0.to_string(), forward.0.to_string());
    let (presence_2, forward_2) = (presence_2.0.to_string(), forward_2.0.to_string());
    assert_eq!(
        judged,
        [
            ("", presence.as_str(), forward.as_str()),
            ("", presence_2.as_str(), forward_2.as_str()),
            ("capability_denied", "", ""),
        ],
        "the oldest live pair, then the survivor, then nothing"
    );
}

/// The check rows carry an EMPTY `calling_session` and the host door's own
/// `operation_summary`; the entry's actor columns are the owner with no
/// session. This is the one check site in the tree with no session.
#[tokio::test]
async fn the_host_doors_check_rows_name_the_owner_and_no_session() {
    let (rig, door, _, _) = host_rig().await;
    let (mut client, _stop, task) = rig.connect_host(door);
    let _ = exchange(&mut client, &IDENTITIES).await;
    drop(client);
    ends(task).await;
    let checked = rig.entries("capability.checked").await;
    assert_eq!(checked.len(), 2);
    let owner = proxenos_types::UserId(USER.parse().unwrap());
    for entry in &checked {
        let payload =
            proxenos_proto::audit::CapabilityCheckedPayload::decode(entry.payload.as_slice())
                .unwrap();
        assert_eq!(payload.calling_session, "", "no session on the wire");
        assert_eq!(payload.calling_sandbox, "");
        assert_eq!(payload.operation_summary, "ssh_agent_forward_door");
        assert_eq!(entry.actor_user, Some(owner));
        assert_eq!(entry.actor_session, None);
    }
}

/// The listener being shut under an open connection closes it `door_closed`
/// — the host-side twin of `sandbox_closed`, reserved in the proto since
/// gortyn/4.2 and first produced here.
#[tokio::test]
async fn shutting_the_host_door_closes_its_connections_door_closed() {
    let (rig, door, _, _) = host_rig().await;
    let (mut client, stop, task) = rig.connect_host(door);
    assert_ne!(exchange(&mut client, &IDENTITIES).await, FAILURE_BYTES);
    stop.cancel();
    ends(task).await;
    let closes = rig.closes().await;
    assert_eq!(closes.len(), 1);
    assert_eq!(closes[0].reason, "door_closed");
    assert_eq!(
        closes[0].sandbox_id, "",
        "a host connection names no sandbox"
    );
}

/// A sandbox door's close reason is UNCHANGED by the generalization — the
/// two askers' close vocabularies must not have merged.
#[tokio::test]
async fn a_sandbox_doors_close_reason_is_still_sandbox_closed() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    let (mut client, stop, task) = rig.connect();
    assert_ne!(exchange(&mut client, &IDENTITIES).await, FAILURE_BYTES);
    stop.cancel();
    ends(task).await;
    assert_eq!(rig.closes().await[0].reason, "sandbox_closed");
}

/// A seat with no owner user yet refuses, names nobody, and creates nothing:
/// resolving the daemon's own uid through the create path would claim the
/// single-user slot and permanently refuse the real operator.
#[tokio::test]
async fn a_seat_with_no_owner_refuses_and_creates_no_user() {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    // A plane whose subject never resolved — the boot state of a seat that
    // has not yet accepted a client.
    let mut doors = rig.doors.clone();
    doors.broker.plane = Arc::new(GrantPlane::new(
        Arc::new(proxenos_kernel::SqliteGrantLedger::new(rig.pool.clone())),
        Arc::new(RwLock::new(AuthorizedSet::default())),
        [1u8; 32],
        None,
        proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
        EnforcePosture::Off,
    ));
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    let door = Arc::new(super::host_door::HostDoor::new(FORWARD_TARGET.to_owned()));
    let (client, socket) = stream_pair();
    let stop = CancellationToken::new();
    let child = stop.clone();
    let task = tokio::spawn(async move {
        doors.serve_host(&door, socket, child).await;
    });
    let mut client = client;
    assert_eq!(exchange(&mut client, &IDENTITIES).await, FAILURE_BYTES);
    ends(task).await;
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    assert_eq!(before, after, "nothing was created to fill the owner slot");
    let requests = rig.entries("agent.request").await;
    assert_eq!(requests[0].actor_user, None, "the row names nobody");
    assert_eq!(rig.rows().await[0].reason, "capability_denied");
}

// ---- the crossing predicate: table + proptest twins ---------------------------------

/// Drive ONE frame through a fresh core connection (after `prelude`) and ask
/// the door's predicate about the step.
fn crosses(prelude: &[Vec<u8>], frame: &[u8]) -> Option<u8> {
    let coverage = Coverage {
        keys: &[],
        advisory: true,
        approval: None,
    };
    let mut driver = Connection::new();
    for earlier in prelude {
        driver.push(earlier).unwrap();
        // A `Reply` needs no resolution, and the preludes are binds.
        assert!(matches!(
            driver.next(&coverage).unwrap(),
            Some(Step::Reply { .. })
        ));
    }
    driver.push(frame).ok()?;
    let step = driver.next(&coverage).ok()??;
    forward::crossing_reply(&step)
}

/// P4-37/P4-38, the table: exactly identities, an admitted sign and a
/// VERIFIED session-bind cross, each with the reply type the key-holding seat
/// must answer; every local refusal, `query`, and everything on a tainted
/// connection stays here.
#[test]
fn the_crossing_predicate_table() {
    let key = TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]);
    let host = TestKey::from_seed(KeyAlgorithm::Ed25519, [3; 32]);
    let bind = |signer: &TestKey, forwarding: u8| {
        let bind = encode_session_bind(
            &host.public_blob(),
            &[8; 32],
            &signer.sign(&[8; 32]),
            forwarding,
        );
        encode_frame(27, &bind.bytes).unwrap()
    };
    let mut query = Writer::new();
    query.put_string(b"query");
    let query = encode_frame(27, &query.into_bytes()).unwrap();
    let mut unknown_extension = Writer::new();
    unknown_extension.put_string(b"not-an-extension@example.com");
    let unknown_extension = encode_frame(27, &unknown_extension.into_bytes()).unwrap();
    let sign = sign_request(&key, &sshsig("git"));
    let tainted = vec![bind(&host, 1)];
    let bound = vec![bind(&host, 0)];

    // (what, the frames before it, the frame, the reply type it crosses for)
    type Case<'a> = (&'a str, &'a [Vec<u8>], Vec<u8>, Option<u8>);
    let cases: Vec<Case<'_>> = vec![
        ("identities", &[], IDENTITIES.to_vec(), Some(12)),
        ("an admitted sign", &[], sign.clone(), Some(14)),
        ("a verified bind", &[], bind(&host, 0), Some(6)),
        (
            "a bound sign",
            &bound,
            sign_request(&key, &userauth(&key, &host)),
            Some(14),
        ),
        ("a forwarding bind", &[], bind(&host, 1), None),
        (
            "a bind the signature does not prove",
            &[],
            bind(&key, 0),
            None,
        ),
        ("a second bind", &bound, bind(&host, 0), None),
        ("query", &[], query, None),
        ("an unsupported extension", &[], unknown_extension, None),
        ("a forbidden type", &[], vec![0, 0, 0, 1, 17], None),
        ("an unknown type", &[], vec![0, 0, 0, 1, 200], None),
        ("a malformed sign", &[], sign_request(&key, b"junk"), None),
        ("an unbound sign on a bound connection", &bound, sign, None),
        (
            "identities on a tainted connection",
            &tainted,
            IDENTITIES.to_vec(),
            None,
        ),
        (
            "a bind on a tainted connection",
            &tainted,
            bind(&host, 0),
            None,
        ),
    ];
    for (name, prelude, frame, expected) in cases {
        assert_eq!(crosses(prelude, &frame), expected, "{name}");
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig {
        cases: 512,
        ..proptest::prelude::ProptestConfig::default()
    })]

    /// The crossing predicate's twin: whatever bytes a sandbox sends, a
    /// message crosses only as one of the three crossing types, paired with
    /// that type's OWN reply — so an arbitrary frame can never be forwarded
    /// as something else, and a type outside the set never leaves the seat.
    #[test]
    fn only_the_three_crossing_types_ever_cross(
        kind in proptest::prop_oneof![
            proptest::prelude::Just(11u8),
            proptest::prelude::Just(13u8),
            proptest::prelude::Just(27u8),
            proptest::prelude::any::<u8>(),
        ],
        payload in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..256),
        tainted in proptest::prelude::any::<bool>(),
    ) {
        let host = TestKey::from_seed(KeyAlgorithm::Ed25519, [3; 32]);
        let prelude = if tainted {
            let bind = encode_session_bind(&host.public_blob(), &[8; 32], &host.sign(&[8; 32]), 1);
            vec![encode_frame(27, &bind.bytes).unwrap()]
        } else {
            Vec::new()
        };
        let crossed = crosses(&prelude, &encode_frame(kind, &payload).unwrap());
        if tainted {
            proptest::prop_assert_eq!(crossed, None, "nothing crosses a tainted connection");
        }
        match crossed {
            None => {}
            Some(expect) => proptest::prop_assert!(
                matches!((kind, expect), (11, 12) | (13, 14) | (27, 6)),
                "type {} crossed expecting {}", kind, expect
            ),
        }
    }

    /// The relay gate's twin: the recorded reason is ALWAYS one of this
    /// seat's own registered strings or the one fixed string, and equals the
    /// remote text only when that text is registered AND is not one this door
    /// authors itself (gortyn/4.4's amendment).
    #[test]
    fn the_relay_gate_never_records_remote_text(
        remote in proptest::prop_oneof![
            proptest::sample::select(proxenos_audit::AGENT_REQUEST_REASONS)
                .prop_map(|r| r.to_owned()),
            (proptest::sample::select(proxenos_audit::AGENT_REQUEST_REASONS), ".{0,3}")
                .prop_map(|(r, suffix)| format!("{r}{suffix}")),
            ".{0,64}".prop_map(|s: String| s),
        ],
    ) {
        let registered = |r: &str| {
            proxenos_audit::AGENT_REQUEST_REASONS.contains(&r)
                || proxenos_audit::GRANT_DENIAL_REASONS.contains(&r)
        };
        let relayable = |r: &str| {
            registered(r)
                && !DOOR_AUTHORED_REASONS.contains(&r)
                && !proxenos_audit::LOCAL_ONLY_REASONS.contains(&r)
        };
        let recorded = relayed_reason(&remote);
        proptest::prop_assert!(registered(recorded));
        if relayable(&remote) {
            proptest::prop_assert_eq!(recorded, remote.as_str());
        } else {
            proptest::prop_assert_eq!(recorded, "unregistered_refusal_reason");
        }
    }
}

/// `duration_us` of the close row for a forwarded connection that started then.
async fn forwarded_micros(started_at: SystemTime) -> u64 {
    let rig = DoorRig::forwarding(EnforcePosture::Off).await;
    let (client, socket) = stream_pair();
    drop(client);
    let ask = Ask::Sandbox {
        scope: rig.scope,
        forward: &rig.forward,
    };
    rig.doors
        .serve_ask(&ask, started_at, socket, CancellationToken::new())
        .await;
    let closes = rig.closes().await;
    assert_eq!(closes.len(), 1);
    closes[0].duration_us
}

/// A start an hour back that this process did not live through stands for an
/// hour of host sleep (owed/release-readiness/t13/207). Both askers, the
/// sandbox and the host door, go through this one driver.
#[tokio::test]
async fn a_forwarded_close_counts_wall_time_the_process_did_not_see() {
    let hour = std::time::Duration::from_secs(3600);
    let recorded = forwarded_micros(SystemTime::now() - hour).await;
    let recorded = std::time::Duration::from_micros(recorded);
    assert!(
        (hour..hour + std::time::Duration::from_secs(60)).contains(&recorded),
        "{recorded:?}"
    );
    // The clock was set back while the connection was open.
    assert_eq!(forwarded_micros(SystemTime::now() + hour).await, 0);
}
