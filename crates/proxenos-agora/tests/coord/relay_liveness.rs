// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The ssh dial leg's liveness signal over a RELAY (owed/release-readiness/
//! t13/12, the operator's ruling rr-t13-12-2). The leg falls through from a
//! cached connection only when the connection has received NOTHING from its
//! peer since the exchange began (`MeshConn::rx_datagrams`, which `IrohConn`
//! reads as `Connection::stats().udp_rx.datagrams`). Two facts it rests on
//! are pinned here on a relay-only pair through a local iroh-relay:
//!
//! - relay-delivered packets count in that total;
//! - a connection whose path died (here: the relay stops) receives nothing,
//!   even after it opens a stream and writes to it.
//!
//! The `#[ignore]`d measurement beside them times the cached exchange's
//! first receive and its decision through a rate-limited relay (`client_rx`
//! at the BASIC tier's candidate rates), idle and with a bulk transfer in
//! each direction on another connection of the same endpoints — the queue
//! a fixed bound would have mistaken for a dead path.
//!
//! RAW iroh endpoints (the `path_open_spin` pattern): the counter `IrohConn`
//! delegates to is what is under test, not Proxenos's framing.

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, RelayMode};
use iroh::{Endpoint, EndpointAddr, RelayMap, RelayUrl, SecretKey};
use iroh_relay::server::{ClientRateLimit, RelayConfig, Server, ServerConfig};

const EXCHANGE_ALPN: &[u8] = b"liveness/exchange";
const BULK_ALPN: &[u8] = b"liveness/bulk";
/// The open frame's size on the wire is tens of bytes; the decision carries
/// the target's sshd host keys, under 1 KB.
const OPEN_BYTES: usize = 32;
const DECISION_BYTES: usize = 800;
const BULK_CHUNK: usize = 16 * 1024;

pub(crate) async fn relay(bind: std::net::SocketAddr, client_rx: Option<u32>) -> Server {
    let mut relay = RelayConfig::new(bind);
    relay.limits.client_rx =
        client_rx.map(|bps| ClientRateLimit::new(NonZeroU32::new(bps).expect("non-zero rate")));
    let mut config = ServerConfig::default();
    config.relay = Some(relay);
    Server::spawn(config).await.expect("relay spawns")
}

/// Relay-ONLY: no IP transport, so every packet rides the relay.
pub(crate) async fn endpoint(seed: u8, url: &RelayUrl) -> Endpoint {
    Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(SecretKey::from_bytes(&[seed; 32]))
        .alpns(vec![EXCHANGE_ALPN.to_vec(), BULK_ALPN.to_vec()])
        .relay_mode(RelayMode::Custom(RelayMap::from_iter([url.clone()])))
        .clear_ip_transports()
        .bind()
        .await
        .expect("binds")
}

fn rx(conn: &Connection) -> u64 {
    conn.stats().udp_rx.datagrams
}

/// The target: answer each exchange stream's open with a decision; push
/// bulk to the dialer on a bulk connection when `push_bulk`, else drain it.
fn serve(target: Endpoint, push_bulk: bool) {
    tokio::spawn(async move {
        while let Some(incoming) = target.accept().await {
            tokio::spawn(async move {
                let Ok(conn) = incoming.await else { return };
                if conn.alpn() == BULK_ALPN {
                    if push_bulk {
                        let Ok(mut send) = conn.open_uni().await else {
                            return;
                        };
                        let chunk = vec![0u8; BULK_CHUNK];
                        while send.write_all(&chunk).await.is_ok() {}
                    } else if let Ok(mut recv) = conn.accept_uni().await {
                        let mut buf = vec![0u8; BULK_CHUNK];
                        while let Ok(Some(_)) = recv.read(&mut buf).await {}
                    }
                    return;
                }
                while let Ok((mut send, mut recv)) = conn.accept_bi().await {
                    tokio::spawn(async move {
                        let mut open = [0u8; OPEN_BYTES];
                        if recv.read_exact(&mut open).await.is_ok() {
                            let _ = send.write_all(&[1u8; DECISION_BYTES]).await;
                            let _ = send.finish();
                        }
                    });
                }
            });
        }
    });
}

/// One cached exchange on `conn`: (the first datagram `conn` receives
/// after the open frame, the first datagram ANY of `peer_conns` — every
/// connection to the same peer — receives, the whole decision).
async fn exchange(conn: &Connection, peer_conns: &[Connection]) -> (Duration, Duration, Duration) {
    let peer_rx = || peer_conns.iter().map(rx).sum::<u64>();
    let (heard, peer_heard) = (rx(conn), peer_rx());
    let started = Instant::now();
    let (mut send, mut recv) = conn.open_bi().await.expect("open_bi");
    send.write_all(&[0u8; OPEN_BYTES])
        .await
        .expect("open frame");
    let first_rx = async {
        while rx(conn) == heard {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        started.elapsed()
    };
    let first_peer_rx = async {
        while peer_rx() == peer_heard {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        started.elapsed()
    };
    let decision = async {
        let mut buf = vec![0u8; DECISION_BYTES];
        recv.read_exact(&mut buf).await.expect("decision");
        started.elapsed()
    };
    tokio::join!(first_rx, first_peer_rx, decision)
}

async fn pair(url: &RelayUrl, seeds: (u8, u8)) -> (Endpoint, Endpoint, EndpointAddr) {
    let dialer = endpoint(seeds.0, url).await;
    let target = endpoint(seeds.1, url).await;
    let addr = EndpointAddr::new(target.id()).with_relay_url(url.clone());
    (dialer, target, addr)
}

/// Relay packets count, and a dead path is silent.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_relayed_connection_counts_received_datagrams_and_a_dead_one_stays_silent() {
    let server = relay("127.0.0.1:0".parse().expect("loopback"), None).await;
    let url: RelayUrl = format!("http://{}", server.http_addr().expect("bound"))
        .parse()
        .expect("relay url");
    let (dialer, target, addr) = pair(&url, (0xD1, 0x7A)).await;
    serve(target.clone(), false);
    let conn = dialer
        .connect(addr, EXCHANGE_ALPN)
        .await
        .expect("relay-only connect");
    assert!(
        conn.paths().iter().all(|p| p.is_relay()),
        "the rig must be relay-only"
    );

    let (first_rx, _, _) = tokio::time::timeout(
        Duration::from_secs(10),
        exchange(&conn, std::slice::from_ref(&conn)),
    )
    .await
    .expect("the relayed exchange completes");
    eprintln!("relayed first receive after the open frame: {first_rx:?}");

    // The path dies: no relay, no IP transport. The connection stays open
    // (QUIC's idle timeout has not fired), opens a stream and writes, and
    // nothing comes back.
    server.shutdown().await.expect("relay stops");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let heard = rx(&conn);
    let (mut send, _recv) = conn
        .open_bi()
        .await
        .expect("a dead path still opens locally");
    send.write_all(&[0u8; OPEN_BYTES])
        .await
        .expect("the write buffers locally");
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert_eq!(
        rx(&conn),
        heard,
        "a connection whose only path died must receive nothing"
    );

    dialer.close().await;
    target.close().await;
}

/// The constrained-relay measurement behind rr-t13-12-2's condition (2).
/// Prints one JSON line per (rate, load) for the record.
/// `RELAY_LIVENESS_CASE=<rate|unlimited>:<load>` runs one case alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "about 2 min; a measurement for the t13/12 record, run by hand"]
async fn measure_the_cached_exchange_through_a_rate_limited_relay() {
    const RUNS: usize = 10;
    for rate in [None, Some(125_000u32), Some(50_000u32)] {
        for load in ["idle", "bulk_dialer_to_target", "bulk_target_to_dialer"] {
            if let Ok(only) = std::env::var("RELAY_LIVENESS_CASE") {
                let name = rate.map_or("unlimited".to_string(), |r| r.to_string());
                if only != format!("{name}:{load}") {
                    continue;
                }
            }
            let server = relay("127.0.0.1:0".parse().expect("loopback"), rate).await;
            let url: RelayUrl = format!("http://{}", server.http_addr().expect("bound"))
                .parse()
                .expect("relay url");
            let (dialer, target, addr) = pair(&url, (0xD2, 0x7B)).await;
            serve(target.clone(), load == "bulk_target_to_dialer");
            let conn = dialer
                .connect(addr.clone(), EXCHANGE_ALPN)
                .await
                .expect("connect");
            let _bulk = match load {
                "idle" => None,
                _ => {
                    let bulk = dialer.connect(addr, BULK_ALPN).await.expect("bulk");
                    if load == "bulk_dialer_to_target" {
                        let mut send = bulk.open_uni().await.expect("bulk stream");
                        tokio::spawn(async move {
                            let chunk = vec![0u8; BULK_CHUNK];
                            while send.write_all(&chunk).await.is_ok() {}
                        });
                    } else {
                        let accepted = bulk.clone();
                        tokio::spawn(async move {
                            if let Ok(mut recv) = accepted.accept_uni().await {
                                let mut buf = vec![0u8; BULK_CHUNK];
                                while let Ok(Some(_)) = recv.read(&mut buf).await {}
                            }
                        });
                    }
                    // Let the bulk fill whatever queue it fills.
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    Some(bulk)
                }
            };
            let peer_conns: Vec<Connection> =
                std::iter::once(conn.clone()).chain(_bulk.clone()).collect();
            let (mut first_rx, mut peer_rx, mut decision) = (Vec::new(), Vec::new(), Vec::new());
            for _ in 0..RUNS {
                let (f, p, d) =
                    tokio::time::timeout(Duration::from_secs(90), exchange(&conn, &peer_conns))
                        .await
                        .expect("an exchange completes within 90 s");
                first_rx.push(f.as_millis());
                peer_rx.push(p.as_millis());
                decision.push(d.as_millis());
            }
            first_rx.sort_unstable();
            peer_rx.sort_unstable();
            decision.sort_unstable();
            println!(
                "{{\"client_rx_bytes_per_s\":{},\"load\":\"{load}\",\"runs\":{RUNS},\
                 \"first_rx_ms_p50\":{},\"first_rx_ms_max\":{},\
                 \"first_peer_rx_ms_p50\":{},\"first_peer_rx_ms_max\":{},\
                 \"decision_ms_p50\":{},\"decision_ms_max\":{}}}",
                rate.map_or("null".to_string(), |r| r.to_string()),
                first_rx[RUNS / 2],
                first_rx[RUNS - 1],
                peer_rx[RUNS / 2],
                peer_rx[RUNS - 1],
                decision[RUNS / 2],
                decision[RUNS - 1],
            );
            dialer.close().await;
            target.close().await;
            server.shutdown().await.expect("relay stops");
        }
    }
}
