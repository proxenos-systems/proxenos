// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`NativeMacOsVmBackend`] — native sandbox creation via Apple
//! Virtualization Framework (AVF).
//!
//! Concrete struct of the same shape as the Linux and Windows backends. The marker [`super::NativeSandboxBackend`]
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
//! - **4.5c:** AVF VM lifecycle (create/destroy/supervise) via the
//!   binding crate: `arcbox-vz` (vendored, patched) until the port of
//!   `future/0324`, `proxenos-avf` (the daemon's one Virtualization.framework
//!   edge, over `objc2-virtualization`) since.
//! - **4.5d:** guest image build + integration tests + CLAUDE.md
//!   close-out invariants.
//!
//! All AVF-touching code is `#[cfg(target_os = "macos")]`-gated;
//! Linux builds skip this module entirely.

use crate::attach::{AttachCommand, AttachSession};
use crate::attribution::Attribution;
use crate::backend::CreateActor;
use crate::backend::avf_shares::ShareFolder;
use crate::backend::cmdline::VirtioShare;
use crate::backend::control_host::{
    ControlHost, ControlListener, PeerAttribution, PendingClientFiles, PendingCredentialEntry,
    PendingCredentials, ReconcileReport, orphan_active_rows, serve_control_listener,
};
use crate::backend::gate::{DestroyRecord, ExitGate};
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
use proxenos_avf::{
    AvfError, Backlog, CachingMode, ConsoleOutput, DirectoryShare, DiskImage, Listener, SyncMode,
    Vm, VmSpec,
};
use proxenos_capabilities::CapabilityCheckPass;
use proxenos_credentials::Broker;
use proxenos_ipc::{AsyncVsockStream, Connection, PeerInfo};
use proxenos_proto::audit::{SandboxCreateFailedPayload, SandboxCreatedPayload};
use proxenos_types::{SandboxId, SessionId, TaskId, UserId};
use std::collections::HashMap;
use std::future::Future;
use std::os::fd::IntoRawFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use time::OffsetDateTime;
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartDisposition {
    Keep,
    Rollback,
}

/// Run one start to completion in a task of its own and keep its result until
/// the caller has accepted it or asked for rollback. Timing out the receiver
/// never cancels `start`: the task retains the future and the rollback until
/// the real completion arrives, so the rollback runs AFTER the start, never
/// beside it. The R23 shape without its lock: every start owns its completion
/// block in `proxenos-avf`, so there is no process-wide slot to serialize on
/// (ruling rr-avf-binding-spike-9; the live concurrent-create pin is its
/// witness).
fn spawn_owned_start<T, Start, Rollback>(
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
        let result = start.await;
        let _ = result_tx.send(result);
        if !matches!(disposition_rx.await, Ok(StartDisposition::Keep)) {
            rollback.await;
        }
    });
    (result_rx, disposition_tx)
}

/// How a gated close ended without an error (`close_vm_with`): the three
/// answers a destroy or a rollback must tell apart — the row claimed by this
/// call; no entry to close (already gone, or another close won the gate); or
/// the VM found already stopped on its own, handed to its supervisor (the
/// Firecracker peek rule: nothing claimed, the entry kept, the row still
/// ACTIVE for at most one poll). A type, not a flag, so the live pin reads
/// the arm from the answer (#796's fourth delta, finding 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Closed {
    Claimed,
    NoEntry,
    ObservedStopped,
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
    /// The VM. Shared with the supervisor task (its state poll and its
    /// stop) and with the stop `destroy()` dispatches. The last reference
    /// to go releases the framework's `VZVirtualMachine` on its queue;
    /// every `Listener` holds one too, which is why the accept loops below
    /// are owned here.
    #[allow(dead_code)] // consumed inline via the supervisor + listener tasks
    vm: Arc<Vm>,
    /// Allocated guest CID.
    cid: u32,
    /// Coordinates wall-clock supervisor vs. destroy() cleanup
    /// path — the same shape in every backend.
    gate: Arc<ExitGate>,
    /// Supervisor task join handle. `destroy()` aborts it after
    /// the cleanup_in_progress mutex is taken so the supervisor
    /// gets cancelled. Not abort-on-drop: the supervisor's own close
    /// drops this entry, and aborting itself there would cancel the
    /// row write that follows.
    supervisor: tokio::task::JoinHandle<()>,
    /// The per-VM accept loops — control (52000) always; egress (52001,
    /// v1.0/3.5), inference (52002, v1.0/phase-7) and SSH agent (52007,
    /// gortyn/3.3) iff wired for this sandbox. Each loop owns its
    /// `Listener` and its daemon-side handle; dropping this entry aborts
    /// them all.
    pub(super) accept: super::AcceptTasks,
    /// The spec carries the recipe's harness image (the AVF build, off
    /// behind [`crate::spec::AVF_HARNESS_IMAGE`]): every stop flushes it
    /// first — destroy, the wall clock, and the daemon's own exit (D9).
    harness_image: bool,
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
/// readable.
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
    /// In-memory vsock-CID map the control handshake consults
    /// (4.5b). Populated by `create()`.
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
    /// here (ADR-0007).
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
    /// `known_hosts` is derived from (gortyn/3.3 P3-30c, ADR 0037 D3); the
    /// derived files ride the `SshClientFiles` control frame.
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
    /// Test seam: the one port whose next listener install `create()`
    /// reports as failed after it succeeded, so the live suite can drive
    /// the failed-start exit path with a listener already installed.
    #[cfg(test)]
    fail_install: std::sync::Mutex<Option<u32>>,
    /// Monotonically-increasing CID allocator. Starts at 3
    /// (Decision 4: CIDs 0, 1, 2 are reserved). Process-local;
    /// daemon restart resets to 3 — reconcile marks all surviving
    /// rows Orphaned so cross-restart CID collisions don't matter.
    next_cid: Arc<AtomicU32>,
    /// The shared control-channel state (nonces, pending
    /// credentials, live channels, exec-id allocator) —
    /// single-sourced in [`ControlHost`] (byzantion/7.1). Note the
    /// AVF-specific reason credentials defer to post-handshake
    /// delivery: the original 4.5c code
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
            #[cfg(test)]
            fail_install: std::sync::Mutex::new(None),
            // CIDs 0, 1, 2 are reserved (any, loopback, host).
            // Sandboxes start at 3.
            next_cid: Arc::new(AtomicU32::new(3)),
            control: ControlHost::new("native_macos_vm", deps.audit, deps.broker),
        }
    }

    /// The test seam behind `fail_install`: the installed listener (if any)
    /// is dropped here, exactly as a listener that failed to install after
    /// its predecessors would leave them, and `create()` reads a typed
    /// failure for `port`. Armed once; every other install passes through.
    #[cfg(test)]
    fn fail_listener_install_for_tests(
        &self,
        port: u32,
        installed: Result<Result<Listener, AvfError>, tokio::task::JoinError>,
    ) -> Result<Result<Listener, AvfError>, tokio::task::JoinError> {
        let mut armed = self.fail_install.lock().unwrap();
        if *armed == Some(port) {
            *armed = None;
            drop(installed);
            return Ok(Err(AvfError::InvalidBacklog { depth: 0 }));
        }
        installed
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
    /// boot, exits on a control failure or EOF, and carries PTY traffic on
    /// that same connection — it never retries here. A guest that resets
    /// reboots in place and dials again on this same VM. The backlog bounds
    /// PENDING callbacks only: a second connect while the first is still
    /// queued is refused. The accept loop serves one connection at a time and,
    /// with the nonce spent, drops each later one unread
    /// (`control_host::serve_control_listener`).
    pub const CONTROL_LISTENER_BACKLOG: usize = 1;

    /// The AVF transport's accept backlog per port: how many guest
    /// connections the listener delegate holds for this backend's accept
    /// loop before answering NO (`proxenos_avf::Backlog`; the guest's
    /// connect fails). Each port's depth is chosen from its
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

    /// Build, validate and create the VM for `spec` on its own serial queue —
    /// `proxenos_avf::Vm::new` over the mapping of the spec, the image paths
    /// and the per-create kernel-cmdline carry onto a `VmSpec`. The VM does
    /// not start. Returns the VM, the host end of its console (for the drainer
    /// thread) and the effective millicores. Isolated so the live test
    /// `build_vm_config_validates_with_minimal_inputs` can exercise the same
    /// path against a fixture spec.
    ///
    /// `cmdline` is fully-formed (sandbox_id + nonce + env carry already
    /// appended); this helper does not synthesize it. `label` names the VM's
    /// dispatch queue in crash reports and `sample` output: the sandbox id.
    // One argument over clippy's default, on purpose: the image path is the one
    // `create` judged under R5's pre-check, passed in rather than re-derived from
    // the spec, so the file attached and the file judged cannot drift apart.
    #[allow(clippy::too_many_arguments)]
    fn build_vm(
        label: &str,
        spec: &SandboxSpec,
        guest_kernel: &std::path::Path,
        guest_initrd: &std::path::Path,
        guest_rootdisk: &std::path::Path,
        cmdline: &str,
        shares: &[VirtioShare],
        folders: &[ShareFolder],
        harness_image: Option<&std::path::Path>,
    ) -> Result<(Vm, ConsoleOutput, u32), SandboxError> {
        // CPU rounding (Decision 7 / Required-AVF-surface "macOS
        // rounding"): millicores ÷ 1000, rounded up, clamped to at
        // least 1.
        let (cpu_count, effective_cpu_millicores) =
            Self::cpu_count_and_effective(spec.limits.cpu_millicores);
        // The attached image and the spec's image mount (whose disk token rides
        // `cmdline`) must agree: a guest told to mount a `/dev/vdb` that was never
        // attached fails its setup, and a different path attaches an unjudged file.
        debug_assert_eq!(
            harness_image,
            spec.mounts.iter().find_map(|m| match m {
                Mount::HarnessImage { image, .. } => Some(image.as_path()),
                _ => None,
            }),
            "build_vm: the harness image argument and the spec's image mount disagree"
        );
        // Per-bind virtio-fs shares: each `VirtioShare` exposes a host
        // directory to the guest under its tag; the guest entrypoint
        // mounts it at the bind's guest path via the matching
        // `proxenos.mount.<i>` cmdline token. RO shares
        // (`read_only = true`) reject guest writes host-side, so an RO
        // bind denies writes with EROFS even though the guest has no
        // landlock/seccomp (the VM boundary + virtio-fs RO are the
        // enforcement on AVF). `folders` has the folder of each share, both in
        // the order of the spec's binds.
        debug_assert_eq!(shares.len(), folders.len(), "a folder for each share");
        let shares: Vec<DirectoryShare<'_>> = shares
            .iter()
            .zip(folders)
            .map(|(share, folder)| DirectoryShare {
                tag: &share.tag,
                host: folder.as_path(),
                read_only: share.readonly,
            })
            .collect();
        // The crate builds the platform, the Linux boot loader + cmdline,
        // the read-only root disk, the virtio socket device, the entropy
        // device, the console (hvc0 in the guest — kernel boot messages +
        // entrypoint stderr/stdout for observability; the guest-facing pipe
        // ends are the crate's and close with the VM, `future/0323`) and the
        // shares, then validates. On an error everything built so far,
        // the console's descriptors included, is already released.
        let (vm, console) = Vm::new(VmSpec {
            label,
            kernel: guest_kernel,
            initrd: guest_initrd,
            rootdisk: guest_rootdisk,
            cmdline,
            cpus: cpu_count,
            memory_bytes: spec.limits.memory_bytes,
            shares: &shares,
            // The recipe's harness image, `/dev/vdb`, read-write. Both modes
            // are named (the operator's ruling on rr-avf-harness-image-1 (i)):
            // `Full`, which owed release-readiness/t4/09's gate and the 2 s
            // flush deadline's measurement assume, and `Automatic`. The
            // framework opens the file itself, by path (R5 below); its
            // format is not named, since no initializer takes one (D3).
            harness_image: harness_image.map(|path| DiskImage {
                path,
                sync: SyncMode::Full,
                caching: CachingMode::Automatic,
            }),
        })
        .map_err(|e| SandboxError::Backend(format!("avf {e}")))?;
        Ok((vm, console, effective_cpu_millicores))
    }

    /// Run the actual AVF start to completion. The caller-facing timeout lives
    /// outside this future so timing out cannot drop it before the completion
    /// handler has answered (the task of `spawn_owned_start` owns it).
    async fn start_vm_async(vm: &Vm) -> Result<(), SandboxError> {
        vm.start()
            .await
            .map_err(|e| SandboxError::Backend(format!("avf start: {e}")))
    }

    /// The rollback EVERY `create()` failure arm after the vsock
    /// pre-registration must run: drop the attribution + pending-map
    /// entries and STOP the VM.
    ///
    /// Extracted because the arms drifted (R22): the start-failure arm
    /// was the only one of five that never stopped the VM it had just
    /// started. The start timeout has a stronger owner: its detached
    /// start task retains the real completion, registrations and VM until
    /// completion, then performs rollback. This helper covers every later
    /// create failure. The `sandboxes` row is inserted ~200 lines LATER,
    /// so a VM left running here has no row for reconcile to find and no
    /// handle anyone holds: it survives until proxd exits.
    ///
    /// `stop_vm_async` is best-effort with its own 12 s budget and
    /// refuses politely (`canStop` false) for a VM that never reached
    /// Running, so calling it on every arm is safe.
    async fn rollback_started_vm(&self, sandbox_id: SandboxId, cid: u32, vm: &Arc<Vm>) {
        self.rollback_pre_start_registrations(sandbox_id, cid).await;
        // A VM that never reached `active_vms` has no supervisor, so the
        // destroy hint this stop may set has no reader: a gate of its own.
        let _ = Self::stop_vm_async(sandbox_id, vm, &Arc::new(ExitGate::default()), None).await;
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
        self.control
            .pending_egress_notices
            .write()
            .await
            .remove(&sandbox_id);
    }

    /// The stop's whole budget, dispatch and wait together: the bound
    /// `destroy` and the supervisor's wall-clock arm have always had.
    /// AVF's stop is a force-stop (no graceful shutdown signal to the
    /// guest) — the brief's Decision 7 / 9 accept this as the v1 path.
    const STOP_BUDGET: Duration = Duration::from_secs(12);

    /// Best-effort stop under [`Self::STOP_BUDGET`]: `destroy()`'s and the
    /// create rollbacks' (the supervisor's wall-clock arm calls
    /// [`Self::stop_vm_classified`] itself). `Ok(true)` is this call's
    /// stop, sent and settled: the close claims the row. `Ok(false)` is the
    /// guard's own observation of a VM already `Stopped`
    /// (`StopOutcome::ObservedStopped`): the close claims nothing and the
    /// supervisor records the exit — the Firecracker rule for a VMM found
    /// exited before the signal, so a guest's own exit never reads as this
    /// destroy's kill. An `Err` whose stop is known to have gone out — the
    /// handler did not answer in time, or the dispatch timed out and
    /// returns `Ok` later — leaves the reason hint on the gate
    /// (`ExitGate::destroy_signalled`), so the supervisor that then
    /// observes the `Stopped` records it `Killed { 9 }`, not as the guest's
    /// own exit (`record_destroy_stop`), and audits it from the first
    /// delivered stop's `record` (`None` for a create rollback). A stop the
    /// handler answered with an error leaves the hint and names no destroy.
    pub(super) async fn stop_vm_async(
        sandbox_id: SandboxId,
        vm: &Arc<Vm>,
        gate: &Arc<ExitGate>,
        record: Option<DestroyRecord>,
    ) -> Result<bool, SandboxError> {
        let (hint, late) = (Arc::clone(gate), record.clone());
        let outcome = Self::stop_vm_classified(sandbox_id, vm, move || {
            mark_late_destroy_signalled(hint, late)
        })
        .await;
        record_destroy_stop(gate, record, outcome)
    }

    /// [`Self::stop_vm_async`] keeping whether a failed stop was SENT
    /// (future/0118): the supervisor's later-observation reason reads it.
    /// Two halves, each a `proxenos_avf` call, under ONE budget (rulings
    /// rr-avf-port-s1-1 and s1-5):
    ///
    /// 1. `request_stop` — the `canStop` guard and `stopWithCompletionHandler:`
    ///    in one queue block — blocks its thread for the round trip, so it
    ///    runs on `spawn_blocking`; a tokio worker never waits on the VM's
    ///    queue. A `Refused` or `Threw` answer is not sent — except that a
    ///    `Refused` whose state is `Stopped` is the guard's own observation
    ///    of a VM already stopped, made in the same block: that is
    ///    `Ok(ObservedStopped)`, a confirmed stop that was not ours
    ///    (`classify_stop_error`). A `Refused` whose state is `Error` is
    ///    the same window for an errored VM and is left to the poll's next
    ///    read, which observes it. If the budget
    ///    ends first, the block was not SEEN to return: `DispatchTimedOut`,
    ///    not known to be sent. The blocking task is not dropped: a task of
    ///    its own awaits it, and if the dispatch later returns `Ok` (the
    ///    queue un-stuck) it runs `on_late_sent` — the supervisor's
    ///    `late_sent`, or destroy's `destroy_signalled` hint, each stored
    ///    under the cleanup mutex (`store_under_gate`) — so a VM our
    ///    late stop in fact stopped is labelled ours; the handle it gets is
    ///    dropped, releasing the VM reference on the queue.
    /// 2. `StopHandle::settled` — the completion handler's answer, which
    ///    blocks nothing — under the rest of the budget. A timeout here is a
    ///    dispatched stop that has not settled: `HandlerTimedOut`, sent.
    ///
    /// The classification is `AvfError::sent`'s: only a stop known to have
    /// been dispatched may label a later `Stopped` as the wall clock's; the
    /// observed case carries no attribution of its own.
    ///
    /// A caller dropped mid-await (a destroy future cancelled during half 1)
    /// orphans the blocking dispatch: the stop still goes out, nothing records
    /// it (no `late_upgrade` is spawned), and the handle it returns is dropped
    /// on the blocking thread, releasing its VM reference on the queue — the
    /// second path on which a handle may outlive its `Vm`.
    pub(super) async fn stop_vm_classified<F, Fut>(
        sandbox_id: SandboxId,
        vm: &Arc<Vm>,
        on_late_sent: F,
    ) -> Result<super::vm_supervisor_task::StopOutcome, super::vm_supervisor_task::StopFailure>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        use super::vm_supervisor_task::{StopFailure, StopOutcome};
        let deadline = tokio::time::Instant::now() + Self::STOP_BUDGET;
        let mut dispatch = tokio::task::spawn_blocking({
            let vm = Arc::clone(vm);
            move || vm.request_stop()
        });
        let handle = match tokio::time::timeout_at(deadline, &mut dispatch).await {
            Ok(Ok(Ok(handle))) => handle,
            Ok(Ok(Err(e))) => return classify_stop_error(e),
            // The dispatch thread panicked: whether its block ran is not known.
            Ok(Err(join)) => {
                return Err(StopFailure {
                    sent: false,
                    answered_error: false,
                    message: format!("avf stop: the dispatch task failed: {join}"),
                });
            }
            Err(_) => {
                late_upgrade(sandbox_id, dispatch, on_late_sent);
                return classify_stop_error(AvfError::DispatchTimedOut);
            }
        };
        match tokio::time::timeout_at(deadline, handle.settled()).await {
            Ok(Ok(())) => Ok(StopOutcome::Stopped),
            Ok(Err(e)) => classify_stop_error(e),
            Err(_) => classify_stop_error(AvfError::HandlerTimedOut),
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
        image: Option<Option<&super::harness_image::ImageFormat>>,
    ) -> Result<CreatePlan, SandboxError> {
        // Every guest path rides the kernel command line; validated before
        // the run-dir guard folds it.
        super::validate_guest_mount_paths(&spec.mounts)?;
        super::validate_guest_run_dir_mounts(&spec.mounts)?;

        // gortyn/3.3 (P3-30a): the SSH-agent gate,
        // `crate::agent::plan_agent_channel`, the one gate every Unix tier
        // runs. A requested channel needs a wired sink
        // with an upstream (`available()`) and a RESOLVED presence
        // capability; both refuse `unavailable`, typed, before any AVF call.
        let agent = crate::agent::plan_agent_channel(spec, self.agent.as_deref())?;

        // H.3 of v1-prelim-housekeeping: credentials are NO LONGER
        // resolved at create-time and NO LONGER baked into the
        // kernel cmdline string. The cmdline is passed through
        // `VZLinuxBootLoader`'s `setCommandLine:` into Apple's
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
        let (mount_tokens, shares) = super::cmdline::macos_vm_mount_tokens(&spec.mounts, image)?;

        // gortyn/3.3 (P3-30c): the per-sandbox SSH client plumbing — the
        // stanza + the derived known_hosts
        // (`plan_plumbing`; `DnsAllowList` only; `IdentityAgent`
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
        // The SSH-agent gate ahead of the image pre-check below, as Firecracker
        // runs it ahead of its own: a refused agent channel must not leave a
        // freshly created harness image behind. `plan_create` runs it again (it
        // reads the spec and the wired sink only).
        crate::agent::plan_agent_channel(&spec, self.agent.as_deref())?;

        // Each shared folder is looked at once more and, where its volume allows,
        // named by its number, so that a link put at its path from now on changes
        // nothing. Ahead of the image: a refused share must not leave a freshly
        // created one behind.
        let folders = super::avf_shares::share_folders(&spec.mounts).await?;

        // R5 (the AVF build of the release-readiness harness image): the lock
        // PRE-CHECK. Open (or create), check and `flock` the recipe's image
        // with Firecracker's discipline, so a held or a planted image refuses
        // before anything exists, and decide the format under the lock. The
        // lock is RELEASED before the framework opens the file (below): the
        // attach takes a path, not a descriptor, and the framework's own
        // exclusive lock then covers the VM's life (measured by the live
        // leg). A launch that loses the gap between the two meets the
        // framework's own refusal, passed through as-is (no error-text
        // mapping); that refusal was measured once, not pinned (owed
        // release-readiness/t4/16).
        // The ONE reading of the image path: the pre-check judges this path, and
        // `build_vm` attaches this same value.
        let image_path = spec.mounts.iter().find_map(|m| match m {
            Mount::HarnessImage { image, .. } => Some(image.as_path()),
            _ => None,
        });
        let opened_image = match image_path {
            // Blocking file calls (open, fstat, flock, ftruncate), off the
            // async workers as Firecracker's are.
            Some(path) => {
                let path = path.to_path_buf();
                Some(
                    tokio::task::spawn_blocking(move || super::harness_image::open_and_lock(&path))
                        .await
                        .map_err(|e| SandboxError::Backend(format!("harness image task: {e}")))??,
                )
            }
            None => None,
        };

        let guest_kernel = self.guest_kernel.as_path();
        let guest_initrd = self.guest_initrd.as_path();
        let guest_rootdisk = self.guest_rootdisk.as_path();

        let actor = CreateActor {
            user: owner,
            session: by_session,
            task: owning_task,
        };
        let sandbox_id = SandboxId(Uuid::new_v4());
        let (nonce_hex, nonce_bytes) = Self::fresh_nonce_pair()?;
        let cid = self.next_cid.fetch_add(1, Ordering::Relaxed);

        // Everything decided from the spec + the wired deps, before the
        // first AVF call — the gates, the guest env, the mount plan, the
        // listener set (gortyn/3.3 P3-30a, the create-plan seam).
        let mut plan = self.plan_create(
            sandbox_id,
            &spec,
            opened_image.as_ref().map(|o| o.format.as_ref()),
        )?;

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
            opened_image.is_some(),
        )?;

        // R5: release the pre-check's lock before the framework can open the
        // image (its attachment is built here and the VM started below), so the
        // framework's own lock is the one the VM runs under. The descriptor
        // stays open for the check after the start.
        let image_check = opened_image
            .map(super::harness_image::OpenedImage::release_for_attach)
            .transpose()?;
        let (vm, console, effective_cpu_millicores) = match Self::build_vm(
            &sandbox_id.to_string(),
            &spec,
            guest_kernel,
            guest_initrd,
            guest_rootdisk,
            &cmdline,
            &plan.shares,
            &folders,
            image_path,
        ) {
            Ok(built) => built,
            Err(e) => {
                self.audit_create_failed(actor, &spec, "avf_config_invalid", &e.to_string(), pass)
                    .await;
                return Err(e);
            }
        };
        let vm = Arc::new(vm);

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
        // future/0214: a DnsAllowList sandbox whose egress is wired gets an
        // egress refusal-notice slot, registered before the start like the
        // tables above (and gated on egress, never on the agent door), so a
        // refusal before the guest dials in is still delivered at the
        // handshake. The policy registration below holds the other end.
        let egress_notice = if self.egress.is_some()
            && matches!(spec.networking, NetworkingMode::DnsAllowList(_))
        {
            let (notice, slot) = crate::egress::EgressNotice::slot();
            self.control
                .pending_egress_notices
                .write()
                .await
                .insert(sandbox_id, slot);
            Some(notice)
        } else {
            None
        };

        // The spawned task, not this caller future, owns the start and its
        // completion. A 30 s caller timeout requests rollback, which runs
        // after the real completion arrives and stops the VM it started (R22,
        // R23's ownership half; the lock half retired with the per-call
        // completion of `proxenos-avf`).
        let start_vm = Arc::clone(&vm);
        let rollback_vm = Arc::clone(&vm);
        let rollback_backend = Arc::clone(self);
        let (started, disposition) = spawn_owned_start(
            async move { Self::start_vm_async(&start_vm).await },
            async move {
                rollback_backend
                    .rollback_pre_start_registrations(sandbox_id, cid)
                    .await;
                // Unregistered VM: no supervisor reads the hint (a gate of its own).
                let _ = Self::stop_vm_async(
                    sandbox_id,
                    &rollback_vm,
                    &Arc::new(ExitGate::default()),
                    None,
                )
                .await;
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
            self.audit_create_failed(actor, &spec, "avf_start", &e.to_string(), pass)
                .await;
            return Err(e);
        }
        let _ = disposition.send(StartDisposition::Keep);

        // R5, verify after start (arbiter ruling on rr-avf-harness-image-1,
        // Q-a): the framework now holds its lock on the file it opened by path;
        // `confirm_held_by_attach` refuses unless the file the pre-check judged
        // is held (by the framework, barring a same-uid holder: #804's recorded
        // residual), and the started VM is rolled back.
        if let (Some(released), Some(path)) = (image_check, image_path)
            && let Err(err) = released.confirm_held_by_attach(path)
        {
            self.rollback_started_vm(sandbox_id, cid, &vm).await;
            self.audit_create_failed(actor, &spec, "avf_start", &err.to_string(), pass)
                .await;
            return Err(err);
        }

        // Spawn a console-drainer thread (4.5e+): pull lines from
        // the virtio_console fd, emit each as `tracing::info!`
        // tagged with sandbox_id. Lets `cargo test` (with
        // `RUST_LOG=info`) and production daemons surface guest
        // kernel + entrypoint output. The thread drains until the
        // console output pipe reaches EOF, which the crate's console
        // guarantees once the VM is released (`future/0323`); the live
        // leak pin counts these threads back to baseline.
        {
            let file = console.into_file();
            let sid = sandbox_id;
            std::thread::Builder::new()
                .name(format!("proxenos-vm-console-{cid}"))
                // The closure owns the File before spawn: a spawn error
                // drops it even though its body never runs.
                .spawn(move || log_console(file, sid))
                .ok();
        }

        // VM is running. Install the per-VM listeners, in the plan's order —
        // control (52000) always, then egress (52001, v1.0/3.5) iff mediated
        // egress is wired for a `DnsAllowList` sandbox, inference (52002,
        // v1.0/phase-7) iff the directive + the sink, agent (52007,
        // gortyn/3.3) iff the resolved directive + the sink.
        // `CreatePlan::listener_ports` is the ONE authority for the set (the
        // listener-set table pins it); each is a port of the VM's single
        // socket device. On macOS this is the only way host-side vsock works
        // (see main.rs comment). Each install is a round trip on the VM's
        // queue, so it runs on a blocking thread, never a worker (the rule
        // the supervisor's reads and the stop follow). A failed install rolls
        // the started VM back and audits `sandbox.create_failed` with the
        // port's own reason.
        let mut control_listener = None;
        let mut egress_listener = None;
        let mut inference_listener = None;
        let mut agent_listener = None;
        for port in plan.listener_ports() {
            let (what, reason) = match port {
                Self::CONTROL_VSOCK_PORT => ("avf listener install", "avf_listener_install"),
                Self::EGRESS_VSOCK_PORT => {
                    ("avf egress listener install", "avf_egress_listener_install")
                }
                Self::INFERENCE_VSOCK_PORT => (
                    "avf inference listener install",
                    "avf_inference_listener_install",
                ),
                Self::AGENT_VSOCK_PORT => {
                    ("avf agent listener install", "avf_agent_listener_install")
                }
                other => unreachable!("the create plan names no port {other}"),
            };
            let installed = tokio::task::spawn_blocking({
                let vm = Arc::clone(&vm);
                let depth = Self::listener_backlog(port);
                move || vm.listen(port, Backlog::new(depth)?)
            })
            .await;
            #[cfg(test)]
            let installed = self.fail_listener_install_for_tests(port, installed);
            let detail = match installed {
                Ok(Ok(listener)) => {
                    match port {
                        Self::CONTROL_VSOCK_PORT => control_listener = Some(listener),
                        Self::EGRESS_VSOCK_PORT => egress_listener = Some(listener),
                        Self::INFERENCE_VSOCK_PORT => inference_listener = Some(listener),
                        _ => agent_listener = Some(listener),
                    }
                    continue;
                }
                Ok(Err(e)) => e.to_string(),
                Err(join) => format!("the install task failed: {join}"),
            };
            let err = SandboxError::Backend(format!("{what}: {detail}"));
            self.rollback_started_vm(sandbox_id, cid, &vm).await;
            self.audit_create_failed(actor, &spec, reason, &err.to_string(), pass)
                .await;
            return Err(err);
        }
        let control_listener =
            control_listener.expect("the create plan always lists the control port first");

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

        // The accept loops, under their owner from the first spawn: a `create`
        // that fails or is cancelled from here on drops `accept`, which aborts
        // them (`AcceptTasks`).
        let mut accept = super::AcceptTasks::new();
        accept.spawn(run_vsock_listener_loop(
            control_listener,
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
        if let (Some(egress), NetworkingMode::DnsAllowList(policy), Some(notice)) =
            (&self.egress, &spec.networking, egress_notice)
        {
            egress
                .register_sandbox_policy(
                    sandbox_id,
                    policy.clone(),
                    egress_caps,
                    owner,
                    by_session,
                    None,
                    notice,
                )
                .await;
        }
        if let (Some(egress_listener), Some(egress)) = (egress_listener, self.egress.clone()) {
            accept.spawn(run_egress_listener_loop(
                egress_listener,
                egress,
                sandbox_id,
            ));
        }

        // v1.0/phase-7: open the per-sandbox inference channel and spawn
        // its accept loop. The loop owns the handle — when it ends (destroy
        // or the supervisor drops the entry, which aborts it) the handle
        // drops and the daemon-side server drains.
        if let (Some(inference_listener), Some(sink)) = (inference_listener, self.inference.clone())
        {
            let handle = sink.open(sandbox_id);
            accept.spawn(run_inference_listener_loop(
                inference_listener,
                handle,
                sandbox_id,
            ));
        }

        // gortyn/3.3 (P3-30a): open the per-sandbox agent channel and spawn
        // its accept loop. The `sandboxes` row exists (inserted above), so
        // every request's audit row can carry its FK; the `AgentScope` is
        // fixed HERE, by this listener — the one production constructor on
        // this tier, never reachable from a guest byte.
        if let (Some(agent_listener), Some(sink), Some(channel), Some(notice)) =
            (agent_listener, self.agent.as_ref(), plan.agent, notice)
        {
            let handle = channel.open_on(
                sink.as_ref(),
                crate::agent::AgentScope {
                    sandbox: sandbox_id,
                    session: by_session,
                    capability: channel.capability,
                },
                notice,
            );
            accept.spawn(run_agent_listener_loop(agent_listener, handle, sandbox_id));
        }

        // The supervisor is spawned under the map's write lock, with no await
        // between its spawn and the insert: a `create` cancelled in between
        // would otherwise leave an observer no entry names (it is not
        // abort-on-drop, see `ActiveVm::supervisor`).
        let gate = Arc::new(ExitGate::default());
        {
            let mut active_vms = self.active_vms.write().await;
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
                    pending_egress_notices: self.control.pending_egress_notices.clone(),
                    egress: self.egress.clone(),
                    active_vms: self.active_vms.clone(),
                    harness_image_flush_ids: image_path
                        .is_some()
                        .then(|| Arc::clone(&self.control.next_flush_id)),
                },
                vm.clone(),
            );
            active_vms.insert(
                sandbox_id,
                ActiveVm {
                    vm,
                    cid,
                    gate,
                    supervisor,
                    accept,
                    harness_image: image_path.is_some(),
                },
            );
        }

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
                .roll_back_failed_append(sandbox_id, e, |vm, gate| async move {
                    Self::stop_vm_async(sandbox_id, &vm, &gate, None).await
                })
                .await);
        }

        Ok(sandbox)
    }

    async fn audit_create_failed(
        &self,
        actor: CreateActor,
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
        let event = proxenos_audit::build_event(
            payload,
            Some(actor.user),
            Some(actor.session),
            actor.task,
            None,
        );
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
    /// (`vm_supervisor_task::state_poll_loop`). An `Err` (AVF refused on
    /// a VM not yet stopped, or the 12 s timeout) claims nothing, aborts nothing and returns
    /// the error: the row stays ACTIVE, the retry is the ordinary call,
    /// and a later `Stopped` is recorded by the supervisor — `Killed { 9 }`
    /// when this call's stop is known to have gone out (the handler did
    /// not answer in time, or the dispatch timed out and returned `Ok`
    /// later): `stop_vm_async` leaves the reason hint,
    /// `ExitGate::destroy_signalled`, which the supervisor reads at its
    /// close (`exit_reason`); a stop not known to have gone out
    /// (`Refused`, `Threw`, a dispatch not seen to return, a panicked
    /// dispatch task — `AvfError::sent`'s false arms) leaves no hint,
    /// and the `Stopped` reads as the guest's own. A refusal whose state
    /// is `Stopped` is not an `Err` either: the guard observed the VM
    /// stopped in its own queue block, and the close claims NOTHING on it
    /// — no row, no `sandbox.destroyed`, the supervisor kept — because the
    /// VM had already stopped on its own and the supervisor records the
    /// exit by `exit_reason`'s order (the Paused reason if a read saw
    /// `Paused`, the wall clock's if an attempt sent, `Killed { 9 }` from an
    /// earlier unconfirmed destroy's hint, else `Graceful`), with that
    /// earlier destroy's `sandbox.destroyed` when the reason is its
    /// `Killed { 9 }` (`super::supervisor_terminal_event`), else
    /// `sandbox.unexpected_termination`: this call stopped nothing, so its
    /// own capability and reason reach no audit event (it returns `Ok`
    /// while the row is still ACTIVE for at most one poll, so a `get_sandbox`
    /// in that window reads ACTIVE — the Firecracker `Ok(false)` window):
    /// the Firecracker rule for a VMM found exited before the signal
    /// (invariants.md §Firecracker; a destroy must not record its own kill
    /// over a real exit), applied here by #796's third delta (findings 1
    /// and 2), where before this tier carried no hint by choice and
    /// answered "destroy unconfirmed" in the poll gap.
    pub async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        // R1: flush the harness image before the stop, OUTSIDE the gate, so
        // the bound never holds a concurrent destroy or the supervisor. A VM
        // that stops meanwhile ends the flush at once (its channel closes).
        // Here and not in `close_vm_with`, which a create's rollback shares:
        // a VM rolled back at create never handshook, so it has nothing to
        // flush and its missing channel would only WARN.
        let harness_image = self
            .active_vms
            .read()
            .await
            .get(&sandbox_id)
            .is_some_and(|active| active.harness_image);
        if harness_image {
            self.control.flush_harness_image(sandbox_id).await;
        }
        let record = DestroyRecord::new(&pass, reason);
        let late = record.clone();
        let closed = self
            .close_vm_with(sandbox_id, |vm, gate| async move {
                Self::stop_vm_async(sandbox_id, &vm, &gate, Some(late)).await
            })
            .await?;
        if closed != Closed::Claimed {
            // No entry, or the VM had already stopped on its own (logged in
            // the close): nothing of this call's to audit.
            return Ok(());
        }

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

    /// The gated close [`Self::destroy`] runs before its audit, shared with
    /// `create`'s rollback (future/0155). `Ok(Closed::Claimed)` = this call
    /// stopped the VM, released its host-side state and closed the row
    /// `Killed { 9 }`; `Ok(Closed::NoEntry)` = nothing to close (already
    /// gone, or another close won the gate); `Ok(Closed::ObservedStopped)` =
    /// the VM had already stopped on its own and the supervisor records the
    /// exit (the stop answered `Ok(false)`: nothing claimed, nothing aborted,
    /// the entry kept for the observer).
    /// `Err` is Unconfirmed: `stop` failed or timed out, which is not an
    /// observation, so nothing is claimed and the entry and supervisor stay
    /// (a retry is the ordinary call), or the row write failed after the
    /// stop, which says so: the row stays ACTIVE with no entry, and the next
    /// start's reconcile closes it (future/0238). `stop` is injectable for the
    /// rollback's ordering pin; production passes [`Self::stop_vm_async`],
    /// which leaves the destroy hint on the gate it is handed.
    async fn close_vm_with<F, Fut>(
        &self,
        sandbox_id: SandboxId,
        stop: F,
    ) -> Result<Closed, SandboxError>
    where
        F: FnOnce(Arc<Vm>, Arc<ExitGate>) -> Fut,
        Fut: std::future::Future<Output = Result<bool, SandboxError>>,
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
                // Already gone: the supervisor's close unregisters the
                // policy too, so this is the idempotent belt. It lives
                // here, not ahead of the lookup — an unconfirmed destroy
                // must not strip a live sandbox's policy.
                if let Some(egress) = &self.egress {
                    egress.unregister_sandbox_policy(sandbox_id).await;
                }
                return Ok(Closed::NoEntry);
            }
        };
        let _cleanup_guard = gate.cleanup_in_progress.lock().await;
        let vm = {
            let active_vms = self.active_vms.read().await;
            let Some(current) = active_vms.get(&sandbox_id) else {
                return Ok(Closed::NoEntry);
            };
            if !Arc::ptr_eq(&current.gate, &gate) {
                return Ok(Closed::NoEntry);
            }
            Arc::clone(&current.vm)
        };

        // Stop and OBSERVE with the entry intact; the supervisor stays
        // alive across a failed stop (it is the only observer).
        let claimed = stop(vm, Arc::clone(&gate)).await.map_err(|e| {
            tracing::warn!(
                sandbox_id = %sandbox_id,
                error = %e,
                "close: the stop is unconfirmed; the sandbox stays ACTIVE with its entry \
                 intact (a destroy can be retried; a create rollback leaves it to the \
                 supervisor and the wall clock)"
            );
            SandboxError::Backend(format!("destroy unconfirmed for sandbox {sandbox_id}: {e}"))
        })?;
        if !claimed {
            // The guard found the VM already stopped: the exit is the
            // guest's (or an earlier destroy's late stop, by the hint), and
            // the supervisor records it — a destroy never records its own
            // kill over a real exit (the Firecracker peek rule).
            tracing::info!(
                sandbox_id = %sandbox_id,
                "destroy: the VM had already stopped on its own; the supervisor records the exit"
            );
            return Ok(Closed::ObservedStopped);
        }

        let mut active = {
            let mut active_vms = self.active_vms.write().await;
            gate.destroy_owns_cleanup.store(true, Ordering::Release);
            active_vms
                .remove(&sandbox_id)
                .expect("active entry was rechecked while holding its cleanup gate")
        };

        // Abort the supervisor and end the accept loops, whose listeners then
        // release the VM and close what they queued (`AcceptTasks`).
        let cid = active.cid;
        active.supervisor.abort();
        // The policy goes first: a connection that a loop accepted lives on in
        // a task of its own, and the wait for the loops can take its bound.
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }
        active.accept.end(sandbox_id).await;
        drop(active);

        self.attribution.unregister_vsock(cid).await;
        self.forfeit_pending_handshake(sandbox_id).await;
        self.control
            .live_control_channels
            .write()
            .await
            .remove(&sandbox_id);

        let when = OffsetDateTime::now_utc();
        self.store
            .mark_sandbox_terminated(sandbox_id, when, TerminationReason::Killed { signal: 9 })
            .await
            .map_err(|e| super::row_write_failed(sandbox_id, "stopped", e))?;
        Ok(Closed::Claimed)
    }

    /// Drop a sandbox's pending handshake (a failed create's rollback, before
    /// its stop, and the close's release, after one; ONE list, so a new
    /// pending map is added once): the nonce, so
    /// no hello from then on completes, and the three post-hello deliveries
    /// (credentials, client files, notices), so none is sent (the #773
    /// shape). A hello that took the nonce first keeps its channel.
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
        self.control
            .pending_egress_notices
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
    /// new connections and ends the open ones, a tunnel within a few seconds
    /// (`EgressProxy::unregister_sandbox_policy`); the VM's control, egress,
    /// inference and agent accept loops stay up until one of them observes the
    /// stop. A confirmed stop whose row write then fails leaves the row ACTIVE
    /// with no entry
    /// (the close released it) until the next start's reconcile, and the
    /// caller reads the bare audit error (the T7a twins' shape). This
    /// function appends no terminal event: the store just refused one, and
    /// there is no `sandbox.created` for it to close. The supervisor it
    /// leaves behind does, later, on two arms — an unconfirmed stop (the
    /// wall clock's or its own observation) and a stop that found the VM
    /// already stopped (`Closed::ObservedStopped`) — so an auditor sees a
    /// `sandbox.unexpected_termination` for a sandbox with a row but no
    /// `sandbox.created`: the orphan terminal event,
    /// `owed/release-readiness/t13/42`. Returns the error `create` returns.
    async fn roll_back_failed_append<F, Fut>(
        &self,
        sandbox_id: SandboxId,
        audit_err: impl std::fmt::Display,
        stop: F,
    ) -> SandboxError
    where
        F: FnOnce(Arc<Vm>, Arc<ExitGate>) -> Fut,
        Fut: std::future::Future<Output = Result<bool, SandboxError>>,
    {
        // Released here, ahead of the stop, on purpose: the close releases
        // both again on a confirmed stop, and both are idempotent.
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }
        self.forfeit_pending_handshake(sandbox_id).await;
        // The caller never learns this id; say what may be left.
        match self.close_vm_with(sandbox_id, stop).await {
            Ok(Closed::Claimed | Closed::NoEntry) => {
                SandboxError::Backend(format!("audit append: {audit_err}"))
            }
            Ok(Closed::ObservedStopped) => SandboxError::Backend(format!(
                "audit append: {audit_err}; sandbox {sandbox_id} had already stopped; its \
                 supervisor records the exit"
            )),
            Err(close) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %close,
                    "create: the sandbox.created append failed and the rollback did not close \
                     the row; egress is unregistered (future/0155)"
                );
                // An unconfirmed stop keeps the entry; a confirmed stop whose
                // row write failed released it (the T7a twins' shape).
                if self.active_vms.read().await.contains_key(&sandbox_id) {
                    return SandboxError::Backend(format!(
                        "audit append: {audit_err}; sandbox {sandbox_id} may still be running; \
                         its row stays active for its supervisor and wall clock"
                    ));
                }
                SandboxError::Backend(format!("audit append: {audit_err}"))
            }
        }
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

    /// D9 (the AVF build of the release-readiness harness image): flush every
    /// running VM's harness image before the daemon exits. AVF VMs die with
    /// proxd, and launchd SIGKILLs a stopping daemon 50 s after its SIGTERM
    /// (`ExitTimeOut` in both plists), or 5 s after it on an install registered
    /// before that, until it is registered again. So the daemon calls this
    /// FIRST on a shutdown signal. The flushes run
    /// concurrently, each under the one flush deadline, and the whole set
    /// under [`Self::EXIT_FLUSH_BOUND`]; a flush that does not complete is
    /// one WARN (the shared helper's) and the exit goes on. A VM without an
    /// image is not touched.
    pub async fn flush_harness_images_before_exit(&self) {
        let ids: Vec<SandboxId> = self
            .active_vms
            .read()
            .await
            .iter()
            .filter(|(_, active)| active.harness_image)
            .map(|(id, _)| *id)
            .collect();
        if ids.is_empty() {
            return;
        }
        let started = std::time::Instant::now();
        let mut flushes = tokio::task::JoinSet::new();
        for sandbox_id in ids.iter().copied() {
            let channels = Arc::clone(&self.control.live_control_channels);
            let flush_ids = Arc::clone(&self.control.next_flush_id);
            flushes.spawn(async move {
                super::control_host::flush_harness_image_on(
                    &channels,
                    &flush_ids,
                    "native_macos_vm",
                    sandbox_id,
                )
                .await;
            });
        }
        let all = async { while flushes.join_next().await.is_some() {} };
        let completed = tokio::time::timeout(Self::EXIT_FLUSH_BOUND, all)
            .await
            .is_ok();
        let elapsed_ms = started.elapsed().as_millis();
        if completed {
            tracing::info!(
                count = ids.len(),
                elapsed_ms,
                "harness images flushed before the daemon exits"
            );
        } else {
            // Dropping the set aborts what is left; the exit goes on.
            tracing::warn!(
                count = ids.len(),
                elapsed_ms,
                "the harness image flushes before the daemon exits did not all complete; \
                 exiting anyway (recent harness writes may be lost)"
            );
        }
    }

    /// The bound on [`Self::flush_harness_images_before_exit`]: the one
    /// flush deadline (2 s, every flush runs concurrently) plus a second for
    /// the set's scheduling. It stays under 5 s: launchd allows a stopping
    /// daemon 50 s between its SIGTERM and its SIGKILL (`ExitTimeOut` in both
    /// plists), but 5 s on an install registered before that, until it is
    /// registered again.
    pub const EXIT_FLUSH_BOUND: Duration = Duration::from_secs(3);
}

/// The stop's answer, classified for its two callers (`stop_vm_classified`): a
/// `Refused` whose state is `Stopped` is the guard's own observation of a VM
/// already stopped — `Ok(ObservedStopped)`, a confirmed stop that was not
/// ours; every other error is unconfirmed, `sent` per `AvfError::sent`. Pure,
/// so the table pins it (`classify_stop_error_table`).
fn classify_stop_error(
    e: AvfError,
) -> Result<super::vm_supervisor_task::StopOutcome, super::vm_supervisor_task::StopFailure> {
    use super::vm_supervisor_task::{StopFailure, StopOutcome};
    match e {
        AvfError::Refused {
            state: proxenos_avf::VmState::Stopped,
        } => Ok(StopOutcome::ObservedStopped),
        e => Err(StopFailure {
            sent: e.sent(),
            answered_error: matches!(e, AvfError::Framework { .. }),
            message: format!("avf stop: {e}"),
        }),
    }
}

/// `destroy()`'s reading of its stop (`stop_vm_async`), three ways: its own
/// stop, sent and settled — `Ok(true)`, the close claims the row; the guard's
/// observation of a VM already stopped — `Ok(false)`, nothing claimed and the
/// hint untouched, the supervisor records the exit (the Firecracker peek rule);
/// a failure — the error, and one whose stop is known to have gone out (`sent`)
/// leaves the hint and the destroy's `record` on the gate first (an earlier
/// delivered stop's stands), so the supervisor that observes the `Stopped`
/// audits the exit by the gate's rule (`super::supervisor_terminal_event`): as
/// the destroy whose stop was delivered first, when the hint decides the
/// reason. A stop AVF answered with an error (`answered_error`) sets
/// only the hint and stores no record: the call was made, but nothing says it
/// stopped the VM, so a later `Stopped` names no destroy for it, and a later
/// stop that is delivered still leaves its own record. Pure over the outcome,
/// so the table pins it (`record_destroy_stop_table`).
///
/// Limit: after a handler timeout, and after a dispatch that returned late,
/// the stop handle is dropped and nobody hears the handler. An error it then
/// answers is not seen: that stop still counts as delivered, so it can be the
/// one named. An error that was heard is lost the same way when
/// `StopHandle::settled`'s read of the state after it runs past the budget
/// (`HandlerTimedOut`).
fn record_destroy_stop(
    gate: &ExitGate,
    record: Option<DestroyRecord>,
    outcome: Result<super::vm_supervisor_task::StopOutcome, super::vm_supervisor_task::StopFailure>,
) -> Result<bool, SandboxError> {
    use super::vm_supervisor_task::StopOutcome;
    match outcome {
        Ok(StopOutcome::Stopped) => Ok(true),
        Ok(StopOutcome::ObservedStopped) => Ok(false),
        Err(failure) => {
            if failure.answered_error {
                gate.destroy_signalled.store(true, Ordering::Release);
            } else if failure.sent {
                gate.mark_destroy_signalled(record);
            }
            Err(SandboxError::Backend(failure.message))
        }
    }
}

/// A late flag store, under the per-sandbox cleanup mutex: the supervisor's
/// `late_sent` and destroy's `destroy_signalled` are read under
/// `cleanup_in_progress` at every close, and the invariant (§Sandboxing,
/// `ExitGate.destroy_signalled`) has them stored under it too, so a store from a
/// late task waits for the mutex rather than racing the close's load (#796's
/// fourth delta, finding 2). The mutex is FIFO, so a store that resolves while
/// a close is already queued or holding lands AFTER that close's load, where
/// before it could land during the close ahead of the load: the t13/40 label
/// window is not closed and is biased toward the close (the fifth delta,
/// finding 3; hung-queue-only, ruled acceptable under s1-7). A destroy's record
/// is stored with its hint, so a late one that lands after the close is lost
/// too, and that destroy is not named. Pinned by
/// `a_late_store_waits_for_the_cleanup_mutex`.
pub(super) async fn store_under_gate(gate: Arc<ExitGate>, store: impl FnOnce() + Send) {
    let _guard = gate.cleanup_in_progress.lock().await;
    store();
}

/// What destroy's late-returning dispatch leaves for the supervisor: the hint
/// and the destroy's record, under the cleanup mutex.
async fn mark_late_destroy_signalled(gate: Arc<ExitGate>, record: Option<DestroyRecord>) {
    let marked = Arc::clone(&gate);
    store_under_gate(gate, move || marked.mark_destroy_signalled(record)).await;
}

/// The dispatch half of a stop that outlived its budget: await it anyway, in a
/// task of its own, and if the block then ran and the stop went out (the queue
/// un-stuck), run `on_sent` — the supervisor's `late_sent`, or destroy's
/// `destroy_signalled` hint, each stored under the cleanup mutex
/// (`store_under_gate`) — so the later `Stopped` is labelled the daemon's
/// own (`future/0118`), where the timeout alone could only say "not known".
/// The handle it returns is dropped: the stop is the
/// framework's, and the drop releases the handle's VM reference on the queue
/// without blocking (`StopHandle`'s drop-order rule: this is one of the two
/// paths on which a handle may outlive its `Vm`; the other is a caller dropped
/// mid-dispatch, `stop_vm_classified`'s doc). Generic over the handle so the pin
/// drives it with a blocking stand-in. On a hung queue this task parks until
/// the queue answers: the `owed/release-readiness/t13/40` residual.
fn late_upgrade<T, F, Fut>(
    sandbox_id: SandboxId,
    dispatch: tokio::task::JoinHandle<Result<T, AvfError>>,
    on_sent: F,
) where
    T: Send + 'static,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    tokio::spawn(async move {
        match dispatch.await {
            Ok(Ok(handle)) => {
                // Release the handle's VM reference on the queue first: the
                // store below may wait for a close that holds the mutex.
                drop(handle);
                on_sent().await;
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    "avf stop: a dispatch that timed out has returned Ok — the stop went out \
                     late; a `Stopped` the supervisor observes after this is labelled the \
                     daemon's own (the wall clock's, or destroy's `Killed {{ 9 }}`), subject to \
                     the close's precedence and the t13/40 window"
                );
            }
            Ok(Err(e)) => tracing::warn!(
                sandbox_id = %sandbox_id,
                error = %e,
                "avf stop: a dispatch that timed out has returned an error"
            ),
            Err(join) => tracing::warn!(
                sandbox_id = %sandbox_id,
                error = %join,
                "avf stop: a dispatch that timed out ended without a result"
            ),
        }
    });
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

/// Log the guest's console line by line until it reaches EOF.
fn log_console(file: std::fs::File, sandbox_id: SandboxId) {
    super::console::read_console(file, |line| {
        tracing::info!(sandbox_id = %sandbox_id, "guest console: {line}");
    });
}

/// Per-VM control-port accept loop (`CONTROL_VSOCK_PORT`): the shared
/// [`serve_control_listener`] over this VM's listener. It ends when its owner
/// aborts it (`AcceptTasks`), which the supervisor and `destroy` do in the
/// critical section that removes the row; the connection it serves closes with
/// it.
async fn run_vsock_listener_loop(
    listener: Listener,
    backend: Arc<NativeMacOsVmBackend>,
    sandbox_id: SandboxId,
    cid: u32,
) {
    let nonces = backend.control.pending_nonces.clone();
    let port = ControlPort {
        listener,
        sandbox_id,
        cid,
    };
    serve_control_listener(port, backend, nonces, sandbox_id).await;
}

/// The control port's listener, with the CID of its VM.
struct ControlPort {
    listener: Listener,
    sandbox_id: SandboxId,
    cid: u32,
}

impl ControlListener for ControlPort {
    const LABEL: &'static str = "this listener's VM";

    async fn accept(&mut self) -> Option<Result<Connection, SandboxError>> {
        let fd = match self.listener.accept().await {
            Ok(conn) => conn.into_raw_fd(),
            Err(e) => {
                // future/0089: `Listener::accept` errs only if its channel
                // closed under it, which the crate does not do while the
                // `Listener` lives (the delegate holds the sender), so this
                // arm is unreachable in practice and there is nothing to
                // classify; the exit is WARN because the daemon's default
                // level is `info` and a silent loss of a live VM's vsock
                // plane is exactly what 0089 forbids.
                tracing::warn!(
                    sandbox_id = %self.sandbox_id,
                    error = %e,
                    "macOS per-VM vsock listener accept loop closed"
                );
                return None;
            }
        };
        // SAFETY: `fd` is the accepted `OwnedFd`'s descriptor, whose
        // `into_raw_fd` transfers ownership exactly once and stops its Drop,
        // with no await before this adoption; on its own failure
        // `from_owned_vsock_fd` has already closed it.
        let conn = unsafe { Connection::from_owned_vsock_fd(fd, self.cid) };
        Some(conn.map_err(|e| SandboxError::Backend(format!("wrap vsock fd: {e}"))))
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
/// listener is per-VM, so no per-connection attribution lookup is needed.
/// The loop ends when its owner
/// aborts it (`AcceptTasks`; the `Err` arm is the type's totality, see
/// [`run_vsock_listener_loop`]).
async fn run_egress_listener_loop(
    mut listener: Listener,
    egress: Arc<EgressProxy>,
    sandbox_id: SandboxId,
) {
    loop {
        let conn = match listener.accept().await {
            Ok(c) => c,
            Err(e) => {
                // future/0089: unreachable while the `Listener` lives (see
                // the control loop); WARN so the exit is never silent.
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "macOS per-VM egress listener accept loop closed"
                );
                break;
            }
        };
        let Some(permit) = egress.try_acquire_connection() else {
            drop(conn);
            continue;
        };
        let fd = conn.into_raw_fd();
        // SAFETY: `fd` is the `OwnedFd` `Listener::accept` handed over, whose
        // `into_raw_fd` transfers ownership exactly once. `from_owned_raw_fd`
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
/// The loop owns the handle; when its owner aborts it (`AcceptTasks`, on
/// destroy or the supervisor's close) the handle drops and the daemon-side
/// server for this sandbox drains. Push failures mean the daemon side is
/// gone (shutdown) — the stream is dropped and the guest sees a closed
/// connection.
async fn run_inference_listener_loop(
    mut listener: Listener,
    handle: InferenceChannelHandle,
    sandbox_id: SandboxId,
) {
    loop {
        let conn = match listener.accept().await {
            Ok(c) => c,
            Err(e) => {
                // future/0089: unreachable while the `Listener` lives (see
                // the control loop); WARN so the exit is never silent.
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "macOS per-VM inference listener accept loop closed"
                );
                break;
            }
        };
        let fd = conn.into_raw_fd();
        // SAFETY: `fd` is the `OwnedFd` `Listener::accept` handed over, whose
        // `into_raw_fd` transfers ownership exactly once. `from_owned_raw_fd`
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
/// Linux loop's wording. The loop owns the handle; its owner (`AcceptTasks`)
/// aborts it when destroy or the supervisor drops the entry, dropping the
/// handle and cancelling every accepted connection.
async fn run_agent_listener_loop(
    mut listener: Listener,
    handle: crate::agent::AgentChannelHandle,
    sandbox_id: SandboxId,
) {
    let mut warned = false;
    loop {
        let conn = match listener.accept().await {
            Ok(c) => c,
            Err(e) => {
                // future/0089: unreachable while the `Listener` lives (see
                // the control loop); WARN so the exit is never silent.
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "macOS per-VM agent listener accept loop closed"
                );
                break;
            }
        };
        let fd = conn.into_raw_fd();
        // SAFETY: `fd` is the `OwnedFd` `Listener::accept` handed over, whose
        // `into_raw_fd` transfers ownership exactly once. `from_owned_raw_fd`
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
    use std::os::unix::net::UnixStream;
    use std::time::Duration as StdDuration;
    use tempfile::TempDir;

    /// owed/release-readiness/t9/172 and t9/174: a guest's start line reaches proxd's
    /// log without the nonce and the env values, and neither a bad byte nor a long
    /// line ends the reading.
    #[test]
    fn the_console_is_logged_without_the_start_values() {
        use super::super::cmdline::console_rig::{self, Log};
        let dir = TempDir::new().unwrap();
        let console = dir.path().join("console");
        std::fs::write(&console, console_rig::console()).unwrap();
        let (log, _guard) = Log::of_this_thread();
        log_console(
            std::fs::File::open(&console).unwrap(),
            SandboxId(uuid::Uuid::new_v4()),
        );
        log.assert_holds(1, 1);
    }

    /// `build_vm` produces a valid AVF configuration from a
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
            kind_requested: SandboxKindRequest::NativeVm,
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
        match NativeMacOsVmBackend::build_vm(
            "build_vm_config_validates_with_minimal_inputs",
            &spec,
            &kernel,
            &initrd,
            &rootdisk,
            cmdline,
            &[],
            &[],
            None,
        ) {
            Ok((vm, console, effective)) => {
                use std::os::fd::AsRawFd;

                // 1500 millicores → 2 whole cores → 2000 effective.
                assert_eq!(effective, 2000);
                let console_output = console.into_file();
                let fd = console_output.as_raw_fd();
                assert_fd_open(fd);
                // create retains this owner while it awaits registration and
                // start. Dropping such an unpolled future must close it too.
                let cancelled_create = async move {
                    std::future::pending::<()>().await;
                    drop((vm, console_output));
                };
                drop(cancelled_create);
                assert_fd_closed(
                    fd,
                    "the console output must remain owned before create is polled",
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
    /// production path hands it the fd `proxenos_avf`'s `Listener::accept` returned) — a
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

    /// A caller's timeout does not cancel the start: the start task keeps the
    /// future, the real completion still arrives, and the rollback runs AFTER
    /// it, never beside it (R23's ownership half; its lock half retired with
    /// `proxenos-avf`'s per-call completion, ruling rr-avf-binding-spike-9).
    #[tokio::test]
    async fn a_timed_out_start_still_completes_and_rolls_back() {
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
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let completed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let completed_by_start = Arc::clone(&completed);
        let rollback_done = Arc::new(tokio::sync::Notify::new());
        let rollback_signal = Arc::clone(&rollback_done);
        let (result, disposition) = spawn_owned_start(
            async move {
                let _ = release_rx.await;
                completed_by_start.store(true, Ordering::SeqCst);
            },
            async move {
                rollback_backend
                    .rollback_pre_start_registrations(sandbox_id, cid)
                    .await;
                rollback_signal.notify_one();
            },
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(20), result)
                .await
                .is_err()
        );
        disposition.send(StartDisposition::Rollback).unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(30), rollback_done.notified())
                .await
                .is_err(),
            "the rollback must wait for the start's real completion"
        );
        assert!(
            backend
                .teardown_snapshot(sandbox_id)
                .await
                .pending_client_files,
            "nothing is rolled back while the start is still running"
        );

        release_tx.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), rollback_done.notified())
            .await
            .unwrap();
        assert!(
            completed.load(Ordering::SeqCst),
            "the start ran to completion"
        );
        assert!(
            !backend
                .teardown_snapshot(sandbox_id)
                .await
                .pending_client_files,
            "the rollback after a timed-out start must discard queued client files"
        );
    }

    /// `ActiveVm`'s construction (ruling rr-avf-port-s1-6): dropping the owner
    /// of the accept loops aborts every loop, so whatever a loop holds — its
    /// `Listener`, and through it the VM — is released by the drop alone, on
    /// every exit path. Each stand-in loop holds one end of a socketpair and
    /// never returns; the other end reads EOF once the loop is gone. Abort is
    /// asynchronous (the runtime drops the task at its next poll), so the
    /// observation is bounded, not immediate.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dropping_the_accept_tasks_aborts_every_loop() {
        use std::io::{ErrorKind, Read as _};

        let mut peers = Vec::new();
        let mut accept = super::super::AcceptTasks::new();
        for _ in 0..4 {
            let (peer, held) = UnixStream::pair().unwrap();
            peer.set_nonblocking(true).unwrap();
            accept.spawn(async move {
                let _held = held;
                std::future::pending::<()>().await;
            });
            peers.push(peer);
        }
        tokio::task::yield_now().await;
        for peer in &mut peers {
            assert!(
                matches!(peer.read(&mut [0u8; 1]), Err(e) if e.kind() == ErrorKind::WouldBlock),
                "a running loop holds its end"
            );
        }

        drop(accept);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        for (i, peer) in peers.iter_mut().enumerate() {
            loop {
                match peer.read(&mut [0u8; 1]) {
                    Ok(0) => break,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        assert!(
                            tokio::time::Instant::now() < deadline,
                            "loop {i} still holds its end after the owner dropped"
                        );
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                    other => panic!("loop {i}: unexpected peer state: {other:?}"),
                }
            }
        }
    }

    /// The late half of a stop whose dispatch outlived its budget: the
    /// dispatch task is awaited on, and `late_sent` is set iff it returns
    /// `Ok` — a stop that went out late is the daemon's own; one that failed
    /// or panicked is not. The dispatch is a blocking stand-in released by
    /// the test.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_late_dispatch_sets_late_sent_only_on_ok() {
        // `None` is a dispatch that panics once released (a `JoinError`).
        for (answer, expected) in [
            (Some(Ok(())), true),
            (Some(Err(AvfError::DispatchTimedOut)), false),
            (
                Some(Err(AvfError::Refused {
                    state: proxenos_avf::VmState::Stopped,
                })),
                false,
            ),
            (None, false),
        ] {
            let (release, gate) = std::sync::mpsc::channel::<Option<Result<(), AvfError>>>();
            let dispatch = tokio::task::spawn_blocking(move || {
                gate.recv()
                    .unwrap()
                    .unwrap_or_else(|| panic!("the dispatch panicked (a pin's row)"))
            });
            let late_sent = Arc::new(std::sync::atomic::AtomicBool::new(false));
            late_upgrade(SandboxId(Uuid::new_v4()), dispatch, {
                let late_sent = Arc::clone(&late_sent);
                move || async move { late_sent.store(true, Ordering::Release) }
            });
            tokio::time::sleep(Duration::from_millis(20)).await;
            assert!(
                !late_sent.load(Ordering::Acquire),
                "nothing is sent before the dispatch returns"
            );
            release.send(answer).unwrap();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            while late_sent.load(Ordering::Acquire) != expected {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "late_sent should read {expected}"
                );
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            // Give a wrong `true` time to appear on the negative rows.
            tokio::time::sleep(Duration::from_millis(20)).await;
            assert_eq!(late_sent.load(Ordering::Acquire), expected);
        }
    }

    /// The stop's pure classification (#796's third delta, finding 2): a
    /// `Refused` whose state is `Stopped` is the guard's observation of a
    /// VM already stopped — confirmed, not ours; every other answer is
    /// unconfirmed with `AvfError::sent`'s attribution, a `Refused` on any
    /// other state included. Only the handler's own error reads
    /// `answered_error` (owed/release-readiness/t11/06).
    ///
    /// Discrimination: with `answered_error` never set, the framework row fails.
    #[test]
    fn classify_stop_error_table() {
        use super::super::vm_supervisor_task::StopOutcome;
        use proxenos_avf::VmState;
        let refused = |state| AvfError::Refused { state };
        let cases: [(&str, AvfError, Result<StopOutcome, bool>); 9] = [
            (
                "refused: Stopped",
                refused(VmState::Stopped),
                Ok(StopOutcome::ObservedStopped),
            ),
            ("refused: Error", refused(VmState::Error), Err(false)),
            ("refused: Running", refused(VmState::Running), Err(false)),
            ("refused: Stopping", refused(VmState::Stopping), Err(false)),
            ("refused: Starting", refused(VmState::Starting), Err(false)),
            ("threw", AvfError::Threw { detail: "x".into() }, Err(false)),
            ("dispatch timed out", AvfError::DispatchTimedOut, Err(false)),
            ("handler timed out", AvfError::HandlerTimedOut, Err(true)),
            (
                "framework",
                AvfError::Framework { detail: "x".into() },
                Err(true),
            ),
        ];
        for (what, error, want) in cases {
            let message = error.to_string();
            match (classify_stop_error(error), want) {
                (Ok(got), Ok(want)) => assert_eq!(got, want, "{what}"),
                (Err(failure), Err(sent)) => {
                    assert_eq!(failure.sent, sent, "{what}: sent");
                    assert_eq!(
                        failure.answered_error,
                        what == "framework",
                        "{what}: answered with an error"
                    );
                    assert_eq!(failure.message, format!("avf stop: {message}"), "{what}");
                }
                (got, want) => panic!("{what}: got {got:?}, want {want:?}"),
            }
        }
        let lost = classify_stop_error(AvfError::CompletionLost).unwrap_err();
        assert!(lost.sent, "a lost completion was dispatched");
        assert!(!lost.answered_error, "a lost completion answered nothing");
    }

    /// `destroy()`'s reading of its stop (#796's third delta, findings 1 and
    /// 2): its own stop claims (`Ok(true)`) and leaves no hint; a VM found
    /// already stopped claims nothing (`Ok(false)`, the Firecracker peek
    /// rule) and leaves no hint; a failure is the error, and leaves the
    /// native-Linux hint on the gate iff the stop is known to have gone
    /// out, so the supervisor's later observation reads `Killed { 9 }` and
    /// not the guest's own exit. The destroy's record goes with the hint,
    /// except when AVF answered the stop with an error: then nothing says the
    /// stop did anything (owed/release-readiness/t11/06).
    ///
    /// Discrimination: with an answered error treated as any sent failure, its
    /// row reads the destroy's record.
    #[test]
    fn record_destroy_stop_table() {
        use super::super::vm_supervisor_task::{StopFailure, StopOutcome};
        let failure = |sent: bool, answered_error: bool| StopFailure {
            sent,
            answered_error,
            message: "avf stop: scripted".into(),
        };
        // (what, the stop's outcome, the close's claim, the hint left, the
        // destroy's record left)
        type Row = (
            &'static str,
            Result<StopOutcome, StopFailure>,
            Option<bool>,
            bool,
            bool,
        );
        let cases: [Row; 5] = [
            (
                "stopped: claim",
                Ok(StopOutcome::Stopped),
                Some(true),
                false,
                false,
            ),
            (
                "observed stopped: no claim",
                Ok(StopOutcome::ObservedStopped),
                Some(false),
                false,
                false,
            ),
            ("failed, sent", Err(failure(true, false)), None, true, true),
            (
                "failed, sent, answered with an error",
                Err(failure(true, true)),
                None,
                true,
                false,
            ),
            (
                "failed, not sent",
                Err(failure(false, false)),
                None,
                false,
                false,
            ),
        ];
        for (what, outcome, claim, hint, named) in cases {
            let gate = ExitGate::default();
            let record = DestroyRecord {
                authorizing_capability: "cap-1".into(),
                reason: "operator".into(),
            };
            let got = record_destroy_stop(&gate, Some(record.clone()), outcome);
            assert_eq!(got.as_ref().ok().copied(), claim, "{what}");
            if let Err(e) = got {
                assert_eq!(e.to_string(), "backend error: avf stop: scripted", "{what}");
            }
            assert_eq!(
                gate.destroy_signalled.load(Ordering::Acquire),
                hint,
                "{what}: the hint"
            );
            assert_eq!(
                gate.destroy_record(),
                named.then_some(&record),
                "{what}: the record"
            );
            assert!(
                !gate.destroy_owns_cleanup.load(Ordering::Acquire),
                "{what}: the hint decides nothing about ownership"
            );
        }
    }

    /// #796's fourth delta, finding 2: a late flag store waits for the
    /// cleanup mutex — while a close holds it, the store has not happened;
    /// once released, it has. Both late closures (the supervisor's
    /// `late_sent`, destroy's `destroy_signalled`) go through this helper.
    #[tokio::test]
    async fn a_late_store_waits_for_the_cleanup_mutex() {
        let gate = Arc::new(ExitGate::default());
        let stored = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let held = gate.cleanup_in_progress.lock().await;
        let task = tokio::spawn({
            let gate = Arc::clone(&gate);
            let stored = Arc::clone(&stored);
            store_under_gate(gate, move || stored.store(true, Ordering::Release))
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(
            !stored.load(Ordering::Acquire),
            "the store waits while a close holds the mutex"
        );
        drop(held);
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the store runs once the mutex is free")
            .unwrap();
        assert!(stored.load(Ordering::Acquire));
    }

    /// owed/release-readiness/t11/06: a dispatch that outlived destroy's
    /// budget and then went out leaves that destroy's record with the hint.
    ///
    /// Discrimination: with the late store passing no record, the record
    /// reads `None`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_late_destroy_dispatch_leaves_the_destroys_record() {
        let gate = Arc::new(ExitGate::default());
        let record = DestroyRecord {
            authorizing_capability: "cap-1".into(),
            reason: "operator".into(),
        };
        let (release, answer) = std::sync::mpsc::channel::<Result<(), AvfError>>();
        let dispatch = tokio::task::spawn_blocking(move || answer.recv().unwrap());
        late_upgrade(SandboxId(Uuid::new_v4()), dispatch, {
            let (gate, record) = (Arc::clone(&gate), record.clone());
            move || mark_late_destroy_signalled(gate, Some(record))
        });
        assert_eq!(gate.destroy_record(), None, "nothing has gone out yet");
        release.send(Ok(())).unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            while !gate.destroy_signalled.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the late dispatch leaves the hint");
        assert_eq!(gate.destroy_record(), Some(&record));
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
        // future/0214: so is the egress notice's slot.
        backend
            .control
            .pending_egress_notices
            .write()
            .await
            .insert(sandbox_id, crate::egress::EgressNotice::slot().1);
        assert!(
            backend
                .teardown_snapshot(sandbox_id)
                .await
                .pending_egress_notices
        );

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
    /// in the attribution table is rejected.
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
            egress: wiring
                .egress
                .then(|| Arc::new(EgressProxy::new(capabilities, audit, sandbox_store))),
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
            kind_requested: SandboxKindRequest::NativeVm,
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
                    None,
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
                None,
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
                    None,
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
    /// not duplicated); without it, neither is injected and a caller literal passes through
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
                None,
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
                None,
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
                None,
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
                    None,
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
                    None,
                ),
                &format!("{label}, unresolved"),
                "set ssh_agent_socket",
            );
        }
        unavailable(
            ready.plan_create(
                SandboxId(Uuid::new_v4()),
                &plan_spec(vec![agent_mount(false)], NetworkingMode::None, vec![]),
                None,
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
                None,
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
                    None,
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
                None,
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
                None,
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
                None,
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
    /// channel, from this backend's operator sources.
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
            .plan_create(id, &plan_spec(vec![], NetworkingMode::None, vec![]), None)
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
                None,
            )
            .unwrap();
        assert_eq!(run_dir_token(&plan), expected(1));
        assert!(plan.mount_tokens[0].starts_with("proxenos.tmpfs.0=/scratch:"));
        assert_eq!(plan.mount_tokens.len(), 2);

        // DnsAllowList without the agent: both files, no IdentityAgent.
        let plan = backend
            .plan_create(id, &plan_spec(vec![], dns_allow_list(), vec![]), None)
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
                None,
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
                None,
            )
            .unwrap();
        assert_eq!(run_dir_token(&plan), expected(0));
        assert!(plan.client_files.is_none());
    }

    /// Who creates in a test of the create door.
    struct DoorRig {
        backend: Arc<NativeMacOsVmBackend>,
        pool: sqlx::SqlitePool,
        capabilities: CapabilityEngineImpl,
        user: UserId,
        session: SessionId,
        cap: CapabilityId,
    }

    impl DoorRig {
        async fn new(tmp: &TempDir) -> Self {
            use proxenos_capabilities::{CapabilityBinding, CapabilityGrant};
            use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};

            let (backend, pool) = test_env_with_pool(tmp).await;
            let identity = SqliteIdentityStore::new(pool.clone(), backend.audit.clone());
            let user = identity
                .get_or_create_local_user(OsUserInfo {
                    uid_or_sid: "1000".into(),
                    username: "create-door-test".into(),
                    display_name: "Create door test".into(),
                })
                .await
                .unwrap();
            let session = identity
                .open_session(
                    &user,
                    ClientInfo {
                        name: "create-door-test".into(),
                        version: "0".into(),
                        host: "localhost".into(),
                    },
                )
                .await
                .unwrap();
            let capabilities = CapabilityEngineImpl::new(pool.clone(), backend.audit.clone());
            let cap = capabilities
                .issue(
                    CapabilityGrant::sandbox_lifecycle_all(),
                    CapabilityBinding::Session(session.id),
                    user.id,
                    session.id,
                    None,
                    "test.create_door".into(),
                )
                .await
                .unwrap();
            Self {
                backend,
                pool,
                capabilities,
                user: user.id,
                session: session.id,
                cap: cap.id,
            }
        }

        async fn pass(&self) -> CapabilityCheckPass {
            use proxenos_capabilities::{CapabilityGrant, CheckContext};
            self.capabilities
                .check(
                    self.cap,
                    &CapabilityGrant::sandbox_lifecycle_all(),
                    CheckContext {
                        calling_task: None,
                        calling_session: Some(self.session),
                        calling_sandbox: None,
                        operation_summary: "test.create".into(),
                    },
                )
                .await
                .unwrap()
        }

        async fn create(
            &self,
            pass: CapabilityCheckPass,
            mounts: Vec<Mount>,
        ) -> Result<Sandbox, SandboxError> {
            self.backend
                .create(
                    pass,
                    plan_spec(mounts, NetworkingMode::None, vec![]),
                    self.user,
                    None,
                    self.session,
                    crate::EgressCapabilities::default(),
                )
                .await
        }
    }

    /// The backend looks at each shared folder itself: a link in the path is refused
    /// by name, before an identity is taken or a harness image is made.
    #[tokio::test]
    async fn avf_create_refuses_a_link_that_took_a_shared_folders_place() {
        let tmp = TempDir::new().unwrap();
        let at = std::fs::canonicalize(tmp.path()).unwrap();
        std::fs::create_dir(at.join("beside")).unwrap();
        std::os::unix::fs::symlink(at.join("beside"), at.join("link")).unwrap();
        let rig = DoorRig::new(&tmp).await;
        let initial_cid = rig.backend.next_cid.load(Ordering::Relaxed);
        let image = at.join("harness_image");

        let result = rig
            .create(
                rig.pass().await,
                vec![
                    Mount::Bind {
                        host: at.join("link"),
                        guest: "/workspace".into(),
                        readonly: false,
                    },
                    Mount::HarnessImage {
                        image: image.clone(),
                        guest: "/harness".into(),
                    },
                ],
            )
            .await;
        let expected = proxenos_ipc::resolve_shared_path(&at.join("link"))
            .unwrap_err()
            .to_string();
        assert!(
            matches!(result, Err(SandboxError::InvalidSpec(ref message)) if *message == expected),
            "{result:?}"
        );
        assert!(!image.exists(), "no harness image was made");
        assert_eq!(rig.backend.next_cid.load(Ordering::Relaxed), initial_cid);
    }

    /// owed/release-readiness/t11/18: the entry of a create that failed names who
    /// asked. The guest's root disk is not there, so the configuration cannot be
    /// built: no VM, and no AVF entitlement needed.
    #[tokio::test]
    async fn a_failed_creates_entry_names_who_asked() {
        use prost::Message;

        let tmp = TempDir::new().unwrap();
        let rig = DoorRig::new(&tmp).await;
        let task = TaskId(Uuid::new_v4());
        let result = rig
            .backend
            .create(
                rig.pass().await,
                plan_spec(vec![], NetworkingMode::None, vec![]),
                rig.user,
                Some(task),
                rig.session,
                crate::EgressCapabilities::default(),
            )
            .await;
        assert!(
            matches!(result, Err(SandboxError::Backend(_))),
            "{result:?}"
        );
        let failed = rig
            .backend
            .audit
            .query(proxenos_audit::AuditQuery {
                event_kind: Some("sandbox.create_failed".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(failed.len(), 1);
        let payload = SandboxCreateFailedPayload::decode(failed[0].payload.as_slice()).unwrap();
        assert_eq!(payload.reason, "avf_config_invalid");
        assert_eq!(
            (
                failed[0].actor_user,
                failed[0].actor_session,
                failed[0].actor_task
            ),
            (Some(rig.user), Some(rig.session), Some(task))
        );
    }

    /// Drive the actual create door, without an AVF entitlement or an image.
    /// A plan-only test cannot observe identity allocation before validation.
    #[tokio::test]
    async fn avf_create_refuses_a_guest_path_before_allocating_identity() {
        use std::collections::BTreeSet;

        let tmp = TempDir::new().unwrap();
        let rig = DoorRig::new(&tmp).await;
        let (backend, pool) = (&rig.backend, &rig.pool);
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
                let pass = rig.pass().await;
                // Capability checks may audit; create's refusal must not.
                let audit_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_entries")
                    .fetch_one(pool)
                    .await
                    .unwrap();
                let result = rig.create(pass, vec![mount]).await;
                let expected =
                    super::super::check_guest_mount_path(std::path::Path::new(guest)).unwrap_err();
                assert!(
                    matches!(result, Err(SandboxError::InvalidSpec(ref message))
                        if message == &expected),
                    "{guest:?}: {result:?}"
                );
                let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sandboxes")
                    .fetch_one(pool)
                    .await
                    .unwrap();
                let audit_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_entries")
                    .fetch_one(pool)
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
                match backend.plan_create(id, &spec, None) {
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

    use super::super::vm_supervisor_task::{self as avf_supervisor, StopFailure, StopOutcome};
    use proxenos_avf::VmState;

    type StopAnswer = tokio::sync::oneshot::Sender<Result<StopOutcome, StopFailure>>;

    fn not_sent() -> StopFailure {
        StopFailure {
            sent: false,
            answered_error: false,
            message: "avf stop: can_stop=false (scripted)".into(),
        }
    }

    fn sent() -> StopFailure {
        StopFailure {
            sent: true,
            answered_error: false,
            message: "avf stop: timed out waiting for the dispatched stop to settle (scripted)"
                .into(),
        }
    }

    fn answered_with_an_error() -> StopFailure {
        StopFailure {
            sent: true,
            answered_error: true,
            message: "avf stop: the framework's error (scripted)".into(),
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
        state: Arc<std::sync::Mutex<VmState>>,
        /// How many times the supervisor read the VM's state.
        state_reads: Arc<std::sync::atomic::AtomicUsize>,
        /// The supervisor's late-dispatch flag: set by the test to script a
        /// dispatch that timed out and then returned `Ok`.
        late_sent: Arc<std::sync::atomic::AtomicBool>,
        stops: tokio::sync::mpsc::UnboundedReceiver<StopAnswer>,
        stops_tx: tokio::sync::mpsc::UnboundedSender<StopAnswer>,
    }

    impl AvfWallClockRig {
        async fn new(initial: VmState) -> Self {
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
                    crate::egress::EgressNotice::slot().0,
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
                late_sent: Arc::default(),
                stops,
                stops_tx,
            }
        }

        fn set_state(&self, state: VmState) {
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
            state: impl Fn() -> VmState + Send + Sync + 'static,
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
                    pending_egress_notices: self.backend.control.pending_egress_notices.clone(),
                    egress: Some(self.egress.clone()),
                    active_vms: self.backend.active_vms.clone(),
                    harness_image_flush_ids: None,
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
                Arc::clone(&self.late_sent),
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
            self.set_state(VmState::Stopped);
            let _ = answer.send(Ok(StopOutcome::Stopped));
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

        /// Waits for two more state reads. The counter ticks before its read,
        /// so the second tick proves the first of them finished, on the state
        /// the caller set before waiting.
        async fn two_reads_later(&self) {
            let reads = self.state_reads.load(Ordering::SeqCst);
            tokio::time::timeout(StdDuration::from_secs(10), async {
                while self.state_reads.load(Ordering::SeqCst) < reads + 2 {
                    tokio::time::sleep(StdDuration::from_millis(5)).await;
                }
            })
            .await
            .expect("the poll keeps reading while enforcing");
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

        /// The hint and record destroy leaves when its stop went out
        /// unconfirmed.
        fn leave_destroy_record(&self) -> DestroyRecord {
            let record = DestroyRecord {
                authorizing_capability: "cap-1".into(),
                reason: "operator".into(),
            };
            self.gate.mark_destroy_signalled(Some(record.clone()));
            record
        }

        /// The close the supervisor owns: `reason`, everything released, one
        /// terminal audit, `sandbox.unexpected_termination`.
        async fn assert_closed(&self, reason: TerminationReason) {
            self.assert_released(reason).await;
            assert_eq!(self.events("sandbox.unexpected_termination").await, 1);
            assert_eq!(self.events("sandbox.destroyed").await, 0);
        }

        async fn assert_released(&self, reason: TerminationReason) {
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
            let mut rig = AvfWallClockRig::new(VmState::Running).await;
            let supervisor = rig.spawn_supervisor(StdDuration::from_millis(20), avf_retry_fast);

            let first = rig.next_stop("the wall clock's first attempt").await;
            let failure = failure();
            let what = format!("after a failed stop (sent: {})", failure.sent);
            first.send(Err(failure)).unwrap();
            let retry = rig
                .next_stop("the supervisor must retry an unconfirmed stop")
                .await;
            rig.assert_retained(&what).await;

            rig.set_state(VmState::Stopped);
            retry.send(Ok(StopOutcome::Stopped)).unwrap();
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
        let mut rig = AvfWallClockRig::new(VmState::Running).await;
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
        VmState,
        [fn() -> StopFailure; 2],
        VmState,
        TerminationReason,
    );

    /// Ruling rr-avf-port-s1-5's late half, over the production loop: a
    /// wall-clock attempt whose dispatch timed out reads not sent, and a
    /// `Stopped` polled after it would be the guest's own — unless the
    /// dispatch then returns `Ok` (the queue un-stuck), which sets `late_sent`,
    /// and the same `Stopped` is the wall clock's. Both rows run the same
    /// script; only the flag differs.
    #[tokio::test]
    async fn a_dispatch_returning_after_its_timeout_labels_the_stopped_vm_the_wall_clocks() {
        for (late_ok, expected) in [
            (false, TerminationReason::Graceful),
            (true, TerminationReason::WallClockExceeded),
        ] {
            let mut rig = AvfWallClockRig::new(VmState::Running).await;
            let supervisor = rig.spawn_supervisor(StdDuration::from_millis(20), avf_retry_slow);

            let first = rig.next_stop("the wall clock's first attempt").await;
            let _ = first.send(Err(StopFailure {
                sent: false,
                answered_error: false,
                message: "avf stop: timed out before the stop was seen to be dispatched".into(),
            }));
            tokio::time::sleep(StdDuration::from_millis(50)).await;
            rig.assert_retained("after the dispatch timeout").await;

            // The queue un-sticks: the dispatch's own task reports the late
            // Ok (scripted here), and the VM then reads Stopped.
            rig.late_sent.store(late_ok, Ordering::Release);
            rig.set_state(VmState::Stopped);
            rig.wait_for_close().await;
            // The supervisor writes the row, then appends the audit: join it
            // before counting the audit, as every other rig test does.
            join_supervisor(supervisor).await;
            rig.assert_closed(expected.clone()).await;
            rig.assert_no_stop(StdDuration::from_millis(100)).await;
        }
    }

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
                VmState::Running,
                [not_sent, not_sent],
                VmState::Stopped,
                TerminationReason::Graceful,
            ),
            (
                "the first attempt was sent (sticky)",
                VmState::Running,
                [sent, not_sent],
                VmState::Stopped,
                TerminationReason::WallClockExceeded,
            ),
            (
                "a Paused VM started the stop",
                VmState::Paused,
                [sent, sent],
                VmState::Stopped,
                TerminationReason::BackendError("vm entered paused state unexpectedly".into()),
            ),
            (
                "the VM errored after a sent stop",
                VmState::Running,
                [sent, sent],
                VmState::Error,
                TerminationReason::BackendError("avf error state".into()),
            ),
            (
                "a Paused VM errored",
                VmState::Paused,
                [sent, sent],
                VmState::Error,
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

    /// #796's third delta, finding 2, over the production loop: a stop the
    /// guard refuses because the VM already reads `Stopped` is an
    /// observation, not the attempt's own stop — a `Stopped` read like any
    /// other (`exit_reason`): the guest's own (`Graceful`) when nothing was
    /// sent, the wall clock's when an earlier attempt sent a stop, and the
    /// Paused reason when a read saw the VM Paused (the fourth delta's finding
    /// 1: a paused guest stops nothing itself). Treating it as `Ok(Stopped)`
    /// would label a guest's own poweroff `WallClockExceeded` on the first
    /// row.
    #[tokio::test]
    async fn a_stop_refused_on_a_stopped_vm_records_the_observation_not_the_attempt() {
        enum Earlier {
            Nothing,
            SentAttempt,
            DestroyHint,
        }
        for (what, initial, earlier, want) in [
            (
                "nothing had gone out",
                VmState::Running,
                Earlier::Nothing,
                TerminationReason::Graceful,
            ),
            (
                "an earlier attempt sent a stop",
                VmState::Running,
                Earlier::SentAttempt,
                TerminationReason::WallClockExceeded,
            ),
            (
                "a Paused VM started the attempt",
                VmState::Paused,
                Earlier::Nothing,
                TerminationReason::BackendError("vm entered paused state unexpectedly".into()),
            ),
            // The ruled precedence on this arm too (rr-avf-port-s2-14 (2)):
            // the Paused reason outranks a destroy's hint — the anomaly a
            // host actor caused is the row's reason, and the event that
            // carries it stays `sandbox.unexpected_termination`.
            (
                "a Paused VM started the attempt and a destroy's stop had gone out",
                VmState::Paused,
                Earlier::DestroyHint,
                TerminationReason::BackendError("vm entered paused state unexpectedly".into()),
            ),
        ] {
            let mut rig = AvfWallClockRig::new(initial).await;
            let supervisor = rig.spawn_supervisor(StdDuration::from_millis(20), avf_retry_fast);
            let mut attempt = rig.next_stop(&format!("{what}: the first attempt")).await;
            match earlier {
                Earlier::Nothing => {}
                Earlier::SentAttempt => {
                    attempt.send(Err(sent())).unwrap();
                    attempt = rig.next_stop(&format!("{what}: the retry")).await;
                    rig.assert_retained(what).await;
                }
                // Not an attempt: destroy's unconfirmed sent stop leaves the
                // hint while this first attempt awaits its answer.
                Earlier::DestroyHint => {
                    rig.leave_destroy_record();
                }
            }
            // The guest stops itself between the re-read and the guard.
            rig.set_state(VmState::Stopped);
            attempt.send(Ok(StopOutcome::ObservedStopped)).unwrap();
            rig.wait_for_close().await;
            join_supervisor(supervisor).await;
            rig.assert_closed(want).await;
            rig.assert_no_stop(StdDuration::from_millis(200)).await;
        }
    }

    /// #796's third delta, finding 1, over the production loop: an
    /// unconfirmed `destroy()` whose stop is known to have gone out leaves
    /// `gate.destroy_signalled` (as `record_destroy_stop` stores it, or
    /// destroy's late-returning dispatch does), and the `Stopped` the poll
    /// then observes — before any wall clock — is recorded `Killed { 9 }`,
    /// not `Graceful`, and audited as that destroy, with its capability and
    /// reason (owed/release-readiness/t11/06), though the supervisor owns the
    /// row. The wall clock's own sent stop still outranks the hint (the
    /// precedence table).
    ///
    /// Discrimination: with the supervisor building
    /// `sandbox.unexpected_termination` unconditionally, no destroy is audited.
    #[tokio::test]
    async fn a_destroys_sent_stop_labels_the_vm_it_then_stops_killed() {
        let mut rig = AvfWallClockRig::new(VmState::Running).await;
        let supervisor = rig.spawn_supervisor(StdDuration::from_secs(30), avf_retry_fast);
        rig.assert_retained("before destroy's unconfirmed stop")
            .await;
        let record = rig.leave_destroy_record();
        rig.set_state(VmState::Stopped);
        rig.wait_for_close().await;
        join_supervisor(supervisor).await;
        rig.assert_released(TerminationReason::Killed { signal: 9 })
            .await;
        assert_eq!(rig.events("sandbox.unexpected_termination").await, 0);
        assert_eq!(
            super::super::destroyed_records(&rig.backend.audit).await,
            vec![record]
        );
        rig.assert_no_stop(StdDuration::from_millis(200)).await;
    }

    /// future/0238, the supervisor's side: a sandbox that ends by itself while
    /// the store refuses the terminal row leaves the row ACTIVE, and one ERROR
    /// says so. The terminal event is appended all the same.
    ///
    /// Discrimination: with the write's error dropped, no ERROR is logged.
    #[tokio::test]
    async fn a_supervisors_failed_row_write_says_so() {
        let rig = AvfWallClockRig::new(VmState::Running).await;
        crate::test_support::refuse_sandbox_row_updates(rig.backend.store.pool_for_test()).await;
        let events = Arc::new(crate::test_support::SandboxEvents::for_target(
            "proxenos_sandbox::backend",
        ));
        let _subscriber = tracing::subscriber::set_default(events.clone());
        let supervisor =
            rig.spawn_supervisor(StdDuration::from_secs(30), crate::test_support::row_retry);
        rig.set_state(VmState::Stopped);
        join_supervisor(supervisor).await;
        events.await_the_last_row_write(rig.sandbox_id).await;
        assert!(
            rig.row().await.sandbox.terminated_at.is_none(),
            "row ACTIVE"
        );
        assert_eq!(rig.events("sandbox.unexpected_termination").await, 1);
    }

    /// The close takes the egress policy away, asks for the entry, whose accept
    /// loops it then ends, and only then clears the sandbox's channel, which the
    /// control loop stores. There is no
    /// entry here (it needs a real VM): the live tests
    /// `a_guest_poweroff_is_observed_and_released` and
    /// `a_failed_row_write_after_an_observed_vm_stop_says_so` see the wait.
    #[tokio::test]
    async fn a_supervisor_removes_the_entry_before_the_channel() {
        let rig = AvfWallClockRig::new(VmState::Running).await;
        let supervisor =
            rig.spawn_supervisor(StdDuration::from_secs(30), crate::test_support::row_retry);
        crate::test_support::the_entry_goes_before_the_channel(
            &rig.backend.active_vms,
            &rig.backend.control,
            &rig.egress,
            rig.sandbox_id,
            async { rig.set_state(VmState::Stopped) },
        )
        .await;
        join_supervisor(supervisor).await;
    }

    /// A row that a new try writes has its terminal event in the audit log: the
    /// event that the log did not take goes first.
    #[tokio::test]
    async fn a_supervisors_late_row_waits_for_its_event() {
        for event_too in [true, false] {
            let rig = AvfWallClockRig::new(VmState::Running).await;
            let supervisor =
                rig.spawn_supervisor(StdDuration::from_secs(30), crate::test_support::row_retry);
            crate::test_support::a_row_waits_for_its_event(
                &rig.backend.store,
                &*rig.backend.audit,
                rig.sandbox_id,
                event_too,
                async { rig.set_state(VmState::Stopped) },
            )
            .await;
            join_supervisor(supervisor).await;
        }
    }

    /// future/0238, the supervisor's side: a terminal row that the store
    /// refuses once is written by a new try.
    #[tokio::test]
    async fn a_supervisor_writes_a_refused_row_later() {
        let rig = AvfWallClockRig::new(VmState::Running).await;
        let store = &rig.backend.store;
        crate::test_support::refuse_sandbox_row_updates(store.pool_for_test()).await;
        let supervisor =
            rig.spawn_supervisor(StdDuration::from_secs(30), crate::test_support::row_retry);
        rig.set_state(VmState::Stopped);
        let audit = &*rig.backend.audit;
        let reason =
            crate::test_support::a_row_is_written_late(store, audit, &rig.gate, rig.sandbox_id)
                .await;
        assert_eq!(reason, TerminationReason::Graceful);
        join_supervisor(supervisor).await;
    }

    /// owed/release-readiness/t11/06: a stop AVF answered with an error names
    /// nobody for the exit that follows, and does not keep a later destroy
    /// from being named: a destroy's or a create rollback's (`None`), over the
    /// production loop. The reason is `Killed { 9 }` in every row, from the hint.
    ///
    /// Discrimination: with the answered error storing its record, the first
    /// row audits destroy A; with it storing "no record", the rows with a
    /// destroy B audit none.
    #[tokio::test]
    async fn a_stop_answered_with_an_error_names_no_destroy_and_leaves_the_next_one_named() {
        let destroy = |capability: &str| DestroyRecord {
            authorizing_capability: capability.into(),
            reason: "operator".into(),
        };
        let (a, b) = (destroy("cap-a"), destroy("cap-b"));
        for (what, first, second) in [
            ("destroy A alone", Some(&a), None),
            ("destroy A, then destroy B", Some(&a), Some(&b)),
            ("a create rollback, then destroy B", None, Some(&b)),
        ] {
            let mut rig = AvfWallClockRig::new(VmState::Running).await;
            let supervisor = rig.spawn_supervisor(StdDuration::from_secs(30), avf_retry_fast);
            {
                let _guard = rig.gate.cleanup_in_progress.lock().await;
                let answered = Err(answered_with_an_error());
                record_destroy_stop(&rig.gate, first.cloned(), answered).unwrap_err();
                if let Some(second) = second {
                    record_destroy_stop(&rig.gate, Some(second.clone()), Err(sent())).unwrap_err();
                }
            }
            rig.set_state(VmState::Stopped);
            rig.wait_for_close().await;
            join_supervisor(supervisor).await;
            rig.assert_released(TerminationReason::Killed { signal: 9 })
                .await;
            assert_eq!(
                super::super::destroyed_records(&rig.backend.audit).await,
                second.cloned().into_iter().collect::<Vec<_>>(),
                "{what}"
            );
            assert_eq!(
                rig.events("sandbox.unexpected_termination").await,
                usize::from(second.is_none()),
                "{what}"
            );
            rig.assert_no_stop(StdDuration::from_millis(50)).await;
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
        let mut rig = AvfWallClockRig::new(VmState::Running).await;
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
        let mut rig = AvfWallClockRig::new(VmState::Running).await;
        let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let supervisor =
            rig.spawn_supervisor_over(StdDuration::from_millis(150), avf_retry_slow, move || {
                if reads.fetch_add(1, Ordering::SeqCst) + 1 >= 3 {
                    VmState::Paused
                } else {
                    VmState::Running
                }
            });
        let stop = rig.next_stop("the stop at the wall clock").await;
        stop.send(Ok(StopOutcome::Stopped)).unwrap();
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
        let mut rig = AvfWallClockRig::new(VmState::Paused).await;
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

    /// rr-avf-port-s3-1, option 1, U1: the poll saw `Paused` and the re-read
    /// under the gate then reads `Stopped`, so no attempt ever started. The
    /// Paused reason still stands, with or without a destroy's hint: destroy
    /// holds the cleanup mutex through its stop, so that hint can land exactly
    /// here. Before the ruling this row read `Graceful`, or `Killed { 9 }`. An
    /// `Error` at that re-read still outranks the pause.
    #[tokio::test]
    async fn a_reread_after_a_polled_pause_closes_the_row_by_the_order() {
        let paused = TerminationReason::BackendError("vm entered paused state unexpectedly".into());
        let error = TerminationReason::BackendError("avf error state".into());
        for (hint, reread, want) in [
            (false, VmState::Stopped, paused.clone()),
            (true, VmState::Stopped, paused),
            (true, VmState::Error, error),
        ] {
            let mut rig = AvfWallClockRig::new(VmState::Running).await;
            if hint {
                rig.leave_destroy_record();
            }
            let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let supervisor =
                rig.spawn_supervisor_over(StdDuration::from_secs(600), avf_retry_slow, move || {
                    if reads.fetch_add(1, Ordering::SeqCst) == 0 {
                        VmState::Paused
                    } else {
                        reread
                    }
                });
            rig.wait_for_close().await;
            join_supervisor(supervisor).await;
            rig.assert_closed(want).await;
            rig.assert_no_stop(StdDuration::from_millis(100)).await;
        }
    }

    /// rr-avf-port-s3-1, option 1, U2 at the poll: a wall-clock attempt failed,
    /// the poll then read `Paused` while enforcing (not terminal, the pace
    /// unchanged) and later `Stopped`. That read counts, and stays counted: a VM
    /// that reads `Running` again in between keeps the Paused reason.
    #[tokio::test]
    async fn a_pause_the_enforcing_poll_saw_outranks_the_wall_clock() {
        for (failure, resumed) in [
            (not_sent as fn() -> StopFailure, false),
            (sent, false),
            (not_sent, true),
            (sent, true),
        ] {
            let mut rig = AvfWallClockRig::new(VmState::Running).await;
            let supervisor = rig.spawn_supervisor(StdDuration::from_millis(20), avf_retry_slow);
            let first = rig.next_stop("the wall clock's first attempt").await;
            rig.set_state(VmState::Paused);
            first.send(Err(failure())).unwrap();
            rig.two_reads_later().await;
            if resumed {
                rig.set_state(VmState::Running);
                rig.two_reads_later().await;
            }
            rig.set_state(VmState::Stopped);
            rig.wait_for_close().await;
            join_supervisor(supervisor).await;
            rig.assert_closed(TerminationReason::BackendError(
                "vm entered paused state unexpectedly".into(),
            ))
            .await;
            rig.assert_no_stop(StdDuration::from_millis(100)).await;
        }
    }

    /// rr-avf-port-s3-1, option 1, U2 at the retry: a wall-clock attempt failed
    /// and ONLY the re-read under the gate saw `Paused`: after the failure the
    /// poll reads `Running`, sleeps its 100 ms, and the 50 ms retry's deadline
    /// fires first, so the next read is the re-read. Whether the guard then
    /// finds the VM `Stopped` or the handler answers, and whether or not the
    /// first attempt was sent, the row is the Paused reason. Before the ruling
    /// the guard's unsent row read `Graceful` on a paused VM. The clock is real:
    /// a runtime stalled past that 100 ms lets the poll see the pause first,
    /// which records the same reason.
    #[tokio::test]
    async fn a_pause_seen_at_the_retrys_reread_outranks_the_wall_clock() {
        use std::sync::atomic::AtomicUsize;
        for failure in [not_sent as fn() -> StopFailure, sent] {
            for answer in [StopOutcome::ObservedStopped, StopOutcome::Stopped] {
                let mut rig = AvfWallClockRig::new(VmState::Running).await;
                let reads = Arc::new(AtomicUsize::new(0));
                let paused_from = Arc::new(AtomicUsize::new(usize::MAX));
                let supervisor =
                    rig.spawn_supervisor_over(StdDuration::from_millis(20), avf_retry_fast, {
                        let reads = Arc::clone(&reads);
                        let paused_from = Arc::clone(&paused_from);
                        move || {
                            let read = reads.fetch_add(1, Ordering::SeqCst) + 1;
                            if read >= paused_from.load(Ordering::SeqCst) {
                                VmState::Paused
                            } else {
                                VmState::Running
                            }
                        }
                    });
                let first = rig.next_stop("the wall clock's first attempt").await;
                // The next read is the poll's; the one after it, the re-read's.
                paused_from.store(reads.load(Ordering::SeqCst) + 2, Ordering::SeqCst);
                first.send(Err(failure())).unwrap();
                let retry = rig.next_stop("the retry").await;
                retry.send(Ok(answer)).unwrap();
                rig.wait_for_close().await;
                join_supervisor(supervisor).await;
                rig.assert_closed(TerminationReason::BackendError(
                    "vm entered paused state unexpectedly".into(),
                ))
                .await;
                rig.assert_no_stop(StdDuration::from_millis(100)).await;
            }
        }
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

        /// Seed all five pending maps for `id`, as a create that has not yet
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
            control
                .pending_egress_notices
                .write()
                .await
                .insert(id, tokio::sync::watch::channel(None).1);
        }

        /// Which of the five pending maps still hold `id`.
        async fn pending(&self, id: SandboxId) -> [bool; 5] {
            let snap = self.backend.teardown_snapshot(id).await;
            [
                snap.pending_nonce,
                snap.pending_credentials,
                snap.pending_client_files,
                snap.pending_notices,
                snap.pending_egress_notices,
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
        assert_eq!(rig.pending(id).await, [false; 5]);
        assert!(rig.terminal_events().await.is_empty());
    }

    /// future/0155 + the #773 shape, live: the rollback forfeits all five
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
            .roll_back_failed_append(id, "refused", move |vm, gate| async move {
                *seen.lock().unwrap() = Some(rig_ref.pending(id).await);
                NativeMacOsVmBackend::stop_vm_async(id, &vm, &gate, None).await
            })
            .await;

        assert_eq!(err.to_string(), "backend error: audit append: refused");
        assert_eq!(
            *at_stop.lock().unwrap(),
            Some([false; 5]),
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
            .roll_back_failed_append(id, "refused", |_vm, gate| async move {
                // What `stop_vm_async` does on a sent failure, so the close's
                // wiring is pinned: the gate it hands the stop is the one the
                // registered entry (and its supervisor) holds.
                gate.mark_destroy_signalled(None);
                Err(SandboxError::Backend("stop timed out".into()))
            })
            .await;

        assert!(
            err.to_string()
                .contains(&format!("sandbox {id} may still be running")),
            "{err}"
        );
        {
            let active = rig.backend.active_vms.read().await;
            let entry = active.get(&id).expect("the entry is kept");
            assert!(
                entry.gate.destroy_signalled.load(Ordering::Acquire),
                "the stop was handed the registered entry's gate"
            );
        }
        assert_eq!(
            rig.only_row().await.sandbox.termination_reason,
            None,
            "row ACTIVE"
        );
        assert!(!rig.egress.is_registered(id).await, "egress released");
        assert_eq!(rig.pending(id).await, [false; 5]);
        assert!(rig.terminal_events().await.is_empty());

        rig.backend
            .destroy(rig.pass.clone(), id, "test cleanup".into())
            .await
            .expect("destroy still reaches the kept VM");
    }

    // ---- The port's live leak pins (option D, S2 commit 3) ---------------
    //
    // Each boots the real guest and then counts the process back to its
    // baseline: the descriptors the VM, its console and its listeners held,
    // the console drainer threads, and the crash reports the binary wrote.
    // Every bound below is stated in seconds and the measured value is printed
    // (`--nocapture`), so the first run under the mac-dev lock is the
    // measurement the commit message cites (ruling rr-avf-port-s2-1 (i)).

    /// The whole-process settle bound, in seconds, for a released VM's
    /// descriptors and drainer thread to be gone and for the supervisor to
    /// observe a stop it did not send: its poll sleeps 100 ms between reads,
    /// each read is one queue round trip, and the console reaches EOF only
    /// once the framework releases the VM.
    const LIVE_SETTLE_SECS: u64 = 10;

    /// Open descriptors of this process, less the sqlite pool's (`state.db`,
    /// its WAL and shm), which the pools open lazily and would otherwise
    /// move the baseline under the test. Everything a VM holds — the kernel,
    /// initrd and root disk the framework opens, the console pipe's ends,
    /// each accepted vsock connection's `dup` — is counted.
    fn open_descriptors() -> usize {
        const F_GETPATH: libc::c_int = 50;
        std::fs::read_dir("/dev/fd")
            .unwrap()
            .filter_map(|entry| {
                entry
                    .ok()?
                    .file_name()
                    .to_str()?
                    .parse::<libc::c_int>()
                    .ok()
            })
            .filter(|&fd| {
                let mut path = [0u8; 1024];
                // SAFETY: `F_GETPATH` writes at most `MAXPATHLEN` (1024) bytes,
                // NUL-terminated, into the buffer it is handed; `fd` came from
                // `/dev/fd`, and a descriptor closed meanwhile only makes the
                // call fail, which counts it (a conservative miss).
                let rc = unsafe { libc::fcntl(fd, F_GETPATH, path.as_mut_ptr()) };
                if rc < 0 {
                    return true;
                }
                let end = path.iter().position(|&b| b == 0).unwrap_or(path.len());
                let path = String::from_utf8_lossy(&path[..end]);
                !(path.ends_with("/state.db")
                    || path.ends_with("/state.db-wal")
                    || path.ends_with("/state.db-shm"))
            })
            .count()
    }

    /// This process's threads named `proxenos-vm-console-*` (the drainers),
    /// through libproc: `PROC_PIDLISTTHREADS` lists the thread ids and
    /// `PROC_PIDTHREADID64INFO` reads each one's `proc_threadinfo`. The two
    /// flavors are `sys/proc_info.h`'s 6 and 15 (not in libc 0.2.191).
    fn console_threads() -> usize {
        const PROC_PIDLISTTHREADS: libc::c_int = 6;
        const PROC_PIDTHREADID64INFO: libc::c_int = 15;
        let pid = std::process::id() as libc::c_int;
        let mut ids = vec![0u64; 4096];
        // SAFETY: the buffer is `ids.len() * 8` bytes of `u64`, which is what
        // the flavor writes (one 64-bit id per thread); the size passed is
        // its byte length.
        let written = unsafe {
            libc::proc_pidinfo(
                pid,
                PROC_PIDLISTTHREADS,
                0,
                ids.as_mut_ptr().cast(),
                (ids.len() * std::mem::size_of::<u64>()) as libc::c_int,
            )
        };
        assert!(written > 0, "proc_pidinfo(PROC_PIDLISTTHREADS) failed");
        let count = written as usize / std::mem::size_of::<u64>();
        ids.iter()
            .take(count)
            .filter(|&&tid| {
                // SAFETY: a zeroed `proc_threadinfo` is a valid value; the
                // flavor writes exactly one of them into the buffer whose
                // size it is handed, and `pth_name` is NUL-terminated by
                // the kernel (`MAXTHREADNAMESIZE` bytes).
                let mut info: libc::proc_threadinfo = unsafe { std::mem::zeroed() };
                let rc = unsafe {
                    libc::proc_pidinfo(
                        pid,
                        PROC_PIDTHREADID64INFO,
                        tid,
                        (&mut info as *mut libc::proc_threadinfo).cast(),
                        std::mem::size_of::<libc::proc_threadinfo>() as libc::c_int,
                    )
                };
                if rc <= 0 {
                    return false;
                }
                // SAFETY: `pth_name` is a NUL-terminated C string within the
                // struct (see above).
                let name = unsafe { std::ffi::CStr::from_ptr(info.pth_name.as_ptr()) };
                name.to_bytes().starts_with(b"proxenos-vm-console-")
            })
            .count()
    }

    /// Crash reports this binary wrote since `since` (`~/Library/Logs/
    /// DiagnosticReports/<process name>-*.ips`), by name.
    fn crash_reports(since: std::time::SystemTime) -> Vec<String> {
        let exe = std::env::current_exe().unwrap();
        let process = exe
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.split('-').next().unwrap_or(n).to_string())
            .unwrap();
        let Some(home) = std::env::var_os("HOME") else {
            return Vec::new();
        };
        let dir = PathBuf::from(home).join("Library/Logs/DiagnosticReports");
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        entries
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.metadata()
                    .and_then(|m| m.modified())
                    .map(|m| m >= since)
                    .unwrap_or(false)
            })
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(&process))
            .collect()
    }

    /// Poll `pred` every 50 ms until it holds or `bound` elapses; the time it
    /// took, or a panic naming `what` and the bound. The caller prints the
    /// time: the first live run is the measurement.
    async fn settle<F, Fut>(what: &str, bound: Duration, mut pred: F) -> Duration
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = bool>,
    {
        let started = std::time::Instant::now();
        loop {
            if pred().await {
                return started.elapsed();
            }
            assert!(
                started.elapsed() < bound,
                "{what}: not settled within {} s",
                bound.as_secs()
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The process baseline a live pin returns to.
    #[derive(Debug, PartialEq, Clone, Copy)]
    struct Baseline {
        descriptors: usize,
        console_threads: usize,
    }

    fn baseline() -> Baseline {
        Baseline {
            descriptors: open_descriptors(),
            console_threads: console_threads(),
        }
    }

    impl LiveRig {
        /// Put a [`crate::test_support::LoopEnd`] among the VM's accept loops.
        async fn watch_the_loops(
            &self,
            id: SandboxId,
        ) -> std::sync::mpsc::Receiver<crate::test_support::AtLoopEnd> {
            let egress = Some(self.egress.clone());
            let (end, told) =
                crate::test_support::LoopEnd::watch(&self.backend.control, egress, id).await;
            let mut active = self.backend.active_vms.write().await;
            active.get_mut(&id).unwrap().accept.spawn(end.run());
            told
        }

        /// Wait for the guest's hello (PRD § 4.5's 3 s, with slack for a
        /// cold framework), then the entry's VM.
        async fn wait_handshake(&self, test: &str, id: SandboxId) -> Arc<Vm> {
            let took = settle(
                &format!("{test}: handshake"),
                Duration::from_secs(15),
                || self.backend.has_live_control_channel(id),
            )
            .await;
            eprintln!("{test}: handshake after {} ms", took.as_millis());
            Arc::clone(&self.backend.active_vms.read().await[&id].vm)
        }

        /// Settle the process back to `base` and return how long it took.
        async fn settle_to(&self, what: &str, base: Baseline) -> Duration {
            settle(what, Duration::from_secs(LIVE_SETTLE_SECS), || {
                std::future::ready(baseline() == base)
            })
            .await
        }

        /// Wait for `id`'s row to close and return its reason and the wait.
        async fn wait_row_closed(
            &self,
            what: &str,
            id: SandboxId,
        ) -> (TerminationReason, Duration) {
            let took = settle(what, Duration::from_secs(LIVE_SETTLE_SECS), || async {
                self.row(id).await.sandbox.termination_reason.is_some()
            })
            .await;
            (self.row(id).await.sandbox.termination_reason.unwrap(), took)
        }

        async fn row(&self, id: SandboxId) -> SandboxRecord {
            self.store
                .list_sandboxes(self.user, true)
                .await
                .unwrap()
                .into_iter()
                .find(|r| r.sandbox.id == id)
                .expect("the row exists")
        }
    }

    /// `future/0323` by construction, live: twenty create → handshake →
    /// destroy cycles leave the process at its baseline — no descriptor, no
    /// `proxenos-vm-console-*` thread, no crash report — within
    /// `LIVE_SETTLE_SECS` each. The slowest `Vm::state` round trip of ten per
    /// cycle is printed (t13/40's measurement) with the longest settle.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn twenty_cycles_leave_no_descriptor_thread_or_crash_report() {
        let test = "twenty_cycles_leave_no_descriptor_thread_or_crash_report";
        let Some(rig) = live_rig(test, false).await else {
            return;
        };
        let since = std::time::SystemTime::now();
        // One warm-up cycle before the baseline, so a first-VM residue (had
        // the framework kept one for the process's life) would not read as a
        // leak. The first run measured none: the four other live pins take
        // their baseline before their first VM and return to it exactly.
        let warm = rig.create().await;
        assert_signed(test, &warm);
        let warm = warm.expect("warm-up create").id;
        rig.wait_handshake(test, warm).await;
        rig.backend
            .destroy(rig.pass.clone(), warm, "warm-up".into())
            .await
            .expect("warm-up destroy");
        settle(
            &format!("{test}: warm-up"),
            Duration::from_secs(LIVE_SETTLE_SECS),
            || std::future::ready(console_threads() == 0),
        )
        .await;
        let base = baseline();

        let mut slowest_state = Duration::ZERO;
        let mut longest_settle = Duration::ZERO;
        for cycle in 0..20 {
            let id = rig.create().await.expect("create").id;
            let vm = rig.wait_handshake(test, id).await;
            for _ in 0..10 {
                let vm = Arc::clone(&vm);
                let took = tokio::task::spawn_blocking(move || {
                    let started = std::time::Instant::now();
                    let state = vm.state();
                    (state, started.elapsed())
                })
                .await
                .unwrap();
                assert_eq!(took.0, VmState::Running, "cycle {cycle}");
                slowest_state = slowest_state.max(took.1);
            }
            drop(vm);
            rig.backend
                .destroy(rig.pass.clone(), id, "cycle".into())
                .await
                .expect("destroy");
            let took = rig.settle_to(&format!("{test}: cycle {cycle}"), base).await;
            longest_settle = longest_settle.max(took);
        }
        eprintln!(
            "{test}: slowest Vm::state() {} µs over 200 reads; longest settle {} µs (bound {} s); \
             baseline {base:?}",
            slowest_state.as_micros(),
            longest_settle.as_micros(),
            LIVE_SETTLE_SECS
        );
        assert_eq!(
            crash_reports(since),
            Vec::<String>::new(),
            "no crash report"
        );
        assert_eq!(rig.backend.active_vms.read().await.len(), 0);
    }

    /// R4, live: two creates in flight at once (the start lock retired with
    /// the per-call completion) both handshake, both destroy, and the
    /// process returns to baseline.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn two_concurrent_creates_both_handshake_and_release() {
        let test = "two_concurrent_creates_both_handshake_and_release";
        let Some(rig) = live_rig(test, false).await else {
            return;
        };
        let since = std::time::SystemTime::now();
        let base = baseline();
        let (a, b) = tokio::join!(rig.create(), rig.create());
        assert_signed(test, &a);
        assert_signed(test, &b);
        let (a, b) = (a.expect("create a").id, b.expect("create b").id);
        assert_ne!(a, b);
        let (va, vb) = tokio::join!(rig.wait_handshake(test, a), rig.wait_handshake(test, b));
        drop((va, vb));
        let (da, db) = tokio::join!(
            rig.backend.destroy(rig.pass.clone(), a, "test".into()),
            rig.backend.destroy(rig.pass.clone(), b, "test".into())
        );
        da.expect("destroy a");
        db.expect("destroy b");
        let took = rig.settle_to(test, base).await;
        eprintln!("{test}: settled in {} µs", took.as_micros());
        assert_eq!(crash_reports(since), Vec::<String>::new());
        let rows = rig.store.list_sandboxes(rig.user, true).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .all(|r| r.sandbox.termination_reason
                    == Some(TerminationReason::Killed { signal: 9 }))
        );
    }

    /// future/0238, live: a destroy whose terminal-row write fails after the
    /// observed stop says so, with one ERROR, and leaves the row ACTIVE with no
    /// entry. Live because the close stops a real VM.
    #[tokio::test]
    async fn a_failed_row_write_after_an_observed_vm_stop_says_so() {
        let test = "a_failed_row_write_after_an_observed_vm_stop_says_so";
        let Some(rig) = live_rig(test, false).await else {
            return;
        };
        let result = rig.create().await;
        assert_signed(test, &result);
        let id = result.expect("create").id;
        drop(rig.wait_handshake(test, id).await);
        let loops = rig.watch_the_loops(id).await;
        crate::test_support::refuse_sandbox_row_updates(rig.store.pool_for_test()).await;
        let events = Arc::new(crate::test_support::SandboxEvents::for_target(
            "proxenos_sandbox::backend",
        ));
        let _subscriber = tracing::subscriber::set_default(events.clone());
        let err = rig
            .backend
            .destroy(rig.pass.clone(), id, "test".into())
            .await
            .expect_err("the row write was refused")
            .to_string();
        assert!(
            err.contains("is stopped but its terminal row could not be written"),
            "{err}"
        );
        assert_eq!(events.row_write_errors(id), 1);
        assert!(
            loops.try_recv().unwrap().channel,
            "destroy waits for the loops"
        );
        assert!(
            rig.row(id).await.sandbox.terminated_at.is_none(),
            "row ACTIVE"
        );
        assert!(!rig.backend.active_vms.read().await.contains_key(&id));
        assert!(rig.terminal_events().await.is_empty());
    }

    /// Exit-path construction, live: an install that fails AFTER the control
    /// listener is in place (the egress port, armed through the test seam)
    /// rolls the started VM back and releases everything — the control
    /// listener dropped on the way out, the VM stopped, the console drained,
    /// no row, no entry — and the create reports the port's own reason.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_failed_install_after_the_control_listener_releases_everything() {
        let test = "a_failed_install_after_the_control_listener_releases_everything";
        let Some(rig) = live_rig(test, false).await else {
            return;
        };
        let since = std::time::SystemTime::now();
        let base = baseline();
        *rig.backend.fail_install.lock().unwrap() = Some(NativeMacOsVmBackend::EGRESS_VSOCK_PORT);
        let result = rig.create().await;
        assert_signed(test, &result);
        let err = result.expect_err("the egress install was refused");
        assert_eq!(
            err.to_string(),
            "backend error: avf egress listener install: a listener backlog cannot have a depth of 0"
        );
        assert!(
            rig.backend.fail_install.lock().unwrap().is_none(),
            "armed once"
        );
        let took = rig.settle_to(test, base).await;
        eprintln!("{test}: settled in {} µs", took.as_micros());
        assert!(rig.backend.active_vms.read().await.is_empty());
        assert!(
            rig.store
                .list_sandboxes(rig.user, true)
                .await
                .unwrap()
                .is_empty(),
            "the row is inserted after the installs"
        );
        let kinds: Vec<String> = rig
            .audit
            .query(proxenos_audit::AuditQuery::default())
            .await
            .unwrap()
            .into_iter()
            .map(|e| e.event_kind)
            .filter(|k| k.starts_with("sandbox."))
            .collect();
        assert_eq!(kinds, vec!["sandbox.create_failed".to_string()]);
        assert_eq!(crash_reports(since), Vec::<String>::new());
    }

    /// #796's second delta, finding 2, live: a stop whose `StopHandle` is
    /// dropped UNSETTLED (the dispatch returned, the caller gave up before the
    /// handler answered) is no observation — the row stays ACTIVE with its
    /// entry — and the supervisor's poll observes the stop the handler then
    /// performs, closes the row `Graceful` (no stop of its own was sent) and
    /// releases the entry; the process settles to baseline. The time from the
    /// drop to the close is the poll bound, measured and printed; the stated
    /// bound is `LIVE_SETTLE_SECS` (ruling rr-avf-port-s2-1 (i)).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_stop_whose_handle_is_dropped_unsettled_is_observed_and_released() {
        let test = "a_stop_whose_handle_is_dropped_unsettled_is_observed_and_released";
        let Some(rig) = live_rig(test, false).await else {
            return;
        };
        let since = std::time::SystemTime::now();
        let base = baseline();
        let result = rig.create().await;
        assert_signed(test, &result);
        let id = result.expect("create").id;
        rig.wait_handshake(test, id).await;

        // Observed INSIDE the stop closure, under the cleanup gate: once the
        // gate is released the supervisor's poll may observe the stop and
        // close the entry within its 100 ms, so an assertion after the
        // return would race the behaviour it pins.
        let dropped_at = Arc::new(std::sync::Mutex::new(None));
        let mark = Arc::clone(&dropped_at);
        let rig_ref = &rig;
        let err = rig
            .backend
            .roll_back_failed_append(id, "refused", move |vm, _gate| async move {
                let handle = tokio::task::spawn_blocking(move || vm.request_stop())
                    .await
                    .unwrap()
                    .expect("the stop dispatched");
                // Unsettled: the handler may not have run yet.
                drop(handle);
                *mark.lock().unwrap() = Some(std::time::Instant::now());
                assert!(
                    rig_ref.backend.active_vms.read().await.contains_key(&id),
                    "an unconfirmed stop keeps the entry for the supervisor"
                );
                Err(SandboxError::Backend("stop timed out".into()))
            })
            .await;
        // The entry's fate after the return is the supervisor's, so the
        // message says either "may still be running" or nothing.
        assert!(
            err.to_string()
                .starts_with("backend error: audit append: refused"),
            "{err}"
        );

        let (reason, _) = rig.wait_row_closed(&format!("{test}: row"), id).await;
        let observed_after = dropped_at.lock().unwrap().unwrap().elapsed();
        assert_eq!(
            reason,
            TerminationReason::Graceful,
            "no stop of the supervisor's was sent"
        );
        let took = rig.settle_to(test, base).await;
        eprintln!(
            "{test}: the supervisor observed the stop {} ms after the handle was dropped \
             (bound {} s); settled {} µs later",
            observed_after.as_millis(),
            LIVE_SETTLE_SECS,
            took.as_micros()
        );
        assert!(!rig.backend.active_vms.read().await.contains_key(&id));
        assert!(!rig.egress.is_registered(id).await);
        assert_eq!(
            rig.terminal_events().await,
            vec!["sandbox.unexpected_termination".to_string()]
        );
        assert_eq!(crash_reports(since), Vec::<String>::new());
    }

    /// Live, #796's third delta (finding 2, the Firecracker rule): a destroy
    /// that reaches a guest which has just powered itself off — inside the
    /// supervisor's 100 ms poll gap — is answered `Refused { Stopped }`,
    /// claims nothing (`Closed::ObservedStopped`) and returns `Ok` with the
    /// entry still present; the supervisor records the exit `Graceful` with
    /// one `sandbox.unexpected_termination` and no `sandbox.destroyed`. The
    /// pin goes through `destroy` itself, so its early return on the no-claim
    /// answer is what is pinned, and reads the arm one-sidedly: `Ok` with
    /// the entry still registered is the no-claim arm for certain (`NoEntry`
    /// needs the entry gone, `Claimed` removes it before returning); `Ok`
    /// with the entry gone is ambiguous (the poll won, or closed in between)
    /// and that sandbox is discarded. The window is a race the pin cannot
    /// force: the destroys start when `exec_in` returns (the control channel
    /// drops at the guest's death, ~4 s after the sysrq) and repeat every
    /// 5 ms; a destroy that lands on a still-running VM claims it
    /// (`sandbox.destroyed`, discarded too). Three sandboxes in all (the
    /// fourth delta's finding 5); the terminal events are read per attempt.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_destroy_that_finds_the_guest_stopped_hands_the_exit_to_its_supervisor() {
        let test = "a_destroy_that_finds_the_guest_stopped_hands_the_exit_to_its_supervisor";
        let Some(rig) = live_rig(test, false).await else {
            return;
        };
        let since = std::time::SystemTime::now();
        let base = baseline();
        let mut hit = false;
        for attempt in 1..=3 {
            let events_before = rig.terminal_events().await.len();
            let result = rig.create().await;
            assert_signed(test, &result);
            let id = result.expect("create").id;
            rig.wait_handshake(test, id).await;
            let asked = std::time::Instant::now();
            let report = rig
                .backend
                .exec_in(
                    rig.pass.clone(),
                    id,
                    ExecCommand {
                        argv: vec![
                            "sh".into(),
                            "-c".into(),
                            "echo o > /proc/sysrq-trigger".into(),
                        ],
                        env: vec![],
                        cwd: None,
                        stdin: None,
                        capture_stdout: false,
                        capture_stderr: false,
                        wall_time: Duration::from_secs(10),
                    },
                )
                .await;
            eprintln!("{test}: attempt {attempt}: exec returned {report:?}");

            // Destroy until one returns Ok: with the entry still registered
            // it found the VM stopped; with the entry gone, discard.
            let deadline = tokio::time::Instant::now() + Duration::from_secs(LIVE_SETTLE_SECS);
            let mut refused = 0u32;
            let observed = loop {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "{test}: attempt {attempt}: no destroy answered Ok within {LIVE_SETTLE_SECS} s \
                     ({refused} refused)"
                );
                match rig
                    .backend
                    .destroy(rig.pass.clone(), id, "racing the poweroff".into())
                    .await
                {
                    Ok(()) => {
                        let registered = rig.backend.active_vms.read().await.contains_key(&id);
                        break registered.then(|| asked.elapsed());
                    }
                    Err(_) => refused += 1,
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            };
            // Whatever won, the row ends and the process returns to baseline.
            let (reason, _) = rig
                .wait_row_closed(&format!("{test}: attempt {attempt}: row"), id)
                .await;
            let settled = rig.settle_to(test, base).await;
            assert!(!rig.backend.active_vms.read().await.contains_key(&id));
            // The supervisor writes the row before it appends its event, and
            // a claimed destroy appends before it returns: wait for this
            // attempt's event before reading the tail, on both paths.
            settle(
                &format!("{test}: attempt {attempt}: the terminal event"),
                Duration::from_secs(LIVE_SETTLE_SECS),
                || async { rig.terminal_events().await.len() > events_before },
            )
            .await;
            let events: Vec<String> = rig.terminal_events().await[events_before..].to_vec();
            let Some(after) = observed else {
                eprintln!(
                    "{test}: attempt {attempt}: a destroy returned Ok with the entry gone after \
                     {refused} refusals (the poll won, or the destroy claimed: {reason:?}, \
                     {events:?}); retrying with a fresh sandbox"
                );
                continue;
            };
            eprintln!(
                "{test}: attempt {attempt}: {refused} destroys refused on the stopping VM; one \
                 found it stopped {} ms after the poweroff was asked and claimed nothing; the \
                 supervisor closed the row; settled {} µs later",
                after.as_millis(),
                settled.as_micros()
            );
            assert_eq!(
                reason,
                TerminationReason::Graceful,
                "the exit is the guest's own"
            );
            assert_eq!(
                events,
                vec!["sandbox.unexpected_termination".to_string()],
                "the supervisor's event, and no sandbox.destroyed: destroy claimed nothing"
            );
            hit = true;
            break;
        }
        assert!(
            hit,
            "{test}: three sandboxes in a row lost the race (the poll won or a destroy claimed)"
        );
        assert_eq!(crash_reports(since), Vec::<String>::new());
    }

    /// Live: a guest that resets (sysrq `b`) reboots in place and dials the
    /// control port again; the dial is dropped unread, with the one WARN, and the
    /// row stays ACTIVE (owed/release-readiness/t4/14). One thread, so that the
    /// test's subscriber sees the loop's lines.
    #[tokio::test]
    async fn a_reset_guests_second_dial_is_dropped_unread() {
        let test = "a_reset_guests_second_dial_is_dropped_unread";
        let events = Arc::new(crate::test_support::SandboxEvents::for_target(
            "proxenos_sandbox::backend::control_host",
        ));
        let _subscriber = tracing::subscriber::set_default(events.clone());
        let Some(rig) = live_rig(test, false).await else {
            return;
        };
        let result = rig.create().await;
        assert_signed(test, &result);
        let id = result.expect("create").id;
        drop(rig.wait_handshake(test, id).await);
        let reset = ExecCommand {
            argv: vec![
                "sh".into(),
                "-c".into(),
                "echo b > /proc/sysrq-trigger".into(),
            ],
            env: vec![],
            cwd: None,
            stdin: None,
            capture_stdout: false,
            capture_stderr: false,
            wall_time: Duration::from_secs(1),
        };
        // The guest resets under the exec: its report, if any, is incidental.
        let report = rig.backend.exec_in(rig.pass.clone(), id, reset).await;
        eprintln!("{test}: exec returned {report:?}");
        let warned = || events.fields_for(tracing::Level::WARN, &id.to_string());
        settle(
            &format!("{test}: the second dial"),
            Duration::from_secs(15),
            || std::future::ready(!warned().is_empty()),
        )
        .await;
        let warned = warned();
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(warned[0]["message"].contains("no nonce pending"));
        assert!(rig.row(id).await.sandbox.terminated_at.is_none());
        rig.backend
            .destroy(rig.pass.clone(), id, "test".into())
            .await
            .expect("destroy");
    }

    /// Live: a guest that powers itself off (sysrq `o` through `exec_in`) is
    /// observed by the supervisor's poll, which closes the row `Graceful`
    /// and releases the entry; the process settles to baseline.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_guest_poweroff_is_observed_and_released() {
        let test = "a_guest_poweroff_is_observed_and_released";
        let Some(rig) = live_rig(test, false).await else {
            return;
        };
        let since = std::time::SystemTime::now();
        let base = baseline();
        let result = rig.create().await;
        assert_signed(test, &result);
        let id = result.expect("create").id;
        rig.wait_handshake(test, id).await;
        let loops = rig.watch_the_loops(id).await;

        let asked = std::time::Instant::now();
        let report = rig
            .backend
            .exec_in(
                rig.pass.clone(),
                id,
                ExecCommand {
                    argv: vec![
                        "sh".into(),
                        "-c".into(),
                        "echo o > /proc/sysrq-trigger".into(),
                    ],
                    env: vec![],
                    cwd: None,
                    stdin: None,
                    capture_stdout: false,
                    capture_stderr: false,
                    wall_time: Duration::from_secs(10),
                },
            )
            .await;
        // The guest dies under the exec: its report, if any, is incidental.
        eprintln!("{test}: exec returned {report:?}");

        let (reason, _) = rig.wait_row_closed(&format!("{test}: row"), id).await;
        let closed_after = asked.elapsed();
        assert_eq!(reason, TerminationReason::Graceful);
        assert!(
            loops.try_recv().unwrap().channel,
            "the close waits for the loops"
        );
        let settled = rig.settle_to(test, base).await;
        eprintln!(
            "{test}: the row closed {} ms after the poweroff was asked (bound {} s); settled {} µs \
             later",
            closed_after.as_millis(),
            LIVE_SETTLE_SECS,
            settled.as_micros()
        );
        assert!(!rig.backend.active_vms.read().await.contains_key(&id));
        assert_eq!(
            rig.terminal_events().await,
            vec!["sandbox.unexpected_termination".to_string()]
        );
        assert_eq!(crash_reports(since), Vec::<String>::new());
    }
}
