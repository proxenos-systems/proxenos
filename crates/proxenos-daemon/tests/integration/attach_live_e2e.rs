// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/phase-8 milestone 8.1 LIVE end-to-end test (Linux half): a
//! real interactive PTY session against a real Firecracker micro-VM
//! through a real `proxd` — attach `/bin/sh` over the tag-91
//! mode-switched connection, type, resize, interrupt with the 0x03
//! byte, propagate the in-guest exit code, and prove the
//! SIGHUP-on-client-disconnect hangup; then the audit story
//! (exec_started{tty} ×2, both terminal outcomes, chain verify). The
//! drive is backend-neutral (`common::drive_live_pty_attach`); this
//! file contributes the expected kind. The macOS twin is
//! `attach_live_e2e_macos.rs`.
//!
//! The tests skip where the tier cannot be created (it needs KVM,
//! `PROXENOS_FIRECRACKER_BINARY` and a proxd built with
//! `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE`), and fail instead under
//! `PROXENOS_REQUIRE_FIRECRACKER_TIER`, which the self-hosted guests set.
//!
//! The `--tmux` reattach twin of the AVF test (`common::
//! drive_live_tmux_reattach`) names the server `-L proxenos-t`, as the client
//! does on Linux: tmux's own 0700 `/tmp/tmux-0/`, in the guest's writable
//! `/tmp` tmpfs. Its guest must have tmux.

#![cfg(target_os = "linux")]

use crate::common::*;
use anyhow::Result;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_pty_attach_interactive_session() -> Result<()> {
    let _serial = serial_guard().await;
    drive_live_pty_attach("native_linux_vm", "live_fc_pty_attach_interactive_session").await
}

/// `--tmux` reattach on the Firecracker micro-VM tier, whose `/tmp` is the
/// backend's own tmpfs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_tmux_session_survives_a_dropped_attach() -> Result<()> {
    let _serial = serial_guard().await;
    drive_live_tmux_reattach(
        "native_linux_vm",
        ["-L", "proxenos-t"],
        "live_fc_tmux_session_survives_a_dropped_attach",
    )
    .await
}

/// The PTY hardening checks: `/dev/tty` in an attach, the `/tmp` and devpts
/// mount options, and the in-guest seccomp filter's EPERM for `TIOCSTI`,
/// `TIOCCONS` and `TIOCLINUX`. An exec here is guest root but holds no
/// capability (`docs/future/0182`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_pty_tty_hardening() -> Result<()> {
    let _serial = serial_guard().await;
    drive_live_pty_tty_hardening("native_linux_vm", "live_fc_pty_tty_hardening").await
}
