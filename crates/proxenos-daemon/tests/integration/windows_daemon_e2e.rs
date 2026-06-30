// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! v1.0/phase-12 M12.5a/M12.5b — the daemon-mediated Windows proof.
//!
//! A real `proxd` child, driven over the Windows named pipe (`\\.\pipe\proxenos`),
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

use anyhow::{Context, Result, anyhow, bail};
use prost::Message;
use proxenos_capabilities::{
    AllowedDestination, CapabilityGrant, DnsHostPattern, NetworkPolicy, Protocol, encode_grant,
};
use proxenos_ipc::{Connection, default_pipe_name};
use proxenos_proto::ipc as proto;
use proxenos_proto::recipes as recipes_proto;
use proxenos_proto::sandbox as sbx;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tempfile::TempDir;
use tokio::process::{Child, Command};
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
struct DaemonProcs {
    helper: Child,
    proxd: Child,
    _state_dir: TempDir,
}

impl DaemonProcs {
    /// Force-terminate both children regardless of outcome (no SIGTERM on Windows).
    async fn kill(mut self) {
        let _ = self.proxd.kill().await;
        let _ = self.helper.kill().await;
    }
}

async fn spawn_helper_and_proxd() -> Result<DaemonProcs> {
    let daemon_bin = env!("CARGO_BIN_EXE_proxd");
    let helper_bin = Path::new(daemon_bin)
        .parent()
        .expect("proxd bin has a parent dir")
        .join("proxenos-hcs-helper.exe");
    let helper_sid =
        proxenos_hcs::current_user_sid().context("resolve current user SID for the helper ACL")?;
    let helper = Command::new(&helper_bin)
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
    // Let the helper bind its pipe before proxd first delegates (at create()).
    tokio::time::sleep(Duration::from_secs(1)).await;

    // A FRESH state-dir so the uid-0 named-pipe peer is seeded as the owner
    // (a dir already holding a user with a different uid_or_sid refuses it — R4).
    let state_dir = TempDir::new().context("create tempdir")?;
    let proxd = Command::new(daemon_bin)
        .arg("--state-dir")
        .arg(state_dir.path())
        .arg("--log-level")
        .arg("info")
        // Isolate "the daemon boots" from "wincred works" on first bring-up (R3).
        // (M12.5b retired PROXENOS_WINDOWS_ALLOW_ADMIN_BIND: the backend appends the
        // daemon's own user SID to the bind SDDL, covering both postures.)
        .env("PROXENOS_SKIP_BACKEND_DOCTOR", "1")
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .spawn()
        .context("spawn proxd")?;
    Ok(DaemonProcs {
        helper,
        proxd,
        _state_dir: state_dir,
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
    let outcome = run().await;
    procs.kill().await;
    outcome
}

/// M12.6a: the seeded `claude-code` recipe launches into a real HCS UVM on the
/// FAT-initramfs flagship guest — the setup `npm install -g @anthropic-ai/claude-code`
/// completes over the CONNECT egress, and `claude --version` runs in-guest off the
/// writable `/harness` mount. The recipe-launch proof of the milestone, on the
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
    let outcome = run_recipe_launch().await;
    procs.kill().await;
    outcome
}

async fn run() -> Result<()> {
    // No discovery file on Windows — the pipe name is well-known. Poll connect
    // until proxd has bound the pipe (it retries ERROR_PIPE_BUSY internally).
    let mut conn = connect_with_retry(Duration::from_secs(30)).await?;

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

async fn run_recipe_launch() -> Result<()> {
    let mut conn = connect_with_retry(Duration::from_secs(30)).await?;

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
    // over the CONNECT egress. The host mount dirs are throwaway tempdirs — the
    // brokered flagship needs no real project, and M12.6a proves the launch +
    // in-guest Claude Code, not a worktree bind (host shares are future/0037).
    let workspace = TempDir::new().context("workspace tempdir")?;
    let harness = TempDir::new().context("harness tempdir")?;
    let launched = send_launch_recipe(
        &mut conn,
        &recipe_cap,
        &recipe_id,
        workspace.path(),
        harness.path(),
    )
    .await?;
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
    // lands at /harness/.npm-global/bin/claude on the writable initramfs root.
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
    let body = round_trip(
        conn,
        proto::client_frame::Body::SandboxExec(proto::SandboxExecRequest {
            sandbox_id: sandbox_id.into(),
            command_payload: build_exec_command_payload(argv),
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
        kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNative as i32,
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

fn minimal_limits() -> sbx::ResourceLimitsProto {
    sbx::ResourceLimitsProto {
        // The control-only initramfs is RAM-loaded; give it room (mirrors the
        // M12.4 native_windows_vm spec).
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

async fn connect_with_retry(timeout: Duration) -> Result<Connection> {
    let name = default_pipe_name();
    let name = name
        .to_str()
        .ok_or_else(|| anyhow!("default pipe name is not UTF-8"))?;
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

async fn round_trip(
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

async fn send_open_session(conn: &mut Connection) -> Result<proto::OpenSessionResponse> {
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
    harness: &Path,
) -> Result<proto::LaunchRecipeResponse> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::LaunchRecipe(proto::LaunchRecipeRequest {
            capability_id: recipe_cap.into(),
            recipe_id: recipe_id.into(),
            mounts: vec![
                proto::RecipeLaunchMount {
                    role: recipes_proto::MountRoleProto::MountRoleWorkspace as i32,
                    host_path: workspace.display().to_string(),
                },
                proto::RecipeLaunchMount {
                    role: recipes_proto::MountRoleProto::MountRoleHarness as i32,
                    host_path: harness.display().to_string(),
                },
            ],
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

async fn send_query_audit(
    conn: &mut Connection,
    event_kind: &str,
) -> Result<proto::QueryAuditLogResponse> {
    let body = round_trip(
        conn,
        proto::client_frame::Body::QueryAudit(proto::QueryAuditLogRequest {
            since_sequence: 0,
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
