// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/phase-12 M12.5a/M12.5b — the daemon-mediated Windows proof.
//!
//! A real `proxd` child, driven over a Windows named pipe of the run's own,
//! creates a per-UVM HCS sandbox through the frozen `SandboxRegistry` + dispatch
//! (NOT the M12.4 direct-`NativeWindowsVmBackend::new` construction test), execs
//! inside it, exercises BOTH per-UVM data-planes, and tears down.
//!
//! **M12.5b (the privilege split):** proxd no longer performs HCS itself — it
//! delegates create/start/shutdown to a separate privileged **helper** process
//! (launched here as a console child; the SCM-service packaging is verified
//! separately) over the scoped helper pipe. The per-user daemon never holds the
//! elevated token. The lifecycle proof below is therefore now end-to-end under the
//! split:
//!
//! 1. Lifecycle: `OpenSession` (the uid-0 pipe peer ⇒ seeded owner) ->
//!    `SandboxCreate` (a `DnsAllowList(example.com)` spec carrying
//!    `Mount::InferenceSocket`, so the backend binds BOTH the egress(52001) and
//!    inference(52002) HvSocket listeners in `create()`) -> a readiness exec ->
//!    `SandboxDestroy`.
//! 2. Egress data-plane: exec `proxenos-agent-entrypoint --egress-selftest`, which
//!    dials the host egress listener and `CONNECT`s a host outside the policy ->
//!    the daemon proxy answers `403` and records `network.connection_denied`
//!    (asserted via `QueryAuditLog`).
//! 3. Inference data-plane: exec `--inference-selftest`, which dials the host
//!    inference listener and gets `200` from the free zero-pool `/v1/models` probe.
//!
//! The full brokered `claude -p` flagship (the fat Node guest) is M12.6 — this is
//! the narrow data-plane proof. HCS needs elevation + a non-empty embedded guest
//! image (built with `PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE`), so the test is
//! `#![cfg(windows)]` + opt-in (`PROXENOS_RUN_WINDOWS_DAEMON_E2E=1`) and
//! self-skips on hosted CI — the `windows_seam.rs` pattern.

#![cfg(windows)]

use crate::isolated::{ReapOnDrop, test_pipe_name};
use anyhow::{Context, Result, anyhow, bail};
use prost::Message;
use proxenos_capabilities::{
    AllowedDestination, CapabilityGrant, DnsHostPattern, NetworkPolicy, Protocol, encode_grant,
};
use proxenos_ipc::Connection;
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::recipes as recipes_proto;
use proxenos_proto::sandbox as sbx;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tempfile::TempDir;
use tokio::process::Command;
use tokio::time::Instant;

/// The opt-in: the test self-skips (green) unless explicitly enabled, because it
/// needs a real HCS host (Mjolnir) + an embedded guest image.
fn opt_in() -> bool {
    std::env::var_os("PROXENOS_RUN_WINDOWS_DAEMON_E2E").is_some()
}

/// The recipe-launch proof additionally needs real internet: the seeded
/// `claude-code` recipe's `npm install -g @anthropic-ai/claude-code` rides the
/// CONNECT egress out to the npm registry.
fn internet_opt_in() -> bool {
    std::env::var_os("PROXENOS_LIVE_INTERNET_TESTS").is_some()
}

static REQ: AtomicU64 = AtomicU64::new(1);
fn next_id() -> u64 {
    REQ.fetch_add(1, Ordering::Relaxed)
}

/// The privileged-helper console child + a per-user proxd, the M12.5b split's
/// shared launch scaffolding (two `#[tokio::test]` users below).
///
/// M12.5b: proxd no longer does HCS itself — it delegates create/start/shutdown
/// to the privileged helper over the scoped pipe. The helper is launched as a
/// console child (the split's "separate privileged process"; the SCM-service
/// packaging is verified separately) serving the default helper pipe, ACL'd to
/// the test user's SID so proxd (same user) can connect. The helper binary is
/// proxd's sibling in target/<profile>/; `cargo build -p proxenos-hcs-helper`
/// must have run first (the Mjolnir runbook builds the whole chain).
///
/// Dropping it kills and waits for both children, proxd first, before the
/// state dir goes ([`ReapOnDrop`]; there is no SIGTERM on Windows).
struct DaemonProcs {
    _proxd: ReapOnDrop,
    /// The pipe this proxd serves, never the default one: a live seat may be
    /// serving that, and the test would write into its store
    /// (owed/release-readiness/t7/12).
    pipe: String,
    /// `None` when the run uses the installed `proxenos-hcs-helper` service
    /// (`PROXENOS_E2E_USE_INSTALLED_HELPER=1`), which already serves the
    /// default helper pipe.
    _helper: Option<ReapOnDrop>,
    _state_dir: TempDir,
    /// The early lock sits beside the state dir, so `_state_dir` is made
    /// inside this temp dir and the parent is kept alive: the lock lands here
    /// and goes with it, not in the system temp dir (rr-j2-rig-5). Declared
    /// after `_state_dir`, so it drops after it.
    _state_parent: TempDir,
}

/// The privileged helper as a console child, ACL'd to the test user's SID.
async fn spawn_console_helper(helper_bin: &Path) -> Result<ReapOnDrop> {
    let helper_sid =
        proxenos_hcs::current_user_sid().context("resolve current user SID for the helper ACL")?;
    let helper = Command::new(helper_bin)
        .arg("console")
        .arg("--allow-sid")
        .arg(&helper_sid)
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .spawn()
        .with_context(|| {
            format!(
                "spawn helper {} (build proxenos-hcs-helper first)",
                helper_bin.display()
            )
        })?;
    let mut helper = ReapOnDrop(helper);
    // Let the helper bind its pipe before proxd first delegates (at create()).
    tokio::time::sleep(Duration::from_secs(1)).await;
    // It cannot bind a pipe the installed service already serves. proxd would
    // then use that service, and the test would pass without this helper.
    if let Some(status) = helper.try_wait().context("poll the console helper")? {
        anyhow::bail!(
            "the console helper exited at once ({status}); if the installed \
             helper service is running, set PROXENOS_E2E_USE_INSTALLED_HELPER=1 \
             to use it"
        );
    }
    Ok(helper)
}

async fn spawn_helper_and_proxd() -> Result<DaemonProcs> {
    let daemon_bin = env!("CARGO_BIN_EXE_proxd");
    let helper_bin = Path::new(daemon_bin)
        .parent()
        .expect("proxd bin has a parent dir")
        .join("proxenos-hcs-helper.exe");
    let helper = if std::env::var_os("PROXENOS_E2E_USE_INSTALLED_HELPER").is_some() {
        None
    } else {
        Some(spawn_console_helper(&helper_bin).await?)
    };

    // A FRESH state-dir so this test account's named-pipe peer is seeded as the
    // owner (a dir already holding a user with a different uid_or_sid refuses
    // it — R4). Since R39 that identity is the connecting account's real SID,
    // not the uid-0 placeholder, which makes the freshness requirement
    // stronger, not weaker: a state dir seeded by another account now refuses
    // rather than silently sharing one owner record.
    let (state_parent, state_dir) = crate::isolated::state_tempdir().context("create tempdir")?;
    let pipe = test_pipe_name();
    let proxd = Command::new(daemon_bin)
        .arg("--state-dir")
        .arg(state_dir.path())
        .arg("--log-level")
        .arg("info")
        // Doctor-enabled since byzantion/7.2 (the M12.5b R3 skip is retired): the
        // startup probe runs against the real Credential Manager, so this suite
        // needs a DPAPI-capable session — an interactive/console logon, NOT a
        // key-based SSH one (see the 7.2 session-type matrix; tools/fleet/
        // win-custody-probe.ps1 -Mode probe checks a session in seconds).
        // (M12.5b retired PROXENOS_WINDOWS_ALLOW_ADMIN_BIND: the backend appends the
        // daemon's own user SID to the bind SDDL, covering both postures.)
        // A short reconcile interval (the default is 30s): the startup probe fires
        // before the brokered-flagship test registers its backend, so the pool is
        // only discovered on a later periodic tick. 2s keeps the wait_for_pool wait
        // tight. Harmless to the no-backend lifecycle tests (reconcile is a no-op).
        .env("PROXENOS_POOL_PROBE_INTERVAL", "2")
        .env(proxenos_ipc::TEST_PIPE_NAME_ENV, &pipe)
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .spawn()
        .context("spawn proxd")?;
    Ok(DaemonProcs {
        _proxd: ReapOnDrop(proxd),
        pipe,
        _helper: helper,
        _state_dir: state_dir,
        _state_parent: state_parent,
    })
}

#[tokio::test]
async fn windows_daemon_create_exec_destroy_with_dataplanes() -> Result<()> {
    if !opt_in() {
        eprintln!(
            "skipping windows_daemon_e2e: set PROXENOS_RUN_WINDOWS_DAEMON_E2E=1 on an \
             elevated HCS host (proxd built with PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE)"
        );
        return Ok(());
    }
    let procs = spawn_helper_and_proxd().await?;
    run(&procs.pipe).await
}

/// M12.6a: the seeded `claude-code` recipe launches into a real HCS UVM on the
/// VHDX flagship guest — the setup `npm install -g @anthropic-ai/claude-code`
/// completes over the CONNECT egress, and `claude --version` runs in-guest off the
/// writable `/harness` tmpfs mount. The recipe-launch proof of the milestone, on the
/// daemon-mediated path (LaunchRecipe over the named pipe). Layers the
/// real-internet gate on top of the HCS opt-in.
#[tokio::test]
async fn windows_daemon_recipe_launch_claude_code() -> Result<()> {
    if !opt_in() {
        eprintln!(
            "skipping windows recipe-launch: set PROXENOS_RUN_WINDOWS_DAEMON_E2E=1 on an \
             elevated HCS host (proxd built with the FAT PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE)"
        );
        return Ok(());
    }
    if !internet_opt_in() {
        eprintln!(
            "skipping windows recipe-launch: set PROXENOS_LIVE_INTERNET_TESTS=1 (the seeded \
             claude-code recipe's `npm install -g` rides the CONNECT egress)"
        );
        return Ok(());
    }
    let procs = spawn_helper_and_proxd().await?;
    run_recipe_launch(&procs.pipe).await
}

/// M12.6b — the recorded brokered LM Studio flagship (the `windows-native` MERGE
/// GATE / PRD acceptance #5). Claude Code in an HCS UVM brokers a real `claude -p`
/// inference through the per-UVM inference data-plane (HvSocket 52002) -> the
/// daemon endpoint -> a host **LM Studio** backend (the EXISTING `LmStudioAdapter`,
/// keyless local), and the daemon records a `route.decided` attributed to that
/// sandbox. This is the first REAL brokered inference round-trip over HvSocket
/// 52002 (M12.5a proved only the `/v1/models` selftest GET; M12.6a only npm +
/// `claude --version`).
///
/// The Windows twin of `common::drive_live_claude_code_broker_lmstudio` (the
/// UDS-only macOS/Linux flagship): register LM Studio over IPC tag 70 ->
/// daemon-probe discovers the unclassified pool (NO class override — the
/// zero-operator-action proof) -> launch the seeded `claude-code` recipe UNEDITED
/// (`proxenos://broker` + `model_override: proxenos/default` -> the seeded
/// `AliasTarget::Any` alias) -> `claude -p` -> assert the `route.decided`.
///
/// Layers the LM Studio gates on top of the HCS + internet opt-ins. `claude -p`
/// (NOT the interactive variant) is scriptable, recordable, and keyless — the
/// interactive variant needs a real `sk-ant-api` handle for its hardcoded
/// preflight (see `project_claude_interactive_anthropic_preflight`), which a
/// brokered recipe deliberately refuses.
#[tokio::test]
async fn windows_daemon_brokered_flagship_lmstudio() -> Result<()> {
    if !opt_in() {
        eprintln!(
            "skipping windows brokered flagship: set PROXENOS_RUN_WINDOWS_DAEMON_E2E=1 on an \
             elevated HCS host (proxd built with the FAT PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE)"
        );
        return Ok(());
    }
    if !internet_opt_in() {
        eprintln!(
            "skipping windows brokered flagship: set PROXENOS_LIVE_INTERNET_TESTS=1 (the seeded \
             claude-code recipe's `npm install -g` rides the CONNECT egress)"
        );
        return Ok(());
    }
    if std::env::var_os("PROXENOS_LIVE_LMSTUDIO_TESTS").is_none() {
        eprintln!(
            "skipping windows brokered flagship: set PROXENOS_LIVE_LMSTUDIO_TESTS=1 with LM Studio \
             serving a capable model on this host"
        );
        return Ok(());
    }
    let Ok(model) = std::env::var("PROXENOS_LIVE_LMSTUDIO_MODEL") else {
        eprintln!(
            "skipping windows brokered flagship: set PROXENOS_LIVE_LMSTUDIO_MODEL to the model id \
             LM Studio serves (the pool's model_variant_id)"
        );
        return Ok(());
    };
    let base_url = std::env::var("PROXENOS_LIVE_LMSTUDIO_BASE_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:1234/v1".to_string());

    let procs = spawn_helper_and_proxd().await?;
    run_brokered_flagship(&procs.pipe, &model, &base_url).await
}

async fn run(pipe: &str) -> Result<()> {
    // No discovery file on Windows — the rig named the pipe. Poll connect
    // until proxd has bound the pipe (it retries ERROR_PIPE_BUSY internally).
    let mut conn = connect_with_retry(pipe, Duration::from_secs(30)).await?;

    // ---- Open session: the uid-0 pipe peer is the seeded owner --------------
    let open = send_open_session(&mut conn).await?;
    assert_eq!(
        open.bindings[0].role_id, "owner",
        "pipe peer must seed as owner"
    );
    let sandbox_name_hint = "windows-dataplane-proof";

    // ---- Resolve the owner's SandboxLifecycle cap ---------------------------
    let caps = send_list_capabilities(&mut conn, "session").await?;
    let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;

    // ---- Mint a NetworkPolicy cap granting exactly example.com:443 ----------
    // The DnsAllowList spec requests the same single destination, so it passes
    // the create-time attenuation gate (requested ⊆ grant).
    let netpolicy_cap = send_issue_capability(
        &mut conn,
        &encode_grant(&CapabilityGrant::NetworkPolicy(allow_example_policy())),
        "windows-proof-network-policy",
    )
    .await?;

    // ---- Create: DnsAllowList + InferenceSocket -> BOTH data-planes bind ----
    let spec = build_dns_inference_spec(&allow_example_policy(), sandbox_name_hint);
    let created = send_sandbox_create(&mut conn, &spec, &lifecycle_cap, &netpolicy_cap).await?;
    let sandbox_id = created.sandbox_id.clone();
    assert!(!sandbox_id.is_empty(), "create returned no sandbox id");
    eprintln!(
        "windows_daemon_e2e: created sandbox {sandbox_id} (kind {})",
        created.kind
    );

    // The created sandbox's name is what the SandboxExec cap scopes to.
    let got = send_sandbox_get(&mut conn, &sandbox_id).await?;
    let sandbox_name = got
        .sandbox
        .ok_or_else(|| anyhow!("get returned no sandbox"))?
        .name;
    let exec_cap = send_issue_capability(
        &mut conn,
        &encode_grant(&CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![sandbox_name.clone()],
        }),
        "windows-proof-sandbox-exec",
    )
    .await?;

    // ---- Wait for the control handshake by exec'ing a readiness probe -------
    // create() returns before the in-guest daemon completes the hv_sock
    // handshake; exec answers an error until the channel is live.
    wait_until_ready(&mut conn, &sandbox_id, &exec_cap, Duration::from_secs(60)).await?;

    // ---- Egress data-plane: CONNECT to a non-allowed host -> 403 + audit ----
    match sandbox_exec(
        &mut conn,
        &sandbox_id,
        &["/sbin/proxenos-agent-entrypoint", "--egress-selftest"],
        &exec_cap,
    )
    .await?
    {
        ExecOutcome::Report(r) => assert_eq!(
            r.exit_code,
            0,
            "egress self-test failed (expected a policy denial): {}",
            String::from_utf8_lossy(&r.stderr)
        ),
        ExecOutcome::Err(e) => bail!("egress self-test exec error: {e:?}"),
    }

    // ---- An exec's own variable arrives whole (future/0214) ------------------
    // The text of a recipe's agent instructions is handed over like this: spaces,
    // quotes and line breaks, none of which the kernel command line could carry.
    let text = "one \"two\" 'three' $HOME `id` %s \\n a=b\n\n  line three";
    let mut with_env = sbx::ExecCommandProto::decode(
        build_exec_sh_payload("printf '%s' \"$PROXENOS_INSTRUCTIONS\"", 30_000).as_slice(),
    )?;
    with_env.env = vec![sbx::EnvEntryProto {
        name: "PROXENOS_INSTRUCTIONS".into(),
        value: Some(sbx::EnvValueProto {
            value: Some(sbx::env_value_proto::Value::Literal(text.into())),
        }),
    }];
    match exec_command(&mut conn, &sandbox_id, with_env.encode_to_vec(), &exec_cap).await? {
        ExecOutcome::Report(r) => assert_eq!(
            (r.exit_code, String::from_utf8_lossy(&r.stdout).as_ref()),
            (0, text),
            "{}",
            String::from_utf8_lossy(&r.stderr)
        ),
        ExecOutcome::Err(e) => bail!("exec with a variable: {e:?}"),
    }

    // ---- Inference data-plane: GET /v1/models -> 200 ------------------------
    match sandbox_exec(
        &mut conn,
        &sandbox_id,
        &["/sbin/proxenos-agent-entrypoint", "--inference-selftest"],
        &exec_cap,
    )
    .await?
    {
        ExecOutcome::Report(r) => assert_eq!(
            r.exit_code,
            0,
            "inference self-test failed (expected 200 from /v1/models): {}",
            String::from_utf8_lossy(&r.stderr)
        ),
        ExecOutcome::Err(e) => bail!("inference self-test exec error: {e:?}"),
    }

    // ---- The authoritative egress proof: the daemon recorded the denial -----
    let denied = send_query_audit(&mut conn, "network.connection_denied").await?;
    let for_sandbox = denied
        .entries
        .iter()
        .filter(|e| e.actor_sandbox == sandbox_id)
        .count();
    assert!(
        for_sandbox >= 1,
        "expected >=1 network.connection_denied for sandbox {sandbox_id}; got entries {:?}",
        denied.entries
    );

    // ---- Destroy + the lifecycle audit trail --------------------------------
    // The lifecycle kinds are attributed to the creating/destroying SESSION, not
    // to `actor_sandbox` (the sandbox is the object, not the actor — unlike
    // `network.connection_denied` above, whose connection originates FROM the
    // sandbox). A fresh state-dir runs exactly one sandbox lifecycle, so any
    // entry of each kind belongs to this run.
    send_sandbox_destroy(&mut conn, &sandbox_id, &lifecycle_cap).await?;
    for kind in [
        "sandbox.created",
        "sandbox.exec_completed",
        "sandbox.destroyed",
    ] {
        let resp = send_query_audit(&mut conn, kind).await?;
        assert!(
            !resp.entries.is_empty(),
            "expected at least one {kind} audit (fresh state-dir, one sandbox lifecycle)"
        );
    }

    let _ = send_close_session(&mut conn).await;
    Ok(())
}

// =============================================================================
// M12.6a — the recipe-launch proof
// =============================================================================

async fn run_recipe_launch(pipe: &str) -> Result<()> {
    let mut conn = connect_with_retry(pipe, Duration::from_secs(30)).await?;

    // ---- Open session: the uid-0 pipe peer is the seeded owner --------------
    let open = send_open_session(&mut conn).await?;
    assert_eq!(
        open.bindings[0].role_id, "owner",
        "pipe peer must seed as owner"
    );

    // ---- Resolve RecipeManage + find the seeded `claude-code` recipe --------
    // (Its seed proves the guest_path POSIX fix already; here we launch it.)
    let caps = send_list_capabilities(&mut conn, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;
    let recipe_id = send_list_recipes_find(&mut conn, &recipe_cap, "claude-code").await?;
    eprintln!("windows_daemon_e2e: launching seeded recipe claude-code ({recipe_id})");

    // ---- Launch: provisions a UVM, pre-issues caps, runs the npm-install setup
    // over the CONNECT egress. WORKSPACE-ONLY (byzantion/9.10): /workspace binds
    // a throwaway tempdir (a vp9fs share on this tier); /harness is guest tmpfs
    // scratch. This proves the launch + in-guest Claude Code (M12.6a).
    let workspace = TempDir::new().context("workspace tempdir")?;
    let launched = send_launch_recipe(&mut conn, &recipe_cap, &recipe_id, workspace.path()).await?;
    assert!(
        !launched.sandbox_id.is_empty(),
        "launch returned no sandbox id"
    );
    assert_eq!(
        launched.entrypoint,
        vec!["claude".to_string()],
        "entrypoint: {:?}",
        launched.entrypoint
    );
    assert!(
        !launched.exec_capability_id.is_empty() && !launched.lifecycle_capability_id.is_empty(),
        "launch did not pre-issue the exec + lifecycle capabilities"
    );
    eprintln!(
        "windows_daemon_e2e: launched sandbox {} (kind {})",
        launched.sandbox_id, launched.kind
    );

    // ---- The setup report IS the `npm install -g @anthropic-ai/claude-code`
    // over the CONNECT egress (the seeded recipe's setup_command): exit 0 means
    // the install completed end to end through the per-UVM egress proxy.
    assert!(
        !launched.setup_report_payload.is_empty(),
        "setup_report_payload empty though claude-code declares a setup_command"
    );
    let setup = sbx::ExecutionReportProto::decode(&launched.setup_report_payload[..])
        .context("decode setup ExecutionReportProto")?;
    assert!(
        setup.has_exit_code && setup.exit_code == 0,
        "npm install -g @anthropic-ai/claude-code failed (exit {}): {}",
        setup.exit_code,
        String::from_utf8_lossy(&setup.stderr)
    );
    eprintln!("windows_daemon_e2e: npm install completed over the CONNECT egress");

    // ---- In-guest proof: `claude --version` runs off the writable /harness ---
    // npm's global prefix is /harness/.npm-global (the recipe env), so the bin
    // lands at /harness/.npm-global/bin/claude on the writable /harness tmpfs
    // (a guest tmpfs on the read-only VHDX root).
    match sandbox_exec(
        &mut conn,
        &launched.sandbox_id,
        &["/harness/.npm-global/bin/claude", "--version"],
        &launched.exec_capability_id,
    )
    .await?
    {
        ExecOutcome::Report(r) => {
            assert_eq!(
                r.exit_code,
                0,
                "`claude --version` failed (exit {}): {}",
                r.exit_code,
                String::from_utf8_lossy(&r.stderr)
            );
            let version = String::from_utf8_lossy(&r.stdout).trim().to_string();
            assert!(!version.is_empty(), "`claude --version` produced no output");
            eprintln!("windows_daemon_e2e: in-guest claude --version -> {version}");
        }
        ExecOutcome::Err(e) => bail!("claude --version exec error: {e:?}"),
    }

    // ---- Destroy via the pre-issued lifecycle capability + close ------------
    send_sandbox_destroy(
        &mut conn,
        &launched.sandbox_id,
        &launched.lifecycle_capability_id,
    )
    .await?;
    let _ = send_close_session(&mut conn).await;
    Ok(())
}

// =============================================================================
// M12.6b — the brokered LM Studio flagship (the merge gate)
// =============================================================================

async fn run_brokered_flagship(pipe: &str, model: &str, base_url: &str) -> Result<()> {
    let mut conn = connect_with_retry(pipe, Duration::from_secs(30)).await?;

    // ---- Open session: the uid-0 pipe peer is the seeded owner --------------
    let open = send_open_session(&mut conn).await?;
    assert_eq!(
        open.bindings[0].role_id, "owner",
        "pipe peer must seed as owner"
    );

    // ---- Resolve RecipeManage + PoolManage ----------------------------------
    let caps = send_list_capabilities(&mut conn, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;
    let pool_cap = find_cap(&caps, "pool_manage")?;

    // ---- Register LM Studio (keyless, local) -> the daemon's own probe loop
    // creates the pool. NO class override: the pool stays unclassified, so the
    // seeded `proxenos/default` -> `AliasTarget::Any` alias routes to it with zero
    // operator action (the load-bearing zero-classification proof).
    //
    // Scope the registration to the model UNDER TEST (`model_filter`, the hosted
    // flagship's idiom at common/mod.rs -> HOSTED_MODEL): the LM Studio probe lists
    // ALL DOWNLOADED generative models, not loaded-only, so a box with more than one
    // downloaded LLM would surface more than one pool and the router could
    // deterministically pick a DIFFERENT valid local pool than `model`'s — failing
    // the `selected_pool_id == pool_id` assertion below. Filtering makes this
    // flagship self-deterministic regardless of what else is downloaded (no manual
    // set-aside on the host).
    let backend_id = send_register_backend(
        &mut conn,
        &pool_cap,
        proxenos_pools::BackendKind::LmStudio,
        base_url,
        vec![model.to_string()],
    )
    .await?;
    eprintln!("windows_daemon_e2e: registered LM Studio backend {backend_id} at {base_url}");
    let pool_id = wait_for_pool(&mut conn, &pool_cap, model, Duration::from_secs(30)).await?;
    eprintln!("windows_daemon_e2e: LM Studio pool {pool_id} discovered for model {model}");

    // ---- Launch the seeded `claude-code` recipe UNEDITED --------------------
    let recipe_id = send_list_recipes_find(&mut conn, &recipe_cap, "claude-code").await?;
    eprintln!("windows_daemon_e2e: launching seeded recipe claude-code ({recipe_id})");
    // WORKSPACE-ONLY: /workspace is a vp9fs share of this host dir (the guest's
    // Claude Code edit lands here, observed host-side below); /harness stays
    // guest tmpfs (see `launch_realization`). Mirrors the FC 9.6 flagship shape.
    let workspace = TempDir::new().context("workspace tempdir")?;
    let launched = send_launch_recipe(&mut conn, &recipe_cap, &recipe_id, workspace.path()).await?;
    assert!(
        !launched.sandbox_id.is_empty(),
        "launch returned no sandbox id"
    );
    assert_eq!(
        launched.entrypoint,
        vec!["claude".to_string()],
        "entrypoint: {:?}",
        launched.entrypoint
    );
    assert!(
        !launched.exec_capability_id.is_empty() && !launched.lifecycle_capability_id.is_empty(),
        "launch did not pre-issue the exec + lifecycle capabilities"
    );
    let sandbox_id = launched.sandbox_id.clone();
    eprintln!(
        "windows_daemon_e2e: launched sandbox {sandbox_id} (kind {})",
        launched.kind
    );

    // ---- The setup `npm install -g @anthropic-ai/claude-code` over CONNECT ---
    assert!(
        !launched.setup_report_payload.is_empty(),
        "setup_report_payload empty though claude-code declares a setup_command"
    );
    let setup = sbx::ExecutionReportProto::decode(&launched.setup_report_payload[..])
        .context("decode setup ExecutionReportProto")?;
    assert!(
        setup.has_exit_code && setup.exit_code == 0,
        "npm install -g @anthropic-ai/claude-code failed (exit {}): {}",
        setup.exit_code,
        String::from_utf8_lossy(&setup.stderr)
    );
    eprintln!("windows_daemon_e2e: npm install completed over the CONNECT egress");

    // ---- The broker sentinel was rewritten to the in-guest pump (52002) ------
    // Anthropic flavor -> host root, no `/v1`; keyless -> the sentinel api key.
    // The address is transport-agnostic (recipe-launch rewrite, inference.rs:49).
    let env_script = "test \"$ANTHROPIC_BASE_URL\" = \"http://127.0.0.1:52002\" \
         && test \"$ANTHROPIC_MODEL\" = \"proxenos/default\" \
         && test \"$ANTHROPIC_API_KEY\" = \"proxenos-keyless-local\"";
    match sandbox_exec_sh(
        &mut conn,
        &sandbox_id,
        env_script,
        15_000,
        &launched.exec_capability_id,
    )
    .await?
    {
        ExecOutcome::Report(r) => assert_eq!(
            r.exit_code,
            0,
            "broker env not translated in-guest (exit {}): stdout={} stderr={}",
            r.exit_code,
            String::from_utf8_lossy(&r.stdout),
            String::from_utf8_lossy(&r.stderr)
        ),
        ExecOutcome::Err(e) => bail!("env-translation exec error: {e:?}"),
    }
    eprintln!(
        "windows_daemon_e2e: broker env translated in-guest -> ANTHROPIC_BASE_URL=http://127.0.0.1:52002"
    );

    // ---- The flagship: Claude Code EDITS the vp9fs /workspace share ----------
    // The marker file the model must write into the shared workspace, verified
    // host-side after the run through the vp9fs backing dir.
    const EDIT_FILE: &str = "flagship.txt";
    const EDIT_MARKER: &str = "PROXENOS-VHDX-FLAGSHIP-OK";
    // Model-driven (the spec proof, byzantion/9.10): the brokered `claude -p`
    // goes over HvSocket 52002 AND writes the workspace share. `--permission-mode
    // acceptEdits` auto-accepts file edits headlessly — `--dangerously-skip-
    // permissions` is REFUSED as root ("cannot be used with root/sudo
    // privileges") and the HCS guest runs as root. The `--debug` stream rides the
    // transcript; `sync` flushes the vp9fs write before the host reads the
    // backing dir. NOTE: the LM Studio model must be loaded with enough context
    // for Claude Code's ~20k-token system prompt + tools — LM Studio's default 8k
    // context 500s every request ("n_keep >= n_ctx"). 300s wall.
    let edit_script = format!(
        "cd /workspace && claude --debug --permission-mode acceptEdits \
         -p 'Create a file at /workspace/{EDIT_FILE} whose entire contents are exactly \
         the single line {EDIT_MARKER} and nothing else. Use your file-writing tool.' \
         --output-format text 2>/harness/claude-stderr.txt; rc=$?; sync; \
         tail -30 /harness/claude-stderr.txt >&2; \
         tail -40 \"$(ls -t /harness/.claude/debug/*.txt 2>/dev/null | head -1)\" 2>/dev/null >&2; \
         exit $rc"
    );
    let claude = match sandbox_exec_sh(
        &mut conn,
        &sandbox_id,
        &edit_script,
        300_000,
        &launched.exec_capability_id,
    )
    .await?
    {
        ExecOutcome::Report(r) => r,
        ExecOutcome::Err(e) => bail!("claude -p (workspace edit) exec error: {e:?}"),
    };
    eprintln!(
        "windows_daemon_e2e: claude -p --debug stream ------------------------------\n{}\n\
         ------------------------------------------------------------------------------",
        String::from_utf8_lossy(&claude.stderr).trim_end()
    );
    assert!(
        claude.has_exit_code && claude.exit_code == 0,
        "claude -p (workspace edit) failed (exit {}): {}",
        claude.exit_code,
        String::from_utf8_lossy(&claude.stderr)
    );

    // ---- Observe the edit HOST-SIDE through the vp9fs backing dir ------------
    // The host reads the real backing directory; the guest `sync` flushed the
    // vp9fs write. A short bounded retry absorbs any writeback lag.
    let host_edit_path = workspace.path().join(EDIT_FILE);
    let mut observed = false;
    for _ in 0..25 {
        if let Ok(contents) = std::fs::read_to_string(&host_edit_path)
            && contents.contains(EDIT_MARKER)
        {
            observed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(
        observed,
        "WORKSPACE-RW: the guest's Claude Code edit did not appear host-side at \
         {host_edit_path:?} carrying {EDIT_MARKER} — the vp9fs workspace share did not \
         carry the write through"
    );
    eprintln!(
        "windows_daemon_e2e: WORKSPACE-RW host observed edit — Claude Code wrote {EDIT_MARKER} \
         to /workspace/{EDIT_FILE}, visible in the Windows host backing dir"
    );

    // ---- route.decided: the brokered request was attributed to THIS sandbox
    // and landed on the LM Studio pool via the seeded `Any` alias. The structural
    // attribution is the payload's `requestor_context` (not the actor_sandbox
    // column). Queried over IPC AFTER the exec returns — emit_route_decided fires
    // before the response streams and the append is awaited, so it is durable.
    let decided_resp = send_query_audit(&mut conn, "route.decided").await?;
    let decided: Vec<audit_proto::RouteDecidedPayload> = decided_resp
        .entries
        .iter()
        .filter_map(|e| audit_proto::RouteDecidedPayload::decode(&e.payload[..]).ok())
        .filter(|p| p.requestor_context == format!("sandbox:{sandbox_id}"))
        .collect();
    assert!(
        !decided.is_empty(),
        "no route.decided with requestor_context sandbox:{sandbox_id} — the inference did not \
         go through the brokered channel"
    );
    let hit = decided
        .iter()
        .find(|p| p.outcome == "decided" && p.selected_pool_id == pool_id)
        .ok_or_else(|| {
            anyhow!(
                "no sandbox-attributed route.decided selected the LM Studio pool {pool_id}; \
                 got: {decided:?}"
            )
        })?;
    assert!(
        hit.target == "proxenos/default" && hit.resolution == "alias",
        "the request should have routed via the seeded Any alias: {hit:?}"
    );
    eprintln!(
        "windows_daemon_e2e: route.decided sandbox:{sandbox_id} -> alias proxenos/default -> \
         LM Studio pool {pool_id} OK"
    );

    // ---- Destroy via the pre-issued lifecycle capability + close ------------
    send_sandbox_destroy(&mut conn, &sandbox_id, &launched.lifecycle_capability_id).await?;
    let _ = send_close_session(&mut conn).await;
    Ok(())
}

// =============================================================================
// Readiness + exec
// =============================================================================

enum ExecOutcome {
    Report(sbx::ExecutionReportProto),
    Err(proto::Error),
}

async fn wait_until_ready(
    conn: &mut Connection,
    sandbox_id: &str,
    exec_cap: &str,
    timeout: Duration,
) -> Result<()> {
    let deadline = Instant::now() + timeout;
    // Assigned by every non-returning match arm before the deadline read below;
    // no dead initializer (the divergent ready arm returns).
    let mut last;
    loop {
        match sandbox_exec(conn, sandbox_id, &["/bin/echo", "ready"], exec_cap).await? {
            ExecOutcome::Report(r) if r.exit_code == 0 => return Ok(()),
            ExecOutcome::Report(r) => last = format!("exit {}", r.exit_code),
            ExecOutcome::Err(e) => last = format!("{}: {}", e.code, e.message),
        }
        if Instant::now() >= deadline {
            bail!("sandbox {sandbox_id} never became exec-ready within {timeout:?}: {last}");
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn sandbox_exec(
    conn: &mut Connection,
    sandbox_id: &str,
    argv: &[&str],
    exec_cap: &str,
) -> Result<ExecOutcome> {
    exec_command(conn, sandbox_id, build_exec_command_payload(argv), exec_cap).await
}

/// `/bin/sh -c <script>` with a caller-chosen wall-time — the brokered flagship's
/// `claude -p` needs 300s and the env check 15s (the fixed-argv `sandbox_exec` is
/// hard-coded to 30s).
async fn sandbox_exec_sh(
    conn: &mut Connection,
    sandbox_id: &str,
    script: &str,
    wall_ms: u64,
    exec_cap: &str,
) -> Result<ExecOutcome> {
    exec_command(
        conn,
        sandbox_id,
        build_exec_sh_payload(script, wall_ms),
        exec_cap,
    )
    .await
}

async fn exec_command(
    conn: &mut Connection,
    sandbox_id: &str,
    command_payload: Vec<u8>,
    exec_cap: &str,
) -> Result<ExecOutcome> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::SandboxExec(proto::SandboxExecRequest {
            sandbox_id: sandbox_id.into(),
            command_payload,
            exec_capability_id: exec_cap.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SandboxExec(r) => {
            let report = sbx::ExecutionReportProto::decode(r.report_payload.as_slice())
                .context("decode ExecutionReportProto")?;
            Ok(ExecOutcome::Report(report))
        }
        proto::server_frame::Body::Error(e) => Ok(ExecOutcome::Err(e)),
        other => Err(anyhow!("unexpected exec response: {other:?}")),
    }
}

// =============================================================================
// Payload builders
// =============================================================================

fn dest(host: &str) -> AllowedDestination {
    AllowedDestination::new(
        DnsHostPattern::parse(host).unwrap(),
        vec![443],
        vec![Protocol::Https],
    )
    .unwrap()
}

/// Permits exactly `example.com:443` HTTPS — the egress self-test `CONNECT`s
/// `blocked.example`, which is NOT in this set, so the proxy denies it.
fn allow_example_policy() -> NetworkPolicy {
    NetworkPolicy::new(vec![dest("example.com")], false, false, None).unwrap()
}

/// A `DnsAllowList` spec carrying `Mount::InferenceSocket`, so the Windows
/// backend binds BOTH the egress (gated on `DnsAllowList`) and inference (gated
/// on the mount) per-UVM HvSocket listeners in `create()`.
fn build_dns_inference_spec(policy: &NetworkPolicy, name_hint: &str) -> Vec<u8> {
    sbx::SandboxSpecProto {
        kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
        limits: Some(minimal_limits()),
        mounts: vec![sbx::MountProto {
            mount: Some(sbx::mount_proto::Mount::InferenceSocket(
                sbx::InferenceSocketMountProto {},
            )),
        }],
        env: vec![],
        networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: String::new(),
        recipe_content_hash: String::new(),
        recipe_id: String::new(),
        name_hint: name_hint.to_string(),
        policy: Some(proxenos_capabilities::network_policy_to_proto(policy)),
    }
    .encode_to_vec()
}

fn build_exec_command_payload(argv: &[&str]) -> Vec<u8> {
    sbx::ExecCommandProto {
        argv: argv.iter().map(|s| s.to_string()).collect(),
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 30_000,
    }
    .encode_to_vec()
}

fn build_exec_sh_payload(script: &str, wall_ms: u64) -> Vec<u8> {
    sbx::ExecCommandProto {
        argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: wall_ms,
    }
    .encode_to_vec()
}

fn minimal_limits() -> sbx::ResourceLimitsProto {
    sbx::ResourceLimitsProto {
        // The byzantion/9.9 VHDX rootdisk is demand-paged (no RAM-resident
        // initramfs unpack), so 1 GiB is enough — the memory dividend over the
        // fat initramfs's 2 GiB floor (A4 booted the VHDX guest at 1 GiB).
        memory_bytes: 1024 * 1024 * 1024,
        cpu_millicores: 1000,
        pids_max: 0,
        wall_time_ms: 120_000,
        wasm_fuel: 0,
        wasm_epoch_deadline_ms: 0,
    }
}

// =============================================================================
// IPC helpers (named-pipe twin of sandbox_e2e's UDS helpers)
// =============================================================================

pub(crate) async fn connect_with_retry(name: &str, timeout: Duration) -> Result<Connection> {
    let deadline = Instant::now() + timeout;
    loop {
        match Connection::connect_pipe(name).await {
            Ok(c) => return Ok(c),
            Err(e) => {
                if Instant::now() >= deadline {
                    return Err(anyhow!("connect {name} failed within {timeout:?}: {e}"));
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

pub(crate) async fn round_trip(
    conn: &mut Connection,
    body: proto::client_frame::Body,
) -> Result<proto::server_frame::Body> {
    let request_id = next_id();
    conn.send(&proto::ClientFrame {
        request_id,
        body: Some(body),
    })
    .await?;
    let frame: proto::ServerFrame = conn
        .recv()
        .await?
        .ok_or_else(|| anyhow!("daemon closed connection"))?;
    if frame.request_id != request_id {
        return Err(anyhow!(
            "request_id mismatch: expected {request_id}, got {}",
            frame.request_id
        ));
    }
    frame.body.ok_or_else(|| anyhow!("empty response body"))
}

fn find_cap(resp: &proto::ListCapabilitiesResponse, grant_kind: &str) -> Result<String> {
    resp.capabilities
        .iter()
        .find(|c| c.grant_kind == grant_kind)
        .map(|c| c.id.clone())
        .ok_or_else(|| anyhow!("session caps missing {grant_kind}: {resp:?}"))
}

pub(crate) async fn send_open_session(conn: &mut Connection) -> Result<proto::OpenSessionResponse> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::OpenSession(proto::OpenSessionRequest {
            client_name: "windows-daemon-e2e".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            client_host: "mjolnir".into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::OpenSession(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_list_capabilities(
    conn: &mut Connection,
    scope: &str,
) -> Result<proto::ListCapabilitiesResponse> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::ListCapabilities(proto::ListCapabilitiesRequest {
            scope: scope.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::ListCapabilities(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_issue_capability(
    conn: &mut Connection,
    grant_payload: &[u8],
    label: &str,
) -> Result<String> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::IssueCapability(proto::IssueCapabilityRequest {
            grant_payload: grant_payload.to_vec(),
            binding: "session".into(),
            expires_at: String::new(),
            label: label.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::IssueCapability(r) => Ok(r.capability_id),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_sandbox_create(
    conn: &mut Connection,
    spec_payload: &[u8],
    lifecycle_capability_id: &str,
    network_policy_capability_id: &str,
) -> Result<proto::SandboxCreateResponse> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::SandboxCreate(proto::SandboxCreateRequest {
            spec_payload: spec_payload.to_vec(),
            owning_task: String::new(),
            lifecycle_capability_id: lifecycle_capability_id.into(),
            network_policy_capability_id: network_policy_capability_id.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SandboxCreate(r) => Ok(r),
        proto::server_frame::Body::Error(e) => Err(anyhow!("create failed: {e:?}")),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_sandbox_get(
    conn: &mut Connection,
    sandbox_id: &str,
) -> Result<proto::SandboxGetResponse> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
            sandbox_id: sandbox_id.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SandboxGet(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_sandbox_destroy(
    conn: &mut Connection,
    sandbox_id: &str,
    lifecycle_capability_id: &str,
) -> Result<()> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::SandboxDestroy(proto::SandboxDestroyRequest {
            sandbox_id: sandbox_id.into(),
            reason: "windows-daemon-e2e".into(),
            lifecycle_capability_id: lifecycle_capability_id.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SandboxDestroy(_) => Ok(()),
        proto::server_frame::Body::Error(e) => Err(anyhow!("destroy failed: {e:?}")),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_list_recipes_find(
    conn: &mut Connection,
    recipe_cap: &str,
    name: &str,
) -> Result<String> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::ListRecipes(proto::ListRecipesRequest {
            capability_id: recipe_cap.into(),
            include_disabled: false,
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::ListRecipes(r) => r
            .recipes
            .iter()
            .find(|x| x.name == name)
            .map(|x| x.id.clone())
            .ok_or_else(|| {
                anyhow!(
                    "recipe {name:?} not found among {:?}",
                    r.recipes.iter().map(|x| &x.name).collect::<Vec<_>>()
                )
            }),
        proto::server_frame::Body::Error(e) => Err(anyhow!("list recipes failed: {e:?}")),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_launch_recipe(
    conn: &mut Connection,
    recipe_cap: &str,
    recipe_id: &str,
    workspace: &Path,
) -> Result<proto::LaunchRecipeResponse> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::LaunchRecipe(proto::LaunchRecipeRequest {
            capability_id: recipe_cap.into(),
            recipe_id: recipe_id.into(),
            // WORKSPACE-ONLY (byzantion/9.10): on the Windows HCS VM floor the
            // harness role realizes as guest tmpfs (see `launch_realization`),
            // so a supplied harness path is a typed `bad_request`. Only
            // /workspace is a vp9fs share; /harness is zero-config scratch —
            // the Firecracker 9.6 launch shape.
            mounts: vec![proto::RecipeLaunchMount {
                role: recipes_proto::MountRoleProto::MountRoleWorkspace as i32,
                host_path: workspace.display().to_string(),
            }],
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::LaunchRecipe(r) => Ok(r),
        proto::server_frame::Body::Error(e) => {
            Err(anyhow!("launch recipe failed: {} {}", e.code, e.message))
        }
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

pub(crate) async fn send_query_audit(
    conn: &mut Connection,
    event_kind: &str,
) -> Result<proto::QueryAuditLogResponse> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::QueryAudit(proto::QueryAuditLogRequest {
            since_sequence: None,
            limit: 10_000,
            event_kind_filter: event_kind.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::QueryAudit(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_close_session(conn: &mut Connection) -> Result<()> {
    let _ = round_trip(
        conn,
        proto::client_frame::Body::CloseSession(proto::CloseSessionRequest {}),
    )
    .await?;
    Ok(())
}

/// Register a backend over IPC tag 70 (`PoolManage`-gated), returning its
/// backend id. The field shape mirrors `common::register_local_backend` (the
/// UDS flagship): keyless local (`credential: None`), `DemandPaged`, `External`.
/// The daemon stamps its own node identity; `node` here is ignored.
async fn send_register_backend(
    conn: &mut Connection,
    pool_cap: &str,
    kind: proxenos_pools::BackendKind,
    endpoint_url: &str,
    // Prefix match against `model_variant_id`, applied at reconcile before upsert
    // (reconcile.rs). Empty = discover every served model; non-empty scopes the
    // backend's pools to the model(s) under test (see the caller's rationale).
    model_filter: Vec<String>,
) -> Result<String> {
    use proxenos_pools::{
        BackendConfig, BackendManagement, BatchBehavior, ConcurrencyProfile, NodeId, PagingPolicy,
        SovereigntyClass, TrustClassIsolation,
    };
    let cfg = BackendConfig {
        node: NodeId::local(),
        kind,
        paging_policy: PagingPolicy::DemandPaged,
        endpoint_url: endpoint_url.to_string(),
        memory_ceiling_bytes: None,
        concurrency_budget: 4,
        concurrency_profile: ConcurrencyProfile::ConcurrentOk,
        batch_behavior: BatchBehavior::Neutral,
        sovereignty_default: SovereigntyClass::Local,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        credential: None,
        model_filter,
    };
    let body = round_trip(
        conn,
        proto::client_frame::Body::RegisterBackend(proto::RegisterBackendRequest {
            capability_id: pool_cap.into(),
            config: Some(proxenos_pools::codec::backend_config_to_proto(&cfg)),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::RegisterBackend(r) => Ok(r.backend_id),
        proto::server_frame::Body::Error(e) => {
            Err(anyhow!("register backend failed: {} {}", e.code, e.message))
        }
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

/// Poll `list_pools` (tag 74) until a pool for exactly `model` exists, returning
/// its id. The daemon's own probe loop populates the registry (pools are created
/// only by the probe write surface), bounded by the spawn-time probe interval.
async fn wait_for_pool(
    conn: &mut Connection,
    pool_cap: &str,
    model: &str,
    timeout: Duration,
) -> Result<String> {
    let deadline = Instant::now() + timeout;
    loop {
        let body = round_trip(
            conn,
            proto::client_frame::Body::ListPools(proto::ListPoolsRequest {
                capability_id: pool_cap.into(),
                include_disabled: true,
            }),
        )
        .await?;
        let pools = match body {
            proto::server_frame::Body::ListPools(r) => r,
            proto::server_frame::Body::Error(e) => {
                bail!("list pools failed: {} {}", e.code, e.message)
            }
            other => bail!("unexpected: {other:?}"),
        };
        if let Some(p) = pools.pools.iter().find(|p| p.model_variant_id == model) {
            return Ok(p.id.clone());
        }
        if Instant::now() >= deadline {
            bail!(
                "no pool for model {model:?} appeared within {timeout:?}; the daemon's probe loop \
                 should have discovered it from LM Studio (pools present: {:?})",
                pools
                    .pools
                    .iter()
                    .map(|p| p.model_variant_id.clone())
                    .collect::<Vec<_>>()
            );
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// owed/release-readiness/t13/03 end to end on Windows (the named-pipe
/// peer): the shipped CLI's sync exec (`sleep 120`, no wall time) is killed
/// mid-run, and its session closes `client_disconnect` within seconds, with
/// `sandbox.exec_failed{client_disconnected}` before `capability.revoked`
/// before that `session.closed`. Same opt-in as the suite; with
/// PROXENOS_E2E_USE_INSTALLED_HELPER=1 it uses the installed helper service.
#[tokio::test]
async fn windows_daemon_killed_cli_closes_its_session() -> Result<()> {
    if !opt_in() {
        eprintln!(
            "skipping windows_daemon_killed_cli_closes_its_session: set \
             PROXENOS_RUN_WINDOWS_DAEMON_E2E=1 on an HCS host"
        );
        return Ok(());
    }
    let procs = spawn_helper_and_proxd().await?;
    run_killed_cli(&procs.pipe).await
}

async fn run_killed_cli(pipe: &str) -> Result<()> {
    let mut conn = connect_with_retry(pipe, Duration::from_secs(30)).await?;
    send_open_session(&mut conn).await?;
    let caps = send_list_capabilities(&mut conn, "session").await?;
    let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;
    let spec = sbx::SandboxSpecProto {
        kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
        limits: Some(minimal_limits()),
        mounts: vec![],
        env: vec![],
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: String::new(),
        recipe_content_hash: String::new(),
        recipe_id: String::new(),
        name_hint: "windows-dead-cli".into(),
        policy: None,
    }
    .encode_to_vec();
    let sandbox_id = send_sandbox_create(&mut conn, &spec, &lifecycle_cap, "")
        .await?
        .sandbox_id;
    // Each CLI invocation is its own session: a user-bound exec grant.
    let body = round_trip(
        &mut conn,
        proto::client_frame::Body::IssueCapability(proto::IssueCapabilityRequest {
            grant_payload: encode_grant(&CapabilityGrant::SandboxExec {
                sandbox_patterns: vec!["*".into()],
            }),
            binding: "user".into(),
            expires_at: String::new(),
            label: "t13-03-e2e".into(),
        }),
    )
    .await?;
    let exec_cap = match body {
        proto::server_frame::Body::IssueCapability(r) => r.capability_id,
        other => bail!("unexpected: {other:?}"),
    };
    wait_until_ready(&mut conn, &sandbox_id, &exec_cap, Duration::from_secs(60)).await?;

    let count = |r: &proto::QueryAuditLogResponse| r.entries.len();
    let started_before = count(&send_query_audit(&mut conn, "sandbox.exec_started").await?);
    let opened_before = count(&send_query_audit(&mut conn, "session.opened").await?);
    let cli = Path::new(env!("CARGO_BIN_EXE_proxd"))
        .parent()
        .expect("proxd bin has a parent dir")
        .join("proxenos-test-client.exe");
    let mut child = Command::new(&cli)
        .args([
            "--pipe",
            pipe,
            "sandbox",
            "exec",
            &sandbox_id,
            "--exec-cap",
            &exec_cap,
            "--arg=/bin/sh",
            "--arg=-c",
            "--arg=sleep 120",
            "--wall-time-ms",
            "0",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("spawn {} (build proxenos-test-client first)", cli.display()))?;
    let deadline = Instant::now() + Duration::from_secs(60);
    while count(&send_query_audit(&mut conn, "sandbox.exec_started").await?) == started_before {
        if let Some(status) = child.try_wait()? {
            bail!("HCS: the CLI exited before its exec started ({status})");
        }
        if Instant::now() >= deadline {
            bail!("HCS: the CLI's exec never started");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    // The CLI's session: the one session opened since the harness's own.
    let opened = send_query_audit(&mut conn, "session.opened").await?.entries;
    let [cli_opened] = &opened[opened_before..] else {
        bail!(
            "HCS: expected exactly one new session, got {}",
            opened.len() - opened_before
        );
    };
    let cli_session = cli_opened.actor_session.clone();
    child.kill().await.context("kill the CLI")?;
    let killed_at = Instant::now();
    let closed = loop {
        let r = send_query_audit(&mut conn, "session.closed").await?;
        if let Some(e) = r.entries.iter().find(|e| e.actor_session == cli_session) {
            break e.clone();
        }
        if killed_at.elapsed() >= Duration::from_secs(60) {
            bail!("HCS: the killed CLI's session is still open 60 s later");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let took = killed_at.elapsed();
    eprintln!("HCS-E2E-DEAD-CLI: kill -> session.closed in {took:?} (exec: sleep 120, no wall)");
    let reason = audit_proto::SessionClosedPayload::decode(closed.payload.as_slice())?.close_reason;
    anyhow::ensure!(
        reason == "client_disconnect",
        "HCS: close reason {reason:?}"
    );
    anyhow::ensure!(
        took < Duration::from_secs(15),
        "HCS: the session closed {took:?} after the kill, not well before the command's end"
    );

    let all = send_query_audit(&mut conn, "").await?.entries;
    let failed = all
        .iter()
        .filter(|e| e.event_kind == "sandbox.exec_failed")
        .find(|e| {
            audit_proto::SandboxExecFailedPayload::decode(e.payload.as_slice())
                .is_ok_and(|p| p.reason == "client_disconnected")
        })
        .context("HCS: no exec_failed{client_disconnected} row")?;
    let revoked_between = all
        .iter()
        .filter(|e| {
            e.event_kind == "capability.revoked"
                && e.sequence > failed.sequence
                && e.sequence < closed.sequence
        })
        .count();
    anyhow::ensure!(
        failed.sequence < closed.sequence && revoked_between > 0,
        "HCS: expected exec_failed (#{}) < capability.revoked x N ({revoked_between}) < \
         session.closed (#{})",
        failed.sequence,
        closed.sequence
    );
    send_sandbox_destroy(&mut conn, &sandbox_id, &lifecycle_cap).await?;
    Ok(())
}
