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
//! (`docs/future/0021`); leaving the var unset keeps `ubuntu-latest`
//! green. To run for real:
//!   PROXENOS_LIVE_PTY_TESTS=1 cargo test -p proxenos-daemon --test integration attach_live_e2e -- --nocapture

#![cfg(target_os = "linux")]

use crate::common::*;
use anyhow::Result;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_linux_pty_attach_interactive_session() -> Result<()> {
    let _serial = serial_guard().await;
    drive_live_pty_attach("native_linux", "live_linux_pty_attach_interactive_session").await
}
