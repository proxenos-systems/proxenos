// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Hermetic tests for [`FirecrackerBackend`] (byzantion/8.1, ADR 0023)
//! — NO KVM, NO real VMM. A stand-in `firecracker` binary
//! (`fc-fake-vmm`, located via `CARGO_BIN_EXE_fc-fake-vmm`) binds the
//! API socket and answers `204`, so the REAL spawn → own-pgid →
//! handle-capture → mux-bind (bind-before-start) → five-PUT-configure →
//! killpg-reap lifecycle runs on any Linux host, including the
//! hosted CI lane. The full guest handshake over the real vsock
//! mux (happy path) and the daemon-crash orphan-survival case are the
//! env-gated Odin live lane.
//!
//! Everything here shares the crate's real `Store`/`AuditLog`/
//! `IdentityStore`/`CapabilityEngineImpl`/`BrokerImpl(MemoryBackend)`.

#![cfg(target_os = "linux")]

use prost::Message;
use proxenos_audit::{AuditEntry, AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    AllowedDestination, CapabilityBinding, CapabilityCheckPass, CapabilityEngine,
    CapabilityEngineImpl, CapabilityGrant, CheckContext, DnsHostPattern, NetworkPolicy, Protocol,
};
use proxenos_credentials::BrokerImpl;
use proxenos_credentials::backend::MemoryBackend;
use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
use proxenos_ipc::Connection;
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc;
use proxenos_sandbox::agent::{AgentChannelHandle, AgentConnectionSink, AgentScope};
use proxenos_sandbox::backend::firecracker::{
    FcHandle, FirecrackerBackendDeps, read_proc_starttime,
};
use proxenos_sandbox::backend::kernel_features::{LandlockSupport, probe_landlock_support};
use proxenos_sandbox::backend::{FirecrackerBackend, NativeSandboxBackend};
use proxenos_sandbox::egress::EgressProxy;
use proxenos_sandbox::inference::{
    BoxedInferenceStream, InferenceChannelHandle, InferenceConnectionSink,
};
use proxenos_sandbox::{
    Attribution, EnvEntry, EnvValue, ExecCommand, ExecutionReport, Mount, NetworkingMode,
    ResourceLimits, Sandbox, SandboxKind, SandboxKindRequest, SandboxRecord, SandboxSpec,
    SandboxStore, TerminationReason, WasiFeatures,
};
use proxenos_store::Store;
use proxenos_types::{SandboxId, SessionId, UserId};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use time::OffsetDateTime;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UnixStream};
use uuid::Uuid;

/// Path to the fake-VMM helper binary (cargo sets this for
/// integration tests of this crate).
const FAKE_VMM: &str = env!("CARGO_BIN_EXE_fc-fake-vmm");

/// Two real `ssh-keygen -t ed25519` public lines (the ssh_plumbing
/// fixtures') for the fixture's operator known_hosts.
const GITHUB_KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
const GITLAB_KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMHcmTMk+mN+A3ncWSLOU68/cBwjsoR+YvcVl3EoEpOw";

struct Fixture {
    _tmp: TempDir,
    state_dir: PathBuf,
    backend: Arc<FirecrackerBackend>,
    store: Arc<SandboxStore>,
    capabilities: Arc<dyn CapabilityEngine>,
    audit: Arc<dyn AuditLog>,
    user: UserId,
    session: SessionId,
    cap_id: proxenos_types::CapabilityId,
    /// The egress proxy the backend was wired with (byzantion/8.4
    /// fixtures), for registration/lifecycle assertions.
    egress: Option<Arc<EgressProxy>>,
    /// The recording inference sink (byzantion/8.4 fixtures), for
    /// `open`-call + delivered-stream assertions.
    sink: Option<Arc<RecordingSink>>,
    /// The stub agent sink (gortyn/3.3 fixtures), for scope assertions.
    agent: Option<Arc<StubAgentSink>>,
}

/// The shared dep set behind every fixture flavor — hermetic, wired
/// (byzantion/8.4), and live. One struct instead of a 13-positional
/// signature.
struct FixtureDeps {
    tmp: TempDir,
    state_dir: PathBuf,
    sandbox_store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    broker: Arc<BrokerImpl>,
    capabilities: Arc<dyn CapabilityEngine>,
    user: UserId,
    session: SessionId,
    cap_id: proxenos_types::CapabilityId,
    guest_kernel: PathBuf,
    guest_rootdisk: PathBuf,
    /// The operator known_hosts sources (gortyn/3.3): one file in the
    /// state dir vouching for `github.com`, so a `DnsAllowList` create
    /// derives a non-empty trust store.
    operator_known_hosts: Vec<PathBuf>,
}

/// Build the hermetic dep set: real `Store`/audit/identity/engine/
/// broker over a tempdir, dummy guest artifacts the fake VMM never
/// reads (it 204s /boot-source and /drives/rootfs).
async fn build_deps() -> FixtureDeps {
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
            CapabilityGrant::sandbox_lifecycle_all(),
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

    let guest_kernel = state_dir.join("vmlinux");
    let guest_rootdisk = state_dir.join("rootdisk.ext4");
    std::fs::write(&guest_kernel, b"fake").unwrap();
    std::fs::write(&guest_rootdisk, b"fake").unwrap();
    let known_hosts = state_dir.join("operator_known_hosts");
    std::fs::write(
        &known_hosts,
        format!("github.com {GITHUB_KEY}\ngitlab.com {GITLAB_KEY}\n"),
    )
    .unwrap();

    FixtureDeps {
        tmp,
        state_dir,
        sandbox_store,
        audit,
        attribution,
        broker,
        capabilities,
        user: user.id,
        session: session.id,
        cap_id: cap.id,
        guest_kernel,
        guest_rootdisk,
        operator_known_hosts: vec![known_hosts],
    }
}

async fn build_fixture() -> Fixture {
    build_fixture_with(
        build_deps().await,
        PathBuf::from(FAKE_VMM),
        None,
        None,
        None,
        probe_landlock_support(),
    )
}

/// [`build_fixture`] with the Landlock answer forced through the backend's
/// `new_with_landlock` seam, so the writable-`Bind` create gate can be
/// exercised in BOTH directions on any Linux host — the probe otherwise
/// reports only whatever the running kernel happens to be.
///
/// Forcing [`LandlockSupport::Enforcing`] serves nothing unconfined even on
/// a Landlock-less host: no guest runs behind the fake VMM, and where a test
/// dials a share's mux itself, the serving thread closes the connection when
/// it cannot arm Landlock.
async fn build_fixture_with_landlock(landlock: LandlockSupport) -> Fixture {
    build_fixture_with(
        build_deps().await,
        PathBuf::from(FAKE_VMM),
        None,
        None,
        None,
        landlock,
    )
}

/// The byzantion/8.4 wired fixture: the fake VMM plus a REAL
/// [`EgressProxy`] (over the same engine/audit/attribution/store as
/// the backend — the daemon's composition) and a [`RecordingSink`]
/// standing in for the daemon's endpoint sink.
async fn build_wired_fixture() -> Fixture {
    let deps = build_deps().await;
    // The loopback seam (future/0158): the egress test tunnels to a
    // `127.0.0.1` echo server, which the address floor otherwise refuses.
    let egress = Arc::new(
        EgressProxy::new(
            deps.capabilities.clone(),
            deps.audit.clone(),
            deps.sandbox_store.clone(),
        )
        .with_loopback_upstream_for_tests(),
    );
    let sink = Arc::new(RecordingSink::default());
    build_fixture_with(
        deps,
        PathBuf::from(FAKE_VMM),
        Some(egress),
        Some(sink),
        None,
        probe_landlock_support(),
    )
}

/// gortyn/3.3 P3-30b: the fake VMM plus a [`StubAgentSink`] whose
/// `available()` answer is `available` — the create-time gate reads it.
async fn build_agent_fixture(available: bool) -> Fixture {
    build_fixture_with(
        build_deps().await,
        PathBuf::from(FAKE_VMM),
        None,
        None,
        Some(Arc::new(StubAgentSink::new(available))),
        probe_landlock_support(),
    )
}

/// gortyn/4.3: a seat with NO local upstream but a configured mesh — the one
/// that must ADMIT a forwarding create and still refuse a local one.
async fn build_mesh_agent_fixture() -> Fixture {
    build_fixture_with(
        build_deps().await,
        PathBuf::from(FAKE_VMM),
        None,
        None,
        Some(Arc::new(StubAgentSink::wired(false, true))),
        probe_landlock_support(),
    )
}

/// Assemble a [`Fixture`] from a dep set + the VMM binary and the
/// optional byzantion/8.4 data-plane deps. Shared by the hermetic
/// [`build_fixture`]/[`build_wired_fixture`] (fake VMM) and the
/// env-gated [`build_live_fixture`] (real firecracker + a real
/// Odin-built guest image).
fn build_fixture_with(
    deps: FixtureDeps,
    firecracker_binary: PathBuf,
    egress: Option<Arc<EgressProxy>>,
    sink: Option<Arc<RecordingSink>>,
    agent: Option<Arc<StubAgentSink>>,
    landlock: LandlockSupport,
) -> Fixture {
    // Mirror the daemon composition: share admission is intentionally derived
    // from the actual soft limit after the best-effort raise, not the login
    // session's often-low default.
    proxenos_sandbox::backend::raise_nofile_soft_limit();
    let backend = Arc::new(FirecrackerBackend::new_with_landlock(
        FirecrackerBackendDeps {
            state_dir: deps.state_dir.clone(),
            store: deps.sandbox_store.clone(),
            audit: deps.audit.clone(),
            attribution: deps.attribution,
            broker: deps.broker,
            firecracker_binary,
            guest_kernel: deps.guest_kernel,
            guest_rootdisk: deps.guest_rootdisk,
            operator_known_hosts: deps.operator_known_hosts,
            seat_pins: None,
            egress: egress.clone(),
            inference: sink.clone().map(|s| s as Arc<dyn InferenceConnectionSink>),
            agent: agent.clone().map(|s| s as Arc<dyn AgentConnectionSink>),
        },
        landlock,
    ));

    Fixture {
        _tmp: deps.tmp,
        state_dir: deps.state_dir,
        backend,
        store: deps.sandbox_store,
        capabilities: deps.capabilities,
        audit: deps.audit,
        user: deps.user,
        session: deps.session,
        cap_id: deps.cap_id,
        egress,
        sink,
        agent,
    }
}

/// Test double for the daemon's inference sink: records each `open`
/// and hands the test the receiver half of the channel, so a test can
/// assert both the gate (`open` called iff `Mount::InferenceSocket`)
/// and the delivered bytes.
#[derive(Default)]
struct RecordingSink {
    #[allow(clippy::type_complexity)]
    opened: std::sync::Mutex<Vec<(SandboxId, tokio::sync::mpsc::Receiver<BoxedInferenceStream>)>>,
}

impl RecordingSink {
    fn opened_ids(&self) -> Vec<SandboxId> {
        self.opened
            .lock()
            .unwrap()
            .iter()
            .map(|(id, _)| *id)
            .collect()
    }

    fn take_receiver(
        &self,
        id: SandboxId,
    ) -> Option<tokio::sync::mpsc::Receiver<BoxedInferenceStream>> {
        let mut opened = self.opened.lock().unwrap();
        let idx = opened.iter().position(|(i, _)| *i == id)?;
        Some(opened.remove(idx).1)
    }
}

impl InferenceConnectionSink for RecordingSink {
    fn open(&self, sandbox_id: SandboxId) -> InferenceChannelHandle {
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        self.opened.lock().unwrap().push((sandbox_id, rx));
        InferenceChannelHandle::new(tx)
    }
}

/// Test double for the daemon's SSH-agent door (gortyn/3.3 P3-30b):
/// `available` answers per PLANE and records every argument it was asked
/// with — the pin that this backend hands the MOUNT's forward target
/// through rather than inventing one (gortyn/4.3); `open` / `open_forward`
/// record each scope and hand back a handle over a channel nobody drains
/// (the fake VMM never dials the mux, so nothing is ever pushed). `open`
/// also KEEPS the refusal notice the backend hands it (gortyn/6.2), so the
/// live notice pin can publish through it exactly as the daemon's door
/// would; keeping it keeps the slot's sender alive for the sandbox's life.
struct StubAgentSink {
    upstream: bool,
    mesh: bool,
    asked: std::sync::Mutex<Vec<Option<String>>>,
    opened: std::sync::Mutex<Vec<AgentScope>>,
    forwarded: std::sync::Mutex<Vec<(AgentScope, proxenos_sandbox::agent::AgentForwardScope)>>,
    notices: std::sync::Mutex<Vec<(SandboxId, proxenos_sandbox::agent::RefusalNotice)>>,
}

impl StubAgentSink {
    fn new(available: bool) -> Self {
        Self::wired(available, false)
    }

    fn wired(upstream: bool, mesh: bool) -> Self {
        Self {
            upstream,
            mesh,
            asked: std::sync::Mutex::new(Vec::new()),
            opened: std::sync::Mutex::new(Vec::new()),
            forwarded: std::sync::Mutex::new(Vec::new()),
            notices: std::sync::Mutex::new(Vec::new()),
        }
    }

    fn asked(&self) -> Vec<Option<String>> {
        self.asked.lock().unwrap().clone()
    }

    /// The notice the backend handed this sandbox's door at create.
    fn notice_of(&self, id: SandboxId) -> proxenos_sandbox::agent::RefusalNotice {
        self.notices
            .lock()
            .unwrap()
            .iter()
            .find(|(sandbox, _)| *sandbox == id)
            .map(|(_, notice)| notice.clone())
            .expect("the backend handed this sandbox's door its notice")
    }
}

impl AgentConnectionSink for StubAgentSink {
    fn available(&self, forward_target: Option<&str>) -> bool {
        self.asked
            .lock()
            .unwrap()
            .push(forward_target.map(str::to_string));
        match forward_target {
            None => self.upstream,
            Some(_) => self.mesh,
        }
    }
    fn open(
        &self,
        scope: AgentScope,
        notice: proxenos_sandbox::agent::RefusalNotice,
    ) -> AgentChannelHandle {
        self.opened.lock().unwrap().push(scope);
        self.notices.lock().unwrap().push((scope.sandbox, notice));
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        AgentChannelHandle::new(tx, tokio_util::sync::CancellationToken::new())
    }
    fn open_forward(
        &self,
        scope: AgentScope,
        forward: proxenos_sandbox::agent::AgentForwardScope,
    ) -> AgentChannelHandle {
        self.forwarded.lock().unwrap().push((scope, forward));
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        AgentChannelHandle::new(tx, tokio_util::sync::CancellationToken::new())
    }
}

/// The env-gated live-lane fixture (Odin): a REAL `firecracker` binary + a
/// REAL guest image (`vmlinux` + `rootdisk.ext4`), returned iff
/// `PROXENOS_LIVE_FIRECRACKER_TESTS=1` AND the three artifact env vars point at
/// existing files. `None` skips the test (the AVF-idiom gate); past the opt-in,
/// a give-up goes through [`defer_live_firecracker`]. The artifact
/// env vars are TEST inputs only — the daemon reads the embedded, digest-pinned
/// image (byzantion/8.2); the backend takes plain paths, so a live test sources
/// them however it likes.
async fn build_live_fixture() -> Option<Fixture> {
    build_live_fixture_with(None).await
}

/// A live-fixture give-up AFTER the opt-in (an unset or missing VMM, kernel
/// or rootdisk): a failure under `PROXENOS_REQUIRE_LIVE_SANDBOX` (ci.yml's
/// Firecracker live-tier step), else a `DEFERRED[live-sandbox]` skip line: the
/// daemon suites' `defer_live_sandbox` shape, but with no test name. The
/// opt-in itself never comes here: the workspace test step sets the switch
/// without the opt-in, hosted runners included, and there these tests must
/// still skip.
#[track_caller]
fn defer_live_firecracker(why: &str) {
    let required = std::env::var_os("PROXENOS_REQUIRE_LIVE_SANDBOX").is_some();
    match live_give_up(required, why) {
        Ok(line) => eprintln!("{line}"),
        Err(refusal) => panic!("{refusal}"),
    }
}

/// [`defer_live_firecracker`]'s decision: the skip line, or the failure where a
/// live run is `required`.
fn live_give_up(required: bool, why: &str) -> Result<String, String> {
    if required {
        Err(format!(
            "PROXENOS_REQUIRE_LIVE_SANDBOX is set, but the Firecracker live fixture could not \
             be built: {why}"
        ))
    } else {
        Ok(format!(
            "skipping firecracker live test: DEFERRED[live-sandbox]: {why}"
        ))
    }
}

/// `future/0299`: a give-up fails the test where live runs are required, and
/// is a greppable deferral elsewhere.
#[test]
fn a_required_live_give_up_is_a_failure() {
    assert_eq!(
        live_give_up(false, "no guest"),
        Ok("skipping firecracker live test: DEFERRED[live-sandbox]: no guest".to_string())
    );
    assert_eq!(
        live_give_up(true, "no guest"),
        Err(
            "PROXENOS_REQUIRE_LIVE_SANDBOX is set, but the Firecracker live fixture could not \
             be built: no guest"
                .to_string()
        )
    );
}

/// The existing file `name` points at, or `None` after
/// [`defer_live_firecracker`] (which fails the test under the switch).
#[track_caller]
fn live_artifact(name: &str) -> Option<PathBuf> {
    let Some(p) = std::env::var_os(name).map(PathBuf::from) else {
        defer_live_firecracker(&format!("{name} is unset"));
        return None;
    };
    if !p.exists() {
        defer_live_firecracker(&format!("{name} = {} does not exist", p.display()));
        return None;
    }
    Some(p)
}

/// [`build_live_fixture`] with an agent sink wired into the backend, for the
/// live refusal-notice pin (gortyn/6.2).
async fn build_live_fixture_with(agent: Option<Arc<StubAgentSink>>) -> Option<Fixture> {
    if std::env::var_os("PROXENOS_LIVE_FIRECRACKER_TESTS").is_none() {
        eprintln!(
            "skipping firecracker live test: set PROXENOS_LIVE_FIRECRACKER_TESTS=1 \
             (boots a real Firecracker micro-VM; needs /dev/kvm + firecracker + a \
             built guest image)."
        );
        return None;
    }
    // A live test that fails then shows its guest's boot: the backend logs each
    // console line, with the time it read it, and nextest prints what a failed
    // test logged (owed/release-readiness/t13/199).
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_test_writer()
        .try_init();
    let binary = live_artifact("PROXENOS_FIRECRACKER_BINARY")?;
    let guest_kernel = live_artifact("PROXENOS_FIRECRACKER_GUEST_KERNEL")?;
    let guest_rootdisk = live_artifact("PROXENOS_FIRECRACKER_GUEST_ROOTDISK")?;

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
            username: "fc-live".into(),
            display_name: "U".into(),
        })
        .await
        .unwrap();
    let session = identity
        .open_session(
            &user,
            ClientInfo {
                name: "fc-live".into(),
                version: "0".into(),
                host: "odin".into(),
            },
        )
        .await
        .unwrap();
    let capabilities: Arc<dyn CapabilityEngine> =
        Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
    let cap = capabilities
        .issue(
            CapabilityGrant::sandbox_lifecycle_all(),
            CapabilityBinding::Session(session.id),
            user.id,
            session.id,
            Some(OffsetDateTime::now_utc() + time::Duration::hours(1)),
            "test.fc_live".into(),
        )
        .await
        .unwrap();
    let broker = Arc::new(BrokerImpl::new(
        pool.clone(),
        Box::new(MemoryBackend::new()),
        capabilities.clone(),
        audit.clone(),
    ));

    let deps = FixtureDeps {
        tmp,
        state_dir,
        sandbox_store,
        audit,
        attribution,
        broker,
        capabilities,
        user: user.id,
        session: session.id,
        cap_id: cap.id,
        guest_kernel,
        guest_rootdisk,
        operator_known_hosts: Vec::new(),
    };
    // byzantion/8.4: the live lane runs data-plane-wired, like the
    // daemon — a REAL EgressProxy (the live egress arms tunnel real
    // CONNECTs through it) + the recording sink.
    let egress = Arc::new(EgressProxy::new(
        deps.capabilities.clone(),
        deps.audit.clone(),
        deps.sandbox_store.clone(),
    ));
    let sink = Arc::new(RecordingSink::default());
    Some(build_fixture_with(
        deps,
        binary,
        Some(egress),
        Some(sink),
        agent,
        probe_landlock_support(),
    ))
}

impl Fixture {
    async fn mint_pass(&self) -> CapabilityCheckPass {
        self.try_mint_pass().await.unwrap()
    }

    async fn try_mint_pass(&self) -> Result<CapabilityCheckPass, String> {
        self.capabilities
            .check(
                self.cap_id,
                &CapabilityGrant::sandbox_lifecycle_all(),
                CheckContext {
                    calling_task: None,
                    calling_session: Some(self.session),
                    calling_sandbox: None,
                    operation_summary: "test.fc".into(),
                },
            )
            .await
            .map_err(|e| format!("{e:?}"))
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
        recipe_id: String::new(),
        recipe_content_hash: String::new(),
        name_hint: "fc".into(),
    }
}

/// A live-lane spec: more memory + PID headroom than the hermetic
/// [`native_vm_spec`] (whose limits the fake VMM ignores), so a real glibc
/// Node harness + its libuv threadpool have room. 512 MB VM RAM; the RO
/// rootdisk is demand-paged (not RAM-resident).
fn live_vm_spec() -> SandboxSpec {
    SandboxSpec {
        limits: ResourceLimits {
            memory_bytes: 512 * 1024 * 1024,
            cpu_millicores: 2000,
            pids_max: Some(256),
            wall_time: Duration::from_secs(120),
            wasm_fuel: None,
            wasm_epoch_deadline_ms: None,
        },
        ..native_vm_spec()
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
    // M6 acceptance: capture BEFORE create so the accept loops this sandbox
    // spawns are outside the baseline.
    let baseline = crate::lifecycle_parity::TaskBaseline::capture().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            dns_spec(github_policy()),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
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

    // The fake guest never handshakes, so the files are still queued.
    // This positive control keeps the teardown observation non-vacuous.
    assert!(
        fx.backend
            .teardown_snapshot(sandbox.id)
            .await
            .pending_client_files,
        "DnsAllowList create must retain client files until a handshake"
    );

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
    // future/0088: the row closes on the observation — destroy waited for
    // the VMM to die (a zombie counts; the supervisor reaps) — so the
    // reason is the kill it issued, never a guess.
    assert_eq!(
        record.sandbox.termination_reason,
        Some(proxenos_sandbox::TerminationReason::Killed { signal: 9 })
    );
    // The per-sandbox socket dir is cleaned up.
    assert!(!dir.exists(), "the sandbox dir must be removed on destroy");

    // M6 acceptance (repo-correctness hardening): the cross-backend parity
    // clause. This is the tier that is HERMETIC — the fake VMM needs no KVM
    // and no guest image — so this arm runs in the everyday gate on every
    // Linux host, and the parity assertion is never entirely unexercised.
    crate::lifecycle_parity::assert_torn_down(&*fx.backend, sandbox.id).await;
    baseline.assert_returned("native_linux_vm").await;
}

/// future/0155: a create whose `sandbox.created` append fails AFTER the VMM is
/// running, the row is inserted and the egress policy is registered tears the
/// sandbox down — the caller gets `Err` and never learns the id, so a survivor
/// would be unlisted to it. Pre-fix the append's `?` returned with the VMM
/// alive, the row ACTIVE, the policy registered and every accept loop running.
///
/// The rollback is `destroy()`'s own gated close: the VMM is killed and
/// observed dead, the row closes `Killed { 9 }`, every per-sandbox map entry
/// and task is released, and no terminal event is appended (the store just
/// refused one; there is no `sandbox.created` for it to close).
///
/// Discrimination: with the rollback removed from `create`'s append arm, the
/// row reads ACTIVE and the VMM survives.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_created_append_tears_the_sandbox_down() {
    let mut deps = build_deps().await;
    deps.audit = Arc::new(crate::lifecycle_parity::RefusesCreated(deps.audit.clone()));
    let egress = Arc::new(EgressProxy::new(
        deps.capabilities.clone(),
        deps.audit.clone(),
        deps.sandbox_store.clone(),
    ));
    let fx = build_fixture_with(
        deps,
        PathBuf::from(FAKE_VMM),
        Some(egress),
        None,
        None,
        probe_landlock_support(),
    );
    let policy = github_policy();
    let np_cap = issue_network_policy_cap(&fx, &policy).await;
    let baseline = crate::lifecycle_parity::TaskBaseline::capture().await;

    let err = fx
        .backend
        .create(
            fx.mint_pass().await,
            dns_spec(policy),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap),
                ssh_dial: None,
            },
        )
        .await
        .expect_err("the sandbox.created append was refused");
    assert!(err.to_string().contains("audit append"), "{err}");

    let rows = fx.store.list_sandboxes(fx.user, true).await.unwrap();
    assert_eq!(rows.len(), 1, "the create inserted exactly one row");
    let record = &rows[0];
    let id = record.sandbox.id;
    let handle = FcHandle::parse(record.backend_handle.as_deref().unwrap()).unwrap();
    let vmm_gone = wait_pid_gone(handle.pid, Duration::from_secs(5)).await;
    if !vmm_gone {
        // A red run must not leave the fake VMM's group behind.
        let _ = rustix::process::kill_process_group(
            rustix::process::Pid::from_raw(handle.pid).unwrap(),
            rustix::process::Signal::KILL,
        );
    }
    assert!(vmm_gone, "the VMM must be dead and reaped");
    assert_eq!(
        record.sandbox.termination_reason,
        Some(TerminationReason::Killed { signal: 9 }),
        "the rollback closes the row on its observation"
    );
    assert!(
        !fx.state_dir.join("fc").join(id.to_string()).exists(),
        "the sandbox dir must be removed"
    );
    crate::lifecycle_parity::assert_torn_down(&*fx.backend, id).await;
    baseline.assert_returned("native_linux_vm rollback").await;
    for kind in [
        "sandbox.created",
        "sandbox.destroyed",
        "sandbox.unexpected_termination",
    ] {
        assert!(
            entries_of_kind(&fx.audit, kind).await.is_empty(),
            "no {kind} for a rolled-back create"
        );
    }
}

/// A VMM refusal happens after the files were queued but before the row
/// exists. The fake records the exact ID outside the directory rollback
/// removes, so the observation can detect a leaked pre-start map entry.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_api_failure_discards_pending_client_files() {
    let fx = build_fixture().await;
    std::fs::write(fx.state_dir.join("fc-fake-vmm-refuse-start"), b"").unwrap();
    let error = fx
        .backend
        .create(
            fx.mint_pass().await,
            dns_spec(github_policy()),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect_err("the fake VMM refuses InstanceStart");
    assert!(error.to_string().contains("500"), "{error}");
    let id = std::fs::read_to_string(fx.state_dir.join("fc-fake-vmm-refused-sandbox"))
        .expect("the failure reached InstanceStart with an attributed sandbox ID");
    let sandbox_id = SandboxId(Uuid::parse_str(&id).unwrap());
    crate::lifecycle_parity::assert_torn_down(&*fx.backend, sandbox_id).await;
    assert!(fx.store.get_sandbox(sandbox_id).await.unwrap().is_none());
    assert!(!fx.state_dir.join("fc").join(id).exists());
}

/// An unobserved exit before the handshake must clear the same queued
/// files as explicit destroy, through the supervisor's own cleanup path.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn supervisor_discards_pending_client_files_before_handshake() {
    let fx = build_fixture().await;
    let baseline = crate::lifecycle_parity::TaskBaseline::capture().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            dns_spec(github_policy()),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .unwrap();
    assert!(
        fx.backend
            .teardown_snapshot(sandbox.id)
            .await
            .pending_client_files,
        "the fake guest must still have queued files before its unobserved exit"
    );
    let record = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    let handle = FcHandle::parse(record.backend_handle.as_deref().unwrap()).unwrap();
    assert!(handle.identity_matches(), "signal only this fixture's VMM");
    rustix::process::kill_process_group(
        rustix::process::Pid::from_raw(handle.pid).unwrap(),
        rustix::process::Signal::TERM,
    )
    .unwrap();
    // The audit is emitted after map cleanup and the terminal row update.
    wait_for_kind(&fx.audit, "sandbox.unexpected_termination").await;
    crate::lifecycle_parity::assert_torn_down(&*fx.backend, sandbox.id).await;
    assert!(
        fx.store
            .get_sandbox(sandbox.id)
            .await
            .unwrap()
            .unwrap()
            .sandbox
            .terminated_at
            .is_some()
    );
    assert!(wait_pid_gone(handle.pid, Duration::from_secs(5)).await);
    baseline.assert_returned("native_linux_vm supervisor").await;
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
            proxenos_sandbox::EgressCapabilities::default(),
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

/// The guest's root drive is attached read-only: with a writable one, a guest
/// could change the image that every other sandbox boots from.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_attaches_the_root_drive_read_only() {
    let fx = build_fixture().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create over the fake VMM");
    let capture = capture_of(&fx, sandbox.id);
    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
        .await
        .unwrap();
    let drive = serde_json::json!({
        "drive_id": "rootfs",
        "path_on_host": fx.state_dir.join("rootdisk.ext4"),
        "is_root_device": true,
        "is_read_only": true,
    });
    assert!(capture.contains(&drive.to_string()), "captured:\n{capture}");
    assert_eq!(capture.matches("PUT /drives/").count(), 1, "{capture}");
}

/// Every socket that the backend binds for a guest is the owner's only.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_mux_sockets_are_the_owners_only() {
    use std::os::unix::fs::PermissionsExt;
    let fx = build_agent_fixture(true).await;
    let cap = proxenos_types::CapabilityId(Uuid::new_v4());
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            agent_spec(Some(cap)),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create over the fake VMM");
    let modes = [52000u32, 52001, 52002, 52007].map(|port| {
        let mode = std::fs::metadata(mux_path(&fx, sandbox.id, port))
            .unwrap()
            .permissions()
            .mode();
        (port, mode & 0o777)
    });
    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
        .await
        .unwrap();
    assert_eq!(
        modes,
        [
            (52000, 0o600),
            (52001, 0o600),
            (52002, 0o600),
            (52007, 0o600)
        ]
    );
}

/// A credential in the request reaches neither the VMM nor the broker during
/// create: the handle here does not exist, so a create that resolved it would
/// fail. It waits for the handshake, and nothing about it is in what the VMM
/// was sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_neither_resolves_a_credential_nor_shows_it_to_the_vmm() {
    let fx = build_fixture().await;
    let handle_id = proxenos_types::HandleId(Uuid::new_v4());
    let mut spec = native_vm_spec();
    spec.env.push(EnvEntry {
        name: "API_TOKEN".into(),
        value: EnvValue::Credential {
            handle_id,
            operation: proxenos_capabilities::CredentialOperation::EnvInject("API_TOKEN".into()),
        },
    });
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create over the fake VMM");
    let capture = capture_of(&fx, sandbox.id);
    let waits = fx
        .backend
        .teardown_snapshot(sandbox.id)
        .await
        .pending_credentials;
    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
        .await
        .unwrap();
    assert!(waits, "the credential waits for the handshake");
    assert!(
        capture.contains("proxenos.seccomp=allowlist"),
        "instrument: the command line was captured"
    );
    assert!(!capture.contains("API_TOKEN"), "captured:\n{capture}");
    assert!(!capture.contains(&handle_id.to_string()), "{capture}");
}

/// A VM gets no network device, whatever its networking mode: its only way out
/// is the proxy over vsock. And it gets the CPU count and the memory that the
/// spec asks for.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_sends_no_network_device_and_the_machine_that_was_asked_for() {
    let fx = build_wired_fixture().await;
    let policy = localhost_policy(443);
    let np_cap = issue_network_policy_cap(&fx, &policy).await;
    for networking in [
        NetworkingMode::None,
        NetworkingMode::DaemonOnly,
        NetworkingMode::DnsAllowList(policy),
    ] {
        let network_policy =
            matches!(networking, NetworkingMode::DnsAllowList(_)).then_some(np_cap);
        let mut spec = native_vm_spec();
        spec.networking = networking.clone();
        spec.limits.cpu_millicores = 2000;
        spec.limits.memory_bytes = 256 * 1024 * 1024;
        let sandbox = fx
            .backend
            .create(
                fx.mint_pass().await,
                spec,
                fx.user,
                None,
                fx.session,
                proxenos_sandbox::EgressCapabilities {
                    network_policy,
                    ssh_dial: None,
                },
            )
            .await
            .expect("create over the fake VMM");
        let capture = capture_of(&fx, sandbox.id);
        fx.backend
            .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
            .await
            .unwrap();
        assert!(
            !capture.contains("/network-interfaces"),
            "{networking:?}:\n{capture}"
        );
        assert!(
            capture.contains("PUT /machine-config ")
                && capture.contains("\"vcpu_count\":2")
                && capture.contains("\"mem_size_mib\":256"),
            "{networking:?}:\n{capture}"
        );
    }
}

/// What the guest is told of the data planes when one of the two halves is
/// missing: an allow-list on a daemon without a proxy, an inference mount
/// without the service, and a mode that allows no destination on a daemon that
/// has the proxy. Each gets no address at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_injects_no_data_plane_env_without_both_halves() {
    let mut inference = native_vm_spec();
    inference.mounts.push(Mount::InferenceSocket);
    let mut daemon_only = native_vm_spec();
    daemon_only.networking = NetworkingMode::DaemonOnly;
    for (case, wired, spec) in [
        (
            "an allow-list without a proxy",
            false,
            dns_spec(github_policy()),
        ),
        ("inference without the service", false, inference),
        ("daemon-only with a proxy", true, daemon_only),
    ] {
        let fx = if wired {
            build_wired_fixture().await
        } else {
            build_fixture().await
        };
        let sandbox = fx
            .backend
            .create(
                fx.mint_pass().await,
                spec,
                fx.user,
                None,
                fx.session,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await
            .expect("create over the fake VMM");
        let capture = capture_of(&fx, sandbox.id);
        fx.backend
            .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
            .await
            .unwrap();
        assert!(capture.contains("PUT /boot-source "), "{case}:\n{capture}");
        for name in [
            "PROXENOS_EGRESS_PROXY",
            "http_proxy",
            "HTTPS_PROXY",
            "PROXENOS_INFERENCE_LISTEN",
        ] {
            assert!(!capture.contains(name), "{case}: {name}\n{capture}");
        }
    }
}

/// A VMM that ends by itself, with nobody having asked for it, is recorded as
/// that, and its folder goes: the supervisor's own teardown, with no destroy.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_vm_that_ends_by_itself_is_graceful_and_leaves_no_folder() {
    let fx = build_fixture().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create over the fake VMM");
    let dir = fx.state_dir.join("fc").join(sandbox.id.to_string());
    std::fs::write(dir.join("fc-fake-vmm-exit"), b"").unwrap();

    let ended = wait_for_kind(&fx.audit, "sandbox.unexpected_termination").await;
    assert_eq!(ended.len(), 1);
    let record = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    assert!(record.sandbox.terminated_at.is_some());
    assert_eq!(
        record.sandbox.termination_reason,
        Some(TerminationReason::Graceful)
    );
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while dir.exists() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "{} stayed",
            dir.display()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    crate::lifecycle_parity::assert_torn_down(&*fx.backend, sandbox.id).await;
}

/// A destroy ends the sandbox's agent loop with the other accept loops.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_destroy_ends_the_agent_loop() {
    let fx = build_agent_fixture(true).await;
    let baseline = crate::lifecycle_parity::TaskBaseline::capture().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            agent_spec(Some(proxenos_types::CapabilityId(Uuid::new_v4()))),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create over the fake VMM");
    UnixStream::connect(mux_path(&fx, sandbox.id, 52007))
        .await
        .expect("instrument: the agent mux is bound");
    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
        .await
        .unwrap();
    baseline.assert_returned("native_linux_vm, agent").await;
}

/// A micro-VM past its wall time is stopped and recorded as that, once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_vm_past_its_wall_time_is_stopped_and_recorded_so() {
    let fx = build_fixture().await;
    let mut spec = native_vm_spec();
    spec.limits.wall_time = Duration::from_millis(500);
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create over the fake VMM");
    let record = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    let handle = FcHandle::parse(record.backend_handle.as_deref().unwrap()).unwrap();

    let ended = wait_for_kind(&fx.audit, "sandbox.unexpected_termination").await;
    assert_eq!(ended.len(), 1);
    let record = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    assert_eq!(
        record.sandbox.termination_reason,
        Some(TerminationReason::WallClockExceeded)
    );
    assert!(!handle.identity_matches(), "the VMM is gone");
    assert!(
        entries_of_kind(&fx.audit, "sandbox.destroyed")
            .await
            .is_empty()
    );
}

/// A create counts the harness image's drive in the command-line budget: the
/// ceiling its refusal names is 35 bytes lower with one. Firecracker appends a
/// token for each device, and would refuse the VM itself where proxd did not.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_counts_the_harness_images_drive_in_the_command_line_budget() {
    let fx = build_fixture().await;
    let images = TempDir::new().unwrap();
    let image = Mount::HarnessImage {
        image: images.path().join("harness_image"),
        guest: "/harness".into(),
    };
    for (mounts, ceiling) in [(vec![], 1952), (vec![image], 1917)] {
        let refused = fx
            .backend
            .create(
                fx.mint_pass().await,
                SandboxSpec {
                    mounts,
                    env: vec![EnvEntry {
                        name: "PAD".into(),
                        value: EnvValue::Literal("a".repeat(2000)),
                    }],
                    ..native_vm_spec()
                },
                fx.user,
                None,
                fx.session,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await
            .expect_err("a line over the ceiling must be refused");
        let wanted = format!("over this backend's {ceiling}-byte ceiling");
        assert!(
            matches!(&refused, proxenos_sandbox::SandboxError::InvalidSpec(m) if m.contains(&wanted)),
            "wanted {wanted:?}, got {refused:?}"
        );
    }
}

// ---------------------------------------------------------------------
// byzantion/8.4 — the egress + inference data planes on the muxes.
// Hermetic: the fake VMM stands in for firecracker; the tests dial the
// per-VM mux sockets exactly as Firecracker's hybrid vsock would
// surface the guest relay/pump dials, against the REAL EgressProxy /
// a recording inference sink.
// ---------------------------------------------------------------------

/// A localhost TCP echo server (the egress_uds.rs idiom): plays the
/// CONNECT destination, echoing bytes until the peer half-closes.
async fn spawn_echo_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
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

/// A policy allowing exactly `localhost:<port>` over HTTPS.
fn localhost_policy(port: u16) -> NetworkPolicy {
    NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("localhost").unwrap(),
                vec![port],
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

/// Issue a session-bound `NetworkPolicy` capability for `policy` — the
/// stand-in for what the create-time gate validates before dispatching
/// a `DnsAllowList` create to the backend.
async fn issue_network_policy_cap(
    fx: &Fixture,
    policy: &NetworkPolicy,
) -> proxenos_types::CapabilityId {
    fx.capabilities
        .issue(
            CapabilityGrant::NetworkPolicy(policy.clone()),
            CapabilityBinding::Session(fx.session),
            fx.user,
            fx.session,
            Some(OffsetDateTime::now_utc() + time::Duration::hours(1)),
            "test.fc_network_policy".into(),
        )
        .await
        .unwrap()
        .id
}

/// [`native_vm_spec`] with a `DnsAllowList` policy.
fn dns_spec(policy: NetworkPolicy) -> SandboxSpec {
    SandboxSpec {
        networking: NetworkingMode::DnsAllowList(policy),
        ..native_vm_spec()
    }
}

/// The per-VM mux socket path for `port`.
fn mux_path(fx: &Fixture, id: SandboxId, port: u32) -> PathBuf {
    fx.state_dir
        .join("fc")
        .join(id.to_string())
        .join(format!("v.sock_{port}"))
}

/// Read the full response head (through the terminating CRLFCRLF, or
/// to EOF) and return the first line — leaves the stream positioned at
/// the start of the tunnel body.
async fn read_status_line(client: &mut UnixStream) -> String {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = client.read(&mut byte).await.unwrap();
        if n == 0 {
            break;
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    text.lines().next().unwrap_or("").to_string()
}

/// One piece of what the in-guest relay sends on a data port; an empty one is
/// the end. The greeting is the first.
fn piece(bytes: &[u8]) -> Vec<u8> {
    [&(bytes.len() as u16).to_be_bytes(), bytes].concat()
}
const GREETING: &[u8] = b"proxenos-pieces/1";

/// Dial the egress mux as the in-guest relay would, send one
/// `CONNECT host:port`, and return the stream + the status line.
async fn connect_mux_and_request(
    mux: &std::path::Path,
    host: &str,
    port: u16,
) -> (UnixStream, String) {
    let mut client = UnixStream::connect(mux).await.unwrap();
    let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    client
        .write_all(&[piece(GREETING), piece(req.as_bytes())].concat())
        .await
        .unwrap();
    let status = read_status_line(&mut client).await;
    (client, status)
}

async fn entries_of_kind(audit: &Arc<dyn AuditLog>, kind: &str) -> Vec<AuditEntry> {
    audit
        .query(AuditQuery {
            event_kind: Some(kind.to_string()),
            ..Default::default()
        })
        .await
        .unwrap()
}

/// Poll until at least one entry of `kind` appears (the proxy audits on
/// a spawned task), or panic after a short timeout.
async fn wait_for_kind(audit: &Arc<dyn AuditLog>, kind: &str) -> Vec<AuditEntry> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let entries = entries_of_kind(audit, kind).await;
        if !entries.is_empty() {
            return entries;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "no `{kind}` audit entry within 5s"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_registers_egress_policy_iff_dns_allowlist() {
    let fx = build_wired_fixture().await;
    let egress = fx.egress.clone().unwrap();

    let policy = localhost_policy(443);
    let np_cap = issue_network_policy_cap(&fx, &policy).await;
    let dns_sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            dns_spec(policy),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap),
                ssh_dial: None,
            },
        )
        .await
        .unwrap();
    assert!(
        egress.is_registered(dns_sandbox.id).await,
        "a DnsAllowList create must register the egress policy"
    );

    let plain = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .unwrap();
    assert!(
        !egress.is_registered(plain.id).await,
        "a NetworkingMode::None create must not register a policy"
    );

    fx.backend
        .destroy(fx.mint_pass().await, dns_sandbox.id, "done".into())
        .await
        .unwrap();
    assert!(
        !egress.is_registered(dns_sandbox.id).await,
        "destroy must unregister the policy"
    );
    fx.backend
        .destroy(fx.mint_pass().await, plain.id, "done".into())
        .await
        .unwrap();
}

/// End-to-end through the REAL proxy over the `_52001` mux: the allow
/// arm tunnels + echoes, the deny arm is refused at the proxy, and the
/// attempt is attributed to THIS sandbox (structural attribution — the
/// per-VM mux is the identity; no handshake).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn egress_mux_serves_connect_allow_and_deny() {
    let fx = build_wired_fixture().await;
    let echo_port = spawn_echo_server().await;
    let policy = localhost_policy(echo_port);
    let np_cap = issue_network_policy_cap(&fx, &policy).await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            dns_spec(policy),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap),
                ssh_dial: None,
            },
        )
        .await
        .unwrap();
    let mux = mux_path(&fx, sandbox.id, 52001);

    // Allow: the policy's one destination tunnels and echoes.
    let (mut client, status) = connect_mux_and_request(&mux, "localhost", echo_port).await;
    assert!(
        status.contains("200"),
        "expected 200 Connection established, got: {status:?}"
    );
    let payload = b"fc egress ping";
    client
        .write_all(&[piece(payload), piece(b"")].concat())
        .await
        .unwrap();
    let mut echoed = Vec::new();
    client.read_to_end(&mut echoed).await.unwrap();
    assert_eq!(&echoed, payload, "echo round-trip mismatch");

    // Deny: a host outside the allow-list is refused at the proxy.
    let (_denied_client, status) = connect_mux_and_request(&mux, "denied.example", 443).await;
    assert!(status.contains("403"), "expected 403, got: {status:?}");

    let attempted = wait_for_kind(&fx.audit, "network.connection_attempted").await;
    assert!(
        attempted.iter().any(|e| {
            let p = audit_proto::NetworkConnectionAttemptedPayload::decode(e.payload.as_slice())
                .unwrap();
            p.sandbox_id == sandbox.id.0.to_string() && p.destination_host == "localhost"
        }),
        "the CONNECT must be attributed to the originating sandbox"
    );
    wait_for_kind(&fx.audit, "network.connection_allowed").await;
    wait_for_kind(&fx.audit, "network.connection_denied").await;

    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "done".into())
        .await
        .unwrap();
}

/// `future/0214` on Firecracker: a `DnsAllowList` create registers a
/// DELIVERING egress notice (the tag-21 slot), so a CONNECT the proxy
/// refuses over the per-VM `_52001` mux answers a status line that names
/// the reason AND points at `/run/proxenos/egress-refusal`. The pointer is
/// read off the wire whole, so a notice that does not deliver (no pointer)
/// or a reworded line fails it.
///
/// The hermetic half of the Firecracker leg: the fake VMM, no KVM, no
/// guest. The live leg (a real guest reading the file) is
/// [`live_a_refused_connect_writes_the_egress_refusal_file_in_the_firecracker_guest`].
/// Prerequisites: Linux (the file's
/// `#![cfg(target_os = "linux")]`) and the crate's `fc-fake-vmm` binary.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_connect_on_firecracker_points_at_the_notice_and_fills_its_slot() {
    let fx = build_wired_fixture().await;
    let policy = localhost_policy(443);
    let np_cap = issue_network_policy_cap(&fx, &policy).await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            dns_spec(policy),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap),
                ssh_dial: None,
            },
        )
        .await
        .unwrap();
    // The fake guest never handshakes, so the create-registered slot is
    // still pending: the only public observation of it.
    assert!(
        fx.backend
            .teardown_snapshot(sandbox.id)
            .await
            .pending_egress_notices,
        "a wired DnsAllowList create must register an egress notice slot"
    );

    let mux = mux_path(&fx, sandbox.id, 52001);
    let (_denied_client, status) = connect_mux_and_request(&mux, "denied.example", 443).await;
    assert_eq!(
        status,
        "HTTP/1.1 403 Forbidden (proxenos: destination_not_in_policy; \
         why: /run/proxenos/egress-refusal)",
        "a refusal on a delivering notice names its reason and the file"
    );

    // The slot holds the line: the guest's handshake takes it as tag 21,
    // the frame the entrypoint installs as the file. Bounded reads, so a
    // missing frame fails at once instead of at the slow-timeout.
    let mut guest = handshake_as_guest(&fx, sandbox.id).await;
    // Ready may be followed by the SSH client files, skipped once; any other
    // frame, a second skip, or no frame within 5 s fails, each by name.
    let mut skipped = 0;
    let notice = loop {
        let frame: proxenos_proto::sandbox_control::SandboxControlFrame =
            tokio::time::timeout(Duration::from_secs(5), guest.recv())
                .await
                .expect("the egress notice frame follows Ready promptly")
                .unwrap()
                .unwrap();
        match frame.body {
            Some(
                proxenos_proto::sandbox_control::sandbox_control_frame::Body::EgressRefusalNotice(
                    n,
                ),
            ) => break String::from_utf8(n.content).unwrap(),
            Some(proxenos_proto::sandbox_control::sandbox_control_frame::Body::SshClientFiles(
                _,
            )) if skipped == 0 => {
                skipped += 1;
                continue;
            }
            other => panic!("expected the tag-21 egress notice, got {other:?}"),
        }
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
        !notice.contains("denied.example"),
        "the notice must never name the refused host, got {notice:?}"
    );
    drop(guest);

    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "done".into())
        .await
        .unwrap();
}

/// `Mount::InferenceSocket` ⇒ `open` called exactly once for this
/// sandbox, and a mux dial-in is pushed through the channel handle —
/// bytes proven both directions.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inference_mux_opens_sink_and_delivers_stream() {
    let fx = build_wired_fixture().await;
    let sink = fx.sink.clone().unwrap();
    let mut spec = native_vm_spec();
    spec.mounts.push(Mount::InferenceSocket);
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .unwrap();

    assert_eq!(
        sink.opened_ids(),
        vec![sandbox.id],
        "create must open the inference channel exactly once, for this sandbox"
    );
    let mut rx = sink.take_receiver(sandbox.id).unwrap();

    let mux = mux_path(&fx, sandbox.id, 52002);
    let mut client = UnixStream::connect(&mux).await.unwrap();
    client
        .write_all(&[piece(GREETING), piece(b"pump->daemon")].concat())
        .await
        .unwrap();
    let mut delivered = rx
        .recv()
        .await
        .expect("the accept loop must push the stream");
    let mut buf = [0u8; 12];
    delivered.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf, b"pump->daemon");
    delivered.write_all(b"daemon->pump").await.unwrap();
    delivered.flush().await.unwrap();
    let mut back = [0u8; 12];
    client.read_exact(&mut back).await.unwrap();
    assert_eq!(&back, b"daemon->pump");

    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "done".into())
        .await
        .unwrap();
}

/// Without the mount the channel is never opened and the `_52002` mux
/// keeps the fail-closed drop loop (the guest sees an immediate EOF).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inference_mux_stays_dropped_without_the_mount() {
    let fx = build_wired_fixture().await;
    let sink = fx.sink.clone().unwrap();
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .unwrap();
    assert!(
        sink.opened_ids().is_empty(),
        "no Mount::InferenceSocket ⇒ the channel must not be opened"
    );

    let mux = mux_path(&fx, sandbox.id, 52002);
    let mut client = UnixStream::connect(&mux).await.unwrap();
    let mut buf = [0u8; 1];
    let n = client.read(&mut buf).await.unwrap();
    assert_eq!(n, 0, "the drop loop must close the connection (EOF)");

    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "done".into())
        .await
        .unwrap();
}

/// The l.540/l.553 guards go live with the wired deps: a gated sandbox
/// gets the proxy env + `NO_PROXY` + the pump listen env on the
/// cmdline; an ungated one gets none of them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_injects_data_plane_env_iff_wired_and_gated() {
    let fx = build_wired_fixture().await;
    let policy = localhost_policy(443);
    let np_cap = issue_network_policy_cap(&fx, &policy).await;
    let mut spec = dns_spec(policy);
    spec.mounts.push(Mount::InferenceSocket);
    let wired = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap),
                ssh_dial: None,
            },
        )
        .await
        .unwrap();
    let capture = std::fs::read_to_string(
        fx.state_dir
            .join("fc")
            .join(wired.id.to_string())
            .join("fc-fake-vmm-capture.log"),
    )
    .unwrap();
    for needle in [
        "PROXENOS_EGRESS_PROXY=127.0.0.2:3128",
        "HTTPS_PROXY=http://127.0.0.2:3128",
        "NO_PROXY=localhost,127.0.0.1,::1",
        "NODE_USE_ENV_PROXY=1",
        "YARN_HTTPS_PROXY=http://127.0.0.2:3128",
        "PROXENOS_INFERENCE_LISTEN=127.0.0.1:52002",
    ] {
        assert!(
            capture.contains(needle),
            "the cmdline must carry {needle}; captured:\n{capture}"
        );
    }

    let plain = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .unwrap();
    let capture = std::fs::read_to_string(
        fx.state_dir
            .join("fc")
            .join(plain.id.to_string())
            .join("fc-fake-vmm-capture.log"),
    )
    .unwrap();
    for needle in [
        "PROXENOS_EGRESS_PROXY",
        "HTTPS_PROXY",
        "PROXENOS_INFERENCE_LISTEN",
    ] {
        assert!(
            !capture.contains(needle),
            "an ungated sandbox must not get {needle}; captured:\n{capture}"
        );
    }

    fx.backend
        .destroy(fx.mint_pass().await, wired.id, "done".into())
        .await
        .unwrap();
    fx.backend
        .destroy(fx.mint_pass().await, plain.id, "done".into())
        .await
        .unwrap();
}

// gortyn/3.3 P3-30b — the SSH-agent mux (`v.sock_52007`) + its env.

/// A native-VM spec carrying the agent directive (resolved iff `cap` is
/// `Some`), beside the plain spec's tmpfs.
fn agent_spec(cap: Option<proxenos_types::CapabilityId>) -> SandboxSpec {
    let mut spec = native_vm_spec();
    spec.mounts.push(Mount::AgentSocket {
        capability_id: cap,
        forward_target_device_uuid: None,
        forward_capability_id: None,
    });
    spec
}

/// gortyn/4.3: a canonical device uuid, the only spelling a spec carries.
const FORWARD_TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

/// A spec whose agent mount FORWARDS to [`FORWARD_TARGET`].
fn forwarding_agent_spec(
    cap: Option<proxenos_types::CapabilityId>,
    forward_cap: Option<proxenos_types::CapabilityId>,
) -> SandboxSpec {
    let mut spec = native_vm_spec();
    spec.mounts.push(Mount::AgentSocket {
        capability_id: cap,
        forward_target_device_uuid: Some(FORWARD_TARGET.into()),
        forward_capability_id: forward_cap,
    });
    spec
}

fn capture_of(fx: &Fixture, id: SandboxId) -> String {
    std::fs::read_to_string(
        fx.state_dir
            .join("fc")
            .join(id.to_string())
            .join("fc-fake-vmm-capture.log"),
    )
    .expect("the fake VMM captured the API requests")
}

/// The mux-set test's agent twin (the `create_spawns_configures_and_destroy_reaps`
/// shape): a resolved directive on an available sink binds `v.sock_52007`
/// BEFORE `InstanceStart` (the fake VMM records the socket's presence while
/// handling that request, before replying), opens the sink's scope with THIS
/// sandbox + session + capability, and puts `PROXENOS_AGENT_LISTEN` + `SSH_AUTH_SOCK` (the
/// guest socket, each exactly once) plus the landlock RW `/run/proxenos`
/// on the kernel cmdline; the plain spec gets none of the three — no
/// `_52007` at all (absent, not a drop loop), no scope, no agent env.
/// Destroy removes the dir with the socket in it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_binds_the_agent_mux_iff_the_directive() {
    let fx = build_agent_fixture(true).await;
    let sink = Arc::clone(fx.agent.as_ref().expect("the agent fixture wires a sink"));
    let cap = proxenos_types::CapabilityId(Uuid::new_v4());
    let observed_at_start = |id: SandboxId| -> serde_json::Value {
        let path = fx
            .state_dir
            .join("fc")
            .join(id.to_string())
            .join("fc-fake-vmm-start.json");
        serde_json::from_slice(&std::fs::read(path).expect("the fake VMM observed InstanceStart"))
            .expect("the start observation is JSON")
    };

    let brokered = fx
        .backend
        .create(
            fx.mint_pass().await,
            agent_spec(Some(cap)),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("a resolved directive on an available sink is admitted");
    let dir = fx.state_dir.join("fc").join(brokered.id.to_string());
    for port in [52000u32, 52001, 52002, 52007] {
        assert!(
            dir.join(format!("v.sock_{port}")).exists(),
            "mux {port} must remain bound after create"
        );
    }
    let brokered_at_start = observed_at_start(brokered.id);
    let opened = sink.opened.lock().unwrap().clone();
    assert_eq!(opened.len(), 1, "one scope per brokered sandbox");
    assert_eq!(opened[0].sandbox, brokered.id);
    assert_eq!(opened[0].session, fx.session);
    assert_eq!(opened[0].capability, cap);
    let capture = capture_of(&fx, brokered.id);
    for needle in [
        "PROXENOS_AGENT_LISTEN=/run/proxenos/agent.sock",
        "SSH_AUTH_SOCK=/run/proxenos/agent.sock",
    ] {
        assert_eq!(
            capture.matches(needle).count(),
            1,
            "the cmdline must carry {needle} exactly once; captured:\n{capture}"
        );
    }
    assert!(
        capture.contains("PROXENOS_LANDLOCK_RW_PATHS=/tmp:/run/proxenos"),
        "the run dir joins the landlock RW set after the spec's tmpfs; captured:\n{capture}"
    );

    let plain = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .unwrap();
    let plain_dir = fx.state_dir.join("fc").join(plain.id.to_string());
    for port in [52000u32, 52001, 52002] {
        assert!(plain_dir.join(format!("v.sock_{port}")).exists());
    }
    assert!(
        !plain_dir.join("v.sock_52007").exists(),
        "no directive ⇒ no agent mux at all"
    );
    let plain_at_start = observed_at_start(plain.id);
    assert_eq!(
        sink.opened.lock().unwrap().len(),
        1,
        "the plain sandbox opened no scope"
    );
    let capture = capture_of(&fx, plain.id);
    for needle in ["PROXENOS_AGENT_LISTEN", "SSH_AUTH_SOCK"] {
        assert!(
            !capture.contains(needle),
            "an unrequested channel injects no {needle}; captured:\n{capture}"
        );
    }
    assert!(capture.contains("PROXENOS_LANDLOCK_RW_PATHS=/tmp:/run/proxenos"));

    for id in [brokered.id, plain.id] {
        fx.backend
            .destroy(fx.mint_pass().await, id, "done".into())
            .await
            .unwrap();
    }
    assert!(
        !dir.exists(),
        "destroy removes the dir and the agent mux with it"
    );
    // Assert after cleanup so a bind moved after InstanceStart fails on the
    // captured fact without leaving fake VMM processes from the splice run.
    assert_eq!(
        brokered_at_start["agent_mux_bound"].as_bool(),
        Some(true),
        "the requested agent mux must exist when the VMM receives InstanceStart"
    );
    assert_eq!(
        plain_at_start["agent_mux_bound"].as_bool(),
        Some(false),
        "an unrequested agent mux must be absent at InstanceStart too"
    );
}

/// gortyn/4.3 (P4-33), this tier's admission row for a FORWARDING mount: a
/// mesh-configured seat with NO local upstream binds the same 52007 mux, and
/// the backend opens the FORWARD door with the mount's own target and tag-29
/// capability — never the local one. The selection is all this tier adds.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_opens_the_forward_door_with_the_mounts_target() {
    let fx = build_mesh_agent_fixture().await;
    let sink = Arc::clone(fx.agent.as_ref().expect("the mesh fixture wires a sink"));
    let presence = proxenos_types::CapabilityId(Uuid::new_v4());
    let forward_capability = proxenos_types::CapabilityId(Uuid::new_v4());

    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            forwarding_agent_spec(Some(presence), Some(forward_capability)),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("a mesh-configured seat admits a forwarding create");
    let dir = fx.state_dir.join("fc").join(sandbox.id.to_string());
    assert!(
        dir.join("v.sock_52007").exists(),
        "a forwarding mount binds the same agent mux"
    );

    assert_eq!(
        sink.asked(),
        vec![Some(FORWARD_TARGET.to_string())],
        "the sink was asked about the MOUNT's target, not one the backend invented"
    );
    assert!(
        sink.opened.lock().unwrap().is_empty(),
        "a forwarding mount must not open the LOCAL door"
    );
    let forwarded = sink.forwarded.lock().unwrap().clone();
    assert_eq!(forwarded.len(), 1, "one forwarding scope per sandbox");
    let (scope, forward) = &forwarded[0];
    assert_eq!(scope.sandbox, sandbox.id);
    assert_eq!(scope.session, fx.session);
    assert_eq!(scope.capability, presence);
    assert_eq!(forward.target_device_uuid, FORWARD_TARGET);
    assert_eq!(forward.capability, forward_capability);

    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "done".into())
        .await
        .unwrap();
}

/// The P3-30e refusal rows on this tier (the AVF `avf_agent_gate_table`
/// twin): a requested channel is refused `unavailable`, typed, BEFORE the
/// sandbox id is allocated — no VMM spawned, no `fc/<id>` dir, no row —
/// when the sink is absent, when its upstream is unset, or when the
/// presence capability was not resolved (the sink is checked first). The
/// admission row is `create_binds_the_agent_mux_iff_the_directive`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_refuses_the_agent_directive_without_an_upstream_or_a_resolved_capability() {
    let cap = proxenos_types::CapabilityId(Uuid::new_v4());
    let rows: Vec<(&str, Fixture, Option<proxenos_types::CapabilityId>, &str)> = vec![
        (
            "no sink",
            build_fixture().await,
            Some(cap),
            "set ssh_agent_socket",
        ),
        (
            "sink without upstream",
            build_agent_fixture(false).await,
            Some(cap),
            "set ssh_agent_socket",
        ),
        (
            "sink without upstream, unresolved: the sink answers first",
            build_agent_fixture(false).await,
            None,
            "set ssh_agent_socket",
        ),
        (
            "available sink, unresolved capability",
            build_agent_fixture(true).await,
            None,
            "presence capability was not resolved",
        ),
        // gortyn/4.3: an upstream-only seat refuses a FORWARDING mount under
        // the MESH text, never "set ssh_agent_socket" (the wrong key).
        (
            "upstream-only seat, forwarding mount",
            build_agent_fixture(true).await,
            Some(cap),
            "no [mesh] config",
        ),
        // ... and a mesh-configured seat with no upstream still refuses a
        // LOCAL mount with phase 3's own text (P4-31).
        (
            "mesh-only seat, local mount",
            build_mesh_agent_fixture().await,
            Some(cap),
            "set ssh_agent_socket",
        ),
    ];
    for (label, fx, cap, needle) in rows {
        let spec = if label.contains("forwarding mount") {
            forwarding_agent_spec(cap, Some(proxenos_types::CapabilityId(Uuid::new_v4())))
        } else {
            agent_spec(cap)
        };
        let err = fx
            .backend
            .create(
                fx.mint_pass().await,
                spec,
                fx.user,
                None,
                fx.session,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(&err, proxenos_sandbox::SandboxError::ResourceUnavailable(m) if m.contains(needle)),
            "{label}: expected a typed unavailable naming {needle:?}, got {err:?}"
        );
        let fc_dir = fx.state_dir.join("fc");
        assert!(
            !fc_dir.exists() || std::fs::read_dir(&fc_dir).unwrap().next().is_none(),
            "{label}: the refusal precedes the sandbox dir (no VMM was spawned)"
        );
        assert!(
            fx.store
                .list_active_native_linux_vm()
                .await
                .unwrap()
                .is_empty(),
            "{label}: no row"
        );
        if let Some(sink) = &fx.agent {
            assert!(
                sink.opened.lock().unwrap().is_empty(),
                "{label}: no scope opened"
            );
            assert!(
                sink.forwarded.lock().unwrap().is_empty(),
                "{label}: no forwarding scope opened either"
            );
        }
    }
}

/// HIGH-1/HIGH-2 of the #459 `/tmp`-lens review (2026-10-01) at this
/// backend's own door. A `:` in a guest mount path split the guest's Landlock
/// RW list (`/x:/` granted RW on `/`), and whitespace forged kernel-command-
/// line tokens (`proxenos.seccomp=off`, the guest's whole MAC stack). Each
/// row must be refused typed before the sandbox id is allocated: no VMM
/// spawned, no `fc/<id>` dir, no row. The writable-Bind rows run with
/// Landlock forced on, so the share gate cannot answer first.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_refuses_a_guest_path_that_would_inject() {
    let fx = build_fixture_with_landlock(LandlockSupport::Enforcing).await;
    let rows = [
        ("/x:/", "':'"),
        ("/x:/usr", "':'"),
        ("/sys", "reserved guest directory /sys"),
        ("/proc/sys", "reserved guest directory /proc"),
        ("/a proxenos.seccomp=off /b", "whitespace"),
        ("/a\u{2028}b", "whitespace"),
        ("/a\0b", "control"),
    ];
    for (guest, rule) in rows {
        for mount in [
            Mount::Tmpfs {
                guest: guest.into(),
                size_bytes: 1 << 20,
            },
            Mount::Bind {
                host: fx.state_dir.clone(),
                guest: guest.into(),
                readonly: false,
            },
        ] {
            let mut spec = native_vm_spec();
            spec.mounts.push(mount.clone());
            let created = fx
                .backend
                .create(
                    fx.mint_pass().await,
                    spec,
                    fx.user,
                    None,
                    fx.session,
                    proxenos_sandbox::EgressCapabilities::default(),
                )
                .await;
            // An admitted spec (the pre-fix tree, a splice) spawned a fake
            // VMM: stop it before failing, so a red run leaks no process.
            if let Ok(sandbox) = &created {
                let _ = fx
                    .backend
                    .destroy(fx.mint_pass().await, sandbox.id, "test refusal".into())
                    .await;
            }
            let err = created.unwrap_err();
            assert!(
                matches!(&err, proxenos_sandbox::SandboxError::InvalidSpec(m) if m.contains(rule)),
                "{mount:?}: expected the typed refusal naming {rule}, got {err:?}"
            );
        }
    }
    let fc_dir = fx.state_dir.join("fc");
    assert!(
        !fc_dir.exists() || std::fs::read_dir(&fc_dir).unwrap().next().is_none(),
        "the refusal precedes the sandbox dir (no VMM was spawned)"
    );
    assert!(
        fx.store
            .list_active_native_linux_vm()
            .await
            .unwrap()
            .is_empty(),
        "no row"
    );
}

// gortyn/3.3 P3-30c — the guest run dir + the client files' delivery.

/// The synthesized run-dir mount must never hide an accepted recipe mount or
/// lose its mountpoint underneath a recipe tmpfs. Refusals precede the VMM and
/// its row, including on a host whose separate Bind gate would reject Landlock.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_refuses_mounts_overlapping_the_guest_run_dir() {
    let fx = build_fixture_with_landlock(LandlockSupport::Unavailable).await;
    const RUN_DIR_REFUSAL: &str = "reserved guest run directory /run/proxenos";
    // `/var/run/..` names `/` once the alias folds; since the guest-path door
    // it is refused one rule earlier, as not in normal form.
    for (guest, needle) in [
        ("/run", RUN_DIR_REFUSAL),
        ("/run/proxenos", RUN_DIR_REFUSAL),
        ("/var/run/..", "not in normal form"),
        ("/var/run/proxenos/work", RUN_DIR_REFUSAL),
    ] {
        for mount in [
            Mount::Bind {
                host: fx.state_dir.clone(),
                guest: guest.into(),
                readonly: false,
            },
            Mount::Bind {
                host: fx.state_dir.clone(),
                guest: guest.into(),
                readonly: true,
            },
            Mount::Tmpfs {
                guest: guest.into(),
                size_bytes: 1 << 20,
            },
        ] {
            let mut spec = native_vm_spec();
            spec.mounts = vec![mount];
            let result = fx
                .backend
                .create(
                    fx.mint_pass().await,
                    spec,
                    fx.user,
                    None,
                    fx.session,
                    proxenos_sandbox::EgressCapabilities::default(),
                )
                .await;
            // A removed create gate must fail this assertion without leaving
            // the fake VMM alive after the discrimination run.
            if let Ok(sandbox) = &result {
                fx.backend
                    .destroy(
                        fx.mint_pass().await,
                        sandbox.id,
                        "unexpected admission".into(),
                    )
                    .await
                    .unwrap();
            }
            assert!(
                matches!(result, Err(proxenos_sandbox::SandboxError::InvalidSpec(ref message))
                    if message.contains(needle)),
                "{guest}: expected the refusal naming {needle:?}"
            );
        }
    }
    assert!(
        fx.store
            .list_active_native_linux_vm()
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        !fx.state_dir.join("fc").exists(),
        "refusal precedes VMM setup"
    );

    let mut neighboring = native_vm_spec();
    neighboring.mounts = vec![Mount::Tmpfs {
        guest: "/run/proxenos-data".into(),
        size_bytes: 1 << 20,
    }];
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            neighboring,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("a neighboring path must remain admitted");
    let capture = capture_of(&fx, sandbox.id);
    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "done".into())
        .await
        .unwrap();
    assert!(capture.contains("proxenos.tmpfs.0=/run/proxenos-data:"));
    assert!(capture.contains("proxenos.tmpfs.1=/run/proxenos:"));
}

/// A `DnsAllowList` policy for `github.com` over ssh, which the fixture's
/// operator known_hosts vouches for.
fn github_policy() -> NetworkPolicy {
    NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("github.com").unwrap(),
                vec![],
                vec![Protocol::Ssh],
            )
            .unwrap(),
        ],
        false,
        false,
        None,
    )
    .unwrap()
}

/// The create-internal nonce, read back from the fake VMM's capture of
/// the `/boot-source` PUT (`proxenos.nonce=<64 hex>` on the cmdline) —
/// what the real guest reads from `/proc/cmdline`.
fn nonce_from_capture(capture: &str) -> [u8; 32] {
    let hex = capture
        .split("proxenos.nonce=")
        .nth(1)
        .expect("the boot_args carry the nonce");
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

/// A fake guest completing the handshake over the real `v.sock_52000`
/// mux with the create-internal nonce: returns the connection after the
/// `SandboxControlReady`, positioned on whatever the daemon enqueued next.
async fn handshake_as_guest(fx: &Fixture, id: SandboxId) -> Connection {
    let capture = capture_of(fx, id);
    let nonce = nonce_from_capture(&capture);
    let mut conn = Connection::connect(&mux_path(fx, id, 52000)).await.unwrap();
    conn.send(&ipc::ClientFrame {
        request_id: 11,
        body: Some(ipc::client_frame::Body::SandboxControlHello(
            ipc::SandboxControlHello {
                sandbox_id_bytes: id.0.as_bytes().to_vec(),
                nonce: nonce.to_vec(),
            },
        )),
    })
    .await
    .unwrap();
    let ready: ipc::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert_eq!(ready.request_id, 11);
    assert!(
        matches!(
            ready.body,
            Some(ipc::server_frame::Body::SandboxControlReady(_))
        ),
        "the right nonce is accepted; got {:?}",
        ready.body
    );
    conn
}

/// The delivery, end to end over the real control mux with a fake guest
/// (the fake VMM never dials, so the test plays the guest): every VM
/// sandbox's cmdline carries the `/run/proxenos` tmpfs token at the
/// shared size, indexed after the spec's own tmpfs; a `DnsAllowList`
/// sandbox with the agent directive reads, right after
/// `SandboxControlReady`, ONE `SshClientFiles` frame whose stanza names
/// the ProxyCommand and the guest agent socket and whose known_hosts is
/// the operator's store filtered to the declared destination; a plain
/// sandbox reads no such frame — the first thing after Ready is the
/// exec a caller lands.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_delivers_the_client_files_after_ready_iff_dns_allow_list() {
    let fx = build_agent_fixture(true).await;
    let policy = github_policy();
    let np_cap = issue_network_policy_cap(&fx, &policy).await;
    let mut spec = dns_spec(policy);
    spec.mounts.push(Mount::AgentSocket {
        capability_id: Some(proxenos_types::CapabilityId(Uuid::new_v4())),
        forward_target_device_uuid: None,
        forward_capability_id: None,
    });
    let brokered = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap),
                ssh_dial: None,
            },
        )
        .await
        .unwrap();
    let capture = capture_of(&fx, brokered.id);
    // The frame cap plus two pages, tag 17's two files, plus each refusal
    // notice at its bound with its staging sibling (the gortyn/phase-6
    // security review's S8; `future/0214`; `GUEST_RUN_DIR_TMPFS_BYTES` is
    // crate-private, so spelled here).
    let run_dir_token = format!(
        "proxenos.tmpfs.1=/run/proxenos:{}",
        proxenos_ipc::MAX_FRAME_BYTES
            + 2 * 4096
            + 2 * proxenos_sandbox::agent::AGENT_NOTICE_MAX_BYTES.div_ceil(4096) * 4096
            + 2 * proxenos_sandbox::egress::notice::EGRESS_NOTICE_MAX_BYTES.div_ceil(4096) * 4096
    );
    assert_eq!(
        capture.matches(&run_dir_token).count(),
        1,
        "the run dir tmpfs follows the spec's own tmpfs (index 0) exactly once; captured:\n{capture}"
    );

    let mut guest = handshake_as_guest(&fx, brokered.id).await;
    // A bounded read: with no frame queued this would otherwise block for
    // the test's whole slow-timeout instead of failing at once.
    let frame: proxenos_proto::sandbox_control::SandboxControlFrame =
        tokio::time::timeout(Duration::from_secs(5), guest.recv())
            .await
            .expect("the client files frame follows Ready promptly")
            .unwrap()
            .unwrap();
    let files = match frame.body {
        Some(proxenos_proto::sandbox_control::sandbox_control_frame::Body::SshClientFiles(f)) => f,
        other => panic!("expected SshClientFiles right after Ready, got {other:?}"),
    };
    let stanza = String::from_utf8(files.ssh_config).unwrap();
    assert!(stanza.contains("\nHost *\n"), "{stanza}");
    assert!(
        stanza.contains(
            "    ProxyCommand /usr/local/bin/proxenos-agent-entrypoint --egress-connect %h %p\n"
        ),
        "{stanza}"
    );
    assert!(stanza.contains("    GlobalKnownHostsFile /run/proxenos/known_hosts\n"));
    assert!(
        stanza.ends_with("    IdentityAgent /run/proxenos/agent.sock\n"),
        "{stanza}"
    );
    let trust = String::from_utf8(files.known_hosts).unwrap();
    assert!(
        trust.contains(&format!("\ngithub.com {GITHUB_KEY}\n")),
        "{trust}"
    );
    assert!(
        !trust.contains("gitlab.com"),
        "only the declared destination crosses: {trust}"
    );
    assert!(fx.backend.has_live_control_channel(brokered.id).await);

    // The plain sandbox: the run dir token (the socket needs it even with
    // nothing off-box), and NO files frame — an exec is next on the wire.
    let plain = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .unwrap();
    assert!(capture_of(&fx, plain.id).contains(&run_dir_token));
    let mut guest = handshake_as_guest(&fx, plain.id).await;
    let backend = Arc::clone(&fx.backend);
    let pass = fx.mint_pass().await;
    let plain_id = plain.id;
    let execing = tokio::spawn(async move {
        backend
            .exec_in(
                pass,
                plain_id,
                ExecCommand {
                    argv: vec!["/bin/true".into()],
                    env: vec![],
                    cwd: None,
                    stdin: None,
                    capture_stdout: false,
                    capture_stderr: false,
                    wall_time: Duration::from_secs(5),
                },
            )
            .await
    });
    let frame: proxenos_proto::sandbox_control::SandboxControlFrame =
        guest.recv().await.unwrap().unwrap();
    let exec_id = match frame.body {
        Some(proxenos_proto::sandbox_control::sandbox_control_frame::Body::ExecRequest(req)) => {
            req.exec_id
        }
        other => panic!("a plain sandbox gets no client files: expected the exec, got {other:?}"),
    };
    guest
        .send(&proxenos_proto::sandbox_control::SandboxControlFrame {
            body: Some(
                proxenos_proto::sandbox_control::sandbox_control_frame::Body::ExitFrame(
                    proxenos_proto::sandbox_control::ExitFrame {
                        exec_id,
                        exit_code: 0,
                        signal: 0,
                    },
                ),
            ),
        })
        .await
        .unwrap();
    let report = tokio::time::timeout(Duration::from_secs(5), execing)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(report.exit_code, Some(0));

    for id in [brokered.id, plain.id] {
        fx.backend
            .destroy(fx.mint_pass().await, id, "done".into())
            .await
            .unwrap();
    }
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
            proxenos_sandbox::EgressCapabilities::default(),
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
            proxenos_sandbox::EgressCapabilities::default(),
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

/// The first answer that matters of a share's server: what it replies to a request
/// for a new folder `made-by-the-guest`, as `(reply type, errno of an Rlerror)`.
/// `mux` is the share's socket; the caller is the guest, whose one connection this is.
fn mkdir_over_a_share(mux: &Path) -> std::io::Result<(u8, Option<i32>)> {
    use std::io::{Read, Write};
    const TVERSION: u8 = 100;
    const TATTACH: u8 = 104;
    const TMKDIR: u8 = 72;
    const RLERROR: u8 = 7;
    let text = |s: &str| [&(s.len() as u16).to_le_bytes()[..], s.as_bytes()].concat();
    let number = |n: u32| n.to_le_bytes().to_vec();
    let requests = [
        (TVERSION, [number(65536), text("9P2000.L")].concat()),
        // fid 0, no afid, uname, aname, n_uname
        (
            TATTACH,
            [number(0), number(u32::MAX), text(""), text(""), number(0)].concat(),
        ),
        (
            TMKDIR,
            [
                number(0),
                text("made-by-the-guest"),
                number(0o755),
                number(0),
            ]
            .concat(),
        ),
    ];
    let mut stream = std::os::unix::net::UnixStream::connect(mux)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut last = (0, None);
    for (kind, body) in requests {
        let size = (7 + body.len()) as u32;
        stream.write_all(&[&size.to_le_bytes()[..], &[kind, 0, 0], &body].concat())?;
        let mut head = [0u8; 7];
        stream.read_exact(&mut head)?;
        let size = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
        let mut rest = vec![0u8; size as usize - head.len()];
        stream.read_exact(&mut rest)?;
        let errno =
            (head[4] == RLERROR).then(|| i32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]));
        last = (head[4], errno);
    }
    Ok(last)
}

/// byzantion/9.3 (ADR 0026) and owed release-readiness t7/06: create serves a host
/// `Bind` of either mode as a 9p share, each in its own mode. The command line
/// carries a `proxenos.mount9p.<i>` token for each, only the writable one joins the
/// guest's landlock RW set, and the share muxes (`v.sock_52003` …) are bound before
/// start. Behind the read-only one's mux a server refuses a change, also when the
/// guest was told that every share is writable.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_serves_a_bind_in_either_mode() {
    const RMKDIR: u8 = 73;
    const RLERROR: u8 = 7;
    for told_writable in [false, true] {
        // Landlock forced ON through the seam: the token half is about the
        // 9p share wiring, not about this host's LSM, so it must run on every
        // Linux lane rather than self-skipping where landlock is unavailable.
        let mut fx = build_fixture_with_landlock(LandlockSupport::Enforcing).await;
        if told_writable {
            Arc::get_mut(&mut fx.backend)
                .expect("nobody else holds the backend yet")
                .tell_the_guest_every_share_is_writable();
        }
        let kept = fx.state_dir.join("kept");
        let shared = fx.state_dir.join("shared");
        for folder in [&kept, &shared] {
            std::fs::create_dir(folder).unwrap();
        }
        let mut spec = native_vm_spec();
        spec.mounts = vec![
            Mount::Bind {
                host: kept.clone(),
                guest: "/harness".into(),
                readonly: true,
            },
            Mount::Bind {
                host: shared.clone(),
                guest: "/workspace".into(),
                readonly: false,
            },
        ];
        let sandbox = fx
            .backend
            .create(
                fx.mint_pass().await,
                spec,
                fx.user,
                None,
                fx.session,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await
            .expect("a create with a Bind of each mode over the fake VMM");

        let dir = fx.state_dir.join("fc").join(sandbox.id.to_string());
        let capture = std::fs::read_to_string(dir.join("fc-fake-vmm-capture.log"));
        let muxes = [dir.join("v.sock_52003"), dir.join("v.sock_52004")];
        let bound = muxes.each_ref().map(|mux| mux.exists());
        let answers = tokio::task::spawn_blocking(move || {
            muxes.map(|mux| mkdir_over_a_share(&mux).map_err(|e| e.to_string()))
        })
        .await
        .unwrap();
        // Before the asserts, so that a red run leaves no fake VMM behind.
        fx.backend
            .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
            .await
            .unwrap();

        let capture = capture.expect("fake VMM should have captured the API requests");
        let (mode, rw_paths) = if told_writable {
            ("rw", "/harness:/workspace:")
        } else {
            ("ro", "/workspace:")
        };
        for want in [
            format!("proxenos.mount9p.0=52003:proxenos_share_0:/harness:{mode}"),
            "proxenos.mount9p.1=52004:proxenos_share_1:/workspace:rw".to_string(),
            format!("PROXENOS_LANDLOCK_RW_PATHS={rw_paths}"),
        ] {
            assert!(
                capture.contains(&want),
                "told_writable {told_writable}: the cmdline must carry {want:?}; captured:\n{capture}"
            );
        }
        assert_eq!(bound, [true, true], "each share mux is bound before start");
        // On a host that cannot arm landlock the serving threads close their
        // connections unserved, whatever the seam above says.
        if probe_landlock_support() == LandlockSupport::Enforcing {
            assert_eq!(
                answers,
                [Ok((RLERROR, Some(libc::EROFS))), Ok((RMKDIR, None))],
                "told_writable {told_writable}"
            );
            assert!(!kept.join("made-by-the-guest").exists());
            assert!(shared.join("made-by-the-guest").exists());
        } else {
            assert!(
                std::env::var_os("PROXENOS_REQUIRE_LANDLOCK").is_none(),
                "PROXENOS_REQUIRE_LANDLOCK is set, but this host cannot arm a ruleset"
            );
            eprintln!("DEFERRED[landlock-unenforceable]: create_serves_a_bind_in_either_mode");
        }
    }
}

/// A `Bind` of either mode shares a folder that exists, named by its own path. Any
/// other is refused before a sandbox exists: no row, no per-sandbox directory.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_refuses_a_writable_bind_that_is_no_folder() {
    let fx = build_fixture_with_landlock(LandlockSupport::Enforcing).await;
    let folder = fx.state_dir.join("folder");
    std::fs::create_dir(&folder).unwrap();
    let link = fx.state_dir.join("link");
    std::os::unix::fs::symlink(&folder, &link).unwrap();
    let file = fx.state_dir.join("file");
    std::fs::write(&file, b"x").unwrap();

    let socket = fx.state_dir.join("socket");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();

    let leads_to = format!("is a link to {folder:?}");
    let refused = [
        (fx.state_dir.join("missing"), "cannot be opened"),
        (file, "is not a folder"),
        (socket, "is not a folder"),
        (link, leads_to.as_str()),
    ];
    for ((host, why), readonly) in refused
        .iter()
        .flat_map(|case| [(case, false), (case, true)])
    {
        let mut spec = native_vm_spec();
        spec.mounts = vec![Mount::Bind {
            host: host.clone(),
            guest: "/workspace".into(),
            readonly,
        }];
        let created = fx
            .backend
            .create(
                fx.mint_pass().await,
                spec,
                fx.user,
                None,
                fx.session,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await;
        let err = match created {
            Err(err) => err,
            Ok(sandbox) => {
                // A red run must not leave the fake VMM behind.
                fx.backend
                    .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
                    .await
                    .unwrap();
                panic!("{host:?} was shared, read-only {readonly}");
            }
        };
        assert!(
            matches!(&err, proxenos_sandbox::SandboxError::InvalidSpec(m)
                if m.contains(why) && m.contains(&format!("{host:?}"))),
            "{host:?}, read-only {readonly}: {err:?}"
        );
    }
    assert!(
        fx.store
            .list_active_native_linux_vm()
            .await
            .unwrap()
            .is_empty(),
        "a refused create must leave no row"
    );
    let fc_dir = fx.state_dir.join("fc");
    assert!(
        !fc_dir.exists() || std::fs::read_dir(&fc_dir).unwrap().next().is_none(),
        "a refused create must leave no per-sandbox directory"
    );
}

/// M1 / R1 acceptance (`docs/prds/repo-correctness-hardening.md`): with
/// Landlock unavailable, a host `Bind` is REFUSED at create — no
/// unconfined 9P2000.L server is ever spawned.
///
/// This is the assertion the pre-fix suite was structurally incapable of
/// making. The create-time gate read `KernelFeatures::probe().landlock_v2`
/// — `kernel_at_least(5, 19)`, a `/proc/sys/kernel/osrelease` parse — inline
/// inside `create`, so on the ≥ 5.19 hosts every lane runs on it was
/// unconditionally `true` and no test could force it `false`. Meanwhile the
/// confinement tests all self-skipped when landlock was genuinely missing.
/// Green everywhere, and a ≥ 5.19 host with the LSM off served a hostile
/// guest an unconfined server at daemon-euid.
///
/// The refusal is bounded: it is per-`Bind`, not per-sandbox — the
/// no-`Bind` arm below is what pins that, and it is what makes the fix
/// deployable rather than an outage on Landlock-less hosts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_refuses_writable_bind_when_landlock_is_unenforceable() {
    let fx = build_fixture_with_landlock(LandlockSupport::Unavailable).await;

    let host_share = fx.state_dir.join("share-host");
    std::fs::create_dir_all(&host_share).unwrap();
    // A read-only Bind needs the same confinement: its server follows a link out of
    // the folder just as well.
    for readonly in [false, true] {
        let mut spec = native_vm_spec();
        spec.mounts = vec![Mount::Bind {
            host: host_share.clone(),
            guest: "/workspace".into(),
            readonly,
        }];
        let created = fx
            .backend
            .create(
                fx.mint_pass().await,
                spec,
                fx.user,
                None,
                fx.session,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await;
        // A red run must not leave the fake VMM behind.
        if let Ok(sandbox) = &created {
            let _ = fx
                .backend
                .destroy(fx.mint_pass().await, sandbox.id, "test refusal".into())
                .await;
        }
        let err = created.unwrap_err();
        assert!(
            matches!(&err, proxenos_sandbox::SandboxError::FeatureUnsupported(m) if m.contains("Landlock")),
            "readonly {readonly}: expected a typed Landlock refusal for a Bind, got {err:?}"
        );
    }

    // The refusal fires before SandboxId allocation, so there is no row, no
    // per-sandbox dir, and — the property that matters — no share listener
    // and no serving thread.
    assert!(
        fx.store
            .list_active_native_linux_vm()
            .await
            .unwrap()
            .is_empty(),
        "a refused Bind must leave no row"
    );
    let fc_dir = fx.state_dir.join("fc");
    assert!(
        !fc_dir.exists() || std::fs::read_dir(&fc_dir).unwrap().next().is_none(),
        "a refused Bind must bind no share mux (no per-sandbox dir)"
    );

    // Bounded, not a blanket outage: the SAME Landlock-less backend still
    // creates a sandbox with no Bind. Only the share plane, whose
    // opens are confined by the landlock the host cannot arm, is refused.
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("a spec with no Bind must still create without landlock");
    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
        .await
        .unwrap();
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
    // group) to stand in for a VMM that outlived its proxd. The test owns
    // the Child, so it can reap deterministically after reconcile kills
    // it — no zombie ambiguity.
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

/// The state in `/proc/<pid>/stat` is the main thread's alone. A VMM whose main
/// thread has ended while another still runs reads as a zombie there, and it
/// keeps its memory and its lock on the harness image: the startup pass ends it
/// like any other survivor.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reconcile_kills_a_vmm_whose_main_thread_alone_has_ended() {
    let fx = build_fixture().await;
    let mut child = std::process::Command::new(FAKE_VMM)
        .arg("--leader-exits")
        .process_group(0)
        .spawn()
        .expect("spawn survivor fake VMM");
    let pid = child.id() as i32;
    let starttime = wait_starttime(pid).await.expect("survivor /proc readable");
    let handle = FcHandle { pid, starttime };
    let mut state = String::new();
    for _ in 0..500 {
        state = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
        if state.contains("State:\tZ") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let premise = state.contains("State:\tZ") && child.try_wait().unwrap().is_none();

    insert_vm_row(&fx, &handle.format()).await;
    let report = fx.backend.reconcile_at_startup().await.unwrap();
    let mut status = None;
    for _ in 0..500 {
        status = child.try_wait().unwrap();
        if status.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    if status.is_none() {
        child.kill().expect("end the process that was left");
        child.wait().expect("reap it");
    }
    assert!(premise, "a main thread that has ended, in a live process");
    assert_eq!(report.orphaned_terminated, 1);
    assert_eq!(
        status.and_then(|status| status.signal()),
        Some(9),
        "reconcile must SIGKILL it"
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
            recipe_content_hash: String::new(),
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

// ============================================================
// byzantion/8.2 live lane (Odin, env-gated: PROXENOS_LIVE_FIRECRACKER_TESTS=1)
// ============================================================

/// How long every live arm waits for the guest's vsock handshake.
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(10);

/// Wait for the guest's vsock `SandboxControlHello` handshake, or
/// panic after [`HANDSHAKE_LIMIT`] (shared by every live arm; byzantion/8.4 extracted
/// it from the 8.2 boot test). Returns when the handshake was seen.
async fn wait_for_handshake(fx: &Fixture, id: SandboxId) -> std::time::Instant {
    handshake_or_destroy(fx, id, HANDSHAKE_LIMIT).await
}

/// [`wait_for_handshake`] that reports a timeout instead of panicking, for a
/// test that must destroy its VM before it asserts.
async fn try_wait_for_handshake(fx: &Fixture, id: SandboxId) -> Result<std::time::Instant, String> {
    print_handshake(fx, id, HANDSHAKE_LIMIT).await
}

/// Panics when the handshake does not come, once the VM is destroyed.
async fn handshake_or_destroy(fx: &Fixture, id: SandboxId, limit: Duration) -> std::time::Instant {
    match print_handshake(fx, id, limit).await {
        Ok(seen) => seen,
        Err(e) => destroy_and_panic(fx, id, e).await,
    }
}

/// [`wait_for_handshake_within`], its figures printed either way: a boot in
/// time is what a missed one is compared with.
async fn print_handshake(
    fx: &Fixture,
    id: SandboxId,
    limit: Duration,
) -> Result<std::time::Instant, String> {
    match wait_for_handshake_within(fx, id, limit).await {
        Ok(handshake) => {
            eprintln!("{}", handshake.machine);
            Ok(handshake.seen)
        }
        Err(missed) => {
            eprintln!("{}", missed.machine);
            Err(missed.error)
        }
    }
}

/// End a failed test's VM, then fail with the test's own words. A guest that
/// stands still does not end by itself when the test's process is gone, and it
/// would run beside the next try. The destroy is bounded, its capability check
/// included, so that it cannot hold the test either, and its own failure is only
/// printed: it must not replace the first error.
async fn destroy_and_panic(fx: &Fixture, id: SandboxId, error: String) -> ! {
    eprintln!("failed, destroying {id} before the panic: {error}");
    let destroy = async {
        let pass = fx.try_mint_pass().await?;
        fx.backend
            .destroy(pass, id, "the test failed".into())
            .await
            .map_err(|e| format!("{e:?}"))
    };
    match tokio::time::timeout(Duration::from_secs(30), destroy).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => eprintln!("{id} could not be destroyed: {e}"),
        Err(_) => eprintln!("the destroy of {id} did not end within 30s"),
    }
    panic!("{error}");
}

/// A handshake that came: when it was seen, and the machine's own figures from
/// the start of the wait and from then.
#[derive(Debug)]
struct Handshake {
    seen: std::time::Instant,
    machine: String,
}

/// A handshake that did not come: the error, and the machine's own figures from
/// the start and the end of the wait.
#[derive(Debug)]
struct MissedHandshake {
    error: String,
    machine: String,
}

/// The pid of a sandbox's VMM, from its record, or why it is not known.
async fn vmm_of(fx: &Fixture, id: SandboxId) -> Result<i32, String> {
    match fx.store.get_sandbox(id).await {
        Ok(Some(record)) => record
            .backend_handle
            .as_deref()
            .and_then(FcHandle::parse)
            .map(|handle| handle.pid)
            .ok_or_else(|| format!("its record's handle is {:?}", record.backend_handle)),
        Ok(None) => Err("the store has no record of it".to_string()),
        Err(e) => Err(format!("the store could not be read: {e}")),
    }
}

async fn wait_for_handshake_within(
    fx: &Fixture,
    id: SandboxId,
    limit: Duration,
) -> Result<Handshake, MissedHandshake> {
    let reading = std::time::Instant::now();
    let vmm = vmm_of(fx, id).await;
    let before = machine_state(&vmm);
    // Not part of the limit: on a slow machine it would come out of the guest's
    // time. It is part of what a test measures from create on, so it is printed.
    eprintln!(
        "the machine's figures before the wait took {:?} to read",
        reading.elapsed()
    );
    let start = std::time::Instant::now();
    let deadline = start + limit;
    while std::time::Instant::now() < deadline {
        if fx.backend.has_live_control_channel(id).await {
            let seen = std::time::Instant::now();
            let after = machine_state(&vmm);
            return Ok(Handshake {
                seen,
                machine: format!(
                    "handshake of {id} after {:?}\n== at the start of the wait\n{before}== when it was seen\n{after}",
                    seen - start
                ),
            });
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let after = machine_state(&vmm);
    Err(MissedHandshake {
        error: format!(
            "guest did not complete the vsock handshake within {limit:?} (sandbox_id={id})"
        ),
        machine: format!(
            "missed handshake of {id}\n== at the start of the wait\n{before}== at its end\n{after}"
        ),
    })
}

/// What this machine says about itself, whole and unread, for a person to compare
/// (owed/release-readiness/t13/199): load, pressure, its memory counters
/// (`/proc/vmstat`), the CPU line of `/proc/stat` (its eighth number is steal: only
/// what the host underneath reports), and `stat` and `schedstat` of each thread of
/// the VMM. `stat` holds a thread's state and its user, system and guest time,
/// `schedstat` its nanoseconds run and its nanoseconds waiting for a CPU. A file
/// that cannot be read says why.
fn machine_state(vmm: &Result<i32, String>) -> String {
    let read =
        |path: &str| std::fs::read_to_string(path).unwrap_or_else(|e| format!("unreadable: {e}\n"));
    let mut out = format!("{}\n", OffsetDateTime::now_utc());
    for path in [
        "/proc/loadavg",
        "/proc/pressure/cpu",
        "/proc/pressure/io",
        "/proc/pressure/memory",
        "/proc/vmstat",
    ] {
        out.push_str(&format!("{path}: {}", read(path)));
    }
    let stat = read("/proc/stat");
    out.push_str(&format!(
        "/proc/stat: {}\n",
        stat.lines().next().unwrap_or_default()
    ));
    let pid = match vmm {
        Ok(pid) => pid,
        Err(why) => {
            out.push_str(&format!("no VMM process is known for the sandbox: {why}\n"));
            return out;
        }
    };
    let tasks = format!("/proc/{pid}/task");
    match std::fs::read_dir(&tasks) {
        Ok(entries) => {
            for task in entries.flatten().map(|entry| entry.path()) {
                for file in ["stat", "schedstat"] {
                    let path = task.join(file).display().to_string();
                    out.push_str(&format!("{path}: {}", read(&path)));
                }
            }
        }
        Err(e) => out.push_str(&format!("{tasks}: unreadable: {e}\n")),
    }
    out
}

/// The machine's figures and the VMM's threads are in `machine` once from before
/// and once from after.
fn assert_figures_twice(machine: &str, vmm: i32) {
    let main_thread = format!("/proc/{vmm}/task/{vmm}");
    for want in [
        "/proc/loadavg: ".to_string(),
        "/proc/pressure/cpu: ".to_string(),
        "/proc/pressure/io: ".to_string(),
        "/proc/pressure/memory: ".to_string(),
        "/proc/vmstat: nr_".to_string(),
        "/proc/stat: cpu ".to_string(),
        format!("{main_thread}/stat: {vmm} (fc-fake-vmm) "),
        format!("{main_thread}/schedstat: "),
    ] {
        assert_eq!(
            machine.matches(&want).count(),
            2,
            "want {want:?} twice in:\n{machine}"
        );
    }
}

/// A missed handshake keeps its words and names the machine's figures and the
/// VMM's threads, before and after. The fake VMM never answers the handshake.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missed_handshake_shows_the_machine_and_the_vmm_threads() {
    let fx = build_fixture().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create over the fake VMM");
    let record = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    let vmm = FcHandle::parse(record.backend_handle.as_deref().unwrap()).unwrap();
    let missed = wait_for_handshake_within(&fx, sandbox.id, Duration::from_millis(100)).await;
    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
        .await
        .unwrap();

    let missed = missed.expect_err("the fake VMM never answers");
    assert_eq!(
        missed.error,
        format!(
            "guest did not complete the vsock handshake within 100ms (sandbox_id={})",
            sandbox.id
        )
    );
    assert_figures_twice(&missed.machine, vmm.pid);
    let main_thread = format!("/proc/{0}/task/{0}", vmm.pid);
    let unknown = machine_state(&Err("no such row".into()));
    assert!(
        unknown.contains("no such row"),
        "want the reason in:\n{unknown}"
    );
    // These must be figures. A kernel may lack the pressure files, so those may
    // say why instead.
    for label in [
        "/proc/loadavg: ".to_string(),
        format!("{main_thread}/schedstat: "),
    ] {
        for figures in missed.machine.split(&label).skip(1) {
            assert!(
                figures.starts_with(|c: char| c.is_ascii_digit()),
                "want figures after {label:?} in:\n{}",
                missed.machine
            );
        }
    }
}

/// A sandbox over the fake VMM, and the VMM's pid.
async fn create_over_the_fake_vmm(fx: &Fixture) -> (SandboxId, i32) {
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            native_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create over the fake VMM");
    let vmm = vmm_of(fx, sandbox.id).await.expect("the VMM's pid");
    (sandbox.id, vmm)
}

/// The words a task panicked with, and whether the VMM was gone soon after. One
/// that was not is destroyed here, so that a failing test leaves none.
async fn panic_and_vmm_gone<T: std::fmt::Debug>(
    fx: &Fixture,
    id: SandboxId,
    vmm: i32,
    task: tokio::task::JoinHandle<T>,
) -> (String, bool) {
    let panic = task.await.expect_err("the task must panic").into_panic();
    let words = panic
        .downcast_ref::<String>()
        .expect("a formatted panic")
        .clone();
    let gone = wait_pid_gone(vmm, Duration::from_secs(5)).await;
    if !gone {
        let _ = fx
            .backend
            .destroy(fx.mint_pass().await, id, "test done".into())
            .await;
    }
    (words, gone)
}

/// A wait that fails its test ends the VM first, and the test keeps its words.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missed_handshake_destroys_the_vm_before_the_panic() {
    let fx = Arc::new(build_fixture().await);
    let (id, vmm) = create_over_the_fake_vmm(&fx).await;
    let waiting = Arc::clone(&fx);
    let wait = tokio::spawn(async move {
        handshake_or_destroy(&waiting, id, Duration::from_millis(100)).await
    });
    let (words, gone) = panic_and_vmm_gone(&fx, id, vmm, wait).await;
    assert_eq!(
        words,
        format!("guest did not complete the vsock handshake within 100ms (sandbox_id={id})")
    );
    assert!(gone, "the VMM {vmm} must be gone after the panic");
}

/// A handshake that came gives the same figures as a missed one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_handshake_in_time_shows_the_machine_and_the_vmm_threads() {
    let fx = build_fixture().await;
    let (id, vmm) = create_over_the_fake_vmm(&fx).await;
    let _guest = handshake_as_guest(&fx, id).await;
    let handshake = wait_for_handshake_within(&fx, id, Duration::from_secs(5)).await;
    fx.backend
        .destroy(fx.mint_pass().await, id, "test done".into())
        .await
        .unwrap();
    let handshake = handshake.expect("the played guest has shaken hands");
    assert!(
        handshake
            .machine
            .starts_with(&format!("handshake of {id} after ")),
        "{}",
        handshake.machine
    );
    assert_figures_twice(&handshake.machine, vmm);
}

/// A guest that shakes hands and then says nothing: the exec that runs into the
/// host's cap gives the machine's figures, and the form that panics ends the VM
/// first. The words are the test's own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_silent_guests_exec_shows_the_machine_and_destroys_the_vm() {
    let fx = Arc::new(build_fixture().await);
    let (id, vmm) = create_over_the_fake_vmm(&fx).await;
    let _guest = handshake_as_guest(&fx, id).await;
    let command = || captured(&["/bin/true"], vec![], Duration::from_secs(5));
    let cap = Duration::from_millis(300);
    let want = "exec_in(\"/bin/true\") timed out after 300ms (guest not responding)";

    let exec = exec_within(&fx, fx.mint_pass().await, id, command(), cap).await;
    let execing = Arc::clone(&fx);
    let command = command();
    let panicking = tokio::spawn(async move { exec_or_destroy(&execing, id, command, cap).await });
    let (words, gone) = panic_and_vmm_gone(&fx, id, vmm, panicking).await;

    assert_eq!(exec.result.expect_err("the guest never answers"), want);
    assert_figures_twice(&exec.machine.expect("the cap gives the figures"), vmm);
    assert_eq!(words, want);
    assert!(gone, "the VMM {vmm} must be gone after the panic");
}

/// A report without an exit code (a stopped command) gives the figures too, and
/// one with an exit code gives none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_exec_without_an_exit_code_shows_the_machine() {
    use proxenos_proto::sandbox_control::{
        ExitFrame, SandboxControlFrame, sandbox_control_frame::Body,
    };
    let fx = build_fixture().await;
    let (id, vmm) = create_over_the_fake_vmm(&fx).await;
    let mut guest = handshake_as_guest(&fx, id).await;
    let mut execs = Vec::new();
    for (exit_code, signal) in [(-1, 15), (0, 0)] {
        let command = captured(&["/bin/true"], vec![], Duration::from_secs(5));
        let exec = exec_within(
            &fx,
            fx.mint_pass().await,
            id,
            command,
            Duration::from_secs(5),
        );
        let answer = async {
            let frame: SandboxControlFrame = guest.recv().await.unwrap().unwrap();
            let Some(Body::ExecRequest(request)) = frame.body else {
                panic!("want the exec, got {:?}", frame.body);
            };
            guest
                .send(&SandboxControlFrame {
                    body: Some(Body::ExitFrame(ExitFrame {
                        exec_id: request.exec_id,
                        exit_code,
                        signal,
                    })),
                })
                .await
                .unwrap();
        };
        execs.push(tokio::join!(exec, answer).0);
    }
    fx.backend
        .destroy(fx.mint_pass().await, id, "test done".into())
        .await
        .unwrap();

    let ended = execs.pop().unwrap();
    let stopped = execs.pop().unwrap();
    assert_eq!(stopped.result.unwrap().exit_code, None);
    assert_figures_twice(
        &stopped.machine.expect("no exit code gives the figures"),
        vmm,
    );
    assert_eq!(ended.result.unwrap().exit_code, Some(0));
    assert_eq!(ended.machine, None);
}

/// Run `argv` in the live guest with an explicit wall budget,
/// capturing stdout+stderr. Mints a fresh lifecycle pass per exec.
async fn exec_with_wall(
    fx: &Fixture,
    id: proxenos_types::SandboxId,
    argv: &[&str],
    env: Vec<EnvEntry>,
    wall: Duration,
) -> ExecutionReport {
    exec_or_destroy(fx, id, captured(argv, env, wall), wall + EXEC_HOST_GRACE).await
}

/// [`exec_with_wall`] with a caller-minted pass, reporting a timeout or an
/// exec error instead of panicking, for a test that must destroy its VM
/// before it asserts.
async fn try_exec_with_wall(
    fx: &Fixture,
    pass: CapabilityCheckPass,
    id: proxenos_types::SandboxId,
    argv: &[&str],
    env: Vec<EnvEntry>,
    wall: Duration,
) -> Result<ExecutionReport, String> {
    print_exec(
        fx,
        pass,
        id,
        captured(argv, env, wall),
        wall + EXEC_HOST_GRACE,
    )
    .await
}

/// How far past an exec's own wall time the host waits for its report.
const EXEC_HOST_GRACE: Duration = Duration::from_secs(10);

fn captured(argv: &[&str], env: Vec<EnvEntry>, wall_time: Duration) -> ExecCommand {
    ExecCommand {
        argv: argv.iter().map(|s| s.to_string()).collect(),
        env,
        cwd: None,
        stdin: None,
        capture_stdout: true,
        capture_stderr: true,
        wall_time,
    }
}

/// Panics when the exec or the capability check before it fails, or the exec
/// runs into the host's cap, once the VM is destroyed.
async fn exec_or_destroy(
    fx: &Fixture,
    id: SandboxId,
    command: ExecCommand,
    host_cap: Duration,
) -> ExecutionReport {
    let outcome = match fx.try_mint_pass().await {
        Ok(pass) => print_exec(fx, pass, id, command, host_cap).await,
        Err(e) => Err(format!("the capability check before the exec: {e}")),
    };
    match outcome {
        Ok(report) => report,
        Err(e) => destroy_and_panic(fx, id, e).await,
    }
}

/// [`exec_within`], its figures printed when it has any.
async fn print_exec(
    fx: &Fixture,
    pass: CapabilityCheckPass,
    id: SandboxId,
    command: ExecCommand,
    host_cap: Duration,
) -> Result<ExecutionReport, String> {
    let exec = exec_within(fx, pass, id, command, host_cap).await;
    if let Some(machine) = &exec.machine {
        eprintln!("{machine}");
    }
    exec.result
}

/// An exec's report or error and, for an error, no answer in time or a report
/// without an exit code, the machine's own figures from its start and its end
/// (owed/release-readiness/t13/201): they tell a guest that ran all the time
/// from one that waited.
struct CappedExec {
    result: Result<ExecutionReport, String>,
    machine: Option<String>,
}

async fn exec_within(
    fx: &Fixture,
    pass: CapabilityCheckPass,
    id: SandboxId,
    command: ExecCommand,
    host_cap: Duration,
) -> CappedExec {
    let argv_dbg = command.argv.join(" ");
    let reading = std::time::Instant::now();
    let vmm = vmm_of(fx, id).await;
    let before = machine_state(&vmm);
    let read_in = reading.elapsed();
    let fut = fx.backend.exec_in(pass, id, command);
    // Host-side timeout so a non-responding guest daemon loop fails FAST with a
    // clear message instead of hanging to nextest's global cap.
    let result = match tokio::time::timeout(host_cap, fut).await {
        Err(_) => Err(format!(
            "exec_in({argv_dbg:?}) timed out after {host_cap:?} (guest not responding)"
        )),
        Ok(Err(e)) => Err(format!("exec_in({argv_dbg:?}) in the live guest: {e:?}")),
        Ok(Ok(report)) => Ok(report),
    };
    let exited = matches!(&result, Ok(report) if report.exit_code.is_some());
    let machine = (!exited).then(|| {
        format!(
            "exec_in({argv_dbg:?}) on {id} gave no exit code\n== before it (read in {read_in:?})\n{before}== after it\n{}",
            machine_state(&vmm)
        )
    });
    CappedExec { result, machine }
}

/// [`exec_with_wall`] at the 8.2 default 15s budget.
async fn exec_full(
    fx: &Fixture,
    id: proxenos_types::SandboxId,
    argv: &[&str],
    env: Vec<EnvEntry>,
) -> ExecutionReport {
    exec_with_wall(fx, id, argv, env, Duration::from_secs(15)).await
}

async fn exec_sh(fx: &Fixture, id: proxenos_types::SandboxId, script: &str) -> ExecutionReport {
    exec_full(fx, id, &["sh", "-c", script], vec![]).await
}

fn out(r: &ExecutionReport) -> String {
    String::from_utf8_lossy(&r.stdout.clone().unwrap_or_default()).to_string()
}
fn err(r: &ExecutionReport) -> String {
    String::from_utf8_lossy(&r.stderr.clone().unwrap_or_default()).to_string()
}

/// The byzantion/9.4 live lane: a REAL Firecracker micro-VM with a writable
/// host `Bind` served as a 9p share (byzantion/9.3), proving the round-trip
/// both directions and the S8 mmap-exec property (an ELF and a shared object
/// on the 9p share mapped executable). S8 does not tell `cache=mmap` from
/// `cache=none`: both admit the private maps an exec makes
/// (owed/release-readiness/t13/134). Skips unless
/// PROXENOS_LIVE_FIRECRACKER_TESTS=1 + a guest image built from a tree carrying
/// the 9.4 `proxenos.mount9p` entrypoint branch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_writable_bind_roundtrip() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };

    // A real host directory bound rw at /workspace (a pre-baked guest role dir).
    let host_share = TempDir::new().unwrap();
    std::fs::write(
        host_share.path().join("from-host.txt"),
        b"host-wrote-this\n",
    )
    .unwrap();

    let spec = SandboxSpec {
        mounts: vec![Mount::Bind {
            host: host_share.path().to_path_buf(),
            guest: "/workspace".into(),
            readonly: false,
        }],
        ..live_vm_spec()
    };
    // Every pass is minted before create (one capability check per exec, as
    // `exec_sh` makes), and the probe reports each step's failure as a value,
    // so nothing between create and destroy may panic: a failing step still
    // destroys the VM before the test asserts.
    let write_pass = fx.mint_pass().await;
    let read_pass = fx.mint_pass().await;
    let s8_pass = fx.mint_pass().await;
    let destroy_pass = fx.mint_pass().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox with a writable 9p Bind");
    let probe: Result<(), String> = async {
        try_wait_for_handshake(&fx, sandbox.id).await?;
        eprintln!("FC-LIVE-9P: booted with /workspace bound over 9p");

        // Round-trip A: the guest writes -> the host observes the file on the share.
        let w = try_exec_with_wall(
            &fx,
            write_pass,
            sandbox.id,
            &[
                "sh",
                "-c",
                "echo guest-wrote-this > /workspace/from-guest.txt && sync",
            ],
            vec![],
            Duration::from_secs(15),
        )
        .await
        .map_err(|e| format!("round-trip A (guest write): {e}"))?;
        if w.exit_code != Some(0) {
            return Err(format!(
                "round-trip A: guest write failed (exit_code={:?}); stderr={}",
                w.exit_code,
                err(&w)
            ));
        }
        let host_saw = std::fs::read_to_string(host_share.path().join("from-guest.txt"))
            .map_err(|e| format!("round-trip A: the host must see the guest-written file: {e}"))?;
        if host_saw.trim() != "guest-wrote-this" {
            return Err(format!("round-trip A: guest->host 9p content {host_saw:?}"));
        }
        eprintln!("FC-LIVE-9P: guest->host write OK");

        // Round-trip B: the host wrote from-host.txt at setup -> the guest reads it.
        let r = try_exec_with_wall(
            &fx,
            read_pass,
            sandbox.id,
            &["sh", "-c", "cat /workspace/from-host.txt"],
            vec![],
            Duration::from_secs(15),
        )
        .await
        .map_err(|e| format!("round-trip B (guest read): {e}"))?;
        if r.exit_code != Some(0) || !out(&r).contains("host-wrote-this") {
            return Err(format!(
                "round-trip B: guest read failed (exit_code={:?}); out={} stderr={}",
                r.exit_code,
                out(&r),
                err(&r)
            ));
        }
        eprintln!("FC-LIVE-9P: host->guest read OK");

        // S8 (mmap-exec): a harness execve's tools out of /workspace and its
        // runtimes load shared objects from it (esbuild, `.node` addons), so an
        // ELF on the share must be mapped executable by the kernel's ELF loader,
        // and a shared object on it by `ld.so` (the `_dl_map_object` path a
        // `dlopen` takes). Both files are copied from the guest's rootfs and are
        // small, so the step writes little to the share: `cat` needs only
        // libc, and libattr is a Pre-Depends of Essential coreutils. Exit 0 alone
        // does not prove the preload half (`ld.so` only warns about a preload it
        // cannot map, then runs the program), so the program prints its own maps
        // and each file must have an executable mapping by its path on the share.
        // Both maps are private, so S8 pins exec-mappability, not the cache mode.
        let x = try_exec_with_wall(
            &fx,
            s8_pass,
            sandbox.id,
            &[
                "sh",
                "-c",
                concat!(
                    "set -e; cp /usr/bin/cat /workspace/s8-cat; ",
                    "cp /usr/lib/x86_64-linux-gnu/libattr.so.1 /workspace/s8-libattr.so.1; ",
                    "LD_PRELOAD=/workspace/s8-libattr.so.1 /workspace/s8-cat /proc/self/maps",
                ),
            ],
            vec![],
            Duration::from_secs(15),
        )
        .await
        .map_err(|e| format!("S8 mmap-exec: {e}"))?;
        let s8_ms = x.wall_time_elapsed.as_millis();
        let maps = out(&x);
        if x.exit_code != Some(0) {
            return Err(format!(
                "S8 mmap-exec: the script did not exit 0 (exit_code={:?}, termination={:?}); \
                 stdout={maps} stderr={}",
                x.exit_code,
                x.termination,
                err(&x)
            ));
        }
        for path in ["/workspace/s8-cat", "/workspace/s8-libattr.so.1"] {
            // A maps line's fields: address, perms, offset, dev, inode, path.
            let mapped_exec = maps.lines().any(|line| {
                let fields: Vec<&str> = line.split_ascii_whitespace().collect();
                fields.get(1).is_some_and(|perms| perms.contains('x'))
                    && fields.get(5) == Some(&path)
            });
            if !mapped_exec {
                return Err(format!(
                    "S8 mmap-exec: no executable mapping of {path}; stdout={maps} stderr={}",
                    err(&x)
                ));
            }
        }
        eprintln!(
            "FC-LIVE-9P: S8 mmap-exec OK (cat + libattr.so.1 mapped from the share; {s8_ms} ms)"
        );
        Ok(())
    }
    .await;
    if let Err(e) = &probe {
        eprintln!("FC-LIVE-9P: failed, destroying before the assert: {e}");
    }
    fx.backend
        .destroy(destroy_pass, sandbox.id, "test done".into())
        .await
        .expect("destroy the writable-bind sandbox");
    if let Err(e) = probe {
        panic!("{e}");
    }
}

/// A folder shared read-only with a REAL micro-VM can be read and not changed, and
/// it is proxd that refuses (ADR 0026 decision 5, owed release-readiness t7/06).
///
/// Two boots. In the first the guest is as every guest is: it mounts the share
/// read-only and its own landlock refuses a write as well. In the second it was told
/// that the share is writable, as if its own protection were gone: a program in this
/// guest may not remount, so the test cannot take that off from inside. The mount
/// has to read `rw` there, or nothing would show who refuses. A writable share
/// beside it takes a write in both, so "refused" is not "broken".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_read_only_bind_is_refused_by_proxd() {
    // Each line ends with the exit code of one command, its message before it.
    const SCRIPT: &str = r#"
cd /workspace || exit 9
echo "MOUNT $(grep ' /workspace ' /proc/self/mounts)"
echo "READ $(cat seed.txt)"
echo "LIST $(ls | tr '\n' ' ')"
flock seed.txt true 2>&1; echo "FLOCK $?"
touch /harness/ctl 2>&1; echo "CONTROL $?"
touch new 2>&1; echo "CREATE $?"
(echo changed > seed.txt) 2>&1; echo "TRUNCATE $?"
(echo changed >> seed.txt) 2>&1; echo "APPEND $?"
mkdir new 2>&1; echo "MKDIR $?"
ln -s seed.txt new 2>&1; echo "SYMLINK $?"
ln seed.txt new 2>&1; echo "LINK $?"
mv seed.txt new 2>&1; echo "RENAME $?"
rm -f seed.txt 2>&1; echo "UNLINK $?"
rmdir empty 2>&1; echo "RMDIR $?"
chmod 600 seed.txt 2>&1; echo "MODE $?"
touch -d @1 seed.txt 2>&1; echo "TIMES $?"
exit 0
"#;
    const REFUSED: [&str; 11] = [
        "CREATE", "TRUNCATE", "APPEND", "MKDIR", "SYMLINK", "LINK", "RENAME", "UNLINK", "RMDIR",
        "MODE", "TIMES",
    ];
    for told_writable in [false, true] {
        let Some(mut fx) = build_live_fixture().await else {
            return;
        };
        if told_writable {
            Arc::get_mut(&mut fx.backend)
                .expect("nobody else holds the backend yet")
                .tell_the_guest_every_share_is_writable();
        }
        let kept = TempDir::new().unwrap();
        std::fs::write(kept.path().join("seed.txt"), b"seed\n").unwrap();
        std::fs::create_dir(kept.path().join("empty")).unwrap();
        let shared = TempDir::new().unwrap();
        // The names with their modes and times, and the bytes of the one file.
        let state = |folder: &Path| {
            use std::os::unix::fs::MetadataExt;
            let mut names: Vec<_> = std::fs::read_dir(folder)
                .unwrap()
                .map(|entry| {
                    let entry = entry.unwrap();
                    let meta = entry.metadata().unwrap();
                    (entry.file_name(), meta.mode(), meta.mtime(), meta.nlink())
                })
                .collect();
            names.sort();
            (names, std::fs::read(folder.join("seed.txt")).ok())
        };
        let before = state(kept.path());

        let spec = SandboxSpec {
            mounts: vec![
                Mount::Bind {
                    host: kept.path().to_path_buf(),
                    guest: "/workspace".into(),
                    readonly: true,
                },
                Mount::Bind {
                    host: shared.path().to_path_buf(),
                    guest: "/harness".into(),
                    readonly: false,
                },
            ],
            ..live_vm_spec()
        };
        // Minted before create, and the probe's failure is a value: nothing between
        // create and destroy may panic.
        let exec_pass = fx.mint_pass().await;
        let destroy_pass = fx.mint_pass().await;
        let sandbox = fx
            .backend
            .create(
                fx.mint_pass().await,
                spec,
                fx.user,
                None,
                fx.session,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await
            .expect("create a real Firecracker sandbox with a read-only 9p Bind");
        let probe = async {
            try_wait_for_handshake(&fx, sandbox.id).await?;
            let argv = ["sh", "-c", SCRIPT];
            let wall = Duration::from_secs(30);
            try_exec_with_wall(&fx, exec_pass, sandbox.id, &argv, vec![], wall).await
        }
        .await;
        fx.backend
            .destroy(destroy_pass, sandbox.id, "test done".into())
            .await
            .expect("destroy the read-only-bind sandbox");

        let report = probe.unwrap_or_else(|e| panic!("told_writable {told_writable}: {e}"));
        let said = out(&report);
        eprintln!("FC-LIVE-9P-RO told_writable={told_writable}:\n{said}");
        assert_eq!(report.exit_code, Some(0), "stderr: {}", err(&report));
        let line = |key: &str| -> &str {
            said.lines()
                .find_map(|line| line.strip_prefix(&format!("{key} ")))
                .unwrap_or_else(|| panic!("no {key} line in:\n{said}"))
        };
        assert_eq!(line("READ"), "seed");
        assert_eq!(line("LIST"), "empty seed.txt ");
        // It opens the file for reading, with O_CREAT.
        assert_eq!(line("FLOCK"), "0", "{said}");
        assert_eq!(line("CONTROL"), "0", "{said}");
        let options = line("MOUNT").split(' ').nth(3).unwrap_or_default();
        let mounted = if told_writable { "rw" } else { "ro" };
        assert_eq!(options.split(',').next(), Some(mounted), "{said}");
        for key in REFUSED {
            assert_ne!(line(key), "0", "{key} was not refused:\n{said}");
        }
        if told_writable {
            // Nothing in the guest stands in the way, so each refusal is proxd's own.
            let by_proxd = said.matches("Read-only file system").count();
            assert_eq!(by_proxd, REFUSED.len(), "{said}");
        }
        assert_eq!(
            state(kept.path()),
            before,
            "told_writable {told_writable}: the read-only folder changed on the host"
        );
        assert!(shared.path().join("ctl").exists());
    }
}

/// A Unix socket of the host's in a folder that a micro-VM shares answers nobody in
/// the guest (`crate::shared_folder_socket`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_a_host_socket_in_a_shared_folder_answers_no_guest() {
    use crate::shared_folder_socket::HostSocket;
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let folder = TempDir::new().unwrap();
    let socket = HostSocket::listen(folder.path());
    let mut spec = live_vm_spec();
    spec.mounts.push(Mount::Bind {
        host: folder.path().to_path_buf(),
        guest: "/workspace".into(),
        readonly: false,
    });
    // Nothing between create and destroy may panic: see the round trip above.
    let probe_pass = fx.mint_pass().await;
    let destroy_pass = fx.mint_pass().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox with a shared folder");
    let outcome: Result<(), String> = async {
        try_wait_for_handshake(&fx, sandbox.id).await?;
        socket.answers_the_host().await?;
        let probe = HostSocket::guest_probe("/workspace");
        let argv = probe.each_ref().map(String::as_str);
        let wall = Duration::from_secs(30);
        let r = try_exec_with_wall(&fx, probe_pass, sandbox.id, &argv, vec![], wall).await?;
        eprintln!("the guest: {:?} {}{}", r.exit_code, out(&r), err(&r));
        socket.answers_the_host().await?;
        socket.judge(&out(&r), "a socket, ECONNREFUSED")
    }
    .await;
    fx.backend
        .destroy(destroy_pass, sandbox.id, "test done".into())
        .await
        .expect("destroy the sandbox");
    outcome.unwrap();
}

/// The byzantion/8.2 live lane: boot a REAL Firecracker micro-VM from the
/// production guest image, complete the vsock handshake (the happy path 8.1
/// deferred), and prove the FULL in-guest MAC stack + exec via the guest's
/// own userland — no binary upload. One VM boot covers every probe (the boot
/// is the expensive part). Skips unless PROXENOS_LIVE_FIRECRACKER_TESTS=1.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_boot_handshake_exec_and_mac_stack() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };

    let t0 = std::time::Instant::now();
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            live_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox");
    assert_eq!(sandbox.kind, SandboxKind::NativeLinuxVm);

    // Handshake: guest boots vmlinux -> /sbin/proxenos-init -> the x86_64-musl
    // entrypoint -> AF_VSOCK 2:52000 -> SandboxControlHello nonce handshake.
    let handshake_elapsed = wait_for_handshake(&fx, sandbox.id).await - t0;
    eprintln!(
        "FC-LIVE: create -> handshake-ready in {:.2}s (2s boot budget)",
        handshake_elapsed.as_secs_f64()
    );

    // owed/release-readiness/t11/01: `destroy` SIGKILLs the VMM through its
    // pidfd, which signals one process, not its group. That equals the
    // group kill it replaced only while the group is the VMM alone (no
    // jailer, no fork) — the trigger to revisit the kill if this fails.
    // Counts processes (`/proc/<pid>`), not threads, on the booted VM.
    let record = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    let vmm = FcHandle::parse(record.backend_handle.as_deref().unwrap()).unwrap();
    // Parsed from `/proc/<pid>/stat`, not `getpgid`: the scan reaches kernel
    // threads, whose pgrp is 0, and rustix debug-asserts a positive pgid.
    let pgrp_of = |pid: i32| -> Option<i32> {
        let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
        let after_comm = &stat[stat.iter().rposition(|&b| b == b')')? + 1..];
        // Fields after `comm`: state, ppid, pgrp.
        std::str::from_utf8(after_comm)
            .ok()?
            .split_whitespace()
            .nth(2)?
            .parse()
            .ok()
    };
    let group: Vec<i32> = std::fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse::<i32>().ok())
        .filter(|&pid| pgrp_of(pid) == Some(vmm.pid))
        .collect();
    assert_eq!(
        group,
        vec![vmm.pid],
        "the VMM's process group must be the VMM alone"
    );

    // (a) node --version — the DEFINITIVE clone3->ENOSYS proof. Node's libuv
    // threadpool calls pthread_create -> clone3; if the in-guest seccomp filter
    // returned EPERM (not ENOSYS) for clone3, glibc would NOT fall back to
    // clone and node would abort. It running proves the stacked clone3 override
    // works AND that a multithreaded glibc harness runs under the jail.
    let node = exec_full(&fx, sandbox.id, &["node", "--version"], vec![]).await;
    assert_eq!(
        node.exit_code,
        Some(0),
        "node --version exit; stderr={}",
        err(&node)
    );
    let node_out = out(&node);
    assert!(
        node_out.starts_with("v24"),
        "node --version => {node_out:?} (want v24.x)"
    );
    eprintln!(
        "FC-LIVE: node {} runs jailed (clone3->ENOSYS fallback OK)",
        node_out.trim()
    );

    // (b) seccomp + no_new_privs on PID 1 (the entrypoint), inherited by every
    // child. Seccomp: 2 == SECCOMP_MODE_FILTER.
    let status = exec_sh(
        &fx,
        sandbox.id,
        "grep -E '^(Seccomp|NoNewPrivs):' /proc/1/status",
    )
    .await;
    let status_out = out(&status);
    assert!(
        status_out.contains("Seccomp:\t2"),
        "PID1 Seccomp mode: {status_out:?} (want 2)"
    );
    assert!(
        status_out.contains("NoNewPrivs:\t1"),
        "PID1 NoNewPrivs: {status_out:?} (want 1)"
    );

    // (c) landlock scoping: the tmpfs /tmp is RW (allowed); creating a file
    // under /dev (devtmpfs — a WRITABLE fs, but landlock grants only RO on `/`)
    // is DENIED. The RO ext4 rootdisk cannot explain the /dev denial (it is a
    // separate writable fs), so this discriminates landlock specifically.
    let tmp_ok = exec_sh(&fx, sandbox.id, "touch /tmp/proxenos-rw && echo TMPOK").await;
    assert!(
        out(&tmp_ok).contains("TMPOK"),
        "landlock should ALLOW RW on tmpfs /tmp: {}",
        out(&tmp_ok)
    );
    let dev = exec_sh(
        &fx,
        sandbox.id,
        "touch /dev/proxenos-probe 2>&1; echo EXIT=$?",
    )
    .await;
    assert!(
        !out(&dev).contains("EXIT=0"),
        "landlock should DENY creating /dev/<file>: {}",
        out(&dev)
    );

    // The same rule on a file that exists: /proc is a writable mount, and this
    // process owns its own oom_score_adj, so only landlock refuses to open it for
    // writing and to truncate it (two rights), with EACCES. Reading it works.
    let proc = perl_errnos(
        &fx,
        sandbox.id,
        r#"$f = "/proc/self/oom_score_adj";
           e(sysopen(F, $f, O_WRONLY)); e(truncate($f, 0)); e(open(G, "<", $f));"#,
    )
    .await;
    assert_eq!(proc, "13 13 0", "want EACCES, EACCES and a read");

    // (d) RO rootdisk: EROFS on the ext4 rootfs.
    let etc = exec_sh(
        &fx,
        sandbox.id,
        "touch /etc/proxenos-probe 2>&1; echo EXIT=$?",
    )
    .await;
    assert!(
        !out(&etc).contains("EXIT=0"),
        "the RO ext4 rootdisk should reject /etc writes: {}",
        out(&etc)
    );

    // Landlock restricts none of these at any ABI: the mode, the owner, the times,
    // an extended attribute (setxattr, 188) and the inode flags (FS_IOC_SETFLAGS).
    // Only the read-only root disk refuses them, with EROFS.
    let meta = perl_errnos(
        &fx,
        sandbox.id,
        r#"$f = "/etc/debian_version"; $n = "user.proxenos"; $v = "x"; $l = pack("L", 0);
           e(chmod(0600, $f)); e(chown(0, 0, $f)); e(utime(1, 1, $f));
           e(syscall(188, $f, $n, $v, 1, 0) == 0);
           open(F, "<", $f); e(ioctl(F, 0x40086602, $l));"#,
    )
    .await;
    assert_eq!(meta, "30 30 30 30 30", "want EROFS for each");

    // (e) seccomp DENIES a non-allow-listed syscall: mount(2). As root the
    // guest could otherwise mount; the filter returns EPERM.
    let mnt = exec_sh(
        &fx,
        sandbox.id,
        "mkdir -p /tmp/m; mount -t tmpfs none /tmp/m 2>&1; echo EXIT=$?",
    )
    .await;
    assert!(
        !out(&mnt).contains("EXIT=0"),
        "seccomp should DENY mount(2): {}",
        out(&mnt)
    );
    // The allow-list itself: mode 2 above is any filter's, and mount(2) also wants
    // a capability that this guest root does not have. keyctl (250) with an
    // operation that does not exist gets EPERM from the allow-list alone; the
    // kernel would say EOPNOTSUPP.
    let keyctl = perl_errnos(
        &fx,
        sandbox.id,
        "e(syscall(250, 2147483647, 0, 0, 0, 0) == 0);",
    )
    .await;
    assert_eq!(keyctl, "1", "want EPERM");

    // (f) exec-time env delivery to children (the post-handshake CredentialEnv
    // frame rides the same shared control channel — covered by control_host's
    // host-side test + the AVF/HCS live proofs; the full credential path is the
    // 8.5 flagship).
    let env_echo = exec_full(
        &fx,
        sandbox.id,
        &["sh", "-c", "printf %s \"$PROXENOS_LIVE\""],
        vec![EnvEntry {
            name: "PROXENOS_LIVE".into(),
            value: EnvValue::Literal("marker-8-2".into()),
        }],
    )
    .await;
    assert_eq!(
        out(&env_echo),
        "marker-8-2",
        "exec-time env var must reach the child"
    );

    eprintln!("FC-LIVE: all MAC-stack + exec probes passed");
    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "live test done".into())
        .await
        .expect("destroy");
}

/// All micro-VMs of an image share one root disk. What one tries to change on it,
/// a truncation included, is refused with EROFS, and one that boots afterwards, with
/// no cache of its own yet, finds the file as it was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_a_sandbox_cannot_change_the_root_disk_that_others_share() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    const FACTS: &str = "stat -c '%a %u %g %s %Y' /etc/debian_version; cksum /etc/debian_version";
    let mut seen = Vec::new();
    let mut tries = String::new();
    for changes in [true, false] {
        let sandbox = fx
            .backend
            .create(
                fx.mint_pass().await,
                live_vm_spec(),
                fx.user,
                None,
                fx.session,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await
            .expect("create a real Firecracker sandbox");
        wait_for_handshake(&fx, sandbox.id).await;
        seen.push(out(&exec_sh(&fx, sandbox.id, FACTS).await));
        if changes {
            tries = perl_errnos(
                &fx,
                sandbox.id,
                r#"$f = "/etc/debian_version";
                   e(truncate($f, 0)); e(chmod(0600, $f)); e(chown(1, 1, $f));
                   e(utime(1, 1, $f)); e(unlink($f)); e(sysopen(F, "$f.new", O_WRONLY | O_CREAT));"#,
            )
            .await;
            // What a writable disk took would else be lost with this VM.
            exec_sh(&fx, sandbox.id, "sync").await;
        }
        fx.backend
            .destroy(fx.mint_pass().await, sandbox.id, "live test done".into())
            .await
            .expect("destroy");
    }
    assert_eq!(seen[0].lines().count(), 2, "INSTRUMENT: {seen:?}");
    assert_eq!(
        (tries.as_str(), &seen[1]),
        ("30 30 30 30 30 30", &seen[0]),
        "want EROFS for each, and the file unchanged"
    );
}

/// Run `script` in the guest's perl (in every Debian image: perl-base), where
/// `e(call)` prints 0 for a call that worked and else its errno.
async fn perl_errnos(fx: &Fixture, id: SandboxId, script: &str) -> String {
    let script =
        format!(r#"use Fcntl; sub e {{ push @e, $_[0] ? 0 : $! + 0 }} {script} print "@e""#);
    let r = exec_full(fx, id, &["perl", "-e", &script], vec![]).await;
    assert_eq!(r.exit_code, Some(0), "perl; stderr={}", err(&r));
    out(&r)
}

/// An exec that takes more memory than the guest's execs may have is killed, by
/// the limit on the execs' own cgroup and not by a guest that ran out of memory;
/// the sandbox lives on and runs the next exec. Skips unless
/// PROXENOS_LIVE_FIRECRACKER_TESTS=1.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_an_exec_over_the_memory_limit_is_killed_and_the_sandbox_lives_on() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            live_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox");
    wait_for_handshake(&fx, sandbox.id).await;

    // 4 MiB at a time up to 1 GiB, twice the VM's memory; one piece of that size
    // would be refused at once instead.
    let hog = try_exec_with_wall(
        &fx,
        fx.mint_pass().await,
        sandbox.id,
        &[
            "perl",
            "-e",
            r#"push @a, "a" x (1 << 22) for 1..256; print "all of it""#,
        ],
        vec![],
        Duration::from_secs(60),
    )
    .await;
    let kills = exec_sh(
        &fx,
        sandbox.id,
        "cat /sys/fs/cgroup/proxenos-exec/memory.events",
    )
    .await;
    let row = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "live test done".into())
        .await
        .expect("destroy");

    let hog = hog.expect("the killed exec reports");
    assert_eq!(
        (hog.exit_code, &hog.termination),
        (None, &Some(TerminationReason::Killed { signal: 9 })),
        "stdout {:?} stderr {:?}",
        out(&hog),
        err(&hog)
    );
    // `oom_kill` alone counts a kill by a guest that ran out of memory too; `oom`
    // counts only that this cgroup was at its own limit.
    let kills = out(&kills);
    for counter in ["oom", "oom_kill"] {
        assert!(
            kills
                .lines()
                .any(|l| l.starts_with(&format!("{counter} ")) && !l.ends_with(" 0")),
            "want {counter} above 0: {kills:?}"
        );
    }
    assert!(
        row.sandbox.terminated_at.is_none(),
        "the sandbox outlives its exec: {:?}",
        row.sandbox.termination_reason
    );
}

/// Landlock gates device ioctls in the Firecracker guest (`IoctlDev`, landlock
/// ABI 5): on a node outside the entrypoint's `DEFAULT_WRITABLE_DEVICES` an ioctl
/// fails with EACCES, and a terminal's still work. The node is the root disk: every
/// exec can open it to read, and its size (`BLKGETSIZE64`) is not one of the few
/// ioctls that landlock leaves alone. A guest kernel below ABI 5 drops the right
/// silently and answers with the size, which nothing else would notice. perl is in
/// every Debian image (perl-base).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_landlock_refuses_a_device_ioctl_outside_the_list() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let probe_pass = fx.mint_pass().await;
    let destroy_pass = fx.mint_pass().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            live_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox");
    // Each line: what was asked, then 0 or the errno. 444 is landlock_create_ruleset,
    // which with these arguments only answers the kernel's ABI.
    let script = r#"
        sub ask {
            my ($name, $path, $mode, $request, $size) = @_;
            open(my $node, $mode, $path) or return print "$name open ", $!+0, "\n";
            my $answer = "\0" x $size;
            print "$name ", (ioctl($node, $request, $answer) ? 0 : $!+0), "\n";
        }
        ask("disk-size", "/dev/vda", "<", 0x80081272, 8);
        ask("pty-number", "/dev/ptmx", "+<", 0x80045430, 4);
        print "abi ", syscall(444, 0, 0, 1), "\n";
    "#;
    let probe: Result<ExecutionReport, String> = async {
        try_wait_for_handshake(&fx, sandbox.id).await?;
        try_exec_with_wall(
            &fx,
            probe_pass,
            sandbox.id,
            &["perl", "-e", script],
            vec![],
            Duration::from_secs(15),
        )
        .await
    }
    .await;
    fx.backend
        .destroy(destroy_pass, sandbox.id, "test done".into())
        .await
        .expect("destroy");
    let report = probe.unwrap_or_else(|e| panic!("{e}"));
    let answers = out(&report);
    eprintln!("FC-LIVE-IOCTL: {}", answers.trim().replace('\n', "; "));
    assert_eq!(report.exit_code, Some(0), "stderr={}", err(&report));
    let lines: Vec<&str> = answers.lines().collect();
    assert!(
        lines.contains(&"pty-number 0"),
        "a terminal's ioctl must work: {lines:?}"
    );
    assert!(
        lines.contains(&"disk-size 13"),
        "landlock must refuse the disk's ioctl with EACCES (13): {lines:?}"
    );
}

/// `future/0187`: a non-ASCII spec env literal rides the Firecracker kernel
/// command line whole and reaches an exec's environment, as on AVF and HCS.
/// The refusal this replaced cited an ASCII-only loader that the shipped VMM
/// (then v1.16.2) does not have. The handshake and exec failures come back as
/// values and the VM is destroyed before the assertion, so a red run leaks no
/// VMM. Skips unless PROXENOS_LIVE_FIRECRACKER_TESTS=1.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_carries_a_non_ascii_env_literal() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let spec = SandboxSpec {
        env: vec![
            EnvEntry {
                name: "GIT_AUTHOR_NAME".into(),
                value: EnvValue::Literal("Jos\u{e9}".into()),
            },
            EnvEntry {
                name: "PROXENOS_T7C_CJK".into(),
                value: EnvValue::Literal("\u{65e5}\u{672c}".into()),
            },
        ],
        ..live_vm_spec()
    };
    // Both passes are minted before create, and the probe reports failures
    // as values, so nothing between create and destroy may panic.
    let exec_pass = fx.mint_pass().await;
    let destroy_pass = fx.mint_pass().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create admits a non-ASCII literal on Firecracker");
    let probe: Result<String, String> = async {
        try_wait_for_handshake(&fx, sandbox.id).await?;
        let report = try_exec_with_wall(
            &fx,
            exec_pass,
            sandbox.id,
            &[
                "sh",
                "-c",
                "printf '%s|%s' \"$GIT_AUTHOR_NAME\" \"$PROXENOS_T7C_CJK\"",
            ],
            vec![],
            Duration::from_secs(15),
        )
        .await?;
        Ok(out(&report))
    }
    .await;
    fx.backend
        .destroy(destroy_pass, sandbox.id, "live test done".into())
        .await
        .expect("destroy");
    assert_eq!(
        probe.as_deref(),
        Ok("Jos\u{e9}|\u{65e5}\u{672c}"),
        "the exec must see both literals whole"
    );
}

/// The byzantion/8.4 live egress arms (the v1.0/3.8 E2E shape on the
/// micro-VM tier): an in-guest `git clone` of an allowed host tunnels
/// guest relay → `_52001` mux → the real CONNECT proxy → real DNS +
/// TLS (no `-k`: verification against the guest CA bundle), and a
/// clone of a real, resolvable OUT-of-policy host is 403'd at the
/// proxy on the CONNECT line — no gitlab traffic ever leaves the
/// host. Additionally gated on `PROXENOS_LIVE_INTERNET_TESTS`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_egress_git_clone_allow_and_deny() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    if std::env::var_os("PROXENOS_LIVE_INTERNET_TESTS").is_none() {
        eprintln!("skipping live egress git-clone arms: set PROXENOS_LIVE_INTERNET_TESTS=1");
        return;
    }

    // github.com apex (load-bearing: a SubdomainGlob does NOT match
    // the bare apex git dials) + *.github.com (codeload and friends),
    // 443/HTTPS — the daemon e2e's `github_clone_policy` shape.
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
    let np_cap = issue_network_policy_cap(&fx, &policy).await;
    let spec = SandboxSpec {
        networking: NetworkingMode::DnsAllowList(policy),
        ..live_vm_spec()
    };
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap),
                ssh_dial: None,
            },
        )
        .await
        .expect("create a real Firecracker sandbox");
    wait_for_handshake(&fx, sandbox.id).await;

    // Explicit proxy env on the exec — the daemon e2e's git idiom
    // (git/libcurl reads the lowercase form; the injected PID-1 env
    // also carries both, this makes the exec self-contained).
    let proxy_env = || {
        ["https_proxy", "HTTPS_PROXY"]
            .into_iter()
            .map(|name| EnvEntry {
                name: name.into(),
                value: EnvValue::Literal("http://127.0.0.2:3128".into()),
            })
            .collect::<Vec<_>>()
    };

    // Allow: a shallow clone of the tiny public repo materializes.
    let clone = exec_with_wall(
        &fx,
        sandbox.id,
        &[
            "git",
            "clone",
            "--depth",
            "1",
            "https://github.com/octocat/Hello-World.git",
            "/tmp/hello",
        ],
        proxy_env(),
        Duration::from_secs(60),
    )
    .await;
    assert_eq!(
        clone.exit_code,
        Some(0),
        "allow-arm git clone must succeed through the proxy; stderr={}",
        err(&clone)
    );
    let readme = exec_sh(&fx, sandbox.id, "test -f /tmp/hello/README && echo HAVE").await;
    assert!(
        out(&readme).contains("HAVE"),
        "the clone must materialize content, not just exit 0"
    );
    eprintln!("FC-LIVE: allow-arm git clone through the CONNECT proxy OK");

    // Deny: the out-of-policy host is refused at the proxy.
    let denied = exec_with_wall(
        &fx,
        sandbox.id,
        &[
            "git",
            "clone",
            "--depth",
            "1",
            "https://gitlab.com/gitlab-org/gitlab-test.git",
            "/tmp/blocked",
        ],
        proxy_env(),
        Duration::from_secs(60),
    )
    .await;
    assert_ne!(
        denied.exit_code,
        Some(0),
        "deny-arm git clone must fail (proxy 403); stdout={} stderr={}",
        out(&denied),
        err(&denied)
    );
    eprintln!("FC-LIVE: deny-arm git clone refused at the proxy OK");

    // Both decisions audited through the shared proxy (the 4
    // `network.*` kinds; the FC diff added none).
    wait_for_kind(&fx.audit, "network.connection_allowed").await;
    wait_for_kind(&fx.audit, "network.connection_denied").await;

    fx.backend
        .destroy(
            fx.mint_pass().await,
            sandbox.id,
            "live egress arms done".into(),
        )
        .await
        .expect("destroy");
}

/// The `/proc/<pid>/cgroup` → `/sys/fs/cgroup<path>` derivation, local
/// to the test crate (the crate-internal helper is `pub(crate)`).
fn cgroup_dir_of(pid: i32) -> Option<PathBuf> {
    let contents = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    contents.lines().find_map(|l| {
        l.strip_prefix("0::")
            .map(|rel| PathBuf::from(format!("/sys/fs/cgroup{}", rel.trim())))
    })
}

/// The byzantion/8.4 live VM-OOM arm (ledger 14): tighten the live
/// scope's memory ceiling under a booted guest — the kernel genuinely
/// OOM-kills the real VMM, the supervisor's immediate `memory.events`
/// read classifies `MemoryLimitExceeded`, and the audit trail records
/// the discriminant. The ceiling is tightened HOST-side because with
/// the `VMM_MEMORY_OVERHEAD_BYTES` headroom no in-guest workload can
/// trip the host kill by design — in-guest exhaustion is the GUEST
/// kernel's OOM killer (`future/0011` pt 2's own observation).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_vm_oom_classified_memory_limit_exceeded() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };

    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            live_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox");
    wait_for_handshake(&fx, sandbox.id).await;

    // The VMM pid from the persisted handle; its scope from /proc.
    let record = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    let handle = FcHandle::parse(record.backend_handle.as_deref().unwrap()).unwrap();
    let scope = cgroup_dir_of(handle.pid).expect(
        "the VMM must be resolvable to a cgroup (placement degraded? \
         no session bus on this host?)",
    );
    assert!(
        scope.to_string_lossy().contains("proxenos-vm"),
        "expected the per-sandbox scope, got {}",
        scope.display()
    );

    // Fault incompressible ANON guest RAM (not /tmp — a 16 MiB tmpfs)
    // so the VMM RSS sits well above the tightened ceiling: guest
    // memory once faulted stays mapped in the balloonless VMM even
    // after the in-guest process exits (the monotone-RSS property),
    // and random content defeats zram folding.
    let fault = exec_sh(
        &fx,
        sandbox.id,
        "node -e 'const b = Buffer.alloc(64 << 20); \
         require(\"crypto\").randomFillSync(b); console.log(\"FAULTED\")'",
    )
    .await;
    assert!(
        out(&fault).contains("FAULTED"),
        "guest RAM faulting failed; stdout={} stderr={}",
        out(&fault),
        err(&fault)
    );

    // Tighten: swap off FIRST (else host swap absorbs the pressure and
    // no kill fires), then a 32 MiB ceiling — far below the booted
    // guest's faulted RSS. The scope is user-owned (Delegate), so
    // plain fs writes work.
    std::fs::write(scope.join("memory.swap.max"), "0").expect("write memory.swap.max");
    std::fs::write(scope.join("memory.max"), "33554432").expect("write memory.max");

    // The kernel kills the VMM; the supervisor classifies + audits.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    let reason = loop {
        let r = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
        if let Some(reason) = r.sandbox.termination_reason {
            break reason;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "sandbox not terminated within 15s of the ceiling kill"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(
        reason,
        TerminationReason::MemoryLimitExceeded,
        "the OOM-killed VM must classify MemoryLimitExceeded"
    );

    // The audit record carries the (existing, append-only) string.
    let entries = wait_for_kind(&fx.audit, "sandbox.unexpected_termination").await;
    assert!(
        entries.iter().any(|e| {
            audit_proto::SandboxUnexpectedTerminationPayload::decode(e.payload.as_slice())
                .map(|p| {
                    p.sandbox_id == sandbox.id.0.to_string()
                        && p.termination_reason == "memory_limit_exceeded"
                })
                .unwrap_or(false)
        }),
        "expected sandbox.unexpected_termination with memory_limit_exceeded"
    );
    eprintln!("FC-LIVE: VM-level OOM classified memory_limit_exceeded OK");
}

/// A file name or link target that is not UTF-8 is an error for the guest program
/// that uses it, and the share goes on working. A file that the host has given
/// such a name is missing from a listing, which gives the others. Skips unless
/// PROXENOS_LIVE_FIRECRACKER_TESTS=1.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_share_works_after_a_name_that_is_not_utf8() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let host_share = TempDir::new().unwrap();
    let unreadable = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"h\xff");
    std::fs::write(host_share.path().join(unreadable), b"x").unwrap();
    std::fs::write(host_share.path().join("listed.txt"), b"x").unwrap();
    let spec = SandboxSpec {
        mounts: vec![Mount::Bind {
            host: host_share.path().to_path_buf(),
            guest: "/workspace".into(),
            readonly: false,
        }],
        ..live_vm_spec()
    };
    let exec_pass = fx.mint_pass().await;
    let destroy_pass = fx.mint_pass().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a Firecracker sandbox with a 9p share");
    let script = r#"
cd /workspace
ls; echo "LS rc=$?"
bad="$(printf '\377\376')"
ln -s "$bad" link; echo "LINK rc=$?"
echo x > "$bad"; echo "FILE rc=$?"
echo after > after.txt; echo "WRITE rc=$?"
echo "READ $(cat after.txt)"
"#;
    // Nothing between create and destroy may panic: the VM goes first.
    let report = match try_wait_for_handshake(&fx, sandbox.id).await {
        Ok(_) => {
            try_exec_with_wall(
                &fx,
                exec_pass,
                sandbox.id,
                &["sh", "-c", script],
                vec![],
                Duration::from_secs(30),
            )
            .await
        }
        Err(e) => Err(e),
    };
    fx.backend
        .destroy(destroy_pass, sandbox.id, "test done".into())
        .await
        .expect("destroy the sandbox");
    let report = report.expect("the script runs in the guest");
    let (stdout, stderr) = (out(&report), err(&report));
    eprintln!("FC-LIVE-9P-NAMES:\n{stdout}{stderr}");
    for (line, there) in [
        ("listed.txt", true),
        ("LS rc=0", true),
        ("LINK rc=0", false),
        ("FILE rc=0", false),
        ("WRITE rc=0", true),
        ("READ after", true),
    ] {
        assert_eq!(stdout.contains(line), there, "{line}:\n{stdout}{stderr}");
    }
    assert_eq!(
        std::fs::read(host_share.path().join("after.txt")).unwrap(),
        b"after\n"
    );
}

/// Characterization: WHICH link operations the 9p share plane admits, and
/// whether `npm`/`bun` installs SUCCEED on a share.
///
/// History: byzantion/9.5 measured the motivating FAILURE here — launching the
/// seeded VM-floor `claude-code` recipe with host paths mounted the shares, npm
/// wrote real files onto them, then died creating ONE bin symlink (the `p9`
/// crate refused `TSYMLINK` unconditionally). ADR 0027 fixed it: the vendored
/// server creates symlinks under a target-containment policy (absolute and
/// root-escaping targets still refuse; `mknod` still refused). npm — whose
/// `node_modules/.bin` entries are contained relative links — now installs
/// cleanly on a share (the SUPPORTED path). bun's `file:`-dependency install
/// did not yield a usable `.bin` on the share when this was first measured
/// (2026-07-21, bun 1.3.14), for a bun-specific reason: its `.bin` target is
/// ALSO relative-contained (the mechanism arm shows it, so the containment
/// policy was NOT what refused it) yet its install reported "Failed to
/// install". That pin (ABSENT) held on the 1.4.2 guest in PR #865's CI. On bun
/// 1.4.4 (the guest images' bun since the 1.4.4 bump) bun reports the install
/// complete and `-x` finds the `.bin`; the bun-installed bin is not run
/// through the share. This test RECORDS the outcome rather than chasing why
/// it changed. The old blanket-failure lines are git history, not current
/// truth.
///
/// Mounts BOTH a 9p share (/workspace) and a guest tmpfs (/scratch) so the
/// same VM gives the mechanism (what TARGET each installer creates for a
/// `node_modules/.bin` / package entry) beside the outcome (npm install
/// SUCCEEDS on the share, `.bin` executes) and the policy (absolute/escaping
/// targets refused on the share only). Network-free — the fixture package is
/// built host-side and installed by path/tarball — so this runs on every live
/// pass like the S8 probe. Skips unless PROXENOS_LIVE_FIRECRACKER_TESTS=1.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_share_link_semantics_and_installers() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };

    // A tiny local package with a `bin` — installing it by PATH keeps the
    // whole probe network-free while still exercising the `.bin` entry that
    // the real npm failure died on.
    let host_share = TempDir::new().unwrap();
    let pkg = host_share.path().join("probe-pkg");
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

    let spec = SandboxSpec {
        mounts: vec![
            Mount::Bind {
                host: host_share.path().to_path_buf(),
                guest: "/workspace".into(),
                readonly: false,
            },
            // The control surface: a guest-local tmpfs where every link op
            // works, so a failure on /workspace is attributable to 9p alone.
            Mount::Tmpfs {
                guest: "/scratch".into(),
                size_bytes: 1 << 30,
            },
        ],
        limits: ResourceLimits {
            wall_time: Duration::from_secs(900),
            ..live_vm_spec().limits
        },
        ..live_vm_spec()
    };
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a Firecracker sandbox with a 9p share + a tmpfs");
    wait_for_handshake(&fx, sandbox.id).await;
    eprintln!("FC-LIVE-LINKS: booted with /workspace (9p) + /scratch (tmpfs)");

    let long = Duration::from_secs(300);

    // ---- 1. the raw link-op matrix, share vs tmpfs -----------------------
    let matrix = r#"
probe() {  # $1 = dir label, $2 = dir
  cd "$2" || return
  rm -rf probe && mkdir -p probe && cd probe || return
  echo hi > f.txt              && echo "$1 REGULAR:  OK" || echo "$1 REGULAR:  FAIL"
  mkdir -p sub                 && echo "$1 MKDIR:    OK" || echo "$1 MKDIR:    FAIL"
  ln f.txt hard.txt 2>/dev/null && echo "$1 HARDLINK: OK" || echo "$1 HARDLINK: FAIL"
  mv f.txt moved.txt 2>/dev/null && echo "$1 RENAME:   OK" || echo "$1 RENAME:   FAIL"
  ln -s moved.txt sym 2>/dev/null && echo "$1 SYMLINK:  OK" || echo "$1 SYMLINK:  FAIL"
  mkfifo fifo 2>/dev/null      && echo "$1 MKFIFO:   OK" || echo "$1 MKFIFO:   FAIL"
}
probe SHARE /workspace
probe TMPFS /scratch
# The share's symlink CONTAINMENT policy (ADR 0027), SHARE-only — the tmpfs
# admits every target, so these arms only make sense on the 9p plane. cwd is
# /workspace/probe (holds `moved.txt` + the contained `sym` from probe()).
cd /workspace/probe
ln -s /etc/hostname abs_sym 2>/dev/null && echo "SHARE ABS-SYMLINK: OK" || echo "SHARE ABS-SYMLINK: FAIL"
ln -s ../../../../../etc/hostname esc_sym 2>/dev/null && echo "SHARE ESC-SYMLINK: OK" || echo "SHARE ESC-SYMLINK: FAIL"
[ "$(readlink sym)" = moved.txt ] && echo "SHARE READLINK: OK" || echo "SHARE READLINK: FAIL"
cat sym >/dev/null 2>&1 && echo "SHARE SYMREAD: OK" || echo "SHARE SYMREAD: FAIL"
"#;
    let m = exec_with_wall(&fx, sandbox.id, &["sh", "-c", matrix], vec![], long).await;
    eprintln!("FC-LIVE-LINKS: link matrix:\n{}", out(&m));
    let mo = out(&m);

    // Whitespace-insensitive: the probe pads its labels for readability.
    let verdict = |surface: &str, op: &str| -> String {
        mo.lines()
            .find(|l| {
                let mut w = l.split_whitespace();
                w.next() == Some(surface) && w.next() == Some(&format!("{op}:"))
            })
            .and_then(|l| l.split_whitespace().last().map(str::to_string))
            .unwrap_or_else(|| panic!("no {surface} {op} line in matrix:\n{mo}"))
    };

    // The share admits every ordinary content op...
    for op in ["REGULAR", "MKDIR", "HARDLINK", "RENAME"] {
        assert_eq!(verdict("SHARE", op), "OK", "the 9p share must admit {op}");
    }
    // ...and now ADMITS a contained-relative symlink (ADR 0027), matching the
    // tmpfs control surface.
    assert_eq!(
        verdict("SHARE", "SYMLINK"),
        "OK",
        "a contained-relative symlink must be admitted on the share (ADR 0027)"
    );
    assert_eq!(
        verdict("TMPFS", "SYMLINK"),
        "OK",
        "the tmpfs control surface must admit symlink"
    );
    // The containment policy refuses absolute and root-escaping targets on the
    // share (they never reach the tmpfs control surface — that admits any
    // target — so these are SHARE-only).
    assert_eq!(
        verdict("SHARE", "ABS-SYMLINK"),
        "FAIL",
        "an absolute-target symlink must be refused on the share"
    );
    assert_eq!(
        verdict("SHARE", "ESC-SYMLINK"),
        "FAIL",
        "a symlink whose target escapes the share root must be refused"
    );
    // A host-created symlink still reads back verbatim and resolves in-share.
    assert_eq!(
        verdict("SHARE", "READLINK"),
        "OK",
        "readlink must round-trip"
    );
    assert_eq!(
        verdict("SHARE", "SYMREAD"),
        "OK",
        "an in-share symlink must resolve"
    );
    // mkfifo fails on BOTH surfaces, so it is the in-guest seccomp denying
    // mknod rather than anything 9p-specific — recorded so a future reader
    // does not misattribute it to the share plane.
    assert_eq!(verdict("TMPFS", "MKFIFO"), "FAIL");

    // ---- 2. mechanism: what does each installer CREATE for `.bin`? -------
    // Measured on tmpfs, where nothing is refused, so the answer is the
    // installer's own strategy rather than the share's policy.
    let mech = r#"
export HOME=/scratch/home; export TMPDIR=/scratch/tmp
# A raw backend exec inherits no recipe PATH, and npm's CLI is a
# `#!/usr/bin/env node` script — without this it dies rc=127 before it can
# tell us anything (the same shebang/PATH trap the 9.4 close recorded).
export PATH=/usr/local/bin:/usr/bin:/bin
mkdir -p "$HOME" "$TMPDIR"
cp -r /workspace/probe-pkg /scratch/probe-pkg
classify() {  # $1 = label, $2 = path
  # Print the symlink TARGET too: it shows both installers realize `.bin` as a
  # relative-contained link (so the containment policy admits both), which is
  # what makes bun's separate share-install outcome (a failure when first
  # measured, 2026-07-21) attributable to something OTHER than the symlink
  # policy.
  if [ -L "$2" ]; then echo "$1: SYMLINK -> $(readlink "$2")"
  elif [ -f "$2" ]; then echo "$1: REGULAR (links=$(stat -c %h "$2"), $(head -c 24 "$2" | tr -d '\0' | tr '\n' ' '))"
  elif [ -e "$2" ]; then echo "$1: OTHER"
  else echo "$1: ABSENT"; fi
}
mkdir -p /scratch/npmapp && cd /scratch/npmapp && echo '{"name":"a","version":"1.0.0"}' > package.json
npm install --no-fund --no-audit --silent /scratch/probe-pkg >/dev/null 2>&1
echo "npm-tmpfs rc=$?"
classify "NPM-BIN " /scratch/npmapp/node_modules/.bin/probe-tool
classify "NPM-PKG " /scratch/npmapp/node_modules/probe-tool

mkdir -p /scratch/bunapp && cd /scratch/bunapp && echo '{"name":"b","version":"1.0.0"}' > package.json
bun add /scratch/probe-pkg >/dev/null 2>&1
echo "bun-tmpfs rc=$?"
classify "BUN-BIN " /scratch/bunapp/node_modules/.bin/probe-tool
classify "BUN-PKG " /scratch/bunapp/node_modules/probe-tool
ls -la /scratch/bunapp/node_modules/.bin/ 2>&1 | head -5
"#;
    let me_ = exec_with_wall(&fx, sandbox.id, &["sh", "-c", mech], vec![], long).await;
    eprintln!(
        "FC-LIVE-LINKS: installer MECHANISM on tmpfs:\n{}\n--- stderr ---\n{}",
        out(&me_),
        err(&me_)
    );

    // ---- 3. outcome: does npm install SUCCEED on the 9p share? ----------
    // npm is the supported installer on a share: it realizes both the package
    // link (for a path dep) and the `.bin` link with CONTAINED RELATIVE
    // targets, which the containment policy admits. bun's `file:`-dep install
    // failed on the share when first measured (2026-07-21, bun 1.3.14; the
    // ABSENT pin was also seen on 1.4.2 in PR #865's CI) — but NOT because of
    // the symlink policy (its `.bin` target is relative-contained too, per
    // the mechanism arm); that cause was bun-specific and undiagnosed. On
    // bun 1.4.4 bun reports the install complete and its `.bin` runs. Recorded,
    // not chased.
    let outcome = r#"
export HOME=/scratch/home; export TMPDIR=/scratch/tmp
export PATH=/usr/local/bin:/usr/bin:/bin
mkdir -p /workspace/npmapp && cd /workspace/npmapp && echo '{"name":"a","version":"1.0.0"}' > package.json
npm install --no-fund --no-audit /workspace/probe-pkg >/scratch/npm.log 2>&1
echo "NPM-ON-SHARE rc=$?"
tail -4 /scratch/npm.log
ls -la node_modules/.bin/ 2>&1 | head -3
[ -L node_modules/.bin/probe-tool ] && echo "NPM-SHARE-BIN: SYMLINK" || echo "NPM-SHARE-BIN: $([ -e node_modules/.bin/probe-tool ] && echo OTHER || echo ABSENT)"
echo "NPM-SHARE-RUN: $(node_modules/.bin/probe-tool 2>&1 | head -2)"

mkdir -p /workspace/bunapp && cd /workspace/bunapp && echo '{"name":"b","version":"1.0.0"}' > package.json
# Redirect to a log so $? is BUN's own rc, not a pipeline tail's.
bun add /workspace/probe-pkg >/scratch/bun.log 2>&1
echo "BUN-ON-SHARE rc=$?"
tail -6 /scratch/bun.log
ls -la node_modules/.bin/ 2>&1 | head -3
[ -x node_modules/.bin/probe-tool ] && echo "BUN-SHARE-BIN: USABLE" || echo "BUN-SHARE-BIN: ABSENT"
echo "BUN-SHARE-RUN: $(/workspace/bunapp/node_modules/.bin/probe-tool 2>&1 | head -2)"
"#;
    let o = exec_with_wall(&fx, sandbox.id, &["sh", "-c", outcome], vec![], long).await;
    eprintln!(
        "FC-LIVE-LINKS: installer OUTCOME on the 9p share:\n{}\n--- stderr ---\n{}",
        out(&o),
        err(&o)
    );

    // ---- 4. candidate workarounds ---------------------------------------
    // (a) npm's own escape hatch (`--no-bin-links`) — does the install pass,
    //     and what does it cost? (b) shadowing node_modules with a guest
    //     tmpfs so the install target is not the share at all, leaving only
    //     the project SOURCE shared.
    let workarounds = r#"
export HOME=/scratch/home; export TMPDIR=/scratch/tmp
export PATH=/usr/local/bin:/usr/bin:/bin

# A TARBALL dependency, not a path one: npm symlinks a path dep's package
# directory regardless of bin-links (the mechanism arm showed NPM-PKG:
# SYMLINK), which would confound the bin-links question entirely. A tarball
# install EXTRACTS, so the only symlink left is the `.bin` entry.
cd /scratch && npm pack /scratch/probe-pkg >/dev/null 2>&1
TGZ=$(ls /scratch/probe-tool-*.tgz 2>/dev/null | head -1)
echo "TARBALL: ${TGZ:-MISSING}"

echo "--- (a0) tarball WITH bin-links (registry-shaped positive control)"
mkdir -p /workspace/bl && cd /workspace/bl
echo '{"name":"c0","version":"1.0.0"}' > package.json
npm install --no-fund --no-audit "$TGZ" >/scratch/bl.log 2>&1
echo "TARBALL-BINLINKS rc=$?"

echo "--- (a) tarball with --no-bin-links on the share"
mkdir -p /workspace/nbl && cd /workspace/nbl
echo '{"name":"c","version":"1.0.0","scripts":{"run-it":"probe-tool"}}' > package.json
npm install --no-fund --no-audit --no-bin-links "$TGZ" >/scratch/nbl.log 2>&1
echo "NOBINLINKS-INSTALL rc=$?"
tail -2 /scratch/nbl.log
[ -d node_modules/probe-tool ] && echo "NOBINLINKS-PKG: PRESENT" || echo "NOBINLINKS-PKG: ABSENT"
[ -e node_modules/.bin/probe-tool ] && echo "NOBINLINKS-BIN: PRESENT" || echo "NOBINLINKS-BIN: ABSENT"
npm run run-it >/scratch/nbl-run.log 2>&1
echo "NOBINLINKS-SCRIPT rc=$?"
tail -2 /scratch/nbl-run.log

echo "--- (b) guest tmpfs shadowing node_modules"
mkdir -p /workspace/shadow/node_modules && cd /workspace/shadow
echo '{"name":"d","version":"1.0.0","scripts":{"run-it":"probe-tool"}}' > package.json
mount -t tmpfs tmpfs /workspace/shadow/node_modules 2>/scratch/mount.log
echo "SHADOW-MOUNT rc=$?"; tail -1 /scratch/mount.log
npm install --no-fund --no-audit /workspace/probe-pkg >/scratch/shadow.log 2>&1
echo "SHADOW-INSTALL rc=$?"
tail -2 /scratch/shadow.log
[ -L node_modules/.bin/probe-tool ] && echo "SHADOW-BIN: SYMLINK" || echo "SHADOW-BIN: ABSENT"
npm run run-it >/scratch/shadow-run.log 2>&1
echo "SHADOW-SCRIPT rc=$?"; tail -2 /scratch/shadow-run.log
echo "SHADOW-HOSTVIEW: source visible to host, node_modules is guest-private"
"#;
    let w = exec_with_wall(&fx, sandbox.id, &["sh", "-c", workarounds], vec![], long).await;
    eprintln!(
        "FC-LIVE-LINKS: WORKAROUNDS:\n{}\n--- stderr ---\n{}",
        out(&w),
        err(&w)
    );
    let wo = out(&w);
    // (a0) The registry-shaped positive control: a tarball install with
    // bin-links ON now SUCCEEDS on the share (npm's `.bin` link is relative +
    // contained, so the containment policy admits it). This hedges the
    // path-install arm — a `file:` dep could in principle write a differently
    // shaped link — by proving the ordinary registry-install shape works.
    assert!(
        wo.contains("TARBALL-BINLINKS rc=0"),
        "a tarball install with bin-links must now succeed on the share \
         (ADR 0027); workarounds were:\n{wo}"
    );
    // (a) `--no-bin-links` is retained purely as CHARACTERIZATION of npm's flag
    // (no longer a workaround we need): the install passes but creates no
    // `.bin`, so package.json scripts cannot resolve a dependency binary
    // (rc=127). True regardless of symlink support — it is npm flag semantics.
    assert!(
        wo.contains("NOBINLINKS-INSTALL rc=0") && wo.contains("NOBINLINKS-PKG: PRESENT"),
        "--no-bin-links still lets the install through; workarounds were:\n{wo}"
    );
    assert!(
        wo.contains("NOBINLINKS-BIN: ABSENT") && wo.contains("NOBINLINKS-SCRIPT rc=127"),
        "--no-bin-links leaves no executable .bin (npm flag semantics); \
         workarounds were:\n{wo}"
    );
    // (b) Shadowing node_modules with a guest tmpfs from an exec'd process is
    // still impossible (rc=32) — an independent guest-security property (only
    // the entrypoint at boot can mount), retained as characterization.
    assert!(
        wo.contains("SHADOW-MOUNT rc=32"),
        "an exec'd guest process must not be able to mount; workarounds:\n{wo}"
    );

    // ---- 5. moves to a place nearer to the share's root ------------------
    // The server does not move a link or a folder there (EXDEV), so `mv`
    // copies: it ends well, and each link is made anew at its new place. One
    // that the share refuses there stays where it is, and so does a folder that
    // holds one: a link that would lead out, and an absolute one of the host's.
    let up = host_share.path().join("up");
    std::fs::create_dir_all(up.join("a/b/venv")).unwrap();
    std::os::unix::fs::symlink("/usr/bin/env", up.join("a/b/venv/tool")).unwrap();
    let moves = r#"
mkdir -p /workspace/up/a/b/tree && cd /workspace/up || exit 9
echo file > a/b/file; ln -s file a/b/link
echo leaf > a/b/tree/leaf; ln -s leaf a/b/tree/to-leaf
echo top > /workspace/top; ln -s ../../../top a/b/to-top
for name in file link tree to-top venv; do
  mv "a/b/$name" "$name"; echo "MV-UP $name rc=$?"
done
"#;
    let u = exec_with_wall(&fx, sandbox.id, &["sh", "-c", moves], vec![], long).await;
    let uo = format!("{}--- stderr ---\n{}", out(&u), err(&u));
    eprintln!("FC-LIVE-LINKS: moves up:\n{uo}");
    for (name, read_at, text) in [
        ("file", "file", "file\n"),
        ("link", "link", "file\n"),
        ("tree", "tree/to-leaf", "leaf\n"),
    ] {
        assert!(uo.contains(&format!("MV-UP {name} rc=0")), "{uo}");
        assert!(up.join("a/b").join(name).symlink_metadata().is_err());
        assert_eq!(std::fs::read_to_string(up.join(read_at)).unwrap(), text);
    }
    assert!(uo.contains("MV-UP to-top rc=1"), "{uo}");
    assert!(uo.contains("MV-UP venv rc=1"), "{uo}");
    assert_eq!(
        std::fs::read_link(up.join("a/b/venv/tool")).unwrap(),
        std::path::Path::new("/usr/bin/env")
    );
    assert!(up.join("to-top").symlink_metadata().is_err());
    assert_eq!(
        std::fs::read_to_string(up.join("a/b/to-top")).unwrap(),
        "top\n"
    );

    // Mechanism (recorded on tmpfs, where nothing is refused): BOTH installers
    // realize `node_modules/.bin` entries as symlinks — which is why the
    // containment policy (not a blanket refusal) is what unblocks the case that
    // works. The classify() lines carry the TARGET, so both installers'
    // relative-contained targets are visible in the transcript.
    let mech = out(&me_);
    assert!(
        mech.contains("NPM-BIN : SYMLINK"),
        "npm creates .bin entries as symlinks; mechanism was:\n{mech}"
    );
    assert!(
        mech.contains("BUN-BIN : SYMLINK"),
        "bun ALSO creates .bin entries as symlinks; mechanism was:\n{mech}"
    );
    // Outcome — npm is the SUPPORTED installer on a share: the install
    // succeeds, its `.bin` lands as a real symlink, and it EXECUTES end-to-end
    // through the share (`cli.js` prints "probe-tool ok").
    let oo = out(&o);
    assert!(
        oo.contains("NPM-ON-SHARE rc=0"),
        "npm install must succeed on the 9p share (ADR 0027); outcome was:\n{oo}"
    );
    assert!(
        oo.contains("NPM-SHARE-BIN: SYMLINK"),
        "npm's .bin entry must land as a real symlink on the share; \
         outcome was:\n{oo}"
    );
    assert!(
        oo.contains("NPM-SHARE-RUN: probe-tool ok"),
        "npm's .bin must execute through the share; outcome was:\n{oo}"
    );
    // The registry-shaped path is proven independently by the (a0) tarball
    // control above (`TARBALL-BINLINKS rc=0`) — extract + relative `.bin`.
    //
    // bun is CHARACTERIZED, not required. When first measured (2026-07-21,
    // bun 1.3.14) its `file:`/path-dependency install yielded no usable
    // `.bin` on the share (ABSENT), and the pin held on the 1.4.2 guest
    // in PR #865's CI run. That was NOT the containment policy (the mechanism
    // arm shows bun's `.bin` target is relative-contained, like npm's) — it
    // was a bun-specific share-install failure left undiagnosed (npm is the
    // supported installer). On bun 1.4.4 bun reports the install complete and
    // `-x` finds the `.bin` (USABLE), so this record flipped, as it said a
    // future bun would (CI run 44504943005, job 135497235716; the control,
    // where the ABSENT pin passed, is job 135254340056). USABLE is the `-x`
    // test; BUN-SHARE-RUN runs the bin through the share. Why 1.4.4 differs is
    // not diagnosed.
    assert!(
        oo.contains("BUN-SHARE-BIN: USABLE"),
        "recorded: bun 1.4.4's file:-dep install leaves a .bin that passes -x \
         on the share (ABSENT on bun 1.3.14 (2026-07-21) and on 1.4.2 (PR \
         #865's CI)); outcome was:\n{oo}"
    );
    assert!(
        oo.contains("BUN-SHARE-RUN: probe-tool ok"),
        "bun's .bin must execute through the share; outcome was:\n{oo}"
    );

    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "probe done".into())
        .await
        .expect("destroy");
}

/// One refusal-notice line in the P6-8 grammar for `reason`, its gloss READ
/// through the registered table (the glosses are UI copy; no literal is
/// pinned here). `at` is whatever the test needs: this pin is about
/// delivery, not about the door's clock.
fn notice_line(at: OffsetDateTime, reason: &str) -> String {
    let gloss = proxenos_audit::agent_refusal_gloss(reason).expect("a registered agent reason");
    let at = at
        .replace_nanosecond(0)
        .expect("zero nanoseconds is in range")
        .format(&time::format_description::well_known::Rfc3339)
        .expect("RFC 3339");
    format!(
        "proxenos-agent-refusal/1 at={at} reason={reason} key=- timeout_secs=- \
         meaning=\"{gloss}\"\n"
    )
}

/// Poll the guest's notice until it reads exactly `want` (a notice and its
/// refusal are unordered, Q07), returning what it read last.
async fn guest_notice_reads(fx: &Fixture, id: SandboxId, want: &str) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let read = out(&exec_sh(fx, id, "cat /run/proxenos/agent-refusal 2>/dev/null").await);
        if read == want || std::time::Instant::now() >= deadline {
            return read;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// gortyn/6.2 S-b (P6-10): the refusal notice in a REAL Firecracker micro-VM,
/// the tier's CI pin. CI's self-hosted lane runs this module's `live_` tests
/// against the guest the same commit builds. The daemon's door is not under
/// test here (its daemon-level twin, `ssh_e2e::notice`, refuses a real
/// request and measures the lag). The DELIVERY is under test: a line
/// published through the handle the backend gives the door crosses the
/// control channel as tag 18, and the guest entrypoint's hardened writer
/// installs it at `/run/proxenos/agent-refusal`.
/// - Absent until the first notice.
/// - One line arrives byte-identical, mode 0644.
/// - A burst of distinct lines, published while an exec streams output over
///   the same channel (the slot takes no FIFO capacity and collapses to the
///   newest), ends with the guest holding the NEWEST content: one line for
///   each reason, the newest first.
/// - The writer leaves no staging file behind.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_refusal_notice_reaches_the_guest_and_the_newest_wins() {
    let sink = Arc::new(StubAgentSink::new(true));
    let Some(fx) = build_live_fixture_with(Some(sink.clone())).await else {
        return;
    };
    let mut spec = live_vm_spec();
    spec.mounts.push(Mount::AgentSocket {
        capability_id: Some(proxenos_types::CapabilityId(Uuid::new_v4())),
        forward_target_device_uuid: None,
        forward_capability_id: None,
    });
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox with a local agent mount");
    wait_for_handshake(&fx, sandbox.id).await;
    let notice = sink.notice_of(sandbox.id);

    let absent = exec_sh(&fx, sandbox.id, "test ! -e /run/proxenos/agent-refusal").await;
    assert_eq!(
        absent.exit_code,
        Some(0),
        "no notice before the first refusal"
    );

    let base = OffsetDateTime::now_utc();
    let first = notice_line(base, "key_not_covered");
    let shared = proxenos_sandbox::agent::RefusalLine::shared;
    notice
        .publish(shared("key_not_covered", first.clone()))
        .await
        .expect("set the slot");
    assert_eq!(
        guest_notice_reads(&fx, sandbox.id, &first).await,
        first,
        "the guest reads the published line byte for byte"
    );
    let mode = exec_sh(&fx, sandbox.id, "stat -c %a /run/proxenos/agent-refusal").await;
    assert_eq!(out(&mode).trim(), "644", "the notice is 0644");

    // The burst: 64 distinct lines (a second apart, cycling through the
    // registered reasons), one every 5 ms while an exec streams about 2 MB
    // of output in 40 chunks over the same control channel, so notice frames
    // and exec output frames really interleave. The burst covers every reason,
    // so what the file holds after it is the newest line of each reason, the
    // newest first (`future/0214`).
    let reasons = proxenos_audit::AGENT_REQUEST_REASONS;
    let lines: Vec<(&str, String)> = (0..64)
        .map(|i| {
            let reason = reasons[i % reasons.len()];
            let at = base + time::Duration::seconds(i as i64 + 1);
            (reason, notice_line(at, reason))
        })
        .collect();
    assert!(lines.len() > reasons.len(), "the burst covers every reason");
    let newest: String = lines
        .iter()
        .rev()
        .take(reasons.len())
        .map(|(_, line)| line.as_str())
        .collect();
    let streaming = exec_sh(
        &fx,
        sandbox.id,
        "for i in $(seq 40); do head -c 16384 /dev/zero | od -v; sleep 0.01; done",
    );
    let publishing = async {
        for (reason, line) in &lines {
            notice
                .publish(shared(reason, line.clone()))
                .await
                .expect("set the slot");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let (streamed, ()) = tokio::join!(streaming, publishing);
    assert_eq!(
        streamed.exit_code,
        Some(0),
        "the exec beside the burst completes: {}",
        err(&streamed)
    );
    assert!(
        out(&streamed).len() > 1_000_000,
        "the exec's output crossed the channel beside the burst: {} bytes",
        out(&streamed).len()
    );
    assert_eq!(
        guest_notice_reads(&fx, sandbox.id, &newest).await,
        newest,
        "the guest ends on the newest notice"
    );
    let entries = exec_sh(&fx, sandbox.id, "ls -A /run/proxenos").await;
    assert!(
        !out(&entries).contains(".agent-refusal"),
        "no staging file is left behind: {}",
        out(&entries)
    );

    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "live test done".into())
        .await
        .expect("destroy");
}

/// T7 batch (b) on a REAL Firecracker guest, one boot:
/// - future/0192: PID 1 collects an orphan (a background child whose parent
///   exited), so its `/proc` entry goes away instead of staying a zombie;
/// - future/0182: PID 1 serves with no capability in any set, so an exec
///   inherits none (`CapEff`/`CapPrm`/`CapBnd` all zero);
/// - future/0195: the spec's `pids_max` reaches the guest: a fork past it
///   fails, a new exec still starts while the tree holds the limit, and the
///   slots come back once the tree is killed and reaped.
///
/// Skips unless PROXENOS_LIVE_FIRECRACKER_TESTS=1 + a guest image.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_guest_init_reaps_drops_caps_and_bounds_exec_pids() {
    const PIDS_MAX: u32 = 32;
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let mut spec = live_vm_spec();
    spec.limits.pids_max = Some(PIDS_MAX);
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox");
    wait_for_handshake(&fx, sandbox.id).await;

    // The VMM's cgroup has no swap past its ceiling (read beside the VM).
    let record = fx.store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    let handle = FcHandle::parse(record.backend_handle.as_deref().unwrap()).unwrap();
    let scope = cgroup_dir_of(handle.pid).expect("the VMM resolves to its cgroup");
    let swap_max = scope.join("memory.swap.max");
    if proxenos_sandbox::backend::host_has_cgroup_swap_accounting() {
        assert_eq!(
            std::fs::read_to_string(&swap_max).unwrap().trim(),
            "0",
            "the VMM's guest RAM must not reach host swap ({})",
            scope.display()
        );
    } else {
        // No per-cgroup swap accounting on this host: no cgroup has the file,
        // proxd sets no swap ceiling, and the VMM's ceiling caps RAM only.
        assert!(
            !swap_max.exists(),
            "a host the probe calls swap-accounting-free still has {}",
            swap_max.display()
        );
        eprintln!(
            "the host has no per-cgroup swap accounting: {} is absent, as expected",
            swap_max.display()
        );
    }

    // future/0192.
    let spawn = exec_sh(
        &fx,
        sandbox.id,
        "sleep 1 </dev/null >/dev/null 2>&1 & echo $!",
    )
    .await;
    let orphan = out(&spawn).trim().to_string();
    assert!(
        orphan.parse::<u32>().is_ok(),
        "the orphan's pid: {orphan:?}"
    );
    let probe = exec_sh(
        &fx,
        sandbox.id,
        &format!(
            "sleep 4; if [ -e /proc/{orphan} ]; then echo \"PRESENT $(cut -d' ' -f3 /proc/{orphan}/stat)\"; else echo GONE; fi"
        ),
    )
    .await;
    assert_eq!(
        out(&probe).trim(),
        "GONE",
        "orphan {orphan} must be reaped by PID 1 (a zombie keeps /proc/<pid> in state Z)"
    );

    // future/0182: every set of PID 1 and of an exec is empty.
    let caps = exec_sh(
        &fx,
        sandbox.id,
        "grep -E '^Cap(Inh|Prm|Eff|Bnd|Amb):' /proc/1/status /proc/self/status",
    )
    .await;
    let caps_out = out(&caps);
    assert_eq!(
        caps_out.lines().count(),
        10,
        "five sets for two processes: {caps_out:?}"
    );
    for line in caps_out.lines() {
        assert!(
            line.ends_with("\t0000000000000000"),
            "a capability survived the FC drop: {line:?} (all: {caps_out:?})"
        );
    }

    // future/0195: the cgroup exists with the spec's limit, this exec is in it.
    let cg = exec_sh(
        &fx,
        sandbox.id,
        "cat /sys/fs/cgroup/proxenos-exec/pids.max; cat /proc/self/cgroup",
    )
    .await;
    assert!(
        out(&cg).starts_with(&format!("{PIDS_MAX}\n")) && out(&cg).contains("0::/proxenos-exec"),
        "want pids.max = {PIDS_MAX} and the exec in /proxenos-exec: {:?}; stderr {}",
        out(&cg),
        err(&cg)
    );
    // The memory ceiling rides the same cgroup: guest RAM less the reserve
    // the kernel and PID 1 keep (256 MiB, or an eighth under 2 GiB); the
    // kernel keeps memory.max in whole pages.
    let mem = exec_sh(
        &fx,
        sandbox.id,
        "read m < /sys/fs/cgroup/proxenos-exec/memory.max; \
         t=$(sed -n 's/^MemTotal: *\\([0-9]*\\) kB$/\\1/p' /proc/meminfo); \
         r=268435456; [ $(( t * 128 )) -lt $r ] && r=$(( t * 128 )); \
             echo \"$m $(( (t * 1024 - r) / 4096 * 4096 ))\"",
    )
    .await;
    let mem_out = out(&mem).trim().to_string();
    let mut pair = mem_out.split_whitespace();
    assert!(
        matches!((pair.next(), pair.next()), (Some(a), Some(b)) if a == b),
        "want memory.max = MemTotal - reserve, got {mem_out:?}; stderr {}",
        err(&mem)
    );
    // Enforced, not advisory, on this tier: a capless, landlocked exec can
    // neither raise the limit nor move itself out of the cgroup.
    let lift = exec_sh(
        &fx,
        sandbox.id,
        "echo 99999 > /sys/fs/cgroup/proxenos-exec/pids.max 2>/dev/null; echo raise=$?; \
         echo $$ > /sys/fs/cgroup/cgroup.procs 2>/dev/null; echo leave=$?; \
         cat /sys/fs/cgroup/proxenos-exec/pids.max",
    )
    .await;
    let lift_out = out(&lift);
    assert!(
        !lift_out.contains("raise=0\n")
            && !lift_out.contains("leave=0\n")
            && lift_out.trim_end().ends_with(&PIDS_MAX.to_string()),
        "an exec must not lift its own limits: {lift_out:?}"
    );
    let bomb = exec_sh(
        &fx,
        sandbox.id,
        "i=0; while [ $i -lt 200 ]; do i=$((i+1)); sleep 60 </dev/null >/dev/null 2>&1 & done",
    )
    .await;
    assert!(
        bomb.exit_code != Some(0) && err(&bomb).contains("fork"),
        "a fork past pids.max must fail; exit {:?} stderr {:?}",
        bomb.exit_code,
        err(&bomb)
    );
    // No shell: the probe itself forks nothing.
    let held = exec_full(
        &fx,
        sandbox.id,
        &[
            "/bin/cat",
            "/sys/fs/cgroup/proxenos-exec/pids.events",
            "/sys/fs/cgroup/proxenos-exec/pids.current",
        ],
        vec![],
    )
    .await;
    eprintln!("FC-LIVE guest init: while held: {:?}", out(&held));
    assert_eq!(
        held.exit_code,
        Some(0),
        "an exec must start while the limit is held"
    );
    let refusals: u64 = out(&held)
        .lines()
        .find_map(|l| l.strip_prefix("max "))
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0);
    assert!(
        refusals > 0,
        "pids.events must count the refused forks: {:?}",
        out(&held)
    );

    let kill = exec_sh(&fx, sandbox.id, "kill -9 -1").await;
    assert_eq!(kill.exit_code, Some(0), "kill -9 -1: {}", err(&kill));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut current = String::new();
    while tokio::time::Instant::now() < deadline {
        let r = exec_full(
            &fx,
            sandbox.id,
            &["/bin/cat", "/sys/fs/cgroup/proxenos-exec/pids.current"],
            vec![],
        )
        .await;
        current = out(&r).trim().to_string();
        if current == "1" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(
        current, "1",
        "the killed tree must be reaped and its slots released"
    );
    let after = exec_sh(
        &fx,
        sandbox.id,
        "for i in 1 2 3 4 5 6 7 8; do sleep 0 & done; wait; echo forked-ok",
    )
    .await;
    assert_eq!(out(&after).trim(), "forked-ok", "stderr {}", err(&after));

    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "live test done".into())
        .await
        .expect("destroy");
}

/// future/0214 clause-1 evidence, LIVE on the Firecracker tier
/// (owed/release-readiness/t13/56): a CONNECT the sandbox's policy refuses
/// answers the guest's curl with the exact status line that names the reason
/// and the file, and the guest entrypoint writes that file,
/// `/run/proxenos/egress-refusal`, from the tag-21 frame: one notice line,
/// `group=unlisted reason=destination_not_in_policy` with its gloss, that
/// never names the refused host.
///
/// The host is a valid name outside the policy, so the proxy refuses it on
/// POLICY, never on DNS. curl reaches the proxy through the `HTTPS_PROXY` the
/// backend injects and the per-VM `_52001` mux. Tag 21 may follow the 403, so
/// the read polls for up to 5 s.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_a_refused_connect_writes_the_egress_refusal_file_in_the_firecracker_guest() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let policy = localhost_policy(443);
    let np_cap = issue_network_policy_cap(&fx, &policy).await;
    let spec = SandboxSpec {
        networking: NetworkingMode::DnsAllowList(policy),
        ..live_vm_spec()
    };
    // Every pass is minted before create, and every failing check is a value, so
    // nothing panics before destroy: a red leaves no VM running.
    let absent_pass = fx.mint_pass().await;
    let curl_pass = fx.mint_pass().await;
    let read_pass = fx.mint_pass().await;
    let destroy_pass = fx.mint_pass().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap),
                ssh_dial: None,
            },
        )
        .await
        .expect("create a real Firecracker sandbox");
    let probe: Result<(), String> = async {
        try_wait_for_handshake(&fx, sandbox.id).await?;
        let sh = async |pass: CapabilityCheckPass, script: &str| {
            let argv = ["sh", "-c", script];
            let wall = Duration::from_secs(15);
            try_exec_with_wall(&fx, pass, sandbox.id, &argv, vec![], wall).await
        };
        let path = format!(
            "/run/proxenos/{}",
            proxenos_sandbox::egress::EGRESS_REFUSAL_FILENAME
        );
        let absent = sh(absent_pass, &format!("test ! -e {path}")).await?;
        if absent.exit_code != Some(0) {
            return Err("a notice exists before the first refusal".into());
        }

        let curl = sh(
            curl_pass,
            "curl -sv --max-time 10 -o /dev/null https://not-in-policy.example/",
        )
        .await?;
        if !err(&curl).lines().any(|l| {
            l.trim_end()
                == "< HTTP/1.1 403 Forbidden (proxenos: destination_not_in_policy; \
                    why: /run/proxenos/egress-refusal)"
        }) {
            return Err(format!(
                "the refusal must name its reason and the file, got exit {:?}, stderr:\n{}",
                curl.exit_code,
                err(&curl)
            ));
        }

        let poll = format!(
            "for _ in $(seq 50); do test -e {path} && exec cat {path}; sleep 0.1; done; exit 1"
        );
        let read = sh(read_pass, &poll).await?;
        if read.exit_code != Some(0) {
            return Err(format!(
                "{path} absent 5 s after the refusal (exit {:?}, stderr {:?})",
                read.exit_code,
                err(&read)
            ));
        }
        let notice = out(&read);
        for (what, holds) in [
            ("exactly one line", notice.lines().count() == 1),
            (
                "the grammar's version",
                notice.starts_with("proxenos-egress-refusal/1 at="),
            ),
            (
                "the group and the reason",
                notice.contains(" group=unlisted reason=destination_not_in_policy meaning=\""),
            ),
            (
                "no name of the refused host",
                !notice.contains("not-in-policy"),
            ),
        ] {
            if !holds {
                return Err(format!("the notice must hold {what}, got {notice:?}"));
            }
        }
        Ok(())
    }
    .await;

    fx.backend
        .destroy(destroy_pass, sandbox.id, "live test done".into())
        .await
        .expect("destroy");
    if let Err(e) = probe {
        panic!("{e}");
    }
}

/// The guest's inference relay, in a real micro-VM: a program's HTTP request to
/// the loopback address goes through the relay and the VM's inference mux to
/// the daemon's side, and the answer comes back. The daemon's side is a
/// stand-in that reads one request and answers it; no model is needed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_the_inference_relay_carries_a_request_and_its_answer() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let mut spec = live_vm_spec();
    spec.mounts.push(Mount::InferenceSocket);
    // As in the test above: nothing panics before destroy.
    let curl_pass = fx.mint_pass().await;
    let destroy_pass = fx.mint_pass().await;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox");
    let receiver = fx.sink.as_ref().unwrap().take_receiver(sandbox.id);
    let daemon = tokio::spawn(async move {
        let mut stream = receiver?.recv().await?;
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            request.push(stream.read_u8().await.ok()?);
        }
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\ncontent-length: 11\r\nconnection: close\r\n\r\nfrom-daemon",
            )
            .await
            .ok()?;
        stream.shutdown().await.ok()?;
        String::from_utf8(request).ok()
    });
    let probe: Result<(), String> = async {
        try_wait_for_handshake(&fx, sandbox.id).await?;
        let script = "curl -s --max-time 10 http://127.0.0.1:52002/v1/from-guest";
        let argv = ["sh", "-c", script];
        let wall = Duration::from_secs(15);
        let curl = try_exec_with_wall(&fx, curl_pass, sandbox.id, &argv, vec![], wall).await?;
        if curl.exit_code != Some(0) || out(&curl) != "from-daemon" {
            return Err(format!(
                "the answer must reach the guest, got exit {:?}, {:?}, stderr {:?}",
                curl.exit_code,
                out(&curl),
                err(&curl)
            ));
        }
        let request = tokio::time::timeout(Duration::from_secs(5), daemon)
            .await
            .map_err(|_| "no request came".to_string())?
            .map_err(|e| e.to_string())?
            .ok_or("the request was cut")?;
        if !request.starts_with("GET /v1/from-guest HTTP/1.1\r\n") {
            return Err(format!("the daemon's side read {request:?}"));
        }
        Ok(())
    }
    .await;

    fx.backend
        .destroy(destroy_pass, sandbox.id, "live test done".into())
        .await
        .expect("destroy");
    if let Err(e) = probe {
        panic!("{e}");
    }
}

/// future/0195: a recipe without `pids_max` still gets the exec cgroup's
/// memory ceiling (a runaway cannot freeze the guest), with no task limit.
/// Skips unless PROXENOS_LIVE_FIRECRACKER_TESTS=1 + a guest image.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_guest_without_pids_max_still_caps_exec_memory() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let mut spec = live_vm_spec();
    spec.limits.pids_max = None;
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox");
    wait_for_handshake(&fx, sandbox.id).await;
    let r = exec_sh(
        &fx,
        sandbox.id,
        "p=none; [ -e /sys/fs/cgroup/proxenos-exec/pids.max ] && read p < /sys/fs/cgroup/proxenos-exec/pids.max; \
         read m < /sys/fs/cgroup/proxenos-exec/memory.max; \
         t=$(sed -n 's/^MemTotal: *\\([0-9]*\\) kB$/\\1/p' /proc/meminfo); \
         r=268435456; [ $(( t * 128 )) -lt $r ] && r=$(( t * 128 )); \
         echo \"$p $m $(( (t * 1024 - r) / 4096 * 4096 ))\"; grep -c proxenos-exec /proc/self/cgroup",
    )
    .await;
    let o = out(&r);
    let mut lines = o.lines();
    let first: Vec<&str> = lines.next().unwrap_or("").split_whitespace().collect();
    assert!(
        first.len() == 3
            && (first[0] == "none" || first[0] == "max")
            && first[1] == first[2]
            && lines.next() == Some("1"),
        "want no task limit, memory.max = MemTotal - reserve, the exec in the cgroup; got {o:?} \
         stderr {}",
        err(&r)
    );
    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "live test done".into())
        .await
        .expect("destroy");
}

/// owed/release-readiness/t7/05: the per-exec wall clock on a REAL
/// Firecracker micro-VM (the shared arm, `exec_wall_clock`). Skips unless
/// PROXENOS_LIVE_FIRECRACKER_TESTS=1.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_per_exec_wall_clock() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            live_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox");
    wait_for_handshake(&fx, sandbox.id).await;
    let id = sandbox.id;
    let fx_ref = &fx;
    crate::exec_wall_clock::assert_per_exec_wall_clock(
        "FC",
        &fx.audit,
        id,
        &|argv: &'static [&'static str], wall: Duration| {
            Box::pin(async move {
                let pass = fx_ref.mint_pass().await;
                try_exec_with_wall(fx_ref, pass, id, argv, vec![], wall).await
            })
        },
        &|| {
            Box::pin(async move {
                let pass = fx_ref.mint_pass().await;
                fx_ref
                    .backend
                    .signal(pass, id, proxenos_sandbox::Signal::Kill)
                    .await
                    .map_err(|e| format!("signal: {e:?}"))
            })
        },
    )
    .await;
    fx.backend
        .destroy(fx.mint_pass().await, id, "test done".into())
        .await
        .unwrap();
}

// ---- the recipe's harness image (release-readiness harness image) --------
//
// The live legs of W5 / W6 / X1 and the D8 pin. Skip unless
// PROXENOS_LIVE_FIRECRACKER_TESTS=1 + a guest image built from THIS tree (the
// entrypoint's `proxenos.disk` branch and e2fsprogs in the runtime rootfs).

/// A live spec carrying `image` as the harness image at `/harness`.
fn image_spec(image: &std::path::Path) -> SandboxSpec {
    SandboxSpec {
        mounts: vec![Mount::HarnessImage {
            image: image.to_path_buf(),
            guest: "/harness".into(),
        }],
        ..live_vm_spec()
    }
}

async fn create_with_image(fx: &Fixture, image: &std::path::Path) -> SandboxId {
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            image_spec(image),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox with a harness image");
    wait_for_handshake(fx, sandbox.id).await;
    sandbox.id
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

/// W5 + W6 + the format-once rule, on one image across two VMs: the image is
/// ext4 on `/dev/vdb` at `/harness` (`nosuid,nodev`), sockets and locks work
/// in it, and writes made WITHOUT a `sync` survive a destroy. The probe's
/// writes are on the device already when its exec ends (B3: the guest syncs
/// after every exec), so R1's flush is pinned by `late`: a write a
/// background process makes 0.3 s AFTER its exec ended, still in the page
/// cache at the destroy 0.8 s in — writeback takes a page only after 1 s
/// (`dirty_expire`) and the journal commits 1 s after that write opens a
/// transaction (`commit=1`), so only the flush saves it. The second VM
/// adopts (`old`): a reformat would lose the marker.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_harness_image_persists_unsynced_writes_across_a_destroy() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let home = TempDir::new().unwrap();
    let image = home.path().join("harness_image");

    let first = create_with_image(&fx, &image).await;
    let probe = exec_sh(
        &fx,
        first,
        "findmnt -no SOURCE,FSTYPE,OPTIONS /harness && \
         node -e 'const s=require(\"net\").createServer().listen(\"/harness/s.sock\",()=>s.close())' && \
         flock -n /harness/lockfile true && \
         for i in $(seq 1 200); do echo line-$i > /harness/f-$i; done && \
         echo marker > /harness/marker",
    )
    .await;
    assert_eq!(probe.exit_code, Some(0), "W5 probe; stderr={}", err(&probe));
    let mnt = out(&probe);
    assert!(
        mnt.starts_with("/dev/vdb ext4"),
        "the image is ext4 on /dev/vdb: {mnt}"
    );
    assert!(mnt.contains("nosuid") && mnt.contains("nodev"), "{mnt}");
    let late = exec_sh(
        &fx,
        first,
        "(sleep 0.3; echo late > /harness/late) </dev/null >/dev/null 2>&1 &",
    )
    .await;
    assert_eq!(late.exit_code, Some(0), "stderr={}", err(&late));
    tokio::time::sleep(Duration::from_millis(800)).await;
    fx.backend
        .destroy(fx.mint_pass().await, first, "W6 A".into())
        .await
        .unwrap();

    let second = create_with_image(&fx, &image).await;
    let read = exec_sh(
        &fx,
        second,
        "cat /harness/marker && ls /harness | grep -c '^f-' && cat /harness/late",
    )
    .await;
    assert_eq!(read.exit_code, Some(0), "stderr={}", err(&read));
    assert_eq!(
        out(&read),
        "marker\n200\nlate\n",
        "every un-synced write survived the destroy (late: only R1's flush saves it), and \
         the image was adopted, not reformatted"
    );
    fx.backend
        .destroy(fx.mint_pass().await, second, "W6 B".into())
        .await
        .unwrap();
}

/// X1 / R6: while the VM runs, the image's lock is held — by the VMM, not by
/// proxd (proxd keeps no descriptor on the image) — so a second opener (a
/// second daemon) is refused; the lock frees once the VMM is gone. And D8
/// (owed t7/09): the API socket is gone once the VM runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_the_running_vmm_alone_holds_the_image_lock() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let home = TempDir::new().unwrap();
    let image = home.path().join("harness_image");
    let id = create_with_image(&fx, &image).await;

    assert!(
        !image_lock_is_free(&image),
        "the running VM's image is locked"
    );
    let proxd_holds_it = std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|e| std::fs::read_link(e.ok()?.path()).ok())
        .any(|target| target == image);
    assert!(
        !proxd_holds_it,
        "proxd closed its copy: the VMM is the only holder"
    );
    let api_sock = fx
        .state_dir
        .join("fc")
        .join(id.to_string())
        .join("api.sock");
    assert!(
        !api_sock.exists(),
        "the API socket is unlinked after InstanceStart"
    );

    // A second launch of the same image is refused by the lock.
    let refused = fx
        .backend
        .create(
            fx.mint_pass().await,
            image_spec(&image),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect_err("the image is held");
    assert!(
        refused
            .to_string()
            .contains("another sandbox or another proxd"),
        "{refused}"
    );

    fx.backend
        .destroy(fx.mint_pass().await, id, "X1".into())
        .await
        .unwrap();
    assert!(image_lock_is_free(&image), "released at the VMM's death");
}

/// F-1: a VM that ends through the guest's own init exit — here the signal
/// RPC (SIGTERM to the entrypoint) — keeps its un-synced writes: the
/// entrypoint syncs the image on every exit.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_a_signalled_guest_keeps_its_unsynced_writes() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let home = TempDir::new().unwrap();
    let image = home.path().join("harness_image");
    let first = create_with_image(&fx, &image).await;
    let w = exec_sh(&fx, first, "echo signalled > /harness/marker").await;
    assert_eq!(w.exit_code, Some(0), "stderr={}", err(&w));
    fx.backend
        .signal(fx.mint_pass().await, first, proxenos_sandbox::Signal::Term)
        .await
        .unwrap();
    // The init's exit ends the VM; wait for the row to close.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let row = fx.store.get_sandbox(first).await.unwrap().unwrap();
        if row.sandbox.terminated_at.is_some() {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the signalled VM ended"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let second = create_with_image(&fx, &image).await;
    let r = exec_sh(&fx, second, "cat /harness/marker").await;
    assert_eq!(out(&r), "signalled\n", "stderr={}", err(&r));
    fx.backend
        .destroy(fx.mint_pass().await, second, "F-1".into())
        .await
        .unwrap();
}

/// owed/release-readiness/t13/03: a caller's stop on a REAL Firecracker
/// micro-VM (the shared arm, `exec_stop`). Skips unless
/// PROXENOS_LIVE_FIRECRACKER_TESTS=1. With PROXENOS_T7_08_SWEEP set it also
/// prints the measurement of owed/release-readiness/t7/08.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_exec_caller_stop() {
    let Some(fx) = build_live_fixture().await else {
        return;
    };
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            live_vm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a real Firecracker sandbox");
    wait_for_handshake(&fx, sandbox.id).await;
    let id = sandbox.id;
    let fx_ref = &fx;
    let exec_until = |argv: &'static [&'static str], stop: proxenos_sandbox::ExecStop| {
        Box::pin(async move {
            let pass = fx_ref.mint_pass().await;
            let fut = fx_ref.backend.exec_in_until(
                pass,
                id,
                proxenos_sandbox::ExecCommand {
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
        }) as std::pin::Pin<Box<dyn std::future::Future<Output = _> + Send + '_>>
    };
    crate::exec_stop::assert_exec_stop("FC", &fx.audit, id, &exec_until).await;
    if std::env::var_os("PROXENOS_T7_08_SWEEP").is_some() {
        crate::exec_stop::measure_early_stop(
            "FC",
            &fx.audit,
            id,
            &exec_until,
            &[0, 2, 5, 10, 15, 20],
            3,
        )
        .await;
    }
    fx.backend
        .destroy(fx.mint_pass().await, id, "test done".into())
        .await
        .unwrap();
}

/// The fake VMM's REAL `--version` output passes the startup probe's floor
/// check. The shared table pins a literal copy of its line; this pins the
/// binary, so an edit to its `println!` (a `-fake` suffix AT the floor reads
/// as a pre-release) cannot leave a daemon-level rig that probes it refused.
#[test]
fn fake_vmm_version_passes_the_probe() {
    proxenos_sandbox::backend::firecracker::probe_binary_version(std::path::Path::new(FAKE_VMM))
        .expect("fc-fake-vmm --version must pass the probe's floor");
}
