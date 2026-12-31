// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The limits of a hosted relay's coordinator, with real endpoints on loopback: how
//! many sessions one member gets, and how many bytes wait on its connection. The
//! numbers and the choice of the session that ends are `sessions.rs`'s own tests;
//! the room for large requests is `coord_server.rs`'s.

use std::time::Duration;

use proxenos_ipc::CloseCause;
use proxenos_mesh::coord::coord_response::Body;
use proxenos_mesh::coord::{CoordRequest, DirectoryQuery, coord_request};
use proxenos_mesh_cert::MeshRoot;
use tokio::io::AsyncWriteExt as _;

use crate::hosted_multitenant::{HostedAgora, dial, now_unix};
use crate::{fetch, publish, request, secret, set_from, snapshot_bytes};

const MEMBER: u8 = 0xc1;
const OTHER: u8 = 0xc2;
const PATIENCE: Duration = Duration::from_secs(20);

/// A hosted relay with one filled mesh, whose members are [`MEMBER`] and [`OTHER`].
async fn filled(dir: &std::path::Path) -> (HostedAgora, Vec<u8>, Vec<u8>) {
    let agora = HostedAgora::start(dir).await;
    let root = MeshRoot::generate();
    let authority = root.root_public_sec1();
    agora.registry.get_or_create(&authority, now_unix());
    let list = snapshot_bytes(
        &root,
        1,
        &[
            (agora.id, "00000000-0000-4000-8000-00000000a90a"),
            (
                *secret(MEMBER).public().as_bytes(),
                "00000000-0000-4000-8000-0000000000dc",
            ),
            (
                *secret(OTHER).public().as_bytes(),
                "00000000-0000-4000-8000-0000000000dd",
            ),
        ],
        &[],
    );
    let (_transport, conn) = dial(MEMBER, set_from(&list, &authority), &agora).await;
    request(&conn, fetch(&authority, 1)).await;
    let installed = request(&conn, publish(&list)).await.body;
    assert!(
        matches!(installed, Some(Body::Installed(_))),
        "{installed:?}"
    );
    (agora, authority, list)
}

#[tokio::test]
async fn a_member_s_ninth_session_closes_its_oldest() {
    let dir = tempfile::tempdir().unwrap();
    let (agora, authority, list) = filled(dir.path()).await;
    let session = async |seed| {
        let (transport, conn) = dial(seed, set_from(&list, &authority), &agora).await;
        let answer = request(&conn, fetch(&authority, 1)).await.body;
        assert!(matches!(answer, Some(Body::NotNewer(_))), "{answer:?}");
        (transport, conn)
    };
    let other = session(OTHER).await;
    let mut own = Vec::new();
    for _ in 0..8 {
        own.push(session(MEMBER).await);
    }
    let first = own.remove(0);
    let closed = tokio::time::timeout(Duration::from_millis(500), first.1.closed()).await;
    assert!(closed.is_err(), "eight sessions stay: {closed:?}");

    own.push(session(MEMBER).await);
    let closed = tokio::time::timeout(PATIENCE, first.1.closed())
        .await
        .expect("the ninth closes the first");
    match closed {
        CloseCause::Peer { code, reason } => {
            assert_eq!((code, &reason[..]), (0, &b"shutdown"[..]));
        }
        other => panic!("not the relay's close: {other:?}"),
    }
    for (_, conn) in own.iter().chain([&other]) {
        let answer = request(conn, fetch(&authority, 1)).await.body;
        assert!(matches!(answer, Some(Body::NotNewer(_))), "{answer:?}");
    }
    agora.stop().await;
}

/// While the session is inside one request, what the member sends on its other
/// streams stops at 64 KiB for the whole connection, and there are four streams.
#[tokio::test]
async fn data_that_no_session_reads_stops_at_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let (agora, authority, list) = filled(dir.path()).await;
    let (_transport, conn) = dial(OTHER, set_from(&list, &authority), &agora).await;
    let mut streams = Vec::new();
    for _ in 0..4 {
        let opened = tokio::time::timeout(PATIENCE, conn.open_stream()).await;
        streams.push(opened.expect("four at once").expect("a stream"));
    }
    let fifth = tokio::time::timeout(Duration::from_millis(500), conn.open_stream()).await;
    assert!(fifth.is_err(), "a fifth stream");

    // Three bytes of a length: the session reads them and waits for the fourth.
    streams[0].write_all(&[0; 3]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut taken = 0;
    for stream in &mut streams[1..] {
        let piece = [7; 1024];
        while let Ok(wrote) =
            tokio::time::timeout(Duration::from_millis(500), stream.write(&piece)).await
        {
            taken += wrote.expect("the connection stands");
            assert!(taken <= 64 * 1024, "{taken} bytes that nobody reads");
        }
    }
    // The three bytes that were read are not given back one by one.
    assert_eq!(taken + 3, 64 * 1024);
    agora.stop().await;
}

/// A connection has four streams, and each exchange gives its own back, however it is
/// answered: a session makes more of them one after the other than it has streams.
#[tokio::test]
async fn one_session_makes_many_exchanges_of_every_kind() {
    let dir = tempfile::tempdir().unwrap();
    let (agora, authority, list) = filled(dir.path()).await;
    let (_transport, conn) = dial(OTHER, set_from(&list, &authority), &agora).await;
    let directory = || CoordRequest {
        body: Some(coord_request::Body::DirQuery(DirectoryQuery {})),
    };
    for round in 0..6 {
        let answer = request(&conn, fetch(&authority, 1)).await.body;
        assert!(
            matches!(answer, Some(Body::NotNewer(_))),
            "{round}: {answer:?}"
        );
        for refused in [vec![7; 10], vec![7; 3 << 20]] {
            let answer = request(&conn, publish(&refused)).await.body;
            assert!(
                matches!(answer, Some(Body::PublishRefused(_))),
                "{round}: {answer:?}"
            );
        }
        let answer = request(&conn, directory()).await.body;
        assert!(
            matches!(answer, Some(Body::Listing(_))),
            "{round}: {answer:?}"
        );
    }
    agora.stop().await;
}

/// A seat sends its whole list before it reads the answer, so the relay takes one
/// that is far too large to its end, and says so.
#[tokio::test]
async fn a_list_far_too_large_hears_why_from_a_real_relay() {
    let dir = tempfile::tempdir().unwrap();
    let (agora, authority, list) = filled(dir.path()).await;
    let (_transport, conn) = dial(OTHER, set_from(&list, &authority), &agora).await;
    request(&conn, fetch(&authority, 1)).await;
    let answer = tokio::time::timeout(PATIENCE, request(&conn, publish(&vec![7; 3 << 20])))
        .await
        .expect("an answer");
    match answer.body {
        Some(Body::PublishRefused(refused)) => assert_eq!(
            refused.reason,
            "too large: a hosted relay takes a list of at most 2048 certificates and 1 MiB"
        ),
        other => panic!("not refused: {other:?}"),
    }
    let answer = request(&conn, publish(&list)).await.body;
    assert!(matches!(answer, Some(Body::Installed(_))), "{answer:?}");
    agora.stop().await;
}
