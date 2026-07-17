// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for the native-Windows HCS sandbox backend
//! ([`NativeWindowsVmBackend`]) — the live `create → exec → destroy` proof that
//! discharges the M12.3 honest-descope debt (M12.3 proved the handshake *logic*
//! synthetically over a TCP-loopback `Connection`; this boots a REAL Hyper-V
//! Linux UVM over HCS and round-trips an exec over a real HvSocket control
//! channel). The AVF twin's `native_macos_vm.rs` is the structural template.
//!
//! These tests drive the backend end-to-end: real `Store`, `AuditLog`,
//! `IdentityStore`, `CapabilityEngineImpl`, `BrokerImpl` (memory backend), and a
//! real UVM booted from the M12.4 Debian-trixie initramfs + the (WSL2) kernel.
//!
//! ## Gates (opt-in + serial, mirroring the AVF + proxenos-hcs suites)
//!
//! - `PROXENOS_RUN_WINDOWS_HCS_TESTS` must be set (these bind a real HvSocket and
//!   boot a UVM, which needs an elevated token — they false-pass nowhere).
//! - `PROXENOS_WINDOWS_GUEST_KERNEL` / `PROXENOS_WINDOWS_GUEST_INITRD` must point
//!   at the staged kernel + initramfs (the `windows_guest_image.rs` embed module
//!   is M12.5; M12.4 stages on the host and env-points, the smoke convention). A
//!   set gate with a missing path panics loudly — a misconfigured run never
//!   green-falsely skips.
//! - `create()` binds the per-UVM control service scoped to LocalSystem + the
//!   per-VM worker account; an elevated-admin test process must add Builtin
//!   Admins (`"BA"`) to bind, else the bind is denied (WSAEACCES). The round-trip
//!   test passes `BA`; [`create_bind_denied_without_builtin_admins`] omits it to
//!   prove the scoped descriptor is enforced on the live `create()` path.

#![cfg(target_os = "windows")]

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant, CheckContext,
};
use proxenos_credentials::BrokerImpl;
use proxenos_credentials::backend::MemoryBackend;
use proxenos_hcs_helper::{HelperClient, run_helper};
use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
use proxenos_sandbox::attribution::Attribution;
use proxenos_sandbox::backend::NativeWindowsVmBackend;
use proxenos_sandbox::backend::native_windows_vm::NativeWindowsVmBackendDeps;
use proxenos_sandbox::spec::{
    NetworkingMode, ResourceLimits, SandboxKindRequest, SandboxSpec, WasiFeatures,
};
use proxenos_sandbox::{
    ExecCommand, SandboxKind, SandboxRegistry, SandboxRegistryImpl, SandboxStore,
};
use proxenos_store::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

#[allow(dead_code)] // Some fields aren't read by every test.
struct Harness {
    _tmp: TempDir,
    audit: Arc<dyn AuditLog>,
    identity: Arc<dyn IdentityStore>,
    capabilities: Arc<dyn CapabilityEngine>,
    broker: Arc<proxenos_credentials::BrokerImpl>,
    backend: Arc<NativeWindowsVmBackend>,
    /// The registry composed over `backend` (the Slice 3 wiring). Shares the
    /// backend's `Attribution` + pool, exactly as `proxd`'s `main.rs` composes
    /// it — so `vm_registry_create_exec_destroy_round_trip` proves the
    /// registry-mediated path in-process (the rung between the bare-backend
    /// round-trip and the named-pipe daemon e2e).
    registry: SandboxRegistryImpl,
    /// M12.5b: an IN-PROCESS privileged helper served on a per-harness pipe — the
    /// backend's `HelperClient` delegates create/start/shutdown to it, exercising
    /// the real privilege-split mechanism even in one (elevated test) process.
    /// Cancelled on drop so the helper task stops and releases the pipe.
    _helper_shutdown: tokio_util::sync::DropGuard,
    _helper_task: tokio::task::JoinHandle<()>,
}

/// Read a required absolute-path env var; panic loudly (never green-falsely) when
/// the suite is opted-in but a guest path is unset — the smoke convention.
fn required_guest_path(var: &str) -> PathBuf {
    match std::env::var(var) {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => panic!(
            "PROXENOS_RUN_WINDOWS_HCS_TESTS is set but {var} is missing. The HCS-VM \
             tests need a staged kernel + initramfs (no embed module until M12.5). Set \
             {var} to the absolute path of the staged guest artifact (see \
             assets/windows-guest/ and the phase-12 PRD)."
        ),
    }
}

/// Build the backend wired to an in-process privileged helper (M12.5b). The
/// control-service bind SDDL no longer needs `BA`: the backend appends the
/// daemon's own user SID at `create()` time (the slice-A E1 finding — the user
/// SID is enabled in the token elevated OR per-user), so the shipped scoped
/// default principals suffice.
async fn build_harness() -> Harness {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_test_writer()
        .try_init();

    let tmp = TempDir::new().unwrap();
    let state_dir = tmp.path().to_path_buf();

    let guest_kernel = required_guest_path("PROXENOS_WINDOWS_GUEST_KERNEL");
    let guest_initrd = required_guest_path("PROXENOS_WINDOWS_GUEST_INITRD");

    let store = Store::open(&state_dir).await.unwrap();
    let pool = store.pool().clone();

    let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
    let identity: Arc<dyn IdentityStore> =
        Arc::new(SqliteIdentityStore::new(pool.clone(), audit.clone()));
    let capabilities: Arc<dyn CapabilityEngine> =
        Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
    let broker = Arc::new(BrokerImpl::new(
        pool.clone(),
        Box::new(MemoryBackend::new()),
        capabilities.clone(),
        audit.clone(),
    ));

    // M12.5b: run an IN-PROCESS privileged helper on a per-harness pipe so the
    // backend's HelperClient has a real helper to delegate create/start/shutdown
    // to — exercising the privilege-split mechanism in one (elevated) test
    // process. The pipe ACL grants LocalSystem + the current user SID; the
    // same-process HelperClient connects as that user.
    let sid = proxenos_hcs::current_user_sid().expect("resolve current user SID");
    static HELPER_SEQ: AtomicU32 = AtomicU32::new(0);
    let helper_pipe = std::ffi::OsString::from(format!(
        r"\\.\pipe\proxenos-hcs-helper-test-{}-{}",
        std::process::id(),
        HELPER_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let helper_token = CancellationToken::new();
    let helper_task = {
        let pipe = helper_pipe.clone();
        let sid = sid.clone();
        let token = helper_token.clone();
        tokio::spawn(async move {
            if let Err(e) = run_helper(pipe, &sid, token).await {
                eprintln!("in-process helper exited with error: {e:#}");
            }
        })
    };
    // Give the helper a moment to bind its pipe before the backend first connects.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let helper = HelperClient::new(helper_pipe);

    // Share one Attribution between the backend and the registry — the
    // production composition (`proxd` main.rs passes the SAME Arc to both).
    let attribution = Arc::new(Attribution::new());
    let backend = Arc::new(NativeWindowsVmBackend::new(NativeWindowsVmBackendDeps {
        state_dir,
        store: Arc::new(SandboxStore::new(pool.clone())),
        audit: audit.clone(),
        attribution: attribution.clone(),
        broker: broker.clone(),
        guest_kernel,
        guest_initrd,
        control_service_principals: NativeWindowsVmBackendDeps::DEFAULT_CONTROL_SERVICE_PRINCIPALS
            .to_vec(),
        egress: None,
        inference: None,
        helper,
    }));

    let registry = SandboxRegistryImpl::new(backend.clone(), SandboxStore::new(pool), attribution);

    Harness {
        _tmp: tmp,
        audit,
        identity,
        capabilities,
        broker,
        backend,
        registry,
        _helper_shutdown: helper_token.drop_guard(),
        _helper_task: helper_task,
    }
}

async fn issue_sandbox_lifecycle(
    harness: &Harness,
) -> (
    proxenos_types::UserId,
    proxenos_types::SessionId,
    proxenos_capabilities::CapabilityCheckPass,
) {
    use time::OffsetDateTime;

    let user = harness
        .identity
        .get_or_create_local_user(OsUserInfo {
            // No `getuid()` on Windows — a representative local SID string keys the
            // single-user fixture; the identity store treats it as opaque.
            uid_or_sid: "S-1-5-21-0-0-0-1001".into(),
            username: "test-user".into(),
            display_name: "Test User".into(),
        })
        .await
        .unwrap();
    let session = harness
        .identity
        .open_session(
            &user,
            ClientInfo {
                name: "native-windows-vm-test".into(),
                version: "0".into(),
                host: "localhost".into(),
            },
        )
        .await
        .unwrap();

    let cap = harness
        .capabilities
        .issue(
            CapabilityGrant::sandbox_lifecycle_all(),
            CapabilityBinding::Session(session.id),
            user.id,
            session.id,
            Some(OffsetDateTime::now_utc() + time::Duration::hours(1)),
            "test.sandbox_lifecycle".into(),
        )
        .await
        .unwrap();

    let pass = harness
        .capabilities
        .check(
            cap.id,
            &CapabilityGrant::sandbox_lifecycle_all(),
            CheckContext {
                calling_task: None,
                calling_session: session.id,
                calling_sandbox: None,
                operation_summary: "test.create".into(),
            },
        )
        .await
        .unwrap();

    (user.id, session.id, pass)
}

fn minimal_spec() -> SandboxSpec {
    SandboxSpec {
        kind_requested: SandboxKindRequest::Native,
        limits: ResourceLimits {
            // The control-only guest is a RAM-loaded initramfs (no rootdisk), so
            // it needs more headroom than the AVF rootdisk boot's 512 MiB.
            memory_bytes: 1024 * 1024 * 1024,
            cpu_millicores: 1000,
            pids_max: None,
            wall_time: Duration::from_secs(120),
            wasm_fuel: None,
            wasm_epoch_deadline_ms: None,
        },
        mounts: Vec::new(),
        env: Vec::new(),
        networking: NetworkingMode::None,
        wasm_module: None,
        wasi_features: WasiFeatures {
            preopened_dirs: Vec::new(),
            env_vars: Vec::new(),
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
        label: "test".into(),
        name_hint: "windows-vm-roundtrip".into(),
    }
}

fn opt_in() -> bool {
    std::env::var_os("PROXENOS_RUN_WINDOWS_HCS_TESTS").is_some()
}

/// The M12.4 proof: boot a real HCS UVM from the Debian-trixie initramfs, complete
/// the `SandboxControlHello` nonce handshake over HvSocket, run an exec whose
/// `ExecutionReport` comes back over the control channel, and tear down.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_create_exec_destroy_round_trip() {
    if !opt_in() {
        eprintln!(
            "skipping vm_create_exec_destroy_round_trip: opt-in — set \
             PROXENOS_RUN_WINDOWS_HCS_TESTS=1 (boots a real HCS UVM; needs an \
             elevated token + staged PROXENOS_WINDOWS_GUEST_KERNEL/_INITRD)."
        );
        return;
    }

    // M12.5b: no `BA` — the backend appends the daemon's own user SID to the bind
    // SDDL, which the elevated test process's token carries.
    let harness = build_harness().await;

    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let sandbox = harness
        .backend
        .create(pass.clone(), minimal_spec(), user, None, session, None)
        .await
        .expect("create should boot the UVM and bind the control listener");

    assert_eq!(sandbox.kind, SandboxKind::NativeWindowsVm);
    assert!(sandbox.name.starts_with("windows-vm-roundtrip-"));

    // Poll the live-control-channel map: success means the guest entrypoint dialed
    // host CID 2:52000 over hv_sock and completed the nonce handshake. A cold
    // Debian initramfs boot is slower than the AVF rootdisk path — allow 30s.
    let handshake_deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut reached = false;
    while std::time::Instant::now() < handshake_deadline {
        if harness.backend.has_live_control_channel(sandbox.id).await {
            reached = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        reached,
        "guest entrypoint did not complete the hv_sock handshake within 30s of \
         create() returning (sandbox_id={}). Likely causes: kernel missing \
         CONFIG_HYPERV_VSOCKETS, /sbin/proxenos-init failed to mount /proc or exec \
         the entrypoint, or the cmdline tokens (proxenos.transport=hvsock + \
         identity) weren't parsed. Read the COM0 pipe for the boot log.",
        sandbox.id
    );

    // Real exec round-trip #1: `/bin/echo hello` — exit 0, captured stdout.
    let report = harness
        .backend
        .exec_in(pass.clone(), sandbox.id, echo_hello())
        .await
        .expect("exec_in /bin/echo hello");
    assert_eq!(report.exit_code, Some(0), "echo exit code");
    assert_eq!(
        report.stdout.as_deref(),
        Some(&b"hello\n"[..]),
        "echo stdout was {:?}",
        report.stdout
    );

    // Real exec round-trip #2: prove it's a real Debian-trixie userland.
    let report = harness
        .backend
        .exec_in(pass.clone(), sandbox.id, cat_os_release())
        .await
        .expect("exec_in /bin/cat /etc/os-release");
    assert_eq!(report.exit_code, Some(0), "cat exit code");
    let os = String::from_utf8_lossy(&report.stdout.unwrap_or_default()).to_lowercase();
    assert!(
        os.contains("trixie") || os.contains("debian"),
        "/etc/os-release did not look like Debian trixie: {os}"
    );

    // Tear down; destroy() is idempotent (a second call returns Ok(())).
    harness
        .backend
        .destroy(pass.clone(), sandbox.id, "test cleanup".into())
        .await
        .expect("destroy");
    harness
        .backend
        .destroy(pass, sandbox.id, "test cleanup (idempotent)".into())
        .await
        .expect("destroy idempotent");
}

/// v1.0/phase-12 M12.5a — the in-process fallback proof: the SAME live
/// `create → exec → destroy` round-trip, but driven through the composed
/// [`SandboxRegistryImpl`] (the Slice 3 wiring `proxd` puts behind
/// `Kernel::sandbox_registry`) instead of the bare backend. It isolates the
/// registry/kind-resolution layer from the named-pipe transport + `proxd`
/// process that the daemon e2e (`windows_daemon_e2e`) adds on top — so if the
/// daemon proof regresses, this localizes whether the fault is the backend +
/// registry composition or the transport. (The `Kernel` exposes no public
/// in-process sandbox entry point — its only drive surface is the dispatch loop
/// over a `Connection` — so the registry trait is the deepest in-process rung;
/// the full Kernel dispatch path is proven by the daemon e2e.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_registry_create_exec_destroy_round_trip() {
    if !opt_in() {
        eprintln!(
            "skipping vm_registry_create_exec_destroy_round_trip: opt-in — set \
             PROXENOS_RUN_WINDOWS_HCS_TESTS=1."
        );
        return;
    }

    let harness = build_harness().await;

    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;

    // Create THROUGH THE REGISTRY (kind-resolves Native -> the backend).
    let sandbox = harness
        .registry
        .create(pass.clone(), minimal_spec(), user, None, session, None)
        .await
        .expect("registry create should boot the UVM");
    assert_eq!(sandbox.kind, SandboxKind::NativeWindowsVm);

    // Wait for the hv_sock handshake (the readiness probe is a backend method;
    // both the registry and `harness.backend` wrap the SAME backend Arc).
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut reached = false;
    while std::time::Instant::now() < deadline {
        if harness.backend.has_live_control_channel(sandbox.id).await {
            reached = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        reached,
        "guest did not complete the hv_sock handshake within 30s"
    );

    // exec + get + destroy, all THROUGH THE REGISTRY (the `ensure_native`
    // kind pre-check resolves the sandbox from the registry's own store on the
    // shared pool — proving create persisted it where the registry reads it).
    let report = harness
        .registry
        .exec_in(pass.clone(), sandbox.id, echo_hello())
        .await
        .expect("registry exec_in /bin/echo hello");
    assert_eq!(report.exit_code, Some(0));
    assert_eq!(report.stdout.as_deref(), Some(&b"hello\n"[..]));

    let got = harness
        .registry
        .get(sandbox.id)
        .await
        .expect("registry get");
    assert!(
        got.is_some(),
        "registry.get must project the created sandbox"
    );

    harness
        .registry
        .destroy(pass, sandbox.id, "test cleanup".into())
        .await
        .expect("registry destroy");
}

// (M12.5b) The former `create_bind_denied_without_builtin_admins` test is removed:
// the backend now appends the daemon's OWN user SID to the control-service bind
// SDDL (so a per-user daemon can bind — the slice-A E1 finding), which means a
// create() with the scoped default principals SUCCEEDS via the daemon's SID rather
// than failing. The "scoped, never-World, and actually enforced" property is proven
// by the slice-A spike's negative control (docs/decisions/0013-evidence/
// m12.5b-e1-spike.md): an elevated admin is DENIED the bind when its SIDs are not
// in the DACL.

fn echo_hello() -> ExecCommand {
    ExecCommand {
        argv: vec!["/bin/echo".into(), "hello".into()],
        env: vec![],
        cwd: None,
        stdin: None,
        capture_stdout: true,
        capture_stderr: true,
        wall_time: Duration::from_secs(15),
    }
}

fn cat_os_release() -> ExecCommand {
    ExecCommand {
        argv: vec!["/bin/cat".into(), "/etc/os-release".into()],
        env: vec![],
        cwd: None,
        stdin: None,
        capture_stdout: true,
        capture_stderr: true,
        wall_time: Duration::from_secs(15),
    }
}
