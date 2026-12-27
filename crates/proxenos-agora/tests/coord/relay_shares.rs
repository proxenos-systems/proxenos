// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! How a relay's coordinator shares out its handshake slots among the dials
//! that come over the relay.
//!
//! A stalled dial here is a real first flight that nobody finishes: an iroh
//! endpoint dials the coordinator at a socket of the test's own, which records
//! the flight's datagrams, and iroh-relay's client then sends them over the
//! rig's relay under a member's login.

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use iroh_relay::client::ClientBuilder;
use iroh_relay::protos::relay::{ClientToRelayMsg, Datagrams, RelayToClientMsg};
use iroh_relay::tls::CaTlsConfig;
use proxenos_ipc::{IrohTransport, MeshConn};
use proxenos_mesh::COORD_ALPN;
use proxenos_mesh::coord::coord_response;
use proxenos_mesh_cert::MeshRoot;
use tokio::net::UdpSocket;
use tokio::task::JoinSet;

use crate::door::*;
use crate::door_slots_measure::on_relay;
use crate::{PATIENCE, fetch, secret, snapshot_bytes};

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
async fn first_flights(count: usize) -> Vec<Vec<Vec<u8>>> {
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
struct Login {
    to_relay: iroh_relay::client::ClientSink,
    /// Bytes that the coordinator has sent back.
    answered: Arc<AtomicUsize>,
    _reading: JoinSet<()>,
}

impl Login {
    async fn open(url: &str, seed: u8, token: &str) -> Self {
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

    async fn send(&mut self, datagram: &[u8]) {
        self.to_relay
            .send(ClientToRelayMsg::Datagrams {
                dst_endpoint_id: secret(COORD_SEED).public(),
                datagrams: Datagrams::from(datagram),
            })
            .await
            .expect("the relay takes the datagram");
    }

    /// The bytes that come back within a second and a half of now.
    async fn answers(&self) -> usize {
        let before = self.answered.load(Ordering::Relaxed);
        tokio::time::sleep(Duration::from_millis(1500)).await;
        self.answered.load(Ordering::Relaxed) - before
    }
}

/// Waits until `done` says so, for as long as [`PATIENCE`].
async fn until(what: &str, done: impl Fn() -> bool) {
    tokio::time::timeout(PATIENCE, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never: {what}"));
}

/// The lines of the relay box's journal that hold `what`.
fn journal_lines(captured: &crate::Captured, what: &str) -> Vec<String> {
    let mut lines = crate::relay_journal(captured);
    lines.retain(|line| line.contains(what));
    lines
}

/// Sends `flights` to the coordinator over the relay as `seed`'s endpoint,
/// logged in with `token`, and finishes none.
async fn stall(url: &str, seed: u8, token: &str, flights: Vec<Vec<Vec<u8>>>) -> Login {
    let mut login = Login::open(url, seed, token).await;
    for datagram in flights.into_iter().flatten() {
        login.send(&datagram).await;
    }
    login
}

/// A seat of another mesh than the rig's, on the rig's relay.
async fn seat_of(rig: &Rig, seed: u8, token: &str) -> IrohTransport {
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
async fn fetch_by_relay(rig: &Rig, seat: &IrohTransport, root: &MeshRoot) -> Result<u64, String> {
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
