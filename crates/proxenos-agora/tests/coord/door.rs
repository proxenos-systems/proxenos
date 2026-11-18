// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The snapshot door's first run (join-ceremony plan 2; the plan is NOT
//! approved): the run's vehicle on a real loopback relay, its coordinator and
//! real seat endpoints.
//!
//! Two kinds of test live here:
//!
//! - **Pins** (run in the gate): every refusal is one identical answer, and
//!   the connection bound's permit and the read deadline are released on
//!   every exit path. They make the measurements valid.
//! - **The first run** (`#[ignore]`, run on demand with `--run-ignored
//!   only`): the 2a/2b matrix and the measurements. They print what they
//!   observed and assert only their own controls; their output is the record.
//!
//! The door speaks its approved protocol name and wire (R2b): the first
//! run's placeholders were adopted as they were.

use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use iroh::RelayMode;
use iroh_relay::server::Server;
use proxenos_agora::access::MeshAccessControl;
use proxenos_agora::config::RelaySection;
use proxenos_agora::door::{
    ANSWER_ALREADY_CURRENT, ANSWER_INSTALLED, AdmitAny, DoorBounds, DoorRefusal, REFUSAL_CODE,
    SnapshotDoor,
};
use proxenos_agora::events::EventLog;
use proxenos_agora::slots::SlotRegistry;
use proxenos_agora::store::InstallOutcome;
use proxenos_ipc::{AdmissionHook, CloseCause, IrohTransport, MeshConn, MeshTransport};
use proxenos_mesh_cert::{
    AuthorizedSet, MeshRoot, RelayVoucherPayload, VOUCHER_TIER_PREMIUM, VerifierPolicy,
    VoucherIssuerKey, encode_token, mint_voucher,
};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio_util::sync::CancellationToken;

use proxenos_mesh::coord::{CoordRequest, CoordResponse, read_frame, write_frame};

use crate::{PATIENCE, fetch, secret, set_from, snapshot_bytes};

/// A coordinator round trip that reports failure instead of panicking.
pub(crate) async fn try_request(
    conn: &Arc<dyn MeshConn>,
    req: CoordRequest,
) -> Result<CoordResponse, String> {
    tokio::time::timeout(PATIENCE, async {
        let mut stream = conn.open_stream().await.map_err(|e| format!("open: {e}"))?;
        write_frame(&mut stream, &req)
            .await
            .map_err(|e| format!("write: {e}"))?;
        read_frame(&mut stream)
            .await
            .map_err(|e| format!("read: {e}"))
    })
    .await
    .map_err(|_| "round trip timed out".to_string())?
}

/// The door's protocol name. The first run's placeholder name is kept as the
/// constant's name because the frozen measurement instruments use it.
pub(crate) const PLACEHOLDER_ALPN: &[u8] = proxenos_mesh::SUBMIT_ALPN;

const WARMING_SECS: u64 = 120;
const SLACK_SECS: u64 = 86_400;

pub(crate) const COORD_SEED: u8 = 0xC0;
pub(crate) const DOOR_SEED: u8 = 0xD0;
pub(crate) const MEMBER_SEED: u8 = 0x11;
pub(crate) const JOINER_SEED: u8 = 0x22;

pub(crate) const COORD_DEV: &str = "00000000-0000-4000-8000-0000000000c0";
pub(crate) const MEMBER_DEV: &str = "00000000-0000-4000-8000-0000000000a1";
pub(crate) const JOINER_DEV: &str = "00000000-0000-4000-8000-0000000000f1";

pub(crate) fn id(seed: u8) -> [u8; 32] {
    *secret(seed).public().as_bytes()
}

/// The door's two forms (the operator picks after the run).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    /// 2a: the door's endpoint under the coordinator's own key.
    CoordinatorKey,
    /// 2b: the door's endpoint under a key of its own.
    OwnKey,
}

impl Form {
    pub(crate) fn seed(self) -> u8 {
        match self {
            Self::CoordinatorKey => COORD_SEED,
            Self::OwnKey => DOOR_SEED,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::CoordinatorKey => "2a (coordinator key)",
            Self::OwnKey => "2b (own key)",
        }
    }
}

pub(crate) fn issuer() -> VoucherIssuerKey {
    VoucherIssuerKey::from_seed(&[7u8; 32]).expect("valid P-256 scalar")
}

pub(crate) fn token_for(root: &MeshRoot) -> String {
    let now = proxenos_agora::boot::now_unix();
    let voucher = mint_voucher(
        &issuer(),
        RelayVoucherPayload {
            format_version: 0,
            root_pub_sec1: root.root_public_sec1(),
            tier: VOUCHER_TIER_PREMIUM,
            issued_at_unix: now - 60,
            expires_at_unix: now + 7 * 86_400,
            issuer_key_id: vec![],
        },
    )
    .expect("mint");
    encode_token(&voucher)
}

pub(crate) fn relay_mode(url: Option<&str>, token: Option<&str>) -> RelayMode {
    let Some(url) = url else {
        return RelayMode::Disabled;
    };
    let url: iroh::RelayUrl = url.parse().expect("relay url");
    let config = iroh::RelayConfig::from(url);
    let config = match token {
        Some(t) => config.with_auth_token(t),
        None => config,
    };
    RelayMode::Custom(iroh::RelayMap::from_iter([config]))
}

/// A hermetic mDNS service name, unique per process: the production name
/// would reach the house LAN's real seats.
pub(crate) fn test_mdns_name() -> String {
    format!("proxenos-r2-test-{}", std::process::id())
}

/// Where a leg points its endpoints.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Posture {
    /// Register on the rig's local relay.
    pub(crate) relay: bool,
    /// mDNS under the rig's test service name.
    pub(crate) discovery: bool,
}

pub(crate) fn bounds() -> DoorBounds {
    DoorBounds::PROVISIONAL
}

/// A gated relay with one boot-seeded slot (members: the coordinator and one
/// member), its coordinator, and optionally the door.
pub(crate) struct Rig {
    pub(crate) server: Server,
    pub(crate) registry: Arc<SlotRegistry>,
    pub(crate) root: MeshRoot,
    pub(crate) url: String,
    pub(crate) token: String,
    pub(crate) snap1: Vec<u8>,
    pub(crate) mdns: String,
    shutdown: CancellationToken,
    tasks: Vec<tokio::task::JoinHandle<()>>,
    _dir: tempfile::TempDir,
}

pub(crate) fn members1() -> [([u8; 32], &'static str); 2] {
    [(id(COORD_SEED), COORD_DEV), (id(MEMBER_SEED), MEMBER_DEV)]
}

pub(crate) fn members2() -> [([u8; 32], &'static str); 3] {
    [
        (id(COORD_SEED), COORD_DEV),
        (id(MEMBER_SEED), MEMBER_DEV),
        (id(JOINER_SEED), JOINER_DEV),
    ]
}

impl Rig {
    pub(crate) async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = MeshRoot::generate();
        let events_path = dir.path().join("relay-events.jsonl");
        let events = Arc::new(EventLog::new(Some(events_path)));
        let registry = Arc::new(SlotRegistry::new(
            VerifierPolicy::AllowDevSoftware,
            WARMING_SECS,
            SLACK_SECS,
            events.clone(),
        ));
        let snap1 = snapshot_bytes(&root, 1, &members1(), &[]);
        assert!(matches!(
            registry.seed_boot_slot(
                &root.root_public_sec1(),
                &snap1,
                proxenos_agora::boot::now_unix()
            ),
            InstallOutcome::Installed { members: 2, .. }
        ));
        let gate = MeshAccessControl::with_entitlement(
            events,
            registry.clone(),
            vec![issuer().public_sec1()],
            WARMING_SECS,
            id(COORD_SEED),
        );
        let section = RelaySection {
            http_bind: "127.0.0.1:0".parse().unwrap(),
            tls: None,
            entitlement: None,
        };
        let server = proxenos_agora::relay::spawn(&section, Arc::new(gate))
            .await
            .expect("relay spawns");
        let url = format!("http://{}", server.http_addr().expect("http listener"));
        let token = token_for(&root);
        Self {
            server,
            registry,
            root,
            url,
            token,
            snap1,
            mdns: test_mdns_name(),
            shutdown: CancellationToken::new(),
            tasks: Vec::new(),
            _dir: dir,
        }
    }

    pub(crate) fn snap2(&self) -> Vec<u8> {
        snapshot_bytes(&self.root, 2, &members2(), &[])
    }

    fn mdns_for(&self, posture: Posture) -> Option<&str> {
        posture.discovery.then_some(self.mdns.as_str())
    }

    /// The coordinator, under the key the gate self-admits.
    pub(crate) async fn coordinator(&mut self, posture: Posture) -> Arc<IrohTransport> {
        let view: Arc<dyn proxenos_ipc::MembershipView> = self.registry.clone();
        let transport = Arc::new(
            IrohTransport::bind(
                secret(COORD_SEED),
                vec![proxenos_mesh::COORD_ALPN.to_vec()],
                relay_mode(posture.relay.then_some(self.url.as_str()), None),
                AdmissionHook::with_view(view),
                true,
                self.mdns_for(posture),
            )
            .await
            .expect("coordinator binds"),
        );
        self.tasks
            .push(tokio::spawn(proxenos_agora::coord::serve_hosted(
                self.registry.clone(),
                transport.clone(),
                self.shutdown.child_token(),
            )));
        transport
    }

    /// [`coordinator`](Self::coordinator) under a per-source `cap`, bound
    /// as a relay box binds it (`bind_at`).
    pub(crate) async fn coordinator_capped(
        &mut self,
        posture: Posture,
        cap: proxenos_ipc::SourceCap,
    ) -> Arc<IrohTransport> {
        let view: Arc<dyn proxenos_ipc::MembershipView> = self.registry.clone();
        let transport = Arc::new(
            IrohTransport::bind_at(
                secret(COORD_SEED),
                vec![proxenos_mesh::COORD_ALPN.to_vec()],
                relay_mode(posture.relay.then_some(self.url.as_str()), None),
                AdmissionHook::with_view(view),
                proxenos_ipc::BindAddr::LoopbackOnly,
                self.mdns_for(posture),
                cap,
            )
            .await
            .expect("coordinator binds"),
        );
        self.tasks
            .push(tokio::spawn(proxenos_agora::coord::serve_hosted(
                self.registry.clone(),
                transport.clone(),
                self.shutdown.child_token(),
            )));
        transport
    }

    /// The door, in `form`, serving until the rig stops.
    pub(crate) async fn door(
        &mut self,
        form: Form,
        posture: Posture,
        bounds: DoorBounds,
    ) -> (Arc<IrohTransport>, Arc<SnapshotDoor>) {
        let transport = Arc::new(
            IrohTransport::bind(
                secret(form.seed()),
                vec![PLACEHOLDER_ALPN.to_vec()],
                relay_mode(posture.relay.then_some(self.url.as_str()), None),
                AdmissionHook::with_view(Arc::new(AdmitAny)),
                true,
                self.mdns_for(posture),
            )
            .await
            .expect("door binds"),
        );
        let door = SnapshotDoor::new(
            self.registry.clone(),
            vec![issuer().public_sec1()],
            bounds,
            Arc::new(proxenos_agora::boot::now_unix),
        );
        self.tasks.push(tokio::spawn(
            door.clone()
                .serve(transport.clone(), self.shutdown.child_token()),
        ));
        (transport, door)
    }

    /// A seat endpoint under `seed`, admitting `admits` (its ordinary hook
    /// over a verified set, or any endpoint).
    pub(crate) async fn seat(
        &self,
        seed: u8,
        admits: SeatHook,
        posture: Posture,
    ) -> Arc<IrohTransport> {
        let hook = match admits {
            SeatHook::Set(set) => AdmissionHook::new(Arc::new(RwLock::new(set))),
            SeatHook::SetAnd(set, extra) => {
                AdmissionHook::with_view(Arc::new(SetAnd { set, extra }))
            }
            SeatHook::Any => AdmissionHook::with_view(Arc::new(AdmitAny)),
        };
        Arc::new(
            IrohTransport::bind(
                secret(seed),
                vec![proxenos_mesh::PRESENCE_ALPN.to_vec()],
                relay_mode(
                    posture.relay.then_some(self.url.as_str()),
                    Some(self.token.as_str()),
                ),
                hook,
                true,
                self.mdns_for(posture),
            )
            .await
            .expect("seat binds"),
        )
    }

    /// The verified set of `bytes` (a seat's ordinary hook over it).
    pub(crate) fn set(&self, bytes: &[u8]) -> AuthorizedSet {
        set_from(bytes, &self.root.root_public_sec1())
    }

    /// The slot's installed epoch, read through its serving state.
    pub(crate) fn slot_epoch(&self) -> u64 {
        let authority = self.root.root_public_sec1();
        let slot = self
            .registry
            .resolve_by_authority(&authority)
            .expect("slot");
        match slot.coord_state().fetch(&authority, 0) {
            proxenos_mesh::coord_server::FetchOutcome::Newer { snapshot } => {
                snapshot_epoch(&snapshot)
            }
            _ => 0,
        }
    }

    pub(crate) async fn stop(self) {
        self.shutdown.cancel();
        for t in self.tasks {
            let _ = t.await;
        }
        drop(self.server);
    }
}

pub(crate) fn snapshot_epoch(bytes: &[u8]) -> u64 {
    use prost::Message as _;
    let snap = proxenos_mesh_cert::SignedSnapshot::decode(bytes).unwrap();
    proxenos_mesh_cert::SnapshotPayload::decode(snap.payload.as_slice())
        .unwrap()
        .epoch
}

pub(crate) enum SeatHook {
    Set(AuthorizedSet),
    /// The ordinary hook over a verified set, widened by one more id (the
    /// 2b door's, which no snapshot names).
    SetAnd(AuthorizedSet, [u8; 32]),
    Any,
}

/// A verified set plus one extra admitted id.
#[derive(Debug)]
struct SetAnd {
    set: AuthorizedSet,
    extra: [u8; 32],
}

impl proxenos_ipc::MembershipView for SetAnd {
    fn admits(&self, id: &proxenos_ipc::MeshId) -> bool {
        *id == self.extra || self.set.contains(id)
    }
}

/// What a submitter observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reply {
    Installed,
    AlreadyCurrent,
    /// No answer byte; the connection closed with this cause, after these
    /// stream bytes.
    Refused {
        bytes: Vec<u8>,
        cause: CloseCause,
    },
    /// The dial or the stream failed before any answer (not the door's
    /// refusal).
    Failed(String),
}

/// Submit `body` (an already-encoded request) over an established `conn`.
pub(crate) async fn submit_on(conn: Arc<dyn MeshConn>, body: &[u8]) -> Reply {
    // A refusal can close the connection before the stream opens (over the
    // bound the door closes at accept): the submitter then sees no bytes and
    // the same close, which is the same answer.
    let mut stream = match conn.open_stream().await {
        Ok(s) => s,
        Err(_) => {
            let cause = tokio::time::timeout(PATIENCE, conn.closed())
                .await
                .unwrap_or(CloseCause::Transport("no close within patience".into()));
            return Reply::Refused {
                bytes: vec![],
                cause,
            };
        }
    };
    let wrote = async {
        stream.write_all(body).await?;
        stream.shutdown().await
    }
    .await;
    let mut got = Vec::new();
    let read = stream.read_to_end(&mut got).await;
    if wrote.is_ok() && read.is_ok() && got.len() == 1 {
        conn.close(0, b"");
        return match got[0] {
            ANSWER_INSTALLED => Reply::Installed,
            ANSWER_ALREADY_CURRENT => Reply::AlreadyCurrent,
            other => Reply::Failed(format!("unknown answer {other:#x}")),
        };
    }
    let cause = tokio::time::timeout(PATIENCE, conn.closed())
        .await
        .unwrap_or(CloseCause::Transport("no close within patience".into()));
    Reply::Refused { bytes: got, cause }
}

/// Dial the door directly and submit.
pub(crate) async fn submit(
    seat: &IrohTransport,
    door_id: [u8; 32],
    hints: &[SocketAddr],
    body: &[u8],
) -> Reply {
    match seat.dial(door_id, hints, PLACEHOLDER_ALPN).await {
        Ok(conn) => submit_on(Arc::from(conn), body).await,
        Err(e) => Reply::Failed(format!("dial: {e}")),
    }
}

pub(crate) fn the_refusal() -> Reply {
    Reply::Refused {
        bytes: vec![],
        cause: CloseCause::Peer {
            code: u64::from(REFUSAL_CODE),
            reason: vec![],
        },
    }
}

/// A member's coordinator fetch round trip (direct hints): the installed
/// epoch it is served.
pub(crate) async fn member_fetch_epoch(
    seat: &IrohTransport,
    coord_hints: &[SocketAddr],
    authority: &[u8],
) -> Result<u64, String> {
    let conn: Arc<dyn MeshConn> = Arc::from(
        seat.dial(id(COORD_SEED), coord_hints, proxenos_mesh::COORD_ALPN)
            .await
            .map_err(|e| format!("dial: {e}"))?,
    );
    if conn.alpn() != proxenos_mesh::COORD_ALPN {
        return Err(format!(
            "negotiated {:?}",
            String::from_utf8_lossy(&conn.alpn())
        ));
    }
    let resp = try_request(&conn, fetch(authority, 0)).await;
    conn.close(0, b"");
    match resp?.body {
        Some(proxenos_mesh::coord::coord_response::Body::Newer(n)) => {
            Ok(snapshot_epoch(&n.snapshot))
        }
        other => Err(format!("{other:?}")),
    }
}

pub(crate) async fn wait_permits(door: &SnapshotDoor, want: usize) -> bool {
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        if door.available_permits() == want {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

// ---- pins --------------------------------------------------------------------

/// Every refusal, at every step a submitter can reach, is the same answer:
/// no stream bytes and the connection closed with the one code and an empty
/// reason. Beside them, the two answers (controls). An older snapshot from a
/// machine it names is one of the refusals.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_door_refusal_is_one_identical_answer() {
    let mut rig = Rig::start().await;
    let posture = Posture::default();
    let (door_t, door) = rig.door(Form::OwnKey, posture, bounds()).await;
    let hints = door_t.bound_sockets();
    let door_id = door_t.local_id();
    let joiner = rig.seat(JOINER_SEED, SeatHook::Any, posture).await;
    let member = rig.seat(MEMBER_SEED, SeatHook::Any, posture).await;
    let snap2 = rig.snap2();
    let token = rig.token.clone();

    let other_root = MeshRoot::generate();
    let empty_root = MeshRoot::generate();
    // A registered EMPTY slot (the purchase path creates one).
    rig.registry.get_or_create(
        &empty_root.root_public_sec1(),
        proxenos_agora::boot::now_unix(),
    );
    let unnamed = snapshot_bytes(&rig.root, 2, &members1(), &[]);
    let cases: Vec<(&str, Vec<u8>, &IrohTransport)> = vec![
        ("oversize", vec![0u8; bounds().request_cap + 1], &joiner),
        ("malformed framing", vec![0xff], &joiner),
        (
            "bad voucher",
            encode_request("not-a-voucher", &snap2),
            &joiner,
        ),
        (
            "no slot for the voucher's root",
            encode_request(&token_for(&other_root), &snap2),
            &joiner,
        ),
        (
            "empty slot",
            encode_request(&token_for(&empty_root), &snap2),
            &joiner,
        ),
        (
            "current bytes, submitter not named",
            encode_request(&token, &rig.snap1),
            &joiner,
        ),
        (
            "undecodable snapshot",
            encode_request(&token, b"junk"),
            &joiner,
        ),
        (
            "another root's snapshot",
            encode_request(&token, &snapshot_bytes(&other_root, 5, &members2(), &[])),
            &joiner,
        ),
        (
            "this root's newer snapshot, its signature failing",
            encode_request(&token, &bad_root_signature(&snap2)),
            &joiner,
        ),
        (
            "a newer root-signed snapshot whose verification refuses (one endpoint, two names)",
            encode_request(
                &token,
                &snapshot_bytes(
                    &rig.root,
                    3,
                    &[
                        (id(MEMBER_SEED), MEMBER_DEV),
                        (id(JOINER_SEED), JOINER_DEV),
                        (id(JOINER_SEED), "00000000-0000-4000-8000-0000000000ee"),
                    ],
                    &[],
                ),
            ),
            &joiner,
        ),
        (
            "newer snapshot, submitter not named",
            encode_request(&token, &unnamed),
            &joiner,
        ),
    ];
    for (label, body, seat) in &cases {
        let got = submit(seat, door_id, &hints, body).await;
        assert_eq!(got, the_refusal(), "{label}");
    }
    // Controls: the two answers.
    assert_eq!(
        submit(
            &member,
            door_id,
            &hints,
            &encode_request(&token, &rig.snap1)
        )
        .await,
        Reply::AlreadyCurrent,
        "current bytes to a machine they name"
    );
    assert_eq!(
        submit(&joiner, door_id, &hints, &encode_request(&token, &snap2)).await,
        Reply::Installed
    );
    // An OLDER snapshot from a machine it names: the same refusal.
    assert_eq!(
        submit(
            &member,
            door_id,
            &hints,
            &encode_request(&token, &rig.snap1)
        )
        .await,
        the_refusal(),
        "an older snapshot naming the submitter"
    );
    assert_eq!(rig.slot_epoch(), 2);
    let counts = door.counters();
    assert_eq!(counts.installed(), 1);
    assert_eq!(counts.already_current(), 1);
    assert_eq!(counts.refused_total(), cases.len() as u64 + 1);
    for step in [
        DoorRefusal::Oversize,
        DoorRefusal::Malformed,
        DoorRefusal::Voucher,
        DoorRefusal::NoSlot,
        DoorRefusal::EmptySlot,
        DoorRefusal::CurrentNotNamed,
        DoorRefusal::Decode,
        DoorRefusal::Verify,
        DoorRefusal::NotNamed,
        DoorRefusal::EarlyEpoch,
    ] {
        assert_eq!(counts.refused(step), 1, "{step:?} counted once");
    }
    assert_eq!(
        counts.refused(DoorRefusal::Signature),
        2,
        "another root's snapshot and a failing signature, both at the signature"
    );
    rig.stop().await;
}

/// The bound's permit and the read deadline are released on every exit
/// path. Two doors, each with a bound of ONE, so nothing races a deadline:
/// - the first, with a read deadline no submission here can reach, holds its
///   permit for a silent connection while a second submitter gets the same
///   refusal over the bound; the silent client then closes, the permit comes
///   back, and each refusal kind and both answers run in sequence with the
///   permit back after each;
/// - the second, under another key, with a short deadline and nothing else
///   connecting, closes a silent connection at the deadline with the same
///   refusal and frees its permit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_bound_and_the_deadline_are_released_on_every_exit_path() {
    let mut rig = Rig::start().await;
    let posture = Posture::default();
    let bounds = |read_deadline| DoorBounds {
        read_deadline,
        max_conns: 1,
        ..DoorBounds::PROVISIONAL
    };
    // Far past any dial, handshake or submission on a loaded box: the first
    // door's deadline never fires during this test.
    let (door_t, door) = rig
        .door(Form::OwnKey, posture, bounds(Duration::from_secs(600)))
        .await;
    let hints = door_t.bound_sockets();
    let door_id = door_t.local_id();
    let joiner = rig.seat(JOINER_SEED, SeatHook::Any, posture).await;
    let member = rig.seat(MEMBER_SEED, SeatHook::Any, posture).await;
    let token = rig.token.clone();
    let snap2 = rig.snap2();

    // A connection that sends nothing holds the one permit.
    let silent: Arc<dyn MeshConn> = Arc::from(
        joiner
            .dial(door_id, &hints, PLACEHOLDER_ALPN)
            .await
            .expect("dial"),
    );
    assert!(
        wait_permits(&door, 0).await,
        "the silent connection holds the permit"
    );
    // Over the bound: the same refusal, while the silent one is held.
    assert_eq!(
        submit(
            &member,
            door_id,
            &hints,
            &encode_request(&token, &rig.snap1)
        )
        .await,
        the_refusal(),
        "over the bound"
    );
    // The silent client gives up: the permit comes back.
    silent.close(0, b"");
    assert!(
        wait_permits(&door, 1).await,
        "a client's close released the permit"
    );

    let paths: Vec<(&str, Vec<u8>, &IrohTransport, Reply)> = vec![
        ("oversize", vec![0u8; 16 * 1024 + 1], &joiner, the_refusal()),
        (
            "voucher",
            encode_request("x", &snap2),
            &joiner,
            the_refusal(),
        ),
        (
            "not named",
            encode_request(&token, &snapshot_bytes(&rig.root, 2, &members1(), &[])),
            &joiner,
            the_refusal(),
        ),
        (
            "already current",
            encode_request(&token, &rig.snap1),
            &member,
            Reply::AlreadyCurrent,
        ),
        (
            "installed",
            encode_request(&token, &snap2),
            &joiner,
            Reply::Installed,
        ),
        (
            "older (after install)",
            encode_request(&token, &rig.snap1),
            &member,
            the_refusal(),
        ),
    ];
    for (label, body, seat, want) in paths {
        assert_eq!(submit(seat, door_id, &hints, &body).await, want, "{label}");
        assert!(
            wait_permits(&door, 1).await,
            "{label}: the permit came back"
        );
    }
    // Over the bound once; the silent client's own close once (its stream
    // never opened: `Unread`).
    assert_eq!(door.counters().refused(DoorRefusal::OverBound), 1);
    assert_eq!(door.counters().refused(DoorRefusal::Unread), 1);
    door_t.endpoint().close().await;

    // The second door: its deadline, with nothing else connecting. It binds
    // under the other form's key (no coordinator endpoint runs in this
    // test), so no path or address the joiner learned for the first door's
    // id can stand in for it, and its id is read from its own transport.
    let (door_t, door) = rig
        .door(
            Form::CoordinatorKey,
            posture,
            bounds(Duration::from_millis(600)),
        )
        .await;
    let (hints, door_id) = (door_t.bound_sockets(), door_t.local_id());
    let silent: Arc<dyn MeshConn> = Arc::from(
        joiner
            .dial(door_id, &hints, PLACEHOLDER_ALPN)
            .await
            .expect("dial the second door"),
    );
    let cause = tokio::time::timeout(PATIENCE, silent.closed())
        .await
        .expect("the read deadline closed the silent connection");
    assert_eq!(
        cause,
        CloseCause::Peer {
            code: u64::from(REFUSAL_CODE),
            reason: vec![]
        },
        "the deadline's refusal is the same answer"
    );
    assert!(
        wait_permits(&door, 1).await,
        "the deadline released the permit"
    );
    assert_eq!(door.counters().refused(DoorRefusal::Unread), 1);
    rig.stop().await;
}

/// The placeholder request: a big-endian `u16` voucher length, the voucher
/// token's bytes, then the snapshot's bytes to the end.
pub(crate) fn encode_request(voucher_token: &str, snapshot: &[u8]) -> Vec<u8> {
    let token = voucher_token.as_bytes();
    let len = u16::try_from(token.len()).unwrap_or(u16::MAX);
    let mut out = Vec::with_capacity(2 + token.len() + snapshot.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&token[..usize::from(len)]);
    out.extend_from_slice(snapshot);
    out
}

/// `bytes` (a signed snapshot) with its root signature's last byte flipped.
pub(crate) fn bad_root_signature(bytes: &[u8]) -> Vec<u8> {
    use prost::Message as _;
    let mut snap = proxenos_mesh_cert::SignedSnapshot::decode(bytes).unwrap();
    let last = snap.root_sig.len() - 1;
    snap.root_sig[last] ^= 0x01;
    snap.encode_to_vec()
}

/// rr-door-cap-shared-1's run: a seat that reaches the relay box's
/// coordinator through the relay (by id and relay URL, no direct hint) is
/// NOT counted by the per-source cap, so it neither takes nor is refused a
/// share; a direct dial to the same endpoint is counted.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_relayed_coordinator_connection_is_not_counted_and_a_direct_one_is() {
    let mut rig = Rig::start().await;
    let relayed = Posture {
        relay: true,
        discovery: false,
    };
    // Share 1: one more counted connection from 127.0.0.1 would be refused.
    let cap = proxenos_ipc::SourceCap::new(1);
    let coord = rig.coordinator_capped(relayed, cap.clone()).await;
    let member = rig.seat(MEMBER_SEED, SeatHook::Any, relayed).await;
    let held = tokio::time::timeout(
        PATIENCE,
        member.dial_with_relay(id(COORD_SEED), &rig.url, &[], proxenos_mesh::COORD_ALPN),
    )
    .await
    .expect("the relayed dial finished")
    .expect("the member reaches the coordinator through the relay");
    assert_eq!(
        (cap.retried(), cap.refused(), cap.live_sources()),
        (0, 0, 0),
        "a relayed connection reached the cap"
    );
    // Held: iroh may add a direct path to the same connection once it has
    // learned the addresses. That is a path inside the connection, not a new
    // incoming attempt, so the cap still never sees it.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let path = held.path().path_kind;
    assert_eq!(
        (cap.retried(), cap.refused(), cap.live_sources()),
        (0, 0, 0),
        "the held relayed connection reached the cap later (path now {path:?})"
    );
    println!("relayed coordinator connection after 5 s: path {path:?}");
    // The direct control: the same coordinator, dialed by address.
    let direct = rig
        .seat(JOINER_SEED, SeatHook::Any, Posture::default())
        .await;
    let _ = tokio::time::timeout(
        PATIENCE,
        direct.dial(
            id(COORD_SEED),
            &coord.bound_sockets(),
            proxenos_mesh::COORD_ALPN,
        ),
    )
    .await;
    assert!(
        cap.retried() >= 1,
        "a direct dial was not gated by the cap (the control)"
    );
    drop(held);
    rig.stop().await;
}
