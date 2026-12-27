// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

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

use crate::attach::{AttachCommand, AttachSession};
use crate::attribution::Attribution;
use crate::backend::control_channel::LiveControlChannel;
use crate::backend::control_host::{
    ControlHost, PeerAttribution, PendingCredentialEntry, PendingCredentials, ReconcileReport,
    read_bound_control_hello,
};
use crate::backend::gate::{DESTROY_KILL_BOUND, DestroyRecord, ExitGate};
use crate::backend::host_posture::{self, HostFacts};
use crate::backend::oci_spec::{BuildContext, build_spec};
use crate::backend::supervisor_task::{self, SupervisorContext, wait_for_death};
use crate::egress::EgressProxy;
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecStop, ExecutionReport, Signal};
use crate::record::SandboxRecord;
use crate::sandbox::{Sandbox, SandboxKind, TerminationReason};
use crate::spec::{EnvEntry, EnvValue, Mount, NetworkingMode, SandboxKindRequest, SandboxSpec};
use crate::store::SandboxStore;
use crate::supervisor::{SandboxControlHello, SandboxSupervisor};
use async_trait::async_trait;
use libcontainer::container::Container;
use libcontainer::container::builder::ContainerBuilder;
use libcontainer::syscall::syscall::SyscallType;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_capabilities::CapabilityCheckPass;
use proxenos_credentials::Broker;
use proxenos_ipc::{Connection, PeerInfo};
use proxenos_proto::audit::SandboxCreatedPayload;
use proxenos_types::{SandboxId, SessionId, TaskId, UserId};
use rustix::process::{Pid, PidfdFlags, kill_process, pidfd_open};
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use time::OffsetDateTime;
use tokio::net::UnixListener;
use tokio::sync::RwLock;
use tokio::task::JoinHandle;
use uuid::Uuid;

/// Split a sandbox spec's env into (a) the literal `KEY=VALUE` strings
/// that go into the OCI spec and (b) the credential entries that are
/// DEFERRED to post-handshake delivery.
///
/// This is the load-bearing enforcement point for the H.3 invariant
/// "credential bytes do not flow through the OCI spec / kernel cmdline":
/// an `EnvValue::Credential` MUST NEVER produce an entry in the returned
/// env vector. The broker is not called here, so the resolved bytes do
/// not even exist at create time — only literals reach the OCI spec
/// (and from there config.json on tmpfs + libcontainer's copies);
/// credentials are handed back for `pending_credentials` and resolved +
/// zeroized only after the entrypoint handshake.
///
/// Pure and deterministic — unit-tested in the `tests` module below.
/// (This replaced a heap-byte-scan test that was non-deterministic in a
/// loaded process; see the v1.0/phase-3-n4-egress verification.)
fn split_env(env: &[EnvEntry]) -> (Vec<String>, Vec<PendingCredentialEntry>) {
    let mut env_resolved: Vec<String> = Vec::with_capacity(env.len());
    let mut pending_creds: Vec<PendingCredentialEntry> = Vec::new();
    for entry in env {
        match &entry.value {
            EnvValue::Literal(v) => {
                env_resolved.push(format!("{}={v}", entry.name));
            }
            EnvValue::Credential {
                handle_id,
                operation,
            } => {
                pending_creds.push(PendingCredentialEntry {
                    name: entry.name.clone(),
                    handle_id: *handle_id,
                    operation: operation.clone(),
                });
            }
        }
    }
    (env_resolved, pending_creds)
}

/// Per-sandbox runtime state held by the backend after `create`.
/// Dropped from the map by `destroy()` (after libcontainer cleanup
/// is complete) or by the supervisor task when an unobserved exit
/// is detected.
#[derive(Debug)]
pub(super) struct ActiveSandbox {
    bundle_path: PathBuf,
    container_root: PathBuf,
    init_pid: i32,
    gate: Arc<ExitGate>,
    /// Per-sandbox control-channel listener accept task (ADR 0007).
    /// `destroy()` aborts it; the task also returns on its own once
    /// the entrypoint's handshake completes.
    listener_task: JoinHandle<()>,
    /// Per-sandbox inference-channel accept task (v1.0/phase-7).
    /// `Some` only when the spec carried `Mount::InferenceSocket` and
    /// the sink was wired. The loop owns the sandbox's
    /// `InferenceChannelHandle`; `destroy()` aborts it, dropping the
    /// handle and draining the daemon-side server. The socket file
    /// (`inference.sock`, beside `daemon.sock`) goes with the control
    /// dir's `remove_dir_all`.
    inference_task: Option<JoinHandle<()>>,
    agent_task: Option<JoinHandle<()>>,
    /// Path of this sandbox's control socket, unlinked by `destroy()`.
    control_socket_path: PathBuf,
}

/// Handles to every host-side resource a sandbox owns OUTSIDE
/// libcontainer: its [`ActiveSandbox`] entry (the listener +
/// inference accept tasks and the control-socket directory), the
/// three [`ControlHost`] maps, and its egress-policy registration.
///
/// Exists so `destroy()` and the supervisor task tear down exactly the
/// same set (R17/R20). Before this, only `destroy()` cleaned any of
/// it: an unobserved container exit left a live inference accept loop
/// holding the sandbox's `InferenceChannelHandle`, a stale
/// `live_control_channels` entry (so `exec_in` on a dead sandbox
/// reached a dead channel instead of `not_found`), the control-socket
/// directory, and the egress-policy registration — for the daemon's
/// whole lifetime.
///
/// Every field is an `Arc`, so cloning is a handle lift.
#[derive(Clone)]
pub(super) struct HostState {
    active: Arc<RwLock<HashMap<SandboxId, ActiveSandbox>>>,
    pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    pending_credentials: Arc<RwLock<HashMap<SandboxId, PendingCredentials>>>,
    live_control_channels: Arc<RwLock<HashMap<SandboxId, LiveControlChannel>>>,
    egress: Option<Arc<EgressProxy>>,
}

impl std::fmt::Debug for HostState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostState").finish_non_exhaustive()
    }
}

impl HostState {
    /// Release every host-side resource for `sandbox_id` and return
    /// its [`ActiveSandbox`] entry if one was still registered.
    /// Idempotent: a second call (or a call after the other path
    /// already ran) finds empty maps and does nothing.
    ///
    /// The egress unregistration is FIRST and unconditional — per the
    /// pre-existing `destroy()` comment it must happen even when the
    /// `active` entry is already gone, or the proxy's registry leaks a
    /// dead sandbox's policy.
    pub(super) async fn teardown(&self, sandbox_id: SandboxId) -> Option<ActiveSandbox> {
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }
        let active = self.active.write().await.remove(&sandbox_id);
        if let Some(active) = &active {
            // ADR 0007: stop the per-sandbox control listener. The task
            // may already have returned after the handshake; abort() is
            // then a no-op.
            active.listener_task.abort();
            // v1.0/phase-7: aborting drops the sandbox's
            // InferenceChannelHandle, which drains and shuts down the
            // daemon-side inference server for this sandbox.
            if let Some(inference_task) = &active.inference_task {
                inference_task.abort();
            }
            if let Some(agent_task) = &active.agent_task {
                agent_task.abort(); // Last handle cancels accepted agent connections too.
            }
            // The per-sandbox control directory holds daemon.sock, for
            // DnsAllowList the hard-linked egress.sock (v1.0/3.4), and
            // for broker-targeted recipes inference.sock (v1.0/phase-7).
            if let Some(dir) = active.control_socket_path.parent() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
        // Defense-in-depth: a sandbox torn down before its handshake
        // completes would otherwise leak these entries.
        self.pending_nonces.write().await.remove(&sandbox_id);
        self.pending_credentials.write().await.remove(&sandbox_id);
        self.live_control_channels.write().await.remove(&sandbox_id);
        active
    }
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
    /// bind-mounts read-only as `/`: `base_image::rootfs_path`, i.e.
    /// `${state_dir}/base-image`. The daemon unpacks the tree there only
    /// after this backend's reconcile (`owed/release-readiness/t7/02`).
    pub rootfs_path: PathBuf,
    /// Daemon's UID on the host. Used in the OCI spec's UID
    /// mapping (container UID 0 → daemon UID outside).
    pub host_uid: u32,
    /// Daemon's GID on the host. Same mapping shape as `host_uid`.
    pub host_gid: u32,
    /// Directory under which the backend binds a per-sandbox,
    /// control-channel-only Unix socket (`<sandbox_id>.sock`),
    /// bind-mounted into that one sandbox at
    /// `/run/proxenos/daemon.sock` (ADR 0007). Each sandbox reaches
    /// only its own socket; the shared host socket is never mounted
    /// into a sandbox. Typically `${state_dir}/sandbox-sockets`.
    pub sandbox_socket_dir: PathBuf,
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
    /// Daemon-side egress proxy (v1.0/3.4). `Some` registers
    /// each `DnsAllowList` sandbox's policy at create and unregisters
    /// it at destroy; `None` disables egress (non-egress builds,
    /// tests). Shares the same [`Attribution`] instance as this
    /// backend so peer-PID attribution on the egress socket resolves.
    pub egress: Option<Arc<EgressProxy>>,
    /// Host path the egress proxy is bound to, bind-mounted into
    /// `DnsAllowList` sandboxes at `/run/proxenos/egress.sock`. Should
    /// be `Some` iff `egress` is `Some`.
    pub egress_socket_path: Option<PathBuf>,
    /// Daemon-side inference-channel sink (v1.0/phase-7). `Some` wires
    /// the per-sandbox inference channel: a spec carrying
    /// `Mount::InferenceSocket` gets a dedicated `inference.sock` UDS in
    /// its control directory (surfacing in-guest at
    /// `/run/proxenos/inference.sock` via the existing directory bind)
    /// whose accepted connections are pushed through the sink. `None`
    /// disables the channel entirely (tests, non-endpoint builds).
    pub inference: Option<Arc<dyn crate::inference::InferenceConnectionSink>>,
    /// Brokered agent service. Absence refuses a requested agent channel.
    pub agent: Option<Arc<dyn crate::agent::AgentConnectionSink>>,
    /// The operator's own SSH trust stores (gortyn/3.2, ADR 0037 D3):
    /// read at create for every `DnsAllowList` sandbox and filtered to
    /// the recipe's declared `(host, port)`s into the sandbox's read-only
    /// `known_hosts`. OpenSSH's own defaults — the daemon user's
    /// `~/.ssh/known_hosts` and `/etc/ssh/ssh_known_hosts`; a missing
    /// file is an empty source. Empty disables the derivation (tests).
    pub operator_known_hosts: Vec<PathBuf>,
    /// The host's pin store, read per declared fleet seat at create
    /// (gortyn/5.2 P5-3b): the guest's ONLY positive `known_hosts` source for
    /// a `.mesh` destination, kept apart from `operator_known_hosts`. `None`
    /// (tests) reads as a pin-store fault for every declared seat.
    pub seat_pins: Option<crate::SeatPinLookup>,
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
    sandbox_socket_dir: PathBuf,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    egress: Option<Arc<EgressProxy>>,
    egress_socket_path: Option<PathBuf>,
    inference: Option<Arc<dyn crate::inference::InferenceConnectionSink>>,
    agent: Option<Arc<dyn crate::agent::AgentConnectionSink>>,
    operator_known_hosts: Vec<PathBuf>,
    /// See the deps field of the same name.
    seat_pins: Option<crate::SeatPinLookup>,
    active: Arc<RwLock<HashMap<SandboxId, ActiveSandbox>>>,
    /// The shared control-channel state (nonces, pending
    /// credentials, live channels, exec-id allocator) —
    /// single-sourced in [`ControlHost`] (byzantion/7.1).
    control: ControlHost,
    /// The host facts as probed once at construction, for the startup line
    /// (ADR 0008 decision 3). `create` re-probes the runtime-writable ones
    /// (the three userns sysctls, the session bus, `busctl`); Landlock, the
    /// cgroup hierarchy, systemd-as-init, the process's own user namespace
    /// and whether a pidfd opens are taken from here.
    boot_facts: HostFacts,
    /// Tests pin every fact so a hermetic create does not depend on the
    /// host it runs on; `None` in production.
    pinned_facts: Option<HostFacts>,
    /// Makes `create`'s `pidfd_open` fail after the row is inserted
    /// (owed/release-readiness/t11/03's rollback pin); never in a
    /// production build.
    #[cfg(any(test, feature = "test-seams"))]
    fail_pidfd_open: std::sync::atomic::AtomicBool,
    /// Stands in for the read of a new init's cgroup; never in a production
    /// build.
    #[cfg(any(test, feature = "test-seams"))]
    init_cgroup_read: std::sync::OnceLock<InitCgroupRead>,
}

/// What a test answers for the cgroup of the init with this pid.
#[cfg(any(test, feature = "test-seams"))]
type InitCgroupRead = Box<dyn Fn(i32) -> Option<PathBuf> + Send + Sync>;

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

/// Refuse a `Bind` whose host path is not a directory or a regular file: a
/// socket, a pipe or a device node. libcontainer 0.6.0 could not mount one, so
/// such a create always failed; 0.7.0 can, and this keeps it refused.
///
/// It fails closed: a path proxd cannot check, a missing one included, is
/// refused with the reason. The create core has resolved the path before, so no
/// link was in it then; one put there since is followed, here and by libcontainer.
/// The check is made at create, so it does not bind a caller who swaps the path
/// before the mount.
fn refuse_special_bind_sources(mounts: &[Mount]) -> Result<(), SandboxError> {
    for mount in mounts {
        let Mount::Bind { host, .. } = mount else {
            continue;
        };
        match std::fs::metadata(host) {
            Ok(meta) if meta.is_dir() || meta.is_file() => {}
            Ok(_) => {
                return Err(SandboxError::InvalidSpec(format!(
                    "bind source {host:?} is neither a folder nor a regular file: a container \
                     sandbox mounts only those"
                )));
            }
            Err(error) => {
                return Err(SandboxError::InvalidSpec(format!(
                    "bind source {host:?} cannot be checked: {error}"
                )));
            }
        }
    }
    Ok(())
}

impl NativeLinuxBackend {
    /// ADR 0008 decision 3: say which mode this daemon runs the tier in and
    /// what it guarantees, once per start — or, with the tier off, that it is
    /// off and how to opt in (release-readiness T7f). The daemon calls this
    /// beside the registry wiring, where the opt-in is known.
    ///
    /// With the tier on, a state directory too long for a sandbox's sockets
    /// WARNs too; the nil id stands in for a sandbox's.
    pub fn log_posture(&self, container_allowed: bool) {
        host_posture::classify(&self.boot_facts).log(container_allowed);
        if container_allowed
            && let Some(refusal) =
                self.socket_path_refusal(SandboxId(Uuid::nil()), self.inference.is_some())
        {
            tracing::warn!(
                refusal,
                "native-Linux container tier: a sandbox that needs this socket is refused"
            );
        }
    }

    /// Whether the state directory leaves room for the socket every container
    /// binds, `daemon.sock`. If not, every create on this tier is refused.
    pub(crate) fn state_dir_fits_sockets(&self) -> bool {
        self.socket_path_refusal(SandboxId(Uuid::nil()), false)
            .is_none()
    }

    /// Why `sandbox_id`'s sockets cannot be bound under this state
    /// directory. The longest name a create binds is `inference.sock`, and
    /// only when the sandbox gets that channel; without it, `daemon.sock`
    /// (`agent.sock` is shorter, and `egress.sock` is a link, not a bind).
    fn socket_path_refusal(&self, sandbox_id: SandboxId, inference: bool) -> Option<String> {
        let longest = if inference {
            crate::inference::INFERENCE_SOCKET_FILENAME
        } else {
            "daemon.sock"
        };
        host_posture::socket_path_refusal(
            &self
                .sandbox_socket_dir
                .join(sandbox_id.to_string())
                .join(longest),
        )
    }

    /// Construct a new backend rooted at `state_dir`. The
    /// `rootfs_path` should be [`crate::base_image::rootfs_path`] for the
    /// same state dir. The daemon builds the backend before it unpacks
    /// the tree there: the unpack waits for reconcile's kill pass.
    pub fn new(deps: NativeLinuxBackendDeps) -> Self {
        super::warn_once_if_no_cgroup_swap_accounting();
        let boot_facts = host_posture::probe::host_facts(deps.host_uid == 0);
        Self {
            boot_facts,
            pinned_facts: None,
            state_dir: deps.state_dir,
            rootfs_path: deps.rootfs_path,
            host_uid: deps.host_uid,
            host_gid: deps.host_gid,
            sandbox_socket_dir: deps.sandbox_socket_dir,
            store: deps.store,
            audit: deps.audit.clone(),
            attribution: deps.attribution,
            egress: deps.egress,
            egress_socket_path: deps.egress_socket_path,
            inference: deps.inference,
            agent: deps.agent,
            operator_known_hosts: deps.operator_known_hosts,
            seat_pins: deps.seat_pins,
            active: Arc::new(RwLock::new(HashMap::new())),
            control: ControlHost::new("native_linux", deps.audit, deps.broker),
            #[cfg(any(test, feature = "test-seams"))]
            fail_pidfd_open: std::sync::atomic::AtomicBool::new(false),
            #[cfg(any(test, feature = "test-seams"))]
            init_cgroup_read: std::sync::OnceLock::new(),
        }
    }

    /// Test seam: every later `create` fails its `pidfd_open` once the
    /// container is started and its row inserted.
    #[cfg(any(test, feature = "test-seams"))]
    #[doc(hidden)]
    pub fn fail_pidfd_open_for_tests(&self) {
        self.fail_pidfd_open.store(true, Ordering::Release);
    }

    /// Test seam: every later `create` asks `read` for its init's cgroup
    /// instead of `/proc`. The first call wins.
    #[cfg(any(test, feature = "test-seams"))]
    #[doc(hidden)]
    pub fn read_init_cgroup_with_for_tests(
        &self,
        read: impl Fn(i32) -> Option<PathBuf> + Send + Sync + 'static,
    ) {
        let _ = self.init_cgroup_read.set(Box::new(read));
    }

    /// The facts a create is judged on: the construction-time facts, with
    /// everything an operator can change at runtime re-probed (the three
    /// userns sysctls, the session bus, `busctl`), so a host fixed after
    /// proxd started is not refused until a restart. Each is a file read or a
    /// stat.
    fn create_facts(&self) -> HostFacts {
        self.pinned_facts.unwrap_or_else(|| {
            let (userns_clone_disabled, apparmor_restricts_userns) =
                host_posture::probe::userns_sysctls();
            HostFacts {
                userns_clone_disabled,
                apparmor_restricts_userns,
                apparmor_label: host_posture::probe::own_apparmor_label(),
                session_bus: host_posture::probe::session_bus(),
                busctl: host_posture::probe::busctl(),
                max_user_namespaces_zero: host_posture::probe::max_user_namespaces_zero(),
                ..self.boot_facts
            }
        })
    }

    /// Handles to this backend's host-side per-sandbox state, for the
    /// shared teardown `destroy()` and the supervisor task both run
    /// (R17/R20). Cloning is five `Arc` clones.
    pub(super) fn host_state(&self) -> HostState {
        HostState {
            active: Arc::clone(&self.active),
            pending_nonces: Arc::clone(&self.control.pending_nonces),
            pending_credentials: Arc::clone(&self.control.pending_credentials),
            live_control_channels: Arc::clone(&self.control.live_control_channels),
            egress: self.egress.clone(),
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

    /// Generate a fresh per-sandbox 256-bit nonce. Returns both
    /// hex-encoded form (for `PROXENOS_SANDBOX_NONCE` env var) and
    /// raw bytes (for the pending-nonces table that
    /// `accept_control_handshake` compares against). Both forms
    /// MUST refer to the same bytes — the entrypoint hex-decodes
    /// before sending the handshake, and the daemon-side compare
    /// happens on raw bytes.
    fn fresh_nonce_pair() -> Result<(String, [u8; 32]), SandboxError> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)
            .map_err(|e| SandboxError::Backend(format!("getrandom: {e}")))?;
        Ok((proxenos_types::hex(&bytes), bytes))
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
        self: &Arc<Self>,
        pass: CapabilityCheckPass,
        spec: SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
        egress_caps: crate::EgressCapabilities,
    ) -> Result<Sandbox, SandboxError> {
        // Before anything is allocated: a guest path is joined on `:` into
        // the Landlock env below, the rootless tier's only RO barrier.
        super::validate_guest_mount_paths(&spec.mounts)?;
        refuse_special_bind_sources(&spec.mounts)?;
        // gortyn/4.3: the gate's ORDER is unchanged and so is every local
        // refusal; the mount's forward target goes to the sink so it answers
        // for the right plane — this backend decides nothing about either.
        // The container tier's agent socket lives in the control-directory
        // bind, hence `needs_control_dir`.
        let agent_channel = crate::agent::plan_agent_channel(&spec, self.agent.as_deref(), true)?;
        // Reject WASM specs early: this backend handles native-Linux
        // only. WASM lands in 4.6's WasmSandboxBackend.
        if matches!(spec.kind_requested, SandboxKindRequest::Wasm) {
            return Err(SandboxError::KindMismatch {
                operation: "create",
                expected: SandboxKind::NativeLinux,
                actual: SandboxKind::WasmInstance,
            });
        }
        // ADR 0008 decision 3, before anything is allocated: a host where
        // this mode cannot run a CONFINED sandbox refuses `unavailable`
        // naming the fix, instead of failing later inside libcontainer (or
        // at the entrypoint's exit 64) as `internal`. The spec checks above
        // stay first: a malformed request is refused as such on any host.
        let facts = self.create_facts();
        if let Some(reason) = host_posture::classify(&facts).refusal_message() {
            return Err(SandboxError::TierUnavailable(reason));
        }

        let sandbox_id = SandboxId(Uuid::new_v4());
        let inference_wired =
            self.inference.is_some() && spec.mounts.contains(&Mount::InferenceSocket);
        if let Some(reason) = self.socket_path_refusal(sandbox_id, inference_wired) {
            return Err(SandboxError::TierUnavailable(reason));
        }
        let bundle_path = self.bundle_path(sandbox_id);
        let container_root = self.container_root(sandbox_id);
        // ADR 0007: this sandbox's dedicated control-channel socket. It
        // lives in a PER-SANDBOX directory whose contents are bind-mounted
        // into the sandbox at /run/proxenos, so the socket appears at
        // /run/proxenos/daemon.sock. We bind the directory, not the socket
        // file: one bind then carries every socket in it, the ones linked or
        // bound there below included. (A caller's own bind of a single socket
        // is refused: `refuse_special_bind_sources`.)
        let control_socket_dir = self.sandbox_socket_dir.join(sandbox_id.to_string());
        let control_socket_path = control_socket_dir.join("daemon.sock");
        std::fs::create_dir_all(&bundle_path)
            .map_err(|e| SandboxError::Backend(format!("create bundle: {e}")))?;
        // Create the PARENT of `container_root` (the libcontainer "root
        // path"), not `container_root` itself. youki nests the container
        // state at `<root_path>/<id>/state.json` and ERRORS if that dir
        // already exists (init_builder::create_container_dir). So we hand
        // youki `${state_dir}/sandbox-state` as the root path and let it
        // create `${state_dir}/sandbox-state/<id>/` — which is exactly the
        // `container_root` every `Container::load`/`destroy`/reconcile path
        // reads back. (Pre-creating `container_root` here is what caused
        // the historical `<id>/<id>` double-nesting; state then landed
        // where `Container::load` could not find it.)
        let container_root_parent = container_root
            .parent()
            .ok_or_else(|| SandboxError::Backend("container_root has no parent".into()))?;
        std::fs::create_dir_all(container_root_parent)
            .map_err(|e| SandboxError::Backend(format!("create container-root parent: {e}")))?;

        let (nonce_hex, nonce_bytes) = Self::fresh_nonce_pair()?;

        // H.3 of v1-prelim-housekeeping closes the create-time
        // credential-injection leak: `EnvValue::Credential` entries
        // are NO LONGER resolved here. Resolved credential bytes
        // formerly flowed through `oci_spec::Spec.process.env` (a
        // `Vec<String>`), the JSON serializer, config.json on tmpfs,
        // and libcontainer's internal copies — leaving daemon-heap
        // copies that outlived this frame. Now: only literal entries
        // make it to the OCI spec env; credential entries are stashed
        // in `pending_credentials` and delivered post-handshake via
        // a `CredentialEnv` control-channel frame (see
        // `accept_control_handshake`).
        let (env_resolved, pending_creds) = split_env(&spec.env);

        let oci = build_spec(
            &spec,
            BuildContext {
                sandbox_id,
                host_uid: self.host_uid,
                host_gid: self.host_gid,
                rootfs_path: &self.rootfs_path,
                bundle_path: &bundle_path,
                daemon_socket_path: &control_socket_path,
                nonce_hex: &nonce_hex,
                egress_socket_path: self.egress_socket_path.as_deref(),
                inference_wired: self.inference.is_some(),
            },
            &env_resolved,
        )?;

        // Serialize config.json and write to the bundle.
        let config_path = bundle_path.join("config.json");
        let json = serde_json::to_string_pretty(&oci)
            .map_err(|e| SandboxError::Backend(format!("serialize spec: {e}")))?;
        std::fs::write(&config_path, &json)
            .map_err(|e| SandboxError::Backend(format!("write config.json: {e}")))?;

        // ADR 0007: bind this sandbox's dedicated control-channel
        // listener BEFORE start_container (so the socket exists for
        // libcontainer's bind-mount) and before the pending-nonce
        // insert (so a bind failure unwinds with the least state). The
        // listener speaks ONLY the SandboxControlHello handshake (see
        // `run_uds_control_listener_loop`); it is the sandbox's sole
        // daemon byte-path. The shared host socket is never mounted into
        // a sandbox, so in-sandbox code cannot reach an
        // OpenSession-speaking listener and therefore cannot obtain a
        // daemon session.
        let control_listener = match bind_control_socket(&control_socket_dir, &control_socket_path)
        {
            Ok(l) => l,
            Err(err) => {
                let _ = std::fs::remove_dir_all(&bundle_path);
                let _ = std::fs::remove_dir_all(&container_root);
                return Err(err);
            }
        };

        // v1.0/3.4: the shared egress proxy socket gets no bind of its own
        // (youki 0.6.0 could not bind-mount a socket FILE). Instead,
        // hard-link it into this sandbox's control directory — which the
        // `DaemonSocket` mount already directory-bind-mounts onto
        // `/run/proxenos` — so the
        // link surfaces at `/run/proxenos/egress.sock` for the in-guest
        // relay to dial (a hard link is another dir entry for the same
        // socket inode, so connecting through it reaches the daemon's
        // listener). Done BEFORE start_container so the link exists when
        // libcontainer performs the directory bind; the RO bind doesn't
        // block this host-side create, and the relay only connects (never
        // writes). Source and link are both under `${state_dir}` (one
        // filesystem, so no EXDEV). Destroy's `remove_dir_all` of the
        // control dir carries the link away. See docs/future/0010.
        if matches!(spec.networking, NetworkingMode::DnsAllowList(_))
            && let Some(egress_src) = self.egress_socket_path.as_deref()
        {
            let link = control_socket_dir.join("egress.sock");
            if let Err(e) = std::fs::hard_link(egress_src, &link) {
                let _ = std::fs::remove_dir_all(&bundle_path);
                let _ = std::fs::remove_dir_all(&container_root);
                let _ = std::fs::remove_dir_all(&control_socket_dir);
                return Err(SandboxError::Backend(format!(
                    "hard-link egress socket into control dir: {e}"
                )));
            }
        }

        // v1.0/phase-7: the per-sandbox inference UDS. Bound in the same
        // control directory the `DaemonSocket` arm directory-bind-mounts
        // onto `/run/proxenos`, so it surfaces in-guest at the
        // standardized `/run/proxenos/inference.sock` with zero extra OCI
        // mounts (the `egress.sock` carry, but a dedicated per-sandbox
        // socket rather than a shared one — the listener IS the
        // attribution, no peer lookup needed). Bound BEFORE
        // start_container so the socket exists when libcontainer performs
        // the directory bind. The accept loop is spawned further down,
        // after the sink handle is opened.
        let inference_listener = if inference_wired {
            let inference_socket_path =
                control_socket_dir.join(crate::inference::INFERENCE_SOCKET_FILENAME);
            match bind_control_socket(&control_socket_dir, &inference_socket_path) {
                Ok(l) => Some(l),
                Err(err) => {
                    let _ = std::fs::remove_dir_all(&bundle_path);
                    let _ = std::fs::remove_dir_all(&container_root);
                    let _ = std::fs::remove_dir_all(&control_socket_dir);
                    return Err(err);
                }
            }
        } else {
            None
        };

        let agent_listener = if agent_channel.is_some() {
            match bind_control_socket(
                &control_socket_dir,
                &control_socket_dir.join(crate::agent::AGENT_SOCKET_FILENAME),
            ) {
                Ok(listener) => Some(listener),
                Err(error) => {
                    let _ = std::fs::remove_dir_all(&bundle_path);
                    let _ = std::fs::remove_dir_all(&container_root);
                    let _ = std::fs::remove_dir_all(&control_socket_dir);
                    return Err(error);
                }
            }
        } else {
            None
        };

        // gortyn/3.2 (ADR 0037 clause 4): the per-sandbox SSH client
        // plumbing — the ssh_config stanza and the known_hosts derived from
        // the operator's trust store — rides the same read-only control
        // directory bind as the sockets, so it needs no mount and no
        // landlock entry of its own. Only a `DnsAllowList` sandbox gets it
        // (nothing else has a path off-box), and only when the control
        // directory is actually mounted (`DaemonSocket`) — the condition
        // the `egress.sock` hard-link relies on too. The files are config,
        // not workspace: never recorded in `mount_records`.
        if spec.mounts.contains(&Mount::DaemonSocket)
            && let Some(plumbing) = crate::ssh_plumbing::plan_plumbing(
                &spec.networking,
                agent_channel.is_some(),
                &self.operator_known_hosts,
                self.seat_pins.as_ref(),
            )
        {
            if let Err(e) = crate::ssh_plumbing::write_plumbing(&control_socket_dir, &plumbing) {
                let _ = std::fs::remove_dir_all(&bundle_path);
                let _ = std::fs::remove_dir_all(&container_root);
                let _ = std::fs::remove_dir_all(&control_socket_dir);
                return Err(SandboxError::Backend(format!(
                    "write sandbox ssh plumbing: {e}"
                )));
            }
            crate::ssh_plumbing::log_derivation(sandbox_id, &spec.networking, &plumbing);
        }

        let now = OffsetDateTime::now_utc();

        // 4.4c-1: register the nonce in the pending-nonces table
        // BEFORE start_container, so a fast-handshaking entrypoint
        // doesn't race the insert. The entry is removed on a
        // successful handshake (and unconditionally cleared if the
        // sandbox terminates without a handshake).
        self.control
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce_bytes);

        // H.3: register pending credential resolutions BEFORE
        // start_container for the same race-avoidance reason.
        // `accept_control_handshake` will pop this entry, resolve
        // each via the broker, and ship the values in a
        // `CredentialEnv` frame. An empty `entries` is still
        // inserted so the handshake path can distinguish
        // "no credentials needed for this sandbox" from
        // "credentials never registered" (the latter is a daemon
        // bug). If `pending_creds` is empty we skip the insert; the
        // handshake handler treats a missing entry as no-op.
        if !pending_creds.is_empty() {
            self.control.pending_credentials.write().await.insert(
                sandbox_id,
                PendingCredentials {
                    owning_task,
                    entries: pending_creds,
                },
            );
        }

        // libcontainer create+start. The container ID is the
        // SandboxId UUID string; libcontainer uses it to namespace
        // its state under `container_root`.
        //
        // 4.4d: the SandboxRecord is inserted AFTER start_container
        // returns so its `backend_handle` can carry the init PID
        // (used by `reconcile_at_startup` to probe liveness on
        // daemon restart). Compensating cleanup on start failure is
        // simpler — no row to mark, just unwind filesystem state +
        // pending-nonce + pending-credentials.
        let init_pid = match self
            .start_container(sandbox_id, &bundle_path, &container_root)
            .await
        {
            Ok(pid) => pid,
            Err(err) => {
                let swap_written = oci
                    .linux()
                    .as_ref()
                    .and_then(|l| l.resources().as_ref())
                    .and_then(|r| r.memory().as_ref())
                    .is_some_and(|m| m.swap().is_some());
                let err = match err {
                    SandboxError::Backend(detail) => {
                        // The swap probe only matters where a ceiling was written.
                        let swap_note_fired =
                            swap_written && !super::host_has_cgroup_swap_accounting();
                        let note = super::presumed_swap_note(swap_note_fired, false);
                        // Row R6a (operator ruling 2026-10-15, option B): under
                        // the AppArmor userns restriction a libcontainer failure
                        // is most likely that restriction, and `internal` would
                        // reach the client as a bare "internal error". Refuse
                        // `unavailable` with the hedged cause and its fixes,
                        // logging the full libcontainer error. Where the swap
                        // presumption ALSO fired, both likely causes are named:
                        // neither is proof, so neither may hide the other.
                        if host_posture::relabel_as_apparmor(&facts) {
                            tracing::warn!(
                                sandbox_id = %sandbox_id,
                                error = %detail,
                                "container create failed under the AppArmor userns restriction"
                            );
                            SandboxError::TierUnavailable(format!(
                                "{}{note}",
                                host_posture::apparmor_likely_cause(
                                    true,
                                    Some(self.state_dir.join("apparmor/proxd"))
                                        .filter(|p| p.is_file())
                                        .as_deref(),
                                )
                            ))
                        } else {
                            SandboxError::Backend(format!("{detail}{note}"))
                        }
                    }
                    other => other,
                };
                let _ = std::fs::remove_dir_all(&bundle_path);
                let _ = std::fs::remove_dir_all(&container_root);
                let _ = std::fs::remove_dir_all(&control_socket_dir);
                self.forfeit_pending_handshake(sandbox_id).await;
                return Err(err);
            }
        };

        // Persist the SandboxRecord with `backend_handle` populated
        // so `reconcile_at_startup` can find this PID after a
        // daemon restart. If insert fails post-start, we have a
        // running container with no row — best-effort tear it down.
        let record = SandboxRecord {
            sandbox: Sandbox {
                recipe_content_hash: spec.recipe_content_hash.clone(),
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
            backend_handle: Some(init_pid.to_string()),
            effective_cpu_millicores: spec.limits.cpu_millicores,
            label: spec.label.clone(),
            network_policy_capability_id: egress_caps.network_policy,
            network_policy_blob: crate::codec::encode_network_policy_blob(&spec.networking),
        };
        if let Err(insert_err) = self.store.insert_sandbox(&record).await {
            // Best-effort: kill the just-started container before
            // returning the insert error.
            if let Ok(mut c) = Container::load(container_root.clone()) {
                let _ = c.kill(
                    libcontainer::signal::Signal::try_from("SIGKILL")
                        .expect("SIGKILL is a valid signal name"),
                    true,
                );
                let _ = c.delete(true);
            }
            let _ = std::fs::remove_dir_all(&bundle_path);
            let _ = std::fs::remove_dir_all(&container_root);
            let _ = std::fs::remove_dir_all(&control_socket_dir);
            self.forfeit_pending_handshake(sandbox_id).await;
            return Err(insert_err);
        }

        // libcontainer has copied the literal env entries into its
        // config.json on disk and into the container init's process
        // spec by this point. There are no credentials in that path
        // anymore (H.3 deferred credential resolution to
        // post-handshake delivery); `env_resolved` and the OCI Spec's
        // process.env are both credential-free, so the only cleanup
        // needed here is letting `env_resolved` drop at end of scope.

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
        let opened = Pid::from_raw(init_pid)
            .ok_or_else(|| SandboxError::Backend("init pid is zero".into()))
            .and_then(|pid| {
                #[cfg(any(test, feature = "test-seams"))]
                if self.fail_pidfd_open.load(Ordering::Acquire) {
                    return Err(SandboxError::Backend(format!(
                        "pidfd_open: {}",
                        rustix::io::Errno::NOSYS
                    )));
                }
                pidfd_open(pid, PidfdFlags::NONBLOCK)
                    .map_err(|e| SandboxError::Backend(format!("pidfd_open: {e}")))
            });
        let pidfd: OwnedFd = match opened {
            Ok(fd) => fd,
            Err(err) => {
                if self
                    .roll_back_unsupervised(sandbox_id, init_pid, Self::stop_container)
                    .await
                {
                    return Err(err);
                }
                // The caller never learns this id; say what may be left.
                return Err(SandboxError::Backend(format!(
                    "{err}; sandbox {sandbox_id} may still be running; its row stays active \
                     for proxd's next start to reconcile"
                )));
            }
        };
        // Cgroup fs path for the supervisor's `memory.events` OOM read.
        // Derived from `/proc/<init_pid>/cgroup` rather than assumed,
        // because the rootless (systemd) path is nested under
        // `user@<uid>.service` and is NOT `/proxenos/<id>`
        // (docs/future/0005). For a root daemon this resolves to the
        // familiar `/sys/fs/cgroup/proxenos/<id>`; the read happens now,
        // while the just-started init pid is guaranteed alive.
        let cgroup_path = cgroup_fs_path_for_pid(init_pid, sandbox_id);

        // Attribution + active-sandbox state.
        self.attribution.register_pid(init_pid, sandbox_id).await;
        // ADR 0007: spawn the per-sandbox control-channel accept loop
        // now that the init pid is registered (the handshake's peer-PID
        // attribution check consults it). The loop owns the listener and
        // returns once the entrypoint's handshake completes; `destroy()`
        // aborts it otherwise.
        let listener_task = tokio::spawn(run_uds_control_listener_loop(
            control_listener,
            Arc::clone(self),
            sandbox_id,
        ));
        // v1.0/phase-7: open the inference channel and spawn its accept
        // loop. The loop owns the handle — `destroy()` aborts the task,
        // dropping the handle, and the daemon-side server drains.
        let inference_task = match (inference_listener, self.inference.clone()) {
            (Some(listener), Some(sink)) => {
                let handle = sink.open(sandbox_id);
                Some(tokio::spawn(run_uds_inference_listener_loop(
                    listener, handle, sandbox_id,
                )))
            }
            _ => None,
        };
        // The sandbox row now exists, so every request can carry its audit FK.
        let agent_task = match (agent_listener, self.agent.as_ref(), agent_channel) {
            (Some(listener), Some(sink), Some(channel)) => {
                let handle = channel.open_on(
                    sink.as_ref(),
                    crate::agent::AgentScope {
                        sandbox: sandbox_id,
                        session: by_session,
                        capability: channel.capability,
                    },
                    // gortyn/6.2 (P6-9): the container tier's notice is a
                    // file in this sandbox's control directory, which the
                    // guest reads through the read-only bind and cannot
                    // write (the kickoff's Q4: no frame on this tier).
                    crate::agent::RefusalNotice::control_dir(control_socket_dir.clone()),
                );
                Some(tokio::spawn(crate::agent::run_uds_agent_listener_loop(
                    listener,
                    handle,
                    sandbox_id,
                    |stream| Box::new(stream),
                )))
            }
            _ => None,
        };
        let gate = Arc::new(ExitGate::default());
        let active = ActiveSandbox {
            bundle_path: bundle_path.clone(),
            container_root: container_root.clone(),
            init_pid,
            gate: gate.clone(),
            listener_task,
            inference_task,
            agent_task,
            control_socket_path: control_socket_path.clone(),
        };
        self.active.write().await.insert(sandbox_id, active);

        // Register the sandbox's egress policy with the proxy
        // (v1.0/3.4) so the proxy resolves it per connection.
        // Only `DnsAllowList` carries a policy. The `sandboxes` row
        // inserted above satisfies the `audit_entries.actor_sandbox` FK
        // that connection-time `network.*` audits depend on.
        //
        // v1.0/3.7: the authorizing capability is the `NetworkPolicy`
        // capability the create-time gate already validated against this
        // spec's requested policy (`egress_caps.network_policy`), NOT the
        // `SandboxLifecycle` `pass`. The proxy re-checks it as a
        // `NetworkPolicy` grant on every connection, so the allow path
        // now passes (the deny path was already live in 3.4/3.5). The
        // gate guarantees `Some` whenever `networking` is `DnsAllowList`,
        // so an absent cap here is a gate bug, not a runtime condition.
        //
        // future/0214: the container tier's egress refusal notice is a file
        // in this sandbox's control directory beside `agent-refusal`, which
        // the guest reads through the read-only bind and cannot write.
        if let (Some(egress), NetworkingMode::DnsAllowList(policy)) =
            (&self.egress, &spec.networking)
        {
            egress
                .register_sandbox_policy(
                    sandbox_id,
                    policy.clone(),
                    egress_caps,
                    owner,
                    by_session,
                    None,
                    crate::egress::EgressNotice::control_dir(control_socket_dir.clone()),
                )
                .await;
        }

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
            host: self.host_state(),
        });

        // 4.4d: drop the disk-resident credential copy. libcontainer
        // has loaded the spec into its internal state under
        // `container_root`; `Container::load` reads from there, NOT
        // the bundle, so `config.json` is no longer needed. Best-
        // effort — failure leaves a tmpfs-resident plaintext copy
        // until the supervisor or destroy() removes the bundle on
        // termination.
        let _ = std::fs::remove_file(bundle_path.join("config.json"));

        // sandbox.created audit. Mount records are backend truth
        // (byzantion/9.1): OCI binds realize Bind verbatim.
        let payload = SandboxCreatedPayload {
            recipe_content_hash: spec.recipe_content_hash.clone(),
            sandbox_id: sandbox_id.to_string(),
            kind: crate::codec::kind_str(SandboxKind::NativeLinux).to_string(),
            owner_user: owner.to_string(),
            owning_task: owning_task.map(|t| t.to_string()).unwrap_or_default(),
            authorizing_capability: pass.capability_id().to_string(),
            effective_cpu_millicores: spec.limits.cpu_millicores,
            label: spec.label.clone(),
            mounts: crate::codec::mount_records(&spec.mounts, "bind"),
        };
        let event =
            proxenos_audit::build_event(payload, Some(owner), Some(by_session), owning_task, None);
        if let Err(e) = self.audit.append(event).await {
            return Err(self
                .roll_back_failed_append(sandbox_id, e, Self::stop_container)
                .await);
        }

        Ok(record.sandbox)
    }

    /// future/0155: `create`'s rollback when its `sandbox.created` append
    /// fails, after the active entry and supervisor exist. The caller never
    /// learns this id, so a sandbox left running here is unlisted to it.
    /// First, before any stop: unregister the egress entry (a sandbox nobody
    /// holds must not keep its network) and forfeit the pending handshake,
    /// so no hello from here on completes and no `CredentialEnv` is sent
    /// (#773 review). A hello that took the nonce first keeps its channel,
    /// and is sent its `CredentialEnv` only if it took the credentials first.
    /// Then `destroy()`'s own gated close, as a [`CloseFor::CreateRollback`]:
    /// an Unaddressable or Unconfirmed stop claims nothing and leaves the
    /// sandbox ACTIVE with its entry for its supervisor and wall clock
    /// (owed/release-readiness/t11/07). No terminal event is appended: the
    /// store just refused one, and there is no `sandbox.created` for it to
    /// close. Returns the error `create` returns. `stop` is injectable as in
    /// [`Self::destroy_with_stop`]; production passes [`Self::stop_container`].
    async fn roll_back_failed_append<F, Fut>(
        &self,
        sandbox_id: SandboxId,
        audit_err: impl std::fmt::Display,
        stop: F,
    ) -> SandboxError
    where
        F: FnOnce(i32, PathBuf, SandboxId) -> Fut,
        Fut: std::future::Future<Output = StopEvidence>,
    {
        // Released here, ahead of the stop, on purpose: the close and its
        // teardown release both again on some exits, and both are idempotent.
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }
        self.forfeit_pending_handshake(sandbox_id).await;
        let Err(close) = self
            .close_with_stop(sandbox_id, CloseFor::CreateRollback, stop)
            .await
        else {
            return SandboxError::Backend(format!("audit append: {audit_err}"));
        };
        // Two shapes reach here: an Unconfirmed or Unaddressable stop
        // (nothing claimed: the sandbox stays ACTIVE with its entry, for its
        // supervisor, its wall clock and destroy) or a row write that failed
        // after the stop was observed (the sandbox is stopped; its row stays
        // ACTIVE until reconcile).
        tracing::warn!(
            sandbox_id = %sandbox_id,
            error = %close,
            "create: the sandbox.created append failed and the rollback did not close \
             the row; egress is unregistered (future/0155)"
        );
        // The caller never learns this id; say what may be left.
        if self.active.read().await.contains_key(&sandbox_id) {
            return SandboxError::Backend(format!(
                "audit append: {audit_err}; sandbox {sandbox_id} may still be running; its row \
                 stays active for its supervisor and wall clock"
            ));
        }
        SandboxError::Backend(format!("audit append: {audit_err}"))
    }

    /// owed/release-readiness/t11/03: `create`'s rollback once the
    /// container runs and its row is ACTIVE but nothing supervises it yet (a
    /// zero init pid or a failed `pidfd_open`). It closes the row ONLY on an
    /// observed death (`Killed { 9 }`); there is no `active` entry or
    /// supervisor yet, so nothing to gate against. Unconfirmed, Unaddressable
    /// and a non-positive pid (nothing to observe: `/proc/0` reads as dead)
    /// leave the row ACTIVE and every dir for the next start's reconcile. For
    /// a positive pid that reconcile retries the stop: it kills through the
    /// libcontainer state, or the identity-checked cgroup, when either is
    /// readable by then, and otherwise orphans the row and kills nothing. A
    /// row whose pid is 0 reads as `pid_dead` there and is only
    /// `delete(true)`d. `Orphaned` is destroy's verdict, the operator's
    /// handle; this path is nobody's request, so it follows the wall-clock arm
    /// and keeps the row. No audit: there is no `sandbox.created` for a
    /// terminal event to close (future/0155). Returns whether the row was
    /// closed. `stop` is injectable as in [`Self::destroy_with_stop`];
    /// production passes [`Self::stop_container`].
    async fn roll_back_unsupervised<F, Fut>(
        &self,
        sandbox_id: SandboxId,
        init_pid: i32,
        stop: F,
    ) -> bool
    where
        F: FnOnce(i32, PathBuf, SandboxId) -> Fut,
        Fut: std::future::Future<Output = StopEvidence>,
    {
        let dead = if init_pid <= 0 {
            tracing::warn!(
                sandbox_id = %sandbox_id,
                init_pid,
                "create: rollback has no init pid to stop or observe; the row stays ACTIVE \
                 for the next start's reconcile"
            );
            false
        } else {
            let evidence = stop(init_pid, self.container_root(sandbox_id), sandbox_id).await;
            match classify_destroy(init_pid, &evidence) {
                DestroyOutcome::Dead => true,
                DestroyOutcome::Unaddressable => {
                    // INFO: the stop's WARN is the one WARN this outcome
                    // carries, as in `close_with_stop`.
                    tracing::info!(
                        sandbox_id = %sandbox_id,
                        init_pid,
                        "create: rollback found nothing addressable; the row stays ACTIVE \
                         for the next start's reconcile"
                    );
                    false
                }
                DestroyOutcome::Unconfirmed { detail } => {
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        init_pid,
                        detail = %detail,
                        "create: rollback is unconfirmed; the row stays ACTIVE for the next \
                         start's reconcile"
                    );
                    false
                }
            }
        };
        // The listener drops on return, so no handshake can spend these.
        self.forfeit_pending_handshake(sandbox_id).await;
        if !dead {
            return false;
        }
        let _ = std::fs::remove_dir_all(self.bundle_path(sandbox_id));
        let _ = std::fs::remove_dir_all(self.container_root(sandbox_id));
        let _ = std::fs::remove_dir_all(self.sandbox_socket_dir.join(sandbox_id.to_string()));
        if let Err(e) = self
            .store
            .mark_sandbox_terminated(
                sandbox_id,
                OffsetDateTime::now_utc(),
                TerminationReason::Killed { signal: 9 },
            )
            .await
        {
            tracing::warn!(
                sandbox_id = %sandbox_id,
                error = %e,
                "create: rollback stopped the container but the row write failed; the row \
                 stays ACTIVE until the next start's reconcile"
            );
            return false;
        }
        true
    }

    /// Drop a sandbox's pending handshake nonce and credentials on a failed
    /// create: no hello from then on completes and no `CredentialEnv` is sent
    /// (#773 review). A hello that took the nonce first keeps its channel, and
    /// is sent its `CredentialEnv` only if it took the credentials first. The
    /// container tier holds only these two of the control host's pending maps.
    async fn forfeit_pending_handshake(&self, sandbox_id: SandboxId) {
        self.control
            .pending_nonces
            .write()
            .await
            .remove(&sandbox_id);
        self.control
            .pending_credentials
            .write()
            .await
            .remove(&sandbox_id);
    }

    /// Run the libcontainer create + start sequence. Returns the
    /// init process's PID. libcontainer's API is synchronous; we run
    /// it inside the create() async path directly because it doesn't
    /// block on I/O for long. Between the two, the init must be in the
    /// sandbox's own cgroup ([`check_init_cgroup`]).
    async fn start_container(
        &self,
        sandbox_id: SandboxId,
        bundle: &std::path::Path,
        container_root: &std::path::Path,
    ) -> Result<i32, SandboxError> {
        // Cgroup driver selection must match the cgroup path that
        // `oci_spec::build_linux` wrote, AND be persisted into the
        // container state so `Container::load` + delete/kill (here and
        // in `reconcile_at_startup`) pick the SAME manager that create
        // used. A root daemon uses the cgroupfs driver (absolute
        // `/proxenos/<id>` path); a rootless daemon uses the systemd
        // driver (`user.slice:proxenos:<id>` slice path) over the user
        // session bus — see docs/future/0005. The state field is just
        // `with_systemd(..)` (libcontainer additionally forces systemd
        // at create when a user namespace is configured, but the
        // persisted flag governs teardown, so it must be set
        // explicitly).
        let use_systemd = self.host_uid != 0;
        // libcontainer's root path is the PARENT of the per-container dir:
        // it writes state to `<root_path>/<sandbox_id>/state.json`, which is
        // the `container_root` the rest of the backend loads back. Passing
        // `container_root` itself would nest a second `<id>` and hide the
        // state from `Container::load`.
        let root_path = container_root
            .parent()
            .ok_or_else(|| SandboxError::Backend("container_root has no parent".into()))?;
        let mut container = ContainerBuilder::new(sandbox_id.to_string(), SyscallType::default())
            .with_root_path(root_path.to_path_buf())
            .map_err(|e| SandboxError::Backend(format!("libcontainer root: {e}")))?
            .as_init(bundle.to_path_buf())
            .with_systemd(use_systemd)
            .with_detach(true)
            .build()
            .map_err(|e| SandboxError::Backend(format!("libcontainer create: {e}")))?;
        let init_pid = container
            .pid()
            .ok_or_else(|| SandboxError::Backend("container has no init pid".into()))?
            .as_raw();

        // The init exists now and waits for `start`: none of the sandbox's
        // programs has run.
        let cgroup = super::cgroup_fs_path_for_pid(init_pid);
        #[cfg(any(test, feature = "test-seams"))]
        let cgroup = match self.init_cgroup_read.get() {
            Some(read) => read(init_pid),
            None => cgroup,
        };
        if let Err(refusal) = check_init_cgroup(cgroup.as_deref(), sandbox_id) {
            if discard_container(&mut container, init_pid, sandbox_id).await {
                return Err(refusal);
            }
            // The caller never learns this id; say what may be left.
            return Err(SandboxError::TierUnavailable(format!(
                "nothing shows that the container's process is in its own cgroup, and it \
                 was not seen to stop: process {init_pid} of sandbox {sandbox_id} may still \
                 exist, with none of its programs started"
            )));
        }

        let started = container
            .start()
            .map_err(|e| format!("libcontainer start: {e}"));
        if let Err(failure) = started {
            if discard_container(&mut container, init_pid, sandbox_id).await {
                return Err(SandboxError::Backend(failure));
            }
            return Err(SandboxError::Backend(format!(
                "{failure}; the container was not seen to stop: process {init_pid} of \
                 sandbox {sandbox_id} may still exist"
            )));
        }
        Ok(init_pid)
    }

    /// Run a command inside an existing sandbox (4.4c-1) — delegates
    /// to `ControlHost::exec_in` (byzantion/7.1), which owns the
    /// exec surface shared by the three platform backends.
    pub async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError> {
        self.exec_in_until(pass, sandbox_id, command, ExecStop::new())
            .await
    }

    /// [`Self::exec_in`] that also ends the exec when `stop` fires
    /// (`owed/release-readiness/t13/03`; `ControlHost::exec_in` has the rules).
    pub async fn exec_in_until(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
        stop: ExecStop,
    ) -> Result<ExecutionReport, SandboxError> {
        self.control.exec_in(pass, sandbox_id, command, stop).await
    }

    /// Start an interactive PTY exec (v1.0/8.1) — `exec_in`'s attach
    /// sibling; delegates to `ControlHost::attach_in`.
    pub async fn attach_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: AttachCommand,
    ) -> Result<AttachSession, SandboxError> {
        self.control.attach_in(pass, sandbox_id, command).await
    }

    /// Best-effort signal delivery to a sandbox's entrypoint
    /// (4.4c-1) — delegates to `ControlHost::signal`.
    pub async fn signal(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        signal: Signal,
    ) -> Result<(), SandboxError> {
        self.control.signal(pass, sandbox_id, signal).await
    }

    /// Destroy a native-Linux sandbox.
    ///
    /// Records a terminal row ONLY on an observation (future/0088); the
    /// three outcomes, classified by `classify_destroy`:
    ///
    /// - **Dead** — a kill was issued (libcontainer `kill(SIGKILL, all)`,
    ///   or the identity-checked `cgroup.kill`) and `wait_for_death`
    ///   observed the init dead or zombie within `DESTROY_KILL_BOUND` ⇒
    ///   `Killed { signal: 9 }`, host teardown, `sandbox.destroyed`, `Ok`.
    /// - **Unaddressable** — libcontainer state absent AND
    ///   `reconcile_kill_target` refuses the pid's cgroup, so nothing was
    ///   signalled ⇒ `Orphaned` (reconcile's `backend_unreachable`
    ///   meaning, the same identity check), one WARN, `Ok`.
    /// - **Unconfirmed** — a kill was issued but the init is still alive
    ///   at the bound ⇒ NOTHING is recorded: no ownership stored, no host
    ///   teardown, no libcontainer delete; the row stays ACTIVE and the
    ///   active entry, cgroup and state dir are retained, so a retry is
    ///   the ordinary call. Returns `Err(SandboxError::Backend)`. If the init
    ///   dies later, the supervisor audits the exit by the gate's rule
    ///   (`super::supervisor_terminal_event`): as the destroy whose kill was
    ///   delivered first, when the hint decides the reason
    ///   (owed/release-readiness/t11/06); a retry that observes the death
    ///   itself claims, and audits its own.
    ///
    /// A fourth `Err`: the close claimed the row and released everything but
    /// the terminal-row write failed — the row stays ACTIVE with no entry, a
    /// retried destroy reads "no entry" and returns `Ok(())` without closing
    /// it, and the next start's reconcile orphans it (future/0238).
    ///
    /// Coordinates with the supervisor via `gate.cleanup_in_progress`
    /// (held throughout) and claims `destroy_owns_cleanup` AFTER the
    /// observation, never before the kill.
    pub async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        self.destroy_with_stop(pass, sandbox_id, reason, Self::stop_container)
            .await
    }

    /// [`Self::destroy`] over an injectable stop: `stop` receives the
    /// entry's `(init_pid, container_root, sandbox_id)` and returns the
    /// [`StopEvidence`] the classifier reads. Production passes
    /// [`Self::stop_container`]; the hermetic tests pass a closure
    /// returning injected EVIDENCE (not a verdict), so `classify_destroy`
    /// and the flag-setting stay inside the tested wiring.
    async fn destroy_with_stop<F, Fut>(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
        stop: F,
    ) -> Result<(), SandboxError>
    where
        F: FnOnce(i32, PathBuf, SandboxId) -> Fut,
        Fut: std::future::Future<Output = StopEvidence>,
    {
        let record = DestroyRecord::new(&pass, reason);
        if !self
            .close_with_stop(sandbox_id, CloseFor::Destroy(record.clone()), stop)
            .await?
        {
            return Ok(());
        }

        // sandbox.destroyed audit.
        let owner = self
            .store
            .get_sandbox(sandbox_id)
            .await?
            .map(|r| r.sandbox.owner_user)
            .ok_or(SandboxError::NotFound)?;
        let payload =
            super::destroyed_payload(sandbox_id, &record.reason, &record.authorizing_capability);
        let event = proxenos_audit::build_event(payload, Some(owner), None, None, None);
        self.audit
            .append(event)
            .await
            .map_err(|e| SandboxError::Backend(format!("audit append: {e}")))?;

        Ok(())
    }

    /// The gated close [`Self::destroy_with_stop`] runs before its audit,
    /// shared with `create`'s rollback (future/0155): under the
    /// `ExitGate`, stop, OBSERVE, and only then claim the row, release the
    /// host-side state and write the terminal reason. `Ok(true)` = this call
    /// closed the row; `Ok(false)` = there was no entry (the supervisor or an
    /// earlier call closed it). `Err` is one of two shapes:
    /// - **Unconfirmed**, or **Unaddressable for a [`CloseFor::CreateRollback`]**
    ///   — nothing claimed or released, the row ACTIVE with its entry; for a
    ///   destroy, a retry is the ordinary call;
    /// - **claimed, released, row write failed** — the row stays ACTIVE with
    ///   NO entry, so a retry reads "no entry" and cannot close it; the next
    ///   start's reconcile does (future/0238).
    async fn close_with_stop<F, Fut>(
        &self,
        sandbox_id: SandboxId,
        closer: CloseFor,
        stop: F,
    ) -> Result<bool, SandboxError>
    where
        F: FnOnce(i32, PathBuf, SandboxId) -> Fut,
        Fut: std::future::Future<Output = StopEvidence>,
    {
        let gate = match self
            .active
            .read()
            .await
            .get(&sandbox_id)
            .map(|active| Arc::clone(&active.gate))
        {
            Some(gate) => gate,
            None => {
                // Already gone — supervisor task or a prior destroy()
                // call cleaned up. Idempotent per
                // `SandboxRegistry::destroy`'s contract. The egress
                // unregister lives HERE, not ahead of the entry lookup:
                // an Unconfirmed destroy must not strip a live sandbox's
                // policy, and `HostState::teardown` unregisters on the
                // Ok path (R17/R20).
                if let Some(egress) = &self.egress {
                    egress.unregister_sandbox_policy(sandbox_id).await;
                }
                return Ok(false);
            }
        };
        let _cleanup_guard = gate.cleanup_in_progress.lock().await;
        // Read what the stop needs WITHOUT claiming: the entry stays in
        // the map until there is something to record.
        let (init_pid, container_root) = {
            let active = self.active.read().await;
            let Some(current) = active.get(&sandbox_id) else {
                return Ok(false);
            };
            if !Arc::ptr_eq(&current.gate, &gate) {
                return Ok(false);
            }
            (current.init_pid, current.container_root.clone())
        };

        let evidence = stop(init_pid, container_root, sandbox_id).await;
        if matches!(evidence.kill, Some(Ok(()))) {
            // A hint, and a destroy's record, for the supervisor if it turns
            // out to be the observer (gate.rs); ownership is decided below.
            gate.mark_destroy_signalled(match &closer {
                CloseFor::Destroy(record) => Some(record.clone()),
                CloseFor::CreateRollback => None,
            });
        }
        let terminal = match classify_destroy(init_pid, &evidence) {
            DestroyOutcome::Dead => TerminationReason::Killed { signal: 9 },
            DestroyOutcome::Unaddressable if matches!(closer, CloseFor::Destroy(_)) => {
                // The wall-clock arm reads the same evidence and keeps the row
                // ACTIVE; a destroy is the operator's handle, and orphans it.
                // INFO: the stop's WARN is the one WARN this outcome carries.
                tracing::info!(
                    sandbox_id = %sandbox_id,
                    init_pid,
                    "destroy: nothing addressable; orphaning the row"
                );
                TerminationReason::Orphaned
            }
            DestroyOutcome::Unaddressable => {
                // owed/release-readiness/t11/07: a rollback is nobody's
                // request, so it reads nothing addressable as the wall-clock
                // arm does and claims nothing (ruling rr-t11-03-5). INFO: the
                // stop's WARN is the one WARN inside this close;
                // `roll_back_failed_append` adds its own on the `Err`.
                tracing::info!(
                    sandbox_id = %sandbox_id,
                    init_pid,
                    "create: rollback found nothing addressable; the sandbox stays ACTIVE with \
                     its entry"
                );
                return Err(SandboxError::Backend(format!(
                    "create rollback found nothing addressable for sandbox {sandbox_id}; no kill \
                     issued"
                )));
            }
            DestroyOutcome::Unconfirmed { detail } => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    init_pid,
                    detail = %detail,
                    "destroy: unconfirmed; the sandbox stays ACTIVE with its entry intact — \
                     retry destroy"
                );
                return Err(SandboxError::Backend(format!(
                    "destroy unconfirmed for sandbox {sandbox_id}: {detail}"
                )));
            }
        };

        // The observation is in hand: claim the row, then release the
        // host-side state. ONE shared teardown, run by this path and by
        // the supervisor's unobserved-exit path alike (R17/R20).
        gate.destroy_owns_cleanup.store(true, Ordering::Release);
        let active = self
            .host_state()
            .teardown(sandbox_id)
            .await
            .expect("active entry was rechecked while holding its cleanup gate");

        // The init is dead and the row is claimed: release the pid and the
        // on-disk state BEFORE the fallible row write, so a store fault there
        // leaves a stale ACTIVE row (reconcile orphans it at the next start),
        // never a pid still attributed to this sandbox. The accept tasks,
        // control-socket dir, three control-host maps and the egress
        // registration were released by `teardown` above.
        self.attribution.unregister_pid(active.init_pid).await;
        let _ = std::fs::remove_dir_all(&active.bundle_path);
        let _ = std::fs::remove_dir_all(&active.container_root);
        // An Unaddressable close stopped nothing: say what the row was
        // claimed on, never "stopped".
        let state = if terminal == TerminationReason::Orphaned {
            "orphaned (nothing addressable, no stop issued)"
        } else {
            "stopped"
        };
        let when = OffsetDateTime::now_utc();
        // The row is claimed and everything is released, so a retry finds no
        // entry and cannot close it (future/0238): say so rather than invite
        // one. The next start's reconcile orphans it.
        self.store
            .mark_sandbox_terminated(sandbox_id, when, terminal)
            .await
            .map_err(|e| super::row_write_failed(sandbox_id, state, e))?;
        Ok(true)
    }

    /// The production stop for [`Self::destroy_with_stop`]: SIGKILL the
    /// container and OBSERVE the init, returning the evidence rather
    /// than a verdict.
    ///
    /// `Container::load` FAILING IS NOT FATAL (R17): the wall-clock
    /// supervisor arm removes the libcontainer state dir before this
    /// path can run, and a crash mid-create leaves the same hole.
    /// Missing state changes only how the kill is addressed: the same
    /// identity-checked cgroup target startup reconcile uses, or — when
    /// that refuses — no kill at all (`KillTarget::Unprovable`).
    ///
    /// `Container::delete(true)` runs ONLY once the init is observed
    /// dead: on an Unconfirmed stop the state dir and the cgroup are
    /// precisely what the retry addresses.
    pub(super) async fn stop_container(
        init_pid: i32,
        container_root: PathBuf,
        sandbox_id: SandboxId,
    ) -> StopEvidence {
        match Container::load(container_root) {
            Ok(mut container) => {
                let kill = container
                    .kill(
                        libcontainer::signal::Signal::try_from("SIGKILL")
                            .expect("SIGKILL is a valid signal name"),
                        true,
                    )
                    .map_err(|e| e.to_string());
                let init_dead = wait_for_death(init_pid, DESTROY_KILL_BOUND)
                    .await
                    .map_err(|e| e.to_string());
                if init_dead == Ok(true) {
                    // delete(force=true) tears down cgroups + state
                    // regardless of container status — libcontainer's
                    // `force` arm. The init is dead, so a failure here
                    // is a leak of state, never of a process.
                    if let Err(e) = container.delete(true) {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            error = %e,
                            "destroy: libcontainer delete failed after the init died; \
                             state dir may leak (future/0086 shape)"
                        );
                    }
                }
                StopEvidence {
                    target: KillTarget::Container,
                    kill: Some(kill),
                    init_dead,
                }
            }
            Err(e) => match reconcile_kill_target(init_pid, sandbox_id) {
                None => {
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        init_pid,
                        error = %e,
                        "stop: libcontainer state absent and the pid's cgroup is not this \
                         sandbox's; NO kill issued (identity unprovable, PID may be recycled)"
                    );
                    StopEvidence {
                        target: KillTarget::Unprovable,
                        kill: None,
                        init_dead: Ok(false),
                    }
                }
                Some(cgroup_kill) => {
                    let kill = std::fs::write(&cgroup_kill, "1").map_err(|e| e.to_string());
                    let init_dead = wait_for_death(init_pid, DESTROY_KILL_BOUND)
                        .await
                        .map_err(|e| e.to_string());
                    StopEvidence {
                        target: KillTarget::CgroupKill,
                        kill: Some(kill),
                        init_dead,
                    }
                }
            },
        }
    }

    /// Walk the `sandboxes` table for native-Linux rows where
    /// `terminated_at IS NULL` and orphan every survivor (4.7
    /// "orphan-all" policy). A daemon restart leaves any surviving
    /// container with a dead control channel, no supervisor task,
    /// and no wall-clock enforcement — and v1 has no control-channel
    /// re-attach, so a survivor is unmanageable and is torn down
    /// rather than kept. This is symmetric with the macOS AVF
    /// backend, which orphans all survivors (VMs don't outlive the
    /// daemon).
    ///
    /// Per row, the audit reason records what was found:
    /// - init PID dead (`/proc/<pid>` absent) → `"pid_dead"`.
    /// - init PID alive and libcontainer state loads → cgroup-scoped
    ///   SIGKILL (`Container::kill(.., all = true)`) + `delete` →
    ///   `"daemon_restart"`.
    /// - init PID alive but libcontainer state is unreadable/absent
    ///   (crash mid-create, or a recycled PID that is not our
    ///   container) → best-effort cgroup-scoped kill via the
    ///   cgroup's `cgroup.kill`, **only when that cgroup is
    ///   identity-checked as ours** (`reconcile_kill_target` — plain
    ///   text; the helper is module-private) →
    ///   `"backend_unreachable"` either way.
    ///
    /// Kills are ALWAYS cgroup-scoped, never a raw `kill(pid)`, AND
    /// the cgroup is proved to be this sandbox's before it is written
    /// — being cgroup-scoped is not sufficient on its own, since the
    /// cgroup of a recycled PID is an unrelated process's. So a
    /// recycled PID now owned by an unrelated process can never be
    /// signalled. Every row is marked `TerminationReason::Orphaned`
    /// regardless of reason; the three strings above are
    /// `SandboxOrphanReconciledPayload.reason` audit values, not
    /// termination reasons.
    ///
    /// Daemon's main.rs calls this immediately after store + audit
    /// open and BEFORE the IPC listener binds, so any survivors are
    /// reaped before the daemon accepts new work.
    pub async fn reconcile_at_startup(&self) -> Result<ReconcileReport, SandboxError> {
        // ADR 0007: a daemon restart forfeits all per-sandbox control
        // listeners; their sockets are stale (no survivor's listener
        // task outlives the daemon). Wipe the directory — the create
        // path recreates it per sandbox.
        let _ = std::fs::remove_dir_all(&self.sandbox_socket_dir);
        let active = self.store.list_active_native().await?;
        let mut report = ReconcileReport {
            probed: active.len(),
            orphaned_terminated: 0,
        };
        for record in active {
            let sandbox_id = record.sandbox.id;
            let owner = record.sandbox.owner_user;
            let container_root = self.container_root(sandbox_id);

            let parsed_pid: Option<i32> = match &record.backend_handle {
                Some(s) => match s.parse::<i32>() {
                    Ok(pid) => Some(pid),
                    Err(_) => {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            backend_handle = %s,
                            "reconcile: backend_handle is not a parseable PID; treating as dead orphan"
                        );
                        None
                    }
                },
                None => {
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        "reconcile: backend_handle is None (row predates 4.4d, or daemon crashed mid-create); treating as dead orphan"
                    );
                    None
                }
            };
            let pid_alive = parsed_pid
                .map(|pid| PathBuf::from(format!("/proc/{pid}")).exists())
                .unwrap_or(false);

            // Load libcontainer state once and classify. The match
            // consumes `loaded` exactly once. Kills are cgroup-scoped
            // (`all = true`, or a write to the cgroup's `cgroup.kill`)
            // so a recycled PID outside our cgroup is never signalled.
            let loaded = Container::load(container_root.clone());
            let reason = match (pid_alive, loaded) {
                (false, Ok(mut c)) => {
                    let _ = c.delete(true);
                    "pid_dead"
                }
                (false, Err(_)) => "pid_dead",
                (true, Ok(mut c)) => {
                    let _ = c.kill(
                        libcontainer::signal::Signal::try_from("SIGKILL")
                            .expect("SIGKILL is a valid signal name"),
                        true,
                    );
                    let _ = c.delete(true);
                    "daemon_restart"
                }
                (true, Err(_)) => {
                    // pid_alive is true here, so `parsed_pid` is Some —
                    // but this is exactly the arm reached when the PID
                    // has been RECYCLED (alive, yet no libcontainer
                    // state backs it), so the cgroup derived from
                    // `/proc/<pid>/cgroup` may belong to an unrelated
                    // process. `reconcile_kill_target` refuses any
                    // cgroup that is not identifiably ours; when it
                    // refuses we orphan the row without killing
                    // anything. Reason is unchanged either way — the
                    // row is unmanageable regardless.
                    if let Some(pid) = parsed_pid {
                        match reconcile_kill_target(pid, sandbox_id) {
                            Some(cgroup_kill) => {
                                let _ = std::fs::write(&cgroup_kill, "1");
                            }
                            None => tracing::warn!(
                                sandbox_id = %sandbox_id,
                                pid,
                                "reconcile: pid is alive but its cgroup is not this sandbox's; \
                                 orphaning without a kill (PID recycled)"
                            ),
                        }
                    }
                    "backend_unreachable"
                }
            };

            // Common teardown: remove state + bundle dirs, mark
            // Orphaned, emit sandbox.orphan_reconciled.
            let _ = std::fs::remove_dir_all(&container_root);
            let bundle = self.bundle_path(sandbox_id);
            let _ = std::fs::remove_file(bundle.join("config.json"));
            let _ = std::fs::remove_dir_all(&bundle);

            let when = OffsetDateTime::now_utc();
            let _ = self
                .store
                .mark_sandbox_terminated(sandbox_id, when, TerminationReason::Orphaned)
                .await;
            let payload = proxenos_proto::audit::SandboxOrphanReconciledPayload {
                sandbox_id: sandbox_id.to_string(),
                reason: reason.to_string(),
            };
            let event =
                proxenos_audit::build_event(payload, Some(owner), None, None, Some(sandbox_id));
            self.audit.append_or_log(event).await;
            report.orphaned_terminated += 1;
        }
        Ok(report)
    }
}

impl super::NativeSandboxBackend for NativeLinuxBackend {
    fn name(&self) -> &'static str {
        "native_linux"
    }

    async fn teardown_snapshot(&self, sandbox_id: SandboxId) -> super::TeardownSnapshot {
        super::TeardownSnapshot {
            active_entry: self.active.read().await.contains_key(&sandbox_id),
            live_control_channel: self.control.has_live_control_channel(sandbox_id).await,
            pending_nonce: self
                .control
                .pending_nonces
                .read()
                .await
                .contains_key(&sandbox_id),
            pending_credentials: self
                .control
                .pending_credentials
                .read()
                .await
                .contains_key(&sandbox_id),
            pending_client_files: self
                .control
                .pending_client_files
                .read()
                .await
                .contains_key(&sandbox_id),
            pending_notices: self
                .control
                .pending_notices
                .read()
                .await
                .contains_key(&sandbox_id),
            pending_egress_notices: self
                .control
                .pending_egress_notices
                .read()
                .await
                .contains_key(&sandbox_id),
            egress_policy: match &self.egress {
                Some(egress) => Some(egress.is_registered(sandbox_id).await),
                None => None,
            },
        }
    }
}

#[async_trait]
impl SandboxSupervisor for NativeLinuxBackend {
    async fn accept_control_handshake(
        &self,
        conn: Connection,
        hello: SandboxControlHello,
    ) -> Result<(), SandboxError> {
        self.control
            .accept_control_handshake(self, conn, hello)
            .await
    }
}

/// The Linux peer hook: SO_PEERCRED PID → the shared `Attribution`
/// map, populated by `create()` (`register_pid` after libcontainer
/// start).
#[async_trait]
impl PeerAttribution for NativeLinuxBackend {
    fn peer_kind(&self) -> &'static str {
        "pid"
    }

    async fn attribute(&self, peer: &PeerInfo) -> Option<SandboxId> {
        match peer.pid {
            Some(pid) => self.attribution.lookup_pid(pid).await,
            None => None,
        }
    }
}

/// Bind a per-sandbox control-channel UDS at `socket_path` (creating
/// `dir` first), clearing any stale socket and chmodding to 0600 — only
/// the daemon UID, which the container's uid-0 maps to, may connect
/// (ADR 0007).
fn bind_control_socket(dir: &Path, socket_path: &Path) -> Result<UnixListener, SandboxError> {
    std::fs::create_dir_all(dir)
        .map_err(|e| SandboxError::Backend(format!("create sandbox-sockets dir: {e}")))?;
    let _ = std::fs::remove_file(socket_path);
    let listener = UnixListener::bind(socket_path)
        .map_err(|e| SandboxError::Backend(format!("bind control socket: {e}")))?;
    std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| SandboxError::Backend(format!("chmod control socket: {e}")))?;
    Ok(listener)
}

/// Per-sandbox control-channel UDS accept loop (ADR 0007) — the Linux
/// analogue of the macOS per-VM `run_vsock_listener_loop`. The socket is
/// bind-mounted into exactly one sandbox, so every dial-in is from that
/// sandbox. Each first frame MUST be a `SandboxControlHello`; anything
/// else (notably an `OpenSession`) is rejected. The loop keeps accepting
/// until one connection completes the handshake, then returns — v1 has
/// no control-channel re-attach, so no further connection is expected.
/// `destroy()` aborts the task if it is still running.
async fn run_uds_control_listener_loop(
    listener: UnixListener,
    backend: Arc<NativeLinuxBackend>,
    sandbox_id: SandboxId,
) {
    // gortyn/3.2 re-review: the shared IPC accept support — a spare
    // descriptor, transient-fault classification, exhaustion backoff — so a
    // host-wide EMFILE does not end this sandbox's only control door before
    // its entrypoint has said hello (the agent loop's fix, applied to the
    // two loops beside it). Only a fault retrying cannot repair returns.
    let accepting = proxenos_ipc::UnixAcceptSupport::new();
    loop {
        let (stream, _addr) = match accepting.accept(&listener).await {
            Ok(x) => x,
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "per-sandbox control listener closed on a fatal accept fault"
                );
                return;
            }
        };
        let conn = match Connection::from_uds_server(stream) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "per-sandbox control: failed to wrap accepted stream"
                );
                continue;
            }
        };
        match handshake_one_uds(&backend, sandbox_id, conn).await {
            Ok(()) => return,
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "per-sandbox control handshake attempt rejected; awaiting entrypoint"
                );
            }
        }
    }
}

/// Per-sandbox inference-channel accept loop (v1.0/phase-7). Each
/// accepted connection on the sandbox's dedicated `inference.sock` is
/// one HTTP connection the in-guest inference pump opened on behalf of a
/// harness; it is pushed through the sandbox's `InferenceChannelHandle`
/// — the daemon's endpoint serves it with structural `sandbox:<id>`
/// attribution. **No handshake and no peer-credential lookup**: unlike
/// the shared egress socket, this UDS is per-sandbox by construction, so
/// the listener itself is the identity (the AVF per-VM-listener
/// reasoning, on UDS).
///
/// The loop owns the handle; `destroy()` aborts the task, dropping the
/// handle, and the daemon-side server for this sandbox drains. Push
/// failures mean the daemon side is gone (shutdown) — the stream is
/// dropped and the guest sees a closed connection.
async fn run_uds_inference_listener_loop(
    listener: UnixListener,
    handle: crate::inference::InferenceChannelHandle,
    sandbox_id: SandboxId,
) {
    // gortyn/3.2 re-review: transient accept faults recover here too (the
    // control loop's comment); a fatal one closes the channel.
    let accepting = proxenos_ipc::UnixAcceptSupport::new();
    loop {
        let (stream, _addr) = match accepting.accept(&listener).await {
            Ok(x) => x,
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "per-sandbox inference listener closed on a fatal accept fault"
                );
                return;
            }
        };
        if !handle.push(Box::new(stream)) {
            tracing::debug!(
                sandbox_id = %sandbox_id,
                "inference channel server gone; dropping connection"
            );
        }
    }
}

/// Read the first frame off `conn`, require a `SandboxControlHello`
/// bound to THIS listener's `sandbox_id` (the shared
/// [`read_bound_control_hello`] middle), and hand the connection to
/// `accept_control_handshake` (which re-checks the nonce + peer-PID
/// and installs the `LiveControlChannel`).
async fn handshake_one_uds(
    backend: &Arc<NativeLinuxBackend>,
    sandbox_id: SandboxId,
    mut conn: Connection,
) -> Result<(), SandboxError> {
    let hello = read_bound_control_hello(&mut conn, sandbox_id, "this listener").await?;
    backend.accept_control_handshake(conn, hello).await
}

/// Resolve a live process's cgroup-v2 filesystem path — the shared
/// `/proc/<pid>/cgroup` parse (`super::cgroup_fs_path_for_pid`,
/// byzantion/8.4) plus this backend's root-cgroupfs fallback.
///
/// For a root daemon this resolves to `/sys/fs/cgroup/proxenos/<id>`;
/// for a rootless daemon it resolves to the systemd scope nested under
/// `user@<uid>.service` (which is NOT `/proxenos/<id>`) — see
/// [`oci_spec::build_linux`] and docs/future/0005. Falls back to the
/// root cgroupfs convention if `/proc/<pid>/cgroup` is unreadable or
/// malformed (e.g. the pid already exited), keeping the OOM read
/// defensive rather than fallible.
fn cgroup_fs_path_for_pid(init_pid: i32, sandbox_id: SandboxId) -> PathBuf {
    super::cgroup_fs_path_for_pid(init_pid)
        .unwrap_or_else(|| PathBuf::from(format!("/sys/fs/cgroup/proxenos/{sandbox_id}")))
}

/// True iff `cgroup_path` is a cgroup THIS daemon created for
/// `sandbox_id`. Both shapes [`oci_spec::build_linux`] can produce
/// name the sandbox id in a path component:
///
/// - **root** (`cgroupfs` driver): `/sys/fs/cgroup/proxenos/<id>` —
///   component `<id>`.
/// - **rootless** (`systemd` driver, `user.slice:proxenos:<id>`): a
///   transient scope nested under `user@<uid>.service` whose unit name
///   is `proxenos-<id>.scope` — component `proxenos-<id>.scope`.
///
/// A sandbox id is a v4 UUID, so an equal path component is an exact
/// identity match, not a heuristic. Scanning every component (rather
/// than only the leaf) keeps the check correct if the workload nests
/// its own cgroups below ours.
fn cgroup_belongs_to_sandbox(cgroup_path: &Path, sandbox_id: SandboxId) -> bool {
    let id = sandbox_id.to_string();
    let scope = format!("proxenos-{id}.scope");
    cgroup_path.components().any(|c| {
        let component = c.as_os_str();
        component == std::ffi::OsStr::new(&id) || component == std::ffi::OsStr::new(&scope)
    })
}

/// Whether a container may start, from the cgroup its init was read in
/// (`None`: the read failed). The limits are written to the sandbox's own
/// cgroup, so they hold only for a process in it. libcgroups 0.7.0's cgroupfs
/// driver goes on when the kernel refuses to move the init there and proxd is
/// uid 0 inside a user namespace; 0.6.0 failed the create.
fn check_init_cgroup(cgroup: Option<&Path>, sandbox_id: SandboxId) -> Result<(), SandboxError> {
    match cgroup {
        Some(path) if cgroup_belongs_to_sandbox(path, sandbox_id) => Ok(()),
        Some(_) => Err(SandboxError::TierUnavailable(
            "the container's process is not in its own cgroup, so its memory, CPU and task \
             limits would not hold; it was stopped before any of its programs ran. If proxd \
             runs as root inside a container, run it as a normal user on the host instead."
                .into(),
        )),
        None => Err(SandboxError::TierUnavailable(
            "the cgroup of the container's process could not be read, so nothing shows that \
             its memory, CPU and task limits hold; it was stopped before any of its programs \
             ran"
            .into(),
        )),
    }
}

/// Kill the init of a container that create does not keep, and remove its cgroup
/// and state: one that was refused before its start, or whose start failed. A
/// start can fail after the sandbox's program runs, and no row names the
/// container yet, so nothing else would stop it. Returns whether the init is
/// gone ([`init_is_gone`]).
///
/// The kill goes straight to the pid libcontainer has just returned. That is
/// safe here: the init is proxd's own child (libcontainer clones it with
/// `CLONE_PARENT`, `container_clone_sibling`) and nothing in proxd waits for it,
/// so its pid cannot be reused. A pidfd opened from that pid would prove no
/// more, and needs a descriptor. The init is PID 1 of its own pid namespace, so
/// nothing in the container outlives it.
///
/// A kill through the sandbox's cgroup could fail in both cases. A refused init
/// may not be in that cgroup, and a start can fail because proxd is out of file
/// descriptors, while that kill has to open a file.
///
/// `Container::kill` would not do: its `all` form reads the pids from the
/// sandbox's cgroup, where this init may not be, and both forms first open
/// `/proc/<pid>` and read every error as "stopped". A proxd that is out of file
/// descriptors lands here, because the cgroup read or the start failed, and would
/// then send no signal at all. For the same reason a failed look at the init is
/// repeated within the bound. The delete comes last, since it reads `/proc` too.
async fn discard_container(
    container: &mut Container,
    init_pid: i32,
    sandbox_id: SandboxId,
) -> bool {
    let kill = Pid::from_raw(init_pid)
        .ok_or(rustix::io::Errno::INVAL)
        .and_then(|pid| kill_process(pid, rustix::process::Signal::KILL));
    let deadline = tokio::time::Instant::now() + DESTROY_KILL_BOUND;
    let init_dead = loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        match wait_for_death(init_pid, left).await {
            Err(_) if !left.is_zero() => tokio::time::sleep(Duration::from_millis(50)).await,
            seen => break seen.map_err(|e| e.to_string()),
        }
    };
    let gone = init_is_gone(kill, &init_dead);
    if !gone {
        tracing::warn!(
            sandbox_id = %sandbox_id,
            init_pid,
            ?kill,
            ?init_dead,
            "create: the init of a discarded container was not seen to die; it may still exist"
        );
    }
    if let Err(e) = container.delete(true) {
        tracing::warn!(
            sandbox_id = %sandbox_id,
            error = %e,
            "create: libcontainer delete failed for a discarded container; its cgroup may leak"
        );
    }
    gone
}

/// Whether a killed init is gone: its death was seen, or the kernel knew no such
/// process. A kill that was only sent is no proof: a program that waits on a
/// failing disk can outlive it.
fn init_is_gone(kill: rustix::io::Result<()>, init_dead: &Result<bool, String>) -> bool {
    *init_dead == Ok(true) || kill == Err(rustix::io::Errno::SRCH)
}

/// The `cgroup.kill` path reconcile may write for a *live but
/// unbacked* `backend_handle` PID, or `None` when no kill is
/// permitted.
///
/// `reconcile_at_startup`'s `(pid_alive, Container::load == Err)` arm
/// is reached precisely when the stored PID may have been RECYCLED —
/// alive, but with no libcontainer state to corroborate that it is
/// ours. Deriving the cgroup from `/proc/<pid>/cgroup` and writing its
/// `cgroup.kill` therefore SIGKILLs whatever unrelated cgroup that PID
/// now lives in (a service unit, a login session, or the daemon's own
/// subtree). So the derived path is admitted only when
/// [`cgroup_belongs_to_sandbox`] confirms it names `sandbox_id`; the
/// id-scoped `/sys/fs/cgroup/proxenos/<id>` fallback is ours by
/// construction and always admitted.
fn reconcile_kill_target(pid: i32, sandbox_id: SandboxId) -> Option<PathBuf> {
    let cgroup = cgroup_fs_path_for_pid(pid, sandbox_id);
    cgroup_belongs_to_sandbox(&cgroup, sandbox_id).then(|| cgroup.join("cgroup.kill"))
}

/// Which kill `destroy()` could address (future/0088). `destroy()` and
/// `reconcile_at_startup` share ONE addressing rule
/// (`reconcile_kill_target`): the identity-checked `cgroup.kill` is
/// reached only when `Container::load` fails, and a refused target means
/// no kill at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KillTarget {
    /// libcontainer state loaded: `Container::kill(SIGKILL, all)`.
    Container,
    /// State absent, but the pid's cgroup is provably this sandbox's:
    /// its `cgroup.kill`.
    CgroupKill,
    /// State absent and the cgroup is not ours (or absent): nothing was
    /// signalled — the PID may be recycled.
    Unprovable,
}

/// What a stop OBSERVED — the classifier's only input besides the pid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StopEvidence {
    pub(super) target: KillTarget,
    /// The kill call's result, `None` when no kill was issued. Shapes the
    /// Unconfirmed message only: the observation dominates it.
    pub(super) kill: Option<Result<(), String>>,
    /// `wait_for_death(init_pid, DESTROY_KILL_BOUND)` — the init was
    /// dead (or a zombie) within the bound, still alive, or unreadable.
    pub(super) init_dead: Result<bool, String>,
}

/// Who runs [`NativeLinuxBackend::close_with_stop`]. Only a destroy, the
/// operator's handle, closes an Unaddressable sandbox `Orphaned`; `create`'s
/// future/0155 rollback is nobody's request and keeps the row ACTIVE with its
/// entry, as the wall-clock arm does (owed/release-readiness/t11/07, ruling
/// rr-t11-03-5).
#[derive(Debug)]
enum CloseFor {
    /// With what its `sandbox.destroyed` carries, for a supervisor that
    /// observes the exit after this close gave up.
    Destroy(DestroyRecord),
    CreateRollback,
}

/// The lifecycle ruling (future/0088, D2): what `destroy()` may record.
#[derive(Debug, Clone, PartialEq, Eq)]
enum DestroyOutcome {
    /// The init was observed dead ⇒ `Killed { signal: 9 }`.
    Dead,
    /// Nothing could be signalled ⇒ `Orphaned` (reconcile's meaning).
    Unaddressable,
    /// A kill was issued and the init is still alive ⇒ record nothing,
    /// return `Err`, keep the entry for the retry.
    Unconfirmed { detail: String },
}

/// Pure classification of a stop (future/0088). The observation
/// dominates the kill result: a `kill: Err` with a dead init is Dead
/// (the realistic `Err` is libcontainer's ENOENT on an already-gone
/// cgroup, and returning `Err` for a corpse makes the operator retry a
/// dead sandbox), and a `kill: Ok` with a live init is Unconfirmed.
fn classify_destroy(init_pid: i32, evidence: &StopEvidence) -> DestroyOutcome {
    if evidence.target == KillTarget::Unprovable {
        return DestroyOutcome::Unaddressable;
    }
    if evidence.init_dead == Ok(true) {
        return DestroyOutcome::Dead;
    }
    if let Err(error) = &evidence.init_dead {
        return DestroyOutcome::Unconfirmed {
            detail: format!("could not observe init {init_pid}: {error}"),
        };
    }
    let bound = DESTROY_KILL_BOUND.as_secs();
    let detail = match &evidence.kill {
        Some(Err(e)) => {
            format!("kill failed ({e}); init {init_pid} still alive after {bound}s")
        }
        _ => format!("SIGKILL issued; init {init_pid} still alive after {bound}s"),
    };
    DestroyOutcome::Unconfirmed { detail }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ResourceLimits, WasiFeatures};
    use proxenos_capabilities::CredentialOperation;
    use proxenos_proto::ipc;
    use proxenos_types::CapabilityId;
    use proxenos_types::HandleId;

    fn a_handle_id() -> HandleId {
        "11111111-1111-1111-1111-111111111111".parse().unwrap()
    }

    /// proxd loads the containers an older proxd left behind. The two files are
    /// as libcontainer 0.6.0 wrote them for a live container sandbox, unedited.
    /// The pid in them is another machine's: load it, never kill or delete it.
    #[test]
    fn state_written_by_libcontainer_0_6_0_still_loads() {
        let root = tempfile::TempDir::new().expect("tempdir");
        for (name, bytes) in [
            (
                "state.json",
                include_str!("../../tests/fixtures/libcontainer-0.6.0/state.json"),
            ),
            (
                "youki_config.json",
                include_str!("../../tests/fixtures/libcontainer-0.6.0/youki_config.json"),
            ),
        ] {
            std::fs::write(root.path().join(name), bytes).expect("write the fixture");
        }

        let container = Container::load(root.path().to_path_buf()).expect("load state.json");
        let id = "d14fffaf-8cc7-4fcb-906b-1fcc18e97390";
        assert_eq!(container.id(), id);
        assert_eq!(container.pid().map(|pid| pid.as_raw()), Some(3_657_835));
        assert!(container.systemd(), "the systemd cgroup driver is kept");
        // kill(all) and delete find the cgroup through this file.
        let config = container.spec().expect("load youki_config.json");
        assert_eq!(
            config.cgroup_path,
            std::path::PathBuf::from(format!("user.slice:proxenos:{id}"))
        );
    }

    #[test]
    fn a_bind_source_is_a_folder_or_a_regular_file() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::TempDir::new().expect("tempdir");
        let at = |name: &str| dir.path().join(name);
        std::fs::create_dir(at("folder")).expect("folder");
        std::fs::write(at("file"), b"x").expect("file");
        let _listener = std::os::unix::net::UnixListener::bind(at("socket")).expect("socket");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            at("pipe"),
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::from_raw_mode(0o600),
            0,
        )
        .expect("pipe");
        for target in ["folder", "file", "socket"] {
            symlink(at(target), at(&format!("link-to-{target}"))).expect("link");
        }
        let closed = at("closed");
        std::fs::create_dir(&closed).expect("closed folder");
        let _hidden =
            std::os::unix::net::UnixListener::bind(closed.join("socket")).expect("hidden socket");
        let set_mode = |mode| {
            std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(mode)).expect("mode")
        };

        const SPECIAL: &str = "is neither a folder nor a regular file";
        const UNCHECKED: &str = "cannot be checked";
        // Root can look into a folder of mode 0000, and sees the socket.
        let behind_closed = if rustix::process::geteuid().is_root() {
            SPECIAL
        } else {
            UNCHECKED
        };
        let rows = [
            (at("folder"), None),
            (at("file"), None),
            (at("link-to-folder"), None),
            (at("link-to-file"), None),
            (at("socket"), Some(SPECIAL)),
            (at("link-to-socket"), Some(SPECIAL)),
            (at("pipe"), Some(SPECIAL)),
            (PathBuf::from("/dev/null"), Some(SPECIAL)),
            (at("missing"), Some(UNCHECKED)),
            (closed.join("socket"), Some(behind_closed)),
        ];
        set_mode(0o000);
        let verdicts = rows.map(|(host, refused)| {
            let verdict = [true, false].map(|readonly| {
                refuse_special_bind_sources(&[Mount::Bind {
                    host: host.clone(),
                    guest: PathBuf::from("/mnt"),
                    readonly,
                }])
            });
            (host, refused, verdict)
        });
        // Before any assertion, so the temp folder can be removed.
        set_mode(0o700);

        for (host, refused, both) in verdicts {
            for verdict in both {
                match (verdict, refused) {
                    (Ok(()), None) => {}
                    (Ok(()), Some(_)) => panic!("{host:?} must be refused"),
                    (Err(SandboxError::InvalidSpec(why)), Some(reason)) => {
                        assert!(why.contains(reason), "{host:?}: {why}");
                    }
                    (Err(other), _) => panic!("{host:?}: {other}"),
                }
            }
        }
    }

    /// A rootless host where every create prerequisite holds (row R2).
    fn capable_host() -> HostFacts {
        HostFacts {
            root: false,
            landlock: host_posture::LandlockLevel::Full,
            cgroup_v2: true,
            userns_clone_disabled: false,
            apparmor_restricts_userns: false,
            apparmor_label: host_posture::AppArmorLabel::Unconfined,
            session_bus: true,
            busctl: true,
            max_user_namespaces_zero: false,
            systemd_booted: true,
            root_in_user_namespace: false,
            pidfd: true,
        }
    }

    /// ADR 0008 decision 3: each refusal row refuses `TierUnavailable` with
    /// its fix, BEFORE anything is allocated (no bundle, no control socket
    /// directory).
    #[tokio::test]
    async fn a_degraded_host_refuses_create_typed_before_allocating() {
        let rows: [(&str, HostFacts, &str); 9] = [
            (
                "R4 no Landlock",
                HostFacts {
                    landlock: host_posture::LandlockLevel::Unavailable,
                    ..capable_host()
                },
                "Landlock cannot be armed",
            ),
            (
                "R5 no session bus",
                HostFacts {
                    session_bus: false,
                    ..capable_host()
                },
                "no user session bus",
            ),
            (
                "R5 no busctl",
                HostFacts {
                    busctl: false,
                    ..capable_host()
                },
                "`busctl` is not on proxd's PATH",
            ),
            (
                "R6 userns disabled",
                HostFacts {
                    userns_clone_disabled: true,
                    ..capable_host()
                },
                "kernel.unprivileged_userns_clone=0",
            ),
            (
                "R7 cgroup v1, rootless",
                HostFacts {
                    cgroup_v2: false,
                    ..capable_host()
                },
                "cgroup v2",
            ),
            (
                "max_user_namespaces=0",
                HostFacts {
                    max_user_namespaces_zero: true,
                    ..capable_host()
                },
                "user.max_user_namespaces=0",
            ),
            (
                "systemd not booted",
                HostFacts {
                    systemd_booted: false,
                    ..capable_host()
                },
                "systemd is not",
            ),
            (
                "no pidfd",
                HostFacts {
                    pidfd: false,
                    ..capable_host()
                },
                "proxd cannot open a pidfd",
            ),
            (
                "cgroup v1, root",
                HostFacts {
                    root: true,
                    cgroup_v2: false,
                    ..capable_host()
                },
                "cgroup v2",
            ),
        ];
        for (name, facts, needle) in rows {
            let (mut backend, tmp, _store, pass, user, session, _cap) = teardown_fixture().await;
            Arc::get_mut(&mut backend).expect("sole owner").pinned_facts = Some(facts);
            let err = backend
                .create(
                    pass,
                    gate_spec(vec![]),
                    user,
                    None,
                    session,
                    crate::EgressCapabilities::default(),
                )
                .await
                .expect_err("a degraded host must refuse");
            match &err {
                SandboxError::TierUnavailable(m) => {
                    assert!(m.contains(needle), "{name}: {m}");
                    assert!(
                        m.contains("Fix: "),
                        "{name}: the refusal names the fix: {m}"
                    );
                }
                other => panic!("{name}: expected TierUnavailable, got {other:?}"),
            }
            assert!(
                !tmp.path().join("sandboxes").exists(),
                "{name}: no bundle allocated"
            );
            assert!(
                !tmp.path().join("sandbox-state").exists(),
                "{name}: no container-state directory allocated"
            );
            assert!(
                !tmp.path().join("sandbox-sockets").exists(),
                "{name}: no control socket directory allocated"
            );
        }
    }

    /// The posture never refuses a host that meets the prerequisites, and
    /// the truncate gap (R3) does not refuse: whatever such a create hits
    /// next, it is not a `TierUnavailable`. (R6a's relabel has its own test.)
    #[tokio::test]
    async fn a_capable_or_caveated_host_is_not_refused_by_the_posture() {
        let rows = [
            ("R2", capable_host()),
            (
                "R3",
                HostFacts {
                    landlock: host_posture::LandlockLevel::NoTruncate,
                    ..capable_host()
                },
            ),
            (
                "R1 root, no bus",
                HostFacts {
                    root: true,
                    session_bus: false,
                    busctl: false,
                    ..capable_host()
                },
            ),
        ];
        for (name, facts) in rows {
            let (mut backend, _tmp, _store, pass, user, session, _cap) = teardown_fixture().await;
            Arc::get_mut(&mut backend).expect("sole owner").pinned_facts = Some(facts);
            let res = backend
                .create(
                    pass,
                    gate_spec(vec![]),
                    user,
                    None,
                    session,
                    crate::EgressCapabilities::default(),
                )
                .await;
            assert!(
                !matches!(res, Err(SandboxError::TierUnavailable(_))),
                "{name}: the posture must not refuse: {res:?}"
            );
        }
    }

    /// owed/release-readiness/t7/07: a state directory too long for a socket
    /// this create binds refuses `TierUnavailable` with the fix before
    /// anything is allocated, and one that fits exactly is not refused.
    /// `inference.sock` counts only for a sandbox that gets it.
    #[tokio::test]
    async fn a_state_dir_too_long_for_a_socket_refuses_create_before_allocating() {
        // (the socket whose path is measured, its length, the inference mount, refused)
        let rows = [
            ("daemon.sock", 107, false, false),
            ("daemon.sock", 108, false, true),
            ("inference.sock", 107, true, false),
            ("inference.sock", 108, true, true),
            ("inference.sock", 108, false, false),
        ];
        for (socket, bytes, mount_inference, refused) in rows {
            let row = format!("{socket} at {bytes}, inference mount {mount_inference}");
            let (mut backend, tmp, _store, pass, user, session, _cap) = teardown_fixture().await;
            // `<tmp>/<padding>/<36-byte id>/<socket>`
            let fixed = tmp.path().as_os_str().len() + 1 + 1 + 36 + 1 + socket.len();
            let socket_dir = tmp.path().join("p".repeat(bytes - fixed));
            let b = Arc::get_mut(&mut backend).expect("sole owner");
            b.sandbox_socket_dir = socket_dir.clone();
            b.inference = Some(Arc::new(NullInferenceSink));
            let mounts = if mount_inference {
                vec![Mount::InferenceSocket]
            } else {
                vec![]
            };
            let err = backend
                .create(
                    pass,
                    gate_spec(mounts),
                    user,
                    None,
                    session,
                    crate::EgressCapabilities::default(),
                )
                .await
                .expect_err("no base image: no create succeeds here");
            if refused {
                assert!(
                    matches!(&err, SandboxError::TierUnavailable(m)
                        if m.contains(&format!("/{socket} is {bytes} bytes"))
                            && m.ends_with("Fix: start proxd with a shorter --state-dir.")),
                    "{row}: {err:?}"
                );
                for (what, dir) in [
                    ("bundle", tmp.path().join("sandboxes")),
                    ("container state", tmp.path().join("sandbox-state")),
                    ("control socket", socket_dir),
                ] {
                    assert!(!dir.exists(), "{row}: no {what} directory allocated");
                }
            } else {
                // It got past every bind, to libcontainer and the missing image.
                assert!(
                    matches!(&err, SandboxError::Backend(m) if !m.contains("control socket")),
                    "{row}: {err:?}"
                );
            }
        }
    }

    /// The registry's micro-VM refusal recommends the container tier only
    /// while the state directory leaves room for a container's `daemon.sock`.
    #[tokio::test]
    async fn a_tierless_refusal_offers_a_container_only_where_one_fits() {
        use crate::SandboxRegistry as _;
        for (bytes, offered) in [(107, true), (108, false)] {
            let (mut backend, tmp, store, pass, user, session, _cap) = teardown_fixture().await;
            // `<tmp>/<padding>/<36-byte id>/daemon.sock`
            let fixed = tmp.path().as_os_str().len() + 1 + 1 + 36 + 1 + "daemon.sock".len();
            let b = Arc::get_mut(&mut backend).expect("sole owner");
            b.sandbox_socket_dir = tmp.path().join("p".repeat(bytes - fixed));
            let store = SandboxStore::new(store.pool().clone());
            let registry =
                crate::SandboxRegistryImpl::new(backend, store, Arc::new(Attribution::new()))
                    .with_vm_tier_absent_reason("no /dev/kvm".into())
                    .with_container_tier(crate::ContainerOptIn {
                        allowed: true,
                        config_path: "/state/config.toml".into(),
                    });
            let mut spec = gate_spec(vec![]);
            spec.kind_requested = SandboxKindRequest::NativeVm;
            let err = registry
                .create(
                    pass,
                    spec,
                    user,
                    None,
                    session,
                    crate::EgressCapabilities::default(),
                )
                .await
                .expect_err("no micro-VM tier");
            assert!(
                matches!(&err, SandboxError::TierUnavailable(m)
                    if m.contains("no /dev/kvm") && m.contains("--tier container") == offered),
                "daemon.sock at {bytes}: {err:?}"
            );
        }
    }

    /// Without the micro-VM tier a destroy cannot reach a VMM, so a row that is
    /// still ACTIVE is an error that says what to do; a closed row keeps the
    /// idempotent success (owed/release-readiness/t11/16).
    #[tokio::test]
    async fn a_destroy_without_the_vm_tier_errs_on_an_active_row_only() {
        use crate::SandboxRegistry as _;
        for closed in [false, true] {
            let (backend, _tmp, store, pass, user, session, _cap) = teardown_fixture().await;
            let store = SandboxStore::new(store.pool().clone());
            let id = SandboxId(uuid::Uuid::new_v4());
            let limits = gate_spec(vec![]).limits;
            store
                .insert_sandbox(&SandboxRecord {
                    sandbox: Sandbox {
                        recipe_content_hash: String::new(),
                        id,
                        kind: SandboxKind::NativeLinuxVm,
                        name: "tierless-destroy".into(),
                        owner_user: user,
                        owning_task: None,
                        created_by_session: session,
                        authorizing_capability: pass.capability_id(),
                        created_at: OffsetDateTime::now_utc(),
                        terminated_at: None,
                        termination_reason: None,
                        limits,
                    },
                    spec_payload: vec![],
                    limits_payload: vec![],
                    wasm_module_id: None,
                    backend_handle: None,
                    effective_cpu_millicores: 500,
                    label: "tierless".into(),
                    network_policy_capability_id: None,
                    network_policy_blob: None,
                })
                .await
                .unwrap();
            if closed {
                store
                    .mark_sandbox_terminated(
                        id,
                        OffsetDateTime::now_utc(),
                        TerminationReason::Orphaned,
                    )
                    .await
                    .unwrap();
            }
            let registry =
                crate::SandboxRegistryImpl::new(backend, store, Arc::new(Attribution::new()))
                    .with_vm_tier_absent_reason("no /dev/kvm".into());
            let outcome = registry.destroy(pass, id, "test".into()).await;
            if closed {
                assert!(outcome.is_ok(), "a closed row: {outcome:?}");
            } else {
                assert!(
                    matches!(&outcome, Err(SandboxError::TierUnavailable(m))
                        if m.contains("no /dev/kvm") && m.contains("restart proxd")),
                    "an active row: {outcome:?}"
                );
            }
        }
    }

    /// Row R6a, option B: the posture does not refuse, but when the create then
    /// fails inside libcontainer (here: the fixture has no base image), the
    /// client gets `unavailable` with the hedged AppArmor cause, not
    /// `internal`, and the half-built sandbox is unwound as before. Without
    /// the restriction, or under the shipped AppArmor profile (future/0278),
    /// the same failure stays `Backend` (`internal`).
    #[tokio::test]
    async fn a_libcontainer_failure_under_the_apparmor_restriction_reads_likely_cause() {
        use host_posture::AppArmorLabel::{Other, Shipped, Unconfined};
        // (sysctl set, proxd's label, the app's profile file present, relabelled)
        let rows = [
            (true, Unconfined, false, true, "R6a"),
            (
                true,
                Unconfined,
                true,
                true,
                "R6a, the app wrote the profile",
            ),
            (false, Unconfined, false, false, "R2"),
            (true, Shipped, true, false, "R6a under the shipped profile"),
            (true, Other, false, true, "R6a under another profile"),
        ];
        for (restricted, apparmor_label, profile_present, relabelled, name) in rows {
            let (mut backend, tmp, _store, pass, user, session, _cap) = teardown_fixture().await;
            let profile = tmp.path().join("apparmor/proxd");
            if profile_present {
                std::fs::create_dir_all(profile.parent().unwrap()).unwrap();
                std::fs::write(&profile, b"profile proxd {}").unwrap();
            }
            Arc::get_mut(&mut backend).expect("sole owner").pinned_facts = Some(HostFacts {
                apparmor_restricts_userns: restricted,
                apparmor_label,
                ..capable_host()
            });
            let err = backend
                .create(
                    pass,
                    gate_spec(vec![]),
                    user,
                    None,
                    session,
                    crate::EgressCapabilities::default(),
                )
                .await
                .expect_err("no base image: libcontainer must fail");
            match (&err, relabelled) {
                (SandboxError::TierUnavailable(m), true) => {
                    assert!(m.contains("likely cause"), "{name}: {m}");
                    assert!(
                        m.contains("kernel.apparmor_restrict_unprivileged_userns=1"),
                        "{m}"
                    );
                    // The hint names the app's profile file only when it exists.
                    let install = format!("sudo install -m 0644 '{}'", profile.display());
                    assert_eq!(m.contains(&install), profile_present, "{name}: {m}");
                    assert_eq!(
                        m.contains("assets/apparmor/proxd"),
                        !profile_present,
                        "{name}: {m}"
                    );
                    assert_eq!(
                        m.contains("usr/share/proxenos/apparmor/proxd"),
                        !profile_present,
                        "{name}: {m}"
                    );
                }
                (SandboxError::Backend(_), false) => {}
                (other, _) => panic!("{name}: unexpected {other:?}"),
            }
            let leftover = std::fs::read_dir(tmp.path().join("sandboxes"))
                .map(|d| d.count())
                .unwrap_or(0);
            assert_eq!(leftover, 0, "{name}: the bundle is unwound");
        }
    }

    /// The spec checks stay ahead of the posture: a malformed request is
    /// refused as malformed even on a host that refuses every create.
    #[tokio::test]
    async fn spec_refusals_precede_the_posture_refusal() {
        let (mut backend, _tmp, _store, pass, user, session, _cap) = teardown_fixture().await;
        Arc::get_mut(&mut backend).expect("sole owner").pinned_facts = Some(HostFacts {
            session_bus: false,
            ..capable_host()
        });
        let mut spec = gate_spec(vec![]);
        spec.kind_requested = SandboxKindRequest::Wasm;
        let err = backend
            .create(
                pass,
                spec,
                user,
                None,
                session,
                crate::EgressCapabilities::default(),
            )
            .await
            .expect_err("refused");
        assert!(
            matches!(err, SandboxError::KindMismatch { .. }),
            "got {err:?}"
        );
    }

    /// H.3 invariant: an `EnvValue::Credential` is deferred to
    /// `pending_credentials` and is NEVER turned into an OCI-spec env
    /// entry. This is the deterministic replacement for the former
    /// heap-byte-scan test, which counted the credential pattern across
    /// the whole process heap (including freed, unzeroed memory) and was
    /// therefore non-deterministic in a loaded process — see the
    /// v1.0/phase-3-n4-egress verification.
    #[test]
    fn split_env_defers_credentials_out_of_the_oci_env() {
        let hid = a_handle_id();
        let env = vec![
            EnvEntry {
                name: "PLAIN".into(),
                value: EnvValue::Literal("visible".into()),
            },
            EnvEntry {
                name: "API_TOKEN".into(),
                value: EnvValue::Credential {
                    handle_id: hid,
                    operation: CredentialOperation::EnvInject("API_TOKEN".into()),
                },
            },
        ];

        let (oci_env, pending) = split_env(&env);

        // The literal flows into the OCI spec env...
        assert_eq!(oci_env, vec!["PLAIN=visible".to_string()]);
        // ...the credential does NOT. No OCI env entry references it at
        // all: the broker is never called here, so the resolved bytes
        // can't reach the OCI spec / config.json / kernel cmdline.
        assert!(
            oci_env.iter().all(|e| !e.starts_with("API_TOKEN")),
            "credential env leaked into the OCI spec env: {oci_env:?}"
        );
        // It is deferred to pending_credentials for post-handshake
        // delivery, carrying only the handle id (never bytes).
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].name.as_str(), "API_TOKEN");
        assert_eq!(pending[0].handle_id, hid);
    }

    #[test]
    fn split_env_all_literals_leaves_no_pending() {
        let env = vec![
            EnvEntry {
                name: "A".into(),
                value: EnvValue::Literal("1".into()),
            },
            EnvEntry {
                name: "B".into(),
                value: EnvValue::Literal("2".into()),
            },
        ];
        let (oci_env, pending) = split_env(&env);
        assert_eq!(oci_env, vec!["A=1".to_string(), "B=2".to_string()]);
        assert!(pending.is_empty());
    }

    #[test]
    fn split_env_empty_env_is_empty() {
        let (oci_env, pending) = split_env(&[]);
        assert!(oci_env.is_empty());
        assert!(pending.is_empty());
    }

    /// R14 (repo-correctness hardening): reconcile's `(pid alive,
    /// libcontainer state absent)` arm is precisely the recycled-PID
    /// case, so the cgroup it derives from `/proc/<pid>/cgroup` must be
    /// proved ours before its `cgroup.kill` is written.
    ///
    /// This runs against the TEST RUNNER'S OWN live pid and its real
    /// cgroup — the very shape that made
    /// T12 (future/0088): the destroy classifier over every evidence
    /// shape. Discrimination: with the classifier returning `Dead`
    /// unconditionally, every `Unprovable` row and every `init_dead:
    /// false` row is red.
    #[test]
    fn classify_destroy_table() {
        let unconfirmed = |outcome: DestroyOutcome| match outcome {
            DestroyOutcome::Unconfirmed { detail } => detail,
            other => panic!("expected Unconfirmed, got {other:?}"),
        };
        // Unprovable: nothing was signalled, whatever the pid is doing.
        for init_dead in [false, true] {
            let evidence = StopEvidence {
                target: KillTarget::Unprovable,
                kill: None,
                init_dead: Ok(init_dead),
            };
            assert_eq!(
                classify_destroy(1, &evidence),
                DestroyOutcome::Unaddressable
            );
        }
        for target in [KillTarget::Container, KillTarget::CgroupKill] {
            // Kill issued + observed dead ⇒ Dead.
            let dead = StopEvidence {
                target,
                kill: Some(Ok(())),
                init_dead: Ok(true),
            };
            assert_eq!(classify_destroy(42, &dead), DestroyOutcome::Dead);
            // Kill issued + still alive ⇒ Unconfirmed, naming the wait.
            let alive = StopEvidence {
                target,
                kill: Some(Ok(())),
                init_dead: Ok(false),
            };
            let detail = unconfirmed(classify_destroy(42, &alive));
            assert!(detail.contains("still alive"), "{detail}");
            assert!(detail.contains("42"), "{detail}");
            // Kill failed + still alive ⇒ Unconfirmed, carrying the error.
            let failed = StopEvidence {
                target,
                kill: Some(Err("x".into())),
                init_dead: Ok(false),
            };
            let detail = unconfirmed(classify_destroy(42, &failed));
            assert!(
                detail.contains('x') && detail.contains("still alive"),
                "{detail}"
            );
            // Kill failed + observed dead ⇒ Dead: the observation dominates.
            let corpse = StopEvidence {
                target,
                kill: Some(Err("x".into())),
                init_dead: Ok(true),
            };
            assert_eq!(classify_destroy(42, &corpse), DestroyOutcome::Dead);
            let unavailable = StopEvidence {
                target,
                kill: Some(Ok(())),
                init_dead: Err("descriptor exhaustion".into()),
            };
            let detail = unconfirmed(classify_destroy(42, &unavailable));
            assert!(detail.contains("could not observe init 42"), "{detail}");
        }
    }

    /// `tests/integration/native_linux.rs::reconcile_orphans_alive_survivor_as_backend_unreachable`
    /// a self-DoS on any host where that file is writable (a delegated
    /// subtree, root, or a rootful container). Pre-fix the target was
    /// derived unconditionally, so this assertion is what discriminates.
    #[test]
    fn reconcile_refuses_to_kill_a_cgroup_that_is_not_ours() {
        let sandbox_id = SandboxId(Uuid::new_v4());
        let my_pid = std::process::id() as i32;
        // Precondition: /proc/self/cgroup must actually resolve, or the
        // id-scoped fallback (which IS ours) would trivially pass.
        assert!(
            super::super::cgroup_fs_path_for_pid(my_pid).is_some(),
            "/proc/{my_pid}/cgroup must be readable for this test to discriminate"
        );
        assert_eq!(
            reconcile_kill_target(my_pid, sandbox_id),
            None,
            "reconcile must never write cgroup.kill at a cgroup it cannot prove is its own"
        );
    }

    /// The two cgroup shapes `oci_spec::build_linux` creates are both
    /// recognized as ours, and neither an unrelated service unit nor a
    /// DIFFERENT sandbox's cgroup is.
    #[test]
    fn cgroup_identity_admits_both_created_shapes_and_nothing_else() {
        let id = SandboxId(Uuid::new_v4());
        let other = SandboxId(Uuid::new_v4());

        // root, cgroupfs driver
        assert!(cgroup_belongs_to_sandbox(
            &PathBuf::from(format!("/sys/fs/cgroup/proxenos/{id}")),
            id
        ));
        // rootless, systemd driver (`user.slice:proxenos:<id>`)
        assert!(cgroup_belongs_to_sandbox(
            &PathBuf::from(format!(
                "/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/proxenos-{id}.scope"
            )),
            id
        ));
        // a workload that nested its own cgroup below ours
        assert!(cgroup_belongs_to_sandbox(
            &PathBuf::from(format!("/sys/fs/cgroup/proxenos/{id}/inner")),
            id
        ));

        // the shapes a recycled PID actually lands in
        assert!(!cgroup_belongs_to_sandbox(
            &PathBuf::from("/sys/fs/cgroup/system.slice/sshd.service"),
            id
        ));
        assert!(!cgroup_belongs_to_sandbox(
            &PathBuf::from("/sys/fs/cgroup/user.slice/user-1000.slice/session-690.scope"),
            id
        ));
        assert!(!cgroup_belongs_to_sandbox(
            &PathBuf::from("/sys/fs/cgroup"),
            id
        ));
        // another live sandbox's cgroup is not ours either
        assert!(!cgroup_belongs_to_sandbox(
            &PathBuf::from(format!("/sys/fs/cgroup/proxenos/{other}")),
            id
        ));
    }

    /// A container starts only when its init was read in the sandbox's own
    /// cgroup. Another cgroup is refused with the way out, and one that cannot
    /// be read is refused as what it is.
    #[test]
    fn a_container_starts_only_in_its_own_cgroup() {
        let id = SandboxId(Uuid::new_v4());
        let other = SandboxId(Uuid::new_v4());
        for own in [
            format!("/sys/fs/cgroup/proxenos/{id}"),
            format!("/sys/fs/cgroup/user.slice/user@1000.service/user.slice/proxenos-{id}.scope"),
        ] {
            let res = check_init_cgroup(Some(Path::new(&own)), id);
            assert!(res.is_ok(), "{own}: {res:?}");
        }
        for foreign in [
            "/sys/fs/cgroup".to_string(),
            "/sys/fs/cgroup/proxenos".to_string(),
            "/sys/fs/cgroup/user.slice/user-1000.slice/session-690.scope".to_string(),
            format!("/sys/fs/cgroup/proxenos/{other}"),
        ] {
            let res = check_init_cgroup(Some(Path::new(&foreign)), id);
            assert!(
                matches!(&res, Err(SandboxError::TierUnavailable(m))
                    if m.contains("not in its own cgroup") && m.contains("normal user")),
                "{foreign}: {res:?}"
            );
        }
        let res = check_init_cgroup(None, id);
        assert!(
            matches!(&res, Err(SandboxError::TierUnavailable(m))
                if m.contains("could not be read")),
            "{res:?}"
        );
    }

    /// Only a death that was seen, or a kernel that knows no such process, counts
    /// as gone: a kill that was sent does not.
    #[test]
    fn a_sent_kill_does_not_prove_the_init_gone() {
        use rustix::io::Errno;
        let unread = || Err("too many open files".to_string());
        for (kill, init_dead, gone) in [
            (Ok(()), Ok(true), true),
            (Ok(()), Ok(false), false),
            (Ok(()), unread(), false),
            (Err(Errno::SRCH), unread(), true),
            (Err(Errno::PERM), Ok(true), true),
            (Err(Errno::PERM), Ok(false), false),
        ] {
            assert_eq!(
                init_is_gone(kill, &init_dead),
                gone,
                "{kill:?}, {init_dead:?}"
            );
        }
    }

    /// Build a minimal real backend (in-memory broker, sqlite store +
    /// audit) for hermetic listener tests. The returned `TempDir` and
    /// `Store` must be kept alive so the backend's pool stays open.
    async fn test_backend() -> (
        Arc<NativeLinuxBackend>,
        tempfile::TempDir,
        proxenos_store::Store,
    ) {
        use proxenos_audit::SqliteAuditLog;
        use proxenos_capabilities::{CapabilityEngine, CapabilityEngineImpl};
        use proxenos_credentials::{Broker, BrokerImpl, backend::MemoryBackend};
        use proxenos_store::Store;

        let tmp = tempfile::TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let pool = store.pool().clone();
        let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
        let capabilities: Arc<dyn CapabilityEngine> =
            Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
        let broker: Arc<dyn Broker> = Arc::new(BrokerImpl::new(
            pool.clone(),
            Box::new(MemoryBackend::new()),
            capabilities,
            audit.clone(),
        ));
        let mut backend = NativeLinuxBackend::new(NativeLinuxBackendDeps {
            state_dir: tmp.path().to_path_buf(),
            rootfs_path: tmp.path().join("base-image"),
            host_uid: 1000,
            host_gid: 1000,
            sandbox_socket_dir: tmp.path().join("sandbox-sockets"),
            store: Arc::new(SandboxStore::new(pool)),
            audit,
            attribution: Arc::new(Attribution::new()),
            broker,
            egress: None,
            egress_socket_path: None,
            inference: None,
            agent: None,
            operator_known_hosts: Vec::new(),
            seat_pins: None,
        });
        backend.pinned_facts = Some(capable_host());
        (Arc::new(backend), tmp, store)
    }

    /// Sets its flag when dropped. Spawned into a never-completing
    /// task, it is the observable signal that the task was ABORTED:
    /// aborting drops the future, which drops this.
    struct DropFlag(Arc<std::sync::atomic::AtomicBool>);

    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// A never-completing task standing in for a real accept loop,
    /// plus its `started` and `dropped` flags.
    ///
    /// `started` matters: a task that has been spawned but never
    /// POLLED is not what an accept loop looks like, and aborting one
    /// does not promptly drop its future on the current-thread test
    /// runtime — a fixture that skipped the wait would be testing a
    /// different thing and would flake. Callers must await
    /// [`await_started`] before exercising teardown.
    fn pending_task_with_flags() -> (
        JoinHandle<()>,
        Arc<std::sync::atomic::AtomicBool>,
        Arc<std::sync::atomic::AtomicBool>,
    ) {
        let started = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let started_inner = Arc::clone(&started);
        let dropped_inner = Arc::clone(&dropped);
        let task = tokio::spawn(async move {
            let _guard = DropFlag(dropped_inner);
            started_inner.store(true, std::sync::atomic::Ordering::SeqCst);
            std::future::pending::<()>().await
        });
        (task, started, dropped)
    }

    /// Yield until every flag reads true, or panic. Deterministic —
    /// the flags are set by the observed party, never inferred from a
    /// timeout.
    async fn await_flags(flags: &[&Arc<std::sync::atomic::AtomicBool>], what: &str) {
        for _ in 0..2000 {
            if flags
                .iter()
                .all(|f| f.load(std::sync::atomic::Ordering::SeqCst))
            {
                return;
            }
            tokio::task::yield_now().await;
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        panic!("timed out waiting for {what}");
    }

    /// A real backend plus the identity/capability rows `destroy()`
    /// needs to persist a termination and audit it.
    #[allow(clippy::type_complexity)]
    async fn teardown_fixture() -> (
        Arc<NativeLinuxBackend>,
        tempfile::TempDir,
        proxenos_store::Store,
        CapabilityCheckPass,
        UserId,
        SessionId,
        CapabilityId,
    ) {
        teardown_fixture_with_agent(None).await
    }

    /// [`teardown_fixture`] with a daemon agent sink wired (gortyn/4.3, so the
    /// container tier's create gate can be driven the way the two VM tiers'
    /// tables drive theirs).
    async fn teardown_fixture_with_agent(
        agent: Option<Arc<dyn crate::agent::AgentConnectionSink>>,
    ) -> (
        Arc<NativeLinuxBackend>,
        tempfile::TempDir,
        proxenos_store::Store,
        CapabilityCheckPass,
        UserId,
        SessionId,
        CapabilityId,
    ) {
        use proxenos_audit::SqliteAuditLog;
        use proxenos_capabilities::{
            CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
            CheckContext,
        };
        use proxenos_credentials::{Broker, BrokerImpl, backend::MemoryBackend};
        use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
        use proxenos_store::Store;

        let tmp = tempfile::TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let pool = store.pool().clone();
        let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
        let identity: Arc<dyn IdentityStore> =
            Arc::new(SqliteIdentityStore::new(pool.clone(), audit.clone()));
        let user = identity
            .get_or_create_local_user(OsUserInfo {
                uid_or_sid: "1000".into(),
                username: "teardown-test".into(),
                display_name: "U".into(),
            })
            .await
            .unwrap();
        let session = identity
            .open_session(
                &user,
                ClientInfo {
                    name: "teardown-test".into(),
                    version: "0".into(),
                    host: "h".into(),
                },
            )
            .await
            .unwrap();
        let capabilities: Arc<dyn CapabilityEngine> =
            Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
        let broker: Arc<dyn Broker> = Arc::new(BrokerImpl::new(
            pool.clone(),
            Box::new(MemoryBackend::new()),
            capabilities.clone(),
            audit.clone(),
        ));
        let grant = CapabilityGrant::sandbox_lifecycle_all();
        let cap = capabilities
            .issue(
                grant.clone(),
                CapabilityBinding::Session(session.id),
                user.id,
                session.id,
                None,
                "test.sandbox_lifecycle".into(),
            )
            .await
            .unwrap();
        let pass = capabilities
            .check(
                cap.id,
                &grant,
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session.id),
                    calling_sandbox: None,
                    operation_summary: "test.destroy".into(),
                },
            )
            .await
            .unwrap();

        let sandbox_store = Arc::new(SandboxStore::new(pool));
        let attribution = Arc::new(Attribution::new());
        let egress = Arc::new(EgressProxy::new(
            capabilities,
            audit.clone(),
            attribution.clone(),
            sandbox_store.clone(),
        ));
        let mut backend = NativeLinuxBackend::new(NativeLinuxBackendDeps {
            state_dir: tmp.path().to_path_buf(),
            rootfs_path: tmp.path().join("base-image"),
            host_uid: 1000,
            host_gid: 1000,
            sandbox_socket_dir: tmp.path().join("sandbox-sockets"),
            store: sandbox_store,
            audit,
            attribution,
            broker,
            egress: Some(egress),
            egress_socket_path: None,
            inference: None,
            agent,
            operator_known_hosts: Vec::new(),
            seat_pins: None,
        });
        backend.pinned_facts = Some(capable_host());
        (
            Arc::new(backend),
            tmp,
            store,
            pass,
            user.id,
            session.id,
            cap.id,
        )
    }

    /// The ACTIVE row a started native sandbox has (`backend_handle` "1").
    async fn insert_test_row(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
        owner: UserId,
        session: SessionId,
        cap: CapabilityId,
    ) {
        use crate::spec::ResourceLimits;

        backend
            .store
            .insert_sandbox(&SandboxRecord {
                sandbox: Sandbox {
                    recipe_content_hash: String::new(),
                    id: sandbox_id,
                    kind: SandboxKind::NativeLinux,
                    name: "teardown-test".into(),
                    owner_user: owner,
                    owning_task: None,
                    created_by_session: session,
                    authorizing_capability: cap,
                    created_at: OffsetDateTime::now_utc(),
                    terminated_at: None,
                    termination_reason: None,
                    limits: ResourceLimits {
                        memory_bytes: 64 * 1024 * 1024,
                        cpu_millicores: 500,
                        pids_max: Some(64),
                        wall_time: std::time::Duration::from_secs(60),
                        wasm_fuel: None,
                        wasm_epoch_deadline_ms: None,
                    },
                },
                spec_payload: vec![],
                limits_payload: vec![],
                wasm_module_id: None,
                backend_handle: Some("1".into()),
                effective_cpu_millicores: 500,
                label: "teardown".into(),
                network_policy_capability_id: None,
                network_policy_blob: None,
            })
            .await
            .unwrap();
    }

    /// The full host-side footprint a live sandbox owns: a `sandboxes`
    /// row, an `ActiveSandbox` entry with two never-ending accept
    /// tasks, a real control-socket directory, a pending nonce, a
    /// pending credential, and a live control channel.
    ///
    /// `container_root` deliberately does NOT exist — the shape the
    /// wall-clock supervisor arm leaves behind (`handle_wall_clock`
    /// does `remove_dir_all(container_root)` before finalizing) and the
    /// shape a crash mid-create leaves.
    async fn register_live_sandbox(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
        owner: UserId,
        session: SessionId,
        cap: CapabilityId,
    ) -> (
        Arc<std::sync::atomic::AtomicBool>,
        Arc<std::sync::atomic::AtomicBool>,
        PathBuf,
    ) {
        use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};

        insert_test_row(backend, sandbox_id, owner, session, cap).await;

        let policy = NetworkPolicy::new(
            vec![
                AllowedDestination::new(
                    DnsHostPattern::parse("example.test").unwrap(),
                    vec![443],
                    vec![Protocol::Https],
                )
                .unwrap(),
            ],
            false,
            false,
            None,
        )
        .unwrap();
        let egress = backend
            .egress
            .as_ref()
            .expect("fixture wires an egress proxy");
        egress
            .register_sandbox_policy(
                sandbox_id,
                policy,
                crate::EgressCapabilities {
                    network_policy: Some(cap),
                    ssh_dial: None,
                },
                owner,
                session,
                None,
                crate::egress::EgressNotice::slot().0,
            )
            .await;
        assert!(
            egress.is_registered(sandbox_id).await,
            "positive control: policy registered"
        );

        let control_dir = backend.sandbox_socket_dir.join(sandbox_id.to_string());
        std::fs::create_dir_all(&control_dir).unwrap();
        std::fs::write(control_dir.join("daemon.sock"), b"").unwrap();

        let (listener_task, listener_started, listener_dropped) = pending_task_with_flags();
        let (inference_task, inference_started, inference_dropped) = pending_task_with_flags();
        // A live sandbox's accept loops are RUNNING; make the fixture
        // match before anything tears them down.
        await_flags(
            &[&listener_started, &inference_started],
            "the accept-loop stand-ins to start",
        )
        .await;

        backend.active.write().await.insert(
            sandbox_id,
            ActiveSandbox {
                bundle_path: backend.bundle_path(sandbox_id),
                container_root: backend.container_root(sandbox_id),
                init_pid: 1,
                gate: Arc::new(ExitGate::default()),
                listener_task,
                inference_task: Some(inference_task),
                agent_task: None,
                control_socket_path: control_dir.join("daemon.sock"),
            },
        );

        backend
            .control
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, [9u8; 32]);
        backend.control.pending_credentials.write().await.insert(
            sandbox_id,
            PendingCredentials {
                entries: vec![],
                owning_task: None,
            },
        );
        backend.control.live_control_channels.write().await.insert(
            sandbox_id,
            LiveControlChannel {
                outgoing: tokio::sync::mpsc::channel(1).0,
                active_execs: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
                active_attaches: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
                pending_flushes: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            },
        );

        (listener_dropped, inference_dropped, control_dir)
    }

    /// Assert that NONE of the host-side per-sandbox state survives.
    async fn assert_host_state_released(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
        listener_dropped: &Arc<std::sync::atomic::AtomicBool>,
        inference_dropped: &Arc<std::sync::atomic::AtomicBool>,
        control_dir: &Path,
        who: &str,
    ) {
        use std::sync::atomic::Ordering as AtomicOrdering;
        // An abort is observed when the runtime drops the future, which
        // is a later scheduling point, not the abort() call itself.
        // Bounded yield-loop rather than a fixed sleep.
        for _ in 0..2000 {
            if listener_dropped.load(AtomicOrdering::SeqCst)
                && inference_dropped.load(AtomicOrdering::SeqCst)
            {
                break;
            }
            tokio::task::yield_now().await;
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }

        assert!(
            !backend
                .egress
                .as_ref()
                .unwrap()
                .is_registered(sandbox_id)
                .await,
            "{who}: the egress policy must be released by the terminal owner"
        );
        assert!(
            !backend.active.read().await.contains_key(&sandbox_id),
            "{who}: the ActiveSandbox entry must be gone"
        );
        assert!(
            listener_dropped.load(AtomicOrdering::SeqCst),
            "{who}: the control listener accept task must be aborted"
        );
        assert!(
            inference_dropped.load(AtomicOrdering::SeqCst),
            "{who}: the inference accept task must be aborted — it owns the sandbox's \
             InferenceChannelHandle"
        );
        assert!(
            !control_dir.exists(),
            "{who}: the control-socket directory must be removed"
        );
        assert!(
            !backend
                .control
                .pending_nonces
                .read()
                .await
                .contains_key(&sandbox_id),
            "{who}: the pending nonce must be cleared"
        );
        assert!(
            !backend
                .control
                .pending_credentials
                .read()
                .await
                .contains_key(&sandbox_id),
            "{who}: the pending credentials must be cleared"
        );
        assert!(
            !backend
                .control
                .live_control_channels
                .read()
                .await
                .contains_key(&sandbox_id),
            "{who}: the live control channel must be removed — otherwise exec_in on a dead \
             sandbox reaches a dead channel instead of not_found"
        );
    }

    // ---- gortyn/4.3 (P4-33): the container tier's agent create gate ------

    /// A canonical device uuid, the only spelling a spec carries.
    const FORWARD_TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

    /// Recording sink: `available` answers per PLANE and keeps every argument
    /// it was asked with, which is what pins that this backend hands the
    /// MOUNT's forward target through instead of inventing one.
    struct GateSink {
        upstream: bool,
        mesh: bool,
        asked: std::sync::Mutex<Vec<Option<String>>>,
    }

    impl GateSink {
        fn wired(upstream: bool, mesh: bool) -> Arc<Self> {
            Arc::new(Self {
                upstream,
                mesh,
                asked: std::sync::Mutex::new(Vec::new()),
            })
        }
    }

    impl crate::agent::AgentConnectionSink for GateSink {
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
            _scope: crate::agent::AgentScope,
            _notice: crate::agent::RefusalNotice,
        ) -> crate::agent::AgentChannelHandle {
            unreachable!("this table never reaches an admission")
        }
        fn open_forward(
            &self,
            _scope: crate::agent::AgentScope,
            _forward: crate::agent::AgentForwardScope,
        ) -> crate::agent::AgentChannelHandle {
            unreachable!("this table never reaches an admission")
        }
    }

    /// A no-op inference sink: a create only asks whether one is wired.
    struct NullInferenceSink;

    impl crate::inference::InferenceConnectionSink for NullInferenceSink {
        fn open(&self, _sandbox_id: SandboxId) -> crate::inference::InferenceChannelHandle {
            let (tx, _rx) = tokio::sync::mpsc::channel(1);
            crate::inference::InferenceChannelHandle::new(tx)
        }
    }

    fn gate_spec(mounts: Vec<Mount>) -> SandboxSpec {
        SandboxSpec {
            kind_requested: SandboxKindRequest::Native,
            limits: ResourceLimits {
                memory_bytes: 64 * 1024 * 1024,
                cpu_millicores: 100,
                pids_max: Some(32),
                wall_time: std::time::Duration::from_secs(5),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mounts,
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
            label: "gate".into(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
            name_hint: "gate".into(),
        }
    }

    fn gate_agent_mount(forward: bool) -> Mount {
        Mount::AgentSocket {
            capability_id: Some(CapabilityId(Uuid::new_v4())),
            forward_target_device_uuid: forward.then(|| FORWARD_TARGET.to_string()),
            forward_capability_id: forward.then(|| CapabilityId(Uuid::new_v4())),
        }
    }

    /// The container tier's refusal rows (the AVF `avf_agent_gate_table` and
    /// Firecracker twins): an upstream-only seat refuses a FORWARDING mount
    /// naming the MESH, a mesh-only seat refuses a LOCAL mount with phase 3's
    /// own text (P4-31), and the sink is asked with the mount's own target.
    /// Every row refuses before any container work, so no privileges are
    /// needed and the test never self-skips.
    #[tokio::test]
    async fn agent_create_gate_is_target_aware_on_the_container_tier() {
        for (label, upstream, mesh, forward, needle) in [
            (
                "upstream-only seat, forwarding mount",
                true,
                false,
                true,
                "no [mesh] config",
            ),
            (
                "mesh-only seat, local mount",
                false,
                true,
                false,
                "set ssh_agent_socket",
            ),
        ] {
            let sink = GateSink::wired(upstream, mesh);
            let (backend, _tmp, _store, pass, user, session, _cap) =
                teardown_fixture_with_agent(Some(sink.clone())).await;
            let spec = gate_spec(vec![Mount::DaemonSocket, gate_agent_mount(forward)]);
            let err = backend
                .create(
                    pass,
                    spec,
                    user,
                    None,
                    session,
                    crate::EgressCapabilities::default(),
                )
                .await
                .expect_err(&format!("{label}: expected a typed refusal"));
            assert!(
                matches!(&err, SandboxError::ResourceUnavailable(m) if m.contains(needle)),
                "{label}: expected unavailable naming {needle:?}, got {err:?}"
            );
            let expected = if forward {
                vec![Some(FORWARD_TARGET.to_string())]
            } else {
                vec![None]
            };
            assert_eq!(
                *sink.asked.lock().unwrap(),
                expected,
                "{label}: the sink must be asked with the MOUNT's target"
            );
        }
    }

    /// The `DaemonSocket` precondition is still FIRST on this tier, before the
    /// sink is consulted at all — a forwarding mount does not buy its way past
    /// the control directory.
    #[tokio::test]
    async fn the_control_directory_precondition_precedes_the_sink_for_both_doors() {
        for forward in [false, true] {
            let sink = GateSink::wired(true, true);
            let (backend, _tmp, _store, pass, user, session, _cap) =
                teardown_fixture_with_agent(Some(sink.clone())).await;
            let spec = gate_spec(vec![gate_agent_mount(forward)]);
            let err = backend
                .create(
                    pass,
                    spec,
                    user,
                    None,
                    session,
                    crate::EgressCapabilities::default(),
                )
                .await
                .expect_err("expected a typed refusal");
            assert!(
                matches!(&err, SandboxError::FeatureUnsupported(m)
                         if m.contains("sandbox control directory")),
                "forward={forward}: got {err:?}"
            );
            assert!(
                sink.asked.lock().unwrap().is_empty(),
                "forward={forward}: the sink must not be consulted"
            );
        }
    }

    #[tokio::test]
    async fn destroy_releases_the_agent_listener_even_when_container_state_is_gone() {
        let (backend, _tmp, _store, pass, user, session, cap) = teardown_fixture().await;
        let id = SandboxId(Uuid::new_v4());
        let (_, _, control_dir) = register_live_sandbox(&backend, id, user, session, cap).await;
        let (task, started, dropped) = pending_task_with_flags();
        await_flags(&[&started], "agent listener start").await;
        backend
            .active
            .write()
            .await
            .get_mut(&id)
            .unwrap()
            .agent_task = Some(task);
        backend.destroy(pass, id, "test".into()).await.unwrap();
        await_flags(&[&dropped], "agent listener teardown").await;
        assert!(!control_dir.exists());
    }

    #[tokio::test]
    async fn agent_socket_is_owner_only_and_each_sandbox_gets_a_distinct_listener() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("one");
        let second = temp.path().join("two");
        let a =
            bind_control_socket(&first, &first.join(crate::agent::AGENT_SOCKET_FILENAME)).unwrap();
        let b = bind_control_socket(&second, &second.join(crate::agent::AGENT_SOCKET_FILENAME))
            .unwrap();
        assert_ne!(
            a.local_addr().unwrap().as_pathname(),
            b.local_addr().unwrap().as_pathname()
        );
        for dir in [first, second] {
            assert_eq!(
                std::fs::metadata(dir.join(crate::agent::AGENT_SOCKET_FILENAME))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }

    /// gortyn/3.2 re-review: a transient accept fault must not end the
    /// per-sandbox control listener before the entrypoint's hello. The
    /// descriptors are squeezed to zero free BEFORE the loop starts, so
    /// its spare is vacant and its very first accept meets EMFILE: the
    /// loop must back off and stay alive (the pre-fix loop returned here,
    /// and the sandbox's only door was gone — a retry that returned on
    /// `Backoff` would fail the same way). One freed descriptor then
    /// admits the peer queued before the squeeze, whose oversized length
    /// prefix the handshake refuses at once (the peer reads EOF), and with
    /// the limit restored a valid hello completes the handshake.
    #[tokio::test]
    async fn control_listener_recovers_descriptor_exhaustion_before_the_entrypoint_hello() {
        use std::io::Write as _;
        use tokio::io::AsyncReadExt as _;
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping control descriptor exhaustion: needs nextest process isolation");
            return;
        }
        let (backend, _tmp, _store) = test_backend().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let socket_dir = backend.sandbox_socket_dir.join(sandbox_id.to_string());
        let socket_path = socket_dir.join("daemon.sock");
        let nonce = [0x5au8; 32];
        backend
            .control
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);
        backend
            .attribution
            .register_pid(std::process::id() as i32, sandbox_id)
            .await;
        let listener = bind_control_socket(&socket_dir, &socket_path).unwrap();

        // Queued before the squeeze (a synchronous connect does not yield),
        // with a frame the handshake refuses at once: a length prefix past
        // MAX_FRAME_BYTES.
        let mut queued = std::os::unix::net::UnixStream::connect(&socket_path).unwrap();
        queued.write_all(&u32::MAX.to_be_bytes()).unwrap();
        queued.set_nonblocking(true).unwrap();
        let mut queued = tokio::net::UnixStream::from_std(queued).unwrap();

        let (mut hogs, restore) = crate::test_support::exhaust_descriptors();
        let task = tokio::spawn(run_uds_control_listener_loop(
            listener,
            backend.clone(),
            sandbox_id,
        ));
        // Two exhaustion backoffs' worth of EMFILE on the first accept.
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        assert!(
            !task.is_finished(),
            "EMFILE on the first accept must not end the control listener"
        );
        assert!(
            backend
                .control
                .live_control_channels
                .read()
                .await
                .get(&sandbox_id)
                .is_none(),
            "nothing was accepted, so nothing installed a control channel"
        );

        // One freed descriptor: the queued peer is accepted, refused, dropped.
        drop(hogs.pop().expect("at least one descriptor was consumed"));
        let mut byte = [0u8; 1];
        let n = tokio::time::timeout(std::time::Duration::from_secs(5), queued.read(&mut byte))
            .await
            .expect("the recovered listener reaches the queued peer")
            .unwrap();
        assert_eq!(n, 0, "the refused peer reads EOF");
        assert!(
            !task.is_finished(),
            "a refused handshake keeps the listener waiting for the entrypoint"
        );

        drop(hogs);
        drop(restore);
        let mut conn = Connection::connect(&socket_path).await.unwrap();
        conn.send(&ipc::ClientFrame {
            request_id: 1,
            body: Some(ipc::client_frame::Body::SandboxControlHello(
                ipc::SandboxControlHello {
                    sandbox_id_bytes: sandbox_id.0.as_bytes().to_vec(),
                    nonce: nonce.to_vec(),
                },
            )),
        })
        .await
        .unwrap();
        let resp: ipc::ServerFrame =
            tokio::time::timeout(std::time::Duration::from_secs(5), conn.recv())
                .await
                .expect("the recovered listener answers the hello")
                .unwrap()
                .unwrap();
        assert!(
            matches!(
                resp.body,
                Some(ipc::server_frame::Body::SandboxControlReady(_))
            ),
            "valid hello after recovery should get SandboxControlReady, got {:?}",
            resp.body
        );
        tokio::time::timeout(std::time::Duration::from_secs(5), task)
            .await
            .expect("the loop returns after the handshake")
            .unwrap();
        assert!(
            backend
                .control
                .live_control_channels
                .read()
                .await
                .get(&sandbox_id)
                .is_some(),
            "the handshake installed the live control channel"
        );
    }

    /// gortyn/3.2 re-review: the inference accept loop survives descriptor
    /// exhaustion the same way the agent loop does — the spare descriptor
    /// admits the first queued peer, the second waits through the backoff
    /// instead of being lost with the listener, one freed descriptor
    /// recovers it, and a fresh peer is served afterwards.
    #[tokio::test]
    async fn inference_listener_recovers_descriptor_exhaustion_without_losing_queued_peers() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use tokio::time::{Duration, timeout};
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping inference descriptor exhaustion: needs nextest process isolation");
            return;
        }
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let dir = temp.path().join("s");
        let path = dir.join(crate::inference::INFERENCE_SOCKET_FILENAME);
        let listener = bind_control_socket(&dir, &path).unwrap();
        let (sender, mut receiver) = tokio::sync::mpsc::channel(8);
        let handle = crate::inference::InferenceChannelHandle::new(sender);
        let task = tokio::spawn(run_uds_inference_listener_loop(
            listener,
            handle,
            SandboxId(Uuid::new_v4()),
        ));
        tokio::task::yield_now().await;

        let _first_queued = std::os::unix::net::UnixStream::connect(&path).unwrap();
        let _second_queued = std::os::unix::net::UnixStream::connect(&path).unwrap();
        let (mut hogs, restore) = crate::test_support::exhaust_descriptors();

        let first = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("the reserve admits the first queued peer at exhaustion")
            .expect("transient accept failure must not close the channel");
        assert!(
            std::fs::File::open("/dev/null").is_err(),
            "the reserve is now spent"
        );
        assert!(
            timeout(Duration::from_millis(250), receiver.recv())
                .await
                .is_err(),
            "the second peer waits while no descriptor is free"
        );
        assert!(
            !task.is_finished(),
            "exhaustion must not terminate the inference accept loop"
        );
        drop(hogs.pop().expect("at least one descriptor was consumed"));
        let second = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("one free descriptor recovers the queued peer")
            .expect("the same listener remains open");
        drop(hogs);
        drop(restore);
        let mut fresh = tokio::net::UnixStream::connect(&path).await.unwrap();
        let mut fresh_server = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .unwrap()
            .expect("fresh connection accepted after recovery");
        fresh.write_all(b"f").await.unwrap();
        let mut byte = [0u8; 1];
        timeout(Duration::from_secs(5), fresh_server.read_exact(&mut byte))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&byte, b"f");
        drop((first, second));
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
    }

    /// R17 (repo-correctness hardening): `destroy()` must complete its
    /// host-side teardown even when the libcontainer state is gone.
    ///
    /// Pre-fix, `Container::load` was `?`-propagated, so `destroy()`
    /// returned `Err` having ALREADY taken the `ActiveSandbox` entry
    /// out of the map — before aborting the listener and inference
    /// tasks, removing the control-socket directory, clearing
    /// `pending_nonces`/`pending_credentials`/`live_control_channels`,
    /// or unregistering the PID. A retry then hit the
    /// `None => return Ok(())` arm, so the leak was PERMANENT for the
    /// daemon's lifetime. The trigger is ordinary: the wall-clock
    /// supervisor arm removes the container state dir, and any later
    /// `destroy()` lands here.
    ///
    /// T14 (future/0088): the fixture's `init_pid: 1` makes
    /// `reconcile_kill_target` refuse on any box (pid 1's cgroup is
    /// never this sandbox's), so this destroy signals NOTHING — and the
    /// row must say so: `Orphaned`, not the pre-fix `Killed { 9 }`, and
    /// no `destroy_signalled` hint (no kill was issued).
    #[tokio::test]
    async fn destroy_completes_host_teardown_when_libcontainer_state_is_gone() {
        let (backend, _tmp, _store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let (listener_dropped, inference_dropped, control_dir) =
            register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        assert!(
            !backend.container_root(sandbox_id).exists(),
            "the premise of this test is that libcontainer state is absent"
        );
        let gate = active_gate(&backend, sandbox_id).await;

        backend
            .destroy(pass, sandbox_id, "test".into())
            .await
            .expect("destroy must succeed — a container whose state is gone has nothing to kill");

        assert_host_state_released(
            &backend,
            sandbox_id,
            &listener_dropped,
            &inference_dropped,
            &control_dir,
            "destroy",
        )
        .await;
        assert_eq!(
            row_reason(&backend, sandbox_id).await,
            Some(TerminationReason::Orphaned),
            "nothing was signalled, so the row may not claim a kill"
        );
        assert!(
            !gate.destroy_signalled.load(Ordering::Acquire),
            "no kill was issued, so no reason hint may be set"
        );
    }

    /// The `ExitGate` of a registered sandbox.
    async fn active_gate(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
    ) -> Arc<ExitGate> {
        Arc::clone(
            &backend
                .active
                .read()
                .await
                .get(&sandbox_id)
                .expect("the fixture registered an active sandbox")
                .gate,
        )
    }

    /// The persisted `termination_reason` (`None` while the row is ACTIVE).
    async fn row_reason(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
    ) -> Option<TerminationReason> {
        backend
            .store
            .get_sandbox(sandbox_id)
            .await
            .unwrap()
            .expect("row present")
            .sandbox
            .termination_reason
    }

    /// The kinds of every terminal audit event in the fixture's store —
    /// it holds exactly one sandbox, so the kind filter is unambiguous.
    async fn terminal_event_kinds(backend: &Arc<NativeLinuxBackend>) -> Vec<String> {
        use proxenos_audit::AuditQuery;
        backend
            .audit
            .query(AuditQuery {
                since_sequence: None,
                limit: None,
                event_kind: None,
                actor_user: None,
                actor_session: None,
                actor_task: None,
                actor_sandbox: None,
            })
            .await
            .unwrap()
            .into_iter()
            .filter(|e| {
                e.event_kind == "sandbox.destroyed"
                    || e.event_kind == "sandbox.unexpected_termination"
            })
            .map(|e| e.event_kind)
            .collect()
    }

    /// A second `CapabilityCheckPass` for the fixture's grant — the pass
    /// is single-use, and a retry is a second call.
    async fn second_pass(
        store: &proxenos_store::Store,
        audit: Arc<dyn AuditLog>,
        session: SessionId,
        cap: CapabilityId,
    ) -> CapabilityCheckPass {
        use proxenos_capabilities::{
            CapabilityEngine, CapabilityEngineImpl, CapabilityGrant, CheckContext,
        };
        CapabilityEngineImpl::new(store.pool().clone(), audit)
            .check(
                cap,
                &CapabilityGrant::sandbox_lifecycle_all(),
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session),
                    calling_sandbox: None,
                    operation_summary: "test.destroy-retry".into(),
                },
            )
            .await
            .unwrap()
    }

    /// Injected stop evidence for [`NativeLinuxBackend::destroy_with_stop`]:
    /// a kill that was issued (`Ok`) and an init that is still alive at
    /// the bound, or one observed dead.
    fn container_kill_observed(init_dead: bool) -> StopEvidence {
        StopEvidence {
            target: KillTarget::Container,
            kill: Some(Ok(())),
            init_dead: Ok(init_dead),
        }
    }

    /// Exactly what `create` holds when its pidfd arm runs: the ACTIVE row,
    /// a pending nonce and credentials, and the bundle, container-root and
    /// control dirs. No `active` entry, accept loops, egress registration or
    /// attributed pid: those come after the arm.
    async fn seed_unsupervised_create(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
        owner: UserId,
        session: SessionId,
        cap: CapabilityId,
    ) {
        insert_test_row(backend, sandbox_id, owner, session, cap).await;
        backend
            .control
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, [9u8; 32]);
        backend.control.pending_credentials.write().await.insert(
            sandbox_id,
            PendingCredentials {
                entries: vec![],
                owning_task: None,
            },
        );
        for dir in rollback_dirs(backend, sandbox_id) {
            std::fs::create_dir_all(dir).unwrap();
        }
    }

    /// The bundle, container-root (libcontainer state) and control dirs.
    fn rollback_dirs(backend: &Arc<NativeLinuxBackend>, sandbox_id: SandboxId) -> [PathBuf; 3] {
        [
            backend.bundle_path(sandbox_id),
            backend.container_root(sandbox_id),
            backend.sandbox_socket_dir.join(sandbox_id.to_string()),
        ]
    }

    /// After any rollback: no host-side per-sandbox state (the pending nonce
    /// and credentials included), every dir still on disk, the row ACTIVE,
    /// and no terminal audit event.
    async fn assert_rolled_back_for_reconcile(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
    ) {
        use super::super::NativeSandboxBackend;
        assert_eq!(
            backend.teardown_snapshot(sandbox_id).await,
            super::super::TeardownSnapshot {
                egress_policy: Some(false),
                ..Default::default()
            }
        );
        for dir in rollback_dirs(backend, sandbox_id) {
            assert!(dir.exists(), "{} is reconcile's to remove", dir.display());
        }
        assert_eq!(
            row_reason(backend, sandbox_id).await,
            None,
            "the row stays ACTIVE"
        );
        assert!(terminal_event_kinds(backend).await.is_empty());
    }

    /// owed/release-readiness/t11/03: a rollback whose stop is unconfirmed
    /// keeps the row ACTIVE and every dir — the libcontainer state is what
    /// the next start's reconcile kills a still-running container through.
    #[tokio::test]
    async fn an_unconfirmed_create_rollback_keeps_the_row_and_the_state_for_reconcile() {
        let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        seed_unsupervised_create(&backend, sandbox_id, user, session, cap).await;

        let closed = backend
            .roll_back_unsupervised(sandbox_id, 1, |_, _, _| {
                std::future::ready(container_kill_observed(false))
            })
            .await;

        assert!(!closed);
        assert_rolled_back_for_reconcile(&backend, sandbox_id).await;
    }

    /// owed/release-readiness/t11/03 (#766 review): nothing addressable is
    /// not a death, and this rollback is nobody's request — the row stays
    /// ACTIVE (the wall-clock arm's reading), never destroy's `Orphaned`.
    #[tokio::test]
    async fn an_unaddressable_create_rollback_keeps_the_row_and_the_state_for_reconcile() {
        let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        seed_unsupervised_create(&backend, sandbox_id, user, session, cap).await;

        let closed = backend
            .roll_back_unsupervised(sandbox_id, 1, |_, _, _| {
                std::future::ready(StopEvidence {
                    target: KillTarget::Unprovable,
                    kill: None,
                    init_dead: Ok(false),
                })
            })
            .await;

        assert!(!closed);
        assert_rolled_back_for_reconcile(&backend, sandbox_id).await;
    }

    /// owed/release-readiness/t11/03 (#766 review): with no init pid there is
    /// nothing to observe (`/proc/0` reads as dead), so the rollback never
    /// stops and the row stays ACTIVE.
    #[tokio::test]
    async fn a_zero_pid_create_rollback_observes_nothing_and_keeps_the_row() {
        let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        seed_unsupervised_create(&backend, sandbox_id, user, session, cap).await;

        let closed = backend
            .roll_back_unsupervised(sandbox_id, 0, |_, _, _| async {
                panic!("a zero pid must not reach the stop")
            })
            .await;

        assert!(!closed);
        assert_rolled_back_for_reconcile(&backend, sandbox_id).await;
    }

    #[tokio::test]
    async fn destroy_unreadable_proc_keeps_the_sandbox_active() {
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping descriptor exhaustion: needs nextest process isolation");
            return;
        }
        let (backend, _tmp, store, pass, user, session, cap) = teardown_fixture().await;
        let id = SandboxId(Uuid::new_v4());
        let (listener, inference, dir) =
            register_live_sandbox(&backend, id, user, session, cap).await;
        let gate = active_gate(&backend, id).await;
        // This fixture's PID 1 is never ours. With /proc unavailable the only
        // permitted fallback is the nonexistent UUID-scoped cgroup, not PID 1's.
        assert!(!backend.container_root(id).exists());
        assert!(!PathBuf::from(format!("/sys/fs/cgroup/proxenos/{id}")).exists());
        let (hogs, restore) = crate::test_support::exhaust_descriptors();
        let result = backend.destroy(pass, id, "unreadable proc".into()).await;
        drop(hogs);
        drop(restore);
        assert!(
            matches!(result, Err(SandboxError::Backend(ref e)) if e.contains("could not observe init")),
            "{result:?}"
        );
        assert!(backend.active.read().await.contains_key(&id));
        assert!(!gate.destroy_owns_cleanup.load(Ordering::Acquire));
        assert!(!gate.destroy_signalled.load(Ordering::Acquire));
        assert_eq!(row_reason(&backend, id).await, None);
        assert!(terminal_event_kinds(&backend).await.is_empty());
        assert!(!listener.load(Ordering::SeqCst) && !inference.load(Ordering::SeqCst));
        assert!(dir.exists());

        let retry = second_pass(&store, backend.audit.clone(), session, cap).await;
        backend
            .destroy_with_stop(retry, id, "cleanup".into(), |_, _, _| {
                std::future::ready(container_kill_observed(true))
            })
            .await
            .unwrap();
    }

    /// T15 (future/0088): an UNCONFIRMED destroy records nothing and
    /// keeps everything a retry needs.
    ///
    /// Pre-fix, `destroy()` claimed ownership and tore the host state
    /// down BEFORE the kill, then wrote `Killed { 9 }` whether or not
    /// the init died — a still-running confined payload ended up with no
    /// entry, no row, no lifecycle handle. Now the stop is observed with
    /// the entry intact: a live init at the bound is `Err`, the row stays
    /// ACTIVE, the entry + listeners + control dir + maps are retained,
    /// only the reason hint is set — and the retry (init observed dead)
    /// is the ordinary call, closing the row exactly once.
    ///
    /// Discrimination: with `classify_destroy` forced to `Dead`, the
    /// first call returns `Ok` and terminates the row.
    #[tokio::test]
    async fn destroy_unconfirmed_keeps_the_sandbox_active_and_a_retry_succeeds() {
        use std::sync::atomic::Ordering as AtomicOrdering;

        let (backend, _tmp, store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let (listener_dropped, inference_dropped, control_dir) =
            register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let gate = active_gate(&backend, sandbox_id).await;

        let err = backend
            .destroy_with_stop(pass, sandbox_id, "first".into(), |_, _, _| {
                std::future::ready(container_kill_observed(false))
            })
            .await
            .expect_err("a kill the daemon could not observe landing is not a destroy");
        assert!(
            matches!(&err, SandboxError::Backend(m) if m.contains("unconfirmed")),
            "the error names the ambiguity: {err}"
        );

        assert!(
            backend
                .egress
                .as_ref()
                .unwrap()
                .is_registered(sandbox_id)
                .await,
            "an unconfirmed destroy must retain the live sandbox's egress policy"
        );
        // Nothing recorded, nothing released.
        assert_eq!(row_reason(&backend, sandbox_id).await, None);
        assert!(
            backend
                .store
                .get_sandbox(sandbox_id)
                .await
                .unwrap()
                .expect("row present")
                .sandbox
                .terminated_at
                .is_none(),
            "the row must stay ACTIVE"
        );
        assert!(
            backend.active.read().await.contains_key(&sandbox_id),
            "the ActiveSandbox entry is the retry's addressing"
        );
        assert!(
            !listener_dropped.load(AtomicOrdering::SeqCst)
                && !inference_dropped.load(AtomicOrdering::SeqCst),
            "the accept loops of a possibly-live sandbox must not be aborted"
        );
        assert!(control_dir.exists(), "the control-socket directory stays");
        assert!(
            backend
                .control
                .live_control_channels
                .read()
                .await
                .contains_key(&sandbox_id),
            "the live control channel stays"
        );
        assert!(
            !gate.destroy_owns_cleanup.load(AtomicOrdering::Acquire),
            "no observation, no ownership"
        );
        assert!(
            gate.destroy_signalled.load(AtomicOrdering::Acquire),
            "a kill WAS issued: the supervisor gets the reason hint"
        );
        assert!(
            terminal_event_kinds(&backend).await.is_empty(),
            "no terminal audit event without an observation"
        );

        // The retry: the init is now observed dead.
        let retry = second_pass(&store, backend.audit.clone(), session, cap).await;
        let retry_record = DestroyRecord::new(&retry, "retry".into());
        backend
            .destroy_with_stop(retry, sandbox_id, "retry".into(), |_, _, _| {
                std::future::ready(container_kill_observed(true))
            })
            .await
            .expect("the retry observes the init dead");
        assert_host_state_released(
            &backend,
            sandbox_id,
            &listener_dropped,
            &inference_dropped,
            &control_dir,
            "retried destroy",
        )
        .await;
        assert_eq!(
            row_reason(&backend, sandbox_id).await,
            Some(TerminationReason::Killed { signal: 9 })
        );
        assert!(gate.destroy_owns_cleanup.load(AtomicOrdering::Acquire));
        assert_eq!(
            terminal_event_kinds(&backend).await,
            vec!["sandbox.destroyed".to_string()],
            "exactly one terminal event across the failed call and the retry"
        );
        assert_eq!(
            super::super::destroyed_records(&backend.audit).await,
            vec![retry_record],
            "the destroy that observed the exit audits itself, not the first's record"
        );
    }

    /// T16 (future/0088), ordering A: after an unconfirmed destroy the
    /// SUPERVISOR is the observer, and the hint makes it record
    /// `Killed { 9 }` — the kill destroy issued is what this exit is —
    /// with the ordinary unobserved-exit teardown, audited as the FIRST
    /// destroy whose kill was delivered (owed/release-readiness/t11/06). A
    /// later `destroy()` is then the idempotent no-entry arm: `Ok`, and still
    /// exactly one terminal event.
    ///
    /// Discrimination: with the `destroy_signalled` read removed from
    /// `handle_exited`, the row reads `Graceful`; with `close_with_stop`
    /// leaving no record, the event is `sandbox.unexpected_termination`.
    #[tokio::test]
    async fn supervisor_records_killed_after_an_unconfirmed_destroy() {
        let (backend, _tmp, store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let (listener_dropped, inference_dropped, control_dir) =
            register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let gate = active_gate(&backend, sandbox_id).await;

        let first = DestroyRecord::new(&pass, "first".into());
        let second = second_pass(&store, backend.audit.clone(), session, cap).await;
        for (pass, reason) in [(pass, "first"), (second, "second")] {
            backend
                .destroy_with_stop(pass, sandbox_id, reason.into(), |_, _, _| {
                    std::future::ready(container_kill_observed(false))
                })
                .await
                .expect_err("unconfirmed");
        }

        assert!(
            backend
                .egress
                .as_ref()
                .unwrap()
                .is_registered(sandbox_id)
                .await,
            "policy stays until the supervisor observes the exit"
        );
        supervisor_task::handle_exited_for_test(
            sandbox_id,
            backend.bundle_path(sandbox_id),
            Arc::clone(&gate),
            backend.store.clone(),
            backend.audit.clone(),
            backend.attribution.clone(),
            user,
            backend.host_state(),
            crate::backend::oom_evidence::OomEvidence::NoCgroup,
        )
        .await;

        assert_eq!(
            row_reason(&backend, sandbox_id).await,
            Some(TerminationReason::Killed { signal: 9 }),
            "the supervisor observed the exit destroy's kill caused"
        );
        assert_host_state_released(
            &backend,
            sandbox_id,
            &listener_dropped,
            &inference_dropped,
            &control_dir,
            "supervisor after an unconfirmed destroy",
        )
        .await;
        assert_eq!(
            terminal_event_kinds(&backend).await,
            vec!["sandbox.destroyed".to_string()]
        );
        assert_eq!(
            super::super::destroyed_records(&backend.audit).await,
            vec![first]
        );

        // The operator retries: the entry is gone, so this is the
        // idempotent arm — Ok, nothing appended.
        let retry = second_pass(&store, backend.audit.clone(), session, cap).await;
        backend
            .destroy(retry, sandbox_id, "test".into())
            .await
            .expect("a destroy after the supervisor closed the row is a no-op");
        assert_eq!(terminal_event_kinds(&backend).await.len(), 1);
    }

    /// T16, ordering B: with NO destroy in flight the hint is unset and
    /// the unobserved exit stays `Graceful` (pins the default — no
    /// spurious flag); the destroy that follows is the no-entry arm.
    #[tokio::test]
    async fn supervisor_records_graceful_when_no_destroy_signalled() {
        let (backend, _tmp, _store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let gate = active_gate(&backend, sandbox_id).await;

        supervisor_task::handle_exited_for_test(
            sandbox_id,
            backend.bundle_path(sandbox_id),
            gate,
            backend.store.clone(),
            backend.audit.clone(),
            backend.attribution.clone(),
            user,
            backend.host_state(),
            crate::backend::oom_evidence::OomEvidence::NoCgroup,
        )
        .await;
        assert_eq!(
            row_reason(&backend, sandbox_id).await,
            Some(TerminationReason::Graceful)
        );
        assert!(
            !backend
                .egress
                .as_ref()
                .unwrap()
                .is_registered(sandbox_id)
                .await,
            "supervisor releases policy before the later no-entry destroy can mask a leak"
        );
        backend
            .destroy(pass, sandbox_id, "test".into())
            .await
            .expect("no entry: idempotent Ok");
        assert_eq!(
            terminal_event_kinds(&backend).await,
            vec!["sandbox.unexpected_termination".to_string()]
        );
    }

    /// future/0086: the ordinary (pidfd) exit removes the container's
    /// libcontainer state dir once the init is OBSERVED dead, and keeps it
    /// while the init still reads alive (the `AsyncFd::readable` error arm,
    /// or a recycled pid) — the arm never stops what it did not see die. The
    /// row closes either way: what the arm owns is the row.
    ///
    /// The state dir holds no libcontainer state here, so `Container::load`
    /// fails and only the directory removal runs — the non-fatal shape
    /// `destroy()` copes with (R17).
    ///
    /// Discrimination: with `remove_container_state_once_dead` dropped from
    /// `handle_exited`, the dead-init arm keeps its directory; with the
    /// liveness guard dropped, the live-init arm loses it.
    #[tokio::test]
    async fn an_ordinary_exit_removes_container_state_once_the_init_is_dead() {
        for alive in [false, true] {
            let who = if alive { "live init" } else { "dead init" };
            let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
            let sandbox_id = SandboxId(Uuid::new_v4());
            let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
            let gate = active_gate(&backend, sandbox_id).await;
            let container_root = backend.container_root(sandbox_id);
            std::fs::create_dir_all(&container_root).unwrap();
            std::fs::write(container_root.join("leftover"), b"x").unwrap();

            let mut child = if alive {
                std::process::Command::new("sleep").arg("30").spawn()
            } else {
                std::process::Command::new("true").spawn()
            }
            .expect("spawn the stand-in init");
            let pid = i32::try_from(child.id()).unwrap();
            if !alive {
                // Reaped: `/proc/<pid>` is gone, the ENOENT observation.
                child.wait().unwrap();
            }

            supervisor_task::handle_exited_with_state_for_test(
                sandbox_id,
                backend.bundle_path(sandbox_id),
                gate,
                backend.store.clone(),
                backend.audit.clone(),
                backend.attribution.clone(),
                user,
                backend.host_state(),
                crate::backend::oom_evidence::OomEvidence::NoCgroup,
                pid,
                container_root.clone(),
            )
            .await;
            if alive {
                child.kill().unwrap();
            }
            // A second `wait` on the reaped child returns its cached status.
            child.wait().unwrap();

            assert_eq!(
                row_reason(&backend, sandbox_id).await,
                Some(TerminationReason::Graceful),
                "{who}: the row closes either way"
            );
            assert_eq!(
                container_root.exists(),
                alive,
                "{who}: the state dir goes iff the init was observed dead"
            );
        }
    }

    /// R20 (repo-correctness hardening): an UNOBSERVED container exit
    /// must release the same host-side state `destroy()` releases.
    ///
    /// Pre-fix, `finalize_termination` marked the row terminated,
    /// unregistered the PID and emitted the audit — and cleared NONE of
    /// the rest. The inference accept loop stayed live holding the
    /// sandbox's `InferenceChannelHandle`, the `live_control_channels`
    /// entry stayed installed, the control sockets stayed on disk and
    /// the egress policy stayed registered, for the daemon's lifetime.
    ///
    /// This drives the shared `HostState::teardown` the supervisor's
    /// `finalize_termination` now calls, on the same fixture, so the
    /// two exit paths are asserted against one post-condition.
    #[tokio::test]
    async fn an_unobserved_exit_releases_the_same_host_state_destroy_does() {
        let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let (listener_dropped, inference_dropped, control_dir) =
            register_live_sandbox(&backend, sandbox_id, user, session, cap).await;

        // Through the REAL supervisor path, not the shared helper it
        // calls — the wiring is the half R20 was missing.
        supervisor_task::finalize_termination_for_test(
            sandbox_id,
            backend.bundle_path(sandbox_id),
            backend.store.clone(),
            backend.audit.clone(),
            backend.attribution.clone(),
            user,
            backend.host_state(),
        )
        .await;

        assert_host_state_released(
            &backend,
            sandbox_id,
            &listener_dropped,
            &inference_dropped,
            &control_dir,
            "unobserved exit",
        )
        .await;

        // Idempotent: the two paths race, and whichever arrives second
        // must be a no-op rather than a panic.
        assert!(backend.host_state().teardown(sandbox_id).await.is_none());
    }

    /// The [`ExitGate`]'s whole reason to exist: `destroy()` and the
    /// supervisor's unobserved-exit arm can both decide a sandbox is going
    /// down, and EXACTLY ONE of them may write the terminal row and emit the
    /// terminal audit event.
    ///
    /// The gate's own suite never exercised it: every teardown test drives one
    /// arm at a time, and `finalize_termination_for_test` enters BELOW both
    /// lock acquisitions — so the whole gate could be deleted with the suite
    /// still green. This test holds `cleanup_in_progress` from outside, proves
    /// both arms are parked on it, releases it, and asserts exactly one
    /// terminal audit entry survives.
    ///
    /// Discrimination: with the `destroy_owns_cleanup` recheck removed from
    /// `handle_exited`, the loser proceeds too and the entry count is 2.
    #[tokio::test]
    async fn exit_gate_admits_exactly_one_terminal_writer() {
        use proxenos_audit::AuditQuery;

        let (backend, _tmp, _store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;

        let gate = Arc::clone(
            &backend
                .active
                .read()
                .await
                .get(&sandbox_id)
                .expect("the fixture registered an active sandbox")
                .gate,
        );

        // Hold the gate from OUTSIDE both arms, so neither can start.
        let held = gate.cleanup_in_progress.lock().await;

        let destroy_backend = Arc::clone(&backend);
        let destroyer = tokio::spawn(async move {
            destroy_backend
                .destroy(pass, sandbox_id, "race".into())
                .await
        });
        let sup_backend = Arc::clone(&backend);
        let sup_gate = Arc::clone(&gate);
        let supervisor = tokio::spawn(async move {
            supervisor_task::handle_exited_for_test(
                sandbox_id,
                sup_backend.bundle_path(sandbox_id),
                sup_gate,
                sup_backend.store.clone(),
                sup_backend.audit.clone(),
                sup_backend.attribution.clone(),
                user,
                sup_backend.host_state(),
                crate::backend::oom_evidence::OomEvidence::NoCgroup,
            )
            .await;
        });

        // Neither arm may make progress while the gate is held. Both are
        // parked on the mutex, so `destroy_owns_cleanup` is still unset and
        // the row is still live.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(
            !gate.destroy_owns_cleanup.load(Ordering::Acquire),
            "destroy claimed ownership without holding the gate"
        );
        assert!(
            backend
                .store
                .get_sandbox(sandbox_id)
                .await
                .unwrap()
                .expect("row present")
                .sandbox
                .terminated_at
                .is_none(),
            "a terminal write happened without the gate"
        );
        assert!(!destroyer.is_finished() && !supervisor.is_finished());

        drop(held);
        destroyer.await.unwrap().expect("destroy succeeds");
        supervisor.await.unwrap();

        // Exactly one terminal event, whichever arm won. Pre-gate, both arms
        // ran and appended one each.
        let entries = backend
            .audit
            .query(AuditQuery {
                since_sequence: None,
                limit: None,
                event_kind: None,
                actor_user: None,
                actor_session: None,
                actor_task: None,
                actor_sandbox: None,
            })
            .await
            .unwrap();
        let terminal: Vec<_> = entries
            .iter()
            // The fixture's store holds exactly one sandbox, so the kind
            // filter alone is unambiguous.
            .filter(|e| {
                e.event_kind == "sandbox.destroyed"
                    || e.event_kind == "sandbox.unexpected_termination"
            })
            .collect();
        assert_eq!(
            terminal.len(),
            1,
            "exactly one arm may write the terminal audit event; got {:?}",
            terminal.iter().map(|e| &e.event_kind).collect::<Vec<_>>()
        );
        assert!(
            backend
                .store
                .get_sandbox(sandbox_id)
                .await
                .unwrap()
                .expect("row present")
                .sandbox
                .terminated_at
                .is_some(),
            "the winner must have written the terminal row"
        );
    }

    /// T11 (future/0085): the exit arm samples `memory.events` BEFORE it
    /// waits on the `ExitGate`. A `destroy()` holding the gate can park
    /// the supervisor for as long as its own teardown takes, and the
    /// emptied cgroup does not wait — so a sample taken after the lock
    /// could read a reaped cgroup and record `Graceful` for a real
    /// ceiling kill.
    ///
    /// Shape: the REAL supervisor task over a real pidfd, with a stand-in
    /// cgroup directory whose counter says OOM at exit; the test holds
    /// the gate from outside before the child dies, rewrites the counter
    /// to 0 while the supervisor is parked, then releases the gate.
    ///
    /// Discrimination: with the sample moved back inside `handle_exited`
    /// after the lock, the supervisor reads the rewritten 0 and records
    /// `Graceful`.
    #[tokio::test]
    async fn supervisor_samples_oom_evidence_before_waiting_on_the_exit_gate() {
        use rustix::process::{Pid, PidfdFlags, pidfd_open};

        let (backend, tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let gate = Arc::clone(
            &backend
                .active
                .read()
                .await
                .get(&sandbox_id)
                .expect("the fixture registered an active sandbox")
                .gate,
        );

        // The stand-in cgroup: the counter says OOM at exit time.
        let cgroup = tmp.path().join("cgroup");
        std::fs::create_dir_all(&cgroup).unwrap();
        std::fs::write(cgroup.join("memory.events"), "oom_kill 1\n").unwrap();

        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("spawn the stand-in init");
        let pid = child.id() as i32;
        let pidfd = pidfd_open(Pid::from_raw(pid).unwrap(), PidfdFlags::NONBLOCK).unwrap();

        // Hold the gate BEFORE the supervisor can observe the exit.
        let held = gate.cleanup_in_progress.lock().await;
        supervisor_task::spawn(SupervisorContext {
            sandbox_id,
            init_pid: pid,
            pidfd,
            cgroup_path: cgroup.clone(),
            wall_time: std::time::Duration::from_secs(60),
            container_root: tmp.path().join("container-root"),
            bundle_path: backend.bundle_path(sandbox_id),
            gate: Arc::clone(&gate),
            store: backend.store.clone(),
            audit: backend.audit.clone(),
            attribution: backend.attribution.clone(),
            actor_user: user,
            host: backend.host_state(),
        });
        child.kill().unwrap();
        child.wait().unwrap();
        // The supervisor observes the exit, samples, and parks on the
        // gate; by the time the gate opens the evidence is gone — the
        // shape of a cgroup reaped while the supervisor waited.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        std::fs::write(cgroup.join("memory.events"), "oom_kill 0\n").unwrap();
        drop(held);

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        let reason = loop {
            let row = backend
                .store
                .get_sandbox(sandbox_id)
                .await
                .unwrap()
                .expect("row present");
            if let Some(reason) = row.sandbox.termination_reason {
                break reason;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "the supervisor did not record a termination after the gate opened"
            );
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        };
        assert_eq!(
            reason,
            TerminationReason::MemoryLimitExceeded,
            "the exit arm must sample memory.events before waiting on the gate"
        );
    }

    /// A live stand-in init and its pidfd — the supervisor's observer.
    fn live_init() -> (std::process::Child, i32, OwnedFd) {
        let child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("spawn the stand-in init");
        let pid = i32::try_from(child.id()).unwrap();
        let pidfd = pidfd_open(Pid::from_raw(pid).unwrap(), PidfdFlags::NONBLOCK).unwrap();
        (child, pid, pidfd)
    }

    /// The supervisor context for a fixture sandbox whose init is `pid`; the
    /// wall clock fires after 50 ms.
    fn wall_clock_ctx(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
        user: UserId,
        gate: Arc<ExitGate>,
        pid: i32,
        pidfd: OwnedFd,
    ) -> SupervisorContext {
        SupervisorContext {
            sandbox_id,
            init_pid: pid,
            pidfd,
            cgroup_path: backend.state_dir.join("no-cgroup"),
            wall_time: std::time::Duration::from_millis(50),
            container_root: backend.container_root(sandbox_id),
            bundle_path: backend.bundle_path(sandbox_id),
            gate,
            store: backend.store.clone(),
            audit: backend.audit.clone(),
            attribution: backend.attribution.clone(),
            actor_user: user,
            host: backend.host_state(),
        }
    }

    /// No retry inside a test's window: the observation under test is the
    /// first attempt's.
    fn no_retry(_: u32) -> std::time::Duration {
        std::time::Duration::from_secs(3600)
    }

    /// Yield until `count` reaches `want`, or panic.
    async fn await_count(count: &Arc<std::sync::atomic::AtomicU32>, want: u32, what: &str) {
        for _ in 0..5000 {
            if count.load(Ordering::SeqCst) >= want {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        panic!("timed out waiting for {what}");
    }

    /// Poll the row until it closes, or panic.
    async fn await_row_closed(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
    ) -> TerminationReason {
        for _ in 0..5000 {
            if let Some(reason) = row_reason(backend, sandbox_id).await {
                return reason;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        panic!("the row did not close");
    }

    /// The stop evidence shapes that do NOT observe the init dead, with the
    /// reason the exit observed after them records (#607 R3, delta D1): an
    /// attempt whose kill call RAN (Ok, or an `Err` that may have signalled
    /// part of the cgroup) makes it the wall clock's; only one that addressed
    /// nothing leaves `Graceful`.
    fn unconfirmed_stops() -> [(&'static str, StopEvidence, TerminationReason); 4] {
        [
            (
                "the kill failed",
                StopEvidence {
                    target: KillTarget::Container,
                    kill: Some(Err("EPERM".into())),
                    init_dead: Ok(false),
                },
                TerminationReason::WallClockExceeded,
            ),
            (
                "a live init at the bound",
                container_kill_observed(false),
                TerminationReason::WallClockExceeded,
            ),
            (
                "nothing addressable",
                StopEvidence {
                    target: KillTarget::Unprovable,
                    kill: None,
                    init_dead: Ok(false),
                },
                TerminationReason::Graceful,
            ),
            (
                "/proc unreadable",
                StopEvidence {
                    target: KillTarget::CgroupKill,
                    kill: Some(Err("Too many open files".into())),
                    init_dead: Err("Too many open files (os error 24)".into()),
                },
                TerminationReason::WallClockExceeded,
            ),
        ]
    }

    /// future/0118: a wall-clock stop that is not OBSERVED records nothing and
    /// releases nothing — the row stays ACTIVE and the entry, the listeners,
    /// the control dir, the egress policy and the pidfd observer all survive —
    /// and the exit the pidfd later observes closes the row ONCE: as
    /// `WallClockExceeded` when the attempt issued a signal (its kill call
    /// ran, even with an `Err`), else `Graceful` (#607 R3 + delta D1 — the
    /// mirror of the pin below).
    ///
    /// Pre-fix, `handle_wall_clock` ignored the kill's result and its second
    /// wait, deleted the state and recorded `WallClockExceeded` for an init
    /// that could still be running, leaving no lifecycle handle to retry.
    ///
    /// Discrimination: with `handle_wall_clock` finalizing on an unconfirmed
    /// stop (the old fall-through), every arm's first block is red.
    #[tokio::test]
    async fn an_unconfirmed_wall_clock_stop_keeps_the_sandbox_active() {
        for (shape, evidence, reason) in unconfirmed_stops() {
            let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
            let sandbox_id = SandboxId(Uuid::new_v4());
            let (listener_dropped, inference_dropped, control_dir) =
                register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
            let gate = active_gate(&backend, sandbox_id).await;
            let (mut child, pid, pidfd) = live_init();

            let attempts = Arc::new(std::sync::atomic::AtomicU32::new(0));
            let counted = Arc::clone(&attempts);
            let supervisor = supervisor_task::spawn_with_stop(
                wall_clock_ctx(&backend, sandbox_id, user, Arc::clone(&gate), pid, pidfd),
                move |_, _, _| {
                    counted.fetch_add(1, Ordering::SeqCst);
                    std::future::ready(evidence.clone())
                },
                no_retry,
            );
            await_count(&attempts, 1, "the wall-clock attempt").await;
            // The attempt has released the gate once this lock is ours.
            drop(gate.cleanup_in_progress.lock().await);

            assert_eq!(row_reason(&backend, sandbox_id).await, None, "{shape}");
            assert!(
                backend.active.read().await.contains_key(&sandbox_id),
                "{shape}: the entry is the retry's (and destroy's) addressing"
            );
            assert!(
                backend
                    .egress
                    .as_ref()
                    .unwrap()
                    .is_registered(sandbox_id)
                    .await,
                "{shape}: a possibly-live sandbox keeps its egress policy"
            );
            assert!(
                !listener_dropped.load(Ordering::SeqCst)
                    && !inference_dropped.load(Ordering::SeqCst),
                "{shape}: the accept loops stay"
            );
            assert!(control_dir.exists(), "{shape}: the control dir stays");
            assert!(
                terminal_event_kinds(&backend).await.is_empty(),
                "{shape}: no terminal event without an observation"
            );
            assert!(!supervisor.is_finished(), "{shape}: the observer stays");

            // The init dies; the pidfd observes it.
            child.kill().unwrap();
            child.wait().unwrap();
            assert_eq!(
                await_row_closed(&backend, sandbox_id).await,
                reason,
                "{shape}: the observed exit is the enforcement's only if it signalled"
            );
            supervisor.await.unwrap();
            assert_host_state_released(
                &backend,
                sandbox_id,
                &listener_dropped,
                &inference_dropped,
                &control_dir,
                shape,
            )
            .await;
            assert_eq!(
                terminal_event_kinds(&backend).await,
                vec!["sandbox.unexpected_termination".to_string()],
                "{shape}"
            );
            assert_eq!(attempts.load(Ordering::SeqCst), 1, "{shape}");
        }
    }

    /// future/0118, repeated enforcement: two unconfirmed attempts leave the
    /// sandbox ACTIVE (checked from inside each later attempt), and the third,
    /// which observes the init dead, closes the row exactly once.
    ///
    /// Discrimination: with the old fall-through the row closes at attempt 1
    /// and the in-attempt checks of attempt 2 are red.
    #[tokio::test]
    async fn repeated_wall_clock_attempts_close_the_row_once_on_the_first_observation() {
        let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let (listener_dropped, inference_dropped, control_dir) =
            register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let gate = active_gate(&backend, sandbox_id).await;
        let (mut child, pid, pidfd) = live_init();

        let attempts = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = Arc::clone(&attempts);
        let seen = Arc::clone(&backend);
        let supervisor = supervisor_task::spawn_with_stop(
            wall_clock_ctx(&backend, sandbox_id, user, gate, pid, pidfd),
            move |_, _, _| {
                let n = counted.fetch_add(1, Ordering::SeqCst) + 1;
                let backend = Arc::clone(&seen);
                async move {
                    if n > 1 {
                        assert!(
                            row_reason(&backend, sandbox_id).await.is_none()
                                && backend.active.read().await.contains_key(&sandbox_id),
                            "attempt {n}: the earlier unconfirmed attempt retired the sandbox"
                        );
                    }
                    container_kill_observed(n == 3)
                }
            },
            |_| std::time::Duration::from_millis(20),
        );
        assert_eq!(
            await_row_closed(&backend, sandbox_id).await,
            TerminationReason::WallClockExceeded
        );
        supervisor.await.unwrap();
        assert_eq!(attempts.load(Ordering::SeqCst), 3);
        assert_host_state_released(
            &backend,
            sandbox_id,
            &listener_dropped,
            &inference_dropped,
            &control_dir,
            "the observed third attempt",
        )
        .await;
        assert_eq!(
            terminal_event_kinds(&backend).await,
            vec!["sandbox.unexpected_termination".to_string()]
        );
        child.kill().unwrap();
        child.wait().unwrap();
    }

    /// future/0118 ordering A: after an unconfirmed wall-clock stop, an
    /// operator `destroy()` is the ordinary call — it observes, claims and
    /// records `Killed { 9 }` + `sandbox.destroyed` — and the supervisor's
    /// later observation of the exit is the silent loser. One terminal event.
    ///
    /// Discrimination: with the old fall-through the supervisor has already
    /// retired the entry and the destroy is the no-entry no-op (no
    /// `sandbox.destroyed`).
    #[tokio::test]
    async fn destroy_after_an_unconfirmed_wall_clock_stop_owns_the_row() {
        let (backend, _tmp, _store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let gate = active_gate(&backend, sandbox_id).await;
        let (mut child, pid, pidfd) = live_init();

        let attempts = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = Arc::clone(&attempts);
        let supervisor = supervisor_task::spawn_with_stop(
            wall_clock_ctx(&backend, sandbox_id, user, Arc::clone(&gate), pid, pidfd),
            move |_, _, _| {
                counted.fetch_add(1, Ordering::SeqCst);
                std::future::ready(container_kill_observed(false))
            },
            no_retry,
        );
        await_count(&attempts, 1, "the wall-clock attempt").await;
        drop(gate.cleanup_in_progress.lock().await);

        backend
            .destroy_with_stop(pass, sandbox_id, "operator".into(), |_, _, _| {
                std::future::ready(container_kill_observed(true))
            })
            .await
            .expect("the sandbox the wall clock could not stop is still destroyable");
        child.kill().unwrap();
        child.wait().unwrap();
        supervisor.await.unwrap();

        assert_eq!(
            row_reason(&backend, sandbox_id).await,
            Some(TerminationReason::Killed { signal: 9 })
        );
        assert_eq!(
            terminal_event_kinds(&backend).await,
            vec!["sandbox.destroyed".to_string()],
            "the supervisor's later observation must be the silent loser"
        );
    }

    /// future/0118, nothing addressable: a wall-clock attempt that could signal
    /// nothing (state gone, the pid's cgroup not provably this sandbox's)
    /// records nothing and keeps the row ACTIVE — it saw no death — and the
    /// operator's `destroy()` (the PRODUCTION stop, which reads the same
    /// evidence here: the fixture's entry names pid 1 and no state) closes it
    /// `Orphaned` exactly once; the supervisor's later observation is silent.
    ///
    /// Discrimination: with the old fall-through the attempt itself records
    /// `WallClockExceeded` and the destroy is the no-entry no-op.
    #[tokio::test]
    async fn an_unaddressable_wall_clock_stop_leaves_the_row_to_destroy() {
        let (backend, _tmp, _store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let gate = active_gate(&backend, sandbox_id).await;
        let (mut child, pid, pidfd) = live_init();

        let attempts = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = Arc::clone(&attempts);
        let supervisor = supervisor_task::spawn_with_stop(
            wall_clock_ctx(&backend, sandbox_id, user, Arc::clone(&gate), pid, pidfd),
            move |_, _, _| {
                counted.fetch_add(1, Ordering::SeqCst);
                std::future::ready(StopEvidence {
                    target: KillTarget::Unprovable,
                    kill: None,
                    init_dead: Ok(false),
                })
            },
            no_retry,
        );
        await_count(&attempts, 1, "the wall-clock attempt").await;
        drop(gate.cleanup_in_progress.lock().await);
        assert_eq!(row_reason(&backend, sandbox_id).await, None);
        assert!(backend.active.read().await.contains_key(&sandbox_id));
        assert!(terminal_event_kinds(&backend).await.is_empty());

        backend
            .destroy(pass, sandbox_id, "operator".into())
            .await
            .expect("an unaddressable sandbox is orphaned by destroy");
        child.kill().unwrap();
        child.wait().unwrap();
        supervisor.await.unwrap();
        assert_eq!(
            row_reason(&backend, sandbox_id).await,
            Some(TerminationReason::Orphaned)
        );
        assert_eq!(
            terminal_event_kinds(&backend).await,
            vec!["sandbox.destroyed".to_string()]
        );
    }

    /// #607 R3: a wall-clock attempt that addressed NOTHING (no state, the
    /// cgroup unprovable: no signal) does not make the later exit the wall
    /// clock's. The operator's `destroy()` then issues a kill (Ok) it cannot
    /// confirm, and the exit the pidfd observes after it is that kill's:
    /// `Killed { 9 }`, from the destroy hint.
    ///
    /// Discrimination: keyed on "any failed attempt" (the pre-R3 rule), the
    /// row reads `WallClockExceeded`.
    #[tokio::test]
    async fn an_attempt_that_signalled_nothing_leaves_the_exit_to_the_destroy_hint() {
        let (backend, _tmp, _store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let gate = active_gate(&backend, sandbox_id).await;
        let (mut child, pid, pidfd) = live_init();

        let attempts = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = Arc::clone(&attempts);
        let supervisor = supervisor_task::spawn_with_stop(
            wall_clock_ctx(&backend, sandbox_id, user, Arc::clone(&gate), pid, pidfd),
            move |_, _, _| {
                counted.fetch_add(1, Ordering::SeqCst);
                std::future::ready(StopEvidence {
                    target: KillTarget::Unprovable,
                    kill: None,
                    init_dead: Ok(false),
                })
            },
            no_retry,
        );
        await_count(&attempts, 1, "the wall-clock attempt").await;
        drop(gate.cleanup_in_progress.lock().await);

        backend
            .destroy_with_stop(pass, sandbox_id, "operator".into(), |_, _, _| {
                std::future::ready(container_kill_observed(false))
            })
            .await
            .expect_err("unconfirmed");
        assert!(gate.destroy_signalled.load(Ordering::Acquire));

        child.kill().unwrap();
        child.wait().unwrap();
        supervisor.await.unwrap();
        assert_eq!(
            row_reason(&backend, sandbox_id).await,
            Some(TerminationReason::Killed { signal: 9 }),
            "the only signal delivered was destroy's"
        );
        assert_eq!(
            terminal_event_kinds(&backend).await,
            vec!["sandbox.destroyed".to_string()]
        );
    }

    /// future/0118 ordering B: an unconfirmed `destroy()` first, then the
    /// wall-clock attempt observes the init dead and owns the row
    /// (`WallClockExceeded`); the operator's retry is the no-entry no-op.
    #[tokio::test]
    async fn a_wall_clock_stop_after_an_unconfirmed_destroy_owns_the_row() {
        let (backend, _tmp, store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let gate = active_gate(&backend, sandbox_id).await;
        let (mut child, pid, pidfd) = live_init();

        backend
            .destroy_with_stop(pass, sandbox_id, "operator".into(), |_, _, _| {
                std::future::ready(container_kill_observed(false))
            })
            .await
            .expect_err("unconfirmed");
        let supervisor = supervisor_task::spawn_with_stop(
            wall_clock_ctx(&backend, sandbox_id, user, gate, pid, pidfd),
            |_, _, _| std::future::ready(container_kill_observed(true)),
            no_retry,
        );
        supervisor.await.unwrap();
        assert_eq!(
            row_reason(&backend, sandbox_id).await,
            Some(TerminationReason::WallClockExceeded)
        );

        let retry = second_pass(&store, backend.audit.clone(), session, cap).await;
        backend
            .destroy(retry, sandbox_id, "operator".into())
            .await
            .expect("no entry: idempotent Ok");
        assert_eq!(
            terminal_event_kinds(&backend).await,
            vec!["sandbox.unexpected_termination".to_string()]
        );
        child.kill().unwrap();
        child.wait().unwrap();
    }

    /// future/0118: the PRODUCTION wall-clock stop reads unavailable `/proc`
    /// as unavailable — never as death — so the loop's unconfirmed arm (pinned
    /// above with this evidence shape) is what it reaches. The stand-in init
    /// is not a container and its cgroup is not this sandbox's, so nothing is
    /// signalled; it is alive afterwards.
    #[tokio::test]
    async fn the_production_wall_clock_stop_reads_unavailable_proc_as_unconfirmed() {
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping descriptor exhaustion: needs nextest process isolation");
            return;
        }
        let tmp = tempfile::TempDir::new().unwrap();
        let sandbox_id = SandboxId(Uuid::new_v4());
        let (mut child, pid, _pidfd) = live_init();
        let (hogs, restore) = crate::test_support::exhaust_descriptors();
        let evidence = supervisor_task::wall_clock_stop(pid, tmp.path().join("absent"), sandbox_id)
            .await
            .evidence;
        drop(hogs);
        drop(restore);
        assert!(
            evidence.init_dead.is_err(),
            "unavailable evidence is not death: {evidence:?}"
        );
        assert!(crate::backend::proc_stat::pid_alive(pid).unwrap());
        child.kill().unwrap();
        child.wait().unwrap();
    }

    /// future/0155's documented residual (#607 review R5): when the supervisor
    /// has already observed the exit and closed the row, the create
    /// rollback's close reads no entry (`Ok(false)`) and appends nothing — the
    /// audit log's only terminal event is the supervisor's
    /// `sandbox.unexpected_termination`, for a sandbox whose
    /// `sandbox.created` was refused. Pins the residual 0155 states, through
    /// the same close the rollback runs (`create` itself needs a live
    /// container; its live pin covers the Dead path).
    #[tokio::test]
    async fn a_rollback_after_the_supervisor_won_appends_only_the_supervisors_event() {
        let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let gate = active_gate(&backend, sandbox_id).await;
        supervisor_task::handle_exited_for_test(
            sandbox_id,
            backend.bundle_path(sandbox_id),
            gate,
            backend.store.clone(),
            backend.audit.clone(),
            backend.attribution.clone(),
            user,
            backend.host_state(),
            crate::backend::oom_evidence::OomEvidence::NoCgroup,
        )
        .await;

        let closed = backend
            .close_with_stop(sandbox_id, CloseFor::CreateRollback, |_, _, _| {
                std::future::ready(container_kill_observed(true))
            })
            .await
            .unwrap();
        assert!(
            !closed,
            "the supervisor owned the row; the rollback reads no entry"
        );
        assert_eq!(
            terminal_event_kinds(&backend).await,
            vec!["sandbox.unexpected_termination".to_string()]
        );
    }

    /// Nothing addressable: no libcontainer state, and the pid's cgroup is
    /// not proved to be this sandbox's, so no kill was issued.
    fn unaddressable() -> StopEvidence {
        StopEvidence {
            target: KillTarget::Unprovable,
            kill: None,
            init_dead: Ok(false),
        }
    }

    /// Run `create`'s future/0155 rollback on a registered sandbox (with its
    /// bundle and container-root dirs on disk) over `evidence`, recording
    /// whether the pending nonce and credentials were still there when the
    /// stop ran (`None`: the stop never ran).
    async fn roll_back_failed_append_over(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
        evidence: StopEvidence,
    ) -> (SandboxError, Option<(bool, bool)>) {
        for dir in [
            backend.bundle_path(sandbox_id),
            backend.container_root(sandbox_id),
        ] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let pending_at_stop = Arc::new(std::sync::Mutex::new(None));
        let seen = Arc::clone(&pending_at_stop);
        let nonces = Arc::clone(&backend.control.pending_nonces);
        let credentials = Arc::clone(&backend.control.pending_credentials);
        let err = backend
            .roll_back_failed_append(sandbox_id, "refused", move |_, _, id| async move {
                let pending = (
                    nonces.read().await.contains_key(&id),
                    credentials.read().await.contains_key(&id),
                );
                *seen.lock().unwrap() = Some(pending);
                evidence
            })
            .await;
        let pending = *pending_at_stop.lock().unwrap();
        (err, pending)
    }

    /// owed/release-readiness/t11/07 + #773 review: a rollback that observes
    /// no death claims nothing. The ACTIVE entry stays (the supervisor, the
    /// wall clock and destroy still reach the sandbox; the entry is the
    /// difference from t11/08's entry-less row), the row stays ACTIVE and both
    /// dirs stay; egress is unregistered and the pending handshake forfeited
    /// BEFORE the stop; no terminal event; the caller is told the sandbox may
    /// still be running.
    async fn assert_kept_for_its_supervisor(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
        err: &SandboxError,
        pending_at_stop: Option<(bool, bool)>,
    ) {
        assert!(
            err.to_string().contains(&format!(
                "audit append: refused; sandbox {sandbox_id} may still be running"
            )),
            "{err}"
        );
        assert_eq!(
            pending_at_stop,
            Some((false, false)),
            "the stop must run with the nonce and credentials already forfeited"
        );
        assert!(
            backend.active.read().await.contains_key(&sandbox_id),
            "the entry stays for the supervisor, the wall clock and destroy"
        );
        assert_eq!(row_reason(backend, sandbox_id).await, None, "row ACTIVE");
        for dir in [
            backend.bundle_path(sandbox_id),
            backend.container_root(sandbox_id),
        ] {
            assert!(dir.exists(), "{} was removed", dir.display());
        }
        assert!(
            !backend
                .egress
                .as_ref()
                .expect("fixture wires an egress proxy")
                .is_registered(sandbox_id)
                .await,
            "a sandbox nobody holds keeps no network"
        );
        assert!(
            !backend
                .control
                .pending_nonces
                .read()
                .await
                .contains_key(&sandbox_id),
            "the pending nonce was kept"
        );
        assert!(
            !backend
                .control
                .pending_credentials
                .read()
                .await
                .contains_key(&sandbox_id),
            "the pending credentials were kept"
        );
        assert!(terminal_event_kinds(backend).await.is_empty());
    }

    /// owed/release-readiness/t11/07: nothing addressable is not a death, and
    /// this rollback is nobody's request — it keeps the sandbox for its
    /// supervisor (the wall-clock arm's reading), never destroy's `Orphaned`.
    #[tokio::test]
    async fn an_unaddressable_create_rollback_keeps_the_sandbox_for_its_supervisor() {
        let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;

        let (err, pending_at_stop) =
            roll_back_failed_append_over(&backend, sandbox_id, unaddressable()).await;

        assert_kept_for_its_supervisor(&backend, sandbox_id, &err, pending_at_stop).await;
    }

    /// future/0155 + #773 review: an Unconfirmed rollback stop keeps the
    /// sandbox the same way, its pending handshake forfeited before the stop.
    #[tokio::test]
    async fn an_unconfirmed_create_rollback_keeps_the_sandbox_for_its_supervisor() {
        let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;

        let (err, pending_at_stop) =
            roll_back_failed_append_over(&backend, sandbox_id, container_kill_observed(false))
                .await;

        assert_kept_for_its_supervisor(&backend, sandbox_id, &err, pending_at_stop).await;
    }

    /// future/0155: an observed death closes the row `Killed { 9 }` with no
    /// terminal event, and the caller reads the bare audit error.
    #[tokio::test]
    async fn an_observed_create_rollback_closes_the_row_and_says_only_the_audit_error() {
        let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;

        let (err, _) =
            roll_back_failed_append_over(&backend, sandbox_id, container_kill_observed(true)).await;

        assert_eq!(err.to_string(), "backend error: audit append: refused");
        assert_eq!(
            row_reason(&backend, sandbox_id).await,
            Some(TerminationReason::Killed { signal: 9 })
        );
        assert!(!backend.active.read().await.contains_key(&sandbox_id));
        assert!(terminal_event_kinds(&backend).await.is_empty());
    }

    /// owed/release-readiness/t11/07: the same evidence through an operator
    /// destroy still orphans — the row `Orphaned`, the entry and both dirs
    /// gone, `sandbox.destroyed` appended (destroy is byte-unchanged).
    #[tokio::test]
    async fn an_unaddressable_destroy_still_orphans_beside_the_rollback() {
        let (backend, _tmp, _store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let dirs = [
            backend.bundle_path(sandbox_id),
            backend.container_root(sandbox_id),
        ];
        for dir in &dirs {
            std::fs::create_dir_all(dir).unwrap();
        }

        backend
            .destroy_with_stop(pass, sandbox_id, "op".into(), |_, _, _| {
                std::future::ready(unaddressable())
            })
            .await
            .expect("an unaddressable destroy orphans and returns Ok");

        assert_eq!(
            row_reason(&backend, sandbox_id).await,
            Some(TerminationReason::Orphaned)
        );
        assert!(!backend.active.read().await.contains_key(&sandbox_id));
        for dir in &dirs {
            assert!(!dir.exists(), "{} was kept", dir.display());
        }
        assert_eq!(
            terminal_event_kinds(&backend).await,
            vec!["sandbox.destroyed".to_string()]
        );
    }

    /// #607 delta D2 / future/0238: a terminal-row write that fails AFTER the
    /// close observed the stop and claimed the row returns the distinct error
    /// ("stopped but its terminal row could not be written", never
    /// "unconfirmed"), logs one ERROR, and leaves the row ACTIVE with no entry
    /// — and a retried destroy then returns `Ok(())` without closing it (the
    /// 0238 residual, pinned as it stands). Also no `sandbox.destroyed`.
    ///
    /// Discrimination: with the `row_write_failed` mapping replaced by the
    /// bare `?`, the error is the store's own text and no ERROR is logged.
    #[tokio::test]
    async fn a_failed_row_write_after_an_observed_stop_says_so_and_a_retry_cannot_close_it() {
        let (backend, _tmp, store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        crate::test_support::refuse_sandbox_row_updates(backend.store.pool_for_test()).await;

        use tracing::instrument::WithSubscriber as _;
        let events = Arc::new(crate::test_support::SandboxEvents::for_target(
            "proxenos_sandbox::backend",
        ));
        let err = backend
            .destroy_with_stop(pass, sandbox_id, "op".into(), |_, _, _| {
                std::future::ready(container_kill_observed(true))
            })
            .with_subscriber(events.clone())
            .await
            .expect_err("the row write was refused");
        let errors: Vec<String> = events
            .fields_for(tracing::Level::ERROR, &sandbox_id.to_string())
            .into_iter()
            .filter_map(|f| f.get("message").cloned())
            .collect();
        assert!(
            err.to_string()
                .contains("is stopped but its terminal row could not be written"),
            "{err}"
        );
        assert!(!err.to_string().contains("unconfirmed"), "{err}");
        assert_eq!(
            errors
                .iter()
                .filter(|m| m.contains("terminal row write failed"))
                .count(),
            1,
            "one ERROR: {errors:?}"
        );
        assert_eq!(row_reason(&backend, sandbox_id).await, None, "row ACTIVE");
        assert!(!backend.active.read().await.contains_key(&sandbox_id));

        let retry = second_pass(&store, backend.audit.clone(), session, cap).await;
        backend
            .destroy(retry, sandbox_id, "op".into())
            .await
            .expect("future/0238 residual: the no-entry arm returns Ok(())");
        assert_eq!(row_reason(&backend, sandbox_id).await, None);
        assert!(terminal_event_kinds(&backend).await.is_empty());
    }

    /// future/0238, the supervisor's side: a sandbox that ends by itself while
    /// the store refuses the terminal row leaves the row ACTIVE, and one ERROR
    /// says so. The terminal event is appended all the same.
    ///
    /// Discrimination: with the write's error dropped, no ERROR is logged.
    #[tokio::test]
    async fn a_supervisors_failed_row_write_says_so() {
        let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        let gate = active_gate(&backend, sandbox_id).await;
        crate::test_support::refuse_sandbox_row_updates(backend.store.pool_for_test()).await;
        let events = Arc::new(crate::test_support::SandboxEvents::for_target(
            "proxenos_sandbox::backend",
        ));
        let _subscriber = tracing::subscriber::set_default(events.clone());
        let supervisor = supervisor_at_its_end(&backend, sandbox_id, user, gate, false);
        events.await_the_last_row_write(sandbox_id).await;
        supervisor.await.unwrap();
        assert_eq!(row_reason(&backend, sandbox_id).await, None, "row ACTIVE");
        assert_eq!(
            terminal_event_kinds(&backend).await,
            vec!["sandbox.unexpected_termination".to_string()]
        );
    }

    /// The production supervisor of a sandbox that ends now: its init has
    /// exited, or its wall clock runs out and the stop sees the init dead.
    fn supervisor_at_its_end(
        backend: &Arc<NativeLinuxBackend>,
        sandbox_id: SandboxId,
        user: UserId,
        gate: Arc<ExitGate>,
        by_wall_clock: bool,
    ) -> tokio::task::JoinHandle<()> {
        let (mut child, pid, pidfd) = live_init();
        let mut ctx = wall_clock_ctx(backend, sandbox_id, user, gate, pid, pidfd);
        if !by_wall_clock {
            ctx.wall_time = std::time::Duration::from_secs(60);
            child.kill().unwrap();
            child.wait().unwrap();
        }
        // In the wall clock's case the stop ends the init, so that no exit is
        // seen before it.
        let stop = move |_, _, _| {
            child.kill().unwrap();
            child.wait().unwrap();
            std::future::ready(container_kill_observed(true))
        };
        supervisor_task::spawn_with_stop(ctx, stop, crate::test_support::row_retry)
    }

    /// A row that a new try writes has its terminal event in the audit log: the
    /// event that the log did not take goes first.
    #[tokio::test]
    async fn a_supervisors_late_row_waits_for_its_event() {
        for event_too in [true, false] {
            let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
            let id = SandboxId(Uuid::new_v4());
            let _ = register_live_sandbox(&backend, id, user, session, cap).await;
            let gate = active_gate(&backend, id).await;
            crate::test_support::a_row_waits_for_its_event(
                &backend.store,
                &*backend.audit,
                id,
                event_too,
                async { drop(supervisor_at_its_end(&backend, id, user, gate, false)) },
            )
            .await;
        }
    }

    /// future/0238, the supervisor's side: a terminal row that the store
    /// refuses once is written by a new try, after an exit and after the wall
    /// clock's stop.
    #[tokio::test]
    async fn a_supervisor_writes_a_refused_row_later() {
        for (by_wall_clock, want) in [
            (false, TerminationReason::Graceful),
            (true, TerminationReason::WallClockExceeded),
        ] {
            let (backend, _tmp, _store, _pass, user, session, cap) = teardown_fixture().await;
            let sandbox_id = SandboxId(Uuid::new_v4());
            let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
            let gate = active_gate(&backend, sandbox_id).await;
            crate::test_support::refuse_sandbox_row_updates(backend.store.pool_for_test()).await;
            let supervisor =
                supervisor_at_its_end(&backend, sandbox_id, user, gate.clone(), by_wall_clock);
            let reason = crate::test_support::a_row_is_written_late(
                &backend.store,
                &*backend.audit,
                &gate,
                sandbox_id,
            )
            .await;
            assert_eq!(reason, want);
            supervisor.await.unwrap();
        }
    }

    /// #607 P4 item 9 / future/0238: the native-Linux Unaddressable arm's
    /// row-write failure says what the row was claimed on — "orphaned
    /// (nothing addressable, no stop issued)", never "stopped" — logs one
    /// ERROR, and leaves the row ACTIVE with no terminal event. The fixture's
    /// entry names pid 1 with no libcontainer state, so the PRODUCTION stop is
    /// Unprovable on any box (the shape `destroy_completes_host_teardown_when_libcontainer_state_is_gone`
    /// relies on).
    ///
    /// Discrimination: with the `row_write_failed` mapping replaced by the
    /// bare `?`, the error is the store's own text and no ERROR is logged.
    #[tokio::test]
    async fn a_failed_row_write_after_an_unaddressable_destroy_says_orphaned() {
        let (backend, _tmp, _store, pass, user, session, cap) = teardown_fixture().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let _ = register_live_sandbox(&backend, sandbox_id, user, session, cap).await;
        crate::test_support::refuse_sandbox_row_updates(backend.store.pool_for_test()).await;

        use tracing::instrument::WithSubscriber as _;
        let events = Arc::new(crate::test_support::SandboxEvents::for_target(
            "proxenos_sandbox::backend",
        ));
        let err = backend
            .destroy(pass, sandbox_id, "op".into())
            .with_subscriber(events.clone())
            .await
            .expect_err("the row write was refused");
        let text = err.to_string();
        assert!(
            text.contains(
                "is orphaned (nothing addressable, no stop issued) but its terminal row could \
                 not be written"
            ),
            "{text}"
        );
        assert!(!text.contains("stopped"), "{text}");
        let errors: Vec<String> = events
            .fields_for(tracing::Level::ERROR, &sandbox_id.to_string())
            .into_iter()
            .filter_map(|f| f.get("message").cloned())
            .collect();
        assert_eq!(
            errors
                .iter()
                .filter(|m| m.contains("terminal row write failed"))
                .count(),
            1,
            "one ERROR: {errors:?}"
        );
        assert_eq!(row_reason(&backend, sandbox_id).await, None, "row ACTIVE");
        assert!(terminal_event_kinds(&backend).await.is_empty());
    }

    /// #607 review: the SIGTERM grace runs only when a SIGTERM was sent. With
    /// the libcontainer state gone nothing is signalled, and an attempt holds
    /// the `ExitGate` — a state-absent sandbox retried at the cap must not
    /// spend `WALL_CLOCK_GRACE` of it waiting for nothing. The stand-in init's
    /// cgroup is not this sandbox's, so the stop is Unaddressable at once.
    ///
    /// Discrimination: with the grace unconditional the stop takes 5 s.
    #[tokio::test]
    async fn the_wall_clock_grace_waits_only_after_a_sigterm() {
        let tmp = tempfile::TempDir::new().unwrap();
        let (mut child, pid, _pidfd) = live_init();
        let started = std::time::Instant::now();
        let attempt = supervisor_task::wall_clock_stop(
            pid,
            tmp.path().join("absent"),
            SandboxId(Uuid::new_v4()),
        )
        .await;
        let evidence = attempt.evidence;
        let took = started.elapsed();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(evidence.target, KillTarget::Unprovable, "{evidence:?}");
        assert!(!attempt.sigterm_issued, "no state, so no SIGTERM");
        assert!(
            took < std::time::Duration::from_secs(2),
            "no SIGTERM was sent, so no grace: took {took:?}"
        );
    }

    /// ADR 0007 security property: the per-sandbox control listener
    /// accepts ONLY the `SandboxControlHello` handshake. An
    /// `OpenSession` first frame is rejected and installs no live
    /// control channel; a valid hello completes the handshake. This is
    /// what makes in-sandbox code structurally unable to obtain a daemon
    /// session over its bind-mounted socket — it can never reach an
    /// `OpenSession`-speaking listener.
    #[tokio::test]
    async fn per_sandbox_listener_is_control_channel_only() {
        let (backend, _tmp, _store) = test_backend().await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let socket_dir = backend.sandbox_socket_dir.join(sandbox_id.to_string());
        let socket_path = socket_dir.join("daemon.sock");

        // The test process is the "entrypoint": SO_PEERCRED on the
        // loopback connection reports this pid, so register it (and the
        // nonce) for the handshake's two checks.
        let nonce = [0x5au8; 32];
        backend
            .control
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);
        backend
            .attribution
            .register_pid(std::process::id() as i32, sandbox_id)
            .await;

        let listener = bind_control_socket(&socket_dir, &socket_path).unwrap();
        let task = tokio::spawn(run_uds_control_listener_loop(
            listener,
            backend.clone(),
            sandbox_id,
        ));

        // 1. OpenSession on the per-sandbox socket is rejected; no live
        //    control channel is installed (the security property).
        {
            let mut conn = Connection::connect(&socket_path).await.unwrap();
            conn.send(&ipc::ClientFrame {
                request_id: 1,
                body: Some(ipc::client_frame::Body::OpenSession(
                    ipc::OpenSessionRequest {
                        client_name: "in-sandbox".into(),
                        client_version: "0".into(),
                        client_host: "sbx".into(),
                    },
                )),
            })
            .await
            .unwrap();
            let resp: ipc::ServerFrame = conn.recv().await.unwrap().unwrap();
            assert!(
                matches!(resp.body, Some(ipc::server_frame::Body::Error(_))),
                "OpenSession should be rejected with an Error, got {:?}",
                resp.body
            );
            assert!(
                backend
                    .control
                    .live_control_channels
                    .read()
                    .await
                    .get(&sandbox_id)
                    .is_none(),
                "a rejected OpenSession must not install a control channel"
            );
        }

        // 2. A valid SandboxControlHello completes the handshake — the
        //    loop returns and a live control channel is installed.
        {
            let mut conn = Connection::connect(&socket_path).await.unwrap();
            conn.send(&ipc::ClientFrame {
                request_id: 2,
                body: Some(ipc::client_frame::Body::SandboxControlHello(
                    ipc::SandboxControlHello {
                        sandbox_id_bytes: sandbox_id.0.as_bytes().to_vec(),
                        nonce: nonce.to_vec(),
                    },
                )),
            })
            .await
            .unwrap();
            let resp: ipc::ServerFrame = conn.recv().await.unwrap().unwrap();
            assert!(
                matches!(
                    resp.body,
                    Some(ipc::server_frame::Body::SandboxControlReady(_))
                ),
                "valid hello should get SandboxControlReady, got {:?}",
                resp.body
            );
            // Await the loop's return so the channel-install (which the
            // backend does after sending Ready) is deterministically
            // visible before we assert on it.
            let joined = tokio::time::timeout(std::time::Duration::from_secs(2), task).await;
            assert!(joined.is_ok(), "listener loop should exit after handshake");
            assert!(
                backend
                    .control
                    .live_control_channels
                    .read()
                    .await
                    .get(&sandbox_id)
                    .is_some(),
                "successful handshake must install a control channel"
            );
        }
    }
}
