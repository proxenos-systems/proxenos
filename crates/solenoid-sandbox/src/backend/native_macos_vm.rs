//! [`NativeMacOsVmBackend`] — native sandbox creation via Apple
//! Virtualization Framework (AVF).
//!
//! Concrete struct mirroring `super::native_linux::NativeLinuxBackend`'s
//! shape (plain text — that module is `cfg(target_os = "linux")`
//! and not in scope here). The marker [`super::NativeSandboxBackend`]
//! trait stays at
//! `name()` only — inherent async methods carry the surface 4.7's
//! registry composition will eventually wrap.
//!
//! ## Milestone status (4.5)
//!
//! - **4.5a (this commit):** struct + stubbed methods returning
//!   [`SandboxError::FeatureUnsupported`]; daemon wires it as
//!   `Kernel::sandbox_supervisor` on macOS hosts. No AVF deps;
//!   no actual VM lifecycle.
//! - **4.5b:** vsock listener in `solenoid-ipc`; the
//!   `accept_control_handshake` impl verifies CIDs against
//!   [`crate::attribution::Attribution::lookup_vsock`] (already
//!   in place from Phase 4.1).
//! - **4.5c:** AVF VM lifecycle (create/destroy/supervise) via
//!   the binding crate selected at execution time (`arcbox-vz`
//!   evaluation pending; fallback to `objc2-virtualization`).
//! - **4.5d:** guest image build + integration tests + CLAUDE.md
//!   close-out invariants.
//!
//! All AVF-touching code is `#[cfg(target_os = "macos")]`-gated;
//! Linux builds skip this module entirely.

use crate::attribution::Attribution;
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecutionReport, Signal};
use crate::sandbox::Sandbox;
use crate::spec::SandboxSpec;
use crate::store::SandboxStore;
use crate::supervisor::{SandboxControlHello, SandboxSupervisor};
use async_trait::async_trait;
use solenoid_audit::AuditLog;
use solenoid_capabilities::CapabilityCheckPass;
use solenoid_credentials::Broker;
use solenoid_ipc::Connection;
use solenoid_types::{SandboxId, SessionId, TaskId, UserId};
use std::path::PathBuf;
use std::sync::Arc;

/// Result of [`NativeMacOsVmBackend::reconcile_at_startup`].
///
/// Same shape as the Linux counterpart at
/// `super::native_linux::ReconcileReport`; defined locally so
/// the macOS module compiles without depending on the
/// `target_os = "linux"`-gated definition. 4.7's registry
/// composition may hoist a single shared `ReconcileReport` to a
/// non-target-gated location once it lands.
#[derive(Debug, Default, Clone)]
pub struct ReconcileReport {
    /// Number of `sandboxes` rows the reconcile pass examined.
    pub probed: usize,
    /// Number of rows the reconcile pass marked terminated due to
    /// a missing or stale backend handle.
    pub orphaned_terminated: usize,
}

/// Constructor inputs for [`NativeMacOsVmBackend::new`]. Bundled
/// rather than passed positionally to avoid clippy's
/// `too_many_arguments` and to keep the daemon's call site
/// readable. Mirrors `NativeLinuxBackendDeps`.
///
/// Fields specific to AVF (guest_image_path, daemon_vsock_port,
/// host_cid, etc.) are added in 4.5b/c when the actual code that
/// uses them lands. 4.5a ships only the cross-cutting deps.
pub struct NativeMacOsVmBackendDeps {
    /// `${state_dir}` — sandbox bundles, VM state, and per-sandbox
    /// files all hang off this directory.
    pub state_dir: PathBuf,
    /// Persistence layer for the `sandboxes` and `wasm_modules`
    /// tables.
    pub store: Arc<SandboxStore>,
    /// Hash-chained audit log; the backend appends `sandbox.*`
    /// events through it.
    pub audit: Arc<dyn AuditLog>,
    /// In-memory PID/vsock-CID maps the IPC listener consults
    /// after `SO_PEERCRED` (UDS) or vsock peer-cred (4.5b). The
    /// vsock_map side is populated by `create()` once 4.5c lands.
    pub attribution: Arc<Attribution>,
    /// Credential broker. Used by 4.5c's credential injection
    /// path; held now so the wiring is in place.
    pub broker: Arc<dyn Broker>,
}

impl std::fmt::Debug for NativeMacOsVmBackendDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeMacOsVmBackendDeps")
            .field("state_dir", &self.state_dir)
            .finish_non_exhaustive()
    }
}

/// Native-macOS sandbox backend (Apple Virtualization Framework).
///
/// Construct via [`Self::new`]. The struct is `Send + Sync` and
/// suitable for `Arc<NativeMacOsVmBackend>` sharing across the
/// daemon.
///
/// 4.5a is structural-only; all verbs (create/exec_in/signal/
/// destroy/accept_control_handshake) return
/// [`SandboxError::FeatureUnsupported`]. Real impls land in
/// 4.5b/c.
pub struct NativeMacOsVmBackend {
    #[allow(dead_code)] // 4.5c: bundle paths derive from this
    state_dir: PathBuf,
    #[allow(dead_code)] // 4.5c: persistence
    store: Arc<SandboxStore>,
    #[allow(dead_code)] // 4.5c: audit emission
    audit: Arc<dyn AuditLog>,
    #[allow(dead_code)] // 4.5c: vsock CID attribution
    attribution: Arc<Attribution>,
    #[allow(dead_code)] // 4.5c: credential injection
    broker: Arc<dyn Broker>,
}

impl std::fmt::Debug for NativeMacOsVmBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeMacOsVmBackend")
            .field("state_dir", &self.state_dir)
            .finish_non_exhaustive()
    }
}

impl NativeMacOsVmBackend {
    /// Construct a new backend rooted at `state_dir`.
    pub fn new(deps: NativeMacOsVmBackendDeps) -> Self {
        Self {
            state_dir: deps.state_dir,
            store: deps.store,
            audit: deps.audit,
            attribution: deps.attribution,
            broker: deps.broker,
        }
    }

    /// Create a macOS-VM sandbox.
    ///
    /// Stub: returns [`SandboxError::FeatureUnsupported`] until
    /// 4.5c lands the AVF VM-spawn path.
    pub async fn create(
        &self,
        _pass: CapabilityCheckPass,
        _spec: SandboxSpec,
        _owner: UserId,
        _owning_task: Option<TaskId>,
        _by_session: SessionId,
    ) -> Result<Sandbox, SandboxError> {
        Err(SandboxError::FeatureUnsupported(
            "native_macos_vm: create is not yet implemented (4.5c)".into(),
        ))
    }

    /// Run a command inside an existing macOS-VM sandbox.
    ///
    /// Stub: returns [`SandboxError::FeatureUnsupported`] until
    /// 4.5c lands the vsock-based exec path.
    pub async fn exec_in(
        &self,
        _pass: CapabilityCheckPass,
        _sandbox_id: SandboxId,
        _command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError> {
        Err(SandboxError::FeatureUnsupported(
            "native_macos_vm: exec_in is not yet implemented (4.5c)".into(),
        ))
    }

    /// Send a signal to a macOS-VM sandbox's entrypoint.
    ///
    /// Stub: returns [`SandboxError::FeatureUnsupported`] until
    /// 4.5c lands the vsock signal path.
    pub async fn signal(
        &self,
        _pass: CapabilityCheckPass,
        _sandbox_id: SandboxId,
        _signal: Signal,
    ) -> Result<(), SandboxError> {
        Err(SandboxError::FeatureUnsupported(
            "native_macos_vm: signal is not yet implemented (4.5c)".into(),
        ))
    }

    /// Destroy a macOS-VM sandbox.
    ///
    /// Stub: returns [`SandboxError::FeatureUnsupported`] until
    /// 4.5c lands the AVF VM-stop path.
    pub async fn destroy(
        &self,
        _pass: CapabilityCheckPass,
        _sandbox_id: SandboxId,
        _reason: String,
    ) -> Result<(), SandboxError> {
        Err(SandboxError::FeatureUnsupported(
            "native_macos_vm: destroy is not yet implemented (4.5c)".into(),
        ))
    }

    /// Reconcile orphaned macOS-VM sandboxes at daemon startup.
    ///
    /// 4.5a stub: returns `Ok(ReconcileReport::default())` so the
    /// daemon's startup hook can log "0 macOS sandboxes
    /// reconciled" cleanly. 4.5d ships the real impl: enumerate
    /// AVF VMs, cross-reference against the `sandboxes` table,
    /// mark dead VMs as `Orphaned`.
    pub async fn reconcile_at_startup(&self) -> Result<ReconcileReport, SandboxError> {
        Ok(ReconcileReport::default())
    }
}

impl super::NativeSandboxBackend for NativeMacOsVmBackend {
    fn name(&self) -> &'static str {
        "native_macos_vm"
    }
}

#[async_trait]
impl SandboxSupervisor for NativeMacOsVmBackend {
    async fn accept_control_handshake(
        &self,
        _conn: Connection,
        _hello: SandboxControlHello,
    ) -> Result<(), SandboxError> {
        // 4.5b lands: vsock-CID nonce verification, install the
        // connection in the per-sandbox live-control-channels
        // map, spawn the reader task. For 4.5a the macOS daemon
        // has no vsock listener, so this method is unreachable in
        // practice. Returning FeatureUnsupported is
        // defense-in-depth.
        Err(SandboxError::FeatureUnsupported(
            "native_macos_vm: control channel not implemented until milestone 4.5b".into(),
        ))
    }
}
