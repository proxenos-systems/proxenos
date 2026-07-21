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
use proxenos_sandbox::backend::FirecrackerBackend;
use proxenos_sandbox::backend::firecracker::{
    FcHandle, FirecrackerBackendDeps, read_proc_starttime,
};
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
use std::path::PathBuf;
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
    }
}

async fn build_fixture() -> Fixture {
    build_fixture_with(build_deps().await, PathBuf::from(FAKE_VMM), None, None)
}

/// The byzantion/8.4 wired fixture: the fake VMM plus a REAL
/// [`EgressProxy`] (over the same engine/audit/attribution/store as
/// the backend — the daemon's composition) and a [`RecordingSink`]
/// standing in for the daemon's endpoint sink.
async fn build_wired_fixture() -> Fixture {
    let deps = build_deps().await;
    let egress = Arc::new(EgressProxy::new(
        deps.capabilities.clone(),
        deps.audit.clone(),
        deps.attribution.clone(),
        deps.sandbox_store.clone(),
    ));
    let sink = Arc::new(RecordingSink::default());
    build_fixture_with(deps, PathBuf::from(FAKE_VMM), Some(egress), Some(sink))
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
) -> Fixture {
    let backend = Arc::new(FirecrackerBackend::new(FirecrackerBackendDeps {
        state_dir: deps.state_dir.clone(),
        store: deps.sandbox_store.clone(),
        audit: deps.audit.clone(),
        attribution: deps.attribution,
        broker: deps.broker,
        firecracker_binary,
        guest_kernel: deps.guest_kernel,
        guest_rootdisk: deps.guest_rootdisk,
        egress: egress.clone(),
        inference: sink.clone().map(|s| s as Arc<dyn InferenceConnectionSink>),
    }));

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

/// The env-gated live-lane fixture (Odin): a REAL `firecracker` binary + a
/// REAL guest image (`vmlinux` + `rootdisk.ext4`), returned iff
/// `PROXENOS_LIVE_FIRECRACKER_TESTS=1` AND the three artifact env vars point at
/// existing files. `None` skips the test (the AVF-idiom gate). The artifact
/// env vars are TEST inputs only — the daemon reads the embedded, digest-pinned
/// image (byzantion/8.2); the backend takes plain paths, so a live test sources
/// them however it likes.
async fn build_live_fixture() -> Option<Fixture> {
    if std::env::var_os("PROXENOS_LIVE_FIRECRACKER_TESTS").is_none() {
        eprintln!(
            "skipping firecracker live test: set PROXENOS_LIVE_FIRECRACKER_TESTS=1 \
             (boots a real Firecracker micro-VM; needs /dev/kvm + firecracker + a \
             built guest image)."
        );
        return None;
    }
    let binary = PathBuf::from(std::env::var_os("PROXENOS_FIRECRACKER_BINARY")?);
    let guest_kernel = PathBuf::from(std::env::var_os("PROXENOS_FIRECRACKER_GUEST_KERNEL")?);
    let guest_rootdisk = PathBuf::from(std::env::var_os("PROXENOS_FIRECRACKER_GUEST_ROOTDISK")?);
    for (name, p) in [
        ("PROXENOS_FIRECRACKER_BINARY", &binary),
        ("PROXENOS_FIRECRACKER_GUEST_KERNEL", &guest_kernel),
        ("PROXENOS_FIRECRACKER_GUEST_ROOTDISK", &guest_rootdisk),
    ] {
        if !p.exists() {
            eprintln!(
                "skipping firecracker live test: {name} = {} does not exist",
                p.display()
            );
            return None;
        }
    }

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
    };
    // byzantion/8.4: the live lane runs data-plane-wired, like the
    // daemon — a REAL EgressProxy (the live egress arms tunnel real
    // CONNECTs through it) + the recording sink.
    let egress = Arc::new(EgressProxy::new(
        deps.capabilities.clone(),
        deps.audit.clone(),
        deps.attribution.clone(),
        deps.sandbox_store.clone(),
    ));
    let sink = Arc::new(RecordingSink::default());
    Some(build_fixture_with(deps, binary, Some(egress), Some(sink)))
}

impl Fixture {
    async fn mint_pass(&self) -> CapabilityCheckPass {
        self.capabilities
            .check(
                self.cap_id,
                &CapabilityGrant::sandbox_lifecycle_all(),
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

/// Dial the egress mux as the in-guest relay would, send one
/// `CONNECT host:port`, and return the stream + the status line.
async fn connect_mux_and_request(
    mux: &std::path::Path,
    host: &str,
    port: u16,
) -> (UnixStream, String) {
    let mut client = UnixStream::connect(mux).await.unwrap();
    let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    client.write_all(req.as_bytes()).await.unwrap();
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
            Some(np_cap),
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
            None,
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
            Some(np_cap),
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
    client.write_all(payload).await.unwrap();
    client.shutdown().await.unwrap();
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
        .create(fx.mint_pass().await, spec, fx.user, None, fx.session, None)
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
    client.write_all(b"pump->daemon").await.unwrap();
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
            None,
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
            Some(np_cap),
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
            None,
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

/// byzantion/9.3 (ADR 0026): the Bind arm flips — a READ-ONLY host Bind is
/// a typed refusal (the crate's 9p server is rw-only; the phase-9 PRD), and
/// a WRITABLE Bind is served as a 9p share. The refusal fires before the
/// sandbox id is allocated (no VMM, no row). The acceptance emits the
/// `proxenos.mount9p.<i>` cmdline token, adds the guest mountpoint to the
/// landlock RW set, and binds the share mux (`v.sock_52003`) before start.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_ro_bind_refused_writable_bind_accepted() {
    use proxenos_sandbox::backend::kernel_features::KernelFeatures;

    let fx = build_fixture().await;

    // A read-only Bind is refused (naming the phase-9 PRD), before any
    // spawn — no row written. This arm is independent of landlock.
    let mut ro_spec = native_vm_spec();
    ro_spec.mounts = vec![Mount::Bind {
        host: "/etc".into(),
        guest: "/host-etc".into(),
        readonly: true,
    }];
    let err = fx
        .backend
        .create(
            fx.mint_pass().await,
            ro_spec,
            fx.user,
            None,
            fx.session,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(&err, proxenos_sandbox::SandboxError::FeatureUnsupported(m) if m.contains("phase-9")),
        "expected a phase-9 read-only-Bind refusal, got {err:?}"
    );
    assert!(
        fx.store
            .list_active_native_linux_vm()
            .await
            .unwrap()
            .is_empty(),
        "a refused read-only Bind create must leave no row"
    );

    // A writable Bind is served as a 9p share — but only on a Landlock-v2
    // host (fail-closed: the per-thread landlock is the sole fs confinement
    // for a share). On an older kernel the writable Bind is itself refused,
    // so the acceptance arm has nothing to prove; skip it there.
    if !KernelFeatures::probe().landlock_v2 {
        eprintln!(
            "landlock v2 unavailable: skipping the writable-Bind acceptance arm \
             (production refuses it at create on this kernel)"
        );
        return;
    }

    let host_share = fx.state_dir.join("share-host");
    std::fs::create_dir_all(&host_share).unwrap();
    let mut rw_spec = native_vm_spec();
    rw_spec.mounts = vec![Mount::Bind {
        host: host_share.clone(),
        guest: "/workspace".into(),
        readonly: false,
    }];
    let sandbox = fx
        .backend
        .create(
            fx.mint_pass().await,
            rw_spec,
            fx.user,
            None,
            fx.session,
            None,
        )
        .await
        .expect("writable Bind create over the fake VMM");

    let dir = fx.state_dir.join("fc").join(sandbox.id.to_string());
    let capture = std::fs::read_to_string(dir.join("fc-fake-vmm-capture.log"))
        .expect("fake VMM should have captured the API requests");
    // The 9p share token rides the /boot-source cmdline (share 0 → 52003).
    assert!(
        capture.contains("proxenos.mount9p.0=52003:proxenos_share_0:/workspace:rw"),
        "the cmdline must carry the 9p share token; captured:\n{capture}"
    );
    // The guest mountpoint joins the landlock RW set (this spec's only
    // RW surface — native_vm_spec's /tmp tmpfs was replaced above).
    assert!(
        capture.contains("PROXENOS_LANDLOCK_RW_PATHS=/workspace"),
        "the writable Bind guest path must join the landlock RW set; captured:\n{capture}"
    );
    // The share mux was bound before InstanceStart (bind-before-start).
    assert!(
        dir.join("v.sock_52003").exists(),
        "the 9p share mux (v.sock_52003) must be bound before start"
    );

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

// ============================================================
// byzantion/8.2 live lane (Odin, env-gated: PROXENOS_LIVE_FIRECRACKER_TESTS=1)
// ============================================================

/// Wait for the guest's vsock `SandboxControlHello` handshake, or
/// panic after 10s (shared by every live arm; byzantion/8.4 extracted
/// it from the 8.2 boot test).
async fn wait_for_handshake(fx: &Fixture, id: SandboxId) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if fx.backend.has_live_control_channel(id).await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("guest did not complete the vsock handshake within 10s (sandbox_id={id})");
}

/// Run `argv` in the live guest with an explicit wall budget,
/// capturing stdout+stderr. Mints a fresh lifecycle pass per exec (the
/// container `exec_in_echo_hello` idiom).
async fn exec_with_wall(
    fx: &Fixture,
    id: proxenos_types::SandboxId,
    argv: &[&str],
    env: Vec<EnvEntry>,
    wall: Duration,
) -> ExecutionReport {
    let argv_dbg = argv.join(" ");
    let fut = fx.backend.exec_in(
        fx.mint_pass().await,
        id,
        ExecCommand {
            argv: argv.iter().map(|s| s.to_string()).collect(),
            env,
            cwd: None,
            stdin: None,
            capture_stdout: true,
            capture_stderr: true,
            wall_time: wall,
        },
    );
    // Host-side timeout so a non-responding guest daemon loop fails FAST with a
    // clear message instead of hanging to nextest's global cap.
    let host_cap = wall + Duration::from_secs(10);
    tokio::time::timeout(host_cap, fut)
        .await
        .unwrap_or_else(|_| {
            panic!(
                "exec_in({argv_dbg:?}) timed out after {}s (guest not responding)",
                host_cap.as_secs()
            )
        })
        .expect("exec_in in the live guest")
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
/// both directions and the S8 mmap-exec property (execve out of a `cache=mmap`
/// 9p mount). Skips unless PROXENOS_LIVE_FIRECRACKER_TESTS=1 + a guest image
/// built from a tree carrying the 9.4 `proxenos.mount9p` entrypoint branch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_writable_bind_roundtrip() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_test_writer()
        .try_init();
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
    let sandbox = fx
        .backend
        .create(fx.mint_pass().await, spec, fx.user, None, fx.session, None)
        .await
        .expect("create a real Firecracker sandbox with a writable 9p Bind");
    wait_for_handshake(&fx, sandbox.id).await;
    eprintln!("FC-LIVE-9P: booted with /workspace bound over 9p");

    // Round-trip A: the guest writes -> the host observes the file on the share.
    let w = exec_sh(
        &fx,
        sandbox.id,
        "echo guest-wrote-this > /workspace/from-guest.txt && sync",
    )
    .await;
    assert_eq!(
        w.exit_code,
        Some(0),
        "guest write failed; stderr={}",
        err(&w)
    );
    let host_saw = std::fs::read_to_string(host_share.path().join("from-guest.txt"))
        .expect("the host must see the guest-written file on the 9p share");
    assert_eq!(
        host_saw.trim(),
        "guest-wrote-this",
        "guest->host 9p content"
    );
    eprintln!("FC-LIVE-9P: guest->host write OK");

    // Round-trip B: the host wrote from-host.txt at setup -> the guest reads it.
    let r = exec_sh(&fx, sandbox.id, "cat /workspace/from-host.txt").await;
    assert_eq!(
        r.exit_code,
        Some(0),
        "guest read failed; stderr={}",
        err(&r)
    );
    assert!(
        out(&r).contains("host-wrote-this"),
        "the guest must read the host-written file; out={} stderr={}",
        out(&r),
        err(&r)
    );
    eprintln!("FC-LIVE-9P: host->guest read OK");

    // S8 (mmap-exec): copy a dynamic binary ONTO the cache=mmap share, then
    // execve it out of the mount. `cache=none` would refuse the mmap the ELF
    // loader needs; this proves `cache=mmap` admits execve/dlopen from the
    // workspace — the property the phase-9 S8 probe cares about (a harness
    // execve's tools out of /workspace: esbuild, `.node` addons). Node is a
    // real dynamically-linked binary (it also dlopens libs from the rootfs),
    // so `node --version` from the share exercises both. Network-free, so it
    // runs on every live pass; no `cache=loose` fallback is needed.
    let x = exec_sh(
        &fx,
        sandbox.id,
        "cp \"$(command -v node)\" /workspace/node-fromshare && /workspace/node-fromshare --version",
    )
    .await;
    assert_eq!(
        x.exit_code,
        Some(0),
        "S8 mmap-exec: a binary on the cache=mmap 9p share must execve; stderr={}",
        err(&x)
    );
    eprintln!(
        "FC-LIVE-9P: S8 mmap-exec OK (node {} from the share)",
        out(&x).trim()
    );

    fx.backend
        .destroy(fx.mint_pass().await, sandbox.id, "test done".into())
        .await
        .unwrap();
}

/// The byzantion/8.2 live lane: boot a REAL Firecracker micro-VM from the
/// production guest image, complete the vsock handshake (the happy path 8.1
/// deferred), and prove the FULL in-guest MAC stack + exec via the guest's
/// own userland — no binary upload. One VM boot covers every probe (the boot
/// is the expensive part). Skips unless PROXENOS_LIVE_FIRECRACKER_TESTS=1.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_boot_handshake_exec_and_mac_stack() {
    // Surface the guest serial console (the backend logs it via
    // `tracing::info!(… "guest console: …")`). Run with --no-capture to see it.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_test_writer()
        .try_init();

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
            None,
        )
        .await
        .expect("create a real Firecracker sandbox");
    assert_eq!(sandbox.kind, SandboxKind::NativeLinuxVm);

    // Handshake: guest boots vmlinux -> /sbin/proxenos-init -> the x86_64-musl
    // entrypoint -> AF_VSOCK 2:52000 -> SandboxControlHello nonce handshake.
    wait_for_handshake(&fx, sandbox.id).await;
    let handshake_elapsed = t0.elapsed();
    eprintln!(
        "FC-LIVE: create -> handshake-ready in {:.2}s (2s boot budget)",
        handshake_elapsed.as_secs_f64()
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

/// The byzantion/8.4 live egress arms (the v1.0/3.8 E2E shape on the
/// micro-VM tier): an in-guest `git clone` of an allowed host tunnels
/// guest relay → `_52001` mux → the real CONNECT proxy → real DNS +
/// TLS (no `-k`: verification against the guest CA bundle), and a
/// clone of a real, resolvable OUT-of-policy host is 403'd at the
/// proxy on the CONNECT line — no gitlab traffic ever leaves the
/// host. Additionally gated on `PROXENOS_LIVE_INTERNET_TESTS`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_egress_git_clone_allow_and_deny() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_test_writer()
        .try_init();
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
            Some(np_cap),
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
            None,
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
