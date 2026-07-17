// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Hermetic tests for [`FirecrackerBackend`] (byzantion/8.1, ADR 0023)
//! — NO KVM, NO real VMM. A stand-in `firecracker` binary
//! (`fc-fake-vmm`, located via `CARGO_BIN_EXE_fc-fake-vmm`) binds the
//! API socket and answers `204`, so the REAL spawn → own-pgid →
//! handle-capture → mux-bind (bind-before-start) → five-PUT-configure →
//! killpg-reap lifecycle runs on any Linux host, including the
//! no-KVM hosted CI lane. The full guest handshake over the real vsock
//! mux (happy path) and the daemon-crash orphan-survival case are the
//! env-gated Odin live lane.
//!
//! Everything here shares the crate's real `Store`/`AuditLog`/
//! `IdentityStore`/`CapabilityEngineImpl`/`BrokerImpl(MemoryBackend)`,
//! the `native_linux.rs` harness shape.

#![cfg(target_os = "linux")]

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityCheckPass, CapabilityEngine, CapabilityEngineImpl,
    CapabilityGrant, CheckContext,
};
use proxenos_credentials::BrokerImpl;
use proxenos_credentials::backend::MemoryBackend;
use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
use proxenos_ipc::Connection;
use proxenos_proto::ipc;
use proxenos_sandbox::backend::FirecrackerBackend;
use proxenos_sandbox::backend::firecracker::{
    FcHandle, FirecrackerBackendDeps, read_proc_starttime,
};
use proxenos_sandbox::{
    Attribution, Mount, NetworkingMode, ResourceLimits, Sandbox, SandboxKind, SandboxKindRequest,
    SandboxRecord, SandboxSpec, SandboxStore, WasiFeatures,
};
use proxenos_store::Store;
use proxenos_types::{SandboxId, SessionId, UserId};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use time::OffsetDateTime;
use uuid::Uuid;

/// Path to the fake-VMM helper binary (cargo sets this for
/// integration tests of this crate).
const FAKE_VMM: &str = env!("CARGO_BIN_EXE_fc-fake-vmm");

struct Fixture {
    _tmp: TempDir,
    state_dir: PathBuf,
    backend: Arc<FirecrackerBackend>,
    store: Arc<SandboxStore>,
    capabilities: Arc<dyn CapabilityEngine>,
    user: UserId,
    session: SessionId,
    cap_id: proxenos_types::CapabilityId,
}

async fn build_fixture() -> Fixture {
    let tmp = TempDir::new().unwrap();
    let state_dir = tmp.path().to_path_buf();
    let store_handle = Store::open(&state_dir).await.unwrap();
    let pool = store_handle.pool().clone();

    let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
    let sandbox_store = Arc::new(SandboxStore::new(pool.clone()));
    let attribution = Arc::new(Attribution::new());

    let identity: Arc<dyn IdentityStore> =
        Arc::new(SqliteIdentityStore::new(pool.clone(), audit.clone()));
    let user = identity
        .get_or_create_local_user(OsUserInfo {
            uid_or_sid: "1000".into(),
            username: "fc-test".into(),
            display_name: "U".into(),
        })
        .await
        .unwrap();
    let session = identity
        .open_session(
            &user,
            ClientInfo {
                name: "fc-test".into(),
                version: "0".into(),
                host: "h".into(),
            },
        )
        .await
        .unwrap();

    let capabilities: Arc<dyn CapabilityEngine> =
        Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
    let cap = capabilities
        .issue(
            CapabilityGrant::SandboxLifecycle,
            CapabilityBinding::Session(session.id),
            user.id,
            session.id,
            Some(OffsetDateTime::now_utc() + time::Duration::hours(1)),
            "test.fc_lifecycle".into(),
        )
        .await
        .unwrap();

    let broker = Arc::new(BrokerImpl::new(
        pool.clone(),
        Box::new(MemoryBackend::new()),
        capabilities.clone(),
        audit.clone(),
    ));

    // Guest artifacts: dummy files the fake VMM never reads (it 204s
    // /boot-source and /drives/rootfs).
    let guest_kernel = state_dir.join("vmlinux");
    let guest_rootdisk = state_dir.join("rootdisk.ext4");
    std::fs::write(&guest_kernel, b"fake").unwrap();
    std::fs::write(&guest_rootdisk, b"fake").unwrap();

    let backend = Arc::new(FirecrackerBackend::new(FirecrackerBackendDeps {
        state_dir: state_dir.clone(),
        store: sandbox_store.clone(),
        audit: audit.clone(),
        attribution,
        broker,
        firecracker_binary: PathBuf::from(FAKE_VMM),
        guest_kernel,
        guest_rootdisk,
        egress: None,
        inference: None,
    }));

    Fixture {
        _tmp: tmp,
        state_dir,
        backend,
        store: sandbox_store,
        capabilities,
        user: user.id,
        session: session.id,
        cap_id: cap.id,
    }
}

impl Fixture {
    async fn mint_pass(&self) -> CapabilityCheckPass {
        self.capabilities
            .check(
                self.cap_id,
                &CapabilityGrant::SandboxLifecycle,
                CheckContext {
                    calling_task: None,
                    calling_session: self.session,
                    calling_sandbox: None,
                    operation_summary: "test.fc".into(),
                },
            )
            .await
            .unwrap()
    }
}

fn limits() -> ResourceLimits {
    ResourceLimits {
        memory_bytes: 128 * 1024 * 1024,
        cpu_millicores: 1000,
        pids_max: Some(64),
        wall_time: Duration::from_secs(60),
        wasm_fuel: None,
        wasm_epoch_deadline_ms: None,
    }
}

fn native_vm_spec() -> SandboxSpec {
    SandboxSpec {
        kind_requested: SandboxKindRequest::NativeVm,
        limits: limits(),
        mounts: vec![Mount::Tmpfs {
            guest: "/tmp".into(),
            size_bytes: 16 * 1024 * 1024,
        }],
        env: vec![],
        networking: NetworkingMode::None,
        wasm_module: None,
        wasi_features: WasiFeatures {
            preopened_dirs: vec![],
            env_vars: vec![],
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
        label: "fc".into(),
        name_hint: "fc".into(),
    }
}

/// Poll until `/proc/<pid>` is gone (the process was killed AND reaped)
/// or the deadline passes.
async fn wait_pid_gone(pid: i32, timeout: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if read_proc_starttime(pid).is_none() {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_spawns_configures_and_destroy_reaps() {
    let fx = build_fixture().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            None,
        )
        .await
        .expect("create over the fake VMM");

    // The row is persisted with the tier's kind + a parseable handle.
    assert_eq!(sandbox.kind, SandboxKind::NativeLinuxVm);
    let record = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    let handle = FcHandle::parse(record.backend_handle.as_deref().unwrap())
        .expect("backend_handle parses as fc_<pid>_<starttime>");
    // The VMM (the fake) is alive and identity-checks.
    assert!(handle.identity_matches(), "the fake VMM should be alive");

    // The mux trio was bound before start (bind-before-start posture).
    let dir = fx.state_dir.join("fc").join(sandbox.id.to_string());
    for port in [52000u32, 52001, 52002] {
        assert!(
            dir.join(format!("v.sock_{port}")).exists(),
            "mux {port} must be bound"
        );
    }

    // Destroy: killpg + the supervisor reaps → the fake VMM is gone.
    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
        .await
        .unwrap();
    assert!(
        wait_pid_gone(handle.pid, Duration::from_secs(5)).await,
        "the VMM process group must be dead + reaped after destroy"
    );
    let record = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    assert!(record.sandbox.terminated_at.is_some());
    // The per-sandbox socket dir is cleaned up.
    assert!(!dir.exists(), "the sandbox dir must be removed on destroy");
}

/// byzantion/8.2: the backend must PUT the in-guest-MAC-stack tokens on the
/// `/boot-source` kernel cmdline — `proxenos.seccomp=allowlist` (arms the
/// entrypoint's in-guest seccomp + no_new_privs) and the
/// `PROXENOS_LANDLOCK_{RO,RW}_PATHS` env (arms the in-guest landlock
/// ruleset). Without the seccomp token the guest would run UNCONFINED, so
/// this is a security-load-bearing assertion. The fake VMM captures every
/// request; here we read what `create()` actually PUT (end-to-end — not a
/// unit test on a helper a refactor could stop calling).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_emits_the_in_guest_mac_tokens() {
    let fx = build_fixture().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            None,
        )
        .await
        .expect("create over the fake VMM");

    // The fake VMM appended each request to <sandbox-dir>/fc-fake-vmm-capture.log;
    // all five PUTs are durable by the time create() returned (it awaited
    // the InstanceStart 204).
    let dir = fx.state_dir.join("fc").join(sandbox.id.to_string());
    let capture = std::fs::read_to_string(dir.join("fc-fake-vmm-capture.log"))
        .expect("fake VMM should have captured the API requests");

    assert!(
        capture.contains("proxenos.seccomp=allowlist"),
        "the /boot-source cmdline must carry proxenos.seccomp=allowlist \
         (arms the in-guest seccomp filter); captured:\n{capture}"
    );
    // native_vm_spec() mounts a tmpfs at /tmp, so RO=/ and RW=/tmp.
    assert!(
        capture.contains("PROXENOS_LANDLOCK_RO_PATHS=/"),
        "the cmdline must carry the landlock RO rootfs path; captured:\n{capture}"
    );
    assert!(
        capture.contains("PROXENOS_LANDLOCK_RW_PATHS=/tmp"),
        "the cmdline must carry the landlock RW tmpfs path; captured:\n{capture}"
    );

    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn control_mux_rejects_non_hello_first_frame() {
    let fx = build_fixture().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            None,
        )
        .await
        .unwrap();

    // Dial the control mux as a would-be guest and send the wrong
    // first frame — the accept loop (from_uds_with_cid +
    // read_bound_control_hello) must reject it, installing no channel.
    let mux = fx
        .state_dir
        .join("fc")
        .join(sandbox.id.to_string())
        .join("v.sock_52000");
    let mut conn = Connection::connect(&mux).await.unwrap();
    conn.send(&ipc::ClientFrame {
        request_id: 1,
        body: Some(ipc::client_frame::Body::OpenSession(
            ipc::OpenSessionRequest::default(),
        )),
    })
    .await
    .unwrap();
    let resp: ipc::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert!(
        matches!(resp.body, Some(ipc::server_frame::Body::Error(_))),
        "a non-hello first frame must be rejected, got {:?}",
        resp.body
    );
    assert!(
        !fx.backend.has_live_control_channel(sandbox.id).await,
        "a rejected first frame must not install a channel"
    );

    let _ = fx
        .backend
        .destroy(fx.mint_pass().await, sandbox.id, "done".into())
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn control_mux_rejects_wrong_nonce() {
    let fx = build_fixture().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            None,
        )
        .await
        .unwrap();

    // A hello bound to the RIGHT sandbox id but the WRONG nonce passes
    // read_bound_control_hello (id matches) and reaches the shared
    // handshake, which pops the create-registered pending nonce and
    // rejects on the bytewise mismatch — proving the full
    // mux → attribution → nonce path is wired (the happy path, needing
    // the create-internal nonce, is the Odin lane).
    let mux = fx
        .state_dir
        .join("fc")
        .join(sandbox.id.to_string())
        .join("v.sock_52000");
    let mut conn = Connection::connect(&mux).await.unwrap();
    conn.send(&ipc::ClientFrame {
        request_id: 7,
        body: Some(ipc::client_frame::Body::SandboxControlHello(
            ipc::SandboxControlHello {
                sandbox_id_bytes: sandbox.id.0.as_bytes().to_vec(),
                nonce: vec![0u8; 32], // wrong
            },
        )),
    })
    .await
    .unwrap();
    let resp: ipc::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert!(
        matches!(resp.body, Some(ipc::server_frame::Body::Error(_))),
        "a wrong-nonce hello must be rejected, got {:?}",
        resp.body
    );
    assert!(
        !fx.backend.has_live_control_channel(sandbox.id).await,
        "a wrong-nonce hello must not install a channel"
    );

    let _ = fx
        .backend
        .destroy(fx.mint_pass().await, sandbox.id, "done".into())
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_refuses_bind_mount_before_any_spawn() {
    let fx = build_fixture().await;
    let mut spec = native_vm_spec();
    spec.mounts = vec![Mount::Bind {
        host: "/etc".into(),
        guest: "/host-etc".into(),
        readonly: true,
    }];
    let err = fx
        .backend
        .create(fx.mint_pass().await, spec, fx.user, None, fx.session, None)
        .await
        .unwrap_err();
    // The Bind refusal (future/0049) fires before the sandbox id is
    // even allocated — so no VMM was spawned and no row was written.
    assert!(
        matches!(&err, proxenos_sandbox::SandboxError::FeatureUnsupported(m) if m.contains("0049")),
        "expected a future/0049 Bind refusal, got {err:?}"
    );
    assert!(
        fx.store
            .list_active_native_linux_vm()
            .await
            .unwrap()
            .is_empty(),
        "a refused Bind create must leave no row"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reconcile_orphans_a_stale_row_without_killing() {
    let fx = build_fixture().await;
    // A row whose handle names a long-dead pid (pid 2 = kthreadd; its
    // start time will not match `fc_2_1`), so reconcile orphans it
    // WITHOUT a kill (identity mismatch → straight to orphan).
    insert_vm_row(&fx, "fc_2_1").await;
    let report = fx.backend.reconcile_at_startup().await.unwrap();
    assert_eq!(report.probed, 1);
    assert_eq!(report.orphaned_terminated, 1);
    assert!(
        fx.store
            .list_active_native_linux_vm()
            .await
            .unwrap()
            .is_empty(),
        "the stale row must be orphaned"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reconcile_kills_a_surviving_vmm_process_group() {
    let fx = build_fixture().await;

    // Spawn a fake VMM DIRECTLY (owned by this test process, its own
    // group) to stand in for a VMM that survived a daemon crash (spike
    // S5). The test owns the Child, so it can reap deterministically
    // after reconcile kills it — no zombie ambiguity.
    let api = fx.state_dir.join("survivor-api.sock");
    let mut child = std::process::Command::new(FAKE_VMM)
        .arg("--api-sock")
        .arg(&api)
        .process_group(0)
        .spawn()
        .expect("spawn survivor fake VMM");
    let pid = child.id() as i32;
    let starttime = wait_starttime(pid).await.expect("survivor /proc readable");
    let handle = FcHandle { pid, starttime };
    assert!(handle.identity_matches());

    insert_vm_row(&fx, &handle.format()).await;

    let report = fx.backend.reconcile_at_startup().await.unwrap();
    assert_eq!(report.orphaned_terminated, 1);

    // reconcile killpg'd the group; reap our owned child and confirm it
    // died by SIGKILL.
    let status = child.wait().expect("reap the killed survivor");
    assert_eq!(
        status.signal(),
        Some(9),
        "reconcile must SIGKILL the surviving VMM group"
    );
    assert!(
        fx.store
            .list_active_native_linux_vm()
            .await
            .unwrap()
            .is_empty(),
        "the row must be orphaned after the kill"
    );
}

/// Poll `/proc/<pid>/stat` field 22 until it is readable.
async fn wait_starttime(pid: i32) -> Option<u64> {
    for _ in 0..100 {
        if let Some(s) = read_proc_starttime(pid) {
            return Some(s);
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    None
}

/// Insert a minimal `native_linux_vm` sandbox row with the given
/// backend handle, FK-satisfied by the fixture's user/session/cap.
async fn insert_vm_row(fx: &Fixture, handle: &str) {
    let now = OffsetDateTime::now_utc();
    let record = SandboxRecord {
        sandbox: Sandbox {
            id: SandboxId(Uuid::new_v4()),
            kind: SandboxKind::NativeLinuxVm,
            name: "rec".into(),
            owner_user: fx.user,
            owning_task: None,
            created_by_session: fx.session,
            authorizing_capability: fx.cap_id,
            created_at: now,
            terminated_at: None,
            termination_reason: None,
            limits: limits(),
        },
        spec_payload: vec![],
        limits_payload: vec![],
        wasm_module_id: None,
        backend_handle: Some(handle.to_string()),
        effective_cpu_millicores: 1000,
        label: "rec".into(),
        network_policy_capability_id: None,
        network_policy_blob: None,
    };
    fx.store.insert_sandbox(&record).await.unwrap();
}
