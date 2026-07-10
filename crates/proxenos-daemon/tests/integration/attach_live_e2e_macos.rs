// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/phase-8 milestone 8.1 LIVE end-to-end test (macOS AVF half):
//! a real interactive PTY session against a real AVF VM through a
//! real `proxd`, with the PTY frames riding the per-VM control vsock
//! (52000) — no new port, the control-frame extension path the
//! invariant prescribes. Same drive as the Linux twin
//! (`attach_live_e2e.rs`): attach `/bin/sh`, echo round trip,
//! winsize + live resize, the 0x03 interrupt, exit-code propagation,
//! SIGHUP-on-disconnect, audit + chain.
//!
//! Prerequisites (else self-skip, keeping `cargo test --workspace`
//! green): opt-in via `PROXENOS_LIVE_PTY_TESTS` (the shared drive gates
//! on it — see `common::live_pty_skip_reason`); Apple Silicon; a
//! `proxd` with a non-empty embedded guest image; the ad-hoc signing
//! the harness applies before spawn. To run for real:
//!   PROXENOS_LIVE_PTY_TESTS=1 cargo test -p proxenos-daemon --test integration attach_live_e2e_macos -- --nocapture

#![cfg(target_os = "macos")]

use crate::common::*;
use anyhow::Result;

/// AVF requires Apple Silicon. The other prerequisites (a signed
/// `proxd`, a non-empty embedded guest image) surface as the create
/// failing and self-skip there.
fn macos_skip_reason() -> Option<&'static str> {
    if !cfg!(target_arch = "aarch64") {
        return Some("AVF requires Apple Silicon (aarch64)");
    }
    None
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_pty_attach_interactive_session() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_pty_attach_interactive_session: {reason}");
        return Ok(());
    }
    drive_live_pty_attach(
        "native_macos_vm",
        "live_macos_pty_attach_interactive_session",
    )
    .await
}
