// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! [`NativeWindowsVmBackend`] — native sandbox creation via the Windows Host
//! Compute Service (HCS) over a Linux UVM. The structural twin of the macOS AVF
//! backend ([`super::native_macos_vm::NativeMacOsVmBackend`]): the binding swaps,
//! everything above it (the `SandboxControlFrame` protocol, the
//! `SandboxControlHello` nonce handshake, the in-guest hardening, the frozen
//! [`SandboxRegistry`](crate::SandboxRegistry) trait) carries over unchanged.
//! Where AVF wraps `arcbox-vz` over vsock, this wraps [`proxenos_hcs`] over
//! HvSocket; all HCS / WinSock `unsafe` FFI is confined to `proxenos-hcs` (the
//! 4th allowed-`unsafe` crate, ADR 0013) — this module writes no `unsafe`.
//!
//! ## Milestone status (v1.0/phase-12 M12.3 — the `[SPIKE]` skeleton)
//!
//! This is the **structural skeleton**: the struct + its fields, the constructor
//! [`NativeWindowsVmBackend::new`], and the [`super::NativeSandboxBackend::name`]
//! marker land as `cfg(target_os = "windows")`-gated code. Every lifecycle body is
//! `todo!()`; the backend is **not** wired into
//! [`registry_impl`](crate::registry_impl) or the daemon, so it is structurally
//! inert. The real `create` / `exec_in` / `attach_in` / `signal` / `destroy` /
//! `reconcile_at_startup` bodies, the `SandboxSupervisor::accept_control_handshake`
//! impl, and the per-service HvSocket accept-loops land in a later milestone — the
//! skeleton is shaped now so that addition is a fill-in, not a redesign.
//!
//! ## The HvSocket attribution refinement
//!
//! The frozen `SandboxRegistry::attribute_connection_vsock(cid: u32)` cannot carry
//! a 128-bit compute-system GUID. The Windows backend therefore keeps a
//! backend-local [`Guid`] -> [`SandboxId`] map ([`NativeWindowsVmBackend::vm_attribution`])
//! and the trait's vsock method returns `None` on Windows — exactly as it already
//! does on Linux. No trait change; the frozen surface holds.
//!
//! All HCS-touching code is `#[cfg(target_os = "windows")]`-gated (the module is
//! declared behind that cfg in [`super`]); macOS and Linux builds skip it entirely.

use crate::attach::{AttachCommand, AttachSession};
use crate::attribution::Attribution;
use crate::backend::control_channel::LiveControlChannel;
use crate::backend::gate::ExitGate;
use crate::egress::EgressProxy;
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecutionReport, Signal};
use crate::inference::InferenceConnectionSink;
use crate::sandbox::Sandbox;
use crate::spec::SandboxSpec;
use crate::store::SandboxStore;
use proxenos_audit::AuditLog;
use proxenos_capabilities::{CapabilityCheckPass, CredentialOperation};
use proxenos_credentials::Broker;
use proxenos_hcs::ComputeSystem;
use proxenos_types::{CapabilityId, Guid, HandleId, SandboxId, SessionId, TaskId, UserId};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicI64;
use tokio::sync::RwLock;

/// Per-sandbox runtime state held by the backend after a successful `create()`.
/// Dropped from the map by `destroy()` after the UVM has been shut down, or by the
/// supervisor task when it observes an unexpected exit.
///
/// Mirrors [`super::native_macos_vm`]'s `ActiveVm`, swapping the AVF identity for
/// HvSocket identity: the `arcbox_vz::VirtualMachine` handle becomes a
/// [`proxenos_hcs::ComputeSystem`] handle, the allocated vsock `cid: u32` becomes
/// the compute-system [`Guid`] (which is also the HvSocket `VmId` the hypervisor
/// stamps onto inbound connections), and the per-VM `VZVirtioSocketListener`
/// accept-loop join handles become per-service HvSocket accept-loop handles.
#[allow(dead_code)] // skeleton: fields are populated by the M12.4+ lifecycle bodies.
struct ActiveUvm {
    /// The HCS compute-system handle. Closing it (or dropping the last reference)
    /// terminates the UVM via `ShouldTerminateOnLastHandleClosed`.
    system: ComputeSystem,
    /// The compute-system GUID — the HvSocket `VmId` the guest's control connection
    /// is attributed by (via the backend-local [`NativeWindowsVmBackend::vm_attribution`]
    /// map). The 128-bit GUID counterpart of the macOS twin's `cid: u32`.
    vm_id: Guid,
    /// Coordinates the wall-clock supervisor vs. `destroy()`'s cleanup path — same
    /// shape as the AVF twin.
    gate: Arc<ExitGate>,
    /// Supervisor task join handle (observes an unexpected UVM exit). `destroy()`
    /// aborts it after the cleanup mutex is taken.
    supervisor: tokio::task::JoinHandle<()>,
    /// Per-UVM control-service ([`NativeWindowsVmBackend::CONTROL_PORT`]) HvSocket
    /// accept-loop join handle. Aborting it cancels the loop.
    control_accept_task: tokio::task::JoinHandle<()>,
    /// Per-UVM egress-service HvSocket accept-loop join handle (the macOS port-52001
    /// analogue). `Some` only for `DnsAllowList` sandboxes when the egress proxy is
    /// wired (the egress service GUID is confirm-before-build for M12.4); `None`
    /// otherwise. `destroy()` aborts it.
    egress_task: Option<tokio::task::JoinHandle<()>>,
    /// Per-UVM inference-service HvSocket accept-loop join handle (the macOS
    /// port-52002 analogue). `Some` only when the spec carries
    /// `Mount::InferenceSocket` and the sink is wired (the inference service GUID is
    /// confirm-before-build for M12.5); `None` otherwise. `destroy()` aborts it.
    inference_task: Option<tokio::task::JoinHandle<()>>,
}

/// Result of [`NativeWindowsVmBackend::reconcile_at_startup`]. Same shape as the
/// Linux/macOS counterparts; defined locally so the module compiles without
/// depending on a `target_os`-gated definition.
#[derive(Debug, Default, Clone)]
pub struct ReconcileReport {
    /// Number of `sandboxes` rows the reconcile pass examined.
    pub probed: usize,
    /// Number of rows the reconcile pass marked terminated as orphans.
    pub orphaned_terminated: usize,
}

/// One `EnvValue::Credential` entry from the spec, deferred to post-handshake
/// delivery (the `CredentialEnv` control frame). Mirrors the same type in the AVF
/// twin; defined locally because the backend modules never both compile.
#[allow(dead_code)] // skeleton: consumed by the M12.4+ handshake/credential path.
struct PendingCredentialEntry {
    name: String,
    handle_id: HandleId,
    operation: CredentialOperation,
}

/// Per-sandbox pending credential set held until handshake. Keyed by [`SandboxId`]
/// in [`NativeWindowsVmBackend::pending_credentials`].
#[allow(dead_code)] // skeleton: consumed by the M12.4+ handshake/credential path.
struct PendingCredentials {
    owning_task: Option<TaskId>,
    entries: Vec<PendingCredentialEntry>,
}

/// Constructor inputs for [`NativeWindowsVmBackend::new`]. Bundled rather than
/// passed positionally (clippy `too_many_arguments`); mirrors
/// [`super::native_macos_vm`]'s deps struct, minus the AVF-only `guest_rootdisk`
/// (the spike-validated control-only guest is a kernel + single-file initramfs
/// loaded into guest memory — no rootfs disk; see the windows-guest scaffold §4).
pub struct NativeWindowsVmBackendDeps {
    /// `${state_dir}` — sandbox bundles, UVM state, and per-sandbox files hang off
    /// this directory.
    pub state_dir: PathBuf,
    /// Persistence layer for the `sandboxes` table.
    pub store: Arc<SandboxStore>,
    /// Hash-chained audit log; the backend appends `sandbox.*` events through it.
    pub audit: Arc<dyn AuditLog>,
    /// Shared attribution map. The vsock side stays empty on Windows — HvSocket
    /// `VmId` attribution rides the backend-local
    /// [`NativeWindowsVmBackend::vm_attribution`] map instead.
    pub attribution: Arc<Attribution>,
    /// Credential broker, used by `create()`'s credential-injection path.
    pub broker: Arc<dyn Broker>,
    /// Path to the Linux kernel the HCS `LinuxKernelDirect` document loads
    /// (`${state_dir}/windows-guest/bzImage`).
    pub guest_kernel: PathBuf,
    /// Path to the single-file initramfs paired with `guest_kernel`
    /// (`${state_dir}/windows-guest/initrd.img`).
    pub guest_initrd: PathBuf,
    /// Daemon-side egress proxy. `Some` wires mediated egress for `DnsAllowList`
    /// sandboxes via a per-UVM egress-service HvSocket listener; `None` disables it.
    pub egress: Option<Arc<EgressProxy>>,
    /// Daemon-side inference-channel sink. `Some` wires the per-sandbox inference
    /// channel via a per-UVM inference-service HvSocket listener; `None` disables it.
    pub inference: Option<Arc<dyn InferenceConnectionSink>>,
}

impl std::fmt::Debug for NativeWindowsVmBackendDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeWindowsVmBackendDeps")
            .field("state_dir", &self.state_dir)
            .finish_non_exhaustive()
    }
}

/// Native-Windows sandbox backend (Host Compute Service Linux UVM).
///
/// Construct via [`Self::new`]. The struct is intended to be `Send + Sync` and
/// shared as `Arc<NativeWindowsVmBackend>` across the daemon, exactly like the AVF
/// twin (see the module note on the `ComputeSystem` `Send`/`Sync` requirement).
#[allow(dead_code)] // skeleton: fields are read by the M12.4+ lifecycle bodies.
pub struct NativeWindowsVmBackend {
    state_dir: PathBuf,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    /// Shared attribution map; the vsock side stays empty on Windows.
    attribution: Arc<Attribution>,
    broker: Arc<dyn Broker>,
    /// Linux kernel image path (`${state_dir}/windows-guest/bzImage`).
    guest_kernel: PathBuf,
    /// Initramfs image path (`${state_dir}/windows-guest/initrd.img`).
    guest_initrd: PathBuf,
    egress: Option<Arc<EgressProxy>>,
    inference: Option<Arc<dyn InferenceConnectionSink>>,
    /// Per-sandbox runtime state after a successful `create()`.
    active_vms: Arc<RwLock<HashMap<SandboxId, ActiveUvm>>>,
    /// Backend-local GUID -> SandboxId map. The 128-bit compute-system GUID the
    /// HvSocket peer presents cannot ride the frozen
    /// `attribute_connection_vsock` (`u32`); this is its replacement. Populated in
    /// `create()`, consulted in `accept_control_handshake`, cleared in `destroy()`.
    vm_attribution: Arc<RwLock<HashMap<Guid, SandboxId>>>,
    /// Pending-nonce table: `create()` populates an entry before booting the UVM;
    /// `accept_control_handshake` looks it up, bytewise-compares the inbound hello,
    /// and removes on match. Never persisted — daemon restarts forfeit pending
    /// sandboxes via reconcile.
    pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    /// Pending credential resolutions deferred from `create()` to post-handshake
    /// delivery via the `CredentialEnv` control frame.
    pending_credentials: Arc<RwLock<HashMap<SandboxId, PendingCredentials>>>,
    /// Active control-channel state per sandbox, installed by
    /// `accept_control_handshake` and consulted by `exec_in` / `signal`. Cleared by
    /// `destroy()` and by the supervisor task when the UVM exits.
    live_control_channels: Arc<RwLock<HashMap<SandboxId, LiveControlChannel>>>,
    /// Monotonically-increasing exec_id allocator.
    next_exec_id: Arc<AtomicI64>,
}

impl std::fmt::Debug for NativeWindowsVmBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeWindowsVmBackend")
            .field("state_dir", &self.state_dir)
            .finish_non_exhaustive()
    }
}

// Skeleton: the lifecycle methods below are `todo!()` stubs whose params are not
// yet read, and `todo!()` does not suppress `unused_variables`. One block-level
// allow keeps the Windows skeleton warning-clean — preferred over `_`-prefixing,
// which would churn back when the M12.3-real bodies land and start consuming the
// params.
#[allow(unused_variables)]
impl NativeWindowsVmBackend {
    /// HvSocket control-service port (the macOS `CONTROL_VSOCK_PORT` analogue). The
    /// service GUID is `proxenos_hcs::service_guid_for_port(CONTROL_PORT)`. The
    /// egress (52001) / inference (52002) ports mirror the macOS split and are
    /// confirm-before-build for M12.4 / M12.5.
    pub const CONTROL_PORT: u32 = 52000;

    /// Construct a new backend rooted at `state_dir`.
    pub fn new(deps: NativeWindowsVmBackendDeps) -> Self {
        Self {
            state_dir: deps.state_dir,
            store: deps.store,
            audit: deps.audit,
            attribution: deps.attribution,
            broker: deps.broker,
            guest_kernel: deps.guest_kernel,
            guest_initrd: deps.guest_initrd,
            egress: deps.egress,
            inference: deps.inference,
            active_vms: Arc::new(RwLock::new(HashMap::new())),
            vm_attribution: Arc::new(RwLock::new(HashMap::new())),
            pending_nonces: Arc::new(RwLock::new(HashMap::new())),
            pending_credentials: Arc::new(RwLock::new(HashMap::new())),
            live_control_channels: Arc::new(RwLock::new(HashMap::new())),
            next_exec_id: Arc::new(AtomicI64::new(1)),
        }
    }

    /// Create a Windows-UVM sandbox. Byte-for-byte the AVF twin's signature so the
    /// registry swap is mechanical.
    pub async fn create(
        self: &Arc<Self>,
        pass: CapabilityCheckPass,
        spec: SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
        network_policy_cap: Option<CapabilityId>,
    ) -> Result<Sandbox, SandboxError> {
        todo!("M12.3: create — full body in the next milestone")
    }

    /// Run a one-shot command in a Windows-UVM sandbox.
    pub async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError> {
        todo!("M12.3: exec_in — full body in the next milestone")
    }

    /// Start an interactive PTY exec in a Windows-UVM sandbox.
    pub async fn attach_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: AttachCommand,
    ) -> Result<AttachSession, SandboxError> {
        todo!("M12.3: attach_in — full body in the next milestone")
    }

    /// Send a signal to a Windows-UVM sandbox's entrypoint.
    pub async fn signal(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        signal: Signal,
    ) -> Result<(), SandboxError> {
        todo!("M12.3: signal — full body in the next milestone")
    }

    /// Destroy a Windows-UVM sandbox.
    pub async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        todo!("M12.3: destroy — full body in the next milestone")
    }

    /// Reconcile Windows-UVM sandboxes at daemon startup. HCS compute systems do
    /// not survive daemon-process exit, so any live `kind = 'native_windows_vm'`
    /// row at boot is an orphan, marked `Orphaned` with the existing append-only
    /// `"daemon_restart"` reason — identical in shape to the AVF twin.
    pub async fn reconcile_at_startup(&self) -> Result<ReconcileReport, SandboxError> {
        todo!("M12.3: reconcile_at_startup — full body in the next milestone")
    }
}

impl super::NativeSandboxBackend for NativeWindowsVmBackend {
    fn name(&self) -> &'static str {
        "native_windows_vm"
    }
}
