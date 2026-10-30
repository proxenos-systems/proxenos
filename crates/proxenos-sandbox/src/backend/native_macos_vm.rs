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
//!   `LiveControlChannel`. Without 4.5c populating the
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
use crate::backend::cmdline::VirtioShare;
use crate::backend::control_host::{
    ControlHost, PeerAttribution, PendingClientFiles, PendingCredentialEntry, PendingCredentials,
    ReconcileReport, orphan_active_rows, read_bound_control_hello,
};
use crate::backend::gate::ExitGate;
use crate::egress::EgressProxy;
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecStop, ExecutionReport, Signal};
use crate::inference::{InferenceChannelHandle, InferenceConnectionSink};
use crate::record::SandboxRecord;
use crate::sandbox::{Sandbox, SandboxKind, TerminationReason};
use crate::spec::{Mount, NetworkingMode, SandboxKindRequest, SandboxSpec};
use crate::store::SandboxStore;
use crate::supervisor::{SandboxControlHello, SandboxSupervisor};
use async_trait::async_trait;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_capabilities::CapabilityCheckPass;
use proxenos_credentials::Broker;
use proxenos_ipc::{AsyncVsockStream, Connection, PeerInfo};
use proxenos_proto::audit::{SandboxCreateFailedPayload, SandboxCreatedPayload};
use proxenos_types::{SandboxId, SessionId, TaskId, UserId};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;
use time::OffsetDateTime;
use tokio::sync::RwLock;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartDisposition {
    Keep,
    Rollback,
}

/// Run one start operation under the process-wide slot and keep the slot until
/// the caller has accepted the result or requested rollback. In particular,
/// timing out the receiver never cancels `start`: the task retains the future,
/// the rollback state, and the lock until the real completion arrives.
fn spawn_serialized_start<T, Start, Rollback>(
    lock: Arc<tokio::sync::Mutex<()>>,
    start: Start,
    rollback: Rollback,
) -> (
    tokio::sync::oneshot::Receiver<T>,
    tokio::sync::oneshot::Sender<StartDisposition>,
)
where
    T: Send + 'static,
    Start: Future<Output = T> + Send + 'static,
    Rollback: Future<Output = ()> + Send + 'static,
{
    let (result_tx, result_rx) = tokio::sync::oneshot::channel();
    let (disposition_tx, disposition_rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let _slot = lock.lock_owned().await;
        let result = start.await;
        let _ = result_tx.send(result);
        if !matches!(disposition_rx.await, Ok(StartDisposition::Keep)) {
            rollback.await;
        }
    });
    (result_rx, disposition_tx)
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
    /// Supervisor task join handle. `destroy()` aborts it after
    /// the cleanup_in_progress mutex is taken so the supervisor
    /// gets cancelled.
    supervisor: tokio::task::JoinHandle<()>,
    /// Per-VM `VZVirtioSocketListener` accept loop join handle.
    /// Explicitly aborting cancels the loop; the underlying listener +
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
    /// Per-VM SSH-agent (vsock port 52007) accept loop join handle
    /// (gortyn/3.3 P3-30a). `Some` only when the spec carries a resolved
    /// `Mount::AgentSocket` and the sink is wired. The loop owns the
    /// sandbox's [`crate::agent::AgentChannelHandle`]; aborting it drops
    /// the handle, which cancels every accepted agent connection on the
    /// daemon side too. `destroy()` aborts it.
    agent_task: Option<tokio::task::JoinHandle<()>>,
}

impl ActiveVm {
    /// A dropped JoinHandle detaches its task. Both cleanup owners must abort
    /// these loops explicitly: stopping the VM does not close arcbox-vz's
    /// callback queue, whose sender lives until the listener itself drops.
    /// Do not abort the supervisor here; it may be the caller doing cleanup.
    pub(super) fn abort_accept_tasks(&self) {
        self.listener_task.abort();
        for task in [&self.egress_task, &self.inference_task, &self.agent_task]
            .into_iter()
            .flatten()
        {
            task.abort();
        }
    }
}

/// What `create()` decides purely from the spec and the wired deps before
/// the first AVF call (gortyn/3.3 P3-30a): the create-time gates have
/// passed, and these are the guest env, the mount plan and the per-VM
/// listener set. Built by [`NativeMacOsVmBackend::plan_create`]; the
/// listener-set, env and gate tables in this file's tests pin it without
/// a VM or the entitlement.
struct CreatePlan {
    /// `proxenos.env.<i>` payloads, in cmdline order.
    literal_env: Vec<String>,
    /// `EnvValue::Credential` entries deferred to the post-handshake
    /// `CredentialEnv` frame (H.3).
    pending_creds: Vec<PendingCredentialEntry>,
    /// The virtio-fs shares `build_vm_config` materializes, in tag order.
    shares: Vec<VirtioShare>,
    /// `proxenos.mount.<i>` / `proxenos.tmpfs.<i>` cmdline tokens.
    mount_tokens: Vec<String>,
    /// The egress listener (52001) installs and the proxy env is injected.
    egress_wired: bool,
    /// The inference listener (52002) installs and its env is injected.
    inference_wired: bool,
    /// The agent listener (52007) installs, its env is injected, and the
    /// channel opens under this planned channel — `Some` iff the spec
    /// carries a RESOLVED `Mount::AgentSocket` and the sink is available
    /// (the gate refuses typed otherwise, so `None` means the directive is
    /// absent). Its `forward` half selects the door (gortyn/4.3).
    agent: Option<crate::agent::PlannedAgentChannel>,
    /// The SSH client files queued for the post-handshake `SshClientFiles`
    /// frame (gortyn/3.3 P3-30c) — `Some` iff the sandbox is
    /// `DnsAllowList` (the `plan_plumbing` rule), already bounded by the
    /// frame cap.
    client_files: Option<PendingClientFiles>,
}

impl CreatePlan {
    /// The per-VM vsock ports `create()` listens on after `vm.start()`,
    /// in install order: control always, then each data-plane port iff
    /// its channel is wired — `{52000} ∪ {52001 iff egress_wired} ∪
    /// {52002 iff inference_wired} ∪ {52007 iff agent}`.
    fn listener_ports(&self) -> Vec<u32> {
        let mut ports = vec![NativeMacOsVmBackend::CONTROL_VSOCK_PORT];
        if self.egress_wired {
            ports.push(NativeMacOsVmBackend::EGRESS_VSOCK_PORT);
        }
        if self.inference_wired {
            ports.push(NativeMacOsVmBackend::INFERENCE_VSOCK_PORT);
        }
        if self.agent.is_some() {
            ports.push(NativeMacOsVmBackend::AGENT_VSOCK_PORT);
        }
        ports
    }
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
    /// Brokered SSH-agent service (gortyn/3.3). `Some` wires the
    /// per-sandbox agent channel: a spec carrying a resolved
    /// `Mount::AgentSocket` gets a fourth per-VM vsock listener on
    /// [`NativeMacOsVmBackend::AGENT_VSOCK_PORT`] whose accepted
    /// connections are pushed through the sink (the `inference`
    /// injection pattern), attributed by the listener. `None`, or a sink
    /// whose upstream is unset, refuses a requested channel `unavailable`
    /// at create — never a silent sandbox without its socket.
    pub agent: Option<Arc<dyn crate::agent::AgentConnectionSink>>,
    /// The operator's SSH trust stores a `DnsAllowList` sandbox's
    /// `known_hosts` is derived from (gortyn/3.3 P3-30c, ADR 0037 D3) —
    /// the container backend's `operator_known_hosts` verbatim; the
    /// derived files ride the `SshClientFiles` control frame instead of
    /// the control-directory bind.
    pub operator_known_hosts: Vec<PathBuf>,
    /// The host's pin store, read per declared fleet seat at create
    /// (gortyn/5.2 P5-3b): the guest's ONLY positive `known_hosts` source for
    /// a `.mesh` destination, kept apart from `operator_known_hosts`. `None`
    /// (tests) reads as a pin-store fault for every declared seat.
    pub seat_pins: Option<crate::SeatPinLookup>,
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
/// `LiveControlChannel` post-handshake. 4.5c populates
/// `pending_nonces` at create-time when an AVF VM is spawned.
pub struct NativeMacOsVmBackend {
    #[allow(dead_code)] // future: bundle paths derive from this
    state_dir: PathBuf,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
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
    /// Brokered SSH-agent service (gortyn/3.3); see
    /// [`NativeMacOsVmBackendDeps::agent`].
    agent: Option<Arc<dyn crate::agent::AgentConnectionSink>>,
    /// See [`NativeMacOsVmBackendDeps::operator_known_hosts`].
    operator_known_hosts: Vec<PathBuf>,
    /// See the deps field of the same name.
    seat_pins: Option<crate::SeatPinLookup>,
    /// Per-sandbox runtime state after a successful `create()`.
    /// Removed by `destroy()` and by the supervisor task when an
    /// unobserved VM exit is detected.
    active_vms: Arc<RwLock<HashMap<SandboxId, ActiveVm>>>,
    /// Serializes AVF VM STARTS within this daemon process (R23).
    ///
    /// `arcbox-vz 0.1.6`'s `VirtualMachine::start` routes every
    /// invocation's completion through ONE process-global
    /// `OnceLock<Mutex<Option<oneshot::Sender<..>>>>`
    /// (`third_party/arcbox-vz/src/vm.rs`), so a second concurrent
    /// start overwrites the first's sender: start A gets a SPURIOUS
    /// "Start operation cancelled" for a VM that in fact started, and
    /// A's real completion is later delivered to B — a spurious
    /// SUCCESS for a VM whose state was never confirmed. The daemon
    /// permits exactly that: `SubmitLaunchRecipe` detaches a task per
    /// submission, so two back-to-back submissions on ONE session
    /// produce two concurrent `create()` calls in one address space.
    /// Nothing else serialized them — the `avf-vms` nextest group and
    /// `PROXENOS_TEST_VM_CONCURRENCY` are test-harness-only, and every
    /// live macOS test spawns its own `proxd` subprocess, so the suite
    /// structurally masks the bug.
    ///
    /// Starts are seconds-long but rare, and the collision window is
    /// the whole VM boot. This is the daemon-side MITIGATION with zero
    /// vendor divergence; the durable fix is a per-call sender in the
    /// vendored crate.
    avf_start_lock: Arc<tokio::sync::Mutex<()>>,
    /// Monotonically-increasing CID allocator. Starts at 3
    /// (Decision 4: CIDs 0, 1, 2 are reserved). Process-local;
    /// daemon restart resets to 3 — reconcile marks all surviving
    /// rows Orphaned so cross-restart CID collisions don't matter.
    next_cid: Arc<AtomicU32>,
    /// The shared control-channel state (nonces, pending
    /// credentials, live channels, exec-id allocator) —
    /// single-sourced in [`ControlHost`] (byzantion/7.1). Note the
    /// AVF-specific reason credentials defer to post-handshake
    /// delivery: AVF has no OCI spec, and the original 4.5c code
    /// baked credentials into the kernel cmdline string, which
    /// Apple's framework copied into its own memory pools — out of
    /// Rust's control. H.3 eliminated that path.
    control: ControlHost,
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
            audit: deps.audit.clone(),
            attribution: deps.attribution,
            guest_kernel: deps.guest_kernel,
            guest_initrd: deps.guest_initrd,
            guest_rootdisk: deps.guest_rootdisk,
            egress: deps.egress,
            inference: deps.inference,
            agent: deps.agent,
            operator_known_hosts: deps.operator_known_hosts,
            seat_pins: deps.seat_pins,
            active_vms: Arc::new(RwLock::new(HashMap::new())),
            avf_start_lock: Arc::new(tokio::sync::Mutex::new(())),
            // CIDs 0, 1, 2 are reserved (any, loopback, host).
            // Sandboxes start at 3.
            next_cid: Arc::new(AtomicU32::new(3)),
            control: ControlHost::new("native_macos_vm", deps.audit, deps.broker),
        }
    }

    /// Whether a `LiveControlChannel` has been installed for the
    /// given sandbox — i.e., whether the entrypoint inside the VM
    /// has completed the `SandboxControlHello` handshake.
    /// Polled by integration tests to assert PRD § 4.5's
    /// "reachable from the daemon within 3 seconds of `create`
    /// returning" acceptance criterion.
    pub async fn has_live_control_channel(&self, sandbox_id: SandboxId) -> bool {
        self.control.has_live_control_channel(sandbox_id).await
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

    /// Vsock port the per-VM SSH-agent `VZVirtioSocketListener` listens
    /// on (gortyn/3.3 P3-30a) — the fourth per-VM port and the THIRD
    /// data-plane listener after egress + inference. The in-guest agent
    /// relay (`proxenos-agent-entrypoint`'s `AGENT_VSOCK_PORT`, the guest
    /// half of the same constant) dials it once per client of the guest's
    /// `/run/proxenos/agent.sock`. Only installed when the spec carries a
    /// resolved `Mount::AgentSocket` and the sink is wired.
    ///
    /// Why a port of its own rather than a stream over the control
    /// channel (the justification CLAUDE.md asks of every data-plane port
    /// after 52001/52002): OpenSSH opens its agent socket once per
    /// process and holds it for the session with per-CONNECTION state
    /// (the session-bind destination, the forwarding taint), so carrying
    /// it inside the control channel would mean a stream mux inside the
    /// frame protocol — the framing `proxenos-ssh-agent-broker` refuses;
    /// the sandbox's `ssh` is the adversary, so its raw bytes must not
    /// share the connection that carries credential delivery and exec
    /// framing; and the guest must expose a filesystem unix socket, which
    /// no `oneof` can be. Throughput is not the argument. Like egress and
    /// inference the port has **no nonce handshake**: the per-VM listener
    /// is the attribution, the guest asserts nothing (a request names a
    /// KEY, never a sandbox), and the presence capability is re-checked
    /// per request by the daemon door. One number on both VM tiers
    /// (AVF leaves 52003–52006, the Firecracker 9p share plane's numbers,
    /// unallocated) so the guest ABI stays constants-only.
    pub const AGENT_VSOCK_PORT: u32 = crate::agent::AGENT_PORT;

    /// The control port's accept backlog: ONE pending connection. The
    /// production guest (PID 1) dials [`Self::CONTROL_VSOCK_PORT`] once per
    /// VM, exits on a control failure or EOF, and carries PTY traffic on
    /// that same connection — it never retries here. The backlog bounds
    /// PENDING callbacks only: a second connect while the first is still
    /// queued is refused, but once the accept loop has drained the slot
    /// another connect can be admitted and undergoes the normal handshake
    /// checks. Accept order does not determine which Hello consumes the
    /// pending nonce.
    pub const CONTROL_LISTENER_BACKLOG: usize = 1;

    /// The AVF transport's accept backlog per port: how many guest
    /// connections the vendored listener's callback holds for this backend's
    /// accept loop before answering NO (`arcbox_vz::listener_channel`; the
    /// guest's connect fails). Each port's depth is chosen from its
    /// daemon-side consumer's own admission constant, but the two queues
    /// admit INDEPENDENTLY: the backlog bounds pending callbacks, and
    /// neither guarantees equal admission (33 pending agent callbacks refuse
    /// the 33rd while the broker's 32 + 32 slots may all be free) nor a
    /// daemon-wide descriptor budget (a fully wired VM can hold 305 pending
    /// duplicates, N VMs 256·N on egress before their loops run; the egress
    /// semaphore is taken only after dequeue). The constants: control holds
    /// one pending ([`Self::CONTROL_LISTENER_BACKLOG`]), egress admits
    /// `MAX_INFLIGHT_EGRESS` tunnels at once, the inference channel queues
    /// `INFERENCE_QUEUE_DEPTH`, the agent door queues `AGENT_QUEUE_DEPTH`
    /// beyond the ones it drives. The Unix tiers' listeners keep the kernel's
    /// `SOMAXCONN` backlog, where a pending connection costs no host
    /// descriptor; here every pending one is a dup()'d host descriptor, which
    /// is why the bound is explicit and per consumer. Pinned by
    /// `avf_listener_backlog_per_port_is_the_consumers_admission_depth`.
    pub(super) fn listener_backlog(port: u32) -> usize {
        match port {
            Self::CONTROL_VSOCK_PORT => Self::CONTROL_LISTENER_BACKLOG,
            Self::EGRESS_VSOCK_PORT => crate::egress::MAX_INFLIGHT_EGRESS,
            Self::INFERENCE_VSOCK_PORT => crate::inference::INFERENCE_QUEUE_DEPTH,
            Self::AGENT_VSOCK_PORT => crate::agent::AGENT_QUEUE_DEPTH,
            other => unreachable!("no AVF listener on port {other}"),
        }
    }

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
        let count = (cpu_millicores / 1000 + u32::from(!cpu_millicores.is_multiple_of(1000))).max(1)
            as usize;
        (count, count as u32 * 1000)
    }

    /// Adopt the caller-owned ends of a successfully created console exactly
    /// once. arcbox-vz keeps raw numbers for these endpoints and never closes
    /// them. They are distinct from the opposite, guest-facing endpoints
    /// attached through NSFileHandles.
    /// Console input is unused, so close its host writer immediately. The
    /// output reader stays owned across config failures, create cancellation,
    /// and a failed drainer-thread spawn.
    fn own_console_endpoints(
        serial: arcbox_vz::SerialPortConfiguration,
    ) -> (arcbox_vz::SerialPortConfiguration, Option<std::fs::File>) {
        use std::os::fd::{FromRawFd, OwnedFd};

        // SAFETY: virtio_console returned these two distinct host endpoints
        // for its caller to own. The serial configuration never closes them;
        // this consuming helper adopts each once before any fallible work.
        let output = serial
            .read_fd()
            .map(|fd| unsafe { std::fs::File::from_raw_fd(fd) });
        let input = serial
            .write_fd()
            .map(|fd| unsafe { OwnedFd::from_raw_fd(fd) });
        drop(input);
        (serial, output)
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
            Option<std::fs::File>,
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
        // Adopt both host endpoints before share setup or validation can
        // fail. The output File reaches create's drainer with ownership; the
        // unused host input writer closes now. The console attachment uses
        // the separate, opposite endpoints.
        let serial = SerialPortConfiguration::virtio_console()
            .map_err(|e| SandboxError::Backend(format!("avf serial port: {e}")))?;
        let (serial, console_output) = Self::own_console_endpoints(serial);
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

        Ok((config, effective_cpu_millicores, console_output))
    }

    /// Run the actual AVF start callback to completion. The caller-facing
    /// timeout lives outside this future so timing out cannot drop it and free
    /// the process-global sender slot before the callback has fired.
    async fn start_vm_async(vm: &arcbox_vz::VirtualMachine) -> Result<(), SandboxError> {
        // SAFETY: vm.start()'s !Send-ness comes only from
        // capturing a copy of `self.inner` (a `*mut AnyObject`).
        // The owning `VirtualMachine` has `unsafe impl Send` and
        // the framework's internal dispatch queue makes
        // cross-thread access safe.
        SendFuture(vm.start())
            .await
            .map_err(|e| SandboxError::Backend(format!("avf start: {e}")))
    }

    /// The rollback EVERY `create()` failure arm after the vsock
    /// pre-registration must run: drop the attribution + pending-map
    /// entries and STOP the VM.
    ///
    /// Extracted because the arms drifted (R22): the start-failure arm
    /// was the only one of five that never stopped the VM it had just
    /// started. The start timeout now has a stronger owner: its detached
    /// start task retains the real callback, registrations, VM, and global
    /// start slot until completion, then performs rollback under that slot.
    /// This helper covers every later create failure. The
    /// `sandboxes` row is inserted ~200 lines LATER, so a VM left
    /// running here has no row for reconcile to find and no handle
    /// anyone holds: it survives until proxd exits.
    ///
    /// `stop_vm_async` is best-effort with its own 12 s timeout and
    /// refuses politely (via `can_stop`) for a VM that never reached
    /// Running, so calling it on every arm is safe.
    async fn rollback_started_vm(
        &self,
        sandbox_id: SandboxId,
        cid: u32,
        vm: &arcbox_vz::VirtualMachine,
    ) {
        self.rollback_pre_start_registrations(sandbox_id, cid).await;
        let _ = Self::stop_vm_async(vm).await;
    }

    /// The VM-free half of [`Self::rollback_started_vm`]: drop the
    /// vsock attribution and all pending maps `create()` populated
    /// BEFORE the start, so a fast-handshaking guest could not race
    /// them. Split out because it is the half a host without the AVF
    /// entitlement can actually test.
    async fn rollback_pre_start_registrations(&self, sandbox_id: SandboxId, cid: u32) {
        self.attribution.unregister_vsock(cid).await;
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
        self.control
            .pending_client_files
            .write()
            .await
            .remove(&sandbox_id);
        self.control
            .pending_notices
            .write()
            .await
            .remove(&sandbox_id);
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
        Self::stop_vm_classified(vm)
            .await
            .map_err(|failure| SandboxError::Backend(failure.message))
    }

    /// [`Self::stop_vm_async`] keeping whether a failed stop was SENT
    /// (future/0118): the supervisor's later-observation reason reads
    /// it. arcbox-vz's `stop` returns `InvalidState` before dispatch
    /// when `can_stop` is false and `Internal` when the dispatch threw
    /// (nothing reached the VM); a `Timeout` and the outer 12 s timeout
    /// come after a dispatch that ran. Any other error is counted as
    /// not sent: only a stop known to have been dispatched may label a
    /// later `Stopped` as the wall clock's.
    pub(super) async fn stop_vm_classified(
        vm: &arcbox_vz::VirtualMachine,
    ) -> Result<(), super::vm_supervisor_task::StopFailure> {
        use super::vm_supervisor_task::StopFailure;
        // SAFETY: see start_vm_async — same argument.
        match tokio::time::timeout(Duration::from_secs(12), SendFuture(vm.stop())).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(StopFailure {
                sent: matches!(e, arcbox_vz::VZError::Timeout(_)),
                message: format!("avf stop: {e}"),
            }),
            Err(_) => Err(StopFailure {
                sent: true,
                message: "avf stop: timed out after 12s".into(),
            }),
        }
    }

    /// Everything `create()` decides purely from the spec and the wired
    /// deps, BEFORE the first AVF call (gortyn/3.3 P3-30a — the
    /// create-plan seam): the create-time gates, the guest env, the mount
    /// plan and the per-VM listener set. Split out because AVF refuses to
    /// build a configuration without the entitlement, so nothing past this
    /// point can run in the everyday gate; the listener-set, env and gate
    /// tables pin this function instead (`create()` installs each
    /// data-plane listener on the same field the tables read).
    fn plan_create(
        &self,
        sandbox_id: SandboxId,
        spec: &SandboxSpec,
    ) -> Result<CreatePlan, SandboxError> {
        // Every guest path rides the kernel command line; validated before
        // the run-dir guard folds it.
        super::validate_guest_mount_paths(&spec.mounts)?;
        super::validate_guest_run_dir_mounts(&spec.mounts)?;

        // gortyn/3.3 (P3-30a): the SSH-agent gate, hoisted from the
        // container backend — `crate::agent::plan_agent_channel`, the one
        // gate every Unix tier runs. A requested channel needs a wired sink
        // with an upstream (`available()`) and a RESOLVED presence
        // capability; both refuse `unavailable`, typed, before any AVF call.
        // Unlike the container tier there is no `DaemonSocket` precondition:
        // the guest's `/run/proxenos` is the backend's own tmpfs, not the
        // control-directory bind.
        let agent = crate::agent::plan_agent_channel(spec, self.agent.as_deref(), false)?;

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
        // v1.0/3.5: `egress_wired` has two consumers — the proxy env here
        // and the 52001 listener in `create()` — so the guest relay and the
        // mux feed arm together. v1.0/phase-7: the inference channel is
        // injected iff the spec carries the directive AND the sink is wired,
        // matching the listener install in `create()`.
        let egress_wired =
            self.egress.is_some() && matches!(spec.networking, NetworkingMode::DnsAllowList(_));
        let inference_wired =
            self.inference.is_some() && spec.mounts.contains(&Mount::InferenceSocket);
        let (literal_env, pending_creds) = super::cmdline::guest_env_literals(
            super::cmdline::GuestCmdlineShape::MacOsVm,
            spec,
            super::cmdline::GuestChannels {
                egress: egress_wired,
                inference: inference_wired,
                agent: agent.is_some(),
            },
        )?;

        // Spec mounts → virtio-fs shares + `proxenos.mount.<i>` /
        // `proxenos.tmpfs.<i>` tokens, then the guest run dir's tmpfs token
        // (gortyn/3.3: the agent socket is bound there and the client files
        // below land there). The tag↔token pairing must stay in lockstep with
        // `build_vm_config`, which materializes the device for the same tag.
        let (mount_tokens, shares) = super::cmdline::macos_vm_mount_tokens(&spec.mounts);

        // gortyn/3.3 (P3-30c): the per-sandbox SSH client plumbing — the
        // stanza + the derived known_hosts, the container tier's
        // `plan_plumbing` byte for byte (`DnsAllowList` only; `IdentityAgent`
        // iff the agent channel), bounded by the control frame cap here,
        // and queued for the post-handshake `SshClientFiles` frame.
        let client_files = PendingClientFiles::plan(
            sandbox_id,
            &spec.networking,
            agent.is_some(),
            &self.operator_known_hosts,
            self.seat_pins.as_ref(),
        )?;

        Ok(CreatePlan {
            literal_env,
            pending_creds,
            shares,
            mount_tokens,
            egress_wired,
            inference_wired,
            agent,
            client_files,
        })
    }

    /// Create a macOS-VM sandbox (4.5c lifecycle).
    pub async fn create(
        self: &Arc<Self>,
        pass: CapabilityCheckPass,
        spec: SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
        egress_caps: crate::EgressCapabilities,
    ) -> Result<Sandbox, SandboxError> {
        if matches!(spec.kind_requested, SandboxKindRequest::Wasm) {
            return Err(SandboxError::KindMismatch {
                operation: "create",
                expected: SandboxKind::NativeMacOsVm,
                actual: SandboxKind::WasmInstance,
            });
        }

        // Reject caller paths before allocating an identity, nonce, or CID.
        // plan_create also validates paths for callers of that planning seam.
        super::validate_guest_mount_paths(&spec.mounts)?;

        let guest_kernel = self.guest_kernel.as_path();
        let guest_initrd = self.guest_initrd.as_path();
        let guest_rootdisk = self.guest_rootdisk.as_path();

        let sandbox_id = SandboxId(Uuid::new_v4());
        let (nonce_hex, nonce_bytes) = Self::fresh_nonce_pair()?;
        let cid = self.next_cid.fetch_add(1, Ordering::Relaxed);

        // Everything decided from the spec + the wired deps, before the
        // first AVF call — the gates, the guest env, the mount plan, the
        // listener set (gortyn/3.3 P3-30a, the create-plan seam).
        let mut plan = self.plan_create(sandbox_id, &spec)?;

        // The kernel cmdline, bounded before the VM exists (R24,
        // `future/0144`). Credentials never ride it: AVF copies the string
        // into its own Objective-C memory, out of Rust's reach (H.3).
        let cmdline = super::cmdline::assemble_guest_cmdline(
            super::cmdline::GuestCmdlineShape::MacOsVm,
            sandbox_id,
            &nonce_hex,
            spec.limits.pids_max,
            &plan.literal_env,
            &plan.mount_tokens,
        )?;

        let (config, effective_cpu_millicores, console_output) = match Self::build_vm_config(
            &spec,
            guest_kernel,
            guest_initrd,
            guest_rootdisk,
            &cmdline,
            &plan.shares,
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
        self.control
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce_bytes);
        if !plan.pending_creds.is_empty() {
            // `take` (not a move) so the plan stays whole for the listener
            // loop below.
            self.control.pending_credentials.write().await.insert(
                sandbox_id,
                PendingCredentials {
                    owning_task,
                    entries: std::mem::take(&mut plan.pending_creds),
                },
            );
        }
        if let Some(files) = plan.client_files.take() {
            self.control
                .pending_client_files
                .write()
                .await
                .insert(sandbox_id, files);
        }
        // gortyn/6.2 (P6-10): an agent door gets a refusal-notice slot,
        // registered before the start like the tables above, so a notice set
        // before the guest dials in is still delivered at the handshake. The
        // door holds the other end (`open_on` below); a forwarding mount's
        // door writes no notice and drops it, which retires the slot.
        let notice = if plan.agent.is_some() {
            let (notice, slot) = crate::agent::RefusalNotice::slot();
            self.control
                .pending_notices
                .write()
                .await
                .insert(sandbox_id, slot);
            Some(notice)
        } else {
            None
        };

        // R23: the spawned task, not this caller future, owns the start slot
        // and AVF callback. A 30s caller timeout requests rollback but cannot
        // release the slot until the real callback arrives and the VM has been
        // stopped, preventing the vendored process-global sender from being
        // overwritten by the next create.
        let start_vm = Arc::clone(&vm);
        let rollback_vm = Arc::clone(&vm);
        let rollback_backend = Arc::clone(self);
        let (started, disposition) = spawn_serialized_start(
            Arc::clone(&self.avf_start_lock),
            async move { Self::start_vm_async(&start_vm).await },
            async move {
                rollback_backend
                    .rollback_pre_start_registrations(sandbox_id, cid)
                    .await;
                let _ = Self::stop_vm_async(&rollback_vm).await;
            },
        );
        let started = match tokio::time::timeout(Duration::from_secs(30), started).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(SandboxError::Backend(
                "avf start task ended without a result".into(),
            )),
            Err(_) => Err(SandboxError::Backend(
                "avf start: timed out after 30s".into(),
            )),
        };
        if let Err(e) = started {
            let _ = disposition.send(StartDisposition::Rollback);
            self.audit_create_failed(&spec, "avf_start", &e.to_string(), pass)
                .await;
            return Err(e);
        }
        let _ = disposition.send(StartDisposition::Keep);

        // Spawn a console-drainer thread (4.5e+): pull lines from
        // the virtio_console fd, emit each as `tracing::info!`
        // tagged with sandbox_id. Lets `cargo test` (with
        // `RUST_LOG=info`) and production daemons surface guest
        // kernel + entrypoint output. The thread drains until the
        // console output pipe reaches EOF.
        if let Some(file) = console_output {
            let sid = sandbox_id;
            std::thread::Builder::new()
                .name(format!("proxenos-vm-console-{cid}"))
                .spawn(move || {
                    use std::io::BufRead;
                    // The closure owns the File before spawn: a spawn error
                    // drops it even though this body never runs.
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
            Some(dev) => match dev.listen(
                Self::CONTROL_VSOCK_PORT,
                Self::listener_backlog(Self::CONTROL_VSOCK_PORT),
            ) {
                Ok(l) => l,
                Err(e) => {
                    let err = SandboxError::Backend(format!("avf listener install: {e}"));
                    self.rollback_started_vm(sandbox_id, cid, &vm).await;
                    self.audit_create_failed(&spec, "avf_listener_install", &err.to_string(), pass)
                        .await;
                    return Err(err);
                }
            },
            None => {
                let err = SandboxError::Backend(
                    "avf vm has no socket devices after start (config bug)".into(),
                );
                self.rollback_started_vm(sandbox_id, cid, &vm).await;
                self.audit_create_failed(&spec, "avf_listener_install", &err.to_string(), pass)
                    .await;
                return Err(err);
            }
        };

        // The data-plane listeners, in the plan's order — egress (52001,
        // v1.0/3.5) iff mediated egress is wired for a `DnsAllowList`
        // sandbox, inference (52002, v1.0/phase-7) iff the directive + the
        // sink, agent (52007, gortyn/3.3) iff the resolved directive + the
        // sink. `CreatePlan::listener_ports` is the ONE authority for the
        // set (the listener-set table pins it); each shares the VM's single
        // socket device with the control listener (arcbox-vz multiplexes
        // ports per device — `listen` takes `&self`), which the control
        // `listen` above already proved present. A failed install rolls
        // the started VM back and audits `sandbox.create_failed` with the
        // port's own reason.
        let mut egress_listener = None;
        let mut inference_listener = None;
        let mut agent_listener = None;
        for port in plan.listener_ports() {
            let (label, reason) = match port {
                Self::CONTROL_VSOCK_PORT => continue, // installed above
                Self::EGRESS_VSOCK_PORT => ("egress", "avf_egress_listener_install"),
                Self::INFERENCE_VSOCK_PORT => ("inference", "avf_inference_listener_install"),
                Self::AGENT_VSOCK_PORT => ("agent", "avf_agent_listener_install"),
                other => unreachable!("the create plan names no port {other}"),
            };
            let result = match vm.socket_devices().first() {
                Some(dev) => dev
                    .listen(port, Self::listener_backlog(port))
                    .map_err(|e| e.to_string()),
                None => Err(format!("vm has no socket device for {label} listener")),
            };
            let listener = match result {
                Ok(l) => l,
                Err(detail) => {
                    let err =
                        SandboxError::Backend(format!("avf {label} listener install: {detail}"));
                    self.rollback_started_vm(sandbox_id, cid, &vm).await;
                    self.audit_create_failed(&spec, reason, &err.to_string(), pass)
                        .await;
                    return Err(err);
                }
            };
            match port {
                Self::EGRESS_VSOCK_PORT => egress_listener = Some(listener),
                Self::INFERENCE_VSOCK_PORT => inference_listener = Some(listener),
                _ => agent_listener = Some(listener),
            }
        }

        let now = OffsetDateTime::now_utc();
        let sandbox = Sandbox {
            recipe_content_hash: spec.recipe_content_hash.clone(),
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
            network_policy_capability_id: egress_caps.network_policy,
            network_policy_blob: crate::codec::encode_network_policy_blob(&spec.networking),
        };
        if let Err(insert_err) = self.store.insert_sandbox(&record).await {
            self.rollback_started_vm(sandbox_id, cid, &vm).await;
            return Err(insert_err);
        }

        let gate = Arc::new(ExitGate::default());
        let supervisor = super::vm_supervisor_task::spawn(
            super::vm_supervisor_task::Context {
                sandbox_id,
                wall_time: spec.limits.wall_time,
                gate: gate.clone(),
                store: self.store.clone(),
                audit: self.audit.clone(),
                attribution: self.attribution.clone(),
                actor_user: owner,
                cid,
                live_control_channels: self.control.live_control_channels.clone(),
                pending_nonces: self.control.pending_nonces.clone(),
                pending_credentials: self.control.pending_credentials.clone(),
                pending_client_files: self.control.pending_client_files.clone(),
                pending_notices: self.control.pending_notices.clone(),
                egress: self.egress.clone(),
                active_vms: self.active_vms.clone(),
            },
            vm.clone(),
        );
        let listener_task = tokio::spawn(run_vsock_listener_loop(
            listener,
            Arc::clone(self),
            sandbox_id,
            cid,
        ));

        // v1.0/3.5: register the egress policy and spawn the egress
        // accept loop before exposing the sandbox as active, so a
        // connection that arrives the instant the guest relay dials 52001
        // finds a registered policy. v1.0/3.7: the authorizing capability
        // is the `NetworkPolicy` capability the create-time gate validated
        // against this spec's requested policy (`egress_caps.network_policy`), not
        // the `SandboxLifecycle` `pass` — mirroring the Linux backend, the
        // proxy's per-connection re-check now passes on the allow path. The
        // gate guarantees `Some` whenever `networking` is `DnsAllowList`.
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
                )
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

        // gortyn/3.3 (P3-30a): open the per-sandbox agent channel and spawn
        // its accept loop. The `sandboxes` row exists (inserted above), so
        // every request's audit row can carry its FK; the `AgentScope` is
        // fixed HERE, by this listener — the one production constructor on
        // this tier, never reachable from a guest byte.
        let agent_task = match (agent_listener, self.agent.as_ref(), plan.agent, notice) {
            (Some(agent_listener), Some(sink), Some(channel), Some(notice)) => {
                let handle = channel.open_on(
                    sink.as_ref(),
                    crate::agent::AgentScope {
                        sandbox: sandbox_id,
                        session: by_session,
                        capability: channel.capability,
                    },
                    notice,
                );
                Some(tokio::spawn(run_agent_listener_loop(
                    agent_listener,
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
                agent_task,
            },
        );

        // Only literal env entries are baked into the kernel
        // cmdline now — credentials travel via the post-handshake
        // `CredentialEnv` control-channel frame (H.3). The
        // framework's NSString copy of the cmdline retains the
        // literal env vars for the VM's lifetime; literals are not
        // credential material, so the retention is no longer a
        // zeroization concern.
        drop(plan.literal_env);

        // Mount records are backend truth (byzantion/9.1): AVF realizes
        // Bind as a virtio-fs share.
        let payload = SandboxCreatedPayload {
            recipe_content_hash: spec.recipe_content_hash.clone(),
            sandbox_id: sandbox_id.to_string(),
            kind: crate::codec::kind_str(SandboxKind::NativeMacOsVm).to_string(),
            owner_user: owner.to_string(),
            owning_task: owning_task.map(|t| t.to_string()).unwrap_or_default(),
            authorizing_capability: pass.capability_id().to_string(),
            effective_cpu_millicores,
            label: spec.label.clone(),
            mounts: crate::codec::mount_records(&spec.mounts, "virtiofs"),
        };
        let event =
            proxenos_audit::build_event(payload, Some(owner), Some(by_session), owning_task, None);
        if let Err(e) = self.audit.append(event).await {
            return Err(self
                .roll_back_failed_append(sandbox_id, e, |vm| async move {
                    Self::stop_vm_async(&vm).await
                })
                .await);
        }

        Ok(sandbox)
    }

    async fn audit_create_failed(
        &self,
        spec: &SandboxSpec,
        reason: &str,
        detail: &str,
        pass: CapabilityCheckPass,
    ) {
        let spec_kind = crate::codec::kind_request_str(spec.kind_requested);
        let payload = SandboxCreateFailedPayload {
            spec_kind: spec_kind.to_string(),
            reason: reason.to_string(),
            detail: detail.to_string(),
            authorizing_capability: pass.capability_id().to_string(),
        };
        let event = proxenos_audit::build_event(payload, None, None, None, None);
        self.audit.append_or_log(event).await;
    }

    /// Run a command inside an existing macOS-VM sandbox (4.5c) —
    /// delegates to `ControlHost::exec_in` (byzantion/7.1), which
    /// owns the exec surface shared by the three platform backends.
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

    /// Best-effort signal delivery to the sandbox's entrypoint —
    /// delegates to `ControlHost::signal`.
    pub async fn signal(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        signal: Signal,
    ) -> Result<(), SandboxError> {
        self.control.signal(pass, sandbox_id, signal).await
    }

    /// Destroy a macOS-VM sandbox (4.5c).
    ///
    /// Sequence:
    /// 1. Find the active entry's gate without removing the entry.
    /// 2. Acquire `gate.cleanup_in_progress`, recheck that the map still
    ///    names that exact gate, and only then claim destroy ownership and
    ///    remove the entry (a second destroy returns `Ok(())`).
    /// 3. `stop_vm_async`. AVF's `stop` is the only
    ///    available shutdown — there is no force-kill below it.
    /// 4. Clean attribution + pending-nonces +
    ///    live_control_channels.
    /// 5. Mark the row terminated with the supplied reason in the
    ///    audit (the column stores `Killed { signal: 9 }` to
    ///    mirror the Linux backend's convention; the operator's
    ///    text reason goes into the audit `reason` field).
    /// 6. Emit `sandbox.destroyed`.
    ///
    /// The row is closed only on an observation (future/0088): the
    /// `stop()` is awaited under the gate with the entry still present
    /// and the supervisor alive — it is the only observer
    /// (`vm_supervisor_task::state_poll_loop`). An `Err` (AVF refused,
    /// or the 12 s timeout) claims nothing, aborts nothing and returns
    /// the error: the row stays ACTIVE, the retry is the ordinary call,
    /// and a later `Stopped` is recorded by the supervisor. No reason
    /// hint on this tier: after a timed-out `stop()` the daemon does not
    /// know whether the stop was delivered, so a later `Graceful` is the
    /// honest observation.
    pub async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        let closed = self
            .close_vm_with(
                sandbox_id,
                |vm| async move { Self::stop_vm_async(&vm).await },
            )
            .await?;
        if !closed {
            return Ok(());
        }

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

    /// The gated close [`Self::destroy`] runs before its audit, shared with
    /// `create`'s rollback (future/0155). `Ok(true)` = this call stopped the
    /// VM, released its host-side state and closed the row `Killed { 9 }`;
    /// `Ok(false)` = no entry (already gone, or another close won the gate).
    /// `Err` is Unconfirmed: `stop` failed or timed out, which is not an
    /// observation, so nothing is claimed and the entry and supervisor stay
    /// (a retry is the ordinary call), or the row write failed after the
    /// stop. `stop` is injectable for the rollback's ordering pin; production
    /// passes [`Self::stop_vm_async`].
    async fn close_vm_with<F, Fut>(
        &self,
        sandbox_id: SandboxId,
        stop: F,
    ) -> Result<bool, SandboxError>
    where
        F: FnOnce(Arc<arcbox_vz::VirtualMachine>) -> Fut,
        Fut: std::future::Future<Output = Result<(), SandboxError>>,
    {
        let gate = match self
            .active_vms
            .read()
            .await
            .get(&sandbox_id)
            .map(|active| Arc::clone(&active.gate))
        {
            Some(gate) => gate,
            None => {
                // Already gone: unregister the egress policy (idempotent)
                // so the proxy's registry doesn't leak a dead sandbox's
                // policy. It lives here, not ahead of the lookup — an
                // unconfirmed destroy must not strip a live sandbox's
                // policy. (The unobserved-exit path itself does not
                // unregister — harmless: the per-VM egress listener's
                // accept loop ends when the VM's socket device drops,
                // and a dead sandbox's registry entry is benign.)
                if let Some(egress) = &self.egress {
                    egress.unregister_sandbox_policy(sandbox_id).await;
                }
                return Ok(false);
            }
        };
        let _cleanup_guard = gate.cleanup_in_progress.lock().await;
        let vm = {
            let active_vms = self.active_vms.read().await;
            let Some(current) = active_vms.get(&sandbox_id) else {
                return Ok(false);
            };
            if !Arc::ptr_eq(&current.gate, &gate) {
                return Ok(false);
            }
            Arc::clone(&current.vm)
        };

        // Stop and OBSERVE with the entry intact; the supervisor stays
        // alive across a failed stop (it is the only observer).
        stop(vm).await.map_err(|e| {
            tracing::warn!(
                sandbox_id = %sandbox_id,
                error = %e,
                "close: the stop is unconfirmed; the sandbox stays ACTIVE with its entry \
                 intact (a destroy can be retried; a create rollback leaves it to the \
                 supervisor and the wall clock)"
            );
            SandboxError::Backend(format!("destroy unconfirmed for sandbox {sandbox_id}: {e}"))
        })?;

        let active = {
            let mut active_vms = self.active_vms.write().await;
            gate.destroy_owns_cleanup.store(true, Ordering::Release);
            active_vms
                .remove(&sandbox_id)
                .expect("active entry was rechecked while holding its cleanup gate")
        };

        // Abort the supervisor and listener tasks. Releasing the listener
        // futures drops their channel handles and cancels accepted clients.
        active.supervisor.abort();
        active.abort_accept_tasks();
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }

        self.attribution.unregister_vsock(active.cid).await;
        self.forfeit_pending_handshake(sandbox_id).await;
        self.control
            .live_control_channels
            .write()
            .await
            .remove(&sandbox_id);

        let when = OffsetDateTime::now_utc();
        self.store
            .mark_sandbox_terminated(sandbox_id, when, TerminationReason::Killed { signal: 9 })
            .await?;
        Ok(true)
    }

    /// Drop a sandbox's pending handshake (a failed create's rollback, before
    /// its stop, and the close's release, after one; ONE list, so a new
    /// pending map is added once): the nonce, so
    /// no hello from then on completes, and the three post-hello deliveries
    /// (credentials, client files, notices), so none is sent (the #773
    /// shape; this tier holds all four, where the container tier holds the
    /// first two). A hello that took the nonce first keeps its channel.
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
        self.control
            .pending_client_files
            .write()
            .await
            .remove(&sandbox_id);
        self.control
            .pending_notices
            .write()
            .await
            .remove(&sandbox_id);
    }

    /// future/0155: `create`'s rollback when its `sandbox.created` append
    /// fails, after the row, the active entry, the supervisor and the egress
    /// policy exist. The caller never learns this id, so a VM left running
    /// here is unlisted to it. First, before any stop: unregister the egress
    /// policy (a sandbox nobody holds must not keep its network) and forfeit
    /// the pending handshake. Then `destroy()`'s own gated close. An
    /// Unconfirmed stop claims nothing: the row and entry stay ACTIVE for the
    /// supervisor, the wall clock and destroy. Unregistering egress refuses
    /// only NEW connections: a tunnel spliced in the window before the
    /// refused append, and the VM's control, egress, inference and agent
    /// accept loops, stay up until one of them observes the stop. A confirmed
    /// stop whose row write then fails leaves the row ACTIVE with no entry
    /// (the close released it) until the next start's reconcile, and the
    /// caller reads the bare audit error (the T7a twins' shape). No terminal
    /// event is appended: the store just refused one, and there is no
    /// `sandbox.created` for it to close. Returns the error `create` returns.
    async fn roll_back_failed_append<F, Fut>(
        &self,
        sandbox_id: SandboxId,
        audit_err: impl std::fmt::Display,
        stop: F,
    ) -> SandboxError
    where
        F: FnOnce(Arc<arcbox_vz::VirtualMachine>) -> Fut,
        Fut: std::future::Future<Output = Result<(), SandboxError>>,
    {
        // Released here, ahead of the stop, on purpose: the close releases
        // both again on a confirmed stop, and both are idempotent.
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }
        self.forfeit_pending_handshake(sandbox_id).await;
        let Err(close) = self.close_vm_with(sandbox_id, stop).await else {
            return SandboxError::Backend(format!("audit append: {audit_err}"));
        };
        tracing::warn!(
            sandbox_id = %sandbox_id,
            error = %close,
            "create: the sandbox.created append failed and the rollback did not close \
             the row; egress is unregistered (future/0155)"
        );
        // The caller never learns this id; say what may be left.
        if self.active_vms.read().await.contains_key(&sandbox_id) {
            return SandboxError::Backend(format!(
                "audit append: {audit_err}; sandbox {sandbox_id} may still be running; its row \
                 stays active for its supervisor and wall clock"
            ));
        }
        SandboxError::Backend(format!("audit append: {audit_err}"))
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
        Ok(orphan_active_rows(&self.store, &self.audit, active).await)
    }
}

impl super::NativeSandboxBackend for NativeMacOsVmBackend {
    fn name(&self) -> &'static str {
        "native_macos_vm"
    }

    async fn teardown_snapshot(&self, sandbox_id: SandboxId) -> super::TeardownSnapshot {
        super::TeardownSnapshot {
            active_entry: self.active_vms.read().await.contains_key(&sandbox_id),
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
            egress_policy: match &self.egress {
                Some(egress) => Some(egress.is_registered(sandbox_id).await),
                None => None,
            },
        }
    }
}

#[async_trait]
impl SandboxSupervisor for NativeMacOsVmBackend {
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

/// The AVF peer hook: the guest's vsock CID → the shared
/// `Attribution` map, populated by `create()` (`register_vsock`
/// pre-start).
#[async_trait]
impl PeerAttribution for NativeMacOsVmBackend {
    fn peer_kind(&self) -> &'static str {
        "cid"
    }

    async fn attribute(&self, peer: &PeerInfo) -> Option<SandboxId> {
        match peer.cid {
            Some(cid) => self.attribution.lookup_vsock(cid).await,
            None => None,
        }
    }
}

/// Per-VM `VZVirtioSocketListener` accept loop. The macOS
/// equivalent of `proxenos-daemon`'s centralized accept loop —
/// see main.rs's WARN message for why it lives here per-VM
/// instead. For every guest dial-in it spawns one
/// [`control_handshake`] with the accepted connection ITSELF: no
/// await stands between the accept and the spawn, the accepted
/// `VirtioSocketConnection` closes on Drop, and the handshake
/// future owns it from construction, so this loop aborted at any
/// point closes a descriptor exactly once (the re-review found the
/// old loop parked on the `active_vms` read lock holding a bare
/// `into_raw_fd()` integer — the supervisor aborts the loop while
/// holding that lock's write side, and the cancellation dropped an
/// `i32`). The VM's CID is the loop's argument: the row lookup the
/// old loop awaited for it is redundant, since the supervisor and
/// `destroy` both abort this loop in the critical section that
/// removes the row, and a connection that still arrives fails the
/// handshake at the nonce like any unknown hello.
///
/// On listener accept-error the loop logs + breaks. Drop on the
/// `JoinHandle` cancels the loop.
async fn run_vsock_listener_loop(
    mut listener: arcbox_vz::VirtioSocketListener,
    backend: Arc<NativeMacOsVmBackend>,
    sandbox_id: SandboxId,
    cid: u32,
) {
    loop {
        let conn = match listener.accept().await {
            Ok(c) => c,
            Err(e) => {
                // future/0089: the only error an AVF listener can return is
                // "listener closed" (its delegate channel is gone — the VM
                // stopped without a teardown abort), so `break` is right and
                // there is nothing to classify; the exit is WARN because the
                // daemon's default level is `info` and a silent loss of a
                // live VM's vsock plane is exactly what 0089 forbids.
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "macOS per-VM vsock listener accept loop closed: the VM's listener channel is gone"
                );
                break;
            }
        };
        tokio::spawn(control_handshake(
            Arc::clone(&backend),
            sandbox_id,
            cid,
            conn,
        ));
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
                // future/0089: the only error an AVF listener can return is
                // "listener closed" (its delegate channel is gone — the VM
                // stopped without a teardown abort), so `break` is right and
                // there is nothing to classify; the exit is WARN because the
                // daemon's default level is `info` and a silent loss of a
                // live VM's egress plane is exactly what 0089 forbids.
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "macOS per-VM egress listener accept loop closed: the VM's listener channel is gone"
                );
                break;
            }
        };
        let Some(permit) = egress.try_acquire_connection() else {
            drop(conn);
            continue;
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
            egress
                .serve_vsock_connection(sandbox_id, stream, permit)
                .await;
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
                // future/0089: the only error an AVF listener can return is
                // "listener closed" (its delegate channel is gone — the VM
                // stopped without a teardown abort), so `break` is right and
                // there is nothing to classify; the exit is WARN because the
                // daemon's default level is `info` and a silent loss of a
                // live VM's inference plane is exactly what 0089 forbids.
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "macOS per-VM inference listener accept loop closed: the VM's listener channel is gone"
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

/// Per-VM SSH-agent accept loop (gortyn/3.3 P3-30a). The fourth instance
/// of the per-VM listener pattern, on
/// [`NativeMacOsVmBackend::AGENT_VSOCK_PORT`]. Each guest dial-in is one
/// client of the guest's `/run/proxenos/agent.sock` that the in-guest
/// relay spliced through; the AVF-supplied fd is wrapped as a raw
/// [`AsyncVsockStream`] and pushed through the sandbox's
/// [`crate::agent::AgentChannelHandle`], which attributes it by THIS
/// listener — the `AgentScope` was fixed at create; no handshake, no
/// peer credential, the vsock twin of the Linux peer-less listener.
///
/// A refused push — the daemon's queue for this sandbox is full (the
/// sandbox holds its own door's whole connection budget) or the daemon
/// side is gone at shutdown — drops the stream, so the guest relay reads
/// EOF at once and its client sees a closed agent. The FIRST refusal per
/// listener is a WARN naming the sandbox (self-DoS only — no other
/// sandbox and no other plane is affected), later ones `debug`: the
/// Linux loop's wording. The loop owns the handle; destroy and the
/// supervisor explicitly abort the task at termination, dropping the handle
/// and cancelling every accepted connection.
async fn run_agent_listener_loop(
    mut listener: arcbox_vz::VirtioSocketListener,
    handle: crate::agent::AgentChannelHandle,
    sandbox_id: SandboxId,
) {
    let mut warned = false;
    loop {
        let conn = match listener.accept().await {
            Ok(c) => c,
            Err(e) => {
                // future/0089: the only error an AVF listener can return is
                // "listener closed" (its delegate channel is gone — the VM
                // stopped without a teardown abort), so `break` is right and
                // there is nothing to classify; the exit is WARN because the
                // daemon's default level is `info` and a silent loss of a
                // live VM's agent plane is exactly what 0089 forbids.
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "macOS per-VM agent listener accept loop closed: the VM's listener channel is gone"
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
                    "wrap agent vsock fd failed; dropping connection"
                );
                continue;
            }
        };
        if !handle.push(Box::new(stream)) {
            if warned {
                tracing::debug!(
                    %sandbox_id,
                    "agent connection refused again (queue full or door closed); dropped"
                );
            } else {
                warned = true;
                tracing::warn!(
                    %sandbox_id,
                    "agent connection refused: the daemon's agent queue for this sandbox \
                     is full (the sandbox holds its own door's whole connection budget) \
                     or the door is closed; the connection is dropped and the guest \
                     reads EOF. Later refusals on this listener log at debug"
                );
            }
        }
    }
}

/// Wrap an AVF-supplied vsock fd, read the first frame, ensure
/// it's a `SandboxControlHello` bound to THIS listener's sandbox
/// (the shared [`read_bound_control_hello`] middle), and hand the
/// connection to the backend's `accept_control_handshake`.
/// One accepted control connection, from the transport's handoff to the
/// handshake's verdict: the descriptor moves into a `proxenos_ipc::Connection`
/// (`peer.cid` = the VM's), the first frame MUST be a `SandboxControlHello`
/// (else `bad_request` and dropped), and `accept_control_handshake` verifies
/// nonce + CID and installs the `LiveControlChannel`. Takes the accepted
/// `VirtioSocketConnection` ITSELF, never its raw descriptor: the future
/// owns a closing handle from the moment it is built, so a future dropped
/// before its first poll (the runtime shutting down, the accept loop aborted
/// with a spawn in flight) closes the descriptor exactly once through the
/// connection's Drop instead of leaking a bare integer; the wrap happens
/// before the first await, and `Connection` closes on Drop from there on.
/// Pinned by `avf_control_handshake_future_owns_its_connection_until_polled`.
async fn control_handshake(
    backend: Arc<NativeMacOsVmBackend>,
    sandbox_id: SandboxId,
    cid: u32,
    conn: arcbox_vz::VirtioSocketConnection,
) {
    let fd = conn.into_raw_fd();
    // SAFETY: `fd` came from `VirtioSocketConnection::into_raw_fd`, which
    // transfers ownership exactly once and stops the wrapper's Drop;
    // `from_owned_vsock_fd` adopts it and, on its own failure, has already
    // closed it (the stream it built is dropped).
    let outcome = match unsafe { Connection::from_owned_vsock_fd(fd, cid) } {
        Ok(mut conn) => {
            async {
                let hello =
                    read_bound_control_hello(&mut conn, sandbox_id, "this listener's VM").await?;
                backend.accept_control_handshake(conn, hello).await
            }
            .await
        }
        Err(e) => Err(SandboxError::Backend(format!("wrap vsock fd: {e}"))),
    };
    if let Err(e) = outcome {
        tracing::warn!(
            sandbox_id = %sandbox_id,
            error = %e,
            "macOS guest handshake failed"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::NativeSandboxBackend;
    use crate::spec::{EnvValue, NetworkingMode, ResourceLimits, WasiFeatures};
    use proxenos_audit::SqliteAuditLog;
    use proxenos_capabilities::{CapabilityEngine, CapabilityEngineImpl};
    use proxenos_credentials::BrokerImpl;
    use proxenos_credentials::backend::MemoryBackend;
    use proxenos_proto::ipc::{ServerFrame, server_frame};
    use proxenos_store::Store;
    use proxenos_types::CapabilityId;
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
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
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
            Ok((config, effective, console_output)) => {
                use std::os::fd::AsRawFd;

                // 1500 millicores → 2 whole cores → 2000 effective.
                assert_eq!(effective, 2000);
                let console_output = console_output.expect("virtio console has an output pipe");
                let fd = console_output.as_raw_fd();
                assert_fd_open(fd);
                // create retains this owner while it awaits registration and
                // start. Dropping such an unpolled future must close it too.
                let cancelled_create = async move {
                    std::future::pending::<()>().await;
                    drop((config, console_output));
                };
                drop(cancelled_create);
                assert_fd_closed(
                    fd,
                    "config output must remain owned before create is polled",
                );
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

    fn assert_fd_open(fd: std::os::fd::RawFd) {
        // SAFETY: F_GETFD only observes the descriptor; it neither closes it
        // nor borrows memory through an argument.
        assert_ne!(unsafe { libc::fcntl(fd, libc::F_GETFD) }, -1);
    }

    fn assert_fd_closed(fd: std::os::fd::RawFd, why: &str) {
        // SAFETY: as above; a closed descriptor must report EBADF.
        assert_eq!(unsafe { libc::fcntl(fd, libc::F_GETFD) }, -1, "{why}");
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::EBADF)
        );
    }

    /// The actual serial constructor yields two caller-owned endpoints.
    /// Pin their production adoption before any later configuration error,
    /// including the input endpoint no drainer ever uses.
    #[test]
    fn console_endpoints_close_before_failed_setup_returns() {
        let serial = arcbox_vz::SerialPortConfiguration::virtio_console().unwrap();
        let output_fd = serial.read_fd().unwrap();
        let input_fd = serial.write_fd().unwrap();
        assert_fd_open(output_fd);
        assert_fd_open(input_fd);
        let (serial, output) = NativeMacOsVmBackend::own_console_endpoints(serial);
        assert_fd_closed(
            input_fd,
            "unused console input writer must close immediately",
        );
        assert_fd_open(output_fd);
        // A later share/config error drops these locals without a drainer.
        drop((serial, output));
        assert_fd_closed(
            output_fd,
            "failed setup must close the console output reader",
        );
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
        test_env_with_pool(tmp).await.0
    }

    async fn test_env_with_pool(tmp: &TempDir) -> (Arc<NativeMacOsVmBackend>, sqlx::SqlitePool) {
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
        let backend = Arc::new(NativeMacOsVmBackend::new(NativeMacOsVmBackendDeps {
            state_dir: tmp.path().to_path_buf(),
            store: Arc::new(SandboxStore::new(pool.clone())),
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
            agent: None,
            operator_known_hosts: Vec::new(),
            seat_pins: None,
        }));
        (backend, pool)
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

    /// A caller timeout must not release the AVF start slot. The real callback
    /// completes later, rollback runs while the slot is still held, and only
    /// then may a second start install the vendored global sender.
    #[tokio::test]
    async fn timed_out_start_holds_slot_through_completion_and_rollback() {
        let tmp = TempDir::new().unwrap();
        let backend = test_env(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let cid = 11;
        backend.control.pending_client_files.write().await.insert(
            sandbox_id,
            PendingClientFiles::bounded(crate::ssh_plumbing::Plumbing {
                ssh_config: "Host *\n".into(),
                known_hosts: "github.com ssh-ed25519 AAAA\n".into(),
                ordinary: 1,
                pins: 0,
                skipped: vec![],
            })
            .unwrap(),
        );
        assert!(
            backend
                .teardown_snapshot(sandbox_id)
                .await
                .pending_client_files
        );
        let rollback_backend = Arc::clone(&backend);
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        let (release_first_tx, release_first_rx) = tokio::sync::oneshot::channel();
        let rollback_done = Arc::new(tokio::sync::Notify::new());
        let rollback_signal = Arc::clone(&rollback_done);
        let (first_result, first_disposition) = spawn_serialized_start(
            Arc::clone(&lock),
            async move {
                let _ = release_first_rx.await;
            },
            async move {
                rollback_backend
                    .rollback_pre_start_registrations(sandbox_id, cid)
                    .await;
                rollback_signal.notify_one();
            },
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(20), first_result)
                .await
                .is_err()
        );
        first_disposition.send(StartDisposition::Rollback).unwrap();

        let second_started = Arc::new(tokio::sync::Notify::new());
        let second_signal = Arc::clone(&second_started);
        let (_second_result, second_disposition) = spawn_serialized_start(
            Arc::clone(&lock),
            async move {
                second_signal.notify_one();
            },
            async {},
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(30), second_started.notified())
                .await
                .is_err(),
            "the timed-out callback still owns the process-global start slot"
        );

        release_first_tx.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), rollback_done.notified())
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), second_started.notified())
            .await
            .unwrap();
        second_disposition.send(StartDisposition::Keep).unwrap();
        assert!(
            !backend
                .teardown_snapshot(sandbox_id)
                .await
                .pending_client_files,
            "serialized-start rollback must discard queued client files"
        );
    }

    /// R22 (repo-correctness hardening), the testable half: the
    /// create-path rollback drops every registration `create()` made
    /// before the start.
    ///
    /// The other half — STOPPING the VM — is what R22 was actually
    /// about and cannot be asserted without a live AVF VM; it is
    /// guaranteed structurally instead, by every failure arm calling
    /// one `rollback_started_vm`.
    #[tokio::test]
    async fn create_rollback_drops_every_pre_start_registration() {
        let tmp = TempDir::new().unwrap();
        let backend = test_env(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let cid = 11u32;

        backend.attribution.register_vsock(cid, sandbox_id).await;
        backend
            .control
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, [3u8; 32]);
        backend.control.pending_credentials.write().await.insert(
            sandbox_id,
            PendingCredentials {
                owning_task: None,
                entries: vec![],
            },
        );

        backend.control.pending_client_files.write().await.insert(
            sandbox_id,
            PendingClientFiles::bounded(crate::ssh_plumbing::Plumbing {
                ssh_config: "Host *\n".into(),
                known_hosts: "github.com ssh-ed25519 AAAA\n".into(),
                ordinary: 1,
                pins: 0,
                skipped: vec![],
            })
            .unwrap(),
        );
        assert!(
            backend
                .teardown_snapshot(sandbox_id)
                .await
                .pending_client_files
        );
        // gortyn/6.2: the agent door's refusal-notice slot is a pre-start
        // registration like the rest.
        backend
            .control
            .pending_notices
            .write()
            .await
            .insert(sandbox_id, crate::agent::RefusalNotice::slot().1);
        assert!(backend.teardown_snapshot(sandbox_id).await.pending_notices);

        backend
            .rollback_pre_start_registrations(sandbox_id, cid)
            .await;
        assert_eq!(
            backend.teardown_snapshot(sandbox_id).await,
            super::super::TeardownSnapshot::default(),
            "create rollback must discard every pre-start registration"
        );

        assert!(
            !backend
                .control
                .pending_nonces
                .read()
                .await
                .contains_key(&sandbox_id),
            "the pending nonce must not survive a failed create"
        );
        assert!(
            !backend
                .control
                .pending_credentials
                .read()
                .await
                .contains_key(&sandbox_id),
            "the pending credentials must not survive a failed create"
        );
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
            .control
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
                .control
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
            .control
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
            .control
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

    // ---- gortyn/3.3 P3-30a: the create-plan seam's three tables ----------

    /// Test double for the daemon's agent door: `available` answers per
    /// PLANE (the local upstream for a local mount, the mesh for a
    /// forwarding one) and records every argument it was asked with, which
    /// is what pins that a backend hands the MOUNT's target through instead
    /// of inventing one; `open` / `open_forward` record each scope and hand
    /// back a handle over a channel nobody drains (the plan never pushes
    /// into it — no VM boots here).
    struct StubAgentSink {
        upstream: bool,
        mesh: bool,
        asked: std::sync::Mutex<Vec<Option<String>>>,
        opened: std::sync::Mutex<Vec<crate::agent::AgentScope>>,
        forwarded:
            std::sync::Mutex<Vec<(crate::agent::AgentScope, crate::agent::AgentForwardScope)>>,
    }

    impl StubAgentSink {
        fn new(available: bool) -> Arc<Self> {
            Self::wired(available, false)
        }

        fn wired(upstream: bool, mesh: bool) -> Arc<Self> {
            Arc::new(Self {
                upstream,
                mesh,
                asked: std::sync::Mutex::new(Vec::new()),
                opened: std::sync::Mutex::new(Vec::new()),
                forwarded: std::sync::Mutex::new(Vec::new()),
            })
        }

        fn asked(&self) -> Vec<Option<String>> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl crate::agent::AgentConnectionSink for StubAgentSink {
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
            scope: crate::agent::AgentScope,
            _notice: crate::agent::RefusalNotice,
        ) -> crate::agent::AgentChannelHandle {
            self.opened.lock().unwrap().push(scope);
            let (tx, _rx) = tokio::sync::mpsc::channel(1);
            crate::agent::AgentChannelHandle::new(tx, tokio_util::sync::CancellationToken::new())
        }
        fn open_forward(
            &self,
            scope: crate::agent::AgentScope,
            forward: crate::agent::AgentForwardScope,
        ) -> crate::agent::AgentChannelHandle {
            self.forwarded.lock().unwrap().push((scope, forward));
            let (tx, _rx) = tokio::sync::mpsc::channel(1);
            crate::agent::AgentChannelHandle::new(tx, tokio_util::sync::CancellationToken::new())
        }
    }

    /// A no-op inference sink: the plan only asks whether one is wired.
    struct NullInferenceSink;

    impl InferenceConnectionSink for NullInferenceSink {
        fn open(&self, _sandbox_id: SandboxId) -> InferenceChannelHandle {
            let (tx, _rx) = tokio::sync::mpsc::channel(1);
            InferenceChannelHandle::new(tx)
        }
    }

    /// Which daemon-side deps the backend under test has wired.
    struct Wiring {
        egress: bool,
        inference: bool,
        agent: Option<Arc<StubAgentSink>>,
        /// The operator known_hosts sources (a tempdir file per test).
        known_hosts: Vec<PathBuf>,
    }

    /// [`test_env`] with the three data-plane deps chosen per test — the
    /// plan's gates read them, so the tables need both arms of each.
    async fn test_env_wired(tmp: &TempDir, wiring: Wiring) -> Arc<NativeMacOsVmBackend> {
        let store = Store::open(tmp.path()).await.unwrap();
        let pool = store.pool().clone();
        let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
        let capabilities: Arc<dyn CapabilityEngine> =
            Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
        let broker = Arc::new(BrokerImpl::new(
            pool.clone(),
            Box::new(MemoryBackend::new()),
            capabilities.clone(),
            audit.clone(),
        ));
        let sandbox_store = Arc::new(SandboxStore::new(pool));
        let attribution = Arc::new(Attribution::new());
        Arc::new(NativeMacOsVmBackend::new(NativeMacOsVmBackendDeps {
            state_dir: tmp.path().to_path_buf(),
            store: sandbox_store.clone(),
            audit: audit.clone(),
            attribution: attribution.clone(),
            broker,
            guest_kernel: tmp.path().join("vmlinuz"),
            guest_initrd: tmp.path().join("initrd.img"),
            guest_rootdisk: tmp.path().join("rootdisk.raw"),
            egress: wiring.egress.then(|| {
                Arc::new(EgressProxy::new(
                    capabilities,
                    audit,
                    attribution,
                    sandbox_store,
                ))
            }),
            inference: wiring
                .inference
                .then(|| Arc::new(NullInferenceSink) as Arc<dyn InferenceConnectionSink>),
            agent: wiring
                .agent
                .map(|s| s as Arc<dyn crate::agent::AgentConnectionSink>),
            operator_known_hosts: wiring.known_hosts.clone(),
            seat_pins: None,
        }))
    }

    /// A native spec with the given mounts / networking / literal env —
    /// everything else the minimum `plan_create` needs.
    fn plan_spec(
        mounts: Vec<Mount>,
        networking: NetworkingMode,
        env: Vec<(&str, &str)>,
    ) -> SandboxSpec {
        SandboxSpec {
            kind_requested: SandboxKindRequest::Native,
            limits: ResourceLimits {
                memory_bytes: 256 * 1024 * 1024,
                cpu_millicores: 1000,
                pids_max: None,
                wall_time: StdDuration::from_secs(60),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mounts,
            env: env
                .into_iter()
                .map(|(name, value)| crate::spec::EnvEntry {
                    name: name.into(),
                    value: EnvValue::Literal(value.into()),
                })
                .collect(),
            networking,
            wasm_module: None,
            wasi_features: WasiFeatures {
                preopened_dirs: Vec::new(),
                env_vars: Vec::new(),
                allow_wasi_threads: false,
                allow_network: false,
                daemon_host_functions: false,
            },
            label: "plan-test".into(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
            name_hint: "plan-test".into(),
        }
    }

    fn dns_allow_list() -> NetworkingMode {
        use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
        NetworkingMode::DnsAllowList(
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
            .unwrap(),
        )
    }

    fn agent_mount(resolved: bool) -> Mount {
        Mount::AgentSocket {
            capability_id: resolved.then(|| CapabilityId(Uuid::new_v4())),
            forward_target_device_uuid: None,
            forward_capability_id: None,
        }
    }

    /// gortyn/4.3: a canonical device uuid, the only spelling a spec carries.
    const FORWARD_TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

    /// A FORWARDING agent mount, both halves resolved.
    fn forwarding_agent_mount() -> Mount {
        Mount::AgentSocket {
            capability_id: Some(CapabilityId(Uuid::new_v4())),
            forward_target_device_uuid: Some(FORWARD_TARGET.into()),
            forward_capability_id: Some(CapabilityId(Uuid::new_v4())),
        }
    }

    /// The reservation is a create gate even without an agent directive. The
    /// platform tmpfs exists on every VM and must not replace recipe storage.
    #[tokio::test]
    async fn avf_create_plan_refuses_mounts_overlapping_the_guest_run_dir() {
        const RUN_DIR_REFUSAL: &str = "reserved guest run directory /run/proxenos";
        let tmp = TempDir::new().unwrap();
        let backend = test_env(&tmp).await;
        // `/var/run/..` names `/` once the alias folds; since the guest-path
        // door it is refused one rule earlier, as not in normal form.
        for (guest, needle) in [
            ("/run", RUN_DIR_REFUSAL),
            ("/run/proxenos", RUN_DIR_REFUSAL),
            ("/var/run/..", "not in normal form"),
            ("/var/run/proxenos/work", RUN_DIR_REFUSAL),
        ] {
            for mount in [
                Mount::Bind {
                    host: tmp.path().to_path_buf(),
                    guest: guest.into(),
                    readonly: false,
                },
                Mount::Bind {
                    host: tmp.path().to_path_buf(),
                    guest: guest.into(),
                    readonly: true,
                },
                Mount::Tmpfs {
                    guest: guest.into(),
                    size_bytes: 1 << 20,
                },
            ] {
                let result = backend.plan_create(
                    SandboxId(Uuid::new_v4()),
                    &plan_spec(vec![mount], NetworkingMode::None, vec![]),
                );
                assert!(
                    matches!(result, Err(SandboxError::InvalidSpec(ref message))
                        if message.contains(needle)),
                    "{guest}: the create plan must refuse before any AVF call"
                );
            }
        }
        let plan = backend
            .plan_create(
                SandboxId(Uuid::new_v4()),
                &plan_spec(
                    vec![Mount::Tmpfs {
                        guest: "/run/proxenos-data".into(),
                        size_bytes: 1 << 20,
                    }],
                    NetworkingMode::None,
                    vec![],
                ),
            )
            .expect("a neighboring name does not overlap the reserved directory");
        assert!(plan.mount_tokens[0].starts_with("proxenos.tmpfs.0=/run/proxenos-data:"));
        assert_eq!(
            plan.mount_tokens[1],
            super::super::guest_run_dir_tmpfs_token(1)
        );
    }

    /// The AVF listener-set table (gortyn/3.3 P3-30a) — the first pin of
    /// this backend's per-VM port set: `{52000} ∪ {52001 iff egress wired
    /// AND DnsAllowList} ∪ {52002 iff inference wired AND the directive}
    /// ∪ {52007 iff the agent sink available AND a resolved directive}`,
    /// in install order. Hermetic: `plan_create` is everything before the
    /// first AVF call, and `create()` installs from the same list.
    #[tokio::test]
    async fn avf_listener_set_table() {
        let tmp = TempDir::new().unwrap();
        let all = test_env_wired(
            &tmp,
            Wiring {
                egress: true,
                inference: true,
                agent: Some(StubAgentSink::new(true)),
                known_hosts: vec![],
            },
        )
        .await;
        let none = test_env_wired(
            &TempDir::new().unwrap(),
            Wiring {
                egress: false,
                inference: false,
                agent: None,
                known_hosts: vec![],
            },
        )
        .await;
        type Row<'a> = (
            &'static str,
            &'a Arc<NativeMacOsVmBackend>,
            Vec<Mount>,
            NetworkingMode,
            Vec<u32>,
        );
        let rows: Vec<Row<'_>> = vec![
            (
                "nothing wired, plain spec",
                &none,
                vec![],
                NetworkingMode::None,
                vec![52000],
            ),
            (
                "everything wired, plain spec: only control",
                &all,
                vec![],
                NetworkingMode::None,
                vec![52000],
            ),
            (
                "DnsAllowList alone: + egress",
                &all,
                vec![],
                dns_allow_list(),
                vec![52000, 52001],
            ),
            (
                "the inference directive alone: + inference",
                &all,
                vec![Mount::InferenceSocket],
                NetworkingMode::None,
                vec![52000, 52002],
            ),
            (
                "the agent directive alone: + agent",
                &all,
                vec![agent_mount(true)],
                NetworkingMode::None,
                vec![52000, 52007],
            ),
            (
                "all three: the full data plane, in port order",
                &all,
                vec![
                    Mount::DaemonSocket,
                    Mount::InferenceSocket,
                    agent_mount(true),
                ],
                dns_allow_list(),
                vec![52000, 52001, 52002, 52007],
            ),
            (
                "DnsAllowList + the inference directive with nothing wired: control only",
                &none,
                vec![Mount::InferenceSocket],
                dns_allow_list(),
                vec![52000],
            ),
        ];
        for (label, backend, mounts, networking, expected) in rows {
            let plan = backend
                .plan_create(
                    SandboxId(Uuid::new_v4()),
                    &plan_spec(mounts, networking, vec![]),
                )
                .unwrap_or_else(|e| panic!("{label}: {e}"));
            assert_eq!(plan.listener_ports(), expected, "{label}");
            assert_eq!(
                plan.agent.is_some(),
                expected.contains(&NativeMacOsVmBackend::AGENT_VSOCK_PORT),
                "{label}: the agent listener installs iff the plan opens a scope"
            );
        }
        assert_eq!(NativeMacOsVmBackend::AGENT_VSOCK_PORT, 52007);
        assert_eq!(
            NativeMacOsVmBackend::AGENT_VSOCK_PORT,
            crate::agent::AGENT_PORT
        );
    }

    /// The `literal_env` table (gortyn/3.3 P3-30a): with the directive,
    /// `PROXENOS_AGENT_LISTEN` and `SSH_AUTH_SOCK` each name the guest
    /// socket EXACTLY once (a caller literal of either name is replaced,
    /// not duplicated — the container tier's retain-then-push); without
    /// it, neither is injected and a caller literal passes through
    /// untouched. The inference and proxy env are unaffected either way.
    #[tokio::test]
    async fn avf_agent_env_table() {
        let tmp = TempDir::new().unwrap();
        let backend = test_env_wired(
            &tmp,
            Wiring {
                egress: true,
                inference: true,
                agent: Some(StubAgentSink::new(true)),
                known_hosts: vec![],
            },
        )
        .await;
        let count = |env: &[String], name: &str| {
            env.iter()
                .filter(|e| e.starts_with(&format!("{name}=")))
                .count()
        };
        let socket = crate::agent::AGENT_GUEST_SOCKET;

        // With the directive: both, exactly once, the guest socket.
        let plan = backend
            .plan_create(
                SandboxId(Uuid::new_v4()),
                &plan_spec(
                    vec![Mount::InferenceSocket, agent_mount(true)],
                    dns_allow_list(),
                    vec![("FOO", "bar")],
                ),
            )
            .unwrap();
        assert_eq!(count(&plan.literal_env, "PROXENOS_AGENT_LISTEN"), 1);
        assert_eq!(count(&plan.literal_env, "SSH_AUTH_SOCK"), 1);
        assert!(
            plan.literal_env
                .contains(&format!("PROXENOS_AGENT_LISTEN={socket}"))
        );
        assert!(
            plan.literal_env
                .contains(&format!("SSH_AUTH_SOCK={socket}"))
        );
        assert!(plan.literal_env.contains(&"FOO=bar".to_string()));
        assert_eq!(count(&plan.literal_env, "PROXENOS_INFERENCE_LISTEN"), 1);
        assert_eq!(count(&plan.literal_env, "PROXENOS_EGRESS_PROXY"), 1);

        // With the directive AND caller literals of both names: replaced,
        // still exactly once, still the guest socket.
        let plan = backend
            .plan_create(
                SandboxId(Uuid::new_v4()),
                &plan_spec(
                    vec![agent_mount(true)],
                    NetworkingMode::None,
                    vec![
                        ("SSH_AUTH_SOCK", "/tmp/elsewhere.sock"),
                        ("PROXENOS_AGENT_LISTEN", "/tmp/other.sock"),
                    ],
                ),
            )
            .unwrap();
        assert_eq!(count(&plan.literal_env, "PROXENOS_AGENT_LISTEN"), 1);
        assert_eq!(count(&plan.literal_env, "SSH_AUTH_SOCK"), 1);
        assert!(
            plan.literal_env
                .contains(&format!("SSH_AUTH_SOCK={socket}"))
        );
        assert!(
            plan.literal_env
                .contains(&format!("PROXENOS_AGENT_LISTEN={socket}"))
        );
        assert!(!plan.literal_env.iter().any(|e| e.contains("/tmp/")));

        // Without the directive: neither injected; a caller literal is
        // the caller's business (the daemon door refuses SSH_AUTH_SOCK
        // upstream; this backend adds nothing).
        let plan = backend
            .plan_create(
                SandboxId(Uuid::new_v4()),
                &plan_spec(
                    vec![Mount::InferenceSocket],
                    dns_allow_list(),
                    vec![("PROXENOS_AGENT_LISTEN", "/tmp/other.sock")],
                ),
            )
            .unwrap();
        assert_eq!(count(&plan.literal_env, "SSH_AUTH_SOCK"), 0);
        assert_eq!(
            plan.literal_env,
            plan.literal_env.clone(),
            "sanity: the vector is deterministic"
        );
        assert!(
            plan.literal_env
                .contains(&"PROXENOS_AGENT_LISTEN=/tmp/other.sock".to_string())
        );
        assert_eq!(count(&plan.literal_env, "PROXENOS_INFERENCE_LISTEN"), 1);
    }

    /// The create-time gate table (gortyn/3.3 P3-30a), hoisted from the
    /// container backend: a requested channel refuses `unavailable`
    /// (typed, before any AVF call) when the sink is absent, when its
    /// upstream is unset (`available() == false`), or when the presence
    /// capability was not resolved; it is ADMITTED — the plan opens a
    /// scope and installs 52007 — only when the sink is available and the
    /// capability resolved (the P3-30e admission row for this tier). A
    /// spec without the directive is never the gate's business, whatever
    /// the wiring.
    #[tokio::test]
    async fn avf_agent_gate_table() {
        let absent = test_env_wired(
            &TempDir::new().unwrap(),
            Wiring {
                egress: false,
                inference: false,
                agent: None,
                known_hosts: vec![],
            },
        )
        .await;
        let unset = test_env_wired(
            &TempDir::new().unwrap(),
            Wiring {
                egress: false,
                inference: false,
                agent: Some(StubAgentSink::new(false)),
                known_hosts: vec![],
            },
        )
        .await;
        let ready = test_env_wired(
            &TempDir::new().unwrap(),
            Wiring {
                egress: false,
                inference: false,
                agent: Some(StubAgentSink::new(true)),
                known_hosts: vec![],
            },
        )
        .await;
        let unavailable =
            |result: Result<CreatePlan, SandboxError>, label: &str, needle: &str| match result {
                Err(SandboxError::ResourceUnavailable(text)) => {
                    assert!(text.contains(needle), "{label}: {text}");
                }
                Err(other) => panic!("{label}: expected unavailable, got {other:?}"),
                Ok(plan) => panic!(
                    "{label}: expected unavailable, got an admission with {:?}",
                    plan.listener_ports()
                ),
            };

        for (label, backend) in [("no sink", &absent), ("sink without upstream", &unset)] {
            unavailable(
                backend.plan_create(
                    SandboxId(Uuid::new_v4()),
                    &plan_spec(vec![agent_mount(true)], NetworkingMode::None, vec![]),
                ),
                label,
                "set ssh_agent_socket",
            );
            // The sink is checked before the capability: an unresolved
            // directive on an unwired host names the upstream, not the cap.
            unavailable(
                backend.plan_create(
                    SandboxId(Uuid::new_v4()),
                    &plan_spec(vec![agent_mount(false)], NetworkingMode::None, vec![]),
                ),
                &format!("{label}, unresolved"),
                "set ssh_agent_socket",
            );
        }
        unavailable(
            ready.plan_create(
                SandboxId(Uuid::new_v4()),
                &plan_spec(vec![agent_mount(false)], NetworkingMode::None, vec![]),
            ),
            "ready sink, unresolved capability",
            "presence capability was not resolved",
        );

        // Admission: the resolved directive on an available sink.
        let cap = CapabilityId(Uuid::new_v4());
        let plan = ready
            .plan_create(
                SandboxId(Uuid::new_v4()),
                &plan_spec(
                    vec![Mount::AgentSocket {
                        capability_id: Some(cap),
                        forward_target_device_uuid: None,
                        forward_capability_id: None,
                    }],
                    NetworkingMode::None,
                    vec![],
                ),
            )
            .expect("admitted");
        assert_eq!(
            plan.agent,
            Some(crate::agent::PlannedAgentChannel {
                capability: cap,
                forward: None,
            })
        );
        assert!(plan.listener_ports().contains(&52007));

        // No directive: never the gate's business.
        for (label, backend) in [("no sink", &absent), ("unset", &unset), ("ready", &ready)] {
            let plan = backend
                .plan_create(
                    SandboxId(Uuid::new_v4()),
                    &plan_spec(vec![Mount::DaemonSocket], NetworkingMode::None, vec![]),
                )
                .unwrap_or_else(|e| panic!("{label}: {e}"));
            assert_eq!(plan.agent, None, "{label}");
            assert_eq!(plan.listener_ports(), vec![52000], "{label}");
        }

        // ---- gortyn/4.3 (P4-33): the FORWARDING rows -------------------
        //
        // `ready` is an upstream-only seat: a local mount is admitted there
        // (above) and a forwarding one is not, under the MESH text — never
        // "set ssh_agent_socket", which names the wrong key.
        unavailable(
            ready.plan_create(
                SandboxId(Uuid::new_v4()),
                &plan_spec(vec![forwarding_agent_mount()], NetworkingMode::None, vec![]),
            ),
            "upstream-only seat, forwarding mount",
            "no [mesh] config",
        );

        // The converse, and the one that matters: a seat with NO upstream but
        // a configured mesh ADMITS a forwarding create (P4-33) while still
        // refusing a local one with today's text (P4-31).
        let mesh_sink = StubAgentSink::wired(false, true);
        let meshed = test_env_wired(
            &TempDir::new().unwrap(),
            Wiring {
                egress: false,
                inference: false,
                agent: Some(mesh_sink.clone()),
                known_hosts: vec![],
            },
        )
        .await;
        let forwarding = forwarding_agent_mount();
        let Mount::AgentSocket {
            capability_id: Some(presence),
            forward_capability_id: Some(forward_capability),
            ..
        } = &forwarding
        else {
            unreachable!("the fixture builds both halves")
        };
        let plan = meshed
            .plan_create(
                SandboxId(Uuid::new_v4()),
                &plan_spec(vec![forwarding.clone()], NetworkingMode::None, vec![]),
            )
            .expect("a mesh-configured seat admits a forwarding create");
        assert_eq!(
            plan.agent,
            Some(crate::agent::PlannedAgentChannel {
                capability: *presence,
                forward: Some(crate::agent::AgentForwardScope {
                    target_device_uuid: FORWARD_TARGET.into(),
                    capability: *forward_capability,
                    recipe_content_hash: String::new(),
                }),
            }),
            "the plan carries the mount's own target and tag-29 capability"
        );
        assert!(plan.listener_ports().contains(&52007));
        unavailable(
            meshed.plan_create(
                SandboxId(Uuid::new_v4()),
                &plan_spec(vec![agent_mount(true)], NetworkingMode::None, vec![]),
            ),
            "mesh-only seat, local mount",
            "set ssh_agent_socket",
        );

        // The sink is asked with the MOUNT's target, never one this backend
        // invented — the whole point of the target-aware signature.
        assert_eq!(
            mesh_sink.asked(),
            vec![Some(FORWARD_TARGET.to_string()), None],
            "each create asked about exactly its own mount"
        );
    }

    /// The guest run dir + the client files (gortyn/3.3 P3-30c) on this
    /// tier: EVERY plan carries exactly one `proxenos.tmpfs.<i>` token for
    /// `/run/proxenos` at the shared size, indexed AFTER the spec's own
    /// tmpfs tokens (the entrypoint mounts by index) — brokered or not,
    /// DnsAllowList or not; and the client files are planned iff the
    /// sandbox is `DnsAllowList`, with `IdentityAgent` iff the agent
    /// channel (the container tier's `plan_plumbing`, byte for byte, from
    /// this backend's operator sources).
    #[tokio::test]
    async fn avf_run_dir_and_client_files_table() {
        let tmp = TempDir::new().unwrap();
        let source = tmp.path().join("known_hosts");
        std::fs::write(
            &source,
            "github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl\n",
        )
        .unwrap();
        let backend = test_env_wired(
            &tmp,
            Wiring {
                egress: true,
                inference: true,
                agent: Some(StubAgentSink::new(true)),
                known_hosts: vec![source],
            },
        )
        .await;
        let run_dir_token = |plan: &CreatePlan| -> Vec<String> {
            plan.mount_tokens
                .iter()
                .filter(|t| t.contains("=/run/proxenos:"))
                .cloned()
                .collect()
        };
        let expected = |index: usize| {
            vec![format!(
                "proxenos.tmpfs.{index}=/run/proxenos:{}",
                super::super::GUEST_RUN_DIR_TMPFS_BYTES
            )]
        };
        let id = SandboxId(Uuid::new_v4());

        // Plain sandbox: the run dir at index 0, no client files.
        let plan = backend
            .plan_create(id, &plan_spec(vec![], NetworkingMode::None, vec![]))
            .unwrap();
        assert_eq!(run_dir_token(&plan), expected(0));
        assert!(plan.client_files.is_none());

        // A spec tmpfs first: the run dir follows it at index 1.
        let plan = backend
            .plan_create(
                id,
                &plan_spec(
                    vec![Mount::Tmpfs {
                        guest: PathBuf::from("/scratch"),
                        size_bytes: 1 << 20,
                    }],
                    NetworkingMode::None,
                    vec![],
                ),
            )
            .unwrap();
        assert_eq!(run_dir_token(&plan), expected(1));
        assert!(plan.mount_tokens[0].starts_with("proxenos.tmpfs.0=/scratch:"));
        assert_eq!(plan.mount_tokens.len(), 2);

        // DnsAllowList without the agent: both files, no IdentityAgent.
        let plan = backend
            .plan_create(id, &plan_spec(vec![], dns_allow_list(), vec![]))
            .unwrap();
        assert_eq!(run_dir_token(&plan), expected(0));
        let files = plan
            .client_files
            .as_ref()
            .expect("DnsAllowList plans the files");
        let stanza = std::str::from_utf8(files.ssh_config()).unwrap();
        assert!(stanza.contains("ProxyCommand /usr/local/bin/proxenos-agent-entrypoint"));
        assert!(!stanza.contains("IdentityAgent"));
        assert!(
            std::str::from_utf8(files.known_hosts())
                .unwrap()
                .contains("\ngithub.com ssh-ed25519 ")
        );

        // DnsAllowList with the agent: IdentityAgent names the guest socket.
        let plan = backend
            .plan_create(
                id,
                &plan_spec(vec![agent_mount(true)], dns_allow_list(), vec![]),
            )
            .unwrap();
        let files = plan.client_files.as_ref().unwrap();
        assert!(
            std::str::from_utf8(files.ssh_config())
                .unwrap()
                .ends_with("    IdentityAgent /run/proxenos/agent.sock\n")
        );
        assert_eq!(run_dir_token(&plan), expected(0));

        // The agent alone (no DnsAllowList): the run dir, no files — the
        // socket needs the tmpfs even when nothing routes off-box.
        let plan = backend
            .plan_create(
                id,
                &plan_spec(vec![agent_mount(true)], NetworkingMode::None, vec![]),
            )
            .unwrap();
        assert_eq!(run_dir_token(&plan), expected(0));
        assert!(plan.client_files.is_none());
    }

    /// Drive the actual create door, without an AVF entitlement or an image.
    /// A plan-only test cannot observe identity allocation before validation.
    #[tokio::test]
    async fn avf_create_refuses_a_guest_path_before_allocating_identity() {
        use proxenos_capabilities::{CapabilityBinding, CapabilityGrant, CheckContext};
        use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
        use std::collections::BTreeSet;

        let tmp = TempDir::new().unwrap();
        let (backend, pool) = test_env_with_pool(&tmp).await;
        let identity = SqliteIdentityStore::new(pool.clone(), backend.audit.clone());
        let user = identity
            .get_or_create_local_user(OsUserInfo {
                uid_or_sid: "1000".into(),
                username: "guest-path-test".into(),
                display_name: "Guest path test".into(),
            })
            .await
            .unwrap();
        let session = identity
            .open_session(
                &user,
                ClientInfo {
                    name: "guest-path-test".into(),
                    version: "0".into(),
                    host: "localhost".into(),
                },
            )
            .await
            .unwrap();
        let capabilities = CapabilityEngineImpl::new(pool.clone(), backend.audit.clone());
        let grant = CapabilityGrant::sandbox_lifecycle_all();
        let cap = capabilities
            .issue(
                grant.clone(),
                CapabilityBinding::Session(session.id),
                user.id,
                session.id,
                None,
                "test.guest_path".into(),
            )
            .await
            .unwrap();
        let files = || {
            std::fs::read_dir(tmp.path())
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect::<BTreeSet<_>>()
        };
        let initial_files = files();
        let initial_cid = backend.next_cid.load(Ordering::Relaxed);

        for guest in ["/x:/usr", "/a proxenos.seccomp=off", "/proc/sys"] {
            for mount in [
                Mount::Tmpfs {
                    guest: guest.into(),
                    size_bytes: 1 << 20,
                },
                Mount::Bind {
                    host: tmp.path().to_path_buf(),
                    guest: guest.into(),
                    readonly: true,
                },
                Mount::Bind {
                    host: tmp.path().to_path_buf(),
                    guest: guest.into(),
                    readonly: false,
                },
            ] {
                let pass = capabilities
                    .check(
                        cap.id,
                        &grant,
                        CheckContext {
                            calling_task: None,
                            calling_session: Some(session.id),
                            calling_sandbox: None,
                            operation_summary: "test.create".into(),
                        },
                    )
                    .await
                    .unwrap();
                // Capability checks may audit; create's refusal must not.
                let audit_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_entries")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
                let result = backend
                    .create(
                        pass,
                        plan_spec(vec![mount], NetworkingMode::None, vec![]),
                        user.id,
                        None,
                        session.id,
                        crate::EgressCapabilities::default(),
                    )
                    .await;
                let expected =
                    super::super::check_guest_mount_path(std::path::Path::new(guest)).unwrap_err();
                assert!(
                    matches!(result, Err(SandboxError::InvalidSpec(ref message))
                        if message == &expected),
                    "{guest:?}: {result:?}"
                );
                let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sandboxes")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
                let audit_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_entries")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
                assert_eq!(rows, 0);
                assert_eq!(audit_after, audit_before);
                assert_eq!(files(), initial_files);
                assert!(backend.active_vms.read().await.is_empty());
                assert!(backend.control.pending_nonces.read().await.is_empty());
                assert!(backend.control.pending_credentials.read().await.is_empty());
                assert!(backend.control.pending_client_files.read().await.is_empty());
                assert!(
                    backend
                        .control
                        .live_control_channels
                        .read()
                        .await
                        .is_empty()
                );
                assert_eq!(backend.attribution.lookup_vsock(initial_cid).await, None);
                assert_eq!(
                    backend.next_cid.load(Ordering::Relaxed),
                    initial_cid,
                    "{guest:?}: a refused path must not consume an identity"
                );
            }
        }
    }

    /// HIGH-1/HIGH-2 of the #459 `/tmp`-lens review at this backend's own
    /// door: `plan_create` (the create-time gates, before any AVF call)
    /// refuses a guest mount path that would split a Landlock list or forge
    /// a kernel-command-line token, for a Bind (either mode) and a tmpfs.
    /// Pre-fix the plan was built and its mount tokens carried the path raw.
    #[tokio::test]
    async fn avf_plan_refuses_a_guest_path_that_would_inject() {
        let tmp = TempDir::new().unwrap();
        let backend = test_env(&tmp).await;
        let id = SandboxId(Uuid::new_v4());
        let rows = [
            ("/x:/", "':'"),
            ("/x:/usr", "':'"),
            ("/dev", "reserved guest directory /dev"),
            ("/sys/fs/cgroup", "reserved guest directory /sys"),
            ("/a proxenos.seccomp=off /b", "whitespace"),
            ("/a\u{2028}b", "whitespace"),
            ("/a\0b", "control"),
        ];
        for (guest, rule) in rows {
            let mounts = [
                Mount::Tmpfs {
                    guest: PathBuf::from(guest),
                    size_bytes: 1 << 20,
                },
                Mount::Bind {
                    host: tmp.path().to_path_buf(),
                    guest: PathBuf::from(guest),
                    readonly: true,
                },
                Mount::Bind {
                    host: tmp.path().to_path_buf(),
                    guest: PathBuf::from(guest),
                    readonly: false,
                },
            ];
            for mount in mounts {
                let spec = plan_spec(vec![mount.clone()], NetworkingMode::None, vec![]);
                match backend.plan_create(id, &spec) {
                    Err(SandboxError::InvalidSpec(message)) if message.contains(rule) => {}
                    Err(other) => panic!("{guest:?} {mount:?}: wrong refusal {other:?}"),
                    Ok(plan) => panic!(
                        "{guest:?} {mount:?}: must be refused naming {rule}; the plan carried {:?}",
                        plan.mount_tokens
                    ),
                }
            }
        }
    }

    /// The per-VM listener's accept-side backpressure (gortyn/3.3, the
    /// Codex round's High, fixed in the vendored `arcbox-vz`): between the
    /// framework's accept callback and this backend's accept loop a listener
    /// holds at most the depth its consumer passed to `listener_channel` —
    /// the callback REFUSES the next one (the guest's connect fails) instead
    /// of queueing it without bound — and every queued entry OWNS its
    /// duplicated host descriptor, so a refused entry and every entry still
    /// queued when the listener drops are closed, never leaked as bare
    /// integers. Hermetic: the registry, the bounded channel and
    /// `admit_connection` (the callback's whole decision once it owns the
    /// dup()'d descriptor — above it the ObjC body is the dup and two port
    /// reads, exercised only by a live VM) are the production path minus the
    /// ObjC glue; each queued descriptor is one end of a socketpair whose
    /// other end the test reads — `WouldBlock` while the entry lives, EOF
    /// once it is closed. The depth is a small test-local number: the
    /// per-port production depths are pinned by
    /// `avf_listener_backlog_per_port_is_the_consumers_admission_depth`.
    #[tokio::test]
    async fn avf_listener_backlog_is_bounded_and_queued_descriptors_close() {
        use arcbox_vz::{
            IncomingConnection, admit_connection, listener_channel, register_listener,
            unregister_listener,
        };
        use std::io::{ErrorKind, Read as _};

        const DEPTH: usize = 4;
        let entry = |fd: std::os::fd::OwnedFd| IncomingConnection {
            fd,
            source_port: 1,
            destination_port: NativeMacOsVmBackend::AGENT_VSOCK_PORT,
        };
        let pair = || {
            let (peer, queued) = UnixStream::pair().unwrap();
            peer.set_nonblocking(true).unwrap();
            (peer, std::os::fd::OwnedFd::from(queued))
        };
        let state = |peer: &mut UnixStream| match peer.read(&mut [0u8; 1]) {
            Ok(0) => "closed",
            Err(e) if e.kind() == ErrorKind::WouldBlock => "open",
            other => panic!("unexpected peer state: {other:?}"),
        };

        let (tx, rx) = listener_channel(DEPTH);
        let handle = register_listener(tx);

        // Fill the backlog: every entry admitted, every descriptor still open.
        let mut peers = Vec::new();
        for i in 0..DEPTH {
            let (peer, queued) = pair();
            assert!(
                admit_connection(handle, entry(queued)),
                "entry {i} admitted"
            );
            peers.push(peer);
        }
        for (i, peer) in peers.iter_mut().enumerate() {
            assert_eq!(state(peer), "open", "queued entry {i}");
        }

        // One past the depth: refused, and its descriptor closed at once.
        let (mut refused, queued) = pair();
        assert!(
            !admit_connection(handle, entry(queued)),
            "the callback must refuse beyond the listener's depth"
        );
        assert_eq!(
            state(&mut refused),
            "closed",
            "a refused entry's descriptor"
        );

        // The listener goes away with entries still queued: each is closed.
        drop(rx);
        unregister_listener(handle);
        for (i, peer) in peers.iter_mut().enumerate() {
            assert_eq!(
                state(peer),
                "closed",
                "queued entry {i} after the listener dropped"
            );
        }

        // After unregistering, a send is refused and closed the same way.
        let (mut late, queued) = pair();
        assert!(!admit_connection(handle, entry(queued)));
        assert_eq!(state(&mut late), "closed");
    }

    /// The AVF transport's per-port accept backlog is chosen from each
    /// consumer's own admission constant (gortyn/3.3 re-review) — a finite
    /// pending-callback bound per port, not an admission or descriptor-budget
    /// guarantee (the queues admit independently). Both halves pinned — the linkage (the
    /// table reads the consumer's constant) and the reviewed number (a
    /// consumer's depth that moves must move this row, its doc and the
    /// review record with it).
    #[test]
    fn avf_listener_backlog_per_port_is_the_consumers_admission_depth() {
        let backlog = NativeMacOsVmBackend::listener_backlog;
        for (port, depth, expected) in [
            (
                NativeMacOsVmBackend::CONTROL_VSOCK_PORT,
                NativeMacOsVmBackend::CONTROL_LISTENER_BACKLOG,
                1,
            ),
            (
                NativeMacOsVmBackend::EGRESS_VSOCK_PORT,
                crate::egress::MAX_INFLIGHT_EGRESS,
                256,
            ),
            (
                NativeMacOsVmBackend::INFERENCE_VSOCK_PORT,
                crate::inference::INFERENCE_QUEUE_DEPTH,
                16,
            ),
            (
                NativeMacOsVmBackend::AGENT_VSOCK_PORT,
                crate::agent::AGENT_QUEUE_DEPTH,
                32,
            ),
        ] {
            assert_eq!(backlog(port), depth, "port {port}: the consumer's depth");
            assert_eq!(backlog(port), expected, "port {port}: the reviewed number");
            assert!(
                backlog(port) >= 1,
                "port {port}: tokio refuses a zero depth"
            );
        }
    }

    /// A full-backlog refusal is diagnosed OUTSIDE the listener registry's
    /// lock, and loudly once (gortyn/3.3 re-review): the framework runs the
    /// accept callback per guest connect, per VM, on its own queue, and
    /// proxd's log sink is synchronous — a WARN written under the global
    /// registry lock would let one VM's blocked sink stall every other VM's
    /// callbacks, registrations and teardowns; a WARN per refused connect
    /// would let a flooding guest flood the host's log. Observed from inside
    /// the event: a layer records each refusal's level and whether the
    /// registry lock was held at that moment.
    #[tokio::test]
    async fn avf_listener_refusal_is_logged_once_and_outside_the_registry_lock() {
        use arcbox_vz::{
            IncomingConnection, admit_connection, listener_channel, listener_registry_is_locked,
            register_listener, unregister_listener,
        };
        use std::sync::Mutex;
        use tracing_subscriber::layer::{Context as LayerContext, SubscriberExt as _};

        struct Refusals(Arc<Mutex<Vec<(tracing::Level, bool)>>>);
        impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Refusals {
            fn on_event(&self, event: &tracing::Event<'_>, _ctx: LayerContext<'_, S>) {
                if event.metadata().target().starts_with("arcbox_vz") {
                    self.0
                        .lock()
                        .unwrap()
                        .push((*event.metadata().level(), listener_registry_is_locked()));
                }
            }
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(Refusals(Arc::clone(&seen)));

        let entry = || {
            let (_peer, queued) = UnixStream::pair().unwrap();
            IncomingConnection {
                fd: std::os::fd::OwnedFd::from(queued),
                source_port: 1,
                destination_port: NativeMacOsVmBackend::AGENT_VSOCK_PORT,
            }
        };
        let (tx, _rx) = listener_channel(1);
        let handle = register_listener(tx);
        tracing::subscriber::with_default(subscriber, || {
            assert!(admit_connection(handle, entry()), "the one entry admitted");
            assert!(!admit_connection(handle, entry()), "the second refused");
            assert!(!admit_connection(handle, entry()), "the third refused");
        });
        unregister_listener(handle);

        let seen = seen.lock().unwrap();
        let levels: Vec<_> = seen.iter().map(|(level, _)| *level).collect();
        assert_eq!(
            levels,
            [tracing::Level::WARN, tracing::Level::DEBUG],
            "the first refusal WARNs, the next logs at debug: {seen:?}"
        );
        assert!(
            seen.iter().all(|(_, locked)| !locked),
            "a refusal's diagnostic ran under the registry lock: {seen:?}"
        );
    }

    /// The control-port handshake future OWNS its accepted connection from
    /// construction (gortyn/3.3 re-review): the accept loop spawns it with
    /// no await in between, so a future dropped before its first poll — the
    /// loop aborted by the supervisor with a spawn in flight, the runtime
    /// shutting down — closes the guest's descriptor exactly once through
    /// the connection's Drop. The old loop moved a bare `into_raw_fd()`
    /// integer across an await and into the task; a cancellation there
    /// dropped an `i32` and leaked the duplicated descriptor. Observed from
    /// the guest's side of a socketpair: EOF once the unpolled future is
    /// dropped (`WouldBlock` would be the leak).
    #[tokio::test]
    async fn avf_control_handshake_future_owns_its_connection_until_polled() {
        use arcbox_vz::{IncomingConnection, VirtioSocketConnection};
        use std::io::{ErrorKind, Read as _};

        let tmp = TempDir::new().unwrap();
        let backend = test_env(&tmp).await;
        let (mut guest, accepted) = UnixStream::pair().unwrap();
        guest.set_nonblocking(true).unwrap();
        // The transport's handoff shape: the queued entry becomes the
        // accepted connection the loop receives from `accept()`.
        let conn = VirtioSocketConnection::from(IncomingConnection {
            fd: std::os::fd::OwnedFd::from(accepted),
            source_port: 1,
            destination_port: NativeMacOsVmBackend::CONTROL_VSOCK_PORT,
        });

        let future = control_handshake(backend, SandboxId(Uuid::new_v4()), 7, conn);
        assert!(
            matches!(guest.read(&mut [0u8; 1]), Err(e) if e.kind() == ErrorKind::WouldBlock),
            "the unpolled future holds the connection open"
        );
        drop(future);
        assert!(
            matches!(guest.read(&mut [0u8; 1]), Ok(0)),
            "dropping the unpolled future must close the accepted descriptor"
        );
    }

    // ---- future/0118: the AVF supervisor's enforced stop ----------------
    //
    // AVF builds no VM in an unsigned test binary, so these drive the
    // PRODUCTION supervisor loop (`vm_supervisor_task::spawn_with`) over a
    // scripted VM state and a scripted stop: each stop the supervisor makes
    // is handed to the test, which answers it. A stop request is the
    // witness that an attempt ran, and the supervisor waits on the answer,
    // so the test inspects the sandbox at a known point of each attempt.
    // There is no `ActiveVm` (it needs a real VM): the `active_vms` map
    // stays empty, and retention is observed through the row, the audit,
    // the attribution, the pending maps and a real egress policy.

    use super::super::vm_supervisor_task::{self as avf_supervisor, StopFailure};
    use arcbox_vz::VirtualMachineState;

    type StopAnswer = tokio::sync::oneshot::Sender<Result<(), StopFailure>>;

    fn not_sent() -> StopFailure {
        StopFailure {
            sent: false,
            message: "avf stop: invalid state (scripted)".into(),
        }
    }

    fn sent() -> StopFailure {
        StopFailure {
            sent: true,
            message: "avf stop: timed out (scripted)".into(),
        }
    }

    fn avf_retry_fast(_failed_attempts: u32) -> StdDuration {
        StdDuration::from_millis(50)
    }
    fn avf_retry_slow(_failed_attempts: u32) -> StdDuration {
        StdDuration::from_secs(3)
    }

    struct AvfWallClockRig {
        backend: Arc<NativeMacOsVmBackend>,
        egress: Arc<EgressProxy>,
        /// Owns the state dir for the rig's life.
        _tmp: TempDir,
        user: UserId,
        sandbox_id: SandboxId,
        cid: u32,
        gate: Arc<ExitGate>,
        state: Arc<std::sync::Mutex<VirtualMachineState>>,
        /// How many times the supervisor read the VM's state.
        state_reads: Arc<std::sync::atomic::AtomicUsize>,
        stops: tokio::sync::mpsc::UnboundedReceiver<StopAnswer>,
        stops_tx: tokio::sync::mpsc::UnboundedSender<StopAnswer>,
    }

    impl AvfWallClockRig {
        async fn new(initial: VirtualMachineState) -> Self {
            use proxenos_capabilities::{
                AllowedDestination, CapabilityBinding, CapabilityGrant, DnsHostPattern,
                NetworkPolicy, Protocol,
            };
            use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};

            let tmp = TempDir::new().unwrap();
            let store = Store::open(tmp.path()).await.unwrap();
            let pool = store.pool().clone();
            let audit: Arc<dyn AuditLog> =
                Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
            let capabilities: Arc<dyn CapabilityEngine> =
                Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
            let broker = Arc::new(BrokerImpl::new(
                pool.clone(),
                Box::new(MemoryBackend::new()),
                capabilities.clone(),
                audit.clone(),
            ));
            let sandbox_store = Arc::new(SandboxStore::new(pool.clone()));
            let attribution = Arc::new(Attribution::new());
            let egress = Arc::new(EgressProxy::new(
                capabilities.clone(),
                audit.clone(),
                attribution.clone(),
                sandbox_store.clone(),
            ));
            let backend = Arc::new(NativeMacOsVmBackend::new(NativeMacOsVmBackendDeps {
                state_dir: tmp.path().to_path_buf(),
                store: sandbox_store,
                audit: audit.clone(),
                attribution,
                broker,
                guest_kernel: tmp.path().join("vmlinuz"),
                guest_initrd: tmp.path().join("initrd.img"),
                guest_rootdisk: tmp.path().join("rootdisk.raw"),
                egress: Some(egress.clone()),
                inference: None,
                agent: None,
                operator_known_hosts: Vec::new(),
                seat_pins: None,
            }));

            let identity = SqliteIdentityStore::new(pool.clone(), audit);
            let user = identity
                .get_or_create_local_user(OsUserInfo {
                    uid_or_sid: "1000".into(),
                    username: "avf-wall-clock-test".into(),
                    display_name: "AVF wall-clock test".into(),
                })
                .await
                .unwrap();
            let session = identity
                .open_session(
                    &user,
                    ClientInfo {
                        name: "avf-wall-clock-test".into(),
                        version: "0".into(),
                        host: "localhost".into(),
                    },
                )
                .await
                .unwrap();
            let cap = capabilities
                .issue(
                    CapabilityGrant::sandbox_lifecycle_all(),
                    CapabilityBinding::Session(session.id),
                    user.id,
                    session.id,
                    None,
                    "test.avf_wall_clock".into(),
                )
                .await
                .unwrap();
            let sandbox_id = SandboxId(Uuid::new_v4());
            let now = OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap();
            sqlx::query(
                "INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    effective_cpu_millicores, created_at, label) \
                 VALUES (?, 'native_macos_vm', 'avf-wall-clock-test', ?, ?, ?, ?, ?, 1000, ?, \
                    'avf-wall-clock-test')",
            )
            .bind(sandbox_id.0.to_string())
            .bind(user.id.0.to_string())
            .bind(session.id.0.to_string())
            .bind(cap.id.0.to_string())
            .bind(Vec::<u8>::new())
            .bind(Vec::<u8>::new())
            .bind(&now)
            .execute(&pool)
            .await
            .unwrap();

            let cid = 77;
            backend.attribution.register_vsock(cid, sandbox_id).await;
            backend
                .control
                .pending_nonces
                .write()
                .await
                .insert(sandbox_id, [7; 32]);
            let policy = NetworkPolicy::new(
                vec![
                    AllowedDestination::new(
                        DnsHostPattern::parse("127.0.0.1").unwrap(),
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
            egress
                .register_sandbox_policy(
                    sandbox_id,
                    policy,
                    crate::EgressCapabilities {
                        network_policy: Some(cap.id),
                        ssh_dial: None,
                    },
                    user.id,
                    session.id,
                    None,
                )
                .await;

            let (stops_tx, stops) = tokio::sync::mpsc::unbounded_channel();
            Self {
                backend,
                egress,
                _tmp: tmp,
                user: user.id,
                sandbox_id,
                cid,
                gate: Arc::new(ExitGate::default()),
                state: Arc::new(std::sync::Mutex::new(initial)),
                state_reads: Arc::default(),
                stops,
                stops_tx,
            }
        }

        fn set_state(&self, state: VirtualMachineState) {
            *self.state.lock().unwrap() = state;
        }

        /// Spawn the PRODUCTION supervisor loop over the scripted VM.
        fn spawn_supervisor(
            &self,
            wall_time: StdDuration,
            backoff: fn(u32) -> StdDuration,
        ) -> tokio::task::JoinHandle<()> {
            let state = Arc::clone(&self.state);
            self.spawn_supervisor_over(wall_time, backoff, move || *state.lock().unwrap())
        }

        /// [`Self::spawn_supervisor`] over a caller's state source (counted
        /// in `state_reads` all the same).
        fn spawn_supervisor_over(
            &self,
            wall_time: StdDuration,
            backoff: fn(u32) -> StdDuration,
            state: impl Fn() -> VirtualMachineState + Send + Sync + 'static,
        ) -> tokio::task::JoinHandle<()> {
            let reads = Arc::clone(&self.state_reads);
            let stops = self.stops_tx.clone();
            avf_supervisor::spawn_with(
                avf_supervisor::Context {
                    sandbox_id: self.sandbox_id,
                    wall_time,
                    gate: Arc::clone(&self.gate),
                    store: self.backend.store.clone(),
                    audit: self.backend.audit.clone(),
                    attribution: self.backend.attribution.clone(),
                    actor_user: self.user,
                    cid: self.cid,
                    live_control_channels: self.backend.control.live_control_channels.clone(),
                    pending_nonces: self.backend.control.pending_nonces.clone(),
                    pending_credentials: self.backend.control.pending_credentials.clone(),
                    pending_client_files: self.backend.control.pending_client_files.clone(),
                    pending_notices: self.backend.control.pending_notices.clone(),
                    egress: Some(self.egress.clone()),
                    active_vms: self.backend.active_vms.clone(),
                },
                move || {
                    reads.fetch_add(1, Ordering::SeqCst);
                    state()
                },
                move || {
                    let (answer, reply) = tokio::sync::oneshot::channel();
                    let sent_to_test = stops.send(answer).is_ok();
                    async move {
                        assert!(sent_to_test, "the test stopped listening");
                        reply.await.expect("the test answers every stop")
                    }
                },
                backoff,
            )
        }

        /// The next stop the supervisor makes. Panics with `what` when none
        /// comes: under the pre-0118 code the supervisor never retries.
        async fn next_stop(&mut self, what: &str) -> StopAnswer {
            tokio::time::timeout(StdDuration::from_secs(20), self.stops.recv())
                .await
                .unwrap_or_else(|_| panic!("no stop attempt: {what}"))
                .expect("the supervisor's stop sender lives in the task")
        }

        /// Answer the next stop `Ok` the way AVF does: `Stopped` was polled.
        async fn confirm_next_stop(&mut self, what: &str) {
            let answer = self.next_stop(what).await;
            self.set_state(VirtualMachineState::Stopped);
            let _ = answer.send(Ok(()));
        }

        async fn assert_no_stop(&mut self, within: StdDuration) {
            assert!(
                tokio::time::timeout(within, self.stops.recv())
                    .await
                    .is_err(),
                "no further stop was expected"
            );
        }

        async fn events(&self, kind: &str) -> usize {
            self.backend
                .audit
                .query(proxenos_audit::AuditQuery {
                    since_sequence: None,
                    limit: None,
                    event_kind: Some(kind.into()),
                    actor_user: None,
                    actor_session: None,
                    actor_task: None,
                    actor_sandbox: None,
                })
                .await
                .unwrap()
                .len()
        }

        async fn row(&self) -> crate::SandboxRecord {
            self.backend
                .store
                .get_sandbox(self.sandbox_id)
                .await
                .unwrap()
                .unwrap()
        }

        /// Everything an unconfirmed stop must leave in place.
        async fn assert_retained(&self, when: &str) {
            assert!(
                self.row().await.sandbox.terminated_at.is_none(),
                "{when}: the row must stay ACTIVE"
            );
            assert_eq!(
                self.backend.attribution.lookup_vsock(self.cid).await,
                Some(self.sandbox_id),
                "{when}: attribution stays for a possibly-live VM"
            );
            assert!(
                self.backend
                    .control
                    .pending_nonces
                    .read()
                    .await
                    .contains_key(&self.sandbox_id),
                "{when}: the pending maps stay"
            );
            assert!(
                self.egress.is_registered(self.sandbox_id).await,
                "{when}: the egress policy stays"
            );
            assert!(!self.gate.destroy_owns_cleanup.load(Ordering::Acquire));
            assert_eq!(
                self.events("sandbox.unexpected_termination").await,
                0,
                "{when}"
            );
        }

        async fn wait_for_close(&self) -> crate::SandboxRecord {
            for _ in 0..2000 {
                let row = self.row().await;
                if row.sandbox.terminated_at.is_some() {
                    return row;
                }
                tokio::time::sleep(StdDuration::from_millis(5)).await;
            }
            panic!("the row never closed");
        }

        /// The close the supervisor owns: `reason`, everything released, one
        /// terminal audit.
        async fn assert_closed(&self, reason: TerminationReason) {
            assert_eq!(self.row().await.sandbox.termination_reason, Some(reason));
            assert_eq!(self.backend.attribution.lookup_vsock(self.cid).await, None);
            assert!(
                !self
                    .backend
                    .control
                    .pending_nonces
                    .read()
                    .await
                    .contains_key(&self.sandbox_id)
            );
            assert!(!self.egress.is_registered(self.sandbox_id).await);
            assert_eq!(self.events("sandbox.unexpected_termination").await, 1);
        }
    }

    async fn join_supervisor(supervisor: tokio::task::JoinHandle<()>) {
        tokio::time::timeout(StdDuration::from_secs(10), supervisor)
            .await
            .expect("the supervisor ends at its close")
            .unwrap();
    }

    /// future/0118, macOS (T7a's rule, as the operator ruled on 2026-10-21):
    /// a wall-clock stop AVF did not confirm — refused before dispatch, or
    /// dispatched and not seen `Stopped` in time — records nothing and
    /// releases nothing; the supervisor retries, and a confirmed retry
    /// closes the row once as `WallClockExceeded`.
    ///
    /// Pre-0118 the first failure closed the row and stripped the state, and
    /// no retry came.
    #[tokio::test]
    async fn an_unconfirmed_avf_wall_clock_stop_keeps_the_sandbox_active() {
        for failure in [not_sent, sent] {
            let mut rig = AvfWallClockRig::new(VirtualMachineState::Running).await;
            let supervisor = rig.spawn_supervisor(StdDuration::from_millis(20), avf_retry_fast);

            let first = rig.next_stop("the wall clock's first attempt").await;
            let failure = failure();
            let what = format!("after a failed stop (sent: {})", failure.sent);
            first.send(Err(failure)).unwrap();
            let retry = rig
                .next_stop("the supervisor must retry an unconfirmed stop")
                .await;
            rig.assert_retained(&what).await;

            rig.set_state(VirtualMachineState::Stopped);
            retry.send(Ok(())).unwrap();
            rig.wait_for_close().await;
            join_supervisor(supervisor).await;
            rig.assert_closed(TerminationReason::WallClockExceeded)
                .await;
            rig.assert_no_stop(StdDuration::from_millis(200)).await;
        }
    }

    /// future/0118: repeated enforcement closes the row exactly once — still
    /// ACTIVE while attempt N awaits its answer after N-1 failures.
    #[tokio::test]
    async fn repeated_avf_wall_clock_attempts_close_the_row_once() {
        let mut rig = AvfWallClockRig::new(VirtualMachineState::Running).await;
        let supervisor = rig.spawn_supervisor(StdDuration::from_millis(20), avf_retry_fast);
        for attempt in 1..=3 {
            let answer = rig.next_stop(&format!("attempt {attempt}")).await;
            rig.assert_retained(&format!("attempt {attempt} awaiting its answer"))
                .await;
            answer.send(Err(sent())).unwrap();
        }
        rig.confirm_next_stop("attempt 4").await;
        rig.wait_for_close().await;
        join_supervisor(supervisor).await;
        rig.assert_closed(TerminationReason::WallClockExceeded)
            .await;
        rig.assert_no_stop(StdDuration::from_millis(200)).await;
    }

    /// One row of the observation table: what it shows, the VM's state at
    /// the wall clock, the two attempts' failures, the state the poll then
    /// sees, and the reason it must record.
    type ObservationCase = (
        &'static str,
        VirtualMachineState,
        [fn() -> StopFailure; 2],
        VirtualMachineState,
        TerminationReason,
    );

    /// future/0118, the reason a later OBSERVATION records (ruled 2026-10-21:
    /// Linux's "sent" rule plus one precedence — `Error` state > the Paused
    /// reason > `WallClockExceeded` if any attempt was sent > `Graceful`). The
    /// VM stops on its own while an unconfirmed attempt awaits its answer;
    /// that attempt fails too, and the poll's `Stopped` (or `Error`) closes
    /// the row with no further stop.
    #[tokio::test]
    async fn a_polled_stop_after_an_unconfirmed_attempt_records_the_attempts_reason() {
        let cases: [ObservationCase; 5] = [
            (
                "nothing was ever sent",
                VirtualMachineState::Running,
                [not_sent, not_sent],
                VirtualMachineState::Stopped,
                TerminationReason::Graceful,
            ),
            (
                "the first attempt was sent (sticky)",
                VirtualMachineState::Running,
                [sent, not_sent],
                VirtualMachineState::Stopped,
                TerminationReason::WallClockExceeded,
            ),
            (
                "a Paused VM started the stop",
                VirtualMachineState::Paused,
                [sent, sent],
                VirtualMachineState::Stopped,
                TerminationReason::BackendError("vm entered paused state unexpectedly".into()),
            ),
            (
                "the VM errored after a sent stop",
                VirtualMachineState::Running,
                [sent, sent],
                VirtualMachineState::Error,
                TerminationReason::BackendError("avf error state".into()),
            ),
            (
                "a Paused VM errored",
                VirtualMachineState::Paused,
                [sent, sent],
                VirtualMachineState::Error,
                TerminationReason::BackendError("avf error state".into()),
            ),
        ];
        for (what, initial, failures, observed, want) in cases {
            let mut rig = AvfWallClockRig::new(initial).await;
            let supervisor = rig.spawn_supervisor(StdDuration::from_millis(20), avf_retry_fast);

            let first = rig.next_stop(&format!("{what}: the first attempt")).await;
            first.send(Err(failures[0]())).unwrap();
            let second = rig.next_stop(&format!("{what}: the retry")).await;
            rig.assert_retained(what).await;
            rig.set_state(observed);
            second.send(Err(failures[1]())).unwrap();

            rig.wait_for_close().await;
            join_supervisor(supervisor).await;
            rig.assert_closed(want).await;
            rig.assert_no_stop(StdDuration::from_millis(200)).await;
        }
    }

    /// future/0118, one terminal writer: a `destroy()` claim between two
    /// attempts (stored under the gate, exactly as `destroy()` stores it after
    /// its observed stop) makes the supervisor's next attempt a silent loser
    /// — no stop, no row write, no audit. `destroy()` itself needs a real VM;
    /// its side of the protocol is unchanged and pinned by the live leg.
    ///
    /// Pre-0118 the failed attempt had already closed the row.
    #[tokio::test]
    async fn a_destroy_claim_between_avf_attempts_owns_the_row() {
        let mut rig = AvfWallClockRig::new(VirtualMachineState::Running).await;
        let supervisor = rig.spawn_supervisor(StdDuration::from_millis(20), avf_retry_slow);
        let first = rig.next_stop("the wall clock's first attempt").await;
        first.send(Err(sent())).unwrap();
        {
            // The gate is free only once the failed attempt released it.
            let _claim = rig.gate.cleanup_in_progress.lock().await;
            rig.assert_retained("before destroy's claim").await;
            rig.gate.destroy_owns_cleanup.store(true, Ordering::Release);
        }
        join_supervisor(supervisor).await;
        rig.assert_no_stop(StdDuration::from_millis(200)).await;
        assert!(
            rig.row().await.sandbox.terminated_at.is_none(),
            "the supervisor wrote no row: destroy owns it"
        );
        assert_eq!(rig.events("sandbox.unexpected_termination").await, 0);
    }

    /// future/0118: a VM that paused since the last poll, as the wall clock
    /// fires, is stopped for the pause: the re-read under the gate sees
    /// `Paused`, and the precedence puts the Paused reason above
    /// `WallClockExceeded`. The state source turns `Paused` on its third read:
    /// the poll reads at ~0 and ~100 ms and sleeps to ~200 ms, so the 150 ms
    /// deadline wins and the third read is the one under the gate. The clock
    /// is real: a runtime stalled past ~200 ms lets the poll see the pause
    /// first, which records the same reason, so the test passes on that path
    /// without reaching the read under the gate. Asserting the read count
    /// instead would turn that stall into a red gate (review delta, 2026-10-21).
    #[tokio::test]
    async fn a_vm_paused_at_the_wall_clock_records_the_paused_reason() {
        let mut rig = AvfWallClockRig::new(VirtualMachineState::Running).await;
        let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let supervisor =
            rig.spawn_supervisor_over(StdDuration::from_millis(150), avf_retry_slow, move || {
                if reads.fetch_add(1, Ordering::SeqCst) + 1 >= 3 {
                    VirtualMachineState::Paused
                } else {
                    VirtualMachineState::Running
                }
            });
        let stop = rig.next_stop("the stop at the wall clock").await;
        stop.send(Ok(())).unwrap();
        rig.wait_for_close().await;
        join_supervisor(supervisor).await;
        rig.assert_closed(TerminationReason::BackendError(
            "vm entered paused state unexpectedly".into(),
        ))
        .await;
    }

    /// future/0118: a Paused VM's failed stop is retried on the backoff, not
    /// by the poll — while enforcing, `Paused` is not terminal, so the poll
    /// keeps its 100 ms pace instead of returning at once on every pass — and
    /// the confirmed stop records the Paused reason.
    #[tokio::test]
    async fn a_paused_vm_retries_without_a_tight_loop_and_keeps_its_reason() {
        let mut rig = AvfWallClockRig::new(VirtualMachineState::Paused).await;
        let supervisor = rig.spawn_supervisor(StdDuration::from_secs(600), avf_retry_slow);
        let first = rig.next_stop("the Paused VM's stop").await;
        first.send(Err(sent())).unwrap();

        let reads_before = rig.state_reads.load(Ordering::SeqCst);
        // The retry is the 3 s backoff's: a poll that returned on `Paused`
        // would start the next stop at once (with a real AVF stop that fails
        // fast, a tight loop of stops).
        rig.assert_no_stop(StdDuration::from_millis(1000)).await;
        let reads = rig.state_reads.load(Ordering::SeqCst) - reads_before;
        assert!(
            reads <= 30,
            "the poll must keep its 100 ms pace on a Paused VM it is stopping: {reads} reads in 1 s"
        );
        rig.assert_retained("after the Paused VM's failed stop")
            .await;

        rig.confirm_next_stop("the Paused VM's retry").await;
        rig.wait_for_close().await;
        join_supervisor(supervisor).await;
        rig.assert_closed(TerminationReason::BackendError(
            "vm entered paused state unexpectedly".into(),
        ))
        .await;
    }

    /// future/0155's fault: refuses exactly the `sandbox.created` append and
    /// delegates everything else (the integration suite's `RefusesCreated`).
    struct RefusesCreated(Arc<dyn AuditLog>);

    #[async_trait::async_trait]
    impl AuditLog for RefusesCreated {
        async fn append(
            &self,
            event: proxenos_audit::AuditEvent,
        ) -> Result<proxenos_audit::AuditEntry, proxenos_audit::AuditError> {
            if event.kind == "sandbox.created" {
                return Err(proxenos_audit::AuditError::ChainBroken(0));
            }
            self.0.append(event).await
        }

        async fn query(
            &self,
            filter: proxenos_audit::AuditQuery,
        ) -> Result<Vec<proxenos_audit::AuditEntry>, proxenos_audit::AuditError> {
            self.0.query(filter).await
        }

        async fn verify_chain(
            &self,
            fast: bool,
        ) -> Result<proxenos_audit::ChainVerification, proxenos_audit::AuditError> {
            self.0.verify_chain(fast).await
        }
    }

    /// A live AVF rig for the future/0155 pins: the real guest image, an egress
    /// proxy, and a session holding the lifecycle pass and a `NetworkPolicy`
    /// grant for [`dns_allow_list`]. `refuse_created` puts [`RefusesCreated`]
    /// under the backend only. `None` = skipped (said on stderr), only when
    /// `PROXENOS_LIVE_AVF_TESTS` is unset: once it is set, a pin that cannot
    /// run (an empty embedded image, an unsigned binary) fails instead, so a
    /// splice control can never read a skip as a pass.
    struct LiveRig {
        _tmp: TempDir,
        backend: Arc<NativeMacOsVmBackend>,
        egress: Arc<EgressProxy>,
        audit: Arc<dyn AuditLog>,
        store: Arc<SandboxStore>,
        user: UserId,
        session: SessionId,
        pass: CapabilityCheckPass,
        network_policy: CapabilityId,
    }

    async fn live_rig(test: &str, refuse_created: bool) -> Option<LiveRig> {
        use proxenos_capabilities::{CapabilityBinding, CapabilityGrant, CheckContext};
        use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};

        if std::env::var_os("PROXENOS_LIVE_AVF_TESTS").is_none() {
            eprintln!(
                "skipping {test}: opt-in, set PROXENOS_LIVE_AVF_TESTS=1 (boots a real AVF VM)"
            );
            return None;
        }
        let tmp = TempDir::new().unwrap();
        let unpack = crate::macos_guest_image::unpack_if_needed(tmp.path()).unwrap();
        assert!(
            !matches!(unpack, crate::UnpackOutcome::NotApplicable),
            "{test}: PROXENOS_LIVE_AVF_TESTS is set but the embedded macOS guest image is empty"
        );
        let paths = crate::macos_guest_image::guest_image_paths(tmp.path());
        let store = Store::open(tmp.path()).await.unwrap();
        let pool = store.pool().clone();
        let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
        let capabilities: Arc<dyn CapabilityEngine> =
            Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
        let identity = SqliteIdentityStore::new(pool.clone(), audit.clone());
        let broker = Arc::new(BrokerImpl::new(
            pool.clone(),
            Box::new(MemoryBackend::new()),
            capabilities.clone(),
            audit.clone(),
        ));
        let sandbox_store = Arc::new(SandboxStore::new(pool));
        let attribution = Arc::new(Attribution::new());
        let egress = Arc::new(EgressProxy::new(
            capabilities.clone(),
            audit.clone(),
            attribution.clone(),
            sandbox_store.clone(),
        ));
        let backend_audit: Arc<dyn AuditLog> = if refuse_created {
            Arc::new(RefusesCreated(audit.clone()))
        } else {
            audit.clone()
        };
        let backend = Arc::new(NativeMacOsVmBackend::new(NativeMacOsVmBackendDeps {
            state_dir: tmp.path().to_path_buf(),
            store: sandbox_store.clone(),
            audit: backend_audit,
            attribution,
            broker,
            guest_kernel: paths.kernel,
            guest_initrd: paths.initrd,
            guest_rootdisk: paths.rootdisk,
            egress: Some(egress.clone()),
            inference: None,
            agent: None,
            operator_known_hosts: Vec::new(),
            seat_pins: None,
        }));

        let user = identity
            .get_or_create_local_user(OsUserInfo {
                uid_or_sid: rustix::process::getuid().as_raw().to_string(),
                username: "test-user".into(),
                display_name: "Test User".into(),
            })
            .await
            .unwrap();
        let session = identity
            .open_session(
                &user,
                ClientInfo {
                    name: "native-macos-vm-0155".into(),
                    version: "0".into(),
                    host: "localhost".into(),
                },
            )
            .await
            .unwrap();
        let expires = Some(OffsetDateTime::now_utc() + time::Duration::hours(1));
        let lifecycle = capabilities
            .issue(
                CapabilityGrant::sandbox_lifecycle_all(),
                CapabilityBinding::Session(session.id),
                user.id,
                session.id,
                expires,
                "test.sandbox_lifecycle".into(),
            )
            .await
            .unwrap();
        let pass = capabilities
            .check(
                lifecycle.id,
                &CapabilityGrant::sandbox_lifecycle_all(),
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session.id),
                    calling_sandbox: None,
                    operation_summary: "test.create".into(),
                },
            )
            .await
            .unwrap();
        let NetworkingMode::DnsAllowList(policy) = dns_allow_list() else {
            unreachable!()
        };
        let network_policy = capabilities
            .issue(
                CapabilityGrant::NetworkPolicy(policy),
                CapabilityBinding::Session(session.id),
                user.id,
                session.id,
                expires,
                "test.network_policy".into(),
            )
            .await
            .unwrap()
            .id;
        Some(LiveRig {
            _tmp: tmp,
            backend,
            egress,
            audit,
            store: sandbox_store,
            user: user.id,
            session: session.id,
            pass,
            network_policy,
        })
    }

    impl LiveRig {
        async fn create(&self) -> Result<Sandbox, SandboxError> {
            self.backend
                .create(
                    self.pass.clone(),
                    plan_spec(Vec::new(), dns_allow_list(), Vec::new()),
                    self.user,
                    None,
                    self.session,
                    crate::EgressCapabilities {
                        network_policy: Some(self.network_policy),
                        ssh_dial: None,
                    },
                )
                .await
        }

        /// The one row this rig created (the create may have failed).
        async fn only_row(&self) -> SandboxRecord {
            let rows = self.store.list_sandboxes(self.user, true).await.unwrap();
            let [row] = rows.as_slice() else {
                panic!("expected one sandbox row, got {}", rows.len());
            };
            row.clone()
        }

        async fn terminal_events(&self) -> Vec<String> {
            self.audit
                .query(proxenos_audit::AuditQuery::default())
                .await
                .unwrap()
                .into_iter()
                .map(|e| e.event_kind)
                .filter(|k| {
                    matches!(
                        k.as_str(),
                        "sandbox.destroyed" | "sandbox.unexpected_termination"
                    )
                })
                .collect()
        }

        /// Seed all four pending maps for `id`, as a create that has not yet
        /// seen its hello holds them.
        async fn seed_pending(&self, id: SandboxId) {
            let control = &self.backend.control;
            control.pending_nonces.write().await.insert(id, [7u8; 32]);
            control.pending_credentials.write().await.insert(
                id,
                PendingCredentials {
                    owning_task: None,
                    entries: vec![],
                },
            );
            control.pending_client_files.write().await.insert(
                id,
                PendingClientFiles::bounded(crate::ssh_plumbing::Plumbing {
                    ssh_config: "Host *\n".into(),
                    known_hosts: "github.com ssh-ed25519 AAAA\n".into(),
                    ordinary: 1,
                    pins: 0,
                    skipped: vec![],
                })
                .unwrap(),
            );
            control
                .pending_notices
                .write()
                .await
                .insert(id, tokio::sync::watch::channel(None).1);
        }

        /// Which of the four pending maps still hold `id`.
        async fn pending(&self, id: SandboxId) -> [bool; 4] {
            let snap = self.backend.teardown_snapshot(id).await;
            [
                snap.pending_nonce,
                snap.pending_credentials,
                snap.pending_client_files,
                snap.pending_notices,
            ]
        }
    }

    /// A live pin run on a binary without the virtualization entitlement
    /// fails rather than skips (see [`live_rig`]).
    fn assert_signed(test: &str, result: &Result<Sandbox, SandboxError>) {
        assert!(
            !matches!(
                result,
                Err(SandboxError::Backend(msg)) if msg.contains("com.apple.security.virtualization")
            ),
            "{test}: PROXENOS_LIVE_AVF_TESTS is set but the test binary lacks the \
             virtualization entitlement (sign it: scripts/codesign-proxd-macos.sh)"
        );
    }

    /// future/0155, live: a create whose `sandbox.created` append fails after
    /// the VM runs, its row and entry exist, its supervisor is spawned and
    /// its egress policy is registered tears it down. The caller gets the
    /// bare audit error; the row closes `Killed { 9 }` on the observed stop;
    /// the entry, the egress policy and every pending map are gone; nothing
    /// terminal is appended. Pre-fix (a bare `?`) the VM kept running, the
    /// row and entry stayed ACTIVE and the policy stayed registered.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_failed_created_append_stops_the_vm_and_releases_its_egress() {
        let test = "a_failed_created_append_stops_the_vm_and_releases_its_egress";
        let Some(rig) = live_rig(test, true).await else {
            return;
        };
        let result = rig.create().await;
        assert_signed(test, &result);
        let err = result.expect_err("the sandbox.created append was refused");
        assert_eq!(
            err.to_string(),
            "backend error: audit append: chain integrity violation at sequence 0"
        );
        let row = rig.only_row().await;
        let id = row.sandbox.id;
        assert_eq!(
            row.sandbox.termination_reason,
            Some(TerminationReason::Killed { signal: 9 }),
            "the rollback closes the row on its observed stop"
        );
        assert!(!rig.backend.active_vms.read().await.contains_key(&id));
        assert!(!rig.egress.is_registered(id).await, "egress released");
        assert_eq!(rig.pending(id).await, [false; 4]);
        assert!(rig.terminal_events().await.is_empty());
    }

    /// future/0155 + the #773 shape, live: the rollback forfeits all four
    /// pending maps BEFORE its stop, so a hello racing the stop completes
    /// nothing and is sent nothing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn the_create_rollback_forfeits_the_handshake_before_its_stop() {
        let test = "the_create_rollback_forfeits_the_handshake_before_its_stop";
        let Some(rig) = live_rig(test, false).await else {
            return;
        };
        let result = rig.create().await;
        assert_signed(test, &result);
        let id = result.expect("create").id;
        rig.seed_pending(id).await;

        let at_stop = Arc::new(std::sync::Mutex::new(None));
        let seen = Arc::clone(&at_stop);
        let rig_ref = &rig;
        let err = rig
            .backend
            .roll_back_failed_append(id, "refused", move |vm| async move {
                *seen.lock().unwrap() = Some(rig_ref.pending(id).await);
                NativeMacOsVmBackend::stop_vm_async(&vm).await
            })
            .await;

        assert_eq!(err.to_string(), "backend error: audit append: refused");
        assert_eq!(
            *at_stop.lock().unwrap(),
            Some([false; 4]),
            "the stop must run with the nonce, credentials, client files and notices forfeited"
        );
        assert_eq!(
            rig.only_row().await.sandbox.termination_reason,
            Some(TerminationReason::Killed { signal: 9 })
        );
        assert!(!rig.egress.is_registered(id).await);
        assert!(rig.terminal_events().await.is_empty());
    }

    /// future/0155, live: an Unconfirmed rollback stop (a failed or timed-out
    /// `stop()` is no observation) claims nothing. The row and entry stay
    /// ACTIVE for the supervisor, the wall clock and destroy; egress is
    /// released and the handshake forfeited all the same; the caller is told
    /// the sandbox may still be running.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn an_unconfirmed_create_rollback_keeps_the_vm_for_its_supervisor() {
        let test = "an_unconfirmed_create_rollback_keeps_the_vm_for_its_supervisor";
        let Some(rig) = live_rig(test, false).await else {
            return;
        };
        let result = rig.create().await;
        assert_signed(test, &result);
        let id = result.expect("create").id;
        rig.seed_pending(id).await;

        let err = rig
            .backend
            .roll_back_failed_append(id, "refused", |_vm| async {
                Err(SandboxError::Backend("stop timed out".into()))
            })
            .await;

        assert!(
            err.to_string()
                .contains(&format!("sandbox {id} may still be running")),
            "{err}"
        );
        assert!(rig.backend.active_vms.read().await.contains_key(&id));
        assert_eq!(
            rig.only_row().await.sandbox.termination_reason,
            None,
            "row ACTIVE"
        );
        assert!(!rig.egress.is_registered(id).await, "egress released");
        assert_eq!(rig.pending(id).await, [false; 4]);
        assert!(rig.terminal_events().await.is_empty());

        rig.backend
            .destroy(rig.pass.clone(), id, "test cleanup".into())
            .await
            .expect("destroy still reaches the kept VM");
    }
}
