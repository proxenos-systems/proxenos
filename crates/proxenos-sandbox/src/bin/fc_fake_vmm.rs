// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `fc-fake-vmm` — a stand-in for the `firecracker` binary, used ONLY
//! by `FirecrackerBackend`'s hermetic integration tests (byzantion/8.1)
//! so the full create→configure→spawn→killpg lifecycle runs with NO
//! KVM and NO real VMM.
//!
//! It answers exactly the two surfaces the backend touches:
//!
//! - `--version` → prints a line carrying the pinned version substring
//!   and exits 0 (so a probe, if a test runs one, is satisfied).
//! - `--api-sock <path>` → binds a `UnixListener` at `<path>` and
//!   answers every request with `204 No Content`, then stays alive
//!   (blocked in `accept`) as the "running VM" the test can `killpg`.
//!
//! It never binds the guest-side vsock muxes (`v.sock_5200x`) — those
//! belong to the backend — and it never reads the guest image paths
//! the backend PUTs (it just 204s them). The test drives the guest
//! side of the control mux itself.

#[cfg(unix)]
fn main() {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixListener;

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        // Must carry the pinned line the probe checks for.
        println!("Firecracker v1.16.1-fake");
        return;
    }

    let api_sock = args
        .iter()
        .position(|a| a == "--api-sock")
        .and_then(|i| args.get(i + 1))
        .expect("fc-fake-vmm requires --api-sock <path>");

    let listener = UnixListener::bind(api_sock).expect("bind fake API socket");
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        // One read captures the small request; we do not validate it —
        // the backend's request shape is unit-tested in `fc_api`.
        let mut buf = [0u8; 8192];
        let _ = stream.read(&mut buf);
        let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\n\r\n");
        // Drop closes the connection — the backend reads to EOF.
    }
}

#[cfg(not(unix))]
fn main() {
    // The Firecracker backend and its tests are Linux-only; this stub
    // exists so the crate's integration test can name it via
    // CARGO_BIN_EXE. On non-unix it is never invoked.
    eprintln!("fc-fake-vmm is a unix-only test helper");
    std::process::exit(1);
}
