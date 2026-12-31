// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Round-trip test for vsock transport (4.5b).
//!
//! Binds a vsock listener at `(VMADDR_CID_LOCAL, port)`,
//! connects from the same process via
//! `Connection::connect_vsock`, exchanges a single
//! `PingRequest` / `PingResponse` pair through the framed
//! transport, and asserts the round-trip.
//!
//! Skips gracefully when AF_VSOCK isn't supported in the
//! environment — the toolbox container may not expose vsock
//! even when the host kernel does. Aurora's kernel 6.19+ has
//! AF_VSOCK; ubuntu-latest CI runners typically do too. The
//! test fires when bind+connect both succeed; otherwise it
//! eprintlns the reason and returns OK.

#![cfg(target_os = "linux")]

use proxenos_ipc::{Connection, Listener};
use proxenos_proto::ipc::{PingRequest, PingResponse};

/// `VMADDR_CID_LOCAL = 1` (Linux only) — loopback CID,
/// connect-and-accept from the same kernel without an actual
/// guest VM.
const VMADDR_CID_LOCAL: u32 = 1;

/// Pick a process-derived port to avoid collisions in parallel
/// test runs. Vsock port range is u32; keep it well above
/// well-known ranges to avoid surprising any host service.
fn ephemeral_port() -> u32 {
    52000 + (std::process::id() % 10_000)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vsock_listener_accepts_connection_and_exchanges_frames() {
    let port = ephemeral_port();

    // Bind. If AF_VSOCK isn't available (no kernel support, or
    // the toolbox blocks it), skip with a clear message.
    let listener = match Listener::bind_vsock(VMADDR_CID_LOCAL, port).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!(
                "skipping vsock_round_trip: bind_vsock failed (likely no AF_VSOCK in this env): {e}"
            );
            return;
        }
    };
    let listener_path = listener.socket_path().display().to_string();
    eprintln!("vsock listener bound at {listener_path}");

    // Spawn the server side in a tokio task: accept one
    // connection, expect a PingRequest, send a PingResponse.
    let server = tokio::spawn(async move {
        let (peer, mut conn) = listener.accept().await?;
        assert!(
            peer.cid.is_some(),
            "vsock peer should carry a CID; got {peer:?}"
        );
        assert!(peer.pid.is_none(), "vsock peer pid must be None");
        let req: Option<PingRequest> = conn.recv().await?;
        assert!(req.is_some(), "expected a PingRequest from the client");
        conn.send(&PingResponse {
            daemon_version: "vsock-test".into(),
            sandbox_unavailable_reason: None,
        })
        .await?;
        Ok::<_, proxenos_ipc::IpcError>(())
    });

    // Client side: connect, send PingRequest, recv
    // PingResponse. Connect-with-retry because the listener may
    // not be fully ready immediately after bind returns.
    let mut client = match connect_with_retry(VMADDR_CID_LOCAL, port).await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("skipping vsock_round_trip: connect_vsock failed: {e}");
            return;
        }
    };
    assert_eq!(
        client.peer().cid,
        Some(VMADDR_CID_LOCAL),
        "client-side PeerInfo records the listener's CID"
    );

    client.send(&PingRequest {}).await.unwrap();
    let resp: PingResponse = client
        .recv()
        .await
        .unwrap()
        .expect("server should respond before closing");
    assert_eq!(resp.daemon_version, "vsock-test");

    server.await.unwrap().unwrap();
}

async fn connect_with_retry(cid: u32, port: u32) -> Result<Connection, proxenos_ipc::IpcError> {
    use std::time::Duration;
    let mut last_err = None;
    for _ in 0..5 {
        match Connection::connect_vsock(cid, port).await {
            Ok(c) => return Ok(c),
            Err(e) => {
                last_err = Some(e);
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
    Err(last_err.expect("loop ran at least once"))
}
