// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The grant set handed over between two real seats on loopback, with the task that
//! installs it (`future/0102`, commit 6).

use super::tests::{cert, logged, plane_with};
use super::*;

use std::path::PathBuf;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use prost::Message as _;
use proxenos_audit::{AuditEntry, AuditError, AuditEvent, AuditQuery, ChainVerification};
use proxenos_mesh::keryx::MAX_GIFT_LEN;
use proxenos_mesh::{
    KeepaliveConfig, KeryxClient, KeryxError, MeshConfig, MeshSupervisor, StaticPeer,
    load_or_create_capability_key, load_or_create_transport_key,
};
use proxenos_mesh_cert::{
    DeviceCert, GRANT_SET_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1, GrantRecord,
    GrantRecordPayload, GrantSet, MeshRoot, VerifierPolicy, verify_grant_set,
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::grants::{KEPT_SET_FILE, PeerSets, SetRecord, keep_grant_set, now_unix};

const PATIENCE: Duration = Duration::from_secs(20);
const A: &str = "00000000-0000-4000-8000-0000000000ea";
const B: &str = "00000000-0000-4000-8000-0000000000eb";

/// An audit log that can lose its rows, or hold each back until a permit comes.
#[derive(Default)]
struct Rows {
    rows: Mutex<Vec<AuditEvent>>,
    fails: AtomicBool,
    held: Option<Semaphore>,
    /// A row has come, held or not.
    reached: AtomicBool,
}

impl Rows {
    fn all<P: proxenos_audit::AuditPayload + Default>(&self) -> Vec<P> {
        let rows = self.rows.lock().unwrap();
        let rows = rows.iter().filter(|row| row.kind == P::KIND);
        rows.map(|row| P::decode(row.payload.as_slice()).unwrap())
            .collect()
    }

    fn count(&self) -> usize {
        self.rows.lock().unwrap().len()
    }
}

#[async_trait::async_trait]
impl AuditLog for Rows {
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
        self.reached.store(true, Ordering::SeqCst);
        if let Some(held) = &self.held {
            held.acquire().await.unwrap().forget();
        }
        if self.fails.load(Ordering::SeqCst) {
            return Err(AuditError::ChainBroken(0));
        }
        let entry = AuditEntry {
            id: uuid::Uuid::now_v7(),
            sequence: self.count() as u64,
            timestamp: time::OffsetDateTime::now_utc(),
            event_kind: event.kind.clone(),
            actor_user: event.actor_user,
            actor_session: event.actor_session,
            actor_task: event.actor_task,
            actor_sandbox: event.actor_sandbox,
            payload: event.payload.clone(),
        };
        self.rows.lock().unwrap().push(event);
        Ok(entry)
    }
    async fn query(&self, _: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
        unreachable!("the rows are read directly")
    }
    async fn verify_chain(&self, _: bool) -> Result<ChainVerification, AuditError> {
        unreachable!("no chain here")
    }
}

/// proxd's handler, which a test can have say another number than its set has, or give
/// other bytes; and when the peer was to be asked again.
struct Seen {
    handler: KernelKeryxHandler,
    says: Option<u64>,
    gives: Option<Vec<u8>>,
    again: Mutex<Vec<u64>>,
}

#[async_trait::async_trait]
impl KeryxHandler for Seen {
    fn grant(&self) -> Vec<u8> {
        self.handler.grant()
    }
    async fn judge(
        &self,
        peer: MeshId,
        set: AuthorizedSet,
        envelope: CapabilityEnvelope,
    ) -> Result<(), &'static str> {
        self.handler.judge(peer, set, envelope).await
    }
    async fn state(&self, peer: MeshId, set: AuthorizedSet) -> State {
        let mut state = self.handler.state(peer, set).await;
        if let (Some(says), Some(set)) = (self.says, &mut state.set) {
            set.seq = Some(says);
        }
        state
    }
    async fn heard(&self, peer: MeshId, key: &[u8], heard: Heard) {
        self.handler.heard(peer, key, heard).await;
    }
    fn ask_again(&self, peer: MeshId, after: Duration) {
        self.again.lock().unwrap().push(after.as_secs());
        self.handler.ask_again(peer, after);
    }
    fn handed_over(&self, payload_sha256: [u8; 32]) {
        self.handler.handed_over(payload_sha256);
    }
    fn takes_sets(&self) -> bool {
        self.handler.takes_sets()
    }
    fn take_set(&self, set: HandedSet) {
        self.handler.take_set(set);
    }
    fn set_to_give(&self) -> Option<SetToGive> {
        let mut set = self.handler.set_to_give()?;
        if let Some(bytes) = &self.gives {
            set.bytes = bytes.as_slice().into();
        }
        Some(set)
    }
    async fn giving_set(&self, peer: MeshId, seq: u64, payload_sha256: [u8; 32]) {
        self.handler.giving_set(peer, seq, payload_sha256).await;
    }
}

/// One root, and the folders and certificates of the seats A and B.
struct World {
    root: MeshRoot,
    dirs: [tempfile::TempDir; 2],
    ids: [MeshId; 2],
    certs: Vec<DeviceCert>,
}

/// What a seat has, and what it does.
struct Has {
    list: u64,
    set: Vec<u8>,
    gives_signed_state: bool,
    /// Its first offer has ended.
    judges: bool,
    /// The installing task runs; otherwise the test gets what it would get.
    installs: bool,
    says: Option<u64>,
    gives: Option<Vec<u8>>,
    audit: Rows,
}

impl Has {
    fn set(set: Vec<u8>) -> Self {
        Self {
            list: 7,
            set,
            gives_signed_state: true,
            judges: true,
            installs: true,
            says: None,
            gives: None,
            audit: Rows::default(),
        }
    }
}

struct Holder {
    plane: Arc<GrantPlane>,
    authorized: Arc<RwLock<AuthorizedSet>>,
    record: SetRecord,
    seen: Arc<Seen>,
    asked: Arc<Asked>,
    /// Whether the seat's list file was polled after this time.
    polled_after: Box<dyn Fn(Option<tokio::time::Instant>) -> bool + Send + Sync>,
    audit: Arc<Rows>,
    keryx: KeryxClient,
    stop: CancellationToken,
    run: tokio::task::JoinHandle<()>,
    /// `None` while the installing task runs.
    waiting: Option<(PeerSets, mpsc::Receiver<HandedSet>)>,
    stop_sets: CancellationToken,
    sets: Option<tokio::task::JoinHandle<()>>,
    kept: PathBuf,
}

impl World {
    fn new() -> Self {
        let root = MeshRoot::generate();
        let dirs = [(); 2].map(|()| tempfile::tempdir().unwrap());
        let mut certs = Vec::new();
        let ids = [0, 1].map(|n: usize| {
            crate::custody_dir(dirs[n].path());
            let mesh = dirs[n].path().join("mesh");
            let id = load_or_create_transport_key(&mesh.join("transport.key"));
            let id = id.unwrap().endpoint_id();
            let key = load_or_create_capability_key(&mesh.join("capability.key"));
            let key = key.unwrap().public_bytes().to_vec();
            certs.push(cert(&root, id, [A, B][n], key, now_unix()));
            id
        });
        Self {
            root,
            dirs,
            ids,
            certs,
        }
    }

    fn records(&self, ids: impl IntoIterator<Item = String>) -> Vec<GrantRecord> {
        let binding = proxenos_grants::binding::encode_binding(
            &proxenos_grants::binding::Binding::SshAdmissionV1(
                proxenos_grants::binding::SshAdmissionBindingV1 {
                    dialer_device_uuids: vec![B.into()],
                    target_services: vec!["ssh".into()],
                },
            ),
        );
        let binding = binding.unwrap();
        let mint = |grant_id| {
            let payload = GrantRecordPayload {
                format_version: GRANT_SSH_ADMISSION_PROFILE_V1.format_version(),
                grant_id,
                subject_user: "00000000-0000-4000-8000-0000000000aa".into(),
                seat_device_uuid: A.into(),
                class: proxenos_grants::GrantClass::SshAdmission.discriminant(),
                binding: binding.clone(),
                not_before_unix: now_unix() - 60,
                expires_at_unix: now_unix() + 3600,
                use_count: None,
                human_in_loop: false,
            };
            let profile = GRANT_SSH_ADMISSION_PROFILE_V1;
            self.root.mint_grant_record(profile, payload).unwrap()
        };
        ids.into_iter().map(mint).collect()
    }

    /// Set `seq` with one grant of this name; `scope` is the seat that it is for.
    fn set_for(&self, seq: u64, grant: &str, scope: Option<&str>) -> Vec<u8> {
        let records = self.records([grant.to_owned()]);
        let set =
            self.root
                .sign_grant_set(GRANT_SET_PROFILE_V1, seq, now_unix(), scope, None, records);
        set.unwrap().encode_to_vec()
    }

    fn set(&self, seq: u64) -> Vec<u8> {
        self.set_for(seq, "g-1", None)
    }

    /// Two running seats, A and B; only `dialer` knows where the other is.
    async fn holders(&self, dialer: usize, has: [Has; 2]) -> [Holder; 2] {
        let [a, b] = has;
        if dialer == 0 {
            let (b, at) = self.holder(1, b, None).await;
            [self.holder(0, a, Some((1, at))).await.0, b]
        } else {
            let (a, at) = self.holder(0, a, None).await;
            let b = self.holder(1, b, Some((0, at))).await.0;
            [a, b]
        }
    }

    async fn holder(
        &self,
        n: usize,
        has: Has,
        peer: Option<(usize, Vec<std::net::SocketAddr>)>,
    ) -> (Holder, Vec<std::net::SocketAddr>) {
        let dir = self.dirs[n].path();
        let mesh = dir.join("mesh");
        let root_pub = self.root.root_public_sec1();
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let plane = plane_with(self.ids[n], authorized.clone());
        let audit = Arc::new(has.audit);
        let (keeper, writer) = keep_grant_set(&mesh);
        tokio::spawn(writer);
        let asked = Arc::new(Asked::new(Arc::default()));
        let (tx, rx) = mpsc::channel(1);
        let serves = Serves {
            ssh: false,
            ssh_agent: false,
            signed_state: has.gives_signed_state,
        };
        let seen = Arc::new(Seen {
            handler: KernelKeryxHandler::new(
                plane.clone(),
                keeper.record().clone(),
                SavedList::default(),
                asked.clone(),
                audit.clone(),
                self.ids[n],
                serves,
                tx,
            ),
            says: has.says,
            gives: has.gives,
            again: Mutex::default(),
        });
        let list = self.root.sign_snapshot(has.list, &self.certs, &[]).unwrap();
        let paths = ["root-pub.sec1", "snapshot.bin"].map(|name| dir.join(name));
        std::fs::write(&paths[0], &root_pub).unwrap();
        std::fs::write(&paths[1], list.encode_to_vec()).unwrap();
        let [root_pub_path, snapshot_path] = paths;
        let static_peers = peer.into_iter().map(|(peer, hints)| StaticPeer {
            id: self.ids[peer],
            relay_url: None,
            hints,
        });
        let supervisor = MeshSupervisor::start(MeshConfig {
            root_pub_path,
            snapshot_path,
            kept_list: None,
            root_sha256: None,
            transport_key_path: mesh.join("transport.key"),
            capability_key_path: mesh.join("capability.key"),
            policy: VerifierPolicy::AllowDevSoftware,
            relay_urls: vec![],
            relay_selection: None,
            relay_auth_token: None,
            managed_relay_suffixes: vec![],
            entitlement_refresh: None,
            keepalive: KeepaliveConfig {
                interval: Duration::from_secs(600),
                degraded_misses: 2,
                gone_misses: 4,
            },
            poll_interval: Duration::from_secs(3600),
            static_peers: static_peers.collect(),
            coordinators: vec![],
            lan_discovery: false,
            loopback_only: true,
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: None,
            ssh_agent_handler: None,
            keryx_handler: Some(seen.clone()),
            advertise_inference: false,
            serve_coordinator: false,
            authorized: Some(authorized.clone()),
        });
        let supervisor = supervisor.await.unwrap();
        let at = supervisor.bound_sockets();

        let verified = GrantSet::decode(has.set.as_slice()).unwrap();
        let verified = verify_grant_set(&verified, &root_pub, [A, B][n]).unwrap();
        let (seq, payload_sha256) = (verified.seq(), verified.payload_sha256());
        plane.install_if_greater(verified);
        keeper.record().set_in_force(SetToGive {
            bytes: has.set.into(),
            seq,
            payload_sha256,
            installed_at: None,
        });
        if has.judges {
            plane.open_to_peers(Some(payload_sha256));
        }
        let record = keeper.record().clone();
        let peer_sets = PeerSets::new(
            plane.clone(),
            audit.clone(),
            root_pub,
            Some(supervisor.grant_sweep_client()),
            false,
            keeper,
            asked.clone(),
        );
        let (stop, stop_sets) = (CancellationToken::new(), CancellationToken::new());
        let mut holder = Holder {
            plane,
            authorized,
            record,
            seen,
            asked,
            polled_after: Box::new(supervisor.list_was_polled_after()),
            audit,
            keryx: supervisor.keryx_client(),
            run: tokio::spawn(supervisor.run(stop.clone())),
            stop,
            waiting: Some((peer_sets, rx)),
            stop_sets,
            sets: None,
            kept: mesh.join(KEPT_SET_FILE),
        };
        if has.installs {
            holder.install();
        }
        (holder, at)
    }
}

impl Holder {
    /// Start the installing task.
    fn install(&mut self) {
        let (peer_sets, rx) = self.waiting.take().unwrap();
        self.sets = Some(tokio::spawn(peer_sets.run(rx, self.stop_sets.clone())));
    }

    async fn ask(&self, uuid: &str) -> Result<State, KeryxError> {
        let asked = self.keryx.exchange(uuid.to_owned());
        let answer = tokio::time::timeout(PATIENCE, asked).await;
        answer.expect("the exchange ends")
    }

    fn seq(&self) -> Option<u64> {
        self.plane.installed().map(|set| set.seq())
    }

    fn again(&self) -> Vec<u64> {
        self.seen.again.lock().unwrap().clone()
    }

    async fn until(&self, what: &str, done: impl Fn(&Self) -> bool) {
        let waited = tokio::time::timeout(PATIENCE, async {
            while !done(self) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        waited.await.unwrap_or_else(|_| panic!("never: {what}"));
    }

    async fn stop(self) {
        self.stop.cancel();
        self.stop_sets.cancel();
        self.run.await.unwrap();
        if let Some(sets) = self.sets {
            sets.await.unwrap();
        }
    }
}

/// One exchange between A and B that `dialer` begins.
async fn exchange(holders: &[Holder; 2], dialer: usize) -> State {
    let answer = holders[dialer].ask([B, A][dialer]).await;
    answer.expect("both proofs hold")
}

/// Test 12. The newer set is in force on the other seat after one exchange, whichever
/// dialed, and saved there; each side has its row.
#[tokio::test]
async fn a_newer_set_is_in_force_and_saved_on_the_other_seat() {
    for dialer in [0, 1] {
        let world = World::new();
        let newer = world.set(6);
        let has = [Has::set(newer.clone()), Has::set(world.set(5))];
        let holders = world.holders(dialer, has).await;
        let said = exchange(&holders, dialer).await;
        assert_eq!(said.set.unwrap().seq, Some(6));
        let [a, b] = &holders;
        assert_eq!((a.seq(), b.seq()), (Some(6), Some(6)));
        b.until("the kept file", |b| {
            std::fs::read(&b.kept).is_ok_and(|kept| kept == newer)
        })
        .await;
        let rows = b.audit.all::<audit_proto::GrantSetInstalledPayload>();
        assert_eq!((b.audit.count(), rows.len()), (1, 1));
        assert_eq!((rows[0].seq, rows[0].source.as_str()), (6, "peer"));
        assert_eq!(rows[0].peer_device_uuid, A);
        assert_eq!(a.audit.count(), 1);
        assert_eq!(
            a.audit.all::<audit_proto::MeshStoaServedPayload>(),
            [audit_proto::MeshStoaServedPayload {
                issuer_device_uuid: B.into(),
                issuer_endpoint_id: hex(&world.ids[1]),
                on_behalf_of_session: "00000000-0000-0000-0000-000000000000".into(),
                op: "serve_grant_set".into(),
                grant_set_seq: 6,
                ..Default::default()
            }]
        );
        assert!(a.again().is_empty() && b.again().is_empty());
    }
}

/// Test 12a. What a member put around a genuine set goes no further.
#[tokio::test]
async fn a_padded_set_is_kept_and_given_on_clean() {
    let world = World::new();
    let clean = world.set(6);
    let mut padded = clean.clone();
    // The field's tag takes two bytes, and its length four.
    let filler = vec![0; MAX_GIFT_LEN - clean.len() - 6];
    prost::encoding::bytes::encode(99, &filler, &mut padded);
    assert_eq!(padded.len(), MAX_GIFT_LEN, "INSTRUMENT: the file's length");
    let mut a = Has::set(clean.clone());
    a.gives = Some(padded);
    let holders = world.holders(1, [a, Has::set(world.set(5))]).await;
    exchange(&holders, 1).await;
    let b = &holders[1];
    assert_eq!(b.seq(), Some(6));
    let given = b.seen.set_to_give().unwrap();
    assert!(
        *given.bytes == *clean,
        "given on: {} bytes",
        given.bytes.len()
    );
    b.until("the kept file", |b| b.kept.exists()).await;
    let kept = std::fs::read(&b.kept).unwrap();
    assert!(kept == clean, "kept: {} bytes", kept.len());
}

/// Test 13, the exchange. While a seat's first offer has not ended it takes no set, and
/// asks the member that has a newer one again.
#[tokio::test]
async fn no_set_is_taken_before_the_first_offer_has_ended() {
    for dialer in [0, 1] {
        let world = World::new();
        let mut b = Has::set(world.set(5));
        b.judges = false;
        let holders = world.holders(dialer, [Has::set(world.set(6)), b]).await;
        exchange(&holders, dialer).await;
        let [a, b] = &holders;
        assert_eq!((b.seq(), b.audit.count(), a.audit.count()), (Some(5), 0, 0));
        assert_eq!(b.again(), [32]);
        b.plane.open_to_peers(None);
        exchange(&holders, dialer).await;
        assert_eq!(b.seq(), Some(6));
    }
}

/// Test 14b, P2. A set that is not the one its member said reaches no gate, also if it is
/// a newer one: it may belong to a list of which nothing was said. One that is old only
/// because this seat got a newer one meanwhile does, and is no fault of the member's.
#[tokio::test]
async fn a_set_that_is_not_the_one_said_is_not_installed() {
    let world = World::new();
    let own = world.set(5);
    for (at, said, given) in [
        ("an old one", 9, world.set(4)),
        ("this seat's own", 9, own.clone()),
        ("newer than this seat's", 9, world.set(6)),
        ("newer than the one said", 9, world.set(10)),
        ("the same number", 6, world.set_for(6, "g-2", None)),
    ] {
        let mut a = Has::set(world.set(said));
        a.gives = Some(given);
        let holders = world.holders(1, [a, Has::set(own.clone())]).await;
        exchange(&holders, 1).await;
        let b = &holders[1];
        assert_eq!((b.seq(), b.again()), (Some(5), vec![32]), "{at}");
        assert_eq!(b.audit.count(), 0, "{at}");
        assert_ne!(b.seen.set_to_give().unwrap().seq, 6, "{at}");
    }

    let mut b = Has::set(own);
    b.installs = false;
    let [_a, mut b] = world.holders(1, [Has::set(world.set(6)), b]).await;
    let asking = tokio::spawn({
        let keryx = b.keryx.clone();
        async move { keryx.exchange(A.to_owned()).await }
    });
    let (_, waiting) = b.waiting.as_mut().unwrap();
    let handed = waiting.recv().await.unwrap();
    let seven = GrantSet::decode(world.set(7).as_slice()).unwrap();
    let seven = verify_grant_set(&seven, &world.root.root_public_sec1(), B).unwrap();
    b.plane.install_if_greater(seven);
    judge(&mut b, handed).await;
    asking.await.unwrap().unwrap();
    assert_eq!((b.seq(), b.again()), (Some(7), vec![32]));
    let rows = b.audit.all::<audit_proto::GrantSetRejectedPayload>();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].reason.as_str(), rows[0].source.as_str()),
        ("rollback_refused", "peer")
    );
    assert_eq!((rows[0].current_seq, rows[0].candidate_seq), (7, 6));
    assert_eq!(rows[0].peer_device_uuid, A);
}

/// The installing task gets the set that the test took from its queue.
async fn judge(holder: &mut Holder, handed: HandedSet) {
    let (peer_sets, _rx) = holder.waiting.take().unwrap();
    let (tx, rx) = mpsc::channel(1);
    assert!(tx.try_send(handed).is_ok());
    drop(tx);
    peer_sets.run(rx, holder.stop_sets.clone()).await;
}

/// A set that the root signed for this seat and that this seat's gate refuses, here for a
/// cadence that the mint does not sign, is no fault of the member's, as with a list: it
/// may run another build, and a newer list from it is taken at once. It is one if the
/// number is below the one it said, or if the root did not sign it: then nothing is taken
/// from it for a while.
#[tokio::test]
async fn a_set_that_the_gate_refuses_is_not_the_members_fault() {
    use p256::ecdsa::signature::Signer as _;

    let root = p256::ecdsa::SigningKey::from_slice(&[0x42; 32]).unwrap();
    let root_pub = root.verifying_key().to_sec1_bytes().to_vec();
    let refused = |seq| {
        let (v1, now) = (GRANT_SET_PROFILE_V1, now_unix());
        let bytes = proxenos_mesh_cert::grant_set_signing_bytes(
            v1,
            seq,
            now,
            None,
            None,
            vec![],
            &root_pub,
        );
        let mut bytes = bytes.unwrap();
        // `refresh_interval_secs`, tag 7 and the payload's last: 0.
        bytes.extend_from_slice(&[0x38, 0x00]);
        let signature: p256::ecdsa::Signature = root.sign(&bytes);
        proxenos_mesh_cert::assemble_grant_set(v1, bytes, signature.to_bytes().to_vec()).unwrap()
    };
    let mut torn = refused(6);
    torn.root_sig[40] ^= 1;
    for (at, given, reason, its_fault) in [
        ("signed", refused(6), "zero_refresh_interval", false),
        ("too low", refused(4), "zero_refresh_interval", true),
        ("not signed", torn, "bad_signature", true),
    ] {
        let world = World::new();
        let mut a = Has::set(world.set(6));
        a.gives = Some(given.encode_to_vec());
        let mut b = Has::set(world.set(5));
        b.installs = false;
        let [_a, mut b] = world.holders(1, [a, b]).await;
        let asking = tokio::spawn({
            let keryx = b.keryx.clone();
            async move { keryx.exchange(A.to_owned()).await }
        });
        let (_, mut waiting) = b.waiting.take().unwrap();
        let mut handed = waiting.recv().await.unwrap();
        // It said this very set.
        if let Ok(signed) = proxenos_mesh_cert::grant_set_root_signature(&given) {
            handed.said_sha256 = signed.payload_sha256.to_vec();
        }
        // The same task, for the root whose key the test has.
        let dir = tempfile::tempdir().unwrap();
        let asked = Arc::new(Asked::new(Arc::default()));
        let keeper = keep_grant_set(dir.path()).0;
        let (plane, audit) = (b.plane.clone(), b.audit.clone());
        let peer_sets = PeerSets::new(plane, audit, root_pub.clone(), None, false, keeper, asked);
        b.waiting = Some((peer_sets, waiting));
        judge(&mut b, handed).await;
        asking.await.unwrap().unwrap();
        assert_eq!((b.seq(), b.again()), (Some(5), vec![32]), "{at}");
        let rows = b.audit.all::<audit_proto::GrantSetRejectedPayload>();
        assert_eq!(rows.len(), 1, "{at}");
        assert_eq!(rows[0].reason, reason, "{at}");

        assert_eq!(b.asked.handed_over()[0], None, "INSTRUMENT: no list yet");
        let older = world.root.sign_snapshot(6, &world.certs, &[]).unwrap();
        let older = super::tests::authorized(&older.encode_to_vec(), &world.root, now_unix());
        *b.authorized.write().unwrap() = older;
        b.ask(A).await.unwrap();
        let took_the_list = b.asked.handed_over()[0].is_some();
        assert_eq!(took_the_list, !its_fault, "{at}");
    }
}

/// Test 14c. The member left the list while its set waited: no gate, no row, no pause.
#[tokio::test]
async fn a_set_of_a_member_that_has_left_meanwhile_reaches_no_gate() {
    let world = World::new();
    let mut b = Has::set(world.set(5));
    b.installs = false;
    let [_a, mut b] = world.holders(1, [Has::set(world.set(6)), b]).await;
    let asking = tokio::spawn({
        let keryx = b.keryx.clone();
        async move { keryx.exchange(A.to_owned()).await }
    });
    let (_, waiting) = b.waiting.as_mut().unwrap();
    let handed = waiting.recv().await.unwrap();
    let without_a = world.root.sign_snapshot(8, &world.certs[1..], &[]).unwrap();
    let without_a = super::tests::authorized(&without_a.encode_to_vec(), &world.root, now_unix());
    *b.authorized.write().unwrap() = without_a;
    judge(&mut b, handed).await;
    let ended = asking.await.unwrap();
    assert!(matches!(ended, Err(KeryxError::NotAdmitted)), "{ended:?}");
    assert_eq!((b.seq(), b.audit.count(), b.again()), (Some(5), 0, vec![]));
}

/// Test 15. Two sets with one number do not stop the member list, and neither replaces
/// the other.
#[tokio::test]
async fn a_conflict_of_sets_does_not_stop_the_newer_list() {
    for dialer in [0, 1] {
        let world = World::new();
        let mut a = Has::set(world.set_for(5, "of-a", None));
        a.list = 8;
        let b = Has::set(world.set_for(5, "of-b", None));
        let holders = world.holders(dialer, [a, b]).await;
        exchange(&holders, dialer).await;
        let [a, b] = &holders;
        assert_eq!(b.authorized.read().unwrap().epoch(), 8);
        let sets = [a, b].map(|seat| seat.plane.installed().unwrap());
        assert_eq!((sets[0].seq(), sets[1].seq()), (5, 5));
        assert_ne!(sets[0].payload_sha256(), sets[1].payload_sha256());
        assert_eq!((a.audit.count(), b.audit.count()), (0, 0));
    }
}

/// Tests 18 and 22. A set for one seat goes to no other. A seat that is told not to gives
/// neither its list nor its set, says so, and still takes both.
#[tokio::test]
async fn a_scoped_set_and_a_seat_that_does_not_give() {
    for dialer in [0, 1] {
        let world = World::new();
        let scoped = Has::set(world.set_for(6, "g-1", Some(A)));
        let holders = world
            .holders(dialer, [scoped, Has::set(world.set(5))])
            .await;
        exchange(&holders, dialer).await;
        let [a, b] = &holders;
        assert_eq!((b.seq(), a.audit.count()), (Some(5), 0), "scoped");

        for giver in [0, 1] {
            let world = World::new();
            let (mut old, mut new) = (Has::set(world.set(5)), Has::set(world.set(6)));
            new.list = 8;
            let off = if giver == 0 { &mut new } else { &mut old };
            off.gives_signed_state = false;
            let holders = world.holders(dialer, [new, old]).await;
            exchange(&holders, dialer).await;
            let b = &holders[1];
            let has = (b.authorized.read().unwrap().epoch(), b.seq());
            let expected = if giver == 0 {
                (7, Some(5))
            } else {
                (8, Some(6))
            };
            assert_eq!(has, expected, "dialer {dialer}, seat {giver} does not give");
            let off = &holders[giver];
            let said = off.seen.state([0; 32], off.plane.membership()).await;
            assert_eq!(said.serves_signed_state, Some(false));
        }
    }
}

/// Test 19. The exchange is over, and the installing task is told to stop, between the
/// swap and the row: the row still comes, and the set is in the kept file.
#[tokio::test]
async fn an_install_that_has_begun_is_finished() {
    let world = World::new();
    let newer = world.set(6);
    let mut b = Has::set(world.set(5));
    b.audit.held = Some(Semaphore::new(0));
    let holders = world.holders(0, [Has::set(newer.clone()), b]).await;
    let [a, mut b] = holders;
    let asking = tokio::spawn({
        let keryx = a.keryx.clone();
        async move { keryx.exchange(B.to_owned()).await }
    });
    b.until("the swap", |b| b.seq() == Some(6)).await;
    a.stop().await;
    let _ = asking.await.unwrap();
    b.stop_sets.cancel();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let sets = b.sets.take().unwrap();
    assert!(!sets.is_finished(), "it waits for its row");
    assert_eq!(b.audit.count(), 0);
    b.audit.held.as_ref().unwrap().add_permits(1);
    tokio::time::timeout(PATIENCE, sets).await.unwrap().unwrap();
    let rows = b.audit.all::<audit_proto::GrantSetInstalledPayload>();
    assert_eq!((rows.len(), rows[0].seq), (1, 6));
    b.until("the kept file", |b| {
        std::fs::read(&b.kept).is_ok_and(|kept| kept == newer)
    })
    .await;
    assert_eq!(b.record.in_force().unwrap().seq, 6);
}

/// Test 20. One row for each member and set, before the bytes. If the log fails the set
/// arrives all the same, and one line names the seat and the set.
#[tokio::test]
async fn a_given_set_has_one_row_for_each_member() {
    let world = World::new();
    let holders = world
        .holders(1, [Has::set(world.set(6)), Has::set(world.set(5))])
        .await;
    let a = &holders[0];
    for (peer, set) in [(1, 6), (1, 6), (0, 6), (1, 7), (0, 6), (1, 7)] {
        a.seen
            .giving_set(world.ids[peer], set, [set as u8; 32])
            .await;
    }
    let rows = a.audit.all::<audit_proto::MeshStoaServedPayload>();
    let rows: Vec<_> = rows
        .iter()
        .map(|row| (row.issuer_device_uuid.as_str(), row.grant_set_seq))
        .collect();
    assert_eq!(rows, [(B, 6), (A, 6), (B, 7)]);

    let world = World::new();
    let a = Has::set(world.set(6));
    a.audit.fails.store(true, Ordering::SeqCst);
    let (log, _guard) = logged();
    let holders = world.holders(1, [a, Has::set(world.set(5))]).await;
    exchange(&holders, 1).await;
    assert_eq!((holders[1].seq(), holders[0].audit.count()), (Some(6), 0));
    let log = std::fs::read_to_string(log.path()).unwrap();
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.contains("the audit log has no row for it"))
        .collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(
        lines[0].contains("WARN") && lines[0].contains(B),
        "{lines:?}"
    );
    assert!(lines[0].contains("seq=6"), "{lines:?}");
}

/// Test 27. An exchange that ends while the log writes leaves no row, so the next gift of
/// that set writes it. A row that the log refused is not tried again with every gift: its
/// WARN is there.
#[tokio::test]
async fn a_row_that_was_cut_off_is_written_with_the_next_gift() {
    for fails in [false, true] {
        let world = World::new();
        let mut a = Has::set(world.set(6));
        a.audit.held = Some(Semaphore::new(0));
        a.audit.fails.store(fails, Ordering::SeqCst);
        let [a, _b] = world.holders(1, [a, Has::set(world.set(5))]).await;
        let (log, _guard) = logged();
        let gives = || a.seen.giving_set(world.ids[1], 6, [6; 32]);
        let cut_off = tokio::time::timeout(Duration::from_millis(50), gives()).await;
        assert!(cut_off.is_err(), "INSTRUMENT: the log waits");
        assert_eq!(a.audit.count(), 0);
        a.audit.held.as_ref().unwrap().add_permits(9);
        for _ in 0..2 {
            gives().await;
        }
        let rows = a.audit.all::<audit_proto::MeshStoaServedPayload>();
        assert_eq!(rows.len(), usize::from(!fails));
        let log = std::fs::read_to_string(log.path()).unwrap();
        let lines = log.matches("the audit log has no row for it").count();
        assert_eq!(lines, usize::from(fails), "{log}");
        let left = a.audit.held.as_ref().unwrap().available_permits();
        assert_eq!(left, 8, "one try after the one that was cut off");
    }
}

/// Test 23. The set with the most grants there can be goes over a real connection.
#[tokio::test]
async fn the_largest_number_of_grants_goes_over() {
    let world = World::new();
    let records = world.records((0..1024).map(|n| format!("g-{n}")));
    let set = world
        .root
        .sign_grant_set(GRANT_SET_PROFILE_V1, 6, now_unix(), None, None, records);
    let set = set.unwrap().encode_to_vec();
    let holders = world
        .holders(1, [Has::set(set), Has::set(world.set(5))])
        .await;
    exchange(&holders, 1).await;
    let installed = holders[1].plane.installed().unwrap();
    assert_eq!((installed.seq(), installed.records().len()), (6, 1024));
}

/// What an install by hand-over tells the rest of the seat at once: the asking task, which
/// file came from a member, so that not everybody asks everybody in the same second; and
/// the mesh's loop, which ends what the set no longer permits. Its next tick is an hour
/// away here, and it also polls the list's file on that word.
#[tokio::test]
async fn a_handed_over_list_and_set_are_told_to_the_seat_at_once() {
    for dialer in [0, 1] {
        let world = World::new();
        let mut a = Has::set(world.set(6));
        a.list = 8;
        let begun = Some(tokio::time::Instant::now());
        let holders = world.holders(dialer, [a, Has::set(world.set(5))]).await;
        let b = &holders[1];
        b.until("the first tick's read", |b| (b.polled_after)(begun))
            .await;
        let start = Some(tokio::time::Instant::now());
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!(b.polled_after)(start), "INSTRUMENT: no tick comes");
        exchange(&holders, dialer).await;
        let list = b.authorized.read().unwrap().hashes().unwrap().payload;
        let set = b.plane.installed().unwrap();
        assert_eq!((b.authorized.read().unwrap().epoch(), set.seq()), (8, 6));
        let told = *b.asked.handed_over();
        assert_eq!(told, [Some(list), Some(set.payload_sha256())]);
        b.until("the word to the loop", |b| (b.polled_after)(start))
            .await;
    }
}

/// The giving seat's row is there before the first byte of the set goes out.
#[tokio::test]
async fn the_row_of_a_gift_comes_before_the_gift() {
    for dialer in [0, 1] {
        let world = World::new();
        let mut a = Has::set(world.set(6));
        a.audit.held = Some(Semaphore::new(0));
        let [a, b] = world.holders(dialer, [a, Has::set(world.set(5))]).await;
        let asking = tokio::spawn({
            let keryx = [&a, &b][dialer].keryx.clone();
            async move { keryx.exchange([B, A][dialer].to_owned()).await }
        });
        a.until("the row is begun", |a| {
            a.audit.reached.load(Ordering::SeqCst)
        })
        .await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!((a.audit.count(), b.seq()), (0, Some(5)), "no row, no set");
        a.audit.held.as_ref().unwrap().add_permits(1);
        asking.await.unwrap().unwrap();
        assert_eq!((a.audit.count(), b.seq()), (1, Some(6)));
    }
}

/// A newer list comes into force while the giving seat's log writes the row: the other seat
/// knows nothing of it, so it does not get the set. The row stays: it shows an offer.
#[tokio::test]
async fn a_new_list_while_the_log_writes_stops_the_gift() {
    for dialer in [0, 1] {
        let world = World::new();
        let mut a = Has::set(world.set(6));
        a.audit.held = Some(Semaphore::new(0));
        let [a, b] = world.holders(dialer, [a, Has::set(world.set(5))]).await;
        let asking = tokio::spawn({
            let keryx = [&a, &b][dialer].keryx.clone();
            async move { keryx.exchange([B, A][dialer].to_owned()).await }
        });
        a.until("the row is begun", |a| {
            a.audit.reached.load(Ordering::SeqCst)
        })
        .await;
        let newer = world.root.sign_snapshot(8, &world.certs, &[]).unwrap();
        let newer = super::tests::authorized(&newer.encode_to_vec(), &world.root, now_unix());
        *a.authorized.write().unwrap() = newer;
        a.audit.held.as_ref().unwrap().add_permits(1);
        asking.await.unwrap().unwrap();
        assert_eq!((a.audit.count(), b.seq()), (1, Some(5)), "dialer {dialer}");
    }
}
