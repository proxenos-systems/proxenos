// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Discovery-file lifecycle: written at bind, removed at drop, second bind
//! recovers from a stale socket file left behind by a crashed prior daemon.

use proxenos_ipc::Listener;
use std::os::unix::fs::PermissionsExt;

#[tokio::test]
async fn discovery_file_written_with_correct_content_and_perms() {
    let dir = tempfile::tempdir().unwrap();
    let socket_path = dir.path().join("daemon.sock");
    let discovery_path = dir.path().join("socket-path");

    let listener = Listener::bind(socket_path.clone(), discovery_path.clone())
        .await
        .unwrap();

    let content = std::fs::read_to_string(&discovery_path).unwrap();
    let trimmed = content.trim_end_matches('\n');
    assert_eq!(trimmed, socket_path.to_str().unwrap());

    let mode = std::fs::metadata(&discovery_path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);

    drop(listener);
    assert!(
        !discovery_path.exists(),
        "discovery file should be removed on drop"
    );
    assert!(
        !socket_path.exists(),
        "socket file should be removed on drop"
    );
}

#[tokio::test]
async fn second_bind_after_drop_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let socket_path = dir.path().join("daemon.sock");
    let discovery_path = dir.path().join("socket-path");

    let l1 = Listener::bind(socket_path.clone(), discovery_path.clone())
        .await
        .unwrap();
    drop(l1);

    let l2 = Listener::bind(socket_path.clone(), discovery_path.clone())
        .await
        .expect("second bind after clean drop should succeed");
    drop(l2);
}

#[tokio::test]
async fn stale_socket_recovered_via_retry() {
    let dir = tempfile::tempdir().unwrap();
    let socket_path = dir.path().join("daemon.sock");
    let discovery_path = dir.path().join("socket-path");

    // Simulate a crashed prior daemon: bind, then leak the socket file.
    let l1 = Listener::bind(socket_path.clone(), discovery_path.clone())
        .await
        .unwrap();
    // Forget the listener so Drop doesn't unlink the socket. After this, the
    // path on disk still exists (no live process is bound to it).
    std::mem::forget(l1);
    assert!(
        socket_path.exists(),
        "test setup: stale socket should exist"
    );

    // Fresh bind should EADDRINUSE → unlink → retry → succeed.
    let l2 = Listener::bind(socket_path.clone(), discovery_path.clone())
        .await
        .expect("bind should recover from a stale socket");
    drop(l2);
}
