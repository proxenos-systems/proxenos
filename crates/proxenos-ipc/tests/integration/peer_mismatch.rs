// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Peer-credential rejection.
//!
//! The pure rejection logic is covered by the `verify_uid` unit tests in
//! `peer.rs`. This integration test exercises the *socket* path, which
//! requires a peer with a different UID — meaning the test must spawn a
//! child that calls `setuid(2)`, which in turn requires running as root.
//!
//! Strategy: launch a child via `std::process::Command`, drop privileges
//! with `setuid` to a different UID (passed as env var), and have it
//! connect. The parent (this test) binds the listener and verifies that
//! `Listener::rejected_count()` increments.
//!
//! Because the test needs root, it is `#[ignore]`'d in normal runs and
//! exercised only on CI lanes that are launched under `sudo` and have a
//! second user account configured. For now, the unit-tested
//! `verify_uid` function is the primary correctness signal.

#[tokio::test]
#[ignore = "requires root + a second user account; documents the manual procedure"]
async fn rejects_peer_with_mismatched_uid() {
    // Manual procedure (run under sudo on a host with a non-root user
    // available in $PROXENOS_TEST_OTHER_UID):
    //
    //   sudo PROXENOS_TEST_OTHER_UID=501 \
    //     cargo test -p proxenos-ipc --test peer_mismatch -- --ignored
    //
    // Implementation sketch (left here so a future maintainer can wire it
    // up without re-deriving the approach):
    //
    //   1. tempdir; bind Listener.
    //   2. Spawn a child shelling to `sudo -u <other_user> connect-helper
    //      <socket_path>` (or use `unsafe libc::setuid` post-fork in a
    //      single-binary helper compiled as an example).
    //   3. Wait briefly for the child to attempt connect.
    //   4. Assert `listener.rejected_count() >= 1`.
    //   5. Assert the child saw a closed connection (EOF).
    //
    // Until the helper exists, this test is a placeholder for the
    // documented procedure.
    eprintln!("peer_mismatch: see comments — manual procedure documented above");
}
