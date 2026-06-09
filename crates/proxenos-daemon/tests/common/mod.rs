// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Backend-neutral harness for the live daemon-tier e2e tests. Shared by
//! both `sandbox_live_e2e.rs` (Linux libcontainer) and
//! `sandbox_live_e2e_macos.rs` (macOS AVF) via `mod common;` + `use common::*`.
//!
//! Everything here drives a real `proxd` subprocess over its IPC and is
//! identical regardless of which sandbox backend the daemon composes
//! (`cfg`-selected: native-Linux libcontainer vs macOS AVF). The
//! platform-specific bits — kernel/feature gating, the seccomp-probe
//! fixture, `/proc` liveness checks — stay in each test file.
//!
//! `#![allow(dead_code)]`: not every consumer uses every helper (e.g. the
//! macOS suite ports a subset), and an unused `pub` item in one test binary
//! would otherwise trip `-D warnings`.
#![allow(dead_code)]

use anyhow::{Context, Result, anyhow};
use prost::Message;
use proxenos_audit::SqliteAuditLog;
use proxenos_capabilities::{
    AllowedDestination, CapabilityGrant, DnsHostPattern, NetworkPolicy, Protocol, encode_grant,
};
use proxenos_ipc::Connection;
use proxenos_proto::capabilities as cap_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::sandbox as sbx;
use proxenos_store::Store;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Pool, Row, Sqlite};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tempfile::TempDir;
use tokio::process::{Child, Command};
use tokio::time::Instant;
use uuid::Uuid;

/// The env var name the credential is injected under, inside the sandbox.
pub const SECRET_ENV: &str = "SECRET";

// =============================================================================
// Serialization
// =============================================================================

/// `cargo test` runs test fns in parallel by default, but each test here spawns
/// a full `proxd` + a REAL sandbox; concurrent live sandboxes (and the OOM
/// memhog) interfere. Serialize through a process-wide async mutex so only one
/// live sandbox exists at a time. `tokio`'s `Mutex` does NOT poison on panic, so
/// a failing test still releases it.
static SERIAL: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

pub async fn serial_guard() -> tokio::sync::MutexGuard<'static, ()> {
    SERIAL.lock().await
}

// =============================================================================
// Live `proxd` harness
// =============================================================================

/// A spawned `proxd` subprocess plus a connected client. `Drop` SIGKILLs the
/// daemon so a panicking test never leaks it.
pub struct LiveDaemon {
    child: Child,
    pid: u32,
    pub state_dir: TempDir,
    pub conn: Connection,
    next_req: u64,
}

impl LiveDaemon {
    pub async fn spawn() -> Result<Self> {
        let state_dir = TempDir::new().context("create tempdir")?;
        let daemon_bin = env!("CARGO_BIN_EXE_proxd");
        // macOS AVF `create()` needs the `com.apple.security.virtualization`
        // entitlement; ad-hoc sign the proxd binary before spawn (idempotent).
        // No-op on Linux.
        #[cfg(target_os = "macos")]
        ensure_proxd_signed(Path::new(daemon_bin))?;
        let child = Command::new(daemon_bin)
            .arg("--state-dir")
            .arg(state_dir.path())
            .arg("--log-level")
            .arg("warn")
            .arg("--backend")
            .arg("memory")
            .env("PROXENOS_SKIP_BACKEND_DOCTOR", "1")
            // Pin the v1.0/phase-2 pool-probe loop far out (1 day). The pool
            // e2e tests register a backend at a dead endpoint and drive its
            // reachability by hand via a side registry; a background probe pass
            // would race those manual writes. The immediate first tick still
            // fires, but no backend is registered yet, so it is a no-op.
            .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .context("spawn proxd")?;
        let pid = child.id().context("daemon child has no pid")?;
        let discovery = state_dir.path().join("socket-path");
        let socket_path = wait_for_discovery_file(&discovery, Duration::from_secs(30)).await?;
        let conn = Connection::connect(&socket_path)
            .await
            .with_context(|| format!("connect to {}", socket_path.display()))?;
        Ok(Self {
            child,
            pid,
            state_dir,
            conn,
            next_req: 1,
        })
    }

    pub fn req_id(&mut self) -> u64 {
        let id = self.next_req;
        self.next_req += 1;
        id
    }

    /// Graceful shutdown: SIGTERM proxd, await exit, then re-open the store +
    /// audit log read-only for assertions. Takes `&mut self` so the harness
    /// (and its `state_dir` `TempDir`) stays alive while the caller asserts.
    pub async fn shutdown_and_open_audit(&mut self) -> Result<(Store, SqliteAuditLog)> {
        let status = std::process::Command::new("kill")
            .args(["-TERM", &self.pid.to_string()])
            .status()
            .context("kill -TERM proxd")?;
        anyhow::ensure!(status.success(), "kill -TERM failed");
        let exit = tokio::time::timeout(Duration::from_secs(10), self.child.wait())
            .await
            .context("proxd did not exit within 10s")?
            .context("await proxd exit")?;
        anyhow::ensure!(exit.success(), "proxd exited non-zero: {exit:?}");
        let store = Store::open(self.state_dir.path())
            .await
            .context("re-open store")?;
        let audit = SqliteAuditLog::open(store.pool().clone())
            .await
            .context("open audit log post-shutdown")?;
        Ok((store, audit))
    }

    /// Hard restart: SIGKILL the current `proxd`, then spawn a fresh `proxd` on
    /// the SAME state dir and reconnect. The fresh daemon runs
    /// `reconcile_at_startup` BEFORE binding its IPC listener, so by the time
    /// the reconnect succeeds any survivors have already been reconciled.
    pub async fn restart(&mut self) -> Result<()> {
        let status = std::process::Command::new("kill")
            .args(["-KILL", &self.pid.to_string()])
            .status()
            .context("kill -KILL proxd")?;
        anyhow::ensure!(status.success(), "kill -KILL failed");
        let _ = self.child.wait().await; // reap the killed child

        let discovery = self.state_dir.path().join("socket-path");
        let _ = std::fs::remove_file(&discovery);

        let daemon_bin = env!("CARGO_BIN_EXE_proxd");
        let child = Command::new(daemon_bin)
            .arg("--state-dir")
            .arg(self.state_dir.path())
            .arg("--log-level")
            .arg("warn")
            .arg("--backend")
            .arg("memory")
            .env("PROXENOS_SKIP_BACKEND_DOCTOR", "1")
            // Pin the v1.0/phase-2 pool-probe loop far out (1 day). The pool
            // e2e tests register a backend at a dead endpoint and drive its
            // reachability by hand via a side registry; a background probe pass
            // would race those manual writes. The immediate first tick still
            // fires, but no backend is registered yet, so it is a no-op.
            .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .context("respawn proxd")?;
        let pid = child.id().context("respawned proxd has no pid")?;
        let socket_path = wait_for_discovery_file(&discovery, Duration::from_secs(30)).await?;
        let conn = Connection::connect(&socket_path)
            .await
            .with_context(|| format!("reconnect to {}", socket_path.display()))?;
        self.child = child;
        self.pid = pid;
        self.conn = conn;
        self.next_req = 1;
        Ok(())
    }
}

impl Drop for LiveDaemon {
    fn drop(&mut self) {
        // Best-effort SIGKILL so a panicking test never leaks the daemon.
        let _ = self.child.start_kill();
    }
}

/// Locate the `proxenos-test-client` binary as a sibling of the `proxd` test
/// binary in `target/<profile>/`. `cargo test --workspace` (the project gate)
/// builds every workspace bin before any test runs, so it is present there;
/// under a narrow `cargo test -p proxenos-daemon` it may be absent, in which
/// case the CLI e2e self-skips (the AVF/youki-skip idiom). `Cargo` only sets
/// `CARGO_BIN_EXE_*` for the package's own bins, so the test-client path can't
/// be an `env!` — it is derived from `proxd`'s.
pub fn locate_test_client_bin() -> Option<PathBuf> {
    let proxd = PathBuf::from(env!("CARGO_BIN_EXE_proxd"));
    let bin = proxd.parent()?.join("proxenos-test-client");
    bin.exists().then_some(bin)
}

/// macOS: ad-hoc sign `proxd` with the virtualization entitlement so AVF
/// `create()` can validate/start a VM. Idempotent (`--force`); the entitlements
/// plist is located relative to the workspace root.
#[cfg(target_os = "macos")]
fn ensure_proxd_signed(proxd: &Path) -> Result<()> {
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    while !root.join("Cargo.lock").exists() {
        if !root.pop() {
            return Err(anyhow!("workspace root not found"));
        }
    }
    let entitlements = root.join("crates/proxenos-daemon/proxd.entitlements");
    let status = std::process::Command::new("codesign")
        .args([
            "--sign",
            "-",
            "--force",
            "--options",
            "runtime",
            "--entitlements",
        ])
        .arg(&entitlements)
        .arg(proxd)
        .status()
        .context("run codesign on proxd")?;
    anyhow::ensure!(status.success(), "codesign proxd failed");
    Ok(())
}

// =============================================================================
// IPC helpers
// =============================================================================

pub async fn wait_for_discovery_file(path: &Path, timeout: Duration) -> Result<PathBuf> {
    let deadline = Instant::now() + timeout;
    loop {
        if path.exists() {
            let raw = std::fs::read_to_string(path)?;
            return Ok(PathBuf::from(raw.trim()));
        }
        if Instant::now() >= deadline {
            return Err(anyhow!("discovery file did not appear in {timeout:?}"));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub async fn round_trip(
    conn: &mut Connection,
    request_id: u64,
    body: proto::client_frame::Body,
) -> Result<proto::server_frame::Body> {
    conn.send(&proto::ClientFrame {
        request_id,
        body: Some(body),
    })
    .await?;
    let frame: proto::ServerFrame = conn
        .recv()
        .await?
        .ok_or_else(|| anyhow!("daemon closed connection"))?;
    anyhow::ensure!(
        frame.request_id == request_id,
        "request_id mismatch: expected {request_id}, got {}",
        frame.request_id
    );
    frame.body.ok_or_else(|| anyhow!("empty response body"))
}

pub fn expect_ok<T>(
    body: proto::server_frame::Body,
    f: impl FnOnce(proto::server_frame::Body) -> Option<T>,
) -> Result<T> {
    if let proto::server_frame::Body::Error(e) = &body {
        return Err(anyhow!("expected ok, got error {}: {}", e.code, e.message));
    }
    let dbg = format!("{body:?}");
    f(body).ok_or_else(|| anyhow!("unexpected response body: {dbg}"))
}

pub async fn open_session(d: &mut LiveDaemon) -> Result<proto::OpenSessionResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::OpenSession(proto::OpenSessionRequest {
            client_name: "sandbox-live-e2e".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            client_host: "test".into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::OpenSession(r) => Some(r),
        _ => None,
    })
}

pub async fn list_capabilities(
    d: &mut LiveDaemon,
    scope: &str,
) -> Result<proto::ListCapabilitiesResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::ListCapabilities(proto::ListCapabilitiesRequest {
            scope: scope.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::ListCapabilities(r) => Some(r),
        _ => None,
    })
}

pub fn find_cap(resp: &proto::ListCapabilitiesResponse, grant_kind: &str) -> Result<String> {
    resp.capabilities
        .iter()
        .find(|c| c.grant_kind == grant_kind)
        .map(|c| c.id.clone())
        .ok_or_else(|| anyhow!("session caps missing {grant_kind}: {resp:?}"))
}

pub async fn issue_capability(
    d: &mut LiveDaemon,
    grant_payload: &[u8],
    label: &str,
) -> Result<String> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::IssueCapability(proto::IssueCapabilityRequest {
            grant_payload: grant_payload.to_vec(),
            binding: "session".into(),
            expires_at: String::new(),
            label: label.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::IssueCapability(r) => Some(r.capability_id),
        _ => None,
    })
}

pub async fn enroll_credential(
    d: &mut LiveDaemon,
    secret: &[u8],
    manage_capability_id: &str,
) -> Result<String> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::EnrollCredential(proto::EnrollCredentialRequest {
            provider: "test".into(),
            kind: "api_key".into(),
            label: "live-e2e secret".into(),
            scopes: vec![],
            secret: secret.to_vec(),
            expires_at: String::new(),
            manage_capability_id: manage_capability_id.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::EnrollCredential(r) => Some(r.credential_id),
        _ => None,
    })
}

pub async fn issue_handle(
    d: &mut LiveDaemon,
    credential_id: &str,
    allowed_operations: Vec<String>,
    use_capability_id: &str,
) -> Result<String> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::IssueHandle(proto::IssueHandleRequest {
            credential_id: credential_id.into(),
            granted_to_task: String::new(),
            allowed_operations,
            ttl_seconds: 300,
            use_count_limit: 0,
            use_capability_id: use_capability_id.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::IssueHandle(r) => Some(r.handle_id),
        _ => None,
    })
}

// =============================================================================
// Network-policy egress test helpers (v1.0/3.7)
// =============================================================================

/// A single-destination HTTPS [`NetworkPolicy`] for `host:port`, returned
/// both as the Rust type (for the capability grant the gate checks and the
/// egress proxy re-checks) and as its proto form (for the sandbox spec's
/// `policy` field). One source of truth so the issued capability and the
/// spec policy can never drift.
pub fn https_policy(host: &str, port: u16) -> (NetworkPolicy, cap_proto::NetworkPolicyProto) {
    let policy = NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse(host).unwrap(),
                vec![port],
                vec![Protocol::Https],
            )
            .unwrap(),
        ],
        false,
        false,
        None,
    )
    .unwrap();
    let proto = proxenos_capabilities::network_policy_to_proto(&policy);
    (policy, proto)
}

/// Issue a session-bound `NetworkPolicy` capability granting `policy`,
/// returning its id for `sandbox_create`'s `network_policy_capability_id`.
pub async fn issue_network_policy(
    d: &mut LiveDaemon,
    policy: NetworkPolicy,
    label: &str,
) -> Result<String> {
    issue_capability(
        d,
        &encode_grant(&CapabilityGrant::NetworkPolicy(policy)),
        label,
    )
    .await
}

/// A localhost TCP echo server bound on an ephemeral port. Each accepted
/// connection echoes bytes until the peer half-closes. The daemon's egress
/// proxy `connect`s here host-side (the sandbox's empty netns / NIC-less
/// guest cannot reach it directly), so it is a reachable, deterministic
/// in-policy destination on both backends. Used by the allow-path E2E.
pub async fn spawn_echo_server() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let (mut r, mut w) = stream.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    port
}

// =============================================================================
// Real-internet egress test helpers (v1.0/3.8 — the deferred manual gate)
//
// These drive a REAL `git clone` over verified HTTPS through the egress proxy
// (no `-k`), so they need outbound internet AND a host that can reach
// github.com. They are opt-in behind `PROXENOS_LIVE_INTERNET_TESTS` so CI,
// offline devboxes, and the default `cargo test` stay green; the live egress
// allow/deny paths themselves are already covered deterministically by the
// echo-server tests, so this pair adds the real-TLS / real-DNS proof on top.
// =============================================================================

/// A tiny, stable, no-auth public repo (a single `README`); shallow-cloned by
/// the allow-path real-internet E2E. Swap to the project's own repo once it is
/// public.
pub const HELLO_WORLD_REPO: &str = "https://github.com/octocat/Hello-World.git";

/// A real, resolvable host that is NOT in the allow policy; the deny-path E2E
/// attempts to clone it and asserts the proxy 403s the CONNECT (so no real
/// gitlab traffic ever leaves the host).
pub const GITLAB_OUT_OF_POLICY_REPO: &str = "https://gitlab.com/gitlab-org/gitlab-test.git";

/// `Some(reason)` unless `PROXENOS_LIVE_INTERNET_TESTS` is set non-empty.
/// Layered on top of each suite's per-OS kernel/arch skip so the real-internet
/// tests only run when explicitly opted in.
pub fn real_internet_skip_reason() -> Option<&'static str> {
    match std::env::var_os("PROXENOS_LIVE_INTERNET_TESTS") {
        Some(v) if !v.is_empty() => None,
        _ => Some("PROXENOS_LIVE_INTERNET_TESTS not set (opt-in real-internet test)"),
    }
}

/// An HTTPS [`NetworkPolicy`] allowing `github.com` — both the apex (what git's
/// smart-HTTP refs/upload-pack hits for `https://github.com/...`) AND
/// `*.github.com` (codeload and friends). `DnsHostPattern::parse("*.github.com")`
/// is a `SubdomainGlob`, which does NOT match the bare apex, so the `Exact`
/// entry is load-bearing for an apex clone. Returned as the Rust type (the
/// capability grant the gate checks + the proxy's per-connection re-check) and
/// proto (the spec's `policy` field) from one source of truth, like
/// [`https_policy`].
pub fn github_clone_policy() -> (NetworkPolicy, cap_proto::NetworkPolicyProto) {
    let dest = |host: &str| {
        AllowedDestination::new(
            DnsHostPattern::parse(host).unwrap(),
            vec![443],
            vec![Protocol::Https],
        )
        .unwrap()
    };
    let policy = NetworkPolicy::new(
        vec![dest("github.com"), dest("*.github.com")],
        false,
        false,
        None,
    )
    .unwrap();
    let proto = proxenos_capabilities::network_policy_to_proto(&policy);
    (policy, proto)
}

/// A `git clone --depth 1 <url> <dest>` exec routed through the in-guest egress
/// relay. Unlike the per-suite `curl_via_proxy` helper this sets BOTH
/// `https_proxy` (git/libcurl's canonical lowercase form) and `HTTPS_PROXY`,
/// and uses NO `-k` — the clone performs real TLS verification against the
/// guest's CA bundle, so a non-zero exit on the allow path means the cert path
/// is broken. 60s wall for a network clone.
pub fn git_clone_cmd(url: &str, dest: &str) -> sbx::ExecCommandProto {
    let proxy_env = |name: &str| sbx::EnvEntryProto {
        name: name.into(),
        value: Some(sbx::EnvValueProto {
            value: Some(sbx::env_value_proto::Value::Literal(
                "http://127.0.0.2:3128".into(),
            )),
        }),
    };
    sbx::ExecCommandProto {
        argv: vec![
            "/usr/bin/git".into(),
            "clone".into(),
            "--depth".into(),
            "1".into(),
            url.into(),
            dest.into(),
        ],
        env: vec![proxy_env("https_proxy"), proxy_env("HTTPS_PROXY")],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 60_000,
    }
}

/// A `/bin/sh -c <script>` exec (10s wall, capture stderr) — used by the
/// real-internet allow test to assert the cloned tree really materialized
/// (`test -f <repo>/README`), not just that `git` exited 0.
pub fn sh_check(script: &str) -> sbx::ExecCommandProto {
    sbx::ExecCommandProto {
        argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: false,
        capture_stderr: true,
        wall_time_ms: 10_000,
    }
}

pub async fn sandbox_create(
    d: &mut LiveDaemon,
    spec_payload: &[u8],
    lifecycle_capability_id: &str,
    network_policy_capability_id: &str,
) -> Result<proto::SandboxCreateResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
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
        proto::server_frame::Body::Error(e) => {
            Err(anyhow!("SandboxCreate error {}: {}", e.code, e.message))
        }
        other => Err(anyhow!("unexpected SandboxCreate response: {other:?}")),
    }
}

/// Run a command in the sandbox. Returns the decoded report, or an error
/// (e.g. `not_found` while the control-channel handshake is still pending).
pub async fn sandbox_exec(
    d: &mut LiveDaemon,
    sandbox_id: &str,
    command: &sbx::ExecCommandProto,
    exec_capability_id: &str,
) -> Result<sbx::ExecutionReportProto> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SandboxExec(proto::SandboxExecRequest {
            sandbox_id: sandbox_id.into(),
            command_payload: command.encode_to_vec(),
            exec_capability_id: exec_capability_id.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SandboxExec(r) => {
            sbx::ExecutionReportProto::decode(&r.report_payload[..])
                .context("decode ExecutionReportProto")
        }
        proto::server_frame::Body::Error(e) => {
            Err(anyhow!("SandboxExec error {}: {}", e.code, e.message))
        }
        other => Err(anyhow!("unexpected SandboxExec response: {other:?}")),
    }
}

/// Exec with a bounded retry: the entrypoint must complete its control-channel
/// handshake before exec works (it returns `not_found` until then).
pub async fn sandbox_exec_when_ready(
    d: &mut LiveDaemon,
    sandbox_id: &str,
    command: &sbx::ExecCommandProto,
    exec_capability_id: &str,
) -> Result<sbx::ExecutionReportProto> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match sandbox_exec(d, sandbox_id, command, exec_capability_id).await {
            Ok(report) => return Ok(report),
            Err(e) if e.to_string().contains("not_found") && Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            Err(e) => return Err(e),
        }
    }
}

pub async fn sandbox_get(d: &mut LiveDaemon, sandbox_id: &str) -> Result<proto::SandboxSummary> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
            sandbox_id: sandbox_id.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::SandboxGet(r) => r.sandbox,
        _ => None,
    })
}

pub async fn sandbox_destroy(
    d: &mut LiveDaemon,
    sandbox_id: &str,
    lifecycle_capability_id: &str,
) -> Result<()> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SandboxDestroy(proto::SandboxDestroyRequest {
            sandbox_id: sandbox_id.into(),
            reason: "live-e2e cleanup".into(),
            lifecycle_capability_id: lifecycle_capability_id.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::SandboxDestroy(_) => Some(()),
        _ => None,
    })
}

// =============================================================================
// Spec builders (kind_requested = Native is platform-dispatched to the
// backend the daemon composes — libcontainer on Linux, AVF on macOS).
// =============================================================================

pub fn minimal_limits() -> sbx::ResourceLimitsProto {
    sbx::ResourceLimitsProto {
        memory_bytes: 256 * 1024 * 1024,
        cpu_millicores: 1000,
        pids_max: 64,
        wall_time_ms: 60_000,
        wasm_fuel: 0,
        wasm_epoch_deadline_ms: 0,
    }
}

pub fn bind_mount(host: &Path, guest: &str, readonly: bool) -> sbx::MountProto {
    sbx::MountProto {
        mount: Some(sbx::mount_proto::Mount::Bind(sbx::BindMountProto {
            host: host.to_string_lossy().into_owned(),
            guest: guest.into(),
            readonly,
        })),
    }
}

pub fn daemon_socket_mount() -> sbx::MountProto {
    sbx::MountProto {
        mount: Some(sbx::mount_proto::Mount::DaemonSocket(
            sbx::DaemonSocketMountProto {},
        )),
    }
}

pub fn tmpfs_mount(guest: &str, size_bytes: u64) -> sbx::MountProto {
    sbx::MountProto {
        mount: Some(sbx::mount_proto::Mount::Tmpfs(sbx::TmpfsMountProto {
            guest: guest.into(),
            size_bytes,
        })),
    }
}

/// A long-lived native sandbox spec: a read-only workspace bind mount, the
/// daemon-socket mount (so the entrypoint can park and serve exec), and a
/// credential env var resolved post-handshake.
pub fn live_spec_with_credential(workspace: &Path, handle_id: &str) -> Vec<u8> {
    sbx::SandboxSpecProto {
        kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNative as i32,
        limits: Some(minimal_limits()),
        mounts: vec![
            daemon_socket_mount(),
            bind_mount(workspace, "/workspace", true),
        ],
        env: vec![sbx::EnvEntryProto {
            name: SECRET_ENV.into(),
            value: Some(sbx::EnvValueProto {
                value: Some(sbx::env_value_proto::Value::Credential(
                    sbx::EnvCredentialProto {
                        handle_id: handle_id.into(),
                        operation: Some(cap_proto::CredentialOperationProto {
                            op: Some(cap_proto::credential_operation_proto::Op::EnvInject(
                                SECRET_ENV.into(),
                            )),
                        }),
                    },
                )),
            }),
        }],
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: "live-e2e happy path".into(),
        name_hint: "live-happy".into(),
        policy: None,
    }
    .encode_to_vec()
}

/// SHA-256 of `bytes`, lowercase hex (matches `sha256sum`'s digest).
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// OpenSession (owner) and return the session's `SandboxLifecycle` cap id.
pub async fn open_owner_lifecycle(d: &mut LiveDaemon) -> Result<String> {
    let open = open_session(d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(d, "session").await?;
    find_cap(&caps, "sandbox_lifecycle")
}

/// Create a live native sandbox with the given mounts/env/limits and a
/// `name_hint`, then mint a matching `SandboxExec` cap. Returns `None` if
/// `SandboxCreate` self-skips (no embedded image / backend unavailable).
pub async fn create_live(
    d: &mut LiveDaemon,
    lifecycle_cap: &str,
    mounts: Vec<sbx::MountProto>,
    env: Vec<sbx::EnvEntryProto>,
    limits: sbx::ResourceLimitsProto,
    name_hint: &str,
) -> Result<Option<(String, String)>> {
    let spec = sbx::SandboxSpecProto {
        kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNative as i32,
        limits: Some(limits),
        mounts,
        env,
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: format!("live-e2e {name_hint}"),
        name_hint: name_hint.into(),
        policy: None,
    }
    .encode_to_vec();
    let created = match sandbox_create(d, &spec, lifecycle_cap, "").await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("skipping (SandboxCreate failed -- no image / backend unavailable): {e}");
            return Ok(None);
        }
    };
    let summary = sandbox_get(d, &created.sandbox_id).await?;
    let exec_grant = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![summary.name.clone()],
    };
    let exec_cap = issue_capability(d, &encode_grant(&exec_grant), "live-exec").await?;
    Ok(Some((created.sandbox_id, exec_cap)))
}

// =============================================================================
// Side-channel DB helpers (for multi-user isolation)
// =============================================================================

/// Read the `network_connections` rows the daemon-side egress proxy wrote
/// for `sandbox_id` (v1.0/3.8), as `(decision, reason, bytes_uploaded,
/// closed)` tuples. Used by the live egress E2E to assert the queryable
/// mirror reflects the real sandbox's egress; feed it `store.pool()` from
/// `shutdown_and_open_audit` (or an `open_side_pool`).
pub async fn network_connection_rows(
    pool: &Pool<Sqlite>,
    sandbox_id: &str,
) -> Result<Vec<(String, Option<String>, i64, bool)>> {
    let rows = sqlx::query(
        "SELECT decision, reason, bytes_uploaded, ended_at \
         FROM network_connections WHERE sandbox_id = ?",
    )
    .bind(sandbox_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            (
                r.get::<String, _>("decision"),
                r.get::<Option<String>, _>("reason"),
                r.get::<i64, _>("bytes_uploaded"),
                r.get::<Option<String>, _>("ended_at").is_some(),
            )
        })
        .collect())
}

/// Open a second sqlx pool on the daemon's live DB (WAL allows a concurrent
/// reader/writer).
pub async fn open_side_pool(state_dir: &Path) -> Result<Pool<Sqlite>> {
    let opts = SqliteConnectOptions::new()
        .filename(state_dir.join("state.db"))
        .create_if_missing(false)
        .foreign_keys(true);
    sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .context("open side-channel sqlx pool")
}

/// Seed an independent user B (+ auth_method + session) so a sandbox row can be
/// reassigned to them (FKs must resolve). Returns user B's id.
pub async fn seed_user_b(pool: &Pool<Sqlite>) -> Result<String> {
    use time::OffsetDateTime;
    use time::format_description::well_known::Rfc3339;
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let user_b = Uuid::new_v4().to_string();
    let auth_b = Uuid::new_v4().to_string();
    let session_b = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, ?, ?, 'active', ?, ?)",
    )
    .bind(&user_b)
    .bind("user-b-live-iso")
    .bind("User B (live iso)")
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?, ?, 'local_os', ?, ?)",
    )
    .bind(&auth_b)
    .bind(&user_b)
    .bind(r#"{"uid_or_sid":"99999998"}"#)
    .bind(&now)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, \
            client_host, sandbox_id, opened_at, expires_at, closed_at, close_reason) \
         VALUES (?, ?, ?, 'b-live', '0', 'test', NULL, ?, ?, NULL, NULL)",
    )
    .bind(&session_b)
    .bind(&user_b)
    .bind(&auth_b)
    .bind(&now)
    .bind("2999-01-01T00:00:00Z")
    .execute(pool)
    .await?;
    Ok(user_b)
}

/// Reassign a sandbox row's `owner_user` via the side-channel pool.
pub async fn reassign_owner(pool: &Pool<Sqlite>, sandbox_id: &str, owner_user: &str) -> Result<()> {
    sqlx::query("UPDATE sandboxes SET owner_user = ? WHERE id = ?")
        .bind(owner_user)
        .bind(sandbox_id)
        .execute(pool)
        .await
        .context("reassign owner_user")?;
    Ok(())
}
