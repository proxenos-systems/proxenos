// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Case 1: a fresh machine's first snapshot (PRD fact 4).
//!
//! A machine with a mesh table, a root key and a coordinator entry but NO
//! snapshot: does it ever fetch one from its coordinator? Every seat here is
//! an in-process `MeshSupervisor` with `loopback_only = true` and relays off,
//! reaching its coordinator through loopback dial hints (the daemon's config
//! has no hint key; a production seat reaches it over a relay or LAN
//! discovery, and the admission hook is the same on every path).
//!
//! Demonstrations, run and cited as run; each refusal sits beside a positive
//! control in the same rig.

mod common;

use std::sync::{Arc, RwLock};
use std::time::Duration;

use common::*;
use proxenos_ipc::{IrohTransport, MeshTransport as _};
use proxenos_mesh::coord::{
    CoordRequest, CoordResponse, FetchRequest, coord_request, coord_response, read_frame,
    write_frame,
};
use proxenos_mesh::{COORD_ALPN, CoordinatorPeer, MeshEvent};
use proxenos_mesh_cert::{AuthorizedSet, MeshRoot};
use tempfile::TempDir;

const COORD: &str = "00000000-0000-4000-8000-0000000000c1";
const FRESH: &str = "00000000-0000-4000-8000-0000000000f1";
const OLD: &str = "00000000-0000-4000-8000-0000000000a1";

/// How long the fresh seat is watched. The coordinator client's backoff is
/// 0, 1, 2, 4, 8, 16 s (+ up to 25 % jitter) between attempts
/// (`supervisor.rs` `backoff_delay`), so this window holds five or six
/// attempts.
const OBSERVE: Duration = Duration::from_secs(35);

async fn fetch_over(
    transport: &IrohTransport,
    coord: [u8; 32],
    hints: &[std::net::SocketAddr],
    authority: &[u8],
) -> anyhow::Result<CoordResponse> {
    let conn = tokio::time::timeout(PATIENCE, transport.dial(coord, hints, COORD_ALPN))
        .await
        .map_err(|_| anyhow::anyhow!("dial timed out"))??;
    let mut stream = conn.open_stream().await?;
    write_frame(
        &mut stream,
        &CoordRequest {
            body: Some(coord_request::Body::Fetch(FetchRequest {
                authority_key_sec1: authority.to_vec(),
                installed_epoch: 0,
            })),
        },
    )
    .await?;
    Ok(read_frame(&mut stream).await?)
}

/// 1a. Which side refuses. The same fresh key dials the coordinator twice:
/// with the empty set a fresh seat holds, and (control) with the set of the
/// snapshot that names it.
#[tokio::test(flavor = "multi_thread")]
async fn a_fresh_key_cannot_open_a_connection_to_its_coordinator_but_the_same_key_with_the_set_can()
{
    capture_logs();
    let dir = TempDir::new().unwrap();
    let root = MeshRoot::generate();
    let coord_id = key_id(&dir.path().join("coord"));
    let fresh_id = key_id(&dir.path().join("fresh"));
    let snap = snapshot_bytes(&root, 1, &[(coord_id, COORD), (fresh_id, FRESH)]);

    let coordinator = seat(
        &dir.path().join("coord"),
        &root.root_public_sec1(),
        SeatSpec {
            serve_coordinator: true,
            coordinators: vec![],
            static_peers: vec![],
            poll: Duration::from_secs(300),
            boot_snapshot: Some(snap.clone()),
        },
    )
    .await;

    let fresh_key =
        proxenos_mesh::load_transport_key(&dir.path().join("fresh/mesh/transport.key")).unwrap();

    // The fresh seat's posture: an EMPTY authorized set (no snapshot).
    let empty = proxenos_mesh::endpoint::bind_endpoint_local(
        &fresh_key,
        vec![COORD_ALPN.to_vec()],
        Arc::new(RwLock::new(AuthorizedSet::default())),
    )
    .await
    .unwrap();
    let refused = fetch_over(
        &empty,
        coordinator.local_id,
        &coordinator.hints,
        &root.root_public_sec1(),
    )
    .await;
    let refused_text = format!("{:?}", refused.as_ref().err());
    show("1a refused dial", &refused_text);
    assert!(
        refused.is_err(),
        "an empty-set dial must not reach the coordinator"
    );
    drop(empty);

    // Control: the same key, holding the set of the snapshot that names it.
    let with_set = proxenos_mesh::endpoint::bind_endpoint_local(
        &fresh_key,
        vec![COORD_ALPN.to_vec()],
        Arc::new(RwLock::new(set_from(&snap, &root.root_public_sec1()))),
    )
    .await
    .unwrap();
    let served = fetch_over(
        &with_set,
        coordinator.local_id,
        &coordinator.hints,
        &root.root_public_sec1(),
    )
    .await
    .expect("the control dial is served");
    let newer = matches!(served.body, Some(coord_response::Body::Newer(_)));
    show(
        "1a control response",
        &format!("{:?}", served.body.as_ref().map(std::mem::discriminant)),
    );
    assert!(
        newer,
        "the coordinator serves the snapshot to a seat that can dial it"
    );

    let log = logs();
    show(
        "1a log lines naming admission",
        &log.lines()
            .filter(|l| {
                l.contains("unauthorized") || l.contains("membership") || l.contains("reject")
            })
            .collect::<Vec<_>>()
            .join("\n"),
    );
    coordinator.stop().await;
}

/// 1b. The daemon's own code path. A fresh supervisor seat (root, coordinator
/// entry, NO snapshot) is watched for `OBSERVE`; beside it, a seat that holds
/// an OLDER snapshot naming the coordinator fetches the newer one from the
/// same coordinator (control).
#[tokio::test(flavor = "multi_thread")]
async fn a_fresh_seat_never_installs_from_its_coordinator_while_a_seat_with_any_snapshot_does() {
    capture_logs();
    let dir = TempDir::new().unwrap();
    let root = MeshRoot::generate();
    let coord_id = key_id(&dir.path().join("coord"));
    let fresh_id = key_id(&dir.path().join("fresh"));
    let old_id = key_id(&dir.path().join("old"));

    // The coordinator holds epoch 2, naming all three.
    let snap2 = snapshot_bytes(
        &root,
        2,
        &[(coord_id, COORD), (fresh_id, FRESH), (old_id, OLD)],
    );
    // The control seat holds epoch 1, naming itself and the coordinator.
    let snap1 = snapshot_bytes(&root, 1, &[(coord_id, COORD), (old_id, OLD)]);

    let coordinator = seat(
        &dir.path().join("coord"),
        &root.root_public_sec1(),
        SeatSpec {
            serve_coordinator: true,
            coordinators: vec![],
            static_peers: vec![],
            poll: Duration::from_secs(300),
            boot_snapshot: Some(snap2),
        },
    )
    .await;
    let peer = CoordinatorPeer {
        id: coordinator.local_id,
        relay_url: None,
        hints: coordinator.hints.clone(),
    };

    let mut fresh = seat(
        &dir.path().join("fresh"),
        &root.root_public_sec1(),
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![peer.clone()],
            static_peers: vec![],
            poll: Duration::from_secs(1),
            boot_snapshot: None,
        },
    )
    .await;
    let mut old = seat(
        &dir.path().join("old"),
        &root.root_public_sec1(),
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![peer],
            static_peers: vec![],
            poll: Duration::from_secs(1),
            boot_snapshot: Some(snap1),
        },
    )
    .await;

    // Control first: the seat with any snapshot installs epoch 2 from the
    // coordinator.
    assert!(
        await_install(&mut old, 2, "coordinator").await,
        "the control seat installs the coordinator's newer snapshot"
    );

    // The fresh seat, watched for the whole window.
    let started = std::time::Instant::now();
    let mut fresh_events = Vec::new();
    let _ = tokio::time::timeout(OBSERVE, async {
        while let Some(ev) = fresh.events.recv().await {
            fresh_events.push(ev);
        }
    })
    .await;
    let watched = started.elapsed();
    let installed = fresh_events
        .iter()
        .any(|e| matches!(e, MeshEvent::SnapshotInstalled { .. }));
    let file_written = fresh.snapshot_path.exists();

    let log = logs();
    let fresh_hex = hex(&fresh.local_id);
    let coord_hex = hex(&coordinator.local_id);
    let dial_failures: Vec<&str> = log
        .lines()
        .filter(|l| {
            l.contains("coordinator dial failed") || l.contains("coordinator dial timed out")
        })
        .collect();
    let connected: Vec<&str> = log
        .lines()
        .filter(|l| l.contains("coordinator_connected"))
        .collect();
    show(
        "1b fresh seat",
        &format!(
            "fresh={fresh_hex}\ncoordinator={coord_hex}\nwatched={watched:?}\n\
             events={fresh_events:?}\ninstalled={installed}\nsnapshot_file_written={file_written}\n\
             coordinator dial failures logged (all seats)={}\ncoordinator_connected lines={}",
            dial_failures.len(),
            connected.len()
        ),
    );
    show("1b dial failure lines", &dial_failures.join("\n"));
    show("1b connected lines", &connected.join("\n"));

    assert!(
        !installed,
        "the fresh seat installed a snapshot: fact 4 is wrong"
    );
    assert!(!file_written, "the fresh seat wrote a snapshot file");
    assert!(
        dial_failures.len() >= 3,
        "the fresh seat must have tried (and failed) to dial; saw {}",
        dial_failures.len()
    );

    fresh.stop().await;
    old.stop().await;
    coordinator.stop().await;
}
