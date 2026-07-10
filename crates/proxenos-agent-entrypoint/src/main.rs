// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Proxenos agent entrypoint: PID 1 of every native-Linux
//! sandbox.
//!
//! Real logic lives in `linux.rs`; this dispatcher exists
//! solely so `cargo build --workspace` succeeds on
//! non-Linux hosts. macOS sandboxes (Phase 4.5+) ship a
//! separate VM-internal entrypoint via the AVF guest image,
//! not this binary.
//!
//! Statically linked via `--target x86_64-unknown-linux-musl`
//! plus the `+crt-static` rustflag in this crate's
//! `.cargo/config.toml` for the actual sandbox-internal
//! deployment.

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
fn main() {
    linux::run();
}

#[cfg(not(target_os = "linux"))]
fn main() {
    // Unreachable in production: this binary is sandbox-
    // internal and never runs on macOS hosts. The stub
    // exists only so `cargo build --workspace` succeeds.
    eprintln!(
        "proxenos-agent-entrypoint: this binary is Linux-only \
         (sandbox-internal). macOS sandboxes ship a separate \
         VM-internal entrypoint via the AVF guest image."
    );
    std::process::exit(1);
}
