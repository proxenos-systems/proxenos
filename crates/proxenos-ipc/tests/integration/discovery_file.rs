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
async fn a_socket_left_by_an_ended_daemon_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let socket_path = dir.path().join("daemon.sock");
    let discovery_path = dir.path().join("socket-path");

    // What a killed daemon leaves: the standard library's listener closes
    // without deleting its file.
    drop(std::os::unix::net::UnixListener::bind(&socket_path).unwrap());
    assert!(socket_path.exists(), "INSTRUMENT: the file is left");

    let l2 = Listener::bind(socket_path.clone(), discovery_path.clone())
        .await
        .expect("a socket that nothing listens on is replaced");
    tokio::net::UnixStream::connect(&socket_path)
        .await
        .expect("the new listener answers");
    drop(l2);
}
