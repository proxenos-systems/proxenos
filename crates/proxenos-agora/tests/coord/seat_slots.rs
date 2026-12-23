// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A seat's handshake shares beside a relay (owed release-readiness/t13/109).
//! The shares themselves are pinned in proxenos-ipc, whose tests have no relay.

use std::sync::Arc;
use std::time::Duration;

use proxenos_ipc::{IrohTransport, MeshTransport as _};

use crate::Captured;
use crate::door::*;
use crate::door_slots_measure::{on_relay, relay_forwarder};

/// A member's dial by relay and directly at once, on a quiet seat bound as
/// proxd binds it: it connects, is not asked to prove its address, and leaves
/// no handshake held. Asked for the proof, it would leave one held until the
/// handshake deadline, so the test waits past that. The relay copy is delayed,
/// so that the direct one reaches the seat first.
#[tokio::test]
async fn a_member_dialing_by_relay_and_directly_leaves_no_slot_held() {
    let captured = Captured::default();
    let sink = captured.clone();
    let _guard = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_env_filter("proxenos_ipc=debug")
            .with_ansi(false)
            .with_writer(move || sink.clone())
            .finish(),
    );
    let said = |what: &str| {
        let bytes = captured.0.lock().unwrap().clone();
        let journal = String::from_utf8(bytes).unwrap();
        journal.lines().filter(|l| l.contains(what)).count()
    };

    let rig = Rig::start().await;
    let relayed = Posture {
        relay: true,
        discovery: false,
    };
    let seat = rig.seat(COORD_SEED, SeatHook::Any, relayed).await;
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
        said("asked to prove its address"),
        said("its deadline elapsed"),
    );
    assert_eq!(asked_and_left_held, (0, 0));
    accepted.abort();
    rig.stop().await;
}
