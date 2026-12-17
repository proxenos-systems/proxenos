// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Does a seat's address-candidate advertisement reach an endpoint it does
//! not admit? (The relay QAD plan's M1a, owed release-readiness/t8/09; the
//! fix is owed release-readiness/t8/11, the remainder t8/13.)
//!
//! A seat admits a peer in iroh's `after_handshake` hook
//! (`proxenos_ipc::AdmissionHook`, close code 1). iroh registers an accepted
//! connection with its socket BEFORE that hook runs, and the registration
//! queues the seat's local candidates on the connection as noq ADD_ADDRESS
//! frames, so a dialer the hook then refuses can receive them first. The
//! seat's accept loop now leaves a dial unanswered when the relay that
//! carries it attributes it to a non-member (`proxenos_ipc`'s
//! `early_admission`): that dialer never completes a handshake, so it gets
//! no frame at all. A direct dial carries no endpoint id before the
//! handshake, so it still reaches the hook and can still receive them.
//!
//! What the frame arms measure: the number of ADD_ADDRESS frames the
//! dialer's connection counted (`Connection::stats().frame_rx.add_address`)
//! by the time the seat's refusal closed it. A frame carries one candidate;
//! the count says candidates were advertised, not which. iroh gives a dialer
//! no read of the addresses themselves, so the direct arm also prints, per
//! dial, the seat's advertised direct addresses at that moment by class
//! (`class_of`): counts only, never an address. The seat is the product's
//! own bind (`proxenos_mesh::endpoint::bind_endpoint`) with `loopback_only`,
//! which puts its IPv4 socket on loopback but leaves iroh's IPv6 socket on
//! every interface (`bind_addr` restricts one address family), so on a host
//! with IPv6 addresses the seat also advertises those. It sits behind an
//! in-process relay that admits everyone.
//!
//! - The relay non-member arm pins that the relay-carried leak is closed:
//!   every one of ten concurrent relay-only dials is still pending at the
//!   test's deadline, with no connection and no answer. Then a member dials
//!   the seat through the same rig's relay and must connect, so the ten
//!   timeouts are the seat's silence, not a broken rig.
//! - The direct non-member arm pins that the direct-dial leak still EXISTS
//!   (t8/13): every dial ends with the admission refusal (code 1), either
//!   after the dialer's own handshake completed or during it (the seat's
//!   close can win that race, and a dial that ends that way has no
//!   connection to count), and at least one of the ten counted a candidate
//!   frame. It fails if no candidate reaches a refused direct dialer, which
//!   is the change to re-measure. Measured 2026-11-26 at 5242e402 on one
//!   macOS arm64 machine (record T13u): of 300 refused direct dials over 30
//!   runs of this test, 270 counted a candidate frame and 30 none. That rate
//!   is a dated fact, not asserted: a stricter floor would pin one
//!   scheduler's rate.
//! - The two member arms (relay and direct) are the instrument's controls:
//!   an admitted connection must count at least one ADD_ADDRESS frame, or a
//!   zero from a refused arm would mean nothing.
//! - The prober arm pins what the silence does NOT hide (t8/15): the seat's
//!   QUIC stack, below proxd, answers a wrong-version packet statelessly,
//!   relay-carried too, so a prober on the seat's relay learns it is online.
//!   A red there after an iroh or noq update is a result to record, not a
//!   regression to fix here. Its control: a well-formed-looking Initial with a
//!   garbage payload draws no answer.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use iroh::endpoint::{ConnectError, ConnectingError, ConnectionError, RelayMode};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl, SecretKey};
use iroh_relay::client::ClientBuilder;
use iroh_relay::protos::relay::{ClientToRelayMsg, Datagrams, RelayToClientMsg};
use iroh_relay::server::Server;
use iroh_relay::tls::CaTlsConfig;
use proxenos_ipc::{IrohTransport, MeshTransport};
use proxenos_mesh::endpoint::{RelayAuth, bind_endpoint};
use proxenos_mesh_cert::MeshRoot;

use super::local_twin::await_relay_connected;
use super::relay_liveness::{endpoint as relay_only_endpoint, relay};
use super::{PATIENCE, secret, set_from, snapshot_bytes};

const SEAT_ALPN: &[u8] = proxenos_mesh::PRESENCE_ALPN;
const REFUSED_DIALS: u8 = 10;
/// How long the prober listens for the seat's answer.
const PROBE_WINDOW: Duration = Duration::from_secs(3);

/// The seat behind its relay, and what a dialer needs to reach it.
struct Rig {
    _relay: Server,
    _dir: tempfile::TempDir,
    url: RelayUrl,
    seat_id: EndpointId,
    seat: Arc<IrohTransport>,
    /// The seat's loopback IPv4 socket, for the direct arms.
    seat_direct: SocketAddr,
    member: SecretKey,
}

impl Rig {
    fn via_relay(&self) -> EndpointAddr {
        EndpointAddr::new(self.seat_id).with_relay_url(self.url.clone())
    }

    fn direct(&self) -> EndpointAddr {
        EndpointAddr::new(self.seat_id).with_ip_addr(self.seat_direct)
    }

    /// The seat's advertised direct addresses right now, counted by class.
    fn advertised_classes(&self) -> String {
        let mut counts = [0usize; CLASS_NAMES.len()];
        for addr in self.seat.advertised_addrs() {
            counts[class_of(addr.ip()) as usize] += 1;
        }
        CLASS_NAMES
            .iter()
            .zip(counts)
            .map(|(name, n)| format!("{name} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum AddrClass {
    Loopback,
    LinkLocal,
    Private,
    Shared,
    Unspecified,
    Other,
    Public,
}

const CLASS_NAMES: [&str; 7] = [
    "loopback",
    "link-local",
    "private",
    "shared",
    "unspecified",
    "other non-global",
    "public",
];

/// Private is RFC 1918 and IPv6 unique-local; shared is the RFC 6598 shared
/// address space. Other non-global errs toward non-global: it is multicast,
/// broadcast, and every block that IANA's IPv4 or IPv6 Special-Purpose Address
/// Registry marks Globally Reachable False or N/A, each block whole (both
/// registries read 2026-11-26, last updated 2025-10-09): IPv4 0.0.0.0/8,
/// 192.0.0.0/24, the three documentation /24s, 192.88.99.2/32, 198.18.0.0/15
/// and 240.0.0.0/4; IPv6 64:ff9b:1::/48, 100::/64, 100:0:0:1::/64, 2001::/23
/// (Teredo's 2001::/32 within it), 2001:db8::/32, 2002::/16, 3fff::/20 and
/// 5f00::/16; and the deprecated IPv4-compatible ::/96, which neither registry
/// lists. Classed non-global on purpose although the registry marks them
/// reachable: 64:ff9b::/96 (NAT64); in 2001::/23, 2001:1::1, 2001:1::2 and
/// 2001:1::3, 2001:3::/32, 2001:4:112::/48, 2001:20::/28 and 2001:30::/28; in
/// 192.0.0.0/24, 192.0.0.9 and 192.0.0.10. Also non-global, whole:
/// 192.88.99.0/24, the deprecated 6to4 relay anycast block (RFC 7526),
/// terminated in 2015, whose attribute cells in the IPv4 registry are empty,
/// neither False nor N/A. So the public count can err low, not high. Public
/// is every other address. An IPv4-mapped IPv6 address is classed as its
/// IPv4 address.
fn class_of(ip: IpAddr) -> AddrClass {
    let ip = match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    };
    match ip {
        IpAddr::V4(v4) if v4.is_unspecified() => AddrClass::Unspecified,
        IpAddr::V4(v4) if v4.is_loopback() => AddrClass::Loopback,
        IpAddr::V4(v4) if v4.is_link_local() => AddrClass::LinkLocal,
        IpAddr::V4(v4) if v4.is_private() => AddrClass::Private,
        IpAddr::V4(v4) if v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64 => {
            AddrClass::Shared
        }
        IpAddr::V4(v4) if v4.is_multicast() || v4.is_broadcast() || v4.is_documentation() => {
            AddrClass::Other
        }
        IpAddr::V4(v4)
            if matches!(
                v4.octets(),
                [0, ..] | [192, 0, 0, _] | [192, 88, 99, _] | [198, 18 | 19, ..] | [240..=255, ..]
            ) =>
        {
            AddrClass::Other
        }
        IpAddr::V6(v6) if v6.is_unspecified() => AddrClass::Unspecified,
        IpAddr::V6(v6) if v6.is_loopback() => AddrClass::Loopback,
        IpAddr::V6(v6) if v6.is_unicast_link_local() => AddrClass::LinkLocal,
        IpAddr::V6(v6) if v6.is_unique_local() => AddrClass::Private,
        IpAddr::V6(v6)
            if v6.is_multicast() || v6.segments()[0] == 0x2001 && v6.segments()[1] == 0x0db8 =>
        {
            AddrClass::Other
        }
        IpAddr::V6(v6)
            if matches!(
                v6.segments(),
                [0x64, 0xff9b, 0, 0, 0, 0, _, _]
                    | [0, 0, 0, 0, 0, 0, _, _]
                    | [0x64, 0xff9b, 1, ..]
                    | [0x100, 0, 0, 0, ..]
                    | [0x100, 0, 0, 1, ..]
                    | [0x2001, 0..=0x01ff, ..]
                    | [0x2002, ..]
                    | [0x3fff, 0..=0x0fff, ..]
                    | [0x5f00, ..]
            ) =>
        {
            AddrClass::Other
        }
        _ => AddrClass::Public,
    }
}

async fn rig() -> Rig {
    let relay = relay("127.0.0.1:0".parse().expect("loopback"), None).await;
    let url: RelayUrl = format!("http://{}", relay.http_addr().expect("plain-HTTP listener"))
        .parse()
        .expect("relay url");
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
        true,  // loopback_only: IPv4 on loopback; IPv6 is not confined (module doc)
        false, // lan_discovery: a broadcasting test is a polluting test
        RelayAuth::NONE,
    )
    .await
    .expect("seat binds")
    .0;
    await_relay_connected(&seat).await;
    let seat = Arc::new(seat);
    let seat_direct = seat
        .bound_sockets()
        .into_iter()
        .find(SocketAddr::is_ipv4)
        .expect("the seat binds a loopback IPv4 socket");
    // Admitted connections are held so a member's stays open.
    let accepting = seat.clone();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok(conn) = accepting.accept().await {
            held.push(conn);
        }
    });
    Rig {
        _relay: relay,
        _dir: dir,
        url,
        seat_id: iroh::PublicKey::from_bytes(&seat_key.endpoint_id()).expect("seat id"),
        seat,
        seat_direct,
        member,
    }
}

/// Direct only: no relay, a loopback socket.
async fn direct_dialer(key: SecretKey) -> Endpoint {
    Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(key)
        .relay_mode(RelayMode::Disabled)
        .bind_addr((std::net::Ipv4Addr::LOCALHOST, 0))
        .expect("loopback bind address")
        .bind()
        .await
        .expect("direct dialer binds")
}

/// Wait until an admitted connection counts a candidate frame.
async fn candidate_frames(conn: &iroh::endpoint::Connection, arm: &str) -> u64 {
    tokio::time::timeout(PATIENCE, async {
        loop {
            let n = conn.stats().frame_rx.add_address;
            if n > 0 {
                return n;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!("{arm}: an admitted connection must count the seat's ADD_ADDRESS frames")
    })
}

fn is_refusal(err: &ConnectionError) -> bool {
    matches!(err, ConnectionError::ApplicationClosed(close) if u64::from(close.error_code) == 1)
}

/// Control: an admitted relay dial counts the seat's candidate frames.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_admitted_relay_dialer_counts_the_seats_candidate_frames() {
    let rig = rig().await;
    let ep = relay_only_endpoint(0x52, &rig.url).await;
    let conn = tokio::time::timeout(PATIENCE, ep.connect(rig.via_relay(), SEAT_ALPN))
        .await
        .expect("member dial in time")
        .expect("member admitted over the relay");
    let frames = candidate_frames(&conn, "relay member").await;
    eprintln!("relay member: {frames} ADD_ADDRESS frame(s)");
}

/// Control: an admitted direct dial counts the seat's candidate frames.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_admitted_direct_dialer_counts_the_seats_candidate_frames() {
    let rig = rig().await;
    let ep = direct_dialer(rig.member.clone()).await;
    let conn = tokio::time::timeout(PATIENCE, ep.connect(rig.direct(), SEAT_ALPN))
        .await
        .expect("member dial in time")
        .expect("member admitted directly");
    let frames = candidate_frames(&conn, "direct member").await;
    eprintln!("direct member: {frames} ADD_ADDRESS frame(s)");
}

/// The relay-carried leak is closed: a non-member's relay dial is never
/// answered, so it is still pending at the deadline (the dialer's own idle
/// timeout is longer). The ten dials run at once. Then a member dials the seat
/// through the same rig's relay and must connect: the relay forwards to the
/// seat, so the ten timeouts are the seat's silence, not a broken rig.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_relay_dialer_the_seat_does_not_admit_is_left_unanswered() {
    let rig = rig().await;
    let mut dials = tokio::task::JoinSet::new();
    for i in 0..REFUSED_DIALS {
        let ep = relay_only_endpoint(0x60 + i, &rig.url).await;
        let addr = rig.via_relay();
        dials.spawn(async move {
            let outcome = tokio::time::timeout(PATIENCE, ep.connect(addr, SEAT_ALPN)).await;
            ep.close().await;
            (i, outcome)
        });
    }
    while let Some(joined) = dials.join_next().await {
        let (i, outcome) = joined.expect("dial task");
        match outcome {
            Err(_elapsed) => {}
            Ok(Ok(_)) => panic!(
                "relay dial {i}: a non-member completed a handshake with the seat, so it \
                 could receive the seat's candidates: the relay-carried refusal is not in place"
            ),
            Ok(Err(err)) => panic!(
                "relay dial {i}: the seat answered a non-member ({err}) instead of leaving \
                 the dial unanswered"
            ),
        }
    }
    let member = relay_only_endpoint(0x52, &rig.url).await;
    tokio::time::timeout(PATIENCE, member.connect(rig.via_relay(), SEAT_ALPN))
        .await
        .expect("a member's dial through the rig's relay did not connect in time, so the timeouts prove nothing")
        .expect("a member's dial through the rig's relay failed, so the timeouts prove nothing");
    eprintln!(
        "relay non-member dials: {REFUSED_DIALS} of {REFUSED_DIALS} pending at the deadline; the relay member connected"
    );
}

/// The direct-dial remainder (t8/13): each non-member is refused with code 1,
/// after or during its own handshake; count the candidate frames it received.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_direct_dialer_the_seat_refuses_counts_the_seats_candidate_frames() {
    let rig = rig().await;
    let mut per_dial = Vec::new();
    for i in 0..REFUSED_DIALS {
        let classes = rig.advertised_classes();
        let ep = direct_dialer(secret(0x70 + i)).await;
        let outcome = tokio::time::timeout(PATIENCE, ep.connect(rig.direct(), SEAT_ALPN))
            .await
            .unwrap_or_else(|_| panic!("direct dial {i}: no answer in time"));
        let (frames, ended) = match outcome {
            Ok(conn) => {
                let cause = tokio::time::timeout(PATIENCE, conn.closed())
                    .await
                    .unwrap_or_else(|_| panic!("direct dial {i}: the refusal never arrived"));
                assert!(
                    is_refusal(&cause),
                    "direct dial {i}: expected the admission refusal, got {cause:?}"
                );
                (conn.stats().frame_rx.add_address, "after")
            }
            Err(ConnectError::Connecting {
                source: ConnectingError::ConnectionError { source, .. },
                ..
            })
            | Err(ConnectError::Connection { source, .. })
                if is_refusal(&source) =>
            {
                (0, "during")
            }
            Err(other) => panic!("direct dial {i}: expected the admission refusal, got {other:?}"),
        };
        eprintln!(
            "direct refused dial {i}: {frames} ADD_ADDRESS frame(s), refused {ended} its \
             handshake; the seat advertised: {classes}"
        );
        per_dial.push(frames);
        ep.close().await;
    }
    eprintln!("direct refused dials: ADD_ADDRESS frames per dial {per_dial:?}");
    assert!(
        per_dial.iter().any(|&frames| frames >= 1),
        "no refused direct dial counted a candidate frame ({per_dial:?}): the order changed; \
         re-measure"
    );
}

/// What a stranger on the seat's relay gets back for one raw datagram.
async fn probe_answers(rig: &Rig, packet: &[u8]) -> Vec<Vec<u8>> {
    let tls = CaTlsConfig::default()
        .client_config(Arc::new(rustls::crypto::ring::default_provider()))
        .expect("client TLS config");
    let mut prober = ClientBuilder::new(
        rig.url.clone(),
        secret(0x44),
        iroh::dns::DnsResolver::builder().build(),
    )
    .tls_client_config(tls)
    .connect()
    .await
    .expect("the prober reaches the relay");
    prober
        .send(ClientToRelayMsg::Datagrams {
            dst_endpoint_id: rig.seat_id,
            datagrams: Datagrams::from(packet),
        })
        .await
        .expect("the relay takes the datagram");
    let mut answers = Vec::new();
    let deadline = tokio::time::Instant::now() + PROBE_WINDOW;
    // Only the window's end stops the listening quietly: a stream that ends or
    // errs is a broken relay connection, and silence from it would mean nothing.
    loop {
        let msg = match tokio::time::timeout_at(deadline, prober.next()).await {
            Err(_window_over) => break,
            Ok(Some(Ok(msg))) => msg,
            Ok(Some(Err(err))) => {
                panic!("the prober's relay connection broke ({err}); silence would mean nothing")
            }
            Ok(None) => panic!("the prober's relay connection ended; silence would mean nothing"),
        };
        if let RelayToClientMsg::Datagrams {
            remote_endpoint_id,
            datagrams,
        } = msg
            && remote_endpoint_id == rig.seat_id
        {
            answers.push(datagrams.contents.to_vec());
        }
    }
    answers
}

/// The wrong-version probe's version: unsupported by noq.
const PROBE_VERSION: u32 = 0x1a2a_3a4a;

/// A long header with `version` and 8-byte connection ids, zero-padded to
/// 1200 bytes.
fn wrong_version_probe(version: u32) -> Vec<u8> {
    let mut p = vec![0xC0];
    p.extend_from_slice(&version.to_be_bytes());
    p.push(8);
    p.extend_from_slice(&[0xAA; 8]);
    p.push(8);
    p.extend_from_slice(&[0xBB; 8]);
    p.resize(1200, 0);
    p
}

/// A v1 Initial with 8-byte connection ids and a garbage payload: it passes
/// noq's early checks and reaches the accept loop.
fn garbage_initial() -> Vec<u8> {
    let mut p = vec![0xC3];
    p.extend_from_slice(&1u32.to_be_bytes());
    p.push(8);
    p.extend_from_slice(&[0xEE; 8]);
    p.push(8);
    p.extend_from_slice(&[0xFF; 8]);
    p.push(0); // token length
    let rest = 1200 - (p.len() + 2);
    p.extend_from_slice(&(0x4000u16 | rest as u16).to_be_bytes()); // 2-byte varint length
    p.resize(1200, 0x5A);
    p
}

/// The prober residual (t8/15): a wrong-version packet through the relay
/// draws the seat's Version Negotiation, from below proxd's accept loop.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_wrong_version_probe_through_the_relay_draws_a_version_negotiation() {
    let rig = rig().await;
    let answers = probe_answers(&rig, &wrong_version_probe(PROBE_VERSION)).await;
    assert_eq!(
        answers.len(),
        1,
        "one answer from the seat to a wrong-version probe; a change here is a result for \
         t8/15, not a regression"
    );
    let answer = &answers[0];
    assert!(
        answer.len() >= 5 && answer[0] & 0x80 != 0 && answer[1..5] == [0, 0, 0, 0],
        "the answer is a Version Negotiation (long header, version 0), {} bytes",
        answer.len()
    );
    eprintln!(
        "wrong-version probe: one Version Negotiation of {} bytes",
        answer.len()
    );
}

/// The prober arm's control: a v1 Initial with a garbage payload reaches the
/// accept loop as a non-member's relay dial and draws nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_garbage_initial_through_the_relay_draws_no_answer() {
    let rig = rig().await;
    let answers = probe_answers(&rig, &garbage_initial()).await;
    assert!(
        answers.is_empty(),
        "a garbage Initial drew {} answer(s): the prober arm cannot tell an answer from silence",
        answers.len()
    );
}

/// `class_of` against one address from each range it names, and the public
/// addresses next to them: the printed counts are only as good as this sort.
#[test]
fn class_of_sorts_special_purpose_ranges_out_of_public() {
    let cases: [(&str, AddrClass); 38] = [
        ("127.0.0.1", AddrClass::Loopback),
        ("10.1.2.3", AddrClass::Private), // private-address: fixture
        ("100.64.0.1", AddrClass::Shared), // private-address: fixture
        ("0.1.2.3", AddrClass::Other),
        ("192.0.0.8", AddrClass::Other),
        ("198.19.0.1", AddrClass::Other),
        ("240.0.0.1", AddrClass::Other),
        ("64:ff9b::1.2.3.4", AddrClass::Other),
        ("100::1", AddrClass::Other),
        ("2001:0:4136:e378::1", AddrClass::Other),
        ("2002:c000:204::1", AddrClass::Other),
        ("2001:db8::1", AddrClass::Other),
        ("::ffff:198.18.0.1", AddrClass::Other),
        ("192.88.99.2", AddrClass::Other),
        ("192.88.99.1", AddrClass::Other),
        ("::1.2.3.4", AddrClass::Other),
        ("64:ff9b:1::1", AddrClass::Other),
        ("100:0:0:1::1", AddrClass::Other),
        ("2001:2::1", AddrClass::Other),
        ("3fff::1", AddrClass::Other),
        ("5f00::1", AddrClass::Other),
        ("8.8.8.8", AddrClass::Public),
        ("198.20.0.1", AddrClass::Public),
        ("2600:1f18::1", AddrClass::Public),
        ("2001:200::1", AddrClass::Public),
        ("3fff:1000::1", AddrClass::Public),
        ("1.0.0.1", AddrClass::Public),
        ("192.0.1.1", AddrClass::Public),
        ("192.88.100.1", AddrClass::Public),
        ("64:ff9b::1:0:0:1", AddrClass::Public),
        ("::1:0:0:1", AddrClass::Public),
        ("64:ff9b:2::1", AddrClass::Public),
        ("ff::1", AddrClass::Public),
        ("100:0:0:2::1", AddrClass::Public),
        ("2003::1", AddrClass::Public),
        ("5f01::1", AddrClass::Public),
        ("100.128.0.1", AddrClass::Public),
        ("2001:db9::1", AddrClass::Public),
    ];
    for (text, want) in cases {
        let ip: IpAddr = text.parse().expect("a test address");
        assert_eq!(class_of(ip), want, "{text}");
    }
}
