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
//!
//! The second test is the `--tmux` reattach (`proxenos-test-client
//! sandbox attach --tmux`), the drive shared with its two Linux twins in
//! `attach_live_e2e.rs` (`common::drive_live_tmux_reattach`). It is gated
//! like the other AVF suites, on
//! `PROXENOS_LIVE_AVF_TESTS`, and probes the guest for tmux first (a
//! prebuilt image from before tmux skips with that reason). Run it with
//! `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` UNSET so the embedded image is
//! rebuilt with tmux in it:
//!   PROXENOS_LIVE_AVF_TESTS=1 cargo nextest run -p proxenos-daemon --test integration live_macos_tmux --no-capture

#![cfg(target_os = "macos")]

use crate::common::*;
use anyhow::Result;
use proxenos_proto::sandbox as sbx;

/// AVF requires Apple Silicon. The other prerequisites (a signed
/// `proxd`, a non-empty embedded guest image) surface as the create
/// failing and self-skip there.
fn macos_skip_reason() -> Option<&'static str> {
    if !cfg!(target_arch = "aarch64") {
        return Some("AVF requires Apple Silicon (aarch64)");
    }
    None
}

/// The AVF suites' opt-in (`sandbox_live_e2e_macos`): they boot real
/// microVMs, so the default run skips them.
fn avf_opt_in_skip_reason() -> Option<&'static str> {
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        return Some("opt-in: set PROXENOS_LIVE_AVF_TESTS=1 to run the live AVF microVM suite");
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

/// `--tmux` reattach on the AVF tier (the drive: `common::
/// drive_live_tmux_reattach`). The socket goes in `/run`: `/` and `/tmp`
/// are read-only in this guest, and `/run` is its writable tmpfs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_tmux_session_survives_a_dropped_attach() -> Result<()> {
    let test_name = "live_macos_tmux_session_survives_a_dropped_attach";
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason().or_else(avf_opt_in_skip_reason) {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_tmux_reattach(
        sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm,
        "native_macos_vm",
        ["-S", "/run/proxenos-tmux-t.sock"],
        test_name,
    )
    .await
}
