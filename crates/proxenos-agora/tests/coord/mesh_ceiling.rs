// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The ceilings on one mesh's relay connections, seen from a real endpoint. The
//! counting itself is pinned beside the code (`slots.rs`).

use std::sync::Arc;
use std::time::Duration;

use iroh_relay::server::{ClientRequest, ConnectionId};
use proxenos_agora::slots::{ENDPOINT_MAX_CONNS, MESH_MAX_CONNS, MeshSlot};
use proxenos_ipc::IrohTransport;

use crate::door::*;
use crate::door_slots_measure::on_relay;

/// A connection that only the slot knows of.
fn connection() -> ConnectionId {
    let (parts, _) = http::Request::builder()
        .uri("/relay")
        .body(())
        .unwrap()
        .into_parts();
    let endpoint = iroh::EndpointId::from_bytes(&id(JOINER_SEED)).unwrap();
    ClientRequest::new(
        endpoint,
        iroh_relay::http::ProtocolVersion::default(),
        parts,
    )
    .connection_id()
}

fn seat_beside(rig: &Rig, slot: &Arc<MeshSlot>, endpoint: [u8; 32]) -> ConnectionId {
    let cid = connection();
    assert!(rig.registry.record_live(slot, endpoint, cid));
    cid
}

async fn member(rig: &Rig) -> IrohTransport {
    IrohTransport::bind(
        crate::secret(MEMBER_SEED),
        vec![proxenos_mesh::PRESENCE_ALPN.to_vec()],
        relay_mode(Some(&rig.url), Some(&rig.token)),
        proxenos_ipc::AdmissionHook::with_view(Arc::new(proxenos_agora::door::AdmitAny)),
        true,
        None,
    )
    .await
    .expect("the member binds")
    .0
}

/// A member whose mesh is full reads why, in words that are not a matter of its
/// voucher, and gets in by itself once a place is free.
#[tokio::test]
async fn a_member_of_a_full_mesh_gets_in_when_a_place_is_free() {
    let rig = Rig::start().await;
    let slot = rig
        .registry
        .resolve_by_authority(&rig.root.root_public_sec1())
        .unwrap();
    let others: Vec<_> = (0..MESH_MAX_CONNS)
        .map(|n| {
            let mut endpoint = [0; 32];
            endpoint[..8].copy_from_slice(&(n as u64).to_be_bytes());
            seat_beside(&rig, &slot, endpoint)
        })
        .collect();
    let member = member(&rig).await;
    let said = tokio::time::timeout(crate::PATIENCE, async {
        loop {
            let status = member.home_relay_status();
            if let Some((_, false, Some(error))) = status.into_iter().next() {
                return error;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the relay's refusal reaches the member");
    assert!(said.contains("unauthorized: mesh at capacity"), "{said}");
    assert!(!said.contains("entitlement:"), "{said}");

    rig.registry.remove_live(others[0]);
    on_relay(&member).await;
    rig.stop().await;
}

/// The sweep closes the real connection that a newer one took the place of, the
/// one that iroh-relay no longer sends to, and leaves the newer one alone.
#[tokio::test]
async fn the_oldest_of_nine_connections_is_closed() {
    let rig = Rig::start().await;
    let slot = rig
        .registry
        .resolve_by_authority(&rig.root.root_public_sec1())
        .unwrap();
    let first = member(&rig).await;
    on_relay(&first).await;
    for _ in 2..=ENDPOINT_MAX_CONNS {
        seat_beside(&rig, &slot, id(MEMBER_SEED));
    }
    let ninth = member(&rig).await;
    on_relay(&ninth).await;
    let clients = rig.server.relay_service().unwrap().clients();
    let swept = rig
        .registry
        .sweep(clients, proxenos_agora::boot::now_unix());
    assert_eq!(swept.len(), 1, "{swept:?}");
    assert_eq!(swept[0].reason, "ceiling_disconnect");
    assert!(swept[0].found, "the relay held it");
    let ended = swept[0].conn;
    tokio::time::timeout(crate::PATIENCE, async {
        while rig
            .registry
            .sweep(clients, proxenos_agora::boot::now_unix())
            .iter()
            .any(|again| again.conn == ended)
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("its end gives the place back");
    drop(first);
    rig.stop().await;
}
