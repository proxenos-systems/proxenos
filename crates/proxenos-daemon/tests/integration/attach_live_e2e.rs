// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/phase-8 milestone 8.1 LIVE end-to-end test (Linux half): a
//! real interactive PTY session against a real youki container
//! through a real `proxd` — attach `/bin/sh` over the tag-91
//! mode-switched connection, type, resize, interrupt with the 0x03
//! byte, propagate the in-guest exit code, and prove the
//! SIGHUP-on-client-disconnect hangup; then the audit story
//! (exec_started{tty} ×2, both terminal outcomes, chain verify). The
//! drive is backend-neutral (`common::drive_live_pty_attach`); this
//! file contributes the platform gate and the expected kind. The
//! macOS twin is `attach_live_e2e_macos.rs`.
//!
//! Prerequisites: opt-in via `PROXENOS_LIVE_PTY_TESTS` (the drive
//! gates on it — see `common::live_pty_skip_reason`), PLUS a `proxd`
//! with a non-empty embedded base image and a host where unprivileged
//! containers AND the in-container PTY substrate stand up (the x86_64
//! devbox per the recorded dev-loop division). The opt-in gate exists
//! because hosted rootless CI creates the sandbox fine but cannot
//! stand up the in-guest PTY — a gap not reproducible on the devbox
//! (`docs/future/0052`); leaving the var unset keeps `ubuntu-latest`
//! green. To run for real:
//!   PROXENOS_LIVE_PTY_TESTS=1 cargo test -p proxenos-daemon --test integration attach_live_e2e -- --nocapture
//!
//! The Firecracker twin of the PTY drive needs no such opt-in: a micro-VM has its
//! PTYs from its own kernel. It gives up like the tier's other live tests, below.
//!
//! The two `--tmux` reattach twins of the AVF test (`common::
//! drive_live_tmux_reattach`) name the server `-L proxenos-t`, as the client
//! does on Linux: tmux's own 0700 `/tmp/tmux-0/`, in the writable `/tmp`
//! tmpfs of both Linux tiers. The container one is gated like the PTY drive (and
//! needs a base image with tmux); the Firecracker one, like the other
//! micro-VM live arms, skips when the tier cannot be created (it needs KVM,
//! `PROXENOS_FIRECRACKER_BINARY` and a proxd built with
//! `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` pointing at a guest with
//! tmux), and fails instead under `PROXENOS_REQUIRE_FIRECRACKER_TIER`, which
//! the self-hosted guests set.

#![cfg(target_os = "linux")]

use crate::common::*;
use anyhow::Result;
use proxenos_proto::sandbox as sbx;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_linux_pty_attach_interactive_session() -> Result<()> {
    let _serial = serial_guard().await;
    drive_live_pty_attach("native_linux", "live_linux_pty_attach_interactive_session").await
}

/// The same drive on the Firecracker micro-VM tier.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_pty_attach_interactive_session() -> Result<()> {
    let _serial = serial_guard().await;
    drive_live_pty_attach("native_linux_vm", "live_fc_pty_attach_interactive_session").await
}

/// `--tmux` reattach on the container tier (youki).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_linux_tmux_session_survives_a_dropped_attach() -> Result<()> {
    let test_name = "live_linux_tmux_session_survives_a_dropped_attach";
    let _serial = serial_guard().await;
    if let Some(reason) = live_pty_skip_reason().or_else(kernel_skip_reason) {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_tmux_reattach(
        sbx::SandboxKindRequestProto::SandboxKindRequestNative,
        "native_linux",
        ["-L", "proxenos-t"],
        test_name,
    )
    .await
}

/// `--tmux` reattach on the Firecracker micro-VM tier, whose `/tmp` is the
/// backend's own tmpfs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_tmux_session_survives_a_dropped_attach() -> Result<()> {
    let _serial = serial_guard().await;
    drive_live_tmux_reattach(
        sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm,
        "native_linux_vm",
        ["-L", "proxenos-t"],
        "live_fc_tmux_session_survives_a_dropped_attach",
    )
    .await
}

/// The PTY hardening checks on the container tier: `/dev/tty` in an attach,
/// the `/tmp` and devpts mount options. Gated like the PTY drive.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_linux_pty_tty_hardening() -> Result<()> {
    let test_name = "live_linux_pty_tty_hardening";
    let _serial = serial_guard().await;
    if let Some(reason) = live_pty_skip_reason().or_else(kernel_skip_reason) {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_pty_tty_hardening(
        sbx::SandboxKindRequestProto::SandboxKindRequestNative,
        "native_linux",
        false,
        test_name,
    )
    .await
}

/// The same on the Firecracker tier, plus the in-guest seccomp filter's
/// EPERM for `TIOCSTI`, `TIOCCONS` and `TIOCLINUX`. An exec here is guest
/// root but holds no capability (`docs/future/0182`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_pty_tty_hardening() -> Result<()> {
    let _serial = serial_guard().await;
    drive_live_pty_tty_hardening(
        sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm,
        "native_linux_vm",
        true,
        "live_fc_pty_tty_hardening",
    )
    .await
}
