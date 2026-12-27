// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The key-holding seat's pins (gortyn/4.2, P4-11 … P4-31).
//!
//! In-module rather than a `tests/` binary, deliberately: the macOS
//! test-binary count is this repo's standing build-time pain, and these need
//! no harness a binary would give them.
//!
//! The rig drives the HANDLER SEAM directly — `open`, `request`, `ended`,
//! `retains_key` — rather than through the mesh wire. That is the right level
//! for these items: 4.1 already pins the wire over a real adapter, and every
//! obligation here is about what the daemon DECIDES, which a wire test would
//! only observe at one remove. The one place that is not enough is the key
//! record's acknowledgment, where the rig supplies its own sink so the
//! `Ok` / `ConnectionGone` / `SupervisorGone` matrix is reachable.

use super::*;
use proxenos_audit::{AuditQuery, SqliteAuditLog};

/// G5 — gortyn/4.3's end-to-end leg and baseline — needs BOTH seats at once,
/// so it brings its own two-supervisor rig. Unix-only: it spawns OpenSSH's own
/// `ssh-agent` per test on a Unix socket, and the Windows agent is ONE
/// machine-wide service no test may stand up or key (gortyn/8.1's live probe
/// is that pipe's real-agent leg).
#[cfg(unix)]
mod g5;

/// G6 — the milestone's GATE — needs a real supervisor and therefore its own
/// rig; everything else here drives the handler seam.
mod g6;

/// The two opt-in MEASUREMENTS the seat's bounds rest on. Unix-only for G5's
/// reason: they measure a real per-test `ssh-agent`.
#[cfg(unix)]
mod measure;

mod security_review;

use proxenos_grants::{Binding, SshSigningBindingV1, encode_binding};
use proxenos_kernel::EnforcePosture;
use proxenos_mesh::{AgentKeySinkError, AttestedPrincipal};
use proxenos_mesh_cert::{
    CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_SIGNING_PROFILE_V1, GrantRecordPayload, MeshRoot,
    VerifierPolicy, verify_grant_set,
};
use proxenos_ssh_agent_broker::generators::{
    KeyAlgorithm, TestKey, encode_session_bind, encode_sign_request,
};
use proxenos_ssh_agent_broker::identities::{
    Identity, encode_identities_answer, parse_identities_answer,
};
use proxenos_ssh_agent_broker::tbs::parse_sign_request;
use proxenos_ssh_agent_broker::wire::Writer;
use std::sync::{Mutex, RwLock};
#[cfg(unix)]
use tokio::net::UnixListener;

const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
const PEER: &str = "00000000-0000-4000-8000-00000000bee2";
const OTHER: &str = "00000000-0000-4000-8000-0000000003d3";
const THIRD: &str = "00000000-0000-4000-8000-0000000003d4";
const FOURTH: &str = "00000000-0000-4000-8000-0000000003d5";
const FIFTH: &str = "00000000-0000-4000-8000-0000000003d6";
const USER: &str = "123e4567-e89b-12d3-a456-426614174000";

fn endpoint(n: u8) -> MeshId {
    [n; 32]
}

/// The fake upstream agent's listener, one per platform (gortyn/8.2, P8-13):
/// a Unix socket in the rig's directory, or on Windows a named pipe. The
/// pipe's instances are OWNED by this process (`create_owned_pipe_instance`),
/// so the handler's PRODUCTION dial — 8.1's owner check included — admits
/// them as the daemon's own; nothing in the handler is faked.
///
/// A pipe instance serves ONE client, and a dial that finds none free waits
/// in the production dial's 25 ms busy retry. A single waiting instance would
/// serialise a fan-out to about one connect per retry tick (#630 review F1's
/// estimate, not a measurement), so on Windows a background task keeps a
/// BACKLOG of instances waiting at once and hands each connected one to
/// `accept` — a Unix listener's backlog, in pipe form. The default backlog is
/// [`FAKE_AGENT_BACKLOG`]; a pin that fans out sizes its own
/// (`bind_with_backlog`).
struct FakeAgentListener {
    path: std::path::PathBuf,
    #[cfg(unix)]
    listener: UnixListener,
    #[cfg(windows)]
    connected: tokio::sync::mpsc::Receiver<std::io::Result<FakeAgentStream>>,
    #[cfg(windows)]
    server: tokio::task::JoinHandle<()>,
}

/// The default backlog: almost every pin dials once or twice in sequence.
/// The one concurrent fan-out (the pending-sign pin's) binds with its own
/// count; the connection-bound pin's 128 dials are sequential.
const FAKE_AGENT_BACKLOG: usize = 2;

#[cfg(unix)]
type FakeAgentStream = tokio::net::UnixStream;
#[cfg(windows)]
type FakeAgentStream = tokio::net::windows::named_pipe::NamedPipeServer;

impl FakeAgentListener {
    fn bind(dir: &std::path::Path) -> Self {
        Self::bind_with_backlog(dir, FAKE_AGENT_BACKLOG)
    }

    /// Inside a Tokio runtime: on Windows it spawns the instance server,
    /// which keeps `backlog` instances waiting. A Unix socket's kernel
    /// backlog already exceeds any fan-out here, so Unix ignores it.
    fn bind_with_backlog(dir: &std::path::Path, backlog: usize) -> Self {
        let path = fake_agent_path(dir, "upstream");
        #[cfg(unix)]
        {
            let _ = backlog;
            let listener = UnixListener::bind(&path).expect("bind the fake upstream agent");
            Self { path, listener }
        }
        #[cfg(windows)]
        {
            // The FIRST instance is created here, synchronously: it claims the
            // name, and a bind failure surfaces at the bind.
            let first = proxenos_ipc::create_owned_pipe_instance(path.as_os_str(), true)
                .expect("bind the fake upstream agent's pipe");
            let (tx, connected) = tokio::sync::mpsc::channel(1);
            let name = path.clone();
            let server = tokio::spawn(async move {
                let mut waiting = tokio::task::JoinSet::new();
                let mut next = Some(first);
                loop {
                    while waiting.len() < backlog.max(1) {
                        // A failed successor is a rig fault: panic with it
                        // here rather than send one `Err` and tear the name
                        // down. The panic is a DETACHED task's, so it does not
                        // itself fail the test: its text appears in the
                        // captured output beside whatever the test then
                        // reports (an `upstream_unavailable` once the name is
                        // gone, or nothing for a pin that never dials).
                        let instance = next.take().unwrap_or_else(|| {
                            proxenos_ipc::create_owned_pipe_instance(name.as_os_str(), false)
                                .unwrap_or_else(|e| {
                                    panic!("the fake upstream agent's next pipe instance: {e}")
                                })
                        });
                        waiting.spawn(async move {
                            instance.connect().await?;
                            Ok(instance)
                        });
                    }
                    let Some(done) = waiting.join_next().await else {
                        return;
                    };
                    if tx.send(done.expect("a connect task")).await.is_err() {
                        return;
                    }
                }
            });
            Self {
                path,
                connected,
                server,
            }
        }
    }

    fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Cancel-safe on both platforms, so it can sit in a `select!` arm: a
    /// Unix accept loses nothing when dropped, and on Windows a connected
    /// instance waits in the channel for the next call.
    async fn accept(&mut self) -> std::io::Result<FakeAgentStream> {
        #[cfg(unix)]
        {
            self.listener.accept().await.map(|(stream, _)| stream)
        }
        #[cfg(windows)]
        {
            self.connected.recv().await.unwrap_or_else(|| {
                Err(std::io::Error::other(
                    "the fake upstream agent's instance server stopped",
                ))
            })
        }
    }
}

/// Aborting the instance server drops its waiting instances with it.
#[cfg(windows)]
impl Drop for FakeAgentListener {
    fn drop(&mut self) {
        self.server.abort();
    }
}

/// An upstream address nothing need serve: a socket path under `dir`, or on
/// Windows (where pipes have no directory) a pipe name unique to this process
/// and call.
fn fake_agent_path(dir: &std::path::Path, tag: &str) -> std::path::PathBuf {
    #[cfg(unix)]
    {
        dir.join(format!("{tag}.sock"))
    }
    #[cfg(windows)]
    {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let _ = dir;
        std::path::PathBuf::from(format!(
            r"\\.\pipe\proxenos-test-agent-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ))
    }
}

/// The key-holding seat under test, with a REAL store, audit chain, grant
/// ledger and upstream ssh-agent.
struct Rig {
    handler: KernelSshAgentHandler,
    root: MeshRoot,
    membership: Arc<RwLock<AuthorizedSet>>,
    plane: Arc<GrantPlane>,
    audit: Arc<SqliteAuditLog>,
    key: TestKey,
    other: TestKey,
    host: TestKey,
    /// Every message type the upstream agent was asked for. `is_empty()` is
    /// the "the upstream was never contacted" assertion.
    seen: Arc<Mutex<Vec<u8>>>,
    /// Flip to make the fake upstream answer a sign with its OWN FAILURE.
    upstream_fails: Arc<std::sync::atomic::AtomicBool>,
    upstream_connections: Arc<Mutex<Vec<Vec<u8>>>>,
    upstream_closed: Arc<Mutex<Vec<usize>>>,
    /// Released to let a HELD upstream answer, and signalled once it has been
    /// asked. The G6 instrument: "contacted" and "answered" have to be
    /// separable to observe a release that did not happen.
    release: Arc<tokio::sync::Notify>,
    entered: Arc<tokio::sync::Notify>,
    upstream_task: tokio::task::JoinHandle<()>,
    _dir: tempfile::TempDir,
    _store: proxenos_store::Store,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.upstream_task.abort();
    }
}

impl Rig {
    async fn new(posture: EnforcePosture) -> Self {
        Self::with_members(posture, &[(SEAT, 1), (PEER, 2)], false).await
    }

    /// The upstream UNAVAILABLE, on every platform: the handler is rebuilt
    /// against an address nothing serves (`fake_agent_path`'s "absent"),
    /// because a named pipe cannot be unlinked the way a Unix socket can
    /// (gortyn/8.2: `remove_file` on the pipe name fails with OS error 87).
    /// No pipe of that name exists at all, so the Windows dial fails NotFound
    /// at once rather than waiting out the busy retry.
    fn unserve_upstream(&mut self) {
        self.handler = KernelSshAgentHandler::new(
            self.plane.clone(),
            self.audit.clone(),
            Arc::new(proxenos_kernel::ssh::SshPinStore::new(self._dir.path())),
            fake_agent_path(self._dir.path(), "absent"),
            endpoint(1),
            tokio_util::task::TaskTracker::new(),
        );
    }

    /// `hold_upstream` parks every upstream exchange until `release` fires —
    /// the G6 instrument, and the only way to observe "no signature byte is
    /// released after the close".
    async fn with_members(
        posture: EnforcePosture,
        members: &[(&str, u8)],
        hold_upstream: bool,
    ) -> Self {
        Self::with_ledger(posture, members, hold_upstream, None, FAKE_AGENT_BACKLOG).await
    }

    /// `backlog`: the fake upstream's waiting instances on Windows, for a pin
    /// that fans dials out at once (`FakeAgentListener::bind_with_backlog`).
    async fn with_backlog(
        posture: EnforcePosture,
        members: &[(&str, u8)],
        hold_upstream: bool,
        backlog: usize,
    ) -> Self {
        Self::with_ledger(posture, members, hold_upstream, None, backlog).await
    }

    /// `ledger` replaces the real SQLite grant ledger — the handle for
    /// parking a verdict at its ledger await.
    async fn with_ledger(
        posture: EnforcePosture,
        members: &[(&str, u8)],
        hold_upstream: bool,
        ledger: Option<Arc<dyn proxenos_grants::GrantLedger>>,
        backlog: usize,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = proxenos_store::Store::open(dir.path()).await.unwrap();
        let audit = Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
        let root = MeshRoot::generate();
        let now = now_unix();
        let certs: Vec<_> = members
            .iter()
            .map(|(uuid, n)| {
                root.mint(CertPayload {
                    endpoint_id: endpoint(*n).to_vec(),
                    device_uuid: (*uuid).to_owned(),
                    chain_depth: 1,
                    not_before_unix: now - 60,
                    not_after_unix: now + 3600,
                    capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                        .public_bytes()
                        .to_vec(),
                    ..Default::default()
                })
                .unwrap()
            })
            .collect();
        let set = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).unwrap(),
            &root.root_public_sec1(),
            now,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let membership = Arc::new(RwLock::new(set));
        let ledger = ledger.unwrap_or_else(|| {
            Arc::new(proxenos_kernel::SqliteGrantLedger::new(
                store.pool().clone(),
            ))
        });
        let plane = Arc::new(GrantPlane::new(
            ledger,
            membership.clone(),
            endpoint(1),
            Some(proxenos_types::UserId(USER.parse().unwrap())),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            posture,
        ));
        let key = TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]);
        let other = TestKey::from_seed(KeyAlgorithm::Ed25519, [2; 32]);
        let host = TestKey::from_seed(KeyAlgorithm::Ed25519, [3; 32]);

        let mut listener = FakeAgentListener::bind_with_backlog(dir.path(), backlog);
        let socket_path = listener.path().to_path_buf();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let upstream_fails = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let release = Arc::new(tokio::sync::Notify::new());
        let entered = Arc::new(tokio::sync::Notify::new());
        let upstream_connections = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let upstream_closed = Arc::new(Mutex::new(Vec::new()));
        let fake_connections = upstream_connections.clone();
        let fake_closed = upstream_closed.clone();
        let fake_seen = seen.clone();
        let fake_fails = upstream_fails.clone();
        let fake_release = release.clone();
        let fake_entered = entered.clone();
        let upstream_task = tokio::spawn(async move {
            let mut clients = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let mut socket = accepted.unwrap();
                        let connections = fake_connections.clone();
                        let closed = fake_closed.clone();
                        let connection = {
                            let mut connections = connections.lock().unwrap();
                            let id = connections.len();
                            connections.push(Vec::new());
                            id
                        };
                        let seen = fake_seen.clone();
                        let fails = fake_fails.clone();
                        let release = fake_release.clone();
                        let entered = fake_entered.clone();
                        clients.spawn(async move {
                            let a = TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]);
                            let b = TestKey::from_seed(KeyAlgorithm::Ed25519, [2; 32]);
                            while let Ok(frame) = read_frame(&mut socket).await {
                                // Recorded BEFORE the hold, so "the upstream
                                // was contacted" and "the upstream answered"
                                // stay separable — G6 needs exactly that gap.
                                seen.lock().unwrap().push(frame.kind());
                                connections.lock().unwrap()[connection].push(frame.kind());
                                if hold_upstream {
                                    entered.notify_one();
                                    release.notified().await;
                                }
                                let response = match frame.kind() {
                                    11 => encode_identities_answer(&[
                                        Identity {
                                            blob: &a.public_blob(),
                                            comment: b"private operator label",
                                        },
                                        Identity {
                                            blob: &b.public_blob(),
                                            comment: b"another private label",
                                        },
                                    ])
                                    .unwrap(),
                                    13 if fails.load(std::sync::atomic::Ordering::SeqCst) => {
                                        // The upstream's OWN refusal: the one
                                        // byte the seat must not manufacture.
                                        encode_frame(5, &[]).unwrap()
                                    }
                                    13 => {
                                        let request =
                                            parse_sign_request(frame.payload()).unwrap();
                                        let key = if request.key_blob == a.public_blob() {
                                            &a
                                        } else {
                                            &b
                                        };
                                        let mut w = Writer::new();
                                        w.put_string(&key.sign(request.data));
                                        encode_frame(14, &w.into_bytes()).unwrap()
                                    }
                                    other => panic!("unexpected upstream message {other}"),
                                };
                                if socket.write_all(&response).await.is_err() {
                                    break;
                                }
                            }
                            closed.lock().unwrap().push(connection);
                        });
                    }
                    Some(done) = clients.join_next() => { done.unwrap(); }
                }
            }
        });

        Self {
            handler: KernelSshAgentHandler::new(
                plane.clone(),
                audit.clone(),
                Arc::new(proxenos_kernel::ssh::SshPinStore::new(dir.path())),
                socket_path,
                endpoint(1),
                tokio_util::task::TaskTracker::new(),
            ),
            upstream_fails,
            root,
            membership,
            plane,
            audit,
            key,
            other,
            host,
            seen,
            upstream_connections,
            upstream_closed,
            release,
            entered,
            upstream_task,
            _dir: dir,
            _store: store,
        }
    }

    /// A `userauth` + `sshsig` binding covering this rig's key for `peers`.
    fn binding(&self, peers: &[&str]) -> SshSigningBindingV1 {
        SshSigningBindingV1 {
            allow_self_requester: false,
            requester_device_uuids: peers.iter().map(|p| (*p).to_string()).collect(),
            key_fingerprints: vec![Fingerprint::of_blob(&self.key.public_blob()).to_string()],
            kinds: vec!["sshsig".into(), "userauth".into()],
            users: vec!["git".into()],
            dest_hostkey_fingerprints: vec![
                Fingerprint::of_blob(&self.host.public_blob()).to_string(),
            ],
            sshsig_namespaces: vec!["git".into()],
            ..Default::default()
        }
    }

    fn install(&self, seq: u64, binding: SshSigningBindingV1) {
        self.install_marked(seq, binding, false, None);
    }

    fn install_marked(
        &self,
        seq: u64,
        binding: SshSigningBindingV1,
        human_in_loop: bool,
        use_count: Option<u32>,
    ) {
        let now = now_unix();
        let record = self
            .root
            .mint_grant_record(
                GRANT_SSH_SIGNING_PROFILE_V1,
                GrantRecordPayload {
                    format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                    grant_id: format!("agent-test-{seq}"),
                    subject_user: USER.into(),
                    seat_device_uuid: SEAT.into(),
                    class: GRANT_SSH_SIGNING_PROFILE_V1.class(),
                    binding: encode_binding(&Binding::SshSigningV1(binding)).unwrap(),
                    not_before_unix: now - 60,
                    expires_at_unix: now + 3600,
                    use_count,
                    human_in_loop,
                },
            )
            .unwrap();
        let set = self
            .root
            .sign_grant_set(GRANT_SET_PROFILE_V1, seq, now, None, None, vec![record])
            .unwrap();
        self.plane.install_if_greater(
            verify_grant_set(&set, &self.root.root_public_sec1(), SEAT).unwrap(),
        );
    }

    /// Install the same record already EXPIRED — the TTL that revokes without
    /// an omission, a detach or any membership edit.
    fn install_expired(&self, seq: u64, binding: SshSigningBindingV1) {
        let now = now_unix();
        self.install_window(seq, binding, now - 120, now - 60);
    }

    /// Install one plain record with the given validity window — an EXPIRED
    /// one, or a SCHEDULED one whose window has not begun.
    fn install_window(
        &self,
        seq: u64,
        binding: SshSigningBindingV1,
        not_before_unix: u64,
        expires_at_unix: u64,
    ) {
        let now = now_unix();
        let record = self
            .root
            .mint_grant_record(
                GRANT_SSH_SIGNING_PROFILE_V1,
                GrantRecordPayload {
                    format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                    grant_id: format!("agent-test-{seq}"),
                    subject_user: USER.into(),
                    seat_device_uuid: SEAT.into(),
                    class: GRANT_SSH_SIGNING_PROFILE_V1.class(),
                    binding: encode_binding(&Binding::SshSigningV1(binding)).unwrap(),
                    not_before_unix,
                    expires_at_unix,
                    use_count: None,
                    human_in_loop: false,
                },
            )
            .unwrap();
        let set = self
            .root
            .sign_grant_set(GRANT_SET_PROFILE_V1, seq, now, None, None, vec![record])
            .unwrap();
        self.plane.install_if_greater(
            verify_grant_set(&set, &self.root.root_public_sec1(), SEAT).unwrap(),
        );
    }

    /// Install a set with NO records — the omission that revokes.
    fn omit(&self, seq: u64) {
        let now = now_unix();
        let set = self
            .root
            .sign_grant_set(GRANT_SET_PROFILE_V1, seq, now, None, None, vec![])
            .unwrap();
        self.plane.install_if_greater(
            verify_grant_set(&set, &self.root.root_public_sec1(), SEAT).unwrap(),
        );
    }

    /// Replace the installed membership — the DETACH that revokes.
    fn detach(&self, members: &[(&str, u8)]) {
        let now = now_unix();
        let certs: Vec<_> = members
            .iter()
            .map(|(uuid, n)| {
                self.root
                    .mint(CertPayload {
                        endpoint_id: endpoint(*n).to_vec(),
                        device_uuid: (*uuid).to_owned(),
                        chain_depth: 1,
                        not_before_unix: now - 60,
                        not_after_unix: now + 3600,
                        capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                            .public_bytes()
                            .to_vec(),
                        ..Default::default()
                    })
                    .unwrap()
            })
            .collect();
        let set = AuthorizedSet::from_snapshot(
            &self.root.sign_snapshot(2, &certs, &[]).unwrap(),
            &self.root.root_public_sec1(),
            now,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        *self.membership.write().unwrap() = set;
    }

    fn snapshot(&self) -> AuthorizedSet {
        self.membership.read().unwrap().clone()
    }

    async fn open(&self, peer: MeshId) -> AgentOpenVerdict {
        self.handler.open(peer, self.snapshot(), open_frame()).await
    }

    /// Open, expecting acceptance.
    async fn accept(&self, peer: MeshId) -> Box<dyn AgentSession> {
        match self.open(peer).await {
            AgentOpenVerdict::Accepted(session) => session,
            AgentOpenVerdict::Refused { reason } => {
                panic!("expected an acceptance, got refused {reason}")
            }
        }
    }

    async fn rows(&self) -> Vec<AgentRequestPayload> {
        self.decode("agent.request").await
    }

    async fn closed(&self) -> Vec<AgentConnectionClosedPayload> {
        self.decode("agent.connection_closed").await
    }

    async fn denials(&self) -> Vec<proxenos_proto::audit::GrantDeniedPayload> {
        self.decode("grant.denied").await
    }

    async fn allows(&self) -> Vec<proxenos_proto::audit::GrantAllowedPayload> {
        self.decode("grant.allowed").await
    }

    async fn decode<P: proxenos_audit::AuditPayload + Default>(&self, kind: &str) -> Vec<P> {
        self.audit
            .query(AuditQuery::default())
            .await
            .unwrap()
            .into_iter()
            .filter(|e| e.event_kind == kind)
            .map(|e| {
                // Every row this seat writes is the authority's record of a
                // FOREIGN principal, so the actor columns must be empty.
                assert!(
                    e.actor_user.is_none()
                        && e.actor_session.is_none()
                        && e.actor_task.is_none()
                        && e.actor_sandbox.is_none(),
                    "a served row carries ALL-None actors; attribution is in-payload"
                );
                P::decode(e.payload.as_slice()).unwrap()
            })
            .collect()
    }
}

fn open_frame() -> AgentOpen {
    AgentOpen {
        correlation_id: "00000000-0000-4000-8000-0000000c0de1".into(),
        principal: Some(proxenos_mesh::AttestedPrincipal {
            sandbox_id: "00000000-0000-4000-8000-00000005b0c5".into(),
            recipe_content_hash: "a".repeat(64),
        }),
    }
}

/// A sink that records what it was asked and answers as scripted.
struct Sink {
    answer: Result<(), AgentKeySinkError>,
    served: Mutex<Vec<String>>,
}

impl Sink {
    fn ok() -> Self {
        Self {
            answer: Ok(()),
            served: Mutex::new(Vec::new()),
        }
    }
    fn failing(error: AgentKeySinkError) -> Self {
        Self {
            answer: Err(error),
            served: Mutex::new(Vec::new()),
        }
    }
    fn keys(&self) -> Vec<String> {
        self.served.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl AgentKeySink for Sink {
    async fn served(&self, key_fp: &str) -> Result<(), AgentKeySinkError> {
        self.served.lock().unwrap().push(key_fp.to_owned());
        self.answer
    }
}

/// Name an outcome WITHOUT printing its body.
///
/// `AgentOutcome` deliberately has no `Debug`: it carries relayed protocol
/// bodies and signatures, and the audit rule ("never payloads, signatures or
/// protocol bodies — in rows or in logs") is easier to keep when the type
/// cannot be printed at all. A test that wants to say what it got says the
/// variant and the reason, which is all a failure message needs.
fn describe(outcome: &AgentOutcome) -> String {
    match outcome {
        AgentOutcome::Reply(message) => format!("Reply({} bytes)", message.len()),
        AgentOutcome::Refused { reason } => format!("Refused({reason})"),
        AgentOutcome::RefusedThenEnd { reason } => format!("RefusedThenEnd({reason})"),
        AgentOutcome::End => "End".to_owned(),
    }
}

fn identities_request() -> Vec<u8> {
    vec![kind::REQUEST_IDENTITIES]
}

fn sshsig(namespace: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_raw(b"SSHSIG")
        .put_string(namespace.as_bytes())
        .put_string(b"")
        .put_string(b"sha256")
        .put_string(&[7; 32]);
    w.into_bytes()
}

fn userauth(key: &TestKey, host: Option<&TestKey>, user: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_string(&[8; 32])
        .put_u8(50)
        .put_string(user.as_bytes())
        .put_string(b"ssh-connection")
        .put_string(if host.is_some() {
            b"publickey-hostbound-v00@openssh.com"
        } else {
            b"publickey"
        })
        .put_u8(1)
        .put_string(b"ssh-ed25519")
        .put_string(&key.public_blob());
    if let Some(host) = host {
        w.put_string(&host.public_blob());
    }
    w.into_bytes()
}

/// A verifiable `session-bind@openssh.com`, as it crosses the mesh.
fn bind_message(host: &TestKey) -> Vec<u8> {
    let mut message = vec![kind::EXTENSION];
    message.extend_from_slice(
        &encode_session_bind(&host.public_blob(), &[8; 32], &host.sign(&[8; 32]), 0).bytes,
    );
    message
}

/// A raw sign request as it crosses the mesh: the type byte and its payload,
/// with NO length prefix.
fn sign_request(key: &TestKey, data: &[u8]) -> Vec<u8> {
    let mut message = vec![kind::SIGN_REQUEST];
    message.extend_from_slice(&encode_sign_request(&key.public_blob(), data, 0).bytes);
    message
}

// ---- P4-12, P4-13, P4-14, P4-15: the open gate ----

/// **P4-12.** A peer the snapshot does not bind is refused `peer_not_member`
/// at open, with a `grant.denied` row carrying the PRESENTING endpoint and no
/// upstream contact.
///
/// The endpoint is what makes the refusal attributable at all: the name did
/// not resolve, so `peer_device_uuid` is empty and the hex endpoint is the
/// only identity the row can carry.
#[tokio::test]
async fn an_unresolvable_peer_is_refused_at_open_with_its_presenting_endpoint() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));

    let verdict = rig.open(endpoint(9)).await;
    assert!(
        matches!(&verdict, AgentOpenVerdict::Refused { reason } if reason == "peer_not_member"),
        "a peer the snapshot does not bind must be refused peer_not_member"
    );
    let denials = rig.denials().await;
    assert_eq!(denials.len(), 1);
    assert_eq!(denials[0].reason, "peer_not_member");
    assert_eq!(denials[0].peer_device_uuid, "", "the name did not resolve");
    assert_eq!(denials[0].presenting_endpoint_id, hex(&endpoint(9)));
    assert!(!denials[0].advisory, "a peer denial is never advisory");
    assert!(
        rig.seen.lock().unwrap().is_empty(),
        "an open-time refusal must never contact the upstream"
    );
}

/// **P4-13.** A requester whose cert has EXPIRED per the request's snapshot is
/// refused `peer_not_member` — the first per-peer expiry check in the tree.
///
/// The transport gate and sweep also judge expiry since `future/0120`'s fix;
/// this per-request check is the tenant's own, on the request's snapshot, so
/// a path attacker who delays the detaching snapshot still cannot outlast the
/// cert.
///
/// The control leg is what makes this a check rather than a coincidence: the
/// SAME peer with an unexpired cert is served.
#[tokio::test]
async fn a_requester_whose_cert_expired_per_the_snapshot_is_refused() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    // Control: the cert in `Rig::new` is valid, and the peer opens.
    assert!(matches!(
        rig.open(endpoint(2)).await,
        AgentOpenVerdict::Accepted(_)
    ));

    *rig.membership.write().unwrap() = lapsed_membership(&rig);

    let verdict = rig.open(endpoint(2)).await;
    assert!(
        matches!(&verdict, AgentOpenVerdict::Refused { reason } if reason == "peer_not_member"),
        "an expired requester cert refuses peer_not_member"
    );
    assert!(rig.seen.lock().unwrap().is_empty());
}

/// The same membership with the PEER's cert re-minted to have lapsed a minute
/// ago. The snapshot still BINDS it — membership has not changed — so only an
/// expiry check can refuse it.
fn lapsed_membership(rig: &Rig) -> AuthorizedSet {
    membership_with_peer_cert(rig, now_unix() - 60)
}

/// The same membership, re-signed as epoch 2 with the PEER's cert ending at
/// `peer_not_after`.
fn membership_with_peer_cert(rig: &Rig, peer_not_after: u64) -> AuthorizedSet {
    let key = proxenos_mesh_cert::CapabilityKey::generate();
    resigned_membership(rig, key.public_bytes().to_vec(), peer_not_after)
}

/// The same membership as epoch 2, with `seat_key` in this seat's capability
/// slot and the PEER's cert ending at `peer_not_after`.
fn resigned_membership(rig: &Rig, seat_key: Vec<u8>, peer_not_after: u64) -> AuthorizedSet {
    let now = now_unix();
    let seat = rig
        .root
        .mint(CertPayload {
            endpoint_id: endpoint(1).to_vec(),
            device_uuid: SEAT.to_owned(),
            chain_depth: 1,
            not_before_unix: now - 7200,
            not_after_unix: now + 3600,
            capability_pubkey: seat_key,
            ..Default::default()
        })
        .unwrap();
    let lapsed = rig
        .root
        .mint(CertPayload {
            endpoint_id: endpoint(2).to_vec(),
            device_uuid: PEER.to_owned(),
            chain_depth: 1,
            not_before_unix: now - 7200,
            not_after_unix: peer_not_after,
            capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                .public_bytes()
                .to_vec(),
            ..Default::default()
        })
        .unwrap();
    // Verified at a time the cert was still live, so the SET installs; the
    // lapse is only visible to a per-request check.
    let set = AuthorizedSet::from_snapshot(
        &rig.root.sign_snapshot(2, &[seat, lapsed], &[]).unwrap(),
        &rig.root.root_public_sec1(),
        now - 120,
        VerifierPolicy::AllowDevSoftware,
    )
    .unwrap();
    assert!(
        set.sole_device_uuid_of(&endpoint(2)).is_some(),
        "the snapshot must still BIND the peer, or this pins membership rather \
         than expiry"
    );
    set
}

/// This seat's own lost capability key ends the retention of every key it
/// served, with the grant still installed and the requester keyed
/// (coordinator-roles part 1). There is no `audit` exception here, as there is
/// for an ssh stream. The same re-signed epoch with the key is the control.
#[tokio::test]
async fn a_seat_that_lost_its_own_key_retains_no_served_key_at_any_posture() {
    for posture in [
        EnforcePosture::Off,
        EnforcePosture::Audit,
        EnforcePosture::On,
    ] {
        let rig = Rig::new(posture).await;
        rig.install(1, rig.binding(&[PEER]));
        let served = Fingerprint::of_blob(&rig.key.public_blob()).to_string();
        let ends = now_unix() + 3600;
        for (set, retained) in [
            (membership_with_peer_cert(&rig, ends), true),
            (resigned_membership(&rig, vec![], ends), false),
        ] {
            assert_eq!(
                rig.handler
                    .retains_key(endpoint(2), &set, &served, now_unix()),
                retained,
                "{posture:?}"
            );
        }
    }
}

/// **P4-13 / ruling 3, the per-REQUEST halves.** A stream accepted while the
/// requester's cert was live is refused `peer_not_member` at its next request
/// once the request's snapshot carries the lapse — with the upstream never
/// contacted — and the sweep's retention says the same, so a lapsed
/// requester's served key keeps nothing up. The open-time pin above cannot see
/// either call site: a request or a retention check that resolved through
/// membership alone would pass it.
#[tokio::test]
async fn a_lapsed_requester_is_refused_per_request_and_retains_nothing() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let key = Fingerprint::of_blob(&rig.key.public_blob()).to_string();
    let mut session = rig.accept(endpoint(2)).await;
    // Control, on the live cert: the request is served and the key retained.
    let served = session
        .request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &Sink::ok(),
        )
        .await;
    assert!(
        matches!(served, AgentOutcome::Reply(_)),
        "{}",
        describe(&served)
    );
    assert!(
        rig.handler
            .retains_key(endpoint(2), &rig.snapshot(), &key, now_unix())
    );
    rig.seen.lock().unwrap().clear();

    // Control for the retention half: the SAME re-signed epoch with a live
    // cert still retains, so only the lapse can be what drops the key.
    let renewed = membership_with_peer_cert(&rig, now_unix() + 3600);
    assert!(
        rig.handler
            .retains_key(endpoint(2), &renewed, &key, now_unix())
    );
    let lapsed = lapsed_membership(&rig);
    let outcome = session
        .request(
            endpoint(2),
            lapsed.clone(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &Sink::ok(),
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::RefusedThenEnd { reason } if reason == "peer_not_member"),
        "a request under a lapsed cert: {}",
        describe(&outcome)
    );
    assert!(
        rig.seen.lock().unwrap().is_empty(),
        "a lapsed requester's request never reaches the upstream"
    );
    let refusal = rig.rows().await.pop().expect("the refusal row");
    assert_eq!(refusal.reason, "peer_not_member");
    assert_eq!(
        refusal.message_type,
        u32::from(kind::SIGN_REQUEST),
        "the row records the refused request's type byte, as its siblings do"
    );
    assert!(
        !rig.handler
            .retains_key(endpoint(2), &lapsed, &key, now_unix()),
        "a lapsed requester's served key retains nothing"
    );

    // The same refusal for an IDENTITIES request records its own type byte
    // (F-54, round 2): the row names what was refused, not a constant.
    let mut fresh = rig.accept(endpoint(2)).await;
    let outcome = fresh
        .request(
            endpoint(2),
            lapsed,
            identities_request().into(),
            &Sink::ok(),
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::RefusedThenEnd { reason } if reason == "peer_not_member"),
        "{}",
        describe(&outcome)
    );
    let refusal = rig.rows().await.pop().expect("the identities refusal row");
    assert_eq!(refusal.reason, "peer_not_member");
    assert_eq!(
        refusal.message_type,
        u32::from(kind::REQUEST_IDENTITIES),
        "an identities request's refusal row records type 11"
    );
}

/// **P4-14.** A resolved peer equal to the LOCAL seat is refused `self_dial`
/// at open, before any verdict, spending nothing.
///
/// Pinned with a grant whose `allow_self_requester` is TRUE, so removing the
/// guard flips the outcome to SERVED rather than to another refusal — the
/// discriminating fixture the PRD asks for.
#[tokio::test]
async fn a_seat_dialing_itself_is_refused_before_any_verdict() {
    let rig = Rig::new(EnforcePosture::On).await;
    let mut binding = rig.binding(&[PEER]);
    binding.allow_self_requester = true;
    rig.install(1, binding);

    let verdict = rig.open(endpoint(1)).await;
    assert!(
        matches!(&verdict, AgentOpenVerdict::Refused { reason } if reason == "self_dial"),
        "a seat dialing itself refuses, though the grant would allow it"
    );
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].reason, "self_dial");
    assert_eq!(rows[0].direction, "served");
    assert_eq!(rows[0].peer_device_uuid, SEAT);
    assert!(
        rig.denials().await.is_empty() && rig.allows().await.is_empty(),
        "self_dial is refused BEFORE any verdict, so the plane wrote nothing"
    );
    assert!(rig.seen.lock().unwrap().is_empty());
}

/// **P4-15, the open half.** Refused `no_matching_grant` iff NO `ssh-signing`
/// record names the requester — and a requester named ONLY by a prompt-marked
/// record still OPENS, because its keys are withheld and its demand must show
/// as `identities_withheld` rather than as a closed door.
#[tokio::test]
async fn the_open_gate_refuses_an_unnamed_requester_and_admits_a_prompt_only_one() {
    let rig = Rig::new(EnforcePosture::On).await;
    // A record naming somebody ELSE.
    rig.install(1, rig.binding(&[OTHER]));
    let verdict = rig.open(endpoint(2)).await;
    assert!(
        matches!(&verdict, AgentOpenVerdict::Refused { reason } if reason == "no_matching_grant"),
        "a member no record names holds no stream open past one frame"
    );

    // The same requester, named by a record a human must approve.
    rig.install_marked(2, rig.binding(&[PEER]), true, None);
    assert!(
        matches!(rig.open(endpoint(2)).await, AgentOpenVerdict::Accepted(_)),
        "a prompt-marked record still NAMES its requester, so the stream opens"
    );
}

/// **gortyn/4.6 review F-37 + F-52.** A requester named ONLY by records whose
/// window has ENDED is refused `grant_expired` — at open and per request —
/// the reason the local door gives for the same lapse, not `no_matching_grant`
/// ("you never had one"). A SCHEDULED record is not an expired one and stays
/// `no_matching_grant`; so does a lapsed record naming somebody else.
#[tokio::test]
async fn a_requester_named_only_by_lapsed_records_is_refused_grant_expired() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let served = session
        .request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &Sink::ok(),
        )
        .await;
    assert!(
        matches!(served, AgentOutcome::Reply(_)),
        "{}",
        describe(&served)
    );
    rig.seen.lock().unwrap().clear();

    // The record lapses under the open stream: the next request is refused.
    rig.install_expired(2, rig.binding(&[PEER]));
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &Sink::ok(),
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::RefusedThenEnd { reason } if reason == "grant_expired"),
        "per request: {}",
        describe(&outcome)
    );
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 2, "the served identities row, then the refusal");
    assert_eq!(rows[1].reason, "grant_expired");
    assert_eq!(rows[1].peer_device_uuid, PEER);
    assert!(
        rig.seen.lock().unwrap().is_empty(),
        "the upstream is never asked"
    );

    // And a fresh open says the same.
    let verdict = rig.open(endpoint(2)).await;
    assert!(
        matches!(&verdict, AgentOpenVerdict::Refused { reason } if reason == "grant_expired"),
        "at open: a requester whose only records lapsed"
    );
    let denials = rig.denials().await;
    assert_eq!(
        denials.last().map(|d| d.reason.as_str()),
        Some("grant_expired")
    );

    // A lapsed record naming somebody ELSE: this requester never had one.
    rig.install_expired(3, rig.binding(&[OTHER]));
    assert!(matches!(
        rig.open(endpoint(2)).await,
        AgentOpenVerdict::Refused { reason } if reason == "no_matching_grant"
    ));

    // A SCHEDULED record naming this requester (F-52): not started is not
    // expired.
    let now = now_unix();
    rig.install_window(4, rig.binding(&[PEER]), now + 3600, now + 7200);
    assert!(matches!(
        rig.open(endpoint(2)).await,
        AgentOpenVerdict::Refused { reason } if reason == "no_matching_grant"
    ));
}

/// The seat's OWN faults refuse under their own reasons, never as
/// `no_matching_grant`: an operator reading the row has to be able to tell
/// "you are not authorized" from "this seat is not set up".
#[tokio::test]
async fn the_seats_own_faults_refuse_the_open_under_their_own_reasons() {
    let rig = Rig::new(EnforcePosture::On).await;
    // No grant set installed at all.
    let verdict = rig.open(endpoint(2)).await;
    assert!(
        matches!(&verdict, AgentOpenVerdict::Refused { reason } if reason == "no_grant_set"),
        "an unarmed seat says so, rather than blaming the requester"
    );
    let denials = rig.denials().await;
    assert_eq!(denials.len(), 1);
    assert_eq!(denials[0].reason, "no_grant_set");
    assert_eq!(denials[0].presenting_endpoint_id, hex(&endpoint(2)));

    // PER REQUEST, the same predicate and the same rule (gortyn/4.6 pin
    // batch, `future/0140`): a stream accepted while the seat was a member,
    // whose request's snapshot no longer binds the SEAT itself, is refused
    // under the seat's own reason — `subject_seat_not_member`, the fault an
    // operator fixes by re-enrolling this seat — never as the requester's
    // `no_matching_grant`, and without contacting the upstream.
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    rig.detach(&[(PEER, 2)]);
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &Sink::ok(),
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::RefusedThenEnd { reason } if reason == "subject_seat_not_member"),
        "per request, the seat's own fault keeps its own reason: {}",
        describe(&outcome)
    );
    assert_eq!(
        rig.rows()
            .await
            .last()
            .map(|row| row.reason.clone())
            .as_deref(),
        Some("subject_seat_not_member")
    );
    // And at open, under the same snapshot.
    assert!(
        matches!(
            rig.open(endpoint(2)).await,
            AgentOpenVerdict::Refused { reason } if reason == "subject_seat_not_member"
        ),
        "at open, the same fault under the same reason"
    );
    assert!(
        rig.seen.lock().unwrap().is_empty(),
        "a seat fault never reaches the upstream"
    );
}

// ---- P4-17, P4-18: the two coverage reads ----

/// **P4-17 + P4-18.** A peer's identities answer is `upstream ∩
/// covered(Peer(x))` at EVERY posture, and a key covered ONLY by a
/// prompt-marked record is WITHHELD from it while a sign for that key still
/// reaches the verdict and is told `prompt_unavailable`.
///
/// The upstream offers TWO keys and the grant covers one, so the answer is
/// neither empty (the local door's `off` behaviour) nor unfiltered (no
/// coverage applied) — the two faults decision 4 names, distinguished.
#[tokio::test]
async fn a_peers_identities_are_filtered_at_every_posture_and_a_prompt_only_key_is_withheld() {
    for posture in [
        EnforcePosture::Off,
        EnforcePosture::Audit,
        EnforcePosture::On,
    ] {
        let rig = Rig::new(posture).await;
        rig.install(1, rig.binding(&[PEER]));
        let mut session = rig.accept(endpoint(2)).await;
        let sink = Sink::ok();

        let outcome = session
            .request(
                endpoint(2),
                rig.snapshot(),
                identities_request().into(),
                &sink,
            )
            .await;
        let AgentOutcome::Reply(message) = outcome else {
            panic!("identities must be served at posture {}", posture.as_str());
        };
        // The mesh wire carries the raw message: type byte then payload, with
        // NO length prefix.
        assert_eq!(message[0], 12, "an identities answer");
        let listed = parse_identities_answer(&message[1..]).unwrap();
        assert_eq!(
            listed.len(),
            1,
            "exactly the covered key at posture {} — neither empty nor \
             unfiltered",
            posture.as_str()
        );
        assert_eq!(listed[0].blob, rig.key.public_blob());
        assert_eq!(
            listed[0].comment,
            Fingerprint::of_blob(&rig.key.public_blob())
                .to_string()
                .as_bytes(),
            "an operator's private key comment never crosses; the fingerprint \
             replaces it"
        );

        let rows = rig.rows().await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].identities_answered, Some(1));
        assert_eq!(rows[0].identities_withheld, Some(1));
        assert_eq!(rows[0].direction, "served");
        assert_eq!(rows[0].peer_device_uuid, PEER);
        assert_eq!(rows[0].request_index, Some(0));
        assert_eq!(
            rows[0].suppressed, None,
            "a SERVED row is never suppressed, so it reports no withheld count"
        );
    }

    // The prompt-marked half: the SAME key, covered only by a record a human
    // must approve.
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install_marked(1, rig.binding(&[PEER]), true, None);
    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();

    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &sink,
        )
        .await;
    let AgentOutcome::Reply(message) = outcome else {
        panic!("identities are still SERVED; the key is what is withheld")
    };
    let listed = parse_identities_answer(&message[1..]).unwrap();
    assert!(
        listed.is_empty(),
        "a key covered only by a prompt-marked record is withheld, so a stock \
         client never asks to sign with it"
    );
    assert_eq!(rig.rows().await[0].identities_withheld, Some(2));

    // And a sign for it REACHES the verdict rather than being refused
    // `key_not_covered` by the core's pre-check — which is the whole reason
    // the two coverage reads are different lists.
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "prompt_unavailable"),
        "the demand must show as prompt_unavailable, not key_not_covered: {}",
        describe(&outcome)
    );
    assert!(
        sink.keys().is_empty(),
        "a refused sign records no key: nothing was served"
    );
}

// ---- gortyn/6.4a, P6-19: the tenant, unchanged ----

/// The P-256 base point, uncompressed: a valid factor key for the one call
/// below that needs an enrolled set (the entry reads only its presence).
const P256_GENERATOR: [u8; 65] = [
    0x04, 0x6b, 0x17, 0xd1, 0xf2, 0xe1, 0x2c, 0x42, 0x47, 0xf8, 0xbc, 0xe6, 0xe5, 0x63, 0xa4, 0x40,
    0xf2, 0x77, 0x03, 0x7d, 0x81, 0x2d, 0xeb, 0x33, 0xa0, 0xf4, 0xa1, 0x39, 0x45, 0xd8, 0x98, 0xc2,
    0x96, 0x4f, 0xe3, 0x42, 0xe2, 0xfe, 0x1a, 0x7f, 0x9b, 0x8e, 0xe7, 0xeb, 0x4a, 0x7c, 0x0f, 0x9e,
    0x16, 0x2b, 0xce, 0x33, 0x57, 0x6b, 0x31, 0x5e, 0xce, 0xcb, 0xb6, 0x40, 0x68, 0x37, 0xbf, 0x51,
    0xf5,
];

/// **P6-19: `retains_key` stays standing-only.** A key that only an
/// ALLOWANCE covers retains nothing for a peer — an approved ask is this
/// seat's own act, never a peer's — and a standing record for the same key
/// then retains it (the control, so the lapse above is the allowance's).
#[tokio::test]
async fn retains_key_stays_standing_only_for_a_key_only_an_allowance_covers() {
    let rig = Rig::new(EnforcePosture::On).await;
    let key = Fingerprint::of_blob(&rig.key.public_blob()).to_string();
    rig.install_marked(1, rig.binding(&[PEER]), true, None);
    assert!(
        !rig.handler
            .retains_key(endpoint(2), &rig.snapshot(), &key, now_unix()),
        "an allowance-only key retains nothing on the tenant"
    );
    rig.install(2, rig.binding(&[PEER]));
    assert!(
        rig.handler
            .retains_key(endpoint(2), &rig.snapshot(), &key, now_unix()),
        "the control: a standing record for the same key retains it"
    );
}

/// **P6-19: a peer never reaches the approval entry.** ONE allowance covering
/// both this seat's own requests and the peer's: the SEAT could ask for it
/// (the approval entry, a factor enrolled, answers `NeedsApproval`), yet the
/// peer still has the key withheld and a sign for it refused
/// `prompt_unavailable`, with nothing reaching the upstream. The tenant
/// consults no factor, whatever this seat has enrolled — decision 2.
#[tokio::test]
async fn an_allowance_the_seat_could_ask_for_still_refuses_the_peer() {
    use proxenos_grants::approval::{
        EnrolledFactor, FactorKind, FactorPolicy, FactorPublicKey, FactorRegistration,
    };
    use proxenos_grants::{SelfSeatSign, SelfSeatVerdict, SignKind};

    let rig = Rig::new(EnforcePosture::On).await;
    let key = Fingerprint::of_blob(&rig.key.public_blob()).to_string();
    let both = SshSigningBindingV1 {
        allow_self_requester: true,
        ..rig.binding(&[PEER])
    };
    rig.install_marked(1, both, true, None);

    let factor = EnrolledFactor {
        kind: FactorKind::MacosSecureEnclave,
        policy: FactorPolicy::BiometryCurrentSet,
        registration: FactorRegistration::SeatEnrolled,
        public_key: FactorPublicKey::from_sec1(&P256_GENERATOR).expect("the base point"),
    };
    assert_eq!(
        rig.plane
            .self_seat_verify(
                &SelfSeatSign {
                    key_fp: &key,
                    kind: SignKind::Sshsig { namespace: "git" },
                },
                &[factor],
                now_unix(),
            )
            .await,
        SelfSeatVerdict::NeedsApproval,
        "the contrast: the seat's own request for this key is askable"
    );

    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &sink,
        )
        .await;
    let AgentOutcome::Reply(message) = outcome else {
        panic!("identities are served; the key is what is withheld")
    };
    assert!(
        parse_identities_answer(&message[1..]).unwrap().is_empty(),
        "the allowance-only key stays withheld from the peer"
    );
    rig.seen.lock().unwrap().clear();
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "prompt_unavailable"),
        "the peer's sign is refused by the verdict, never asked: {}",
        describe(&outcome)
    );
    assert!(
        rig.seen.lock().unwrap().is_empty(),
        "a refused sign never reaches the upstream"
    );
}

// ---- P4-20, P4-21, P4-22, P4-25: the sign path ----

/// **P4-21.** On an ALLOW the key fingerprint is RECORDED with the supervisor
/// BEFORE the upstream is contacted, and the reply is the upstream's.
#[tokio::test]
async fn an_allowed_sign_records_its_key_before_the_upstream_and_relays_the_signature() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();

    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    let AgentOutcome::Reply(message) = outcome else {
        panic!("a covered sign must be served: {}", describe(&outcome))
    };
    assert_eq!(message[0], 14, "a sign response");
    assert_eq!(
        sink.keys(),
        vec![Fingerprint::of_blob(&rig.key.public_blob()).to_string()],
        "the served key is reported exactly once, by fingerprint"
    );
    assert_eq!(*rig.seen.lock().unwrap(), vec![13u8]);

    let rows = rig.rows().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, "served");
    assert_eq!(rows[0].sign_kind, "sshsig");
    assert_eq!(rows[0].namespace, "git");
    assert_eq!(rows[0].peer_device_uuid, PEER);
    assert_eq!(rows[0].request_index, Some(0));
    // The attested slot, recorded scoped by the row's own peer and never as
    // authority.
    assert_eq!(
        rows[0].peer_attested_sandbox_id,
        "00000000-0000-4000-8000-00000005b0c5"
    );
    assert_eq!(rows[0].peer_attested_recipe_content_hash, "a".repeat(64));
    assert_eq!(rig.allows().await.len(), 1);
}

/// A peer's key coverage is ENFORCED at every posture (decision 4), so every
/// peer sign row records that the check ran — `key_covered` present — even
/// at `off`, where the local door rightly records it absent. The seat's
/// posture is not the answer for a peer: a row saying "no coverage check
/// ran" of a check that did is a false chain row.
#[tokio::test]
async fn a_peer_sign_row_records_its_coverage_at_every_posture() {
    for posture in [
        EnforcePosture::Off,
        EnforcePosture::Audit,
        EnforcePosture::On,
    ] {
        let rig = Rig::new(posture).await;
        rig.install(1, rig.binding(&[PEER]));
        let mut session = rig.accept(endpoint(2)).await;
        let sink = Sink::ok();
        for (key, namespace) in [
            (&rig.key, "git"),
            (&rig.other, "git"),
            (&rig.key, "not-git"),
        ] {
            session
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    sign_request(key, &sshsig(namespace)).into(),
                    &sink,
                )
                .await;
        }
        let rows = rig.rows().await;
        let seen: Vec<(&str, &str, Option<bool>)> = rows
            .iter()
            .map(|r| (r.outcome.as_str(), r.reason.as_str(), r.key_covered))
            .collect();
        assert_eq!(
            seen,
            vec![
                ("served", "", Some(true)),
                ("refused", "key_not_covered", Some(false)),
                ("refused", "no_matching_grant", Some(true)),
            ],
            "posture {}",
            posture.as_str()
        );
    }
}

/// **P4-21, the two refusals.** A key record that is not acknowledged ends the
/// stream and the upstream is NEVER contacted; and as a cancellation it leaves
/// no `agent.request` row, while the spend and its `grant.allowed` stand.
#[tokio::test]
async fn an_unacknowledged_key_record_ends_the_stream_before_any_upstream_contact() {
    for error in [
        AgentKeySinkError::ConnectionGone,
        AgentKeySinkError::SupervisorGone,
    ] {
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        let mut session = rig.accept(endpoint(2)).await;
        let sink = Sink::failing(error);

        let outcome = session
            .request(
                endpoint(2),
                rig.snapshot(),
                sign_request(&rig.key, &sshsig("git")).into(),
                &sink,
            )
            .await;
        assert!(
            matches!(outcome, AgentOutcome::End),
            "{error:?} ends the stream with no frame"
        );
        assert!(
            rig.seen.lock().unwrap().is_empty(),
            "{error:?} must NEVER reach the upstream"
        );
        assert!(
            rig.rows().await.is_empty(),
            "a cancellation writes no terminal request row ({error:?})"
        );
        assert_eq!(
            rig.allows().await.len(),
            1,
            "the spend and its grant.allowed stand ({error:?})"
        );
    }
}

/// **P4-20.** Every refusal the key-holding seat makes crosses as
/// `refused{reason}`; the core's FAILURE reply is discarded, so a `reply`
/// carrying the FAILURE byte can only ever be the upstream's own answer.
#[tokio::test]
async fn a_refusal_crosses_typed_and_never_as_a_failure_reply() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();

    // A key no record covers: the core's own pre-check refuses it.
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.other, &sshsig("git")).into(),
            &sink,
        )
        .await;
    match outcome {
        AgentOutcome::Refused { reason } => assert_eq!(reason, "key_not_covered"),
        other => panic!(
            "a refusal must cross typed, not as a reply: {}",
            describe(&other)
        ),
    }
    assert!(rig.seen.lock().unwrap().is_empty());

    // A covered key with a namespace the record does not cover: the VERDICT
    // refuses, and the pair is one budgeted event.
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("not-git")).into(),
            &sink,
        )
        .await;
    match outcome {
        AgentOutcome::Refused { reason } => assert_eq!(reason, "no_matching_grant"),
        other => panic!("a verdict refusal crosses typed: {}", describe(&other)),
    }
    assert!(
        rig.seen.lock().unwrap().is_empty(),
        "a refused sign never reaches the upstream"
    );
    let denials = rig.denials().await;
    assert_eq!(denials.len(), 1, "the verdict's half of the pair");
    assert_eq!(denials[0].presenting_endpoint_id, hex(&endpoint(2)));
    assert_eq!(denials[0].suppressed, Some(0));
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 2, "the tenant's half of each refusal");
    assert_eq!(rows[1].reason, "no_matching_grant");
    assert_eq!(rows[1].suppressed, Some(0));
}

/// **P4-22.** Each stream has its OWN upstream agent connection: two
/// concurrent sessions never share one, and OpenSSH's per-connection bind
/// state is what makes that load-bearing rather than tidy.
#[tokio::test]
async fn two_streams_never_share_an_upstream_connection() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut a = rig.accept(endpoint(2)).await;
    let mut b = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();

    let (first, second) = tokio::join!(
        a.request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink
        ),
        b.request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink
        ),
    );
    assert!(matches!(first, AgentOutcome::Reply(_)));
    assert!(matches!(second, AgentOutcome::Reply(_)));
    assert_eq!(
        *rig.upstream_connections.lock().unwrap(),
        vec![vec![kind::SIGN_REQUEST]; 2],
        "each stream must actually dial a different upstream socket"
    );
    a.ended(AgentStreamEnd::Fin, 1).await;
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if rig.upstream_closed.lock().unwrap().len() == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("ending one stream must close exactly its upstream socket");
    let still_live = b
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(matches!(still_live, AgentOutcome::Reply(_)));
    {
        let sockets = rig.upstream_connections.lock().unwrap();
        let closed = rig.upstream_closed.lock().unwrap();
        assert_eq!(
            sockets.len(),
            2,
            "the surviving stream must reuse its own socket"
        );
        assert_eq!(sockets[closed[0]].len(), 1);
        assert_eq!(sockets[1 - closed[0]].len(), 2);
    }
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 3);
    assert_ne!(
        rows[0].connection_id, rows[1].connection_id,
        "each stream is its own connection on the chain"
    );
    assert_eq!(rows[2].request_index, Some(1));
    assert_eq!(rows[0].request_index, Some(0));
    assert_eq!(
        rows[1].request_index,
        Some(0),
        "the index counts per STREAM, so a second stream starts at zero again"
    );
}

// ---- P4-11, P4-15: resolution and the naming gate, PER REQUEST ----

/// **P4-11.** A set installed between two requests on ONE stream changes the
/// second's resolution and verdict — which is only true because the session
/// holds no resolved requester.
///
/// The splice this discriminates is "cache the uuid at open": with a cached
/// uuid the second request would still be judged as the peer it was at open,
/// and the re-binding below would be invisible.
#[tokio::test]
async fn a_set_installed_between_two_requests_changes_the_seconds_verdict() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();

    let first = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(first, AgentOutcome::Reply(_)),
        "the first request is served under the set that was installed"
    );

    // The SAME endpoint, re-bound to a different device uuid by a newer
    // snapshot. Nothing about the stream changed; only the set did.
    rig.detach(&[(SEAT, 1), (OTHER, 2)]);
    let second = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&second, AgentOutcome::RefusedThenEnd { reason } if reason == "no_matching_grant"),
        "the second request resolves to the NEW uuid, which no record names: {}",
        describe(&second)
    );
    assert_eq!(
        *rig.seen.lock().unwrap(),
        vec![13u8],
        "only the first request ever reached the upstream"
    );
    let rows = rig.rows().await;
    assert_eq!(rows[1].peer_device_uuid, OTHER, "resolved afresh");
}

/// **P4-11, "no wire field influences it"** (gortyn/4.6 pin batch,
/// `future/0140`). The requester is resolved from the TLS-verified connection
/// and the request's snapshot ONLY. The open frame's `correlation_id` is the
/// dialer's assertion, and every other pin sends the same one; here it is a
/// canonical uuid that is ANOTHER MEMBER's device uuid — the value a
/// resolution keyed on it would most plausibly accept, because it resolves.
///
/// Both directions, so neither a lenient nor a strict misreading passes: a
/// record naming only the CONNECTION's requester serves it — an identities
/// request and a sign — whatever the correlation id names; a record naming
/// only the device the correlation id names refuses it, per request and at
/// open. The attested slot is P4-30's twins.
#[tokio::test]
async fn the_correlation_id_never_resolves_the_requester() {
    let rig = Rig::with_members(
        EnforcePosture::On,
        &[(SEAT, 1), (PEER, 2), (OTHER, 3)],
        false,
    )
    .await;
    rig.install(1, rig.binding(&[PEER]));
    let claims_other = AgentOpen {
        correlation_id: OTHER.into(),
        ..open_frame()
    };
    let AgentOpenVerdict::Accepted(mut session) = rig
        .handler
        .open(endpoint(2), rig.snapshot(), claims_other.clone())
        .await
    else {
        panic!("the connection's requester is named, whatever the correlation id says");
    };
    let sink = Sink::ok();

    let listed = session
        .request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &sink,
        )
        .await;
    assert!(
        matches!(listed, AgentOutcome::Reply(_)),
        "identities for the CONNECTION's requester, though the correlation id \
         names another member: {}",
        describe(&listed)
    );
    let signed = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(signed, AgentOutcome::Reply(_)),
        "a covered sign for the connection's requester: {}",
        describe(&signed)
    );
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert_eq!(
            row.peer_device_uuid, PEER,
            "resolved from the connection, never from the correlation id"
        );
        assert_eq!(
            row.correlation_id, OTHER,
            "the correlation id is RECORDED verbatim, as the audit-only field it is"
        );
    }
    assert_eq!(rig.allows().await[0].peer_device_uuid, PEER);

    // The other direction: only the device the correlation id names is named.
    rig.install(2, rig.binding(&[OTHER]));
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::RefusedThenEnd { reason } if reason == "no_matching_grant"),
        "per request: the correlation id naming a named device authorizes nothing: {}",
        describe(&outcome)
    );
    assert!(
        matches!(
            rig.handler.open(endpoint(2), rig.snapshot(), claims_other).await,
            AgentOpenVerdict::Refused { reason } if reason == "no_matching_grant"
        ),
        "and at open"
    );
    assert_eq!(
        *rig.seen.lock().unwrap(),
        vec![kind::REQUEST_IDENTITIES, kind::SIGN_REQUEST],
        "only the two served requests ever reached the upstream"
    );
}

/// **P4-15, the per-request half.** On an open stream whose requester no
/// record names any longer, the next request — an IDENTITIES request
/// included — is answered `RefusedThenEnd{no_matching_grant}` and the stream
/// ends.
///
/// The identities leg is the one that matters: an identities-only stream
/// records no key, so the sweep's key-record rule has nothing to act on and
/// would serve it, empty, until detach. Splice: skip the per-request gate, and
/// this stream is served an empty answer after the omission instead of being
/// cut.
#[tokio::test]
async fn omission_cuts_an_identities_only_stream_at_its_next_request() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();

    let served = session
        .request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &sink,
        )
        .await;
    assert!(matches!(served, AgentOutcome::Reply(_)));

    // Omission: a newer set with no records at all. No key was ever recorded
    // on this stream, so nothing but the naming gate can cut it.
    rig.omit(2);
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::RefusedThenEnd { reason } if reason == "no_matching_grant"),
        "omission cuts the stream at its next request, whatever that request \
         is: {}",
        describe(&outcome)
    );
    assert_eq!(
        *rig.seen.lock().unwrap(),
        vec![11u8],
        "the cut request never reached the upstream"
    );
}

// ---- P4-19: the sole authority parser ----

/// **P4-19.** The key-holding seat runs its OWN broker connection state per
/// stream and judges every request through it.
///
/// Two halves, and the pair is the claim. A session-bind + classic-`publickey`
/// flow — the git front-end case — is SERVED under a destination-bound record
/// whose `allow_unbound_destination` is false, which is only possible because
/// the bind CROSSED and this seat proved the destination itself. And a sign
/// whose session id disagrees with the bound one refuses
/// `bind_session_mismatch` HERE, whatever the dialer did.
#[tokio::test]
async fn the_seat_proves_the_destination_itself_and_catches_a_session_mismatch() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();

    // The bind crosses as a raw extension message and this seat verifies it.
    let bind = bind_message(&rig.host);
    let outcome = session
        .request(endpoint(2), rig.snapshot(), bind.into(), &sink)
        .await;
    assert!(
        matches!(outcome, AgentOutcome::Reply(_)),
        "a verifiable bind is served: {}",
        describe(&outcome)
    );

    // Now a classic `publickey` userauth against the BOUND destination. The
    // record has `allow_unbound_destination: false`, so this can only be
    // served if the seat proved the destination from its own bind state.
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &userauth(&rig.key, None, "git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(outcome, AgentOutcome::Reply(_)),
        "the git front-end flow must be served under a destination-bound \
         record: {}",
        describe(&outcome)
    );
    let rows = rig.rows().await;
    let signed = rows.last().unwrap();
    assert_eq!(signed.bound_by, "session_bind");
    assert_eq!(
        signed.destination_fingerprint,
        Fingerprint::of_blob(&rig.host.public_blob()).to_string()
    );
    assert_eq!(signed.bind_attempt, "verified");

    // A blob whose session id differs from the bound one refuses HERE.
    let mut other_session = userauth(&rig.key, None, "git");
    other_session[..4].copy_from_slice(&[0, 0, 0, 32]);
    other_session[4..36].copy_from_slice(&[9u8; 32]);
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &other_session).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "bind_session_mismatch"),
        "the seat catches a session mismatch whatever the dialer did: {}",
        describe(&outcome)
    );
}

/// Connection state is never shared across streams: a bind on one stream does
/// not prove a destination on another. Without this, one sandbox's verified
/// bind would authorize another's unbound request.
#[tokio::test]
async fn one_streams_bind_does_not_prove_another_streams_destination() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let sink = Sink::ok();
    let mut bound = rig.accept(endpoint(2)).await;
    let mut unbound = rig.accept(endpoint(2)).await;

    assert!(matches!(
        bound
            .request(
                endpoint(2),
                rig.snapshot(),
                bind_message(&rig.host).into(),
                &sink
            )
            .await,
        AgentOutcome::Reply(_)
    ));

    let outcome = unbound
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &userauth(&rig.key, None, "git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "no_matching_grant"),
        "the other stream proved nothing, so its request is UNBOUND and the \
         record does not cover it: {}",
        describe(&outcome)
    );
}

/// **P4-19, the unverifiable bind** (gortyn/4.6 pin batch, `future/0140`). A
/// `session-bind@openssh.com` whose signature does not verify under the host
/// key it names is refused AT THIS SEAT, typed, with ZERO upstream contact —
/// the seat's own parse judges it, so neither the dialer's nor the upstream
/// agent's opinion of the bind is ever asked — and it proves nothing: the
/// classic `publickey` userauth after it is judged UNBOUND, which the
/// destination-bound record refuses.
#[tokio::test]
async fn an_unverifiable_bind_is_refused_here_with_zero_upstream_contact() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();

    // The host key the bind NAMES, a signature by a DIFFERENT key.
    let mut unverifiable = vec![kind::EXTENSION];
    unverifiable.extend_from_slice(
        &encode_session_bind(
            &rig.host.public_blob(),
            &[8; 32],
            &rig.other.sign(&[8; 32]),
            0,
        )
        .bytes,
    );
    let outcome = session
        .request(endpoint(2), rig.snapshot(), unverifiable.into(), &sink)
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "bind_signature_invalid"),
        "an unverifiable bind is refused typed at this seat: {}",
        describe(&outcome)
    );
    assert!(
        rig.seen.lock().unwrap().is_empty(),
        "the bind is judged HERE: the upstream agent is never contacted for it"
    );
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].bind_attempt, "refused");

    // It proved nothing: the git front-end userauth that a VERIFIED bind
    // makes servable (the sibling pin) is unbound here, and refused.
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &userauth(&rig.key, None, "git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "no_matching_grant"),
        "an unverified bind proves no destination: {}",
        describe(&outcome)
    );
    assert!(
        rig.seen.lock().unwrap().is_empty(),
        "and nothing on this stream ever reached the upstream"
    );
}

// ---- P4-23: retention ----

/// **P4-23.** Retention answers from `covered_signing_keys(Peer(x))`: it never
/// spends, it has no advisory collapse, and an unresolvable peer retains
/// nothing.
#[tokio::test]
async fn retention_never_spends_has_no_advisory_collapse_and_fails_closed() {
    let served =
        Fingerprint::of_blob(&TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]).public_blob())
            .to_string();

    for posture in [
        EnforcePosture::Off,
        EnforcePosture::Audit,
        EnforcePosture::On,
    ] {
        let rig = Rig::new(posture).await;
        // A count-of-1 record, EXHAUSTED by a real signature.
        rig.install_marked(1, rig.binding(&[PEER]), false, Some(1));
        let mut session = rig.accept(endpoint(2)).await;
        let sink = Sink::ok();
        assert!(matches!(
            session
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    sign_request(&rig.key, &sshsig("git")).into(),
                    &sink
                )
                .await,
            AgentOutcome::Reply(_)
        ));

        assert!(
            rig.handler
                .retains_key(endpoint(2), &rig.snapshot(), &served, now_unix()),
            "an exhausted budget is not a withdrawal of authorization \
             (posture {})",
            posture.as_str()
        );
        // The spend is real: a second sign is refused. So the retention
        // answer above is not "the budget was never touched".
        assert!(
            matches!(
                session
                    .request(
                        endpoint(2),
                        rig.snapshot(),
                        sign_request(&rig.key, &sshsig("git")).into(),
                        &sink
                    )
                    .await,
                AgentOutcome::Refused { .. }
            ),
            "the count-of-1 record really was exhausted (posture {})",
            posture.as_str()
        );
        assert!(
            rig.handler
                .retains_key(endpoint(2), &rig.snapshot(), &served, now_unix()),
            "and retention STILL keeps it (posture {})",
            posture.as_str()
        );

        // Omission withdraws coverage, and retention says so at every
        // posture — there is no advisory keep.
        rig.omit(2);
        assert!(
            !rig.handler
                .retains_key(endpoint(2), &rig.snapshot(), &served, now_unix()),
            "coverage loss closes the connection at posture {}",
            posture.as_str()
        );
    }

    // An unresolvable peer retains nothing.
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    assert!(
        !rig.handler
            .retains_key(endpoint(9), &rig.snapshot(), &served, now_unix()),
        "a peer the snapshot does not bind retains nothing"
    );
}

// ---- P4-27: the refusal-row budget, end to end through the handler ----

/// The refusal window this run falls in.
///
/// The budget keys on the WALL CLOCK deliberately — a restart must land in the
/// same bucket rather than hand a flooder a fresh one — so a flood that
/// straddles a window boundary sees a refill and its row count is not the
/// bound. Each flood below runs in milliseconds, so a straddle is rare; the
/// tests retry a few times and fail loudly if every attempt straddled, which
/// would be the instrument rather than the property.
fn window() -> u64 {
    now_unix() / AGENT_REFUSAL_WINDOW_SECS
}

/// Retry `attempt` until one of them ran inside a single window.
async fn within_one_window<F, Fut>(attempt: F)
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..4 {
        if attempt().await {
            return;
        }
    }
    panic!(
        "four consecutive floods straddled a {AGENT_REFUSAL_WINDOW_SECS}s refusal \
         window: the instrument is broken, not the property"
    );
}

/// **P4-27.** A flood of refusals from one peer puts at most the budget's
/// EVENTS on the chain per (peer, reason), the pair stays atomic, and a
/// different reason from the same peer draws on its own bucket.
///
/// Three claims in one flood, because they are one mechanism:
///
/// 1. `no_matching_grant` is a PAIR — the verdict's `grant.denied` and the
///    tenant's `agent.request` — and the two counts must be EQUAL. A budget
///    that debited the halves separately, or that let the verdict write while
///    the tenant row was withheld, would put half a denial on an append-only
///    chain; the equality is what makes that unrepresentable here rather than
///    merely unwritten.
/// 2. The bound is per REASON: `key_not_covered` gets its own full budget
///    after `no_matching_grant` is exhausted. A single per-peer counter would
///    show the second reason starved by the first.
/// 3. Every refusal still CROSSES, budget or no budget. The budget bounds the
///    durable row, never the answer the requester gets — a peer that stopped
///    being refused once its rows stopped would be a far worse bug than the
///    chain growth this bounds.
#[tokio::test]
async fn a_refusal_flood_is_bounded_per_peer_and_reason_and_the_pair_stays_atomic() {
    within_one_window(|| async {
        let budget = AGENT_REFUSAL_EVENTS_PER_WINDOW as usize;
        let over = budget + 3;
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        let mut session = rig.accept(endpoint(2)).await;
        let sink = Sink::ok();
        let start = window();

        // A covered key in a namespace no record covers: the VERDICT refuses,
        // so each refusal is a pair.
        for _ in 0..over {
            let outcome = session
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    sign_request(&rig.key, &sshsig("not-git")).into(),
                    &sink,
                )
                .await;
            assert!(
                matches!(&outcome, AgentOutcome::Refused { reason } if reason == "no_matching_grant"),
                "the refusal crosses on every request, budgeted or not: {}",
                describe(&outcome)
            );
        }
        // A key NO record covers: the core's own pre-check refuses, a single
        // row under a different reason.
        for _ in 0..over {
            let outcome = session
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    sign_request(&rig.other, &sshsig("git")).into(),
                    &sink,
                )
                .await;
            assert!(
                matches!(&outcome, AgentOutcome::Refused { reason } if reason == "key_not_covered"),
                "{}",
                describe(&outcome)
            );
        }
        if window() != start {
            return false;
        }

        let rows = rig.rows().await;
        let paired: Vec<_> = rows
            .iter()
            .filter(|r| r.reason == "no_matching_grant")
            .collect();
        let alone: Vec<_> = rows
            .iter()
            .filter(|r| r.reason == "key_not_covered")
            .collect();
        let denials = rig.denials().await;
        assert_eq!(
            paired.len(),
            budget,
            "{over} verdict refusals, {budget} rows: the bucket's budget in EVENTS"
        );
        assert_eq!(
            denials.len(),
            budget,
            "the verdict's half of the pair is bounded by the SAME events"
        );
        assert_eq!(
            paired.len(),
            denials.len(),
            "the pair is written or withheld TOGETHER; half a denial is never on the chain"
        );
        assert_eq!(
            alone.len(),
            budget,
            "a different reason draws on its OWN bucket rather than the peer's remainder"
        );
        assert!(
            rows.iter().all(|r| r.suppressed == Some(0)),
            "nothing rolls up inside one window: every withheld event is still owed"
        );
        assert!(
            rig.seen.lock().unwrap().is_empty(),
            "not one of these refusals reached the upstream"
        );
        true
    })
    .await;
}

/// **P4-27.** The bucket is keyed on the PEER: one member's flood cannot
/// starve another member's first refusal row.
///
/// The splice this discriminates is a peer-blind key — a budget keyed on the
/// reason alone. Under it `OTHER`'s single refusal below is withheld, and a
/// hostile member could silence every other member's refusals on the chain,
/// which is the more interesting attack than growing it.
#[tokio::test]
async fn one_peers_flood_does_not_consume_another_peers_budget() {
    within_one_window(|| async {
        let over = AGENT_REFUSAL_EVENTS_PER_WINDOW as usize + 3;
        let rig = Rig::with_members(
            EnforcePosture::On,
            &[(SEAT, 1), (PEER, 2), (OTHER, 3)],
            false,
        )
        .await;
        rig.install(1, rig.binding(&[PEER, OTHER]));
        let mut flooder = rig.accept(endpoint(2)).await;
        let mut quiet = rig.accept(endpoint(3)).await;
        let sink = Sink::ok();
        let start = window();

        for _ in 0..over {
            let _ = flooder
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    sign_request(&rig.key, &sshsig("not-git")).into(),
                    &sink,
                )
                .await;
        }
        let outcome = quiet
            .request(
                endpoint(3),
                rig.snapshot(),
                sign_request(&rig.key, &sshsig("not-git")).into(),
                &sink,
            )
            .await;
        assert!(
            matches!(&outcome, AgentOutcome::Refused { reason } if reason == "no_matching_grant"),
            "{}",
            describe(&outcome)
        );
        if window() != start {
            return false;
        }

        let rows = rig.rows().await;
        assert_eq!(
            rows.iter().filter(|r| r.peer_device_uuid == OTHER).count(),
            1,
            "the quiet peer's first refusal earns its row whatever the flooder spent"
        );
        assert_eq!(
            rows.iter().filter(|r| r.peer_device_uuid == PEER).count(),
            AGENT_REFUSAL_EVENTS_PER_WINDOW as usize,
            "and the flooder is still held to its own bucket"
        );
        true
    })
    .await;
}

/// **P4-27.** A SERVED row is never budgeted and never reports suppression,
/// however many refusals the same peer has already had withheld.
///
/// The named requester's unbudgeted append path, asserted rather than left
/// implicit: it is the stated concession of decision 8, not an oversight, and
/// a future reader who "fixes" it by budgeting served rows will fail here and
/// read why.
#[tokio::test]
async fn a_served_row_is_never_budgeted_after_the_peers_refusals_are_exhausted() {
    within_one_window(|| async {
        let over = AGENT_REFUSAL_EVENTS_PER_WINDOW as usize + 3;
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        let mut session = rig.accept(endpoint(2)).await;
        let sink = Sink::ok();
        let start = window();

        for _ in 0..over {
            let _ = session
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    sign_request(&rig.key, &sshsig("not-git")).into(),
                    &sink,
                )
                .await;
        }
        // The same peer, same window, past its budget — and these are SERVED.
        for _ in 0..3 {
            let outcome = session
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    identities_request().into(),
                    &sink,
                )
                .await;
            assert!(
                matches!(outcome, AgentOutcome::Reply(_)),
                "{}",
                describe(&outcome)
            );
        }
        if window() != start {
            return false;
        }

        let rows = rig.rows().await;
        let served: Vec<_> = rows.iter().filter(|r| r.outcome == "served").collect();
        assert_eq!(served.len(), 3, "every served row reaches the chain");
        assert!(
            served.iter().all(|r| r.suppressed.is_none()),
            "a served row reports no suppression: no budget ran for it, and \
             `Some(0)` would claim one did"
        );
        true
    })
    .await;
}

/// **P4-27, the open gate.** An open-time refusal writes exactly ONE row —
/// never the pair a verdict denial writes — and is budgeted the same way.
#[tokio::test]
async fn an_open_time_refusal_writes_one_budgeted_row_and_never_a_pair() {
    within_one_window(|| async {
        let over = AGENT_REFUSAL_EVENTS_PER_WINDOW as usize + 3;
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        let start = window();

        for _ in 0..over {
            match rig.open(endpoint(9)).await {
                AgentOpenVerdict::Refused { reason } => assert_eq!(reason, "peer_not_member"),
                AgentOpenVerdict::Accepted(_) => panic!("a non-member must not open a stream"),
            }
        }
        if window() != start {
            return false;
        }

        assert_eq!(
            rig.denials().await.len(),
            AGENT_REFUSAL_EVENTS_PER_WINDOW as usize,
            "the open gate's refusal is budgeted too"
        );
        assert!(
            rig.rows().await.is_empty(),
            "an open-time refusal is ONE row: no stream exists to write a \
             request row for"
        );
        true
    })
    .await;
}

/// **P4-27, the `suppressed` count** (gortyn/4.6 pin batch, `future/0140`).
/// The next WRITTEN event of a (peer, reason) bucket carries the count of
/// events its bucket withheld — on the row, through each of this seat's three
/// budgeted writers: a pre-core refusal (`refuse`), a verdict denial's pair
/// (both halves), and an open-time `grant.denied`.
///
/// Every other handler-level budget pin runs inside ONE window, where the
/// tally is always zero, so they assert `Some(0)`; the budget's own table test
/// pins the roll-up in `RefusalBudget` but not that a writer carries it onto
/// its row. The tally is seeded here in an OLD window of the handler's own
/// budget (the wall clock keys it, so no real refusal can be moved there): the
/// next refusal lands in a newer window, refills, and must report it.
#[tokio::test]
async fn a_withheld_tally_rides_the_next_written_row_of_each_writer() {
    let rig = Rig::with_members(
        EnforcePosture::On,
        &[(SEAT, 1), (PEER, 2), (OTHER, 3)],
        false,
    )
    .await;
    rig.install(1, rig.binding(&[PEER, OTHER]));
    let budget = rig.handler.inner.budget.clone();
    // `withheld` events past a full bucket, at unix time 0 — window 0.
    let seed = |peer: MeshId, reason: &'static str, withheld: u32| {
        for t in 0..AGENT_REFUSAL_EVENTS_PER_WINDOW + withheld {
            let _ = budget.admit(peer, reason, u64::from(t));
        }
    };
    seed(endpoint(2), "no_matching_grant", 1);
    seed(endpoint(3), "no_matching_grant", 2);
    seed(endpoint(9), "peer_not_member", 3);
    let sink = Sink::ok();

    // The verdict's pair, for OTHER: a covered key outside its namespace.
    let mut other = rig.accept(endpoint(3)).await;
    let outcome = other
        .request(
            endpoint(3),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("not-git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "no_matching_grant"),
        "{}",
        describe(&outcome)
    );
    let denials = rig.denials().await;
    assert_eq!(denials.len(), 1);
    assert_eq!(
        denials[0].suppressed,
        Some(2),
        "the verdict's grant.denied carries its bucket's withheld count"
    );
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].suppressed,
        Some(2),
        "and so does the pair's agent.request half"
    );

    // A pre-core refusal, for PEER: the per-request naming gate after the
    // requester stops being named.
    let mut peer = rig.accept(endpoint(2)).await;
    rig.install(2, rig.binding(&[OTHER]));
    let outcome = peer
        .request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::RefusedThenEnd { reason } if reason == "no_matching_grant"),
        "{}",
        describe(&outcome)
    );
    let row = rig.rows().await.pop().expect("the pre-core refusal's row");
    assert_eq!(row.peer_device_uuid, PEER);
    assert_eq!(
        row.suppressed,
        Some(1),
        "a pre-core refusal's row carries its bucket's withheld count"
    );

    // An open-time refusal, for an endpoint the snapshot does not bind.
    assert!(matches!(
        rig.open(endpoint(9)).await,
        AgentOpenVerdict::Refused { reason } if reason == "peer_not_member"
    ));
    let denial = rig
        .denials()
        .await
        .pop()
        .expect("the open-time grant.denied");
    assert_eq!(denial.presenting_endpoint_id, hex(&endpoint(9)));
    assert_eq!(
        denial.suppressed,
        Some(3),
        "an open-time grant.denied carries its bucket's withheld count"
    );
}

/// **P4-27, never suppressed.** A request whose verdict ALLOWED writes its
/// terminal row however many the same peer has had before it — even when that
/// row is a REFUSAL, because the upstream then failed.
///
/// The allow has already put a `grant.allowed` on the chain, unbudgeted, and
/// on a counted record it has consumed a use. Withholding the row that says
/// what became of it saves nothing and leaves a spend the chain cannot
/// explain — and makes "withheld" indistinguishable from "cancelled
/// mid-forward", which writes no row by contract.
///
/// The upstream here is ABSENT, which is the one upstream failure a rig can
/// force without an upstream that misbehaves; `upstream_failed` takes the
/// same arm.
#[tokio::test]
async fn an_allowed_requests_row_is_never_budgeted_when_the_upstream_fails() {
    within_one_window(|| async {
        let over = AGENT_REFUSAL_EVENTS_PER_WINDOW as usize + 3;
        let mut rig = Rig::new(EnforcePosture::On).await;
        rig.install_marked(1, rig.binding(&[PEER]), false, Some(64));
        rig.unserve_upstream();
        let AgentOpenVerdict::Accepted(mut session) = rig
            .handler
            .open(endpoint(2), rig.snapshot(), open_frame())
            .await
        else {
            panic!("a named requester opens");
        };
        let sink = Sink::ok();
        let start = window();

        for _ in 0..over {
            let outcome = session
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    sign_request(&rig.key, &sshsig("git")).into(),
                    &sink,
                )
                .await;
            assert!(
                matches!(&outcome, AgentOutcome::Refused { reason } if reason == "upstream_unavailable"),
                "{}",
                describe(&outcome)
            );
        }
        if window() != start {
            return false;
        }

        let allows = rig.allows().await;
        assert_eq!(allows.len(), over, "every request was ALLOWED");
        assert!(
            allows.iter().all(|row| row.counted),
            "and every allow spent a counted use"
        );
        let rows = rig.rows().await;
        assert_eq!(
            rows.len(),
            over,
            "a spend is durable state the chain must explain: every allowed \
             request keeps its terminal row, past the peer's refusal budget"
        );
        assert!(
            rows.iter()
                .all(|r| r.reason == "upstream_unavailable" && !r.grant_id.is_empty()),
            "each row names the grant its request spent"
        );
        assert!(
            rows.iter().all(|r| r.suppressed.is_none()),
            "no budget ran for these rows, and `Some(0)` would claim one did"
        );
        true
    })
    .await;
}

/// **P4-27, the event unit under cancellation.** A refusal the seat makes
/// BEFORE the core sees the request keeps its row when the request is
/// cancelled the moment after it debited.
///
/// The mesh layer drops `request()` on a FIN, a reset or a second frame, and a
/// requester controls all three: request and FIN in one flight is enough. The
/// chain's `append` rolls back when its future is dropped, so a row awaited
/// INLINE is a row the refused party can delete — after the budget was debited
/// and the withheld tally taken, which leaves an event that was neither
/// written nor withheld. `record_request` already writes detached for exactly
/// this reason; this pins the same for the pre-core refusals.
///
/// Polled ONCE and dropped, which is what the mesh layer's `select!` does when
/// the inbound read is ready too. The `Pending` assertion is the instrument
/// check: a request that finished inside one poll would make the row's
/// survival prove nothing.
#[tokio::test]
async fn a_pre_core_refusal_row_survives_the_requests_cancellation() {
    use std::future::Future as _;

    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    // Omitted after the open: the next request is refused `no_matching_grant`
    // by the per-request naming gate, before the core.
    rig.omit(2);
    let sink = Sink::ok();
    {
        let mut request = std::pin::pin!(session.request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &sink,
        ));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(
            request.as_mut().poll(&mut cx).is_pending(),
            "instrument: the refusal's row must still be in flight when the \
             request is dropped"
        );
    }

    let landed = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let rows = rig.rows().await;
            if !rows.is_empty() {
                break rows;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect(
        "the refusal debited its bucket, so its row must reach the chain \
         although the request that produced it was cancelled",
    );
    assert_eq!(landed.len(), 1);
    assert_eq!(landed[0].reason, "no_matching_grant");
    assert_eq!(landed[0].peer_device_uuid, PEER);
    assert_eq!(
        landed[0].suppressed,
        Some(0),
        "the row the budget admitted is the row that lands"
    );
}

/// **P4-27, the WARN.** A VERDICT denial logs its WARN on every refusal, the
/// withheld ones included — the half of "the WARN is unconditional" that the
/// tenant's own arm cannot give, because a verdict denial never reaches it.
///
/// This is the refusal an operator most needs to see: a NAMED requester asking
/// to sign outside its grant. Its rows stop after the bucket's budget, so the
/// log line is the only thing left that says the asking has not stopped, and
/// the disk residual is only "operator-visible" if this holds.
///
/// The WARN is asserted from the DETACHED verdict task, which a current-thread
/// test runtime runs under this thread's subscriber.
#[tokio::test]
async fn a_verdict_denial_warns_on_every_refusal_even_once_its_rows_are_withheld() {
    within_one_window(|| async {
        let budget = AGENT_REFUSAL_EVENTS_PER_WINDOW as usize;
        let over = budget + 3;
        let log = tempfile::NamedTempFile::new().unwrap();
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(log.reopen().unwrap())
            .finish();
        let _subscriber = tracing::subscriber::set_default(subscriber);
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        let mut session = rig.accept(endpoint(2)).await;
        let sink = Sink::ok();
        let start = window();

        for _ in 0..over {
            let outcome = session
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    sign_request(&rig.key, &sshsig("not-git")).into(),
                    &sink,
                )
                .await;
            assert!(
                matches!(&outcome, AgentOutcome::Refused { reason } if reason == "no_matching_grant"),
                "{}",
                describe(&outcome)
            );
        }
        if window() != start {
            return false;
        }

        assert_eq!(
            rig.denials().await.len(),
            budget,
            "instrument: the flood must have outrun its rows, or the WARN count \
             below proves nothing about the withheld ones"
        );
        let output = std::fs::read_to_string(log.path()).unwrap();
        let warned = output
            .lines()
            .filter(|line| {
                line.contains("WARN")
                    && line.contains("no_matching_grant")
                    && line.contains(PEER)
                    && line.contains(&hex(&endpoint(2)))
            })
            .count();
        assert_eq!(
            warned, over,
            "every verdict denial WARNs, naming the requester and its endpoint, \
             budgeted or not: {output}"
        );
        true
    })
    .await;
}

// ---- P4-29: the close row ----

/// **P4-29.** A stream that carried NO request leaves no permanent row.
///
/// The lever this closes: opening and closing streams costs a peer nothing,
/// so a close row per accepted stream would be unbounded chain growth from a
/// member that never asked for a key.
#[tokio::test]
async fn a_stream_that_carried_no_request_writes_no_close_row() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    for _ in 0..8 {
        rig.accept(endpoint(2))
            .await
            .ended(AgentStreamEnd::Fin, 0)
            .await;
    }
    assert!(
        rig.closed().await.is_empty(),
        "eight accepted-then-idle streams leave the chain exactly as it was"
    );
}

/// **P4-29.** The close row carries the stream's own connection id, the
/// dialer's correlation id, the served direction, the request count and a
/// duration — and no peer uuid, because the close path holds no snapshot to
/// resolve one from.
#[tokio::test]
async fn a_close_row_carries_the_streams_identity_and_its_request_count() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();
    for _ in 0..2 {
        let outcome = session
            .request(
                endpoint(2),
                rig.snapshot(),
                identities_request().into(),
                &sink,
            )
            .await;
        assert!(matches!(outcome, AgentOutcome::Reply(_)));
    }
    let rows = rig.rows().await;
    session.ended(AgentStreamEnd::Fin, 2).await;

    let closed = rig.closed().await;
    assert_eq!(closed.len(), 1, "exactly one close row per stream");
    let row = &closed[0];
    assert_eq!(row.reason, "eof");
    assert_eq!(row.requests, 2);
    assert_eq!(
        row.connection_id, rows[0].connection_id,
        "the close row joins to its request rows by connection id"
    );
    assert_eq!(row.correlation_id, open_frame().correlation_id);
    assert_eq!(row.direction, "served");
    assert!(
        row.peer_device_uuid.is_empty(),
        "the close path resolves no peer: the connection id is its correlation"
    );
    assert!(
        row.sandbox_id.is_empty(),
        "no sandbox on this seat drove this stream"
    );
}

/// `duration_us` of the close row for a stream accepted at `started_at`.
async fn key_holding_micros(started_at: SystemTime) -> u64 {
    let rig = Rig::new(EnforcePosture::On).await;
    let mut session = KeyHoldingSession::new(rig.handler.inner.clone(), endpoint(2), open_frame());
    session.started_at = started_at;
    Box::new(session).ended(AgentStreamEnd::Fin, 1).await;
    let closed = rig.closed().await;
    assert_eq!(closed.len(), 1, "exactly one close row per stream");
    closed[0].duration_us
}

/// A start an hour back that this process did not live through stands for an
/// hour of host sleep (owed/release-readiness/t13/207).
#[tokio::test]
async fn a_key_holding_close_counts_wall_time_the_process_did_not_see() {
    let hour = std::time::Duration::from_secs(3600);
    let recorded = key_holding_micros(SystemTime::now() - hour).await;
    let recorded = std::time::Duration::from_micros(recorded);
    assert!(
        (hour..hour + std::time::Duration::from_secs(60)).contains(&recorded),
        "{recorded:?}"
    );
    // The clock was set back while the stream was open.
    assert_eq!(key_holding_micros(SystemTime::now() + hour).await, 0);
}

/// **P4-29.** Every `AgentStreamEnd` maps to a reason in the payload's
/// append-only set, and `Local` reports the reason the HANDLER recorded rather
/// than a guess.
///
/// The table is the pin: a new end variant that fell through to a default
/// would land here as a wrong string, and `Local`'s two arms are the ones a
/// refactor most easily collapses.
#[tokio::test]
async fn every_stream_end_maps_to_its_own_close_reason() {
    /// The reasons this seat can write, as the proto's comment enumerates
    /// them. `sandbox_closed` and `capability_denied` are the LOCAL door's and
    /// `door_closed` is gortyn/4.4's; none is reachable from here.
    const REASONS: &[&str] = &["eof", "framing", "io", "mesh_closed"];

    // The local list is a deliberate SUBSET of the registered vocabulary, so
    // the guard is membership rather than equality (`future/0126`): a reason
    // added here that the vocabulary does not know would let a close row the
    // proto never declared pass the membership assertion below.
    //
    // The vocabulary's code-side record, `AGENT_CLOSED_REASONS`, is private to
    // the host door's tests (and held there in lockstep with the proto). It is
    // SCRAPED rather than made visible: widening that test module adds a
    // `pub(crate) mod` to `agent.rs`, which the door's own module scrape
    // (`the_scrape_covers_every_source_the_door_is_made_of`) rightly refuses.
    let registered: Vec<&str> = include_str!("../agent/host_door_tests.rs")
        .split_once("const AGENT_CLOSED_REASONS: &[&str] = &[")
        .expect("AGENT_CLOSED_REASONS moved: the scrape anchor is stale")
        .1
        .split_once("];")
        .expect("AGENT_CLOSED_REASONS is unclosed")
        .0
        .split(',')
        .map(|entry| entry.trim().trim_matches('"'))
        .filter(|entry| !entry.is_empty())
        .collect();
    assert!(
        registered.contains(&"eof") && registered.contains(&"door_closed"),
        "instrument: the scrape must read the whole registered vocabulary, got {registered:?}"
    );
    for reason in REASONS {
        assert!(
            registered.contains(reason),
            "`{reason}` is in this seat's close reasons but not in the registered \
             `agent.connection_closed` vocabulary {registered:?}"
        );
    }

    for (end, expected) in [
        (AgentStreamEnd::Fin, "eof"),
        (AgentStreamEnd::Framing, "framing"),
        (AgentStreamEnd::Io, "io"),
        (AgentStreamEnd::MeshClosed, "mesh_closed"),
        // No handler-recorded reason: a locally-ended stream the handler did
        // not label is a framing fault, never a silent `eof`.
        (AgentStreamEnd::Local, "framing"),
    ] {
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        rig.accept(endpoint(2)).await.ended(end, 1).await;
        let closed = rig.closed().await;
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].reason, expected, "for {end:?}");
        assert!(
            REASONS.contains(&closed[0].reason.as_str()),
            "{} is not in the payload's append-only reason set",
            closed[0].reason
        );
    }

    // `Local` after the handler recorded its own reason: the naming gate cuts
    // the stream and says why, and the close row must carry THAT.
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    rig.omit(2);
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &Sink::ok(),
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::RefusedThenEnd { reason } if reason == "no_matching_grant"),
        "{}",
        describe(&outcome)
    );
    session.ended(AgentStreamEnd::Local, 1).await;
    let closed = rig.closed().await;
    assert_eq!(
        closed[0].reason, "mesh_closed",
        "the mesh layer does not guess why the handler ended a stream"
    );
}

/// **P4-27 + P4-29.** The close row is NOT budgeted, and that is the decision,
/// not an omission.
///
/// A peer whose every refusal row has been withheld still gets a close row for
/// each stream that carried a request. Budgeting them would not close the
/// named requester's append path — its SERVED rows are unbudgeted by ruling —
/// and a truncated close record is worse than a bounded one.
#[tokio::test]
async fn a_close_row_is_written_even_once_the_peers_refusals_are_all_withheld() {
    within_one_window(|| async {
        let streams = AGENT_REFUSAL_EVENTS_PER_WINDOW as usize + 3;
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        let sink = Sink::ok();
        let start = window();

        for _ in 0..streams {
            let mut session = rig.accept(endpoint(2)).await;
            let _ = session
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    sign_request(&rig.key, &sshsig("not-git")).into(),
                    &sink,
                )
                .await;
            session.ended(AgentStreamEnd::Fin, 1).await;
        }
        if window() != start {
            return false;
        }

        assert_eq!(
            rig.rows().await.len(),
            AGENT_REFUSAL_EVENTS_PER_WINDOW as usize,
            "the refusal rows really were exhausted"
        );
        assert_eq!(
            rig.closed().await.len(),
            streams,
            "and every stream that carried a request still closed on the chain"
        );
        true
    })
    .await;
}

// ---- P4-30: the attested slot is never an authorization input ----

/// Everything one stream can be observed to DECIDE, as a comparable value.
///
/// `describe` rather than the reply bytes: an `AgentOutcome` carries
/// signatures and protocol bodies and deliberately has no `Debug`, and the
/// variant plus the reply's LENGTH is already a fingerprint of the decision —
/// an ed25519 signature reply is a fixed size, so a different verdict cannot
/// produce the same string.
#[derive(Debug, PartialEq, Eq)]
struct Decided {
    /// A sign the installed record covers.
    covered: String,
    /// A sign for a key no record covers.
    uncovered: String,
    /// The identities the peer is served, by fingerprint.
    identities: Vec<String>,
}

/// Drive one stream, opened with `principal`, through the three decisions.
async fn decide(rig: &Rig, principal: Option<AttestedPrincipal>) -> Decided {
    let open = AgentOpen {
        principal,
        ..open_frame()
    };
    let AgentOpenVerdict::Accepted(mut session) =
        rig.handler.open(endpoint(2), rig.snapshot(), open).await
    else {
        panic!("the slot must not change the OPEN verdict either");
    };
    let sink = Sink::ok();
    let covered = describe(
        &session
            .request(
                endpoint(2),
                rig.snapshot(),
                sign_request(&rig.key, &sshsig("git")).into(),
                &sink,
            )
            .await,
    );
    let uncovered = describe(
        &session
            .request(
                endpoint(2),
                rig.snapshot(),
                sign_request(&rig.other, &sshsig("git")).into(),
                &sink,
            )
            .await,
    );
    let identities = match session
        .request(
            endpoint(2),
            rig.snapshot(),
            identities_request().into(),
            &sink,
        )
        .await
    {
        AgentOutcome::Reply(message) => parse_identities_answer(&message[1..])
            .unwrap()
            .iter()
            .map(|identity| Fingerprint::of_blob(identity.blob).to_string())
            .collect(),
        other => panic!("identities must be served: {}", describe(&other)),
    };
    Decided {
        covered,
        uncovered,
        identities,
    }
}

/// **P4-30, the table twin.** The verdict is invariant under every attested
/// slot value, including absent — and the row RECORDS the slot verbatim.
///
/// The values are not arbitrary: each is one something would plausibly consult
/// if the slot were ever wired into a decision. The seat's own uuid, the
/// requester's own uuid and a third member's are the three a "trust the
/// sandbox that says it is us" bug would key on; a covered key's fingerprint
/// in the recipe-hash field is what a coverage check reading the wrong string
/// would match; the empty slot is the shape a sandbox-less host request has,
/// and absence is what a pre-4.2 dialer sends.
///
/// ADR 0029 decision 2 is the rule this pins: MUST-IGNORE for authorization
/// under every v1 grant profile. It holds under a compromised SANDBOX behind
/// an honest seat; under a compromised SEAT the slot is misattribution, which
/// is why the row scopes it by `peer_device_uuid` and no join crosses seats.
#[tokio::test]
async fn the_attested_slot_is_never_an_authorization_input() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let covered_key = Fingerprint::of_blob(&rig.key.public_blob()).to_string();
    let baseline = decide(&rig, None).await;
    assert_eq!(
        baseline.identities,
        vec![covered_key.clone()],
        "the baseline must actually DECIDE something, or invariance is vacuous"
    );

    for (sandbox_id, recipe_content_hash) in [
        // The wire-admissible shapes: a canonical uuid, and 64 lowercase hex
        // or empty. Anything else the mesh layer refuses before this handler
        // is consulted — but the handler must not depend on that.
        ("00000000-0000-4000-8000-00000005b0c5", "a".repeat(64)),
        (SEAT, "b".repeat(64)),
        (PEER, "c".repeat(64)),
        (OTHER, "d".repeat(64)),
        (USER, String::new()),
        ("00000000-0000-4000-8000-00000005b0c5", String::new()),
        // The shapes the wire would refuse, asserted anyway: this seat's
        // invariance must not be a property of the grammar upstream of it.
        ("", String::new()),
        ("not-a-uuid", "not-hex".to_owned()),
        (SEAT, covered_key.clone()),
        (
            "../../etc/passwd",
            "'; DROP TABLE audit_entries; --".to_owned(),
        ),
    ] {
        let decided = decide(
            &rig,
            Some(AttestedPrincipal {
                sandbox_id: sandbox_id.to_owned(),
                recipe_content_hash: recipe_content_hash.clone(),
            }),
        )
        .await;
        assert_eq!(
            decided, baseline,
            "the slot ({sandbox_id:?}, {recipe_content_hash:?}) changed a decision"
        );
    }

    // RECORDED, never consulted — the other half, and the reason the field
    // exists at all. A served row is unbudgeted, so every one of these is on
    // the chain.
    let rows = rig.rows().await;
    let served: Vec<_> = rows.iter().filter(|r| r.outcome == "served").collect();
    // Two served rows per stream — the covered sign and the identities answer
    // — so the baseline's are [0..2] and the first table entry's are [2..4].
    for row in &served[..2] {
        assert_eq!(
            row.peer_attested_sandbox_id, "",
            "an absent slot records nothing rather than a placeholder"
        );
        assert_eq!(row.peer_attested_recipe_content_hash, "");
    }
    for row in &served[2..4] {
        assert_eq!(
            row.peer_attested_sandbox_id, "00000000-0000-4000-8000-00000005b0c5",
            "and a present slot is echoed verbatim"
        );
        assert_eq!(row.peer_attested_recipe_content_hash, "a".repeat(64));
    }
}

/// **P4-30, the proptest twin.** No attested slot changes what this seat
/// decides.
///
/// The generator is weighted toward the values a mistake would key on —
/// the three member uuids and the covered key's fingerprint — because
/// uniform random strings would almost never produce them and the table
/// twin already carries the fixed cases. The rig and its runtime are built
/// ONCE, outside the cases: a store per case would make this minutes.
///
/// An explicit `TestRunner` rather than `proptest!`, so the rig is a local
/// that drops when the test ends. It used to live in a `static` the macro's
/// cases could share, and a static is never dropped: the rig's tempdir, a
/// 4.8 MB state dir, outlived every run on every machine that ran it.
#[test]
fn no_attested_slot_changes_what_the_seat_decides() {
    use proptest::prelude::*;
    let slot = prop::option::of((
        prop_oneof![
            Just(SEAT.to_owned()),
            Just(PEER.to_owned()),
            Just(OTHER.to_owned()),
            Just(USER.to_owned()),
            Just(String::new()),
            "[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}",
            ".{0,64}",
        ],
        prop_oneof![
            Just(String::new()),
            "[0-9a-f]{64}",
            Just(
                Fingerprint::of_blob(
                    &TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]).public_blob(),
                )
                .to_string(),
            ),
            ".{0,80}",
        ],
    ));
    // Declared before the rig so it drops after it: the rig's fake upstream
    // is a task ON this runtime, and must stay up across every case.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (rig, baseline) = runtime.block_on(async {
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        let baseline = decide(&rig, None).await;
        assert_eq!(
            baseline.identities.len(),
            1,
            "the baseline must DECIDE something, or invariance is vacuous"
        );
        (rig, baseline)
    });
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        // One rig serves every case, so a case is a few stream opens rather
        // than a fresh store; 256 is affordable and the space is small.
        cases: 256,
        // What `proptest!` fills in, so a failure still persists under
        // proptest-regressions/ beside the macro-form twins.
        source_file: Some(file!()),
        ..ProptestConfig::default()
    });
    runner
        .run(&slot, |slot| {
            let decided = runtime.block_on(decide(
                &rig,
                slot.clone()
                    .map(|(sandbox_id, recipe_content_hash)| AttestedPrincipal {
                        sandbox_id,
                        recipe_content_hash,
                    }),
            ));
            prop_assert_eq!(
                &decided,
                &baseline,
                "the attested slot {:?} changed a decision",
                slot
            );
            Ok(())
        })
        .unwrap();
}

// ---- P4-26: the daemon-wide pending-sign cap ----

/// **Decision 3, "ONE snapshot per request" (gortyn/4.6 review F-65).** The
/// identities coverage read and the verdict answer against the REQUEST's
/// snapshot, never the live membership handle. The rig's snapshot is
/// otherwise the live set itself, so a read of the live handle passed every
/// other pin: here the live set drops the peer while the request carries the
/// older snapshot that still binds it.
#[tokio::test]
async fn the_identities_read_and_the_verdict_judge_the_requests_own_snapshot() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let old = rig.snapshot();
    // The LIVE membership no longer binds PEER.
    rig.detach(&[(SEAT, 1)]);
    assert!(rig.snapshot().sole_device_uuid_of(&endpoint(2)).is_none());

    let outcome = session
        .request(
            endpoint(2),
            old.clone(),
            identities_request().into(),
            &Sink::ok(),
        )
        .await;
    let AgentOutcome::Reply(message) = outcome else {
        panic!(
            "identities under the request's snapshot: {}",
            describe(&outcome)
        );
    };
    assert_eq!(
        parse_identities_answer(&message[1..]).unwrap().len(),
        1,
        "the covered key, judged against the request's snapshot — a live-set \
         read would find PEER no member and withhold it"
    );

    let outcome = session
        .request(
            endpoint(2),
            old,
            sign_request(&rig.key, &sshsig("git")).into(),
            &Sink::ok(),
        )
        .await;
    assert!(
        matches!(outcome, AgentOutcome::Reply(_)),
        "the verdict judges the request's snapshot — a live-set verdict would \
         refuse peer_not_member: {}",
        describe(&outcome)
    );
    assert_eq!(rig.allows().await.len(), 1);
}

/// **P4-26, the cap half.** The daemon-wide pending-sign cap holds ACROSS
/// peers and refuses `sign_capacity` before any upstream contact, leaving the
/// stream up.
///
/// The turn is the per-peer half and lives in the mesh layer (pinned there);
/// this is the fleet-wide multiplier decision 2 asks for — "a per-peer bound
/// cannot bound nine peers" — and it is only observable with the upstream
/// HELD, because a permit is released the moment a sign completes.
///
/// Two properties the arithmetic alone would not give. The cap is taken on the
/// MESSAGE TYPE byte, before the core parses, so the refused request never
/// reaches the upstream and never reaches the verdict; and the stream STAYS UP
/// (`Refused`, not `RefusedThenEnd`) because teardown authority belongs to the
/// sweep, not to a transient bound.
#[tokio::test]
async fn the_pending_sign_cap_refuses_across_peers_before_any_upstream_contact() {
    // Its 16 parked signs dial at ONCE: on Windows each needs a waiting pipe
    // instance, or the busy retry serialises them.
    let rig = Rig::with_backlog(
        EnforcePosture::On,
        &[(SEAT, 1), (PEER, 2), (OTHER, 3)],
        true,
        AGENT_PENDING_SIGN_LIMIT,
    )
    .await;
    rig.install(1, rig.binding(&[PEER, OTHER]));
    let sink = Sink::ok();

    // Fill every permit from ONE peer, each on its own stream.
    let mut held: Vec<Box<dyn AgentSession>> = Vec::new();
    for _ in 0..AGENT_PENDING_SIGN_LIMIT {
        held.push(rig.accept(endpoint(2)).await);
    }
    let mut inflight: Vec<_> = held
        .iter_mut()
        .map(|session| {
            session.request(
                endpoint(2),
                rig.snapshot(),
                sign_request(&rig.key, &sshsig("git")).into(),
                &sink,
            )
        })
        .collect();
    // Drive them to the held upstream until every permit is taken. They cannot
    // complete — the rig's upstream is parked until `release`. How long they take
    // to arrive depends on the machine's load, so the end is their number.
    let parked = std::pin::pin!(futures_util::future::join_all(inflight.drain(..)));
    let arrived = || rig.seen.lock().unwrap().len();
    let all_arrived = async {
        while arrived() < AGENT_PENDING_SIGN_LIMIT {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        _ = parked => panic!("the HELD upstream must not answer; the rig is broken"),
        r = tokio::time::timeout(std::time::Duration::from_secs(10), all_arrived) => assert!(
            r.is_ok(),
            "every permit is held by a request parked AT the upstream: {} of {} arrived",
            arrived(),
            AGENT_PENDING_SIGN_LIMIT
        ),
    }
    assert_eq!(arrived(), AGENT_PENDING_SIGN_LIMIT);

    // A DIFFERENT peer, with its own turn and its own grant: the cap is
    // daemon-wide, so it is refused all the same.
    let mut other = rig.accept(endpoint(3)).await;
    // BOUNDED, and the bound is load-bearing evidence rather than hygiene.
    // With the cap removed this request proceeds to the HELD upstream and
    // never returns, so without the timeout the splice reds as a 360 s
    // harness timeout carrying no assertion — which is exactly the
    // "incomplete evidence is never green" shape the testing rules warn
    // about. With it, the splice fails in a second and says what happened.
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        other.request(
            endpoint(3),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        ),
    )
    .await
    .expect(
        "the cap must refuse WITHOUT contacting the upstream; a request that \
         blocked here reached the held upstream, which means no permit was \
         taken and the bound does not exist",
    );
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "sign_capacity"),
        "the cap is DAEMON-wide, not per peer, and REFUSES rather than ending \
         the stream — teardown authority is the sweep's: {}",
        describe(&outcome)
    );
    // Watched for a moment: a contact made beside the refusal would come late.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(
        arrived(),
        AGENT_PENDING_SIGN_LIMIT,
        "the refused request never reached the upstream"
    );
    assert!(
        rig.rows()
            .await
            .iter()
            .any(|row| row.reason == "sign_capacity" && row.peer_device_uuid == OTHER),
        "and it is recorded against the peer that was refused"
    );
    // BEFORE the verdict, not merely before the upstream (gortyn/4.6 review
    // F-60): exactly the held signs were judged, and the refused one reached
    // no verdict — a cap taken after the verdict would pass every assertion
    // above while spending (or denying) the refused request.
    assert_eq!(
        rig.allows().await.len(),
        AGENT_PENDING_SIGN_LIMIT,
        "only the held signs reached a verdict"
    );
    assert!(
        rig.denials().await.is_empty(),
        "and the refused one wrote no verdict denial"
    );

    // Nothing else is driven here on purpose. Every upstream exchange on this
    // rig is PARKED, so a follow-up request would block rather than observe
    // anything — the first version of this pin added an identities leg to show
    // the stream had stayed up and simply hung on the held upstream.
    // `Refused` versus `RefusedThenEnd` already IS that property: the former
    // leaves the session live, the latter ends it, and the assertion above
    // discriminates between them.
    rig.release.notify_waiters();
}

/// **F-100 (round 2).** The reply tail's arms: a wire refusal always carries
/// the REFUSAL's reason and a close reason never crosses.
#[test]
fn the_reply_tail_never_sends_a_close_reason_as_a_wire_refusal() {
    let mut close = None;
    assert!(matches!(
        reply_outcome(Some("upstream_failed"), Some("io"), &[], &mut close),
        AgentOutcome::RefusedThenEnd { reason } if reason == "upstream_failed"
    ));
    assert_eq!(close, Some("io"), "the io close is the ROW's reason");

    let mut close = None;
    assert!(matches!(
        reply_outcome(Some("key_not_covered"), None, &[], &mut close),
        AgentOutcome::Refused { reason } if reason == "key_not_covered"
    ));
    assert_eq!(close, None, "a refusal alone leaves the stream up");

    let mut close = None;
    assert!(matches!(
        reply_outcome(None, None, &[0, 0, 0, 1, 6], &mut close),
        AgentOutcome::Reply(message) if message.as_slice() == [6]
    ));
    assert_eq!(close, None);

    let mut close = None;
    assert!(matches!(
        reply_outcome(None, None, &[0, 0, 0, 0], &mut close),
        AgentOutcome::End
    ));
    assert_eq!(close, Some("framing"), "an empty reply is a framing fault");
}

/// **F-100 (round 2), the fail-closed arm.** A close reason arriving with a
/// SERVED reply — unreachable while the broker resolves every upstream fault
/// as a refusal — ends the stream under that close reason and sends nothing.
/// Debug builds (the gate's) assert first; release builds fail closed.
#[test]
#[cfg_attr(
    debug_assertions,
    should_panic(expected = "an upstream fault resolved as a served reply")
)]
fn a_close_reason_on_a_served_reply_fails_closed() {
    let mut close = None;
    let outcome = reply_outcome(None, Some("io"), &[0, 0, 0, 1, 14], &mut close);
    assert!(
        matches!(outcome, AgentOutcome::End),
        "the reply is not sent: {}",
        describe(&outcome)
    );
    assert_eq!(
        close,
        Some("io"),
        "the stream ends under the fault's reason"
    );
}

/// A `session-bind@openssh.com` marked FORWARDING, as it crosses the mesh.
fn forwarding_bind(host: &TestKey) -> Vec<u8> {
    let mut message = vec![kind::EXTENSION];
    message.extend_from_slice(
        &encode_session_bind(&host.public_blob(), &[8; 32], &host.sign(&[8; 32]), 1).bytes,
    );
    message
}

/// **P4-19, the taint half.** A forwarding-marked bind TAINTS the stream at
/// this seat, and every later request on it is refused with the taint recorded
/// — whatever the dialing seat did or did not do with the same bind.
///
/// The property is the seat's own, which is the point of P4-19: the dialer
/// forwards the bind bytes and this seat decides. A seat that trusted the
/// dialer's judgement would serve a forwarded agent chain, which is the
/// `ForwardAgent yes` hazard the whole tenant exists to avoid.
#[tokio::test]
async fn a_forwarding_bind_taints_the_stream_at_this_seat() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();

    // The bind itself is refused TYPED, and this is where the mesh seat is
    // stricter than the local door: the local door hands the client the core's
    // FAILURE reply and lets it draw its own conclusion, while here every
    // refusal crosses as `refused{reason}` (P4-20). The taint is the side
    // effect that outlives the refusal.
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            forwarding_bind(&rig.host).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "bind_forwarding"),
        "a forwarding bind is refused typed, not answered: {}",
        describe(&outcome)
    );

    // Everything after it is refused, including a request the record covers.
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "tainted"),
        "a covered key is refused once the stream is tainted: {}",
        describe(&outcome)
    );
    assert!(
        rig.seen.lock().unwrap().is_empty(),
        "a tainted stream never reaches the upstream"
    );
    let rows = rig.rows().await;
    assert!(
        rows.iter().all(|row| row.tainted),
        "the taint is RECORDED on every row of the stream, the bind's included"
    );
    assert_eq!(rows[0].bind_attempt, "refused");

    // A FRESH stream is clean: the taint is per stream, not per peer.
    let mut fresh = rig.accept(endpoint(2)).await;
    let outcome = fresh
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(outcome, AgentOutcome::Reply(_)),
        "the taint does not outlive its stream: {}",
        describe(&outcome)
    );
}

/// **P4-19, the renderable-scalar half.** A sign whose context carries a
/// non-renderable scalar is refused AT THIS SEAT's parse, with no upstream
/// contact — the rule holds at K exactly as it does at the local door.
///
/// The three shapes are the local door's own table: a newline (which would
/// forge an audit row), a right-to-left override and an ANSI escape (which
/// would misrender an approval prompt). A seat that let them through would put
/// attacker-chosen control characters into the one surface a human reads
/// before approving a signature.
#[tokio::test]
async fn a_non_renderable_context_is_refused_at_this_seats_parse() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let sink = Sink::ok();

    for bad in ["git\nforged row", "git\u{202e}", "git\u{1b}[0m"] {
        let mut session = rig.accept(endpoint(2)).await;
        let outcome = session
            .request(
                endpoint(2),
                rig.snapshot(),
                sign_request(&rig.key, &sshsig(bad)).into(),
                &sink,
            )
            .await;
        assert!(
            matches!(&outcome, AgentOutcome::Refused { .. }),
            "{bad:?} must be refused at this seat: {}",
            describe(&outcome)
        );
        assert!(
            rig.seen.lock().unwrap().is_empty(),
            "{bad:?} never reaches the upstream"
        );
    }
    assert!(
        rig.rows()
            .await
            .iter()
            .all(|row| row.namespace.is_empty() && row.user.is_empty()),
        "a rejected scalar never reaches the chain either — the row would be \
         the very surface the rule protects"
    );
}

/// **P4-23, the expiry half.** A record whose TTL has passed retains nothing,
/// so the sweep closes the connection on its next tick with no install and no
/// membership change.
///
/// Retention is what the supervisor's sweep asks; this pins the ANSWER, which
/// is the seat-side half of "TTL expiry closes the connection". The tick
/// itself is the supervisor's and is not re-measured here — G6 drives the real
/// sweep for the omission and detach paths, and the expiry path reaches it
/// through this same predicate.
///
/// The record is installed ONCE, live, and then only the instant moves: the
/// first version of this pin installed an already-expired seq 2, so an
/// answer cached per installed sequence passed it (gortyn/4.6 review F-62).
#[tokio::test]
async fn an_expired_record_retains_nothing_without_any_install() {
    let served =
        Fingerprint::of_blob(&TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]).public_blob())
            .to_string();
    let rig = Rig::new(EnforcePosture::On).await;
    let now = now_unix();
    let expires = now + 1;
    rig.install_window(1, rig.binding(&[PEER]), now - 60, expires);
    assert!(
        rig.handler
            .retains_key(endpoint(2), &rig.snapshot(), &served, now),
        "the live record retains, or the expiry below proves nothing"
    );

    // Nothing else changes: no install, no omission, no detach, no membership
    // edit — only the instant the handler judges at moves past the record's
    // TTL. The handler reads no clock of its own, so no wall-clock wait.
    // Judged AT `expires`: a record's window is exclusive of its end, so the
    // first instant it retains nothing is `expires` itself.
    assert!(
        !rig.handler
            .retains_key(endpoint(2), &rig.snapshot(), &served, expires),
        "an expired record retains nothing, so the sweep closes the connection"
    );
}

/// **P4-16, decision 4's fifth site.** An open-time refusal's `grant.denied`
/// row is never ADVISORY, at any posture.
///
/// The other four sites are pinned by refusals that change shape under a
/// posture read. This one does not: `advisory` is a field on a row nobody
/// re-reads, so a seat that set it from the posture would refuse exactly as it
/// does now and only LIE on the chain — an `audit`-posture row reading as "a
/// refusal that did not really happen" when for a peer it certainly did. That
/// makes it invisible to every other pin, which is why it needs its own, and
/// why the pin has to run at `audit` rather than at `on`.
#[tokio::test]
async fn an_open_time_refusal_is_never_advisory_at_any_posture() {
    for posture in [
        EnforcePosture::Off,
        EnforcePosture::Audit,
        EnforcePosture::On,
    ] {
        let rig = Rig::new(posture).await;
        rig.install(1, rig.binding(&[PEER]));
        // A peer the snapshot does not bind, and a member no record names:
        // the open gate's two `grant.denied` reasons.
        assert!(matches!(
            rig.open(endpoint(9)).await,
            AgentOpenVerdict::Refused { .. }
        ));
        rig.omit(2);
        assert!(matches!(
            rig.open(endpoint(2)).await,
            AgentOpenVerdict::Refused { .. }
        ));

        let denials = rig.denials().await;
        assert_eq!(
            denials.len(),
            2,
            "both refusals at posture {}",
            posture.as_str()
        );
        assert!(
            denials.iter().all(|row| !row.advisory),
            "a peer's refusal is enforced at every posture, so no row may \
             claim to be advisory (posture {})",
            posture.as_str()
        );
    }
}

/// **Security review Q3.** The daemon-wide upstream-connection bound refuses
/// rather than spending the operator's agent descriptors, and the slot is held
/// for the CONNECTION's life rather than a request's.
///
/// Measured: `ssh-agent` imposes no cap of its own — its ceiling is its
/// `RLIMIT_NOFILE`, and a launchd-started agent inherits 256 on macOS, so it
/// serves roughly 246. The mesh admits 64 streams per peer, so nine members
/// reach 576 and would exhaust that twice over, locking the OPERATOR out of
/// their own signing key. This is the bound that stops it.
///
/// The second half is the one a reader might not expect: an IDLE stream keeps
/// its slot. Its socket is still open, so a permit released at the end of a
/// request would bound nothing.
#[tokio::test]
async fn the_upstream_connection_bound_refuses_before_exhausting_the_operators_agent() {
    // Four peers fill the daemon-wide bound between them, each within its
    // share (F-19) — so the reserve does not stop them, and only the
    // daemon-wide bound can refuse the fifth.
    let fillers: [(&str, u8); 4] = [(PEER, 2), (OTHER, 3), (THIRD, 4), (FOURTH, 5)];
    let mut members = vec![(SEAT, 1)];
    members.extend(fillers);
    members.push((FIFTH, 6));
    let rig = Rig::with_members(EnforcePosture::On, &members, false).await;
    rig.install(1, rig.binding(&[PEER, OTHER, THIRD, FOURTH, FIFTH]));
    let sink = Sink::ok();
    assert_eq!(
        fillers.len() * AGENT_PEER_UPSTREAM_SHARE,
        AGENT_UPSTREAM_CONNECTION_LIMIT,
        "the fixture fills the fleet bound exactly with whole shares"
    );

    // Fill every slot. Each stream makes ONE request, then goes idle — it
    // still holds its upstream connection, and therefore its permit.
    let mut held: Vec<Box<dyn AgentSession>> = Vec::new();
    for (_, n) in fillers {
        for _ in 0..AGENT_PEER_UPSTREAM_SHARE {
            let mut session = rig.accept(endpoint(n)).await;
            let outcome = session
                .request(
                    endpoint(n),
                    rig.snapshot(),
                    identities_request().into(),
                    &sink,
                )
                .await;
            assert!(
                matches!(outcome, AgentOutcome::Reply(_)),
                "the first {AGENT_UPSTREAM_CONNECTION_LIMIT} streams are served: {}",
                describe(&outcome)
            );
            held.push(session);
        }
    }

    // One more, from a peer holding NOTHING — so only the daemon-wide bound
    // can refuse it. Every earlier stream is IDLE, so if the permit were a
    // request's rather than a connection's this would be served.
    let mut over = rig.accept(endpoint(6)).await;
    let outcome = over
        .request(
            endpoint(6),
            rig.snapshot(),
            identities_request().into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::RefusedThenEnd { reason } | AgentOutcome::Refused { reason }
            if reason == "upstream_unavailable"),
        "past the bound the seat refuses rather than opening another socket on \
         the operator's agent: {}",
        describe(&outcome)
    );
    // Slot BEFORE socket (SR-1, F-63): the refused stream opened no upstream
    // connection at all, so the operator's agent saw exactly the bound.
    assert_eq!(
        rig.upstream_connections.lock().unwrap().len(),
        AGENT_UPSTREAM_CONNECTION_LIMIT,
        "a refused stream must not have dialed the operator's agent"
    );

    // A SIGN on a stream that ALREADY holds its upstream connection needs no
    // new slot, so a full bound does not refuse it (the F-18 reservation is
    // for a stream with no upstream yet — round 2).
    let outcome = held[0]
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(outcome, AgentOutcome::Reply(_)),
        "a connected stream signs at a full bound: {}",
        describe(&outcome)
    );
    assert_eq!(
        rig.upstream_connections.lock().unwrap().len(),
        AGENT_UPSTREAM_CONNECTION_LIMIT,
        "on its existing upstream connection"
    );

    // Dropping a stream returns its slot: the bound is a bound, not a budget
    // that runs out for the life of the daemon.
    held.truncate(AGENT_UPSTREAM_CONNECTION_LIMIT - 1);
    let mut after = rig.accept(endpoint(6)).await;
    let outcome = after
        .request(
            endpoint(6),
            rig.snapshot(),
            identities_request().into(),
            &sink,
        )
        .await;
    assert!(
        matches!(outcome, AgentOutcome::Reply(_)),
        "a closed stream returns its slot: {}",
        describe(&outcome)
    );
}

/// Open `count` streams from endpoint `n`, each served ONE identities request
/// (so each holds an upstream connection), and keep them open.
async fn idle_streams(rig: &Rig, n: u8, count: usize) -> Vec<Box<dyn AgentSession>> {
    let mut held = Vec::new();
    for i in 0..count {
        let mut session = rig.accept(endpoint(n)).await;
        let outcome = identities(rig, &mut session, n).await;
        assert!(
            matches!(outcome, AgentOutcome::Reply(_)),
            "endpoint {n}, stream {i}: {}",
            describe(&outcome)
        );
        held.push(session);
    }
    held
}

async fn identities(rig: &Rig, session: &mut Box<dyn AgentSession>, n: u8) -> AgentOutcome {
    session
        .request(
            endpoint(n),
            rig.snapshot(),
            identities_request().into(),
            &Sink::ok(),
        )
        .await
}

fn is_upstream_unavailable(outcome: &AgentOutcome) -> bool {
    matches!(outcome, AgentOutcome::RefusedThenEnd { reason } | AgentOutcome::Refused { reason }
        if reason == "upstream_unavailable")
}

/// **gortyn/4.6 review F-19 (fair share with a reserve), guard 1.** A lone
/// busy seat is NOT held to its share while the fleet is quiet: it can use
/// the mesh layer's whole 64-stream per-peer bound, because none of its
/// beyond-share takes eats into the reserve.
#[tokio::test]
async fn a_lone_peer_takes_past_its_share_while_the_fleet_is_quiet() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let streams = 2 * AGENT_PEER_UPSTREAM_SHARE;
    assert!(
        AGENT_UPSTREAM_CONNECTION_LIMIT - streams >= AGENT_UPSTREAM_RESERVE,
        "the fixture stays clear of the reserve"
    );
    let _held = idle_streams(&rig, 2, streams).await;
    assert_eq!(rig.upstream_connections.lock().unwrap().len(), streams);
}

/// **F-19 guards 2 and 3.** Once only the reserve is left, a peer past its
/// share is refused — however many of its OWN streams are idle — while a peer
/// still within its share gets a permit FROM the reserve. That pair is the
/// starvation bound: one member's idle streams cannot lock the others out.
///
/// Every peer stays within the mesh layer's real 64-stream bound: PEER holds
/// 64 (its share and 32 beyond), OTHER its 32, leaving exactly the reserve.
#[tokio::test]
async fn past_its_share_a_peer_is_refused_the_reserve_and_a_peer_within_its_share_is_not() {
    let rig = Rig::with_members(
        EnforcePosture::On,
        &[(SEAT, 1), (PEER, 2), (OTHER, 3), (THIRD, 4)],
        false,
    )
    .await;
    rig.install(1, rig.binding(&[PEER, OTHER, THIRD]));
    let _greedy = idle_streams(&rig, 2, 2 * AGENT_PEER_UPSTREAM_SHARE).await;
    let mut other = idle_streams(&rig, 3, AGENT_PEER_UPSTREAM_SHARE).await;
    let used = 3 * AGENT_PEER_UPSTREAM_SHARE;
    assert_eq!(
        AGENT_UPSTREAM_CONNECTION_LIMIT - used,
        AGENT_UPSTREAM_RESERVE,
        "exactly the reserve is left"
    );

    // Guard 2: OTHER, now AT its share, is refused the reserve — and so is
    // PEER, past it.
    for n in [3, 2] {
        let mut over = rig.accept(endpoint(n)).await;
        let outcome = identities(&rig, &mut over, n).await;
        assert!(
            is_upstream_unavailable(&outcome),
            "endpoint {n} at or past its share is refused the reserve: {}",
            describe(&outcome)
        );
    }
    assert_eq!(
        rig.upstream_connections.lock().unwrap().len(),
        used,
        "and the refused streams dialed nothing"
    );

    // Guard 3: THIRD, within its share, is served from the reserve.
    let mut within = rig.accept(endpoint(4)).await;
    let outcome = identities(&rig, &mut within, 4).await;
    assert!(
        matches!(outcome, AgentOutcome::Reply(_)),
        "a peer within its share takes from the reserve: {}",
        describe(&outcome)
    );

    // A closed stream gives its PEER's count back, not only the fleet's
    // permit (round 2). OTHER closes one stream: exactly the reserve is free
    // again, and OTHER is back under its share, so it is served from the
    // reserve. A slot that did not decrement its peer's count would leave
    // OTHER counted at its share and refused — a phantom count that turns
    // the starvation bound against the peer it protects.
    drop(other.pop());
    let mut again = rig.accept(endpoint(3)).await;
    let outcome = identities(&rig, &mut again, 3).await;
    assert!(
        matches!(outcome, AgentOutcome::Reply(_)),
        "a peer whose stream closed is back within its share: {}",
        describe(&outcome)
    );
}

/// **gortyn/4.6 review F-18.** A SIGN on a stream with no upstream connection
/// claims its upstream slot BEFORE its verdict spends: with every slot held,
/// a sign-first client spends nothing and writes no `grant.allowed`, and the
/// counted use is still there once a slot frees.
#[tokio::test]
async fn a_sign_first_request_claims_its_upstream_slot_before_the_verdict_spends() {
    let fillers: [(&str, u8); 4] = [(OTHER, 3), (THIRD, 4), (FOURTH, 5), (FIFTH, 6)];
    let mut members = vec![(SEAT, 1), (PEER, 2)];
    members.extend(fillers);
    let rig = Rig::with_members(EnforcePosture::On, &members, false).await;
    // ONE counted use: a spend-then-refuse would leave nothing for the retry.
    rig.install_marked(
        1,
        rig.binding(&[PEER, OTHER, THIRD, FOURTH, FIFTH]),
        false,
        Some(1),
    );
    // Every slot held by other peers' idle identities streams (which spend
    // nothing), each within its share.
    let mut held = Vec::new();
    for (_, n) in fillers {
        held.extend(idle_streams(&rig, n, AGENT_PEER_UPSTREAM_SHARE).await);
    }
    assert_eq!(
        rig.upstream_connections.lock().unwrap().len(),
        AGENT_UPSTREAM_CONNECTION_LIMIT
    );

    let sink = Sink::ok();
    let mut signer = rig.accept(endpoint(2)).await;
    let outcome = signer
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "upstream_unavailable"),
        "sign-first with every slot held: {}",
        describe(&outcome)
    );
    assert!(
        rig.allows().await.is_empty(),
        "no verdict ran, so no use was spent and no grant.allowed was written"
    );
    assert!(sink.keys().is_empty(), "no key was recorded");

    // A slot frees; the SAME stream (it stayed up) signs, and the one counted
    // use is still there to spend.
    held.pop();
    let outcome = signer
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(outcome, AgentOutcome::Reply(_)),
        "the retry spends the use the refusal did not: {}",
        describe(&outcome)
    );
    let allows = rig.allows().await;
    assert_eq!(allows.len(), 1);
    assert!(allows[0].counted);
}

/// A grant ledger that parks every spend while `hold` is set — the handle
/// for a verdict still running after its request was cancelled.
struct ParkedLedger {
    hold: std::sync::atomic::AtomicBool,
    entered: tokio::sync::Notify,
    release: tokio::sync::Notify,
}

#[async_trait::async_trait]
impl proxenos_grants::GrantLedger for ParkedLedger {
    async fn try_spend(
        &self,
        _: &str,
        _: u32,
        _: u64,
        _: u64,
    ) -> Result<bool, proxenos_grants::LedgerError> {
        if self.hold.load(std::sync::atomic::Ordering::SeqCst) {
            self.entered.notify_one();
            self.release.notified().await;
        }
        Ok(true)
    }
}

/// **gortyn/4.6 review F-21.** A request cancelled mid-verdict (the
/// requester's FIN, reset or second frame) leaves its pending-sign permit with
/// the DETACHED verdict, so detached verdicts stay inside the daemon-wide sign
/// cap. Before, the permit was dropped with the cancelled future and a peer
/// could keep any number of verdicts running with sign+FIN pairs.
#[tokio::test]
async fn a_cancelled_requests_detached_verdict_keeps_its_sign_permit() {
    let ledger = Arc::new(ParkedLedger {
        hold: std::sync::atomic::AtomicBool::new(true),
        entered: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
    });
    let rig = Rig::with_ledger(
        EnforcePosture::On,
        &[(SEAT, 1), (PEER, 2)],
        false,
        Some(ledger.clone()),
        FAKE_AGENT_BACKLOG,
    )
    .await;
    // Counted, so every verdict reaches the (parked) ledger.
    rig.install_marked(1, rig.binding(&[PEER]), false, Some(1_000));
    let sink = Sink::ok();

    // AGENT_PENDING_SIGN_LIMIT sign+cancel pairs, each cancelled only once
    // its verdict is parked at the ledger.
    let mut sessions = Vec::new();
    for _ in 0..AGENT_PENDING_SIGN_LIMIT {
        let mut session = rig.accept(endpoint(2)).await;
        {
            let request = session.request(
                endpoint(2),
                rig.snapshot(),
                sign_request(&rig.key, &sshsig("git")).into(),
                &sink,
            );
            let mut request = std::pin::pin!(request);
            tokio::select! {
                outcome = &mut request => {
                    panic!("a parked verdict cannot answer: {}", describe(&outcome))
                }
                () = ledger.entered.notified() => {}
            }
            // The request future is dropped here: the cancellation.
        }
        sessions.push(session);
    }

    // Every permit is still held by a detached verdict, so the next sign is
    // refused at the cap rather than starting verdict number 17.
    let mut next = rig.accept(endpoint(2)).await;
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        next.request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        ),
    )
    .await
    .expect(
        "the cap must refuse at once; a request that parked here reached a \
         verdict, so the cancelled requests' permits were released early",
    );
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } if reason == "sign_capacity"),
        "{}",
        describe(&outcome)
    );

    // Control: once the detached verdicts finish, their permits come back.
    ledger
        .hold
        .store(false, std::sync::atomic::Ordering::SeqCst);
    ledger.release.notify_waiters();
    let outcome = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let outcome = next
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    sign_request(&rig.key, &sshsig("git")).into(),
                    &sink,
                )
                .await;
            if !matches!(&outcome, AgentOutcome::Refused { reason } if reason == "sign_capacity") {
                return outcome;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the permits return once the detached verdicts finish");
    assert!(
        matches!(outcome, AgentOutcome::Reply(_)),
        "{}",
        describe(&outcome)
    );
}

/// **Security review Q1 + D3.** The close row names its peer by the
/// TLS-verified endpoint, and that stored endpoint is never an authorization
/// input.
///
/// The gap this closes: `ended()` wrote an empty `peer_device_uuid`, so a
/// close row's only link to a peer was the `connection_id` join to its request
/// rows — and cancellation or the refusal budget is exactly what removes
/// those. Under a flood the attribution disappeared precisely when it was
/// wanted. The dialer's `correlation_id` is not a substitute: it is an
/// assertion, not identity.
///
/// The second half is why this needed care rather than a field. Decision 3
/// forbids the session holding a resolved requester UUID, because a newer set
/// may re-bind an endpoint to a different device — so a cached UUID could let
/// a stale connection sign. An ENDPOINT cannot be re-bound: it is what TLS
/// authenticated for this connection. Keeping it is a transport fact, not an
/// authorization one — but only while nothing reads it to decide. This asserts
/// that directly, the P4-30 way: re-bind the endpoint to a device no record
/// names, and the verdict must still change.
#[tokio::test]
async fn a_close_row_names_its_peer_by_endpoint_and_that_endpoint_decides_nothing() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();

    // A request that is REFUSED and whose row the budget would withhold under
    // a flood — the case where the join to a request row is worth nothing.
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("not-git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(outcome, AgentOutcome::Refused { .. }),
        "{}",
        describe(&outcome)
    );

    // The endpoint is authenticated and does NOT decide: re-bind it to a
    // device no record names and the very next request must be refused.
    rig.detach(&[(SEAT, 1), (OTHER, 2)]);
    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::RefusedThenEnd { reason } if reason == "no_matching_grant"),
        "the stored endpoint must not short-circuit the per-request resolution \
         (D3): {}",
        describe(&outcome)
    );

    session.ended(AgentStreamEnd::Local, 2).await;
    let closed = rig.closed().await;
    assert_eq!(closed.len(), 1);
    assert_eq!(
        closed[0].presenting_endpoint_id,
        hex(&endpoint(2)),
        "the close row is attributable to the TLS-verified peer whatever \
         became of its request rows"
    );
    assert!(
        closed[0].peer_device_uuid.is_empty(),
        "and still names no RESOLVED requester: the close path holds no \
         snapshot, and guessing one would be the cached-uuid bug D3 forbids"
    );
    // The request rows carry it too, including the one whose requester
    // resolved to a device no record names.
    let rows = rig.rows().await;
    assert!(
        rows.iter()
            .all(|row| row.presenting_endpoint_id == hex(&endpoint(2))),
        "every row of the stream is attributable to the same verified endpoint"
    );
}

/// **P4-20, the upstream's own FAILURE** (security review Q2).
///
/// The seat NORMALISES an upstream `SSH_AGENT_FAILURE` into
/// `refused{upstream_failed}` rather than relaying the byte. That is a
/// deliberate answer to a question the spec's terminal table did not cover: it
/// listed upstream I/O and FRAMING faults, but not a clean upstream refusal.
///
/// Normalising is the better of the two. The reason survives — a relayed bare
/// byte carries none — the mesh wire stays typed, and the dialing seat turns
/// the refusal back into a FAILURE byte for its local client, so a stock ssh
/// client sees exactly the same bytes either way. Nothing is lost and the
/// chain gains a reason.
///
/// The consequence for P4-20, which its close text stated too strongly: a
/// `reply` carrying FAILURE cannot occur on this door at all. The rule is not
/// "FAILURE in a reply means the upstream said so" but "the seat never
/// manufactures a FAILURE reply, because it never sends a reply for a refusal
/// at all".
#[tokio::test]
async fn an_upstream_failure_crosses_typed_and_never_as_a_relayed_byte() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    rig.upstream_fails
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let mut session = rig.accept(endpoint(2)).await;
    let sink = Sink::ok();

    let outcome = session
        .request(
            endpoint(2),
            rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(),
            &sink,
        )
        .await;
    assert!(
        matches!(&outcome, AgentOutcome::Refused { reason } | AgentOutcome::RefusedThenEnd { reason }
            if reason == "upstream_failed"),
        "an upstream FAILURE crosses TYPED, carrying its reason: {}",
        describe(&outcome)
    );
    assert_eq!(
        *rig.seen.lock().unwrap(),
        vec![13u8],
        "the upstream really was asked, so this is its answer and not a \
         seat-side pre-check"
    );
    let rows = rig.rows().await;
    assert_eq!(rows.last().unwrap().reason, "upstream_failed");
    assert_eq!(
        rows.last().unwrap().outcome,
        "refused",
        "the chain records a refusal with the upstream's reason, which a \
         relayed byte could not carry"
    );
}
