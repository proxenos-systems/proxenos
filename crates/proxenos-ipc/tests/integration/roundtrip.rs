// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! End-to-end Ping round-trip across a UDS Listener/Connection pair.

use proxenos_ipc::{Connection, Listener};
use proxenos_proto::ipc::{
    ClientFrame, PingRequest, PingResponse, ServerFrame, client_frame, server_frame,
};

#[tokio::test]
async fn ping_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let socket_path = dir.path().join("daemon.sock");
    let discovery_path = dir.path().join("socket-path");

    let listener = Listener::bind(socket_path.clone(), discovery_path.clone())
        .await
        .expect("bind");

    // Server task: accept, expect a Ping, reply with PingResponse, then close.
    let server = tokio::spawn(async move {
        let (peer, mut conn) = listener.accept().await.expect("accept");
        // Same process, same UID — verification must pass.
        assert_eq!(peer.uid, rustix::process::getuid().as_raw());
        // PID is best-effort; on macOS it may be None depending on kernel
        // mood, on Linux it's always populated.
        #[cfg(target_os = "linux")]
        assert!(peer.pid.is_some(), "linux always populates pid");

        let frame: ClientFrame = conn.recv().await.expect("recv").expect("frame");
        let request_id = frame.request_id;
        match frame.body {
            Some(client_frame::Body::Ping(_)) => {}
            other => panic!("expected Ping, got {other:?}"),
        }

        let resp = ServerFrame {
            request_id,
            body: Some(server_frame::Body::Ping(PingResponse {
                daemon_version: "test-0.0.1".into(),
                sandbox_unavailable_reason: None,
            })),
        };
        conn.send(&resp).await.expect("send response");
    });

    let mut client = Connection::connect(&socket_path).await.expect("connect");
    let req = ClientFrame {
        request_id: 42,
        body: Some(client_frame::Body::Ping(PingRequest {})),
    };
    client.send(&req).await.expect("send request");

    let resp: ServerFrame = client
        .recv()
        .await
        .expect("recv")
        .expect("server frame present");
    assert_eq!(resp.request_id, 42);
    match resp.body {
        Some(server_frame::Body::Ping(p)) => assert_eq!(p.daemon_version, "test-0.0.1"),
        other => panic!("expected PingResponse, got {other:?}"),
    }

    server.await.expect("server task");
}
