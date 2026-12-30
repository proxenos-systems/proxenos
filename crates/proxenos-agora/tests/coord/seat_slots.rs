// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A seat's handshake shares beside a relay (owed release-readiness/t13/109), and
//! how long a handshake by relay may go on. The shares themselves are pinned in
//! proxenos-ipc, whose tests have no relay.

use std::sync::Arc;
use std::time::Duration;

use proxenos_ipc::{IrohTransport, MeshTransport as _};
use tokio::time::Instant;

use crate::Captured;
use crate::door::*;
use crate::door_slots_measure::{on_relay, relay_forwarder};
use crate::relay_shares::{direct_address, first_flights, stall, stall_directly};

const RELAYED: Posture = Posture {
    relay: true,
    discovery: false,
};

/// proxenos-ipc's log at debug level, for as long as the guard lives.
fn debug_log() -> (Captured, tracing::subscriber::DefaultGuard) {
    let captured = Captured::default();
    let sink = captured.clone();
    let guard = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_env_filter("proxenos_ipc=debug")
            .with_ansi(false)
            .with_writer(move || sink.clone())
            .finish(),
    );
    (captured, guard)
}

/// How many of its lines hold `what`.
fn said(captured: &Captured, what: &str) -> usize {
    let bytes = captured.0.lock().unwrap().clone();
    let journal = String::from_utf8(bytes).unwrap();
    journal.lines().filter(|line| line.contains(what)).count()
}

/// Waits until as many handshakes have met their deadline, and says when that was.
async fn met_their_deadline(captured: &Captured, handshakes: usize) -> Instant {
    let longest = proxenos_ipc::INBOUND_HANDSHAKE_DEADLINE + crate::PATIENCE;
    tokio::time::timeout(longest, async {
        while said(captured, "its deadline elapsed") < handshakes {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Instant::now()
    })
    .await
    .unwrap_or_else(|_| panic!("never: {handshakes} handshakes ended by the deadline"))
}

/// A member's dial by relay and directly at once, on a quiet seat bound as
/// proxd binds it: it connects, is not asked to prove its address, and leaves
/// no handshake held. Asked for the proof, it would leave one held until the
/// handshake deadline, so the test waits past that. The relay copy is delayed,
/// so that the direct one reaches the seat first.
#[tokio::test]
async fn a_member_dialing_by_relay_and_directly_leaves_no_slot_held() {
    let (captured, _guard) = debug_log();
    let rig = Rig::start().await;
    let seat = rig.seat(COORD_SEED, SeatHook::Any, RELAYED).await;
    on_relay(&seat).await;
    let relay = rig.server.http_addr().unwrap();
    let relay = relay_forwarder(relay, Duration::from_millis(50)).await;
    let relay = format!("http://{relay}");
    let member = IrohTransport::bind(
        crate::secret(MEMBER_SEED),
        vec![proxenos_mesh::PRESENCE_ALPN.to_vec()],
        relay_mode(Some(&relay), Some(&rig.token)),
        proxenos_ipc::AdmissionHook::with_view(Arc::new(proxenos_agora::door::AdmitAny)),
        true,
        None,
    )
    .await
    .expect("the member binds")
    .0;
    on_relay(&member).await;

    let accepting = seat.clone();
    let accepted = tokio::spawn(async move {
        let first = accepting.accept().await;
        // Keeps the accept loop polled, so that a held handshake meets its deadline.
        let _ = accepting.accept().await;
        drop(first);
    });
    let hints = seat.bound_sockets();
    let direct: Vec<_> = hints.into_iter().filter(|a| a.is_ipv4()).collect();
    let _conn = tokio::time::timeout(
        crate::PATIENCE,
        member.dial_with_relay(
            id(COORD_SEED),
            &relay,
            &direct,
            proxenos_mesh::PRESENCE_ALPN,
        ),
    )
    .await
    .expect("the dial is answered")
    .expect("the dial connects");

    tokio::time::sleep(proxenos_ipc::INBOUND_HANDSHAKE_DEADLINE + Duration::from_secs(2)).await;
    let asked_and_left_held = (
        said(&captured, "asked to prove its address"),
        said(&captured, "its deadline elapsed"),
    );
    assert_eq!(asked_and_left_held, (0, 0));
    accepted.abort();
    rig.stop().await;
}

/// A seat gives a handshake that nobody finishes 10 seconds if its first message
/// came by relay, and 30 if it came directly.
#[tokio::test]
async fn a_seat_ends_a_relayed_handshake_sooner_than_a_direct_one() {
    let (captured, _guard) = debug_log();
    let rig = Rig::start().await;
    // Bound as proxd binds it, with the ALPN of `first_flights`' dials.
    let seat = IrohTransport::bind(
        crate::secret(COORD_SEED),
        vec![proxenos_mesh::COORD_ALPN.to_vec()],
        relay_mode(Some(&rig.url), Some(&rig.token)),
        proxenos_ipc::AdmissionHook::with_view(Arc::new(proxenos_agora::door::AdmitAny)),
        true,
        None,
    )
    .await
    .expect("the seat binds")
    .0;
    on_relay(&seat).await;
    let at = direct_address(&seat);
    let accepting = tokio::spawn(async move { while seat.accept().await.is_ok() {} });

    let flight = first_flights(1).await;
    let by_relay = Instant::now();
    let _login = stall(&rig.url, MEMBER_SEED, &rig.token, flight).await;
    // So that the two ends would show it if they were the wrong way round.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let directly = Instant::now();
    stall_directly(at, 1).await;

    let relayed = met_their_deadline(&captured, 1).await - by_relay;
    let direct = met_their_deadline(&captured, 2).await - directly;
    println!("DEADLINES|seat, by relay {relayed:?}, directly {direct:?}");
    let (ten, thirty) = (Duration::from_secs(10), Duration::from_secs(30));
    assert!(relayed >= ten && relayed < 2 * ten, "{relayed:?}");
    assert!(direct >= thirty, "{direct:?}");
    accepting.abort();
    rig.stop().await;
}

/// A relay's coordinator gives the same handshake by relay its 30 seconds.
#[tokio::test]
async fn a_coordinator_gives_a_relayed_handshake_its_full_time() {
    let (captured, _guard) = debug_log();
    let mut rig = Rig::start().await;
    let coordinator = rig.coordinator(RELAYED).await;
    on_relay(&coordinator).await;
    let flight = first_flights(1).await;
    let by_relay = Instant::now();
    let _login = stall(&rig.url, MEMBER_SEED, &rig.token, flight).await;
    let relayed = met_their_deadline(&captured, 1).await - by_relay;
    println!("DEADLINES|coordinator, by relay {relayed:?}");
    assert!(relayed >= Duration::from_secs(30), "{relayed:?}");
    rig.stop().await;
}
