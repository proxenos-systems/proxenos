// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What a QUIC Retry does to an honest dial that offers a relay and a direct
//! address at once (owed release-readiness/t13/109 and t9/43). An
//! observation, not a pin: `#[ignore]`d, it prints `DOORSLOTS|...` rows and
//! asserts nothing about them.
//!
//! ```text
//! cargo nextest run -p proxenos-agora --test coord door_slots_measure:: --run-ignored only --no-capture
//! ```
//!
//! iroh sends a dial's first packets on every path it knows. The rig sets the
//! order in which the copies arrive: a UDP forwarder in front of the direct
//! address (its delay can change once the server has answered, which with
//! Retry on is the Retry) and a TCP forwarder in front of the relay. Retry is
//! switched by the coordinator's per-source cap: off never asks, and a share
//! no arm reaches asks and never refuses.
//!
//! Each arm has a coordinator of its own, on its own thread, so one arm's
//! abandoned attempts never hold another's handshake slots. The arms dial one
//! after another; only their closing waits overlap.
//!
//! The dials are on loopback. Every endpoint here is bound as an
//! `IrohTransport` and asks the local router for a port (owed
//! release-readiness/t8/21), as in the run of 2026-12-22 on macOS.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use proxenos_ipc::{IrohTransport, MeshConn, MeshTransport, SourceCap};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::mpsc;
use tokio::time::Instant;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt as _};

use crate::door::*;
use crate::{PATIENCE, secret};

/// Asks for a Retry and never refuses: more than any arm's connections.
const NEVER_REACHED: usize = 100_000;
/// The datagrams of one first flight (iroh 1.7's ClientHello spans two).
const FLIGHT: usize = 2;
/// One dial's bound, and past it the wait for the last abandoned attempt.
const DIAL_BOUND: Duration = Duration::from_secs(30);
const LAST_ATTEMPT_ENDS: Duration = Duration::from_secs(32);
/// The first of the dialers' key seeds: 80 of them, clear of the rig's own.
const DIALER_SEED: u8 = 0x30;
const MOST_DIALS: u8 = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    Direct,
    Relay,
    Both,
}

#[derive(Debug, Clone, Copy)]
enum Pace {
    /// This many dials in progress at a time.
    AtOnce(usize),
    /// A dial starts every so many milliseconds, whatever the others do.
    EveryMs(u64),
}

#[derive(Debug, Clone, Copy)]
struct Arm {
    name: &'static str,
    retry: bool,
    shape: Shape,
    /// The direct path's delay towards the server, before and after the
    /// server's first answer.
    direct_ms: [u64; 2],
    /// The relay path's delay towards the relay.
    relay_ms: u64,
    /// Lose the direct path's first flight before (0) or after (1) the
    /// server's first answer.
    lose: Option<usize>,
    /// The cap's share when Retry is on. At 1, a connection held from the
    /// same address first makes every direct dial one over the share.
    share: usize,
    dials: u8,
    pace: Pace,
}

impl Arm {
    const fn new(name: &'static str, retry: bool, shape: Shape) -> Self {
        Self {
            name,
            retry,
            shape,
            direct_ms: [0, 0],
            relay_ms: 0,
            lose: None,
            share: NEVER_REACHED,
            dials: 40,
            pace: Pace::AtOnce(1),
        }
    }
}

/// The arms, each Retry-on one beside its Retry-off twin.
fn arms() -> Vec<Arm> {
    let mut arms = Vec::new();
    for retry in [false, true] {
        // With Retry on, the flight that matters is the retried one; its twin
        // loses the only first flight it has, so both pay one loss timeout.
        let lose = Some(usize::from(retry));
        arms.extend([
            Arm::new("A direct only", retry, Shape::Direct),
            Arm::new("B relay only", retry, Shape::Relay),
            Arm {
                relay_ms: 50,
                ..Arm::new("C both, direct first", retry, Shape::Both)
            },
            Arm::new("D both, no delay set", retry, Shape::Both),
            Arm {
                direct_ms: [0, 150],
                relay_ms: 50,
                ..Arm::new("E both, direct first then relay first", retry, Shape::Both)
            },
            Arm {
                direct_ms: [100, 100],
                ..Arm::new("F both, relay first", retry, Shape::Both)
            },
            Arm {
                lose,
                pace: Pace::AtOnce(8),
                ..Arm::new("G direct only, one flight lost", retry, Shape::Direct)
            },
            Arm {
                relay_ms: 50,
                lose,
                pace: Pace::AtOnce(8),
                ..Arm::new("H both, one direct flight lost", retry, Shape::Both)
            },
            Arm {
                relay_ms: 50,
                dials: MOST_DIALS,
                pace: Pace::EveryMs(100),
                ..Arm::new("P slot probe: both, direct first", retry, Shape::Both)
            },
        ]);
    }
    for shape in [Shape::Direct, Shape::Both] {
        arms.push(Arm {
            relay_ms: 50,
            share: 1,
            dials: 10,
            ..Arm::new("R over its address's share", true, shape)
        });
    }
    arms
}

/// Counts the accept loop's two failed-handshake lines: an attempt nobody
/// finished ends as one of them.
#[derive(Clone, Default)]
struct Abandoned {
    deadline: Arc<AtomicUsize>,
    other: Arc<AtomicUsize>,
}

impl<S: tracing::Subscriber> Layer<S> for Abandoned {
    fn enabled(&self, meta: &tracing::Metadata<'_>, _: Context<'_, S>) -> bool {
        meta.target().starts_with("proxenos_ipc")
    }

    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        struct Message(String);
        impl tracing::field::Visit for Message {
            fn record_debug(&mut self, field: &tracing::field::Field, v: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{v:?}");
                }
            }
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        if message.0.contains("its deadline elapsed") {
            self.deadline.fetch_add(1, Ordering::Relaxed);
        } else if message.0.contains("mesh inbound handshake failed") {
            self.other.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Forwards `127.0.0.1:<its own port>` to `server`: one per dial, so the
/// server sees one address per dialer.
async fn direct_forwarder(server: SocketAddr, arm: Arm) -> SocketAddr {
    let front = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let back = Arc::new(UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap());
    back.connect(server).await.unwrap();
    let addr = front.local_addr().unwrap();
    let (queue, mut due) = mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
    let out = back.clone();
    tokio::spawn(async move {
        while let Some((at, datagram)) = due.recv().await {
            tokio::time::sleep_until(at).await;
            let _ = out.send(&datagram).await;
        }
    });
    tokio::spawn(async move {
        let (mut up, mut down) = (vec![0u8; 65_535], vec![0u8; 65_535]);
        let (mut client, mut answered, mut lost) = (None, 0usize, 0usize);
        loop {
            tokio::select! {
                // The dialer's side first: a flight's second datagram is
                // read before the answer to its first changes the delay.
                biased;
                got = front.recv_from(&mut up) => {
                    let Ok((n, from)) = got else { continue };
                    client = Some(from);
                    if arm.lose == Some(answered) && lost < FLIGHT {
                        lost += 1;
                        continue;
                    }
                    let at = Instant::now() + Duration::from_millis(arm.direct_ms[answered]);
                    let _ = queue.send((at, up[..n].to_vec()));
                }
                got = back.recv(&mut down) => {
                    let Ok(n) = got else { return };
                    answered = 1;
                    if let Some(client) = client {
                        let _ = front.send_to(&down[..n], client).await;
                    }
                }
            }
        }
    });
    addr
}

/// Forwards to the relay at `relay`, delaying what goes towards it.
pub(crate) async fn relay_forwarder(relay: SocketAddr, delay: Duration) -> SocketAddr {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let Ok(server) = TcpStream::connect(relay).await else {
                continue;
            };
            let _ = (client.set_nodelay(true), server.set_nodelay(true));
            let (mut from_client, mut to_client) = client.into_split();
            let (mut from_server, mut to_server) = server.into_split();
            let (queue, mut due) = mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65_535];
                while let Ok(n @ 1..) = from_client.read(&mut buf).await {
                    let _ = queue.send((Instant::now() + delay, buf[..n].to_vec()));
                }
            });
            tokio::spawn(async move {
                while let Some((at, bytes)) = due.recv().await {
                    tokio::time::sleep_until(at).await;
                    if to_server.write_all(&bytes).await.is_err() {
                        return;
                    }
                }
            });
            tokio::spawn(async move { tokio::io::copy(&mut from_server, &mut to_client).await });
        }
    });
    addr
}

pub(crate) async fn on_relay(t: &IrohTransport) {
    tokio::time::timeout(PATIENCE, async {
        while !t.home_relay_status().iter().any(|(_, up, _)| *up) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("rig: the endpoint registers on the relay");
}

struct Dialer {
    seat: Arc<IrohTransport>,
    direct: SocketAddr,
}

impl Dialer {
    async fn dial(
        &self,
        shape: Shape,
        relay_url: &str,
    ) -> (Duration, Result<Box<dyn MeshConn>, String>) {
        let (coordinator, alpn) = (id(COORD_SEED), proxenos_mesh::COORD_ALPN);
        let hints = [self.direct];
        let started = Instant::now();
        let dial = async {
            match shape {
                Shape::Direct => self.seat.dial(coordinator, &hints, alpn).await,
                Shape::Relay => {
                    self.seat
                        .dial_with_relay(coordinator, relay_url, &[], alpn)
                        .await
                }
                Shape::Both => {
                    self.seat
                        .dial_with_relay(coordinator, relay_url, &hints, alpn)
                        .await
                }
            }
        };
        let done = tokio::time::timeout(DIAL_BOUND, dial).await;
        let result = match done {
            Ok(dialed) => dialed.map_err(|e| e.to_string()),
            Err(_) => Err(format!("no answer in {DIAL_BOUND:?}")),
        };
        (started.elapsed(), result)
    }
}

/// What an arm keeps alive until its last abandoned attempt has ended.
struct Ran {
    rig: Rig,
    cap: SourceCap,
    seats: Vec<Arc<IrohTransport>>,
    results: Vec<(Duration, Option<String>)>,
    /// How long the rig took to set up, then the dials.
    spent: (Duration, Duration),
}

async fn dial_all(arm: Arm) -> Ran {
    let started = Instant::now();
    let mut rig = Rig::start().await;
    let mut members = vec![
        (id(COORD_SEED), COORD_DEV.to_string()),
        (id(MEMBER_SEED), MEMBER_DEV.to_string()),
    ];
    members.extend((0..MOST_DIALS).map(|i| {
        let seed = DIALER_SEED + i;
        (
            id(seed),
            format!("00000000-0000-4000-8000-0000000000{seed:02x}"),
        )
    }));
    let members: Vec<([u8; 32], &str)> = members.iter().map(|(i, d)| (*i, d.as_str())).collect();
    let _ = rig.registry.seed_boot_slot(
        &rig.root.root_public_sec1(),
        &crate::snapshot_bytes(&rig.root, 2, &members, &[]),
        proxenos_agora::boot::now_unix(),
    );
    assert_eq!(rig.slot_epoch(), 2, "rig: the dialers are members");
    let cap = SourceCap::new(if arm.retry { arm.share } else { 0 });
    let posture = Posture {
        relay: true,
        discovery: false,
    };
    let coordinator = rig.coordinator_capped(posture, cap.clone()).await;
    on_relay(&coordinator).await;
    let direct = coordinator.bound_sockets();
    let direct = *direct.iter().find(|a| a.is_ipv4()).unwrap();
    let relay = rig.server.http_addr().unwrap();
    let relay = relay_forwarder(relay, Duration::from_millis(arm.relay_ms)).await;
    let relay_url: Arc<str> = format!("http://{relay}").into();

    let mut dialers = Vec::new();
    for i in 0..arm.dials {
        let relay_mode = match arm.shape {
            Shape::Direct => relay_mode(None, None),
            _ => relay_mode(Some(&relay_url), Some(&rig.token)),
        };
        let seat = IrohTransport::bind(
            secret(DIALER_SEED + i),
            vec![proxenos_mesh::PRESENCE_ALPN.to_vec()],
            relay_mode,
            proxenos_ipc::AdmissionHook::with_view(Arc::new(proxenos_agora::door::AdmitAny)),
            true,
            None,
        )
        .await
        .expect("rig: a dialer binds")
        .0;
        dialers.push(Dialer {
            seat: Arc::new(seat),
            direct: direct_forwarder(direct, arm).await,
        });
    }
    let seats = dialers.iter().map(|d| d.seat.clone()).collect();
    if arm.shape != Shape::Direct {
        for dialer in &dialers {
            on_relay(&dialer.seat).await;
        }
    }
    // Over-share arms: one connection from the address holds its whole share.
    let holder = rig
        .seat(MEMBER_SEED, SeatHook::Any, Posture::default())
        .await;
    let _held = match arm.share {
        1 => Some(
            holder
                .dial(id(COORD_SEED), &[direct], proxenos_mesh::COORD_ALPN)
                .await
                .expect("rig: the holder takes the share"),
        ),
        _ => None,
    };

    let permits = match arm.pace {
        Pace::AtOnce(n) => n,
        Pace::EveryMs(_) => usize::from(MOST_DIALS),
    };
    let permits = Arc::new(tokio::sync::Semaphore::new(permits));
    let mut running = Vec::new();
    let set_up = Instant::now();
    for dialer in dialers {
        let permit = permits.clone().acquire_owned().await.unwrap();
        let relay_url = relay_url.clone();
        running.push(tokio::spawn(async move {
            let (took, result) = dialer.dial(arm.shape, &relay_url).await;
            drop(permit);
            let failed = match result {
                Ok(conn) => {
                    conn.close(0, b"");
                    None
                }
                Err(e) => Some(e),
            };
            (took, failed)
        }));
        if let Pace::EveryMs(ms) = arm.pace {
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
    }
    let mut results = Vec::new();
    for dial in running {
        results.push(dial.await.unwrap());
    }
    Ran {
        rig,
        cap,
        seats,
        results,
        spent: (set_up - started, set_up.elapsed()),
    }
}

fn run(arm: Arm, turn: &Mutex<()>) -> String {
    let abandoned = Abandoned::default();
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(abandoned.clone()));
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let ran = {
        let _turn = turn.lock().unwrap();
        rt.block_on(dial_all(arm))
    };
    rt.block_on(async { tokio::time::sleep(LAST_ATTEMPT_ENDS).await });
    let left = (
        abandoned.deadline.load(Ordering::Relaxed),
        abandoned.other.load(Ordering::Relaxed),
    );
    let mut took: Vec<Duration> = Vec::new();
    let mut errors: BTreeMap<&str, (usize, Duration)> = BTreeMap::new();
    for (t, failed) in &ran.results {
        match failed {
            None => took.push(*t),
            Some(e) => {
                let e = errors.entry(e).or_default();
                *e = (e.0 + 1, e.1.max(*t));
            }
        }
    }
    took.sort();
    let at = |p: f64| {
        took.get(((took.len() as f64 - 1.0) * p).ceil() as usize)
            .map_or("-".to_string(), |d| format!("{:.1}", d.as_secs_f64() * 1e3))
    };
    let slow = ran.results.iter().filter(|(t, _)| t.as_secs() >= 1);
    let slow = (
        slow.count(),
        ran.results.iter().position(|(t, _)| t.as_secs() >= 1),
    );
    let row = format!(
        "DOORSLOTS|{}|{:?}|retry {}|ok {}/{}|ms p50 {} p95 {} max {}|dials over 1 s (count, first) {:?}|retried {} refused {}|left: deadline {} other {}|errors (count, slowest) {:?}|set up {:.1?}, dials {:.1?}",
        arm.name,
        arm.shape,
        if arm.retry { "on" } else { "off" },
        took.len(),
        ran.results.len(),
        at(0.5),
        at(0.95),
        at(1.0),
        slow,
        ran.cap.retried(),
        ran.cap.refused(),
        left.0,
        left.1,
        errors,
        ran.spent.0,
        ran.spent.1
    );
    rt.block_on(async {
        for seat in &ran.seats {
            let _ = tokio::time::timeout(Duration::from_millis(50), seat.close()).await;
        }
        ran.rig.stop().await;
    });
    row
}

#[test]
#[ignore = "owed t13/109 and t9/43 measurement, run on demand"]
fn a_retried_dial_by_relay_and_directly_at_once() {
    let turn = Mutex::new(());
    // For a smoke run of the rig; its rows are no measurement.
    let at_most: u8 = std::env::var("DOOR_SLOTS_DIALS").map_or(MOST_DIALS, |n| {
        n.parse().expect("DOOR_SLOTS_DIALS: 1 to 80")
    });
    std::thread::scope(|s| {
        let running: Vec<_> = arms()
            .into_iter()
            .map(|mut arm| {
                arm.dials = arm.dials.min(at_most);
                let turn = &turn;
                s.spawn(move || run(arm, turn))
            })
            .collect();
        for arm in running {
            println!("{}", arm.join().unwrap());
        }
    });
}
