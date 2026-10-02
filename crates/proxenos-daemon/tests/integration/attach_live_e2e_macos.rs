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
//! it has no Linux twin. It is gated like the other AVF suites, on
//! `PROXENOS_LIVE_AVF_TESTS`, and probes the guest for tmux first (a
//! prebuilt image from before tmux skips with that reason). Run it with
//! `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` UNSET so the embedded image is
//! rebuilt with tmux in it:
//!   PROXENOS_LIVE_AVF_TESTS=1 cargo nextest run -p proxenos-daemon --test integration live_macos_tmux --no-capture

#![cfg(target_os = "macos")]

use crate::common::*;
use anyhow::Result;
use proxenos_capabilities::{CapabilityGrant, encode_grant};
use proxenos_proto::ipc as proto;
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

/// The socket `sandbox attach --tmux=t` names.
const TMUX_SOCKET: &str = "/run/proxenos-tmux-t.sock";

/// What `sandbox attach --tmux=t` sends (crates/proxenos-test-client
/// `attach_argv` + `attach_env`): `-u` and `LANG=C.UTF-8`, so tmux draws
/// UTF-8, and the socket directly in `/run`, the guest's writable tmpfs.
fn tmux_attach(sandbox_id: &str, exec_capability_id: &str) -> proto::SandboxAttachRequest {
    proto::SandboxAttachRequest {
        sandbox_id: sandbox_id.into(),
        exec_capability_id: exec_capability_id.into(),
        argv: [
            "tmux",
            "-u",
            "-S",
            TMUX_SOCKET,
            "new-session",
            "-A",
            "-s",
            "t",
        ]
        .map(String::from)
        .to_vec(),
        env: vec!["LANG=C.UTF-8".into()],
        working_dir: String::new(),
        rows: 24,
        cols: 80,
        term: "xterm-256color".into(),
    }
}

/// `--tmux` reattach: attach into a tmux session, set a variable in the
/// pane's shell and print a UTF-8 needle, DROP the connection (the
/// entrypoint hangs the tmux client up, exactly as closing a terminal
/// does), attach again with the same request, and read the variable back.
/// Only the SAME shell in the SAME tmux server has it — a hangup that took
/// the server down would make `new-session -A` start a fresh one, where the
/// variable is unset. (A background process is no marker: it can outlive a
/// dead server.) The rejoined session must have exactly one client: the
/// first was hung up, not left attached.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_tmux_session_survives_a_dropped_attach() -> Result<()> {
    let test_name = "live_macos_tmux_session_survives_a_dropped_attach";
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason().or_else(avf_opt_in_skip_reason) {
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

    // 0. Is tmux in this guest image at all? A prebuilt image from before
    //    it shipped skips here rather than failing below.
    let (mut p, mut prid) = open_attach_session(&socket_path).await?;
    let pcap = issue_capability_on(&mut p, &mut prid, &exec_grant, "tmux-probe").await?;
    attach_until_ready(
        &mut p,
        &mut prid,
        &sandbox_id,
        &pcap,
        &[
            "sh",
            "-c",
            "command -v tmux >/dev/null && r=yes || r=no; echo \"probe:$r:end\"",
        ],
        24,
        80,
    )
    .await?;
    let probe = attach_read_until(&mut p, ":end", Duration::from_secs(30)).await?;
    drop(p);
    if !probe.contains("probe:yes:end") {
        sandbox_destroy(&mut d, &sandbox_id, &lifecycle_cap).await?;
        eprintln!(
            "skipping {test_name}: the embedded guest image has no tmux \
             (a prebuilt image from before it shipped? unset \
             PROXENOS_PREBUILT_MACOS_GUEST_IMAGE to rebuild)"
        );
        return Ok(());
    }

    // 1. First attach: start the session, set the marker in the pane's
    //    shell. The quotes split every needle, so the line discipline's
    //    echo of OUR input can never satisfy a read.
    let (mut a, mut arid) = open_attach_session(&socket_path).await?;
    let acap = issue_capability_on(&mut a, &mut arid, &exec_grant, "tmux-1").await?;
    attach_until_ready_with(&mut a, &mut arid, &tmux_attach(&sandbox_id, &acap)).await?;
    attach_stdin(&mut a, b"PM=alive$((40+2)); echo \"RE\"\"ADY1\"\n").await?;
    attach_read_until(&mut a, "READY1", Duration::from_secs(60)).await?;
    // tmux draws UTF-8 only for a client it knows is UTF-8 (`-u`,
    // `LANG=C.UTF-8`); otherwise each character becomes `_`. Printed from
    // octal escapes, so the echo of the command cannot match.
    attach_stdin(&mut a, b"printf 'U8:\\303\\251\\346\\274\\242:8U\\n'\n").await?;
    attach_read_until(&mut a, "U8:\u{e9}\u{6f22}:8U", Duration::from_secs(30)).await?;
    // Closing a terminal: the connection goes, the daemon hangs the guest
    // PTY up, and the tmux CLIENT dies of it.
    drop(a);

    // 2. Second attach, same request: `-A` joins the surviving session.
    let (mut b, mut brid) = open_attach_session(&socket_path).await?;
    let bcap = issue_capability_on(&mut b, &mut brid, &exec_grant, "tmux-2").await?;
    attach_until_ready_with(&mut b, &mut brid, &tmux_attach(&sandbox_id, &bcap)).await?;
    attach_stdin(&mut b, b"echo \"$PM\"\n").await?;
    attach_read_until(&mut b, "alive42", Duration::from_secs(60)).await?;
    // The first client is gone: hung up, not merely detached from view.
    // Polled, since the hangup races this attach.
    let clients = format!(
        "for i in 1 2 3 4 5 6 7 8 9 10; do n=$(tmux -S {TMUX_SOCKET} list-clients | wc -l); \
         [ \"$n\" -eq 1 ] && break; sleep 1; done; echo \"CL\"\"IENTS=$n;\"\n"
    );
    attach_stdin(&mut b, clients.as_bytes()).await?;
    let mut transcript = attach_read_until(&mut b, "CLIENTS=", Duration::from_secs(60)).await?;
    if !transcript
        .rsplit("CLIENTS=")
        .next()
        .is_some_and(|count| count.contains(';'))
    {
        transcript += &attach_read_until(&mut b, ";", Duration::from_secs(5)).await?;
    }
    anyhow::ensure!(
        transcript.contains("CLIENTS=1;"),
        "the first tmux client was not hung up (want exactly one client); transcript: {transcript:?}"
    );
    drop(b);

    sandbox_destroy(&mut d, &sandbox_id, &lifecycle_cap).await?;
    eprintln!(
        "{test_name}: PASS — the pane's shell outlived a dropped attach and was rejoined; \
         the dropped client was hung up; UTF-8 drawn"
    );
    Ok(())
}
