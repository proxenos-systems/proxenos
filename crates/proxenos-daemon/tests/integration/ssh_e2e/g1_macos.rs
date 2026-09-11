// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/3.3 P3-32a — the G1 rig on the AVF tier: the shared body in
//! `g1.rs` inside a REAL AVF micro-VM whose agent socket is the guest relay
//! over vsock 52007 and whose ssh_config stanza + derived known_hosts
//! arrived by the `SshClientFiles` control frame. The held-connection
//! criterion runs the in-guest `node` holder over the workspace virtio-fs
//! share (the `g1.rs` module doc). Opt-in like every AVF live test
//! (`PROXENOS_LIVE_AVF_TESTS=1`, Apple Silicon, the harness's ad-hoc-signed
//! `proxd`, a non-empty embedded guest image); the `avf-vms` nextest group
//! bounds it with the other microVM tests.

#![cfg(target_os = "macos")]

use super::g1::{Tier, host_tools_skip_reason, run_g1};
use crate::common::serial_guard;
use anyhow::Result;

/// The AVF live-suite gate (`recipes_live_e2e_macos`'s idiom): Apple
/// Silicon AND the opt-in env; the signed-proxd / embedded-image
/// prerequisites surface as the launch self-skipping.
fn macos_skip_reason() -> Option<&'static str> {
    if !cfg!(target_arch = "aarch64") {
        return Some("AVF requires Apple Silicon (aarch64)");
    }
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        return Some("opt-in: set PROXENOS_LIVE_AVF_TESTS=1 to run the live AVF microVM suite");
    }
    None
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn g1_avf_clone_push_refusal_and_revocation() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "g1_avf_clone_push_refusal_and_revocation";
    if let Some(reason) = macos_skip_reason()
        .map(str::to_owned)
        .or_else(host_tools_skip_reason)
    {
        eprintln!("skip: {test_name}: {reason}");
        return Ok(());
    }
    run_g1(Tier::Avf, "g1-door-avf", test_name).await
}
