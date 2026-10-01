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
//! sandbox attach --tmux`): tmux ships in the macOS guest image only, so
//! it has no Linux twin. Run it with `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE`
//! UNSET so the embedded image is rebuilt with tmux in it.

#![cfg(target_os = "macos")]

use crate::common::*;
use anyhow::Result;
use proxenos_capabilities::{CapabilityGrant, encode_grant};
use std::time::Duration;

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

/// The argv `sandbox attach --tmux t` runs (crates/proxenos-test-client
/// `attach_argv`): the socket under `/run`, the guest's one tmpfs.
const TMUX_ATTACH: &[&str] = &[
    "tmux",
    "-S",
    "/run/proxenos-tmux-t.sock",
    "new-session",
    "-A",
    "-s",
    "t",
];

/// `--tmux` reattach: attach into a tmux session, set a variable in the
/// pane's shell, DROP the connection (the entrypoint hangs the tmux client
/// up, exactly as closing a terminal does), attach again with the same
/// argv, and read the variable back. Only the SAME shell in the SAME tmux
/// server has it — a hangup that took the server down would make
/// `new-session -A` start a fresh one, where the variable is unset. (A
/// background process is no marker: it can outlive a dead server.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_tmux_session_survives_a_dropped_attach() -> Result<()> {
    let test_name = "live_macos_tmux_session_survives_a_dropped_attach";
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason().or_else(live_pty_skip_reason) {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;
    let mut limits = minimal_limits();
    limits.wall_time_ms = 180_000;
    let Some((sandbox_id, _exec_cap)) = create_live(
        &mut d,
        &lifecycle_cap,
        vec![daemon_socket_mount()],
        vec![],
        limits,
        "tmux-reattach",
    )
    .await?
    else {
        eprintln!("skipping {test_name}: sandbox create unavailable on this host");
        return Ok(());
    };
    let summary = sandbox_get(&mut d, &sandbox_id).await?;
    anyhow::ensure!(
        summary.kind == "native_macos_vm",
        "expected native_macos_vm, got {}",
        summary.kind
    );
    let socket_path = wait_for_discovery_file(
        &d.state_dir.path().join("socket-path"),
        Duration::from_secs(5),
    )
    .await?;
    let exec_grant = encode_grant(&CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![summary.name.clone()],
    });

    // 1. First attach: start the session, set the marker in the pane's
    //    shell. The quotes split every needle, so the line discipline's
    //    echo of OUR input can never satisfy a read.
    let (mut a, mut arid) = open_attach_session(&socket_path).await?;
    let acap = issue_capability_on(&mut a, &mut arid, &exec_grant, "tmux-1").await?;
    attach_until_ready(&mut a, &mut arid, &sandbox_id, &acap, TMUX_ATTACH, 24, 80).await?;
    attach_stdin(&mut a, b"PM=alive$((40+2)); echo \"RE\"\"ADY1\"\n").await?;
    attach_read_until(&mut a, "READY1", Duration::from_secs(60)).await?;
    // Closing a terminal: the connection goes, the daemon hangs the guest
    // PTY up, and the tmux CLIENT dies of it.
    drop(a);
    tokio::time::sleep(Duration::from_secs(2)).await;

    // 2. Second attach, same argv: `-A` joins the surviving session.
    let (mut b, mut brid) = open_attach_session(&socket_path).await?;
    let bcap = issue_capability_on(&mut b, &mut brid, &exec_grant, "tmux-2").await?;
    attach_until_ready(&mut b, &mut brid, &sandbox_id, &bcap, TMUX_ATTACH, 24, 80).await?;
    attach_stdin(&mut b, b"echo \"$PM\"\n").await?;
    attach_read_until(&mut b, "alive42", Duration::from_secs(60)).await?;
    drop(b);

    sandbox_destroy(&mut d, &sandbox_id, &lifecycle_cap).await?;
    eprintln!("{test_name}: PASS — the pane's shell outlived a dropped attach and was rejoined");
    Ok(())
}
