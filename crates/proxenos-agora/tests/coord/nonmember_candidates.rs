// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Does a seat's address-candidate advertisement reach an endpoint it then
//! refuses at admission? (The relay QAD plan's M1a, owed
//! release-readiness/t8/09.)
//!
//! A seat refuses a non-member in iroh's `after_handshake` hook
//! (`proxenos_ipc::AdmissionHook`, close code 1). iroh 1.4.1 registers an
//! accepted connection with its socket BEFORE that hook runs, and the
//! registration queues the seat's local candidates on the connection as noq
//! ADD_ADDRESS frames. Whether a queued frame leaves before the refusal's
//! CONNECTION_CLOSE is a scheduling order inside iroh; this test measures it.
//!
//! What it measures, exactly: the number of ADD_ADDRESS frames the dialer's
//! connection counted (`Connection::stats().frame_rx.add_address`) by the
//! time the seat's refusal closed it. A frame carries one candidate address;
//! the count says candidates were advertised, not which addresses. The seat
//! is the product's own bind (`proxenos_mesh::endpoint::bind_endpoint`,
//! loopback socket), behind an in-process relay that admits everyone — one of
//! the paths the leak can use (a relay both endpoints can use). The dialers are
//! raw iroh endpoints with no IP transport, so every packet rides the relay.
//!
//! The member arm is the instrument's control: an admitted connection must
//! count at least one ADD_ADDRESS frame, or a zero from the refused arm
//! would mean nothing.
//!
//! The refused arm pins that the leak EXISTS: every refused dial must end
//! with the admission refusal (code 1), and at least one of the 10 must
//! have counted a candidate frame. It fails if the order changes so that no
//! candidate reaches a refused dialer, which is the change to re-measure.
//! The order is a race: measured 2026-11-21 on one macOS arm64 machine, 297
//! of 300 refused dials (30 runs of this test) counted one frame and 3
//! counted none. That rate is a dated fact, not asserted; a stricter floor
//! would pin one scheduler's rate instead of the leak.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use iroh::endpoint::{ConnectionError, RelayMode};
use iroh::{Endpoint, EndpointAddr, RelayMap, RelayUrl, SecretKey};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use proxenos_ipc::{IrohTransport, MeshTransport};
use proxenos_mesh::endpoint::{RelayAuth, bind_endpoint};
use proxenos_mesh_cert::MeshRoot;

use super::{PATIENCE, secret, set_from, snapshot_bytes};

const SEAT_ALPN: &[u8] = proxenos_mesh::PRESENCE_ALPN;
const REFUSED_DIALS: u8 = 10;

async fn relay() -> (Server, RelayUrl) {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new(
        "127.0.0.1:0"
            .parse::<std::net::SocketAddr>()
            .expect("loopback"),
    ));
    let server = Server::spawn(config).await.expect("relay spawns");
    let addr = server.http_addr().expect("plain-HTTP listener bound");
    let url: RelayUrl = format!("http://{addr}").parse().expect("relay url");
    (server, url)
}

/// Relay-only: no IP transport, so the dialer's packets ride the relay.
async fn dialer(key: SecretKey, url: &RelayUrl) -> Endpoint {
    Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(key)
        .relay_mode(RelayMode::Custom(RelayMap::from_iter([url.clone()])))
        .clear_ip_transports()
        .bind()
        .await
        .expect("dialer binds")
}

async fn await_relay_connected(seat: &IrohTransport) {
    tokio::time::timeout(PATIENCE, async {
        while !seat.home_relay_status().iter().any(|(_, up, _)| *up) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the seat should reach the relay");
}

/// The seat behind its relay, and what a dialer needs to reach it.
struct Rig {
    _relay: Server,
    _dir: tempfile::TempDir,
    url: RelayUrl,
    seat_addr: EndpointAddr,
    member: SecretKey,
}

async fn rig() -> Rig {
    let (relay, url) = relay().await;
    let dir = tempfile::tempdir().expect("tempdir");
    let root = MeshRoot::generate();
    let seat_key = proxenos_mesh::load_or_create_transport_key(&dir.path().join("transport.key"))
        .expect("seat key");
    let member = secret(0x52);
    let snap = snapshot_bytes(
        &root,
        1,
        &[
            (
                seat_key.endpoint_id(),
                "00000000-0000-4000-8000-0000000005e1",
            ),
            (
                *member.public().as_bytes(),
                "00000000-0000-4000-8000-0000000005e2",
            ),
        ],
        &[],
    );
    let authorized = Arc::new(RwLock::new(set_from(&snap, &root.root_public_sec1())));
    let seat = bind_endpoint(
        &seat_key,
        vec![SEAT_ALPN.to_vec()],
        &[url.to_string()],
        authorized,
        true,  // loopback_only: the seat's candidates are loopback addresses
        false, // lan_discovery: a broadcasting test is a polluting test
        RelayAuth {
            token: None,
            managed_suffixes: &[],
        },
    )
    .await
    .expect("seat binds");
    await_relay_connected(&seat).await;
    // Admitted connections are held so a member's stays open.
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok(conn) = seat.accept().await {
            held.push(conn);
        }
    });
    let seat_addr =
        EndpointAddr::new(iroh::PublicKey::from_bytes(&seat_key.endpoint_id()).expect("seat id"))
            .with_relay_url(url.clone());
    Rig {
        _relay: relay,
        _dir: dir,
        url,
        seat_addr,
        member,
    }
}

/// The instrument's control: an admitted connection counts the seat's
/// ADD_ADDRESS frames, so the seat in this rig has candidates to advertise.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_admitted_dialer_counts_the_seats_candidate_frames() {
    let rig = rig().await;
    let ep = dialer(rig.member.clone(), &rig.url).await;
    let conn = tokio::time::timeout(PATIENCE, ep.connect(rig.seat_addr.clone(), SEAT_ALPN))
        .await
        .expect("member dial in time")
        .expect("member admitted");
    let frames = tokio::time::timeout(PATIENCE, async {
        loop {
            let n = conn.stats().frame_rx.add_address;
            if n > 0 {
                return n;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("an admitted connection must count the seat's ADD_ADDRESS frames");
    eprintln!("member: {frames} ADD_ADDRESS frame(s)");
}

/// The measured arm (see the module doc): each non-member is refused with
/// code 1; count the candidate frames it received by then.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refused_dialer_counts_the_seats_candidate_frames() {
    let rig = rig().await;
    let mut per_dial = Vec::new();
    for i in 0..REFUSED_DIALS {
        let ep = dialer(secret(0x60 + i), &rig.url).await;
        let conn = tokio::time::timeout(PATIENCE, ep.connect(rig.seat_addr.clone(), SEAT_ALPN))
            .await
            .expect("non-member dial in time")
            .expect("the dialer's own handshake completes before the seat's refusal");
        let cause = tokio::time::timeout(PATIENCE, conn.closed())
            .await
            .expect("the refusal arrives");
        match &cause {
            ConnectionError::ApplicationClosed(close) => {
                assert_eq!(u64::from(close.error_code), 1, "admission refusal code")
            }
            other => panic!("dial {i}: expected the admission refusal, got {other:?}"),
        }
        per_dial.push(conn.stats().frame_rx.add_address);
        ep.close().await;
    }
    eprintln!("refused dials: ADD_ADDRESS frames per dial {per_dial:?}");
    assert!(
        per_dial.iter().any(|&frames| frames >= 1),
        "no refused dial counted a candidate frame ({per_dial:?}): the order changed; re-measure"
    );
}
