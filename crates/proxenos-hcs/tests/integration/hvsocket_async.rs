// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Resolves the M12.3 empirical transport question (v1.0/phase-12): does tokio's
//! reactor drive a real `AF_HYPERV` socket adopted via `tokio::net::TcpStream::from_std`?
//! (tokio-on-Windows is mio's `\Device\Afd` readiness polling — the driver under
//! every WinSock socket — not classic overlapped IOCP completion; AFD sits under all
//! address families, so AF_HYPERV may or may not report readiness like AF_INET.)
//!
//! Two opt-in, Windows-only live-UVM tests (`PROXENOS_RUN_WINDOWS_HCS_TESTS=1`), each
//! booting its own throwaway guest in `proxenos.smoke=frame` mode (the guest prefixes
//! an empty length-delimited prost frame `00 00 00 00` before the marker):
//!
//!  1. [`iocp_reactor_drives_hvsocket_raw`] — the cheapest decisive probe: adopt the
//!     accepted socket as a bare `tokio::net::TcpStream` (the identical `from_std`
//!     prefix `from_owned_hvsocket` uses) and drive an async read **and** write. If
//!     both complete, the reactor drives `AF_HYPERV` — so the `Connection` path will
//!     too. A hung op trips the inner timeout; a failed registration trips `from_std`.
//!  2. [`connection_from_owned_hvsocket_roundtrip`] — the real proof: the full
//!     `proxenos_ipc::Connection::from_owned_hvsocket` length-delimited prost
//!     round-trip over that same kind of socket.
//!
//! Runs on the Windows fleet box (Mjolnir) under an elevated token, not in the
//! cross-platform gate; panics loudly (never green-falsely) when opted-in but the
//! staged artifacts are missing. Build + stage the guest per `tests/guest/README.md`.

#![cfg(windows)]

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use proxenos_ipc::Connection;
use proxenos_proto::ipc::{PingRequest, PingResponse};

use crate::common::{self, SMOKE_MARKER};

/// Step 1 — the decisive diagnostic. Adopt the real accepted `AF_HYPERV` socket as a
/// bare `tokio::net::TcpStream` (the same `from_std`/`set_nonblocking` prefix
/// `from_owned_hvsocket` uses) and prove an async read AND write both complete.
/// Read-readiness alone is not decisive — drive a write too (the guest's drain loop
/// absorbs it).
#[tokio::test]
async fn iocp_reactor_drives_hvsocket_raw() {
    if !common::opt_in() {
        eprintln!(
            "skipping iocp_reactor_drives_hvsocket_raw: set PROXENOS_RUN_WINDOWS_HCS_TESTS=1"
        );
        return;
    }
    let (cs, listener, _id) = common::boot_uvm("proxenos.smoke=frame");

    let accepted = tokio::time::timeout(Duration::from_secs(90), listener.accept())
        .await
        .expect("guest connected within 90s")
        .expect("accept");

    // Adopt the real AF_HYPERV socket exactly as `from_owned_hvsocket` does.
    let std_stream = std::net::TcpStream::from(accepted.into_owned_socket());
    std_stream.set_nonblocking(true).expect("set_nonblocking");
    let mut stream = tokio::net::TcpStream::from_std(std_stream)
        .expect("tokio TcpStream::from_std accepts an AF_HYPERV socket");

    // Loop-accumulate: a stream socket may split the guest's writes across reads. The
    // guest (frame mode) sends `00 00 00 00` then the marker; we look for the marker.
    let mut acc: Vec<u8> = Vec::new();
    let read_outcome = tokio::time::timeout(Duration::from_secs(30), async {
        let mut buf = [0u8; 256];
        loop {
            let n = stream
                .read(&mut buf)
                .await
                .expect("async read over AF_HYPERV");
            if n == 0 {
                break; // EOF before the marker
            }
            acc.extend_from_slice(&buf[..n]);
            if String::from_utf8_lossy(&acc).contains(SMOKE_MARKER) {
                break;
            }
        }
    })
    .await;
    read_outcome.expect("async read completed within 30s (the reactor drives AF_HYPERV reads)");
    assert!(
        String::from_utf8_lossy(&acc).contains(SMOKE_MARKER),
        "expected {SMOKE_MARKER:?} via async read, got {:?}",
        String::from_utf8_lossy(&acc)
    );

    // Prove write-readiness too — the guest drains-and-discards until EOF.
    stream
        .write_all(b"ack")
        .await
        .expect("async write over AF_HYPERV (the reactor drives writes)");
    stream.flush().await.expect("async flush");

    drop(stream);
    let _ = cs.shutdown();
    cs.close();
}

/// Step 2 — the real proof / deliverable: a full `Connection` round-trip over a real
/// `AF_HYPERV` socket. The guest (frame mode) sends an empty length-delimited
/// `PingRequest` frame (`00 00 00 00`); the host adopts via `from_owned_hvsocket`,
/// `recv`s it (the trailing marker bytes stay buffered, unread), then `send`s a
/// `PingResponse` the guest drains.
#[tokio::test]
async fn connection_from_owned_hvsocket_roundtrip() {
    if !common::opt_in() {
        eprintln!(
            "skipping connection_from_owned_hvsocket_roundtrip: set PROXENOS_RUN_WINDOWS_HCS_TESTS=1"
        );
        return;
    }
    let (cs, listener, id) = common::boot_uvm("proxenos.smoke=frame");

    let accepted = tokio::time::timeout(Duration::from_secs(90), listener.accept())
        .await
        .expect("guest connected within 90s")
        .expect("accept");

    let (sock, vm_id) = accepted.into_parts();
    let mut conn = Connection::from_owned_hvsocket(sock, vm_id)
        .expect("from_owned_hvsocket adopts a real AF_HYPERV socket");
    assert_eq!(
        conn.peer().vm_id,
        Some(id),
        "Connection records the hypervisor-stamped peer VmId"
    );
    assert!(conn.peer().cid.is_none());

    // The empty `PingRequest` frame the guest sent (`00 00 00 00`).
    let req = tokio::time::timeout(Duration::from_secs(30), conn.recv::<PingRequest>())
        .await
        .expect("recv completed within 30s (Connection drives AF_HYPERV)")
        .expect("recv");
    assert!(req.is_some(), "received the empty PingRequest frame");

    // Prove the write direction — the guest drains-and-discards until EOF.
    conn.send(&PingResponse {
        daemon_version: "hvsocket-frame".into(),
        sandbox_unavailable_reason: None,
    })
    .await
    .expect("send PingResponse over AF_HYPERV");

    drop(conn);
    let _ = cs.shutdown();
    cs.close();
}
