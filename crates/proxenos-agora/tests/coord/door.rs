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
use proxenos_ipc::{
    AdmissionHook, CloseCause, IrohTransport, MeshConn, MeshTransport, RegistrationExemption,
};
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
    /// The relay's gate.
    pub(crate) gate: Arc<MeshAccessControl>,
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
        let gate = Arc::new(MeshAccessControl::with_entitlement(
            events,
            registry.clone(),
            vec![issuer().public_sec1()],
            WARMING_SECS,
            id(COORD_SEED),
        ));
        let section = RelaySection {
            http_bind: "127.0.0.1:0".parse().unwrap(),
            tls: None,
            entitlement: None,
        };
        let server = proxenos_agora::relay::spawn(&section, gate.clone())
            .await
            .expect("relay spawns");
        let url = format!("http://{}", server.http_addr().expect("http listener"));
        let token = token_for(&root);
        Self {
            server,
            registry,
            gate,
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
        self.serve_coordinator(view, posture, proxenos_ipc::SourceCap::off())
            .await
    }

    pub(crate) async fn serve_coordinator(
        &mut self,
        view: Arc<dyn proxenos_ipc::MembershipView>,
        posture: Posture,
        cap: proxenos_ipc::SourceCap,
    ) -> Arc<IrohTransport> {
        let exempt = IrohTransport::bind_exempt(
            RegistrationExemption::HostedCoordinator,
            secret(COORD_SEED),
            relay_mode(posture.relay.then_some(self.url.as_str()), None),
            view,
            proxenos_ipc::BindAddr::LoopbackOnly,
            self.mdns_for(posture),
            cap,
        )
        .await
        .expect("coordinator binds");
        let transport = exempt.transport().clone();
        self.tasks
            .push(tokio::spawn(proxenos_agora::coord::serve_hosted(
                self.registry.clone(),
                exempt,
                self.shutdown.child_token(),
            )));
        transport
    }

    /// [`coordinator`](Self::coordinator) under a per-source `cap`, bound
    /// as a relay box binds it (`bind_exempt`).
    pub(crate) async fn coordinator_capped(
        &mut self,
        posture: Posture,
        cap: proxenos_ipc::SourceCap,
    ) -> Arc<IrohTransport> {
        let view: Arc<dyn proxenos_ipc::MembershipView> = self.registry.clone();
        self.serve_coordinator(view, posture, cap).await
    }

    /// The door, in `form`, serving until the rig stops.
    pub(crate) async fn door(
        &mut self,
        form: Form,
        posture: Posture,
        bounds: DoorBounds,
    ) -> (Arc<IrohTransport>, Arc<SnapshotDoor>) {
        let exempt = IrohTransport::bind_exempt(
            RegistrationExemption::SnapshotDoor,
            secret(form.seed()),
            relay_mode(posture.relay.then_some(self.url.as_str()), None),
            Arc::new(AdmitAny),
            proxenos_ipc::BindAddr::LoopbackOnly,
            self.mdns_for(posture),
            proxenos_ipc::SourceCap::off(),
        )
        .await
        .expect("door binds");
        let transport = exempt.transport().clone();
        let door = SnapshotDoor::new(
            self.registry.clone(),
            vec![issuer().public_sec1()],
            bounds,
            Arc::new(proxenos_agora::boot::now_unix),
        );
        self.tasks.push(tokio::spawn(
            door.clone().serve(exempt, self.shutdown.child_token()),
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
            .expect("seat binds")
            .0,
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
            proxenos_mesh::coord_server::FetchOutcome::Newer { frame } => {
                use prost::Message as _;
                use proxenos_mesh::coord::{CoordResponse, coord_response::Body};
                match CoordResponse::decode(&frame[4..]).unwrap().body {
                    Some(Body::Newer(newer)) => snapshot_epoch(&newer.snapshot),
                    other => panic!("not a list: {other:?}"),
                }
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

    fn is_member(&self, id: &proxenos_ipc::MeshId) -> bool {
        self.admits(id)
    }

    fn relayed_meshes(&self, _: &proxenos_ipc::MeshId) -> Vec<[u8; 32]> {
        Vec::new()
    }

    fn has_room(&self, _: Option<&proxenos_ipc::MeshId>) -> bool {
        true
    }

    /// A seat's join endpoint carries the seat's rule (coordinator-roles part
    /// 1); the door's id names no member, so it is never keyless.
    fn keyless_answer(
        &self,
        peer: &proxenos_ipc::MeshId,
        alpn: &[u8],
        side: proxenos_ipc::ConnSide,
        local: &proxenos_ipc::MeshId,
    ) -> proxenos_ipc::KeylessAnswer {
        proxenos_ipc::keyless_rule(&self.set, peer, alpn, side, local)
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
    match seat
        .dial_for_test(door_id, hints, proxenos_mesh::SUBMIT_ALPN)
        .await
    {
        Ok(conn) => submit_on(conn, body).await,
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
    let conn: Arc<dyn MeshConn> = seat
        .dial_for_test(id(COORD_SEED), coord_hints, proxenos_mesh::COORD_ALPN)
        .await
        .map_err(|e| format!("dial: {e}"))?;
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
    let silent: Arc<dyn MeshConn> = joiner
        .dial_for_test(door_id, &hints, proxenos_mesh::SUBMIT_ALPN)
        .await
        .expect("dial");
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
    door_t.close().await;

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
    let silent: Arc<dyn MeshConn> = joiner
        .dial_for_test(door_id, &hints, proxenos_mesh::SUBMIT_ALPN)
        .await
        .expect("dial the second door");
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
        direct.dial_for_test(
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

/// The transport tells once of a seat's handshake through the relay (by id and
/// relay URL, no direct hint), with the seat's own key, and once of a direct dial's
/// to the same endpoint that the hook refuses, without a key.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_coordinator_handshake_is_told_once_by_relay_and_directly() {
    let mut rig = Rig::start().await;
    let relayed = Posture {
        relay: true,
        discovery: false,
    };
    let coord = rig.coordinator(relayed).await;
    let told = Arc::new(std::sync::Mutex::new(Vec::new()));
    let tells = told.clone();
    coord.tell_ended_handshakes(move |proven| tells.lock().unwrap().push(proven));
    let member = rig.seat(MEMBER_SEED, SeatHook::Any, relayed).await;
    let held = tokio::time::timeout(
        PATIENCE,
        member.dial_with_relay(id(COORD_SEED), &rig.url, &[], proxenos_mesh::COORD_ALPN),
    )
    .await
    .expect("the relayed dial finished")
    .expect("the member reaches the coordinator through the relay");
    // Held, as in the test above: a direct path that iroh adds later is a
    // path inside the connection, not a new handshake.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(
        *told.lock().unwrap(),
        [Some(id(MEMBER_SEED))],
        "a relayed handshake (path now {:?})",
        held.path().path_kind
    );
    // The same coordinator, dialed by address by one that is no member.
    let direct = rig
        .seat(JOINER_SEED, SeatHook::Any, Posture::default())
        .await;
    let _ = tokio::time::timeout(
        PATIENCE,
        direct.dial_for_test(
            id(COORD_SEED),
            &coord.bound_sockets(),
            proxenos_mesh::COORD_ALPN,
        ),
    )
    .await;
    let _ = tokio::time::timeout(PATIENCE, async {
        while told.lock().unwrap().len() < 2 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await;
    assert_eq!(
        *told.lock().unwrap(),
        [Some(id(MEMBER_SEED)), None],
        "the direct dial, which the hook refuses"
    );
    drop(held);
    rig.stop().await;
}

// ---- R2b: the build's owed pins ----------------------------------------------

/// A transport-key file for `seed`, as a relay box's deployment injects one.
fn key_file(dir: &std::path::Path, name: &str, seed: u8) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, proxenos_types::hex(&[seed; 32])).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    #[cfg(windows)]
    proxenos_ipc::set_owner_only_acl(&path).unwrap();
    path
}

fn door_table(dir: &std::path::Path, seed: u8) -> proxenos_agora::config::DoorSection {
    toml::from_str(&format!(
        "bind = \"127.0.0.1:0\"\ntransport_key = {:?}\n",
        key_file(dir, "door.key", seed)
    ))
    .unwrap()
}

/// The door as agora's start-up binds it (`door::bind`), over the rig's
/// registry, with its own event sink, not yet serving.
pub(crate) async fn bound_door(
    rig: &Rig,
    dir: &std::path::Path,
    cap: proxenos_ipc::SourceCap,
) -> proxenos_agora::door::BoundDoor {
    proxenos_agora::door::bind(
        Some(&door_table(dir, DOOR_SEED)),
        id(COORD_SEED),
        rig.registry.clone(),
        vec![issuer().public_sec1()],
        Arc::new(EventLog::new(Some(dir.join("door-events.jsonl")))),
        cap,
    )
    .await
    .expect("the door binds")
    .expect("the table is present")
}

/// The door as agora's start-up binds and then serves it.
pub(crate) async fn wired_door(
    rig: &Rig,
    dir: &std::path::Path,
    cap: proxenos_ipc::SourceCap,
    shutdown: &CancellationToken,
) -> proxenos_agora::door::RunningDoor {
    bound_door(rig, dir, cap)
        .await
        .serve(shutdown.child_token())
}

/// No door table: no door starts, and nothing is bound.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_no_door_table_no_door_starts() {
    let rig = Rig::start().await;
    let started = proxenos_agora::door::bind(
        None,
        id(COORD_SEED),
        rig.registry.clone(),
        vec![issuer().public_sec1()],
        Arc::new(EventLog::new(None)),
        proxenos_ipc::SourceCap::off(),
    )
    .await
    .expect("no table is not an error");
    assert!(started.is_none(), "a door started with no table");
    rig.stop().await;
}

/// The door runs under a key of its own: the coordinator's refuses start.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_door_key_equal_to_the_coordinators_refuses_start() {
    let rig = Rig::start().await;
    let dir = tempfile::tempdir().unwrap();
    let err = proxenos_agora::door::bind(
        Some(&door_table(dir.path(), COORD_SEED)),
        id(COORD_SEED),
        rig.registry.clone(),
        vec![issuer().public_sec1()],
        Arc::new(EventLog::new(None)),
        proxenos_ipc::SourceCap::off(),
    )
    .await
    .err()
    .expect("the coordinator's key refuses the door");
    assert!(err.to_string().contains("the coordinator's"), "{err}");
    rig.stop().await;
}

/// A door whose endpoint closes though nobody asked for it says so in one error
/// line that names no machine and no address. A stop says nothing.
#[tokio::test]
async fn a_door_that_closes_by_itself_is_said_once_and_a_stop_is_not() {
    const SAID: &str = "the snapshot door closed by itself";
    let captured = crate::Captured::default();
    let _guard = captured.install();
    let rig = Rig::start().await;
    for (stops, lines) in [(true, 0), (false, 1)] {
        let dir = tempfile::tempdir().unwrap();
        let shutdown = CancellationToken::new();
        let cap = proxenos_ipc::SourceCap::off();
        let running = wired_door(&rig, dir.path(), cap, &shutdown).await;
        // Time for the door to wait for a connection before its end comes.
        tokio::time::sleep(Duration::from_millis(200)).await;
        if stops {
            shutdown.cancel();
        } else {
            running.transport.close().await;
        }
        tokio::time::timeout(PATIENCE, running.task)
            .await
            .expect("the door's task ends")
            .expect("and does not panic");
        let said = crate::relay_shares::journal_lines(&captured, SAID);
        assert_eq!(said.len(), lines, "a stop: {stops}, {said:?}");
        assert!(said.iter().all(|line| line.contains(" ERROR ")), "{said:?}");
        assert!(
            !said.iter().any(|line| line.contains("127.0.0.1")),
            "{said:?}"
        );
        crate::assert_names_none(&said, &[&id(DOOR_SEED), &id(COORD_SEED)]);
    }
    rig.stop().await;
}

/// How long a submission to a door not yet serving goes unanswered here.
const UNSERVED_PATIENCE: Duration = Duration::from_secs(3);

/// A door that is bound and not yet serving answers no submission: start-up
/// binds the door before the relay and the coordinator are up and serves it
/// after (#867's first delta review), so nothing is answered for a relay
/// that may still refuse start-up. The same door then answers the same
/// submission once it serves, which keeps the first half from passing on a
/// patience that is merely too short.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_bound_door_answers_nothing_until_it_serves() {
    let rig = Rig::start().await;
    let dir = tempfile::tempdir().unwrap();
    let shutdown = CancellationToken::new();
    let bound = bound_door(&rig, dir.path(), proxenos_ipc::SourceCap::off()).await;
    let (door_id, hints) = (
        bound.transport().local_id(),
        bound.transport().bound_sockets(),
    );
    let joiner = rig
        .seat(JOINER_SEED, SeatHook::Any, Posture::default())
        .await;
    let body = encode_request(&rig.token, &rig.snap2());
    let early =
        tokio::time::timeout(UNSERVED_PATIENCE, submit(&joiner, door_id, &hints, &body)).await;
    assert!(early.is_err(), "a door not yet serving answered: {early:?}");
    let running = bound.serve(shutdown.child_token());
    assert_eq!(
        submit(&joiner, door_id, &hints, &body).await,
        Reply::Installed
    );
    assert_eq!(running.door.counters().installed(), 1);
    shutdown.cancel();
    rig.stop().await;
}

/// How long a dropped door's address may take to be free again. iroh
/// aborts an endpoint dropped without close, and its sockets go when the
/// runtime reaps the aborted tasks, not inside the drop: a few seconds
/// leaves a loaded CI host room for that.
const RELEASE_PATIENCE: Duration = Duration::from_secs(5);

/// A door that start-up bound and then dropped unserved (a later step
/// failed) frees its address: the same key binds there again within
/// [`RELEASE_PATIENCE`].
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bound_door_dropped_unserved_frees_its_address() {
    let rig = Rig::start().await;
    let dir = tempfile::tempdir().unwrap();
    let bound = bound_door(&rig, dir.path(), proxenos_ipc::SourceCap::off()).await;
    let [fixed] = bound.transport().bound_sockets()[..] else {
        panic!("one bound address");
    };
    drop(bound);
    let table: proxenos_agora::config::DoorSection = toml::from_str(&format!(
        "bind = \"{fixed}\"\ntransport_key = {:?}\n",
        key_file(dir.path(), "door.key", DOOR_SEED)
    ))
    .unwrap();
    let deadline = Instant::now() + RELEASE_PATIENCE;
    let again = loop {
        match proxenos_agora::door::bind(
            Some(&table),
            id(COORD_SEED),
            rig.registry.clone(),
            vec![issuer().public_sec1()],
            Arc::new(EventLog::new(None)),
            proxenos_ipc::SourceCap::off(),
        )
        .await
        {
            Ok(again) => break again.expect("the table is present"),
            Err(_) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(e) => panic!("the address is not free within {RELEASE_PATIENCE:?}: {e}"),
        }
    };
    assert_eq!(again.transport().bound_sockets(), vec![fixed]);
    rig.stop().await;
}

/// A request of exactly the cap reaches the door whole through the door's
/// own QUIC limits, and one a byte over it is refused as oversize (#867's
/// first delta review). The limits' receive windows bound what a
/// connection can make the door buffer unread, not a request's size: the
/// door reads as data arrives. Through `door::bind`, not `Rig::door`, which
/// binds without those limits. The at-cap request is all voucher token,
/// under a length that needs every byte of it: read whole it is refused at
/// the voucher, and a byte short it would be refused at the framing
/// (Malformed), so what is pinned is that it was read whole.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_door_limits_carry_a_request_at_the_cap_and_refuse_one_over_it() {
    let rig = Rig::start().await;
    let dir = tempfile::tempdir().unwrap();
    let shutdown = CancellationToken::new();
    let running = wired_door(&rig, dir.path(), proxenos_ipc::SourceCap::off(), &shutdown).await;
    let (door_id, hints) = (
        running.transport.local_id(),
        running.transport.bound_sockets(),
    );
    let joiner = rig
        .seat(JOINER_SEED, SeatHook::Any, Posture::default())
        .await;
    let cap = bounds().request_cap;
    let mut at_cap = u16::try_from(cap - 2).unwrap().to_be_bytes().to_vec();
    at_cap.resize(cap, b'x');
    assert_eq!(
        submit(&joiner, door_id, &hints, &at_cap).await,
        the_refusal()
    );
    let counters = running.door.counters();
    assert_eq!(
        (
            counters.refused(DoorRefusal::Unread),
            counters.refused(DoorRefusal::Oversize),
            counters.refused(DoorRefusal::Malformed),
            counters.refused(DoorRefusal::Voucher),
            counters.refused_total()
        ),
        (0, 0, 0, 1, 1),
        "the request at the cap was not read whole"
    );
    assert_eq!(
        submit(&joiner, door_id, &hints, &vec![0u8; cap + 1]).await,
        the_refusal()
    );
    assert_eq!(counters.refused(DoorRefusal::Oversize), 1);
    assert_eq!(counters.refused(DoorRefusal::Unread), 0);
    shutdown.cancel();
    rig.stop().await;
}

/// Through the wiring: a newer snapshot that does not name its submitter is
/// the one refusal; an install by a machine it names is installed, and the
/// same bytes again are already current; each decision's event line
/// (`door_refused`, `door_installed`, `door_already_current`) names the
/// submitter's endpoint, the slot and (on a refusal) the step, and never an
/// address.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_wired_door_refuses_an_unnamed_submitter_and_logs_endpoint_and_slot_only() {
    let rig = Rig::start().await;
    let dir = tempfile::tempdir().unwrap();
    let shutdown = CancellationToken::new();
    let running = wired_door(&rig, dir.path(), proxenos_ipc::SourceCap::off(), &shutdown).await;
    let (door_id, hints) = (
        running.transport.local_id(),
        running.transport.bound_sockets(),
    );
    let joiner = rig
        .seat(JOINER_SEED, SeatHook::Any, Posture::default())
        .await;
    let unnamed = snapshot_bytes(&rig.root, 2, &members1(), &[]);
    assert_eq!(
        submit(
            &joiner,
            door_id,
            &hints,
            &encode_request(&rig.token, &unnamed)
        )
        .await,
        the_refusal()
    );
    assert_eq!(running.door.counters().refused(DoorRefusal::NotNamed), 1);
    let snap2 = rig.snap2();
    assert_eq!(
        submit(
            &joiner,
            door_id,
            &hints,
            &encode_request(&rig.token, &snap2)
        )
        .await,
        Reply::Installed
    );
    assert_eq!(
        submit(
            &joiner,
            door_id,
            &hints,
            &encode_request(&rig.token, &snap2)
        )
        .await,
        Reply::AlreadyCurrent
    );
    let lines = std::fs::read_to_string(dir.path().join("door-events.jsonl")).unwrap();
    let joiner_hex = proxenos_types::hex(&id(JOINER_SEED));
    let mut seen = Vec::new();
    for line in lines.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let event = v["event"].as_str().unwrap().to_string();
        assert_eq!(
            v["endpoint_id"].as_str(),
            Some(joiner_hex.as_str()),
            "{line}"
        );
        assert!(v["slot"].as_str().is_some(), "no slot: {line}");
        for addr in hints
            .iter()
            .map(|h| h.ip().to_string())
            .chain(["127.0.0.1".into()])
        {
            assert!(!line.contains(&addr), "an address in a door line: {line}");
        }
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        for k in &keys {
            assert!(
                ["ts_unix_ms", "event", "endpoint_id", "slot", "detail"].contains(&k.as_str()),
                "unexpected field {k}: {line}"
            );
        }
        seen.push((event, v["detail"].as_str().map(str::to_string)));
    }
    assert_eq!(
        seen,
        [
            ("door_refused".to_string(), Some("not_named".to_string())),
            ("door_installed".to_string(), None),
            ("door_already_current".to_string(), None),
        ]
    );
    shutdown.cancel();
    let _ = running.task.await;
    rig.stop().await;
}

/// The relay box's per-source cap reaches the door through the wiring: with
/// a share of 1, a second live connection from the same address is refused
/// before any handshake.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_wired_door_carries_the_relay_boxs_cap() {
    let rig = Rig::start().await;
    let dir = tempfile::tempdir().unwrap();
    let shutdown = CancellationToken::new();
    let cap = proxenos_ipc::SourceCap::new(1);
    let running = wired_door(&rig, dir.path(), cap.clone(), &shutdown).await;
    let (door_id, hints) = (
        running.transport.local_id(),
        running.transport.bound_sockets(),
    );
    let first = rig
        .seat(JOINER_SEED, SeatHook::Any, Posture::default())
        .await;
    let held = first
        .dial_for_test(door_id, &hints, proxenos_mesh::SUBMIT_ALPN)
        .await
        .expect("the first connection from 127.0.0.1");
    let second = rig
        .seat(MEMBER_SEED, SeatHook::Any, Posture::default())
        .await;
    let refused = tokio::time::timeout(
        PATIENCE,
        second.dial_for_test(door_id, &hints, proxenos_mesh::SUBMIT_ALPN),
    )
    .await
    .expect("the second dial finished");
    assert!(
        refused.is_err(),
        "a second live connection from one address reached the door"
    );
    // 1 or 2: iroh 1.7's post-quantum ClientHello spans two Initial datagrams, and once the
    // first is refused noq starts a new attempt from the second.
    assert!(
        (1..=2).contains(&cap.refused()),
        "refused {}",
        cap.refused()
    );
    drop(held);
    shutdown.cancel();
    let _ = running.task.await;
    rig.stop().await;
}

/// rr-door-cap-split-1: the door and the coordinator count a source
/// separately. Both counts come from one config through
/// `BoxCaps::from_config`, each at a share of 1. An address holding a live
/// coordinator connection still gets its first door connection; its second
/// door connection is refused, and only the door's count records it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_door_and_the_coordinator_count_a_source_separately() {
    let mut rig = Rig::start().await;
    let dir = tempfile::tempdir().unwrap();
    let shutdown = CancellationToken::new();
    let config: proxenos_agora::Config = toml::from_str(
        "root_pub = \"/r\"\nboot_snapshot = \"/s\"\n[transport]\n\
         coordinator_per_source_live_conns = 1\ndoor_per_source_live_conns = 1\n",
    )
    .unwrap();
    let caps = proxenos_agora::config::BoxCaps::from_config(&config);
    let coord = rig
        .coordinator_capped(Posture::default(), caps.coordinator.clone())
        .await;
    let member = rig
        .seat(MEMBER_SEED, SeatHook::Any, Posture::default())
        .await;
    let held_coord = tokio::time::timeout(
        PATIENCE,
        member.dial_for_test(
            id(COORD_SEED),
            &coord.bound_sockets(),
            proxenos_mesh::COORD_ALPN,
        ),
    )
    .await
    .expect("the coordinator dial finished")
    .expect("the member holds a direct coordinator connection");
    assert_eq!(
        caps.coordinator.live_sources(),
        1,
        "the coordinator's count did not see the direct connection"
    );
    let running = wired_door(&rig, dir.path(), caps.door.clone(), &shutdown).await;
    let (door_id, hints) = (
        running.transport.local_id(),
        running.transport.bound_sockets(),
    );
    let joiner = rig
        .seat(JOINER_SEED, SeatHook::Any, Posture::default())
        .await;
    let held_door = tokio::time::timeout(
        PATIENCE,
        joiner.dial_for_test(door_id, &hints, proxenos_mesh::SUBMIT_ALPN),
    )
    .await
    .expect("the first door dial finished")
    .expect("the address's coordinator connection spent its door allowance");
    let refused = tokio::time::timeout(
        PATIENCE,
        member.dial_for_test(door_id, &hints, proxenos_mesh::SUBMIT_ALPN),
    )
    .await
    .expect("the second door dial finished");
    assert!(
        refused.is_err(),
        "a second live door connection from one address reached the door"
    );
    // The door's 1 or 2: iroh 1.7's post-quantum ClientHello spans two Initial datagrams, and once the
    // first is refused noq starts a new attempt from the second.
    assert!(
        (1..=2).contains(&caps.door.refused()) && caps.coordinator.refused() == 0,
        "the refusal was not the door's count alone: door {}, coordinator {}",
        caps.door.refused(),
        caps.coordinator.refused()
    );
    drop((held_coord, held_door));
    shutdown.cancel();
    let _ = running.task.await;
    rig.stop().await;
}

/// The answer's deadline: a submitter that never reads, behind a zero stream
/// receive window, cannot hold the door's permit past it. The door decides
/// and counts the answer, the write cannot proceed, the deadline closes the
/// connection at once, with no linger, and the permit comes back. The linger
/// is set far past the test's wait, so a door that lingered here would still
/// hold the permit when the wait ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_answer_deadline_frees_a_permit_whose_client_never_reads() {
    let mut rig = Rig::start().await;
    let bounds = DoorBounds {
        read_deadline: Duration::from_secs(600),
        answer_deadline: Duration::from_millis(500),
        answer_linger: Duration::from_secs(600),
        max_conns: 1,
        ..DoorBounds::PROVISIONAL
    };
    let (door_t, door) = rig.door(Form::OwnKey, Posture::default(), bounds).await;
    let client = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(secret(MEMBER_SEED))
        .relay_mode(RelayMode::Disabled)
        .transport_config(
            iroh::endpoint::QuicTransportConfig::builder()
                .stream_receive_window(0u32.into())
                .build(),
        )
        .bind_addr((std::net::Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .bind()
        .await
        .unwrap();
    let addr = iroh::EndpointAddr::new(iroh::PublicKey::from_bytes(&door_t.local_id()).unwrap())
        .with_ip_addr(door_t.bound_sockets()[0]);
    let conn = client
        .connect(addr, proxenos_mesh::SUBMIT_ALPN)
        .await
        .expect("connects");
    let (mut send, _never_read) = conn.open_bi().await.expect("a stream");
    send.write_all(&encode_request(&rig.token, &rig.snap1))
        .await
        .unwrap();
    send.finish().unwrap();
    let start = Instant::now();
    while door.counters().already_current() == 0 && start.elapsed() < PATIENCE {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let decided = Instant::now();
    assert_eq!(door.counters().already_current(), 1, "the door decided");
    // A correct door frees the permit at the answer deadline (0.5 s), so the
    // wait (15 s) leaves it more than 14 s for a loaded scheduler. A door
    // that lingered on the undelivered answer holds the permit through the
    // 600 s linger, since the client never closes, and the transport's idle
    // timeout (30 s, kept off by its keep-alives) cannot end the connection
    // inside the wait, so no scheduler lag short of that lets it pass.
    let freed = tokio::time::timeout(PATIENCE, async {
        while door.available_permits() != 1 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(
        freed.is_ok(),
        "the door's permit was still held {:?} after the decision: past the \
         answer deadline, as if the undelivered answer lingered",
        decided.elapsed()
    );
    // What the submitter sees: the refusal, not a close with no answer.
    let closed = tokio::time::timeout(PATIENCE, conn.closed())
        .await
        .expect("the door closed the connection");
    match closed {
        iroh::endpoint::ConnectionError::ApplicationClosed(close) => assert_eq!(
            close.error_code.into_inner(),
            u64::from(REFUSAL_CODE),
            "an undelivered answer closes with the refusal code"
        ),
        other => panic!("the door's close was not an application close: {other:?}"),
    }
    drop(conn);
    client.close().await;
    rig.stop().await;
}

/// The door's shutdown ends its live handlers before `serve` returns: a
/// handler still reading a body when the shutdown comes has given its
/// permit back by then. The submitter sees the refusal's
/// close, not the code 0 of a connection dropped unclosed (#867's second
/// outside review). It pins that `serve` closes the door's endpoint before
/// it returns (#867's third outside review): left to its last handle's drop,
/// the endpoint is aborted, and a close queued just before can be lost. It
/// does not observe that production ordering, since the test's own handle
/// keeps the endpoint alive; that the close then reaches the submitter rests
/// on iroh's close, read, not run. Nor does it tell `serve` with the join
/// from `serve` without it: the endpoint's close reaches each connection as
/// an event its driver applies later, so an aborted handler not yet joined
/// can still close first (#867's fourth outside review).
#[tokio::test]
async fn the_doors_shutdown_ends_its_live_handlers_before_serve_returns() {
    let registry = Arc::new(SlotRegistry::new(
        VerifierPolicy::AllowDevSoftware,
        WARMING_SECS,
        SLACK_SECS,
        Arc::new(EventLog::new(None)),
    ));
    let exempt = IrohTransport::bind_exempt(
        RegistrationExemption::SnapshotDoor,
        secret(DOOR_SEED),
        RelayMode::Disabled,
        Arc::new(AdmitAny),
        proxenos_ipc::BindAddr::LoopbackOnly,
        None,
        proxenos_ipc::SourceCap::off(),
    )
    .await
    .expect("door binds");
    let transport = exempt.transport().clone();
    let bounds = DoorBounds {
        read_deadline: Duration::from_secs(600),
        max_conns: 1,
        ..DoorBounds::PROVISIONAL
    };
    let door = SnapshotDoor::new(
        registry,
        vec![issuer().public_sec1()],
        bounds,
        Arc::new(proxenos_agora::boot::now_unix),
    );
    let shutdown = CancellationToken::new();
    let door_addr =
        iroh::EndpointAddr::new(iroh::PublicKey::from_bytes(&transport.local_id()).unwrap())
            .with_ip_addr(transport.bound_sockets()[0]);
    let serving = door.clone().serve(exempt, shutdown.clone());
    let submitting = async {
        let client = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .secret_key(secret(MEMBER_SEED))
            .relay_mode(RelayMode::Disabled)
            .bind_addr((std::net::Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .bind()
            .await
            .unwrap();
        let conn = client
            .connect(door_addr, proxenos_mesh::SUBMIT_ALPN)
            .await
            .expect("connects");
        let (mut send, recv) = conn.open_bi().await.expect("a stream");
        send.write_all(b"part of a body").await.unwrap();
        let start = Instant::now();
        while door.available_permits() != 0 && start.elapsed() < PATIENCE {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(door.available_permits(), 0, "a handler holds the permit");
        shutdown.cancel();
        // Held past the check, so the handler cannot end on its own.
        (client, conn, send, recv)
    };
    let ((), held) = tokio::join!(serving, submitting);
    assert_eq!(
        door.available_permits(),
        1,
        "serve returned with a handler still holding its permit"
    );
    assert!(
        transport.is_closed(),
        "serve returned without closing the door's endpoint"
    );
    let (client, conn, _send, _recv) = held;
    let closed = tokio::time::timeout(PATIENCE, conn.closed())
        .await
        .expect("the door closed the connection");
    match closed {
        iroh::endpoint::ConnectionError::ApplicationClosed(close) => assert_eq!(
            close.error_code.into_inner(),
            u64::from(REFUSAL_CODE),
            "a handler ended by the shutdown closes with the refusal code"
        ),
        other => panic!("the door's close was not an application close: {other:?}"),
    }
    drop(conn);
    client.close().await;
}

/// A submitter that reads its answer and never closes sees the byte, then
/// the refusal code once the linger has passed (#867's second outside review):
/// the door cannot tell the byte arrived, so it never closes with a code a
/// submitter without the byte would read as success.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_answered_submitter_that_never_closes_sees_the_refusal_code_after_the_linger() {
    let mut rig = Rig::start().await;
    let (door_t, _door) = rig.door(Form::OwnKey, Posture::default(), bounds()).await;
    let joiner = rig
        .seat(JOINER_SEED, SeatHook::Any, Posture::default())
        .await;
    let conn: Arc<dyn MeshConn> = joiner
        .dial_for_test(
            door_t.local_id(),
            &door_t.bound_sockets(),
            proxenos_mesh::SUBMIT_ALPN,
        )
        .await
        .expect("dial");
    let mut stream = conn.open_stream().await.expect("a stream");
    stream
        .write_all(&encode_request(&rig.token, &rig.snap2()))
        .await
        .unwrap();
    stream.shutdown().await.unwrap();
    let mut got = Vec::new();
    tokio::time::timeout(PATIENCE, stream.read_to_end(&mut got))
        .await
        .expect("the answer within patience")
        .expect("the answer's stream");
    assert_eq!(got, vec![ANSWER_INSTALLED]);
    let cause = tokio::time::timeout(PATIENCE, conn.closed())
        .await
        .expect("the door closed the connection");
    assert_eq!(
        cause,
        CloseCause::Peer {
            code: u64::from(REFUSAL_CODE),
            reason: vec![]
        },
        "after the linger the door closes with the refusal code"
    );
    drop(stream);
    rig.stop().await;
}

/// The answer linger is the configured one: with a linger far past the test's
/// wait, a submitter that reads its answer and never closes keeps the
/// connection open and the door's permit held past the build's 2 s; when it
/// closes, the door closes and the permit comes back.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_delivered_answer_holds_its_permit_through_the_configured_linger() {
    let mut rig = Rig::start().await;
    let bounds = DoorBounds {
        answer_linger: Duration::from_secs(600),
        max_conns: 1,
        ..DoorBounds::PROVISIONAL
    };
    let (door_t, door) = rig.door(Form::OwnKey, Posture::default(), bounds).await;
    let joiner = rig
        .seat(JOINER_SEED, SeatHook::Any, Posture::default())
        .await;
    let conn: Arc<dyn MeshConn> = joiner
        .dial_for_test(
            door_t.local_id(),
            &door_t.bound_sockets(),
            proxenos_mesh::SUBMIT_ALPN,
        )
        .await
        .expect("dial");
    let mut stream = conn.open_stream().await.expect("a stream");
    stream
        .write_all(&encode_request(&rig.token, &rig.snap2()))
        .await
        .unwrap();
    stream.shutdown().await.unwrap();
    let mut got = Vec::new();
    tokio::time::timeout(PATIENCE, stream.read_to_end(&mut got))
        .await
        .expect("the answer within patience")
        .expect("the answer's stream");
    assert_eq!(got, vec![ANSWER_INSTALLED]);
    // Twice the build's 2 s: a door that ignored the field closes at 2 s,
    // and the wait sees that close even when it came before the wait began.
    // A correct door cannot close before 600 s.
    let early = tokio::time::timeout(Duration::from_secs(4), conn.closed()).await;
    assert!(
        early.is_err(),
        "the door closed {early:?} before its configured linger"
    );
    assert_eq!(door.available_permits(), 0, "the linger holds the permit");
    conn.close(0, b"");
    let freed = tokio::time::timeout(PATIENCE, async {
        while door.available_permits() != 1 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(
        freed.is_ok(),
        "the submitter's close did not end the linger"
    );
    drop(stream);
    rig.stop().await;
}

/// A handler the door's shutdown ends during the answer's linger still
/// closes with the refusal code (#867's security review): its guard is
/// disarmed only once the handler closes the connection itself, so the
/// endpoint's code 0 never reaches an answered submitter. Before the
/// shutdown the handler is seen in the linger: it holds the door's one
/// permit and the connection is still open a second after the answer.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_submitter_in_the_linger_sees_the_refusal_code_when_the_door_shuts_down() {
    let mut rig = Rig::start().await;
    let bounds = DoorBounds {
        answer_linger: Duration::from_secs(600),
        max_conns: 1,
        ..DoorBounds::PROVISIONAL
    };
    let (door_t, door) = rig.door(Form::OwnKey, Posture::default(), bounds).await;
    let joiner = rig
        .seat(JOINER_SEED, SeatHook::Any, Posture::default())
        .await;
    let conn: Arc<dyn MeshConn> = joiner
        .dial_for_test(
            door_t.local_id(),
            &door_t.bound_sockets(),
            proxenos_mesh::SUBMIT_ALPN,
        )
        .await
        .expect("dial");
    let mut stream = conn.open_stream().await.expect("a stream");
    stream
        .write_all(&encode_request(&rig.token, &rig.snap2()))
        .await
        .unwrap();
    stream.shutdown().await.unwrap();
    let mut got = Vec::new();
    tokio::time::timeout(PATIENCE, stream.read_to_end(&mut got))
        .await
        .expect("the answer within patience")
        .expect("the answer's stream");
    assert_eq!(got, vec![ANSWER_INSTALLED]);
    // In the 600 s linger now: only the shutdown can end the handler.
    let early = tokio::time::timeout(Duration::from_secs(1), conn.closed()).await;
    assert!(
        early.is_err(),
        "the door closed {early:?} before the shutdown, in its linger"
    );
    assert_eq!(door.available_permits(), 0, "the linger holds the permit");
    rig.shutdown.cancel();
    let cause = tokio::time::timeout(PATIENCE, conn.closed())
        .await
        .expect("the door closed the connection");
    assert_eq!(
        cause,
        CloseCause::Peer {
            code: u64::from(REFUSAL_CODE),
            reason: vec![]
        },
        "a handler the shutdown ends in the linger closes with the refusal code"
    );
    drop(stream);
    rig.stop().await;
}

/// After a door install, a member already on the coordinator path fetches the
/// epoch the door installed; a later install that removes a member is swept
/// off the relay.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_door_install_reaches_a_member_and_the_sweep_evicts_the_removed() {
    let mut rig = Rig::start().await;
    let relayed = Posture {
        relay: true,
        discovery: false,
    };
    let coord = rig.coordinator(Posture::default()).await;
    let (door_t, _door) = rig.door(Form::OwnKey, Posture::default(), bounds()).await;
    let (door_id, hints) = (door_t.local_id(), door_t.bound_sockets());
    let joiner = rig
        .seat(JOINER_SEED, SeatHook::Any, Posture::default())
        .await;
    let member = rig.seat(MEMBER_SEED, SeatHook::Any, relayed).await;
    // The member on the relay, admitted as a member of the installed set.
    let start = Instant::now();
    while !member.home_relay_status().iter().any(|(_, up, _)| *up) && start.elapsed() < PATIENCE {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        submit(
            &joiner,
            door_id,
            &hints,
            &encode_request(&rig.token, &rig.snap2())
        )
        .await,
        Reply::Installed
    );
    assert_eq!(
        member_fetch_epoch(
            &member,
            &coord.bound_sockets(),
            &rig.root.root_public_sec1()
        )
        .await,
        Ok(2),
        "the member fetches the epoch the door installed"
    );
    // Epoch 3 names the coordinator and the joiner, not the member.
    let without_member = snapshot_bytes(
        &rig.root,
        3,
        &[(id(COORD_SEED), COORD_DEV), (id(JOINER_SEED), JOINER_DEV)],
        &[],
    );
    assert_eq!(
        submit(
            &joiner,
            door_id,
            &hints,
            &encode_request(&rig.token, &without_member)
        )
        .await,
        Reply::Installed
    );
    let clients = rig.server.relay_service().expect("relay service").clients();
    let swept = rig
        .registry
        .sweep(clients, proxenos_agora::boot::now_unix());
    assert!(
        swept
            .iter()
            .any(|s| s.endpoint == id(MEMBER_SEED) && s.found),
        "the removed member's relay connection was not swept: {:?}",
        swept
            .iter()
            .map(|s| (s.endpoint, s.found))
            .collect::<Vec<_>>()
    );
    rig.stop().await;
}
