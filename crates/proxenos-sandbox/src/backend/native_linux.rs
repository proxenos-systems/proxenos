// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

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
use crate::backend::control_channel::{ActiveExec, LiveControlChannel, sha256_argv_hash};
use crate::backend::gate::ExitGate;
use crate::backend::oci_spec::{BuildContext, build_spec};
use crate::backend::supervisor_task::{self, SupervisorContext};
use crate::egress::EgressProxy;
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecutionReport, Signal};
use crate::record::SandboxRecord;
use crate::sandbox::{Sandbox, SandboxKind, TerminationReason};
use crate::spec::{EnvEntry, EnvValue, Mount, NetworkingMode, SandboxKindRequest, SandboxSpec};
use crate::store::SandboxStore;
use crate::supervisor::{SandboxControlHello, SandboxSupervisor};
use async_trait::async_trait;
use libcontainer::container::Container;
use libcontainer::container::builder::ContainerBuilder;
use libcontainer::syscall::syscall::SyscallType;
use proxenos_audit::AuditLog;
use proxenos_capabilities::{CapabilityCheckPass, CredentialOperation};
use proxenos_credentials::Broker;
use proxenos_ipc::Connection;
use proxenos_proto::audit::{
    SandboxCreatedPayload, SandboxDestroyedPayload, SandboxExecCompletedPayload,
    SandboxExecFailedPayload, SandboxExecStartedPayload, SandboxSignalSentPayload,
};
use proxenos_proto::ipc::{self, ServerFrame, server_frame};
use proxenos_proto::sandbox_control::{
    ExecRequest as ScExecRequest, SandboxControlFrame, SignalRequest as ScSignalRequest,
    sandbox_control_frame::Body as ScfBody,
};
use proxenos_types::{CapabilityId, HandleId, SandboxId, SessionId, TaskId, UserId};
use rustix::process::{Pid, PidfdFlags, pidfd_open};
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use time::OffsetDateTime;
use tokio::net::UnixListener;
use tokio::sync::{RwLock, mpsc, oneshot};
use tokio::task::JoinHandle;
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

/// One `EnvValue::Credential` entry from the spec, deferred to
/// post-handshake delivery (H.3 of v1-prelim-housekeeping). The
/// `create()` path no longer resolves credentials inline — the
/// resolved bytes formerly flowed through `oci_spec::Spec.process.env`
/// and config.json on tmpfs, leaving daemon-heap copies that
/// outlived the create() frame. Credentials are now resolved AFTER
/// the entrypoint completes its handshake and sent via a
/// `CredentialEnv` control-channel frame.
#[derive(Debug, Clone)]
struct PendingCredentialEntry {
    name: String,
    handle_id: HandleId,
    operation: CredentialOperation,
}

/// Per-sandbox pending credential set held until handshake. Keyed
/// by `SandboxId` in `NativeLinuxBackend::pending_credentials`. The
/// `owning_task` is the same across all entries for a given
/// `create()` call.
#[derive(Debug, Clone)]
struct PendingCredentials {
    owning_task: Option<TaskId>,
    entries: Vec<PendingCredentialEntry>,
}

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
struct ActiveSandbox {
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
    /// Path of this sandbox's control socket, unlinked by `destroy()`.
    control_socket_path: PathBuf,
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
    broker: Arc<dyn Broker>,
    egress: Option<Arc<EgressProxy>>,
    egress_socket_path: Option<PathBuf>,
    inference: Option<Arc<dyn crate::inference::InferenceConnectionSink>>,
    active: Arc<RwLock<HashMap<SandboxId, ActiveSandbox>>>,
    /// Pending-nonce table: `create()` populates an entry here
    /// before libcontainer's start; `accept_control_handshake`
    /// looks up the entry, bytewise-compares against the inbound
    /// hello, and removes on match. Never persisted to disk —
    /// daemon restarts forfeit pending sandboxes via reconcile.
    pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    /// Pending credential resolutions deferred from `create()` to
    /// post-handshake delivery (H.3 of v1-prelim-housekeeping). For
    /// each `EnvValue::Credential` entry on the spec, `create()`
    /// records the `(name, handle_id, operation)` triple here
    /// instead of calling the broker; `accept_control_handshake`
    /// resolves each via `Broker::use_handle_from_sandbox` AFTER
    /// the entrypoint's handshake completes and ships them in a
    /// `CredentialEnv` control-channel frame. Daemon restarts
    /// forfeit pending entries the same way `pending_nonces` does.
    pending_credentials: Arc<RwLock<HashMap<SandboxId, PendingCredentials>>>,
    /// Active control-channel state per sandbox. Populated by
    /// `accept_control_handshake` after handshake; consulted by
    /// `exec_in`/`signal`. Cleared by `destroy()` and by the
    /// supervisor task when the init exits.
    live_control_channels: Arc<RwLock<HashMap<SandboxId, LiveControlChannel>>>,
    /// Monotonically-increasing exec_id allocator. Wraps after
    /// 2^63 execs in a single daemon process — academic.
    next_exec_id: Arc<AtomicI64>,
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
            sandbox_socket_dir: deps.sandbox_socket_dir,
            store: deps.store,
            audit: deps.audit,
            attribution: deps.attribution,
            broker: deps.broker,
            egress: deps.egress,
            egress_socket_path: deps.egress_socket_path,
            inference: deps.inference,
            active: Arc::new(RwLock::new(HashMap::new())),
            pending_nonces: Arc::new(RwLock::new(HashMap::new())),
            pending_credentials: Arc::new(RwLock::new(HashMap::new())),
            live_control_channels: Arc::new(RwLock::new(HashMap::new())),
            next_exec_id: Arc::new(AtomicI64::new(1)),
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
        let mut out = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write;
            write!(&mut out, "{b:02x}").expect("write to String");
        }
        Ok((out, bytes))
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
        network_policy_cap: Option<CapabilityId>,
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
        // ADR 0007: this sandbox's dedicated control-channel socket. It
        // lives in a PER-SANDBOX directory whose contents are bind-mounted
        // into the sandbox at /run/proxenos, so the socket appears at
        // /run/proxenos/daemon.sock. We bind the directory, not the socket
        // file, because youki 0.6.0 cannot bind-mount a socket: its
        // `is_file()` check routes a socket source down the
        // directory-creation path and then bind-mounts the socket onto a
        // dir, which the kernel rejects with EINVAL. A directory bind has
        // no such problem.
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

        // v1.0/3.4: youki 0.6.0 cannot bind-mount a socket FILE (the same
        // EINVAL wall daemon.sock hit), so the shared egress proxy socket
        // can't ride in on its own bind. Instead, hard-link it into this
        // sandbox's control directory — which the `DaemonSocket` mount
        // already directory-bind-mounts onto `/run/proxenos` — so the
        // link surfaces at `/run/proxenos/egress.sock` for the in-guest
        // relay to dial (a hard link is another dir entry for the same
        // socket inode, so connecting through it reaches the daemon's
        // listener). Done BEFORE start_container so the link exists when
        // libcontainer performs the directory bind; the RO bind doesn't
        // block this host-side create, and the relay only connects (never
        // writes). Source and link are both under `${state_dir}` (one
        // filesystem, so no EXDEV). Destroy's `remove_dir_all` of the
        // control dir carries the link away. See docs/future/0010.
        if matches!(spec.networking, NetworkingMode::DnsAllowList(_)) {
            if let Some(egress_src) = self.egress_socket_path.as_deref() {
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
        let inference_listener =
            if self.inference.is_some() && spec.mounts.contains(&Mount::InferenceSocket) {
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

        let now = OffsetDateTime::now_utc();

        // 4.4c-1: register the nonce in the pending-nonces table
        // BEFORE start_container, so a fast-handshaking entrypoint
        // doesn't race the insert. The entry is removed on a
        // successful handshake (and unconditionally cleared if the
        // sandbox terminates without a handshake).
        self.pending_nonces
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
            self.pending_credentials.write().await.insert(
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
        let init_pid =
            match Self::start_container(sandbox_id, &bundle_path, &container_root, self.host_uid) {
                Ok(pid) => pid,
                Err(err) => {
                    let _ = std::fs::remove_dir_all(&bundle_path);
                    let _ = std::fs::remove_dir_all(&container_root);
                    let _ = std::fs::remove_dir_all(&control_socket_dir);
                    self.pending_nonces.write().await.remove(&sandbox_id);
                    self.pending_credentials.write().await.remove(&sandbox_id);
                    return Err(err);
                }
            };

        // Persist the SandboxRecord with `backend_handle` populated
        // so `reconcile_at_startup` can find this PID after a
        // daemon restart. If insert fails post-start, we have a
        // running container with no row — best-effort tear it down.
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
            backend_handle: Some(init_pid.to_string()),
            effective_cpu_millicores: spec.limits.cpu_millicores,
            label: spec.label.clone(),
            network_policy_capability_id: network_policy_cap,
            network_policy_blob: crate::codec::encode_network_policy_blob(&spec.networking),
        };
        if let Err(insert_err) = self.store.insert_sandbox(&record).await {
            // Best-effort: kill the just-started container before
            // returning the insert error.
            if let Ok(mut c) = Container::load(container_root.clone()) {
                let _ = c.kill(
                    libcontainer::signal::Signal::try_from("SIGKILL").unwrap(),
                    true,
                );
                let _ = c.delete(true);
            }
            let _ = std::fs::remove_dir_all(&bundle_path);
            let _ = std::fs::remove_dir_all(&container_root);
            let _ = std::fs::remove_dir_all(&control_socket_dir);
            self.pending_nonces.write().await.remove(&sandbox_id);
            self.pending_credentials.write().await.remove(&sandbox_id);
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
        let pid_handle = Pid::from_raw(init_pid)
            .ok_or_else(|| SandboxError::Backend("init pid is zero".into()))?;
        let pidfd: OwnedFd = pidfd_open(pid_handle, PidfdFlags::NONBLOCK)
            .map_err(|e| SandboxError::Backend(format!("pidfd_open: {e}")))?;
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
        let gate = Arc::new(ExitGate::default());
        let active = ActiveSandbox {
            bundle_path: bundle_path.clone(),
            container_root: container_root.clone(),
            init_pid,
            gate: gate.clone(),
            listener_task,
            inference_task,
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
        // spec's requested policy (`network_policy_cap`), NOT the
        // `SandboxLifecycle` `pass`. The proxy re-checks it as a
        // `NetworkPolicy` grant on every connection, so the allow path
        // now passes (the deny path was already live in 3.4/3.5). The
        // gate guarantees `Some` whenever `networking` is `DnsAllowList`,
        // so an absent cap here is a gate bug, not a runtime condition.
        if let (Some(egress), NetworkingMode::DnsAllowList(policy)) =
            (&self.egress, &spec.networking)
        {
            let np_cap = network_policy_cap
                .expect("DnsAllowList sandbox reached create without a network-policy capability");
            egress
                .register_sandbox_policy(sandbox_id, policy.clone(), np_cap, by_session, None)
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
        });

        // 4.4d: drop the disk-resident credential copy. libcontainer
        // has loaded the spec into its internal state under
        // `container_root`; `Container::load` reads from there, NOT
        // the bundle, so `config.json` is no longer needed. Best-
        // effort — failure leaves a tmpfs-resident plaintext copy
        // until the supervisor or destroy() removes the bundle on
        // termination.
        let _ = std::fs::remove_file(bundle_path.join("config.json"));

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
            proxenos_audit::build_event(payload, Some(owner), Some(by_session), owning_task, None);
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
        host_uid: u32,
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
        let use_systemd = host_uid != 0;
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
    ///
    /// Run a command inside an existing sandbox (4.4c-1).
    ///
    /// Allocates an exec_id, sends an `ExecRequest` frame on the
    /// sandbox's live control channel, then waits for the matching
    /// `ExitFrame`. Stdout/stderr arrive as `ExecOutput` chunks
    /// (routed by `LiveControlChannel`'s owner task into per-exec
    /// mpsc channels) and are accumulated into the returned
    /// [`ExecutionReport`].
    ///
    /// Capability check: the `pass` must authorize a
    /// [`proxenos_capabilities::CapabilityGrant::SandboxExec`]
    /// covering this sandbox. The dispatch layer is responsible
    /// for the engine.check call before invoking us; this method
    /// does not re-check (the engine.check return value is the
    /// proof).
    ///
    /// Errors:
    /// - `SandboxError::NotFound` if no live control channel is
    ///   installed for `sandbox_id` (handshake not yet complete or
    ///   sandbox terminated).
    /// - `SandboxError::Backend` on connection / channel failures.
    pub async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError> {
        let exec_id = self.next_exec_id.fetch_add(1, Ordering::Relaxed);
        let argv_hash = sha256_argv_hash(&command.argv);
        let wall_time_ms = command.wall_time.as_millis() as u64;

        // Register active-exec slot BEFORE sending the request.
        let (sender, mut stdout_rx, mut stderr_rx, exit_rx) = {
            let channels = self.live_control_channels.read().await;
            let Some(ch) = channels.get(&sandbox_id) else {
                return Err(SandboxError::NotFound);
            };
            let (stdout_tx, stdout_rx) = mpsc::channel::<Vec<u8>>(16);
            let (stderr_tx, stderr_rx) = mpsc::channel::<Vec<u8>>(16);
            let (exit_tx, exit_rx) = oneshot::channel();
            ch.active_execs.lock().await.insert(
                exec_id,
                ActiveExec {
                    stdout_tx,
                    stderr_tx,
                    exit_tx: Some(exit_tx),
                },
            );
            (ch.outgoing.clone(), stdout_rx, stderr_rx, exit_rx)
        };

        // sandbox.exec_started audit: argv is hashed (the full argv
        // is not audited, per the proto field comment).
        let started = SandboxExecStartedPayload {
            sandbox_id: sandbox_id.to_string(),
            argv_hash: argv_hash.clone(),
            authorizing_capability: pass.capability_id().to_string(),
            wall_time_ms,
            tty: false,
        };
        let event = proxenos_audit::build_event(started, None, None, None, Some(sandbox_id));
        let _ = self.audit.append(event).await;

        // Convert ExecCommand.env (Vec<EnvEntry>) → Vec<String> of
        // KEY=VALUE pairs. Credential entries resolve at exec-spawn
        // time (4.4c-2 wires the per-exec credential injection if
        // it's needed; for v1 we only forward Literal entries to
        // keep the protocol surface small).
        let env_strs: Vec<String> = command
            .env
            .iter()
            .filter_map(|e| match &e.value {
                EnvValue::Literal(v) => Some(format!("{}={v}", e.name)),
                EnvValue::Credential { .. } => None,
            })
            .collect();

        let frame = SandboxControlFrame {
            body: Some(ScfBody::ExecRequest(ScExecRequest {
                exec_id,
                argv: command.argv.clone(),
                env: env_strs,
                working_dir: command
                    .cwd
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                wall_time_ms,
                // Pipe-mode exec; the PTY fields belong to attach_in
                // (v1.0/8.1).
                tty: false,
                init_rows: 0,
                init_cols: 0,
            })),
        };
        let started_at = std::time::Instant::now();
        if sender.send(frame).await.is_err() {
            self.cleanup_active_exec(sandbox_id, exec_id).await;
            self.audit_exec_failed(sandbox_id, &argv_hash, "entrypoint_disconnected", "")
                .await;
            return Err(SandboxError::Backend(
                "control channel closed before exec_request send".into(),
            ));
        }

        let want_stdout = command.capture_stdout;
        let want_stderr = command.capture_stderr;
        let stdout_collector = tokio::spawn(async move {
            let mut buf = Vec::new();
            while let Some(chunk) = stdout_rx.recv().await {
                if want_stdout {
                    buf.extend_from_slice(&chunk);
                }
            }
            buf
        });
        let stderr_collector = tokio::spawn(async move {
            let mut buf = Vec::new();
            while let Some(chunk) = stderr_rx.recv().await {
                if want_stderr {
                    buf.extend_from_slice(&chunk);
                }
            }
            buf
        });

        let exit_frame = match exit_rx.await {
            Ok(f) => f,
            Err(_) => {
                self.cleanup_active_exec(sandbox_id, exec_id).await;
                self.audit_exec_failed(sandbox_id, &argv_hash, "entrypoint_disconnected", "")
                    .await;
                return Err(SandboxError::Backend(
                    "control channel closed before exit_frame".into(),
                ));
            }
        };

        let elapsed = started_at.elapsed();
        let stdout_bytes = stdout_collector.await.unwrap_or_default();
        let stderr_bytes = stderr_collector.await.unwrap_or_default();

        let (exit_code_opt, termination) = if exit_frame.signal != 0 {
            (
                None,
                Some(TerminationReason::Killed {
                    signal: exit_frame.signal,
                }),
            )
        } else {
            (Some(exit_frame.exit_code), None)
        };

        let report = ExecutionReport {
            exit_code: exit_code_opt,
            termination: termination.clone(),
            stdout: if want_stdout {
                Some(stdout_bytes)
            } else {
                None
            },
            stderr: if want_stderr {
                Some(stderr_bytes)
            } else {
                None
            },
            wall_time_elapsed: elapsed,
            peak_memory_bytes: 0, // 4.4d may populate from cgroup peak
        };

        // Audit completion / failure.
        if termination.is_none() && exit_code_opt == Some(0) {
            let payload = SandboxExecCompletedPayload {
                sandbox_id: sandbox_id.to_string(),
                argv_hash,
                exit_code: 0,
                wall_time_elapsed_ms: elapsed.as_millis() as u64,
                peak_memory_bytes: 0,
            };
            let event = proxenos_audit::build_event(payload, None, None, None, Some(sandbox_id));
            let _ = self.audit.append(event).await;
        } else {
            let detail = match (&termination, exit_code_opt) {
                (Some(TerminationReason::Killed { signal }), _) => format!("signal={signal}"),
                (_, Some(code)) => format!("exit_code={code}"),
                _ => String::new(),
            };
            self.audit_exec_failed(sandbox_id, &argv_hash, "child_spawn", &detail)
                .await;
        }

        Ok(report)
    }

    /// Start an interactive PTY exec (v1.0/8.1) — `exec_in`'s attach
    /// sibling. The capability gate (`SandboxExec` name patterns) and
    /// ownership opacity ran in dispatch, exactly like `exec_in`;
    /// `pass` attributes the audit. The shared start logic (slot
    /// registration, the exec_started/completed audits, the
    /// `ExecRequest{tty}` frame, the exit-waiter) lives on
    /// [`LiveControlChannel::start_attach`] — both backends are its
    /// callers.
    pub async fn attach_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: AttachCommand,
    ) -> Result<AttachSession, SandboxError> {
        let exec_id = self.next_exec_id.fetch_add(1, Ordering::Relaxed);
        let channels = self.live_control_channels.read().await;
        let Some(ch) = channels.get(&sandbox_id) else {
            return Err(SandboxError::NotFound);
        };
        ch.start_attach(
            sandbox_id,
            exec_id,
            &command,
            self.audit.clone(),
            pass.capability_id().to_string(),
        )
        .await
    }

    /// Best-effort signal delivery to a sandbox's entrypoint
    /// (4.4c-1). The entrypoint propagates to all its children.
    pub async fn signal(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        signal: Signal,
    ) -> Result<(), SandboxError> {
        let outgoing = {
            let channels = self.live_control_channels.read().await;
            channels.get(&sandbox_id).map(|ch| ch.outgoing.clone())
        };
        let Some(sender) = outgoing else {
            return Err(SandboxError::NotFound);
        };
        let frame = SandboxControlFrame {
            body: Some(ScfBody::SignalRequest(ScSignalRequest {
                exec_id: 0,
                signal: signal_to_int(signal),
            })),
        };
        sender
            .send(frame)
            .await
            .map_err(|_| SandboxError::Backend("control channel closed".into()))?;

        let payload = SandboxSignalSentPayload {
            sandbox_id: sandbox_id.to_string(),
            signal: signal_str(signal).to_string(),
            authorizing_capability: pass.capability_id().to_string(),
        };
        let event = proxenos_audit::build_event(payload, None, None, None, Some(sandbox_id));
        let _ = self.audit.append(event).await;
        Ok(())
    }

    async fn audit_exec_failed(
        &self,
        sandbox_id: SandboxId,
        argv_hash: &str,
        reason: &str,
        detail: &str,
    ) {
        let payload = SandboxExecFailedPayload {
            sandbox_id: sandbox_id.to_string(),
            argv_hash: argv_hash.to_string(),
            reason: reason.to_string(),
            detail: detail.to_string(),
        };
        let event = proxenos_audit::build_event(payload, None, None, None, Some(sandbox_id));
        let _ = self.audit.append(event).await;
    }

    async fn cleanup_active_exec(&self, sandbox_id: SandboxId, exec_id: i64) {
        let channels = self.live_control_channels.read().await;
        if let Some(ch) = channels.get(&sandbox_id) {
            ch.active_execs.lock().await.remove(&exec_id);
        }
    }

    /// Destroy a native-Linux sandbox.
    ///
    /// Sends SIGKILL via libcontainer, waits briefly for the init
    /// to exit, calls `Container::delete(force=true)` to clean
    /// cgroups + libcontainer state, marks the row terminated,
    /// unregisters PID, and emits `sandbox.destroyed`. Coordinates
    /// with the wall-clock supervisor via `gate.cleanup_in_progress`
    /// so the two paths can't race on `Container::delete`.
    pub async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        // Unregister the egress policy up front (idempotent) so it
        // happens even when the supervisor already reaped the `active`
        // entry on an unobserved exit and we early-return below. Keeps
        // the proxy's in-memory registry from leaking a dead sandbox's
        // policy. (The unobserved-exit path itself does not yet
        // unregister — harmless, since attribution drops the dead pid's
        // connections; a follow-up may thread egress into the
        // supervisor for parity with `attribution.unregister_pid`.)
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }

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
        let _ = container.kill(
            libcontainer::signal::Signal::try_from("SIGKILL").unwrap(),
            true,
        );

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
        // ADR 0007: stop the per-sandbox control listener + unlink its
        // socket. The task may already have returned after the
        // handshake; abort() is then a no-op.
        active.listener_task.abort();
        // v1.0/phase-7: stop the inference accept loop. Aborting drops
        // the sandbox's InferenceChannelHandle, which drains and shuts
        // down the daemon-side inference server for this sandbox.
        if let Some(inference_task) = &active.inference_task {
            inference_task.abort();
        }
        // Remove the per-sandbox control directory (holds daemon.sock,
        // for DnsAllowList the hard-linked egress.sock — v1.0/3.4 — and
        // for broker-targeted recipes inference.sock — v1.0/phase-7).
        if let Some(dir) = active.control_socket_path.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
        let _ = std::fs::remove_dir_all(&active.bundle_path);
        let _ = std::fs::remove_dir_all(&active.container_root);

        // Defense-in-depth: clear any pending nonce or pending
        // credentials. Normally these are consumed by
        // `accept_control_handshake` before destroy ever fires, but
        // a sandbox destroyed before handshake completes would
        // otherwise leak these entries.
        self.pending_nonces.write().await.remove(&sandbox_id);
        self.pending_credentials.write().await.remove(&sandbox_id);
        self.live_control_channels.write().await.remove(&sandbox_id);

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
        let event = proxenos_audit::build_event(payload, Some(owner), None, None, None);
        self.audit
            .append(event)
            .await
            .map_err(|e| SandboxError::Backend(format!("audit append: {e}")))?;

        Ok(())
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
    ///   cgroup's `cgroup.kill` → `"backend_unreachable"`.
    ///
    /// Kills are ALWAYS cgroup-scoped, never a raw `kill(pid)`, so a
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
                        libcontainer::signal::Signal::try_from("SIGKILL").unwrap(),
                        true,
                    );
                    let _ = c.delete(true);
                    "daemon_restart"
                }
                (true, Err(_)) => {
                    // pid_alive is true here, so `parsed_pid` is Some and
                    // the process is still in its cgroup. Derive the real
                    // cgroup fs path (root `/proxenos/<id>` or the rootless
                    // systemd scope) from `/proc/<pid>/cgroup` and write
                    // its `cgroup.kill`. Cgroup-scoped, so a recycled PID
                    // outside our cgroup is never signalled.
                    if let Some(pid) = parsed_pid {
                        let cgroup_kill =
                            cgroup_fs_path_for_pid(pid, sandbox_id).join("cgroup.kill");
                        let _ = std::fs::write(&cgroup_kill, "1");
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
            let _ = self.audit.append(event).await;
            report.orphaned_terminated += 1;
        }
        Ok(report)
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
        mut conn: Connection,
        hello: SandboxControlHello,
    ) -> Result<(), SandboxError> {
        // 1. Nonce verification: pull the pending entry and
        //    bytewise-compare against the inbound hello.
        let expected_nonce = match self.pending_nonces.write().await.remove(&hello.sandbox_id) {
            Some(n) => n,
            None => {
                tracing::warn!(
                    sandbox_id = %hello.sandbox_id,
                    "control handshake rejected: no pending nonce"
                );
                let _ = send_handshake_error(
                    &mut conn,
                    hello.request_id,
                    "no pending nonce for this sandbox",
                )
                .await;
                return Err(SandboxError::Backend("nonce_mismatch".into()));
            }
        };
        if expected_nonce != hello.nonce {
            tracing::warn!(
                sandbox_id = %hello.sandbox_id,
                "control handshake rejected: nonce bytewise mismatch"
            );
            let _ = send_handshake_error(&mut conn, hello.request_id, "nonce mismatch").await;
            return Err(SandboxError::Backend("nonce_mismatch".into()));
        }

        // 2. Peer-cred PID match: the connecting process's pid (from
        //    SO_PEERCRED) must map to this sandbox in the
        //    attribution table.
        let peer_pid = conn.peer().pid;
        let attributed = match peer_pid {
            Some(pid) => self.attribution.lookup_pid(pid).await,
            None => None,
        };
        if attributed != Some(hello.sandbox_id) {
            tracing::warn!(
                sandbox_id = %hello.sandbox_id,
                peer_pid = ?peer_pid,
                attributed = ?attributed,
                "control handshake rejected: peer pid does not match attribution"
            );
            let _ = send_handshake_error(
                &mut conn,
                hello.request_id,
                "peer pid does not match sandbox attribution",
            )
            .await;
            return Err(SandboxError::Backend("nonce_mismatch".into()));
        }

        // 3. Send SandboxControlReady with the same request_id.
        let ready = ServerFrame {
            request_id: hello.request_id,
            body: Some(server_frame::Body::SandboxControlReady(
                ipc::SandboxControlReady {},
            )),
        };
        if let Err(e) = conn.send(&ready).await {
            tracing::warn!(
                sandbox_id = %hello.sandbox_id,
                error = %e,
                "control handshake: failed to send SandboxControlReady"
            );
            return Err(SandboxError::Backend(format!("send ready: {e}")));
        }

        // 4. Spawn the LiveControlChannel (its owner task begins draining the
        // outgoing mpsc immediately) and keep a clone of the outgoing sender.
        // We do NOT insert it into `live_control_channels` yet: credentials
        // must be enqueued first (step 5) so the `CredentialEnv` frame is
        // ordered ahead of any exec. `exec_in` returns `not_found` until the
        // insert in step 6, so the first exec a caller lands necessarily
        // arrives after the credentials.
        let channel = LiveControlChannel::spawn(hello.sandbox_id, conn);
        let outgoing = channel.outgoing.clone();

        // 5. H.3: deliver pending credentials. Pop the pending
        // entries (registered by `create()`), resolve each via the
        // broker, and push a single `CredentialEnv` frame onto the
        // outgoing mpsc. The owner task picks it up, sends, and
        // zeroizes the in-frame strings. Failure to deliver here is
        // logged but not fatal — the entrypoint will simply lack the
        // env var and the agent will see the credential as missing.
        // (A future revision may surface this as an audit/wire error
        // so the caller can react; v1 fail-open keeps the handshake
        // path simple and matches the previous behavior where a
        // broker failure at create-time aborted sandbox creation.)
        let pending = self
            .pending_credentials
            .write()
            .await
            .remove(&hello.sandbox_id);
        if let Some(pending) = pending {
            if let Err(e) = self
                .send_credential_env(hello.sandbox_id, pending, &outgoing)
                .await
            {
                tracing::warn!(
                    sandbox_id = %hello.sandbox_id,
                    error = %e,
                    "credential delivery failed; agent will see env vars as unset"
                );
            }
        }

        // 6. Only NOW expose the channel to `exec_in`. The `CredentialEnv`
        // frame is already enqueued ahead of any exec the caller can dispatch,
        // so the entrypoint applies the injected env vars before running the
        // first exec. Exposing the channel before step 5 would race: an exec
        // arriving during the broker resolution above would be ordered ahead of
        // the credentials and run with the env var unset.
        self.live_control_channels
            .write()
            .await
            .insert(hello.sandbox_id, channel);
        tracing::info!(
            sandbox_id = %hello.sandbox_id,
            "control channel established"
        );

        Ok(())
    }
}

impl NativeLinuxBackend {
    /// Resolve each pending credential via the broker, assemble a
    /// `CredentialEnv` frame, and push it onto the
    /// LiveControlChannel's outgoing mpsc.
    ///
    /// The owner task is responsible for the explicit
    /// `String::zeroize()` of the entries' `value` fields once
    /// `conn.send` completes — see `control_channel::owner_task`.
    /// On this side we only stage the frame; once we send it down
    /// the mpsc we no longer have ownership.
    ///
    /// `Broker::use_handle_from_sandbox` returns a Zeroizing<Vec<u8>>
    /// which drops (zeroes) at the end of each loop iteration after
    /// we've copied the bytes into the String value. The String is
    /// the only non-Zeroizing heap copy we own here, and it travels
    /// with the frame into the owner task where the scrub fires.
    async fn send_credential_env(
        &self,
        sandbox_id: SandboxId,
        pending: PendingCredentials,
        outgoing: &mpsc::Sender<SandboxControlFrame>,
    ) -> Result<(), SandboxError> {
        let mut entries: Vec<proxenos_proto::sandbox_control::CredentialEntry> =
            Vec::with_capacity(pending.entries.len());
        for entry in pending.entries {
            let secret = self
                .broker
                .use_handle_from_sandbox(
                    entry.handle_id,
                    entry.operation.clone(),
                    pending.owning_task,
                    sandbox_id,
                )
                .await
                .map_err(|e| SandboxError::Backend(format!("credential resolution: {e}")))?;
            let value = std::str::from_utf8(secret.as_bytes())
                .map_err(|_| {
                    SandboxError::Backend(
                        "credential bytes are not valid UTF-8 (cannot deliver as env)".into(),
                    )
                })?
                .to_string();
            // `secret` (Zeroizing<Vec<u8>>) drops at end of iteration → zero.
            entries.push(proxenos_proto::sandbox_control::CredentialEntry {
                name: entry.name,
                value,
            });
        }

        let frame = SandboxControlFrame {
            body: Some(ScfBody::CredentialEnv(
                proxenos_proto::sandbox_control::CredentialEnv { entries },
            )),
        };
        outgoing
            .send(frame)
            .await
            .map_err(|e| SandboxError::Backend(format!("credential env send: {e}")))?;
        Ok(())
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
    loop {
        let (stream, _addr) = match listener.accept().await {
            Ok(x) => x,
            Err(e) => {
                tracing::debug!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "per-sandbox control listener accept loop ending"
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
    loop {
        let (stream, _addr) = match listener.accept().await {
            Ok(x) => x,
            Err(e) => {
                tracing::debug!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "per-sandbox inference listener accept loop ending"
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
/// bound to THIS listener's `sandbox_id`, decode it, and hand the
/// connection to `accept_control_handshake` (which re-checks the nonce +
/// peer-PID and installs the `LiveControlChannel`). Mirrors the macOS
/// `handshake_one_conn`.
async fn handshake_one_uds(
    backend: &Arc<NativeLinuxBackend>,
    sandbox_id: SandboxId,
    mut conn: Connection,
) -> Result<(), SandboxError> {
    let frame: ipc::ClientFrame = match conn.recv().await {
        Ok(Some(f)) => f,
        Ok(None) => {
            return Err(SandboxError::Backend(
                "peer closed before first frame".into(),
            ));
        }
        Err(e) => return Err(SandboxError::Backend(format!("read first frame: {e}"))),
    };
    let hello = match frame.body {
        Some(ipc::client_frame::Body::SandboxControlHello(h)) => h,
        _ => {
            let _ = send_handshake_error(
                &mut conn,
                frame.request_id,
                "expected SandboxControlHello as first frame",
            )
            .await;
            return Err(SandboxError::Backend(
                "first frame was not SandboxControlHello".into(),
            ));
        }
    };
    let claimed = match Uuid::from_slice(&hello.sandbox_id_bytes) {
        Ok(u) => SandboxId(u),
        Err(_) => {
            let _ = send_handshake_error(
                &mut conn,
                frame.request_id,
                "sandbox_id_bytes must be a 16-byte UUID",
            )
            .await;
            return Err(SandboxError::Backend("bad sandbox_id_bytes".into()));
        }
    };
    if claimed != sandbox_id {
        let _ = send_handshake_error(
            &mut conn,
            frame.request_id,
            "claimed sandbox_id does not match this listener",
        )
        .await;
        return Err(SandboxError::Backend(
            "sandbox_id mismatch on per-sandbox listener".into(),
        ));
    }
    let nonce: [u8; 32] = match hello.nonce.as_slice().try_into() {
        Ok(n) => n,
        Err(_) => {
            let _ =
                send_handshake_error(&mut conn, frame.request_id, "nonce must be 32 bytes").await;
            return Err(SandboxError::Backend("bad nonce length".into()));
        }
    };
    backend
        .accept_control_handshake(
            conn,
            SandboxControlHello {
                sandbox_id: claimed,
                nonce,
                request_id: frame.request_id,
            },
        )
        .await
}

async fn send_handshake_error(
    conn: &mut Connection,
    request_id: u64,
    message: &str,
) -> Result<(), SandboxError> {
    let frame = ServerFrame {
        request_id,
        body: Some(server_frame::Body::Error(ipc::Error {
            code: "permission_denied".to_string(),
            message: message.to_string(),
        })),
    };
    conn.send(&frame)
        .await
        .map_err(|e| SandboxError::Backend(format!("send handshake error: {e}")))
}

/// Resolve a live process's cgroup-v2 filesystem path from
/// `/proc/<pid>/cgroup`, returning `/sys/fs/cgroup<path>`.
///
/// The cgroup-v2 line is `0::<path>` (the `0::` prefix marks the
/// unified hierarchy). For a root daemon this resolves to
/// `/sys/fs/cgroup/proxenos/<id>`; for a rootless daemon it resolves
/// to the systemd scope nested under `user@<uid>.service` (which is
/// NOT `/proxenos/<id>`) — see [`oci_spec::build_linux`] and
/// docs/future/0005. Falls back to the root cgroupfs convention if
/// `/proc/<pid>/cgroup` is unreadable or malformed (e.g. the pid
/// already exited), keeping the OOM read defensive rather than
/// fallible.
fn cgroup_fs_path_for_pid(init_pid: i32, sandbox_id: SandboxId) -> PathBuf {
    if let Ok(contents) = std::fs::read_to_string(format!("/proc/{init_pid}/cgroup")) {
        for line in contents.lines() {
            if let Some(rel) = line.strip_prefix("0::") {
                return PathBuf::from(format!("/sys/fs/cgroup{}", rel.trim()));
            }
        }
    }
    PathBuf::from(format!("/sys/fs/cgroup/proxenos/{sandbox_id}"))
}

/// Map [`Signal`] to its POSIX number. Append-only — adding a
/// variant requires extending here AND in
/// [`signal_str`].
fn signal_to_int(s: Signal) -> i32 {
    match s {
        Signal::Term => 15,
        Signal::Kill => 9,
        Signal::Int => 2,
        Signal::Hup => 1,
        Signal::Usr1 => 10,
        Signal::Usr2 => 12,
    }
}

/// Discriminant string for the `sandbox.signal_sent` audit
/// payload. Append-only; matches the documented set in
/// `proto/audit_events.proto:202`.
fn signal_str(s: Signal) -> &'static str {
    match s {
        Signal::Term => "term",
        Signal::Kill => "kill",
        Signal::Int => "int",
        Signal::Hup => "hup",
        Signal::Usr1 => "usr1",
        Signal::Usr2 => "usr2",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_handle_id() -> HandleId {
        "11111111-1111-1111-1111-111111111111".parse().unwrap()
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
        let backend = Arc::new(NativeLinuxBackend::new(NativeLinuxBackendDeps {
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
        }));
        (backend, tmp, store)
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
