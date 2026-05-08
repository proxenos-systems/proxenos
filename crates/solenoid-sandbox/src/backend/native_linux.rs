//! [`NativeLinuxBackend`] — native sandbox creation via `youki`'s
//! `libcontainer`.
//!
//! Concrete struct, *not* trait expansion (the marker
//! [`NativeSandboxBackend`](super::NativeSandboxBackend) stays at
//! `name()` only per its file's "no premature abstraction"
//! comment). Inherent async methods carry the surface that 4.7's
//! registry composition will eventually wrap.
//!
//! Milestone 4.4a covers `create` + `destroy` over the entrypoint's
//! 4.3 stub (`--daemon` parks forever), plus the per-sandbox
//! supervisor task that detects unobserved exits. Resource limits
//! are *encoded* in the OCI spec but their enforcement-validation
//! tests land in 4.4b; seccomp/landlock/idmapped land in 4.4b;
//! exec_in/signal/credential injection/control channel land in
//! 4.4c; orphan reconciliation lands in 4.4d.

use crate::attribution::Attribution;
use crate::backend::oci_spec::{BuildContext, build_spec};
use crate::backend::supervisor_task::{self, ExitGate, SupervisorContext};
use crate::error::SandboxError;
use crate::record::SandboxRecord;
use crate::sandbox::{Sandbox, SandboxKind, TerminationReason};
use crate::spec::{SandboxKindRequest, SandboxSpec};
use crate::store::SandboxStore;
use crate::supervisor::{SandboxControlHello, SandboxSupervisor};
use async_trait::async_trait;
use libcontainer::container::Container;
use libcontainer::container::builder::ContainerBuilder;
use libcontainer::syscall::syscall::SyscallType;
use rustix::process::{Pid, PidfdFlags, pidfd_open};
use solenoid_audit::AuditLog;
use solenoid_capabilities::CapabilityCheckPass;
use solenoid_credentials::Broker;
use solenoid_ipc::Connection;
use solenoid_proto::audit::{SandboxCreatedPayload, SandboxDestroyedPayload};
use solenoid_types::{SandboxId, SessionId, TaskId, UserId};
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use time::OffsetDateTime;
use tokio::sync::RwLock;
use uuid::Uuid;

/// Result of [`NativeLinuxBackend::reconcile_at_startup`].
/// Populated in 4.4d; the type is introduced now so 4.4a's daemon
/// wiring can call the method (which currently returns
/// `ReconcileReport::default()`).
#[derive(Debug, Default, Clone)]
pub struct ReconcileReport {
    /// Number of `sandboxes` rows the reconcile pass examined.
    pub probed: usize,
    /// Number of rows the reconcile pass marked terminated due to
    /// a missing or stale backend handle.
    pub orphaned_terminated: usize,
}

/// Per-sandbox runtime state held by the backend after `create`.
/// Dropped from the map by `destroy()` (after libcontainer cleanup
/// is complete) or by the supervisor task when an unobserved exit
/// is detected.
#[derive(Debug)]
struct ActiveSandbox {
    bundle_path: PathBuf,
    container_root: PathBuf,
    init_pid: i32,
    gate: Arc<ExitGate>,
}

/// Constructor inputs for [`NativeLinuxBackend::new`]. Bundled
/// rather than passed positionally to avoid clippy's
/// `too_many_arguments` and to keep the daemon's call site
/// readable.
pub struct NativeLinuxBackendDeps {
    /// `${state_dir}` — sandbox bundles, container state, and
    /// per-sandbox files all hang off this directory.
    pub state_dir: PathBuf,
    /// Path to the unpacked base-image rootfs that every sandbox
    /// bind-mounts read-only as `/`. Typically
    /// `${state_dir}/base-image` (computed by 4.3's
    /// `base_image::unpack_if_needed`).
    pub rootfs_path: PathBuf,
    /// Daemon's UID on the host. Used in the OCI spec's UID
    /// mapping (container UID 0 → daemon UID outside).
    pub host_uid: u32,
    /// Daemon's GID on the host. Same mapping shape as `host_uid`.
    pub host_gid: u32,
    /// Persistence layer for the `sandboxes` and `wasm_modules`
    /// tables.
    pub store: Arc<SandboxStore>,
    /// Hash-chained audit log; the backend appends `sandbox.*`
    /// events through it.
    pub audit: Arc<dyn AuditLog>,
    /// In-memory PID/vsock-CID maps the IPC listener consults
    /// after `SO_PEERCRED` (4.8 wires the consult).
    pub attribution: Arc<Attribution>,
    /// Credential broker. Used by 4.4c's credential injection
    /// path; held now so the wiring is in place.
    pub broker: Arc<dyn Broker>,
}

impl std::fmt::Debug for NativeLinuxBackendDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeLinuxBackendDeps")
            .field("state_dir", &self.state_dir)
            .field("rootfs_path", &self.rootfs_path)
            .field("host_uid", &self.host_uid)
            .field("host_gid", &self.host_gid)
            .finish_non_exhaustive()
    }
}

/// Native-Linux sandbox backend.
///
/// Construct via [`Self::new`]. The struct is `Send + Sync` and
/// suitable for `Arc<NativeLinuxBackend>` sharing across the daemon.
pub struct NativeLinuxBackend {
    state_dir: PathBuf,
    rootfs_path: PathBuf,
    host_uid: u32,
    host_gid: u32,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    #[allow(dead_code)] // 4.4c uses it for credential injection
    broker: Arc<dyn Broker>,
    active: Arc<RwLock<HashMap<SandboxId, ActiveSandbox>>>,
}

impl std::fmt::Debug for NativeLinuxBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeLinuxBackend")
            .field("state_dir", &self.state_dir)
            .field("rootfs_path", &self.rootfs_path)
            .field("host_uid", &self.host_uid)
            .field("host_gid", &self.host_gid)
            .finish_non_exhaustive()
    }
}

impl NativeLinuxBackend {
    /// Construct a new backend rooted at `state_dir`. The
    /// `rootfs_path` should be the path
    /// [`crate::base_image::unpack_if_needed`] returned for the same
    /// state dir; the daemon's main path computes both.
    pub fn new(deps: NativeLinuxBackendDeps) -> Self {
        Self {
            state_dir: deps.state_dir,
            rootfs_path: deps.rootfs_path,
            host_uid: deps.host_uid,
            host_gid: deps.host_gid,
            store: deps.store,
            audit: deps.audit,
            attribution: deps.attribution,
            broker: deps.broker,
            active: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// `${state_dir}/sandboxes/<sandbox_id>` — bundle directory
    /// (config.json lives here).
    fn bundle_path(&self, id: SandboxId) -> PathBuf {
        self.state_dir.join("sandboxes").join(id.to_string())
    }

    /// `${state_dir}/sandbox-state/<sandbox_id>` — libcontainer's
    /// per-container state directory, separate from the bundle.
    fn container_root(&self, id: SandboxId) -> PathBuf {
        self.state_dir.join("sandbox-state").join(id.to_string())
    }

    /// Generate a fresh per-sandbox 256-bit nonce, hex-encoded.
    fn fresh_nonce_hex() -> Result<String, SandboxError> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)
            .map_err(|e| SandboxError::Backend(format!("getrandom: {e}")))?;
        let mut out = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write;
            write!(&mut out, "{b:02x}").expect("write to String");
        }
        Ok(out)
    }

    /// Create a native-Linux sandbox.
    ///
    /// 4.4a covers the bundle setup, OCI spec generation,
    /// libcontainer create+start, attribution registration,
    /// supervisor task spawn, and `sandbox.created` audit
    /// emission. Credential injection (4.4c) and seccomp/landlock
    /// configuration (4.4b) extend the OCI spec inside `build_spec`
    /// — the create path's shape stays the same.
    pub async fn create(
        &self,
        pass: CapabilityCheckPass,
        spec: SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
    ) -> Result<Sandbox, SandboxError> {
        // Reject WASM specs early: this backend handles native-Linux
        // only. WASM lands in 4.6's WasmSandboxBackend.
        if matches!(spec.kind_requested, SandboxKindRequest::Wasm) {
            return Err(SandboxError::KindMismatch {
                operation: "create",
                expected: SandboxKind::NativeLinux,
                actual: SandboxKind::WasmInstance,
            });
        }

        let sandbox_id = SandboxId(Uuid::new_v4());
        let bundle_path = self.bundle_path(sandbox_id);
        let container_root = self.container_root(sandbox_id);
        std::fs::create_dir_all(&bundle_path)
            .map_err(|e| SandboxError::Backend(format!("create bundle: {e}")))?;
        std::fs::create_dir_all(&container_root)
            .map_err(|e| SandboxError::Backend(format!("create container root: {e}")))?;

        let nonce_hex = Self::fresh_nonce_hex()?;

        // 4.4a: only literal env entries pass through. 4.4c adds
        // credential resolution here.
        let env_resolved: Vec<String> = spec
            .env
            .iter()
            .filter_map(|e| match &e.value {
                crate::spec::EnvValue::Literal(v) => Some(format!("{}={}", e.name, v)),
                crate::spec::EnvValue::Credential { .. } => None,
            })
            .collect();

        let oci = build_spec(
            &spec,
            BuildContext {
                sandbox_id,
                host_uid: self.host_uid,
                host_gid: self.host_gid,
                rootfs_path: &self.rootfs_path,
                bundle_path: &bundle_path,
                nonce_hex: &nonce_hex,
            },
            &env_resolved,
        )?;

        // Serialize config.json and write to the bundle.
        let config_path = bundle_path.join("config.json");
        let json = serde_json::to_string_pretty(&oci)
            .map_err(|e| SandboxError::Backend(format!("serialize spec: {e}")))?;
        std::fs::write(&config_path, &json)
            .map_err(|e| SandboxError::Backend(format!("write config.json: {e}")))?;

        // Persist the SandboxRecord so the daemon survives a crash
        // mid-create and 4.4d's reconcile path can find the row.
        let now = OffsetDateTime::now_utc();
        let record = SandboxRecord {
            sandbox: Sandbox {
                id: sandbox_id,
                kind: SandboxKind::NativeLinux,
                name: format!("{}-{}", spec.name_hint, &sandbox_id.to_string()[..8]),
                owner_user: owner,
                owning_task,
                created_by_session: by_session,
                authorizing_capability: pass.capability_id(),
                created_at: now,
                terminated_at: None,
                termination_reason: None,
                limits: spec.limits,
            },
            spec_payload: crate::codec::encode_spec(&spec),
            limits_payload: crate::codec::encode_limits(&spec.limits),
            wasm_module_id: None,
            backend_handle: None, // populated post-libcontainer-start
            effective_cpu_millicores: spec.limits.cpu_millicores,
            label: spec.label.clone(),
        };
        self.store.insert_sandbox(&record).await?;

        // libcontainer create+start. The container ID is the
        // SandboxId UUID string; libcontainer uses it to namespace
        // its state under `container_root`.
        let init_pid = match Self::start_container(sandbox_id, &bundle_path, &container_root) {
            Ok(pid) => pid,
            Err(err) => {
                // Compensating cleanup on failure: drop the row,
                // remove bundle & container-root dirs.
                let _ = self
                    .store
                    .mark_sandbox_terminated(sandbox_id, now, TerminationReason::Orphaned)
                    .await;
                let _ = std::fs::remove_dir_all(&bundle_path);
                let _ = std::fs::remove_dir_all(&container_root);
                return Err(err);
            }
        };

        // Open a pidfd for the init process. Done in the daemon
        // process *immediately* after libcontainer's `start()`
        // returns so the pidfd refers to the libcontainer-reported
        // pid before any pid-recycle window. Passed into the
        // supervisor task; the supervisor's `tokio::select!` waits
        // on its readability to detect process exit (replacing 4.4a's
        // /proc-polling).
        //
        // `Pid::from_raw` returns `Option<Pid>` — `None` only for
        // pid 0 (reserved). Defense-in-depth handling, even though
        // libcontainer cannot return pid 0 from a successful start.
        let pid_handle = Pid::from_raw(init_pid)
            .ok_or_else(|| SandboxError::Backend("init pid is zero".into()))?;
        let pidfd: OwnedFd = pidfd_open(pid_handle, PidfdFlags::NONBLOCK)
            .map_err(|e| SandboxError::Backend(format!("pidfd_open: {e}")))?;
        // Cgroup path matches what `oci_spec::build_linux` set
        // (`/solenoid/<sandbox_id>`), prefixed with the v2 mount
        // root. The supervisor reads `${cgroup_path}/memory.events`
        // to detect OOM kills.
        let cgroup_path = PathBuf::from(format!("/sys/fs/cgroup/solenoid/{}", sandbox_id));

        // Attribution + active-sandbox state.
        self.attribution.register_pid(init_pid, sandbox_id).await;
        let gate = Arc::new(ExitGate::default());
        let active = ActiveSandbox {
            bundle_path: bundle_path.clone(),
            container_root: container_root.clone(),
            init_pid,
            gate: gate.clone(),
        };
        self.active.write().await.insert(sandbox_id, active);

        // Supervisor task.
        supervisor_task::spawn(SupervisorContext {
            sandbox_id,
            init_pid,
            pidfd,
            cgroup_path,
            wall_time: spec.limits.wall_time,
            container_root: container_root.clone(),
            bundle_path: bundle_path.clone(),
            gate,
            store: self.store.clone(),
            audit: self.audit.clone(),
            attribution: self.attribution.clone(),
            actor_user: owner,
        });

        // sandbox.created audit.
        let payload = SandboxCreatedPayload {
            sandbox_id: sandbox_id.to_string(),
            kind: crate::codec::kind_str(SandboxKind::NativeLinux).to_string(),
            owner_user: owner.to_string(),
            owning_task: owning_task.map(|t| t.to_string()).unwrap_or_default(),
            authorizing_capability: pass.capability_id().to_string(),
            effective_cpu_millicores: spec.limits.cpu_millicores,
            label: spec.label.clone(),
        };
        let event =
            solenoid_audit::build_event(payload, Some(owner), Some(by_session), owning_task, None);
        self.audit
            .append(event)
            .await
            .map_err(|e| SandboxError::Backend(format!("audit append: {e}")))?;

        Ok(record.sandbox)
    }

    /// Run the libcontainer create + start sequence. Returns the
    /// init process's PID. Synchronous because libcontainer's API
    /// is synchronous; we run it inside the create() async path
    /// directly because it doesn't block on I/O for long.
    fn start_container(
        sandbox_id: SandboxId,
        bundle: &std::path::Path,
        container_root: &std::path::Path,
    ) -> Result<i32, SandboxError> {
        let mut container = ContainerBuilder::new(sandbox_id.to_string(), SyscallType::default())
            .with_root_path(container_root.to_path_buf())
            .map_err(|e| SandboxError::Backend(format!("libcontainer root: {e}")))?
            .as_init(bundle.to_path_buf())
            .with_systemd(false)
            .with_detach(true)
            .build()
            .map_err(|e| SandboxError::Backend(format!("libcontainer create: {e}")))?;

        container
            .start()
            .map_err(|e| SandboxError::Backend(format!("libcontainer start: {e}")))?;

        let pid = container
            .pid()
            .ok_or_else(|| SandboxError::Backend("container has no init pid".into()))?;
        Ok(pid.as_raw())
    }

    /// Destroy a native-Linux sandbox.
    ///
    /// Sequence:
    /// 1. Look up active state; reject NotFound or AlreadyTerminated
    ///    cleanly.
    /// 2. Set the supervisor's exit gate so the supervisor task
    ///    becomes a no-op when it observes the init exit.
    /// 3. SIGKILL the container via libcontainer.
    /// 4. Wait briefly for the init to actually exit (poll
    ///    `/proc/<pid>` for absence; `libcontainer.delete` requires
    ///    the container to be Stopped).
    /// 5. `libcontainer.delete(force=true)` — cleans cgroups, state.
    /// 6. Mark terminated in the store with the supplied reason.
    /// 7. Unregister attribution; remove from active map; cleanup bundle.
    /// 8. Emit `sandbox.destroyed`.
    pub async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        let active = match self.active.write().await.remove(&sandbox_id) {
            Some(a) => a,
            None => {
                // Already gone — supervisor task or a prior
                // destroy() call cleaned up. Idempotent per
                // `SandboxRegistry::destroy`'s contract.
                return Ok(());
            }
        };

        active
            .gate
            .destroy_owns_cleanup
            .store(true, Ordering::Release);

        // Serialize against the wall-clock supervisor (4.4b).
        // Either path holds this mutex during kill+delete; whichever
        // arrives second sees the cleanup already complete and
        // becomes a no-op below.
        let _cleanup_guard = active.gate.cleanup_in_progress.lock().await;

        // Best-effort SIGKILL + wait.
        let mut container = Container::load(active.container_root.clone())
            .map_err(|e| SandboxError::Backend(format!("libcontainer load: {e}")))?;
        let _ = container.kill(libcontainer::signal::Signal::try_from(9_i32).unwrap(), true);

        // Wait for /proc/<pid> to disappear so libcontainer.delete
        // sees Stopped status. Cap the wait at 5 seconds — if the
        // init isn't dead by then, force-delete and accept the leak.
        let proc_path = PathBuf::from(format!("/proc/{}", active.init_pid));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while proc_path.exists() && std::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }

        // delete(force=true) tears down cgroups + state regardless
        // of container status — libcontainer's `force` arm.
        let _ = container.delete(true);

        // Persist termination + cleanup.
        let when = OffsetDateTime::now_utc();
        self.store
            .mark_sandbox_terminated(sandbox_id, when, TerminationReason::Killed { signal: 9 })
            .await?;
        self.attribution.unregister_pid(active.init_pid).await;
        let _ = std::fs::remove_dir_all(&active.bundle_path);
        let _ = std::fs::remove_dir_all(&active.container_root);

        // sandbox.destroyed audit.
        let owner = self
            .store
            .get_sandbox(sandbox_id)
            .await?
            .map(|r| r.sandbox.owner_user)
            .ok_or(SandboxError::NotFound)?;
        let payload = SandboxDestroyedPayload {
            sandbox_id: sandbox_id.to_string(),
            reason: reason.clone(),
            authorizing_capability: pass.capability_id().to_string(),
        };
        let event = solenoid_audit::build_event(payload, Some(owner), None, None, None);
        self.audit
            .append(event)
            .await
            .map_err(|e| SandboxError::Backend(format!("audit append: {e}")))?;

        Ok(())
    }

    /// 4.4d shipping; 4.4a-c stub returns `Default::default()`.
    pub async fn reconcile_at_startup(&self) -> Result<ReconcileReport, SandboxError> {
        Ok(ReconcileReport::default())
    }
}

impl super::NativeSandboxBackend for NativeLinuxBackend {
    fn name(&self) -> &'static str {
        "native_linux"
    }
}

#[async_trait]
impl SandboxSupervisor for NativeLinuxBackend {
    async fn accept_control_handshake(
        &self,
        _conn: Connection,
        _hello: SandboxControlHello,
    ) -> Result<(), SandboxError> {
        // 4.4c implements: nonce verification, peer-cred PID match
        // against attribution, install the connection in the
        // live-control-channels map, spawn the reader task. For
        // 4.4a/b the control channel does not exist; the entrypoint
        // stub from 4.3 parks without connecting, so this method
        // is unreachable in practice. Returning an error rather
        // than panicking is defense-in-depth in case a manual peer
        // attempts the handshake before 4.4c lands.
        Err(SandboxError::FeatureUnsupported(
            "sandbox control channel not implemented until milestone 4.4c".into(),
        ))
    }
}
