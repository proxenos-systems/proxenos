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
use anyhow::{Context, Result};
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_proto::audit as audit_proto;
use proxenos_sandbox::backend::firecracker::FcHandle;
use std::time::Duration;
use tempfile::TempDir;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_provisions_sandbox() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_recipe_launch_provisions_sandbox: {reason}");
        return Ok(());
    }
    drive_live_recipe_launch("native_linux", "live_recipe_launch_provisions_sandbox").await
}

/// gortyn/3.4: `recipe launch --exec … --exec …` runs every step over ONE
/// IPC session and destroys at the end. The launch-returned exec capability
/// is session-bound (`harness-recipes.md`'s cascade-revoke note), so the
/// second step succeeding at all is the proof the session held; the record
/// carries each step's argv, exit and output, and the process status folds
/// `all_steps_ok` (step two exits 3 on purpose).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_recipe_launch_exec_driver_keeps_one_session() -> Result<()> {
    let test_name = "live_recipe_launch_exec_driver_keeps_one_session";
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let recipe = no_internet_launch_recipe_proto("claude-code-exec-driver");
    drive_launch_exec_steps(&mut d, recipe, "native_linux", test_name).await
}

/// The same on the Firecracker micro-VM tier.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_recipe_launch_exec_driver_keeps_one_session() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn_for_kind("native_linux_vm", 86_400).await?;
    let recipe = no_internet_vm_launch_recipe_proto("claude-code-fc-exec-driver");
    let outcome = drive_launch_exec_steps(
        &mut d,
        recipe,
        "native_linux_vm",
        "live_fc_recipe_launch_exec_driver_keeps_one_session",
    )
    .await;
    // The driver destroys its sandbox itself. A failed one may leave the VM, which
    // can outlive a killed daemon.
    if outcome.is_err() {
        destroy_live_vms(&mut d).await;
    }
    outcome
}

async fn drive_launch_exec_steps(
    d: &mut LiveDaemon,
    recipe: proxenos_proto::recipes::HarnessRecipeProto,
    expected_kind: &str,
    test_name: &str,
) -> Result<()> {
    if locate_test_client_bin().is_none() {
        defer_live_sandbox(
            test_name,
            "proxenos-test-client binary not found beside proxd (build it first)",
        );
        return Ok(());
    }
    let project = TempDir::new().context("project tempdir")?;
    let work = TempDir::new().context("work tempdir")?;
    std::fs::write(project.path().join("marker.txt"), b"m34 driver marker\n")?;

    open_session(d).await?;
    let caps = list_capabilities(d, "session").await?;
    let cap = find_cap(&caps, "recipe_manage")?;
    let recipe_id = recipe_register(d, &cap, recipe).await?;

    let mut args = vec![
        "recipe",
        "launch",
        &recipe_id,
        "--workspace",
        project.path().to_str().unwrap(),
    ];
    // A micro-VM keeps the harness role to itself and refuses a path for it.
    let micro_vm = expected_kind == "native_linux_vm";
    if !micro_vm {
        args.extend(["--harness", work.path().to_str().unwrap()]);
    }
    args.extend([
        "--exec",
        "cat /workspace/marker.txt",
        "--exec",
        "printf two; exit 3",
    ]);
    let out = run_cli(d.state_dir.path(), &args);
    let stderr = String::from_utf8_lossy(&out.stderr);
    // The launch's own skip contract: only backend-prerequisite trouble
    // self-skips; a logic error stays loud (`launch_body_or_skip`).
    if !out.status.success()
        && (stderr.contains("code=internal") || stderr.contains("code=unavailable"))
    {
        let why = format!("LaunchRecipe failed (live-backend prerequisites missing): {stderr}");
        // Before the give-up, which can panic.
        if micro_vm {
            destroy_live_vms(d).await;
        }
        if micro_vm && stderr.contains("code=unavailable") {
            defer_firecracker_tier(test_name, &why);
        } else {
            defer_live_sandbox(test_name, &why);
        }
        return Ok(());
    }
    let record: serde_json::Value =
        serde_json::from_slice(&out.stdout).context("the driver prints one JSON record")?;
    anyhow::ensure!(
        !out.status.success(),
        "step two exits 3, so the process status must be nonzero: {record}"
    );
    anyhow::ensure!(record["all_steps_ok"] == false, "{record}");
    anyhow::ensure!(
        record["destroyed"] == true && record["kept"] == false,
        "{record}"
    );
    let steps = record["steps"].as_array().context("steps array")?;
    anyhow::ensure!(steps.len() == 2, "{record}");
    let decode = |s: &serde_json::Value| -> Vec<u8> {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(s.as_str().unwrap_or_default())
            .expect("base64 stdout")
    };
    anyhow::ensure!(steps[0]["exit_code"] == 0, "{record}");
    anyhow::ensure!(
        decode(&steps[0]["stdout_base64"]) == b"m34 driver marker\n",
        "{record}"
    );
    anyhow::ensure!(steps[1]["exit_code"] == 3, "{record}");
    anyhow::ensure!(decode(&steps[1]["stdout_base64"]) == b"two", "{record}");
    anyhow::ensure!(
        steps[1]["argv"] == serde_json::json!(["/bin/sh", "-c", "printf two; exit 3"]),
        "{record}"
    );
    anyhow::ensure!(
        steps[0]["started_ns"].as_u64() <= steps[0]["ended_ns"].as_u64()
            && steps[0]["ended_ns"].as_u64() <= steps[1]["started_ns"].as_u64(),
        "the brackets are ordered: {record}"
    );
    let sandbox_id = record["launch"]["sandbox_id"]
        .as_str()
        .context("launch.sandbox_id")?;
    let summary = sandbox_get(d, sandbox_id).await?;
    anyhow::ensure!(
        summary.kind == expected_kind,
        "expected {expected_kind}: {summary:?}"
    );
    anyhow::ensure!(
        !summary.terminated_at.is_empty(),
        "the driver destroyed the sandbox: {summary:?}"
    );
    Ok(())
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

// =============================================================================
// byzantion/8.5 — the Firecracker (micro-VM tier) lane. No kernel-feature
// pre-gate: the tier needs KVM + the pinned firecracker binary + the
// embedded FC guest, not cgroup-v2/userns. A tier-less host (hosted: no
// embedded guest) skips through the launch's `unavailable`
// (`recipe_launch_no_host_paths_or_skip`); the self-hosted guests embed the
// guest and set `PROXENOS_REQUIRE_FIRECRACKER_TIER`, so there a give-up fails
// (`defer_firecracker_tier`).
// =============================================================================

/// The byzantion/8.5 m85 FLAGSHIP (arm a, vLLM form): the same in-sandbox
/// brokered loop as the youki vLLM flagship, on the **Firecracker micro-VM
/// tier** — the daemon-seeded VM-floor `claude-code` recipe launched
/// UNEDITED with no host paths (GuestTmpfs realization), its real
/// `npm install -g @anthropic-ai/claude-code` through the CONNECT egress,
/// then `claude -p` through the per-sandbox inference mux (`_52002`) →
/// daemon → local vLLM, with the alias default and the structural
/// `sandbox:<id>` attribution asserted via `route.decided`. The M12.6b
/// structural twin (v1.0/phase-12); the recorded transcript block goes in
/// the PRD §8.5 close text. Gated on `PROXENOS_LIVE_INTERNET_TESTS` +
/// `PROXENOS_LIVE_VLLM_TESTS` + `PROXENOS_LIVE_VLLM_MODEL`
/// (`PROXENOS_LIVE_VLLM_BASE_URL` overrides `http://127.0.0.1:8000/v1`);
/// needs a proxd built with the embedded FC guest image and
/// `PROXENOS_FIRECRACKER_BINARY` (or PATH) at run time.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_recipe_launch_claude_code_broker_vllm() -> Result<()> {
    let _serial = serial_guard().await;
    drive_live_claude_code_broker_vllm(
        "native_linux_vm",
        "live_fc_recipe_launch_claude_code_broker_vllm",
    )
    .await
}

/// The m85 flagship's alternate engine (arm a, LM Studio form) — the
/// executor's run-time call between the two local engines; the recorded run
/// captures whichever fired. Same drive, same FC lane; gated on
/// `PROXENOS_LIVE_INTERNET_TESTS` + `PROXENOS_LIVE_LMSTUDIO_TESTS` +
/// `PROXENOS_LIVE_LMSTUDIO_MODEL`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_recipe_launch_claude_code_broker_lmstudio() -> Result<()> {
    let _serial = serial_guard().await;
    drive_live_claude_code_broker_lmstudio(
        "native_linux_vm",
        "live_fc_recipe_launch_claude_code_broker_lmstudio",
    )
    .await
}

/// The byzantion/9.6 FLAGSHIP (Linux-arc merge gate, half 1): the seeded
/// VM-floor `claude-code` recipe launched WITH a workspace 9p share —
/// in-sandbox Claude Code edits `/workspace` (observed host-side through the 9p
/// plane), `npm install` (with a bin) runs to completion on the share (the
/// ADR-0027 headline), and `route.decided` is sandbox-attributed. vLLM engine
/// (Odin default); gated on `PROXENOS_LIVE_INTERNET_TESTS` +
/// `PROXENOS_LIVE_VLLM_TESTS` + `PROXENOS_LIVE_VLLM_MODEL`; needs a proxd built
/// with the embedded FC guest image + `PROXENOS_FIRECRACKER_BINARY` at run
/// time. The recorded transcript block goes in the PRD §9.6 close text.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_recipe_launch_claude_code_workspace_rw() -> Result<()> {
    let _serial = serial_guard().await;
    drive_live_claude_code_workspace_share_vllm(
        "native_linux_vm",
        "live_fc_recipe_launch_claude_code_workspace_rw",
    )
    .await
}

/// byzantion/8.5 arm (b): COEXISTENCE — a Firecracker micro-VM sandbox and
/// a youki container sandbox alive under ONE daemon, concurrency proven by
/// serving an exec in EACH while both run (the runtime two-backend registry
/// composition, live). The container half launches the plain variant with
/// the two host dirs; the VM half then launches the no-internet variant at
/// the NativeVm floor with no host paths. Either half's missing
/// prerequisites give up through its tier's gate.
///
/// The container goes first because a give-up can panic under the REQUIRE
/// gates, and a Firecracker VMM can outlive a killed daemon while a youki
/// container's entrypoint exits with it. So nothing that can panic runs while
/// the VM is up, and every exit after the VM launch destroys it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_coexists_with_youki_sandbox() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_fc_coexists_with_youki_sandbox";
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;

    // The container half.
    let project = TempDir::new().context("project tempdir")?;
    let work = TempDir::new().context("work tempdir")?;
    let container_recipe = recipe_register(
        &mut d,
        &recipe_cap,
        no_internet_launch_recipe_proto("claude-code-coexist-container"),
    )
    .await?;
    let Some(container) = recipe_launch_or_skip(
        &mut d,
        &recipe_cap,
        &container_recipe,
        project.path(),
        work.path(),
        test_name,
    )
    .await?
    else {
        return Ok(());
    };
    anyhow::ensure!(
        container.kind == "native_linux",
        "the container half should be native_linux: {}",
        container.kind
    );

    // The micro-VM half, launched while the container is alive.
    let vm_recipe = recipe_register(
        &mut d,
        &recipe_cap,
        no_internet_vm_launch_recipe_proto("claude-code-fc-coexist"),
    )
    .await?;
    let Some(vm) =
        recipe_launch_no_host_paths_or_skip(&mut d, &recipe_cap, &vm_recipe, test_name).await?
    else {
        // The container half is up but the Firecracker tier is not: tear the
        // container down and let the give-up above name the missing half.
        sandbox_destroy(
            &mut d,
            &container.sandbox_id,
            &container.lifecycle_capability_id,
        )
        .await?;
        return Ok(());
    };

    // BOTH alive: prove concurrency by serving an exec in each, not by rows.
    let outcome: Result<()> = async {
        anyhow::ensure!(
            vm.kind == "native_linux_vm",
            "the VM half should be native_linux_vm: {}",
            vm.kind
        );
        for (label, s) in [("micro-VM", &vm), ("container", &container)] {
            let report = sandbox_exec_when_ready(
                &mut d,
                &s.sandbox_id,
                &recipe_sh("node --version", 30_000),
                &s.exec_capability_id,
            )
            .await?;
            anyhow::ensure!(
                report.has_exit_code && report.exit_code == 0,
                "{label} exec failed while coexisting (exit {}): {}",
                report.exit_code,
                String::from_utf8_lossy(&report.stderr)
            );
        }
        Ok(())
    }
    .await;
    // Destroy on EVERY exit, a failed assertion included.
    let vm_destroyed = sandbox_destroy(&mut d, &vm.sandbox_id, &vm.lifecycle_capability_id).await;
    let container_destroyed = sandbox_destroy(
        &mut d,
        &container.sandbox_id,
        &container.lifecycle_capability_id,
    )
    .await;
    outcome?;
    vm_destroyed?;
    container_destroyed?;
    eprintln!(
        "{test_name}: COEXISTENCE {} (native_linux_vm) + {} (native_linux) both served \
         execs concurrently",
        vm.sandbox_id, container.sandbox_id
    );

    let (_store, audit) = d.shutdown_and_open_audit().await?;
    let chain = audit.verify_chain(false).await.context("verify chain")?;
    anyhow::ensure!(
        chain.valid,
        "audit chain invalid at {:?}",
        chain.first_invalid_sequence
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let launched = entries
        .iter()
        .filter(|e| e.event_kind == "recipe.launched")
        .count();
    anyhow::ensure!(
        launched == 2,
        "expected 2 recipe.launched audits, got {launched}"
    );
    Ok(())
}

/// byzantion/8.5 arm (d): ORPHAN-KILL under a real daemon crash. Unlike the
/// youki container (whose entrypoint self-exits on control-channel loss →
/// reconcile reason `pid_dead`), the firecracker VMM is still there when its
/// proxd is gone: the test looks at the VMM's identity between the kill and
/// the next start. After that start the VMM is gone and its row is orphaned.
/// The guest here is idle, and such a VM ends itself about a second after its
/// proxd (owed/release-readiness/t11/16), so this does not show which of the
/// two ended it; the reconcile's kill is pinned by the tests with a process of
/// their own. The reason `daemon_restart` is the same for every row.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_daemon_restart_reconciles_orphan() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_fc_daemon_restart_reconciles_orphan";
    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;

    let recipe = recipe_register(
        &mut d,
        &recipe_cap,
        no_internet_vm_launch_recipe_proto("claude-code-fc-orphan"),
    )
    .await?;
    let Some(vm) =
        recipe_launch_no_host_paths_or_skip(&mut d, &recipe_cap, &recipe, test_name).await?
    else {
        return Ok(());
    };
    let sandbox_id = vm.sandbox_id.clone();

    // Until the crash, every exit destroys the VM: the VMM can outlive a killed
    // daemon, and the next test's daemon has its own state dir, so no
    // reconcile would ever reap it.
    let pre_crash: Result<(String, FcHandle)> = async {
        anyhow::ensure!(
            vm.kind == "native_linux_vm",
            "expected native_linux_vm: {}",
            vm.kind
        );
        // Fully up (handshake + exec channel) so the crash leaves a live VMM.
        let report = sandbox_exec_when_ready(
            &mut d,
            &sandbox_id,
            &recipe_sh("echo ready", 15_000),
            &vm.exec_capability_id,
        )
        .await?;
        anyhow::ensure!(
            report.has_exit_code && report.exit_code == 0,
            "pre-crash readiness exec failed (exit {})",
            report.exit_code
        );

        // The VMM identity from the persisted handle, via the side channel.
        let handle_str: String = {
            let pool = open_side_pool(d.state_dir.path()).await?;
            let row: (Option<String>,) =
                sqlx::query_as("SELECT backend_handle FROM sandboxes WHERE id = ?")
                    .bind(&sandbox_id)
                    .fetch_one(&pool)
                    .await
                    .context("read backend_handle")?;
            pool.close().await;
            row.0.context("backend_handle is null")?
        };
        let handle = FcHandle::parse(&handle_str)
            .with_context(|| format!("backend_handle {handle_str:?} is not an fc handle"))?;
        anyhow::ensure!(
            handle.identity_matches(),
            "the VMM {handle_str} should be alive and identity-matched before the crash"
        );
        Ok((handle_str, handle))
    }
    .await;
    let (handle_str, handle) = match pre_crash {
        Ok(found) => found,
        Err(e) => {
            return match sandbox_destroy(&mut d, &sandbox_id, &vm.lifecycle_capability_id).await {
                Ok(()) => Err(e),
                Err(destroy) => {
                    Err(e.context(format!("and destroying the VM failed: {destroy:#}")))
                }
            };
        }
    };

    // Hard crash: SIGKILL proxd, fresh proxd on the same state dir;
    // reconcile_at_startup runs before the IPC listener binds. From here the
    // VMM ends itself or the reconcile ends it. If neither does, it survives:
    // test code has no cgroup-scoped, identity-checked kill to fall back on.
    d.kill().await?;
    let outlived = handle.identity_matches();
    d.start_again().await?;
    anyhow::ensure!(
        outlived,
        "the VMM {handle_str} should still be there right after proxd was killed"
    );

    open_session(&mut d).await?;
    let summary = sandbox_get(&mut d, &sandbox_id).await?;
    anyhow::ensure!(
        !summary.terminated_at.is_empty(),
        "reconciled sandbox should be terminated: {summary:?}"
    );
    anyhow::ensure!(
        summary.termination_reason == "orphaned",
        "expected termination_reason 'orphaned'; got {:?}",
        summary.termination_reason
    );
    anyhow::ensure!(
        wait_pid_gone(handle.pid as i64, Duration::from_secs(10)).await,
        "the VMM pid {} should be gone after the restart",
        handle.pid
    );
    anyhow::ensure!(
        !handle.identity_matches(),
        "the handle identity should no longer match after the restart"
    );

    let (store, audit) = d.shutdown_and_open_audit().await?;
    let entries = audit.query(AuditQuery::default()).await?;
    let reconciled = entries
        .iter()
        .filter(|e| e.event_kind == "sandbox.orphan_reconciled")
        .filter_map(|e| audit_proto::SandboxOrphanReconciledPayload::decode(&e.payload[..]).ok())
        .find(|p| p.sandbox_id == sandbox_id)
        .context("expected a sandbox.orphan_reconciled audit for the survivor")?;
    anyhow::ensure!(
        reconciled.reason == "daemon_restart",
        "the row must reconcile as daemon_restart; got {:?}",
        reconciled.reason
    );
    anyhow::ensure!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    store.close().await;
    eprintln!(
        "{test_name}: VMM {handle_str} was there after the proxd SIGKILL and gone after \
         the restart; row orphaned, sandbox.orphan_reconciled reason=daemon_restart"
    );
    Ok(())
}

// =============================================================================
// byzantion/9.6 — the 9p-vs-tmpfs-vs-native writable-workspace BENCHMARK
// =============================================================================
//
// A single env-gated live test times three fs-bound workloads (a 2,000-file
// repo generation + `git status`, a 200-iteration editor-save loop, and an
// `npm install`) across three substrates in ONE run: the 9p share (a
// workspace-only FC launch → `/workspace`), guest tmpfs (a no-host-paths FC
// launch → `/workspace`, same guest path), and host-native (the same scripts on
// Odin's NVMe). The measured command bodies are byte-identical across
// substrates (`BENCH_STAGE_*`); only the substrate label, bench root, and the
// host arm's npm cache/HOME differ, so mount realization is the only variable.
// The numbers set `docs/future/0049` §2's Cloud-Hypervisor recast threshold
// (PRD §9.6 / acceptance #11); the test asserts STRUCTURE only (every cell
// present, exits clean) — a benchmark that asserts speed is a flake generator.

/// One `BENCH substrate=.. workload=.. rep=.. ms=..` sample emitted by the
/// in-shell bench scripts. A negative `ms` is a recorded skip (the host arm
/// without npm). The `rep` index only bounds the sample COUNT per (substrate,
/// workload) in the completeness check, so it is not retained here.
struct BenchSample {
    substrate: String,
    workload: String,
    ms: i64,
}

/// Parse the `BENCH ` sample lines out of a captured stream (ignores
/// `BENCH_SUMMARY`/`BENCH_META`, which start `BENCH_`, not `BENCH `).
fn parse_bench_lines(raw: &[u8]) -> Vec<BenchSample> {
    let text = String::from_utf8_lossy(raw);
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("BENCH ") else {
            continue;
        };
        let (mut substrate, mut workload, mut ms) = (None, None, None);
        for tok in rest.split_whitespace() {
            let Some((k, v)) = tok.split_once('=') else {
                continue;
            };
            match k {
                "substrate" => substrate = Some(v.to_string()),
                "workload" => workload = Some(v.to_string()),
                "ms" => ms = v.parse().ok(),
                _ => {}
            }
        }
        if let (Some(substrate), Some(workload), Some(ms)) = (substrate, workload, ms) {
            out.push(BenchSample {
                substrate,
                workload,
                ms,
            });
        }
    }
    out
}

/// Median of the non-negative `ms` values (skips excluded); `None` if every
/// matching sample was a skip.
fn median_ms(samples: &[&BenchSample]) -> Option<i64> {
    let mut vals: Vec<i64> = samples.iter().map(|s| s.ms).filter(|&m| m >= 0).collect();
    if vals.is_empty() {
        return None;
    }
    vals.sort_unstable();
    Some(vals[vals.len() / 2])
}

/// Parse a captured stream's `BENCH ` samples into `samples`, re-emitting the
/// raw `BENCH`/`BENCH_META` lines to the transcript (the guest exec's stdout is
/// captured, not streamed, so the runner + close text read them from here).
fn collect_bench(test_name: &str, raw: &[u8], samples: &mut Vec<BenchSample>) {
    for line in String::from_utf8_lossy(raw).lines() {
        let l = line.trim();
        if l.starts_with("BENCH ") || l.starts_with("BENCH_META") {
            eprintln!("{test_name}: {l}");
        }
    }
    samples.extend(parse_bench_lines(raw));
}

// The measured stage bodies. `set -eu`, `SUB=`, `B=` (and, on the host arm, the
// npm cache/HOME exports) are prepended as a header by `bench_stage_scripts`;
// these are the byte-identical timed workloads. `date +%s%N` is GNU-coreutils
// (the Debian-trixie guest and the Odin host both have it); the arithmetic is
// POSIX and fits i64 (epoch-ns is ~1.7e18 < 9.2e18).

/// Stage 1: generate a 2,000-file repo (10×5×40), commit it, then time three
/// clean `git status --porcelain` runs — the metadata-chatty read shape.
const BENCH_STAGE_GEN_STATUS: &str = r#"
now() { date +%s%N; }
mkdir -p "$B/repo"; cd "$B/repo"
t0=$(now)
d=0
while [ $d -lt 10 ]; do
  s=0
  while [ $s -lt 5 ]; do
    mkdir -p "d$d/s$s"
    f=0
    while [ $f -lt 40 ]; do
      printf 'proxenos bench %s d%s s%s f%s line\n' "$SUB" "$d" "$s" "$f" > "d$d/s$s/f$f.txt"
      f=$((f+1))
    done
    s=$((s+1))
  done
  d=$((d+1))
done
t1=$(now); echo "BENCH substrate=$SUB workload=repo_gen rep=1 ms=$(( (t1 - t0) / 1000000 ))"
git init -q -b main .
git -c user.email=bench@proxenos -c user.name=bench add -A
git -c user.email=bench@proxenos -c user.name=bench commit -qm bench
r=1
while [ $r -le 3 ]; do
  t0=$(now); git status --porcelain > /dev/null; t1=$(now)
  echo "BENCH substrate=$SUB workload=git_status rep=$r ms=$(( (t1 - t0) / 1000000 ))"
  r=$((r+1))
done
echo "BENCH_META substrate=$SUB stage=repo files=2000 node=$(node --version 2>/dev/null || echo none) git=$(git --version | cut -d' ' -f3)"
"#;

/// Stage 2: three reps of a 200-iteration editor-save loop (append, create,
/// rename-over) across the tree — the fs-bound write/rename shape.
const BENCH_STAGE_EDIT_LOOP: &str = r#"
now() { date +%s%N; }
cd "$B/repo"
r=1
while [ $r -le 3 ]; do
  t0=$(now)
  i=0
  while [ $i -lt 200 ]; do
    f="d$((i%10))/s$((i%5))/f$((i%40)).txt"
    printf 'edit %s\n' "$i" >> "$f"
    printf 'newcontent %s\n' "$i" > "$f.new"
    mv "$f.new" "$f"
    i=$((i+1))
  done
  t1=$(now); echo "BENCH substrate=$SUB workload=edit_loop rep=$r ms=$(( (t1 - t0) / 1000000 ))"
  r=$((r+1))
done
"#;

/// Stage 3: warm the npm cache (untimed, off-substrate), then time an
/// `express` install into the substrate — the extract-many-small-files +
/// `.bin`-symlink shape (the ADR-0027-admitted workload). `--prefer-offline`
/// with the immediately-warmed cache is effectively network-free while staying
/// robust to a transient registry hiccup; a host without npm records a skip.
const BENCH_STAGE_NPM: &str = r#"
now() { date +%s%N; }
PKG=express@4
if ! command -v npm >/dev/null 2>&1; then
  echo "BENCH substrate=$SUB workload=npm_install rep=1 ms=-1 skipped=no_npm"
  exit 0
fi
mkdir -p "$B/warm"
( cd "$B/warm" && npm install --no-audit --no-fund --loglevel=error "$PKG" >/dev/null 2>&1 ) || true
mkdir -p "$B/npm"; cd "$B/npm"
t0=$(now)
if npm install --prefer-offline --no-audit --no-fund --loglevel=error "$PKG" >/dev/null 2>&1; then rc=0; else rc=$?; fi
t1=$(now)
pkgs=$(ls node_modules 2>/dev/null | wc -l | tr -d ' ')
echo "BENCH substrate=$SUB workload=npm_install rep=1 ms=$(( (t1 - t0) / 1000000 )) rc=$rc pkgs=$pkgs"
echo "BENCH_META substrate=$SUB stage=npm npm=$(npm --version) pkg=$PKG"
"#;

/// The three timed stage scripts (with per-exec wall ceilings) for a substrate.
/// `host_npm` = `Some((cache_dir, home_dir))` on the host-native arm, `None`
/// in-guest (the recipe already sets HOME=/harness with its npm cache there).
fn bench_stage_scripts(
    substrate: &str,
    bench_root: &str,
    host_npm: Option<(&str, &str)>,
) -> [(String, u64); 3] {
    let mut header = format!("set -eu\nSUB={substrate}\nB={bench_root}\n");
    if let Some((cache, home)) = host_npm {
        header.push_str(&format!(
            "export npm_config_cache={cache}\nexport HOME={home}\n"
        ));
    }
    let build = |body: &str| format!("{header}{body}");
    [
        (build(BENCH_STAGE_GEN_STATUS), 240_000),
        (build(BENCH_STAGE_EDIT_LOOP), 180_000),
        (build(BENCH_STAGE_NPM), 240_000),
    ]
}

/// byzantion/9.6 — the writable-workspace BENCHMARK (Linux-arc close, half 2).
/// Times {9p share, guest tmpfs, host native} on the three fs workloads and
/// emits `BENCH_SUMMARY`/`BENCH_META` lines the `tools/m96` runner records into
/// `results/M9.6.jsonl`; the medians go into the PRD §9.6 close-text table and
/// set `future/0049` §2's threshold. Gated on `PROXENOS_LIVE_INTERNET_TESTS`
/// (the npm warm hits the registry); no inference engine needed. The FC tier
/// self-skips through the workspace launch's `unavailable`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_workspace_bench_9p_tmpfs_native() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_fc_workspace_bench_9p_tmpfs_native";
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }

    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;
    let recipe_id = recipe_register(
        &mut d,
        &recipe_cap,
        no_internet_vm_launch_recipe_proto("claude-code-fc-bench"),
    )
    .await?;

    let mut samples: Vec<BenchSample> = Vec::new();

    // ---- arm 9p: workspace-only launch → /workspace is a 9p share ----------
    // The ONLY self-skip point (a tier-less host surfaces `unavailable`).
    let ws = TempDir::new().context("9p workspace tempdir")?;
    let Some(vm9p) = recipe_launch_workspace_share_or_skip(
        &mut d,
        &recipe_cap,
        &recipe_id,
        ws.path(),
        test_name,
    )
    .await?
    else {
        return Ok(());
    };
    // A failure before either destroy below leaves a Firecracker VM running,
    // and its VMM can outlive the daemon: destroy what is left before
    // propagating.
    let outcome: Result<()> = async {
        anyhow::ensure!(
            vm9p.kind == "native_linux_vm",
            "the 9p arm should be native_linux_vm: {}",
            vm9p.kind
        );
        for (script, wall) in bench_stage_scripts("9p", "/workspace/bench", None) {
            let r = sandbox_exec_when_ready(
                &mut d,
                &vm9p.sandbox_id,
                &recipe_sh(&script, wall),
                &vm9p.exec_capability_id,
            )
            .await?;
            anyhow::ensure!(
                r.has_exit_code && r.exit_code == 0,
                "9p bench stage failed (exit {}): {}",
                r.exit_code,
                String::from_utf8_lossy(&r.stderr)
            );
            collect_bench(test_name, &r.stdout, &mut samples);
        }
        sandbox_destroy(&mut d, &vm9p.sandbox_id, &vm9p.lifecycle_capability_id).await?;

        // ---- arm tmpfs: no-host-paths launch → /workspace is guest tmpfs -------
        // A skip HERE (after the 9p arm ran) is a hard error, not a self-skip.
        let vmt = recipe_launch_no_host_paths_or_skip(&mut d, &recipe_cap, &recipe_id, test_name)
            .await?
            .context("the tmpfs arm launch failed though the 9p arm just succeeded")?;
        anyhow::ensure!(
            vmt.kind == "native_linux_vm",
            "the tmpfs arm should be native_linux_vm: {}",
            vmt.kind
        );
        for (script, wall) in bench_stage_scripts("tmpfs", "/workspace/bench", None) {
            let r = sandbox_exec_when_ready(
                &mut d,
                &vmt.sandbox_id,
                &recipe_sh(&script, wall),
                &vmt.exec_capability_id,
            )
            .await?;
            anyhow::ensure!(
                r.has_exit_code && r.exit_code == 0,
                "tmpfs bench stage failed (exit {}): {}",
                r.exit_code,
                String::from_utf8_lossy(&r.stderr)
            );
            collect_bench(test_name, &r.stdout, &mut samples);
        }
        sandbox_destroy(&mut d, &vmt.sandbox_id, &vmt.lifecycle_capability_id).await?;

        // ---- arm native: the same scripts on the host (Odin NVMe) --------------
        let nat = TempDir::new().context("native bench tempdir")?;
        let nat_cache = TempDir::new().context("native npm cache tempdir")?;
        let nat_home = TempDir::new().context("native npm home tempdir")?;
        let nat_root = nat.path().display().to_string();
        let nat_cache_s = nat_cache.path().display().to_string();
        let nat_home_s = nat_home.path().display().to_string();
        for (script, _wall) in bench_stage_scripts(
            "native",
            &nat_root,
            Some((nat_cache_s.as_str(), nat_home_s.as_str())),
        ) {
            let out = tokio::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(&script)
                .output()
                .await
                .context("run the native bench stage")?;
            anyhow::ensure!(
                out.status.success(),
                "native bench stage failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            );
            collect_bench(test_name, &out.stdout, &mut samples);
        }

        // ---- structural completeness: every (substrate, workload) cell present -
        let expected: [(&str, u32); 4] = [
            ("repo_gen", 1),
            ("git_status", 3),
            ("edit_loop", 3),
            ("npm_install", 1),
        ];
        for sub in ["9p", "tmpfs", "native"] {
            for (workload, want) in expected {
                let got = samples
                    .iter()
                    .filter(|s| s.substrate == sub && s.workload == workload)
                    .count() as u32;
                anyhow::ensure!(
                    got == want,
                    "benchmark incomplete: {sub}/{workload} has {got} samples, expected {want}"
                );
            }
        }

        // ---- medians + the ratio summary the runner greps ----------------------
        let med = |sub: &str, workload: &str| -> Option<i64> {
            let rows: Vec<&BenchSample> = samples
                .iter()
                .filter(|s| s.substrate == sub && s.workload == workload)
                .collect();
            median_ms(&rows)
        };
        let fmt = |v: Option<i64>| v.map(|m| m.to_string()).unwrap_or_else(|| "na".into());
        let ratio = |num: Option<i64>, den: Option<i64>| match (num, den) {
            (Some(n), Some(d)) if d > 0 => format!("{:.1}", n as f64 / d as f64),
            _ => "na".into(),
        };
        for (workload, _) in expected {
            let p9 = med("9p", workload);
            let tm = med("tmpfs", workload);
            let na = med("native", workload);
            eprintln!(
                "{test_name}: BENCH_SUMMARY workload={workload} 9p_ms={} tmpfs_ms={} native_ms={} \
             9p_over_tmpfs={}x 9p_over_native={}x",
                fmt(p9),
                fmt(tm),
                fmt(na),
                ratio(p9, tm),
                ratio(p9, na),
            );
        }
        eprintln!(
            "{test_name}: benchmark complete — {} samples recorded",
            samples.len()
        );
        Ok(())
    }
    .await;
    if outcome.is_err() {
        destroy_live_vms(&mut d).await;
    }
    outcome
}
