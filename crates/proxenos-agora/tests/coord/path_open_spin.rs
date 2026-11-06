// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The repro instrument for `docs/future/0121` part A: iroh's
//! `RemoteStateActor::pending_open_paths` re-queues a blocked path-open once
//! per connection, so with several connections to one remote the queue
//! multiplies every 333 ms retry tick until the actor owns a core, every
//! connection floods PATHS_BLOCKED-sized packets, and the queue eats RAM
//! (upstream n0-computer/iroh #4390 / #4509; 135 GB on the mac-dev selfhost,
//! 2026-09-18, 22 GB on 2026-09-28).
//!
//! RAW iroh endpoints on purpose — no Proxenos code is on the path, which is
//! the point: the production shape (several held connections to one peer, a
//! short-lived dial on a cadence, a relay outage) is enough.
//!
//! It fails on every published iroh through 1.2.0 (1.3.0 lacks the fix and
//! was not run) and passes on 1.4.1. From 1.4.0, iroh carries upstream's
//! dedup (n0-computer/iroh#4551). From 0.27.2 to
//! 2026-11-05 the workspace vendored the same one-line guard on 1.2.0.
//! Measured: 1.2.0 with the guard, ≤ 4 % of one core through the outage
//! and recovery; with it reverted, 178 % 145–150 s into the outage
//! (pristine 1.2.0: 191 %, and 220 % on odin, record T13n; 1.0.1 spun ~65 s
//! in); registry 1.4.1 passes (T13n).
//!
//! `#[ignore]`d by decision (2026-09-28): it takes 3.5–5 minutes, and the
//! iroh version only moves with a reviewed lock change, so a per-PR run
//! would re-prove an unchanged dependency. Run it BY HAND at every iroh
//! version move, both ways: the outgoing version must fail it (a splice
//! back to it) and the incoming one pass it. Use panoptest's
//! `discriminate-ignored` suite (`--param package=proxenos-agora --param
//! 'filter=test(/(^|::)relay_outage_does_not_spin$/)'`), or by hand:
//! `cargo nextest run -p proxenos-agora --run-ignored only \
//!       -E 'test(relay_outage_does_not_spin)' --no-capture`

use std::time::{Duration, Instant};

use iroh::endpoint::RelayMode;
use iroh::{Endpoint, EndpointAddr, RelayMap, RelayUrl, SecretKey};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};

const HELD_ALPNS: [&[u8]; 3] = [b"spin/0", b"spin/1", b"spin/2"];
const PULL_ALPN: &[u8] = b"spin/pull";

/// A spinning run measured 45 % then 244 % of one core per window; a healthy
/// one never exceeded 6 %. Failing at the first window over this also bounds
/// the damage: the queue costs RAM as well as CPU.
const SPIN_CPU_FRACTION: f64 = 0.8;
const WINDOW: Duration = Duration::from_secs(5);

/// This process's cumulative CPU time. `ps` rather than `getrusage`: the
/// crate has no `libc`, and an ignored instrument does not earn a dependency.
fn cpu_time() -> Duration {
    let out = std::process::Command::new("ps")
        .args(["-o", "cputime=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps runs");
    // [[dd-]hh:]mm:ss[.cc]
    let text = String::from_utf8_lossy(&out.stdout);
    let text = text.trim();
    let (days, clock) = text
        .split_once('-')
        .map_or((0.0, text), |(d, rest)| (d.parse().expect("days"), rest));
    let secs = clock.split(':').fold(0.0_f64, |acc, part| {
        acc * 60.0 + part.parse::<f64>().expect("clock field")
    });
    Duration::from_secs_f64(days * 86_400.0 + secs)
}

async fn relay(bind: std::net::SocketAddr) -> Server {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new(bind));
    Server::spawn(config).await.expect("relay spawns")
}

/// Production's bind posture: default dual-stack sockets, one custom relay.
async fn endpoint(seed: u8, url: &RelayUrl) -> Endpoint {
    Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(SecretKey::from_bytes(&[seed; 32]))
        .alpns(
            HELD_ALPNS
                .iter()
                .chain(std::iter::once(&PULL_ALPN))
                .map(|a| a.to_vec())
                .collect(),
        )
        .relay_mode(RelayMode::Custom(RelayMap::from_iter([url.clone()])))
        .bind()
        .await
        .expect("binds")
}

async fn assert_idle(phase: &str, windows: u32) {
    for window in 0..windows {
        let (cpu0, wall0) = (cpu_time(), Instant::now());
        tokio::time::sleep(WINDOW).await;
        let fraction =
            cpu_time().saturating_sub(cpu0).as_secs_f64() / wall0.elapsed().as_secs_f64();
        eprintln!("[{phase} {window}] {:.0}% of one core", fraction * 100.0);
        assert!(
            fraction < SPIN_CPU_FRACTION,
            "spin: {:.0}% of one core in [{phase} {window}] with nothing to do",
            fraction * 100.0
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "3.5-5 min; run by hand at every iroh version move — future/0121 part A"]
async fn relay_outage_does_not_spin() {
    let server = relay("127.0.0.1:0".parse().expect("loopback")).await;
    let relay_addr = server.http_addr().expect("plain-HTTP listener bound");
    let url: RelayUrl = format!("http://{relay_addr}").parse().expect("relay url");

    let client = endpoint(0xA1, &url).await;
    let peer = endpoint(0xB2, &url).await;

    let accepting = peer.clone();
    tokio::spawn(async move {
        while let Some(incoming) = accepting.accept().await {
            tokio::spawn(async move {
                if let Ok(conn) = incoming.await {
                    let _ = conn.closed().await;
                }
            });
        }
    });

    // Relay-only addressing, as the daemon dials directory-derived peers.
    let peer_addr = EndpointAddr::new(peer.id()).with_relay_url(url.clone());
    let mut held = Vec::new();
    for alpn in HELD_ALPNS {
        held.push(
            client
                .connect(peer_addr.clone(), alpn)
                .await
                .expect("held connection"),
        );
    }

    // The fleet-view-pull shape: a short-lived extra connection on a cadence
    // (30 s in production; faster here only to shorten the run). Each fresh
    // connection is what schedules the relay path-open retry.
    let (puller, pull_addr) = (client.clone(), peer_addr.clone());
    tokio::spawn(async move {
        loop {
            let dial = puller.connect(pull_addr.clone(), PULL_ALPN);
            if let Ok(Ok(conn)) = tokio::time::timeout(Duration::from_secs(2), dial).await {
                conn.close(0u32.into(), b"pull-done");
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    });

    assert_idle("relay-up", 3).await;
    server.shutdown().await.expect("relay stops");
    assert_idle("relay-down", 36).await;
    let _server = relay(relay_addr).await;
    assert_idle("relay-back", 3).await;

    drop(held);
    client.close().await;
    peer.close().await;
}
