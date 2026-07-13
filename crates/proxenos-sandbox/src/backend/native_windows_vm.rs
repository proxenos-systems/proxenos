// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`NativeWindowsVmBackend`] — native sandbox creation via the Windows Host
//! Compute Service (HCS) over a Linux UVM. The structural twin of the macOS AVF
//! backend ([`super::native_macos_vm::NativeMacOsVmBackend`]): the VMM binding
//! swaps, everything above it (the `SandboxControlFrame` protocol, the
//! `SandboxControlHello` nonce handshake, the in-guest hardening, the frozen
//! [`SandboxRegistry`](crate::SandboxRegistry) trait) carries over unchanged.
//! Where AVF wraps `arcbox-vz` over vsock, this wraps [`proxenos_hcs`] over
//! HvSocket; all HCS / WinSock `unsafe` FFI is confined to `proxenos-hcs` (the
//! 4th allowed-`unsafe` crate, ADR 0013) — this module writes no `unsafe`.
//!
//! ## Milestone status (v1.0/phase-12 M12.3 — the real lifecycle)
//!
//! The per-UVM lifecycle (`create` / `destroy` / `reconcile_at_startup`), the
//! control accept-loop + the `SandboxControlHello` handshake
//! (`SandboxSupervisor::accept_control_handshake`), and the post-handshake
//! `CredentialEnv` delivery are implemented here, mirroring the AVF twin. The
//! transport-agnostic `exec_in` / `attach_in` / `signal` bodies (which route over
//! [`super::control_channel`]) land in slice 3b.
//!
//! Three divergences from the AVF twin are load-bearing (see the per-method
//! comments): (1) HCS `create`/`start`/`shutdown` are synchronous-blocking, so
//! every call runs under [`tokio::task::spawn_blocking`]; (2) the HvSocket host
//! listener binds the compute-system `VmId`, so `create()` binds **after**
//! `ComputeSystem::create` (the `VmId` must exist — binding earlier fails
//! `WSAEADDRNOTAVAIL`) but **before** `ComputeSystem::start` (closing the AVF
//! post-start race, where the vsock device exists only post-start);
//! (3) the supervisor is wall-clock-only — the HCS binding exposes no
//! spontaneous-exit signal yet (see [`super::windows_uvm_supervisor_task`]).
//!
//! **Pre-guest honest descope:** a live `create -> exec -> destroy` needs a guest
//! running `proxenos-agent-entrypoint` to complete the nonce handshake — that is
//! the M12.4 Windows guest image. M12.3 lands the backend + handshake plumbing
//! and proves the handshake-match *logic* synthetically (see the `tests` module);
//! live in-sandbox exec is deferred to and hard-gates M12.4/M12.6.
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
use crate::backend::control_channel::{ActiveExec, LiveControlChannel, sha256_argv_hash};
use crate::backend::gate::ExitGate;
use crate::egress::EgressProxy;
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecutionReport, Signal};
use crate::inference::InferenceConnectionSink;
use crate::record::SandboxRecord;
use crate::sandbox::{Sandbox, SandboxKind, TerminationReason};
use crate::spec::{EnvValue, Mount, NetworkingMode, SandboxKindRequest, SandboxSpec};
use crate::store::SandboxStore;
use crate::supervisor::{SandboxControlHello, SandboxSupervisor};
use async_trait::async_trait;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_capabilities::{CapabilityCheckPass, CredentialOperation};
use proxenos_credentials::Broker;
use proxenos_hcs::{
    ComputeSystemDocument, HvSocketListener, OwnedHvSocket, SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES,
};
use proxenos_hcs_helper::HelperClient;
use proxenos_ipc::Connection;
use proxenos_proto::audit::{
    SandboxCreateFailedPayload, SandboxCreatedPayload, SandboxExecCompletedPayload,
    SandboxOrphanReconciledPayload, SandboxSignalSentPayload,
};
use proxenos_proto::ipc::{self, ServerFrame, server_frame};
use proxenos_proto::sandbox_control::{
    ExecRequest as ScExecRequest, SandboxControlFrame, SignalRequest as ScSignalRequest,
    sandbox_control_frame::Body as ScfBody,
};
use proxenos_types::{CapabilityId, Guid, HandleId, SandboxId, SessionId, TaskId, UserId};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use time::OffsetDateTime;
use tokio::sync::{RwLock, mpsc, oneshot};
use uuid::Uuid;

/// Per-sandbox runtime state held by the backend after a successful `create()`.
/// Dropped from the map by `destroy()` after the UVM has been shut down, or by the
/// supervisor task when it observes the wall-clock cap.
///
/// `pub(super)` so the sibling [`super::windows_uvm_supervisor_task`] module can
/// name the type in its `Context`. The fields stay private — only the backend
/// constructs and consumes the struct.
///
/// Mirrors [`super::native_macos_vm`]'s `ActiveVm`, swapping the AVF identity for
/// HvSocket identity: the `arcbox_vz::VirtualMachine` handle becomes a shared
/// [`proxenos_hcs::ComputeSystem`] handle (`Arc` so the supervisor's wall-clock
/// arm can `shutdown()` it concurrently with `destroy()`, exactly as the AVF twin
/// shares `Arc<VirtualMachine>`), the allocated vsock `cid: u32` becomes the
/// compute-system [`Guid`] (the HvSocket `VmId` the hypervisor stamps onto inbound
/// connections), and the per-VM `VZVirtioSocketListener` accept-loop join handles
/// become per-service HvSocket accept-loop handles.
pub(super) struct ActiveUvm {
    /// The compute-system GUID — both the HvSocket `VmId` the guest's control
    /// connection is attributed by (via the backend-local
    /// [`NativeWindowsVmBackend::vm_attribution`] map) AND the key `destroy()` /
    /// the supervisor pass to the helper to shut the UVM down. The 128-bit GUID
    /// counterpart of the AVF twin's `cid: u32`.
    ///
    /// M12.5b: the `Arc<ComputeSystem>` handle is gone — the privileged helper
    /// holds it (process-bound; last-handle-close terminates the UVM). The backend
    /// owns only the `vm_id` and asks the helper to shut down by it.
    vm_id: Guid,
    /// Coordinates the wall-clock supervisor vs. `destroy()`'s cleanup path — same
    /// shape as the AVF twin.
    gate: Arc<ExitGate>,
    /// Supervisor task join handle. `destroy()` aborts it after the cleanup mutex
    /// is taken.
    supervisor: tokio::task::JoinHandle<()>,
    /// Per-UVM control-service ([`NativeWindowsVmBackend::CONTROL_PORT`]) HvSocket
    /// accept-loop join handle. Aborting it drops the moved-in
    /// [`HvSocketListener`], whose `Drop` closes the socket and releases the parked
    /// blocking `accept`, ending the loop.
    control_accept_task: tokio::task::JoinHandle<()>,
    /// Per-UVM egress-service HvSocket accept-loop join handle (the macOS port-52001
    /// analogue). `None` in M12.3 — the egress data-plane is deferred to M12.4
    /// (it needs a raw `AF_HYPERV` stream, not the framed `Connection` the control
    /// path uses). `destroy()` aborts it when wired.
    egress_task: Option<tokio::task::JoinHandle<()>>,
    /// Per-UVM inference-service HvSocket accept-loop join handle (the macOS
    /// port-52002 analogue). `None` in M12.3 — the inference data-plane is deferred
    /// to M12.5 (same raw-stream blocker as egress). `destroy()` aborts it when
    /// wired.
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
struct PendingCredentialEntry {
    name: String,
    handle_id: HandleId,
    operation: CredentialOperation,
}

/// Per-sandbox pending credential set held until handshake. Keyed by [`SandboxId`]
/// in [`NativeWindowsVmBackend::pending_credentials`].
struct PendingCredentials {
    owning_task: Option<TaskId>,
    entries: Vec<PendingCredentialEntry>,
}

/// Constructor inputs for [`NativeWindowsVmBackend::new`]. Bundled rather than
/// passed positionally (clippy `too_many_arguments`); mirrors
/// [`super::native_macos_vm`]'s deps struct, minus the AVF-only `guest_rootdisk`
/// (the control-only guest is a kernel + single-file initramfs loaded into guest
/// memory — no rootfs disk; see the windows-guest scaffold §4).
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
    /// Credential broker, used by the post-handshake credential-delivery path.
    pub broker: Arc<dyn Broker>,
    /// Path to the Linux kernel the HCS `LinuxKernelDirect` document loads
    /// (`${state_dir}/windows-guest/bzImage`).
    pub guest_kernel: PathBuf,
    /// Path to the single-file initramfs paired with `guest_kernel`
    /// (`${state_dir}/windows-guest/initrd.img`).
    pub guest_initrd: PathBuf,
    /// Host principals (SDDL SID strings) permitted to BIND the per-UVM control
    /// HvSocket listener. Production default is LocalSystem + the per-VM worker
    /// account (`[SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES]`); an elevated-admin
    /// live test must append `"BA"` (Builtin Admins) or the bind is denied
    /// `WSAEACCES` — the M12.2 smoke finding, first exercised on the live
    /// `create()` path (the synthetic loopback tests bind no real HvSocket). The
    /// connect descriptor reuses this set, which is harmless: production listens
    /// host-side and the guest dials out, and the `SandboxControlHello` nonce is
    /// the authenticator behind it (ADR 0013). M12.5 finalizes the production
    /// default to a dedicated proxd service account.
    pub control_service_principals: Vec<&'static str>,
    /// Daemon-side egress proxy. Wiring is deferred to M12.4 (the raw-stream
    /// plumbing); held for deps symmetry with the AVF twin.
    pub egress: Option<Arc<EgressProxy>>,
    /// Daemon-side inference-channel sink. Wiring is deferred to M12.5 (same
    /// raw-stream blocker); held for deps symmetry with the AVF twin.
    pub inference: Option<Arc<dyn InferenceConnectionSink>>,
    /// Client for the privileged HCS-lifecycle helper (M12.5b). The per-user
    /// daemon delegates create/start/shutdown to the helper over this; it never
    /// holds the elevated token or an HCS handle. Points at
    /// `proxenos_ipc::default_helper_pipe_name()` in production; a per-test pipe
    /// (served by an in-process helper) in the integration tests.
    pub helper: HelperClient,
}

impl std::fmt::Debug for NativeWindowsVmBackendDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeWindowsVmBackendDeps")
            .field("state_dir", &self.state_dir)
            .finish_non_exhaustive()
    }
}

impl NativeWindowsVmBackendDeps {
    /// The production default for [`Self::control_service_principals`]: LocalSystem
    /// plus the per-VM worker virtual account (`S-1-5-83-0`), scoped — NEVER World
    /// (ADR 0013). M12.5's registry/daemon wiring passes `.to_vec()` of this; an
    /// elevated-admin live test appends `"BA"` so its `create()` HvSocket bind
    /// succeeds (the M12.2 smoke finding).
    pub const DEFAULT_CONTROL_SERVICE_PRINCIPALS: [&'static str; 2] =
        [SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES];
}

/// Native-Windows sandbox backend (Host Compute Service Linux UVM).
///
/// Construct via [`Self::new`]. `Send + Sync`, shared as
/// `Arc<NativeWindowsVmBackend>` across the daemon, exactly like the AVF twin.
pub struct NativeWindowsVmBackend {
    /// Future: bundle paths derive from this (M12.4+). Held but unread today, as
    /// on the AVF twin.
    #[allow(dead_code)]
    state_dir: PathBuf,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    /// Shared attribution map. Unread on Windows — the vsock side stays empty and
    /// the 128-bit `VmId` rides [`Self::vm_attribution`]; held for deps symmetry
    /// (the daemon hands the same `Attribution` to every backend).
    #[allow(dead_code)]
    attribution: Arc<Attribution>,
    broker: Arc<dyn Broker>,
    /// Linux kernel image path (`${state_dir}/windows-guest/bzImage`).
    guest_kernel: PathBuf,
    /// Initramfs image path (`${state_dir}/windows-guest/initrd.img`).
    guest_initrd: PathBuf,
    /// Host SDDL principals allowed to bind the control HvSocket listener (see
    /// [`NativeWindowsVmBackendDeps::control_service_principals`]).
    control_service_principals: Vec<&'static str>,
    /// The daemon's own user SID, resolved once at construction. M12.5b appends it
    /// to the per-service bind SDDL so the per-user daemon can bind the HvSocket
    /// listeners (the slice-A E1 finding): the user SID is enabled in the token
    /// elevated OR per-user, so this single principal covers both postures and
    /// retires the elevated-admin `BA` seam. `None` if resolution failed (logged);
    /// the bind then falls back to `control_service_principals` alone.
    bind_principal_sid: Option<String>,
    /// Client for the privileged HCS-lifecycle helper (M12.5b). create/start/
    /// shutdown are delegated over this; the daemon never holds the elevated token.
    helper: HelperClient,
    /// Egress data-plane is deferred to M12.4; held inert.
    #[allow(dead_code)]
    egress: Option<Arc<EgressProxy>>,
    /// Inference data-plane is deferred to M12.5; held inert.
    #[allow(dead_code)]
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
    /// `destroy()` and by the supervisor task on the wall-clock cap.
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

impl NativeWindowsVmBackend {
    /// HvSocket control-service port (the macOS `CONTROL_VSOCK_PORT` analogue). The
    /// service GUID is `proxenos_hcs::service_guid_for_port(CONTROL_PORT)`.
    pub const CONTROL_PORT: u32 = 52000;
    /// HvSocket egress-service port (the macOS `EGRESS_VSOCK_PORT` analogue) — the
    /// CONNECT-passthrough data-plane for `DnsAllowList` sandboxes (M12.5a). The
    /// inference port is [`crate::inference::INFERENCE_PORT`] (52002). Both mirror
    /// the macOS 52001/52002 split (ADR 0013) and are per-UVM — the listener IS the
    /// attribution, no nonce (the egress/inference data-plane posture).
    pub const EGRESS_PORT: u32 = 52001;

    /// Construct a new backend rooted at `state_dir`. Resolves the daemon's own
    /// user SID for the per-service bind SDDL (M12.5b); a resolution failure is
    /// logged and the bind falls back to `control_service_principals` alone.
    pub fn new(deps: NativeWindowsVmBackendDeps) -> Self {
        let bind_principal_sid = match proxenos_hcs::current_user_sid() {
            Ok(sid) => Some(sid),
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    "could not resolve the daemon's user SID; the control-service \
                     bind SDDL falls back to control_service_principals alone"
                );
                None
            }
        };
        Self {
            state_dir: deps.state_dir,
            store: deps.store,
            audit: deps.audit,
            attribution: deps.attribution,
            broker: deps.broker,
            guest_kernel: deps.guest_kernel,
            guest_initrd: deps.guest_initrd,
            control_service_principals: deps.control_service_principals,
            bind_principal_sid,
            helper: deps.helper,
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

    /// Whether a `LiveControlChannel` has been installed for the given sandbox —
    /// i.e. whether the entrypoint inside the UVM completed the
    /// `SandboxControlHello` handshake. Mirrors the AVF twin's accessor; consulted
    /// by the handshake unit tests (and the future M12.4 live twin).
    pub async fn has_live_control_channel(&self, sandbox_id: SandboxId) -> bool {
        self.live_control_channels
            .read()
            .await
            .contains_key(&sandbox_id)
    }

    /// Generate a fresh per-sandbox 256-bit nonce. Returns both hex-encoded form
    /// (for the kernel-cmdline carry) and raw bytes (for the pending-nonces table
    /// `accept_control_handshake` compares against). Verbatim from the AVF twin;
    /// both forms refer to the same bytes (the entrypoint hex-decodes before
    /// sending the handshake).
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

    /// Round a millicore CPU request up to a whole vCPU count (HCS requires an
    /// integer count), clamped to at least 1, returning `(cpu_count,
    /// effective_millicores)`. Pure arithmetic — unit-tested directly without HCS.
    /// Verbatim from the AVF twin.
    fn cpu_count_and_effective(cpu_millicores: u32) -> (usize, u32) {
        let count = (cpu_millicores / 1000 + u32::from(cpu_millicores % 1000 > 0)).max(1) as usize;
        (count, count as u32 * 1000)
    }

    /// Create a Windows-UVM sandbox. Byte-for-byte the AVF twin's signature so the
    /// registry swap (M12.5) is mechanical.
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
                expected: SandboxKind::NativeWindowsVm,
                actual: SandboxKind::WasmInstance,
            });
        }

        let sandbox_id = SandboxId(Uuid::new_v4());
        // The compute-system GUID IS the HvSocket `VmId`. Random 128-bit — no CID
        // allocator (the AVF twin's `next_cid`); a daemon restart can't collide.
        let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        let (nonce_hex, nonce_bytes) = Self::fresh_nonce_pair()?;

        // Split env into literal (rides the cmdline) and credential (deferred to
        // post-handshake `CredentialEnv` delivery) — verbatim from the AVF twin.
        let mut literal_env: Vec<String> = Vec::new();
        let mut pending_creds: Vec<PendingCredentialEntry> = Vec::new();
        for entry in &spec.env {
            match &entry.value {
                EnvValue::Literal(v) => literal_env.push(format!("{}={v}", entry.name)),
                EnvValue::Credential {
                    handle_id,
                    operation,
                } => pending_creds.push(PendingCredentialEntry {
                    name: entry.name.clone(),
                    handle_id: *handle_id,
                    operation: operation.clone(),
                }),
            }
        }

        // v1.0/3.5 + 7.4 (M12.5a): when egress / inference are wired, inject the
        // same relay env the AVF twin does so it reaches the entrypoint + every
        // exec child via the kernel cmdline (the `proxenos.env.<i>=` tokens below).
        // The data-plane HvSocket listeners are bound + their accept loops spawned
        // further down (per-UVM => the listener is the attribution, nonce-free).
        let egress_wired =
            self.egress.is_some() && matches!(spec.networking, NetworkingMode::DnsAllowList(_));
        if egress_wired {
            literal_env.push(format!(
                "PROXENOS_EGRESS_PROXY={}",
                crate::egress::EGRESS_RELAY_ADDR
            ));
            let proxy_url = format!("http://{}", crate::egress::EGRESS_RELAY_ADDR);
            for key in ["http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY"] {
                literal_env.push(format!("{key}={proxy_url}"));
            }
            // Guest-loopback must NEVER route through the relay (the v1.0/7.4
            // 127.0.0.1 inference-pump finding — inject NO_PROXY, never assume it).
            for key in ["NO_PROXY", "no_proxy"] {
                literal_env.push(format!("{key}=localhost,127.0.0.1,::1"));
            }
        }
        // The inference channel exists iff the recipe targets `proxenos://broker`
        // (the spec carries `Mount::InferenceSocket`) AND the sink is wired —
        // fail-closed, matching the listener install below.
        let inference_wired =
            self.inference.is_some() && spec.mounts.contains(&Mount::InferenceSocket);
        if inference_wired {
            literal_env.push(format!(
                "{}={}",
                crate::inference::INFERENCE_LISTEN_ENV,
                crate::inference::INFERENCE_GUEST_ADDR
            ));
        }

        // Translate spec mounts into cmdline tokens. M12.3: no virtio-fs/Plan9 host
        // share device is wired in the HCS document yet, so `Bind` mounts are
        // deferred to M12.4 (with the guest image); only `Tmpfs` tokens (guest-side,
        // no host device) are emitted. `DaemonSocket` is vsock-only (never
        // bind-mounted, ADR-0007 D1); `InferenceSocket` gates the deferred inference
        // data-plane, not a mount.
        let mut mount_tokens: Vec<String> = Vec::new();
        let mut tmpfs_n = 0usize;
        for m in &spec.mounts {
            match m {
                Mount::Tmpfs { guest, size_bytes } => {
                    mount_tokens.push(format!(
                        "proxenos.tmpfs.{tmpfs_n}={}:{size_bytes}",
                        guest.display(),
                    ));
                    tmpfs_n += 1;
                }
                Mount::Bind { .. } | Mount::DaemonSocket | Mount::InferenceSocket => {}
            }
        }

        // Kernel cmdline. `console=ttyS0` pairs with the COM0 named pipe (vs AVF's
        // virtio `hvc0`); initramfs-only so `rdinit=` and NO `root=/dev/vda`;
        // `proxenos.transport=hvsock` (vs AVF's `=vsock`) — the guest's `hv_sock`
        // driver still presents `AF_VSOCK` dialing host CID 2:52000, so the dial is
        // identical to AVF, but the token lets M12.4's entrypoint branch on
        // platform. Literal env rides as namespaced `proxenos.env.<i>=` tokens (the
        // AVF v1.0/4.7 fix — raw `NAME=value` never reaches PID 1). The final
        // guest-consumed form is M12.4's to finalize.
        let mut cmdline = format!(
            "console=ttyS0 proxenos.sandbox_id={sandbox_id} proxenos.nonce={nonce_hex} \
             proxenos.transport=hvsock rdinit=/sbin/proxenos-init"
        );
        for (i, lit) in literal_env.iter().enumerate() {
            cmdline.push(' ');
            cmdline.push_str(&format!("proxenos.env.{i}={lit}"));
        }
        for tok in &mount_tokens {
            cmdline.push(' ');
            cmdline.push_str(tok);
        }

        // Build the SchemaVersion-2.1 compute-system document. The control service
        // descriptors are scoped to `self.control_service_principals` (default
        // LocalSystem + the per-VM worker virtual account) — NEVER World (ADR 0013).
        // The binding principal is parameterized (the M12.4 seam): an elevated-admin
        // live test appends `"BA"` so its `create()` bind succeeds, while production
        // keeps the scoped default; M12.5 finalizes it to a dedicated proxd service
        // account.
        let (cpu_count, effective_cpu_millicores) =
            Self::cpu_count_and_effective(spec.limits.cpu_millicores);
        let memory_mib = (spec.limits.memory_bytes / (1024 * 1024)).max(1) as u32;
        // The per-service bind SDDL: the configured principals (LocalSystem + the
        // per-VM worker account) PLUS the daemon's own user SID (M12.5b). The
        // daemon — not the helper — binds these HvSocket listeners, and its user
        // SID is enabled in its token elevated OR per-user (the slice-A E1
        // finding), so this one principal covers both postures and retires the
        // `BA` seam. ALL three planes get an explicit, scoped entry (never the
        // SY+BA HvSocketConfig default) so the per-user daemon can bind each.
        let mut bind_principals: Vec<&str> = self.control_service_principals.to_vec();
        if let Some(sid) = &self.bind_principal_sid {
            bind_principals.push(sid.as_str());
        }
        let control_svc = proxenos_hcs::service_guid_for_port(Self::CONTROL_PORT);
        let com0_pipe = format!(r"\\.\pipe\proxenos-com0-{vm_id}");
        let mut doc_builder = ComputeSystemDocument::new("proxenos")
            .kernel(
                self.guest_kernel.to_string_lossy().into_owned(),
                self.guest_initrd.to_string_lossy().into_owned(),
                cmdline,
            )
            .resources(memory_mib, cpu_count as u32)
            .com0_named_pipe(com0_pipe.clone())
            .service(&control_svc, true, &bind_principals);
        if egress_wired {
            doc_builder = doc_builder.service(
                &proxenos_hcs::service_guid_for_port(Self::EGRESS_PORT),
                true,
                &bind_principals,
            );
        }
        if inference_wired {
            doc_builder = doc_builder.service(
                &proxenos_hcs::service_guid_for_port(crate::inference::INFERENCE_PORT),
                true,
                &bind_principals,
            );
        }
        let document = doc_builder.to_json();

        // 1. Ask the privileged helper to create the compute system. The helper
        //    holds the HCS handle (process-bound; last-handle-close terminates the
        //    UVM) so the per-user daemon never holds the elevated token. The
        //    compute-system GUID IS the HvSocket `VmId` the host listener binds
        //    below, so create MUST precede bind (binding a not-yet-created `VmId`
        //    fails `WSAEADDRNOTAVAIL` (WSA 10049), the M12.4 finding); same
        //    create -> bind -> start order as the M12.2 smoke. Because the handle
        //    now lives in the helper, every failure path BELOW must ask the helper
        //    to shut the UVM down (a dropped Arc no longer terminates it).
        if let Err(e) = self
            .helper
            .create_uvm(&sandbox_id.to_string(), vm_id, document)
            .await
        {
            self.audit_create_failed(&spec, "hcs_create", &e.to_string(), pass)
                .await;
            return Err(SandboxError::Backend(format!("helper create: {e}")));
        }

        // 2. Bind the HOST control listener now that the VM exists, but BEFORE
        //    `start` — so the host is already listening when the guest dials,
        //    closing the AVF post-start race (on AVF the vsock device exists only
        //    post-start). On bind failure, ask the helper to shut the
        //    created-but-unstarted UVM down (the daemon holds no handle to drop).
        let listener = match HvSocketListener::bind(vm_id, control_svc) {
            Ok(l) => l,
            Err(e) => {
                let _ = self.helper.shutdown_uvm(vm_id).await;
                self.audit_create_failed(&spec, "hvsocket_bind", &e.to_string(), pass)
                    .await;
                return Err(SandboxError::Backend(format!("hvsocket bind: {e}")));
            }
        };

        // 2b. Bind the egress (52001) + inference (52002) data-plane listeners in
        //     the SAME pre-start window (unlike AVF, which installs them post-start
        //     because the vsock device only exists then — HvSocket binds the VmId,
        //     which already exists). Each is per-UVM, so the listener IS the
        //     attribution (nonce-free, ADR 0013). On bind failure ask the helper to
        //     shut the created-but-unstarted UVM down (the control listener bound
        //     above is dropped by the `return`); no pending-state inserted yet (step 3).
        let egress_listener = if egress_wired {
            match HvSocketListener::bind(
                vm_id,
                proxenos_hcs::service_guid_for_port(Self::EGRESS_PORT),
            ) {
                Ok(l) => Some(l),
                Err(e) => {
                    let _ = self.helper.shutdown_uvm(vm_id).await;
                    self.audit_create_failed(&spec, "hvsocket_egress_bind", &e.to_string(), pass)
                        .await;
                    return Err(SandboxError::Backend(format!("hvsocket egress bind: {e}")));
                }
            }
        } else {
            None
        };
        let inference_listener = if inference_wired {
            match HvSocketListener::bind(
                vm_id,
                proxenos_hcs::service_guid_for_port(crate::inference::INFERENCE_PORT),
            ) {
                Ok(l) => Some(l),
                Err(e) => {
                    let _ = self.helper.shutdown_uvm(vm_id).await;
                    self.audit_create_failed(
                        &spec,
                        "hvsocket_inference_bind",
                        &e.to_string(),
                        pass,
                    )
                    .await;
                    return Err(SandboxError::Backend(format!(
                        "hvsocket inference bind: {e}"
                    )));
                }
            }
        } else {
            None
        };

        // 3. Pre-start registration so a fast-handshaking guest can't race the
        //    inserts (the AVF register-before-start property; HvSocket uses the
        //    backend-local GUID map instead of the shared vsock map).
        self.vm_attribution.write().await.insert(vm_id, sandbox_id);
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

        // 4. Spawn the control accept loop (the listener moved in) BEFORE start, so
        //    the host is already accepting when the guest dials.
        let control_accept_task = tokio::spawn(run_hvsocket_control_loop(
            listener,
            Arc::clone(self),
            sandbox_id,
        ));

        // 5. Boot the compute system — delegated to the helper.
        if let Err(e) = self.helper.start_uvm(vm_id).await {
            control_accept_task.abort();
            self.vm_attribution.write().await.remove(&vm_id);
            self.pending_nonces.write().await.remove(&sandbox_id);
            self.pending_credentials.write().await.remove(&sandbox_id);
            // Ask the helper to shut the created-but-unbooted UVM down.
            let _ = self.helper.shutdown_uvm(vm_id).await;
            self.audit_create_failed(&spec, "hcs_start", &e.to_string(), pass)
                .await;
            return Err(SandboxError::Backend(format!("helper start: {e}")));
        }

        // 5b. Best-effort COM0 serial-console capture (boot diagnosability — the
        //     spike's loose end). The vmwp pipe server for the COM0 named pipe
        //     appears shortly after start; a detached reader connects as a client
        //     and logs the guest's boot console under `proxenos::guest_console`.
        //     Fully failure-isolated: it never touches the sandbox lifecycle and
        //     ends on its own when the pipe closes at UVM shutdown.
        spawn_com0_console_reader(com0_pipe, sandbox_id);

        // 6. Persist the row (`kind = native_windows_vm`, `backend_handle =
        //    uvm_<guid>` — the AVF `vm_<cid>` analog).
        let now = OffsetDateTime::now_utc();
        let sandbox = Sandbox {
            id: sandbox_id,
            kind: SandboxKind::NativeWindowsVm,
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
            backend_handle: Some(format!("uvm_{vm_id}")),
            effective_cpu_millicores,
            label: spec.label.clone(),
            network_policy_capability_id: network_policy_cap,
            network_policy_blob: crate::codec::encode_network_policy_blob(&spec.networking),
        };
        if let Err(insert_err) = self.store.insert_sandbox(&record).await {
            control_accept_task.abort();
            self.vm_attribution.write().await.remove(&vm_id);
            self.pending_nonces.write().await.remove(&sandbox_id);
            self.pending_credentials.write().await.remove(&sandbox_id);
            let _ = self.helper.shutdown_uvm(vm_id).await;
            return Err(insert_err);
        }

        // 6b. Register the egress policy + spawn the data-plane accept loops now the
        //     row exists. Mirrors the AVF twin: register-before-spawn so a connection
        //     arriving the instant the guest dials finds a registered policy. The
        //     pre-bound listeners (step 2b) move into their loops here. The np cap is
        //     the `NetworkPolicy` capability the create-time gate validated (the gate
        //     guarantees `Some` whenever `networking` is `DnsAllowList`).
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
                    run_hvsocket_egress_loop(egress_listener, egress, sandbox_id),
                )),
                _ => None,
            };
        let inference_task = match (inference_listener, self.inference.clone()) {
            (Some(inference_listener), Some(sink)) => {
                let handle = sink.open(sandbox_id);
                Some(tokio::spawn(run_hvsocket_inference_loop(
                    inference_listener,
                    handle,
                    sandbox_id,
                )))
            }
            _ => None,
        };

        // 7. Supervisor (wall-clock + gate; the HCS spontaneous-exit arm is deferred
        //    to M12.4/M12.5).
        let gate = Arc::new(ExitGate::default());
        let supervisor = super::windows_uvm_supervisor_task::spawn(
            super::windows_uvm_supervisor_task::Context {
                sandbox_id,
                helper: self.helper.clone(),
                wall_time: spec.limits.wall_time,
                gate: gate.clone(),
                store: self.store.clone(),
                audit: self.audit.clone(),
                actor_user: owner,
                vm_id,
                vm_attribution: self.vm_attribution.clone(),
                live_control_channels: self.live_control_channels.clone(),
                pending_nonces: self.pending_nonces.clone(),
                active_vms: self.active_vms.clone(),
            },
        );

        self.active_vms.write().await.insert(
            sandbox_id,
            ActiveUvm {
                vm_id,
                gate,
                supervisor,
                control_accept_task,
                egress_task,
                inference_task,
            },
        );

        let payload = SandboxCreatedPayload {
            sandbox_id: sandbox_id.to_string(),
            kind: crate::codec::kind_str(SandboxKind::NativeWindowsVm).to_string(),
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

    /// Run a one-shot command inside an existing Windows-UVM sandbox.
    /// Transport-agnostic: routes over the [`LiveControlChannel`] installed by
    /// the handshake, mirroring the AVF twin (and the Linux backend)
    /// line-for-line — there is no HCS/HvSocket call on this path.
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
                // Pipe-mode exec; the PTY fields belong to attach_in.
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
            // HCS does not expose a host-visible guest cgroup (same as AVF).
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

    /// Start an interactive PTY exec (the `exec_in` attach sibling). The capability
    /// gate ran in dispatch, exactly like `exec_in`; `pass` attributes the audit.
    /// The shared start logic lives on [`LiveControlChannel::start_attach`] — both
    /// backends are its callers. Transport-agnostic, no HCS call.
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

    /// Send a signal to a Windows-UVM sandbox's entrypoint. Transport-agnostic:
    /// pushes a `SignalRequest` frame onto the live control channel, no HCS call.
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

    /// Destroy a Windows-UVM sandbox. Mirrors the AVF twin's gate -> abort -> stop
    /// -> clear -> mark -> audit sequence; M12.5b delegates the poweroff to the
    /// privileged helper (`HelperClient::shutdown_uvm`), which shuts the compute
    /// system down and drops its handle (terminating the UVM) — the daemon holds no
    /// HCS handle of its own.
    pub async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        let active = match self.active_vms.write().await.remove(&sandbox_id) {
            Some(a) => a,
            None => return Ok(()),
        };

        active
            .gate
            .destroy_owns_cleanup
            .store(true, Ordering::Release);
        let _cleanup_guard = active.gate.cleanup_in_progress.lock().await;

        // Cancel the supervisor + accept loop. Aborting the accept loop drops the
        // moved-in `HvSocketListener`, whose `Drop` closes the socket and releases
        // the parked blocking `accept`. (egress/inference tasks are `None` in M12.3.)
        active.supervisor.abort();
        active.control_accept_task.abort();
        if let Some(egress_task) = &active.egress_task {
            egress_task.abort();
        }
        if let Some(inference_task) = &active.inference_task {
            inference_task.abort();
        }

        // Graceful poweroff — ask the helper to shut down + drop its handle (which
        // terminates the UVM). The daemon holds no HCS handle of its own.
        let _ = self.helper.shutdown_uvm(active.vm_id).await;

        self.vm_attribution.write().await.remove(&active.vm_id);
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

    /// Reconcile Windows-UVM sandboxes at daemon startup. HCS compute systems do
    /// not survive daemon-process exit, so any live `kind = 'native_windows_vm'`
    /// row at boot is an orphan, marked `Orphaned` with the existing append-only
    /// `"daemon_restart"` reason — identical in shape to the AVF twin.
    pub async fn reconcile_at_startup(&self) -> Result<ReconcileReport, SandboxError> {
        let active = self.store.list_active_native_windows().await?;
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

impl super::NativeSandboxBackend for NativeWindowsVmBackend {
    fn name(&self) -> &'static str {
        "native_windows_vm"
    }
}

#[async_trait]
impl SandboxSupervisor for NativeWindowsVmBackend {
    async fn accept_control_handshake(
        &self,
        mut conn: Connection,
        hello: SandboxControlHello,
    ) -> Result<(), SandboxError> {
        // 1. Nonce verification: pull the pending entry and bytewise-compare
        //    against the inbound hello. Verbatim from the AVF twin.
        let expected_nonce = match self.pending_nonces.write().await.remove(&hello.sandbox_id) {
            Some(n) => n,
            None => {
                tracing::warn!(
                    sandbox_id = %hello.sandbox_id,
                    "windows control handshake rejected: no pending nonce for this sandbox"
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
                "windows control handshake rejected: nonce bytewise mismatch"
            );
            let _ = send_handshake_error(&mut conn, hello.request_id, "nonce mismatch").await;
            return Err(SandboxError::Backend("nonce_mismatch".into()));
        }

        // 2. Peer-VmId match: the connecting guest's hypervisor-stamped `VmId`
        //    (from `PeerInfo.vm_id`) must map to this sandbox in the backend-local
        //    GUID attribution map. The GUID counterpart of the AVF twin's peer-CID
        //    check (the frozen `attribute_connection_vsock(u32)` can't carry it).
        let peer_vm = conn.peer().vm_id;
        let attributed = match peer_vm {
            Some(g) => self.vm_attribution.read().await.get(&g).copied(),
            None => None,
        };
        if attributed != Some(hello.sandbox_id) {
            tracing::warn!(
                sandbox_id = %hello.sandbox_id,
                peer_vm_id = ?peer_vm,
                attributed = ?attributed,
                "windows control handshake rejected: peer vm_id does not match attribution"
            );
            let _ = send_handshake_error(
                &mut conn,
                hello.request_id,
                "peer vm_id does not match sandbox attribution",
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
                "windows control handshake: failed to send SandboxControlReady"
            );
            return Err(SandboxError::Backend(format!("send ready: {e}")));
        }

        // 4. Spawn the LiveControlChannel and keep a clone of the outgoing sender.
        //    Do NOT insert it into `live_control_channels` yet: the `CredentialEnv`
        //    frame must be enqueued first (step 5) so it is ordered ahead of any
        //    exec. `exec_in` returns `not_found` until the insert in step 6, so the
        //    first exec necessarily arrives after the credentials. (The
        //    deliver-then-expose invariant — verbatim from the AVF twin.)
        let channel = LiveControlChannel::spawn(hello.sandbox_id, conn);
        let outgoing = channel.outgoing.clone();

        // 5. Deliver pending credentials. The control_channel owner task scrubs the
        //    in-frame strings via `String::zeroize()` after `conn.send` returns.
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
                    "windows credential delivery failed; agent will see env vars as unset"
                );
            }
        }

        // 6. Only NOW expose the channel to `exec_in` — the `CredentialEnv` frame is
        //    already enqueued ahead of any exec the caller can dispatch.
        self.live_control_channels
            .write()
            .await
            .insert(hello.sandbox_id, channel);
        tracing::info!(
            sandbox_id = %hello.sandbox_id,
            "windows control channel established"
        );

        Ok(())
    }
}

impl NativeWindowsVmBackend {
    /// Resolve each pending credential via the broker, assemble a `CredentialEnv`
    /// frame, and push it onto the LiveControlChannel's outgoing mpsc. Verbatim
    /// from the AVF twin; the owner task handles the post-send scrub.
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

/// Per-UVM control-service HvSocket accept loop — the Windows analog of the AVF
/// twin's `run_vsock_listener_loop`. The listener is bound to a fixed
/// `(vm_id, control_service_guid)`, so every accepted connection is structurally
/// from this sandbox's UVM; the handshake independently re-verifies the
/// hypervisor-stamped `VmId` against `vm_attribution`. On accept-error the loop
/// logs + breaks; aborting the [`tokio::task::JoinHandle`] drops the moved-in
/// listener, whose `Drop` closes the socket and releases the parked `accept`.
async fn run_hvsocket_control_loop(
    listener: HvSocketListener,
    backend: Arc<NativeWindowsVmBackend>,
    sandbox_id: SandboxId,
) {
    loop {
        let owned = match listener.accept().await {
            Ok(s) => s,
            Err(e) => {
                tracing::debug!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "windows per-UVM control accept loop ending"
                );
                break;
            }
        };
        let backend = Arc::clone(&backend);
        tokio::spawn(async move {
            if let Err(e) = handshake_one_conn(backend, sandbox_id, owned).await {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "windows guest handshake failed"
                );
            }
        });
    }
}

/// Adopt an accepted HvSocket as a **raw** tokio byte stream — the unframed
/// counterpart of [`Connection::from_owned_hvsocket`]. The data-planes
/// (egress / inference) want an opaque duplex stream, NOT the length-delimited
/// `Connection` the control channel uses, so we stop before `Connection`'s
/// `Framed` wrap. Every WinSock socket regardless of address family is backed by
/// `\Device\Afd`, so adopting the `AF_HYPERV` socket through the `AF_INET`
/// `TcpStream` helper lets tokio's reactor drive it (proven on Mjolnir at M12.3;
/// `proxenos-ipc/src/connection.rs` records the same finding). No `unsafe`: the
/// `OwnedSocket` carries the ownership contract.
fn owned_hvsocket_into_tokio_stream(
    owned: OwnedHvSocket,
) -> std::io::Result<tokio::net::TcpStream> {
    let std_stream = std::net::TcpStream::from(owned.into_owned_socket());
    std_stream.set_nonblocking(true)?;
    tokio::net::TcpStream::from_std(std_stream)
}

/// Per-UVM egress-service ([`NativeWindowsVmBackend::EGRESS_PORT`]) HvSocket
/// accept loop — the macOS `run_egress_listener_loop` twin. Each guest dial-in is
/// one CONNECT the in-guest relay opened; the raw stream is handed to
/// [`EgressProxy::serve_vsock_connection`], which enforces the per-connection
/// policy + capability re-check. No handshake, no attribution lookup: the per-UVM
/// listener carries `sandbox_id`. The loop ends when the UVM dies (listener drops
/// -> accept errors) or `destroy()` aborts the task.
async fn run_hvsocket_egress_loop(
    listener: HvSocketListener,
    egress: Arc<EgressProxy>,
    sandbox_id: SandboxId,
) {
    loop {
        let owned = match listener.accept().await {
            Ok(s) => s,
            Err(e) => {
                tracing::debug!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "windows per-UVM egress accept loop ending"
                );
                break;
            }
        };
        let stream = match owned_hvsocket_into_tokio_stream(owned) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "wrap egress hvsocket failed; dropping connection"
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

/// Per-UVM inference-service ([`crate::inference::INFERENCE_PORT`]) HvSocket
/// accept loop — the macOS `run_inference_listener_loop` twin. Each guest dial-in
/// is one HTTP connection the in-guest inference pump opened; the raw stream is
/// pushed through the sandbox's [`crate::inference::InferenceChannelHandle`], and
/// the daemon's endpoint serves it with structural `sandbox:<id>` attribution. No
/// handshake. The loop owns the handle; when it ends the handle drops and the
/// daemon-side server for this sandbox drains.
async fn run_hvsocket_inference_loop(
    listener: HvSocketListener,
    handle: crate::inference::InferenceChannelHandle,
    sandbox_id: SandboxId,
) {
    loop {
        let owned = match listener.accept().await {
            Ok(s) => s,
            Err(e) => {
                tracing::debug!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "windows per-UVM inference accept loop ending"
                );
                break;
            }
        };
        let stream = match owned_hvsocket_into_tokio_stream(owned) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "wrap inference hvsocket failed; dropping connection"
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

/// Best-effort COM0 serial-console reader (boot diagnosability — the spike's
/// loose end). On HCS the VM worker (vmwp) exposes the COM0 named pipe as a
/// SERVER once the UVM starts; this connects as a CLIENT and logs the guest's
/// boot console line-by-line under the `proxenos::guest_console` target.
///
/// A detached `std::thread` (a blocking pipe read with no cancellation point),
/// fully failure-isolated: it never touches the sandbox lifecycle, and it ends
/// on its own when the pipe closes at UVM shutdown (the server's exit makes the
/// client read return EOF / a broken-pipe error). No `unsafe` — a std `File`
/// over the pipe path is the safe client side; no new dependency.
fn spawn_com0_console_reader(pipe_name: String, sandbox_id: SandboxId) {
    std::thread::spawn(move || {
        use std::io::Read;
        // The vmwp server appears shortly after start — retry the client open
        // for a few seconds (ERROR_FILE_NOT_FOUND / ERROR_PIPE_BUSY while it is
        // coming up), then give up quietly.
        let mut file = None;
        for _ in 0..50 {
            match std::fs::OpenOptions::new().read(true).open(&pipe_name) {
                Ok(f) => {
                    file = Some(f);
                    break;
                }
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
            }
        }
        let Some(mut file) = file else {
            tracing::debug!(
                sandbox_id = %sandbox_id,
                "com0: pipe server never appeared; no boot-console capture"
            );
            return;
        };
        tracing::info!(sandbox_id = %sandbox_id, "com0: serial console attached");
        let mut buf = [0u8; 4096];
        let mut line: Vec<u8> = Vec::new();
        loop {
            match file.read(&mut buf) {
                Ok(0) => break, // pipe closed (UVM gone)
                Ok(n) => {
                    for &b in &buf[..n] {
                        match b {
                            b'\n' => {
                                tracing::info!(
                                    target: "proxenos::guest_console",
                                    sandbox_id = %sandbox_id,
                                    "{}",
                                    String::from_utf8_lossy(&line)
                                );
                                line.clear();
                            }
                            b'\r' => {}
                            _ => line.push(b),
                        }
                    }
                }
                Err(_) => break, // broken pipe on UVM shutdown
            }
        }
        if !line.is_empty() {
            tracing::info!(
                target: "proxenos::guest_console",
                sandbox_id = %sandbox_id,
                "{}",
                String::from_utf8_lossy(&line)
            );
        }
        tracing::debug!(sandbox_id = %sandbox_id, "com0: serial console detached");
    });
}

/// Adopt an accepted HvSocket as a [`Connection`] (a **safe** seam — no raw-handle
/// contract, no `unsafe`, unlike the AVF twin's `from_owned_vsock_fd` + `libc`),
/// read the first frame, ensure it's `SandboxControlHello`, and hand the connection
/// to the backend's `accept_control_handshake`. The peer's hypervisor-stamped
/// `VmId` rides through `from_owned_hvsocket` into `PeerInfo.vm_id`.
async fn handshake_one_conn(
    backend: Arc<NativeWindowsVmBackend>,
    sandbox_id: SandboxId,
    owned: OwnedHvSocket,
) -> Result<(), SandboxError> {
    let (sock, peer_vm_id) = owned.into_parts();
    let mut conn = Connection::from_owned_hvsocket(sock, peer_vm_id)
        .map_err(|e| SandboxError::Backend(format!("wrap hvsocket: {e}")))?;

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
            "claimed sandbox_id does not match this listener's UVM",
        )
        .await;
        return Err(SandboxError::Backend(
            "sandbox_id mismatch on per-UVM listener".into(),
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
    use proxenos_audit::SqliteAuditLog;
    use proxenos_capabilities::{
        CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
    };
    use proxenos_credentials::BrokerImpl;
    use proxenos_credentials::backend::MemoryBackend;
    use proxenos_store::Store;
    use std::os::windows::io::OwnedSocket;
    use tempfile::TempDir;
    use time::format_description::well_known::Rfc3339;

    /// The cheap, always-run half of the create path: the pure millicore ->
    /// whole-vCPU round-up (no HCS). Mirrors the AVF twin's test.
    #[test]
    fn cpu_count_and_effective_rounds_up() {
        for (millicores, cores, effective) in [
            (0, 1, 1000),
            (1, 1, 1000),
            (999, 1, 1000),
            (1000, 1, 1000),
            (1001, 2, 2000),
            (1500, 2, 2000),
            (2000, 2, 2000),
            (2001, 3, 3000),
        ] {
            assert_eq!(
                NativeWindowsVmBackend::cpu_count_and_effective(millicores),
                (cores, effective),
                "millicores={millicores}"
            );
        }
    }

    struct TestEnv {
        pool: sqlx::SqlitePool,
        capabilities: Arc<dyn CapabilityEngine>,
        backend: Arc<NativeWindowsVmBackend>,
    }

    async fn test_env(tmp: &TempDir) -> TestEnv {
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
        let backend = Arc::new(NativeWindowsVmBackend::new(NativeWindowsVmBackendDeps {
            state_dir: tmp.path().to_path_buf(),
            store: Arc::new(SandboxStore::new(pool.clone())),
            audit,
            attribution: Arc::new(Attribution::new()),
            broker,
            guest_kernel: tmp.path().join("bzImage"),
            guest_initrd: tmp.path().join("initrd.img"),
            // The synthetic handshake tests use a TCP-loopback `Connection`, never a
            // real HvSocket bind, so the production default suffices (no `BA`).
            control_service_principals:
                NativeWindowsVmBackendDeps::DEFAULT_CONTROL_SERVICE_PRINCIPALS.to_vec(),
            egress: None,
            inference: None,
            // Unused by the synthetic handshake tests (they drive a loopback
            // `Connection` directly, never create/start/shutdown a UVM); a
            // placeholder pipe the test never connects to.
            helper: HelperClient::new(r"\\.\pipe\proxenos-hcs-helper-unit-test"),
        }));
        TestEnv {
            pool,
            capabilities,
            backend,
        }
    }

    /// A synthetic daemon-side + guest-side [`Connection`] pair over a TCP loopback
    /// socket. `from_owned_hvsocket` is the only Windows constructor that stamps
    /// `PeerInfo.vm_id`, and it adopts an `OwnedSocket` as a `tokio::net::TcpStream`
    /// — a real loopback TCP socket IS such a stream, so it is the natural synthetic
    /// vehicle (no real HvSocket, no UVM, no SDDL bind). The daemon side carries
    /// `daemon_vm_id` as its stamped peer; the guest side's stamped id is irrelevant
    /// (only the daemon reads `peer().vm_id`).
    fn loopback_conn_pair(daemon_vm_id: Guid) -> (Connection, Connection) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let client = std::net::TcpStream::connect(addr).unwrap();
        let (server, _) = listener.accept().unwrap();
        let daemon =
            Connection::from_owned_hvsocket(OwnedSocket::from(server), daemon_vm_id).unwrap();
        let guest =
            Connection::from_owned_hvsocket(OwnedSocket::from(client), Guid::from_bytes([0u8; 16]))
                .unwrap();
        (daemon, guest)
    }

    /// Happy path: matching nonce AND matching GUID attribution -> the daemon sends
    /// `SandboxControlReady` (echoing the request_id) and registers the live
    /// control channel.
    #[tokio::test]
    async fn handshake_accepts_matching_nonce_and_attribution() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        let nonce = [7u8; 32];

        env.backend
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);
        env.backend
            .vm_attribution
            .write()
            .await
            .insert(vm_id, sandbox_id);

        let (daemon, mut guest) = loopback_conn_pair(vm_id);
        env.backend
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
        assert!(env.backend.has_live_control_channel(sandbox_id).await);
        // The nonce is consumed on a successful handshake.
        assert!(
            !env.backend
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
        let env = test_env(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());

        env.backend
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, [1u8; 32]);
        env.backend
            .vm_attribution
            .write()
            .await
            .insert(vm_id, sandbox_id);

        let (daemon, mut guest) = loopback_conn_pair(vm_id);
        let result = env
            .backend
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
        assert!(!env.backend.has_live_control_channel(sandbox_id).await);
    }

    /// A correct nonce but a peer `VmId` that does not map to the claimed sandbox in
    /// `vm_attribution` is rejected (the GUID counterpart of the AVF peer-CID check).
    #[tokio::test]
    async fn handshake_rejects_attribution_mismatch() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let nonce = [9u8; 32];
        let bound_vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        let peer_vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());

        env.backend
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);
        // Attribution maps a DIFFERENT GUID -> the connecting peer's GUID is unknown.
        env.backend
            .vm_attribution
            .write()
            .await
            .insert(bound_vm_id, sandbox_id);

        let (daemon, mut guest) = loopback_conn_pair(peer_vm_id);
        let result = env
            .backend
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
        assert!(!env.backend.has_live_control_channel(sandbox_id).await);
    }

    /// `reconcile_at_startup` marks every live `native_windows_vm` row `Orphaned`
    /// with reason `"daemon_restart"` — HCS systems never survive a daemon restart.
    /// Store-only; no UVM.
    #[tokio::test]
    async fn reconcile_orphans_live_windows_rows() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(&tmp).await;

        let (user, session) = seed_user_session(&env.pool).await;
        let cap = env
            .capabilities
            .issue(
                CapabilityGrant::SandboxExec {
                    sandbox_patterns: vec!["*".into()],
                },
                CapabilityBinding::Session(session),
                user,
                session,
                None,
                "reconcile-test".into(),
            )
            .await
            .unwrap();
        let sandbox_id = SandboxId(Uuid::new_v4());
        seed_windows_sandbox_row(&env.pool, sandbox_id, user, session, &cap.id.0.to_string()).await;

        let store = SandboxStore::new(env.pool.clone());
        assert_eq!(store.list_active_native_windows().await.unwrap().len(), 1);

        let report = env.backend.reconcile_at_startup().await.unwrap();
        assert_eq!(report.probed, 1);
        assert_eq!(report.orphaned_terminated, 1);
        assert!(store.list_active_native_windows().await.unwrap().is_empty());
    }

    /// users + auth_methods + sessions fixture rows (the attach_channel seeding,
    /// verbatim in shape).
    async fn seed_user_session(pool: &sqlx::SqlitePool) -> (UserId, SessionId) {
        let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        let later = (OffsetDateTime::now_utc() + time::Duration::days(1))
            .format(&Rfc3339)
            .unwrap();
        let user_id = Uuid::new_v4();
        let auth_id = Uuid::new_v4();
        let session_id = Uuid::new_v4();

        sqlx::query(
            "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
             VALUES (?, ?, ?, 'active', ?, ?)",
        )
        .bind(user_id.to_string())
        .bind(format!("user-{}", &user_id.to_string()[..8]))
        .bind("Windows Reconcile Fixture")
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
             VALUES (?, ?, 'local_os', ?, ?)",
        )
        .bind(auth_id.to_string())
        .bind(user_id.to_string())
        .bind(format!("{{\"uid_or_sid\":\"{auth_id}\"}}"))
        .bind(&now)
        .execute(pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, \
                client_host, opened_at, expires_at) \
             VALUES (?, ?, ?, 'windows-reconcile-fixture', '0.0.0', 'localhost', ?, ?)",
        )
        .bind(session_id.to_string())
        .bind(user_id.to_string())
        .bind(auth_id.to_string())
        .bind(&now)
        .bind(&later)
        .execute(pool)
        .await
        .unwrap();

        (UserId(user_id), SessionId(session_id))
    }

    /// Minimal `native_windows_vm` `sandboxes` row so reconcile's orphan audit
    /// (attributed via `actor_sandbox`) satisfies the FK — in production the create
    /// path writes this row.
    async fn seed_windows_sandbox_row(
        pool: &sqlx::SqlitePool,
        sandbox: SandboxId,
        owner: UserId,
        session: SessionId,
        authorizing_capability: &str,
    ) {
        let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        sqlx::query(
            "INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, \
                authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, \
                created_at, label) \
             VALUES (?, 'native_windows_vm', 'reconcile-test-uvm', ?, ?, ?, ?, ?, 1000, ?, \
                'reconcile-test')",
        )
        .bind(sandbox.0.to_string())
        .bind(owner.0.to_string())
        .bind(session.0.to_string())
        .bind(authorizing_capability)
        .bind(Vec::<u8>::new())
        .bind(Vec::<u8>::new())
        .bind(&now)
        .execute(pool)
        .await
        .unwrap();
    }
}
