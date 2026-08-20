// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The UDS accept loop under a genuinely exhausted descriptor table (R41).
//!
//! `accept_unix` used to propagate every non-`WouldBlock` `accept(2)` error to
//! its caller. The daemon's `select!` arm logged "accept failed; continuing"
//! and immediately re-polled, so under the sustained connection load that
//! CAUSES `EMFILE` each new arrival bought one more immediate failure and one
//! more log line — an unbounded spin exactly when the daemon is least able to
//! afford it. The named-pipe arm was hardened against this class in `69193ee`;
//! the two Unix arms were not.
//!
//! Forcing the real condition is cheap and hermetic here because
//! **cargo-nextest runs every test in its own process**: this test lowers its
//! OWN `RLIMIT_NOFILE`, exhausts it, and no other test can see either. Nothing
//! is mocked — the kernel returns the real `EMFILE`.
//!
//! A failed `accept` can consume both the readiness edge and (on macOS) the
//! queued connection itself. Production therefore keeps one emergency file
//! descriptor: it closes that reserve immediately around every accept syscall,
//! guaranteeing the queued peer can be adopted even when the table is otherwise
//! full. The reserve is reopened synchronously when capacity allows.
//!
//! The vsock arm shares the same `absorb_accept_error` body, so its
//! classification is covered here and by `listener::accept_fault_tests`; a
//! vsock listener needs a real `AF_VSOCK` device and has no hermetic twin.

#![cfg(unix)]

use std::os::fd::AsRawFd;
use std::time::Duration;

use proxenos_ipc::{Connection, Listener};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use tempfile::TempDir;

/// Open `/dev/null` handles until the process descriptor table is full,
/// returning them (drop to free). The caller must have lowered the soft limit
/// first, or this would try to open a very large number of files.
fn exhaust_descriptors() -> Vec<std::fs::File> {
    let mut hogs = Vec::new();
    while hogs.len() < 4096 {
        match std::fs::File::open("/dev/null") {
            Ok(f) => hogs.push(f),
            Err(_) => return hogs,
        }
    }
    panic!("could not exhaust the descriptor table under the lowered soft limit");
}

/// A full descriptor table must not be handed to the caller as an error, and
/// must not poison the listener: the reserved slot admits the queued peer, and
/// the next accept serves normally again once descriptors are available.
#[tokio::test]
async fn uds_accept_reserves_a_descriptor_and_recovers_the_queued_peer() {
    let tmp = TempDir::new().unwrap();
    let socket = tmp.path().join("proxenos.sock");
    let discovery = tmp.path().join("socket-path");

    // Everything that needs a descriptor is opened BEFORE the squeeze: the
    // listener, and a client already connected and waiting in the backlog.
    // Only the `accept(2)` itself is left to fail.
    let listener = Listener::bind(socket.clone(), discovery).await.unwrap();
    let _early = Connection::connect(&socket).await.unwrap();

    // Squeeze: a ceiling a few descriptors above what we already hold. A fresh
    // descriptor's number is the cheapest portable estimate of the current
    // high-water mark. Descriptors already open above a lowered soft limit
    // stay usable (POSIX), so this only affects NEW ones.
    let hard = getrlimit(Resource::Nofile).maximum;
    let probe = std::fs::File::open("/dev/null").unwrap();
    let ceiling = probe.as_raw_fd() as u64 + 8;
    drop(probe);
    setrlimit(
        Resource::Nofile,
        Rlimit {
            current: Some(ceiling),
            maximum: hard,
        },
    )
    .unwrap();
    let hogs = exhaust_descriptors();
    assert!(
        std::fs::File::open("/dev/null").is_err(),
        "the descriptor table must actually be full before we accept"
    );

    // 1. The caller is never handed EMFILE and the already-queued peer is not
    // lost. The emergency descriptor is the one slot the accepted stream uses.
    let (peer, accepted) = tokio::time::timeout(Duration::from_millis(600), listener.accept())
        .await
        .expect("the reserved descriptor must make accept complete")
        .expect("descriptor exhaustion must not escape the listener");
    assert_eq!(peer.uid, rustix::process::getuid().as_raw());

    // 2. And consuming the reserve does not poison the listener. Restore the
    // table, let the next accept reopen its reserve, and serve another peer.
    drop(hogs);
    setrlimit(
        Resource::Nofile,
        Rlimit {
            current: hard,
            maximum: hard,
        },
    )
    .unwrap();
    drop(accepted);
    let _late = Connection::connect(&socket).await.unwrap();
    let (peer, _conn) = tokio::time::timeout(Duration::from_secs(10), listener.accept())
        .await
        .expect("the listener must serve again once descriptors are available")
        .expect("and must not surface a stale error");
    assert_eq!(
        peer.uid,
        rustix::process::getuid().as_raw(),
        "the recovered connection is still peer-cred verified"
    );
}
