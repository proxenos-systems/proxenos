// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/phase-4 milestone 4.7 LIVE end-to-end test (macOS AVF half): drive
//! `recipe_launch` (tag 84) against a real `proxd` that boots a REAL AVF VM,
//! proving the whole integration the phase exists for — register → launch
//! (capability pre-issuance + create + setup exec) → in-guest asserts via the
//! RETURNED capabilities → tag-60 → destroy → the audit trail linking recipe
//! → sandbox → capabilities. The drive itself is backend-neutral and lives in
//! `common::drive_live_recipe_launch`; this file contributes the platform
//! gate and the expected backend kind. The Linux twin is
//! `recipes_live_e2e.rs`.
//!
//! The no-internet variant's `node --version` setup doubles as the in-VM
//! proof of the 4.4 Node guest payload. The opt-in real-internet test
//! (`PROXENOS_LIVE_INTERNET_TESTS`) launches the SEEDED brokered `claude-code`
//! recipe, running its real `npm install -g @anthropic-ai/claude-code` through
//! the egress proxy and then `claude --version` in-guest.
//!
//! Prerequisites (else self-skip, keeping `cargo test --workspace` green):
//! Apple Silicon; a `proxd` with a non-empty embedded guest image; the
//! ad-hoc signing the harness applies before spawn. To run for real:
//!   cargo test -p proxenos-daemon --test integration recipes_live_e2e_macos -- --nocapture

#![cfg(target_os = "macos")]

use crate::common::*;
use anyhow::Result;

/// Skip unless on Apple Silicon AND opted-in via `PROXENOS_LIVE_AVF_TESTS`: these
/// boot real microVMs, so the default `nextest`/`gate.sh` run skips them for a fast
/// inner loop, and `PROXENOS_LIVE_AVF_TESTS=1` runs them (at final validation, or
/// when touching sandbox/AVF/recipe paths). CI self-skips regardless via the empty
/// embedded guest image. The remaining prerequisites (a signed `proxd`, a non-empty
/// embedded guest image) surface as the launch failing and self-skip at that point
/// (`common::recipe_launch_or_skip`).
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
async fn live_macos_recipe_launch_provisions_sandbox() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_recipe_launch_provisions_sandbox: {reason}");
        return Ok(());
    }
    drive_live_recipe_launch(
        "native_macos_vm",
        "live_macos_recipe_launch_provisions_sandbox",
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_recipe_launch_seeded_claude_code_install() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping live_macos_recipe_launch_seeded_claude_code_install: {reason}");
        return Ok(());
    }
    drive_live_seeded_claude_code_install(
        "native_macos_vm",
        "live_macos_recipe_launch_seeded_claude_code_install",
    )
    .await
}

/// The v1.0/phase-5 FLAGSHIP live validation (milestone 5.5, AVF half): the
/// documented `claude-code-api` recipe registered programmatically (a real
/// enrolled Anthropic key behind a launch-issued handle), `claude -p`
/// against `api.anthropic.com` through the CONNECT egress with the brokered
/// key, plus the 5.4 in-guest exact-value env assertion and the
/// sandbox-attributed `handle.used`. Gated on
/// `PROXENOS_LIVE_INTERNET_TESTS` + `PROXENOS_LIVE_ANTHROPIC_API_KEY`
/// (haiku-pinned; a fraction of a cent per run). The drive is
/// backend-neutral (`common::drive_live_claude_code_api_flagship`); the
/// Linux twin is in `recipes_live_e2e.rs`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_recipe_launch_claude_code_api_flagship() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_macos_recipe_launch_claude_code_api_flagship";
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_claude_code_api_flagship("native_macos_vm", test_name).await
}

/// The v1.0/phase-7 FLAGSHIP live validation (milestone 7.4, AVF half):
/// in-sandbox Claude Code → the daemon's brokered endpoint (the third
/// per-VM vsock port + the in-guest pump) → local oMLX, launched from the
/// daemon-seeded `claude-code` recipe UNEDITED, with the alias default and
/// the structural `sandbox:<id>` attribution asserted via `route.decided`.
/// The drive is backend-neutral
/// (`common::drive_live_claude_code_broker_flagship`); the Linux twin is in
/// `recipes_live_e2e.rs`. Gated on `PROXENOS_LIVE_INTERNET_TESTS` +
/// `PROXENOS_LIVE_OMLX_TESTS` + `PROXENOS_LIVE_OMLX_MODEL`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_recipe_launch_claude_code_broker_flagship() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_macos_recipe_launch_claude_code_broker_flagship";
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_claude_code_broker_flagship("native_macos_vm", test_name).await
}

/// The v1.0/phase-9 FLAGSHIP live validation (macOS half): the SAME in-sandbox
/// brokered loop as the oMLX flagship, but routed to a local **LM Studio**
/// backend — proving LM Studio is a dual-flavor local peer Claude Code reaches
/// with no translation, and that oMLX + LM Studio coexist in one fleet on macOS.
/// The Linux youki→LM Studio live flagship is the next phase's hard gate
/// (decision 9); in-phase Linux coverage is structural + wiremock + routing. The
/// drive is backend-neutral (`common::drive_live_claude_code_broker_lmstudio`).
/// Gated on `PROXENOS_LIVE_INTERNET_TESTS` + `PROXENOS_LIVE_LMSTUDIO_TESTS` +
/// `PROXENOS_LIVE_LMSTUDIO_MODEL`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_recipe_launch_claude_code_broker_lmstudio() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_macos_recipe_launch_claude_code_broker_lmstudio";
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_claude_code_broker_lmstudio("native_macos_vm", test_name).await
}

/// The v1.0/7.4 hosted-bound brokered variant (the PRD's "when a key is
/// present" arm): the same in-sandbox brokered path with an `allow_hosted`
/// alias routing to the real Anthropic backend (bind-time credential;
/// `claude-haiku-4-5`-pinned). Gated on `PROXENOS_LIVE_INTERNET_TESTS` +
/// `PROXENOS_LIVE_ANTHROPIC_API_KEY`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_recipe_launch_claude_code_broker_hosted() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_macos_recipe_launch_claude_code_broker_hosted";
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_claude_code_broker_hosted("native_macos_vm", test_name).await
}

/// The v1.0/phase-11 **Pi** brokered in-sandbox flagship (AVF half): launch the
/// daemon-SEEDED `pi` recipe; the setup heredoc writes `~/.pi/agent/models.json`
/// from `$OPENAI_BASE_URL` + installs Pi, then `pi -p` reads a planted magic
/// word via a tool and replies through the broker to local oMLX. Proves the
/// phase-11 novel mechanism (config-from-env heredoc in-guest) + the OpenAI
/// brokered round-trip. Gated on `PROXENOS_LIVE_INTERNET_TESTS` +
/// `PROXENOS_LIVE_OMLX_TESTS` + `PROXENOS_LIVE_OMLX_MODEL`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_recipe_launch_pi_broker_flagship() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_macos_recipe_launch_pi_broker_flagship";
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_pi_broker_flagship("native_macos_vm", test_name).await
}

/// The v1.0/phase-11 **OpenCode** brokered in-sandbox flagship (AVF half):
/// launch the daemon-seeded `opencode` recipe; the setup heredoc
/// writes `~/.config/opencode/opencode.json` from `$OPENAI_BASE_URL` + installs
/// the `opencode-ai` native binary, then `opencode run` reads a planted magic
/// word via a tool and replies through the broker — the in-sandbox AI-SDK
/// tool-calling gate. Gated identically to the Pi flagship.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_recipe_launch_opencode_broker_flagship() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_macos_recipe_launch_opencode_broker_flagship";
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    drive_live_opencode_broker_flagship("native_macos_vm", test_name).await
}

/// The DIRECT-path probe of `docs/future/0016` (the v1.0/4.7 "Claude Code
/// against a live oMLX" validation), retargeted by future/0158 (2026-10-29):
/// a direct recipe whose base URL is a host-LOOPBACK model server is now
/// refused at registration, typed, because the variant derives its egress
/// destination from the base URL and the write doors refuse a loopback one
/// (a name that resolves to loopback, the old `127-0-0-1.nip.io` workaround,
/// registers and is refused at dial by the address floor). The supported
/// routes are the broker (`live_macos_recipe_launch_claude_code_broker_flagship`)
/// or a model server bound on the host's LAN address with the destination's
/// private-address opt-in. No inference is attempted, so the oMLX and
/// internet opt-ins this test once needed are gone; the AVF suite's gate stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_recipe_launch_claude_code_against_omlx() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_macos_recipe_launch_claude_code_against_omlx";
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "recipe_manage")?;

    // oMLX's loopback default, the base URL this probe used to launch with.
    let recipe = proxenos_recipes::claude_code_variant(
        "claude-code-omlx-live",
        Some("http://127.0.0.1:8000"),
        None,
        None,
    )
    .expect("the direct variant builds; the refusal is the store's write door");
    let refused = recipe_register(
        &mut d,
        &cap,
        proxenos_recipes::codec::recipe_to_proto(&recipe),
    )
    .await
    .expect_err("a direct recipe to a host-loopback model server must not register");
    let refused = format!("{refused:#}");
    anyhow::ensure!(
        refused.contains("bad_request") && refused.contains("loopback"),
        "the refusal is typed and names the reason: {refused}"
    );
    Ok(())
}
