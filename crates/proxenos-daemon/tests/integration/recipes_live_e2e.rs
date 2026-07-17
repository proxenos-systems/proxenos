// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/phase-4 milestone 4.7 LIVE end-to-end test (native-Linux half): drive
//! `recipe_launch` (tag 84) against a real `proxd` running the libcontainer
//! backend, proving the whole integration the phase exists for — register →
//! launch (capability pre-issuance + create + setup exec) → in-guest asserts
//! via the RETURNED capabilities → tag-60 → destroy → the audit trail linking
//! recipe → sandbox → capabilities. The drive itself is backend-neutral and
//! lives in `common::drive_live_recipe_launch`; this file contributes the
//! kernel-feature gate and the expected backend kind. The macOS twin is
//! `recipes_live_e2e_macos.rs`.
//!
//! The no-internet variant's `node --version` setup doubles as the in-sandbox
//! proof of the 4.4 Node base-image payload. The opt-in real-internet test
//! (`PROXENOS_LIVE_INTERNET_TESTS`) launches the SEEDED brokered `claude-code`
//! recipe, running its real `npm install -g @anthropic-ai/claude-code` through
//! the egress proxy and then `claude --version` in-sandbox.
//!
//! Prerequisites (else self-skip, keeping `cargo test --workspace` green):
//! cgroup v2 + unprivileged user namespaces (the rootless youki path) and a
//! `proxd` with a non-empty embedded base image. To run for real:
//!   cargo test -p proxenos-daemon --test integration recipes_live_e2e -- --nocapture

#![cfg(target_os = "linux")]

use crate::common::*;
use anyhow::Result;
use proxenos_sandbox::backend::kernel_features::KernelFeatures;

/// Cheap kernel-feature pre-check (mirrors `sandbox_live_e2e.rs`). The
/// base-image / cgroups / systemd availability is probed by the launch itself
/// instead (`common::recipe_launch_or_skip` self-skips on a failed create).
fn kernel_skip_reason() -> Option<&'static str> {
    let f = KernelFeatures::probe();
    if !f.cgroup_v2 {
        return Some("cgroup v2 not mounted at /sys/fs/cgroup");
    }
    if !f.user_namespaces {
        return Some("unprivileged user namespaces are blocked");
    }
    None
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_provisions_sandbox() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_recipe_launch_provisions_sandbox: {reason}");
        return Ok(());
    }
    drive_live_recipe_launch("native_linux", "live_recipe_launch_provisions_sandbox").await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_seeded_claude_code_install() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_recipe_launch_seeded_claude_code_install: {reason}");
        return Ok(());
    }
    drive_live_seeded_claude_code_install(
        "native_linux",
        "live_recipe_launch_seeded_claude_code_install",
    )
    .await
}

/// The v1.0/phase-5 FLAGSHIP live validation (milestone 5.5, Linux half):
/// the documented `claude-code-api` recipe registered programmatically (a
/// real enrolled Anthropic key behind a launch-issued handle), `claude -p`
/// against `api.anthropic.com` through the CONNECT egress with the brokered
/// key, plus the 5.4 in-guest exact-value env assertion and the
/// sandbox-attributed `handle.used`. Gated on
/// `PROXENOS_LIVE_INTERNET_TESTS` + `PROXENOS_LIVE_ANTHROPIC_API_KEY`
/// (haiku-pinned; a fraction of a cent per run). The drive is
/// backend-neutral (`common::drive_live_claude_code_api_flagship`); the
/// macOS twin is in `recipes_live_e2e_macos.rs`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_claude_code_api_flagship() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_recipe_launch_claude_code_api_flagship";
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_claude_code_api_flagship("native_linux", test_name).await
}

/// The v1.0/phase-7 FLAGSHIP live validation (milestone 7.4, Linux half):
/// in-sandbox Claude Code → the daemon's brokered endpoint (the per-sandbox
/// `inference.sock` UDS + the in-guest pump) → local oMLX, launched from
/// the daemon-seeded `claude-code` recipe (as its container-tier copy —
/// the seed requests the VM floor as of byzantion/8.3), with the alias default
/// and the structural `sandbox:<id>` attribution asserted via
/// `route.decided`. The drive is backend-neutral
/// (`common::drive_live_claude_code_broker_flagship`); the macOS twin is in
/// `recipes_live_e2e_macos.rs`. Gated on `PROXENOS_LIVE_INTERNET_TESTS` +
/// `PROXENOS_LIVE_OMLX_TESTS` + `PROXENOS_LIVE_OMLX_MODEL`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_claude_code_broker_flagship() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_recipe_launch_claude_code_broker_flagship";
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_claude_code_broker_flagship("native_linux", test_name).await
}

/// The v1.0/phase-10 milestone 10.1 FLAGSHIP live validation (Linux half) —
/// the **inherited phase-9 hard gate**, discharged here: the SAME in-sandbox
/// brokered loop as the oMLX flagship, but routed to a local **LM Studio**
/// backend through the rootless youki sandbox → daemon → LM Studio
/// `/v1/messages`. This is the "UI + backends e2e on Linux" goal LM Studio was
/// added to enable — Claude Code reaches a dual-flavor local peer on Linux with
/// no translation, launched from the daemon-seeded `claude-code` recipe
/// (as its container-tier copy — byzantion/8.3), with the alias default and the structural `sandbox:<id>`
/// attribution asserted via `route.decided`. The drive is backend-neutral
/// (`common::drive_live_claude_code_broker_lmstudio`); the macOS twin is in
/// `recipes_live_e2e_macos.rs`. Gated on `PROXENOS_LIVE_INTERNET_TESTS` +
/// `PROXENOS_LIVE_LMSTUDIO_TESTS` + `PROXENOS_LIVE_LMSTUDIO_MODEL`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_claude_code_broker_lmstudio() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_recipe_launch_claude_code_broker_lmstudio";
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_claude_code_broker_lmstudio("native_linux", test_name).await
}

/// The byzantion-arc vLLM patch item's FLAGSHIP live validation (`vllm/M3`,
/// the centerpiece): the same in-sandbox brokered loop, routed to a local
/// **vLLM** backend through the rootless youki sandbox → daemon → vLLM
/// `/v1/messages` — Claude Code reaching the first CUDA-class GPU server
/// engine with no translation, the seeded `claude-code` recipe (as its
/// container-tier copy — byzantion/8.3), the
/// alias default and the structural `sandbox:<id>` attribution asserted via
/// `route.decided`. Gated on `PROXENOS_LIVE_INTERNET_TESTS` +
/// `PROXENOS_LIVE_VLLM_TESTS` + `PROXENOS_LIVE_VLLM_MODEL`
/// (`PROXENOS_LIVE_VLLM_BASE_URL` overrides `http://127.0.0.1:8000/v1`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_claude_code_broker_vllm() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_recipe_launch_claude_code_broker_vllm";
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_claude_code_broker_vllm("native_linux", test_name).await
}

/// The vLLM OpenAI-flavor arm (`vllm/M3`): the **Pi** brokered in-sandbox
/// flagship against the same vLLM pool — `/v1/chat/completions` beside the
/// Claude Code flagship's `/v1/messages` (the phase-9 dual-flavor pairing).
/// Same gates as the vLLM flagship above.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_pi_broker_vllm() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_recipe_launch_pi_broker_vllm";
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_pi_broker_vllm("native_linux", test_name).await
}

/// The v1.0/phase-11 **Pi** brokered in-sandbox flagship (youki half) — the
/// Linux twin of the AVF-recorded Pi flagship. The shared drive is
/// backend-neutral (`common::drive_live_pi_broker_flagship`); the macOS twin
/// (recorded 2026-06-25) is in `recipes_live_e2e_macos.rs`. This Linux run is
/// the youki-devbox milestone (the phase-10 platform-milestone precedent).
/// Gated on `PROXENOS_LIVE_INTERNET_TESTS` + `PROXENOS_LIVE_OMLX_TESTS` +
/// `PROXENOS_LIVE_OMLX_MODEL`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_pi_broker_flagship() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_recipe_launch_pi_broker_flagship";
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_pi_broker_flagship("native_linux", test_name).await
}

/// The v1.0/phase-11 **OpenCode** brokered in-sandbox flagship (youki half) —
/// the Linux twin of the AVF-recorded OpenCode flagship (the in-sandbox AI-SDK
/// tool-calling gate). Shared drive `common::drive_live_opencode_broker_flagship`.
/// Same gates as the Pi twin; the youki-devbox milestone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_opencode_broker_flagship() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_recipe_launch_opencode_broker_flagship";
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_opencode_broker_flagship("native_linux", test_name).await
}

/// The v1.0/7.4 hosted-bound brokered variant (Linux half): the same
/// in-sandbox brokered path with an `allow_hosted` alias routing to the
/// real Anthropic backend (bind-time credential; `claude-haiku-4-5`-pinned).
/// Gated on `PROXENOS_LIVE_INTERNET_TESTS` + `PROXENOS_LIVE_ANTHROPIC_API_KEY`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_claude_code_broker_hosted() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_recipe_launch_claude_code_broker_hosted";
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_claude_code_broker_hosted("native_linux", test_name).await
}

/// The v1.0/0.10.5 Item 1 live VERIFICATION (`docs/future/0030`, Linux half):
/// **interactive** `claude` (the TUI / terminal-pane path) brokered to a local
/// LM Studio pool via the interactive-broker recipe
/// (`claude_code_interactive_broker_variant` / `recipe register --interactive`).
/// The drive is backend-neutral (`common::drive_live_claude_code_interactive_broker`);
/// no macOS twin — the interactive terminal-pane path was verified on the Linux
/// devbox (2026-06-21) and the macOS app terminal surface is unverified for this
/// path. Heavily gated (devbox-only, never CI): `PROXENOS_LIVE_INTERNET_TESTS` +
/// `PROXENOS_LIVE_PTY_TESTS` + `PROXENOS_LIVE_ANTHROPIC_API_KEY` (a REAL key) +
/// `PROXENOS_LIVE_LMSTUDIO_TESTS` + `PROXENOS_LIVE_LMSTUDIO_MODEL`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_claude_code_interactive_broker() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_recipe_launch_claude_code_interactive_broker";
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_claude_code_interactive_broker("native_linux", test_name).await
}
