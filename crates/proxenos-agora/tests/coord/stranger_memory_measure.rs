// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Owed release-readiness/t9/66: the memory an endpoint keeps for strangers
//! it refused, at iroh 1.7.0. Every stranger completes a handshake under a
//! fresh key and is then refused by the membership hook. Observations, not
//! pins: `#[ignore]`d, they print `STRANGERS|...` rows and assert only their
//! rig. They run past nextest's cap, so run the test binary itself, one test
//! per invocation:
//!
//! ```text
//! <coord test binary> stranger_memory_measure::<name> --exact --ignored --nocapture
//! ```
//!
//! The endpoint runs in a CHILD process, so the strangers' own memory is not
//! in its figure. On macOS that is the live bytes: what the child's allocator
//! has handed out and not got back. Elsewhere it is the child's resident
//! memory, which also holds freed pages the allocator has not given back.
//!
//! The dials are on loopback. The strangers ask no router for a port; an
//! endpoint bound as an `IrohTransport` does (owed release-readiness/t8/21):
//! the one in the child, and the member of the rebuild measurement. In the
//! runs of 2026-12-22 on macOS every endpoint did.
//!
//! `STRANGERS_CYCLES` and `STRANGERS_IDLE_MINUTES` shorten a run of the rig;
//! the defaults are the measurement's.

use std::io::Write as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::process::{Child, ChildStdin};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use proxenos_ipc::{BindAddr, IrohTransport, MeshConn, MeshTransport, RegistrationExemption};
use proxenos_mesh::endpoint::{RelayAuth, bind_endpoint};
use tokio::time::Instant;

use crate::door::*;
use crate::door_measure::sample_pid;
use crate::door_slots_measure::on_relay;
use crate::secret;
use crate::starvation_measure::{
    FIRST_SEED, child, dialer, fetch_once, rig_with_members, stdin_lines, words_after,
};

/// One cycle's strangers, how many dial at a time, and the wait after them:
/// past the 60 s after which iroh ends an idle remote's own task.
const STRANGERS: u64 = 4000;
const AT_ONCE: u64 = 8;
const IDLE: Duration = Duration::from_secs(90);
const DIAL_BOUND: Duration = Duration::from_secs(5);

const CHILD_ENV: &str = "STRANGERS_CHILD";
/// A child's stated end, whatever its parent does.
const CHILD_DEADLINE: Duration = Duration::from_secs(3 * 60 * 60);

fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name).map_or(default, |v| v.parse().unwrap())
}

/// The child half: a relay box's coordinator, or a seat's endpoint bound as
/// proxd binds it, until its stdin closes. Any line rebuilds the endpoint, and
/// each generation says where it is. Does nothing unless a parent spawned it.
#[test]
#[ignore = "measurement child, spawned by the parent tests"]
fn endpoint_child() {
    let Ok(kind) = std::env::var(CHILD_ENV) else {
        return;
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async move {
        let run = async {
            match kind.as_str() {
                "coordinator" => coordinator_child().await,
                "seat" => seat_child().await,
                other => panic!("no such child: {other}"),
            }
        };
        let _ = tokio::time::timeout(CHILD_DEADLINE, run).await;
    });
}

fn say_ready(transport: &IrohTransport, rest: &str) {
    let sockets = transport.bound_sockets();
    println!(
        "READY {} {} {rest}",
        proxenos_types::hex(&transport.local_id()),
        sockets.iter().find(|a| a.is_ipv4()).unwrap().port(),
    );
}

async fn coordinator_child() {
    let rig = rig_with_members().await;
    let mut asked = stdin_lines();
    loop {
        let exempt = IrohTransport::bind_exempt(
            RegistrationExemption::HostedCoordinator,
            secret(COORD_SEED),
            relay_mode(Some(&rig.url), None),
            rig.registry.clone(),
            BindAddr::LoopbackOnly,
            None,
            proxenos_ipc::SourceCap::off(),
        )
        .await
        .expect("the coordinator binds");
        let transport = exempt.transport().clone();
        let stop = tokio_util::sync::CancellationToken::new();
        let serving = tokio::spawn(proxenos_agora::coord::serve_hosted(
            rig.registry.clone(),
            exempt,
            stop.clone(),
        ));
        on_relay(&transport).await;
        let authority = proxenos_types::hex(&rig.root.root_public_sec1());
        say_ready(
            &transport,
            &format!("{} {} {authority}", rig.url, rig.token),
        );
        // Every handle on this generation goes before the next is bound.
        drop(transport);
        let again = asked.recv().await.is_some();
        stop.cancel();
        let _ = serving.await;
        if !again {
            break;
        }
    }
    rig.stop().await;
}

async fn seat_child() {
    let dir = tempfile::tempdir().unwrap();
    let key =
        proxenos_mesh::load_or_create_transport_key(&dir.path().join("transport.key")).unwrap();
    let (transport, _registrar) = bind_endpoint(
        &key,
        vec![proxenos_mesh::PRESENCE_ALPN.to_vec()],
        &[],
        // Nobody is a member: every dialer is a stranger.
        Arc::default(),
        true,
        false,
        RelayAuth::NONE,
    )
    .await
    .expect("the seat binds");
    let transport = Arc::new(transport);
    let accepting = transport.clone();
    tokio::spawn(async move { while accepting.accept().await.is_ok() {} });
    let mut asked = stdin_lines();
    say_ready(&transport, "");
    while asked.recv().await.is_some() {
        transport.rebind(iroh::RelayMode::Disabled).await.unwrap();
        say_ready(&transport, "");
    }
}

struct Box_ {
    process: Child,
    ask: ChildStdin,
    lines: std::sync::mpsc::Receiver<String>,
    ready: Vec<String>,
    alpn: &'static [u8],
}

impl Box_ {
    fn start(kind: &str) -> Self {
        let (process, ask, lines) = child(
            "stranger_memory_measure::endpoint_child",
            (CHILD_ENV, kind.to_string()),
        );
        let ready = words_after(&lines, "READY ");
        let alpn = match kind {
            "seat" => proxenos_mesh::PRESENCE_ALPN,
            _ => proxenos_mesh::COORD_ALPN,
        };
        println!("STRANGERS|{kind}|child pid|{}", process.id());
        Self {
            process,
            ask,
            lines,
            ready,
            alpn,
        }
    }

    fn rebuild(&mut self) {
        writeln!(self.ask, "rebuild").unwrap();
        self.ready = words_after(&self.lines, "READY ");
    }

    fn addr(&self) -> iroh::EndpointAddr {
        let id: Vec<u8> = crate::starvation_measure::unhex(&self.ready[0]);
        let id = iroh::PublicKey::from_bytes(&id.try_into().unwrap()).unwrap();
        let port: u16 = self.ready[1].parse().unwrap();
        iroh::EndpointAddr::new(id).with_ip_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
    }

    /// The child's memory: resident, and on macOS also what its allocator has
    /// handed out and not got back, in the words of the system's `heap` tool.
    /// Resident memory alone cannot show a release, since the allocator keeps
    /// the pages; elsewhere only its slope over the cycles tells.
    fn memory(&self) -> String {
        let pid = self.process.id();
        let resident = format!("{} KiB resident", sample_pid(pid).0);
        if std::env::consts::OS != "macos" {
            return resident;
        }
        let heap = std::process::Command::new("heap")
            .arg(pid.to_string())
            .output()
            .expect("rig: macOS has `heap`");
        let heap = String::from_utf8_lossy(&heap.stdout).into_owned();
        let live = heap
            .lines()
            .find(|l| l.starts_with("All zones:") && l.ends_with("bytes)"))
            .expect("rig: `heap` prints its total");
        format!("{resident}, {live}")
    }

    fn stop(mut self) {
        drop(self.ask);
        let _ = self.process.wait();
    }

    /// One cycle's strangers, their keys numbered from `salt`; returns how
    /// many the membership hook refused.
    async fn strangers(&self, salt: u64) -> u64 {
        let (next, refused) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let mut workers = tokio::task::JoinSet::new();
        for _ in 0..AT_ONCE {
            let (next, refused) = (next.clone(), refused.clone());
            let (addr, alpn) = (self.addr(), self.alpn);
            workers.spawn(async move {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= STRANGERS {
                        break;
                    }
                    let mut seed = [0x99u8; 32];
                    seed[..8].copy_from_slice(&(salt + i).to_be_bytes());
                    let ep = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
                        .secret_key(iroh::SecretKey::from_bytes(&seed))
                        .relay_mode(iroh::RelayMode::Disabled)
                        .portmapper_config(iroh::endpoint::PortmapperConfig::Disabled)
                        .bind_addr((Ipv4Addr::LOCALHOST, 0))
                        .unwrap()
                        .bind()
                        .await
                        .unwrap();
                    // The hook's reason is in the alternate form only.
                    let outcome = tokio::time::timeout(DIAL_BOUND, async {
                        match ep.connect(addr.clone(), alpn).await {
                            Ok(conn) => format!("{:#}", conn.closed().await),
                            Err(e) => format!("{e:#}"),
                        }
                    })
                    .await;
                    if outcome.is_ok_and(|o| o.contains("unauthorized")) {
                        refused.fetch_add(1, Ordering::Relaxed);
                    }
                    ep.close().await;
                }
            });
        }
        while workers.join_next().await.is_some() {}
        refused.load(Ordering::Relaxed)
    }
}

/// Cycles of strangers, each followed by `IDLE`; then a long idle, read each
/// minute: is the memory given back later?
async fn grow_then_wait(kind: &str) {
    let box_ = Box_::start(kind);
    tokio::time::sleep(Duration::from_secs(3)).await;
    println!("STRANGERS|{kind}|start|{}", box_.memory());
    for cycle in 1..=setting("STRANGERS_CYCLES", 7) {
        let started = Instant::now();
        let refused = box_.strangers(cycle * 1_000_000).await;
        let took = started.elapsed();
        tokio::time::sleep(IDLE).await;
        println!(
            "STRANGERS|{kind}|cycle {cycle}|refused by the hook {refused}/{STRANGERS} in {took:.0?}; after {IDLE:?} idle: {}",
            box_.memory()
        );
    }
    for minute in 1..=setting("STRANGERS_IDLE_MINUTES", 60) {
        tokio::time::sleep(Duration::from_secs(60)).await;
        println!("STRANGERS|{kind}|idle {minute} min more|{}", box_.memory());
    }
    box_.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "owed t9/66 measurement, run on demand (as the test binary)"]
async fn a_coordinator_after_strangers_and_a_long_idle() {
    grow_then_wait("coordinator").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "owed t9/66 measurement, run on demand (as the test binary)"]
async fn a_seat_after_strangers_and_a_long_idle() {
    grow_then_wait("seat").await;
}

/// The coordinator's endpoint is rebuilt after each cycle. Is the memory
/// freed, and what does a connected member see: which close, and how long
/// until it is served again, dialing by the relay's address alone every
/// 250 ms? The rebuilt endpoint has a new port, which a member learns later.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "owed t9/66 measurement, run on demand (as the test binary)"]
async fn a_coordinator_rebuilt_after_each_cycle() {
    let mut box_ = Box_::start("coordinator");
    let (relay_url, token) = (box_.ready[2].clone(), box_.ready[3].clone());
    let authority = crate::starvation_measure::unhex(&box_.ready[4]);
    let bind = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let member = dialer(FIRST_SEED, bind, relay_mode(Some(&relay_url), Some(&token))).await;
    on_relay(&member).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    println!("STRANGERS|rebuilt|start|{}", box_.memory());
    for cycle in 1..=setting("STRANGERS_CYCLES", 7) {
        let refused = box_.strangers(cycle * 1_000_000).await;
        tokio::time::sleep(IDLE).await;
        let before = box_.memory();
        let held: Arc<dyn MeshConn> = Arc::from(
            member
                .dial_with_relay(id(COORD_SEED), &relay_url, &[], proxenos_mesh::COORD_ALPN)
                .await
                .expect("rig: the member connects"),
        );
        // One answer first, so that the coordinator is serving it when it stops.
        try_request(&held, crate::fetch(&authority, 0))
            .await
            .expect("rig: the member is served");
        let asked = Instant::now();
        let seen = tokio::spawn({
            let (member, authority, relay_url) =
                (member.clone(), authority.clone(), relay_url.clone());
            async move {
                let cause = held.closed().await;
                let closed = asked.elapsed();
                let mut failed = 0;
                loop {
                    let fetch = fetch_once(
                        &member,
                        crate::door_slots_measure::Shape::Relay,
                        &relay_url,
                        bind,
                        &authority,
                    );
                    if let Ok(Ok(())) = tokio::time::timeout(DIAL_BOUND, fetch).await {
                        break (cause, closed, asked.elapsed(), failed);
                    }
                    failed += 1;
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            }
        });
        box_ = tokio::task::spawn_blocking(move || {
            box_.rebuild();
            box_
        })
        .await
        .unwrap();
        let rebuilt = asked.elapsed();
        let (cause, closed, served, failed) = tokio::time::timeout(Duration::from_secs(120), seen)
            .await
            .expect("the member is served again within 120 s")
            .unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
        println!(
            "STRANGERS|rebuilt|cycle {cycle}|refused by the hook {refused}/{STRANGERS}; before: {before}; after: {}; rebuilt in {rebuilt:.1?}; the member saw {cause:?} after {closed:.1?} and was served again after {served:.1?}, {failed} tries failed",
            box_.memory()
        );
    }
    box_.stop();
}
