// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What the end of a sandbox does to its open egress connections: a tunnel has
//! a few seconds to end by itself and is then cut, one that is still opening
//! ends at once, and nobody else's is touched.
//!
//! The end is what every backend tells the proxy:
//! [`EgressProxy::unregister_sandbox_policy`](super::EgressProxy::unregister_sandbox_policy).

use std::sync::Arc;
use std::time::Duration;

use proxenos_types::SandboxId;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::Notify;

use super::EgressCapabilities;
use super::mesh::MESH_STREAM_LIMIT;
use super::mesh_tests::{
    PATIENCE, Rig, SEAT, arm, closes, connect, connect_seat, cut, echo_server, echoes,
    free_inflight, rig_with, settled,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::stop_tests::a_silent_address;
use super::stop_tests::{allowed, answer_to, ask, ask_with_room, events};

/// A grace that a test waits out.
const SHORT: Duration = Duration::from_millis(100);
/// A grace that no test waits out: what ends within [`PATIENCE`] did not wait
/// for it.
const NEVER: Duration = Duration::from_secs(3600);

/// A rig whose tunnels may outlive their sandbox by `grace`.
async fn rig_giving(grace: Duration, mesh: bool) -> Rig {
    rig_with(mesh, |mut proxy| {
        proxy.sandbox_end_grace = grace;
        proxy
    })
    .await
}

/// A loopback server that takes everything, answers nothing and never closes;
/// its port.
async fn silent_server() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _ = tokio::io::copy(&mut stream, &mut tokio::io::sink()).await;
                // Its side stays open after the client's end too.
                std::future::pending::<()>().await;
            });
        }
    });
    port
}

/// Whether `sandbox`'s one connection has an end in its row.
async fn row_has_an_end(rig: &Rig, sandbox: SandboxId) -> bool {
    sqlx::query_scalar("SELECT ended_at IS NOT NULL FROM network_connections WHERE sandbox_id = ?")
        .bind(sandbox.0.to_string())
        .fetch_one(rig.store.pool())
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tunnel_may_outlive_its_sandbox_by_five_seconds() {
    let rig = rig_with(false, |proxy| proxy).await;
    assert_eq!(rig.proxy.sandbox_end_grace, Duration::from_secs(5));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tunnel_to_a_silent_server_ends_with_its_sandbox() {
    let rig = rig_giving(SHORT, false).await;
    let port = silent_server().await;
    let a = arm(&rig, Some(port)).await;
    let idle = free_inflight(&rig);
    let (client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    assert_eq!(free_inflight(&rig), idle - 1, "the tunnel holds its permit");

    rig.proxy.unregister_sandbox_policy(a.sandbox).await;
    cut(&rig, a.sandbox, client, task).await;
    assert_eq!(closes(&rig, a.sandbox).await.len(), 1);
    assert!(row_has_an_end(&rig, a.sandbox).await);
    assert_eq!(free_inflight(&rig), idle, "the permit is back");
}

/// The case that a sandbox leaves behind: its side of the tunnel has closed,
/// and the server never closes the other.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tunnel_whose_client_is_gone_ends_with_its_sandbox() {
    let rig = rig_giving(SHORT, false).await;
    let port = silent_server().await;
    let a = arm(&rig, Some(port)).await;
    let idle = free_inflight(&rig);
    let (client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    drop(client);
    tokio::time::sleep(3 * SHORT).await;
    assert!(!task.is_finished(), "rig: the server holds the tunnel");
    assert_eq!(free_inflight(&rig), idle - 1);

    rig.proxy.unregister_sandbox_policy(a.sandbox).await;
    settled(task).await;
    let closes = closes(&rig, a.sandbox).await;
    assert_eq!(closes.len(), 1);
    assert!(!closes[0].clean_close, "a cut is an unclean close");
    assert!(row_has_an_end(&rig, a.sandbox).await);
    assert_eq!(free_inflight(&rig), idle, "the permit is back");
}

/// Most tunnels need no cut: the sandbox's side has closed, and the server
/// closes a moment after it. The close is clean and has its counts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tunnel_whose_server_closes_after_the_sandbox_ends_clean() {
    let rig = rig_giving(NEVER, false).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        stream.write_all(b"hello, you").await.unwrap();
        let mut got = Vec::new();
        stream.read_to_end(&mut got).await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        got
    });
    let a = arm(&rig, Some(port)).await;
    let (mut client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    client.write_all(b"ping").await.unwrap();
    let mut back = [0u8; 10];
    tokio::time::timeout(PATIENCE, client.read_exact(&mut back))
        .await
        .expect("the server's words arrive")
        .unwrap();

    drop(client);
    rig.proxy.unregister_sandbox_policy(a.sandbox).await;
    settled(task).await;
    assert_eq!(server.await.unwrap(), b"ping");
    let closes = closes(&rig, a.sandbox).await;
    assert_eq!(closes.len(), 1);
    assert!(closes[0].clean_close, "it ended by itself");
    assert_eq!(
        (closes[0].bytes_uploaded, closes[0].bytes_downloaded),
        (4, 10)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mesh_tunnel_ends_with_its_sandbox() {
    let rig = rig_giving(SHORT, true).await;
    let a = arm(&rig, None).await;
    let idle = free_inflight(&rig);
    let (client, status, task) = connect_seat(&rig, a.sandbox).await;
    assert!(status.contains("200"), "{status}");
    let mut far = rig.seam.take_far_end();
    let slots = rig
        .proxy
        .registered_policy(a.sandbox)
        .await
        .unwrap()
        .mesh_streams;
    assert_eq!(slots.available_permits(), MESH_STREAM_LIMIT - 1);

    rig.proxy.unregister_sandbox_policy(a.sandbox).await;
    cut(&rig, a.sandbox, client, task).await;
    let n = tokio::time::timeout(PATIENCE, far.read(&mut [0u8; 8]))
        .await
        .expect("the dialed stream's far end sees EOF")
        .unwrap();
    assert_eq!(n, 0, "the dialed stream was dropped");
    assert_eq!(
        slots.available_permits(),
        MESH_STREAM_LIMIT,
        "the slot is back"
    );
    assert_eq!(free_inflight(&rig), idle, "the permit is back");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_sandboxs_tunnel_goes_on() {
    let rig = rig_giving(SHORT, false).await;
    let (silent, echo) = (silent_server().await, echo_server().await);
    let a = arm(&rig, Some(silent)).await;
    let b = arm(&rig, Some(echo)).await;
    let (ended, _, ended_task) = connect(&rig, a.sandbox, "localhost", silent).await;
    let (mut other, status, other_task) = connect(&rig, b.sandbox, "localhost", echo).await;
    assert!(status.contains("200"), "{status}");

    rig.proxy.unregister_sandbox_policy(a.sandbox).await;
    cut(&rig, a.sandbox, ended, ended_task).await;
    tokio::time::sleep(3 * SHORT).await;
    echoes(&mut other).await;
    assert!(!other_task.is_finished());
    assert!(closes(&rig, b.sandbox).await.is_empty());
}

/// An entry that takes another's place ends the connections of the one before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replaced_policy_ends_the_tunnels_of_the_old_one() {
    let rig = rig_giving(SHORT, false).await;
    let port = silent_server().await;
    let a = arm(&rig, Some(port)).await;
    let (client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");

    let old = rig.proxy.registered_policy(a.sandbox).await.unwrap();
    rig.proxy
        .register_sandbox_policy(
            a.sandbox,
            old.policy.clone(),
            EgressCapabilities {
                network_policy: Some(old.capability_id),
                ssh_dial: old.ssh_dial_capability_id,
            },
            old.owner,
            old.session,
            None,
            super::EgressNotice::slot().0,
        )
        .await;
    cut(&rig, a.sandbox, client, task).await;
    let (_client, status, _task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "the new one serves: {status}");
}

/// A connection whose upstream has not answered yet has nothing to finish.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_connect_still_waiting_ends_at_once() {
    let (silent, _kept) = a_silent_address().await;
    let rig = rig_with(false, |mut proxy| {
        proxy.sandbox_end_grace = NEVER;
        proxy.with_resolver_for_tests(move |_host, _port| std::future::ready(Ok(vec![silent])))
    })
    .await;
    let a = arm(&rig, Some(silent.port())).await;
    let (client, task) = ask(&rig, a.sandbox, "localhost", silent.port()).await;
    allowed(&rig, a.sandbox).await;

    rig.proxy.unregister_sandbox_policy(a.sandbox).await;
    settled(task).await;
    assert!(row_has_an_end(&rig, a.sandbox).await);
    assert_eq!(answer_to(client).await, "", "the upstream did not fail");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mesh_dial_still_waiting_ends_at_once() {
    let rig = rig_giving(NEVER, true).await;
    let _never = rig.seam.hold_dials();
    let a = arm(&rig, None).await;
    let (client, task) = ask(&rig, a.sandbox, &format!("{SEAT}.mesh"), 22).await;
    allowed(&rig, a.sandbox).await;

    rig.proxy.unregister_sandbox_policy(a.sandbox).await;
    settled(task).await;
    assert!(row_has_an_end(&rig, a.sandbox).await);
    assert_eq!(answer_to(client).await, "", "the dial did not fail");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_status_line_nobody_reads_ends_at_once() {
    let rig = rig_giving(NEVER, false).await;
    let port = echo_server().await;
    let a = arm(&rig, Some(port)).await;
    // Less room than the rest of the line needs, once its start is read.
    let (mut client, task) = ask_with_room(&rig, a.sandbox, "localhost", port, 16).await;
    let mut start = [0; 12];
    tokio::time::timeout(PATIENCE, client.read_exact(&mut start))
        .await
        .expect("the status line begins")
        .unwrap();
    assert_eq!(&start, b"HTTP/1.1 200");

    rig.proxy.unregister_sandbox_policy(a.sandbox).await;
    settled(task).await;
    assert!(row_has_an_end(&rig, a.sandbox).await);
}

/// The sandbox ends while its connection's name is looked up: it is allowed
/// nothing more.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_connection_of_an_ended_sandbox_is_never_allowed() {
    let (asked, answer) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let port = echo_server().await;
    let rig = rig_with(false, |mut proxy| {
        proxy.sandbox_end_grace = NEVER;
        let (asked, answer) = (asked.clone(), answer.clone());
        proxy.with_resolver_for_tests(move |_host, port| {
            let (asked, answer) = (asked.clone(), answer.clone());
            async move {
                asked.notify_one();
                answer.notified().await;
                Ok(vec![([127, 0, 0, 1], port).into()])
            }
        })
    })
    .await;
    let a = arm(&rig, Some(port)).await;
    let (_client, task) = ask(&rig, a.sandbox, "localhost", port).await;
    tokio::time::timeout(PATIENCE, asked.notified())
        .await
        .expect("the name is looked up");

    rig.proxy.unregister_sandbox_policy(a.sandbox).await;
    answer.notify_one();
    settled(task).await;
    let allowed = events(rig.audit.as_ref(), "network.connection_allowed", a.sandbox).await;
    assert_eq!(allowed, 0, "allowed after its sandbox ended");
}

/// proxd's stop waits for no grace, also when the sandbox has just ended.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_stop_cuts_a_tunnel_within_its_grace() {
    let rig = rig_giving(NEVER, false).await;
    let port = silent_server().await;
    let a = arm(&rig, Some(port)).await;
    let (client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");

    rig.proxy.unregister_sandbox_policy(a.sandbox).await;
    tokio::time::sleep(3 * SHORT).await;
    assert!(!task.is_finished(), "the tunnel has its grace");
    rig.shutdown.cancel();
    cut(&rig, a.sandbox, client, task).await;
}
