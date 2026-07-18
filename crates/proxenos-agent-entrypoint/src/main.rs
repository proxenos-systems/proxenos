// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Proxenos agent entrypoint: PID 1 of every native-Linux sandbox.
//!
//! Real logic lives in the crate's library (`lib.rs` → `linux.rs`); this
//! binary is a thin shim so `cargo build --workspace` produces the
//! sandbox-internal executable while the library target stays available
//! for the `proxenos-sandbox` lockstep test (see
//! [`proxenos_agent_entrypoint::SECCOMP_ALLOWLIST`]).
//!
//! Statically linked via `--target x86_64-unknown-linux-musl` (Linux
//! container base image + the Firecracker micro-VM guest) or
//! `--target aarch64-unknown-linux-musl` (macOS AVF guest image) plus the
//! `+crt-static` rustflag in this crate's `.cargo/config.toml`. macOS
//! sandboxes run this binary only *inside* their Linux guest VM, never on
//! the host.

#[cfg(target_os = "linux")]
fn main() {
    proxenos_agent_entrypoint::run();
}

#[cfg(not(target_os = "linux"))]
fn main() {
    // Unreachable in production: this binary is sandbox-internal and never
    // runs on macOS hosts. The stub exists only so `cargo build
    // --workspace` succeeds on non-Linux hosts.
    eprintln!(
        "proxenos-agent-entrypoint: this binary is Linux-only \
         (sandbox-internal). macOS sandboxes ship a separate \
         VM-internal entrypoint via the AVF guest image."
    );
    std::process::exit(1);
}
