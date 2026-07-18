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
use proxenos_sandbox::backend::kernel_features::KernelFeatures;
use std::time::Duration;
use tempfile::TempDir;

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

// =============================================================================
// byzantion/8.5 — the Firecracker (micro-VM tier) lane. No kernel-feature
// pre-gate: the tier needs KVM + the pinned firecracker binary + the
// embedded FC guest, not cgroup-v2/userns, and a tier-less host self-skips
// through the launch's `unavailable` (`recipe_launch_no_host_paths_or_skip`).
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

/// byzantion/8.5 arm (b): COEXISTENCE — a Firecracker micro-VM sandbox and
/// a youki container sandbox alive under ONE daemon, concurrency proven by
/// serving an exec in EACH while both run (the runtime two-backend registry
/// composition, live). The VM half launches the no-internet variant at the
/// NativeVm floor with no host paths; the container half launches the plain
/// variant with the two host dirs. Either half's missing prerequisites
/// self-skip (the VM is destroyed first when the youki half skips).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_coexists_with_youki_sandbox() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_fc_coexists_with_youki_sandbox";
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;

    // The micro-VM half.
    let vm_recipe = recipe_register(
        &mut d,
        &recipe_cap,
        no_internet_vm_launch_recipe_proto("claude-code-fc-coexist"),
    )
    .await?;
    let Some(vm) =
        recipe_launch_no_host_paths_or_skip(&mut d, &recipe_cap, &vm_recipe, test_name).await?
    else {
        return Ok(());
    };
    anyhow::ensure!(
        vm.kind == "native_linux_vm",
        "the VM half should be native_linux_vm: {}",
        vm.kind
    );

    // The container half, launched while the VM is alive.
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
        // The FC half is up but the youki prerequisites are missing: tear
        // the VM down and let the skip above name the missing half.
        sandbox_destroy(&mut d, &vm.sandbox_id, &vm.lifecycle_capability_id).await?;
        return Ok(());
    };
    anyhow::ensure!(
        container.kind == "native_linux",
        "the container half should be native_linux: {}",
        container.kind
    );

    // BOTH alive: prove concurrency by serving an exec in each, not by rows.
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
    eprintln!(
        "{test_name}: COEXISTENCE {} (native_linux_vm) + {} (native_linux) both served \
         execs concurrently",
        vm.sandbox_id, container.sandbox_id
    );

    sandbox_destroy(
        &mut d,
        &container.sandbox_id,
        &container.lifecycle_capability_id,
    )
    .await?;
    sandbox_destroy(&mut d, &vm.sandbox_id, &vm.lifecycle_capability_id).await?;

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
/// reconcile reason `pid_dead`), the firecracker VMM SURVIVES daemon death
/// (spike S5) — so the restarted daemon's `reconcile_at_startup` must find
/// a live survivor, identity-check the persisted `fc_<pid>_<starttime>`
/// handle, and `killpg` the VMM process group. The reason assertion is
/// EXACT: `daemon_restart` is the alive-survivor branch, so it doubles as
/// the structural proof the VMM outlived the crash.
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
    anyhow::ensure!(
        vm.kind == "native_linux_vm",
        "expected native_linux_vm: {}",
        vm.kind
    );
    let sandbox_id = vm.sandbox_id.clone();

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

    // Hard crash: SIGKILL proxd, fresh proxd on the same state dir;
    // reconcile_at_startup runs before the IPC listener binds.
    d.restart().await?;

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
        "the VMM pid {} should be reaped by the identity-checked killpg",
        handle.pid
    );
    anyhow::ensure!(
        !handle.identity_matches(),
        "the handle identity should no longer match after the reap"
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
        "the surviving VMM must reconcile as daemon_restart (the alive-survivor \
         branch — spike S5); got {:?}",
        reconciled.reason
    );
    anyhow::ensure!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    store.close().await;
    eprintln!(
        "{test_name}: ORPHAN-KILL — VMM {handle_str} survived the proxd SIGKILL, reaped \
         by the identity-checked killpg; row orphaned, sandbox.orphan_reconciled \
         reason=daemon_restart"
    );
    Ok(())
}
