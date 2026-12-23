// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Owed release-readiness/t9/43: can a flood of strangers from one address
//! keep a member at another address from the relay's coordinator, with its
//! per-source cap off and on; and how long does a peer that vanishes keep its
//! address's share? Observations, not pins: `#[ignore]`d, they print
//! `STARVE|...` rows and assert only their rig. The first runs past nextest's
//! cap, so run the test binary itself, one test per invocation:
//!
//! ```text
//! <coord test binary> starvation_measure::<name> --exact --ignored --nocapture
//! ```
//!
//! The coordinator and its relay run in a CHILD process with two runtime
//! workers. The member starts one fetch every 200 ms whatever the earlier ones
//! do, so a starved arm makes as many attempts as a served one; T9d's run was
//! inconclusive because its member waited. Every fetch is a fresh endpoint's,
//! so none knows a path that works.
//!
//! All members dial from one address, `::1`. With no flood, a fetch that fails
//! while the cap refused nobody met full handshake slots, not the address's
//! share. Under the flood the rows do not tell the two apart, and a share of 4
//! runs only there.
//!
//! The dials are on loopback. The flooders ask no router for a port; an
//! endpoint bound as an `IrohTransport` with an IPv4 socket does (owed
//! release-readiness/t8/21). In the runs of 2026-12-22 on macOS the flooders
//! did too.

use std::io::{BufRead as _, Write as _};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use proxenos_ipc::{
    BindAddr, IrohTransport, MeshConn, MeshTransport, RegistrationExemption, SourceCap,
};
use tokio::time::Instant;

use crate::door::*;
use crate::door_measure::sample_pid;
use crate::door_slots_measure::{Shape, on_relay, relay_forwarder};
use crate::secret;

/// The member's cadence, how long an arm floods, and one fetch's bound.
const EVERY: Duration = Duration::from_millis(200);
const ARM: Duration = Duration::from_secs(20);
const FETCH_BOUND: Duration = Duration::from_secs(5);
/// The members: one for each fetch of a full arm.
const FETCHES: u8 = 100;
/// Shortens the arms for a run of the rig; its rows are no measurement.
const ARM_SECS_ENV: &str = "STARVE_ARM_SECS";
const FLOODERS: u64 = 128;
/// The first of the members' key seeds: 100 of them, clear of the rig's own.
pub(crate) const FIRST_SEED: u8 = 0x30;

const CHILD_ENV: &str = "STARVE_CHILD_SHARE";
const VANISH_ENV: &str = "STARVE_VANISH_TARGET";
/// A child's stated end, whatever its parent does.
const CHILD_DEADLINE: Duration = Duration::from_secs(5 * 60);

fn seat_payload(seed: u8) -> ([u8; 32], String) {
    (
        id(seed),
        format!("00000000-0000-4000-8000-0000000000{seed:02x}"),
    )
}

/// The rig with the members' keys in its slot.
pub(crate) async fn rig_with_members() -> Rig {
    let rig = Rig::start().await;
    let mut members = vec![(id(COORD_SEED), COORD_DEV.to_string())];
    members.extend((0..FETCHES).map(|i| seat_payload(FIRST_SEED + i)));
    let members: Vec<([u8; 32], &str)> = members.iter().map(|(i, d)| (*i, d.as_str())).collect();
    let _ = rig.registry.seed_boot_slot(
        &rig.root.root_public_sec1(),
        &crate::snapshot_bytes(&rig.root, 2, &members, &[]),
        proxenos_agora::boot::now_unix(),
    );
    assert_eq!(rig.slot_epoch(), 2, "rig: the fetchers are members");
    rig
}

/// This test binary again, running only `test`, with `env` set; returns the
/// child, its stdin and its stdout's lines.
pub(crate) fn child(
    test: &str,
    env: (&str, String),
) -> (Child, ChildStdin, std::sync::mpsc::Receiver<String>) {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--ignored", "--nocapture"])
        .env(env.0, env.1)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    (child, stdin, lines)
}

/// The words after `tag` on the first line that has it.
pub(crate) fn words_after(lines: &std::sync::mpsc::Receiver<String>, tag: &str) -> Vec<String> {
    loop {
        let line = lines
            .recv_timeout(Duration::from_secs(60))
            .expect("rig: the child answers");
        // libtest prints `test <name> ... ` on the same line first.
        if let Some(at) = line.find(tag) {
            let words = line[at + tag.len()..].split_whitespace();
            return words.map(str::to_string).collect();
        }
    }
}

/// Resolves when this process's stdin closes, or yields its lines.
pub(crate) fn stdin_lines() -> tokio::sync::mpsc::UnboundedReceiver<String> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

/// The child half: the relay and its coordinator under the share its parent
/// passes (0 = off), until its stdin closes. Answers any line with its cap's
/// counts. Does nothing unless a parent spawned it.
#[test]
#[ignore = "measurement child, spawned by the parent test"]
fn coordinator_child() {
    let Ok(share) = std::env::var(CHILD_ENV) else {
        return;
    };
    let cap = SourceCap::new(share.parse().unwrap());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async move {
        let mut rig = rig_with_members().await;
        let posture = Posture {
            relay: true,
            discovery: false,
        };
        let coordinator = rig.coordinator_capped(posture, cap.clone()).await;
        on_relay(&coordinator).await;
        let port = |v6: bool| {
            let sockets = coordinator.bound_sockets();
            sockets.iter().find(|a| a.is_ipv6() == v6).unwrap().port()
        };
        println!(
            "READY {} {} {} {} {}",
            port(false),
            port(true),
            rig.server.http_addr().unwrap(),
            rig.token,
            proxenos_types::hex(&rig.root.root_public_sec1())
        );
        let mut asked = stdin_lines();
        let _ = tokio::time::timeout(CHILD_DEADLINE, async {
            while asked.recv().await.is_some() {
                println!("COUNTS {} {}", cap.retried(), cap.refused());
            }
        })
        .await;
        rig.stop().await;
    });
}

pub(crate) fn unhex(s: &str) -> Vec<u8> {
    let byte = |i| u8::from_str_radix(&s[i..i + 2], 16).unwrap();
    (0..s.len()).step_by(2).map(byte).collect()
}

/// An endpoint that only dials, bound at `ip`. The exempt bind is the one
/// that takes an address.
pub(crate) async fn dialer(
    seed: u8,
    bind: SocketAddr,
    relay: iroh::RelayMode,
) -> Arc<IrohTransport> {
    IrohTransport::bind_exempt(
        RegistrationExemption::SnapshotDoor,
        secret(seed),
        relay,
        Arc::new(proxenos_agora::door::AdmitAny),
        BindAddr::Exactly(bind),
        None,
        SourceCap::off(),
    )
    .await
    .expect("rig: a dialer binds")
    .transport()
    .clone()
}

/// One fetch on a connection of its own.
pub(crate) async fn fetch_once(
    member: &IrohTransport,
    shape: Shape,
    relay_url: &str,
    direct: SocketAddr,
    authority: &[u8],
) -> Result<(), String> {
    let hints: &[SocketAddr] = match shape {
        Shape::Relay => &[],
        _ => &[direct],
    };
    let (coordinator, alpn) = (id(COORD_SEED), proxenos_mesh::COORD_ALPN);
    let conn = match shape {
        Shape::Direct => member.dial(coordinator, hints, alpn).await,
        _ => {
            member
                .dial_with_relay(coordinator, relay_url, hints, alpn)
                .await
        }
    };
    let conn: Arc<dyn MeshConn> = Arc::from(conn.map_err(|e| e.to_string())?);
    let answer = try_request(&conn, crate::fetch(authority, 0)).await;
    conn.close(0, b"");
    answer.map(|_| ())
}

struct Member {
    launched: usize,
    failed: usize,
    took: Vec<Duration>,
}

/// The member, on a thread and runtime of its own so that the flood's work in
/// this process cannot slow it: `FETCHES` endpoints on `::1`, one fetch
/// started every `EVERY` from `go` on.
fn member(
    shape: Shape,
    arm: Duration,
    relay: SocketAddr,
    token: String,
    direct: SocketAddr,
    authority: Vec<u8>,
    go: std::sync::mpsc::Sender<()>,
) -> std::thread::JoinHandle<Member> {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            // The direct copy of a first flight comes first, as it does where
            // the direct path is the shorter one.
            let relay = relay_forwarder(relay, Duration::from_millis(50)).await;
            let relay_url: Arc<str> = format!("http://{relay}").into();
            let mut members = Vec::new();
            let fetches = (arm.as_millis() / EVERY.as_millis()).min(FETCHES.into()) as u8;
            for i in 0..fetches {
                let mode = match shape {
                    Shape::Direct => relay_mode(None, None),
                    _ => relay_mode(Some(&relay_url), Some(&token)),
                };
                let bind = SocketAddr::from((Ipv6Addr::LOCALHOST, 0));
                members.push(dialer(FIRST_SEED + i, bind, mode).await);
            }
            if shape != Shape::Direct {
                for m in &members {
                    on_relay(m).await;
                }
            }
            go.send(()).unwrap();
            let mut tick = tokio::time::interval(EVERY);
            let authority: Arc<[u8]> = authority.into();
            let mut running = Vec::new();
            for m in members {
                tick.tick().await;
                let (relay_url, authority) = (relay_url.clone(), authority.clone());
                running.push(tokio::spawn(async move {
                    let started = Instant::now();
                    let fetch = fetch_once(&m, shape, &relay_url, direct, &authority);
                    let ok = matches!(tokio::time::timeout(FETCH_BOUND, fetch).await, Ok(Ok(())));
                    let took = ok.then(|| started.elapsed());
                    // A dropped endpoint can lose its connection's close, and the
                    // member would then keep its own address's place for 30 s.
                    m.close().await;
                    took
                }));
            }
            let launched = running.len();
            let mut took = Vec::new();
            for fetch in running {
                took.extend(fetch.await.unwrap());
            }
            took.sort();
            Member {
                launched,
                failed: launched - took.len(),
                took,
            }
        })
    })
}

/// `FLOODERS` strangers on 127.0.0.1, each dialing the coordinator directly
/// in a loop until `stop`; returns their connected, refused and timed-out
/// dials.
async fn flood(coordinator: SocketAddr, stop: Instant) -> [u64; 3] {
    let counts: Arc<[AtomicU64; 3]> = Arc::default();
    let mut strangers = tokio::task::JoinSet::new();
    for w in 0..FLOODERS {
        let counts = counts.clone();
        strangers.spawn(async move {
            let mut seed = [0x77u8; 32];
            seed[..8].copy_from_slice(&w.to_be_bytes());
            let ep = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
                .secret_key(iroh::SecretKey::from_bytes(&seed))
                .relay_mode(iroh::RelayMode::Disabled)
                .portmapper_config(iroh::endpoint::PortmapperConfig::Disabled)
                .bind_addr((Ipv4Addr::LOCALHOST, 0))
                .unwrap()
                .bind()
                .await
                .unwrap();
            let addr =
                iroh::EndpointAddr::new(secret(COORD_SEED).public()).with_ip_addr(coordinator);
            while Instant::now() < stop {
                let dial = ep.connect(addr.clone(), proxenos_mesh::COORD_ALPN);
                let outcome = match tokio::time::timeout(FETCH_BOUND, dial).await {
                    Ok(Ok(_)) => 0,
                    Ok(Err(_)) => 1,
                    Err(_) => 2,
                };
                counts[outcome].fetch_add(1, Ordering::Relaxed);
            }
            ep.close().await;
        });
    }
    while strangers.join_next().await.is_some() {}
    std::array::from_fn(|i| counts[i].load(Ordering::Relaxed))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "owed t9/43 measurement, run on demand"]
async fn a_member_beside_a_flood_from_another_address() {
    let arm = std::env::var(ARM_SECS_ENV).map_or(ARM, |s| Duration::from_secs(s.parse().unwrap()));
    assert!(
        arm <= EVERY * u32::from(FETCHES),
        "rig: an arm outlasts its members"
    );
    for shape in [Shape::Direct, Shape::Relay, Shape::Both] {
        // No flood with the cap off (the control) and on (what the cap does by
        // itself), then the flood with the cap off and on.
        for (flooded, share) in [
            (false, 0usize),
            (false, 16),
            (true, 0),
            (true, 64),
            (true, 16),
            (true, 4),
        ] {
            let (mut box_, mut ask, lines) = child(
                "starvation_measure::coordinator_child",
                (CHILD_ENV, share.to_string()),
            );
            let ready = words_after(&lines, "READY ");
            let v4 = SocketAddr::from((Ipv4Addr::LOCALHOST, ready[0].parse().unwrap()));
            let v6 = SocketAddr::from((Ipv6Addr::LOCALHOST, ready[1].parse().unwrap()));
            let relay = ready[2].parse().unwrap();
            let (go, ready_to_go) = std::sync::mpsc::channel();
            let member = member(
                shape,
                arm,
                relay,
                ready[3].clone(),
                v6,
                unhex(&ready[4]),
                go,
            );
            tokio::task::spawn_blocking(move || ready_to_go.recv().expect("rig: the member"))
                .await
                .unwrap();
            let cpu = sample_pid(box_.id()).1;
            let started = Instant::now();
            let strangers = if flooded {
                flood(v4, started + arm).await
            } else {
                tokio::time::sleep(arm).await;
                [0; 3]
            };
            let ran = started.elapsed();
            let cpu = sample_pid(box_.id()).1 - cpu;
            let member = tokio::task::spawn_blocking(|| member.join().unwrap())
                .await
                .unwrap();
            writeln!(ask, "counts").unwrap();
            let counts = words_after(&lines, "COUNTS ");
            let at = |p: f64| {
                let i = ((member.took.len() as f64 - 1.0) * p).ceil() as usize;
                member.took.get(i).copied()
            };
            println!(
                "STARVE|{shape:?}|flood {flooded}|share {share}|member launched {} failed {}; p50 {:.1?} p95 {:.1?} max {:.1?}|flood connected/refused/timed out {strangers:?}|cap retried {} refused {}|ran {ran:.1?}, child CPU {cpu:.1} s",
                member.launched,
                member.failed,
                at(0.5),
                at(0.95),
                at(1.0),
                counts[0],
                counts[1],
            );
            drop(ask);
            let _ = box_.wait();
        }
    }
}

/// The child half of the vanishing peer: holds one connection to its parent's
/// coordinator until it is killed. Does nothing unless a parent spawned it.
#[tokio::test]
#[ignore = "measurement child, spawned by the parent test"]
async fn vanishing_peer_child() {
    let Ok(target) = std::env::var(VANISH_ENV) else {
        return;
    };
    let bind = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let peer = dialer(FIRST_SEED, bind, iroh::RelayMode::Disabled).await;
    let _held = peer
        .dial(
            id(COORD_SEED),
            &[target.parse().unwrap()],
            proxenos_mesh::COORD_ALPN,
        )
        .await
        .expect("rig: the peer connects");
    println!("HELD ");
    let mut parent = stdin_lines();
    let _ = tokio::time::timeout(CHILD_DEADLINE, parent.recv()).await;
}

/// With a share of 1, a peer that holds its address's place is killed (it
/// sends nothing), or closes in order. How long until the place is free, read
/// from the cap itself; and how long until the address is admitted again when
/// another peer there redials every 500 ms meanwhile? A dial can take the
/// freed place with half of its first flight, so the two can differ.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "owed t9/43 measurement, run on demand"]
async fn a_vanished_peers_share_comes_back() {
    let mut rounds = tokio::task::JoinSet::new();
    for round in 1..=3 {
        for (killed, redials) in [(true, false), (true, true), (false, false), (false, true)] {
            rounds.spawn(async move {
                let row = share_comes_back(killed, redials).await;
                let how = if killed { "killed" } else { "closed" };
                println!("STARVE|vanished peer|{how}, redials {redials}, round {round}|{row}");
            });
        }
    }
    while let Some(round) = rounds.join_next().await {
        round.unwrap();
    }
}

async fn share_comes_back(killed: bool, redials: bool) -> String {
    let mut rig = rig_with_members().await;
    let cap = SourceCap::new(1);
    let coordinator = rig
        .coordinator_capped(Posture::default(), cap.clone())
        .await;
    let sockets = coordinator.bound_sockets();
    let hints = [*sockets.iter().find(|a| a.is_ipv4()).unwrap()];
    let bind = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let next = dialer(FIRST_SEED + 1, bind, iroh::RelayMode::Disabled).await;
    let gone = if killed {
        let (mut peer, _stdin, lines) = child(
            "starvation_measure::vanishing_peer_child",
            (VANISH_ENV, hints[0].to_string()),
        );
        tokio::task::spawn_blocking(move || words_after(&lines, "HELD "))
            .await
            .unwrap();
        assert_eq!(cap.live_sources(), 1, "rig: the peer holds the share");
        peer.kill().unwrap();
        peer.wait().unwrap();
        Instant::now()
    } else {
        let peer = dialer(FIRST_SEED, bind, iroh::RelayMode::Disabled).await;
        let held = peer
            .dial(id(COORD_SEED), &hints, proxenos_mesh::COORD_ALPN)
            .await
            .expect("rig: the peer connects");
        assert_eq!(cap.live_sources(), 1, "rig: the peer holds the share");
        let gone = Instant::now();
        held.close(0, b"");
        // A dropped endpoint can lose the close it has just queued.
        let closing = peer.clone();
        tokio::spawn(async move { closing.close().await });
        gone
    };
    let limit = gone + Duration::from_secs(120);
    let mut refused = 0;
    if redials {
        while Instant::now() < limit {
            let dial = next.dial(id(COORD_SEED), &hints, proxenos_mesh::COORD_ALPN);
            if let Ok(Ok(_conn)) = tokio::time::timeout(FETCH_BOUND, dial).await {
                break;
            }
            refused += 1;
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    } else {
        while cap.live_sources() > 0 && Instant::now() < limit {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    let back = gone.elapsed();
    rig.stop().await;
    if redials {
        format!("admitted again after {back:.1?}, {refused} dials failed before")
    } else {
        format!("its place free after {back:.1?}")
    }
}
