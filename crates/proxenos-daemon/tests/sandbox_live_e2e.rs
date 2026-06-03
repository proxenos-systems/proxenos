//! Milestone 4.9 LIVE end-to-end test: drive the full sandbox lifecycle
//! (`create -> exec -> destroy`) and the flagship security scenarios
//! through the host-facing IPC RPCs against a real `proxd` subprocess
//! that creates a REAL native-Linux container.
//!
//! This complements the hermetic `sandbox_e2e.rs` (capability / error /
//! ownership wiring with no live container) and the backend-level
//! `proxenos-sandbox/tests/native_linux.rs` (drives the backend directly,
//! bypassing the IPC / dispatch / capability wire). 4.9 is the only test
//! that proves the WHOLE stack live, through the daemon.
//!
//! Gating: needs cgroup v2 + unprivileged user namespaces (kernel
//! features) AND a `proxd` whose embedded base image is non-empty. Unlike
//! the backend test (which reads `PROXENOS_PREBUILT_BASE_IMAGE` at
//! runtime), `proxd` embeds the base image at BUILD time
//! (`base_image.rs`'s `include_bytes!`), so the proxd binary used here is
//! only useful if it was *built* with `PROXENOS_PREBUILT_BASE_IMAGE` set.
//! When the embedded image is empty (or cgroups/systemd are unavailable),
//! `SandboxCreate` fails and the test self-skips with a clear message, so
//! `cargo test --workspace` stays green on unprivileged / no-image CI.
//!
//! The spawned `proxd` runs as the test process's (non-root) uid, so it
//! exercises the rootless path (systemd user cgroup manager) — see
//! docs/decisions/0008. The entrypoint's "peer closed or recv error" line
//! under `--nocapture` is expected teardown noise, not a failure.

#![cfg(target_os = "linux")]

use anyhow::{Context, Result, anyhow};
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{CapabilityGrant, CredentialOperation, encode_grant};
use proxenos_ipc::Connection;
use proxenos_proto::audit as audit_proto;
use proxenos_proto::capabilities as cap_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::sandbox as sbx;
use proxenos_sandbox::backend::kernel_features::KernelFeatures;
use proxenos_store::Store;
use proxenos_types::CredentialId;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Pool, Sqlite};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tempfile::TempDir;
use tokio::process::{Child, Command};
use tokio::time::Instant;
use uuid::Uuid;

/// The env var name the credential is injected under, inside the sandbox.
const SECRET_ENV: &str = "SECRET";

// =============================================================================
// Serialization
// =============================================================================

/// `cargo test` runs test fns in parallel by default, but each test here
/// spawns a full `proxd` + a REAL container, and `live_cgroup_oom` runs
/// `memhog` — which, run concurrently, creates host-wide memory pressure that
/// OOM-kills *other* sandboxes' execs and drops their IPC connections (the
/// tests pass individually and under `--test-threads=1`). Serialize them
/// through a process-wide async mutex so only one live sandbox exists at a
/// time; `memhog` then stays confined to its own 64 MiB cgroup. `tokio`'s
/// `Mutex` does NOT poison on panic, so a failing test still releases it.
static SERIAL: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

async fn serial_guard() -> tokio::sync::MutexGuard<'static, ()> {
    SERIAL.lock().await
}

// =============================================================================
// Gating
// =============================================================================

/// Cheap kernel-feature pre-check (mirrors `native_linux.rs::should_skip`).
/// The base-image / cgroups / systemd availability is probed by the first
/// live `SandboxCreate` instead (see `LiveDaemon::create_or_skip`).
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

// =============================================================================
// Live `proxd` harness
// =============================================================================

/// A spawned `proxd` subprocess plus a connected client. `Drop` SIGKILLs the
/// daemon so a panicking test never leaks it.
struct LiveDaemon {
    child: Child,
    pid: u32,
    state_dir: TempDir,
    conn: Connection,
    next_req: u64,
}

impl LiveDaemon {
    async fn spawn() -> Result<Self> {
        let state_dir = TempDir::new().context("create tempdir")?;
        let daemon_bin = env!("CARGO_BIN_EXE_proxd");
        let child = Command::new(daemon_bin)
            .arg("--state-dir")
            .arg(state_dir.path())
            .arg("--log-level")
            .arg("warn")
            .arg("--backend")
            .arg("memory")
            .env("PROXENOS_SKIP_BACKEND_DOCTOR", "1")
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

    fn req_id(&mut self) -> u64 {
        let id = self.next_req;
        self.next_req += 1;
        id
    }

    /// Graceful shutdown: SIGTERM proxd, await exit, then re-open the store +
    /// audit log read-only for assertions. Takes `&mut self` so the harness
    /// (and its `state_dir` `TempDir`) stays alive while the caller asserts on
    /// the re-opened store; the daemon is already dead so `Drop` is a no-op.
    async fn shutdown_and_open_audit(&mut self) -> Result<(Store, SqliteAuditLog)> {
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

    /// Hard restart: SIGKILL the current `proxd` (so its containers SURVIVE
    /// with no graceful teardown), then spawn a fresh `proxd` on the SAME
    /// state dir and reconnect. The fresh daemon runs `reconcile_at_startup`
    /// BEFORE binding its IPC listener, so by the time the reconnect succeeds
    /// any survivors have already been reconciled.
    async fn restart(&mut self) -> Result<()> {
        let status = std::process::Command::new("kill")
            .args(["-KILL", &self.pid.to_string()])
            .status()
            .context("kill -KILL proxd")?;
        anyhow::ensure!(status.success(), "kill -KILL failed");
        let _ = self.child.wait().await; // reap the killed child

        // Drop the stale discovery file so we wait for the NEW daemon's socket
        // (written only after reconcile + listener bind).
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
        self.next_req = 1; // fresh daemon: sessions reset, request ids restart
        Ok(())
    }
}

impl Drop for LiveDaemon {
    fn drop(&mut self) {
        // Best-effort SIGKILL so a panicking test never leaks the daemon (which
        // would otherwise outlive the test process). `start_kill` targets the
        // child handle, so it is a no-op (not a recycled-PID kill) once the
        // child has been reaped by a graceful shutdown.
        let _ = self.child.start_kill();
    }
}

// =============================================================================
// IPC helpers (mirror the hermetic `sandbox_e2e.rs`)
// =============================================================================

async fn wait_for_discovery_file(path: &Path, timeout: Duration) -> Result<PathBuf> {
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

async fn round_trip(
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

fn expect_ok<T>(
    body: proto::server_frame::Body,
    f: impl FnOnce(proto::server_frame::Body) -> Option<T>,
) -> Result<T> {
    if let proto::server_frame::Body::Error(e) = &body {
        return Err(anyhow!("expected ok, got error {}: {}", e.code, e.message));
    }
    let dbg = format!("{body:?}");
    f(body).ok_or_else(|| anyhow!("unexpected response body: {dbg}"))
}

async fn open_session(d: &mut LiveDaemon) -> Result<proto::OpenSessionResponse> {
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

async fn list_capabilities(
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

fn find_cap(resp: &proto::ListCapabilitiesResponse, grant_kind: &str) -> Result<String> {
    resp.capabilities
        .iter()
        .find(|c| c.grant_kind == grant_kind)
        .map(|c| c.id.clone())
        .ok_or_else(|| anyhow!("session caps missing {grant_kind}: {resp:?}"))
}

async fn issue_capability(d: &mut LiveDaemon, grant_payload: &[u8], label: &str) -> Result<String> {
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

async fn enroll_credential(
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

async fn issue_handle(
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

async fn sandbox_create(
    d: &mut LiveDaemon,
    spec_payload: &[u8],
    lifecycle_capability_id: &str,
) -> Result<proto::SandboxCreateResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SandboxCreate(proto::SandboxCreateRequest {
            spec_payload: spec_payload.to_vec(),
            owning_task: String::new(),
            lifecycle_capability_id: lifecycle_capability_id.into(),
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
async fn sandbox_exec(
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
async fn sandbox_exec_when_ready(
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

async fn sandbox_get(d: &mut LiveDaemon, sandbox_id: &str) -> Result<proto::SandboxSummary> {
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

async fn sandbox_destroy(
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
// Spec builders
// =============================================================================

fn minimal_limits() -> sbx::ResourceLimitsProto {
    sbx::ResourceLimitsProto {
        memory_bytes: 256 * 1024 * 1024,
        cpu_millicores: 1000,
        pids_max: 64,
        wall_time_ms: 60_000,
        wasm_fuel: 0,
        wasm_epoch_deadline_ms: 0,
    }
}

fn bind_mount(host: &Path, guest: &str, readonly: bool) -> sbx::MountProto {
    sbx::MountProto {
        mount: Some(sbx::mount_proto::Mount::Bind(sbx::BindMountProto {
            host: host.to_string_lossy().into_owned(),
            guest: guest.into(),
            readonly,
        })),
    }
}

fn daemon_socket_mount() -> sbx::MountProto {
    sbx::MountProto {
        mount: Some(sbx::mount_proto::Mount::DaemonSocket(
            sbx::DaemonSocketMountProto {},
        )),
    }
}

/// A long-lived native sandbox spec: a read-only workspace bind mount, the
/// daemon-socket mount (so the entrypoint can park and serve exec), and a
/// credential env var resolved post-handshake.
fn live_spec_with_credential(workspace: &Path, handle_id: &str) -> Vec<u8> {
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

// =============================================================================
// Test A — happy-path lifecycle (create -> exec(credential+workspace) ->
// destroy), with the handle.used/calling_sandbox audit + cleanup asserts.
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_happy_path_create_exec_destroy() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_happy_path_create_exec_destroy: {reason}");
        return Ok(());
    }

    // Host workspace with a known file.
    let workspace = TempDir::new()?;
    let file_bytes = b"proxenos-live-e2e-workspace-payload\n";
    std::fs::write(workspace.path().join("data.txt"), file_bytes)?;

    // The secret + its sha256, so the in-guest /bin/sh compares the EXACT
    // value without ever echoing it to stdout.
    let secret = b"s3cr3t-live-e2e-value";
    let secret_hash = sha256_hex(secret);

    let mut d = LiveDaemon::spawn().await?;

    let open = open_session(&mut d).await?;
    assert_eq!(open.bindings[0].role_id, "owner");
    let sandbox_id; // captured for the audit assert after shutdown

    {
        // Resolve the owner's seeded caps; CredentialUse is NOT seeded, so mint it.
        let caps = list_capabilities(&mut d, "session").await?;
        let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;
        let manage_cap = find_cap(&caps, "credential_manage")?;

        // Enroll a credential, mint a CredentialUse cap covering it, issue a handle.
        let credential_id = enroll_credential(&mut d, secret, &manage_cap).await?;
        let cred_uuid = Uuid::parse_str(&credential_id).context("credential_id is a UUID")?;
        let use_grant = CapabilityGrant::CredentialUse {
            credential_ids: vec![CredentialId(cred_uuid)],
            operations: vec![CredentialOperation::EnvInject(SECRET_ENV.into())],
        };
        let use_cap = issue_capability(&mut d, &encode_grant(&use_grant), "live-cred-use").await?;
        let handle_id = issue_handle(
            &mut d,
            &credential_id,
            vec![format!("env_inject:{SECRET_ENV}")],
            &use_cap,
        )
        .await?;

        // Create the sandbox (RO workspace + credential env + daemon socket).
        let spec = live_spec_with_credential(workspace.path(), &handle_id);
        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap).await {
            Ok(c) => c,
            Err(e) => {
                // No embedded image / no cgroups / no systemd-user -> self-skip.
                eprintln!(
                    "skipping live_happy_path_create_exec_destroy: SandboxCreate failed \
                     (proxd likely built without PROXENOS_PREBUILT_BASE_IMAGE, or no \
                     cgroups/systemd here): {e}"
                );
                return Ok(());
            }
        };
        sandbox_id = created.sandbox_id.clone();
        assert_eq!(created.kind, "native_linux");

        // Mint a SandboxExec cap naming this sandbox. The dispatch builds the
        // required grant from the sandbox NAME (not its id), so fetch the
        // backend-assigned name (`<name_hint>-<id[..8]>`) and scope to it.
        let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        };
        let exec_cap = issue_capability(&mut d, &encode_grant(&exec_grant), "live-exec").await?;

        // Exec a REAL dynamic binary that reads the workspace file and compares
        // the credential's EXACT value (via sha256, never echoing the secret).
        let script = format!(
            "cat /workspace/data.txt && test \"$(printf %s \"${SECRET_ENV}\" | sha256sum | cut -d' ' -f1)\" = \"{secret_hash}\""
        );
        let cmd = sbx::ExecCommandProto {
            argv: vec!["/bin/sh".into(), "-c".into(), script],
            env: vec![],
            cwd: String::new(),
            stdin: vec![],
            has_stdin: false,
            capture_stdout: true,
            capture_stderr: true,
            wall_time_ms: 15_000,
        };
        let report = sandbox_exec_when_ready(&mut d, &created.sandbox_id, &cmd, &exec_cap).await?;
        assert!(
            report.has_exit_code,
            "exec produced no exit code: {report:?}"
        );
        let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        assert_eq!(
            report.exit_code, 0,
            "exec should succeed (exact secret + workspace read); stderr: {stderr}"
        );
        assert_eq!(
            &report.stdout[..],
            &file_bytes[..],
            "stdout should be the workspace file bytes"
        );

        // Destroy.
        sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + audit / cleanup asserts -----------------------------
    let state_dir = d.state_dir.path().to_path_buf();
    let (store, audit) = d.shutdown_and_open_audit().await?;

    let chain = audit.verify_chain(false).await.context("verify chain")?;
    assert!(
        chain.valid,
        "chain invalid at {:?}",
        chain.first_invalid_sequence
    );

    let entries = audit.query(AuditQuery::default()).await?;
    // handle.used with calling_sandbox == sandbox_id (resolved at handshake).
    let handle_used = entries
        .iter()
        .filter(|e| e.event_kind == "handle.used")
        .filter_map(|e| audit_proto::HandleUsedPayload::decode(&e.payload[..]).ok())
        .find(|p| p.calling_sandbox == sandbox_id);
    assert!(
        handle_used.is_some(),
        "expected a handle.used audit with calling_sandbox == {sandbox_id}; kinds present: {:?}",
        entries
            .iter()
            .map(|e| e.event_kind.as_str())
            .collect::<Vec<_>>()
    );
    // The lifecycle chain is present.
    let kinds: std::collections::HashSet<&str> =
        entries.iter().map(|e| e.event_kind.as_str()).collect();
    for k in [
        "sandbox.created",
        "sandbox.exec_started",
        "sandbox.exec_completed",
        "sandbox.destroyed",
    ] {
        assert!(
            kinds.contains(k),
            "missing audit kind {k}; present: {kinds:?}"
        );
    }

    // Cleanup: control DIR removed (the per-sandbox <id>/ holding daemon.sock).
    let control_dir = state_dir.join("sandbox-sockets").join(&sandbox_id);
    assert!(
        !control_dir.exists(),
        "per-sandbox control dir not cleaned: {}",
        control_dir.display()
    );

    store.close().await;
    Ok(())
}

/// SHA-256 of `bytes`, lowercase hex (matches `sha256sum`'s digest).
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

// =============================================================================
// Shared helpers for Tests B/C
// =============================================================================

/// OpenSession (owner) and return the session's `SandboxLifecycle` cap id.
async fn open_owner_lifecycle(d: &mut LiveDaemon) -> Result<String> {
    let open = open_session(d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(d, "session").await?;
    find_cap(&caps, "sandbox_lifecycle")
}

/// Create a live native sandbox with the given mounts/env/limits and a
/// `name_hint`, then mint a matching `SandboxExec` cap. Returns `None` if
/// `SandboxCreate` self-skips (no embedded image / cgroups / systemd-user).
async fn create_live(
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
    let created = match sandbox_create(d, &spec, lifecycle_cap).await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("skipping (SandboxCreate failed -- no image/cgroups/systemd): {e}");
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

/// Build the static-pie musl `seccomp-probe` fixture; `None` if the musl
/// target / build is unavailable (test then self-skips). Mirrors
/// `native_linux.rs::build_probe`.
fn build_probe() -> Option<PathBuf> {
    let mut here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    while !here.join("Cargo.lock").exists() {
        if !here.pop() {
            return None;
        }
    }
    let manifest = here.join("crates/proxenos-sandbox/tests/fixtures/seccomp-probe/Cargo.toml");
    if !manifest.exists() {
        return None;
    }
    let status = std::process::Command::new("cargo")
        .args([
            "build",
            "--target",
            "x86_64-unknown-linux-musl",
            "--release",
            "--manifest-path",
        ])
        .arg(&manifest)
        .status()
        .ok()?;
    if !status.success() {
        return None;
    }
    let probe = here.join(
        "crates/proxenos-sandbox/tests/fixtures/seccomp-probe/\
         target/x86_64-unknown-linux-musl/release/seccomp-probe",
    );
    probe.exists().then_some(probe)
}

/// A read-only bind of the probe binary at `/host/seccomp-probe`.
fn probe_mount(probe: &Path) -> sbx::MountProto {
    bind_mount(probe, "/host/seccomp-probe", true)
}

/// An `ExecCommandProto` invoking the probe with `subcommand`.
fn probe_cmd(subcommand: &str) -> sbx::ExecCommandProto {
    sbx::ExecCommandProto {
        argv: vec!["/host/seccomp-probe".into(), subcommand.into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 30_000,
    }
}

/// Parse `<major>.<minor>` from `/proc/sys/kernel/osrelease` ≥ floor.
fn kernel_at_least(want_major: u32, want_minor: u32) -> bool {
    let Ok(rel) = std::fs::read_to_string("/proc/sys/kernel/osrelease") else {
        return false;
    };
    let mut parts = rel.trim().split('.');
    let major = parts.next().and_then(|s| s.parse::<u32>().ok());
    let minor = parts.next().map(|s| {
        s.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u32>()
            .unwrap_or(0)
    });
    matches!((major, minor), (Some(a), Some(b)) if (a, b) >= (want_major, want_minor))
}

// =============================================================================
// clone3 / glibc-fork probe (seccomp `clone3` -> EPERM fallback watch-item)
// =============================================================================

/// Deliberate probe for the `clone3` seccomp watch-item. Proxenos's seccomp
/// profile denies `clone3` with the profile default `EPERM` (not `ENOSYS`)
/// and allows the legacy `clone`. glibc's `fork`/`posix_spawn` fall back to
/// `clone` only on `ENOSYS`, NOT on `EPERM` — so a dynamically-linked
/// (Debian-trixie glibc) process that forks its own subprocess could fail
/// to spawn if its libc reaches for `clone3` first. The musl entrypoint
/// (which uses `clone`) and a single non-forking `exec` like `echo` never
/// surface this; it only appears when the spawned command ITSELF forks a
/// grandchild. This runs exactly that path — a glibc shell pipeline
/// (`sh -c 'ls / | wc -l'`, two real glibc binaries plus the shell's fork
/// for the pipe) — and asserts it runs cleanly. A non-zero exit / spawn
/// error here means the trixie glibc reaches for `clone3` and the profile
/// must give `clone3` its own `ENOSYS` rule (see the seccomp profile).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_glibc_fork_pipeline_clone3() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_glibc_fork_pipeline_clone3: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        minimal_limits(),
        "live-fork",
    )
    .await?
    else {
        return Ok(());
    };

    let cmd = sbx::ExecCommandProto {
        argv: vec!["/bin/sh".into(), "-c".into(), "ls / | wc -l".into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 15_000,
    };
    let report = sandbox_exec_when_ready(&mut d, &sandbox_id, &cmd, &exec_cap).await?;
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    let stdout = String::from_utf8_lossy(&report.stdout).into_owned();
    assert_eq!(
        report.exit_code, 0,
        "glibc fork pipeline failed (clone3 watch-item: seccomp denies clone3 \
         with EPERM and glibc may not fall back to clone) — stderr: {stderr}"
    );
    // `wc -l` over a non-empty `/` is a positive integer; proves both the
    // fork(s) and the two exec'd glibc binaries ran.
    let count: u32 = stdout.trim().parse().unwrap_or(0);
    assert!(
        count > 0,
        "expected a positive line count from `ls / | wc -l`, got stdout {stdout:?}"
    );

    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

// =============================================================================
// Test B — flagship security boundaries through the daemon (AC5, AC6)
// =============================================================================

/// landlock-escape + seccomp-deny, exact-errno via the probe, driven through
/// `SandboxExec`. The probe exits 0 only when it observed the EXPECTED denial
/// (`EACCES` for landlock — rootless, so landlock is the sole rootfs-RO
/// enforcer; `EPERM` for seccomp). A clean audit trail (exec_completed, no
/// internal failure) satisfies the PRD's "fails gracefully" requirement.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_landlock_and_seccomp_deny() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_landlock_and_seccomp_deny: {reason}");
        return Ok(());
    }
    let Some(probe) = build_probe() else {
        eprintln!("skipping live_landlock_and_seccomp_deny: seccomp-probe build unavailable");
        return Ok(());
    };

    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount(), probe_mount(&probe)],
        vec![],
        minimal_limits(),
        "live-sec",
    )
    .await?
    else {
        return Ok(());
    };

    // landlock-escape: write /etc/passwd -> EACCES (probe exits 0).
    let report =
        sandbox_exec_when_ready(&mut d, &sandbox_id, &probe_cmd("etc-write"), &exec_cap).await?;
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    assert_eq!(
        report.exit_code, 0,
        "landlock should deny the /etc/passwd write with EACCES; probe stderr: {stderr}"
    );
    // On kernel >= 6.2, the stricter TRUNCATE proof (EACCES, not a RO mount).
    if kernel_at_least(6, 2) {
        let r = sandbox_exec(&mut d, &sandbox_id, &probe_cmd("etc-truncate"), &exec_cap).await?;
        assert_eq!(
            r.exit_code,
            0,
            "landlock should deny truncate with EACCES on kernel >= 6.2; stderr: {}",
            String::from_utf8_lossy(&r.stderr)
        );
    }
    // seccomp-deny: keyctl -> EPERM (probe exits 0).
    let r = sandbox_exec(&mut d, &sandbox_id, &probe_cmd("keyctl"), &exec_cap).await?;
    assert_eq!(
        r.exit_code,
        0,
        "seccomp should deny keyctl with EPERM; stderr: {}",
        String::from_utf8_lossy(&r.stderr)
    );

    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;

    // Clean audit trail: the boundary execs completed (no internal failure).
    let (store, audit) = d.shutdown_and_open_audit().await?;
    let entries = audit.query(AuditQuery::default()).await?;
    let kinds: std::collections::HashSet<&str> =
        entries.iter().map(|e| e.event_kind.as_str()).collect();
    assert!(
        kinds.contains("sandbox.exec_completed"),
        "expected sandbox.exec_completed in the audit trail: {kinds:?}"
    );
    assert!(
        !kinds.contains("sandbox.exec_failed"),
        "boundary execs should complete cleanly, not fail internally: {kinds:?}"
    );
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    store.close().await;
    Ok(())
}

/// cgroup-OOM (AC5): a 64 MiB sandbox; `memhog` allocates until the cgroup
/// OOM-killer fires. The exec report must show the child did NOT exit cleanly
/// (killed / non-zero) — the live, daemon-tier proof that the memory limit
/// enforces. (Sandbox-level `MemoryLimitExceeded` classification is a backend
/// concern; here only the exec child OOMs, not the long-lived init.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_cgroup_oom() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_cgroup_oom: {reason}");
        return Ok(());
    }
    let Some(probe) = build_probe() else {
        eprintln!("skipping live_cgroup_oom: seccomp-probe build unavailable");
        return Ok(());
    };
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let mut limits = minimal_limits();
    limits.memory_bytes = 64 * 1024 * 1024;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount(), probe_mount(&probe)],
        vec![],
        limits,
        "live-oom",
    )
    .await?
    else {
        return Ok(());
    };

    let report =
        sandbox_exec_when_ready(&mut d, &sandbox_id, &probe_cmd("memhog"), &exec_cap).await?;
    let clean_exit = report.has_exit_code && report.exit_code == 0;
    assert!(
        !clean_exit,
        "memhog should be OOM-killed before exiting cleanly; report: {report:?}"
    );
    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

/// wall-clock (AC5): a 3s-wall-time sandbox terminates with
/// `WallClockExceeded`. Exercises the supervisor's wall-clock -> SIGTERM
/// (entrypoint-handled) -> zombie-aware grace -> finalize path live.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_wall_clock_terminates() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_wall_clock_terminates: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let mut limits = minimal_limits();
    limits.wall_time_ms = 3_000;
    let Some((sandbox_id, _exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        limits,
        "live-wall",
    )
    .await?
    else {
        return Ok(());
    };

    // Past 3s wall-time + grace.
    tokio::time::sleep(Duration::from_secs(7)).await;
    let summary = sandbox_get(&mut d, &sandbox_id).await?;
    assert!(
        !summary.terminated_at.is_empty(),
        "sandbox should be terminated after wall-clock; summary: {summary:?}"
    );
    assert_eq!(
        summary.termination_reason, "wall_clock_exceeded",
        "expected wall_clock_exceeded; got {:?}",
        summary.termination_reason
    );
    Ok(())
}

// =============================================================================
// Test C — live multi-user isolation (ownership opacity against a real
// container). A second live IPC identity isn't obtainable from one test
// process (auth is SO_PEERCRED uid -> user), so we reassign a live sandbox's
// owner to a side-channel-seeded user B and assert A can no longer see it.
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_multi_user_isolation() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_multi_user_isolation: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, _exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        minimal_limits(),
        "live-iso",
    )
    .await?
    else {
        return Ok(());
    };

    // Sanity: A (the owner) sees its own live sandbox.
    let summary = sandbox_get(&mut d, &sandbox_id).await?;
    assert_eq!(summary.id, sandbox_id);

    // Side-channel: seed user B and reassign the live sandbox's owner to B.
    {
        let pool = open_side_pool(d.state_dir.path()).await?;
        let user_b = seed_user_b(&pool).await?;
        sqlx::query("UPDATE sandboxes SET owner_user = ? WHERE id = ?")
            .bind(&user_b)
            .bind(&sandbox_id)
            .execute(&pool)
            .await
            .context("reassign owner_user")?;
        pool.close().await;
    }

    // A can no longer see B's sandbox: get -> not_found, list excludes it.
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
            sandbox_id: sandbox_id.clone(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::Error(e) => {
            assert_eq!(e.code, "not_found", "A must not see B's sandbox; got {e:?}")
        }
        other => return Err(anyhow!("expected not_found, got {other:?}")),
    }
    let lid = d.req_id();
    let list_body = round_trip(
        &mut d.conn,
        lid,
        proto::client_frame::Body::SandboxList(proto::SandboxListRequest {
            include_terminated: true,
        }),
    )
    .await?;
    let listed = expect_ok(list_body, |b| match b {
        proto::server_frame::Body::SandboxList(r) => Some(r),
        _ => None,
    })?;
    assert!(
        !listed.sandboxes.iter().any(|s| s.id == sandbox_id),
        "A's list leaked B's sandbox"
    );

    // Cleanup: reassign back to A and destroy (avoid leaking the container).
    let owner_a = summary.owner_user.clone();
    {
        let pool = open_side_pool(d.state_dir.path()).await?;
        sqlx::query("UPDATE sandboxes SET owner_user = ? WHERE id = ?")
            .bind(&owner_a)
            .bind(&sandbox_id)
            .execute(&pool)
            .await
            .context("reassign owner back to A")?;
        pool.close().await;
    }
    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

/// Open a second sqlx pool on the daemon's live DB (WAL allows a concurrent
/// reader/writer). Mirrors the hermetic test's `open_side_pool`.
async fn open_side_pool(state_dir: &Path) -> Result<Pool<Sqlite>> {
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

/// Seed an independent user B (+ auth_method + session) so a sandbox row can
/// be reassigned to them (FKs must resolve). Returns user B's id.
async fn seed_user_b(pool: &Pool<Sqlite>) -> Result<String> {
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

/// Poll until `/proc/<pid>` disappears (or timeout). Used to confirm the
/// reconcile cgroup-scoped kill actually reaped the container init.
async fn wait_pid_gone(pid: i64, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let proc = format!("/proc/{pid}");
    loop {
        if !Path::new(&proc).exists() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

// =============================================================================
// Test D — live daemon-restart orphan reconciliation (AC9)
// =============================================================================

/// AC9, daemon-restart path: after a hard `proxd` SIGKILL, the restarted
/// daemon's `reconcile_at_startup` reaps the orphaned sandbox BEFORE binding
/// its IPC listener — marking the row Orphaned, wiping the per-sandbox control
/// dir, and auditing `sandbox.orphan_reconciled`. This proves the full restart
/// path live, through the daemon and across a real `proxd` process boundary.
///
/// Reason classification: in the LIVE path the surviving container's entrypoint
/// self-terminates on control-channel loss (`linux.rs` returns `Ok(())` ->
/// `exit(0)` when the daemon connection drops — intentional hygiene, no zombie
/// containers), so by reconcile time the init is gone and the reason is
/// `pid_dead`. The alive-survivor branches (`daemon_restart` cgroup-scoped
/// SIGKILL, `backend_unreachable`) are unit-tested at the backend tier with a
/// synthetic alive pid (`native_linux.rs`); we accept any valid reconcile
/// reason here and assert the reconcile EFFECT.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_daemon_restart_reconciles_orphan() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_daemon_restart_reconciles_orphan: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        minimal_limits(),
        "live-orphan",
    )
    .await?
    else {
        return Ok(());
    };

    // Ensure the container is fully up (handshake complete) so the restart sees
    // a live survivor whose libcontainer state loads (reason: daemon_restart).
    let ready = sbx::ExecCommandProto {
        argv: vec!["/bin/echo".into(), "ready".into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 15_000,
    };
    let report = sandbox_exec_when_ready(&mut d, &sandbox_id, &ready, &exec_cap).await?;
    assert_eq!(report.exit_code, 0, "pre-restart readiness exec failed");

    // Read the container init pid (host pid ns) via the side channel so we can
    // confirm the cgroup-scoped reconcile kill actually reaped it.
    let init_pid: i64 = {
        let pool = open_side_pool(d.state_dir.path()).await?;
        let row: (Option<String>,) =
            sqlx::query_as("SELECT backend_handle FROM sandboxes WHERE id = ?")
                .bind(&sandbox_id)
                .fetch_one(&pool)
                .await
                .context("read backend_handle")?;
        pool.close().await;
        row.0
            .context("backend_handle is null")?
            .parse()
            .context("backend_handle is not a pid")?
    };
    let control_dir = d.state_dir.path().join("sandbox-sockets").join(&sandbox_id);
    assert!(
        control_dir.exists(),
        "control dir should exist before restart"
    );
    assert!(
        Path::new(&format!("/proc/{init_pid}")).exists(),
        "container init pid {init_pid} should be alive before restart"
    );

    // Hard restart: SIGKILL proxd (the container survives) -> a fresh proxd
    // reconciles the survivor at startup.
    d.restart().await?;

    // The survivor is reconciled. (New daemon -> fresh session; same OS uid
    // resolves to the same owner, so Get on the orphaned sandbox is allowed.)
    open_session(&mut d).await?;
    let summary = sandbox_get(&mut d, &sandbox_id).await?;
    assert!(
        !summary.terminated_at.is_empty(),
        "reconciled sandbox should be terminated: {summary:?}"
    );
    assert_eq!(
        summary.termination_reason, "orphaned",
        "expected termination_reason 'orphaned'; got {:?}",
        summary.termination_reason
    );
    assert!(
        !control_dir.exists(),
        "reconcile should wipe the per-sandbox control dir: {}",
        control_dir.display()
    );
    // The container init is gone (it self-exited on control-channel loss; for
    // an alive survivor reconcile's cgroup-scoped SIGKILL would reap it).
    assert!(
        wait_pid_gone(init_pid, Duration::from_secs(5)).await,
        "container init pid {init_pid} should be gone after reconcile"
    );

    // Audit: sandbox.orphan_reconciled for this sandbox, any valid reason.
    let (store, audit) = d.shutdown_and_open_audit().await?;
    let entries = audit.query(AuditQuery::default()).await?;
    let reconciled = entries
        .iter()
        .filter(|e| e.event_kind == "sandbox.orphan_reconciled")
        .filter_map(|e| audit_proto::SandboxOrphanReconciledPayload::decode(&e.payload[..]).ok())
        .find(|p| p.sandbox_id == sandbox_id)
        .expect("expected a sandbox.orphan_reconciled audit for the survivor");
    assert!(
        matches!(
            reconciled.reason.as_str(),
            "pid_dead" | "daemon_restart" | "backend_unreachable"
        ),
        "reconcile reason should be a valid orphan reason; got {:?}",
        reconciled.reason
    );
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    store.close().await;
    Ok(())
}
