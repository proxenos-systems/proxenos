// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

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
//!   [`SandboxError::FeatureUnsupported`]; daemon wires it into
//!   the kernel on macOS hosts. No AVF deps;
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

use crate::attach::{AttachCommand, AttachSession};
use crate::attribution::Attribution;
use crate::backend::control_channel::{ActiveExec, LiveControlChannel, sha256_argv_hash};
use crate::backend::gate::ExitGate;
use crate::egress::EgressProxy;
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecutionReport, Signal};
use crate::inference::{InferenceChannelHandle, InferenceConnectionSink};
use crate::record::SandboxRecord;
use crate::sandbox::{Sandbox, SandboxKind, TerminationReason};
use crate::spec::{EnvValue, Mount, NetworkingMode, SandboxKindRequest, SandboxSpec};
use crate::store::SandboxStore;
use crate::supervisor::{SandboxControlHello, SandboxSupervisor};
use async_trait::async_trait;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_capabilities::{CapabilityCheckPass, CredentialOperation};
use proxenos_credentials::Broker;
use proxenos_ipc::{AsyncVsockStream, Connection};
use proxenos_proto::audit::{
    SandboxCreateFailedPayload, SandboxCreatedPayload, SandboxExecCompletedPayload,
    SandboxOrphanReconciledPayload, SandboxSignalSentPayload,
};
use proxenos_proto::ipc::{self, ServerFrame, server_frame};
use proxenos_proto::sandbox_control::{
    ExecRequest as ScExecRequest, SandboxControlFrame, SignalRequest as ScSignalRequest,
    sandbox_control_frame::Body as ScfBody,
};
use proxenos_types::{CapabilityId, HandleId, SandboxId, SessionId, TaskId, UserId};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;
use time::OffsetDateTime;
use tokio::sync::{RwLock, mpsc, oneshot};
use uuid::Uuid;

/// Bridges arcbox-vz's `vm.start()` / `vm.stop()` futures into a
/// `Send` future suitable for [`tokio::spawn`] /
/// [`tokio::time::timeout`].
///
/// `arcbox_vz::VirtualMachine` asserts `unsafe impl Send` on the
/// struct: the framework's internal dispatch queue serializes
/// all VM operations regardless of which OS thread invokes them.
/// (That "every VM op dispatches onto the queue" guarantee holds
/// only with the vendored arcbox-vz patch — upstream 0.1.6's
/// `can_*` getters message the ObjC selector un-dispatched, which
/// made `vm.stop()` SIGTRAP when polled off-queue here. See
/// `third_party/arcbox-vz-queue-affinity.patch` and the
/// `[patch.crates-io]` stanza in the workspace `Cargo.toml`.)
/// However, the async-fn-generated state machine for `vm.start()`
/// / `vm.stop()` captures a local `*mut AnyObject` (a copy of
/// `self.inner`), and Rust's compiler does not infer `Send`
/// across that captured raw pointer — the unsafe impl on the
/// parent struct doesn't propagate to the future. This thin
/// `unsafe impl Send` wrapper bridges the gap.
///
/// # Safety
///
/// The wrapped future must be one whose !Send-ness comes solely
/// from captures of an arcbox-vz handle whose parent struct is
/// itself `Send`. Wrapping arbitrary !Send futures is unsound.
pub(super) struct SendFuture<F>(F);

// SAFETY: see the SendFuture doc comment — callers are
// responsible for the soundness argument per use site.
unsafe impl<F> Send for SendFuture<F> {}

impl<F: Future> Future for SendFuture<F> {
    type Output = F::Output;
    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Self::Output> {
        // SAFETY: structural pin projection — we hold the inner
        // future as the only field and never move it.
        unsafe { self.map_unchecked_mut(|s| &mut s.0).poll(cx) }
    }
}

/// Per-sandbox runtime state held by the backend after a
/// successful `create()`. Dropped from the map by `destroy()`
/// after the VM has been stopped, or by the supervisor task when
/// it observes an unexpected exit.
///
/// `pub(super)` so the sibling [`super::vm_supervisor_task`]
/// module can name the type in its [`super::vm_supervisor_task::Context`].
/// The fields stay private — only the backend itself constructs
/// and consumes the struct.
pub(super) struct ActiveVm {
    /// The arcbox-vz VM handle. Wrapped in Arc so the supervisor
    /// task can poll `vm.state()` concurrently with destroy()'s
    /// `vm.stop()` call. Dropping the last Arc releases the
    /// Objective-C `VZVirtualMachine` retained reference.
    #[allow(dead_code)] // consumed inline via the supervisor + listener tasks
    vm: Arc<arcbox_vz::VirtualMachine>,
    /// Allocated guest CID.
    cid: u32,
    /// Coordinates wall-clock supervisor vs. destroy() cleanup
    /// path — same shape as `NativeLinuxBackend::ActiveSandbox`.
    gate: Arc<ExitGate>,
    /// Supervisor task join handle. `destroy()` drops it after
    /// the cleanup_in_progress mutex is taken so the supervisor
    /// gets cancelled.
    supervisor: tokio::task::JoinHandle<()>,
    /// Per-VM `VZVirtioSocketListener` accept loop join handle.
    /// Dropping cancels the loop; the underlying listener +
    /// delegate are released by arcbox-vz's `Drop` impls.
    listener_task: tokio::task::JoinHandle<()>,
    /// Per-VM egress (vsock port 52001) accept loop join handle
    /// (v1.0/3.5). `Some` only for `DnsAllowList` sandboxes when the
    /// egress proxy is wired; `None` otherwise. `destroy()` aborts it.
    egress_task: Option<tokio::task::JoinHandle<()>>,
    /// Per-VM inference-channel (vsock port 52002) accept loop join
    /// handle (v1.0/phase-7). `Some` only when the spec carries
    /// `Mount::InferenceSocket` and the sink is wired. The loop owns the
    /// sandbox's [`InferenceChannelHandle`]; aborting it (or the VM's
    /// listener dropping) releases the handle and shuts the daemon-side
    /// server down. `destroy()` aborts it.
    inference_task: Option<tokio::task::JoinHandle<()>>,
}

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

/// One `EnvValue::Credential` entry from the spec, deferred to
/// post-handshake delivery (H.3 of v1-prelim-housekeeping). Mirrors
/// the same type in `super::native_linux`; defined locally because
/// the two backend modules are `cfg(target_os = ...)`-gated and
/// never both compile.
#[derive(Debug, Clone)]
struct PendingCredentialEntry {
    name: String,
    handle_id: HandleId,
    operation: CredentialOperation,
}

/// Per-sandbox pending credential set held until handshake. Keyed
/// by `SandboxId` in `NativeMacOsVmBackend::pending_credentials`.
/// The `owning_task` is the same across all entries for a given
/// `create()` call.
#[derive(Debug, Clone)]
struct PendingCredentials {
    owning_task: Option<TaskId>,
    entries: Vec<PendingCredentialEntry>,
}

/// A spec [`Mount::Bind`] resolved into an arcbox-vz virtio-fs share:
/// the host directory `host` is exposed to the guest under the
/// virtio-fs `tag`, which the guest entrypoint mounts at the bind's
/// guest path (`mount -t virtiofs <tag> <guest>`; see
/// `proxenos-agent-entrypoint::mount_shares_from_cmdline`). `readonly`
/// flows through to `SharedDirectory`, which rejects guest writes
/// host-side. Built in `create()` (so the matching `proxenos.mount.<i>`
/// cmdline token can be emitted) and consumed by `build_vm_config`
/// (which materializes the AVF device).
struct VirtioShare {
    tag: String,
    host: PathBuf,
    readonly: bool,
}

/// Constructor inputs for [`NativeMacOsVmBackend::new`]. Bundled
/// rather than passed positionally to avoid clippy's
/// `too_many_arguments` and to keep the daemon's call site
/// readable. Mirrors `NativeLinuxBackendDeps`.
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
    /// vsock_map side is populated by `create()`.
    pub attribution: Arc<Attribution>,
    /// Credential broker. Used by `create()`'s credential
    /// injection path (env-var resolution before kernel cmdline
    /// construction).
    pub broker: Arc<dyn Broker>,
    /// Path to the Linux kernel binary the AVF Linux boot loader
    /// loads at VM start. Sourced from the unpacked macOS guest
    /// image at `${state_dir}/macos-guest/vmlinuz` (see
    /// [`crate::macos_guest_image`]). The daemon resolves it via
    /// `guest_image_paths()` after `unpack_if_needed` runs at
    /// startup, so this path always references an existing file
    /// by the time `create()` runs.
    pub guest_kernel: PathBuf,
    /// Path to the initrd image paired with `guest_kernel`,
    /// `${state_dir}/macos-guest/initrd.img`.
    pub guest_initrd: PathBuf,
    /// Path to the read-only root-disk image attached as `/dev/vda`
    /// in the guest, `${state_dir}/macos-guest/rootdisk.raw`.
    pub guest_rootdisk: PathBuf,
    /// Daemon-side egress proxy (v1.0/3.5). `Some` wires mediated
    /// egress: a `DnsAllowList` sandbox gets a second per-VM vsock
    /// listener on [`NativeMacOsVmBackend::EGRESS_VSOCK_PORT`] routed
    /// here. Unlike the Linux backend there is no socket path — macOS
    /// egress is vsock-only (ADR-0007), so the proxy is never
    /// `bind_uds`'d for the macOS daemon.
    pub egress: Option<Arc<EgressProxy>>,
    /// Daemon-side inference-channel sink (v1.0/phase-7). `Some` wires
    /// the per-sandbox inference channel: a spec carrying
    /// `Mount::InferenceSocket` gets a third per-VM vsock listener on
    /// [`NativeMacOsVmBackend::INFERENCE_VSOCK_PORT`] whose accepted
    /// connections are pushed through the sink (the `egress` injection
    /// pattern). `None` disables the channel entirely.
    pub inference: Option<Arc<dyn InferenceConnectionSink>>,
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
    #[allow(dead_code)] // future: bundle paths derive from this
    state_dir: PathBuf,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    broker: Arc<dyn Broker>,
    /// Linux kernel image path. Always points at the unpacked
    /// embedded guest image (`${state_dir}/macos-guest/vmlinuz`)
    /// in production. The daemon resolves the path via
    /// `macos_guest_image::guest_image_paths` *after* the unpack
    /// step has materialized the file at startup, so every
    /// `create()` call sees a path that already exists.
    guest_kernel: PathBuf,
    guest_initrd: PathBuf,
    guest_rootdisk: PathBuf,
    /// Daemon-side egress proxy (v1.0/3.5). `Some` enables mediated
    /// egress for `DnsAllowList` sandboxes via a per-VM vsock listener
    /// on [`Self::EGRESS_VSOCK_PORT`]; `None` disables it entirely.
    egress: Option<Arc<EgressProxy>>,
    /// Daemon-side inference-channel sink (v1.0/phase-7); see
    /// [`NativeMacOsVmBackendDeps::inference`].
    inference: Option<Arc<dyn InferenceConnectionSink>>,
    /// Per-sandbox runtime state after a successful `create()`.
    /// Removed by `destroy()` and by the supervisor task when an
    /// unobserved VM exit is detected.
    active_vms: Arc<RwLock<HashMap<SandboxId, ActiveVm>>>,
    /// Monotonically-increasing CID allocator. Starts at 3
    /// (Decision 4: CIDs 0, 1, 2 are reserved). Process-local;
    /// daemon restart resets to 3 — reconcile marks all surviving
    /// rows Orphaned so cross-restart CID collisions don't matter.
    next_cid: Arc<AtomicU32>,
    /// Pending-nonce table: `create()` populates an entry here
    /// before booting the VM; `accept_control_handshake` looks
    /// up the entry, bytewise-compares against the inbound hello,
    /// and removes on match. Never persisted to disk — daemon
    /// restarts forfeit pending sandboxes via reconcile.
    pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    /// Pending credential resolutions deferred from `create()` to
    /// post-handshake delivery (H.3 of v1-prelim-housekeeping).
    /// AVF cannot put credentials in `oci_spec::Spec.process.env`
    /// (it has no OCI spec); the original 4.5c code baked
    /// credentials into the kernel cmdline string passed to
    /// `LinuxBootLoader::set_command_line`, which Apple's framework
    /// then copied into its own memory pools — out of Rust's
    /// control. H.3 eliminates that path: credentials are now
    /// delivered via a `CredentialEnv` control-channel frame after
    /// the vsock handshake, the same way as the Linux backend.
    pending_credentials: Arc<RwLock<HashMap<SandboxId, PendingCredentials>>>,
    /// Active control-channel state per sandbox. Populated by
    /// `accept_control_handshake` after a successful handshake;
    /// consulted by `exec_in`/`signal`. Cleared by `destroy()`
    /// and by the supervisor task when the VM exits.
    live_control_channels: Arc<RwLock<HashMap<SandboxId, LiveControlChannel>>>,
    /// Monotonically-increasing exec_id allocator. Wraps after
    /// 2^63 execs in a single daemon process — academic.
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
            guest_kernel: deps.guest_kernel,
            guest_initrd: deps.guest_initrd,
            guest_rootdisk: deps.guest_rootdisk,
            egress: deps.egress,
            inference: deps.inference,
            active_vms: Arc::new(RwLock::new(HashMap::new())),
            // CIDs 0, 1, 2 are reserved (any, loopback, host).
            // Sandboxes start at 3.
            next_cid: Arc::new(AtomicU32::new(3)),
            pending_nonces: Arc::new(RwLock::new(HashMap::new())),
            pending_credentials: Arc::new(RwLock::new(HashMap::new())),
            live_control_channels: Arc::new(RwLock::new(HashMap::new())),
            next_exec_id: Arc::new(AtomicI64::new(1)),
        }
    }

    /// Whether a `LiveControlChannel` has been installed for the
    /// given sandbox — i.e., whether the entrypoint inside the VM
    /// has completed the `SandboxControlHello` handshake.
    /// Polled by integration tests to assert PRD § 4.5's
    /// "reachable from the daemon within 3 seconds of `create`
    /// returning" acceptance criterion.
    pub async fn has_live_control_channel(&self, sandbox_id: SandboxId) -> bool {
        self.live_control_channels
            .read()
            .await
            .contains_key(&sandbox_id)
    }

    /// Vsock port the per-VM `VZVirtioSocketListener` listens on.
    /// Matches the well-known port the daemon attempts (and fails)
    /// to generic-bind in `main.rs`. The guest entrypoint dials
    /// this port to deliver its `SandboxControlHello`.
    pub const CONTROL_VSOCK_PORT: u32 = 52000;

    /// Vsock port the per-VM egress `VZVirtioSocketListener` listens on
    /// (v1.0/3.5). Separate from [`Self::CONTROL_VSOCK_PORT`]; the
    /// in-guest egress relay dials it to tunnel a harness `CONNECT`
    /// through to the daemon-side [`EgressProxy`]. Only installed for
    /// `DnsAllowList` sandboxes when the proxy is wired.
    pub const EGRESS_VSOCK_PORT: u32 = 52001;

    /// Vsock port the per-VM inference-channel `VZVirtioSocketListener`
    /// listens on (v1.0/phase-7) — the third per-VM port, next in the
    /// data-plane sequence after control + egress. The in-guest inference
    /// pump dials it to carry a harness's HTTP request to the daemon's
    /// endpoint. Only installed when the spec carries
    /// `Mount::InferenceSocket` and the sink is wired. Like egress, the
    /// port has **no nonce handshake** — the per-VM listener is the
    /// attribution (the guest asserts nothing).
    pub const INFERENCE_VSOCK_PORT: u32 = crate::inference::INFERENCE_PORT;

    /// Generate a fresh per-sandbox 256-bit nonce. Returns both
    /// hex-encoded form (for the kernel-cmdline carry) and raw
    /// bytes (for the pending-nonces table that
    /// `accept_control_handshake` compares against). Both forms
    /// MUST refer to the same bytes; the entrypoint inside the
    /// guest hex-decodes before sending the handshake.
    fn fresh_nonce_pair() -> Result<(String, [u8; 32]), SandboxError> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)
            .map_err(|e| SandboxError::Backend(format!("getrandom: {e}")))?;
        Ok((proxenos_types::hex(&bytes), bytes))
    }

    /// Round a millicore CPU request up to a whole vCPU count — VZ requires an
    /// integer CPU count — clamped to at least 1, returning `(cpu_count,
    /// effective_millicores)`. Pure arithmetic (no AVF), so the rounding is
    /// unit-tested directly (`cpu_count_and_effective_rounds_up`) without booting
    /// the Virtualization framework. 1500 millicores -> 2 cores -> 2000 effective.
    fn cpu_count_and_effective(cpu_millicores: u32) -> (usize, u32) {
        let count = (cpu_millicores / 1000 + u32::from(cpu_millicores % 1000 > 0)).max(1) as usize;
        (count, count as u32 * 1000)
    }

    /// Build a VM configuration from the spec + image paths + the
    /// per-create kernel-cmdline carry. Validates the config
    /// before returning. Used by `create()`; isolated so the unit
    /// test `build_vm_config_validates_with_minimal_inputs` can
    /// exercise the same path against a fixture spec.
    ///
    /// `cmdline` is fully-formed (sandbox_id + nonce + env carry
    /// already appended); this helper does not synthesize it.
    fn build_vm_config(
        spec: &SandboxSpec,
        guest_kernel: &std::path::Path,
        guest_initrd: &std::path::Path,
        guest_rootdisk: &std::path::Path,
        cmdline: &str,
        shares: &[VirtioShare],
    ) -> Result<
        (
            arcbox_vz::VirtualMachineConfiguration,
            u32,
            Option<std::os::fd::RawFd>,
        ),
        SandboxError,
    > {
        use arcbox_vz::{
            EntropyDeviceConfiguration, GenericPlatform, LinuxBootLoader, SerialPortConfiguration,
            SharedDirectory, SingleDirectoryShare, SocketDeviceConfiguration,
            StorageDeviceConfiguration, VirtioFileSystemDeviceConfiguration,
            VirtualMachineConfiguration,
        };

        let mut config = VirtualMachineConfiguration::new()
            .map_err(|e| SandboxError::Backend(format!("avf vm config: {e}")))?;

        // CPU rounding (Decision 7 / Required-AVF-surface "macOS
        // rounding"): millicores ÷ 1000, rounded up, clamped to at
        // least 1.
        let (cpu_count, effective_cpu_millicores) =
            Self::cpu_count_and_effective(spec.limits.cpu_millicores);
        config.set_cpu_count(cpu_count);

        config.set_memory_size(spec.limits.memory_bytes);

        let platform = GenericPlatform::new()
            .map_err(|e| SandboxError::Backend(format!("avf platform: {e}")))?;
        config.set_platform(platform);

        let mut boot = LinuxBootLoader::new(guest_kernel)
            .map_err(|e| SandboxError::Backend(format!("avf boot loader: {e}")))?;
        boot.set_initial_ramdisk(guest_initrd);
        boot.set_command_line(cmdline);
        config.set_boot_loader(boot);

        let disk =
            StorageDeviceConfiguration::disk_image(guest_rootdisk, true /* read_only */)
                .map_err(|e| SandboxError::Backend(format!("avf disk image: {e}")))?;
        config.add_storage_device(disk);

        let sock = SocketDeviceConfiguration::new()
            .map_err(|e| SandboxError::Backend(format!("avf socket device: {e}")))?;
        config.add_socket_device(sock);

        let entropy = EntropyDeviceConfiguration::new()
            .map_err(|e| SandboxError::Backend(format!("avf entropy device: {e}")))?;
        config.add_entropy_device(entropy);

        // VirtIO console (hvc0 in the guest) — captures kernel boot
        // messages + entrypoint stderr/stdout for observability.
        // The read end of the host-side pipe is returned to
        // `create()`, which spawns a drainer thread that emits
        // `tracing::info!` per line tagged with sandbox_id. The
        // write fd lives inside arcbox-vz's NSFileHandle and stays
        // open until the VM tears down.
        let serial = SerialPortConfiguration::virtio_console()
            .map_err(|e| SandboxError::Backend(format!("avf serial port: {e}")))?;
        let console_read_fd = serial.read_fd();
        config.add_serial_port(serial);

        // Per-bind virtio-fs shares: each `VirtioShare` exposes a host
        // directory to the guest under its tag; the guest entrypoint
        // mounts it at the bind's guest path via the matching
        // `proxenos.mount.<i>` cmdline token. RO shares
        // (`read_only = true`) reject guest writes host-side, so an RO
        // bind denies writes with EROFS even though the guest has no
        // landlock/seccomp (the VM boundary + virtio-fs RO are the
        // enforcement on AVF).
        for share in shares {
            let dir = SharedDirectory::new(&share.host, share.readonly).map_err(|e| {
                SandboxError::Backend(format!(
                    "avf shared directory {}: {e}",
                    share.host.display()
                ))
            })?;
            let single = SingleDirectoryShare::new(dir).map_err(|e| {
                SandboxError::Backend(format!("avf single-directory share {}: {e}", share.tag))
            })?;
            let mut fs = VirtioFileSystemDeviceConfiguration::new(&share.tag).map_err(|e| {
                SandboxError::Backend(format!("avf virtio-fs device {}: {e}", share.tag))
            })?;
            fs.set_share(single);
            config.add_directory_share(fs);
        }

        config
            .validate()
            .map_err(|e| SandboxError::Backend(format!("avf config validate: {e}")))?;

        Ok((config, effective_cpu_millicores, console_read_fd))
    }

    /// Run `vm.start()` with a 30-second timeout. AVF's
    /// `startWithCompletionHandler:` already returns asynchronously
    /// via arcbox-vz's tokio bridge; the outer timeout exists so a
    /// wedged framework doesn't hold the create() path forever.
    /// The `SendFuture` wrapper is the load-bearing soundness step
    /// (see its doc comment).
    async fn start_vm_async(vm: &arcbox_vz::VirtualMachine) -> Result<(), SandboxError> {
        // SAFETY: vm.start()'s !Send-ness comes only from
        // capturing a copy of `self.inner` (a `*mut AnyObject`).
        // The owning `VirtualMachine` has `unsafe impl Send` and
        // the framework's internal dispatch queue makes
        // cross-thread access safe.
        match tokio::time::timeout(Duration::from_secs(30), SendFuture(vm.start())).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(SandboxError::Backend(format!("avf start: {e}"))),
            Err(_) => Err(SandboxError::Backend(
                "avf start: timed out after 30s".into(),
            )),
        }
    }

    /// Best-effort stop with a 12-second outer timeout (longer
    /// than arcbox-vz's internal 10s poll-for-Stopped timeout, so
    /// the inner error path runs preferentially). Used by
    /// `destroy()` and by the supervisor's wall-clock arm. AVF's
    /// `stop()` is documented as force-stop (no graceful shutdown
    /// signal to the guest) — the brief's Decision 7 / 9 accept
    /// this as the v1 path until 4.5d's entrypoint integration
    /// adds a vsock-level "shutdown" frame.
    pub(super) async fn stop_vm_async(vm: &arcbox_vz::VirtualMachine) -> Result<(), SandboxError> {
        // SAFETY: see start_vm_async — same argument.
        match tokio::time::timeout(Duration::from_secs(12), SendFuture(vm.stop())).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(SandboxError::Backend(format!("avf stop: {e}"))),
            Err(_) => Err(SandboxError::Backend(
                "avf stop: timed out after 12s".into(),
            )),
        }
    }

    /// Create a macOS-VM sandbox (4.5c lifecycle).
    pub async fn create(
        self: &Arc<Self>,
        pass: CapabilityCheckPass,
        spec: SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
        network_policy_cap: Option<CapabilityId>,
    ) -> Result<Sandbox, SandboxError> {
        if matches!(spec.kind_requested, SandboxKindRequest::Wasm) {
            return Err(SandboxError::KindMismatch {
                operation: "create",
                expected: SandboxKind::NativeMacOsVm,
                actual: SandboxKind::WasmInstance,
            });
        }

        let guest_kernel = self.guest_kernel.as_path();
        let guest_initrd = self.guest_initrd.as_path();
        let guest_rootdisk = self.guest_rootdisk.as_path();

        let sandbox_id = SandboxId(Uuid::new_v4());
        let (nonce_hex, nonce_bytes) = Self::fresh_nonce_pair()?;
        let cid = self.next_cid.fetch_add(1, Ordering::Relaxed);

        // H.3 of v1-prelim-housekeeping: credentials are NO LONGER
        // resolved at create-time and NO LONGER baked into the
        // kernel cmdline string. The cmdline is passed through
        // `LinuxBootLoader::set_command_line` into Apple's
        // Virtualization framework, which copies it into its own
        // Objective-C memory pools — out of Rust's control and
        // unscrubbable. Credentials are now deferred to
        // post-handshake delivery via a `CredentialEnv`
        // control-channel frame (see `accept_control_handshake`).
        // The cmdline carries only literal env entries plus the
        // standard proxenos identity tokens.
        let mut literal_env: Vec<String> = Vec::new();
        let mut pending_creds: Vec<PendingCredentialEntry> = Vec::new();
        for entry in &spec.env {
            match &entry.value {
                EnvValue::Literal(v) => {
                    literal_env.push(format!("{}={v}", entry.name));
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

        // v1.0/3.5: when mediated egress is wired for a `DnsAllowList`
        // sandbox, inject the same proxy env the Linux backend's
        // `oci_spec` puts in the OCI process env — `PROXENOS_EGRESS_PROXY`
        // (which both addresses the in-guest relay's loopback bind and
        // gates the entrypoint's relay startup) plus the conventional
        // `http(s)_proxy` vars the harness's HTTP clients read. They ride
        // the kernel cmdline as literal env, exactly like `spec.env`, so
        // they reach the entrypoint and every exec child identically. The
        // address is the single shared `EGRESS_RELAY_ADDR` const.
        if self.egress.is_some() && matches!(spec.networking, NetworkingMode::DnsAllowList(_)) {
            literal_env.push(format!(
                "PROXENOS_EGRESS_PROXY={}",
                crate::egress::EGRESS_RELAY_ADDR
            ));
            let proxy_url = format!("http://{}", crate::egress::EGRESS_RELAY_ADDR);
            for key in ["http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY"] {
                literal_env.push(format!("{key}={proxy_url}"));
            }
            // Guest-loopback targets must NEVER route through the egress
            // relay: proxying 127.0.0.1 is meaningless at best, and for the
            // v1.0/phase-7 inference pump it is fatal — the harness's HTTP
            // client would send the brokered request as an absolute-form
            // plain-HTTP request the CONNECT-only proxy answers with a
            // bodyless 400 (live-found at the 7.4 AVF flagship: claude
            // honors `http_proxy` even for 127.0.0.1; the decision-1
            // "NO_PROXY bypass" must be injected, not assumed). Both
            // spellings: clients differ on case.
            for key in ["NO_PROXY", "no_proxy"] {
                literal_env.push(format!("{key}=localhost,127.0.0.1,::1"));
            }
        }

        // v1.0/phase-7: the inference channel rides the same literal-env
        // mechanism — `PROXENOS_INFERENCE_LISTEN` both gates the
        // entrypoint's pump startup and tells it where to bind (the
        // `PROXENOS_EGRESS_PROXY` precedent). Injected iff the spec
        // carries the directive AND the sink is wired, matching the
        // listener install below.
        let inference_wired =
            self.inference.is_some() && spec.mounts.contains(&Mount::InferenceSocket);
        if inference_wired {
            literal_env.push(format!(
                "{}={}",
                crate::inference::INFERENCE_LISTEN_ENV,
                crate::inference::INFERENCE_GUEST_ADDR
            ));
        }

        // Translate spec mounts into AVF guest mounts. `Bind` → a
        // per-share virtio-fs device (the host dir exposed under a
        // generated tag) plus a `proxenos.mount.<i>` cmdline token the
        // guest entrypoint mounts at the bind's guest path. `Tmpfs` →
        // a `proxenos.tmpfs.<i>` token (a guest-side tmpfs; no host
        // device). `DaemonSocket` is intentionally skipped: the AVF
        // guest reaches the daemon over vsock (CID=2, port 52000),
        // never a bind-mounted socket — the host socket is NEVER
        // exposed inside a sandbox (ADR-0007 D1). The tag↔token pairing
        // here must stay in lockstep with `build_vm_config`, which
        // materializes the device for the same tag.
        let mut shares: Vec<VirtioShare> = Vec::new();
        let mut mount_tokens: Vec<String> = Vec::new();
        let mut tmpfs_n = 0usize;
        for m in &spec.mounts {
            match m {
                Mount::Bind {
                    host,
                    guest,
                    readonly,
                } => {
                    let tag = format!("proxenos_mount_{}", shares.len());
                    mount_tokens.push(format!(
                        "proxenos.mount.{}={tag}:{}:{}",
                        shares.len(),
                        guest.display(),
                        if *readonly { "ro" } else { "rw" }
                    ));
                    shares.push(VirtioShare {
                        tag,
                        host: host.clone(),
                        readonly: *readonly,
                    });
                }
                Mount::Tmpfs { guest, size_bytes } => {
                    mount_tokens.push(format!(
                        "proxenos.tmpfs.{tmpfs_n}={}:{size_bytes}",
                        guest.display(),
                    ));
                    tmpfs_n += 1;
                }
                Mount::DaemonSocket => {}
                // The inference-channel directive (v1.0/phase-7) is not a
                // guest mount on AVF: it gates the third per-VM vsock
                // listener (INFERENCE_VSOCK_PORT) installed below, the
                // same way control + egress ride vsock rather than
                // bind-mounted sockets.
                Mount::InferenceSocket => {}
            }
        }

        // `proxenos.transport=vsock` tells the entrypoint to ignore
        // the env-var identity path and connect via AF_VSOCK to
        // (CID=2, port=52000) instead. Required by 4.5d's
        // entrypoint dispatch.
        //
        // `init=/sbin/proxenos-init` is a trampoline shell script
        // (see `assets/macos-guest/Containerfile`) that modprobes
        // vsock + vmw_vsock_virtio_transport before exec'ing the
        // real entrypoint. Debian's `linux-image-cloud-arm64` ships
        // these as modules but doesn't auto-load them at boot —
        // without the trampoline, the entrypoint's
        // `socket(AF_VSOCK, ...)` fails before the handshake can
        // start.
        let mut cmdline = format!(
            "proxenos.sandbox_id={} proxenos.nonce={} proxenos.transport=vsock \
             console=hvc0 root=/dev/vda ro \
             init=/sbin/proxenos-init",
            sandbox_id, nonce_hex
        );
        // Literal env rides as NAMESPACED `proxenos.env.<i>=` tokens, the
        // same scheme as the mount plan. Raw `NAME=value` cmdline entries
        // are consumed by the guest's initramfs boot and never reach PID
        // 1's environment (found at v1.0/4.7: the recipe-injected env —
        // PATH, the endpoint vars — silently vanished, while the prior
        // live suites masked it by passing per-exec env explicitly);
        // `proxenos.*` tokens survive in /proc/cmdline, where the
        // entrypoint's `apply_env_from_cmdline` applies them before any
        // exec.
        for (i, lit) in literal_env.iter().enumerate() {
            cmdline.push(' ');
            cmdline.push_str(&format!("proxenos.env.{i}={lit}"));
        }
        for tok in &mount_tokens {
            cmdline.push(' ');
            cmdline.push_str(tok);
        }

        let (config, effective_cpu_millicores, console_read_fd) = match Self::build_vm_config(
            &spec,
            guest_kernel,
            guest_initrd,
            guest_rootdisk,
            &cmdline,
            &shares,
        ) {
            Ok(c) => c,
            Err(e) => {
                self.audit_create_failed(&spec, "avf_config_invalid", &e.to_string(), pass)
                    .await;
                return Err(e);
            }
        };

        let vm = match config.build() {
            Ok(v) => Arc::new(v),
            Err(e) => {
                let err = SandboxError::Backend(format!("avf build: {e}"));
                self.audit_create_failed(&spec, "avf_config_invalid", &err.to_string(), pass)
                    .await;
                return Err(err);
            }
        };

        // Pre-start: register the nonce + CID so a fast-handshaking
        // guest can't race the inserts. H.3: also register any
        // pending credentials for post-handshake delivery.
        self.attribution.register_vsock(cid, sandbox_id).await;
        self.pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce_bytes);
        if !pending_creds.is_empty() {
            self.pending_credentials.write().await.insert(
                sandbox_id,
                PendingCredentials {
                    owning_task,
                    entries: pending_creds,
                },
            );
        }

        if let Err(e) = Self::start_vm_async(&vm).await {
            // Roll back pre-start registrations.
            self.attribution.unregister_vsock(cid).await;
            self.pending_nonces.write().await.remove(&sandbox_id);
            self.pending_credentials.write().await.remove(&sandbox_id);
            self.audit_create_failed(&spec, "avf_start", &e.to_string(), pass)
                .await;
            return Err(e);
        }

        // Spawn a console-drainer thread (4.5e+): pull lines from
        // the virtio_console fd, emit each as `tracing::info!`
        // tagged with sandbox_id. Lets `cargo test` (with
        // `RUST_LOG=info`) and production daemons surface guest
        // kernel + entrypoint output. Thread terminates on EOF
        // (VM destroy closes the pipe).
        if let Some(fd) = console_read_fd {
            let sid = sandbox_id;
            std::thread::Builder::new()
                .name(format!("proxenos-vm-console-{cid}"))
                .spawn(move || {
                    use std::io::BufRead;
                    use std::os::fd::FromRawFd;
                    // SAFETY: fd produced by
                    // SerialPortConfiguration::virtio_console(); not
                    // held elsewhere; ownership transferred to File
                    // which closes on drop.
                    let file = unsafe { std::fs::File::from_raw_fd(fd) };
                    let reader = std::io::BufReader::new(file);
                    for line in reader.lines() {
                        match line {
                            Ok(l) => tracing::info!(
                                sandbox_id = %sid,
                                "guest console: {}",
                                l
                            ),
                            Err(_) => break,
                        }
                    }
                })
                .ok();
        }

        // VM is running. Install the per-VM
        // VZVirtioSocketListener and the accept-loop task that
        // routes inbound guest connections to
        // `accept_control_handshake`. On macOS this is the only
        // way host-side vsock works (see main.rs comment).
        let listener = match vm.socket_devices().first() {
            Some(dev) => match dev.listen(Self::CONTROL_VSOCK_PORT) {
                Ok(l) => l,
                Err(e) => {
                    let err = SandboxError::Backend(format!("avf listener install: {e}"));
                    self.attribution.unregister_vsock(cid).await;
                    self.pending_nonces.write().await.remove(&sandbox_id);
                    self.pending_credentials.write().await.remove(&sandbox_id);
                    let _ = Self::stop_vm_async(&vm).await;
                    self.audit_create_failed(&spec, "avf_listener_install", &err.to_string(), pass)
                        .await;
                    return Err(err);
                }
            },
            None => {
                let err = SandboxError::Backend(
                    "avf vm has no socket devices after start (config bug)".into(),
                );
                self.attribution.unregister_vsock(cid).await;
                self.pending_nonces.write().await.remove(&sandbox_id);
                self.pending_credentials.write().await.remove(&sandbox_id);
                let _ = Self::stop_vm_async(&vm).await;
                self.audit_create_failed(&spec, "avf_listener_install", &err.to_string(), pass)
                    .await;
                return Err(err);
            }
        };

        // v1.0/3.5: a second per-VM listener on EGRESS_VSOCK_PORT (52001)
        // for mediated egress, installed only for `DnsAllowList`
        // sandboxes when the proxy is wired. It shares the VM's single
        // socket device with the control listener (arcbox-vz multiplexes
        // ports per device — `listen` takes `&self`), and the control
        // `listen` above already proved the device is present.
        let egress_listener = if self.egress.is_some()
            && matches!(spec.networking, NetworkingMode::DnsAllowList(_))
        {
            let result = match vm.socket_devices().first() {
                Some(dev) => dev
                    .listen(Self::EGRESS_VSOCK_PORT)
                    .map_err(|e| e.to_string()),
                None => Err("vm has no socket device for egress listener".to_string()),
            };
            match result {
                Ok(l) => Some(l),
                Err(detail) => {
                    let err =
                        SandboxError::Backend(format!("avf egress listener install: {detail}"));
                    self.attribution.unregister_vsock(cid).await;
                    self.pending_nonces.write().await.remove(&sandbox_id);
                    self.pending_credentials.write().await.remove(&sandbox_id);
                    let _ = Self::stop_vm_async(&vm).await;
                    self.audit_create_failed(
                        &spec,
                        "avf_egress_listener_install",
                        &err.to_string(),
                        pass,
                    )
                    .await;
                    return Err(err);
                }
            }
        } else {
            None
        };

        // v1.0/phase-7: the third per-VM listener, on
        // INFERENCE_VSOCK_PORT (52002) — same data-plane shape as the
        // egress listener above, gated on the spec's
        // `Mount::InferenceSocket` directive + the wired sink.
        let inference_listener = if inference_wired {
            let result = match vm.socket_devices().first() {
                Some(dev) => dev
                    .listen(Self::INFERENCE_VSOCK_PORT)
                    .map_err(|e| e.to_string()),
                None => Err("vm has no socket device for inference listener".to_string()),
            };
            match result {
                Ok(l) => Some(l),
                Err(detail) => {
                    let err =
                        SandboxError::Backend(format!("avf inference listener install: {detail}"));
                    self.attribution.unregister_vsock(cid).await;
                    self.pending_nonces.write().await.remove(&sandbox_id);
                    self.pending_credentials.write().await.remove(&sandbox_id);
                    let _ = Self::stop_vm_async(&vm).await;
                    self.audit_create_failed(
                        &spec,
                        "avf_inference_listener_install",
                        &err.to_string(),
                        pass,
                    )
                    .await;
                    return Err(err);
                }
            }
        } else {
            None
        };

        let now = OffsetDateTime::now_utc();
        let sandbox = Sandbox {
            id: sandbox_id,
            kind: SandboxKind::NativeMacOsVm,
            name: format!("{}-{}", spec.name_hint, &sandbox_id.to_string()[..8]),
            owner_user: owner,
            owning_task,
            created_by_session: by_session,
            authorizing_capability: pass.capability_id(),
            created_at: now,
            terminated_at: None,
            termination_reason: None,
            limits: spec.limits,
        };
        let record = SandboxRecord {
            sandbox: sandbox.clone(),
            spec_payload: crate::codec::encode_spec(&spec),
            limits_payload: crate::codec::encode_limits(&spec.limits),
            wasm_module_id: None,
            backend_handle: Some(format!("vm_{cid}")),
            effective_cpu_millicores,
            label: spec.label.clone(),
            network_policy_capability_id: network_policy_cap,
            network_policy_blob: crate::codec::encode_network_policy_blob(&spec.networking),
        };
        if let Err(insert_err) = self.store.insert_sandbox(&record).await {
            self.attribution.unregister_vsock(cid).await;
            self.pending_nonces.write().await.remove(&sandbox_id);
            self.pending_credentials.write().await.remove(&sandbox_id);
            let _ = Self::stop_vm_async(&vm).await;
            return Err(insert_err);
        }

        let gate = Arc::new(ExitGate::default());
        let supervisor = super::vm_supervisor_task::spawn(super::vm_supervisor_task::Context {
            sandbox_id,
            vm: vm.clone(),
            wall_time: spec.limits.wall_time,
            gate: gate.clone(),
            store: self.store.clone(),
            audit: self.audit.clone(),
            attribution: self.attribution.clone(),
            actor_user: owner,
            cid,
            live_control_channels: self.live_control_channels.clone(),
            pending_nonces: self.pending_nonces.clone(),
            active_vms: self.active_vms.clone(),
        });
        let listener_task = tokio::spawn(run_vsock_listener_loop(
            listener,
            Arc::clone(self),
            sandbox_id,
        ));

        // v1.0/3.5: register the egress policy and spawn the egress
        // accept loop before exposing the sandbox as active, so a
        // connection that arrives the instant the guest relay dials 52001
        // finds a registered policy. v1.0/3.7: the authorizing capability
        // is the `NetworkPolicy` capability the create-time gate validated
        // against this spec's requested policy (`network_policy_cap`), not
        // the `SandboxLifecycle` `pass` — mirroring the Linux backend, the
        // proxy's per-connection re-check now passes on the allow path. The
        // gate guarantees `Some` whenever `networking` is `DnsAllowList`.
        if let (Some(egress), NetworkingMode::DnsAllowList(policy)) =
            (&self.egress, &spec.networking)
        {
            let np_cap = network_policy_cap
                .expect("DnsAllowList sandbox reached create without a network-policy capability");
            egress
                .register_sandbox_policy(sandbox_id, policy.clone(), np_cap, by_session, None)
                .await;
        }
        let egress_task =
            match (egress_listener, self.egress.clone()) {
                (Some(egress_listener), Some(egress)) => Some(tokio::spawn(
                    run_egress_listener_loop(egress_listener, egress, sandbox_id),
                )),
                _ => None,
            };

        // v1.0/phase-7: open the per-sandbox inference channel and spawn
        // its accept loop. The loop owns the handle — when it ends (VM
        // death drops the listener, or destroy aborts the task) the
        // handle drops and the daemon-side server drains.
        let inference_task = match (inference_listener, self.inference.clone()) {
            (Some(inference_listener), Some(sink)) => {
                let handle = sink.open(sandbox_id);
                Some(tokio::spawn(run_inference_listener_loop(
                    inference_listener,
                    handle,
                    sandbox_id,
                )))
            }
            _ => None,
        };

        self.active_vms.write().await.insert(
            sandbox_id,
            ActiveVm {
                vm,
                cid,
                gate,
                supervisor,
                listener_task,
                egress_task,
                inference_task,
            },
        );

        // Only literal env entries are baked into the kernel
        // cmdline now — credentials travel via the post-handshake
        // `CredentialEnv` control-channel frame (H.3). The
        // framework's NSString copy of the cmdline retains the
        // literal env vars for the VM's lifetime; literals are not
        // credential material, so the retention is no longer a
        // zeroization concern.
        drop(literal_env);

        let payload = SandboxCreatedPayload {
            sandbox_id: sandbox_id.to_string(),
            kind: crate::codec::kind_str(SandboxKind::NativeMacOsVm).to_string(),
            owner_user: owner.to_string(),
            owning_task: owning_task.map(|t| t.to_string()).unwrap_or_default(),
            authorizing_capability: pass.capability_id().to_string(),
            effective_cpu_millicores,
            label: spec.label.clone(),
        };
        let event =
            proxenos_audit::build_event(payload, Some(owner), Some(by_session), owning_task, None);
        self.audit
            .append(event)
            .await
            .map_err(|e| SandboxError::Backend(format!("audit append: {e}")))?;

        Ok(sandbox)
    }

    async fn audit_create_failed(
        &self,
        spec: &SandboxSpec,
        reason: &str,
        detail: &str,
        pass: CapabilityCheckPass,
    ) {
        let spec_kind = match spec.kind_requested {
            SandboxKindRequest::Native => "native",
            SandboxKindRequest::Wasm => "wasm",
        };
        let payload = SandboxCreateFailedPayload {
            spec_kind: spec_kind.to_string(),
            reason: reason.to_string(),
            detail: detail.to_string(),
            authorizing_capability: pass.capability_id().to_string(),
        };
        let event = proxenos_audit::build_event(payload, None, None, None, None);
        self.audit.append_or_log(event).await;
    }

    /// Run a command inside an existing macOS-VM sandbox (4.5c).
    /// Mirrors `NativeLinuxBackend::exec_in` line-for-line;
    /// duplicated rather than abstracted per CLAUDE.md "no
    /// premature abstraction" — 4.7's `SandboxRegistry`
    /// composition is the natural place to factor this if a
    /// third backend appears.
    pub async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError> {
        let exec_id = self.next_exec_id.fetch_add(1, Ordering::Relaxed);
        let argv_hash = sha256_argv_hash(&command.argv);
        let wall_time_ms = command.wall_time.as_millis() as u64;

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

        let started = super::exec_started_payload(
            sandbox_id,
            &argv_hash,
            &pass.capability_id().to_string(),
            wall_time_ms,
            false,
        );
        let event = proxenos_audit::build_event(started, None, None, None, Some(sandbox_id));
        self.audit.append_or_log(event).await;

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
            peak_memory_bytes: 0,
        };

        if termination.is_none() && exit_code_opt == Some(0) {
            let payload = SandboxExecCompletedPayload {
                sandbox_id: sandbox_id.to_string(),
                argv_hash,
                exit_code: 0,
                wall_time_elapsed_ms: elapsed.as_millis() as u64,
                peak_memory_bytes: 0,
            };
            let event = proxenos_audit::build_event(payload, None, None, None, Some(sandbox_id));
            self.audit.append_or_log(event).await;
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

    /// Send a signal to a macOS-VM sandbox's entrypoint (4.5c).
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
                signal: super::signal_to_int(signal),
            })),
        };
        sender
            .send(frame)
            .await
            .map_err(|_| SandboxError::Backend("control channel closed".into()))?;

        let payload = SandboxSignalSentPayload {
            sandbox_id: sandbox_id.to_string(),
            signal: super::signal_str(signal).to_string(),
            authorizing_capability: pass.capability_id().to_string(),
        };
        let event = proxenos_audit::build_event(payload, None, None, None, Some(sandbox_id));
        self.audit.append_or_log(event).await;
        Ok(())
    }

    async fn audit_exec_failed(
        &self,
        sandbox_id: SandboxId,
        argv_hash: &str,
        reason: &str,
        detail: &str,
    ) {
        let payload = super::exec_failed_payload(sandbox_id, argv_hash, reason, detail);
        let event = proxenos_audit::build_event(payload, None, None, None, Some(sandbox_id));
        self.audit.append_or_log(event).await;
    }

    async fn cleanup_active_exec(&self, sandbox_id: SandboxId, exec_id: i64) {
        let channels = self.live_control_channels.read().await;
        if let Some(ch) = channels.get(&sandbox_id) {
            ch.active_execs.lock().await.remove(&exec_id);
        }
    }

    /// Destroy a macOS-VM sandbox (4.5c).
    ///
    /// Sequence:
    /// 1. Remove the `ActiveVm` from the map (idempotent — a
    ///    second destroy() returns `Ok(())`).
    /// 2. Set `gate.destroy_owns_cleanup = true` so the supervisor
    ///    becomes a no-op on its next terminal-state observation.
    /// 3. Acquire `gate.cleanup_in_progress` so the wall-clock
    ///    supervisor can't race the stop+cleanup.
    /// 4. `stop_vm_async` (5s timeout). AVF's `stop` is the only
    ///    available shutdown — there is no force-kill below it.
    /// 5. Clean attribution + pending-nonces +
    ///    live_control_channels.
    /// 6. Mark the row terminated with the supplied reason in the
    ///    audit (the column stores `Killed { signal: 9 }` to
    ///    mirror the Linux backend's convention; the operator's
    ///    text reason goes into the audit `reason` field).
    /// 7. Emit `sandbox.destroyed`.
    pub async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        // Unregister the egress policy up front (idempotent), mirroring
        // the Linux backend: it happens even when the supervisor already
        // reaped `active` on an unobserved exit and we early-return on
        // the `None` arm below, so the proxy's registry doesn't leak a
        // dead sandbox's policy. (The unobserved-exit path itself does
        // not unregister — harmless: the per-VM egress listener's accept
        // loop ends when the VM's socket device drops, and a dead
        // sandbox's registry entry is benign.)
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }

        let active = match self.active_vms.write().await.remove(&sandbox_id) {
            Some(a) => a,
            None => return Ok(()),
        };

        active
            .gate
            .destroy_owns_cleanup
            .store(true, Ordering::Release);
        let _cleanup_guard = active.gate.cleanup_in_progress.lock().await;

        // Cancel the supervisor + listener tasks. The supervisor
        // will exit silently because destroy_owns_cleanup is set;
        // the listener task's accept loop terminates when the
        // underlying VZVirtioSocketListener is dropped (which
        // happens during stop_vm_async or via Drop on
        // active.vm).
        active.supervisor.abort();
        active.listener_task.abort();
        if let Some(egress_task) = &active.egress_task {
            egress_task.abort();
        }
        // Aborting the inference accept loop drops the sandbox's
        // InferenceChannelHandle, which shuts the daemon-side inference
        // server for this sandbox down (graceful drain).
        if let Some(inference_task) = &active.inference_task {
            inference_task.abort();
        }

        let _ = Self::stop_vm_async(&active.vm).await;

        self.attribution.unregister_vsock(active.cid).await;
        self.pending_nonces.write().await.remove(&sandbox_id);
        self.pending_credentials.write().await.remove(&sandbox_id);
        self.live_control_channels.write().await.remove(&sandbox_id);

        let when = OffsetDateTime::now_utc();
        self.store
            .mark_sandbox_terminated(sandbox_id, when, TerminationReason::Killed { signal: 9 })
            .await?;

        let owner = self
            .store
            .get_sandbox(sandbox_id)
            .await?
            .map(|r| r.sandbox.owner_user)
            .ok_or(SandboxError::NotFound)?;
        let payload =
            super::destroyed_payload(sandbox_id, &reason, &pass.capability_id().to_string());
        let event = proxenos_audit::build_event(payload, Some(owner), None, None, None);
        self.audit
            .append(event)
            .await
            .map_err(|e| SandboxError::Backend(format!("audit append: {e}")))?;

        Ok(())
    }

    /// Reconcile macOS-VM sandboxes at daemon startup (4.5c).
    ///
    /// AVF VMs don't survive daemon-process exit — the
    /// `VZVirtualMachine` retained references die with the
    /// daemon, and AVF exposes no "list running VMs" API. So
    /// any `terminated_at IS NULL` row with `kind = 'native_macos_vm'`
    /// at boot is, by definition, an orphan that the previous
    /// daemon process didn't get a chance to mark. We mark them
    /// all `Orphaned` and emit `sandbox.orphan_reconciled` with
    /// reason `"daemon_restart"` (Decision 9; new reason string
    /// extending the existing append-only set).
    pub async fn reconcile_at_startup(&self) -> Result<ReconcileReport, SandboxError> {
        let active = self.store.list_active_native_macos().await?;
        let mut report = ReconcileReport {
            probed: active.len(),
            orphaned_terminated: 0,
        };
        for record in active {
            let sandbox_id = record.sandbox.id;
            let owner = record.sandbox.owner_user;
            let when = OffsetDateTime::now_utc();
            let _ = self
                .store
                .mark_sandbox_terminated(sandbox_id, when, TerminationReason::Orphaned)
                .await;
            let payload = SandboxOrphanReconciledPayload {
                sandbox_id: sandbox_id.to_string(),
                reason: "daemon_restart".to_string(),
            };
            let event =
                proxenos_audit::build_event(payload, Some(owner), None, None, Some(sandbox_id));
            self.audit.append_or_log(event).await;
            report.orphaned_terminated += 1;
        }
        Ok(report)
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

        // 4. Spawn the LiveControlChannel (its owner task begins draining the
        // outgoing mpsc immediately) and keep a clone of the outgoing sender.
        // We do NOT insert it into `live_control_channels` yet: credentials
        // must be enqueued first (step 5) so the `CredentialEnv` frame is
        // ordered ahead of any exec. `exec_in` returns `not_found` until the
        // insert in step 6, so the first exec a caller lands necessarily
        // arrives after the credentials. (Mirrors the Linux backend fix.)
        let channel = LiveControlChannel::spawn(hello.sandbox_id, conn);
        let outgoing = channel.outgoing.clone();

        // 5. H.3: deliver pending credentials. Mirrors the Linux
        // backend's flow. The control_channel owner task scrubs the
        // in-frame strings via `String::zeroize()` after `conn.send`
        // returns.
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
                    "macOS credential delivery failed; agent will see env vars as unset"
                );
            }
        }

        // 6. Only NOW expose the channel to `exec_in` — the `CredentialEnv`
        // frame is already enqueued ahead of any exec the caller can dispatch.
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

impl NativeMacOsVmBackend {
    /// Resolve each pending credential via the broker, assemble a
    /// `CredentialEnv` frame, and push it onto the
    /// LiveControlChannel's outgoing mpsc. Mirrors the Linux
    /// backend's `send_credential_env`; the owner task handles the
    /// post-send scrub.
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

/// Per-VM `VZVirtioSocketListener` accept loop. The macOS
/// equivalent of `proxenos-daemon`'s centralized accept loop —
/// see main.rs's WARN message for why it lives here per-VM
/// instead. For every guest dial-in:
///
/// 1. Wrap the AVF-supplied fd as a `proxenos_ipc::Connection`
///    with `peer.cid = backend.cid_of(sandbox_id)`.
/// 2. Spawn a short-lived task that reads the first frame off
///    the wire. The frame MUST be `SandboxControlHello`; if not,
///    the connection is rejected with `bad_request` and dropped.
/// 3. The handshake task hands the connection +
///    `SandboxControlHello` to `accept_control_handshake` for
///    nonce + CID verification and installation of the
///    `LiveControlChannel`.
///
/// On listener accept-error the loop logs + breaks. Drop on the
/// `JoinHandle` cancels the loop.
async fn run_vsock_listener_loop(
    mut listener: arcbox_vz::VirtioSocketListener,
    backend: Arc<NativeMacOsVmBackend>,
    sandbox_id: SandboxId,
) {
    loop {
        let conn = match listener.accept().await {
            Ok(c) => c,
            Err(e) => {
                tracing::debug!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "macOS per-VM vsock listener accept loop ending"
                );
                break;
            }
        };
        let fd = conn.into_raw_fd();
        let cid = {
            let active = backend.active_vms.read().await;
            active.get(&sandbox_id).map(|v| v.cid)
        };
        let Some(cid) = cid else {
            // VM was already torn down; close the inbound fd.
            // SAFETY: fd is the raw fd from `into_raw_fd`, owned.
            unsafe {
                libc::close(fd);
            }
            continue;
        };
        let backend_clone = Arc::clone(&backend);
        tokio::spawn(async move {
            if let Err(e) = handshake_one_conn(backend_clone, sandbox_id, fd, cid).await {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "macOS guest handshake failed"
                );
            }
        });
    }
}

/// Per-VM egress accept loop (v1.0/3.5). The egress analogue of
/// [`run_vsock_listener_loop`], serving the second per-VM listener on
/// [`NativeMacOsVmBackend::EGRESS_VSOCK_PORT`]. Each guest dial-in is a
/// `CONNECT` tunnel the in-guest egress relay opened; the AVF-supplied
/// fd is wrapped as a raw [`AsyncVsockStream`] and handed to the shared
/// [`EgressProxy`], which parses the `CONNECT`, matches the policy,
/// re-checks the capability, audits, and (on allow) splices the tunnel.
///
/// The originating sandbox is this listener's own `sandbox_id` — the
/// listener is per-VM, so no per-connection attribution lookup is needed
/// (unlike the UDS path's `SO_PEERCRED`). On listener accept-error the
/// loop logs + breaks (the VM stopped and the underlying listener
/// dropped). Drop on the `JoinHandle` cancels the loop.
async fn run_egress_listener_loop(
    mut listener: arcbox_vz::VirtioSocketListener,
    egress: Arc<EgressProxy>,
    sandbox_id: SandboxId,
) {
    loop {
        let conn = match listener.accept().await {
            Ok(c) => c,
            Err(e) => {
                tracing::debug!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "macOS per-VM egress listener accept loop ending"
                );
                break;
            }
        };
        let fd = conn.into_raw_fd();
        // SAFETY: `fd` came from `VirtioSocketConnection::into_raw_fd`,
        // which transfers ownership exactly once. `from_owned_raw_fd`
        // adopts it; on error it has already closed the fd (the
        // `VsockStream` it built is dropped), so we must NOT close it
        // again here.
        let stream = match unsafe { AsyncVsockStream::from_owned_raw_fd(fd) } {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "wrap egress vsock fd failed; dropping connection"
                );
                continue;
            }
        };
        let egress = Arc::clone(&egress);
        tokio::spawn(async move {
            egress.serve_vsock_connection(sandbox_id, stream).await;
        });
    }
}

/// Per-VM inference-channel accept loop (v1.0/phase-7). The third
/// instance of the per-VM listener pattern, on
/// [`NativeMacOsVmBackend::INFERENCE_VSOCK_PORT`]. Each guest dial-in is
/// one HTTP connection the in-guest inference pump opened on behalf of a
/// harness; the AVF-supplied fd is wrapped as a raw [`AsyncVsockStream`]
/// and pushed through the sandbox's [`InferenceChannelHandle`] — the
/// daemon's endpoint serves it with structural `sandbox:<id>`
/// attribution. Like egress, no per-connection attribution lookup and
/// **no handshake**: the per-VM listener is the identity.
///
/// The loop owns the handle; when it ends (VM stopped → listener dropped
/// → accept error, or destroy aborts the task) the handle drops and the
/// daemon-side server for this sandbox drains. Push failures mean the
/// daemon side is gone (shutdown) — the stream is dropped and the guest
/// sees a closed connection.
async fn run_inference_listener_loop(
    mut listener: arcbox_vz::VirtioSocketListener,
    handle: InferenceChannelHandle,
    sandbox_id: SandboxId,
) {
    loop {
        let conn = match listener.accept().await {
            Ok(c) => c,
            Err(e) => {
                tracing::debug!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "macOS per-VM inference listener accept loop ending"
                );
                break;
            }
        };
        let fd = conn.into_raw_fd();
        // SAFETY: `fd` came from `VirtioSocketConnection::into_raw_fd`,
        // which transfers ownership exactly once. `from_owned_raw_fd`
        // adopts it; on error it has already closed the fd (the
        // `VsockStream` it built is dropped), so we must NOT close it
        // again here.
        let stream = match unsafe { AsyncVsockStream::from_owned_raw_fd(fd) } {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "wrap inference vsock fd failed; dropping connection"
                );
                continue;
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

/// Wrap an AVF-supplied vsock fd, read the first frame, ensure
/// it's `SandboxControlHello`, and hand the connection to the
/// backend's `accept_control_handshake`.
async fn handshake_one_conn(
    backend: Arc<NativeMacOsVmBackend>,
    sandbox_id: SandboxId,
    fd: std::os::fd::RawFd,
    cid: u32,
) -> Result<(), SandboxError> {
    // SAFETY: fd came from `arcbox_vz::VirtioSocketConnection::into_raw_fd`,
    // which transfers ownership exactly once and stops dropping
    // the wrapper.
    let mut conn = unsafe { Connection::from_owned_vsock_fd(fd, cid) }
        .map_err(|e| SandboxError::Backend(format!("wrap vsock fd: {e}")))?;

    let frame: ipc::ClientFrame = match conn.recv().await {
        Ok(Some(f)) => f,
        Ok(None) => {
            return Err(SandboxError::Backend(
                "guest closed connection before first frame".into(),
            ));
        }
        Err(e) => {
            return Err(SandboxError::Backend(format!("read first frame: {e}")));
        }
    };
    let hello = match frame.body {
        Some(ipc::client_frame::Body::SandboxControlHello(h)) => h,
        Some(_) | None => {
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

    // Decode sandbox_id + nonce + check binding.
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
            "claimed sandbox_id does not match this listener's VM",
        )
        .await;
        return Err(SandboxError::Backend(
            "sandbox_id mismatch on per-VM listener".into(),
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
                sandbox_id,
                nonce,
                request_id: frame.request_id,
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{NetworkingMode, ResourceLimits, WasiFeatures};
    use proxenos_audit::SqliteAuditLog;
    use proxenos_capabilities::{CapabilityEngine, CapabilityEngineImpl};
    use proxenos_credentials::BrokerImpl;
    use proxenos_credentials::backend::MemoryBackend;
    use proxenos_store::Store;
    use std::os::fd::IntoRawFd;
    use std::os::unix::net::UnixStream;
    use std::time::Duration as StdDuration;
    use tempfile::TempDir;

    /// `build_vm_config` produces a valid AVF configuration from a
    /// minimal spec + placeholder image paths.
    ///
    /// This test cannot run on the standard `cargo test` binary
    /// (which is unsigned) — AVF's `validate()` rejects every
    /// configuration with "doesn't have the
    /// com.apple.security.virtualization entitlement" before
    /// inspecting any other field. The test detects that specific
    /// error message and self-skips with a clear notice. Run with
    /// a codesigned test binary (see
    /// `scripts/codesign-daemon-macos.sh` and apply the same
    /// recipe to the test binary) to exercise the validate-Ok
    /// path. The millicore-rounding arithmetic is covered separately and cheaply
    /// by `cpu_count_and_effective_rounds_up`; THIS test is the AVF
    /// config-assembly smoke test (it boots the Virtualization framework via
    /// `validate()` — ~15s for the first VZ call in the binary), so it is opt-in
    /// behind `PROXENOS_LIVE_AVF_TESTS` like the rest of the live AVF suite.
    #[test]
    fn build_vm_config_validates_with_minimal_inputs() {
        if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
            eprintln!(
                "skipping build_vm_config_validates_with_minimal_inputs: opt-in — set \
                 PROXENOS_LIVE_AVF_TESTS=1 (exercises the AVF Virtualization framework)."
            );
            return;
        }
        let dir = TempDir::new().unwrap();
        let kernel = dir.path().join("kernel");
        let initrd = dir.path().join("initrd");
        let rootdisk = dir.path().join("rootdisk.img");
        for p in [&kernel, &initrd, &rootdisk] {
            std::fs::write(p, b"").unwrap();
        }
        let spec = SandboxSpec {
            kind_requested: SandboxKindRequest::Native,
            limits: ResourceLimits {
                memory_bytes: 256 * 1024 * 1024,
                cpu_millicores: 1500, // rounds up to 2 cores
                pids_max: None,
                wall_time: StdDuration::from_secs(60),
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
            name_hint: "vm-config-test".into(),
        };
        let cmdline = "proxenos.sandbox_id=00000000-0000-0000-0000-000000000000 proxenos.nonce=00 console=hvc0 root=/dev/vda ro init=/sbin/proxenos-agent-entrypoint";
        match NativeMacOsVmBackend::build_vm_config(
            &spec,
            &kernel,
            &initrd,
            &rootdisk,
            cmdline,
            &[],
        ) {
            Ok((_config, effective, _console_fd)) => {
                // 1500 millicores → 2 whole cores → 2000 effective.
                assert_eq!(effective, 2000);
            }
            Err(SandboxError::Backend(msg))
                if msg.contains("com.apple.security.virtualization") =>
            {
                eprintln!(
                    "skipping build_vm_config_validates_with_minimal_inputs: test binary \
                     lacks the com.apple.security.virtualization entitlement (AVF refuses to \
                     validate any config without it). Codesign the test binary to exercise \
                     the validate-Ok path."
                );
            }
            Err(other) => panic!("build_vm_config failed with unexpected error: {other}"),
        }
    }

    /// The cheap, always-run half of the AVF config build: the pure millicore ->
    /// whole-vCPU round-up (no Virtualization framework). VZ takes an integer CPU
    /// count, so a fractional request rounds UP, clamped to at least 1, and the
    /// effective allocation is reported back in millicores.
    #[test]
    fn cpu_count_and_effective_rounds_up() {
        // (request millicores, expected whole cores, expected effective millicores)
        for (millicores, cores, effective) in [
            (0, 1, 1000), // clamps to at least 1 core
            (1, 1, 1000),
            (999, 1, 1000),
            (1000, 1, 1000),
            (1001, 2, 2000),
            (1500, 2, 2000),
            (2000, 2, 2000),
            (2001, 3, 3000),
        ] {
            assert_eq!(
                NativeMacOsVmBackend::cpu_count_and_effective(millicores),
                (cores, effective),
                "millicores={millicores}"
            );
        }
    }

    async fn test_env(tmp: &TempDir) -> Arc<NativeMacOsVmBackend> {
        let store = Store::open(tmp.path()).await.unwrap();
        let pool = store.pool().clone();
        let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
        let capabilities: Arc<dyn CapabilityEngine> =
            Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
        let broker = Arc::new(BrokerImpl::new(
            pool.clone(),
            Box::new(MemoryBackend::new()),
            capabilities,
            audit.clone(),
        ));
        Arc::new(NativeMacOsVmBackend::new(NativeMacOsVmBackendDeps {
            state_dir: tmp.path().to_path_buf(),
            store: Arc::new(SandboxStore::new(pool)),
            audit,
            attribution: Arc::new(Attribution::new()),
            broker,
            // Placeholder image paths: the synthetic handshake tests never
            // build or boot a VM, so nothing reads these files.
            guest_kernel: tmp.path().join("vmlinuz"),
            guest_initrd: tmp.path().join("initrd.img"),
            guest_rootdisk: tmp.path().join("rootdisk.raw"),
            egress: None,
            inference: None,
        }))
    }

    /// A synthetic daemon-side + guest-side [`Connection`] pair over a Unix
    /// socketpair. `from_owned_vsock_fd` is the only macOS constructor that
    /// stamps `PeerInfo.cid`, and it adopts a raw stream-socket fd (the
    /// production path hands it an AVF `VirtioSocketConnection` fd) — a
    /// `socketpair(2)` half IS such an fd, so it is the natural synthetic
    /// vehicle (no AVF, no VM, no entitlement; mirrors the Windows backend's
    /// TCP-loopback trick). The daemon side carries `daemon_peer_cid` as its
    /// stamped peer; the guest side's stamped CID is irrelevant (only the
    /// daemon reads `peer().cid`).
    fn loopback_conn_pair(daemon_peer_cid: u32) -> (Connection, Connection) {
        let (daemon_half, guest_half) = UnixStream::pair().unwrap();
        // SAFETY: `into_raw_fd` transfers sole ownership of the half's fd to
        // `from_owned_vsock_fd`, which owns and closes it — no other holder,
        // no double-close.
        let daemon =
            unsafe { Connection::from_owned_vsock_fd(daemon_half.into_raw_fd(), daemon_peer_cid) }
                .unwrap();
        // SAFETY: as above — the guest half's fd is owned exactly once.
        let guest =
            unsafe { Connection::from_owned_vsock_fd(guest_half.into_raw_fd(), 0) }.unwrap();
        (daemon, guest)
    }

    /// Happy path: matching nonce AND matching CID attribution -> the daemon
    /// sends `SandboxControlReady` (echoing the request_id) and registers the
    /// live control channel.
    #[tokio::test]
    async fn handshake_accepts_matching_nonce_and_attribution() {
        let tmp = TempDir::new().unwrap();
        let backend = test_env(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let cid = 7u32;
        let nonce = [7u8; 32];

        backend
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);
        backend.attribution.register_vsock(cid, sandbox_id).await;

        let (daemon, mut guest) = loopback_conn_pair(cid);
        backend
            .accept_control_handshake(
                daemon,
                SandboxControlHello {
                    sandbox_id,
                    nonce,
                    request_id: 42,
                },
            )
            .await
            .expect("handshake should succeed");

        let frame = guest
            .recv::<ServerFrame>()
            .await
            .unwrap()
            .expect("guest should receive a ready frame");
        assert_eq!(frame.request_id, 42);
        assert!(
            matches!(frame.body, Some(server_frame::Body::SandboxControlReady(_))),
            "expected SandboxControlReady, got {:?}",
            frame.body
        );
        assert!(backend.has_live_control_channel(sandbox_id).await);
        // The nonce is consumed on a successful handshake.
        assert!(
            !backend
                .pending_nonces
                .read()
                .await
                .contains_key(&sandbox_id)
        );
    }

    /// A nonce that does not match the pending entry is rejected with an error
    /// frame, and no channel is registered.
    #[tokio::test]
    async fn handshake_rejects_nonce_mismatch() {
        let tmp = TempDir::new().unwrap();
        let backend = test_env(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let cid = 7u32;

        backend
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, [1u8; 32]);
        backend.attribution.register_vsock(cid, sandbox_id).await;

        let (daemon, mut guest) = loopback_conn_pair(cid);
        let result = backend
            .accept_control_handshake(
                daemon,
                SandboxControlHello {
                    sandbox_id,
                    nonce: [2u8; 32],
                    request_id: 1,
                },
            )
            .await;
        assert!(result.is_err());

        let frame = guest.recv::<ServerFrame>().await.unwrap().unwrap();
        assert!(matches!(frame.body, Some(server_frame::Body::Error(_))));
        assert!(!backend.has_live_control_channel(sandbox_id).await);
    }

    /// A correct nonce but a peer CID that does not map to the claimed sandbox
    /// in the attribution table is rejected (the vsock counterpart of the
    /// Linux peer-PID check).
    #[tokio::test]
    async fn handshake_rejects_attribution_mismatch() {
        let tmp = TempDir::new().unwrap();
        let backend = test_env(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let nonce = [9u8; 32];
        let bound_cid = 7u32;
        let peer_cid = 8u32;

        backend
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);
        // Attribution maps a DIFFERENT CID -> the connecting peer's CID is
        // unknown.
        backend
            .attribution
            .register_vsock(bound_cid, sandbox_id)
            .await;

        let (daemon, mut guest) = loopback_conn_pair(peer_cid);
        let result = backend
            .accept_control_handshake(
                daemon,
                SandboxControlHello {
                    sandbox_id,
                    nonce,
                    request_id: 1,
                },
            )
            .await;
        assert!(result.is_err());

        let frame = guest.recv::<ServerFrame>().await.unwrap().unwrap();
        assert!(matches!(frame.body, Some(server_frame::Body::Error(_))));
        assert!(!backend.has_live_control_channel(sandbox_id).await);
    }
}
