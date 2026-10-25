// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for the macOS AVF sandbox backend
//! ([`NativeMacOsVmBackend`]).
//!
//! These tests drive the backend end-to-end: real `Store`, real
//! `AuditLog`, real `IdentityStore`, real `CapabilityEngineImpl`,
//! real `BrokerImpl` (memory backend), and a real AVF VM booted
//! from the embedded macOS guest image (4.5e).
//!
//! ## Gates
//!
//! Each test self-skips on either of two conditions:
//!
//! 1. **Entitlement missing.** The standard `cargo test` test
//!    binary is unsigned, so AVF refuses every `validate()` /
//!    `start()` call with the
//!    `com.apple.security.virtualization`-entitlement error. The
//!    test detects this error string and prints a skip notice.
//!    Codesign the test binary (same recipe as
//!    `scripts/codesign-daemon-macos.sh`) to exercise the
//!    happy path.
//!
//! 2. **Embedded image empty.** If the daemon's embedded macOS
//!    guest image is `&[]` (placeholder from a build host without
//!    Colima/Docker Desktop, or a `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE`
//!    pointing at an empty file), `unpack_if_needed` returns
//!    `NotApplicable` and the test self-skips.

#![cfg(target_os = "macos")]

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant, CheckContext,
};
use proxenos_credentials::BrokerImpl;
use proxenos_credentials::backend::MemoryBackend;
use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
use proxenos_sandbox::SandboxStore;
use proxenos_sandbox::agent::{AgentChannelHandle, AgentConnectionSink, AgentScope};
use proxenos_sandbox::attribution::Attribution;
use proxenos_sandbox::backend::NativeMacOsVmBackend;
use proxenos_sandbox::backend::native_macos_vm::NativeMacOsVmBackendDeps;
use proxenos_sandbox::error::SandboxError;
use proxenos_sandbox::spec::{
    Mount, NetworkingMode, ResourceLimits, SandboxKindRequest, SandboxSpec, WasiFeatures,
};
use proxenos_store::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

#[allow(dead_code)] // Some fields aren't used by every test in this file.
struct Harness {
    _tmp: TempDir,
    state_dir: PathBuf,
    audit: Arc<dyn AuditLog>,
    identity: Arc<dyn IdentityStore>,
    capabilities: Arc<dyn CapabilityEngine>,
    broker: Arc<proxenos_credentials::BrokerImpl>,
    backend: Arc<NativeMacOsVmBackend>,
    sandbox_store: Arc<SandboxStore>,
}

async fn build_harness(agent: Option<Arc<dyn AgentConnectionSink>>) -> Option<Harness> {
    // Initialize tracing once per test process so the backend's
    // guest-console drainer thread's `tracing::info!` events
    // surface in `cargo test --nocapture` output. Idempotent —
    // `try_init` no-ops if a subscriber is already installed
    // (e.g., from another test in the same binary).
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_test_writer()
        .try_init();

    let tmp = TempDir::new().unwrap();
    let state_dir = tmp.path().to_path_buf();

    // Materialize the embedded macOS guest image into the
    // temp state_dir. If the embedded archive is empty (build
    // host without Colima/Docker Desktop, or
    // `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` pointed at /dev/null),
    // unpack returns `NotApplicable` and we self-skip.
    let unpack = proxenos_sandbox::macos_guest_image::unpack_if_needed(&state_dir)
        .expect("unpack macOS guest image into test state_dir");
    if matches!(unpack, proxenos_sandbox::UnpackOutcome::NotApplicable) {
        return None;
    }
    let paths = proxenos_sandbox::macos_guest_image::guest_image_paths(&state_dir);
    let (kernel, initrd, rootdisk) = (paths.kernel, paths.initrd, paths.rootdisk);

    let store = Store::open(&state_dir).await.unwrap();
    let pool = store.pool().clone();

    let audit_log = SqliteAuditLog::open(pool.clone()).await.unwrap();
    let audit: Arc<dyn AuditLog> = Arc::new(audit_log);
    let identity_impl = SqliteIdentityStore::new(pool.clone(), audit.clone());
    let identity: Arc<dyn IdentityStore> = Arc::new(identity_impl);

    let engine = CapabilityEngineImpl::new(pool.clone(), audit.clone());
    let capabilities: Arc<dyn CapabilityEngine> = Arc::new(engine);

    let memory_backend = Box::new(MemoryBackend::new());
    let broker_impl = BrokerImpl::new(
        pool.clone(),
        memory_backend,
        capabilities.clone(),
        audit.clone(),
    );
    let broker = Arc::new(broker_impl);

    let sandbox_store = Arc::new(SandboxStore::new(pool));
    let attribution = Arc::new(Attribution::new());
    let backend = Arc::new(NativeMacOsVmBackend::new(NativeMacOsVmBackendDeps {
        state_dir: state_dir.clone(),
        store: sandbox_store.clone(),
        audit: audit.clone(),
        attribution,
        broker: broker.clone(),
        guest_kernel: kernel,
        guest_initrd: initrd,
        guest_rootdisk: rootdisk,
        egress: None,
        inference: None,
        agent,
        operator_known_hosts: Vec::new(),
        seat_pins: None,
    }));

    Some(Harness {
        _tmp: tmp,
        state_dir,
        audit,
        identity,
        capabilities,
        broker,
        backend,
        sandbox_store,
    })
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
            uid_or_sid: rustix::process::getuid().as_raw().to_string(),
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
                name: "native-macos-vm-test".into(),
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
        kind_requested: SandboxKindRequest::Native,
        limits: ResourceLimits {
            memory_bytes: 512 * 1024 * 1024,
            cpu_millicores: 1000,
            pids_max: None,
            wall_time: Duration::from_secs(60),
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
        name_hint: "macos-vm-roundtrip".into(),
    }
}

/// Full create → handshake → destroy round trip against a real
/// AVF VM booted from the embedded macOS guest image. Self-skips
/// if (a) the embedded image is empty or (b) the test binary
/// lacks the `com.apple.security.virtualization` entitlement.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_create_destroy_round_trip() {
    // Opt-in: this boots a real AVF VM (slow, and contends with the daemon's live
    // VM suite when both run). The default `nextest`/`gate.sh` run skips it for a
    // fast inner loop; set PROXENOS_LIVE_AVF_TESTS=1 to run it (final validation, or
    // when touching sandbox/AVF paths).
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        // Routed through the parity reporter: this test carries the AVF tier's
        // M6 parity arm (PROXENOS_REQUIRE_LIFECYCLE_PARITY makes a skip fatal).
        crate::lifecycle_parity::parity_skip(
            "native_macos_vm",
            "opt-in — set PROXENOS_LIVE_AVF_TESTS=1 to run (boots a real AVF VM)",
        );
        return;
    }
    let Some(harness) = build_harness(None).await else {
        crate::lifecycle_parity::parity_skip(
            "native_macos_vm",
            "embedded macOS guest image is empty. Build with a working Colima/Docker \
             Desktop and a non-empty PROXENOS_PREBUILT_MACOS_GUEST_IMAGE — or omit the \
             env var entirely — to materialize the image",
        );
        return;
    };
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    // M6 acceptance: capture BEFORE create so the accept loops this sandbox
    // spawns are outside the baseline.
    let baseline = crate::lifecycle_parity::TaskBaseline::capture().await;
    let spec = minimal_spec();

    let sandbox = match harness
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
    {
        Ok(s) => s,
        Err(SandboxError::Backend(msg)) if msg.contains("com.apple.security.virtualization") => {
            crate::lifecycle_parity::parity_skip(
                "native_macos_vm",
                "test binary lacks the com.apple.security.virtualization entitlement. \
                 Codesign the test binary (see scripts/codesign-daemon-macos.sh for the \
                 recipe — the same flags apply) to run this test",
            );
            return;
        }
        Err(e) => panic!("create failed unexpectedly: {e}"),
    };

    // Sandbox properties.
    assert_eq!(sandbox.kind, proxenos_sandbox::SandboxKind::NativeMacOsVm);
    assert!(sandbox.name.starts_with("macos-vm-roundtrip-"));

    // PRD § 4.5 acceptance: "reachable from the daemon within
    // 3 seconds of `create` returning". Poll the live-control-
    // channel map; success means the guest entrypoint completed
    // its vsock handshake.
    let handshake_deadline = std::time::Instant::now() + Duration::from_secs(3);
    let mut reached = false;
    while std::time::Instant::now() < handshake_deadline {
        if harness.backend.has_live_control_channel(sandbox.id).await {
            reached = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        reached,
        "guest entrypoint did not complete vsock handshake within 3s of create() \
         returning (sandbox_id={}). Likely causes: kernel/initrd missing virtio \
         modules, /sbin/proxenos-agent-entrypoint failed to exec, or the cmdline \
         tokens (proxenos.transport=vsock + identity) weren't parsed.",
        sandbox.id
    );

    // Tear down. destroy() is idempotent so a second call returns
    // Ok(()) — verify both calls succeed.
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
    // future/0088: the row closes only on the observed stop — AVF's
    // `stop()` returned Ok before anything was claimed — so the reason
    // is the kill, and the idempotent second call changed nothing.
    let row = harness
        .sandbox_store
        .get_sandbox(sandbox.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        row.sandbox.termination_reason,
        Some(proxenos_sandbox::TerminationReason::Killed { signal: 9 }),
        "a confirmed destroy records the observed kill"
    );

    // M6 acceptance (repo-correctness hardening): the cross-backend parity
    // clause. Post-destroy the backend must hold NOTHING for the sandbox.
    crate::lifecycle_parity::assert_torn_down(&*harness.backend, sandbox.id).await;
    baseline.assert_returned("native_macos_vm").await;
}

/// An idle listener must release the same cancellation guard as a busy one.
/// Keeping only the token lets this test observe the real listener's lifetime
/// without accidentally retaining an AgentChannelHandle itself.
struct RecordingAgentSink {
    stop: tokio_util::sync::CancellationToken,
    opened: std::sync::atomic::AtomicBool,
}

impl AgentConnectionSink for RecordingAgentSink {
    fn available(&self, _forward_target: Option<&str>) -> bool {
        true
    }

    fn open(&self, _: AgentScope, _: proxenos_sandbox::agent::RefusalNotice) -> AgentChannelHandle {
        self.opened
            .store(true, std::sync::atomic::Ordering::Release);
        let (sender, _receiver) = tokio::sync::mpsc::channel(1);
        AgentChannelHandle::new(sender, self.stop.clone())
    }

    /// This fixture watches the listener's LIFETIME, which is the same on
    /// both doors; it never drives a forwarding mount.
    fn open_forward(
        &self,
        scope: AgentScope,
        _forward: proxenos_sandbox::agent::AgentForwardScope,
    ) -> AgentChannelHandle {
        self.open(scope, proxenos_sandbox::agent::RefusalNotice::slot().0)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_wall_clock_exit_cancels_agent_listener() {
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "live AVF tests are opt-in");
        return;
    }
    let sink = Arc::new(RecordingAgentSink {
        stop: tokio_util::sync::CancellationToken::new(),
        opened: std::sync::atomic::AtomicBool::new(false),
    });
    let Some(harness) = build_harness(Some(sink.clone())).await else {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "embedded guest image is empty");
        return;
    };
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let mut spec = minimal_spec();
    spec.limits.wall_time = Duration::from_secs(5);
    spec.mounts.push(Mount::AgentSocket {
        capability_id: Some(proxenos_types::CapabilityId(uuid::Uuid::new_v4())),
        forward_target_device_uuid: None,
        forward_capability_id: None,
    });
    let baseline = crate::lifecycle_parity::TaskBaseline::capture().await;
    let sandbox = match harness
        .backend
        .create(
            pass,
            spec,
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
    {
        Ok(sandbox) => sandbox,
        Err(SandboxError::Backend(message))
            if message.contains("com.apple.security.virtualization") =>
        {
            crate::lifecycle_parity::parity_skip(
                "native_macos_vm",
                "test binary lacks virtualization entitlement",
            );
            return;
        }
        Err(error) => panic!("create failed: {error}"),
    };
    assert!(sink.opened.load(std::sync::atomic::Ordering::Acquire));
    assert!(
        !sink.stop.is_cancelled(),
        "the live listener owns the agent channel"
    );
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let row = harness
                .sandbox_store
                .get_sandbox(sandbox.id)
                .await
                .unwrap()
                .unwrap();
            if row.sandbox.terminated_at.is_some() {
                assert_eq!(
                    row.sandbox.termination_reason,
                    Some(proxenos_sandbox::TerminationReason::WallClockExceeded)
                );
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("supervisor records wall-clock termination");
    tokio::time::timeout(Duration::from_secs(5), sink.stop.cancelled())
        .await
        .expect("supervisor must cancel the idle agent listener and its accepted connections");
    crate::lifecycle_parity::assert_torn_down(&*harness.backend, sandbox.id).await;
    baseline.assert_returned("native_macos_vm supervisor").await;
}

/// owed/release-readiness/t7/05: the per-exec wall clock on a REAL AVF VM
/// (the shared arm, `exec_wall_clock`). Opt-in: PROXENOS_LIVE_AVF_TESTS=1, a
/// guest image built with the per-exec-signal entrypoint, and an entitled
/// test binary.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_per_exec_wall_clock() {
    use proxenos_sandbox::ExecCommand;
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "live AVF tests are opt-in");
        return;
    }
    let Some(harness) = build_harness(None).await else {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "embedded guest image is empty");
        return;
    };
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let mut spec = minimal_spec();
    spec.limits.wall_time = Duration::from_secs(120);
    let sandbox = match harness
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
    {
        Ok(sandbox) => sandbox,
        Err(SandboxError::Backend(message))
            if message.contains("com.apple.security.virtualization") =>
        {
            crate::lifecycle_parity::parity_skip(
                "native_macos_vm",
                "test binary lacks virtualization entitlement",
            );
            return;
        }
        Err(error) => panic!("create failed: {error}"),
    };
    let id = sandbox.id;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !harness.backend.has_live_control_channel(id).await {
        assert!(
            std::time::Instant::now() < deadline,
            "no vsock handshake within 15s"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let harness_ref = &harness;
    crate::exec_wall_clock::assert_per_exec_wall_clock(
        "AVF",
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

/// owed/release-readiness/t13/03: a caller's stop on a REAL AVF VM (the
/// shared arm, `exec_stop`). Opt-in: PROXENOS_LIVE_AVF_TESTS=1, a guest
/// image built with the per-exec-signal entrypoint, and an entitled test
/// binary.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_exec_caller_stop() {
    use proxenos_sandbox::ExecCommand;
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "live AVF tests are opt-in");
        return;
    }
    let Some(harness) = build_harness(None).await else {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "embedded guest image is empty");
        return;
    };
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let mut spec = minimal_spec();
    spec.limits.wall_time = Duration::from_secs(120);
    let sandbox = match harness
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
    {
        Ok(sandbox) => sandbox,
        Err(SandboxError::Backend(message))
            if message.contains("com.apple.security.virtualization") =>
        {
            crate::lifecycle_parity::parity_skip(
                "native_macos_vm",
                "test binary lacks virtualization entitlement",
            );
            return;
        }
        Err(error) => panic!("create failed: {error}"),
    };
    let id = sandbox.id;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !harness.backend.has_live_control_channel(id).await {
        assert!(
            std::time::Instant::now() < deadline,
            "no vsock handshake within 15s"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let harness_ref = &harness;
    crate::exec_stop::assert_exec_stop(
        "AVF",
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
