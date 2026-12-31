// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

use super::*;

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::Duration;

use prost::Message as _;
use proxenos_audit::{
    AuditEntry, AuditError, AuditEvent, AuditQuery, ChainVerification, SqliteAuditLog,
};
use proxenos_capabilities::codec::encode_grant;
use proxenos_grants::{DEFAULT_MAX_SET_STALENESS_SECS, GrantLedger, LedgerError};
use proxenos_mesh::{
    CapabilityEnvelopePayload, KeepaliveConfig, KeryxClient, KeryxError, MeshConfig,
    MeshSupervisor, StaticPeer, VerifierPolicy, load_or_create_transport_key,
};
use proxenos_mesh_cert::{
    CapabilityKey, CertPayload, DeviceCert, GRANT_SET_PROFILE_V1, GrantSet, MeshRoot,
    SignedSnapshot, mint_envelope, verify_grant_set,
};
use proxenos_store::Store;
use sha2::{Digest as _, Sha256};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

const PATIENCE: Duration = Duration::from_secs(15);
const SEAT: &str = "00000000-0000-4000-8000-0000000000da";
const PEER: &str = "00000000-0000-4000-8000-0000000000db";
const THIRD: &str = "00000000-0000-4000-8000-0000000000dc";
const KEYLESS: &str = "00000000-0000-4000-8000-0000000000dd";
const STRANGER: &str = "00000000-0000-4000-8000-0000000000de";

/// The fixed clock of the tests that have no real seat, on a boundary of the budget's
/// window.
pub(crate) const NOW: u64 = 1_800_000_000;
const _: () = assert!(NOW.is_multiple_of(REFUSAL_WINDOW_SECS));
const HOUR: u64 = 3600;
pub(crate) const DAY: u64 = 24 * HOUR;

fn at_now() -> u64 {
    NOW
}

pub(crate) fn endpoint(n: u8) -> MeshId {
    let mut id = [0; 32];
    id[0] = n;
    id
}

pub(crate) struct NeverSpends;

#[async_trait::async_trait]
impl GrantLedger for NeverSpends {
    async fn try_spend(&self, _: &str, _: u32, _: u64, _: u64) -> Result<bool, LedgerError> {
        Ok(false)
    }
}

fn plane(at: MeshId, posture: EnforcePosture, max_staleness: u64) -> Arc<GrantPlane> {
    let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
    Arc::new(GrantPlane::new(
        Arc::new(NeverSpends),
        authorized,
        at,
        None,
        max_staleness,
        posture,
    ))
}

/// A plane at `at` with this member list and no grant set.
pub(crate) fn plane_of(at: MeshId, list: AuthorizedSet) -> Arc<GrantPlane> {
    plane_with(at, Arc::new(RwLock::new(list)))
}

/// The same with a member list that others write.
pub(crate) fn plane_with(at: MeshId, list: Arc<RwLock<AuthorizedSet>>) -> Arc<GrantPlane> {
    Arc::new(GrantPlane::new(
        Arc::new(NeverSpends),
        list,
        at,
        None,
        DEFAULT_MAX_SET_STALENESS_SECS,
        EnforcePosture::Off,
    ))
}

pub(crate) fn authorized(list: &[u8], root: &MeshRoot, now: u64) -> AuthorizedSet {
    let list = SignedSnapshot::decode(list).unwrap();
    let policy = VerifierPolicy::AllowDevSoftware;
    AuthorizedSet::from_snapshot(&list, &root.root_public_sec1(), now, policy).unwrap()
}

/// The seat's own copy holds this list.
fn saved(list: &AuthorizedSet) -> SavedList {
    let saved = SavedList::default();
    saved.set(list.hashes().map(|hashes| hashes.payload));
    saved
}

pub(crate) fn cert(root: &MeshRoot, id: MeshId, uuid: &str, key: Vec<u8>, now: u64) -> DeviceCert {
    root.mint(CertPayload {
        endpoint_id: id.to_vec(),
        device_uuid: uuid.to_owned(),
        user_id: String::new(),
        role: String::new(),
        chain_depth: 1,
        allowed_routes: vec![],
        not_after_unix: now + 30 * DAY,
        format_version: 0,
        capability_pubkey: key,
        transport_key_kind: 0,
        not_before_unix: 0,
        key_provenance: 0,
        issuer_key_sec1: vec![],
    })
    .unwrap()
}

fn sha256(bytes: &[u8]) -> Vec<u8> {
    Sha256::digest(bytes).to_vec()
}

/// A protobuf field that no message here has, after `bytes`: the wrapper's signed
/// payload and its signature stay as they are.
fn with_added_field(mut bytes: Vec<u8>) -> Vec<u8> {
    prost::encoding::string::encode(99, &"added".to_owned(), &mut bytes);
    bytes
}

/// A seat that judges at [`NOW`], its peers and their keys. No connection.
struct Rig {
    root: MeshRoot,
    list: AuthorizedSet,
    keys: [CapabilityKey; 3],
    audit: Arc<dyn AuditLog>,
    handler: KernelKeryxHandler,
    _state: tempfile::TempDir,
}

impl Rig {
    async fn new() -> Self {
        let root = MeshRoot::generate();
        let keys = [(); 3].map(|()| CapabilityKey::generate());
        let certs: Vec<_> = [SEAT, PEER, THIRD]
            .into_iter()
            .zip(1..)
            .zip(&keys)
            .map(|((uuid, n), key)| {
                cert(&root, endpoint(n), uuid, key.public_bytes().to_vec(), NOW)
            })
            .chain([cert(&root, endpoint(4), KEYLESS, vec![], NOW)])
            .collect();
        let list = root.sign_snapshot(7, &certs, &[]).unwrap();
        let list = authorized(&list.encode_to_vec(), &root, NOW);
        let state = tempfile::tempdir().unwrap();
        let audit = audit_log(state.path()).await;
        let mut handler = KernelKeryxHandler::new(
            plane(
                endpoint(1),
                EnforcePosture::Off,
                DEFAULT_MAX_SET_STALENESS_SECS,
            ),
            SetRecord::default(),
            saved(&list),
            Arc::new(Asked::new(Arc::default())),
            audit.clone(),
            endpoint(1),
            Serves {
                ssh: true,
                ssh_agent: false,
                signed_state: false,
            },
            mpsc::channel(1).0,
        );
        handler.clock = at_now;
        Self {
            root,
            list,
            keys,
            audit,
            handler,
            _state: state,
        }
    }

    /// An envelope from `issuer` to `audience`, signed by the nth member's key, with
    /// the window that the mesh loop gives a proof.
    fn envelope(
        &self,
        signer: usize,
        issuer: &str,
        audience: &str,
        grant: &CapabilityGrant,
    ) -> CapabilityEnvelope {
        let payload = CapabilityEnvelopePayload {
            format_version: 0,
            grant_payload: encode_grant(grant),
            issuer_device_uuid: issuer.to_owned(),
            audience_device_uuid: audience.to_owned(),
            issued_at_unix: NOW - DAY,
            expires_at_unix: NOW + DAY,
            on_behalf_of_session: uuid::Uuid::nil().to_string(),
        };
        mint_envelope(&self.keys[signer], payload).unwrap()
    }

    async fn judge(&self, peer: u8, envelope: CapabilityEnvelope) -> Result<(), &'static str> {
        let peer = endpoint(peer);
        self.handler.judge(peer, self.list.clone(), envelope).await
    }

    async fn state(&self) -> State {
        self.handler.state(endpoint(2), self.list.clone()).await
    }

    fn install(&self, bytes: &[u8]) {
        let set = GrantSet::decode(bytes).unwrap();
        let set = verify_grant_set(&set, &self.root.root_public_sec1(), SEAT).unwrap();
        self.handler.sets.set_saved(Some(set.payload_sha256()));
        self.handler.plane.install_if_greater(set);
    }

    fn set(&self, seq: u64, issued_at: u64, refresh: Option<u64>) -> GrantSet {
        self.root
            .sign_grant_set(GRANT_SET_PROFILE_V1, seq, issued_at, None, refresh, vec![])
            .unwrap()
    }
}

pub(crate) async fn audit_log(dir: &Path) -> Arc<dyn AuditLog> {
    let store = Store::open(&dir.join("store")).await.unwrap();
    Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap())
}

async fn refusals(audit: &dyn AuditLog) -> Vec<audit_proto::MeshEnvelopeDeniedPayload> {
    let rows = audit.query(AuditQuery::default()).await.unwrap();
    rows.iter()
        .filter(|row| row.event_kind == "mesh.envelope_denied")
        .map(|row| {
            assert!(row.actor_user.is_none() && row.actor_session.is_none());
            audit_proto::MeshEnvelopeDeniedPayload::decode(row.payload.as_slice()).unwrap()
        })
        .collect()
}

/// What this thread logs, DEBUG included, while the guard lives. Never global: other
/// tests of the same process would log into it.
pub(crate) fn logged() -> (tempfile::NamedTempFile, tracing::subscriber::DefaultGuard) {
    let log = tempfile::NamedTempFile::new().unwrap();
    let guard = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(log.reopen().unwrap())
            .finish(),
    );
    (log, guard)
}

/// Test 2. A proof counts only on a connection of the seat that signed it and only with
/// this protocol's grant. Each refused one leaves a row that names the reason, the seat
/// that presented it and the issuer it claims.
#[tokio::test]
async fn a_proof_is_the_peers_own_and_for_this_protocol() {
    use CapabilityGrant::{CapabilityIssue, Keryx, PoolManage, SystemMetadata};
    let rig = Rig::new().await;
    let good = rig.envelope(1, PEER, SEAT, &Keryx);
    assert_eq!(rig.judge(2, good.clone()).await, Ok(()));
    assert!(refusals(&*rig.audit).await.is_empty());

    let model = CapabilityGrant::MeshInference {
        model_patterns: vec!["*".into()],
    };
    let rows = [
        ("another member's proof", 3, good, "issuer_not_peer", PEER),
        (
            "another member's envelope, with a wrong grant too",
            3,
            rig.envelope(1, PEER, SEAT, &SystemMetadata),
            "issuer_not_peer",
            PEER,
        ),
        (
            "this seat's own proof, sent back",
            2,
            rig.envelope(0, SEAT, PEER, &Keryx),
            "audience_mismatch",
            SEAT,
        ),
        (
            "no envelope",
            2,
            CapabilityEnvelope::default(),
            "unsupported_version",
            "",
        ),
        (
            "the certificate's key, without its secret",
            2,
            rig.envelope(2, PEER, SEAT, &Keryx),
            "bad_signature",
            PEER,
        ),
        (
            "an issuer without a key",
            4,
            rig.envelope(1, KEYLESS, SEAT, &Keryx),
            "issuer_has_no_capability_key",
            KEYLESS,
        ),
        (
            "an issuer that is no member",
            2,
            rig.envelope(1, STRANGER, SEAT, &Keryx),
            "unknown_issuer",
            STRANGER,
        ),
        (
            "an issuer that is no device uuid",
            2,
            rig.envelope(1, &"x".repeat(1000), SEAT, &Keryx),
            "unknown_issuer",
            "",
        ),
        (
            "the audit read's grant",
            2,
            rig.envelope(1, PEER, SEAT, &SystemMetadata),
            "insufficient_grant",
            PEER,
        ),
        (
            "the pool read's grant",
            2,
            rig.envelope(1, PEER, SEAT, &PoolManage),
            "insufficient_grant",
            PEER,
        ),
        (
            "the model door's grant",
            2,
            rig.envelope(1, PEER, SEAT, &model),
            "insufficient_grant",
            PEER,
        ),
        (
            "the grant that no envelope may carry",
            2,
            rig.envelope(1, PEER, SEAT, &CapabilityIssue),
            "refused_grant_kind",
            PEER,
        ),
    ];
    for (row, peer, envelope, reason, claimed) in rows {
        // A chain and a budget of its own: one row each.
        let mut own = Rig::new().await;
        own.list = rig.list.clone();
        assert_eq!(own.judge(peer, envelope).await, Err(reason), "{row}");
        let written = refusals(&*own.audit).await;
        assert_eq!(
            written,
            [audit_proto::MeshEnvelopeDeniedPayload {
                reason: reason.to_owned(),
                presenting_endpoint_id: hex(&endpoint(peer)),
                issuer_device_uuid: claimed.to_owned(),
                suppressed: 0,
            }],
            "{row}"
        );
    }
}

/// Test 5. Three rows for a seat in ten minutes, whatever the reasons. A refusal over
/// that is a DEBUG line, and the next row counts it. Another seat has its own three.
#[tokio::test]
async fn a_seats_refusals_share_one_budget_whatever_the_reasons() {
    use CapabilityGrant::{Keryx, PoolManage};
    let (log, _guard) = logged();
    let mut rig = Rig::new().await;
    let refused = [
        (rig.envelope(2, PEER, SEAT, &Keryx), "bad_signature"),
        (
            rig.envelope(1, PEER, SEAT, &PoolManage),
            "insufficient_grant",
        ),
        (rig.envelope(0, SEAT, PEER, &Keryx), "audience_mismatch"),
        (rig.envelope(1, STRANGER, SEAT, &Keryx), "unknown_issuer"),
    ];
    for (envelope, reason) in &refused {
        assert_eq!(rig.judge(2, envelope.clone()).await, Err(*reason));
    }
    let written: Vec<_> = refusals(&*rig.audit).await;
    let told: Vec<_> = written.iter().map(|r| (&*r.reason, r.suppressed)).collect();
    assert_eq!(
        told,
        [
            ("bad_signature", 0),
            ("insufficient_grant", 0),
            ("audience_mismatch", 0)
        ]
    );
    let lines = std::fs::read_to_string(log.path()).unwrap();
    let level_of = |reason: &str| {
        let mut of = lines
            .lines()
            .filter(|l| l.contains("keryx proof refused") && l.contains(reason));
        let line = of.next().unwrap_or_else(|| panic!("no line for {reason}"));
        assert!(of.next().is_none(), "two lines for {reason}");
        line.split_whitespace().next().unwrap().to_owned()
    };
    let levels = refused.each_ref().map(|(_, reason)| level_of(reason));
    assert_eq!(levels, ["WARN", "WARN", "WARN", "DEBUG"]);

    let other = rig.envelope(1, PEER, SEAT, &Keryx);
    assert_eq!(rig.judge(3, other).await, Err("issuer_not_peer"));
    rig.handler.clock = || NOW + REFUSAL_WINDOW_SECS;
    let (envelope, reason) = &refused[0];
    assert_eq!(rig.judge(2, envelope.clone()).await, Err(*reason));
    let written = refusals(&*rig.audit).await;
    let told: Vec<_> = written[3..]
        .iter()
        .map(|r| (&*r.reason, r.suppressed))
        .collect();
    assert_eq!(told, [("issuer_not_peer", 0), ("bad_signature", 1)]);
}

/// Test 7. A row that cannot be written leaves the proof refused, with its reason.
#[tokio::test]
async fn a_proof_stays_refused_when_its_row_cannot_be_written() {
    struct Full(AtomicUsize);
    #[async_trait::async_trait]
    impl AuditLog for Full {
        async fn append(&self, _: AuditEvent) -> Result<AuditEntry, AuditError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(AuditError::ChainBroken(0))
        }
        async fn query(&self, _: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
            unreachable!()
        }
        async fn verify_chain(&self, _: bool) -> Result<ChainVerification, AuditError> {
            unreachable!()
        }
    }
    let mut rig = Rig::new().await;
    let full = Arc::new(Full(AtomicUsize::new(0)));
    rig.handler.audit = full.clone();
    let envelope = rig.envelope(2, PEER, SEAT, &CapabilityGrant::Keryx);
    assert_eq!(rig.judge(2, envelope).await, Err("bad_signature"));
    assert_eq!(full.0.load(Ordering::SeqCst), 1);
}

/// Test 6, the grant set. What a seat says of it is what its verdicts go by: the
/// signer's ceiling where that is the tighter one, and the allowance for a clock.
#[tokio::test]
async fn a_seat_says_whether_its_grant_set_decides() {
    let rig = Rig::new().await;
    assert_eq!(rig.state().await.set, None);

    const WEEK: u64 = 7 * DAY;
    const { assert!(WEEK < DEFAULT_MAX_SET_STALENESS_SECS) };
    let rows = [
        ("fresh", NOW, None, Standing::InForce),
        (
            "at the signer's ceiling",
            NOW - WEEK,
            Some(WEEK),
            Standing::InForce,
        ),
        (
            "past the signer's ceiling",
            NOW - WEEK - 1,
            Some(WEEK),
            Standing::Stale,
        ),
        (
            "the same age, no ceiling of the signer's",
            NOW - WEEK - 1,
            None,
            Standing::InForce,
        ),
        (
            "dated five minutes ahead",
            NOW + 300,
            None,
            Standing::InForce,
        ),
        ("dated further ahead", NOW + 301, None, Standing::Stale),
    ];
    for ((row, issued_at, refresh, standing), seq) in rows.into_iter().zip(1..) {
        let set = rig.set(seq, issued_at, refresh);
        rig.install(&set.encode_to_vec());
        let told = rig.state().await.set.unwrap();
        assert_eq!(
            told,
            Artifact {
                standing: standing.into(),
                seq: Some(seq),
                payload_sha256: sha256(&set.payload),
                reason: String::new(),
            },
            "{row}"
        );
    }
}

/// A stale set refuses everything, but only as long as it is there: one that is not saved
/// is told as that, because the next start may use an older one that still permits.
#[tokio::test]
async fn a_stale_set_that_is_not_saved_is_told_as_not_saved() {
    let rig = Rig::new().await;
    for (seq, issued_at, saved) in [(1, NOW, Standing::InForce), (2, NOW + 301, Standing::Stale)] {
        rig.install(&rig.set(seq, issued_at, None).encode_to_vec());
        let hash = rig.handler.plane.installed().unwrap().payload_sha256();
        for (kept, standing) in [(None, Standing::NotSaved), (Some(hash), saved)] {
            rig.handler.sets.set_saved(kept);
            assert_eq!(rig.state().await.set.unwrap().standing(), standing, "{seq}");
        }
    }
}

/// The list in force is told as saved only if the seat's own copy holds that very list.
#[tokio::test]
async fn a_seat_says_whether_its_member_list_is_saved() {
    let rig = Rig::new().await;
    let payload = rig.list.hashes().unwrap().payload;
    for (held, standing) in [
        (None, Standing::NotSaved),
        (Some([7; 32]), Standing::NotSaved),
        (Some(payload), Standing::InForce),
    ] {
        rig.handler.lists.set(held);
        assert_eq!(rig.state().await.list, Some(artifact(standing, 7, payload)));
    }
    let none = AuthorizedSet::default();
    assert_eq!(rig.handler.state(endpoint(2), none).await.list, None);
}

/// Test 6, the postures.
#[tokio::test]
async fn a_seat_says_its_posture() {
    let mut rig = Rig::new().await;
    for (posture, told) in [
        (EnforcePosture::Off, Posture::Off),
        (EnforcePosture::Audit, Posture::Audit),
        (EnforcePosture::On, Posture::On),
    ] {
        rig.handler.plane = plane(endpoint(1), posture, DEFAULT_MAX_SET_STALENESS_SECS);
        assert_eq!(rig.state().await.posture(), told);
    }
}

/// Test 6, the hashes. They are of what the root signed: a changed wrapper leaves them
/// as they are, for the set and for the list, and another payload does not.
#[tokio::test]
async fn a_changed_wrapper_is_the_same_set_and_the_same_list() {
    let mut rig = Rig::new().await;
    let set = rig.set(3, NOW, None);
    let other = rig.set(3, NOW - 1, None);
    let mut hashes = Vec::new();
    for bytes in [
        set.encode_to_vec(),
        with_added_field(set.encode_to_vec()),
        other.encode_to_vec(),
    ] {
        rig.handler.plane = plane(endpoint(1), EnforcePosture::Off, DAY);
        rig.install(&bytes);
        hashes.push(rig.state().await.set.unwrap().payload_sha256);
    }
    let [signed, changed] = [&set, &other].map(|set| sha256(&set.payload));
    assert_eq!(hashes, [signed.clone(), signed, changed]);

    let certs =
        [(1, SEAT), (2, PEER)].map(|(n, uuid)| cert(&rig.root, endpoint(n), uuid, vec![], NOW));
    let list = |epoch| rig.root.sign_snapshot(epoch, &certs, &[]).unwrap();
    let (list, other) = (list(8), list(9));
    let mut told = Vec::new();
    for bytes in [
        list.encode_to_vec(),
        with_added_field(list.encode_to_vec()),
        other.encode_to_vec(),
    ] {
        rig.list = authorized(&bytes, &rig.root, NOW);
        rig.handler.lists = saved(&rig.list);
        let list = rig.state().await.list.unwrap();
        assert_eq!(list.standing(), Standing::InForce);
        told.push((list.seq, list.payload_sha256));
    }
    let [signed, changed] = [&list, &other].map(|list| sha256(&list.payload));
    let expected = [
        (Some(8), signed.clone()),
        (Some(8), signed),
        (Some(9), changed),
    ];
    assert_eq!(told, expected);
}

/// Test 9. What a peer says of itself is its own text: no log line has any of it.
#[tokio::test]
async fn nothing_that_a_peer_says_of_itself_is_logged() {
    let (log, _guard) = logged();
    let mut rig = Rig::new().await;
    rig.handler.plane = plane_of(endpoint(1), rig.list.clone());
    let said = Artifact {
        standing: Standing::Refused.into(),
        seq: Some(1),
        payload_sha256: b"marker".to_vec(),
        reason: "marker\nmarker".into(),
    };
    let state = State {
        root_sha256: b"marker".to_vec(),
        list: Some(said.clone()),
        set: Some(said),
        ..State::default()
    };
    for heard in [
        Heard::State(state),
        Heard::Refused(None),
        Heard::Refused(Some("expired")),
    ] {
        let key = rig.list.capability_pubkey_of(&endpoint(2)).unwrap();
        rig.handler.heard(endpoint(2), key, heard).await;
    }
    let lines = std::fs::read_to_string(log.path()).unwrap();
    let ours: Vec<_> = lines
        .lines()
        .filter(|l| l.contains(&hex(&endpoint(2))))
        .collect();
    assert_eq!(ours.len(), 3, "{lines}");
    assert!(
        ours[1].contains("a reason this version does not know"),
        "{lines}"
    );
    assert!(ours[2].contains("expired"), "{lines}");
    let bytes = format!("{:?}", b"marker");
    assert!(
        !lines.contains("marker") && !lines.contains(&bytes),
        "{lines}"
    );
}

/// The handler, and what the other seat said to it.
struct Watched {
    handler: KernelKeryxHandler,
    heard: Mutex<Vec<Heard>>,
    told: AtomicUsize,
}

#[async_trait::async_trait]
impl KeryxHandler for Watched {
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
        self.told.fetch_add(1, Ordering::SeqCst);
        self.handler.state(peer, set).await
    }
    async fn heard(&self, peer: MeshId, key: &[u8], heard: Heard) {
        self.heard.lock().unwrap().push(heard.clone());
        self.handler.heard(peer, key, heard).await;
    }
    fn ask_again(&self, peer: MeshId, after: std::time::Duration) {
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
        self.handler.set_to_give()
    }
    async fn giving_set(&self, peer: MeshId, seq: u64, payload_sha256: [u8; 32]) {
        self.handler.giving_set(peer, seq, payload_sha256).await;
    }
}

/// One real seat of a [`pair`].
struct Setup {
    posture: EnforcePosture,
    serves: Serves,
    set_seq: u64,
    clock: fn() -> u64,
    /// Its certificate names another key than its key file holds.
    without_the_secret: bool,
}

impl Setup {
    fn plain() -> Self {
        Self {
            posture: EnforcePosture::Off,
            serves: Serves {
                ssh: false,
                ssh_agent: false,
                signed_state: false,
            },
            set_seq: 1,
            clock: crate::grants::now_unix,
            without_the_secret: false,
        }
    }
}

struct Seat {
    watched: Arc<Watched>,
    audit: Arc<dyn AuditLog>,
    keryx: KeryxClient,
    stop: CancellationToken,
    run: tokio::task::JoinHandle<()>,
    /// What it must say of itself.
    state: State,
    _dir: tempfile::TempDir,
}

/// Two real seats on loopback; the first knows where the second is.
async fn pair(dialer: Setup, target: Setup) -> [Seat; 2] {
    let root = MeshRoot::generate();
    let now = crate::grants::now_unix();
    let dirs = [(); 2].map(|()| tempfile::tempdir().unwrap());
    let mut ids = Vec::new();
    let mut certs = Vec::new();
    for ((dir, uuid), setup) in dirs.iter().zip([SEAT, PEER]).zip([&dialer, &target]) {
        crate::custody_dir(dir.path());
        let mesh = dir.path().join("mesh");
        let id = load_or_create_transport_key(&mesh.join("transport.key"))
            .unwrap()
            .endpoint_id();
        let held = proxenos_mesh::load_or_create_capability_key(&mesh.join("capability.key"));
        let mut key = held.unwrap().public_bytes().to_vec();
        if setup.without_the_secret {
            key = CapabilityKey::generate().public_bytes().to_vec();
        }
        certs.push(cert(&root, id, uuid, key, now));
        ids.push(id);
    }
    let list = root.sign_snapshot(7, &certs, &[]).unwrap();
    // The target first: the dialer is told where it is.
    let [dialer_dir, target_dir] = dirs;
    let (target, at) = seat(&root, &list, ids[1], target, target_dir, vec![]).await;
    let peer = StaticPeer {
        id: ids[1],
        relay_url: None,
        hints: at,
    };
    let (dialer, _) = seat(&root, &list, ids[0], dialer, dialer_dir, vec![peer]).await;
    [dialer, target]
}

async fn seat(
    root: &MeshRoot,
    list: &SignedSnapshot,
    id: MeshId,
    setup: Setup,
    dir: tempfile::TempDir,
    static_peers: Vec<StaticPeer>,
) -> (Seat, Vec<std::net::SocketAddr>) {
    let root_pub = root.root_public_sec1();
    let set = root
        .sign_grant_set(
            GRANT_SET_PROFILE_V1,
            setup.set_seq,
            crate::grants::now_unix(),
            None,
            None,
            vec![],
        )
        .unwrap();
    let plane = plane(id, setup.posture, DEFAULT_MAX_SET_STALENESS_SECS);
    let verified = verify_grant_set(&set, &root_pub, SEAT).unwrap();
    let sets = SetRecord::default();
    sets.set_saved(Some(verified.payload_sha256()));
    plane.install_if_greater(verified);
    let audit = audit_log(dir.path()).await;
    let lists = saved(&authorized(
        &list.encode_to_vec(),
        root,
        crate::grants::now_unix(),
    ));
    let asked = Arc::new(Asked::new(Arc::default()));
    let mut handler = KernelKeryxHandler::new(
        plane,
        sets,
        lists,
        asked,
        audit.clone(),
        id,
        setup.serves,
        mpsc::channel(1).0,
    );
    handler.clock = setup.clock;
    let watched = Arc::new(Watched {
        handler,
        heard: Mutex::default(),
        told: AtomicUsize::new(0),
    });
    let paths = ["root-pub.sec1", "snapshot.bin"].map(|name| dir.path().join(name));
    std::fs::write(&paths[0], &root_pub).unwrap();
    std::fs::write(&paths[1], list.encode_to_vec()).unwrap();
    let [root_pub_path, snapshot_path] = paths;
    let supervisor = MeshSupervisor::start(MeshConfig {
        root_pub_path,
        snapshot_path,
        kept_list: None,
        root_sha256: None,
        transport_key_path: dir.path().join("mesh/transport.key"),
        capability_key_path: dir.path().join("mesh/capability.key"),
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
        static_peers,
        coordinators: vec![],
        lan_discovery: false,
        loopback_only: true,
        events: None,
        stoa_handler: None,
        inference_handler: None,
        ssh_handler: None,
        ssh_agent_handler: None,
        keryx_handler: Some(watched.clone()),
        advertise_inference: false,
        serve_coordinator: false,
        authorized: None,
    })
    .await
    .unwrap();
    let at = supervisor.bound_sockets();
    let stop = CancellationToken::new();
    let posture = match setup.posture {
        EnforcePosture::Off => Posture::Off,
        EnforcePosture::Audit => Posture::Audit,
        EnforcePosture::On => Posture::On,
    };
    let said = |seq, payload: &[u8]| Artifact {
        standing: Standing::InForce.into(),
        seq: Some(seq),
        payload_sha256: sha256(payload),
        reason: String::new(),
    };
    let seat = Seat {
        watched,
        audit,
        keryx: supervisor.keryx_client(),
        run: tokio::spawn(supervisor.run(stop.clone())),
        stop,
        state: State {
            root_sha256: sha256(&root_pub),
            list: Some(said(7, &list.payload)),
            set: Some(said(setup.set_seq, &set.payload)),
            posture: posture.into(),
            serves_ssh: Some(setup.serves.ssh),
            serves_ssh_agent: Some(setup.serves.ssh_agent),
            serves_signed_state: Some(setup.serves.signed_state),
        },
        _dir: dir,
    };
    (seat, at)
}

impl Seat {
    async fn ask(&self, uuid: &str) -> Result<State, KeryxError> {
        let asked = self.keryx.exchange(uuid.to_owned());
        let answer = tokio::time::timeout(PATIENCE, asked).await;
        answer.expect("the exchange ends")
    }

    fn heard(&self) -> Vec<Heard> {
        self.watched.heard.lock().unwrap().clone()
    }

    fn told(&self) -> usize {
        self.watched.told.load(Ordering::SeqCst)
    }

    async fn stop(self) {
        self.stop.cancel();
        self.run.await.unwrap();
    }
}

/// The words of a seat's rows.
async fn reasons(seat: &Seat) -> Vec<String> {
    let rows = refusals(&*seat.audit).await;
    rows.into_iter().map(|row| row.reason).collect()
}

/// Test 1. Two real seats: each reads what the other has, the one that dials from the
/// answer and the one that is dialed from the exchange; asked from either end.
#[tokio::test]
async fn two_seats_read_what_the_other_has() {
    let first = || Setup {
        posture: EnforcePosture::On,
        serves: Serves {
            ssh: true,
            ssh_agent: false,
            signed_state: false,
        },
        set_seq: 5,
        ..Setup::plain()
    };
    let second = || Setup {
        posture: EnforcePosture::Audit,
        serves: Serves {
            ssh: false,
            ssh_agent: true,
            signed_state: false,
        },
        set_seq: 8,
        ..Setup::plain()
    };
    for seats in [[first(), second()], [second(), first()]] {
        let [dialer, target] = seats;
        let [dialer, target] = pair(dialer, target).await;
        assert_eq!(dialer.ask(PEER).await.unwrap(), target.state);
        assert_eq!(target.heard(), [Heard::State(dialer.state.clone())]);
        for seat in [&dialer, &target] {
            assert!(reasons(seat).await.is_empty());
        }
        dialer.stop().await;
        target.stop().await;
    }
}

/// Test 3. A member whose certificate names a key that it does not hold learns nothing,
/// whether it dials or is dialed, and the seat that judged it has the row.
#[tokio::test]
async fn a_member_without_the_secret_of_its_key_learns_nothing() {
    let without = || Setup {
        without_the_secret: true,
        ..Setup::plain()
    };
    let [dialer, target] = pair(without(), Setup::plain()).await;
    let answer = dialer.ask(PEER).await;
    assert!(
        matches!(answer, Err(KeryxError::Refused(Some("bad_signature")))),
        "{answer:?}"
    );
    assert_eq!((target.told(), target.heard()), (0, vec![]));
    assert_eq!(reasons(&target).await, ["bad_signature"]);
    dialer.stop().await;
    target.stop().await;

    let [dialer, target] = pair(Setup::plain(), without()).await;
    let answer = dialer.ask(PEER).await;
    assert!(
        matches!(answer, Err(KeryxError::ProofRefused("bad_signature"))),
        "{answer:?}"
    );
    assert_eq!(dialer.told(), 0);
    assert_eq!(reasons(&dialer).await, ["bad_signature"]);
    dialer.stop().await;
    // Its run ends with the exchange it accepted, so what it heard is complete.
    let heard = target.watched.clone();
    target.stop().await;
    let heard = heard.heard.lock().unwrap().clone();
    assert_eq!(heard, [Heard::Refused(Some("bad_signature"))]);
}

/// Test 4. The proof as the mesh loop makes it, judged by a clock that is off: a day's
/// difference less an hour passes, an hour more does not, on either side.
#[tokio::test]
async fn a_proof_passes_a_clock_that_is_off_by_less_than_a_day() {
    fn off(by: i64) -> u64 {
        crate::grants::now_unix().strict_add_signed(by)
    }
    type Clock = fn() -> u64;
    const H: i64 = HOUR as i64;
    let rows: [(Clock, Option<&str>); 4] = [
        (|| off(23 * H), None),
        (|| off(-23 * H), None),
        (|| off(25 * H), Some("expired")),
        (|| off(-25 * H), Some("not_yet_valid")),
    ];
    // Pairs of their own, all at once.
    let mut pairs = tokio::task::JoinSet::new();
    for (clock, refused) in rows {
        let clocked = move || Setup {
            clock,
            ..Setup::plain()
        };
        pairs.spawn(async move {
            let [dialer, target] = pair(Setup::plain(), clocked()).await;
            let answer = dialer.ask(PEER).await;
            match (&answer, refused) {
                (Ok(_), None) => {}
                (Err(KeryxError::Refused(word)), Some(_)) => assert_eq!(*word, refused),
                _ => panic!("dialed, expected {refused:?}: {answer:?}"),
            }
            dialer.stop().await;
            target.stop().await;
        });
        pairs.spawn(async move {
            let [dialer, target] = pair(clocked(), Setup::plain()).await;
            let answer = dialer.ask(PEER).await;
            match (&answer, refused) {
                (Ok(_), None) => {}
                (Err(KeryxError::ProofRefused(word)), Some(refused)) => assert_eq!(*word, refused),
                _ => panic!("dialing, expected {refused:?}: {answer:?}"),
            }
            dialer.stop().await;
            target.stop().await;
        });
    }
    let mut ended = 0;
    while let Some(pair) = pairs.join_next().await {
        pair.unwrap();
        ended += 1;
    }
    assert_eq!(ended, 8);
}

/// A peer's own text in the reason it closes with: this seat keeps none of it, neither in
/// its log nor in what it shows of that member.
#[tokio::test]
async fn a_close_reason_of_the_peers_goes_nowhere() {
    const MARKER: &[u8] = b"peer\nMARKER";
    let root = MeshRoot::generate();
    let now = crate::grants::now_unix();
    let dir = tempfile::tempdir().unwrap();
    crate::custody_dir(dir.path());
    let mesh = dir.path().join("mesh");
    let id = load_or_create_transport_key(&mesh.join("transport.key"))
        .unwrap()
        .endpoint_id();
    let key = proxenos_mesh::load_or_create_capability_key(&mesh.join("capability.key"));
    let key = key.unwrap().public_bytes().to_vec();
    let secret = iroh::SecretKey::from_bytes(&[0x51; 32]);
    let peer = *secret.public().as_bytes();
    let peer_key = CapabilityKey::generate().public_bytes().to_vec();
    let certs = [
        cert(&root, id, SEAT, key, now),
        cert(&root, peer, PEER, peer_key.clone(), now),
    ];
    let list = root.sign_snapshot(7, &certs, &[]).unwrap();
    let installed = authorized(&list.encode_to_vec(), &root, now);
    let hook = proxenos_ipc::AdmissionHook::new(Arc::new(RwLock::new(installed.clone())));
    let (transport, registrar) = proxenos_ipc::IrohTransport::bind_local(
        secret,
        vec![proxenos_mesh::KERYX_ALPN.to_vec()],
        hook,
    )
    .await
    .unwrap();
    let hints = transport.bound_sockets();
    let closes = tokio::spawn(async move {
        use proxenos_ipc::MeshTransport as _;
        let candidate = transport.accept().await.unwrap();
        let conn = registrar.promote(&candidate).unwrap();
        // The dialer's proof is on its way: the reason meets it in the exchange.
        let _stream = conn.accept_stream().await.unwrap();
        conn.close(7, MARKER);
        // Its end would cut the close off.
        transport
    });

    let (log, _guard) = logged();
    let known = StaticPeer {
        id: peer,
        relay_url: None,
        hints,
    };
    let (seat, _) = seat(&root, &list, id, Setup::plain(), dir, vec![known]).await;
    let error = seat.ask(PEER).await.unwrap_err();
    let _peer = closes.await.unwrap();
    let states = Arc::<proxenos_kernel::seat_states::SeatStates>::default();
    let plane = plane_of(id, installed);
    let how = crate::keryx_task::outcome(Err(error));
    Asked::new(states.clone()).ended(&plane, peer, &peer_key, how);
    let [entry] = &states.members(&plane)[..] else {
        panic!("one member");
    };
    assert_eq!(entry.list.as_ref().unwrap().state, "not_confirmed");
    assert!(!format!("{entry:?}").contains("MARKER"), "{entry:?}");
    let lines = std::fs::read_to_string(log.path()).unwrap();
    assert!(lines.contains("keryx exchange ended"), "{lines}");
    // iroh logs the reason at DEBUG, under its own name and with the line break escaped.
    assert!(lines.contains("MARKER"), "INSTRUMENT: it arrived: {lines}");
    let ours: Vec<_> = lines
        .lines()
        .filter(|line| line.contains(" mesh: ") && line.contains("MARKER"))
        .collect();
    assert!(ours.is_empty(), "{ours:?}");
    seat.stop().await;
}

/// Between a new set's install and its record the handler gives nothing: the record still
/// has the set before, and that one may be for a single seat.
#[tokio::test]
async fn a_seat_gives_no_set_but_the_one_in_force() {
    let rig = Rig::new().await;
    rig.install(&rig.set(6, NOW, None).encode_to_vec());
    let told = |seq, payload_sha256| SetToGive {
        bytes: Arc::from([0_u8; 1]),
        seq,
        payload_sha256,
        installed_at: None,
    };
    let sets = &rig.handler.sets;
    // For one seat, and the only one that the record knows.
    sets.set_in_force(told(5, [5; 32]));
    assert!(rig.handler.set_to_give().is_none());
    let hash = rig.handler.plane.installed().unwrap().payload_sha256();
    sets.set_in_force(told(6, hash));
    assert_eq!(rig.handler.set_to_give().unwrap().seq, 6);
}
