// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The snapshot door's FIRST RUN: the 2a/2b matrix (join-ceremony plan 2,
//! the operator's Q2 rulings). Observation, not pins: every leg is
//! `#[ignore]`d, prints `R2RUN|leg|form|what|observed` rows, and asserts only
//! the rig's own controls. Run on demand:
//!
//! ```text
//! cargo nextest run -p proxenos-agora --test coord door_run:: --run-ignored only --no-capture
//! ```
//!
//! Loopback only (a loopback relay and loopback endpoints), except the
//! discovery legs: their mDNS is link-local multicast on this machine's LAN,
//! under a per-process test service name, never the production one.

use std::sync::Arc;
use std::time::{Duration, Instant};

use proxenos_ipc::{IrohTransport, MeshConn, MeshTransport};

use crate::PATIENCE;
use crate::door::*;

fn row(leg: &str, form: Form, what: &str, observed: impl std::fmt::Display) {
    println!("R2RUN|{leg}|{}|{what}|{observed}", form.label());
}

const FORMS: [Form; 2] = [Form::CoordinatorKey, Form::OwnKey];

/// What `seat` holds for `peer` in its transport (addresses, by usage).
async fn remote_addrs(seat: &IrohTransport, peer: [u8; 32]) -> String {
    let id = iroh::EndpointId::from_bytes(&peer).unwrap();
    match seat.endpoint().remote_info(id).await {
        Some(info) => format!("{:?}", info.addrs().collect::<Vec<_>>()),
        None => "none".to_string(),
    }
}

/// A coordinator dial for COORD and a fetch; Ok(epoch) or the failure text.
async fn coord_fetch(
    rig: &Rig,
    seat: &IrohTransport,
    hints: &[std::net::SocketAddr],
    via_relay: bool,
) -> Result<u64, String> {
    if via_relay {
        let conn: Arc<dyn MeshConn> = Arc::from(
            tokio::time::timeout(
                PATIENCE,
                seat.dial_with_relay(id(COORD_SEED), &rig.url, hints, proxenos_mesh::COORD_ALPN),
            )
            .await
            .map_err(|_| "dial timed out".to_string())?
            .map_err(|e| format!("dial: {e}"))?,
        );
        let resp = try_request(&conn, crate::fetch(&rig.root.root_public_sec1(), 0)).await;
        conn.close(0, b"");
        return match resp?.body {
            Some(proxenos_mesh::coord::coord_response::Body::Newer(n)) => {
                Ok(snapshot_epoch(&n.snapshot))
            }
            other => Err(format!("{other:?}")),
        };
    }
    tokio::time::timeout(
        PATIENCE,
        member_fetch_epoch(seat, hints, &rig.root.root_public_sec1()),
    )
    .await
    .map_err(|_| "timed out".to_string())?
}

fn tally(results: &[Result<u64, String>]) -> String {
    let ok = results.iter().filter(|r| r.is_ok()).count();
    let mut errs: Vec<&String> = results.iter().filter_map(|r| r.as_ref().err()).collect();
    errs.sort();
    errs.dedup();
    format!("{ok}/{} ok; distinct errors: {errs:?}", results.len())
}

/// Legs 1-3: the coordinator's service while the door is up; a submission
/// from a FRESH short-lived join endpoint (mitigation b) and from the seat's
/// REUSED ordinary endpoint; then where that seat's next coordinator dial
/// goes. Direct paths, no relay, no discovery.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "R2 first run: observation, run on demand"]
async fn leg_fresh_and_reused_seat_endpoints() {
    for form in FORMS {
        for reused in [false, true] {
            let mut rig = Rig::start().await;
            let coord = rig.coordinator(Posture::default()).await;
            let coord_hints = coord.bound_sockets();
            let member = rig
                .seat(
                    MEMBER_SEED,
                    SeatHook::Set(rig.set(&rig.snap1)),
                    Posture::default(),
                )
                .await;
            let before = coord_fetch(&rig, &member, &coord_hints, false).await;
            let (door_t, _door) = rig.door(form, Posture::default(), bounds()).await;
            let door_hints = door_t.bound_sockets();
            let during = coord_fetch(&rig, &member, &coord_hints, false).await;
            let leg = if reused {
                "reused-seat-endpoint"
            } else {
                "fresh-join-endpoint"
            };
            row(
                leg,
                form,
                "member fetch before/with door up",
                format!("{before:?} / {during:?}"),
            );
            assert_eq!(before, Ok(1), "control: the coordinator serves");

            let snap2 = rig.snap2();
            let body = encode_request(&rig.token, &snap2);
            // The joiner's ordinary hook: over the snapshot it just verified.
            // Under 2b it must also admit the door's own id (no snapshot
            // names it), or a reused endpoint cannot reach the door at all.
            let ordinary = || match form {
                Form::CoordinatorKey => SeatHook::Set(rig.set(&snap2)),
                Form::OwnKey => SeatHook::SetAnd(rig.set(&snap2), id(DOOR_SEED)),
            };
            let joiner_ordinary = rig.seat(JOINER_SEED, ordinary(), Posture::default()).await;
            let reply = if reused {
                submit(&joiner_ordinary, door_t.local_id(), &door_hints, &body).await
            } else {
                // A separate, short-lived join endpoint under the joiner's key.
                // 2a keeps the ordinary hook (the coordinator is a member); 2b
                // must admit the door's own id, which no snapshot names.
                let join = rig.seat(JOINER_SEED, ordinary(), Posture::default()).await;
                let r = submit(&join, door_t.local_id(), &door_hints, &body).await;
                join.endpoint().close().await;
                r
            };
            row(leg, form, "submission", format!("{reply:?}"));
            row(leg, form, "slot epoch after", rig.slot_epoch());
            row(
                leg,
                form,
                "joiner endpoint's record of the coordinator id after the door",
                remote_addrs(&joiner_ordinary, id(COORD_SEED)).await,
            );
            let with_hints = coord_fetch(&rig, &joiner_ordinary, &coord_hints, false).await;
            row(
                leg,
                form,
                "joiner -> coordinator (coordinator hints)",
                format!("{with_hints:?}"),
            );
            let no_hints = coord_fetch(&rig, &joiner_ordinary, &[], false).await;
            row(
                leg,
                form,
                "joiner -> coordinator (no hints)",
                format!("{no_hints:?}"),
            );
            let ten: Vec<_> = {
                let mut v = Vec::new();
                for _ in 0..10 {
                    v.push(coord_fetch(&rig, &joiner_ordinary, &coord_hints, false).await);
                }
                v
            };
            row(
                leg,
                form,
                "joiner -> coordinator x10 (coordinator hints)",
                tally(&ten),
            );
            if ten.iter().all(Result::is_err) {
                // Does the seat's endpoint recover by itself, and when?
                let started = Instant::now();
                let mut recovered = None;
                while started.elapsed() < Duration::from_secs(90) {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    if coord_fetch(&rig, &joiner_ordinary, &coord_hints, false)
                        .await
                        .is_ok()
                    {
                        recovered = Some(started.elapsed());
                        break;
                    }
                }
                row(
                    leg,
                    form,
                    "recovery (probe every 5 s, up to 90 s)",
                    format!(
                        "{recovered:?}; record now {}",
                        remote_addrs(&joiner_ordinary, id(COORD_SEED)).await
                    ),
                );
            }
            rig.stop().await;
        }
    }
}

/// Leg 4: both protocol names from one seat endpoint, in sequence and at
/// once (for 2a, two connections to ONE endpoint id at two sockets).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "R2 first run: observation, run on demand"]
async fn leg_both_alpns_in_sequence_and_at_once() {
    for form in FORMS {
        let mut rig = Rig::start().await;
        let coord = rig.coordinator(Posture::default()).await;
        let coord_hints = coord.bound_sockets();
        let (door_t, _door) = rig.door(form, Posture::default(), bounds()).await;
        let door_hints = door_t.bound_sockets();
        let hook = match form {
            Form::CoordinatorKey => SeatHook::Set(rig.set(&rig.snap1)),
            Form::OwnKey => SeatHook::Any,
        };
        let member = rig.seat(MEMBER_SEED, hook, Posture::default()).await;
        let current = encode_request(&rig.token, &rig.snap1);

        let mut seq_door = Vec::new();
        let mut seq_coord = Vec::new();
        for _ in 0..10 {
            seq_door.push(submit(&member, door_t.local_id(), &door_hints, &current).await);
            seq_coord.push(coord_fetch(&rig, &member, &coord_hints, false).await);
        }
        let door_ok = seq_door
            .iter()
            .filter(|r| **r == Reply::AlreadyCurrent)
            .count();
        row(
            "both-alpns",
            form,
            "sequence x10: door answers",
            format!(
                "{door_ok}/10 {:?}",
                seq_door.iter().find(|r| **r != Reply::AlreadyCurrent)
            ),
        );
        row(
            "both-alpns",
            form,
            "sequence x10: coordinator",
            tally(&seq_coord),
        );

        let mut at_once_door = Vec::new();
        let mut at_once_coord = Vec::new();
        for _ in 0..10 {
            let (d, c) = tokio::join!(
                submit(&member, door_t.local_id(), &door_hints, &current),
                coord_fetch(&rig, &member, &coord_hints, false)
            );
            at_once_door.push(d);
            at_once_coord.push(c);
        }
        let door_ok = at_once_door
            .iter()
            .filter(|r| **r == Reply::AlreadyCurrent)
            .count();
        row(
            "both-alpns",
            form,
            "at once x10: door answers",
            format!(
                "{door_ok}/10 {:?}",
                at_once_door.iter().find(|r| **r != Reply::AlreadyCurrent)
            ),
        );
        row(
            "both-alpns",
            form,
            "at once x10: coordinator",
            tally(&at_once_coord),
        );

        // A held coordinator connection while the door is dialed: does it
        // keep serving?
        // On a FRESH member endpoint, so the legs above do not decide it.
        let hook = match form {
            Form::CoordinatorKey => SeatHook::Set(rig.set(&rig.snap1)),
            Form::OwnKey => SeatHook::Any,
        };
        let member = rig.seat(MEMBER_SEED, hook, Posture::default()).await;
        let held: Arc<dyn MeshConn> = match member
            .dial(id(COORD_SEED), &coord_hints, proxenos_mesh::COORD_ALPN)
            .await
        {
            Ok(c) => Arc::from(c),
            Err(e) => {
                row(
                    "both-alpns",
                    form,
                    "held coordinator connection",
                    format!("dial failed: {e}"),
                );
                rig.stop().await;
                continue;
            }
        };
        let mut door_replies = Vec::new();
        for _ in 0..5 {
            door_replies.push(submit(&member, door_t.local_id(), &door_hints, &current).await);
        }
        row(
            "both-alpns",
            form,
            "5 door dials while a coordinator connection is held",
            format!("{door_replies:?}"),
        );
        let resp = try_request(&held, crate::fetch(&rig.root.root_public_sec1(), 0)).await;
        row(
            "both-alpns",
            form,
            "held coordinator connection after 5 door dials",
            match resp {
                Ok(r) => format!("served ({})", r.body.is_some()),
                Err(e) => e,
            },
        );
        row(
            "both-alpns",
            form,
            "member's record of the coordinator id",
            remote_addrs(&member, id(COORD_SEED)).await,
        );
        rig.stop().await;
    }
}

/// Leg 5: discovery on and off (mDNS under the rig's test name). With the
/// door announcing under the coordinator's id (2a), where does a hintless
/// coordinator dial land? Then the mitigation: the door discovery-off.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "R2 first run: observation, run on demand"]
async fn leg_discovery_on_and_off() {
    for form in FORMS {
        for door_discovery in [true, false] {
            let mut rig = Rig::start().await;
            let on = Posture {
                relay: false,
                discovery: true,
            };
            let _coord = rig.coordinator(on).await;
            let door_posture = Posture {
                relay: false,
                discovery: door_discovery,
            };
            let (door_t, _door) = rig.door(form, door_posture, bounds()).await;
            let hook = match form {
                Form::CoordinatorKey => SeatHook::Set(rig.set(&rig.snap1)),
                Form::OwnKey => SeatHook::Any,
            };
            let member = rig.seat(MEMBER_SEED, hook, on).await;
            let leg = if door_discovery {
                "discovery-door-on"
            } else {
                "discovery-door-off"
            };
            // Give mDNS a moment to announce.
            tokio::time::sleep(Duration::from_secs(3)).await;
            let mut coord = Vec::new();
            for _ in 0..10 {
                coord.push(coord_fetch(&rig, &member, &[], false).await);
            }
            row(leg, form, "hintless coordinator dial x10", tally(&coord));
            let current = encode_request(&rig.token, &rig.snap1);
            let hintless_door = submit(&member, door_t.local_id(), &[], &current).await;
            row(
                leg,
                form,
                "hintless door submission",
                format!("{hintless_door:?}"),
            );
            row(
                leg,
                form,
                "member's record of the coordinator id",
                remote_addrs(&member, id(COORD_SEED)).await,
            );
            rig.stop().await;
        }
    }
}

async fn relay_status(t: &IrohTransport) -> String {
    format!("{:?}", t.home_relay_status())
}

async fn await_relay(t: &IrohTransport) -> bool {
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        if t.home_relay_status().iter().any(|(_, c, _)| *c) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// Leg 6: relay registration. The coordinator rides the local relay
/// (self-admitted). Does a door registering on the same relay replace the
/// coordinator's relay connection (2a: the same id)? Then the mitigation:
/// the door relay-off. A member reaches the coordinator by relay only.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "R2 first run: observation, run on demand"]
async fn leg_relay_registration() {
    for form in FORMS {
        for door_relay in [true, false] {
            let mut rig = Rig::start().await;
            let relayed = Posture {
                relay: true,
                discovery: false,
            };
            let coord = rig.coordinator(relayed).await;
            assert!(
                await_relay(&coord).await,
                "control: the coordinator reaches the relay"
            );
            let member = rig
                .seat(MEMBER_SEED, SeatHook::Set(rig.set(&rig.snap1)), relayed)
                .await;
            assert!(
                await_relay(&member).await,
                "control: the member reaches the relay"
            );
            let leg = if door_relay {
                "relay-door-on"
            } else {
                "relay-door-off"
            };
            let before = coord_fetch(&rig, &member, &[], true).await;
            row(
                leg,
                form,
                "member -> coordinator by relay, before door",
                format!("{before:?}"),
            );

            let door_posture = Posture {
                relay: door_relay,
                discovery: false,
            };
            let (door_t, _door) = rig.door(form, door_posture, bounds()).await;
            if door_relay {
                let connected = await_relay(&door_t).await;
                row(
                    leg,
                    form,
                    "door's relay registration",
                    format!("connected={connected} {}", relay_status(&door_t).await),
                );
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            row(
                leg,
                form,
                "coordinator's relay status with door up",
                relay_status(&coord).await,
            );
            let mut by_relay = Vec::new();
            for _ in 0..10 {
                by_relay.push(coord_fetch(&rig, &member, &[], true).await);
            }
            row(
                leg,
                form,
                "member -> coordinator by relay x10, door up",
                tally(&by_relay),
            );

            // A joiner submitting by relay only (its own relay is refused
            // before install: it is not a member yet).
            let snap2 = rig.snap2();
            let join_hook = match form {
                Form::CoordinatorKey => SeatHook::Set(rig.set(&snap2)),
                Form::OwnKey => SeatHook::Any,
            };
            let join = rig.seat(JOINER_SEED, join_hook, Posture::default()).await;
            let reply = submit(
                &join,
                door_t.local_id(),
                &door_t.bound_sockets(),
                &encode_request(&rig.token, &snap2),
            )
            .await;
            row(leg, form, "joiner direct submission", format!("{reply:?}"));
            rig.stop().await;
        }
    }
}

/// Leg 7: a submission (and its retry) while the daemon already holds an
/// endpoint under the joining key, riding the relay and refused there until
/// the install. The join endpoint relay-off (mitigation) and relay-on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "R2 first run: observation, run on demand"]
async fn leg_retry_while_the_daemon_holds_the_key() {
    for form in FORMS {
        for join_relay in [false, true] {
            let mut rig = Rig::start().await;
            let relayed = Posture {
                relay: true,
                discovery: false,
            };
            let coord = rig.coordinator(relayed).await;
            assert!(await_relay(&coord).await);
            let (door_t, _door) = rig.door(form, Posture::default(), bounds()).await;
            let snap2 = rig.snap2();
            let daemon = rig
                .seat(JOINER_SEED, SeatHook::Set(rig.set(&snap2)), relayed)
                .await;
            tokio::time::sleep(Duration::from_secs(1)).await;
            let leg = if join_relay {
                "daemon-holds-key/join-relay-on"
            } else {
                "daemon-holds-key/join-relay-off"
            };
            row(
                leg,
                form,
                "daemon relay before install",
                relay_status(&daemon).await,
            );
            let hook = match form {
                Form::CoordinatorKey => SeatHook::Set(rig.set(&snap2)),
                Form::OwnKey => SeatHook::Any,
            };
            let join = rig
                .seat(
                    JOINER_SEED,
                    hook,
                    Posture {
                        relay: join_relay,
                        discovery: false,
                    },
                )
                .await;
            let body = encode_request(&rig.token, &snap2);
            let first = submit(&join, door_t.local_id(), &door_t.bound_sockets(), &body).await;
            let retry = submit(&join, door_t.local_id(), &door_t.bound_sockets(), &body).await;
            row(
                leg,
                form,
                "submission / retry",
                format!("{first:?} / {retry:?}"),
            );
            if join_relay {
                // Now a member, the join endpoint registers too, under the
                // same key as the daemon's.
                let joined = await_relay(&join).await;
                tokio::time::sleep(Duration::from_secs(1)).await;
                row(
                    leg,
                    form,
                    "join endpoint's own relay registration",
                    format!("connected={joined} {}", relay_status(&join).await),
                );
                let daemon_fetch = coord_fetch(&rig, &daemon, &[], true).await;
                row(
                    leg,
                    form,
                    "daemon -> coordinator by relay (both up)",
                    format!("{daemon_fetch:?}"),
                );
                row(
                    leg,
                    form,
                    "daemon relay status (both up)",
                    relay_status(&daemon).await,
                );
            }
            let started = Instant::now();
            let admitted = await_relay(&daemon).await;
            row(
                leg,
                form,
                "daemon relay after install",
                format!(
                    "connected={admitted} after {:?}; join endpoint {}",
                    started.elapsed(),
                    relay_status(&join).await
                ),
            );
            let fetched = coord_fetch(&rig, &daemon, &[], true).await;
            row(
                leg,
                form,
                "daemon -> coordinator by relay",
                format!("{fetched:?}"),
            );
            join.endpoint().close().await;
            drop(join);
            tokio::time::sleep(Duration::from_secs(1)).await;
            row(
                leg,
                form,
                "daemon relay after the join endpoint closed",
                relay_status(&daemon).await,
            );
            let started = Instant::now();
            let mut after = coord_fetch(&rig, &daemon, &[], true).await;
            while after.is_err() && started.elapsed() < Duration::from_secs(60) {
                tokio::time::sleep(Duration::from_secs(5)).await;
                after = coord_fetch(&rig, &daemon, &[], true).await;
            }
            row(
                leg,
                form,
                "daemon -> coordinator by relay after the join endpoint closed (retry 5 s, 60 s)",
                format!("{after:?} after {:?}", started.elapsed()),
            );
            rig.stop().await;
        }
    }
}

/// P1 item 6, read now: does the transport (or anything else) write a door
/// client's address or id to the relay's journal under its shipped filter?
/// The production subscriber at its DEFAULT filter captures a run with the
/// relay, its coordinator and the door (both forms) taking refusals, an
/// "already current" and an install. Prints what it found; the controls are
/// the relay's own startup line and the in-process count of door decisions.
#[tokio::test(flavor = "current_thread")]
#[ignore = "R2 first run: observation, run on demand"]
async fn leg_journal_under_the_relay_filter() {
    let captured = crate::Captured::default();
    let _guard = captured.install();
    for form in FORMS {
        let mut rig = Rig::start().await;
        let _coord = rig.coordinator(Posture::default()).await;
        let (door_t, door) = rig.door(form, Posture::default(), bounds()).await;
        let hints = door_t.bound_sockets();
        let joiner = rig
            .seat(JOINER_SEED, SeatHook::Any, Posture::default())
            .await;
        let member = rig
            .seat(MEMBER_SEED, SeatHook::Any, Posture::default())
            .await;
        let token = rig.token.clone();
        let snap2 = rig.snap2();
        for body in [
            vec![0u8; bounds().request_cap + 1],
            encode_request("x", &snap2),
            encode_request(&token, b"junk"),
        ] {
            let _ = submit(&joiner, door_t.local_id(), &hints, &body).await;
        }
        let _ = submit(
            &member,
            door_t.local_id(),
            &hints,
            &encode_request(&token, &rig.snap1),
        )
        .await;
        let _ = submit(
            &joiner,
            door_t.local_id(),
            &hints,
            &encode_request(&token, &snap2),
        )
        .await;
        // A silent connection held to the deadline is not run here (10 s).
        let c = door.counters();
        row(
            "journal",
            form,
            "door decisions in the capture window",
            format!(
                "refused {} current {} installed {}",
                c.refused_total(),
                c.already_current(),
                c.installed()
            ),
        );
        rig.stop().await;
    }
    let lines = crate::relay_journal(&captured);
    assert!(
        lines.iter().any(|l| l.contains("plain-HTTP relay")),
        "control: the capture sees the relay's own lines"
    );
    let (joiner, member, door_id) = (id(JOINER_SEED), id(MEMBER_SEED), id(DOOR_SEED));
    let forbidden = crate::client_values(&[&joiner, &member, &door_id]);
    let mut hits = Vec::new();
    for line in &lines {
        for value in &forbidden {
            if line.contains(value.as_str()) {
                hits.push(format!("{value}: {line}"));
            }
        }
    }
    println!("R2RUN|journal|both|journal lines captured|{}", lines.len());
    println!("R2RUN|journal|both|lines naming a client address or id|{hits:?}");
    for line in &lines {
        println!("R2RUN|journal|both|line|{line}");
    }
}

/// The rebuild under both forms: the door's endpoint closed and rebound
/// (`IrohTransport::rebind`, a new port: the transport has no fixed bind)
/// while a submission is in flight; the coordinator's service across it; a
/// fresh join endpoint submitting to the new generation.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "R2 first run: observation, run on demand"]
async fn leg_rebuild_under_both_forms() {
    for form in FORMS {
        let mut rig = Rig::start().await;
        let coord = rig.coordinator(Posture::default()).await;
        let coord_hints = coord.bound_sockets();
        let member = rig
            .seat(
                MEMBER_SEED,
                SeatHook::Set(rig.set(&rig.snap1)),
                Posture::default(),
            )
            .await;
        let (door_t, door) = rig.door(form, Posture::default(), bounds()).await;
        let old_hints = door_t.bound_sockets();
        let snap2 = rig.snap2();
        let join_hook = || match form {
            Form::CoordinatorKey => SeatHook::Set(rig.set(&snap2)),
            Form::OwnKey => SeatHook::SetAnd(rig.set(&snap2), id(DOOR_SEED)),
        };
        // A submission in flight: dialed, nothing sent yet.
        let joiner = rig.seat(JOINER_SEED, join_hook(), Posture::default()).await;
        let inflight: Arc<dyn MeshConn> = Arc::from(
            joiner
                .dial(door_t.local_id(), &old_hints, proxenos_mesh::SUBMIT_ALPN)
                .await
                .expect("in-flight dial"),
        );
        assert!(wait_permits(&door, bounds().max_conns - 1).await);
        let started = Instant::now();
        door_t
            .rebind(iroh::RelayMode::Disabled)
            .await
            .expect("rebind");
        let took = started.elapsed();
        let cause = tokio::time::timeout(PATIENCE, inflight.closed()).await;
        row("rebuild", form, "rebind took", format!("{took:?}"));
        row(
            "rebuild",
            form,
            "the in-flight submission's close",
            format!("{cause:?}"),
        );
        row(
            "rebuild",
            form,
            "door permits after the rebind",
            format!("{} of {}", door.available_permits(), bounds().max_conns),
        );
        let new_hints = door_t.bound_sockets();
        row(
            "rebuild",
            form,
            "door address old -> new",
            format!("{old_hints:?} -> {new_hints:?}"),
        );
        let fetched = coord_fetch(&rig, &member, &coord_hints, false).await;
        row(
            "rebuild",
            form,
            "member -> coordinator after the rebind",
            format!("{fetched:?}"),
        );
        let fresh = rig.seat(JOINER_SEED, join_hook(), Posture::default()).await;
        let body = encode_request(&rig.token, &snap2);
        let at_old = submit(&fresh, door_t.local_id(), &old_hints, &body).await;
        row(
            "rebuild",
            form,
            "fresh join endpoint -> OLD address",
            format!("{at_old:?}"),
        );
        let fresh2 = rig.seat(JOINER_SEED, join_hook(), Posture::default()).await;
        let at_new = submit(&fresh2, door_t.local_id(), &new_hints, &body).await;
        row(
            "rebuild",
            form,
            "fresh join endpoint -> NEW address",
            format!("{at_new:?}"),
        );
        let after = coord_fetch(&rig, &fresh2, &coord_hints, false).await;
        row(
            "rebuild",
            form,
            "that endpoint -> coordinator after",
            format!("{after:?}"),
        );
        rig.stop().await;
    }
}

/// The relay SERVER's own client table after a refused client (read in the
/// plan as "authorizes before it registers"): a non-member seat with a valid
/// voucher, and one with none, are refused at the relay; the server's
/// `Clients::disconnect(id, None)` reports whether any entry exists for each,
/// against an admitted member's (the control).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "R2 first run: observation, run on demand"]
async fn leg_relay_client_table_after_a_refusal() {
    let rig = Rig::start().await;
    let relayed = Posture {
        relay: true,
        discovery: false,
    };
    let member = rig
        .seat(MEMBER_SEED, SeatHook::Set(rig.set(&rig.snap1)), relayed)
        .await;
    assert!(
        await_relay(&member).await,
        "control: the member is admitted"
    );
    let refused = rig.seat(JOINER_SEED, SeatHook::Any, relayed).await;
    // Wait for the relay's typed refusal to reach the seat, so the probe
    // below follows a refusal that happened.
    let start = Instant::now();
    let mut status = relay_status(&refused).await;
    while !status.contains("unauthorized") && start.elapsed() < PATIENCE {
        tokio::time::sleep(Duration::from_millis(100)).await;
        status = relay_status(&refused).await;
    }
    let clients = rig.server.relay_service().expect("relay service").clients();
    let probe =
        |seed: u8| clients.disconnect(iroh::EndpointId::from_bytes(&id(seed)).unwrap(), None);
    println!("R2RUN|relay-table|n/a|refused non-member (valid voucher) status|{status}");
    println!(
        "R2RUN|relay-table|n/a|entry for the refused non-member|{}",
        probe(JOINER_SEED)
    );
    println!(
        "R2RUN|relay-table|n/a|entry for the admitted member (control)|{}",
        probe(MEMBER_SEED)
    );
    rig.stop().await;
}

// ---- R2b: the per-source cap's household case and a re-dial (for the default's proposal) --

fn household_member(i: u8) -> ([u8; 32], String) {
    (
        id(0x30 + i),
        format!("00000000-0000-4000-8000-0000000000{:02x}", 0x30 + i),
    )
}

/// The household case end to end, with ONE cap that the test passes to both
/// the coordinator and the door on purpose (this measurement's setup; the
/// relay gives each endpoint its own count), share 2, every machine on one
/// address (127.0.0.1). Three seats already in the mesh connect to the
/// coordinator; then a new machine joins through the door from the same
/// address. Once with the seats connecting as a seat configured with the
/// relay URL and no direct hints does, once with direct hints. Then F: a
/// seat whose relayed connection has had time to learn a direct path closes
/// it and dials again by relay URL alone. Observation, not pins.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "R2b cap measurement, run on demand"]
async fn household_then_a_join_from_the_same_address_and_a_redial() {
    for (arm, relayed_seats) in [("relayed seats", true), ("direct-hint seats", false)] {
        let mut rig = Rig::start().await;
        let relayed = Posture {
            relay: true,
            discovery: false,
        };
        let cap = proxenos_ipc::SourceCap::new(2);
        let coord = rig.coordinator_capped(relayed, cap.clone()).await;
        let dir = tempfile::tempdir().unwrap();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let door = wired_door(&rig, dir.path(), cap.clone(), &shutdown).await;
        // The household's three seats are members at epoch 2 (seeded as the
        // operator's boot file would be); the joiner is not.
        let seats: Vec<([u8; 32], String)> = (1..=3).map(household_member).collect();
        let mut members: Vec<([u8; 32], &str)> = vec![(id(COORD_SEED), COORD_DEV)];
        members.extend(seats.iter().map(|(i, d)| (*i, d.as_str())));
        let epoch2 = crate::snapshot_bytes(&rig.root, 2, &members, &[]);
        rig.registry.seed_boot_slot(
            &rig.root.root_public_sec1(),
            &epoch2,
            proxenos_agora::boot::now_unix(),
        );
        let mut held = Vec::new();
        for i in 1..=3u8 {
            let seat = rig.seat(0x30 + i, SeatHook::Any, relayed).await;
            let conn = if relayed_seats {
                seat.dial_with_relay(id(COORD_SEED), &rig.url, &[], proxenos_mesh::COORD_ALPN)
                    .await
            } else {
                seat.dial_with_relay(
                    id(COORD_SEED),
                    &rig.url,
                    &coord.bound_sockets(),
                    proxenos_mesh::COORD_ALPN,
                )
                .await
            };
            println!(
                "R2BCAP|{arm}|seat {i} to the coordinator|{}; path {:?}",
                if conn.is_ok() { "connected" } else { "refused" },
                conn.as_ref().map(|c| c.path().path_kind).ok()
            );
            held.push((seat, conn));
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        println!(
            "R2BCAP|{arm}|after 5 s: sources live / retried / refused|{} / {} / {}",
            cap.live_sources(),
            cap.retried(),
            cap.refused()
        );
        // The joiner, from the same address, through the door.
        let mut with_joiner = members.clone();
        with_joiner.push((id(JOINER_SEED), JOINER_DEV));
        let epoch3 = crate::snapshot_bytes(&rig.root, 3, &with_joiner, &[]);
        let joiner = rig
            .seat(JOINER_SEED, SeatHook::Any, Posture::default())
            .await;
        let reply = submit(
            &joiner,
            door.transport.local_id(),
            &door.transport.bound_sockets(),
            &encode_request(&rig.token, &epoch3),
        )
        .await;
        println!("R2BCAP|{arm}|the join through the door from the same address|{reply:?}");
        println!(
            "R2BCAP|{arm}|after the join: retried / refused|{} / {}",
            cap.retried(),
            cap.refused()
        );
        if relayed_seats {
            // F: seat 1's relayed connection has had 5 s or more; close it and
            // dial again by relay URL alone.
            let (seat, conn) = held.remove(0);
            if let Ok(conn) = conn {
                println!(
                    "R2BCAP|F|the first connection's path before the re-dial|{:?}",
                    conn.path().path_kind
                );
                conn.close(0, b"");
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
            let before = (cap.retried(), cap.refused(), cap.live_sources());
            let again = seat
                .dial_with_relay(id(COORD_SEED), &rig.url, &[], proxenos_mesh::COORD_ALPN)
                .await;
            tokio::time::sleep(Duration::from_secs(1)).await;
            println!(
                "R2BCAP|F|re-dial by relay URL alone|{}; path {:?}; retried/refused/live before {:?} after {:?}",
                if again.is_ok() {
                    "connected"
                } else {
                    "refused"
                },
                again.as_ref().map(|c| c.path().path_kind).ok(),
                before,
                (cap.retried(), cap.refused(), cap.live_sources())
            );
        }
        drop(held);
        shutdown.cancel();
        let _ = door.task.await;
        rig.stop().await;
    }
}

/// The household's epoch-2 snapshot (the coordinator and three seats),
/// seeded as the operator's boot file would be.
fn seed_household(rig: &Rig) {
    let seats: Vec<([u8; 32], String)> = (1..=3).map(household_member).collect();
    let mut members: Vec<([u8; 32], &str)> = vec![(id(COORD_SEED), COORD_DEV)];
    members.extend(seats.iter().map(|(i, d)| (*i, d.as_str())));
    let epoch2 = crate::snapshot_bytes(&rig.root, 2, &members, &[]);
    let _ = rig.registry.seed_boot_slot(
        &rig.root.root_public_sec1(),
        &epoch2,
        proxenos_agora::boot::now_unix(),
    );
}

/// (b): what a seat over its address's share experiences, with a relay URL.
/// Share 1 on the coordinator; seat 1 holds it with a direct dial. Seat 2
/// dials by relay URL alone (relayed, uncounted), holds it 5 s, closes and
/// dials again (direct, as F found); seat 3 dials with the relay URL AND
/// the direct hint. Observation, not pins.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "R2b cap measurement, run on demand"]
async fn an_over_share_seat_with_a_relay_url() {
    let mut rig = Rig::start().await;
    let relayed = Posture {
        relay: true,
        discovery: false,
    };
    let cap = proxenos_ipc::SourceCap::new(1);
    let coord = rig.coordinator_capped(relayed, cap.clone()).await;
    seed_household(&rig);
    let hints = coord.bound_sockets();
    let s1 = rig.seat(0x31, SeatHook::Any, relayed).await;
    let h1 = s1
        .dial_with_relay(id(COORD_SEED), &rig.url, &hints, proxenos_mesh::COORD_ALPN)
        .await;
    println!(
        "R2BCAP|b|seat 1 direct (holds the share)|{}; path {:?}; live {}",
        if h1.is_ok() { "connected" } else { "refused" },
        h1.as_ref().map(|c| c.path().path_kind).ok(),
        cap.live_sources()
    );
    let s2 = rig.seat(0x32, SeatHook::Any, relayed).await;
    let first = s2
        .dial_with_relay(id(COORD_SEED), &rig.url, &[], proxenos_mesh::COORD_ALPN)
        .await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    println!(
        "R2BCAP|b|seat 2 by relay URL alone, after 5 s|{}; path {:?}",
        if first.is_ok() {
            "connected"
        } else {
            "refused"
        },
        first.as_ref().map(|c| c.path().path_kind).ok()
    );
    if let Ok(c) = first {
        c.close(0, b"");
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = (cap.retried(), cap.refused());
    let started = Instant::now();
    let again = tokio::time::timeout(
        Duration::from_secs(30),
        s2.dial_with_relay(id(COORD_SEED), &rig.url, &[], proxenos_mesh::COORD_ALPN),
    )
    .await;
    let again = again
        .map_err(|_| "timed out after 30 s".to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));
    tokio::time::sleep(Duration::from_secs(1)).await;
    println!(
        "R2BCAP|b|seat 2 re-dials by relay URL alone, over the share|{} after {:?}; path {:?}; retried/refused before {before:?} after {:?}",
        match &again {
            Ok(_) => "connected".to_string(),
            Err(e) => format!("failed: {e}"),
        },
        started.elapsed(),
        again.as_ref().map(|c| c.path().path_kind).ok(),
        (cap.retried(), cap.refused())
    );
    let s3 = rig.seat(0x33, SeatHook::Any, relayed).await;
    let started = Instant::now();
    let both = tokio::time::timeout(
        Duration::from_secs(30),
        s3.dial_with_relay(id(COORD_SEED), &rig.url, &hints, proxenos_mesh::COORD_ALPN),
    )
    .await;
    let both = both
        .map_err(|_| "timed out after 30 s".to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));
    println!(
        "R2BCAP|b|seat 3 with the relay URL and the direct hint, over the share|{} after {:?}; path {:?}; refused {}",
        match &both {
            Ok(_) => "connected".to_string(),
            Err(e) => format!("failed: {e}"),
        },
        started.elapsed(),
        both.as_ref().map(|c| c.path().path_kind).ok(),
        cap.refused()
    );
    drop((h1, again, both));
    rig.stop().await;
}

/// (c): owed t9/43's starvation with and without the cap. 128 strangers on
/// one address (127.0.0.1) dial the coordinator directly for 20 s, each in a
/// loop (handshaked and refused by membership when uncapped; refused before
/// the handshake over the share when capped). Meanwhile a member on ANOTHER
/// address (IPv6 ::1) fetches from the coordinator every 200 ms, each fetch
/// a fresh connection. Cap off, at 64 and at 16. Observation, not pins.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "R2b cap measurement, run on demand"]
async fn t9_43_starvation_with_and_without_the_cap() {
    // (workers, share): the first arm is the control, no flood at all.
    for (workers, share) in [(0u64, 0usize), (128, 0), (128, 64), (128, 16)] {
        let mut rig = Rig::start().await;
        let cap = proxenos_ipc::SourceCap::new(share);
        let coord = rig
            .coordinator_capped(Posture::default(), cap.clone())
            .await;
        let v4 = *coord.bound_sockets().iter().find(|a| a.is_ipv4()).unwrap();
        let v6 = coord
            .bound_sockets()
            .iter()
            .find(|a| a.is_ipv6())
            .map(|a| std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, a.port())))
            .expect("the coordinator's IPv6 socket");
        let member = Arc::new(
            IrohTransport::bind_at(
                crate::secret(MEMBER_SEED),
                vec![b"x".to_vec()],
                iroh::RelayMode::Disabled,
                proxenos_ipc::AdmissionHook::with_view(Arc::new(proxenos_agora::door::AdmitAny)),
                proxenos_ipc::BindAddr::Exactly("[::1]:0".parse().unwrap()),
                None,
                proxenos_ipc::SourceCap::off(),
            )
            .await
            .expect("the member binds on ::1"),
        );
        let authority = rig.root.root_public_sec1();
        let stop = Instant::now() + Duration::from_secs(20);
        let attempts = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let mut flood = Vec::new();
        for w in 0..workers {
            let attempts = attempts.clone();
            flood.push(tokio::spawn(async move {
                let mut seed = [0u8; 32];
                seed[..8].copy_from_slice(&(0x5150_0000_0000 + w).to_be_bytes());
                let ep = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
                    .secret_key(iroh::SecretKey::from_bytes(&seed))
                    .relay_mode(iroh::RelayMode::Disabled)
                    .bind_addr((std::net::Ipv4Addr::LOCALHOST, 0))
                    .unwrap()
                    .bind()
                    .await
                    .unwrap();
                let addr =
                    iroh::EndpointAddr::new(iroh::PublicKey::from_bytes(&id(COORD_SEED)).unwrap())
                        .with_ip_addr(v4);
                while Instant::now() < stop {
                    let _ = tokio::time::timeout(
                        Duration::from_secs(5),
                        ep.connect(addr.clone(), proxenos_mesh::COORD_ALPN),
                    )
                    .await;
                    attempts.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                ep.close().await;
            }));
        }
        let (mut ok, mut failed, mut times) = (0u32, 0u32, Vec::new());
        while Instant::now() < stop {
            let t = Instant::now();
            match tokio::time::timeout(
                Duration::from_secs(5),
                member_fetch_epoch(&member, &[v6], &authority),
            )
            .await
            {
                Ok(Ok(_)) => {
                    ok += 1;
                    times.push(t.elapsed());
                }
                _ => failed += 1,
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        for f in flood {
            let _ = f.await;
        }
        times.sort();
        let pct = |p: f64| {
            times
                .get(((times.len() as f64 - 1.0) * p) as usize)
                .copied()
        };
        println!(
            "R2BCAP|c|{workers} flooders, share {} (0 = off)|the other address's fetches ok/failed {ok}/{failed}; p50 {:?} p95 {:?} max {:?}; flood attempts {}; cap retried/refused {}/{}",
            share,
            pct(0.5),
            pct(0.95),
            times.last(),
            attempts.load(std::sync::atomic::Ordering::Relaxed),
            cap.retried(),
            cap.refused()
        );
        rig.stop().await;
    }
}
