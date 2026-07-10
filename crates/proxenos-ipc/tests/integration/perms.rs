// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The bound socket file must be mode 0600 (per Phase 1 acceptance criterion 10).

use proxenos_ipc::Listener;
use std::os::unix::fs::PermissionsExt;

#[tokio::test]
async fn socket_file_is_mode_0600() {
    let dir = tempfile::tempdir().unwrap();
    let socket_path = dir.path().join("daemon.sock");
    let discovery_path = dir.path().join("socket-path");

    let listener = Listener::bind(socket_path.clone(), discovery_path)
        .await
        .unwrap();

    let mode = std::fs::metadata(&socket_path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "socket should be 0600, got {mode:o}");

    drop(listener);
}
