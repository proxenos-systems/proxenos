// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Windows IPC-seam behavior tests (v1.0/phase-12 M12.1).
//!
//! Exercises the `cfg(windows)` transport seam against the real OS:
//!  1. the named-pipe host `Listener` round-trip + `GetNamedPipeClientProcessId`
//!     PID attribution, and
//!  2. `Connection::from_owned_hvsocket` over a loopback TCP socketpair — a real
//!     `AF_HYPERV` socket needs the `proxenos-hcs` `HvSocketListener` (M12.2);
//!     the socketpair proves the constructor + `PeerInfo.vm_id` wiring + the
//!     async-stream adoption without it.
//!
//! Windows-only and **opt-in** (`PROXENOS_RUN_WINDOWS_IPC_TESTS=1`), mirroring
//! the opt-in macOS AVF suite: they run on the Windows fleet box (Mjolnir) via
//! `tools/fleet/win-pwsh`, not in the cross-platform gate. The pure logic (the
//! `Guid` newtype, the `PeerInfo` shape) is covered by cross-platform unit tests
//! that always run.

#![cfg(windows)]

use proxenos_ipc::{Connection, Listener};
use proxenos_proto::ipc::{PingRequest, PingResponse};
use proxenos_types::Guid;
use std::sync::atomic::{AtomicU32, Ordering};

fn opt_in() -> bool {
    std::env::var_os("PROXENOS_RUN_WINDOWS_IPC_TESTS").is_some()
}

static PIPE_SEQ: AtomicU32 = AtomicU32::new(0);

/// Unique per `(process, sequence)` so parallel/repeated runs never collide on
/// the pipe name.
fn unique_pipe_name() -> String {
    let n = PIPE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!(r"\\.\pipe\proxenos-test-{}-{}", std::process::id(), n)
}

#[tokio::test]
async fn named_pipe_roundtrip_attributes_client_pid() {
    if !opt_in() {
        eprintln!("skipping named_pipe_roundtrip: set PROXENOS_RUN_WINDOWS_IPC_TESTS=1");
        return;
    }
    let name = unique_pipe_name();
    let listener = Listener::bind_pipe(name.clone()).expect("bind_pipe");

    let server = tokio::spawn(async move {
        let (peer, mut conn) = listener.accept().await.expect("accept");
        // The connecting client is this very test process.
        assert_eq!(
            peer.pid,
            Some(std::process::id() as i32),
            "named-pipe peer pid should be the connecting client's pid"
        );
        assert!(peer.cid.is_none(), "named-pipe peer carries no vsock CID");
        assert!(peer.vm_id.is_none(), "host listener carries no VmId");
        let req: Option<PingRequest> = conn.recv().await.expect("recv");
        assert!(req.is_some(), "expected a PingRequest");
        conn.send(&PingResponse {
            daemon_version: "pipe-test".into(),
        })
        .await
        .expect("send PingResponse");
    });

    let mut client = Connection::connect_pipe(&name).await.expect("connect_pipe");
    client
        .send(&PingRequest {})
        .await
        .expect("send PingRequest");
    let resp: PingResponse = client
        .recv()
        .await
        .expect("recv")
        .expect("server responds before closing");
    assert_eq!(resp.daemon_version, "pipe-test");

    server.await.expect("server task");
}

#[tokio::test]
async fn from_owned_hvsocket_roundtrip_over_tcp_socketpair() {
    if !opt_in() {
        eprintln!("skipping from_owned_hvsocket: set PROXENOS_RUN_WINDOWS_IPC_TESTS=1");
        return;
    }
    use std::os::windows::io::OwnedSocket;

    // A connected loopback TCP pair stands in for a real HvSocket: both are
    // WinSock stream sockets, so they drive the same adoption path.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind tcp");
    let addr = listener.local_addr().expect("local_addr");
    let client_std = std::net::TcpStream::connect(addr).expect("connect tcp");
    let (server_std, _) = listener.accept().expect("accept tcp");

    let vm = Guid::from_bytes([7u8; 16]);
    let mut server = Connection::from_owned_hvsocket(OwnedSocket::from(server_std), vm)
        .expect("from_owned_hvsocket server");
    assert_eq!(server.peer().vm_id, Some(vm), "server records the VmId");
    assert!(server.peer().cid.is_none());

    let mut client =
        Connection::from_owned_hvsocket(OwnedSocket::from(client_std), Guid::from_bytes([0u8; 16]))
            .expect("from_owned_hvsocket client");

    client.send(&PingRequest {}).await.expect("send");
    let req: Option<PingRequest> = server.recv().await.expect("recv");
    assert!(req.is_some(), "server receives the PingRequest");
    server
        .send(&PingResponse {
            daemon_version: "hvsocket-test".into(),
        })
        .await
        .expect("send resp");
    let resp: PingResponse = client.recv().await.expect("recv").expect("frame");
    assert_eq!(resp.daemon_version, "hvsocket-test");
}
