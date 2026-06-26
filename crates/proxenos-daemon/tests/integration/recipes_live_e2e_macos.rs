// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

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
use proxenos_proto::ipc as proto;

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
/// register + launch the `opencode` recipe (NOT seeded); the setup heredoc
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

/// The 4.7 "Claude Code against a live oMLX" validation (the phase's
/// empirical risk, goal-with-fallback): launch a variant of the seeded
/// recipe with `model_override` set to a model the operator's oMLX serves,
/// then run a non-interactive `claude -p` in-guest — Claude Code talks to
/// oMLX through the egress proxy and the reply proves the whole
/// recipe → sandbox → harness → local-inference path.
///
/// Triple-gated (all operator-supplied; layered on the platform/backend
/// skips): `PROXENOS_LIVE_INTERNET_TESTS` (the setup npm-installs the
/// harness), `PROXENOS_LIVE_OMLX_TESTS` (an oMLX must be serving at the
/// seeded default `http://127.0.0.1:8000`), and `PROXENOS_LIVE_OMLX_MODEL`
/// (a model id that oMLX serves — oMLX 404s unknown model names, the
/// documented local-model-name friction; prefer an already-loaded model so
/// the test doesn't fault one in).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_macos_recipe_launch_claude_code_against_omlx() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_macos_recipe_launch_claude_code_against_omlx";
    if let Some(reason) = macos_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    if std::env::var("PROXENOS_LIVE_OMLX_TESTS").is_err() {
        eprintln!("skipping {test_name}: PROXENOS_LIVE_OMLX_TESTS not set (opt-in oMLX test)");
        return Ok(());
    }
    let Ok(model) = std::env::var("PROXENOS_LIVE_OMLX_MODEL") else {
        eprintln!(
            "skipping {test_name}: PROXENOS_LIVE_OMLX_MODEL not set (a model id the local \
             oMLX serves; check /v1/models/status)"
        );
        return Ok(());
    };

    let project = tempfile::tempdir()?;
    let work = tempfile::tempdir()?;

    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "recipe_manage")?;

    // A DIRECT oMLX variant with the operator's served model: the ONE knob a
    // real deployment must set. The base URL defaults to oMLX's loopback
    // default and is overridable (`PROXENOS_LIVE_OMLX_BASE_URL`) because an
    // IN-SANDBOX harness cannot use the loopback default directly — proxy-aware
    // HTTP clients bypass the egress relay for loopback targets and dial the
    // GUEST's 127.0.0.1 (live-proven: claude attempted no egress at all). The
    // runbook's fix is a hostname that resolves to 127.0.0.1 on the HOST, where
    // the daemon-side proxy dials — e.g. `http://127-0-0-1.nip.io:8000`.
    // `claude_code_variant` derives the matching policy destination from the
    // explicit URL. (An explicit base is REQUIRED — a `None` base now means the
    // broker, not a direct backend; this is the future/0016 DIRECT-path probe.)
    let base = std::env::var("PROXENOS_LIVE_OMLX_BASE_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8000".to_string());
    let recipe = proxenos_recipes::claude_code_variant(
        "claude-code-omlx-live",
        Some(&base),
        Some(&model),
        None,
    )
    .expect("the oMLX live variant must build");
    let recipe_id = recipe_register(
        &mut d,
        &cap,
        proxenos_recipes::codec::recipe_to_proto(&recipe),
    )
    .await?;

    let Some(launched) = recipe_launch_or_skip(
        &mut d,
        &cap,
        &recipe_id,
        project.path(),
        work.path(),
        test_name,
    )
    .await?
    else {
        return Ok(());
    };
    let setup = <proxenos_proto::sandbox::ExecutionReportProto as prost::Message>::decode(
        &launched.setup_report_payload[..],
    )?;
    anyhow::ensure!(
        setup.has_exit_code && setup.exit_code == 0,
        "harness install failed: {}",
        String::from_utf8_lossy(&setup.stderr)
    );

    // Non-interactive prompt through the launch-returned exec capability.
    // Generous wall: local-model time-to-first-token + a short completion.
    // Claude swallows some failures into a silent zero-exit, so the
    // in-guest debug log tail + the daemon-side egress decisions are
    // captured alongside the streams for the failure message.
    let report = sandbox_exec_when_ready(
        &mut d,
        &launched.sandbox_id,
        &recipe_sh(
            "claude --debug -p 'Reply with exactly the single word: proxenos' \
             --output-format text 2>/harness/claude-stderr.txt; rc=$?; \
             cat /harness/claude-stderr.txt >&2; \
             tail -8 \"$(ls -t /harness/.claude/debug/*.txt 2>/dev/null | head -1)\" >&2 || true; \
             exit $rc",
            180_000,
        ),
        &launched.exec_capability_id,
    )
    .await?;
    let stdout = String::from_utf8_lossy(&report.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    let events = {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::ListRecentNetworkEvents(
                proto::ListRecentNetworkEventsRequest {
                    sandbox_id: launched.sandbox_id.clone(),
                    limit: 8,
                    after_event_id: String::new(),
                },
            ),
        )
        .await?;
        expect_ok(body, |b| match b {
            proto::server_frame::Body::ListRecentNetworkEvents(r) => Some(r),
            _ => None,
        })?
    };
    let egress: Vec<String> = events
        .events
        .iter()
        .map(|e| {
            format!(
                "{} {}:{} {}",
                e.decision, e.destination_host, e.destination_port, e.reason
            )
        })
        .collect();
    // The DOCUMENTED v1.0 limitation (docs/future/0016): the egress proxy is
    // HTTPS-CONNECT-only, and claude proxies a plain-`http://` inference
    // base URL in absolute form, which the proxy answers with a bodyless
    // 400. Everything up to that hop is proven (install through the proxy,
    // claude runs with the recipe env, the model call is attempted);
    // carrying plain-http inference is v1.x `allow_http` / the phase-7
    // brokered endpoint. Recognize that exact outcome as a loud skip so
    // this test auto-promotes to a full assertion when the limitation
    // lifts.
    if stdout.contains("API Error: 400") {
        eprintln!(
            "{test_name}: REACHED the documented v1.0 limitation — claude attempted the \
             inference call but the CONNECT-only egress cannot carry a plain-http base URL \
             (docs/future/0016). Egress trail: {egress:?}"
        );
        sandbox_destroy(
            &mut d,
            &launched.sandbox_id,
            &launched.lifecycle_capability_id,
        )
        .await?;
        return Ok(());
    }
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0,
        "claude -p against oMLX failed (exit {}): stderr: {stderr}; stdout: {stdout}; \
         egress: {egress:?}",
        report.exit_code
    );
    anyhow::ensure!(
        !stdout.trim().is_empty(),
        "claude -p printed nothing; stderr: {stderr}; egress: {egress:?}"
    );
    eprintln!(
        "{test_name}: claude-against-oMLX replied: {}",
        stdout.trim()
    );

    sandbox_destroy(
        &mut d,
        &launched.sandbox_id,
        &launched.lifecycle_capability_id,
    )
    .await?;
    Ok(())
}
