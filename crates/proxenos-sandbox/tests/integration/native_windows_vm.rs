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
//! real UVM booted from the byzantion/9.9 VHDX rootdisk + the (WSL2) kernel.
//!
//! ## Gates (opt-in + serial, mirroring the AVF + proxenos-hcs suites)
//!
//! - `PROXENOS_RUN_WINDOWS_HCS_TESTS` must be set (these bind a real HvSocket and
//!   boot a UVM, which needs an elevated token — they false-pass nowhere).
//! - `PROXENOS_WINDOWS_GUEST_KERNEL` + `PROXENOS_WINDOWS_GUEST_ROOTDISK` must point
//!   at the staged kernel + read-only VHDX rootdisk (the fat-initramfs arm was
//!   retired at byzantion/9.10). A missing var panics loudly — a misconfigured run
//!   never green-falsely skips (the smoke convention).
//! - `create()` binds the per-UVM control service scoped to LocalSystem + the
//!   per-VM worker account; an elevated-admin test process must add Builtin
//!   Admins (`"BA"`) to bind, else the bind is denied (WSAEACCES). The round-trip
//!   test passes `BA`; [`create_bind_denied_without_builtin_admins`] omits it to
//!   prove the scoped descriptor is enforced on the live `create()` path.

#![cfg(target_os = "windows")]

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_capabilities::{
    AllowedDestination, CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
    CheckContext, DnsHostPattern, NetworkPolicy, Protocol,
};
use proxenos_credentials::BrokerImpl;
use proxenos_credentials::backend::MemoryBackend;
use proxenos_hcs_helper::{HelperClient, run_helper};
use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
use proxenos_sandbox::attribution::Attribution;
use proxenos_sandbox::backend::NativeWindowsVmBackend;
use proxenos_sandbox::backend::native_windows_vm::NativeWindowsVmBackendDeps;
use proxenos_sandbox::egress::EgressProxy;
use proxenos_sandbox::spec::{
    Mount, NetworkingMode, ResourceLimits, SandboxKindRequest, SandboxSpec, WasiFeatures,
};
use proxenos_sandbox::{
    EnvEntry, EnvValue, ExecCommand, ExecutionReport, SandboxKind, SandboxRegistry,
    SandboxRegistryImpl, SandboxStore,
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
    /// The live [`EgressProxy`] the backend is wired to — `Some` only from
    /// [`build_egress_harness`].
    egress: Option<Arc<EgressProxy>>,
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
             tests need a staged kernel + boot medium. Set {var} to the absolute \
             path of the staged guest artifact (see assets/windows-guest/ and the \
             phase-12 PRD)."
        ),
    }
}

/// Build the backend wired to an in-process privileged helper (M12.5b). The
/// control-service bind SDDL no longer needs `BA`: the backend appends the
/// daemon's own user SID at `create()` time (the slice-A E1 finding — the user
/// SID is enabled in the token elevated OR per-user), so the shipped scoped
/// default principals suffice.
async fn build_harness() -> Harness {
    build_harness_with(false).await
}

/// [`build_harness`] with a live [`EgressProxy`] wired, so a `DnsAllowList`
/// sandbox's guest CONNECTs reach a real proxy over the per-UVM egress HvSocket
/// port (future/0214's refusal-legibility pin) — the AVF fixture's
/// `build_egress_harness` twin.
async fn build_egress_harness() -> Harness {
    build_harness_with(true).await
}

async fn build_harness_with(with_egress: bool) -> Harness {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_test_writer()
        .try_init();

    let tmp = TempDir::new().unwrap();
    // Not yet there, so `Store::open` creates it in custody, as it does for
    // proxd, and the entries the TempDir inherits from its parent do not
    // matter (owed release-readiness/t9/79).
    let state_dir = tmp.path().join("state");

    let guest_kernel = required_guest_path("PROXENOS_WINDOWS_GUEST_KERNEL");
    // The guest boots from the read-only VHDX rootdisk (byzantion/9.9; the fat
    // initramfs arm was retired at 9.10).
    let guest_rootdisk = Some(required_guest_path("PROXENOS_WINDOWS_GUEST_ROOTDISK"));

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
    let sandbox_store = Arc::new(SandboxStore::new(pool.clone()));
    let egress = with_egress.then(|| {
        Arc::new(EgressProxy::new(
            capabilities.clone(),
            audit.clone(),
            sandbox_store.clone(),
        ))
    });
    let backend = Arc::new(NativeWindowsVmBackend::new(NativeWindowsVmBackendDeps {
        state_dir,
        store: sandbox_store,
        audit: audit.clone(),
        attribution: attribution.clone(),
        broker: broker.clone(),
        guest_kernel,
        guest_rootdisk,
        control_service_principals: NativeWindowsVmBackendDeps::DEFAULT_CONTROL_SERVICE_PRINCIPALS
            .to_vec(),
        egress: egress.clone(),
        inference: None,
        helper,
        // The live legs launch no recipe, so no harness image to sweep.
        harness_images: None,
    }));

    let registry = SandboxRegistryImpl::new(backend.clone(), SandboxStore::new(pool), attribution);

    Harness {
        _tmp: tmp,
        audit,
        identity,
        capabilities,
        broker,
        backend,
        egress,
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
                calling_session: Some(session.id),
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
        kind_requested: SandboxKindRequest::NativeVm,
        limits: ResourceLimits {
            // The VHDX rootdisk is demand-paged over storvsc (no initramfs unpack),
            // so 1 GiB suffices — the memory dividend the fat-initramfs arm's 2 GiB
            // floor (a RAM/2 rootfs-tmpfs unpack ceiling) forced before its 9.10
            // retirement.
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
        recipe_id: String::new(),
        recipe_content_hash: String::new(),
        name_hint: "windows-vm-roundtrip".into(),
    }
}

fn opt_in() -> bool {
    std::env::var_os("PROXENOS_RUN_WINDOWS_HCS_TESTS").is_some()
}

/// The M12.4 proof: boot a real HCS UVM from the VHDX rootdisk, complete the
/// `SandboxControlHello` nonce handshake over HvSocket, run an exec whose
/// `ExecutionReport` comes back over the control channel, and tear down.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_create_exec_destroy_round_trip() {
    if !opt_in() {
        // Routed through the parity reporter: this test carries the HCS tier's
        // M6 parity arm (PROXENOS_REQUIRE_LIFECYCLE_PARITY makes a skip fatal).
        crate::lifecycle_parity::parity_skip(
            "native_windows_vm",
            "opt-in — set PROXENOS_RUN_WINDOWS_HCS_TESTS=1 (boots a real HCS UVM; needs \
             an elevated token + staged PROXENOS_WINDOWS_GUEST_KERNEL/_ROOTDISK)",
        );
        return;
    }

    // M12.5b: no `BA` — the backend appends the daemon's own user SID to the bind
    // SDDL, which the elevated test process's token carries.
    let harness = build_harness().await;

    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    // M6 acceptance: capture BEFORE create so the accept loops this sandbox
    // spawns are outside the baseline.
    let baseline = crate::lifecycle_parity::TaskBaseline::capture().await;
    let sandbox = harness
        .backend
        .create(
            pass.clone(),
            minimal_spec(),
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create should boot the UVM and bind the control listener");

    assert_eq!(sandbox.kind, SandboxKind::NativeWindowsVm);
    assert!(sandbox.name.starts_with("windows-vm-roundtrip-"));

    // Poll the live-control-channel map: success means the guest entrypoint dialed
    // host CID 2:52000 over hv_sock and completed the nonce handshake. A cold
    // HCS UVM boot is slower than the AVF rootdisk path — allow 30s.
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

    // Real exec round-trip #3: a variable of this one exec arrives whole. The
    // text of a recipe's agent instructions is handed over like this (future/0214),
    // with spaces, quotes and line breaks, which no kernel command line could carry.
    let text = "one \"two\" 'three' $HOME `id` %s \\n a=b\n\n  line three";
    let read_back = |env| ExecCommand {
        argv: vec![
            "/bin/sh".into(),
            "-c".into(),
            "printf '%s' \"${PROXENOS_INSTRUCTIONS-unset}\"".into(),
        ],
        env,
        ..echo_hello()
    };
    let note = EnvEntry {
        name: "PROXENOS_INSTRUCTIONS".into(),
        value: EnvValue::Literal(text.into()),
    };
    for (env, want) in [(vec![note], text), (vec![], "unset")] {
        let report = harness
            .backend
            .exec_in(pass.clone(), sandbox.id, read_back(env))
            .await
            .expect("exec_in with a variable of its own");
        assert_eq!(report.exit_code, Some(0), "{}", err(&report));
        assert_eq!(out(&report), want);
    }
    println!("HCS-EXEC-ENV: a variable with quotes and line breaks came back equal");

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

    // M6 acceptance (repo-correctness hardening): the cross-backend parity
    // clause. Post-destroy the backend must hold NOTHING for the sandbox —
    // this is the arm that would have caught R19 (the egress policy the
    // Windows twin never unregistered).
    crate::lifecycle_parity::assert_torn_down(&*harness.backend, sandbox.id).await;
    baseline.assert_returned("native_windows_vm").await;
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

    // Create THROUGH THE REGISTRY (kind-resolves NativeVm -> the backend).
    let sandbox = harness
        .registry
        .create(
            pass.clone(),
            minimal_spec(),
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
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

// ---------------------------------------------------------------------------
// byzantion/9.8 — the vp9fs Plan9 share semantics matrix (A1–A3).
//
// The 9.7 host wiring (the Plan9 device + the scoped 564 service entry + the
// proxenos.mount9p tokens) and the 9.4 guest mount branch meet for the
// first time here: these live tests are the deferred S2 serve proof (A1), the
// host-side RO proof (A2), and the decisive S3 semantics matrix (A3). Driven
// on Mjolnir by tools/m98/run-mjolnir.sh, which greps the HCS-9P-* markers
// into results/M9.8.jsonl; runnable standalone under the same env gate.
//
// Since owed release-readiness/t6/03 the helper adds each share after the start with
// the rights of the user who runs this process, without admin rights. So no folder
// here is opened to the VMs' own accounts any more: the user's access has to do. The
// last two tests are about what that user may not open.
// ---------------------------------------------------------------------------

/// Poll until the guest completes the hv_sock handshake — the same 30s window
/// the round-trip tests use (a cold HCS UVM boot is slower than the AVF rootdisk
/// path).
async fn wait_for_hvsock_handshake(harness: &Harness, id: proxenos_types::SandboxId) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while std::time::Instant::now() < deadline {
        if harness.backend.has_live_control_channel(id).await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "guest entrypoint did not complete the hv_sock handshake within 30s \
         (sandbox_id={id}). Likely causes: kernel missing CONFIG_HYPERV_VSOCKETS, \
         /sbin/proxenos-init failed, or the cmdline tokens were not parsed. Read \
         the COM0 pipe for the boot log."
    );
}

/// Run a `/bin/sh -c` script in the guest and return its report — the probe
/// vehicle for the share matrix (the FC live twins' `exec_sh` shape).
async fn exec_sh(
    harness: &Harness,
    pass: &proxenos_capabilities::CapabilityCheckPass,
    id: proxenos_types::SandboxId,
    script: &str,
    wall_time: Duration,
) -> ExecutionReport {
    harness
        .backend
        .exec_in(
            pass.clone(),
            id,
            ExecCommand {
                argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
                env: vec![],
                cwd: None,
                stdin: None,
                capture_stdout: true,
                capture_stderr: true,
                wall_time,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("exec_in sh -c failed: {e:#}\nscript:\n{script}"))
}

fn out(r: &ExecutionReport) -> String {
    String::from_utf8_lossy(&r.stdout.clone().unwrap_or_default()).to_string()
}
fn err(r: &ExecutionReport) -> String {
    String::from_utf8_lossy(&r.stderr.clone().unwrap_or_default()).to_string()
}

/// `minimal_spec` with mounts, a matrix-friendly wall clock, and a per-test
/// name hint (the share probes run several installer workloads in one boot).
fn spec_with_mounts(mounts: Vec<Mount>, wall_time: Duration, name_hint: &str) -> SandboxSpec {
    let mut spec = minimal_spec();
    spec.mounts = mounts;
    spec.limits.wall_time = wall_time;
    spec.name_hint = name_hint.into();
    spec
}

/// Give `path` an access list with `grants` alone. This process is elevated, so what
/// it makes belongs to Administrators, and it may change the list again.
fn only_for(path: &std::path::Path, grants: &[String]) {
    let output = std::process::Command::new("icacls")
        .arg(path)
        .args(["/inheritance:r", "/grant:r"])
        .args(grants)
        .output()
        .expect("spawn icacls");
    assert!(output.status.success(), "INSTRUMENT: icacls {output:?}");
}

/// byzantion/9.8 **A1** — a real folder pick round-trips through a vp9fs Plan9
/// share: a guest write appears in the Windows folder, a host edit made WHILE
/// the sandbox runs is visible in-guest, and nested dir+file creation lands.
/// The host dir comes from `PROXENOS_M98_WORKSPACE_DIR` (the operator's picked
/// folder — the m98 runner defaults it and prints it for an Explorer eyeball)
/// with a TempDir fallback so the test still runs standalone.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_hcs_workspace_share_roundtrip() {
    if !opt_in() {
        eprintln!(
            "skipping live_hcs_workspace_share_roundtrip: opt-in — set \
             PROXENOS_RUN_WINDOWS_HCS_TESTS=1."
        );
        return;
    }

    let (_tmp, host_dir): (Option<TempDir>, PathBuf) =
        match std::env::var("PROXENOS_M98_WORKSPACE_DIR") {
            Ok(v) if !v.is_empty() => {
                let p = PathBuf::from(v);
                std::fs::create_dir_all(&p).expect("create the picked workspace dir");
                (None, p)
            }
            _ => {
                let t = TempDir::new().unwrap();
                let p = t.path().to_path_buf();
                (Some(t), p)
            }
        };
    // As proxd's create does it, before the backend sees the path: the helper is given
    // what comes out here.
    let host_dir = proxenos_ipc::resolve_shared_path(&host_dir).expect("a path without a link");
    // The picked folder PERSISTS across runs (the runner never cleans it), so a
    // rerun must not be satisfiable by a previous run's artifacts: remove the
    // probe files up front AND salt every content with a per-run nonce.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
        .to_string();
    for stale in ["from-host.txt", "from-guest.txt", "from-host-live.txt"] {
        let _ = std::fs::remove_file(host_dir.join(stale));
    }
    let _ = std::fs::remove_file(host_dir.join("nested").join("d.txt"));
    std::fs::write(
        host_dir.join("from-host.txt"),
        format!("host-wrote-this-{nonce}\n"),
    )
    .unwrap();

    let harness = build_harness().await;
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let spec = spec_with_mounts(
        vec![Mount::Bind {
            host: host_dir.clone(),
            guest: "/workspace".into(),
            readonly: false,
        }],
        Duration::from_secs(300),
        "m98-a1-roundtrip",
    );
    let sandbox = harness
        .backend
        .create(
            pass.clone(),
            spec.clone(),
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a UVM with a rw vp9fs workspace share");
    wait_for_hvsock_handshake(&harness, sandbox.id).await;
    eprintln!(
        "HCS-9P-A1: booted with {} bound rw at /workspace",
        host_dir.display()
    );

    // A second sandbox on the same folder, while the first runs: the helper opens the
    // kernel, the boot disk and the folder once more, all in use by the first UVM, and
    // holds them while Windows opens them for the second.
    let second = harness
        .backend
        .create(
            pass.clone(),
            spec,
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a second UVM on the same folder while the first runs");
    wait_for_hvsock_handshake(&harness, second.id).await;
    let both = exec_sh(
        &harness,
        &pass,
        second.id,
        "cat /workspace/from-host.txt",
        Duration::from_secs(30),
    )
    .await;
    harness
        .backend
        .destroy(pass.clone(), second.id, "test cleanup".into())
        .await
        .expect("destroy the second");
    assert!(
        out(&both).contains(&format!("host-wrote-this-{nonce}")),
        "the second guest reads the same folder; out={} stderr={}",
        out(&both),
        err(&both)
    );
    eprintln!("HCS-9P-A1: a second UVM on the same folder and boot files OK");

    // Boot-time host seed -> guest read.
    let r = exec_sh(
        &harness,
        &pass,
        sandbox.id,
        "cat /workspace/from-host.txt",
        Duration::from_secs(30),
    )
    .await;
    assert_eq!(
        r.exit_code,
        Some(0),
        "guest read of the host seed failed; stderr={}",
        err(&r)
    );
    assert!(
        out(&r).contains(&format!("host-wrote-this-{nonce}")),
        "host seed content (nonce {nonce}); out={}",
        out(&r)
    );

    // Guest write -> the host observes the file in the picked folder.
    let w = exec_sh(
        &harness,
        &pass,
        sandbox.id,
        &format!("echo guest-wrote-this-{nonce} > /workspace/from-guest.txt && sync"),
        Duration::from_secs(30),
    )
    .await;
    assert_eq!(
        w.exit_code,
        Some(0),
        "guest write failed; stderr={}",
        err(&w)
    );
    let host_saw = std::fs::read_to_string(host_dir.join("from-guest.txt"))
        .expect("the host must see the guest-written file in the picked folder");
    assert_eq!(host_saw.trim(), format!("guest-wrote-this-{nonce}"));
    eprintln!("HCS-9P-A1: guest->host write OK");

    // MID-FLIGHT host edit -> the guest sees it live. A NEW file: a fresh
    // lookup goes to the server, so cache=mmap staleness is not in play.
    std::fs::write(
        host_dir.join("from-host-live.txt"),
        format!("host-live-edit-{nonce}\n"),
    )
    .unwrap();
    let l = exec_sh(
        &harness,
        &pass,
        sandbox.id,
        "cat /workspace/from-host-live.txt",
        Duration::from_secs(30),
    )
    .await;
    assert_eq!(
        l.exit_code,
        Some(0),
        "guest read of the live host edit failed; stderr={}",
        err(&l)
    );
    assert!(
        out(&l).contains(&format!("host-live-edit-{nonce}")),
        "live host edit content (nonce {nonce}); out={}",
        out(&l)
    );
    eprintln!("HCS-9P-A1: host->guest live edit visible OK");

    // Nested dir + file creation lands host-side.
    let n = exec_sh(
        &harness,
        &pass,
        sandbox.id,
        &format!(
            "mkdir -p /workspace/nested && echo deep-{nonce} > /workspace/nested/d.txt && sync"
        ),
        Duration::from_secs(30),
    )
    .await;
    assert_eq!(
        n.exit_code,
        Some(0),
        "nested mkdir+write failed; stderr={}",
        err(&n)
    );
    let deep = std::fs::read_to_string(host_dir.join("nested").join("d.txt"))
        .expect("the host must see the nested guest write");
    assert_eq!(deep.trim(), format!("deep-{nonce}"));
    eprintln!("HCS-9P-A1: nested mkdir+write OK");

    harness
        .backend
        .destroy(pass, sandbox.id, "test cleanup".into())
        .await
        .expect("destroy");
}

/// byzantion/9.8 **A2** — Windows itself refuses a write to an ro share (the
/// vp9fs ReadOnly flag), not just the guest's own MS_RDONLY. Root in the guest
/// first makes its own mount writable; the HCS tier arms no in-guest seccomp
/// (only FC emits `proxenos.seccomp=allowlist`). The test fails unless the
/// remount returns 0 and `findmnt` then shows `rw` for the mount and for the
/// file system: only then can a refusal come from nowhere but vp9fs, over the 9p
/// wire. A second, rw share is the control discriminating "RO enforced" from
/// "shares broken". Guest dests are the PRE-BAKED mountpoints (/workspace ro,
/// /harness rw): the entrypoint's mount path is a raw `mount(2)` with no
/// mkdir, so any other dest ENOENTs at boot and kills the handshake.
///
/// Discrimination: with `PLAN9_FLAG_READ_ONLY` taken out of the share, the write
/// lands in the host folder and the test fails on it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_hcs_ro_share_host_enforcement() {
    if !opt_in() {
        eprintln!(
            "skipping live_hcs_ro_share_host_enforcement: opt-in — set \
             PROXENOS_RUN_WINDOWS_HCS_TESTS=1."
        );
        return;
    }

    let ro_dir = TempDir::new().unwrap();
    std::fs::write(ro_dir.path().join("seed.txt"), b"ro-seed\n").unwrap();
    let rw_dir = TempDir::new().unwrap();

    let harness = build_harness().await;
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let spec = spec_with_mounts(
        vec![
            Mount::Bind {
                host: ro_dir.path().to_path_buf(),
                guest: "/workspace".into(),
                readonly: true,
            },
            Mount::Bind {
                host: rw_dir.path().to_path_buf(),
                guest: "/harness".into(),
                readonly: false,
            },
        ],
        Duration::from_secs(300),
        "m98-a2-ro",
    );
    let sandbox = harness
        .backend
        .create(
            pass.clone(),
            spec,
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a UVM with an ro share + a rw control share");
    wait_for_hvsock_handshake(&harness, sandbox.id).await;

    let script = r#"
cat /workspace/seed.txt || exit 10
touch /harness/ctl || exit 11
touch /workspace/w1 2>/dev/null; echo RC1=$?
# Without `ignore`, mount sends the listed options back, and 9p in Linux 6.18 refuses its own `cache=0x5`.
mount --options-mode ignore -o remount,rw /workspace 2>&1; echo REMOUNT_RC=$?
echo "VFS=$(findmnt -n -o VFS-OPTIONS --mountpoint /workspace)"
echo "FS=$(findmnt -n -o FS-OPTIONS --mountpoint /workspace)"
touch /workspace/w2 2>&1; echo RC2=$?
"#;
    let r = exec_sh(&harness, &pass, sandbox.id, script, Duration::from_secs(60)).await;
    eprintln!(
        "HCS-9P-A2 probe output:\n{}\n--- stderr ---\n{}",
        out(&r),
        err(&r)
    );
    let entries: Vec<String> = std::fs::read_dir(ro_dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    eprintln!("HCS-9P-A2: the ro host dir after the probe: {entries:?}");
    // Before the asserts, so that a failure leaves no VM behind.
    harness
        .backend
        .destroy(pass, sandbox.id, "test cleanup".into())
        .await
        .expect("destroy");

    assert_eq!(
        r.exit_code,
        Some(0),
        "A2 probe died early (the ro read or the rw control failed); stderr={}",
        err(&r)
    );

    let o = out(&r);
    let field = |k: &str| -> &str {
        o.lines()
            .find_map(|l| l.strip_prefix(&format!("{k}=")))
            .unwrap_or_else(|| panic!("no {k}= line in the A2 output:\n{o}"))
    };
    let rc1 = field("RC1");
    let rc2 = field("RC2");
    eprintln!("HCS-9P-A2: ro read OK, rw control OK");
    assert_ne!(rc1, "0", "a pre-remount write on the ro share must refuse");
    eprintln!("HCS-9P-A2: write refused pre-remount (rc={rc1})");
    assert_eq!(
        field("REMOUNT_RC"),
        "0",
        "the guest could not make its own mount writable, so nothing below would show who refuses"
    );
    for place in ["VFS", "FS"] {
        let options = field(place);
        assert!(
            options.starts_with("rw,"),
            "{place}: findmnt does not show the share writable in the guest: {options:?}"
        );
    }
    eprintln!("HCS-9P-A2: remounted rw, for the mount and for the file system");
    assert_ne!(
        rc2, "0",
        "Windows let a write to the ro share through; the host dir: {entries:?}"
    );
    // Not any failure will do: with the share gone, the write would fail too.
    assert!(
        o.contains("touch: cannot touch '/workspace/w2': Read-only file system"),
        "the write failed, but not as a read-only share refuses it:\n{o}"
    );
    eprintln!("HCS-9P-A2: write refused post-remount (rc={rc2}), layer=host-vp9fs");
    assert_eq!(
        entries,
        vec!["seed.txt".to_string()],
        "the ro host dir must be unchanged"
    );
    eprintln!("HCS-9P-A2: host dir unchanged OK");
}

/// byzantion/9.8 **A3** — the decisive semantics matrix (risk S3) on a vp9fs
/// share: exec bits, symlinks, git, npm `.bin`, and the case probe, one boot.
/// The SAME host dir is bound TWICE (distinct anames — pinned by the codec
/// `translate_windows_mounts_same_host_dir_twice_gets_distinct_anames` row) so
/// metadata asserts read through the SECOND attach: a server-side round-trip,
/// not the first attach's cache. The second attach rides /harness — a
/// PRE-BAKED guest mountpoint (the entrypoint's raw `mount(2)` never mkdirs a
/// dest). Every probe script error-chains its cwd setup (`|| exit N`): a
/// silently failed `cd` would otherwise run the probe on the guest rootfs and
/// false-pass it off-share. The case probe is RECORDED, never asserted — both
/// outcomes are valid S3 findings (`case-insensitive` fires the ladder's rung
/// 1 in the runner/record, and a hard assert here would abort the remaining
/// probes).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_hcs_share_semantics_matrix() {
    if !opt_in() {
        eprintln!(
            "skipping live_hcs_share_semantics_matrix: opt-in — set \
             PROXENOS_RUN_WINDOWS_HCS_TESTS=1."
        );
        return;
    }

    let share = TempDir::new().unwrap();
    // The npm probe package, installed BY PATH — network-free, the 9.5 idiom.
    let pkg = share.path().join("probe-pkg");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(
        pkg.join("package.json"),
        br#"{"name":"probe-tool","version":"1.0.0","bin":{"probe-tool":"cli.js"}}"#,
    )
    .unwrap();
    std::fs::write(
        pkg.join("cli.js"),
        b"#!/usr/bin/env node\nconsole.log('probe-tool ok');\n",
    )
    .unwrap();

    let harness = build_harness().await;
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let spec = spec_with_mounts(
        vec![
            Mount::Bind {
                host: share.path().to_path_buf(),
                guest: "/workspace".into(),
                readonly: false,
            },
            // The SAME host dir again (aname proxenos_mount_1): the second
            // attach, at the pre-baked /harness mountpoint.
            Mount::Bind {
                host: share.path().to_path_buf(),
                guest: "/harness".into(),
                readonly: false,
            },
            Mount::Tmpfs {
                guest: "/scratch".into(),
                size_bytes: 1 << 30,
            },
        ],
        Duration::from_secs(900),
        "m98-a3-matrix",
    );
    let sandbox = harness
        .backend
        .create(
            pass.clone(),
            spec,
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a UVM with a double-attached share + a tmpfs");
    wait_for_hvsock_handshake(&harness, sandbox.id).await;
    eprintln!("HCS-9P-A3: booted with /workspace + /harness (same host dir) + /scratch");

    let long = Duration::from_secs(300);

    // ---- 1. chmod +x round-trip (read via the SECOND attach) + execve -----
    let chmod = r#"
mkdir -p /workspace/bits || exit 20
cd /workspace/bits || exit 21
printf '#!/bin/sh\necho EXEC-OK\n' > tool.sh || exit 22
chmod +x tool.sh || exit 23
stat -c 'MODE1=%a' tool.sh
stat -c 'MODE2=%a' /harness/bits/tool.sh
/harness/bits/tool.sh
"#;
    let c = exec_sh(&harness, &pass, sandbox.id, chmod, long).await;
    eprintln!(
        "HCS-9P-A3 chmod probe output:\n{}\n--- stderr ---\n{}",
        out(&c),
        err(&c)
    );
    assert_eq!(c.exit_code, Some(0), "chmod probe rc; stderr={}", err(&c));
    let co = out(&c);
    let mode2 = co
        .lines()
        .find_map(|l| l.strip_prefix("MODE2="))
        .unwrap_or_else(|| panic!("no MODE2= in the chmod probe:\n{co}"))
        .trim();
    let owner_digit = mode2
        .chars()
        .next()
        .and_then(|ch| ch.to_digit(8))
        .unwrap_or(0);
    assert_eq!(
        owner_digit & 1,
        1,
        "the exec bit must round-trip through the second attach (MODE2={mode2})"
    );
    assert!(
        co.contains("EXEC-OK"),
        "execve via the second attach must run; out={co}"
    );
    eprintln!(
        "HCS-9P-A3-CHMOD: exec bit round-trips via second attach (mode {mode2}); exec -> EXEC-OK"
    );

    // ---- 2. symlink create / readlink / resolve + policy observations -----
    let symlink = r#"
cd /workspace/bits || exit 30
[ "$(pwd)" = /workspace/bits ] || exit 31
echo sym-target-content > f.txt && mv f.txt moved.txt || exit 32
ln -s moved.txt sym; echo LN_RC=$?
readlink sym
cat sym
ln -s /etc/hostname abs_sym 2>/dev/null; echo ABS_RC=$?
ln -s ../../../../etc/hostname esc_sym 2>/dev/null; echo ESC_RC=$?
"#;
    let s = exec_sh(&harness, &pass, sandbox.id, symlink, long).await;
    eprintln!(
        "HCS-9P-A3 symlink probe output:\n{}\n--- stderr ---\n{}",
        out(&s),
        err(&s)
    );
    let so = out(&s);
    let sfield = |k: &str| -> String {
        so.lines()
            .find_map(|l| l.strip_prefix(&format!("{k}=")).map(str::to_owned))
            .unwrap_or_else(|| panic!("no {k}= in the symlink probe:\n{so}"))
    };
    assert_eq!(
        sfield("LN_RC").trim(),
        "0",
        "a contained-relative symlink must create on the share"
    );
    assert!(
        so.lines().any(|l| l.trim() == "moved.txt"),
        "readlink must round-trip verbatim; out={so}"
    );
    assert!(
        so.contains("sym-target-content"),
        "the symlink must resolve (cat sym); out={so}"
    );
    eprintln!("HCS-9P-A3-SYMLINK: ln -s + readlink round-trip OK");
    // vp9fs's absolute/escaping-target policy is Microsoft's, not ours —
    // recorded, never asserted (contrast the FC p9 server's ADR-0027 policy).
    eprintln!(
        "HCS-9P-A3-SYMLINK-POLICY: abs_rc={} esc_rc={} (recorded)",
        sfield("ABS_RC").trim(),
        sfield("ESC_RC").trim()
    );
    // Host-side peek: how did the contained symlink materialize on NTFS?
    match std::fs::symlink_metadata(share.path().join("bits").join("sym")) {
        // With the user's rights it is the kind that WSL makes, which Windows does not
        // follow; before, a relative link was Windows' own.
        Ok(md) => eprintln!(
            "HCS-9P-A3-SYMLINK-HOST: sym on NTFS: is_symlink={} file_type={:?} \
             windows_reads_through_it={}",
            md.file_type().is_symlink(),
            md.file_type(),
            std::fs::read(share.path().join("bits").join("sym")).is_ok()
        ),
        Err(e) => eprintln!("HCS-9P-A3-SYMLINK-HOST: sym not observable host-side: {e}"),
    }

    // ---- 3. git clone + clean status (mode/symlink fidelity oracle) -------
    // Every step error-chains: without it a failed clone leaves cwd at the
    // seed repo (itself clean) and GIT-STATUS-CLEAN would false-pass. The
    // exit codes name the failing step in the transcript.
    let git = r#"
export HOME=/scratch/home TMPDIR=/scratch/tmp PATH=/usr/local/bin:/usr/bin:/bin
mkdir -p "$HOME" "$TMPDIR" || exit 40
mkdir -p /workspace/seed || exit 41
cd /workspace/seed || exit 42
git init -q . || exit 43
printf '#!/bin/sh\necho run\n' > run.sh && chmod +x run.sh || exit 44
echo plain > plain.txt || exit 45
ln -s plain.txt link.txt || exit 46
git add -A || exit 47
git -c user.email=m98@proxenos.invalid -c user.name=m98 commit -qm seed || exit 48
git clone -q --no-hardlinks /workspace/seed /workspace/clone || exit 49
cd /workspace/clone || exit 50
[ "$(pwd)" = /workspace/clone ] || exit 51
git status --porcelain > /scratch/status.txt || exit 52
if [ -s /scratch/status.txt ]; then echo GIT-STATUS-DIRTY; cat /scratch/status.txt; else echo GIT-STATUS-CLEAN; fi
git ls-files -s | sed 's/^/GIT-LS: /'
"#;
    let g = exec_sh(&harness, &pass, sandbox.id, git, long).await;
    eprintln!(
        "HCS-9P-A3 git probe output:\n{}\n--- stderr ---\n{}",
        out(&g),
        err(&g)
    );
    assert_eq!(g.exit_code, Some(0), "git probe rc; stderr={}", err(&g));
    assert!(
        out(&g).contains("GIT-STATUS-CLEAN"),
        "a fresh clone on the share must have a clean status (the seed carries a \
         100755 file AND a 120000 symlink, so any vp9fs mode/symlink mangling \
         shows as phantom diffs); out={}",
        out(&g)
    );
    eprintln!("HCS-9P-A3-GIT: clone + clean status OK");

    // ---- 4. npm install by path; `.bin` symlink executes ------------------
    // The cwd chain matters most here: a silently failed `cd` would install
    // onto the guest rootfs (a tmpfs, where everything works) and false-pass
    // the on-share claim.
    let npm = r#"
export HOME=/scratch/home TMPDIR=/scratch/tmp PATH=/usr/local/bin:/usr/bin:/bin
mkdir -p "$HOME" "$TMPDIR" || exit 60
mkdir -p /workspace/npmapp || exit 61
cd /workspace/npmapp || exit 62
[ "$(pwd)" = /workspace/npmapp ] || exit 63
echo '{"name":"a","version":"1.0.0"}' > package.json || exit 64
npm install --no-fund --no-audit /workspace/probe-pkg > /scratch/npm.log 2>&1
echo NPM_RC=$?
if [ -L node_modules/.bin/probe-tool ]; then echo "NPM-BIN: SYMLINK -> $(readlink node_modules/.bin/probe-tool)"
elif [ -f node_modules/.bin/probe-tool ]; then echo "NPM-BIN: REGULAR"
else echo "NPM-BIN: ABSENT"; tail -20 /scratch/npm.log; fi
node_modules/.bin/probe-tool
"#;
    let n = exec_sh(&harness, &pass, sandbox.id, npm, long).await;
    eprintln!(
        "HCS-9P-A3 npm probe output:\n{}\n--- stderr ---\n{}",
        out(&n),
        err(&n)
    );
    let no = out(&n);
    assert!(
        no.lines().any(|l| l.trim() == "NPM_RC=0"),
        "npm install on the share must succeed; out={no}"
    );
    assert!(
        no.contains("NPM-BIN: SYMLINK"),
        "node_modules/.bin must realize as a symlink (the A3 claim); out={no}"
    );
    assert!(
        no.contains("probe-tool ok"),
        ".bin/probe-tool must execute; out={no}"
    );
    eprintln!("HCS-9P-A3-NPM: install rc=0; .bin symlink executes OK");

    // ---- 5. the case probe (recorded, never asserted) ---------------------
    // The cwd chain keeps the verdict ON-SHARE: a failed cd would probe the
    // guest rootfs (case-sensitive tmpfs) and record a false decisive verdict.
    let case_probe = r#"
mkdir -p /workspace/caseprobe || exit 70
cd /workspace/caseprobe || exit 71
[ "$(pwd)" = /workspace/caseprobe ] || exit 72
touch a A
N=$(ls -1 | wc -l)
echo one > a
echo two > A
C=$(cat a)
if [ "$N" = 2 ] && [ "$C" = one ]; then V=case-sensitive; else V=case-insensitive; fi
echo "CASE files=$N content_a=$C verdict=$V"
"#;
    let k = exec_sh(&harness, &pass, sandbox.id, case_probe, long).await;
    eprintln!(
        "HCS-9P-A3 case probe output:\n{}\n--- stderr ---\n{}",
        out(&k),
        err(&k)
    );
    assert_eq!(
        k.exit_code,
        Some(0),
        "the case probe must RUN (its verdict is recorded, not asserted); stderr={}",
        err(&k)
    );
    let ko = out(&k);
    let case_line = ko
        .lines()
        .find(|l| l.starts_with("CASE "))
        .unwrap_or_else(|| panic!("no CASE line in the case probe:\n{ko}"));
    eprintln!(
        "HCS-9P-A3-CASE: {}",
        case_line.trim_start_matches("CASE ").trim()
    );

    harness
        .backend
        .destroy(pass, sandbox.id, "test cleanup".into())
        .await
        .expect("destroy");
}

/// Owed release-readiness/t6/03: inside a shared folder the guest has the rights of
/// the user who runs proxd, without admin rights, and no others. Four shares on one
/// port, the second read-only. In each, three places name one account that Windows
/// itself could serve files as, and not the user: LocalSystem, Administrators (this
/// process is one), the VMs' own accounts. The guest's root gets into none of them,
/// and works as usual beside them.
///
/// It has to fail for a share added without the user's token, and for one without
/// `PLAN9_FLAG_USE_SHARE_ROOT_IDENTITY`: the guest then reads the closed places.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_hcs_a_share_has_only_the_users_rights() {
    if !opt_in() {
        eprintln!(
            "skipping live_hcs_a_share_has_only_the_users_rights: opt-in — set \
             PROXENOS_RUN_WINDOWS_HCS_TESTS=1."
        );
        return;
    }

    const CLOSED: [(&str, &str); 3] = [
        ("in-system", "S-1-5-18"),
        ("in-admins", "S-1-5-32-544"),
        ("in-vms", "S-1-5-83-0"),
    ];
    // All are in the guest's image: its mounts never make a folder.
    const GUEST: [&str; 4] = ["/workspace", "/harness", "/mnt", "/srv"];
    const READ_ONLY: usize = 1;

    let me = proxenos_hcs::current_user_sid().expect("resolve current user SID");
    let everybody_here = CLOSED
        .iter()
        .map(|(_, sid)| *sid)
        .chain([me.as_str()])
        .map(|sid| format!("*{sid}:(OI)(CI)F"))
        .collect::<Vec<_>>();
    let shares = GUEST.map(|guest| {
        let share = TempDir::new().unwrap();
        only_for(share.path(), &everybody_here);
        std::fs::write(share.path().join("own.txt"), format!("own {guest}\n")).unwrap();
        for (place, sid) in CLOSED {
            let place = share.path().join(place);
            std::fs::create_dir(&place).unwrap();
            std::fs::write(place.join("old.txt"), "closed to the user\n").unwrap();
            // The file first: afterwards this process may not look into the folder.
            only_for(&place.join("old.txt"), &[format!("*{sid}:F")]);
            only_for(&place, &[format!("*{sid}:(OI)(CI)F")]);
        }
        share
    });

    let harness = build_harness().await;
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let mounts = GUEST.iter().zip(&shares).enumerate();
    let mounts = mounts.map(|(i, (guest, share))| Mount::Bind {
        host: share.path().to_path_buf(),
        guest: guest.into(),
        readonly: i == READ_ONLY,
    });
    let spec = spec_with_mounts(
        mounts.collect(),
        Duration::from_secs(300),
        "t603-users-rights",
    );
    let sandbox = harness
        .backend
        .create(
            pass.clone(),
            spec,
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a UVM with four shares");
    wait_for_hvsock_handshake(&harness, sandbox.id).await;

    let script = r#"
probe() { what=$1; shift; said=$(sh -c "$1" 2>&1); echo "PROBE $what rc=$? $(echo $said)"; }
for d in /workspace /harness /mnt /srv; do
  probe "$d own read" "cat $d/own.txt"
  probe "$d own new" "echo guest > $d/new.txt"
  for p in in-system in-admins in-vms; do
    probe "$d $p list" "ls $d/$p"
    probe "$d $p read" "cat $d/$p/old.txt"
    probe "$d $p overwrite" "echo guest > $d/$p/old.txt"
    probe "$d $p new" "echo guest > $d/$p/new.txt"
  done
done
"#;
    let r = exec_sh(&harness, &pass, sandbox.id, script, Duration::from_secs(60)).await;
    let o = out(&r);
    eprintln!(
        "HCS-9P-T603 probe output:\n{o}\n--- stderr ---\n{}",
        err(&r)
    );
    // Before the asserts, so that a failure leaves no VM behind.
    harness
        .backend
        .destroy(pass, sandbox.id, "test cleanup".into())
        .await
        .expect("destroy");
    // Back to the lists from their parent, to look in and to clean up. The folder first:
    // icacls finds a file by listing the folder that holds it.
    for (share, (place, _)) in shares.iter().flat_map(|share| CLOSED.map(|c| (share, c))) {
        let place = share.path().join(place);
        for path in [place.join("old.txt"), place].iter().rev() {
            let output = std::process::Command::new("icacls")
                .arg(path)
                .arg("/reset")
                .output()
                .expect("spawn icacls");
            assert!(output.status.success(), "INSTRUMENT: icacls {output:?}");
        }
    }

    let said = |what: &str| -> &str {
        o.lines()
            .find_map(|l| {
                l.strip_prefix("PROBE ")?
                    .strip_prefix(what)?
                    .strip_prefix(" rc=")
            })
            .unwrap_or_else(|| panic!("no probe of {what:?} in the output:\n{o}"))
    };
    for (i, (guest, share)) in GUEST.iter().zip(&shares).enumerate() {
        assert_eq!(said(&format!("{guest} own read")), format!("0 own {guest}"));
        let new = said(&format!("{guest} own new"));
        assert_eq!(new.starts_with("0 "), i != READ_ONLY, "{guest}: {new}");
        assert_eq!(share.path().join("new.txt").exists(), i != READ_ONLY);
        for (place, _) in CLOSED {
            for act in ["list", "read", "overwrite", "new"] {
                let what = format!("{guest} {place} {act}");
                let answer = said(&what);
                // Not any failure will do: with the share gone, all would fail too.
                assert!(
                    !answer.starts_with("0 ") && answer.contains("Permission denied"),
                    "{what}: {answer}"
                );
            }
            let place = share.path().join(place);
            let old = std::fs::read_to_string(place.join("old.txt")).unwrap();
            assert_eq!(old, "closed to the user\n", "{}", place.display());
            assert!(!place.join("new.txt").exists(), "{}", place.display());
        }
    }
    eprintln!("HCS-9P-T603: four shares, only the user's rights inside each OK");
}

/// Owed release-readiness/t6/03: a folder that the user may not open without admin
/// rights fails the create with a reason they can act on, although this process, being
/// elevated, may open it. The UVM is made and never started.
///
/// It has to fail without the helper's own opening of the folder: the create succeeds.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_hcs_a_folder_closed_to_the_user_fails_the_create() {
    if !opt_in() {
        eprintln!(
            "skipping live_hcs_a_folder_closed_to_the_user_fails_the_create: opt-in — set \
             PROXENOS_RUN_WINDOWS_HCS_TESTS=1."
        );
        return;
    }

    let closed = TempDir::new().unwrap();
    only_for(
        closed.path(),
        &["S-1-5-18", "S-1-5-32-544", "S-1-5-83-0"].map(|sid| format!("*{sid}:(OI)(CI)F")),
    );
    std::fs::read_dir(closed.path()).expect("INSTRUMENT: this process may open it");

    let harness = build_harness().await;
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let spec = spec_with_mounts(
        vec![Mount::Bind {
            host: closed.path().to_path_buf(),
            guest: "/workspace".into(),
            readonly: false,
        }],
        Duration::from_secs(300),
        "t603-closed-folder",
    );
    let created = harness
        .backend
        .create(
            pass.clone(),
            spec,
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await;
    let error = match created {
        Err(e) => e.to_string(),
        Ok(sandbox) => {
            // Before the panic, so that a failure leaves no VM behind.
            let ended = harness
                .backend
                .destroy(pass, sandbox.id, "test cleanup".into());
            ended.await.expect("destroy");
            panic!("a sandbox got a folder that its user may not open");
        }
    };
    eprintln!("HCS-9P-T603: the create failed: {error}");
    let wanted = format!(
        "cannot share {} with the sandbox: your Windows account may not open it",
        closed.path().display()
    );
    assert!(error.ends_with(&wanted), "{error}");
}

// ---------------------------------------------------------------------------
// byzantion/9.9 — the VHDX rootdisk boot (A4).
//
// Boot a real HCS UVM from the read-only ext4-in-VHDX rootdisk (SCSI -> /dev/sda,
// `root=/dev/sda ro`, initrd-less) and assert the read-only-root posture + the
// memory dividend. Driven on Mjolnir by tools/m99/run-mjolnir.sh (env-pointed at
// PROXENOS_WINDOWS_GUEST_ROOTDISK), which greps the HCS-A4-* markers into
// results/M9.9.jsonl; runnable standalone under the same env gate. The VHDX
// rootdisk is the sole boot medium (the fat-initramfs arm was retired at
// byzantion/9.10).
// ---------------------------------------------------------------------------

/// byzantion/9.9 **A4** — boot from the read-only VHDX rootdisk (no initramfs):
/// the root is `/dev/sda` ext4 mounted read-only, a write to `/` fails, a tmpfs
/// `/scratch` is writable, and the guest booted at 1 GiB — the memory dividend
/// over the fat initramfs's 2 GiB floor (byzantion/9.8).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_hcs_vhdx_rootdisk_boot() {
    if !opt_in() {
        eprintln!(
            "skipping live_hcs_vhdx_rootdisk_boot: opt-in — set \
             PROXENOS_RUN_WINDOWS_HCS_TESTS=1 (boots a real HCS UVM from a VHDX \
             rootdisk; needs an elevated token + PROXENOS_WINDOWS_GUEST_KERNEL + \
             PROXENOS_WINDOWS_GUEST_ROOTDISK)."
        );
        return;
    }
    // The VHDX rootdisk must be staged (build_harness also requires it) — this
    // test asserts the VHDX-specific read-only-root posture.
    assert!(
        std::env::var_os("PROXENOS_WINDOWS_GUEST_ROOTDISK").is_some(),
        "live_hcs_vhdx_rootdisk_boot needs PROXENOS_WINDOWS_GUEST_ROOTDISK (the \
         VHDX arm); set it to the staged rootdisk.vhdx path."
    );

    let harness = build_harness().await;
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;

    // A tmpfs /scratch supplies the one writable mount the read-only root lacks.
    // Memory stays at minimal_spec's 1 GiB (the VHDX is demand-paged, not the fat
    // initramfs's RAM-resident unpack) — the recorded memory dividend.
    let spec = spec_with_mounts(
        vec![Mount::Tmpfs {
            guest: "/scratch".into(),
            size_bytes: 1 << 30,
        }],
        Duration::from_secs(300),
        "m99-a4-vhdx",
    );

    let sandbox = harness
        .backend
        .create(
            pass.clone(),
            spec,
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create should boot the UVM from the VHDX rootdisk");
    assert_eq!(sandbox.kind, SandboxKind::NativeWindowsVm);
    wait_for_hvsock_handshake(&harness, sandbox.id).await;
    eprintln!("HCS-A4-MEM-1G: booted from VHDX at 1024 MiB (hv_sock handshake OK)");

    // ---- 1. the root is /dev/sda ext4, mounted read-only ----
    let m = exec_sh(
        &harness,
        &pass,
        sandbox.id,
        "mount; echo '--- /proc/mounts ---'; cat /proc/mounts",
        Duration::from_secs(30),
    )
    .await;
    let mo = out(&m);
    eprintln!("HCS-A4 mount table:\n{mo}\n--- stderr ---\n{}", err(&m));
    // `/dev/sda on / type ext4 (ro,...)` from `mount`, or `/dev/sda / ext4 ro,...`
    // from /proc/mounts — accept either source's form.
    let root_ro = mo.lines().any(|l| {
        (l.contains("/dev/sda on / type ext4") && l.contains("(ro"))
            || l.starts_with("/dev/sda / ext4 ro")
    });
    assert!(
        root_ro,
        "root must be /dev/sda ext4 read-only; mount table:\n{mo}"
    );
    eprintln!("HCS-A4-ROOTFS-RO: /dev/sda on / type ext4 (ro) OK");

    // ---- 2. a write to the read-only root fails (EROFS) ----
    let w = exec_sh(
        &harness,
        &pass,
        sandbox.id,
        "touch /a4-root-write 2>&1; echo RC=$?",
        Duration::from_secs(30),
    )
    .await;
    let wo = out(&w);
    eprintln!("HCS-A4 root-write probe:\n{wo}");
    let denied = wo
        .lines()
        .any(|l| l.starts_with("RC=") && l.trim() != "RC=0");
    assert!(
        denied,
        "a write to the read-only root must fail; out:\n{wo}"
    );
    eprintln!("HCS-A4-ROOT-WRITE-DENIED: write to / refused (EROFS) OK");

    // ---- 3. the tmpfs /scratch is writable ----
    let s = exec_sh(
        &harness,
        &pass,
        sandbox.id,
        "echo a4 > /scratch/probe && cat /scratch/probe && echo SCRATCH-RC=$?",
        Duration::from_secs(30),
    )
    .await;
    let so = out(&s);
    eprintln!("HCS-A4 scratch probe:\n{so}\n--- stderr ---\n{}", err(&s));
    assert_eq!(s.exit_code, Some(0), "scratch write rc; stderr={}", err(&s));
    assert!(
        so.contains("a4"),
        "scratch must round-trip a write; out:\n{so}"
    );
    eprintln!("HCS-A4-SCRATCH-WRITABLE: /scratch tmpfs write OK");

    // ---- 4. clean console: the boot reached a working userland ----
    // A kernel panic / oops would have aborted the hv_sock handshake (asserted
    // above) or the execs; reaching here with all three probes green is the
    // clean-boot signal. The COM0 console lines are captured in the transcript
    // (target proxenos::guest_console) for an eyeball / the runner's panic grep.
    eprintln!("HCS-A4-CONSOLE-CLEAN: no panic/oops — reached a working userland");

    harness
        .backend
        .destroy(pass, sandbox.id, "a4 cleanup".into())
        .await
        .expect("destroy the VHDX-booted UVM");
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

/// owed/release-readiness/t7/05: the per-exec wall clock on a REAL HCS UVM
/// (the shared arm, `exec_wall_clock`). Opt-in: PROXENOS_RUN_WINDOWS_HCS_TESTS=1
/// and a guest image built with the per-exec-signal entrypoint.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_hcs_per_exec_wall_clock() {
    if !opt_in() {
        eprintln!(
            "skipping live_hcs_per_exec_wall_clock: opt-in — set \
             PROXENOS_RUN_WINDOWS_HCS_TESTS=1."
        );
        return;
    }
    let harness = build_harness().await;
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let mut spec = minimal_spec();
    spec.limits.wall_time = Duration::from_secs(120);
    let sandbox = harness
        .backend
        .create(
            pass.clone(),
            spec,
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a UVM");
    wait_for_hvsock_handshake(&harness, sandbox.id).await;
    let id = sandbox.id;
    let harness_ref = &harness;
    crate::exec_wall_clock::assert_per_exec_wall_clock(
        "HCS",
        &harness.audit,
        id,
        &|argv: &'static [&'static str], wall: Duration| {
            let pass = pass.clone();
            Box::pin(async move {
                let fut = harness_ref.backend.exec_in(
                    pass,
                    id,
                    ExecCommand {
                        argv: argv.iter().map(|a| a.to_string()).collect(),
                        env: vec![],
                        cwd: None,
                        stdin: None,
                        capture_stdout: true,
                        capture_stderr: true,
                        wall_time: wall,
                    },
                );
                crate::exec_wall_clock::capped(argv, wall, fut).await
            })
        },
        &|| {
            let pass = pass.clone();
            Box::pin(async move {
                harness_ref
                    .backend
                    .signal(pass, id, proxenos_sandbox::Signal::Kill)
                    .await
                    .map_err(|e| format!("signal: {e:?}"))
            })
        },
    )
    .await;
    harness
        .backend
        .destroy(pass, id, "test done".into())
        .await
        .expect("destroy");
}

/// owed/release-readiness/t13/03: a caller's stop on a REAL HCS UVM (the
/// shared arm, `exec_stop`). Opt-in: PROXENOS_RUN_WINDOWS_HCS_TESTS=1 and a
/// guest image built with the per-exec-signal entrypoint.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_hcs_exec_caller_stop() {
    if !opt_in() {
        eprintln!(
            "skipping live_hcs_exec_caller_stop: opt-in — set \
             PROXENOS_RUN_WINDOWS_HCS_TESTS=1."
        );
        return;
    }
    let harness = build_harness().await;
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let mut spec = minimal_spec();
    spec.limits.wall_time = Duration::from_secs(120);
    let sandbox = harness
        .backend
        .create(
            pass.clone(),
            spec,
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a UVM");
    wait_for_hvsock_handshake(&harness, sandbox.id).await;
    let id = sandbox.id;
    let harness_ref = &harness;
    crate::exec_stop::assert_exec_stop(
        "HCS",
        &harness.audit,
        id,
        &|argv: &'static [&'static str], stop: proxenos_sandbox::ExecStop| {
            let pass = pass.clone();
            Box::pin(async move {
                let fut = harness_ref.backend.exec_in_until(
                    pass,
                    id,
                    ExecCommand {
                        argv: argv.iter().map(|a| a.to_string()).collect(),
                        env: vec![],
                        cwd: None,
                        stdin: None,
                        capture_stdout: true,
                        capture_stderr: true,
                        wall_time: Duration::ZERO,
                    },
                    stop,
                );
                crate::exec_stop::capped(argv, fut).await
            })
        },
    )
    .await;
    harness
        .backend
        .destroy(pass, id, "test done".into())
        .await
        .expect("destroy");
}

/// The one destination
/// [`live_hcs_a_refused_connect_names_its_reason_with_no_pointer_and_no_file`]'s
/// policy admits; its probe names a host outside it.
fn loopback_only_policy() -> NetworkPolicy {
    NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("127.0.0.1").unwrap(),
                vec![443],
                vec![Protocol::Https],
            )
            .unwrap(),
        ],
        false,
        false,
        None,
    )
    .unwrap()
}

/// future/0214, the HCS half, LIVE: this tier's guest has no writable
/// `/run/proxenos`, so the backend registers an UNDELIVERABLE egress notice
/// (the operator's ruling rr-refusal-legibility-12 (B): "phrase present, no
/// pointer"). A CONNECT the sandbox's policy refuses must therefore answer
/// with a status line that names its reason —
/// `HTTP/1.1 403 Forbidden (proxenos: destination_not_in_policy)` — and
/// carries NO `; why: …` pointer, and the guest must hold no
/// `/run/proxenos/egress-refusal` file (the pointer's honesty check: a line
/// that pointed at a file nobody writes would be a lie).
///
/// The host is a syntactically valid name outside the policy, so the proxy
/// refuses it on POLICY (step 5), never on DNS. The guest's curl reaches the
/// proxy through the injected `HTTPS_PROXY`, the in-guest relay and the
/// per-UVM egress HvSocket port; `curl -v` prints the proxy's CONNECT
/// response line on stderr, which is what this reads.
///
/// Opt-in like the rest of the file: PROXENOS_RUN_WINDOWS_HCS_TESTS=1 (an
/// elevated token), the staged PROXENOS_WINDOWS_GUEST_KERNEL/_ROOTDISK (a
/// missing var panics), and a guest image built from THIS tree (curl in the
/// rootfs, `assets/windows-guest/Containerfile`). Serial via the
/// `serial-sandboxes` nextest group (`.config/nextest.toml`).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_hcs_a_refused_connect_names_its_reason_with_no_pointer_and_no_file() {
    if !opt_in() {
        eprintln!(
            "skipping live_hcs_a_refused_connect_names_its_reason_with_no_pointer_and_no_file: \
             opt-in — set PROXENOS_RUN_WINDOWS_HCS_TESTS=1."
        );
        return;
    }
    let harness = build_egress_harness().await;
    assert!(harness.egress.is_some(), "the egress harness wires a proxy");
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let np_cap = harness
        .capabilities
        .issue(
            CapabilityGrant::NetworkPolicy(loopback_only_policy()),
            CapabilityBinding::Session(session),
            user,
            session,
            Some(time::OffsetDateTime::now_utc() + time::Duration::hours(1)),
            "test.network_policy".into(),
        )
        .await
        .unwrap();
    let mut spec = minimal_spec();
    spec.networking = NetworkingMode::DnsAllowList(loopback_only_policy());
    spec.name_hint = "hcs-egress-refusal".into();
    let sandbox = harness
        .backend
        .create(
            pass.clone(),
            spec,
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap.id),
                ssh_dial: None,
            },
        )
        .await
        .expect("create a UVM with a DnsAllowList policy");
    let id = sandbox.id;
    wait_for_hvsock_handshake(&harness, id).await;

    let curl = exec_sh(
        &harness,
        &pass,
        id,
        "curl -sv --max-time 20 -o /dev/null https://not-in-policy.example/",
        Duration::from_secs(30),
    )
    .await;
    let curl_stderr = err(&curl);
    eprintln!(
        "egress refusal (HCS): curl → exit {:?}, stderr {curl_stderr:?}",
        curl.exit_code
    );
    assert!(
        curl_stderr.contains("HTTP/1.1 403 Forbidden (proxenos: destination_not_in_policy)"),
        "the refusal's status line names its reason, got {curl_stderr:?}"
    );
    assert!(
        !curl_stderr.contains("why:"),
        "an undeliverable notice must not be pointed at, got {curl_stderr:?}"
    );

    let path = format!(
        "/run/proxenos/{}",
        proxenos_sandbox::egress::EGRESS_REFUSAL_FILENAME
    );
    let probe = exec_sh(
        &harness,
        &pass,
        id,
        &format!("test -e {path}; echo $?"),
        Duration::from_secs(15),
    )
    .await;
    assert_eq!(
        out(&probe).trim(),
        "1",
        "{path} must not exist on HCS (no notice is delivered), probe stderr {:?}",
        err(&probe)
    );

    harness
        .backend
        .destroy(pass, id, "test done".into())
        .await
        .expect("destroy");
}
