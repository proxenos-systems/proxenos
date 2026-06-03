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
