// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Live HCS binding smoke test (v1.0/phase-12 M12.2).
//!
//! Boots a throwaway Linux UVM from a staged kernel + initramfs, then proves the
//! binding end to end in the **production host-listen direction** (the host
//! `HvSocketListener::bind`/`accept`s; the guest `/init` connects out — the
//! inverse of the spike, which had the host connect to a guest echo server):
//! create -> start -> HvSocket round-trip -> shutdown. This also resolves the
//! host-listen addressing the spike did not cover (whether a specific-`VmId` bind
//! works, and the `getpeername`-derived peer `VmId`).
//!
//! Windows-only and **opt-in** (`PROXENOS_RUN_WINDOWS_HCS_TESTS=1`), mirroring the
//! M12.1 `windows_seam` + the macOS AVF suites: it runs on the Windows fleet box
//! (Mjolnir) under an elevated token (`HcsCreateComputeSystem` requires it), not
//! in the cross-platform gate. When opt-in but the staged artifacts are missing it
//! **panics loudly** rather than self-skipping — a misconfigured run must fail, not
//! green-falsely. The pure logic (document builder, service GUID, GUID conversion)
//! is covered by cross-platform unit tests that always run.
//!
//! The UVM-boot machinery (bind-before-start, scoped SDDL) lives in `common`; this
//! test passes no cmdline token, so its guest wire stream is the original
//! marker-only sequence (`hvsocket_async` exercises the M12.3 frame mode).
//!
//! Build + stage the guest artifacts per `tests/guest/README.md`.

#![cfg(windows)]

use std::io::Read;
use std::time::Duration;

use crate::common::{self, SMOKE_MARKER};

/// Boot a throwaway UVM, accept the guest's HvSocket control connection, verify the
/// stamped `VmId` + the marker round-trip, then shut down.
#[tokio::test]
async fn boot_accept_roundtrip_shutdown() {
    if !common::opt_in() {
        eprintln!("skipping boot_accept_roundtrip: set PROXENOS_RUN_WINDOWS_HCS_TESTS=1");
        return;
    }
    // Marker-only mode (no cmdline token) — byte-identical to the original M12.2 wire.
    let (cs, listener, id) = common::boot_uvm("");

    let accepted = tokio::time::timeout(Duration::from_secs(90), listener.accept())
        .await
        .expect("guest connected within 90s (host-listen addressing held)")
        .expect("accept");

    assert_eq!(
        accepted.vm_id(),
        id,
        "the hypervisor-stamped peer VmId must equal the compute-system id"
    );

    let owned = accepted.into_owned_socket();
    let mut stream = std::net::TcpStream::from(owned);
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("set_read_timeout");
    let mut buf = [0u8; 256];
    let n = stream.read(&mut buf).expect("read guest marker");
    let received = String::from_utf8_lossy(&buf[..n]);
    assert!(
        received.contains(SMOKE_MARKER),
        "expected {SMOKE_MARKER:?} from the guest, got {received:?}"
    );

    // Closing the accepted socket lets the guest see EOF and power off; exercise the
    // graceful shutdown path (best-effort — a minimal guest may have already
    // stopped), then close the handle (terminates via ShouldTerminateOnLastHandleClosed).
    drop(stream);
    let _ = cs.shutdown();
    cs.close();
}
