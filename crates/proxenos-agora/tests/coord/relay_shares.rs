// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! How a relay's coordinator shares out its handshake slots among the dials
//! that come over the relay.
//!
//! A stalled dial here is a real first flight that nobody finishes: an iroh
//! endpoint dials the coordinator at a socket of the test's own, which records
//! the flight's datagrams, and iroh-relay's client then sends them over the
//! rig's relay under a member's login.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use iroh_relay::client::ClientBuilder;
use iroh_relay::protos::relay::{ClientToRelayMsg, Datagrams, RelayToClientMsg};
use iroh_relay::tls::CaTlsConfig;
use proxenos_agora::slots::SlotRegistry;
use proxenos_ipc::{
    ConnSide, IrohTransport, KeylessAnswer, MembershipView, MeshConn, MeshId, SourceCap,
};
use proxenos_mesh::COORD_ALPN;
use proxenos_mesh::coord::{CoordResponse, coord_response, read_frame, write_frame};
use proxenos_mesh_cert::MeshRoot;
use tokio::net::UdpSocket;
use tokio::task::JoinSet;

use crate::door::*;
use crate::door_slots_measure::on_relay;
use crate::replace::{Carrier, direct_dialer};
use crate::{PATIENCE, fetch, publish, secret, snapshot_bytes};

/// Every inbound handshake slot of one endpoint.
const SLOTS: usize = 64;
/// The datagrams of one first flight (iroh 1.7's ClientHello spans two).
const FLIGHT: usize = 2;
const RELAYED: Posture = Posture {
    relay: true,
    discovery: false,
};
/// The one member of the second mesh, beside the coordinator.
const OTHER_SEED: u8 = 0x33;

/// `count` first flights of dials to the rig's coordinator, each of a dial of
/// its own.
pub(crate) async fn first_flights(count: usize) -> Vec<Vec<Vec<u8>>> {
    let coordinator = secret(COORD_SEED).public();
    let mut dials = JoinSet::new();
    for _ in 0..count {
        dials.spawn(async move {
            let recorder = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let at =
                iroh::EndpointAddr::new(coordinator).with_ip_addr(recorder.local_addr().unwrap());
            let dialer = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
                .relay_mode(iroh::RelayMode::Disabled)
                .bind_addr((Ipv4Addr::LOCALHOST, 0))
                .expect("a loopback address")
                .bind()
                .await
                .expect("the dialer binds");
            let mut flight = Vec::new();
            let mut buf = vec![0u8; 65_535];
            tokio::select! {
                _ = dialer.connect(at, COORD_ALPN) => panic!("rig: nobody answers this dial"),
                () = async {
                    while flight.len() < FLIGHT {
                        let (n, _) = recorder.recv_from(&mut buf).await.unwrap();
                        flight.push(buf[..n].to_vec());
                    }
                } => {}
            }
            flight
        });
    }
    tokio::time::timeout(PATIENCE, dials.join_all())
        .await
        .expect("rig: every dialer sends its first flight")
}

/// A member's login on the relay, from which a test sends its own datagrams to the
/// coordinator. It lasts until dropped.
pub(crate) struct Login {
    to_relay: iroh_relay::client::ClientSink,
    /// Bytes that the coordinator has sent back.
    pub(crate) answered: Arc<AtomicUsize>,
    _reading: JoinSet<()>,
}

impl Login {
    pub(crate) async fn open(url: &str, seed: u8, token: &str) -> Self {
        let tls = CaTlsConfig::default()
            .client_config(Arc::new(rustls::crypto::ring::default_provider()))
            .expect("client TLS config");
        let client = ClientBuilder::new(
            url.parse::<iroh::RelayUrl>().expect("relay url"),
            secret(seed),
            iroh::dns::DnsResolver::builder().build(),
        )
        .tls_client_config(tls)
        .auth_token(token.to_string())
        .connect()
        .await
        .expect("the relay admits the login");
        let (mut from_relay, to_relay) = client.split();
        let answered = Arc::new(AtomicUsize::new(0));
        let mut reading = JoinSet::new();
        let count = answered.clone();
        reading.spawn(async move {
            while let Some(Ok(msg)) = from_relay.next().await {
                if let RelayToClientMsg::Datagrams { datagrams, .. } = msg {
                    count.fetch_add(datagrams.contents.len(), Ordering::Relaxed);
                }
            }
        });
        Self {
            to_relay,
            answered,
            _reading: reading,
        }
    }

    pub(crate) async fn send(&mut self, datagram: &[u8]) {
        self.to_relay
            .send(ClientToRelayMsg::Datagrams {
                dst_endpoint_id: secret(COORD_SEED).public(),
                datagrams: Datagrams::from(datagram),
            })
            .await
            .expect("the relay takes the datagram");
    }

    /// The bytes that come back within a second and a half of now.
    pub(crate) async fn answers(&self) -> usize {
        let before = self.answered.load(Ordering::Relaxed);
        tokio::time::sleep(Duration::from_millis(1500)).await;
        self.answered.load(Ordering::Relaxed) - before
    }
}

/// Waits until `done` says so, for as long as [`PATIENCE`].
pub(crate) async fn until(what: &str, done: impl Fn() -> bool) {
    tokio::time::timeout(PATIENCE, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never: {what}"));
}

/// The lines of the relay box's journal that hold `what`.
pub(crate) fn journal_lines(captured: &crate::Captured, what: &str) -> Vec<String> {
    let mut lines = crate::relay_journal(captured);
    lines.retain(|line| line.contains(what));
    lines
}

/// Sends `flights` to the coordinator over the relay as `seed`'s endpoint,
/// logged in with `token`, and finishes none.
pub(crate) async fn stall(url: &str, seed: u8, token: &str, flights: Vec<Vec<Vec<u8>>>) -> Login {
    let mut login = Login::open(url, seed, token).await;
    for datagram in flights.into_iter().flatten() {
        login.send(&datagram).await;
    }
    login
}

/// A seat of another mesh than the rig's, on the rig's relay.
pub(crate) async fn seat_of(rig: &Rig, seed: u8, token: &str) -> IrohTransport {
    let seat = IrohTransport::bind(
        secret(seed),
        vec![proxenos_mesh::PRESENCE_ALPN.to_vec()],
        relay_mode(Some(&rig.url), Some(token)),
        proxenos_ipc::AdmissionHook::with_view(Arc::new(proxenos_agora::door::AdmitAny)),
        true,
        None,
    )
    .await
    .expect("seat binds")
    .0;
    on_relay(&seat).await;
    seat
}

/// One coordinator fetch for `root`'s mesh by relay only: the epoch served.
pub(crate) async fn fetch_by_relay(
    rig: &Rig,
    seat: &IrohTransport,
    root: &MeshRoot,
) -> Result<u64, String> {
    let conn = seat
        .dial_coordination(id(COORD_SEED), Some(&rig.url), &[])
        .await
        .map_err(|e| format!("dial: {e}"))?;
    let conn: Arc<dyn MeshConn> = Arc::from(conn);
    let answer = try_request(&conn, fetch(&root.root_public_sec1(), 0)).await?;
    conn.close(0, b"");
    match answer.body {
        Some(coord_response::Body::Newer(n)) => Ok(snapshot_epoch(&n.snapshot)),
        other => Err(format!("{other:?}")),
    }
}

/// A rig with a second mesh, filled, its coordinator on the relay, and that mesh's
/// one member, which reaches the coordinator over the relay only.
async fn two_meshes() -> (Rig, MeshRoot, IrohTransport) {
    let mut rig = Rig::start().await;
    let other = MeshRoot::generate();
    let members = [(id(COORD_SEED), COORD_DEV), (id(OTHER_SEED), JOINER_DEV)];
    seed(&rig, &other, &members);
    let coordinator = rig.coordinator(RELAYED).await;
    on_relay(&coordinator).await;
    let honest = seat_of(&rig, OTHER_SEED, &token_for(&other)).await;
    // The control: the way is open before anybody stalls.
    let quiet = tokio::time::timeout(PATIENCE, fetch_by_relay(&rig, &honest, &other)).await;
    assert_eq!(quiet, Ok(Ok(1)), "a quiet coordinator serves the member");
    (rig, other, honest)
}

/// Gives `root` a filled slot.
fn seed(rig: &Rig, root: &MeshRoot, members: &[([u8; 32], &str)]) {
    rig.registry.seed_boot_slot(
        &root.root_public_sec1(),
        &snapshot_bytes(root, 1, members, &[]),
        proxenos_agora::boot::now_unix(),
    );
}

/// Asserts that `honest`, of `root`'s mesh, is served beside the stalled dials.
async fn is_served(rig: &Rig, honest: &IrohTransport, root: &MeshRoot) {
    tokio::time::sleep(Duration::from_secs(1)).await;
    let served = tokio::time::timeout(PATIENCE, fetch_by_relay(rig, honest, root)).await;
    assert_eq!(served, Ok(Ok(1)), "a member of another mesh is served");
}

/// One member of a mesh starts as many handshakes over the relay as the
/// coordinator has slots, and finishes none. A member of another mesh is still
/// served.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_endpoint_over_the_relay_cannot_hold_every_slot() {
    let (rig, other, honest) = two_meshes().await;
    let flights = first_flights(SLOTS).await;
    let _stalled = stall(&rig.url, MEMBER_SEED, &rig.token, flights).await;
    is_served(&rig, &honest, &other).await;
    rig.stop().await;
}

/// The same with as many members of one mesh as fill every slot together, each
/// within its own share.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_mesh_over_the_relay_cannot_hold_every_slot() {
    const MEMBERS: u8 = 16;
    let (rig, other, honest) = two_meshes().await;
    let crowd = MeshRoot::generate();
    let seeds = 0x40..0x40 + MEMBERS;
    let devs: Vec<_> = seeds
        .clone()
        .map(|seed| format!("00000000-0000-4000-8000-0000000000{seed:02x}"))
        .collect();
    let members: Vec<_> = seeds
        .clone()
        .map(id)
        .zip(devs.iter().map(String::as_str))
        .collect();
    seed(&rig, &crowd, &members);
    let token = token_for(&crowd);
    let mut flights = first_flights(SLOTS).await;
    let mut stalled = Vec::new();
    for seed in seeds {
        let own = flights.split_off(flights.len() - SLOTS / usize::from(MEMBERS));
        stalled.push(stall(&rig.url, seed, &token, own).await);
    }
    is_served(&rig, &honest, &other).await;
    rig.stop().await;
}

/// The registry as the coordinator's view, counting how often it is asked for a
/// dialer's meshes.
#[derive(Debug)]
struct CountsAsked {
    slots: Arc<SlotRegistry>,
    asked: AtomicUsize,
}

impl MembershipView for CountsAsked {
    fn admits(&self, id: &MeshId) -> bool {
        self.slots.admits(id)
    }

    fn is_member(&self, id: &MeshId) -> bool {
        self.slots.is_member(id)
    }

    fn relayed_meshes(&self, id: &MeshId) -> Vec<[u8; 32]> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        self.slots.relayed_meshes(id)
    }

    fn has_room(&self, relay_named: Option<&MeshId>) -> bool {
        self.slots.has_room(relay_named)
    }

    fn keyless_answer(
        &self,
        peer: &MeshId,
        alpn: &[u8],
        side: ConnSide,
        local: &MeshId,
    ) -> KeylessAnswer {
        self.slots.keyless_answer(peer, alpn, side, local)
    }
}

/// The question for an endpoint's share does not ask which meshes let the endpoint in:
/// that walks every slot, and one endpoint chooses how many such dials there are.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dial_over_its_endpoints_share_does_not_walk_the_slots() {
    let mut rig = Rig::start().await;
    let view = Arc::new(CountsAsked {
        slots: rig.registry.clone(),
        asked: AtomicUsize::new(0),
    });
    let coordinator = rig
        .serve_coordinator(view.clone(), RELAYED, SourceCap::off())
        .await;
    on_relay(&coordinator).await;
    let flights = first_flights(SLOTS).await;
    let _stalled = stall(&rig.url, MEMBER_SEED, &rig.token, flights).await;
    let asked = || view.asked.load(Ordering::Relaxed);
    until("the endpoint's share is taken", || asked() >= 4).await;
    // The other 60 dials come after it.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(asked(), 4, "one for each place");
    rig.stop().await;
}

/// The same after a relay restart, when no slot but the operator's is filled: a
/// mesh's two seats, all that its empty slot lets onto the relay, start the
/// handshakes. A seat of another mesh still brings its list and fills its slot.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_empty_slots_seats_cannot_keep_another_mesh_from_filling_its_own() {
    let mut rig = Rig::start().await;
    let coordinator = rig.coordinator(RELAYED).await;
    on_relay(&coordinator).await;
    let (first, other) = (MeshRoot::generate(), MeshRoot::generate());
    let mut flights = first_flights(SLOTS).await;
    let token = token_for(&first);
    let mut stalled = Vec::new();
    for seed in [0x40, 0x41] {
        let own = flights.split_off(flights.len() - SLOTS / 2);
        stalled.push(stall(&rig.url, seed, &token, own).await);
    }
    let honest = seat_of(&rig, OTHER_SEED, &token_for(&other)).await;
    tokio::time::sleep(Duration::from_secs(1)).await;

    let list = snapshot_bytes(&other, 1, &[(id(OTHER_SEED), JOINER_DEV)], &[]);
    let answer = tokio::time::timeout(PATIENCE, async {
        let conn = honest
            .dial_coordination(id(COORD_SEED), Some(&rig.url), &[])
            .await
            .map_err(|e| format!("dial: {e}"))?;
        let conn: Arc<dyn MeshConn> = Arc::from(conn);
        // A fetch binds the session to the slot; then the list goes up.
        try_request(&conn, fetch(&other.root_public_sec1(), 1)).await?;
        try_request(&conn, publish(&list)).await
    })
    .await
    .expect("the seat is served")
    .expect("its requests are answered");
    assert!(
        matches!(answer.body, Some(coord_response::Body::Installed(_))),
        "{answer:?}"
    );
    let served = tokio::time::timeout(PATIENCE, fetch_by_relay(&rig, &honest, &other)).await;
    assert_eq!(served, Ok(Ok(1)), "the slot is filled");
    rig.stop().await;
}

/// One dial through `carrier`'s relay connection under `seed`'s own key: it is let
/// in, and closed.
async fn is_let_in(carrier: &Carrier, seed: u8) {
    let at = iroh::EndpointAddr::new(secret(COORD_SEED).public()).with_ip_addr(carrier.at);
    let dialer = direct_dialer(secret(seed)).await;
    let dial = tokio::time::timeout(PATIENCE, dialer.connect(at, COORD_ALPN));
    let conn = dial.await.expect("the dial ends").expect("and is let in");
    conn.close(0u32.into(), b"");
    dialer.close().await;
}

/// While a slot warms, the coordinator lets in any key. A handshake that finishes
/// under another key than its relay connection's keeps its place for three seconds,
/// so after four of them the connection's next one waits.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_finished_handshake_under_another_key_keeps_its_place_while_a_slot_warms() {
    let mut rig = Rig::start().await;
    let coordinator = rig.coordinator(RELAYED).await;
    on_relay(&coordinator).await;
    let warming = MeshRoot::generate();
    rig.registry.get_or_create(
        &warming.root_public_sec1(),
        proxenos_agora::boot::now_unix(),
    );
    let carrier = Carrier::start(&rig, MEMBER_SEED, &rig.token).await;
    let three = Duration::from_secs(3);
    let mut round = 0;
    let took = loop {
        round += 1;
        assert!(round <= 10, "rig: four dials take three seconds each time");
        let began = tokio::time::Instant::now();
        for seed in 0x71..=0x74 {
            is_let_in(&carrier, seed).await;
        }
        // Else the first one's place may be back before the fifth asks for it.
        let in_time = began.elapsed() < three;
        is_let_in(&carrier, 0x75).await;
        if in_time {
            break began.elapsed();
        }
        // Every place of this round is back before the next.
        tokio::time::sleep(three + Duration::from_secs(1)).await;
    };
    println!("OTHER KEYS|the fifth finished after {took:?}, round {round}");
    assert!(took >= three, "{took:?}");
    rig.stop().await;
}

/// The same under the connection's own key, which is not a member's: such a
/// handshake gives its place back at once, so of twelve in a row none is left
/// unanswered, though the share is four.
#[tokio::test]
async fn a_finished_handshake_under_the_relays_key_gives_its_place_back_at_once() {
    let captured = crate::Captured::default();
    let _guard = captured.install();
    let mut rig = Rig::start().await;
    let coordinator = rig.coordinator(RELAYED).await;
    on_relay(&coordinator).await;
    let warming = MeshRoot::generate();
    rig.registry.get_or_create(
        &warming.root_public_sec1(),
        proxenos_agora::boot::now_unix(),
    );
    assert!(!rig.registry.is_member(&id(0x71)), "rig: nobody's member");
    let carrier = Carrier::start(&rig, 0x71, &token_for(&warming)).await;
    let mut round = 0;
    let mut in_time = false;
    while !in_time {
        round += 1;
        assert!(
            round <= 10,
            "rig: these four dials take three seconds each time"
        );
        let began = tokio::time::Instant::now();
        for nth in 1..=12 {
            is_let_in(&carrier, 0x71).await;
            if nth == 4 {
                // Else the first one's place, had it been kept, could be back
                // before the fifth asks for it.
                in_time = began.elapsed() < Duration::from_secs(3);
            }
        }
    }
    let unanswered = journal_lines(&captured, "relayed dials left unanswered");
    assert_eq!(unanswered, Vec::<String>::new());
    rig.stop().await;
}

/// A first flight's second datagram, alone, starts an attempt that holds a place of
/// its endpoint's share: four of them, and a whole flight is left unanswered. When
/// the first datagram of one of them comes after all, as from a dialer that goes on
/// sending, that attempt is answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn half_a_first_flight_holds_a_place_until_the_other_half_comes() {
    let (rig, _other, _honest) = two_meshes().await;
    let flights = first_flights(5).await;
    let mut login = Login::open(&rig.url, MEMBER_SEED, &rig.token).await;
    for flight in &flights[..4] {
        login.send(&flight[1]).await;
    }
    let halves = login.answers().await;
    for datagram in &flights[4] {
        login.send(datagram).await;
    }
    let whole = login.answers().await;
    println!("HALF|bytes back: halves {halves}, whole over the share {whole}");
    assert_eq!(whole, 0, "four halves fill the share");
    let before = login.answered.load(Ordering::Relaxed);
    login.send(&flights[0][0]).await;
    until("the coordinator's own flight comes back", || {
        login.answered.load(Ordering::Relaxed) - before > 2_000
    })
    .await;
    rig.stop().await;
}

/// A mesh whose share is held by its members' stalled dials, on a rig of its own;
/// one more member, a real seat; the coordinator; and the stalled dials' logins.
async fn a_mesh_at_its_share() -> (Rig, MeshRoot, IrohTransport, Arc<IrohTransport>, Vec<Login>) {
    let mut rig = Rig::start().await;
    let crowd = MeshRoot::generate();
    let seeds = 0x40..0x50;
    let devs: Vec<_> = seeds
        .clone()
        .map(|seed| format!("00000000-0000-4000-8000-0000000000{seed:02x}"))
        .collect();
    let mut members = vec![(id(COORD_SEED), COORD_DEV), (id(OTHER_SEED), JOINER_DEV)];
    members.extend(seeds.clone().map(id).zip(devs.iter().map(String::as_str)));
    seed(&rig, &crowd, &members);
    let coordinator = rig.coordinator(RELAYED).await;
    on_relay(&coordinator).await;
    let token = token_for(&crowd);
    let honest = seat_of(&rig, OTHER_SEED, &token).await;
    let mut stalled = Vec::new();
    for (seed, flight) in seeds.zip(first_flights(16).await) {
        stalled.push(stall(&rig.url, seed, &token, vec![flight]).await);
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    // A dial is answered only once it holds its slot.
    until("every stalled dial is answered", || {
        stalled
            .iter()
            .all(|login| login.answered.load(Ordering::Relaxed) > 0)
    })
    .await;
    (rig, crowd, honest, coordinator, stalled)
}

/// A dial left unanswered gets in by itself if a place comes back in time: its dialer
/// sends its first flight again, after waits that grow from one second to seven. The
/// places come back three seconds after the stalled dials' deadline, inside the one
/// dial's own limit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unanswered_dial_gets_in_when_a_place_comes_back() {
    let (rig, crowd, honest, _coordinator, _stalled) = a_mesh_at_its_share().await;
    // So the places come back about 18 s into the dial: between its tries at 15 s and
    // at 21 s, and well inside its limit.
    tokio::time::sleep(Duration::from_secs(14)).await;
    let began = tokio::time::Instant::now();
    let served = tokio::time::timeout(
        proxenos_ipc::INBOUND_HANDSHAKE_DEADLINE,
        fetch_by_relay(&rig, &honest, &crowd),
    )
    .await;
    let took = began.elapsed();
    println!("UNANSWERED|served after {took:?}");
    assert_eq!(served, Ok(Ok(1)), "one dial, no redial");
    assert!(
        took > Duration::from_secs(10),
        "it was left unanswered first: {took:?}"
    );
    rig.stop().await;
}

/// A dial by relay and directly at once, its mesh's share held: the relay copy is
/// left unanswered and the direct one is served.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dial_over_its_relayed_share_is_served_by_its_direct_copy() {
    let (rig, crowd, honest, coordinator, _stalled) = a_mesh_at_its_share().await;
    let direct: Vec<_> = coordinator
        .bound_sockets()
        .into_iter()
        .filter(|a| a.is_ipv4())
        .collect();
    let conn = tokio::time::timeout(
        Duration::from_secs(5),
        honest.dial_coordination(id(COORD_SEED), Some(&rig.url), &direct),
    )
    .await
    .expect("served at once")
    .expect("and admitted");
    let conn: Arc<dyn MeshConn> = Arc::from(conn);
    let answer = try_request(&conn, fetch(&crowd.root_public_sec1(), 0)).await;
    assert!(answer.is_ok(), "{answer:?}");
    rig.stop().await;
}

/// The relay box's journal says that dials were left unanswered: once a minute at
/// most, with a count, and it names no endpoint and no mesh.
#[tokio::test]
async fn the_journal_says_that_relayed_dials_were_left_unanswered() {
    let captured = crate::Captured::default();
    let _guard = captured.install();
    let (rig, _other, _honest) = two_meshes().await;
    let flights = first_flights(SLOTS).await;
    let _stalled = stall(&rig.url, MEMBER_SEED, &rig.token, flights).await;
    let said = || journal_lines(&captured, "relayed dials left unanswered");
    until("the line is in the journal", || !said().is_empty()).await;
    // A second line would follow soon.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let said = said();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("count="), "{said:?}");
    let mesh = proxenos_mesh_cert::root_pub_hash(&rig.root.root_public_sec1());
    crate::assert_names_none(&said, &[&id(MEMBER_SEED), &id(COORD_SEED), &mesh]);
    rig.stop().await;
}

/// A machine whose closed sessions are left waits with its next dial, which then gets
/// in by itself. Its open session stands all the while, and the relay box's journal
/// says so once, with a count and no name.
#[tokio::test]
async fn a_machine_with_many_closed_sessions_waits_for_them_to_go() {
    let captured = crate::Captured::default();
    let _guard = captured.install();
    let (rig, other, honest) = two_meshes().await;
    honest.close().await;
    // Without IP sockets: once a direct path stood, its dials would come that way and
    // name nobody.
    let dialer = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(secret(OTHER_SEED))
        .relay_mode(relay_mode(Some(&rig.url), Some(&token_for(&other))))
        .clear_ip_transports()
        .bind()
        .await
        .expect("rig: the dialer binds");
    let at = iroh::EndpointAddr::new(secret(COORD_SEED).public())
        .with_relay_url(rig.url.parse().expect("relay url"));
    let asks = async |conn: &iroh::endpoint::Connection| {
        let (mut send, mut recv) = conn.open_bi().await.expect("a stream");
        let request = fetch(&other.root_public_sec1(), 1);
        write_frame(&mut send, &request).await.expect("asks");
        let answer = tokio::time::timeout(PATIENCE, read_frame(&mut recv)).await;
        let answer: CoordResponse = answer.expect("in time").expect("is answered");
        assert!(answer.body.is_some(), "{answer:?}");
    };
    let session = async || {
        let dial = dialer.connect(at.clone(), COORD_ALPN).await;
        let conn = dial.expect("it gets in, if later");
        asks(&conn).await;
        conn
    };
    let first = session().await;
    let machine = id(OTHER_SEED);
    let said = || journal_lines(&captured, "too many closed sessions that still count");
    // A closed one can be gone before the eighth is closed: a slow round shows nothing.
    let mut rounds = 0;
    while said().is_empty() {
        rounds += 1;
        assert!(rounds <= 20, "never: a dial is left unanswered");
        // Beside the first, so that no session is one too many.
        let mut seven = Vec::new();
        for _ in 0..7 {
            seven.push(session().await);
        }
        for conn in &seven {
            conn.close(0u32.into(), b"");
        }
        session().await.close(0u32.into(), b"");
        let full = async {
            while rig.registry.has_room(Some(&machine)) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        if tokio::time::timeout(Duration::from_millis(200), full)
            .await
            .is_ok()
        {
            session().await.close(0u32.into(), b"");
        }
    }
    println!("CLOSED|left unanswered in round {rounds}");
    until("they are gone", || rig.registry.has_room(Some(&machine))).await;
    // Its open session.
    asks(&first).await;
    let said = said();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("count="), "{said:?}");
    let mesh = proxenos_mesh_cert::root_pub_hash(&other.root_public_sec1());
    crate::assert_names_none(&said, &[&machine, &id(COORD_SEED), &mesh]);
    dialer.close().await;
    rig.stop().await;
}

/// One relay connection carries dials under another key, of another mesh. They count for
/// the machine whose relay connection it is, whose dials are let in, from their start
/// until they are gone.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_other_keys_leave_counts_for_the_relays_own() {
    let (rig, _other, _honest) = two_meshes().await;
    let carrier = Carrier::start(&rig, MEMBER_SEED, &rig.token).await;
    let at = iroh::EndpointAddr::new(secret(COORD_SEED).public()).with_ip_addr(carrier.at);
    let has_room = |seed| rig.registry.has_room(Some(&id(seed)));
    let (mut dialers, mut eight) = (Vec::new(), Vec::new());
    for _ in 0..8 {
        assert!(has_room(MEMBER_SEED));
        // A dialer for each dial, as it knows the carrier's address alone. One that has
        // dialed before may have found the coordinator's own address: a further dial
        // would go there, past the relay, and count for its own key.
        let dialer = direct_dialer(secret(OTHER_SEED)).await;
        let dial = tokio::time::timeout(PATIENCE, dialer.connect(at.clone(), COORD_ALPN));
        eight.push(dial.await.expect("the dial ends").expect("and is let in"));
        dialers.push(dialer);
    }
    until("the eighth counts", || !has_room(MEMBER_SEED)).await;
    assert!(has_room(OTHER_SEED), "whom no dial was let in for");
    let open = eight.iter().all(|conn| conn.close_reason().is_none());
    assert!(open, "none is closed");
    for conn in &eight {
        conn.close(0u32.into(), b"");
    }
    until("they are gone", || has_room(MEMBER_SEED)).await;
    for dialer in dialers {
        dialer.close().await;
    }
    rig.stop().await;
}

/// `endpoint`'s IPv4 address on loopback.
pub(crate) fn direct_address(endpoint: &IrohTransport) -> SocketAddr {
    let bound = endpoint.bound_sockets();
    *(bound.iter().find(|addr| addr.is_ipv4())).expect("a loopback v4 socket")
}

/// Sends `count` first flights straight to `at`, and finishes none.
pub(crate) async fn stall_directly(at: SocketAddr, count: usize) {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    for datagram in first_flights(count).await.into_iter().flatten() {
        socket.send_to(&datagram, at).await.unwrap();
    }
}

/// As many direct dials as there are slots, none of them finished, hold only their
/// part, and the relay box's journal says so once. A member that has the relay
/// alone is served at once, and so is one that dials directly and by relay
/// together: its direct copy is left unanswered and its relayed one is not.
#[tokio::test]
async fn direct_dials_leave_slots_for_relayed_ones() {
    let captured = crate::Captured::default();
    let _guard = captured.install();
    let mut rig = Rig::start().await;
    let coordinator = rig.coordinator(RELAYED).await;
    on_relay(&coordinator).await;
    let other = MeshRoot::generate();
    let members = [(id(COORD_SEED), COORD_DEV), (id(OTHER_SEED), JOINER_DEV)];
    seed(&rig, &other, &members);
    let honest = seat_of(&rig, OTHER_SEED, &token_for(&other)).await;
    let at = direct_address(&coordinator);
    stall_directly(at, SLOTS).await;
    let part = "every inbound mesh handshake slot for direct connections is held";
    let said = || journal_lines(&captured, part);
    until("the line is in the journal", || !said().is_empty()).await;

    let at_once = Duration::from_secs(5);
    let served = tokio::time::timeout(at_once, fetch_by_relay(&rig, &honest, &other)).await;
    assert_eq!(served, Ok(Ok(1)), "a member that has the relay alone");
    let conn = tokio::time::timeout(
        at_once,
        honest.dial_coordination(id(COORD_SEED), Some(&rig.url), &[at]),
    )
    .await
    .expect("a dial both ways is served at once")
    .expect("and admitted");
    let conn: Arc<dyn MeshConn> = Arc::from(conn);
    let answer = try_request(&conn, fetch(&other.root_public_sec1(), 0)).await;
    assert!(answer.is_ok(), "{answer:?}");

    let said = said();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains("unproven=48 proven=0 relayed=0"),
        "{said:?}"
    );
    crate::assert_names_none(&said, &[&id(COORD_SEED), &id(OTHER_SEED)]);
    let every = journal_lines(&captured, "every inbound mesh handshake slot is held");
    assert_eq!(every, Vec::<String>::new());
    rig.stop().await;
}

/// The relay box's journal says when every handshake slot is held, with the
/// counts by where the dials came from, and names no endpoint. One mesh's relayed
/// dials hold its share, and direct ones the rest.
#[tokio::test]
async fn the_journal_says_that_every_handshake_slot_is_held() {
    let captured = crate::Captured::default();
    let _guard = captured.install();
    let (rig, _crowd, _honest, coordinator, _stalled) = a_mesh_at_its_share().await;
    stall_directly(direct_address(&coordinator), SLOTS).await;
    let said = || journal_lines(&captured, "every inbound mesh handshake slot is held");
    until("the line is in the journal", || !said().is_empty()).await;
    // A second line would follow soon.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let said = said();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains("unproven=48 proven=0 relayed=16"),
        "{said:?}"
    );
    crate::assert_names_none(&said, &[&id(COORD_SEED)]);
    rig.stop().await;
}
