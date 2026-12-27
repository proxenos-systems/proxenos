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
    AllowedDestination, CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
    CheckContext, DnsHostPattern, NetworkPolicy, Protocol,
};
use proxenos_credentials::BrokerImpl;
use proxenos_credentials::backend::MemoryBackend;
use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
use proxenos_sandbox::SandboxStore;
use proxenos_sandbox::agent::{AgentChannelHandle, AgentConnectionSink, AgentScope};
use proxenos_sandbox::attribution::Attribution;
use proxenos_sandbox::backend::NativeMacOsVmBackend;
use proxenos_sandbox::backend::native_macos_vm::NativeMacOsVmBackendDeps;
use proxenos_sandbox::egress::EgressProxy;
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
    /// `None` when the caller owns the state dir (the D9 child below).
    _tmp: Option<TempDir>,
    state_dir: PathBuf,
    audit: Arc<dyn AuditLog>,
    identity: Arc<dyn IdentityStore>,
    capabilities: Arc<dyn CapabilityEngine>,
    broker: Arc<proxenos_credentials::BrokerImpl>,
    backend: Arc<NativeMacOsVmBackend>,
    sandbox_store: Arc<SandboxStore>,
    egress: Option<Arc<EgressProxy>>,
}

async fn build_harness(agent: Option<Arc<dyn AgentConnectionSink>>) -> Option<Harness> {
    build_harness_in(None, agent).await
}

/// [`build_harness`] over `state_dir` when given (the caller cleans it up),
/// else over a fresh temporary directory.
async fn build_harness_in(
    state_dir: Option<PathBuf>,
    agent: Option<Arc<dyn AgentConnectionSink>>,
) -> Option<Harness> {
    build_harness_with(state_dir, agent, false).await
}

/// [`build_harness`] with a live [`EgressProxy`] wired, so a `DnsAllowList`
/// sandbox's guest CONNECTs reach a real proxy over the per-VM egress vsock
/// port (future/0214's refusal-notice pin).
async fn build_egress_harness() -> Option<Harness> {
    build_harness_with(None, None, true).await
}

async fn build_harness_with(
    state_dir: Option<PathBuf>,
    agent: Option<Arc<dyn AgentConnectionSink>>,
    with_egress: bool,
) -> Option<Harness> {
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

    let (tmp, state_dir) = match state_dir {
        Some(dir) => (None, dir),
        None => {
            let tmp = TempDir::new().unwrap();
            let dir = tmp.path().to_path_buf();
            (Some(tmp), dir)
        }
    };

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
    let egress = with_egress.then(|| {
        Arc::new(EgressProxy::new(
            capabilities.clone(),
            audit.clone(),
            attribution.clone(),
            sandbox_store.clone(),
        ))
    });
    let backend = Arc::new(NativeMacOsVmBackend::new(NativeMacOsVmBackendDeps {
        state_dir: state_dir.clone(),
        store: sandbox_store.clone(),
        audit: audit.clone(),
        attribution,
        broker: broker.clone(),
        guest_kernel: kernel,
        guest_initrd: initrd,
        guest_rootdisk: rootdisk,
        egress: egress.clone(),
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
        egress,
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
        kind_requested: SandboxKindRequest::NativeVm,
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

/// The one destination [`a_refused_connect_writes_the_egress_refusal_file_in_the_avf_guest`]'s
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

/// future/0214 clause-1 evidence, LIVE on the AVF tier: a CONNECT the
/// sandbox's policy refuses reaches the guest as a tag-21 frame, and the
/// guest entrypoint writes `/run/proxenos/egress-refusal` — exactly one
/// notice line, `group=unlisted reason=destination_not_in_policy` with its
/// gloss, that never names the refused host.
///
/// The host is a syntactically valid name outside the policy, so the proxy
/// refuses it on POLICY, never on DNS; the guest's curl reaches the proxy
/// through the injected `HTTPS_PROXY` and the per-VM egress vsock port.
/// Tag 21 may follow the 403, so the read POLLS for up to ~5 s. curl's own
/// message drops the status line's phrase (measured), so nothing reads it.
///
/// Opt-in like the rest of the file: PROXENOS_LIVE_AVF_TESTS=1, an entitled
/// test binary, and a guest image built from THIS tree (curl in the rootfs,
/// `assets/macos-guest/Containerfile`, and the entrypoint's tag-21 writer).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refused_connect_writes_the_egress_refusal_file_in_the_avf_guest() {
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "live AVF tests are opt-in");
        return;
    }
    let Some(harness) = build_egress_harness().await else {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "embedded guest image is empty");
        return;
    };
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
    spec.name_hint = "avf-egress-refusal".into();
    let sandbox = match harness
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

    let curl = exec_sh(
        &harness,
        &pass,
        id,
        "curl -sS --max-time 20 -o /dev/null https://not-in-policy.example/",
    )
    .await
    .expect("exec curl in the guest");
    // Logged, never asserted: curl's message is not the notice.
    eprintln!(
        "egress refusal (AVF): curl → exit {:?}, stderr {:?}",
        curl.exit_code,
        err(&curl)
    );

    let path = format!(
        "/run/proxenos/{}",
        proxenos_sandbox::egress::EGRESS_REFUSAL_FILENAME
    );
    let poll_until = std::time::Instant::now() + Duration::from_secs(5);
    let notice = loop {
        let read = exec_sh(&harness, &pass, id, &format!("cat {path}"))
            .await
            .expect("exec cat in the guest");
        if read.exit_code == Some(0) {
            break out(&read);
        }
        assert!(
            std::time::Instant::now() < poll_until,
            "{path} absent 5 s after the refusal (exit {:?}, stderr {:?})",
            read.exit_code,
            err(&read)
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    assert_eq!(
        notice.lines().count(),
        1,
        "exactly one notice line, got {notice:?}"
    );
    assert!(
        notice.starts_with("proxenos-egress-refusal/1 at="),
        "notice grammar, got {notice:?}"
    );
    assert!(
        notice.contains(" group=unlisted reason=destination_not_in_policy meaning=\""),
        "notice names the group and reason, got {notice:?}"
    );
    assert!(
        !notice.contains("not-in-policy"),
        "the notice must never name the refused host, got {notice:?}"
    );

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

// ---- the recipe's harness image, the AVF build (release-readiness) --------
//
// The AVF image is OFF in the product (`proxenos_sandbox::AVF_HARNESS_IMAGE`,
// the operator's D3 ruling: the attach waits for its security review), so
// these legs drive the backend directly with a `Mount::HarnessImage` spec,
// which the create core's platform door refuses on macOS. Opt-in like the
// rest of the file: PROXENOS_LIVE_AVF_TESTS=1, an entitled test binary and a
// guest image built from THIS tree (the entrypoint's `proxenos.disk` branch
// and e2fsprogs in the rootfs).

/// A live spec carrying `image` as the harness image at `/harness`.
fn image_spec(image: &std::path::Path) -> SandboxSpec {
    let mut spec = minimal_spec();
    spec.limits.wall_time = Duration::from_secs(180);
    spec.name_hint = "avf-harness-image".into();
    spec.mounts = vec![Mount::HarnessImage {
        image: image.to_path_buf(),
        guest: "/harness".into(),
    }];
    spec
}

/// [`create_and_wait`] over `image`.
async fn create_with_image(
    harness: &Harness,
    user: proxenos_types::UserId,
    session: proxenos_types::SessionId,
    pass: &proxenos_capabilities::CapabilityCheckPass,
    image: &std::path::Path,
) -> Option<proxenos_types::SandboxId> {
    create_and_wait(harness, user, session, pass, image_spec(image)).await
}

/// Create a VM and wait for its handshake. `None` = the binary lacks the
/// entitlement (a parity skip, printed here).
async fn create_and_wait(
    harness: &Harness,
    user: proxenos_types::UserId,
    session: proxenos_types::SessionId,
    pass: &proxenos_capabilities::CapabilityCheckPass,
    spec: SandboxSpec,
) -> Option<proxenos_types::SandboxId> {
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
            return None;
        }
        Err(error) => panic!("create failed: {error}"),
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !harness.backend.has_live_control_channel(sandbox.id).await {
        assert!(
            std::time::Instant::now() < deadline,
            "no vsock handshake within 20s (a guest without e2fsprogs or the \
             `proxenos.disk` branch fails its boot)"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Some(sandbox.id)
}

async fn exec_sh(
    harness: &Harness,
    pass: &proxenos_capabilities::CapabilityCheckPass,
    id: proxenos_types::SandboxId,
    script: &str,
) -> Result<proxenos_sandbox::ExecutionReport, SandboxError> {
    harness
        .backend
        .exec_in(
            pass.clone(),
            id,
            proxenos_sandbox::ExecCommand {
                argv: vec!["sh".into(), "-c".into(), script.into()],
                env: vec![],
                cwd: None,
                stdin: None,
                capture_stdout: true,
                capture_stderr: true,
                wall_time: Duration::from_secs(30),
            },
        )
        .await
}

fn out(r: &proxenos_sandbox::ExecutionReport) -> String {
    String::from_utf8_lossy(r.stdout.as_deref().unwrap_or_default()).to_string()
}
fn err(r: &proxenos_sandbox::ExecutionReport) -> String {
    String::from_utf8_lossy(r.stderr.as_deref().unwrap_or_default()).to_string()
}

/// Whether another open of `image` can take its exclusive flock now.
fn image_lock_is_free(image: &std::path::Path) -> bool {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(image)
        .unwrap();
    file.try_lock().is_ok()
}

/// The recipe-dir shape a launch prepares: `<home>/<rid>/` at 0700.
fn image_in(home: &TempDir) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = home.path().join("rid");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    dir.join("harness_image")
}

/// W5 + W6 + R5 + the format-once rule on AVF, one image across two VMs: the
/// image is ext4 on `/dev/vdb` at `/harness` (`nosuid,nodev`, `commit=1`),
/// sockets and locks work in it, and writes made WITHOUT a sync survive a
/// destroy (`late`: written 0.3 s after its exec ended and still dirty at the
/// destroy 0.8 s in, so only R1's flush saves it). R5: while the VM runs the
/// framework's own lock holds the file — a `flock` from here and a second
/// create are refused — and both are free once the VM is gone. The second VM
/// adopts (`old`): a reformat would lose the marker.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_harness_image_persists_unsynced_writes_and_holds_its_lock() {
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "live AVF tests are opt-in");
        return;
    }
    let Some(harness) = build_harness(None).await else {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "embedded guest image is empty");
        return;
    };
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let home = TempDir::new().unwrap();
    let image = image_in(&home);

    let Some(first) = create_with_image(&harness, user, session, &pass, &image).await else {
        return;
    };
    let probe = exec_sh(
        &harness,
        &pass,
        first,
        "findmnt -no SOURCE,FSTYPE,OPTIONS /harness && \
         /usr/local/bin/node -e 'const s=require(\"net\").createServer().listen(\"/harness/s.sock\",()=>s.close())' && \
         flock -n /harness/lockfile true && \
         for i in $(seq 1 200); do echo line-$i > /harness/f-$i; done && \
         echo marker > /harness/marker",
    )
    .await
    .expect("W5 probe");
    assert_eq!(probe.exit_code, Some(0), "W5 probe; stderr={}", err(&probe));
    let mnt = out(&probe);
    assert!(
        mnt.starts_with("/dev/vdb ext4"),
        "the image is ext4 on /dev/vdb: {mnt}"
    );
    assert!(
        mnt.contains("nosuid") && mnt.contains("nodev") && mnt.contains("commit=1"),
        "{mnt}"
    );

    // R5: the pre-check's lock was released before the framework opened the
    // file; the framework's own lock is what holds it now.
    assert!(
        !image_lock_is_free(&image),
        "R5: the running VM's framework lock holds the image"
    );
    match harness
        .backend
        .create(
            pass.clone(),
            image_spec(&image),
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
    {
        Err(SandboxError::ResourceUnavailable(text)) => {
            assert!(text.contains("in use by another sandbox"), "{text}")
        }
        Ok(second) => panic!("a second VM got the held image: {}", second.id),
        Err(other) => panic!("expected the pre-check's refusal, got {other:?}"),
    }

    let late = exec_sh(
        &harness,
        &pass,
        first,
        "(sleep 0.3; echo late > /harness/late) </dev/null >/dev/null 2>&1 &",
    )
    .await
    .expect("late writer");
    assert_eq!(late.exit_code, Some(0), "stderr={}", err(&late));
    tokio::time::sleep(Duration::from_millis(800)).await;
    harness
        .backend
        .destroy(pass.clone(), first, "W6 A".into())
        .await
        .unwrap();
    let freed = std::time::Instant::now() + Duration::from_secs(10);
    while !image_lock_is_free(&image) {
        assert!(
            std::time::Instant::now() < freed,
            "the framework's lock outlived the stopped VM by 10s"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let Some(second) = create_with_image(&harness, user, session, &pass, &image).await else {
        return;
    };
    let read = exec_sh(
        &harness,
        &pass,
        second,
        "cat /harness/marker && ls /harness | grep -c '^f-' && cat /harness/late",
    )
    .await
    .expect("read back");
    assert_eq!(read.exit_code, Some(0), "stderr={}", err(&read));
    assert_eq!(
        out(&read),
        "marker\n200\nlate\n",
        "every un-synced write survived the destroy (late: only R1's flush saves it), and \
         the image was adopted, not reformatted"
    );
    harness
        .backend
        .destroy(pass, second, "W6 B".into())
        .await
        .unwrap();
}

/// A Unix socket of the host's in a folder that a micro-VM shares answers nobody in
/// the guest (`crate::shared_folder_socket`).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_a_host_socket_in_a_shared_folder_answers_no_guest() {
    use crate::shared_folder_socket::HostSocket;
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "live AVF tests are opt-in");
        return;
    }
    let Some(harness) = build_harness(None).await else {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "embedded guest image is empty");
        return;
    };
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let folder = TempDir::new().unwrap();
    let socket = HostSocket::listen(folder.path());
    let mut spec = minimal_spec();
    spec.name_hint = "avf-shared-socket".into();
    spec.mounts = vec![
        Mount::Tmpfs {
            guest: "/tmp".into(),
            size_bytes: 16 * 1024 * 1024,
        },
        Mount::Bind {
            host: std::fs::canonicalize(folder.path()).unwrap(),
            guest: "/workspace".into(),
            readonly: false,
        },
    ];
    let Some(id) = create_and_wait(&harness, user, session, &pass, spec).await else {
        return;
    };
    socket.answers_the_host().await.unwrap();
    let r = harness
        .backend
        .exec_in(
            pass.clone(),
            id,
            proxenos_sandbox::ExecCommand {
                argv: HostSocket::guest_probe("/workspace").to_vec(),
                env: vec![],
                cwd: None,
                stdin: None,
                capture_stdout: true,
                capture_stderr: true,
                wall_time: Duration::from_secs(30),
            },
        )
        .await
        .expect("the guest's probe");
    eprintln!("the guest: {:?} {}{}", r.exit_code, out(&r), err(&r));
    socket.answers_the_host().await.unwrap();
    // The share does not even look a socket up.
    socket.judge(&out(&r), "ENOTSUP, ENOTSUP").unwrap();
    harness
        .backend
        .destroy(pass, id, "test done".into())
        .await
        .expect("destroy the sandbox");
}

/// D9 child: set by [`vm_harness_image_is_flushed_before_the_daemon_exits`]
/// to the image path; the child VM's process is that test's stand-in proxd.
const D9_CHILD_IMAGE: &str = "PROXENOS_AVF_D9_CHILD_IMAGE";

/// The D9 child's half (a no-op unless its parent set [`D9_CHILD_IMAGE`]):
/// boot a VM over the image, leave a write dirty in the guest's page cache
/// (`late`, 0.3 s after its exec ended), call the daemon's exit flush at
/// 0.8 s when `PROXENOS_AVF_D9_FLUSH=1` (the control leg skips it), report,
/// then wait to be SIGKILLed — AVF VMs die with their process, as they do
/// with proxd.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn avf_d9_child() {
    let Some(image) = std::env::var_os(D9_CHILD_IMAGE).map(PathBuf::from) else {
        return;
    };
    let flush = std::env::var_os("PROXENOS_AVF_D9_FLUSH").is_some_and(|v| v == "1");
    let state = PathBuf::from(std::env::var_os("PROXENOS_AVF_D9_STATE").unwrap());
    let harness = build_harness_in(Some(state), None)
        .await
        .expect("guest image");
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let id = create_with_image(&harness, user, session, &pass, &image)
        .await
        .expect("entitled child");
    let synced = exec_sh(&harness, &pass, id, "echo marker > /harness/marker")
        .await
        .unwrap();
    assert_eq!(synced.exit_code, Some(0), "stderr={}", err(&synced));
    let late = exec_sh(
        &harness,
        &pass,
        id,
        "(sleep 0.3; echo late > /harness/late) </dev/null >/dev/null 2>&1 &",
    )
    .await
    .unwrap();
    assert_eq!(late.exit_code, Some(0), "stderr={}", err(&late));
    tokio::time::sleep(Duration::from_millis(800)).await;
    let started = std::time::Instant::now();
    if flush {
        harness.backend.flush_harness_images_before_exit().await;
    }
    println!(
        "D9-READY flush={flush} elapsed_ms={}",
        started.elapsed().as_millis()
    );
    use std::io::Write;
    std::io::stdout().flush().unwrap();
    tokio::time::sleep(Duration::from_secs(120)).await;
    panic!("the D9 child was not killed");
}

/// One D9 leg: run [`avf_d9_child`] in a child process over `image`, SIGKILL
/// it once it reports (a daemon's death after its exit path, or without
/// one), and return the child's reported flush time.
fn run_d9_child(image: &std::path::Path, state: &std::path::Path, flush: bool) -> u128 {
    use std::io::BufRead;
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "native_macos_vm::avf_d9_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(D9_CHILD_IMAGE, image)
        .env("PROXENOS_AVF_D9_STATE", state)
        .env("PROXENOS_AVF_D9_FLUSH", if flush { "1" } else { "0" })
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn the D9 child");
    // Killed and reaped on every exit, a panic below included: the child holds
    // a live VM and the image's lock for its 120 s sleep otherwise.
    struct KillOnDrop(std::process::Child);
    impl Drop for KillOnDrop {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let stdout = child.stdout.take().unwrap();
    let mut child = KillOnDrop(child);
    let mut elapsed = None;
    for line in std::io::BufReader::new(stdout).lines() {
        let line = line.unwrap();
        println!("d9 child: {line}");
        if let Some(rest) = line.strip_prefix("D9-READY ") {
            elapsed = rest
                .split_whitespace()
                .find_map(|kv| kv.strip_prefix("elapsed_ms="))
                .map(|ms| ms.parse::<u128>().unwrap());
            break;
        }
    }
    child.0.kill().expect("SIGKILL the D9 child");
    let _ = child.0.wait();
    elapsed.expect("the D9 child reported before it ended")
}

/// D9 (the operator's ruling, revised): AVF flushes the harness images on
/// the daemon's shutdown, bounded under launchd's 5 s SIGKILL. A stand-in
/// daemon (a child process) leaves `late` dirty in the guest and is
/// SIGKILLed — its VM dies with it — once with no exit flush (the control:
/// `late` is lost, so the instrument can see a loss) and once after
/// `flush_harness_images_before_exit` (`late` survives, inside the bound).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_harness_image_is_flushed_before_the_daemon_exits() {
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "live AVF tests are opt-in");
        return;
    }
    let Some(harness) = build_harness(None).await else {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "embedded guest image is empty");
        return;
    };
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    // Entitlement probe on a plain VM, so an unsigned binary skips before
    // any child runs.
    match harness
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
    {
        Ok(probe) => harness
            .backend
            .destroy(pass.clone(), probe.id, "probe".into())
            .await
            .unwrap(),
        Err(SandboxError::Backend(m)) if m.contains("com.apple.security.virtualization") => {
            crate::lifecycle_parity::parity_skip("native_macos_vm", "no entitlement");
            return;
        }
        Err(e) => panic!("probe create: {e}"),
    }

    let scratch = TempDir::new().unwrap();
    for (leg, flush) in [("control", false), ("exit flush", true)] {
        let home = TempDir::new_in(scratch.path()).unwrap();
        let image = image_in(&home);
        let state = home.path().join("child-state");
        std::fs::create_dir(&state).unwrap();
        let elapsed_ms = run_d9_child(&image, &state, flush);
        println!("D9 {leg}: the exit flush took {elapsed_ms} ms");
        let freed = std::time::Instant::now() + Duration::from_secs(10);
        while !image_lock_is_free(&image) {
            assert!(
                std::time::Instant::now() < freed,
                "{leg}: the dead child's VM still holds the image after 10s"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let Some(id) = create_with_image(&harness, user, session, &pass, &image).await else {
            return;
        };
        let read = exec_sh(
            &harness,
            &pass,
            id,
            "cat /harness/marker; cat /harness/late 2>/dev/null; true",
        )
        .await
        .unwrap();
        harness
            .backend
            .destroy(pass.clone(), id, format!("D9 {leg}"))
            .await
            .unwrap();
        if flush {
            assert_eq!(
                out(&read),
                "marker\nlate\n",
                "D9: the exit flush saved `late`"
            );
            assert!(
                elapsed_ms < NativeMacOsVmBackend::EXIT_FLUSH_BOUND.as_millis(),
                "D9: the exit flush stayed inside its bound ({elapsed_ms} ms)"
            );
        } else {
            assert_eq!(
                out(&read),
                "marker\n",
                "the control: with no exit flush the dirty `late` is lost (else this leg \
                 cannot see what the flush saves)"
            );
        }
    }
}

/// D18 (b), measured: what a guest reset does on AVF. R2 saw a guest
/// `sysrq-b` reboot the VM in place with the creation-time cmdline, so a
/// `new` token re-runs its format branch; D18 (a)'s superblock check must then
/// skip the format. Measured 2026-10-20 (mac-dev): the guest reboots in
/// place within ~0.46 s (00d1c3c5's run on the first AVF branch), mounts the same filesystem UUID ("recovering
/// journal", no format), and dials the control port again, which the host
/// drops unread with a WARN (the crate's live test
/// `a_reset_guests_second_dial_is_dropped_unread`) — the one host-side reset
/// signal. The guest's init then exits and its kernel
/// panics, and the VM sits there: the host's old control channel sees no
/// EOF (an exec in flight does not end) and the framework reports no stop.
/// This pins the two facts the D18 decisions rest on — the row stays ACTIVE
/// (the supervisor, which closes it on any observed stop, saw none) and no
/// write made before the reset is lost to a reformat (the next VM, `old`,
/// reads the marker) — and prints the rest for the record.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_guest_reset_reboots_in_place_without_a_reformat() {
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "live AVF tests are opt-in");
        return;
    }
    let Some(harness) = build_harness(None).await else {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "embedded guest image is empty");
        return;
    };
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let home = TempDir::new().unwrap();
    let image = image_in(&home);
    let Some(id) = create_with_image(&harness, user, session, &pass, &image).await else {
        return;
    };
    let before = exec_sh(
        &harness,
        &pass,
        id,
        "echo marker > /harness/marker && echo 1 > /proc/sys/kernel/sysrq",
    )
    .await
    .unwrap();
    assert_eq!(before.exit_code, Some(0), "stderr={}", err(&before));

    let reset_at = std::time::Instant::now();
    let reset = tokio::time::timeout(
        Duration::from_secs(5),
        exec_sh(
            &harness,
            &pass,
            id,
            "echo b > /proc/sysrq-trigger; sleep 30",
        ),
    )
    .await;
    println!(
        "D18(b): the exec across the reset, {} ms later: {}",
        reset_at.elapsed().as_millis(),
        match &reset {
            Err(_) => "still pending (the host saw no EOF)".to_string(),
            Ok(result) => format!("ended: {:?}", result.as_ref().map(|r| r.exit_code)),
        }
    );
    // Long enough for a second boot and its refused hello.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let row = harness
        .sandbox_store
        .get_sandbox(id)
        .await
        .unwrap()
        .unwrap();
    println!(
        "D18(b): {} s after the reset the row is {} and the live channel is {}",
        reset_at.elapsed().as_secs(),
        if row.sandbox.terminated_at.is_some() {
            "terminated"
        } else {
            "ACTIVE"
        },
        if harness.backend.has_live_control_channel(id).await {
            "still registered"
        } else {
            "gone"
        }
    );
    assert!(
        row.sandbox.terminated_at.is_none(),
        "the framework reports no stop for an in-place reboot: {:?}",
        row.sandbox.termination_reason
    );
    harness
        .backend
        .destroy(pass.clone(), id, "D18 reset".into())
        .await
        .unwrap();

    let Some(again) = create_with_image(&harness, user, session, &pass, &image).await else {
        return;
    };
    let read = exec_sh(&harness, &pass, again, "cat /harness/marker")
        .await
        .unwrap();
    assert_eq!(
        out(&read),
        "marker\n",
        "D18 (a): the rebooted guest's replayed `new` skipped its format"
    );
    harness
        .backend
        .destroy(pass, again, "D18 read".into())
        .await
        .unwrap();
}

/// The first 512 bytes of each container format the framework might detect by
/// content: a real ASIF image's (made here by `diskutil`), and a qcow2 v3 and a
/// VHDX header built to their published layouts (a 1 GiB qcow2, so a probe that
/// believed it would change the device's size). A host whose `diskutil` cannot
/// make ASIF fails the leg as an instrument failure, never a pass.
fn probe_headers(dir: &std::path::Path) -> Vec<(&'static str, Vec<u8>)> {
    let asif = dir.join("probe.asif");
    let made = std::process::Command::new("diskutil")
        .args([
            "image", "create", "blank", "--format", "ASIF", "--size", "1g", "--fs", "none",
        ])
        .arg(&asif)
        .status()
        .expect("run diskutil");
    assert!(
        made.success(),
        "INSTRUMENT: diskutil could not make an ASIF image"
    );
    let mut asif_head = std::fs::read(&asif).unwrap();
    asif_head.truncate(512);
    assert_eq!(&asif_head[..4], b"shdw", "INSTRUMENT: not an ASIF header");

    let mut qcow2 = Vec::with_capacity(512);
    qcow2.extend_from_slice(b"QFI\xfb");
    qcow2.extend_from_slice(&3u32.to_be_bytes()); // version
    qcow2.extend_from_slice(&0u64.to_be_bytes()); // backing_file_offset
    qcow2.extend_from_slice(&0u32.to_be_bytes()); // backing_file_size
    qcow2.extend_from_slice(&16u32.to_be_bytes()); // cluster_bits
    qcow2.extend_from_slice(&(1u64 << 30).to_be_bytes()); // size: 1 GiB
    qcow2.extend_from_slice(&0u32.to_be_bytes()); // crypt_method
    qcow2.extend_from_slice(&2u32.to_be_bytes()); // l1_size
    qcow2.extend_from_slice(&0x30000u64.to_be_bytes()); // l1_table_offset
    qcow2.extend_from_slice(&0x10000u64.to_be_bytes()); // refcount_table_offset
    qcow2.extend_from_slice(&1u32.to_be_bytes()); // refcount_table_clusters
    qcow2.extend_from_slice(&0u32.to_be_bytes()); // nb_snapshots
    qcow2.extend_from_slice(&0u64.to_be_bytes()); // snapshots_offset
    qcow2.extend_from_slice(&0u64.to_be_bytes()); // incompatible_features
    qcow2.extend_from_slice(&0u64.to_be_bytes()); // compatible_features
    qcow2.extend_from_slice(&0u64.to_be_bytes()); // autoclear_features
    qcow2.extend_from_slice(&4u32.to_be_bytes()); // refcount_order
    qcow2.extend_from_slice(&104u32.to_be_bytes()); // header_length
    qcow2.resize(512, 0);

    let mut vhdx = b"vhdxfile".to_vec();
    for unit in "proxenos probe".encode_utf16() {
        vhdx.extend_from_slice(&unit.to_le_bytes());
    }
    vhdx.resize(512, 0);

    vec![("ASIF", asif_head), ("qcow2", qcow2), ("VHDX", vhdx)]
}

/// D3 (b′), the content-probe measurement the operator ruled
/// (rr-avf-harness-image-1 (ii)). An opt-in MEASUREMENT, outside `scripts/gate.sh
/// avf`: it runs only with `PROXENOS_AVF_FORMAT_PROBE=1` as well (operator,
/// rr-avf-harness-image-5). Observed on macOS 27 (mac-dev, 2026-11-03): qcow2 and
/// VHDX headers read RAW; an ASIF header REFUSES the next start (owed t4/15).
///
/// The guest owns every byte of `/dev/vdb`,
/// sector 0 included, and ext4 leaves sector 0 unused, so a guest can write a
/// container header there and keep its filesystem. If the framework chose the
/// image's format from its content, the NEXT launch would parse guest-chosen
/// container metadata on the host.
///
/// Pass criterion, stated before the run (arbiter condition 3): for each header,
/// the relaunch EITHER starts, handshakes, and its guest reads sector 0 back
/// byte-for-byte as written with `/dev/vdb` still the image's 8 GiB (RAW), OR the
/// framework refuses the start. Anything else fails: a relaunch whose guest
/// sees other bytes or another size, or that never handshakes. A refusal passes
/// the ruled criterion but is printed as `REFUSED`: it would mean the framework
/// read the header, so it goes to the operator through the arbiter with the run.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_harness_image_is_raw_whatever_its_first_sector_says() {
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none()
        || std::env::var_os("PROXENOS_AVF_FORMAT_PROBE").is_none()
    {
        crate::lifecycle_parity::parity_skip(
            "native_macos_vm",
            "the AVF format probe is an opt-in measurement (PROXENOS_AVF_FORMAT_PROBE=1)",
        );
        return;
    }
    let Some(harness) = build_harness(None).await else {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "embedded guest image is empty");
        return;
    };
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let scratch = TempDir::new().unwrap();
    for (name, header) in probe_headers(scratch.path()) {
        let home = TempDir::new().unwrap();
        let image = image_in(&home);
        let Some(writer) = create_with_image(&harness, user, session, &pass, &image).await else {
            return;
        };
        let octal: String = header.iter().map(|b| format!("\\{b:03o}")).collect();
        let write = exec_sh(
            &harness,
            &pass,
            writer,
            &format!(
                "[ \"$(printf '{octal}' | wc -c)\" = 512 ] && \
                 printf '{octal}' | dd of=/dev/vdb bs=512 count=1 iflag=fullblock \
                 oflag=direct conv=notrunc,fsync 2>/dev/null && sync"
            ),
        )
        .await
        .expect("write the header");
        assert_eq!(write.exit_code, Some(0), "{name}: stderr={}", err(&write));
        harness
            .backend
            .destroy(pass.clone(), writer, "header written".into())
            .await
            .unwrap();

        let relaunch = harness
            .backend
            .create(
                pass.clone(),
                image_spec(&image),
                user,
                None,
                session,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await;
        let reader = match relaunch {
            Ok(sandbox) => sandbox.id,
            Err(SandboxError::Backend(text)) if text.contains("avf start") => {
                println!("{name}: REFUSED at start (the framework read the header): {text}");
                continue;
            }
            Err(other) => panic!("{name}: the relaunch failed outside the start: {other:?}"),
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while !harness.backend.has_live_control_channel(reader).await {
            assert!(
                std::time::Instant::now() < deadline,
                "{name}: the relaunch never handshook (its guest saw no ext4 on /dev/vdb: \
                 the framework did not present the file as written)"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let read = exec_sh(
            &harness,
            &pass,
            reader,
            "blockdev --getsize64 /dev/vdb && head -c 512 /dev/vdb | od -An -v -tx1 | tr -d ' \\n'",
        )
        .await
        .expect("read sector 0");
        assert_eq!(read.exit_code, Some(0), "{name}: stderr={}", err(&read));
        let text = out(&read);
        let mut lines = text.lines();
        let size: u64 = lines.next().unwrap().trim().parse().unwrap();
        let sector: String = lines.collect();
        let expected: String = header.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            size,
            proxenos_sandbox::HARNESS_IMAGE_BYTES,
            "{name}: /dev/vdb's size"
        );
        assert_eq!(sector, expected, "{name}: sector 0 as the guest wrote it");
        println!("{name}: RAW (8 GiB, sector 0 byte-for-byte)");
        harness
            .backend
            .destroy(pass.clone(), reader, "header read".into())
            .await
            .unwrap();
    }
}

/// Everything the test process logs, kept as well as printed: the full-file
/// probe below reads the guest kernel's console line from it.
#[derive(Clone, Default)]
struct CapturedLog(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for CapturedLog {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        std::io::stderr().write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        std::io::stderr().flush()
    }
}

/// The 512-byte sectors the guest kernel reports for `/dev/vdb`, from its own
/// console line (`virtio_blk virtio1: [vdb] N 512-byte logical blocks …`), which
/// the backend drains to INFO.
fn vdb_sectors(log: &[u8]) -> Option<u64> {
    let text = String::from_utf8_lossy(log);
    let at = text.find("[vdb] ")? + "[vdb] ".len();
    text[at..].split_whitespace().next()?.parse().ok()
}

/// D3 (b′), the full-file variant (rr-avf-harness-image-3). An opt-in MEASUREMENT
/// like the sector-0 leg (`PROXENOS_AVF_FORMAT_PROBE=1`). Observed on macOS 27
/// (mac-dev, 2026-11-03): it FAILS, since the guest sees 1953125 sectors, the ASIF's
/// 1,000,000,000 B: the framework parses the container (owed t4/15). So the
/// attach stays off.
///
/// The sector-0 leg
/// writes 512 bytes, which is not a complete container: a framework that probed
/// by content but ignored an INVALID header would read RAW there. Here the image
/// starts with a COMPLETE, valid ASIF image (`diskutil`, 1 GiB virtual), the
/// rest zero, at the harness image's own size and mode, so the pre-check adopts
/// it. No ext4 is left to mount, so the guest never handshakes either way: the
/// leg judges by the guest kernel's own size line for `/dev/vdb` instead.
///
/// Pass criterion, stated before the run: the kernel reports
/// `HARNESS_IMAGE_BYTES / 512` sectors (RAW). Any other count means the
/// framework parsed the guest's container and FAILS. (The criterion as first
/// written named the ASIF's size as 1 GiB, 2097152 sectors; `diskutil`'s `1g` is
/// 10^9 B, 1953125 sectors, which is what was observed. The assertion was
/// equality with the RAW count throughout.) A start
/// refusal is printed `REFUSED` and goes to the operator like the sector-0 leg's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_harness_image_is_raw_even_as_a_complete_asif_file() {
    if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none()
        || std::env::var_os("PROXENOS_AVF_FORMAT_PROBE").is_none()
    {
        crate::lifecycle_parity::parity_skip(
            "native_macos_vm",
            "the AVF format probe is an opt-in measurement (PROXENOS_AVF_FORMAT_PROBE=1)",
        );
        return;
    }
    // A GLOBAL subscriber, not `set_default`: the backend's console drainer logs
    // from its own thread, which a thread-local guard would not reach. Under
    // nextest this test has its own process, so this install is the first; a run
    // where another subscriber got there first cannot see the console, and fails
    // closed here rather than at the size check (the allow-list in
    // proxenos-daemon's `no_source_installs_a_global_tracing_subscriber` names
    // this site).
    let log = CapturedLog::default();
    let writer = log.clone();
    assert!(
        tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("info"))
            .with_writer(move || writer.clone())
            .try_init()
            .is_ok(),
        "INSTRUMENT: another global tracing subscriber is installed; run this probe under \
         nextest (one process per test)"
    );
    let Some(harness) = build_harness(None).await else {
        crate::lifecycle_parity::parity_skip("native_macos_vm", "embedded guest image is empty");
        return;
    };
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let home = TempDir::new().unwrap();
    let image = image_in(&home);
    let asif = home.path().join("probe.asif");
    let made = std::process::Command::new("diskutil")
        .args([
            "image", "create", "blank", "--format", "ASIF", "--size", "1g", "--fs", "none",
        ])
        .arg(&asif)
        .status()
        .expect("run diskutil");
    assert!(
        made.success(),
        "INSTRUMENT: diskutil could not make an ASIF image"
    );
    let container = std::fs::read(&asif).unwrap();
    assert_eq!(&container[..4], b"shdw", "INSTRUMENT: not an ASIF image");
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&image)
            .unwrap();
        f.write_all(&container).unwrap();
        f.set_len(proxenos_sandbox::HARNESS_IMAGE_BYTES).unwrap();
        f.sync_all().unwrap();
    }

    let created = harness
        .backend
        .create(
            pass.clone(),
            image_spec(&image),
            user,
            None,
            session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await;
    let id = match created {
        Ok(sandbox) => sandbox.id,
        Err(SandboxError::Backend(text)) if text.contains("com.apple.security.virtualization") => {
            crate::lifecycle_parity::parity_skip(
                "native_macos_vm",
                "test binary lacks virtualization entitlement",
            );
            return;
        }
        Err(SandboxError::Backend(text)) if text.contains("avf start") => {
            println!("ASIF full file: REFUSED at start (the framework read the container): {text}");
            return;
        }
        Err(other) => panic!("the launch failed outside the start: {other:?}"),
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let sectors = loop {
        if let Some(n) = vdb_sectors(&log.0.lock().unwrap()) {
            break n;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "INSTRUMENT: no `[vdb]` size line from the guest kernel within 20 s"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let _ = harness
        .backend
        .destroy(pass, id, "full-file probe".into())
        .await;
    assert_eq!(
        sectors,
        proxenos_sandbox::HARNESS_IMAGE_BYTES / 512,
        "the guest saw /dev/vdb as {sectors} sectors: the framework presented the guest's \
         container, not the file"
    );
    println!("ASIF full file: RAW ({sectors} sectors)");
}
