//! [`NativeMacOsVmBackend`] — native sandbox creation via Apple
//! Virtualization Framework (AVF).
//!
//! Concrete struct mirroring `super::native_linux::NativeLinuxBackend`'s
//! shape (plain text — that module is `cfg(target_os = "linux")`
//! and not in scope here). The marker [`super::NativeSandboxBackend`]
//! trait stays at `name()` only — inherent async methods carry the
//! surface 4.7's registry composition will eventually wrap.
//!
//! ## Milestone status (4.5)
//!
//! - **4.5a (`482a589`):** struct + stubbed methods returning
//!   [`SandboxError::FeatureUnsupported`]; daemon wires it as
//!   `Kernel::sandbox_supervisor` on macOS hosts. No AVF deps;
//!   no actual VM lifecycle.
//! - **4.5b (this commit):** `accept_control_handshake` real
//!   impl over vsock — verifies the connecting guest's CID
//!   against [`crate::attribution::Attribution::lookup_vsock`],
//!   bytewise-compares the nonce against the `pending_nonces`
//!   table (populated by 4.5c's `create()`), and installs a
//!   [`LiveControlChannel`]. Without 4.5c populating the
//!   pending-nonces table, every handshake attempt rejects;
//!   that's correct — there's no sandbox to authorize against.
//! - **4.5c:** AVF VM lifecycle (create/destroy/supervise) via
//!   the binding crate selected at execution time (`arcbox-vz`
//!   evaluation pending; fallback to `objc2-virtualization`).
//! - **4.5d:** guest image build + integration tests + CLAUDE.md
//!   close-out invariants.
//!
//! All AVF-touching code is `#[cfg(target_os = "macos")]`-gated;
//! Linux builds skip this module entirely.

use crate::attribution::Attribution;
use crate::backend::control_channel::LiveControlChannel;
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
use solenoid_proto::ipc::{self, ServerFrame, server_frame};
use solenoid_types::{SandboxId, SessionId, TaskId, UserId};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicI64;
use tokio::sync::RwLock;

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
/// host_cid, etc.) are added in 4.5c when the actual code that
/// uses them lands. 4.5a/b ship only the cross-cutting deps.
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
/// 4.5b adds the per-sandbox tables (`pending_nonces`,
/// `live_control_channels`, `next_exec_id`) so
/// `accept_control_handshake` can install a
/// [`LiveControlChannel`] post-handshake. 4.5c populates
/// `pending_nonces` at create-time when an AVF VM is spawned.
pub struct NativeMacOsVmBackend {
    #[allow(dead_code)] // 4.5c: bundle paths derive from this
    state_dir: PathBuf,
    #[allow(dead_code)] // 4.5c: persistence
    store: Arc<SandboxStore>,
    #[allow(dead_code)] // 4.5c: audit emission
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    #[allow(dead_code)] // 4.5c: credential injection
    broker: Arc<dyn Broker>,
    /// Pending-nonce table: 4.5c's `create()` will populate an
    /// entry here before booting the VM;
    /// `accept_control_handshake` looks up the entry,
    /// bytewise-compares against the inbound hello, and removes on
    /// match. Never persisted to disk — daemon restarts forfeit
    /// pending sandboxes via reconcile.
    pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    /// Active control-channel state per sandbox. Populated by
    /// `accept_control_handshake` after a successful handshake;
    /// consulted by `exec_in`/`signal` (4.5c). Cleared by
    /// `destroy()` and by the supervisor task when the VM exits.
    #[allow(dead_code)] // 4.5c: exec_in / signal consume this
    live_control_channels: Arc<RwLock<HashMap<SandboxId, LiveControlChannel>>>,
    /// Monotonically-increasing exec_id allocator. Wraps after
    /// 2^63 execs in a single daemon process — academic.
    #[allow(dead_code)] // 4.5c: exec_in uses fetch_add
    next_exec_id: Arc<AtomicI64>,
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
            pending_nonces: Arc::new(RwLock::new(HashMap::new())),
            live_control_channels: Arc::new(RwLock::new(HashMap::new())),
            next_exec_id: Arc::new(AtomicI64::new(1)),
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
    /// 4.5a/b stub: returns `Ok(ReconcileReport::default())` so
    /// the daemon's startup hook can log "0 macOS sandboxes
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
        mut conn: Connection,
        hello: SandboxControlHello,
    ) -> Result<(), SandboxError> {
        // 1. Nonce verification: pull the pending entry and
        //    bytewise-compare against the inbound hello. Mirrors
        //    the Linux backend's pattern (commit `a4ff835`).
        let expected_nonce = match self.pending_nonces.write().await.remove(&hello.sandbox_id) {
            Some(n) => n,
            None => {
                tracing::warn!(
                    sandbox_id = %hello.sandbox_id,
                    "macOS control handshake rejected: no pending nonce \
                     (4.5b: this is the expected outcome until 4.5c \
                     populates pending_nonces at create-time)"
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
                "macOS control handshake rejected: nonce bytewise mismatch"
            );
            let _ = send_handshake_error(&mut conn, hello.request_id, "nonce mismatch").await;
            return Err(SandboxError::Backend("nonce_mismatch".into()));
        }

        // 2. Peer-CID match: the connecting guest's vsock CID
        //    (from PeerInfo.cid) must map to this sandbox in the
        //    attribution table. The Linux backend matches on
        //    PID; macOS matches on CID. Both populate their
        //    respective attribution maps in `create()`.
        let peer_cid = conn.peer().cid;
        let attributed = match peer_cid {
            Some(cid) => self.attribution.lookup_vsock(cid).await,
            None => None,
        };
        if attributed != Some(hello.sandbox_id) {
            tracing::warn!(
                sandbox_id = %hello.sandbox_id,
                peer_cid = ?peer_cid,
                attributed = ?attributed,
                "macOS control handshake rejected: peer cid does not match attribution"
            );
            let _ = send_handshake_error(
                &mut conn,
                hello.request_id,
                "peer cid does not match sandbox attribution",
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
                "macOS control handshake: failed to send SandboxControlReady"
            );
            return Err(SandboxError::Backend(format!("send ready: {e}")));
        }

        // 4. Install the LiveControlChannel.
        let channel = LiveControlChannel::spawn(hello.sandbox_id, conn);
        self.live_control_channels
            .write()
            .await
            .insert(hello.sandbox_id, channel);
        tracing::info!(
            sandbox_id = %hello.sandbox_id,
            "macOS control channel established"
        );
        Ok(())
    }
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
