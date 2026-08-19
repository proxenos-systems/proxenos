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
//! MEASURED, and a limit on what this can assert: tokio's readiness is
//! edge-driven, and a failed `accept` CONSUMES the edge that carried the
//! queued connection. A raw `tokio::net::UnixListener` with two queued peers
//! and a full table returns `EMFILE` twice, immediately, and is then Pending
//! forever — freeing a descriptor does NOT revive it, because neither kqueue
//! nor epoll re-reports a backlog that never went empty. So the retry cannot
//! recover an ALREADY-queued peer; it recovers on the next arrival, which is
//! what the second half of this test drives. See the commit body.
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
/// must not poison the listener: the accept loop absorbs `EMFILE`, counts it,
/// backs off, and serves normally again once descriptors are available.
#[tokio::test]
async fn uds_accept_absorbs_descriptor_exhaustion_instead_of_failing_its_caller() {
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

    // 1. The caller is never handed the EMFILE. Pre-fix this returns
    //    `Err(EMFILE)` in microseconds; post-fix the loop absorbs it and keeps
    //    waiting, so the only way out is our own budget.
    match tokio::time::timeout(Duration::from_millis(600), listener.accept()).await {
        Err(_elapsed) => {}
        Ok(Ok(_)) => panic!("the descriptor table was full; accept must not have succeeded"),
        Ok(Err(e)) => {
            panic!("accept(2) failure propagated to the caller instead of being absorbed: {e}")
        }
    }
    assert!(
        listener.rejected_count() >= 1,
        "an absorbed accept failure must still be counted, not swallowed silently"
    );

    // 2. And the listener is not poisoned by it. Restore the table, then make
    //    a NEW connection — the arrival is what re-arms readiness (see the
    //    module doc) — and the loop serves it, peer-cred check and all.
    drop(hogs);
    setrlimit(
        Resource::Nofile,
        Rlimit {
            current: hard,
            maximum: hard,
        },
    )
    .unwrap();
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
