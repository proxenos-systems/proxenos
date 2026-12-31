// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! **G6 on a rig, both orderings, for omission AND device detach**
//! (gortyn/4.2 P4-24) — this milestone's gate.
//!
//! G6 reads: revocation refuses the next sign request AND closes the affected
//! connection, and the key-holding seat RELEASES no signature after the
//! revocation installs.
//!
//! # Why this rig and not the seam
//!
//! Every other pin in this module drives the handler seam directly, which is
//! the right level for what the daemon DECIDES. G6 is not about a decision:
//! it is about the SWEEP — a supervisor closing a live connection out from
//! under a request already past its verdict. Nothing below the supervisor can
//! show that. So this runs a real `MeshSupervisor` with the real
//! `KernelSshAgentHandler` injected, over a real iroh endpoint pair on loopback,
//! dialled by a raw member endpoint that speaks `proxenos/ssh-agent/1` by hand —
//! the `grants::spike` two-endpoint mould, aimed at this tenant.
//!
//! It is still a RIG, not the fleet: one process, two in-process endpoints,
//! no child daemons. The fleet legs are gortyn/4.6's (P4-56).
//!
//! # The instrument, and why its green means anything
//!
//! The upstream ssh-agent is HELD: it records the request that reached it,
//! signals `entered`, and then waits. That gap IS the instrument — "the
//! upstream was contacted" and "the upstream answered" have to be separable,
//! or "no signature was released" is unobservable and the test would pass
//! against a seat that never got that far.
//!
//! The in-flight ordering therefore runs: request -> verdict (spends) -> key
//! recorded and acknowledged -> upstream contacted AND HELD -> the revocation
//! installs -> the sweep closes the connection -> the upstream is released.
//! The assertion is that the dialer receives no reply, before OR after the
//! release. Each leg has a control that shows the rig works, and it is not
//! the same control on both orderings: the REFUSE-THE-NEXT-REQUEST legs first
//! serve one sign (`serve_one`), so their refusal cannot come from a rig that
//! never worked; the RELEASE-NOTHING legs cannot serve first — their sign IS
//! the in-flight one — so their control is that the sign demonstrably reached
//! the held upstream (`entered`, and on omission `seen == [SIGN_REQUEST]`)
//! before the revocation lands (gortyn/4.6 review F-90).
//!
//! # The honest limit, stated
//!
//! This is a RELEASE-side property. Bytes the seat already put on the wire
//! are an on-path party's to deliver (decision 7, residual i), so the rig
//! asserts what the seat released, never what the dialer was prevented from
//! receiving by anything else.

use super::*;
use prost::Message as _;
use proxenos_ipc::{AdmissionHook, IrohTransport};
use proxenos_mesh::ssh_agent::{
    AgentDecision, AgentFrame, AgentOpenFrame, AgentRequest, AttestedPrincipalProto,
    agent_decision, agent_frame,
};
use proxenos_mesh::{
    GrantSweepClient, KeepaliveConfig, MeshConfig, MeshSupervisor, SSH_AGENT_ALPN,
    load_or_create_transport_key,
};
use std::time::Duration;
use tokio::io::AsyncReadExt as _;
use tokio_util::sync::CancellationToken;

/// Generous outer bound for every await — the supervisor-matrix discipline.
/// A timeout here under full-suite load is a re-run, not a debug.
const PATIENCE: Duration = Duration::from_secs(20);

/// How long "nothing arrived" is asserted over. Short on purpose: the
/// property is that the seat released nothing, and a longer wait would only
/// buy confidence against a slow release the close already forbids.
const QUIET: Duration = Duration::from_secs(2);

/// A held upstream ssh-agent: it records what it was asked, says so, and then
/// waits to be let go.
struct HeldUpstream {
    /// Connections the upstream ACCEPTED, frames or not: the "never even
    /// dialled" assertion, which `seen` (first frame onward) cannot make.
    accepted: Arc<std::sync::atomic::AtomicUsize>,
    seen: Arc<std::sync::Mutex<Vec<u8>>>,
    entered: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
    task: tokio::task::JoinHandle<()>,
}

fn spawn_held_upstream(mut listener: FakeAgentListener) -> HeldUpstream {
    let accepted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = accepted.clone();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let (s, e, r) = (seen.clone(), entered.clone(), release.clone());
    let task = tokio::spawn(async move {
        let mut clients = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    let Ok(mut socket) = accepted else { break };
                    counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let (s, e, r) = (s.clone(), e.clone(), r.clone());
                    clients.spawn(async move {
                        let key = TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]);
                        while let Ok(frame) = read_frame(&mut socket).await {
                            // Recorded BEFORE the hold: "contacted" and
                            // "answered" must stay separable.
                            s.lock().unwrap().push(frame.kind());
                            e.notify_one();
                            r.notified().await;
                            let request = parse_sign_request(frame.payload()).unwrap();
                            let mut w = Writer::new();
                            w.put_string(&key.sign(request.data));
                            let response = encode_frame(14, &w.into_bytes()).unwrap();
                            if socket.write_all(&response).await.is_err() {
                                break;
                            }
                        }
                    });
                }
                Some(_) = clients.join_next() => {}
            }
        }
    });
    HeldUpstream {
        accepted,
        seen,
        entered,
        release,
        task,
    }
}

/// The two-endpoint G6 rig.
struct G6 {
    conn: Arc<dyn proxenos_ipc::MeshConn>,
    stream: Box<dyn proxenos_ipc::MeshStream>,
    upstream: HeldUpstream,
    plane: Arc<GrantPlane>,
    /// K's own audit chain: what the seat RECORDED, which the dialer's side
    /// of a closed stream cannot show.
    audit: Arc<SqliteAuditLog>,
    membership: Arc<RwLock<AuthorizedSet>>,
    root: MeshRoot,
    sweep: GrantSweepClient,
    key: TestKey,
    seat_ep: MeshId,
    token: CancellationToken,
    run: tokio::task::JoinHandle<()>,
    _dir: tempfile::TempDir,
    _store: proxenos_store::Store,
    _dialer: Arc<IrohTransport>,
}

impl G6 {
    /// The rig with its stream OPEN: the grant names the dialer, and the open
    /// must be accepted or every leg is vacuous.
    async fn start() -> Self {
        let (rig, decision) = Self::boot(true).await;
        assert!(
            matches!(decision.body, Some(agent_decision::Body::Accepted(_))),
            "the rig's open must be accepted, or every leg below is vacuous"
        );
        rig
    }

    /// Dial the seat and send one open. `named`: the installed set's record
    /// names the dialer; otherwise the set is installed EMPTY — the shape of
    /// a seat whose signed set names no peer requester yet (gortyn/8.2's
    /// mjolnir).
    async fn boot(named: bool) -> (Self, AgentDecision) {
        let dir = tempfile::tempdir().unwrap();
        // The store opens FIRST, as proxd's does: on Windows it takes the empty
        // directory into owner + SYSTEM custody (gortyn/phase-8 review W44), and
        // a directory files were written into before that refuses.
        let store = proxenos_store::Store::open(dir.path()).await.unwrap();
        let key_path = dir.path().join("mesh/transport.key");
        // K's key FIRST, so its endpoint id is known before the snapshot is
        // signed — otherwise the seat would need a second epoch to be
        // admitted and the test would be pinning re-enrollment.
        let seat_ep = load_or_create_transport_key(&key_path)
            .expect("seat transport key")
            .endpoint_id();
        let mut seed = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
        let dialer_sk = iroh::SecretKey::from_bytes(&seed);
        let dialer_ep: MeshId = *dialer_sk.public().as_bytes();

        let root = MeshRoot::generate();
        let root_pub = root.root_public_sec1();
        let snap = snapshot_bytes(&root, &[(seat_ep, SEAT), (dialer_ep, PEER)]);
        let root_pub_path = dir.path().join("root-pub.sec1");
        let snapshot_path = dir.path().join("snapshot.bin");
        std::fs::write(&root_pub_path, &root_pub).unwrap();
        std::fs::write(&snapshot_path, &snap).unwrap();

        let audit = Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
        // The daemon's wiring shape: ONE membership handle, allocated here,
        // read by the plane and written by the supervisor's install gate.
        let membership = Arc::new(RwLock::new(AuthorizedSet::default()));
        let plane = Arc::new(GrantPlane::new(
            Arc::new(proxenos_kernel::SqliteGrantLedger::new(
                store.pool().clone(),
            )),
            membership.clone(),
            seat_ep,
            Some(proxenos_types::UserId(USER.parse().unwrap())),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            EnforcePosture::On,
        ));

        let listener = FakeAgentListener::bind(dir.path());
        let socket_path = listener.path().to_path_buf();
        let upstream = spawn_held_upstream(listener);
        let key = TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]);

        let cfg = MeshConfig {
            root_pub_path,
            snapshot_path,
            kept_list: None,
            root_sha256: None,
            transport_key_path: key_path.clone(),
            capability_key_path: key_path.with_file_name("capability.key"),
            policy: VerifierPolicy::AllowDevSoftware,
            relay_urls: vec![],
            relay_selection: None,
            relay_auth_token: None,
            managed_relay_suffixes: vec![],
            entitlement_refresh: None,
            // Never fires within a run: teardown attribution must be the
            // sweep's, not a keepalive's.
            keepalive: KeepaliveConfig {
                interval: Duration::from_secs(600),
                degraded_misses: 2,
                gone_misses: 4,
            },
            // Fast enough that the TICK is not what a test waits on. An
            // install WAKES the sweep; the tick is only the backstop, and a
            // detach has no wake at all.
            poll_interval: Duration::from_millis(50),
            static_peers: vec![],
            coordinators: vec![],
            lan_discovery: false,
            loopback_only: true,
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: None,
            ssh_agent_handler: Some(Arc::new(KernelSshAgentHandler::new(
                plane.clone(),
                audit.clone(),
                Arc::new(proxenos_kernel::ssh::SshPinStore::new(dir.path())),
                socket_path,
                seat_ep,
                tokio_util::task::TaskTracker::new(),
            ))),
            keryx_handler: None,
            advertise_inference: false,
            serve_coordinator: false,
            authorized: Some(membership.clone()),
        };
        let sup = MeshSupervisor::start(cfg).await.expect("supervisor start");
        // The boot install ran synchronously inside `start()`, so the seat can
        // already name itself — which the grant install below needs.
        assert_eq!(plane.seat_device_uuid().as_deref(), Some(SEAT));
        let sweep = sup.grant_sweep_client();
        let hints = sup.bound_sockets();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        if named {
            install_grant(&plane, &root, 1, &key);
        } else {
            let set = root
                .sign_grant_set(GRANT_SET_PROFILE_V1, 1, now_unix(), None, None, vec![])
                .unwrap();
            plane.install_if_greater(verify_grant_set(&set, &root_pub, SEAT).unwrap());
        }

        let dialer_set = AuthorizedSet::from_snapshot(
            &proxenos_mesh_cert::SignedSnapshot::decode(snap.as_slice()).unwrap(),
            &root_pub,
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .expect("dialer set");
        let dialer = Arc::new(
            IrohTransport::bind_local(
                dialer_sk,
                vec![],
                AdmissionHook::new(Arc::new(RwLock::new(dialer_set))),
            )
            .await
            .expect("dialer bind")
            .0,
        );
        let conn = tokio::time::timeout(
            PATIENCE,
            dialer.dial_for_test(seat_ep, &hints, SSH_AGENT_ALPN),
        )
        .await
        .expect("dial within patience")
        .expect("dial the key-holding seat");
        let mut stream = conn.open_stream().await.expect("open an agent stream");
        write_frame(
            &mut stream,
            &AgentOpenFrame {
                correlation_id: "00000000-0000-4000-8000-0000000c0de1".into(),
                principal: Some(AttestedPrincipalProto {
                    sandbox_id: "00000000-0000-4000-8000-00000005b0c5".into(),
                    recipe_content_hash: String::new(),
                }),
            },
        )
        .await;
        let decision: AgentDecision = read_mesh_frame(&mut stream)
            .await
            .expect("a valid decision frame")
            .expect("a decision frame");

        let rig = Self {
            conn,
            stream,
            upstream,
            plane,
            audit,
            membership,
            root,
            sweep,
            key,
            seat_ep,
            token,
            run,
            _dir: dir,
            _store: store,
            _dialer: dialer,
        };
        (rig, decision)
    }

    async fn send_sign(&mut self) {
        let mut message = vec![kind::SIGN_REQUEST];
        message.extend_from_slice(
            &encode_sign_request(&self.key.public_blob(), &sshsig("git"), 0).bytes,
        );
        write_frame(
            &mut self.stream,
            &AgentFrame {
                body: Some(agent_frame::Body::Request(AgentRequest { message })),
            },
        )
        .await;
    }

    /// Timeouts and malformed frames are faults, never evidence of closure.
    async fn next_outcome(&mut self, within: Duration) -> Result<Option<AgentFrame>, ReadFault> {
        let deadline = tokio::time::Instant::now() + within;
        loop {
            let frame = match tokio::time::timeout_at(
                deadline,
                read_mesh_frame::<AgentFrame>(&mut self.stream),
            )
            .await
            {
                Err(_) => return Err(ReadFault::TimedOut),
                Ok(frame) => frame?,
            };
            match frame {
                Some(frame) if matches!(frame.body, Some(agent_frame::Body::Progress(_))) => {
                    continue;
                }
                frame => return Ok(frame),
            }
        }
    }

    async fn assert_connection_closed(&self, reason: &[u8]) {
        let cause = tokio::time::timeout(PATIENCE, self.conn.closed())
            .await
            .expect("the QUIC connection must actually close; silence is not closure");
        assert_eq!(
            cause,
            proxenos_ipc::CloseCause::Peer {
                code: 2,
                reason: reason.to_vec()
            }
        );
    }

    async fn assert_no_reply_on_closed_stream(&mut self) {
        let outcome = self.next_outcome(QUIET).await;
        assert!(
            matches!(outcome, Ok(None) | Err(ReadFault::Io)),
            "a closed connection must terminate the stream without any frame; got {outcome:?}"
        );
    }

    /// The control every leg runs first: one sign that IS served. Without it a
    /// refusal below could come from a rig that never worked.
    async fn serve_one(&mut self) {
        self.send_sign().await;
        tokio::time::timeout(PATIENCE, self.upstream.entered.notified())
            .await
            .expect("the control sign must reach the upstream");
        self.upstream.release.notify_waiters();
        let frame = self
            .next_outcome(PATIENCE)
            .await
            .expect("the control sign must be readable")
            .expect("the control sign must be answered");
        assert!(
            matches!(frame.body, Some(agent_frame::Body::Reply(_))),
            "the control leg must be SERVED"
        );
        // The instrument the unnamed-peer pin reads as zero fires here.
        assert_eq!(
            self.upstream
                .accepted
                .load(std::sync::atomic::Ordering::SeqCst),
            1,
            "a served sign is one upstream connection"
        );
    }

    /// Revoke by OMISSION: a newer grant set with no records. Membership is
    /// UNTOUCHED, so only the grant-coverage clause can close the connection.
    fn omit(&self) {
        let now = now_unix();
        let set = self
            .root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 2, now, None, None, vec![])
            .unwrap();
        self.plane.install_if_greater(
            verify_grant_set(&set, &self.root.root_public_sec1(), SEAT).unwrap(),
        );
    }

    /// Revoke by DEVICE DETACH: a newer snapshot without the dialer. The grant
    /// records are untouched, so only the membership clause can close it.
    fn detach(&self) {
        let snap = snapshot_bytes(&self.root, &[(self.seat_ep, SEAT)]);
        *self.membership.write().unwrap() = AuthorizedSet::from_snapshot(
            &proxenos_mesh_cert::SignedSnapshot::decode(snap.as_slice()).unwrap(),
            &self.root.root_public_sec1(),
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .expect("detached snapshot");
    }

    /// What K's chain holds once the held upstream has been released: the
    /// held sign's verdict (it was past it), NO `agent.request` row — a
    /// signature that reached the wire after the revocation would have one —
    /// and exactly one close row for the stream, carrying that one request,
    /// closed `mesh_closed` because the sweep is the seat's own close.
    ///
    /// The dialer-side reads above cannot see this: its stream is closed, so
    /// a seat that kept serving under a closing connection writes its reply
    /// into nothing and its row into the chain. Only the chain tells.
    async fn assert_k_released_nothing(&self) {
        let closed = |audit: Arc<SqliteAuditLog>| async move {
            decode::<proxenos_proto::audit::AgentConnectionClosedPayload>(
                &audit,
                "agent.connection_closed",
            )
            .await
        };
        let deadline = tokio::time::Instant::now() + PATIENCE;
        while closed(self.audit.clone()).await.is_empty() {
            assert!(
                tokio::time::Instant::now() < deadline,
                "K never wrote the stream's close row"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // A served row would land BEFORE the close row (the session's `ended`
        // runs after its request); a short settle covers a detached append.
        tokio::time::sleep(Duration::from_millis(200)).await;
        let allowed =
            decode::<proxenos_proto::audit::GrantAllowedPayload>(&self.audit, "grant.allowed")
                .await;
        assert_eq!(allowed.len(), 1, "the held sign was past its verdict");
        let requests = decode::<AgentRequestPayload>(&self.audit, "agent.request").await;
        assert!(
            requests.is_empty(),
            "K recorded a request after the revocation: {requests:?}"
        );
        let closed = closed(self.audit.clone()).await;
        assert_eq!(closed.len(), 1, "{closed:?}");
        assert_eq!(
            (closed[0].reason.as_str(), closed[0].requests),
            ("mesh_closed", 1),
            "{closed:?}"
        );
    }

    async fn shutdown(self) {
        self.token.cancel();
        let _ = tokio::time::timeout(PATIENCE, self.run).await;
        self.upstream.task.abort();
    }
}

// ---- gortyn/8.2: the tenant on every platform ----

/// **gortyn/8.2 P8-14, and P8-15's rig twin — on EVERY lane, Windows
/// included, where the handler's upstream is a pipe.** With the handler
/// configured the tenant is OFFERED: a member's `proxenos/ssh-agent/1` dial forms
/// a connection (`boot` expects it; with `ssh_agent_handler: None` the same dial
/// is refused at the handshake — the mesh crate's
/// `agent_alpn_binds_fail_closed_on_a_configured_handler`). With no record
/// naming the dialer, the open is refused `no_matching_grant`; the seat
/// records the PEER's verdict on its own chain (`grant.denied`, `ssh_signing`,
/// the dialer's device uuid, the presenting endpoint); and the upstream is
/// never even connected. The served control is G6's own legs, which reach
/// the same upstream through the same dial.
#[tokio::test]
async fn the_tenant_is_offered_and_refuses_an_unnamed_peer_before_any_upstream_contact() {
    let (rig, decision) = G6::boot(false).await;
    match decision.body {
        Some(agent_decision::Body::Refused(refused)) => {
            assert_eq!(refused.reason, "no_matching_grant");
        }
        other => panic!("a peer no record names must be refused at open: {other:?}"),
    }
    let deadline = tokio::time::Instant::now() + PATIENCE;
    let denied = loop {
        let denied =
            decode::<proxenos_proto::audit::GrantDeniedPayload>(&rig.audit, "grant.denied").await;
        if !denied.is_empty() {
            break denied;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the seat never recorded the refusal"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(denied.len(), 1, "{denied:?}");
    assert_eq!(denied[0].reason, "no_matching_grant");
    assert_eq!(denied[0].enforcement_point, "ssh_signing");
    assert_eq!(
        denied[0].peer_device_uuid, PEER,
        "a PEER requester's verdict"
    );
    assert!(!denied[0].advisory, "a peer is enforced at every posture");
    assert!(!denied[0].presenting_endpoint_id.is_empty());
    assert_eq!(
        rig.upstream
            .accepted
            .load(std::sync::atomic::Ordering::SeqCst),
        0,
        "the refusal must precede any upstream contact"
    );
    assert!(rig.upstream.seen.lock().unwrap().is_empty());
    rig.shutdown().await;
}

// ---- the four legs ----

/// **Ordering 1, OMISSION.** Revoke, then request: the next sign is refused
/// and never reaches the upstream.
#[tokio::test]
async fn g6_omission_refuses_the_next_request() {
    let mut rig = G6::start().await;
    rig.serve_one().await;
    let contacted = rig.upstream.seen.lock().unwrap().len();

    rig.omit();
    rig.send_sign().await;
    match rig.next_outcome(PATIENCE).await {
        Ok(Some(AgentFrame {
            body: Some(agent_frame::Body::Refused(refused)),
        })) => assert_eq!(
            refused.reason, "no_matching_grant",
            "an omitted record refuses the next request"
        ),
        // The per-request naming gate answers `RefusedThenEnd`, so an ended
        // stream is the same outcome arriving a beat earlier.
        Ok(None) | Err(ReadFault::Io) => rig.assert_connection_closed(b"grant-revoked").await,
        other => panic!("expected a refusal or an ended stream, got {other:?}"),
    }
    assert_eq!(
        rig.upstream.seen.lock().unwrap().len(),
        contacted,
        "a refused request must never reach the upstream"
    );
    rig.shutdown().await;
}

/// **Ordering 2, OMISSION — the gate's sharp end.** Revoke DURING an in-flight
/// request: the upstream is held past the verdict and past the key record, the
/// omission installs, the connection closes, and no signature is released —
/// before OR after the upstream is let go.
#[tokio::test]
async fn g6_omission_releases_no_signature_after_the_close() {
    let mut rig = G6::start().await;

    rig.send_sign().await;
    tokio::time::timeout(PATIENCE, rig.upstream.entered.notified())
        .await
        .expect("the sign must reach the upstream");
    assert_eq!(
        *rig.upstream.seen.lock().unwrap(),
        vec![kind::SIGN_REQUEST],
        "a signature is genuinely in flight, which is what makes the rest of \
         this test mean anything"
    );

    rig.omit();
    rig.sweep.grant_set_installed().await;

    rig.assert_connection_closed(b"grant-revoked").await;
    rig.assert_no_reply_on_closed_stream().await;
    rig.upstream.release.notify_waiters();
    rig.assert_no_reply_on_closed_stream().await;
    rig.assert_k_released_nothing().await;
    rig.shutdown().await;
}

/// **Ordering 1, DETACH.** A detached dialer resolves to no requester at all,
/// so the next request is refused — by membership, with the grant records
/// untouched.
#[tokio::test]
async fn g6_detach_refuses_the_next_request() {
    let mut rig = G6::start().await;
    rig.serve_one().await;
    let contacted = rig.upstream.seen.lock().unwrap().len();

    rig.detach();
    rig.send_sign().await;
    match rig.next_outcome(PATIENCE).await {
        Ok(Some(AgentFrame {
            body: Some(agent_frame::Body::Refused(refused)),
        })) => {
            assert_eq!(refused.reason, "peer_not_member")
        }
        // Membership teardown closes the whole CONNECTION, so the stream
        // ending first is the same revocation by the other mechanism — and on
        // detach that mechanism is independently effective, which is exactly
        // what distinguishes this leg from the omission one.
        Ok(None) | Err(ReadFault::Io) => rig.assert_connection_closed(b"revoked").await,
        other => panic!("expected a refusal or an ended stream, got {other:?}"),
    }
    assert_eq!(
        rig.upstream.seen.lock().unwrap().len(),
        contacted,
        "a refused request must never reach the upstream"
    );
    rig.shutdown().await;
}

/// **Ordering 2, DETACH.** The membership clause closes the connection
/// independently of any key record — a connection with no recorded keys would
/// be torn down the same way — and no signature is released afterwards.
#[tokio::test]
async fn g6_detach_releases_no_signature_after_the_close() {
    let mut rig = G6::start().await;

    rig.send_sign().await;
    tokio::time::timeout(PATIENCE, rig.upstream.entered.notified())
        .await
        .expect("the sign must reach the upstream");

    rig.detach();

    rig.assert_connection_closed(b"revoked").await;
    rig.assert_no_reply_on_closed_stream().await;
    rig.upstream.release.notify_waiters();
    rig.assert_no_reply_on_closed_stream().await;
    rig.assert_k_released_nothing().await;
    rig.shutdown().await;
}

// ---- plumbing ----

async fn decode<P: proxenos_audit::AuditPayload + Default>(
    audit: &SqliteAuditLog,
    kind: &str,
) -> Vec<P> {
    audit
        .query(AuditQuery::default())
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.event_kind == kind)
        .map(|e| P::decode(e.payload.as_slice()).unwrap())
        .collect()
}

fn snapshot_bytes(root: &MeshRoot, members: &[(MeshId, &str)]) -> Vec<u8> {
    let now = now_unix();
    let certs: Vec<_> = members
        .iter()
        .map(|(id, uuid)| {
            root.mint(CertPayload {
                endpoint_id: id.to_vec(),
                device_uuid: (*uuid).to_owned(),
                chain_depth: 1,
                not_before_unix: now - 60,
                not_after_unix: now + 3600,
                // Keyed: the keyless rule (coordinator-roles part 1) refuses
                // a member with an empty slot on every protocol but
                // coordination.
                capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                    .public_bytes()
                    .to_vec(),
                ..Default::default()
            })
            .expect("mint")
        })
        .collect();
    root.sign_snapshot(1, &certs, &[])
        .expect("sign snapshot")
        .encode_to_vec()
}

fn install_grant(plane: &Arc<GrantPlane>, root: &MeshRoot, seq: u64, key: &TestKey) {
    let now = now_unix();
    let binding = Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: false,
        requester_device_uuids: vec![PEER.into()],
        key_fingerprints: vec![Fingerprint::of_blob(&key.public_blob()).to_string()],
        kinds: vec!["sshsig".into()],
        sshsig_namespaces: vec!["git".into()],
        ..Default::default()
    });
    let record = root
        .mint_grant_record(
            GRANT_SSH_SIGNING_PROFILE_V1,
            GrantRecordPayload {
                format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                grant_id: "g6".into(),
                subject_user: USER.into(),
                seat_device_uuid: SEAT.into(),
                class: GRANT_SSH_SIGNING_PROFILE_V1.class(),
                binding: encode_binding(&binding).unwrap(),
                not_before_unix: now - 60,
                expires_at_unix: now + 3600,
                use_count: None,
                human_in_loop: false,
            },
        )
        .unwrap();
    let set = root
        .sign_grant_set(GRANT_SET_PROFILE_V1, seq, now, None, None, vec![record])
        .unwrap();
    plane.install_if_greater(verify_grant_set(&set, &root.root_public_sec1(), SEAT).unwrap());
}

async fn write_frame<M: prost::Message>(stream: &mut Box<dyn proxenos_ipc::MeshStream>, msg: &M) {
    let body = msg.encode_to_vec();
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(&body);
    stream.write_all(&out).await.expect("write a frame");
    stream.flush().await.expect("flush");
}

#[derive(Debug)]
enum ReadFault {
    Io,
    Malformed,
    TimedOut,
}

async fn read_mesh_frame<M: prost::Message + Default>(
    stream: &mut Box<dyn proxenos_ipc::MeshStream>,
) -> Result<Option<M>, ReadFault> {
    let mut header = [0u8; 4];
    match stream.read(&mut header[..1]).await {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(_) => return Err(ReadFault::Io),
    }
    // Once any frame byte arrives, truncation is a malformed frame rather
    // than a clean close that could satisfy the no-reply assertion.
    stream
        .read_exact(&mut header[1..])
        .await
        .map_err(|_| ReadFault::Malformed)?;
    let len = u32::from_be_bytes(header);
    if len > proxenos_mesh::ssh_agent::AGENT_MAX_FRAME_LEN {
        return Err(ReadFault::Malformed);
    }
    let mut body = Zeroizing::new(vec![0u8; len as usize]);
    stream
        .read_exact(&mut body)
        .await
        .map_err(|_| ReadFault::Malformed)?;
    M::decode(body.as_slice())
        .map(Some)
        .map_err(|_| ReadFault::Malformed)
}

#[tokio::test]
async fn g6_silence_is_a_timeout_not_evidence_of_closure() {
    let mut rig = G6::start().await;
    assert!(
        matches!(
            rig.next_outcome(Duration::from_millis(20)).await,
            Err(ReadFault::TimedOut)
        ),
        "an idle live connection must report timeout, not EOF"
    );
    rig.shutdown().await;
}

#[tokio::test]
async fn g6_partial_or_malformed_frames_are_not_clean_eof() {
    for bytes in [vec![0], vec![0, 0, 0, 1, 0xff]] {
        let (mut client, server) = tokio::io::duplex(64);
        let mut stream: Box<dyn proxenos_ipc::MeshStream> =
            Box::new(proxenos_ipc::PlainMeshStream::new(server));
        client.write_all(&bytes).await.unwrap();
        client.shutdown().await.unwrap();
        assert!(matches!(
            read_mesh_frame::<AgentFrame>(&mut stream).await,
            Err(ReadFault::Malformed)
        ));
    }
}
