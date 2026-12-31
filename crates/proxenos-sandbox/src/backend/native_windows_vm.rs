// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`NativeWindowsVmBackend`] — native sandbox creation via the Windows Host
//! Compute Service (HCS) over a Linux UVM. The structural twin of the macOS AVF
//! backend (`super::native_macos_vm::NativeMacOsVmBackend`): the VMM binding
//! swaps, everything above it (the `SandboxControlFrame` protocol, the
//! `SandboxControlHello` nonce handshake, the in-guest hardening, the frozen
//! [`SandboxRegistry`](crate::SandboxRegistry) trait) carries over unchanged.
//! Where AVF wraps `proxenos_avf` over vsock, this wraps [`proxenos_hcs`] over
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
//! backend-local [`Guid`] -> [`SandboxId`] map (`NativeWindowsVmBackend::vm_attribution`)
//! and the trait's vsock method returns `None` on Windows — exactly as it already
//! does on Linux. No trait change; the frozen surface holds.
//!
//! All HCS-touching code is `#[cfg(target_os = "windows")]`-gated (the module is
//! declared behind that cfg in [`super`]); macOS and Linux builds skip it entirely.

use crate::attach::{AttachCommand, AttachSession};
use crate::attribution::Attribution;
use crate::backend::CreateActor;
use crate::backend::control_host::{
    ControlHost, ControlListener, PeerAttribution, PendingCredentials, ReconcileReport,
    orphan_active_rows, read_bound_control_hello, serve_control_connections,
};
use crate::backend::gate::{ExitGate, wall_clock_retry_backoff};
use crate::backend::harness_image::ImageFormat;
use crate::egress::EgressProxy;
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecStop, ExecutionReport, Signal};
use crate::inference::InferenceConnectionSink;
use crate::record::SandboxRecord;
use crate::sandbox::{Sandbox, SandboxKind, TerminationReason};
use crate::spec::{HARNESS_IMAGE_BYTES, Mount, NetworkingMode, SandboxKindRequest, SandboxSpec};
use crate::store::SandboxStore;
use crate::supervisor::{SandboxControlHello, SandboxSupervisor};
use async_trait::async_trait;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_capabilities::CapabilityCheckPass;
use proxenos_credentials::Broker;
use proxenos_hcs::{
    ComputeSystemDocument, HvSocketListener, OwnedHvSocket, SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES,
};
use proxenos_hcs_helper::HelperClient;
use proxenos_ipc::{Connection, PeerInfo};
use proxenos_proto::audit::{SandboxCreateFailedPayload, SandboxCreatedPayload};
use proxenos_types::{Guid, SandboxId, SessionId, TaskId, UserId};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use time::OffsetDateTime;
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

/// The scoped principals for the port-564 Plan9 service-table entry: LocalSystem +
/// the vmwp virtual account (`SID_VIRTUAL_MACHINES`) that vp9fs binds the port under —
/// the recorded S2 set (Mjolnir 2026-07-21), NEVER World. Unlike the daemon-bound
/// control/egress/inference entries, this omits the daemon's own user SID: the
/// daemon binds no listener on 564 (vp9fs serves the share host-side), so it is not
/// a party on this plane. (byzantion/9.7; the as-built recast of ledger 9.)
const PLAN9_SERVICE_PRINCIPALS: &[&str] = &[SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES];

/// Per-sandbox runtime state held by the backend after a successful `create()`.
/// Dropped from the map by `destroy()` after the UVM has been shut down, or by the
/// supervisor task when it observes the wall-clock cap.
///
/// `pub(super)` so the sibling [`super::windows_uvm_supervisor_task`] module can
/// name the type in its `Context`. The fields stay private — only the backend
/// constructs and consumes the struct.
///
/// Mirrors [`super::native_macos_vm`]'s `ActiveVm`, swapping the AVF identity for
/// the compute-system [`Guid`] (the HvSocket `VmId` stamped onto inbound
/// connections). The privileged helper owns the actual HCS handle; both destroy
/// and the wall-clock supervisor address it by GUID. Per-VM
/// `VZVirtioSocketListener` handles become per-service HvSocket accept-loop
/// handles.
pub(super) struct ActiveUvm {
    /// The compute-system GUID — both the HvSocket `VmId` the guest's control
    /// connection is attributed by (via the backend-local
    /// [`NativeWindowsVmBackend::vm_attribution`] map) AND the key `destroy()` /
    /// the supervisor pass to the helper to shut the UVM down. The 128-bit GUID
    /// counterpart of the AVF twin's `cid: u32`.
    ///
    /// M12.5b: the `Arc<ComputeSystem>` handle is gone — the privileged helper
    /// holds it (process-bound; last-handle-close terminates the UVM, but not after a
    /// restart of Windows' VM service: owed release-readiness/t6/08). The backend
    /// owns only the `vm_id` and asks the helper to shut down by it.
    vm_id: Guid,
    /// Coordinates the wall-clock supervisor vs. `destroy()`'s cleanup path — same
    /// shape as the AVF twin.
    gate: Arc<ExitGate>,
    /// Supervisor task join handle. `destroy()` aborts it after the cleanup mutex
    /// is taken.
    supervisor: tokio::task::JoinHandle<()>,
    /// The per-UVM HvSocket accept loops: control, and egress and inference when
    /// their channels are wired. Dropping the entry aborts them, which drops
    /// each loop's [`HvSocketListener`]; its `Drop` closes the socket and
    /// releases the parked blocking `accept`.
    pub(super) accept: super::AcceptTasks,
    /// The recipe's harness image this UVM attaches at LUN 1, when the spec
    /// carries one: its lock and this VM's ACE, released only after an
    /// OBSERVED stop (see [`HarnessImageHold`]).
    harness_image: Option<HarnessImageHold>,
}

impl ActiveUvm {
    /// Move the harness image's hold out of the entry, for the wall-clock arm
    /// to release after its observed stop.
    pub(super) fn take_harness_image(&mut self) -> Option<HarnessImageHold> {
        self.harness_image.take()
    }
}

/// One sandbox's hold on the recipe's harness image (release-readiness
/// harness image): proxd's READ handle + `LockFileEx` on the VHDX, and the
/// per-VM worker account's read/write ACE proxd granted on it.
///
/// Dropping it IS the release: the ACE is revoked, then the lock closed.
/// So it is dropped only where the UVM is known stopped — a failure before
/// `create_uvm`, or after a `shutdown_uvm` that returned `Ok`; a stop that
/// was not confirmed hands it to a task of
/// [`NativeWindowsVmBackend::unconfirmed_stops`] instead, which keeps both
/// until the helper confirms the stop or proxd ends (then the next start's
/// reconcile sweep removes the ACE). A create future dropped mid-flight
/// drops it too: the plan's "async job dropped" row.
///
/// A file this launch created whose UVM never started is deleted at that
/// release, best-effort (rr-hib-13 (1)): nothing wrote it, and a later
/// launch would adopt it as `old` and fail its fsck on zeros, every time
/// (D7). Firecracker and AVF need no such delete: they keep the file and
/// the next launch formats it as `new`, since it has no allocated blocks.
pub(super) struct HarnessImageHold {
    /// `None` only inside `drop`, which may consume it to delete the file.
    lock: Option<proxenos_hcs::ImageLock>,
    /// The VM whose ACE this hold granted (set before the grant, so a grant
    /// that fails half-way is still revoked; revoking an absent ACE is a
    /// no-op).
    vm_ace: Option<Guid>,
    /// This launch created the file and its UVM has not started: the
    /// release deletes it. Cleared once the start succeeds, and while a stop
    /// is not confirmed.
    delete_on_release: bool,
}

impl HarnessImageHold {
    /// Create (when absent) or adopt the image at `path`, lock it, run the
    /// adopt checks, and grant `vm_id`'s ACE — all before `create_uvm`.
    /// Blocking (file and virtual-disk calls). Returns the format decision
    /// with it: `Some` only when this launch created the file (D7: a crash
    /// after a create leaves a file a later launch refuses at its fsck, and
    /// "delete it to reset" is the remedy, never a host-side content probe).
    fn open(
        path: &Path,
        owner_sid: &str,
        vm_id: Guid,
    ) -> Result<(Self, Option<ImageFormat>), SandboxError> {
        let refuse = |e: proxenos_hcs::ImageError| image_refusal(path, e);
        let (lock, created) = match proxenos_hcs::ImageLock::acquire(path) {
            Ok(lock) => (lock, false),
            Err(e) if e.is_not_found() => {
                proxenos_hcs::create_virtual_disk(path, HARNESS_IMAGE_BYTES, owner_sid)
                    .map_err(refuse)?;
                // A file this call created but cannot lock has no hold to
                // reset it, and a later launch would adopt it unformatted
                // (D7): delete it, best-effort. A handle another proxd
                // opened in between shares no delete, so the delete then
                // fails and the file is theirs.
                let lock = proxenos_hcs::ImageLock::acquire(path).map_err(|e| {
                    if let Err(delete) = std::fs::remove_file(path) {
                        tracing::warn!(
                            image = %path.display(),
                            error = %delete,
                            "could not delete the harness image this launch created and could \
                             not lock: if another proxd holds it, it is theirs; otherwise a \
                             later launch fails its check until it is deleted"
                        );
                    }
                    refuse(e)
                })?;
                (lock, true)
            }
            Err(e) => return Err(refuse(e)),
        };
        let mut hold = Self {
            lock: Some(lock),
            vm_ace: None,
            delete_on_release: created,
        };
        hold.image()
            .check_adoptable(owner_sid, HARNESS_IMAGE_BYTES)
            .map_err(refuse)?;
        hold.vm_ace = Some(vm_id);
        hold.image().grant_vm_ace(&vm_id).map_err(refuse)?;
        tracing::info!(
            image = %path.display(),
            %vm_id,
            created,
            "harness image locked and granted to the VM"
        );
        Ok((hold, created.then(ImageFormat::fresh)))
    }

    fn image(&self) -> &proxenos_hcs::ImageLock {
        self.lock.as_ref().expect("the lock is taken only by drop")
    }

    /// The image's path.
    pub(super) fn path(&self) -> &Path {
        self.image().path()
    }

    /// The UVM started: the guest may have written the image, so it is
    /// never deleted from here on.
    fn started(&mut self) {
        self.delete_on_release = false;
    }
}

impl Drop for HarnessImageHold {
    fn drop(&mut self) {
        let Some(lock) = self.lock.take() else { return };
        if let Some(vm_id) = self.vm_ace.take()
            && let Err(e) = lock.revoke_vm_ace(&vm_id)
        {
            tracing::warn!(
                image = %lock.path().display(),
                %vm_id,
                error = %e,
                "could not revoke the VM's ACE on the harness image; the next start's \
                 reconcile sweep removes it"
            );
        }
        if self.delete_on_release {
            let path = lock.path().to_path_buf();
            if let Err(e) = lock.delete() {
                tracing::warn!(
                    image = %path.display(),
                    error = %e,
                    "could not delete the harness image this launch created and never \
                     started; a later launch fails its check until it is deleted"
                );
            }
        }
        // Otherwise `lock` drops here: unlock, then close.
    }
}

/// The typed refusal for a harness-image failure: a held lock is
/// `unavailable` (the FC/AVF text), a file this daemon may not adopt names
/// the path and the remedy, anything else is a backend error.
fn image_refusal(path: &Path, e: proxenos_hcs::ImageError) -> SandboxError {
    match e {
        proxenos_hcs::ImageError::InUse => SandboxError::ResourceUnavailable(format!(
            "the harness image {} is in use by another sandbox or another proxd",
            path.display()
        )),
        proxenos_hcs::ImageError::NotAdoptable(_) => SandboxError::InvalidSpec(format!(
            "the harness image {} cannot be used: {e}; delete it to reset",
            path.display()
        )),
        proxenos_hcs::ImageError::Io { .. } => {
            SandboxError::Backend(format!("harness image {}: {e}", path.display()))
        }
    }
}

/// Ask the helper to stop a failed create's UVM until it confirms, on the wall
/// clock's schedule, and only then release the image. Two things end this: that
/// confirmation, or proxd, whose end drops the task and the image with it.
///
/// `delete_image` is the hold's own `delete_on_release`, taken off it until the
/// stop is confirmed: a UVM that may still run keeps its file when proxd ends.
async fn stop_until_confirmed(
    helper: HelperClient,
    vm_id: Guid,
    sandbox_id: SandboxId,
    image: Option<HarnessImageHold>,
    delete_image: bool,
    backoff: fn(u32) -> std::time::Duration,
) {
    let mut failed_attempts: u32 = 0;
    loop {
        failed_attempts = failed_attempts.saturating_add(1);
        tokio::time::sleep(backoff(failed_attempts)).await;
        match helper.shutdown_uvm(vm_id).await {
            Ok(()) => break,
            Err(e) => tracing::warn!(
                sandbox_id = %sandbox_id,
                vm_id = %vm_id,
                attempt = failed_attempts,
                error = format!("{e:#}"),
                "windows create: the failed create's UVM is still not confirmed stopped; \
                 asking again"
            ),
        }
    }
    tracing::info!(
        sandbox_id = %sandbox_id,
        vm_id = %vm_id,
        "windows create: the failed create's UVM is confirmed stopped"
    );
    release_after_stop(image, delete_image);
}

/// Release a failed create's image, its UVM's stop confirmed: only now does the
/// file go with it, if `delete_image` says that this launch created it for a UVM
/// that never started.
fn release_after_stop(image: Option<HarnessImageHold>, delete_image: bool) {
    if let Some(mut image) = image {
        image.delete_on_release = delete_image;
    }
}

/// A startup survivor retained when reconcile has to let the daemon start
/// degraded. These rows have no [`ActiveUvm`] because they predate this daemon
/// process, but `destroy()` still needs an addressable UVM identity and a
/// per-sandbox cleanup gate.
struct DegradedSurvivor {
    /// Parsed `uvm_<guid>` identity, or `None` for a row whose persisted handle
    /// cannot safely name an HCS compute system.
    vm_id: Option<Guid>,
    /// Serializes concurrent operator destroys without holding the registry
    /// lock across the helper, store, or audit awaits.
    cleanup_in_progress: Mutex<()>,
}

/// Constructor inputs for [`NativeWindowsVmBackend::new`]. Bundled rather than
/// passed positionally (clippy `too_many_arguments`); mirrors
/// `super::native_macos_vm`'s deps struct. The guest boots from a read-only VHDX
/// rootdisk (`guest_rootdisk`) attached over SCSI (byzantion/9.9); the fat
/// initramfs boot arm was retired at byzantion/9.10.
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
    /// `NativeWindowsVmBackend::vm_attribution` map instead.
    pub attribution: Arc<Attribution>,
    /// Credential broker, used by the post-handshake credential-delivery path.
    pub broker: Arc<dyn Broker>,
    /// Path to the Linux kernel the HCS `LinuxKernelDirect` document loads
    /// (`${state_dir}/windows-guest/bzImage`).
    pub guest_kernel: PathBuf,
    /// The read-only VHDX rootdisk (`${state_dir}/windows-guest/rootdisk.vhdx`),
    /// attached over SCSI so the guest boots `root=/dev/sda ro`, initrd-less
    /// (byzantion/9.9). The sole boot medium — the fat-initramfs arm was retired at
    /// byzantion/9.10.
    pub guest_rootdisk: Option<PathBuf>,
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
    /// The managed harness collection (`%LOCALAPPDATA%\proxenos-recipes`) and
    /// the image file name inside each recipe folder (`harness_image.vhdx`),
    /// both from `proxenos_recipes::harness_folder` (which this crate cannot
    /// depend on). Read only by the startup reconcile's ACE sweep; `None`
    /// (no `LOCALAPPDATA`, or a test) skips the sweep.
    pub harness_images: Option<(PathBuf, &'static str)>,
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
    /// Linux kernel image path (`${state_dir}/windows-guest/bzImage`).
    guest_kernel: PathBuf,
    /// Read-only VHDX rootdisk path — the guest boots `root=/dev/sda ro` off it
    /// (byzantion/9.9; the sole boot medium after the 9.10 initramfs retirement).
    guest_rootdisk: Option<PathBuf>,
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
    /// Rows deliberately left active after a degraded startup reconcile. Unlike
    /// [`Self::active_vms`], these have no process-local tasks to abort; they
    /// retain just enough identity for a later operator `destroy()` to ask the
    /// helper to shut the surviving UVM down.
    degraded_survivors: Arc<RwLock<HashMap<SandboxId, Arc<DegradedSurvivor>>>>,
    /// Backend-local GUID -> SandboxId map. The 128-bit compute-system GUID the
    /// HvSocket peer presents cannot ride the frozen
    /// `attribute_connection_vsock` (`u32`); this is its replacement. Populated in
    /// `create()`, consulted in `accept_control_handshake`, cleared in `destroy()`.
    vm_attribution: Arc<RwLock<HashMap<Guid, SandboxId>>>,
    /// The shared control-channel state (nonces, pending
    /// credentials, live channels, exec-id allocator) —
    /// single-sourced in [`ControlHost`] (byzantion/7.1).
    control: ControlHost,
    /// See [`NativeWindowsVmBackendDeps::harness_images`].
    harness_images: Option<(PathBuf, &'static str)>,
    /// One [`stop_until_confirmed`] for each failed create whose UVM's stop was
    /// not confirmed: no row names that UVM, so nothing else asks again. Each
    /// holds its harness image. Dropping the backend aborts them.
    unconfirmed_stops: std::sync::Mutex<tokio::task::JoinSet<()>>,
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
            audit: deps.audit.clone(),
            attribution: deps.attribution,
            guest_kernel: deps.guest_kernel,
            guest_rootdisk: deps.guest_rootdisk,
            control_service_principals: deps.control_service_principals,
            bind_principal_sid,
            helper: deps.helper,
            egress: deps.egress,
            inference: deps.inference,
            active_vms: Arc::new(RwLock::new(HashMap::new())),
            degraded_survivors: Arc::new(RwLock::new(HashMap::new())),
            vm_attribution: Arc::new(RwLock::new(HashMap::new())),
            control: ControlHost::new("native_windows_vm", deps.audit, deps.broker),
            harness_images: deps.harness_images,
            unconfirmed_stops: std::sync::Mutex::new(tokio::task::JoinSet::new()),
        }
    }

    /// Whether a `LiveControlChannel` has been installed for the given sandbox —
    /// i.e. whether the entrypoint inside the UVM completed the
    /// `SandboxControlHello` handshake. Mirrors the AVF twin's accessor; consulted
    /// by the handshake unit tests (and the future M12.4 live twin).
    pub async fn has_live_control_channel(&self, sandbox_id: SandboxId) -> bool {
        self.control.has_live_control_channel(sandbox_id).await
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
        Ok((proxenos_types::hex(&bytes), bytes))
    }

    /// Round a millicore CPU request up to a whole vCPU count (HCS requires an
    /// integer count), clamped to at least 1, returning `(cpu_count,
    /// effective_millicores)`. Pure arithmetic — unit-tested directly without HCS.
    /// Verbatim from the AVF twin.
    fn cpu_count_and_effective(cpu_millicores: u32) -> (usize, u32) {
        let count = (cpu_millicores / 1000 + u32::from(!cpu_millicores.is_multiple_of(1000))).max(1)
            as usize;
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
        egress_caps: crate::EgressCapabilities,
    ) -> Result<Sandbox, SandboxError> {
        if matches!(spec.kind_requested, SandboxKindRequest::Wasm) {
            return Err(SandboxError::KindMismatch {
                operation: "create",
                expected: SandboxKind::NativeWindowsVm,
                actual: SandboxKind::WasmInstance,
            });
        }
        // Every guest path rides the kernel command line; validated before
        // the sandbox id exists.
        super::validate_guest_mount_paths(&spec.mounts)?;

        let actor = CreateActor {
            user: owner,
            session: by_session,
            task: owning_task,
        };
        let sandbox_id = SandboxId(Uuid::new_v4());
        // The compute-system GUID IS the HvSocket `VmId`. Random 128-bit — no CID
        // allocator (the AVF twin's `next_cid`); a daemon restart can't collide.
        let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        let (nonce_hex, nonce_bytes) = Self::fresh_nonce_pair()?;

        // release-readiness harness image: create (when absent) or adopt the
        // recipe's VHDX, lock it, check it and grant THIS VM's worker account
        // its ACE, all before any HCS call — so a held or planted image
        // refuses with no compute system to roll back, and the worker can
        // open it at create. From here every failure either drops the hold (the
        // UVM never existed, or its stop was confirmed) or gives it to the task
        // that goes on asking for that stop (`stop_until_confirmed`).
        let mut image_hold: Option<HarnessImageHold> = None;
        let image_format = match spec.mounts.iter().find_map(|m| match m {
            Mount::HarnessImage { image, .. } => Some(image.clone()),
            _ => None,
        }) {
            None => None,
            Some(path) => {
                // LUN 1 behind the LUN-0 rootdisk is what makes the image the
                // guest's `/dev/sdb`, the node its token names.
                if self.guest_rootdisk.is_none() {
                    return Err(SandboxError::FeatureUnsupported(
                        "a harness image needs the VHDX rootdisk boot (the image rides SCSI \
                         LUN 1 behind it); this daemon has no guest rootdisk"
                            .into(),
                    ));
                }
                let owner = self.bind_principal_sid.clone().ok_or_else(|| {
                    SandboxError::Backend(
                        "the daemon's user SID is unknown, so no harness image can be created \
                         or adopted"
                            .into(),
                    )
                })?;
                let (hold, format) = tokio::task::spawn_blocking(move || {
                    HarnessImageHold::open(&path, &owner, vm_id)
                })
                .await
                .map_err(|e| SandboxError::Backend(format!("harness image task: {e}")))??;
                image_hold = Some(hold);
                Some(format)
            }
        };

        // v1.0/3.5 + 7.4 (M12.5a): egress / inference env is injected iff each
        // channel is wired; the data-plane HvSocket listeners are bound + their
        // accept loops spawned further down (per-UVM => the listener is the
        // attribution, nonce-free). The inference channel exists iff the recipe
        // targets `proxenos://broker` (the spec carries `Mount::InferenceSocket`)
        // AND the sink is wired — fail-closed, matching the listener install. No
        // agent channel: HCS refuses `Mount::AgentSocket` (the translator below).
        // Literal env rides the cmdline; credentials are deferred to the
        // post-handshake `CredentialEnv` frame, verbatim from the AVF twin.
        let egress_wired =
            self.egress.is_some() && matches!(spec.networking, NetworkingMode::DnsAllowList(_));
        let inference_wired =
            self.inference.is_some() && spec.mounts.contains(&Mount::InferenceSocket);
        let (literal_env, pending_creds) = super::cmdline::guest_env_literals(
            super::cmdline::GuestCmdlineShape::WindowsVm,
            &spec,
            super::cmdline::GuestChannels {
                egress: egress_wired,
                inference: inference_wired,
                agent: false,
            },
        )?;

        // Translate spec mounts into cmdline tokens + Plan9 shares (byzantion/9.7).
        // `Tmpfs` -> a guest-side `proxenos.tmpfs.<n>` token; a writable/ro `Bind`
        // -> a `proxenos.mount9p.<i>=564:<aname>:<guest>:<ro|rw>` token plus a Plan9
        // share that goes to the helper with the start (Windows' vp9fs serves it
        // host-side over HvSocket port 564 — the AVF-twin shape; the daemon binds no
        // 564 listener).
        // `DaemonSocket` is vsock-only (never bind-mounted, ADR-0007 D1);
        // `InferenceSocket` gates the inference data-plane, not a mount. More than
        // MAX_PLAN9_SHARES Binds is a typed refusal here — returned before any HCS
        // call, so no compute system is created (this replaces the 9.1 groundwork's
        // blanket Bind refusal / the former M12.3 silent drop).
        let (mount_tokens, plan9_shares) = crate::codec::translate_windows_mounts(
            &spec.mounts,
            proxenos_hcs::PLAN9_PORT,
            image_format.as_ref().map(Option::as_ref),
        )?;

        // Kernel cmdline, bounded before the VM exists (R24, `future/0144`).
        // The boot tokens (`console=ttyS0` for the COM0 pipe,
        // `proxenos.transport=hvsock`, the SCSI VHDX root) are in
        // `assemble_guest_cmdline`.
        let cmdline = super::cmdline::assemble_guest_cmdline(
            super::cmdline::GuestCmdlineShape::WindowsVm,
            sandbox_id,
            &nonce_hex,
            spec.limits.pids_max,
            &literal_env,
            &mount_tokens,
            image_format.is_some(),
        )?;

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
        // The sandbox boots off the read-only VHDX rootdisk (attached via
        // `.scsi_rootdisk()` below), so it never calls `.initrd()` — `InitRdPath` is
        // omitted from the document. (The `.initrd()` builder is the control-only
        // HCS smoke test's path, which this VHDX boot does not use.)
        let mut doc_builder = ComputeSystemDocument::new(proxenos_hcs::VM_OWNER)
            .kernel(own_path(&self.guest_kernel)?, cmdline)
            .resources(memory_mib, cpu_count as u32)
            .com0_named_pipe(com0_pipe.clone())
            .service(&control_svc, true, &bind_principals);
        if let Some(rootdisk) = &self.guest_rootdisk {
            doc_builder = doc_builder.scsi_rootdisk(own_path(rootdisk)?);
        }
        if let Some(hold) = &image_hold {
            doc_builder =
                doc_builder.scsi_harness_image(hold.path().to_string_lossy().into_owned());
        }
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
        // Plan9 shares (byzantion/9.7): each host `Bind` is one, muxed on port 564
        // (vp9fs serves host-side). The document holds the device and lists none: the
        // helper adds them after the start, with this user's own rights (owed
        // release-readiness/t6/03). The single 564 service-table entry is scoped to
        // `PLAN9_SERVICE_PRINCIPALS` (LocalSystem + the vmwp virtual account — the
        // recorded S2 set, never World) and DELIBERATELY omits the daemon's own SID that the
        // control/egress/inference entries carry: the daemon binds no listener on
        // 564, so it is not a party on the share plane.
        if !plan9_shares.is_empty() {
            doc_builder = doc_builder.plan9_device().service(
                &proxenos_hcs::service_guid_for_port(proxenos_hcs::PLAN9_PORT),
                true,
                PLAN9_SERVICE_PRINCIPALS,
            );
        }
        let document = doc_builder.to_json();
        let shares: Vec<_> = plan9_shares
            .into_iter()
            .map(|s| proxenos_proto::hcs_helper::SharedFolder {
                name: s.aname,
                host_path: s.host.to_string_lossy().into_owned(),
                read_only: Some(s.readonly),
            })
            .collect();

        // 1. Ask the privileged helper to create the compute system. The helper
        //    holds the HCS handle (process-bound; last-handle-close terminates the
        //    UVM, but not after a restart of Windows' VM service: owed
        //    release-readiness/t6/08) so the per-user daemon never holds the elevated
        //    token. The compute-system GUID IS the HvSocket `VmId` the host listener binds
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
            // A failed call may still have left a UVM in the helper (a reply
            // lost after the create): a held image is released only once the
            // helper confirms there is none (its `Ok` for an id that Windows does
            // not know).
            if image_hold.is_some() {
                self.stop_after_failed_create(vm_id, sandbox_id, image_hold.take())
                    .await;
            }
            // `{e:#}`: the helper's reason (an M5 refusal, HCS's HRESULT)
            // is the anyhow chain's inner context, which `{e}` drops.
            self.audit_create_failed(actor, &spec, "hcs_create", &format!("{e:#}"), pass)
                .await;
            return Err(SandboxError::Backend(format!("helper create: {e:#}")));
        }

        // 2. Bind the HOST control listener now that the VM exists, but BEFORE
        //    `start` — so the host is already listening when the guest dials,
        //    closing the AVF post-start race (on AVF the vsock device exists only
        //    post-start). On bind failure, ask the helper to shut the
        //    created-but-unstarted UVM down (the daemon holds no handle to drop).
        let listener = match HvSocketListener::bind(vm_id, control_svc) {
            Ok(l) => l,
            Err(e) => {
                self.stop_after_failed_create(vm_id, sandbox_id, image_hold.take())
                    .await;
                self.audit_create_failed(actor, &spec, "hvsocket_bind", &e.to_string(), pass)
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
                    self.stop_after_failed_create(vm_id, sandbox_id, image_hold.take())
                        .await;
                    self.audit_create_failed(
                        actor,
                        &spec,
                        "hvsocket_egress_bind",
                        &e.to_string(),
                        pass,
                    )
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
                    self.stop_after_failed_create(vm_id, sandbox_id, image_hold.take())
                        .await;
                    self.audit_create_failed(
                        actor,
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
        self.control
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce_bytes);
        if !pending_creds.is_empty() {
            self.control.pending_credentials.write().await.insert(
                sandbox_id,
                PendingCredentials {
                    owning_task,
                    entries: pending_creds,
                },
            );
        }
        // future/0214: this tier's guest has no writable `/run/proxenos` (a
        // read-only rootdisk that bakes no run dir, and no run-dir tmpfs on
        // its command line), so the egress refusal notice is UNDELIVERABLE
        // here: no tag-21 slot, and a refusal's status line names its reason
        // but points at no file (the operator's ruling
        // rr-refusal-legibility-12, 2026-11-04;
        // owed/release-readiness/t13/52 for parity).
        let egress_notice = egress_wired.then(crate::egress::EgressNotice::undeliverable);

        // 4. Spawn the control accept loop (the listener moved in) BEFORE start, so
        //    the host is already accepting when the guest dials.
        //    `accept` is dropped, which ends the loops, wherever this `create`
        //    ends before the insert (`AcceptTasks`).
        let (gate, shares_ready) = SharesGate::new(if shares.is_empty() {
            Shares::None
        } else {
            Shares::Coming
        });
        let mut accept = super::AcceptTasks::new();
        accept.spawn(run_hvsocket_control_loop(
            ControlService {
                listener,
                sandbox_id,
            },
            Arc::clone(self),
            sandbox_id,
            shares_ready,
        ));

        // 5. Boot the compute system and add its shares — delegated to the helper.
        if let Err(e) = start_with_shares(&self.helper, vm_id, shares, gate).await {
            self.forget_failed_create(accept, vm_id, sandbox_id).await;
            // Ask the helper to shut the created-but-unbooted UVM down.
            self.stop_after_failed_create(vm_id, sandbox_id, image_hold.take())
                .await;
            self.audit_create_failed(actor, &spec, "hcs_start", &e, pass)
                .await;
            return Err(SandboxError::Backend(format!("helper start: {e}")));
        }
        if let Some(hold) = &mut image_hold {
            hold.started();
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
            recipe_content_hash: spec.recipe_content_hash.clone(),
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
            network_policy_capability_id: egress_caps.network_policy,
            network_policy_blob: crate::codec::encode_network_policy_blob(&spec.networking),
        };
        if let Err(insert_err) = self.store.insert_sandbox(&record).await {
            self.forget_failed_create(accept, vm_id, sandbox_id).await;
            self.stop_after_failed_create(vm_id, sandbox_id, image_hold.take())
                .await;
            return Err(insert_err);
        }

        // 6b. Register the egress policy + spawn the data-plane accept loops now the
        //     row exists. Mirrors the AVF twin: register-before-spawn so a connection
        //     arriving the instant the guest dials finds a registered policy. The
        //     pre-bound listeners (step 2b) move into their loops here. The np cap is
        //     the `NetworkPolicy` capability the create-time gate validated (the gate
        //     guarantees `Some` whenever `networking` is `DnsAllowList`).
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
            accept.spawn(run_hvsocket_egress_loop(
                egress_listener,
                egress,
                sandbox_id,
            ));
        }
        if let (Some(inference_listener), Some(sink)) = (inference_listener, self.inference.clone())
        {
            let handle = sink.open(sandbox_id);
            accept.spawn(run_hvsocket_inference_loop(
                inference_listener,
                handle,
                sandbox_id,
            ));
        }

        // 7. Supervisor (wall-clock + gate; the HCS spontaneous-exit arm is deferred
        //    to M12.4/M12.5).
        let gate = Arc::new(ExitGate::default());
        // The gate is held from before the supervisor's start until the entry is
        // in the map: the supervisor's clean-up, which removes the entry, waits
        // for it. A `create` cancelled in between gives it back, and leaves the
        // UVM with its supervisor.
        let creating = Arc::clone(&gate);
        let until_inserted = creating.cleanup_in_progress.lock().await;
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
                live_control_channels: self.control.live_control_channels.clone(),
                pending_nonces: self.control.pending_nonces.clone(),
                pending_credentials: self.control.pending_credentials.clone(),
                egress: self.egress.clone(),
                active_vms: self.active_vms.clone(),
                harness_image_flush_ids: image_hold
                    .is_some()
                    .then(|| self.control.next_flush_id.clone()),
            },
        );

        self.active_vms.write().await.insert(
            sandbox_id,
            ActiveUvm {
                vm_id,
                gate,
                supervisor,
                accept,
                harness_image: image_hold.take(),
            },
        );
        // Before the append below, whose rollback takes the gate.
        drop(until_inserted);

        // Mount records are backend truth (byzantion/9.1): each writable/ro `Bind`
        // records `realization = "9p"` (the vp9fs Plan9 share wired at byzantion/9.7),
        // `Tmpfs` records "tmpfs"; the daemon-socket / inference channels are not
        // filesystem mounts and are skipped.
        let payload = SandboxCreatedPayload {
            recipe_content_hash: spec.recipe_content_hash.clone(),
            sandbox_id: sandbox_id.to_string(),
            kind: crate::codec::kind_str(SandboxKind::NativeWindowsVm).to_string(),
            owner_user: owner.to_string(),
            owning_task: owning_task.map(|t| t.to_string()).unwrap_or_default(),
            authorizing_capability: pass.capability_id().to_string(),
            effective_cpu_millicores,
            label: spec.label.clone(),
            mounts: crate::codec::mount_records(&spec.mounts, "9p"),
        };
        let event =
            proxenos_audit::build_event(payload, Some(owner), Some(by_session), owning_task, None);
        if let Err(e) = self.audit.append(event).await {
            return Err(self.roll_back_failed_append(sandbox_id, e).await);
        }

        Ok(sandbox)
    }

    /// The state that proxd holds for a UVM whose `create` failed with its
    /// control loop running. The guest may have its channel already, so the loop
    /// ends first.
    async fn forget_failed_create(
        &self,
        mut accept: super::AcceptTasks,
        vm_id: Guid,
        sandbox_id: SandboxId,
    ) {
        accept.end(sandbox_id).await;
        self.control
            .live_control_channels
            .write()
            .await
            .remove(&sandbox_id);
        self.vm_attribution.write().await.remove(&vm_id);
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

    /// A create failure after `create_uvm`, with no row written: ask the
    /// helper to stop the UVM, up to [`RECONCILE_SHUTDOWN_ATTEMPTS`] times,
    /// and release the image only if the helper confirmed the stop. Otherwise a
    /// task goes on asking ([`stop_until_confirmed`]), since no row names this
    /// UVM and no `destroy()` can.
    ///
    /// The create's error waits for this. One stop is given up after 120 s
    /// ([`HelperClient::shutdown_uvm`]), so three take about 6 minutes
    /// at most; stops that fail at once add about 3 s. Reconcile's
    /// [`RECONCILE_SHUTDOWN_DEADLINE`] is not used here: it is shorter than one
    /// slow stop.
    async fn stop_after_failed_create(
        &self,
        vm_id: Guid,
        sandbox_id: SandboxId,
        image: Option<HarnessImageHold>,
    ) {
        self.stop_after_failed_create_on(vm_id, sandbox_id, image, wall_clock_retry_backoff)
            .await;
    }

    /// [`Self::stop_after_failed_create`] over the task's retry schedule, so a
    /// test sees a retry in milliseconds.
    async fn stop_after_failed_create_on(
        &self,
        vm_id: Guid,
        sandbox_id: SandboxId,
        mut image: Option<HarnessImageHold>,
        backoff: fn(u32) -> std::time::Duration,
    ) {
        // Off before the first stop, and back only with a confirmed one: proxd can
        // end during these stops, or before the task's first poll, and the UVM may
        // still run on the file then.
        let delete_image = image
            .as_mut()
            .is_some_and(|image| std::mem::take(&mut image.delete_on_release));
        let failures = self
            .shut_down_uvms("windows create", vec![(sandbox_id, vm_id)])
            .await;
        if failures.is_empty() {
            release_after_stop(image, delete_image);
            return;
        }
        tracing::warn!(
            sandbox_id = %sandbox_id,
            vm_id = %vm_id,
            image = image.as_ref().map(|i| tracing::field::display(i.path().display())),
            "the failed create's UVM was not confirmed stopped: proxd goes on asking in the \
             background until the helper confirms it or proxd ends, and its harness image, if \
             it has one, stays locked and granted until then (a relaunch of the recipe is \
             refused as in use)"
        );
        let mut stops = self
            .unconfirmed_stops
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while stops.try_join_next().is_some() {}
        stops.spawn(stop_until_confirmed(
            self.helper.clone(),
            vm_id,
            sandbox_id,
            image,
            delete_image,
            backoff,
        ));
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

    /// Run a one-shot command inside an existing Windows-UVM sandbox —
    /// delegates to `ControlHost::exec_in` (byzantion/7.1), which
    /// owns the exec surface shared by the three platform backends.
    /// There is no HCS/HvSocket call on this path.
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

    /// Destroy a Windows-UVM sandbox. Mirrors the AVF twin's gate -> stop ->
    /// claim -> abort -> clear -> mark -> audit sequence; M12.5b delegates the
    /// poweroff to the privileged helper (`HelperClient::shutdown_uvm`), which
    /// shuts the compute system down and drops its handle (terminating the UVM)
    /// — the daemon holds no HCS handle of its own.
    ///
    /// The row is closed only on the helper's confirmation (future/0088):
    /// `shutdown_uvm` is awaited under the gate with the entry intact and the
    /// supervisor + accept tasks alive; an `Err` claims nothing, aborts nothing
    /// and returns it — the row stays ACTIVE and the retry is the ordinary
    /// call. Both Windows arms now share the degraded arm's posture
    /// (`destroy_degraded_survivor`), which future/0090 asked for.
    ///
    /// A sandbox with a harness image is flushed first, outside the gate, and
    /// its image's lock and ACE go only after the confirmed stop
    /// (`close_uvm`).
    pub async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        if !self.active_vms.read().await.contains_key(&sandbox_id) {
            // R19: unregister the egress policy (idempotent) even when
            // the supervisor already reaped the `active` entry — this
            // backend was the one twin that never unregistered it, so
            // `PolicyRegistry`'s map grew for the daemon's lifetime.
            // It lives here, not ahead of the lookup: an unconfirmed
            // destroy must not strip a live sandbox's policy.
            if let Some(egress) = &self.egress {
                egress.unregister_sandbox_policy(sandbox_id).await;
            }
            return self
                .destroy_degraded_survivor(pass, sandbox_id, reason)
                .await;
        }
        if !self.close_uvm(sandbox_id).await? {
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

    /// future/0155: `create`'s rollback when its `sandbox.created` append
    /// fails, after the row, the active entry, the supervisor and the egress
    /// policy exist (the Firecracker twin's shape, #701). The caller never
    /// learns this id, so a UVM left running here would hold its harness
    /// image until the wall clock. First, before any stop: unregister the
    /// egress policy and forfeit the pending handshake. Then `destroy()`'s
    /// own gated close (flush, shutdown, release only on the helper's
    /// confirmation). A shutdown the helper does not confirm claims nothing:
    /// the row and entry stay ACTIVE until the wall clock closes them, a
    /// destroy, or the next start's reconcile (this tier's supervisor has no
    /// spontaneous-exit arm). Unregistering egress refuses new connections and
    /// ends the open ones, a tunnel within a few seconds
    /// (`EgressProxy::unregister_sandbox_policy`); the UVM's control, egress
    /// and inference accept loops stay up until then.
    /// A confirmed shutdown whose row write then fails leaves the row ACTIVE
    /// with no entry until the next start's reconcile, and the caller reads
    /// the bare audit error (the T7a twins' shape). No terminal event: there is no `sandbox.created` for
    /// it to close. Returns the error `create` returns.
    async fn roll_back_failed_append(
        &self,
        sandbox_id: SandboxId,
        audit_err: impl std::fmt::Display,
    ) -> SandboxError {
        // Released here, ahead of the stop, on purpose: the close releases
        // both again on a confirmed stop, and both are idempotent.
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }
        self.forfeit_pending_handshake(sandbox_id).await;
        let Err(close) = self.close_uvm(sandbox_id).await else {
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
                 stays active for its wall clock"
            ));
        }
        SandboxError::Backend(format!("audit append: {audit_err}"))
    }

    /// Drop a sandbox's pending handshake (a failed create's rollback, before
    /// its stop, and the close's release, after one; ONE list; the #773
    /// shape): the nonce, so no hello from then on completes, and the
    /// credentials, so no `CredentialEnv` is sent. A hello that took the
    /// nonce first keeps its channel. This tier fills only these two of the
    /// control host's pending maps (no egress notice slot: `future/0214`'s
    /// file is undeliverable here, owed/release-readiness/t13/52).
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

    /// The gated close [`Self::destroy`] runs before its audit, shared with
    /// `create`'s audit-append rollback (future/0155, the Firecracker twin's
    /// `close_vm`). `Ok(true)` = the helper confirmed the stop and the row is
    /// closed; `Ok(false)` = no entry (the supervisor or a concurrent destroy
    /// got there first). An `Err` from the helper claims nothing and releases
    /// nothing — the entry, the supervisor and the harness image's lock and
    /// ACE all stay, and the retry is the ordinary call. An `Err` from the row
    /// write after a confirmed stop says so: the row stays ACTIVE with no entry,
    /// and the next start's reconcile closes it (future/0238).
    async fn close_uvm(&self, sandbox_id: SandboxId) -> Result<bool, SandboxError> {
        let Some((gate, harness_image)) = self
            .active_vms
            .read()
            .await
            .get(&sandbox_id)
            .map(|active| (Arc::clone(&active.gate), active.harness_image.is_some()))
        else {
            return Ok(false);
        };
        // R1: flush the harness image before the stop, OUTSIDE the gate, so
        // the bound never holds a concurrent destroy or the supervisor.
        if harness_image {
            self.control.flush_harness_image(sandbox_id).await;
        }
        let _cleanup_guard = gate.cleanup_in_progress.lock().await;
        let vm_id = {
            let active_vms = self.active_vms.read().await;
            let Some(current) = active_vms.get(&sandbox_id) else {
                return Ok(false);
            };
            if !Arc::ptr_eq(&current.gate, &gate) {
                return Ok(false);
            }
            current.vm_id
        };

        // Graceful poweroff — ask the helper to shut down + drop its handle
        // (which terminates the UVM), with the entry intact: the reply IS the
        // observation. An error leaves everything for the retry.
        self.helper.shutdown_uvm(vm_id).await.map_err(|e| {
            tracing::warn!(
                sandbox_id = %sandbox_id,
                %vm_id,
                error = %format!("{e:#}"),
                "close: the shutdown is unconfirmed; the sandbox stays ACTIVE with its \
                 entry intact (a destroy can be retried; a create rollback leaves it to the \
                 wall clock)"
            );
            SandboxError::Backend(format!(
                "shutdown Windows UVM {vm_id} for sandbox {sandbox_id}: {e:#}"
            ))
        })?;

        let mut active = {
            let mut active_vms = self.active_vms.write().await;
            gate.destroy_owns_cleanup.store(true, Ordering::Release);
            active_vms
                .remove(&sandbox_id)
                .expect("active entry was rechecked while holding its cleanup gate")
        };
        // The stop is observed: only now may the image's ACE and lock go.
        drop(active.harness_image.take());

        // Cancel the supervisor and the accept loops. Each loop drops its
        // `HvSocketListener`, whose `Drop` closes the socket and releases the
        // parked blocking `accept`.
        active.supervisor.abort();
        // The policy goes first: a connection that a loop accepted lives on in
        // a task of its own, and the wait for the loops can take its bound.
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }
        active.accept.end(sandbox_id).await;

        self.vm_attribution.write().await.remove(&active.vm_id);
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
        Ok(true)
    }

    /// Destroy a survivor retained by degraded startup reconcile. A restarted
    /// daemon has no process-local [`ActiveUvm`], so the normal destroy arm
    /// cannot reach it. The retained GUID is the only safe HCS identity; a
    /// missing/malformed handle is treated like the successful reconcile path
    /// and terminates metadata without guessing at a compute system.
    async fn destroy_degraded_survivor(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        let survivor = match self
            .degraded_survivors
            .read()
            .await
            .get(&sandbox_id)
            .cloned()
        {
            Some(survivor) => survivor,
            None => return Ok(()),
        };
        let _cleanup_guard = survivor.cleanup_in_progress.lock().await;

        // A concurrent destroy may have completed while this caller waited.
        let is_current = self
            .degraded_survivors
            .read()
            .await
            .get(&sandbox_id)
            .is_some_and(|current| Arc::ptr_eq(current, &survivor));
        if !is_current {
            return Ok(());
        }

        let Some(record) = self.store.get_sandbox(sandbox_id).await? else {
            self.remove_degraded_survivor(sandbox_id, &survivor).await;
            return Ok(());
        };
        if record.sandbox.terminated_at.is_some() {
            self.remove_degraded_survivor(sandbox_id, &survivor).await;
            return Ok(());
        }

        if let Some(vm_id) = survivor.vm_id {
            self.helper.shutdown_uvm(vm_id).await.map_err(|e| {
                SandboxError::Backend(format!(
                    "shutdown degraded Windows UVM {vm_id} for sandbox {sandbox_id}: {e:#}"
                ))
            })?;
        }

        let when = OffsetDateTime::now_utc();
        self.store
            .mark_sandbox_terminated(sandbox_id, when, TerminationReason::Killed { signal: 9 })
            .await
            .map_err(|error| {
                // Not `row_write_failed`: the survivor stays in the map, and the
                // helper takes a stop of a UVM it no longer has as done, so the
                // next destroy does close this row (future/0238).
                let stopped = survivor.vm_id.is_some();
                tracing::error!(
                    sandbox_id = %sandbox_id,
                    stopped,
                    %error,
                    "a survivor's terminal row write failed; the row stays ACTIVE until another \
                     destroy or the next daemon start closes it"
                );
                SandboxError::Backend(if stopped {
                    format!(
                        "sandbox {sandbox_id} is stopped but its terminal row could not be \
                         written ({error}); destroy it again to close the row"
                    )
                } else {
                    format!(
                        "the record of sandbox {sandbox_id} names no VM, so none was stopped; its \
                         terminal row could not be written ({error}); destroy it again to close \
                         the row"
                    )
                })
            })?;

        // Remove after the terminal store write, before the fallible audit
        // append, matching the normal destroy arm's idempotence: a retry must
        // not append a second terminal event after an audit error.
        self.remove_degraded_survivor(sandbox_id, &survivor).await;

        let payload =
            super::destroyed_payload(sandbox_id, &reason, &pass.capability_id().to_string());
        let event =
            proxenos_audit::build_event(payload, Some(record.sandbox.owner_user), None, None, None);
        self.audit
            .append(event)
            .await
            .map_err(|e| SandboxError::Backend(format!("audit append: {e}")))?;

        Ok(())
    }

    async fn remove_degraded_survivor(
        &self,
        sandbox_id: SandboxId,
        expected: &Arc<DegradedSurvivor>,
    ) {
        let mut survivors = self.degraded_survivors.write().await;
        if survivors
            .get(&sandbox_id)
            .is_some_and(|current| Arc::ptr_eq(current, expected))
        {
            survivors.remove(&sandbox_id);
        }
    }

    /// Reconcile Windows-UVM sandboxes at daemon startup: ask the helper to shut
    /// every survivor down, THEN orphan the rows (`Orphaned` /
    /// `"daemon_restart"`).
    ///
    /// R15: the shutdown pass is not optional, and the premise that used to
    /// justify omitting it — "HCS compute systems do not survive daemon-process
    /// exit" — has been FALSE since M12.5b. The daemon no longer holds the
    /// `ComputeSystem` handle; the AutoStart LocalSystem `proxenos-hcs-helper`
    /// service does, across connections, with no daemon-disconnect hook and no
    /// heartbeat. A proxd restart therefore left every UVM running while
    /// reconcile wrote `Orphaned` rows about them, and nothing on the machine
    /// could ever shut them down again.
    ///
    /// Shape follows the Firecracker sibling (the other backend whose children
    /// outlive the daemon): kill pass first, shared orphan body second. Identity
    /// comes from the `uvm_<guid>` `backend_handle` `create` persists;
    /// a helper that also restarted stops the UVM by its id if Windows still lists
    /// it with our owner, and says "gone" only when Windows does not know it (owed
    /// release-readiness/t6/08). The orphan body runs only if EVERY addressable
    /// shutdown succeeds — a row is never orphaned while its UVM may still be live.
    ///
    /// **Degraded start.** The helper is an AutoStart service and proxd starts at
    /// login, so "the helper is not reachable yet" is an ordinary startup race,
    /// not a broken machine. The pass therefore retries
    /// (`RECONCILE_SHUTDOWN_ATTEMPTS` attempts, `RECONCILE_SHUTDOWN_BACKOFF`
    /// doubling between them, the whole pass bounded by
    /// `RECONCILE_SHUTDOWN_DEADLINE` so an unresponsive helper cannot hang
    /// startup — a stop's own deadline is longer than the pass), and if
    /// shutdowns still fail it leaves EVERY row active, logs one loud WARN
    /// naming the affected sandbox ids, and returns Ok so **the daemon starts**.
    /// Refusing to start would strand the operator with no control plane at
    /// all. It also retains every row in `Self::degraded_survivors`, so a
    /// later operator `destroy()` can retry an addressable UVM without relying
    /// on an `ActiveUvm` from the prior daemon process — the degraded
    /// registry is what makes that running control plane a real cleanup path.
    pub async fn reconcile_at_startup(&self) -> Result<ReconcileReport, SandboxError> {
        let active = self.store.list_active_native_windows().await?;
        let targets = uvm_shutdown_targets(&active);
        let shutdown_failures = match tokio::time::timeout(
            RECONCILE_SHUTDOWN_DEADLINE,
            self.shut_down_uvms("windows reconcile", targets.clone()),
        )
        .await
        {
            Ok(failures) => failures,
            Err(_) => vec![format!(
                "the shutdown pass did not finish within {}s",
                RECONCILE_SHUTDOWN_DEADLINE.as_secs()
            )],
        };
        if !shutdown_failures.is_empty() {
            self.remember_degraded_survivors(&active, &targets).await;
            tracing::warn!(
                sandbox_ids = %active
                    .iter()
                    .map(|record| record.sandbox.id.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
                failures = %shutdown_failures.join("; "),
                "windows reconcile DEGRADED START: could not shut down every surviving \
                 UVM. Their rows stay ACTIVE (never orphaned while possibly live) and \
                 the daemon is starting anyway. Restart proxd once the \
                 proxenos-hcs-helper service is reachable, or issue destroy for the \
                 affected sandboxes once the helper recovers."
            );
            return Ok(ReconcileReport {
                probed: active.len(),
                orphaned_terminated: 0,
            });
        }
        let report = orphan_active_rows(&self.store, &self.audit, active).await;
        self.degraded_survivors.write().await.clear();
        // H3: only now, with every survivor confirmed down and reconcile not
        // degraded, may stale per-VM ACEs go (a degraded start returned above:
        // a survivor may still be writing its image).
        self.sweep_harness_image_aces().await;
        Ok(report)
    }

    /// The reconcile sweep (H3 + F-6): remove every per-VM worker-account ACE
    /// (`S-1-5-83-1-*`) a previous daemon left on a harness image — a killed
    /// proxd, or a release that failed. It touches only the exact
    /// `<collection>\<uuid>\harness_image.vhdx` paths (no recursion, never
    /// inside a recipe's `harness\`, never through a reparse point), and only
    /// an image whose lock THIS proxd can take: a held one belongs to another
    /// proxd's live VM (or one mid-create) and is left alone.
    async fn sweep_harness_image_aces(&self) {
        let Some((collection, image_file)) = self.harness_images.clone() else {
            return;
        };
        match tokio::task::spawn_blocking(move || sweep_image_aces(&collection, image_file)).await {
            Ok((images, aces)) if aces > 0 => tracing::info!(
                images,
                aces,
                "windows reconcile: removed stale per-VM ACEs from harness images"
            ),
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(error = %e, "windows reconcile: the harness-image ACE sweep panicked")
            }
        }
    }

    /// Retain every active row when the all-or-nothing shutdown pass fails.
    /// Parseable rows carry their helper address; handleless/malformed rows are
    /// still registered so `destroy()` can finish their metadata cleanup.
    async fn remember_degraded_survivors(
        &self,
        active: &[SandboxRecord],
        targets: &[(SandboxId, Guid)],
    ) {
        let target_ids: HashMap<_, _> = targets.iter().copied().collect();
        let active_ids: std::collections::HashSet<_> =
            active.iter().map(|record| record.sandbox.id).collect();
        let mut survivors = self.degraded_survivors.write().await;
        survivors.retain(|sandbox_id, _| active_ids.contains(sandbox_id));
        for record in active {
            survivors.entry(record.sandbox.id).or_insert_with(|| {
                Arc::new(DegradedSurvivor {
                    vm_id: target_ids.get(&record.sandbox.id).copied(),
                    cleanup_in_progress: Mutex::new(()),
                })
            });
        }
    }

    /// Ask the helper to shut down each target UVM, retrying the whole pass
    /// over only the still-failing targets. Returns one description per target
    /// that never succeeded (empty ⇒ every target is down). `during` opens the
    /// log lines: startup reconcile, or a failed create.
    async fn shut_down_uvms(
        &self,
        during: &str,
        mut targets: Vec<(SandboxId, Guid)>,
    ) -> Vec<String> {
        let mut backoff = RECONCILE_SHUTDOWN_BACKOFF;
        let mut failures = Vec::new();
        for attempt in 1..=RECONCILE_SHUTDOWN_ATTEMPTS {
            failures.clear();
            let mut still_failing = Vec::new();
            for (sandbox_id, vm_id) in targets {
                tracing::info!(
                    sandbox_id = %sandbox_id,
                    vm_id = %vm_id,
                    attempt,
                    "{during}: asking the helper to shut down a UVM"
                );
                if let Err(e) = self.helper.shutdown_uvm(vm_id).await {
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        vm_id = %vm_id,
                        attempt,
                        error = format!("{e:#}"),
                        "{during}: helper shutdown failed"
                    );
                    failures.push(format!("{sandbox_id} ({vm_id}): {e:#}"));
                    still_failing.push((sandbox_id, vm_id));
                }
            }
            targets = still_failing;
            if targets.is_empty() {
                break;
            }
            if attempt < RECONCILE_SHUTDOWN_ATTEMPTS {
                tokio::time::sleep(backoff).await;
                backoff *= 2;
            }
        }
        failures
    }
}

/// How many times startup reconcile asks the helper to shut a surviving UVM
/// down before starting degraded. The helper is an AutoStart service and proxd
/// starts at login, so the first attempt can lose a benign race. A failed
/// create's stop takes the same number, which is not measured for it.
const RECONCILE_SHUTDOWN_ATTEMPTS: u32 = 3;

/// Pause after a failed reconcile shutdown pass, doubled each attempt.
const RECONCILE_SHUTDOWN_BACKOFF: std::time::Duration = std::time::Duration::from_secs(1);

/// Wall-clock ceiling on the entire reconcile shutdown pass. A single stop may take
/// `HelperClient::shutdown_uvm`'s own 120 s, so a helper that accepts and then never
/// answers would otherwise hold daemon startup for that long per UVM and attempt.
const RECONCILE_SHUTDOWN_DEADLINE: std::time::Duration = std::time::Duration::from_secs(20);

/// The `(sandbox_id, vm_id)` pairs `reconcile_at_startup` asks the helper to shut
/// down: every surviving row whose `backend_handle` parses as `uvm_<guid>`
/// (the format `create` persists).
///
/// A row with a missing or unparseable handle names no UVM this daemon can
/// address, so it receives no shutdown request rather than a guessed one. It is
/// orphaned only after every addressable shutdown succeeds; on degraded start
/// the all-or-nothing policy retains it with the rest. Pure, so the selection is
/// testable without a pipe (R15).
fn uvm_shutdown_targets(active: &[SandboxRecord]) -> Vec<(SandboxId, Guid)> {
    active
        .iter()
        .filter_map(|record| {
            let handle = record.backend_handle.as_deref()?;
            let rest = handle.strip_prefix("uvm_").or_else(|| {
                tracing::warn!(
                    sandbox_id = %record.sandbox.id,
                    backend_handle = %handle,
                    "windows reconcile: backend_handle is not a `uvm_<guid>`; no safe \
                     shutdown request can be made"
                );
                None
            })?;
            match Guid::from_str(rest) {
                Ok(vm_id) => Some((record.sandbox.id, vm_id)),
                Err(_) => {
                    tracing::warn!(
                        sandbox_id = %record.sandbox.id,
                        backend_handle = %handle,
                        "windows reconcile: backend_handle carries an unparseable GUID; \
                         no safe shutdown request can be made"
                    );
                    None
                }
            }
        })
        .collect()
}

/// `FILE_ATTRIBUTE_REPARSE_POINT` (winnt.h): a junction, a symbolic link or
/// any other reparse point, none of which the sweep descends through.
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// The sweep's body: blocking file and ACL work. Returns (images swept, ACEs
/// removed). Every failure is per image and logged; nothing here can stop
/// the daemon from starting.
fn sweep_image_aces(collection: &Path, image_file: &str) -> (usize, usize) {
    use std::os::windows::fs::MetadataExt;
    let entries = match std::fs::read_dir(collection) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (0, 0),
        Err(e) => {
            tracing::warn!(
                collection = %collection.display(),
                error = %e,
                "windows reconcile: cannot list the harness collection; no ACE sweep"
            );
            return (0, 0);
        }
    };
    // `DirEntry::metadata` does not traverse a reparse point on Windows.
    let children = entries.filter_map(Result::ok).map(|entry| {
        let plain_dir = entry
            .metadata()
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0);
        (entry.file_name(), plain_dir)
    });
    let (mut images, mut aces) = (0, 0);
    for path in proxenos_hcs::image_sweep_candidates(collection, image_file, children) {
        match proxenos_hcs::ImageLock::acquire(&path) {
            Ok(lock) => match lock.strip_vm_aces() {
                Ok(n) => {
                    images += 1;
                    aces += n;
                }
                Err(e) => tracing::warn!(
                    image = %path.display(),
                    error = %e,
                    "windows reconcile: could not remove stale per-VM ACEs"
                ),
            },
            Err(e) if e.is_not_found() => {}
            Err(proxenos_hcs::ImageError::InUse) => tracing::info!(
                image = %path.display(),
                "windows reconcile: harness image held by another proxd; its ACEs are left"
            ),
            Err(e) => tracing::warn!(
                image = %path.display(),
                error = %e,
                "windows reconcile: harness image skipped by the ACE sweep"
            ),
        }
    }
    (images, aces)
}

impl super::NativeSandboxBackend for NativeWindowsVmBackend {
    fn name(&self) -> &'static str {
        "native_windows_vm"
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
impl SandboxSupervisor for NativeWindowsVmBackend {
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

/// The HCS peer hook: the hypervisor-stamped `VmId` GUID → the
/// backend-local `vm_attribution` map, populated by `create()`
/// (the 128-bit GUID cannot ride the frozen u32 vsock attribution
/// surface — see the module doc).
#[async_trait]
impl PeerAttribution for NativeWindowsVmBackend {
    fn peer_kind(&self) -> &'static str {
        "vm_id"
    }

    async fn attribute(&self, peer: &PeerInfo) -> Option<SandboxId> {
        match peer.vm_id {
            Some(g) => self.vm_attribution.read().await.get(&g).copied(),
            None => None,
        }
    }
}

/// Pause after an exhaustion-class `accept` fault (`WSAEMFILE`/`WSAENOBUFS`)
/// so the per-UVM loops do not re-poll the same error at arrival rate — the
/// value the Unix loops use in `proxenos_ipc` (future/0089).
const HVSOCKET_ACCEPT_BACKOFF: std::time::Duration = std::time::Duration::from_millis(100);

/// Per-UVM control-service HvSocket accept loop: the shared
/// [`serve_control_connections`] over this UVM's listener. Aborting it
/// (`AcceptTasks`) drops the listener, whose `Drop` closes the socket and
/// releases the parked `accept`, and the connection being served.
///
/// The connection being served also waits here for the UVM's `shares`, and for the
/// guest to mount them ([`handshake_once_shared`]); a later one waits its turn
/// meanwhile.
async fn run_hvsocket_control_loop(
    service: impl ControlListener,
    backend: Arc<NativeWindowsVmBackend>,
    sandbox_id: SandboxId,
    shares: tokio::sync::watch::Receiver<Shares>,
) {
    let nonces = backend.control.pending_nonces.clone();
    serve_control_connections(service, nonces, sandbox_id, |conn| {
        handshake_once_shared(&backend, sandbox_id, conn, shares.clone())
    })
    .await;
}

/// The control service's listener, bound to a fixed `(vm_id,
/// control_service_guid)`: every accepted connection is structurally from this
/// sandbox's UVM, and the handshake independently re-verifies the
/// hypervisor-stamped `VmId`, which rides into `PeerInfo.vm_id`, against
/// `vm_attribution`.
struct ControlService {
    listener: HvSocketListener,
    sandbox_id: SandboxId,
}

impl ControlListener for ControlService {
    /// A per-connection accept fault is retried, exhaustion backs off, and only
    /// a FATAL fault ends the loop (`proxenos_hcs::classify_accept_error`,
    /// future/0089), at WARN.
    async fn accept(&mut self) -> Option<Result<Connection, SandboxError>> {
        loop {
            let e = match self.listener.accept().await {
                Ok(owned) => {
                    let (sock, peer_vm_id) = owned.into_parts();
                    let conn = Connection::from_owned_hvsocket(sock, peer_vm_id);
                    return Some(
                        conn.map_err(|e| SandboxError::Backend(format!("wrap hvsocket: {e}"))),
                    );
                }
                Err(e) => e,
            };
            match proxenos_hcs::classify_accept_error(&e) {
                proxenos_hcs::AcceptFault::RetryNow => {}
                proxenos_hcs::AcceptFault::Backoff => {
                    tracing::warn!(
                        sandbox_id = %self.sandbox_id,
                        error = %e,
                        backoff_ms = HVSOCKET_ACCEPT_BACKOFF.as_millis() as u64,
                        "windows per-UVM control accept failed on resource exhaustion; backing off"
                    );
                    tokio::time::sleep(HVSOCKET_ACCEPT_BACKOFF).await;
                }
                proxenos_hcs::AcceptFault::Fatal => {
                    tracing::warn!(
                        sandbox_id = %self.sandbox_id,
                        error = %e,
                        "windows per-UVM control accept loop closed on a fatal accept fault"
                    );
                    return None;
                }
            }
        }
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
            Err(e) => match proxenos_hcs::classify_accept_error(&e) {
                proxenos_hcs::AcceptFault::RetryNow => continue,
                proxenos_hcs::AcceptFault::Backoff => {
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        error = %e,
                        backoff_ms = HVSOCKET_ACCEPT_BACKOFF.as_millis() as u64,
                        "windows per-UVM egress accept failed on resource exhaustion; backing off"
                    );
                    tokio::time::sleep(HVSOCKET_ACCEPT_BACKOFF).await;
                    continue;
                }
                proxenos_hcs::AcceptFault::Fatal => {
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        error = %e,
                        "windows per-UVM egress accept loop closed on a fatal accept fault"
                    );
                    break;
                }
            },
        };
        let Some(permit) = egress.try_acquire_connection() else {
            drop(owned);
            continue;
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
            egress
                .serve_vsock_connection(sandbox_id, stream, permit)
                .await;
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
            Err(e) => match proxenos_hcs::classify_accept_error(&e) {
                proxenos_hcs::AcceptFault::RetryNow => continue,
                proxenos_hcs::AcceptFault::Backoff => {
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        error = %e,
                        backoff_ms = HVSOCKET_ACCEPT_BACKOFF.as_millis() as u64,
                        "windows per-UVM inference accept failed on resource exhaustion; backing off"
                    );
                    tokio::time::sleep(HVSOCKET_ACCEPT_BACKOFF).await;
                    continue;
                }
                proxenos_hcs::AcceptFault::Fatal => {
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        error = %e,
                        "windows per-UVM inference accept loop closed on a fatal accept fault"
                    );
                    break;
                }
            },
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
        let Some(file) = file else {
            tracing::debug!(
                sandbox_id = %sandbox_id,
                "com0: pipe server never appeared; no boot-console capture"
            );
            return;
        };
        tracing::info!(sandbox_id = %sandbox_id, "com0: serial console attached");
        log_com0(file, sandbox_id);
        tracing::debug!(sandbox_id = %sandbox_id, "com0: serial console detached");
    });
}

/// Log the guest's COM0 output line by line until the pipe closes, an unfinished
/// last line included.
fn log_com0(file: std::fs::File, sandbox_id: SandboxId) {
    super::console::read_console(file, |line| {
        tracing::info!(
            target: "proxenos::guest_console",
            sandbox_id = %sandbox_id,
            "{line}"
        );
    });
}

/// The handshake on `conn`, answered only once the UVM's shares are there: the guest
/// mounts them on the answer, and takes commands only then. If they never come, the
/// connection closes unanswered.
async fn handshake_once_shared(
    backend: &Arc<NativeWindowsVmBackend>,
    sandbox_id: SandboxId,
    mut conn: Connection,
    mut shares: tokio::sync::watch::Receiver<Shares>,
) -> Result<(), SandboxError> {
    let hello = read_bound_control_hello(&mut conn, sandbox_id, "this listener's UVM").await?;
    let shares = *shares
        .wait_for(|shares| *shares != Shares::Coming)
        .await
        .map_err(|_| {
            SandboxError::Backend("the UVM did not start with its shared folders".into())
        })?;
    let after_ready = shares == Shares::Added;
    backend
        .control
        .accept_control_handshake_of(&**backend, conn, hello, after_ready)
        .await
}

/// The shared folders of a UVM that starts.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shares {
    /// It has none.
    None,
    /// The helper has not said yet that it added them.
    Coming,
    Added,
}

/// Holds a guest's hello back while the helper starts its UVM and adds the shares (owed
/// release-readiness/t6/03). The control loop serves one connection at a time, and that
/// one waits on it. It goes with the start: opened when the shares are there, and dropped
/// when they are not or the create itself is dropped, which ends the wait.
struct SharesGate(tokio::sync::watch::Sender<Shares>);

impl SharesGate {
    /// The gate and what waits on it. Without shares it is open from the beginning.
    fn new(shares: Shares) -> (Self, tokio::sync::watch::Receiver<Shares>) {
        let (gate, shares) = tokio::sync::watch::channel(shares);
        (Self(gate), shares)
    }

    /// The UVM runs, with every share it was to get.
    fn open(&self) {
        self.0.send_modify(|shares| {
            if *shares == Shares::Coming {
                *shares = Shares::Added;
            }
        });
    }
}

/// Ask the helper to start the UVM with its shares, and let the guest go on only when
/// all are there. After an error every waiting connection is let go, before the caller
/// turns to stopping the UVM, which can take minutes.
async fn start_with_shares(
    helper: &HelperClient,
    vm_id: Guid,
    shares: Vec<proxenos_proto::hcs_helper::SharedFolder>,
    gate: SharesGate,
) -> Result<(), String> {
    // `{e:#}`: the reason is the chain's inner context, as at the create.
    let started = helper.start_uvm(vm_id, shares).await;
    started.map_err(|e| format!("{e:#}"))?;
    gate.open();
    Ok(())
}

/// The path that the file at `path` has on the disk, with every link followed. The
/// helper refuses a VM that boots from a file by any other path (owed
/// release-readiness/t6/03), and a user's profile can lie behind a junction.
fn own_path(path: &Path) -> Result<String, SandboxError> {
    let own = std::fs::canonicalize(path).map_err(|e| {
        SandboxError::Backend(format!("find the guest image's {}: {e}", path.display()))
    })?;
    proxenos_ipc::without_verbatim_drive_prefix(&own)
        .into_os_string()
        .into_string()
        .map_err(|own| SandboxError::Backend(format!("{own:?} is not valid Unicode")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{ResourceLimits, WasiFeatures};
    use proxenos_audit::{AuditQuery, SqliteAuditLog};
    use proxenos_capabilities::{
        CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant, CheckContext,
    };
    use proxenos_credentials::BrokerImpl;
    use proxenos_credentials::backend::MemoryBackend;
    use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
    use proxenos_proto::ipc::{ServerFrame, server_frame};
    use proxenos_store::Store;
    use proxenos_types::CapabilityId;
    use std::os::windows::io::OwnedSocket;
    use std::time::Duration;
    use tempfile::TempDir;
    use time::format_description::well_known::Rfc3339;

    /// owed/release-readiness/t9/172 and t9/174: a guest's start line reaches proxd's
    /// log without the nonce and the env values, also when the console ends in the
    /// middle of it, and neither a bad byte nor a long line ends the reading.
    #[test]
    fn com0_is_logged_without_the_start_values() {
        use super::super::cmdline::console_rig::{self, Log, START_LINE};
        let dir = TempDir::new().unwrap();
        let com0 = dir.path().join("com0");
        let console = [console_rig::console(), START_LINE.into()].concat();
        std::fs::write(&com0, console).unwrap();
        let (log, _guard) = Log::of_this_thread();
        log_com0(
            std::fs::File::open(&com0).unwrap(),
            SandboxId(uuid::Uuid::new_v4()),
        );
        log.assert_holds(2, 1);
    }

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
        /// The egress proxy the backend was wired with, when any — the
        /// handle a test needs to observe policy registration (R19).
        egress: Option<Arc<EgressProxy>>,
    }

    /// [`test_env`] wired to a caller-supplied helper client, for the
    /// reconcile test that needs a RECORDING helper on a private pipe
    /// rather than the unreachable placeholder (R15).
    async fn test_env_with_helper(tmp: &TempDir, helper: HelperClient) -> TestEnv {
        test_env_inner(tmp, Some(helper), false).await
    }

    /// [`test_env`] wired to a real [`EgressProxy`], for the destroy test
    /// that observes policy unregistration (R19).
    async fn test_env_with_egress(tmp: &TempDir) -> TestEnv {
        test_env_inner(tmp, None, true).await
    }

    async fn test_env(tmp: &TempDir) -> TestEnv {
        test_env_inner(tmp, None, false).await
    }

    async fn test_env_inner(
        tmp: &TempDir,
        helper: Option<HelperClient>,
        with_egress: bool,
    ) -> TestEnv {
        // Not yet there, so `Store::open` creates it in custody wherever the
        // TempDir sits, as in the live tests (owed release-readiness/t9/79).
        let state_dir = tmp.path().join("state");
        let store = Store::open(&state_dir).await.unwrap();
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
        let sandbox_store = Arc::new(SandboxStore::new(pool.clone()));
        let attribution = Arc::new(Attribution::new());
        let egress = with_egress.then(|| {
            Arc::new(EgressProxy::new(
                capabilities.clone(),
                audit.clone(),
                sandbox_store.clone(),
            ))
        });
        let backend = Arc::new(NativeWindowsVmBackend::new(NativeWindowsVmBackendDeps {
            state_dir,
            store: sandbox_store.clone(),
            audit: audit.clone(),
            attribution: attribution.clone(),
            broker,
            guest_kernel: tmp.path().join("bzImage"),
            // The synthetic handshake tests drive a loopback `Connection` and never
            // boot a UVM, so the rootdisk path is arbitrary here (never opened).
            guest_rootdisk: Some(tmp.path().join("rootdisk.vhdx")),
            // The synthetic handshake tests use a TCP-loopback `Connection`, never a
            // real HvSocket bind, so the production default suffices (no `BA`).
            control_service_principals:
                NativeWindowsVmBackendDeps::DEFAULT_CONTROL_SERVICE_PRINCIPALS.to_vec(),
            egress: egress.clone(),
            inference: None,
            // Unused by the synthetic handshake tests (they drive a loopback
            // `Connection` directly, never create/start/shutdown a UVM); a
            // placeholder pipe the test never connects to.
            helper: helper
                .unwrap_or_else(|| HelperClient::new(r"\\.\pipe\proxenos-hcs-helper-unit-test")),
            harness_images: None,
        }));
        TestEnv {
            pool,
            capabilities,
            backend,
            egress,
        }
    }

    /// byzantion/9.7: a create requesting more than `MAX_PLAN9_SHARES` host `Bind`
    /// shares is a typed refusal, fired while translating cmdline tokens — before
    /// ANY stateful work: no helper call, no HvSocket bind, no row. (Writable Binds
    /// within the cap are realized as Plan9 shares now; that positive path is covered
    /// hermetically by the `codec::translate_windows_mounts` tests + live at
    /// 9.8/9.10.) Mirrors the Firecracker twin's share-cap refusal.
    #[tokio::test]
    async fn create_refuses_more_than_max_shares_before_any_hcs_call() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(&tmp).await;

        let audit: Arc<dyn AuditLog> =
            Arc::new(SqliteAuditLog::open(env.pool.clone()).await.unwrap());
        let identity: Arc<dyn IdentityStore> =
            Arc::new(SqliteIdentityStore::new(env.pool.clone(), audit));
        let user = identity
            .get_or_create_local_user(OsUserInfo {
                uid_or_sid: "S-1-5-21-unit-test".into(),
                username: "hcs-unit".into(),
                display_name: "U".into(),
            })
            .await
            .unwrap();
        let session = identity
            .open_session(
                &user,
                ClientInfo {
                    name: "hcs-unit".into(),
                    version: "0".into(),
                    host: "mjolnir".into(),
                },
            )
            .await
            .unwrap();
        let cap = env
            .capabilities
            .issue(
                CapabilityGrant::sandbox_lifecycle_all(),
                CapabilityBinding::Session(session.id),
                user.id,
                session.id,
                Some(OffsetDateTime::now_utc() + time::Duration::hours(1)),
                "test.hcs_share_cap".into(),
            )
            .await
            .unwrap();
        let pass = env
            .capabilities
            .check(
                cap.id,
                &CapabilityGrant::sandbox_lifecycle_all(),
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session.id),
                    calling_sandbox: None,
                    operation_summary: "test.hcs_share_cap".into(),
                },
            )
            .await
            .unwrap();

        let spec = SandboxSpec {
            kind_requested: SandboxKindRequest::NativeVm,
            limits: ResourceLimits {
                memory_bytes: 128 * 1024 * 1024,
                cpu_millicores: 1000,
                pids_max: Some(64),
                wall_time: Duration::from_secs(60),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            // One more than the cap -> the typed refusal, before any HCS call.
            mounts: (0..=crate::codec::MAX_PLAN9_SHARES)
                .map(|n| Mount::Bind {
                    host: PathBuf::from(format!(r"C:\Users\op\project{n}")),
                    guest: PathBuf::from(format!("/workspace{n}")),
                    readonly: false,
                })
                .collect(),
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
            label: "hcs-share-cap".into(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
            name_hint: "hcs".into(),
        };

        let err = env
            .backend
            .create(
                pass,
                spec,
                user.id,
                None,
                session.id,
                crate::EgressCapabilities::default(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(&err, SandboxError::FeatureUnsupported(m) if m.contains("at most")),
            "expected a max-shares refusal, got {err:?}"
        );
        assert!(
            SandboxStore::new(env.pool.clone())
                .list_active_native_windows()
                .await
                .unwrap()
                .is_empty(),
            "an over-cap create must leave no row"
        );
    }

    /// rr-hib-13 (1): a create that fails before its UVM starts deletes the
    /// harness image it created (a later launch would adopt the unwritten
    /// file and fail its fsck, D7), and never one it adopted. The failure
    /// here is the translator's second-image refusal, after the hold opened
    /// the first. A started UVM's image stays too. The image of a stop that
    /// nobody confirmed has its own tests, from
    /// `a_failed_creates_unconfirmed_stop_ends_with_proxd` on.
    #[tokio::test]
    async fn a_create_that_fails_before_start_deletes_only_the_image_it_created() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(&tmp).await;
        let (user, session) = seed_user_session(&env.pool).await;
        let grant = CapabilityGrant::sandbox_lifecycle_all();
        let cap_id = env
            .capabilities
            .issue(
                grant.clone(),
                CapabilityBinding::Session(session),
                user,
                session,
                Some(OffsetDateTime::now_utc() + time::Duration::hours(1)),
                "test.hcs_image_reset".into(),
            )
            .await
            .unwrap()
            .id;
        let image = tmp.path().join("harness_image.vhdx");
        let create = |image: PathBuf| {
            let env = &env;
            let grant = grant.clone();
            async move {
                let pass = env
                    .capabilities
                    .check(
                        cap_id,
                        &grant,
                        CheckContext {
                            calling_task: None,
                            calling_session: Some(session),
                            calling_sandbox: None,
                            operation_summary: "test.hcs_image_reset".into(),
                        },
                    )
                    .await
                    .unwrap();
                let spec = SandboxSpec {
                    kind_requested: SandboxKindRequest::NativeVm,
                    limits: ResourceLimits {
                        memory_bytes: 128 * 1024 * 1024,
                        cpu_millicores: 1000,
                        pids_max: Some(64),
                        wall_time: Duration::from_secs(60),
                        wasm_fuel: None,
                        wasm_epoch_deadline_ms: None,
                    },
                    mounts: vec![
                        Mount::HarnessImage {
                            image: image.clone(),
                            guest: PathBuf::from("/harness"),
                        },
                        Mount::HarnessImage {
                            image: image.with_file_name("second.vhdx"),
                            guest: PathBuf::from("/harness2"),
                        },
                    ],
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
                    label: "hcs-image-reset".into(),
                    recipe_id: String::new(),
                    recipe_content_hash: String::new(),
                    name_hint: "hcs".into(),
                };
                env.backend
                    .create(
                        pass,
                        spec,
                        user,
                        None,
                        session,
                        crate::EgressCapabilities::default(),
                    )
                    .await
                    .unwrap_err()
            }
        };

        let err = create(image.clone()).await;
        assert!(
            matches!(&err, SandboxError::InvalidSpec(m) if m.contains("exactly one harness image")),
            "{err:?}"
        );
        assert!(
            !image.exists(),
            "the image this failed launch created is deleted"
        );

        let owner_sid = proxenos_hcs::current_user_sid().unwrap();
        proxenos_hcs::create_virtual_disk(&image, HARNESS_IMAGE_BYTES, &owner_sid).unwrap();
        create(image.clone()).await;
        assert!(image.exists(), "an adopted image is never deleted");
        std::fs::remove_file(&image).unwrap();

        let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        let (mut started, _) = HarnessImageHold::open(&image, &owner_sid, vm_id).unwrap();
        started.started();
        drop(started);
        assert!(image.exists(), "a started UVM's image is never deleted");
    }

    /// owed/release-readiness/t11/18: the entry of a create that failed names who
    /// asked. Nobody serves the helper's pipe, so the create ends before any UVM.
    #[tokio::test]
    async fn a_failed_creates_entry_names_who_asked() {
        use prost::Message;

        let tmp = TempDir::new().unwrap();
        // The create looks up both paths; nothing reads the files.
        std::fs::write(tmp.path().join("bzImage"), b"").unwrap();
        std::fs::write(tmp.path().join("rootdisk.vhdx"), b"").unwrap();
        let helper = HelperClient::new(scripted_helper_pipe("nobody-serves"));
        let env = test_env_with_helper(&tmp, helper).await;
        let (user, session) = seed_user_session(&env.pool).await;
        let task = TaskId(Uuid::new_v4());
        let grant = CapabilityGrant::sandbox_lifecycle_all();
        let cap = env
            .capabilities
            .issue(
                grant.clone(),
                CapabilityBinding::Session(session),
                user,
                session,
                Some(OffsetDateTime::now_utc() + time::Duration::hours(1)),
                "test.hcs_failed_create".into(),
            )
            .await
            .unwrap();
        let pass = env
            .capabilities
            .check(
                cap.id,
                &grant,
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session),
                    calling_sandbox: None,
                    operation_summary: "test.hcs_failed_create".into(),
                },
            )
            .await
            .unwrap();
        let spec = SandboxSpec {
            kind_requested: SandboxKindRequest::NativeVm,
            limits: ResourceLimits {
                memory_bytes: 128 * 1024 * 1024,
                cpu_millicores: 1000,
                pids_max: Some(64),
                wall_time: Duration::from_secs(60),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mounts: vec![],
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
            label: "hcs-failed-create".into(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
            name_hint: "hcs".into(),
        };
        let create = env.backend.create(
            pass,
            spec,
            user,
            Some(task),
            session,
            crate::EgressCapabilities::default(),
        );
        let err = tokio::time::timeout(Duration::from_secs(20), create)
            .await
            .expect("a pipe that nobody serves ends the create")
            .unwrap_err();
        assert!(
            matches!(&err, SandboxError::Backend(m) if m.starts_with("helper create: ")),
            "{err:?}"
        );
        let failed = env
            .backend
            .audit
            .query(AuditQuery {
                event_kind: Some("sandbox.create_failed".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(failed.len(), 1);
        let payload = SandboxCreateFailedPayload::decode(failed[0].payload.as_slice()).unwrap();
        assert_eq!(payload.reason, "hcs_create");
        assert_eq!(
            (
                failed[0].actor_user,
                failed[0].actor_session,
                failed[0].actor_task
            ),
            (Some(user), Some(session), Some(task))
        );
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
            .control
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
        let env = test_env(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());

        env.backend
            .control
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
            .control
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

    /// What a guest says first.
    fn control_hello(sandbox_id: SandboxId, nonce: [u8; 32]) -> proxenos_proto::ipc::ClientFrame {
        use proxenos_proto::ipc::{ClientFrame, SandboxControlHello, client_frame};
        ClientFrame {
            request_id: 42,
            body: Some(client_frame::Body::SandboxControlHello(
                SandboxControlHello {
                    sandbox_id_bytes: sandbox_id.0.as_bytes().to_vec(),
                    nonce: nonce.to_vec(),
                },
            )),
        }
    }

    /// What a guest sends once it has mounted its folders.
    fn entrypoint_hello() -> proxenos_proto::sandbox_control::SandboxControlFrame {
        use proxenos_proto::sandbox_control::{
            EntrypointHello, SandboxControlFrame, sandbox_control_frame,
        };
        SandboxControlFrame {
            body: Some(sandbox_control_frame::Body::EntrypointHello(
                EntrypointHello::default(),
            )),
        }
    }

    /// How a start with one shared folder ends, for the guest that waits for it.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum StartEnds {
        Shared,
        Refused,
        /// A helper from before shares came with the start: it does not count them.
        WithoutACount,
        CreateDropped,
    }

    /// Owed release-readiness/t6/03: no hello is answered while the helper still starts
    /// the UVM and adds its shares. Two connections of the guest wait here. After a good
    /// start the first to come is let in, and the other finds the nonce used; the one let
    /// in takes commands only once it says that it has mounted. After any other end both
    /// are closed unanswered, and nothing waits on.
    #[tokio::test]
    async fn a_guest_waits_for_its_shares_and_is_let_go_without_them() {
        use proxenos_proto::hcs_helper::{
            HelperRequest, HelperResponse, SharedFolder, helper_request,
        };

        const PATIENCE: Duration = Duration::from_secs(10);
        for ends in [
            StartEnds::Shared,
            StartEnds::Refused,
            StartEnds::WithoutACount,
            StartEnds::CreateDropped,
        ] {
            let tmp = TempDir::new().unwrap();
            let pipe = scripted_helper_pipe("start");
            let listener = proxenos_ipc::Listener::bind_pipe(pipe.clone()).expect("bind");
            let helper = HelperClient::new(pipe);
            let env = test_env_with_helper(&tmp, helper.clone()).await;
            let sandbox_id = SandboxId(Uuid::new_v4());
            let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
            let (_, nonce) = NativeWindowsVmBackend::fresh_nonce_pair().unwrap();
            let control = &env.backend.control;
            control
                .pending_nonces
                .write()
                .await
                .insert(sandbox_id, nonce);
            let attribution = &env.backend.vm_attribution;
            attribution.write().await.insert(vm_id, sandbox_id);

            let (gate, shares_ready) = SharesGate::new(Shares::Coming);
            let folder = SharedFolder {
                name: "proxenos_mount_0".into(),
                host_path: r"D:\ws".into(),
                read_only: Some(false),
            };
            let start =
                tokio::spawn(
                    async move { start_with_shares(&helper, vm_id, vec![folder], gate).await },
                );
            let (_, mut request) = tokio::time::timeout(PATIENCE, listener.accept())
                .await
                .expect("the start reaches the helper")
                .expect("accept");
            let start_request: HelperRequest = request.recv().await.unwrap().unwrap();
            assert!(matches!(
                &start_request.body,
                Some(helper_request::Body::Start(s)) if s.shares.len() == 1
            ));

            let mut guests = Vec::new();
            for _ in 0..2 {
                let (daemon, mut guest) = loopback_conn_pair(vm_id);
                guest.send(&control_hello(sandbox_id, nonce)).await.unwrap();
                let (backend, ready) = (Arc::clone(&env.backend), shares_ready.clone());
                let served = tokio::spawn(async move {
                    handshake_once_shared(&backend, sandbox_id, daemon, ready).await
                });
                guests.push((guest, served));
            }
            for (guest, served) in &mut guests {
                let early =
                    tokio::time::timeout(Duration::from_millis(200), guest.recv::<ServerFrame>());
                assert!(early.await.is_err(), "{ends:?}: answered during the start");
                assert!(!served.is_finished(), "{ends:?}: gave up during the start");
            }

            if ends == StartEnds::CreateDropped {
                start.abort();
                assert!(start.await.unwrap_err().is_cancelled());
            } else {
                let answer = HelperResponse {
                    request_id: start_request.request_id,
                    ok: ends != StartEnds::Refused,
                    error: String::new(),
                    shares_added: (ends == StartEnds::Shared).then_some(1),
                };
                request.send(&answer).await.unwrap();
                let started = start.await.unwrap();
                assert_eq!(started.is_ok(), ends == StartEnds::Shared, "{started:?}");
            }

            let mut let_in = 0;
            for (mut guest, mut served) in guests {
                let answer = tokio::time::timeout(PATIENCE, guest.recv::<ServerFrame>())
                    .await
                    .unwrap_or_else(|_| panic!("{ends:?}: the connection stays open"));
                let ready = matches!(
                    &answer,
                    Ok(Some(ServerFrame {
                        body: Some(server_frame::Body::SandboxControlReady(_)),
                        ..
                    }))
                );
                if ready {
                    let early = tokio::time::timeout(Duration::from_millis(200), &mut served);
                    assert!(early.await.is_err(), "{ends:?}: ready before its mounts");
                    assert!(!env.backend.has_live_control_channel(sandbox_id).await);
                    guest.send(&entrypoint_hello()).await.unwrap();
                    let_in += 1;
                } else if ends != StartEnds::Shared {
                    assert!(!matches!(answer, Ok(Some(_))), "{ends:?}: {answer:?}");
                }
                let served = tokio::time::timeout(PATIENCE, served)
                    .await
                    .unwrap_or_else(|_| panic!("{ends:?}: a guest still waits"))
                    .unwrap();
                assert_eq!(served.is_ok(), ready, "{ends:?}: {served:?}");
            }
            let shared = ends == StartEnds::Shared;
            assert_eq!(let_in, usize::from(shared), "{ends:?}");
            assert_eq!(
                env.backend.has_live_control_channel(sandbox_id).await,
                shared
            );
        }
    }

    /// Without shares nothing waits: the guest may say hello while the start is still
    /// open, as it always could, and it has mounted by then.
    #[tokio::test]
    async fn a_guest_without_shares_does_not_wait() {
        for started in [false, true] {
            let tmp = TempDir::new().unwrap();
            let env = test_env_with_helper(&tmp, HelperClient::new(scripted_helper_pipe("none")));
            let env = env.await;
            let sandbox_id = SandboxId(Uuid::new_v4());
            let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
            let (_, nonce) = NativeWindowsVmBackend::fresh_nonce_pair().unwrap();
            let nonces = &env.backend.control.pending_nonces;
            nonces.write().await.insert(sandbox_id, nonce);
            let attribution = &env.backend.vm_attribution;
            attribution.write().await.insert(vm_id, sandbox_id);
            let (gate, shares) = SharesGate::new(Shares::None);
            if started {
                gate.open();
            }

            let (daemon, mut guest) = loopback_conn_pair(vm_id);
            guest.send(&control_hello(sandbox_id, nonce)).await.unwrap();
            let served = handshake_once_shared(&env.backend, sandbox_id, daemon, shares);
            tokio::time::timeout(Duration::from_secs(10), served)
                .await
                .unwrap_or_else(|_| panic!("started {started}: it waits"))
                .unwrap();
            assert!(env.backend.has_live_control_channel(sandbox_id).await);
        }
    }

    /// The control loop of a UVM over connections that the test makes, with its nonce, one
    /// credential for its guest and its shares still to come.
    struct SharedUvm {
        env: TestEnv,
        sandbox_id: SandboxId,
        vm_id: Guid,
        nonce: [u8; 32],
        gate: SharesGate,
        accept: super::super::AcceptTasks,
        dials: tokio::sync::mpsc::UnboundedSender<Connection>,
        _tmp: TempDir,
    }

    struct Dials(tokio::sync::mpsc::UnboundedReceiver<Connection>);

    impl ControlListener for Dials {
        async fn accept(&mut self) -> Option<Result<Connection, SandboxError>> {
            self.0.recv().await.map(Ok)
        }
    }

    impl SharedUvm {
        async fn starting() -> Self {
            let tmp = TempDir::new().unwrap();
            let env = test_env(&tmp).await;
            let sandbox_id = SandboxId(Uuid::new_v4());
            let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
            let (_, nonce) = NativeWindowsVmBackend::fresh_nonce_pair().unwrap();
            let control = &env.backend.control;
            let nonces = &control.pending_nonces;
            nonces.write().await.insert(sandbox_id, nonce);
            let entry = crate::backend::control_host::PendingCredentialEntry {
                name: "TOKEN".into(),
                handle_id: proxenos_types::HandleId(Uuid::new_v4()),
                operation: proxenos_capabilities::CredentialOperation::EnvInject("TOKEN".into()),
            };
            let credentials = PendingCredentials {
                owning_task: None,
                entries: vec![entry],
            };
            let queued = &control.pending_credentials;
            queued.write().await.insert(sandbox_id, credentials);
            let attribution = &env.backend.vm_attribution;
            attribution.write().await.insert(vm_id, sandbox_id);

            let (gate, shares) = SharesGate::new(Shares::Coming);
            let (dials, dialed) = tokio::sync::mpsc::unbounded_channel();
            let backend = Arc::clone(&env.backend);
            let mut accept = super::super::AcceptTasks::new();
            accept.spawn(run_hvsocket_control_loop(
                Dials(dialed),
                backend,
                sandbox_id,
                shares,
            ));
            Self {
                env,
                sandbox_id,
                vm_id,
                nonce,
                gate,
                accept,
                dials,
                _tmp: tmp,
            }
        }

        /// The guest's end of a connection on which it has said hello.
        async fn dial(&self) -> Connection {
            let (daemon, mut guest) = loopback_conn_pair(self.vm_id);
            let hello = control_hello(self.sandbox_id, self.nonce);
            guest.send(&hello).await.unwrap();
            self.dials.send(daemon).unwrap();
            guest
        }

        async fn has_channel(&self) -> bool {
            let backend = &self.env.backend;
            backend.has_live_control_channel(self.sandbox_id).await
        }

        async fn credential_is_unused(&self) -> bool {
            let queued = &self.env.backend.control.pending_credentials;
            queued.read().await.contains_key(&self.sandbox_id)
        }
    }

    /// proxd says nothing on `guest`, and does not close it either.
    async fn assert_waits(guest: &mut Connection, when: &str) {
        let said = tokio::time::timeout(Duration::from_millis(200), guest.recv::<ServerFrame>());
        assert!(said.await.is_err(), "{when}: the connection does not wait");
    }

    async fn assert_ready(guest: &mut Connection) {
        let answer = tokio::time::timeout(Duration::from_secs(10), guest.recv::<ServerFrame>())
            .await
            .expect("the guest is answered");
        let body = answer.unwrap().unwrap().body;
        assert!(
            matches!(body, Some(server_frame::Body::SandboxControlReady(_))),
            "{body:?}"
        );
    }

    async fn assert_closed_unanswered(guest: &mut Connection, when: &str) {
        let end = tokio::time::timeout(Duration::from_secs(10), guest.recv::<ServerFrame>())
            .await
            .unwrap_or_else(|_| panic!("{when}: the connection stays open"));
        assert!(!matches!(end, Ok(Some(_))), "{when}: {end:?}");
    }

    /// The loop serves one connection of a guest with shares through both of its waits.
    /// A second one waits its turn and is dropped unread, since the nonce is spent then.
    #[tokio::test]
    async fn a_guest_with_shares_is_served_alone() {
        let uvm = SharedUvm::starting().await;
        let mut first = uvm.dial().await;
        let mut second = uvm.dial().await;
        assert_waits(&mut first, "during the start").await;
        assert_waits(&mut second, "during the start").await;

        uvm.gate.open();
        assert_ready(&mut first).await;
        assert_waits(&mut second, "during the mounts").await;
        assert!(!uvm.has_channel().await, "a channel before the mounts");
        assert!(uvm.credential_is_unused().await);

        first.send(&entrypoint_hello()).await.unwrap();
        assert_closed_unanswered(&mut second, "after the mounts").await;
        assert!(uvm.has_channel().await);
        assert!(!uvm.credential_is_unused().await);
    }

    /// A close or a failed create ends the loop, and with it the connection that it
    /// serves, during the start as during the mounts. The sandbox gets no channel, and
    /// the credential queued for it was not used.
    #[tokio::test]
    async fn ending_the_control_loop_ends_both_waits_for_shares() {
        for mounting in [false, true] {
            let when = if mounting { "the mounts" } else { "the start" };
            let mut uvm = SharedUvm::starting().await;
            let mut guest = uvm.dial().await;
            if mounting {
                uvm.gate.open();
                assert_ready(&mut guest).await;
            }
            assert_waits(&mut guest, when).await;
            uvm.accept.end(uvm.sandbox_id).await;
            assert_closed_unanswered(&mut guest, when).await;
            assert!(!uvm.has_channel().await, "{when}");
            assert!(uvm.credential_is_unused().await, "{when}");
        }
    }

    /// The path that goes into the document is the file's own, without the prefix, also
    /// through a junction. The helper refuses any other. Windows can forbid a process to
    /// follow a junction that a user made (seen in one started over SSH): then there is
    /// no path to name.
    #[test]
    fn a_boot_file_is_named_by_its_own_path() {
        let tmp = TempDir::new().unwrap();
        let folder = tmp.path().join("image");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("bzImage"), b"x").unwrap();
        let link = tmp.path().join("link");
        let done = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, &folder])
            .output()
            .expect("INSTRUMENT: mklink runs");
        assert!(done.status.success(), "INSTRUMENT: mklink {done:?}");

        let own = own_path(&folder.join("bzImage")).unwrap();
        assert!(!own.starts_with(r"\\"), "{own}");
        match std::fs::metadata(link.join("bzImage")) {
            // ERROR_UNTRUSTED_MOUNT_POINT
            Err(e) if e.raw_os_error() == Some(448) => {
                own_path(&link.join("bzImage")).expect_err("the junction is not followed");
            }
            there => {
                there.expect("INSTRUMENT: the junction leads there");
                assert_eq!(own_path(&link.join("bzImage")).unwrap(), own);
            }
        }
        assert!(own_path(&folder.join("missing")).is_err());
    }

    /// A handleless row names no UVM the helper can address, so a successful
    /// all-or-nothing shutdown pass marks it `Orphaned` without guessing an HCS
    /// identity. Store-only; no UVM.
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

    /// R15 (repo-correctness hardening): a daemon restart must leave no live UVM.
    ///
    /// The helper is an AutoStart LocalSystem service that holds every
    /// `ComputeSystem` handle ACROSS connections, with no daemon-disconnect hook
    /// and no heartbeat. Reconcile used to write `Orphaned` rows and ask for
    /// nothing, so every UVM kept running with no reachable shutdown path — while
    /// its own doc comment asserted the opposite ("HCS compute systems do not
    /// survive daemon-process exit"), true only before M12.5b moved the handle
    /// into the helper.
    ///
    /// The real `run_helper` cannot be the observation point: with admin rights its
    /// `ShutdownUvm` handler answers ok for a `vm_id` that Windows does not know,
    /// which is byte-identical to never having been asked. So this stands up a RECORDING
    /// helper on a private pipe and asserts the exact request set.
    #[tokio::test]
    async fn reconcile_asks_the_helper_to_shut_down_surviving_uvms() {
        use proxenos_ipc::Listener;
        use proxenos_proto::hcs_helper::{HelperRequest, HelperResponse, helper_request};

        let pipe = format!(
            r"\\.\pipe\proxenos-reconcile-shutdown-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        );
        let listener = Listener::bind_pipe(pipe.clone()).expect("bind recording helper pipe");
        let recorded: Arc<tokio::sync::Mutex<Vec<Guid>>> =
            Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let server = {
            let recorded = Arc::clone(&recorded);
            tokio::spawn(async move {
                // One request per connection, as the real helper serves.
                while let Ok((_peer, mut conn)) = listener.accept().await {
                    let Ok(Some(req)) = conn.recv::<HelperRequest>().await else {
                        continue;
                    };
                    let request_id = req.request_id;
                    if let Some(helper_request::Body::Shutdown(sd)) = req.body
                        && let Ok(vm_id) = Guid::from_str(&sd.vm_id)
                    {
                        recorded.lock().await.push(vm_id);
                    }
                    let _ = conn
                        .send(&HelperResponse {
                            request_id,
                            ok: true,
                            error: String::new(),
                            shares_added: None,
                        })
                        .await;
                }
            })
        };

        let tmp = TempDir::new().unwrap();
        let env = test_env_with_helper(&tmp, HelperClient::new(pipe)).await;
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
                "reconcile-shutdown-test".into(),
            )
            .await
            .unwrap();

        // One survivor with a real handle, and one whose handle is missing —
        // the latter names no UVM, so it must be orphaned WITHOUT a request
        // rather than guessed at.
        let survivor = SandboxId(Uuid::new_v4());
        let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        seed_windows_sandbox_row_with_handle(
            &env.pool,
            survivor,
            user,
            session,
            &cap.id.0.to_string(),
            Some(format!("uvm_{vm_id}")),
        )
        .await;
        let handleless = SandboxId(Uuid::new_v4());
        seed_windows_sandbox_row_with_handle(
            &env.pool,
            handleless,
            user,
            session,
            &cap.id.0.to_string(),
            None,
        )
        .await;

        let report = env.backend.reconcile_at_startup().await.unwrap();
        assert_eq!(report.probed, 2);
        assert_eq!(report.orphaned_terminated, 2);

        assert_eq!(
            *recorded.lock().await,
            vec![vm_id],
            "reconcile must ask the helper to shut down exactly the survivors it can \
             identify — the handleless row names no UVM"
        );

        server.abort();
    }

    #[tokio::test]
    async fn degraded_reconcile_survivor_can_be_destroyed_after_helper_recovers() {
        use proxenos_ipc::Listener;
        use proxenos_proto::hcs_helper::{HelperRequest, HelperResponse, helper_request};

        let pipe = format!(
            r"\\.\pipe\proxenos-reconcile-retry-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        );
        let listener = Listener::bind_pipe(pipe.clone()).expect("bind recording helper pipe");
        let fail = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let recorded: Arc<tokio::sync::Mutex<Vec<Guid>>> =
            Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let server = {
            let fail = Arc::clone(&fail);
            let recorded = Arc::clone(&recorded);
            tokio::spawn(async move {
                while let Ok((_peer, mut conn)) = listener.accept().await {
                    let Ok(Some(req)) = conn.recv::<HelperRequest>().await else {
                        continue;
                    };
                    let request_id = req.request_id;
                    if let Some(helper_request::Body::Shutdown(sd)) = req.body
                        && let Ok(vm_id) = Guid::from_str(&sd.vm_id)
                    {
                        recorded.lock().await.push(vm_id);
                    }
                    let ok = !fail.load(Ordering::SeqCst);
                    let _ = conn
                        .send(&HelperResponse {
                            request_id,
                            ok,
                            error: if ok { String::new() } else { "injected".into() },
                            shares_added: None,
                        })
                        .await;
                }
            })
        };

        let tmp = TempDir::new().unwrap();
        let env = test_env_with_helper(&tmp, HelperClient::new(pipe)).await;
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
                "reconcile-retry-test".into(),
            )
            .await
            .unwrap();
        let survivor = SandboxId(Uuid::new_v4());
        let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        seed_windows_sandbox_row_with_handle(
            &env.pool,
            survivor,
            user,
            session,
            &cap.id.0.to_string(),
            Some(format!("uvm_{vm_id}")),
        )
        .await;

        // Degraded start: the daemon comes up, but the row it could not
        // shut down stays ACTIVE rather than being orphaned as a lie.
        let degraded = env
            .backend
            .reconcile_at_startup()
            .await
            .expect("an unreachable helper must not stop the daemon starting");
        assert_eq!(degraded.probed, 1);
        assert_eq!(
            degraded.orphaned_terminated, 0,
            "a possibly-live UVM's row is never orphaned"
        );
        assert_eq!(
            env.backend
                .store
                .list_active_native_windows()
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            recorded.lock().await.len(),
            RECONCILE_SHUTDOWN_ATTEMPTS as usize,
            "the failing pass retries before giving up"
        );
        assert_eq!(env.backend.degraded_survivors.read().await.len(), 1);

        let pass = env
            .capabilities
            .check(
                cap.id,
                &CapabilityGrant::SandboxExec {
                    sandbox_patterns: vec!["*".into()],
                },
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session),
                    calling_sandbox: None,
                    operation_summary: "test.destroy-degraded-survivor".into(),
                },
            )
            .await
            .unwrap();

        // The degraded registry makes the survivor reachable even though this
        // daemon has no ActiveUvm for it. A still-failing helper must preserve
        // both the ACTIVE row and the registry entry for a later retry.
        let error = env
            .backend
            .destroy(pass.clone(), survivor, "operator cleanup".into())
            .await
            .expect_err("destroy must not claim success while the UVM may still be live");
        assert!(error.to_string().contains("shutdown degraded Windows UVM"));
        assert_eq!(env.backend.degraded_survivors.read().await.len(), 1);
        assert_eq!(
            env.backend
                .store
                .list_active_native_windows()
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            recorded.lock().await.len(),
            RECONCILE_SHUTDOWN_ATTEMPTS as usize + 1
        );

        fail.store(false, Ordering::SeqCst);
        let survivor_gate = env
            .backend
            .degraded_survivors
            .read()
            .await
            .get(&survivor)
            .cloned()
            .unwrap();
        let held = survivor_gate.cleanup_in_progress.lock().await;
        let first = {
            let backend = Arc::clone(&env.backend);
            let pass = pass.clone();
            tokio::spawn(async move {
                backend
                    .destroy(pass, survivor, "operator cleanup one".into())
                    .await
            })
        };
        let second = {
            let backend = Arc::clone(&env.backend);
            let pass = pass.clone();
            tokio::spawn(async move {
                backend
                    .destroy(pass, survivor, "operator cleanup two".into())
                    .await
            })
        };
        tokio::task::yield_now().await;
        assert!(!first.is_finished() && !second.is_finished());
        drop(held);
        first
            .await
            .unwrap()
            .expect("one destroy cleans up the retained survivor");
        second
            .await
            .unwrap()
            .expect("the losing concurrent destroy becomes an idempotent no-op");
        assert!(
            env.backend
                .store
                .list_active_native_windows()
                .await
                .unwrap()
                .is_empty()
        );
        assert!(env.backend.degraded_survivors.read().await.is_empty());
        assert_eq!(
            *recorded.lock().await,
            vec![vm_id; RECONCILE_SHUTDOWN_ATTEMPTS as usize + 2]
        );

        // A repeated operator request remains idempotent too: neither the
        // concurrent loser nor this later call re-addresses the helper or
        // writes a second terminal event.
        env.backend
            .destroy(pass, survivor, "operator cleanup again".into())
            .await
            .unwrap();
        assert_eq!(
            *recorded.lock().await,
            vec![vm_id; RECONCILE_SHUTDOWN_ATTEMPTS as usize + 2]
        );
        let terminal_events = env
            .backend
            .audit
            .query(AuditQuery {
                since_sequence: None,
                limit: None,
                event_kind: Some("sandbox.destroyed".into()),
                actor_user: None,
                actor_session: None,
                actor_task: None,
                actor_sandbox: None,
            })
            .await
            .unwrap();
        assert_eq!(terminal_events.len(), 1);

        server.abort();
    }

    /// The deadline covers the whole sequential pass. A helper that accepts the
    /// first request and never answers may prevent later targets being attempted,
    /// but the report still counts every database row examined and every row is
    /// retained for operator cleanup.
    #[tokio::test]
    async fn reconcile_deadline_retains_even_unattempted_survivors() {
        use proxenos_ipc::Listener;
        use proxenos_proto::hcs_helper::{HelperRequest, helper_request};

        let pipe = format!(
            r"\\.\pipe\proxenos-reconcile-stall-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        );
        let listener = Listener::bind_pipe(pipe.clone()).expect("bind stalling helper pipe");
        let recorded: Arc<tokio::sync::Mutex<Vec<Guid>>> =
            Arc::new(tokio::sync::Mutex::new(Vec::new()));
        // Fires once the push below is visible: the moment the test pauses the
        // clock on (see `pause_once_stalled`).
        let (recorded_tx, recorded_rx) = tokio::sync::oneshot::channel::<()>();
        let server = {
            let recorded = Arc::clone(&recorded);
            tokio::spawn(async move {
                if let Ok((_peer, mut conn)) = listener.accept().await
                    && let Ok(Some(req)) = conn.recv::<HelperRequest>().await
                    && let Some(helper_request::Body::Shutdown(sd)) = req.body
                    && let Ok(vm_id) = Guid::from_str(&sd.vm_id)
                {
                    recorded.lock().await.push(vm_id);
                    let _ = recorded_tx.send(());
                    std::future::pending::<()>().await;
                }
            })
        };

        let tmp = TempDir::new().unwrap();
        let env = test_env_with_helper(&tmp, HelperClient::new(pipe)).await;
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
                "reconcile-deadline-test".into(),
            )
            .await
            .unwrap();

        for vm_id in [
            Guid::from_bytes(*Uuid::new_v4().as_bytes()),
            Guid::from_bytes(*Uuid::new_v4().as_bytes()),
        ] {
            seed_windows_sandbox_row_with_handle(
                &env.pool,
                SandboxId(Uuid::new_v4()),
                user,
                session,
                &cap.id.0.to_string(),
                Some(format!("uvm_{vm_id}")),
            )
            .await;
        }

        // The paused clock auto-advances to the next timer the instant the
        // runtime idles, and it cannot see two kinds of I/O this test does:
        // the named-pipe round trip to the helper (FLAKY on a hosted runner)
        // and every sqlx query, whose SQLite worker thread is invisible to
        // tokio while the pool-acquire timeout is a timer of its own
        // (`Storage(PoolTimedOut)` at the reconcile call on saga, even with
        // the pause after the fixture setup). Either one racing a virtual
        // timer loses on a loaded runner. So the pass reads its rows and sends
        // the first helper request on the real clock; the clock pauses only
        // once the helper has recorded that request, when the pass deadline
        // is the one timer left; and it resumes before the store is read
        // again. A missing request is a FAILURE after 30 real seconds, never
        // a skip, so the assertions still bind if the pass sent nothing.
        let pause_once_stalled = async {
            tokio::time::timeout(std::time::Duration::from_secs(30), recorded_rx)
                .await
                .expect("the stalled helper never received a shutdown request")
                .expect("the helper task dropped its sender without recording");
            tokio::time::pause();
        };
        let (report, ()) = tokio::join!(env.backend.reconcile_at_startup(), pause_once_stalled);
        tokio::time::resume();
        let report = report.unwrap();
        assert_eq!(report.probed, 2, "probed counts database rows examined");
        assert_eq!(report.orphaned_terminated, 0);
        assert_eq!(
            env.backend
                .store
                .list_active_native_windows()
                .await
                .unwrap()
                .len(),
            2
        );
        assert_eq!(env.backend.degraded_survivors.read().await.len(), 2);
        assert_eq!(
            recorded.lock().await.len(),
            1,
            "the first stalled helper call consumes the whole-pass deadline"
        );

        server.abort();
    }

    /// H3 + F-6: the reconcile sweep strips stale per-VM ACEs from an image
    /// this proxd can lock, and leaves an image another holder has locked
    /// (another proxd's live VM) untouched.
    #[test]
    fn the_ace_sweep_strips_free_images_and_leaves_held_ones() {
        let tmp = TempDir::new().unwrap();
        let owner_sid = proxenos_hcs::current_user_sid().unwrap();
        let stale_vm = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        let image_at = |id: &str| {
            let dir = tmp.path().join(id);
            std::fs::create_dir(&dir).unwrap();
            let path = dir.join("harness_image.vhdx");
            proxenos_hcs::create_virtual_disk(&path, 1 << 30, &owner_sid).unwrap();
            let lock = proxenos_hcs::ImageLock::acquire(&path).unwrap();
            lock.grant_vm_ace(&stale_vm).unwrap();
            (path, lock)
        };
        let (free, free_lock) = image_at("6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b");
        drop(free_lock); // a killed proxd: lock gone, ACE left
        let (_held, held_lock) = image_at("11111111-2222-4333-8444-555555555555");

        assert_eq!(
            sweep_image_aces(tmp.path(), "harness_image.vhdx"),
            (1, 1),
            "one free image swept of its one stale ACE; the held image skipped"
        );
        assert_eq!(
            held_lock.revoke_vm_ace(&stale_vm).unwrap(),
            1,
            "left in place"
        );
        let free_lock = proxenos_hcs::ImageLock::acquire(&free).unwrap();
        assert_eq!(free_lock.revoke_vm_ace(&stale_vm).unwrap(), 0, "swept");
        // A missing collection is no sweep, never an error.
        assert_eq!(
            sweep_image_aces(&tmp.path().join("absent"), "harness_image.vhdx"),
            (0, 0)
        );
    }

    /// The selector reconcile drives, pinned directly: only a well-formed
    /// `uvm_<guid>` handle yields a shutdown target.
    #[test]
    fn uvm_shutdown_targets_admits_only_well_formed_handles() {
        let good_id = SandboxId(Uuid::new_v4());
        let good_vm = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        let rows = vec![
            reconcile_row(good_id, Some(format!("uvm_{good_vm}"))),
            reconcile_row(SandboxId(Uuid::new_v4()), None),
            reconcile_row(SandboxId(Uuid::new_v4()), Some("uvm_not-a-guid".into())),
            // The Firecracker handle format, which names nothing here.
            reconcile_row(SandboxId(Uuid::new_v4()), Some("fc_1234_5678".into())),
        ];
        assert_eq!(uvm_shutdown_targets(&rows), vec![(good_id, good_vm)]);
    }

    /// A minimal `SandboxRecord` for the selector test.
    fn reconcile_row(id: SandboxId, backend_handle: Option<String>) -> SandboxRecord {
        use crate::spec::ResourceLimits;
        SandboxRecord {
            sandbox: Sandbox {
                recipe_content_hash: String::new(),
                id,
                kind: SandboxKind::NativeWindowsVm,
                name: "row".into(),
                owner_user: UserId(Uuid::new_v4()),
                owning_task: None,
                created_by_session: SessionId(Uuid::new_v4()),
                authorizing_capability: CapabilityId(Uuid::new_v4()),
                created_at: OffsetDateTime::now_utc(),
                terminated_at: None,
                termination_reason: None,
                limits: ResourceLimits {
                    memory_bytes: 1,
                    cpu_millicores: 1,
                    pids_max: None,
                    wall_time: std::time::Duration::from_secs(1),
                    wasm_fuel: None,
                    wasm_epoch_deadline_ms: None,
                },
            },
            spec_payload: vec![],
            limits_payload: vec![],
            wasm_module_id: None,
            backend_handle,
            effective_cpu_millicores: 1,
            label: "row".into(),
            network_policy_capability_id: None,
            network_policy_blob: None,
        }
    }

    /// R19 (repo-correctness hardening): `destroy` unregisters the sandbox's
    /// egress policy, as both sibling backends do. This backend registered
    /// at create and never unregistered, so `PolicyRegistry`'s map grew for the
    /// daemon's lifetime and `is_registered(dead_id)` stayed true.
    ///
    /// Asserted on the `None` early-return path deliberately: that is the path
    /// the supervisor leaves behind, and the sibling backends put the
    /// unregistration above the map removal precisely so it is still covered.
    #[tokio::test]
    async fn destroy_unregisters_the_egress_policy_even_with_no_active_entry() {
        use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};

        let tmp = TempDir::new().unwrap();
        let env = test_env_with_egress(&tmp).await;
        let egress = env
            .egress
            .clone()
            .expect("the fixture wires an egress proxy");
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
                "egress-unregister-test".into(),
            )
            .await
            .unwrap();
        let sandbox_id = SandboxId(Uuid::new_v4());
        seed_windows_sandbox_row(&env.pool, sandbox_id, user, session, &cap.id.0.to_string()).await;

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
                user,
                session,
                None,
                crate::egress::EgressNotice::slot().0,
            )
            .await;
        assert!(egress.is_registered(sandbox_id).await);

        let pass = env
            .capabilities
            .check(
                cap.id,
                &CapabilityGrant::SandboxExec {
                    sandbox_patterns: vec!["*".into()],
                },
                proxenos_capabilities::CheckContext {
                    calling_task: None,
                    calling_session: Some(session),
                    calling_sandbox: None,
                    operation_summary: "test.destroy".into(),
                },
            )
            .await
            .unwrap();
        env.backend
            .destroy(pass, sandbox_id, "test".into())
            .await
            .expect("destroy is idempotent when the active entry is already gone");

        assert!(
            !egress.is_registered(sandbox_id).await,
            "the Windows twin must unregister the egress policy like its three siblings"
        );
    }

    /// users + auth_methods + sessions fixture rows (the attach_channel seeding,
    /// verbatim in shape).
    /// A never-completing future standing in for a supervisor or accept
    /// loop, plus a flag set when it is dropped (an abort is
    /// observed as the drop, not the `abort()` call — the Linux twin's
    /// `pending_task_with_flags`).
    fn pending_with_flag() -> (
        impl Future<Output = ()> + Send + 'static,
        Arc<std::sync::atomic::AtomicBool>,
    ) {
        struct DropFlag(Arc<std::sync::atomic::AtomicBool>);
        impl Drop for DropFlag {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let inner = Arc::clone(&dropped);
        let guard = DropFlag(inner);
        let pending = async move {
            let _guard = guard;
            std::future::pending::<()>().await
        };
        (pending, dropped)
    }

    /// Register the host-side footprint of a LIVE UVM: an `ActiveUvm`
    /// entry with pending supervisor + accept tasks, its `vm_attribution`
    /// row, and the persisted `sandboxes` row with the `uvm_<guid>` handle.
    /// Returns the entry's gate and the two tasks' dropped flags.
    async fn register_live_uvm(
        env: &TestEnv,
        sandbox_id: SandboxId,
        vm_id: Guid,
        user: UserId,
        session: SessionId,
        cap: &str,
    ) -> (
        Arc<ExitGate>,
        Arc<std::sync::atomic::AtomicBool>,
        Arc<std::sync::atomic::AtomicBool>,
    ) {
        seed_windows_sandbox_row_with_handle(
            &env.pool,
            sandbox_id,
            user,
            session,
            cap,
            Some(format!("uvm_{vm_id}")),
        )
        .await;
        let (supervisor, supervisor_dropped) = pending_with_flag();
        let supervisor = tokio::spawn(supervisor);
        let (accept_loop, accept_dropped) = pending_with_flag();
        let mut accept = super::super::AcceptTasks::new();
        accept.spawn(accept_loop);
        let gate = Arc::new(ExitGate::default());
        env.backend.active_vms.write().await.insert(
            sandbox_id,
            ActiveUvm {
                vm_id,
                gate: Arc::clone(&gate),
                supervisor,
                accept,
                harness_image: None,
            },
        );
        env.backend
            .vm_attribution
            .write()
            .await
            .insert(vm_id, sandbox_id);
        (gate, supervisor_dropped, accept_dropped)
    }

    /// T17 (future/0088): the normal destroy arm consults the helper's
    /// reply exactly like the degraded arm — a failed `shutdown_uvm`
    /// claims nothing, aborts nothing, and returns `Err`; the row stays
    /// ACTIVE, the entry and its supervisor stay, and the retry is the
    /// ordinary call, closing the row exactly once.
    ///
    /// Pre-fix the first call returned `Ok` with the row terminated:
    /// destroy claimed ownership, aborted the supervisor and removed the
    /// entry BEFORE asking the helper, then ignored the reply (`let _ =`).
    #[tokio::test]
    async fn destroy_keeps_the_uvm_active_when_shutdown_fails_and_a_retry_succeeds() {
        use proxenos_ipc::Listener;
        use proxenos_proto::hcs_helper::{HelperRequest, HelperResponse, helper_request};

        let pipe = format!(
            r"\\.\pipe\proxenos-destroy-unconfirmed-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        );
        let listener = Listener::bind_pipe(pipe.clone()).expect("bind recording helper pipe");
        let fail = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let recorded: Arc<tokio::sync::Mutex<Vec<Guid>>> =
            Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let server = {
            let fail = Arc::clone(&fail);
            let recorded = Arc::clone(&recorded);
            tokio::spawn(async move {
                while let Ok((_peer, mut conn)) = listener.accept().await {
                    let Ok(Some(req)) = conn.recv::<HelperRequest>().await else {
                        continue;
                    };
                    let request_id = req.request_id;
                    if let Some(helper_request::Body::Shutdown(sd)) = req.body
                        && let Ok(vm_id) = Guid::from_str(&sd.vm_id)
                    {
                        recorded.lock().await.push(vm_id);
                    }
                    let ok = !fail.load(Ordering::SeqCst);
                    let _ = conn
                        .send(&HelperResponse {
                            request_id,
                            ok,
                            error: if ok { String::new() } else { "injected".into() },
                            shares_added: None,
                        })
                        .await;
                }
            })
        };

        let tmp = TempDir::new().unwrap();
        let env = test_env_with_helper(&tmp, HelperClient::new(pipe)).await;
        let (user, session) = seed_user_session(&env.pool).await;
        let grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec!["*".into()],
        };
        let cap = env
            .capabilities
            .issue(
                grant.clone(),
                CapabilityBinding::Session(session),
                user,
                session,
                None,
                "destroy-unconfirmed-test".into(),
            )
            .await
            .unwrap();
        let sandbox_id = SandboxId(Uuid::new_v4());
        let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        let (gate, supervisor_dropped, accept_dropped) = register_live_uvm(
            &env,
            sandbox_id,
            vm_id,
            user,
            session,
            &cap.id.0.to_string(),
        )
        .await;
        // Release-readiness harness image: a real image (created, locked,
        // checked and granted by the create path's own open) rides the entry.
        // Its lock and this VM's ACE must outlive the failed destroy and go
        // with the confirmed one (F-2).
        let image = tmp.path().join("harness_image.vhdx");
        let owner_sid = proxenos_hcs::current_user_sid().unwrap();
        let (mut hold, format) = HarnessImageHold::open(&image, &owner_sid, vm_id).unwrap();
        assert!(
            format.is_some(),
            "created this launch: the guest formats it"
        );
        // This entry stands for a started UVM (create's `started()`), so no
        // release below may delete the file.
        hold.started();
        env.backend
            .active_vms
            .write()
            .await
            .get_mut(&sandbox_id)
            .unwrap()
            .harness_image = Some(hold);
        let pass = env
            .capabilities
            .check(
                cap.id,
                &grant,
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session),
                    calling_sandbox: None,
                    operation_summary: "test.destroy-unconfirmed".into(),
                },
            )
            .await
            .unwrap();
        let terminal_events = || async {
            env.backend
                .audit
                .query(AuditQuery {
                    since_sequence: None,
                    limit: None,
                    event_kind: Some("sandbox.destroyed".into()),
                    actor_user: None,
                    actor_session: None,
                    actor_task: None,
                    actor_sandbox: None,
                })
                .await
                .unwrap()
                .len()
        };

        // The helper refuses: nothing may be recorded or released.
        let error = env
            .backend
            .destroy(pass.clone(), sandbox_id, "operator cleanup".into())
            .await
            .expect_err("destroy must not claim success while the UVM may still be live");
        assert!(
            error.to_string().contains("shutdown Windows UVM"),
            "{error}"
        );
        assert_eq!(*recorded.lock().await, vec![vm_id]);
        let row = env
            .backend
            .store
            .get_sandbox(sandbox_id)
            .await
            .unwrap()
            .unwrap();
        assert!(
            row.sandbox.terminated_at.is_none(),
            "the row must stay ACTIVE"
        );
        assert!(
            env.backend
                .active_vms
                .read()
                .await
                .contains_key(&sandbox_id),
            "the ActiveUvm entry is the retry's addressing"
        );
        assert!(
            env.backend.vm_attribution.read().await.contains_key(&vm_id),
            "attribution stays for a possibly-live UVM"
        );
        tokio::task::yield_now().await;
        assert!(
            !supervisor_dropped.load(Ordering::SeqCst),
            "the supervisor is the only observer of a UVM that may still be live"
        );
        assert!(!accept_dropped.load(Ordering::SeqCst));
        assert!(!gate.destroy_owns_cleanup.load(Ordering::Acquire));
        assert_eq!(terminal_events().await, 0);
        assert!(
            matches!(
                proxenos_hcs::ImageLock::acquire(&image),
                Err(proxenos_hcs::ImageError::InUse)
            ),
            "an unconfirmed stop keeps the image locked"
        );

        // The helper recovers: the retry is the ordinary call.
        fail.store(false, Ordering::SeqCst);
        env.backend
            .destroy(pass, sandbox_id, "operator cleanup".into())
            .await
            .expect("the retry succeeds once the helper confirms the shutdown");
        assert_eq!(
            recorded.lock().await.len(),
            2,
            "one shutdown request per call"
        );
        let row = env
            .backend
            .store
            .get_sandbox(sandbox_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            row.sandbox.termination_reason,
            Some(TerminationReason::Killed { signal: 9 })
        );
        assert!(
            !env.backend
                .active_vms
                .read()
                .await
                .contains_key(&sandbox_id)
        );
        assert!(!env.backend.vm_attribution.read().await.contains_key(&vm_id));
        assert!(gate.destroy_owns_cleanup.load(Ordering::Acquire));
        for _ in 0..2000 {
            if supervisor_dropped.load(Ordering::SeqCst) && accept_dropped.load(Ordering::SeqCst) {
                break;
            }
            tokio::task::yield_now().await;
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert!(
            supervisor_dropped.load(Ordering::SeqCst),
            "supervisor aborted"
        );
        assert!(accept_dropped.load(Ordering::SeqCst), "accept loop aborted");
        assert_eq!(terminal_events().await, 1, "exactly one sandbox.destroyed");
        let reopened = proxenos_hcs::ImageLock::acquire(&image)
            .expect("the confirmed stop released the image's lock");
        assert_eq!(
            reopened.revoke_vm_ace(&vm_id).unwrap(),
            0,
            "the confirmed stop revoked the VM's ACE"
        );
        drop(reopened);
        // A relaunch adopts the image: no format.
        let (_again, format) = HarnessImageHold::open(
            &image,
            &owner_sid,
            Guid::from_bytes(*Uuid::new_v4().as_bytes()),
        )
        .unwrap();
        assert!(
            format.is_none(),
            "an adopted image is never reformatted (D7)"
        );

        server.abort();
    }

    /// How the scripted fake helper answers one shutdown request (future/0118).
    #[derive(Debug, Clone, Copy)]
    enum FakeReply {
        /// `ok = false`: the helper refused.
        Refuse,
        /// Read the request, then drop the connection with no response.
        CloseWithoutReply,
        /// `ok = true`: the helper confirmed the stop.
        Confirm,
    }

    /// A fake helper on a private pipe that hands each shutdown request it
    /// READ to the test and answers it as the test says. A request read is the
    /// witness that an attempt ran, and the supervisor waits on the answer —
    /// so the test inspects the sandbox at a known point of each attempt.
    struct ScriptedHelper {
        requests:
            tokio::sync::mpsc::UnboundedReceiver<(Guid, tokio::sync::oneshot::Sender<FakeReply>)>,
        server: tokio::task::JoinHandle<()>,
    }

    impl ScriptedHelper {
        fn serve(pipe: &str) -> Self {
            use proxenos_ipc::Listener;
            use proxenos_proto::hcs_helper::{HelperRequest, HelperResponse, helper_request};

            let listener = Listener::bind_pipe(pipe.to_owned()).expect("bind scripted helper pipe");
            let (tx, requests) = tokio::sync::mpsc::unbounded_channel();
            let server = tokio::spawn(async move {
                while let Ok((_peer, mut conn)) = listener.accept().await {
                    let Ok(Some(req)) = conn.recv::<HelperRequest>().await else {
                        continue;
                    };
                    let Some(helper_request::Body::Shutdown(sd)) = req.body else {
                        continue;
                    };
                    let vm_id = Guid::from_str(&sd.vm_id).expect("shutdown names a GUID");
                    let (answer, reply) = tokio::sync::oneshot::channel();
                    if tx.send((vm_id, answer)).is_err() {
                        return;
                    }
                    let ok = match reply.await {
                        Ok(FakeReply::Confirm) => true,
                        Ok(FakeReply::Refuse) => false,
                        Ok(FakeReply::CloseWithoutReply) | Err(_) => continue,
                    };
                    let _ = conn
                        .send(&HelperResponse {
                            request_id: req.request_id,
                            ok,
                            error: if ok { String::new() } else { "injected".into() },
                            shares_added: None,
                        })
                        .await;
                }
            });
            Self { requests, server }
        }

        /// The next shutdown request, answered `reply`. Panics with `what`
        /// when none arrives: under the pre-0118 code the supervisor never
        /// retries, so the request this waits for never comes.
        async fn answer_next(&mut self, vm_id: Guid, reply: FakeReply, what: &str) {
            let (requested, answer) =
                tokio::time::timeout(Duration::from_secs(20), self.requests.recv())
                    .await
                    .unwrap_or_else(|_| panic!("no shutdown request: {what}"))
                    .expect("the scripted helper stopped");
            assert_eq!(requested, vm_id);
            answer
                .send(reply)
                .expect("the helper connection is waiting");
        }

        /// Like [`Self::answer_next`], but returns the answer handle so the
        /// test can inspect the sandbox while the attempt awaits it.
        async fn hold_next(
            &mut self,
            vm_id: Guid,
            what: &str,
        ) -> tokio::sync::oneshot::Sender<FakeReply> {
            let (requested, answer) =
                tokio::time::timeout(Duration::from_secs(20), self.requests.recv())
                    .await
                    .unwrap_or_else(|_| panic!("no shutdown request: {what}"))
                    .expect("the scripted helper stopped");
            assert_eq!(requested, vm_id);
            answer
        }

        /// No further shutdown request within `within`.
        async fn assert_no_request(&mut self, within: Duration) {
            assert!(
                tokio::time::timeout(within, self.requests.recv())
                    .await
                    .is_err(),
                "no further helper call was expected"
            );
        }
    }

    impl Drop for ScriptedHelper {
        fn drop(&mut self) {
            self.server.abort();
        }
    }

    fn scripted_helper_pipe(tag: &str) -> String {
        format!(
            r"\\.\pipe\proxenos-{tag}-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        )
    }

    /// A create that failed after its UVM was made: a harness image which this
    /// launch created, still held, and a scripted helper. The temp dir is the last
    /// field, so it goes last: the backend holds the store open, and an image whose
    /// stop was not confirmed.
    struct FailedCreate {
        backend: Arc<NativeWindowsVmBackend>,
        helper: ScriptedHelper,
        hold: Option<HarnessImageHold>,
        image: PathBuf,
        vm_id: Guid,
        _tmp: TempDir,
    }

    impl FailedCreate {
        async fn new() -> Self {
            let tmp = TempDir::new().unwrap();
            let pipe = scripted_helper_pipe("failed-create");
            let helper = ScriptedHelper::serve(&pipe);
            let env = test_env_with_helper(&tmp, HelperClient::new(pipe)).await;
            let image = tmp.path().join("harness_image.vhdx");
            let owner_sid = proxenos_hcs::current_user_sid().unwrap();
            let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
            let (hold, _) = HarnessImageHold::open(&image, &owner_sid, vm_id).unwrap();
            Self {
                backend: Arc::clone(&env.backend),
                helper,
                hold: Some(hold),
                image,
                vm_id,
                _tmp: tmp,
            }
        }

        /// The create's stop, as a future that owns what it needs.
        fn stop(&mut self) -> impl Future<Output = ()> + Send + 'static {
            let backend = Arc::clone(&self.backend);
            let (vm_id, hold) = (self.vm_id, self.hold.take());
            async move {
                backend
                    .stop_after_failed_create_on(vm_id, SandboxId(Uuid::new_v4()), hold, retry_fast)
                    .await;
            }
        }

        /// Run the stop with the helper answering `replies` in turn. The image is
        /// held until the last answer. Nothing is awaited after the stop returns,
        /// so a task that it spawned has not been polled yet.
        async fn stop_answered(&mut self, replies: &[FakeReply]) {
            let stop = self.stop();
            let (vm_id, image, helper) = (self.vm_id, &self.image, &mut self.helper);
            let answers = async {
                for (n, reply) in replies.iter().enumerate() {
                    let what = format!("stop {} of {}", n + 1, replies.len());
                    let answer = helper.hold_next(vm_id, &what).await;
                    assert!(image.exists(), "{what}: the image is held until the answer");
                    answer.send(*reply).unwrap();
                }
            };
            tokio::time::timeout(Duration::from_secs(20), async {
                tokio::join!(stop, answers)
            })
            .await
            .expect("the failed create returns");
        }

        /// proxd ends: the last backend goes.
        fn end_proxd(self) -> (PathBuf, ScriptedHelper, TempDir) {
            let backend = Arc::into_inner(self.backend).expect("the last backend");
            drop(backend);
            (self.image, self.helper, self._tmp)
        }
    }

    /// The image can be opened again: its hold is released. An abort drops the
    /// hold a moment later, so this waits for it.
    async fn image_released(image: &Path) -> bool {
        let owner_sid = proxenos_hcs::current_user_sid().unwrap();
        for _ in 0..100 {
            let other = Guid::from_bytes(*Uuid::new_v4().as_bytes());
            if HarnessImageHold::open(image, &owner_sid, other).is_ok() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        false
    }

    fn assert_image_held(image: &Path, when: &str) {
        let owner_sid = proxenos_hcs::current_user_sid().unwrap();
        let other = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        assert!(image.exists(), "{when}: the image is there");
        assert!(
            HarnessImageHold::open(image, &owner_sid, other).is_err(),
            "{when}: the image is still locked"
        );
    }

    /// A create that failed before its row was written has only this stop to
    /// end its UVM (owed release-readiness/t6/04, t6/06): refused twice, it is
    /// asked a third time, and that confirmation releases the image and asks no
    /// more. The release deletes the file, since no UVM started on it.
    #[tokio::test]
    async fn a_failed_creates_stop_is_asked_until_it_is_confirmed() {
        use FakeReply::{Confirm, Refuse};
        let mut create = FailedCreate::new().await;
        create.stop_answered(&[Refuse, Refuse, Confirm]).await;
        assert!(
            !create.image.exists(),
            "a confirmed stop releases the image"
        );
        assert!(create.backend.unconfirmed_stops.lock().unwrap().is_empty());
        create
            .helper
            .assert_no_request(Duration::from_millis(200))
            .await;
    }

    /// Refused three times, the create returns and the stop is still asked for,
    /// in the background: each refusal keeps the image locked, since the UVM may
    /// still run on it, and the confirmation releases it, deletes the file and
    /// ends the asking.
    #[tokio::test]
    async fn a_failed_creates_unconfirmed_stop_is_asked_again_until_the_helper_confirms() {
        use FakeReply::{CloseWithoutReply, Confirm, Refuse};
        let mut create = FailedCreate::new().await;
        let vm_id = create.vm_id;
        create.stop_answered(&[Refuse; 3]).await;
        for (n, reply) in [Refuse, CloseWithoutReply].into_iter().enumerate() {
            let when = format!("background stop {}", n + 1);
            let answer = create.helper.hold_next(vm_id, &when).await;
            assert_image_held(&create.image, &when);
            answer.send(reply).unwrap();
        }
        create
            .helper
            .answer_next(vm_id, Confirm, "the last stop")
            .await;
        let mut stops = std::mem::take(&mut *create.backend.unconfirmed_stops.lock().unwrap());
        tokio::time::timeout(Duration::from_secs(20), stops.join_next())
            .await
            .expect("a confirmed stop ends the asking")
            .expect("one stop was still asked for")
            .unwrap();
        assert!(
            !create.image.exists(),
            "a confirmed stop releases the image"
        );
        create
            .helper
            .assert_no_request(Duration::from_millis(200))
            .await;
    }

    /// The other end of that asking is proxd's own: the backend's drop ends it
    /// and releases the image, and the file stays, since the UVM may still run.
    /// So too when the task was never polled.
    #[tokio::test]
    async fn a_failed_creates_unconfirmed_stop_ends_with_proxd() {
        for polled in [true, false] {
            let mut create = FailedCreate::new().await;
            let vm_id = create.vm_id;
            create.stop_answered(&[FakeReply::Refuse; 3]).await;
            if polled {
                create
                    .helper
                    .answer_next(vm_id, FakeReply::Refuse, "a background stop")
                    .await;
                assert_image_held(&create.image, "before proxd ends");
            }
            let (image, mut helper, _tmp) = create.end_proxd();
            assert!(image_released(&image).await, "polled {polled}: released");
            assert!(image.exists(), "polled {polled}: the file stays");
            // One request may have been on its way when the task was aborted.
            let _ = tokio::time::timeout(Duration::from_millis(500), helper.requests.recv()).await;
            helper.assert_no_request(Duration::from_millis(500)).await;
        }
    }

    /// proxd can end while the create still waits for its first stops. That drops
    /// the create, and the file stays then too: nobody confirmed a stop.
    #[tokio::test]
    async fn a_failed_create_cut_short_in_its_first_stop_keeps_the_file() {
        let mut create = FailedCreate::new().await;
        let vm_id = create.vm_id;
        let stop = tokio::spawn(create.stop());
        let answer = create.helper.hold_next(vm_id, "the first stop").await;
        assert_image_held(&create.image, "during the first stop");
        stop.abort();
        assert!(stop.await.unwrap_err().is_cancelled());
        drop(answer);
        assert!(image_released(&create.image).await, "the hold is released");
        assert!(create.image.exists(), "the file stays");
    }

    /// The retry schedules the hermetic wall-clock tests hand the supervisor.
    fn retry_fast(_failed_attempts: u32) -> Duration {
        Duration::from_millis(50)
    }
    fn retry_slow(_failed_attempts: u32) -> Duration {
        Duration::from_secs(3)
    }

    /// A live UVM's footprint for the wall-clock tests: the T17 entry
    /// ([`register_live_uvm`]) plus a real harness image hold and a real egress
    /// policy, everything an unconfirmed stop must retain.
    struct WallClockRig {
        env: TestEnv,
        /// Owns the state dir and the image for the rig's life.
        _tmp: TempDir,
        user: UserId,
        session: SessionId,
        cap: proxenos_capabilities::Capability,
        sandbox_id: SandboxId,
        vm_id: Guid,
        gate: Arc<ExitGate>,
        image: PathBuf,
        /// Set when the entry's control accept loop is dropped (aborted).
        accept_dropped: Arc<std::sync::atomic::AtomicBool>,
    }

    impl WallClockRig {
        async fn new(pipe: &str) -> Self {
            Self::with_helper(HelperClient::new(pipe.to_owned())).await
        }

        async fn with_helper(helper: HelperClient) -> Self {
            use proxenos_capabilities::{
                AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol,
            };

            let tmp = TempDir::new().unwrap();
            let env = test_env_inner(&tmp, Some(helper), true).await;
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
                    "wall-clock-unconfirmed-test".into(),
                )
                .await
                .unwrap();
            let sandbox_id = SandboxId(Uuid::new_v4());
            let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
            let (gate, _supervisor_dropped, accept_dropped) = register_live_uvm(
                &env,
                sandbox_id,
                vm_id,
                user,
                session,
                &cap.id.0.to_string(),
            )
            .await;
            let image = tmp.path().join("harness_image.vhdx");
            let owner_sid = proxenos_hcs::current_user_sid().unwrap();
            let (mut hold, _format) = HarnessImageHold::open(&image, &owner_sid, vm_id).unwrap();
            hold.started();
            env.backend
                .active_vms
                .write()
                .await
                .get_mut(&sandbox_id)
                .unwrap()
                .harness_image = Some(hold);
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
            env.egress
                .as_ref()
                .expect("the rig wires an egress proxy")
                .register_sandbox_policy(
                    sandbox_id,
                    policy,
                    crate::EgressCapabilities {
                        network_policy: Some(cap.id),
                        ssh_dial: None,
                    },
                    user,
                    session,
                    None,
                    crate::egress::EgressNotice::slot().0,
                )
                .await;
            env.backend
                .control
                .pending_nonces
                .write()
                .await
                .insert(sandbox_id, [7; 32]);
            Self {
                env,
                _tmp: tmp,
                user,
                session,
                cap,
                sandbox_id,
                vm_id,
                gate,
                image,
                accept_dropped,
            }
        }

        /// Spawn the PRODUCTION supervisor over this sandbox, with a short wall
        /// clock and an injected retry schedule.
        fn spawn_supervisor(
            &self,
            wall_time: Duration,
            backoff: fn(u32) -> Duration,
        ) -> tokio::task::JoinHandle<()> {
            let backend = &self.env.backend;
            super::super::windows_uvm_supervisor_task::spawn_with_backoff(
                super::super::windows_uvm_supervisor_task::Context {
                    sandbox_id: self.sandbox_id,
                    helper: backend.helper.clone(),
                    wall_time,
                    gate: Arc::clone(&self.gate),
                    store: backend.store.clone(),
                    audit: backend.audit.clone(),
                    actor_user: self.user,
                    vm_id: self.vm_id,
                    vm_attribution: backend.vm_attribution.clone(),
                    live_control_channels: backend.control.live_control_channels.clone(),
                    pending_nonces: backend.control.pending_nonces.clone(),
                    pending_credentials: backend.control.pending_credentials.clone(),
                    egress: backend.egress.clone(),
                    active_vms: backend.active_vms.clone(),
                    harness_image_flush_ids: Some(backend.control.next_flush_id.clone()),
                },
                backoff,
            )
        }

        async fn events(&self, kind: &str) -> usize {
            self.env
                .backend
                .audit
                .query(AuditQuery {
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
            self.env
                .backend
                .store
                .get_sandbox(self.sandbox_id)
                .await
                .unwrap()
                .unwrap()
        }

        /// Everything an unconfirmed stop must leave in place (`when` names
        /// the point of the test in the failure message).
        async fn assert_retained(&self, when: &str) {
            let backend = &self.env.backend;
            assert!(
                self.row().await.sandbox.terminated_at.is_none(),
                "{when}: the row must stay ACTIVE"
            );
            assert!(
                backend
                    .active_vms
                    .read()
                    .await
                    .contains_key(&self.sandbox_id),
                "{when}: the ActiveUvm entry is a later destroy's addressing"
            );
            assert!(
                backend
                    .vm_attribution
                    .read()
                    .await
                    .contains_key(&self.vm_id),
                "{when}: attribution stays for a possibly-live UVM"
            );
            assert!(
                backend
                    .control
                    .pending_nonces
                    .read()
                    .await
                    .contains_key(&self.sandbox_id),
                "{when}: the pending maps stay"
            );
            assert!(
                self.env
                    .egress
                    .as_ref()
                    .unwrap()
                    .is_registered(self.sandbox_id)
                    .await,
                "{when}: the egress policy stays"
            );
            assert!(
                matches!(
                    proxenos_hcs::ImageLock::acquire(&self.image),
                    Err(proxenos_hcs::ImageError::InUse)
                ),
                "{when}: the image stays locked"
            );
            assert!(!self.gate.destroy_owns_cleanup.load(Ordering::Acquire));
            assert_eq!(
                self.events("sandbox.unexpected_termination").await,
                0,
                "{when}"
            );
            assert_eq!(self.events("sandbox.destroyed").await, 0, "{when}");
        }

        /// Poll for the row's close.
        async fn wait_for_close(&self) -> crate::SandboxRecord {
            for _ in 0..2000 {
                let row = self.row().await;
                if row.sandbox.terminated_at.is_some() {
                    return row;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            panic!("the row never closed");
        }

        /// Everything the confirmed close releases, and its one audit.
        async fn assert_released(&self, reason: TerminationReason) {
            let backend = &self.env.backend;
            assert_eq!(self.row().await.sandbox.termination_reason, Some(reason));
            assert!(
                !backend
                    .active_vms
                    .read()
                    .await
                    .contains_key(&self.sandbox_id)
            );
            assert!(
                !backend
                    .vm_attribution
                    .read()
                    .await
                    .contains_key(&self.vm_id)
            );
            assert!(
                !backend
                    .control
                    .pending_nonces
                    .read()
                    .await
                    .contains_key(&self.sandbox_id)
            );
            assert!(
                !self
                    .env
                    .egress
                    .as_ref()
                    .unwrap()
                    .is_registered(self.sandbox_id)
                    .await
            );
            let reopened = proxenos_hcs::ImageLock::acquire(&self.image)
                .expect("the confirmed stop released the image's lock");
            assert_eq!(
                reopened.revoke_vm_ace(&self.vm_id).unwrap(),
                0,
                "the confirmed stop revoked the VM's ACE"
            );
            // An abort is observed as the task's drop; a merely dropped
            // JoinHandle leaves the loop parked for the daemon's life.
            for _ in 0..2000 {
                if self.accept_dropped.load(Ordering::SeqCst) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            panic!("the confirmed stop must abort the control accept loop");
        }
    }

    /// future/0118, Windows (T7a's rule, as the operator ruled on 2026-10-21):
    /// a wall-clock stop the helper did not confirm — it refused, its pipe
    /// closed with no response, or nothing was listening — records nothing and
    /// releases nothing: the row stays ACTIVE with its entry, attribution,
    /// pending maps, egress policy and harness image hold, and the supervisor
    /// retries. The retry's request is the witness that the failed attempt is
    /// over; a confirmed retry then closes the row once.
    ///
    /// Pre-0118 the first failure closed the row `WallClockExceeded`, stripped
    /// the state and stranded the image, and no retry came.
    #[tokio::test]
    async fn an_unconfirmed_hcs_wall_clock_stop_keeps_the_sandbox_active() {
        for first in [FakeReply::Refuse, FakeReply::CloseWithoutReply] {
            let pipe = scripted_helper_pipe("wall-clock-unconfirmed");
            let mut helper = ScriptedHelper::serve(&pipe);
            let rig = WallClockRig::new(&pipe).await;
            let supervisor = rig.spawn_supervisor(Duration::from_millis(20), retry_fast);

            helper
                .answer_next(rig.vm_id, first, "the wall clock's first attempt")
                .await;
            let retry = helper
                .hold_next(rig.vm_id, "the supervisor must retry an unconfirmed stop")
                .await;
            rig.assert_retained(&format!("after a {first:?} attempt"))
                .await;

            retry.send(FakeReply::Confirm).unwrap();
            rig.wait_for_close().await;
            tokio::time::timeout(Duration::from_secs(10), supervisor)
                .await
                .expect("the supervisor ends at its close")
                .unwrap();
            rig.assert_released(TerminationReason::WallClockExceeded)
                .await;
            assert_eq!(
                rig.events("sandbox.unexpected_termination").await,
                1,
                "{first:?}"
            );
            helper.assert_no_request(Duration::from_millis(200)).await;
        }

        // Connect failure: nothing listens at the helper's pipe when the wall
        // clock fires. The pipe is bound well after it, so the first request
        // the helper ever reads is the RETRY's.
        let pipe = scripted_helper_pipe("wall-clock-no-helper");
        let rig = WallClockRig::new(&pipe).await;
        let supervisor = rig.spawn_supervisor(Duration::from_millis(10), retry_fast);
        tokio::time::sleep(Duration::from_millis(500)).await;
        let mut helper = ScriptedHelper::serve(&pipe);
        let retry = helper
            .hold_next(
                rig.vm_id,
                "the supervisor must retry after a connect failure",
            )
            .await;
        rig.assert_retained("after a connect failure").await;
        retry.send(FakeReply::Confirm).unwrap();
        rig.wait_for_close().await;
        tokio::time::timeout(Duration::from_secs(10), supervisor)
            .await
            .expect("the supervisor ends at its close")
            .unwrap();
        rig.assert_released(TerminationReason::WallClockExceeded)
            .await;
    }

    /// A helper that takes the connection and never answers: the wall clock's
    /// attempt gives up at the stop's deadline, and so does the `destroy()` that
    /// waited behind it for the gate. Both are unconfirmed stops, so everything
    /// stays, and the same call closes the row once a helper answers.
    #[tokio::test]
    async fn a_stop_that_gets_no_answer_ends_and_keeps_the_sandbox_active() {
        const DEADLINE: Duration = Duration::from_secs(2);
        let pipe = scripted_helper_pipe("no-answer");
        let mute = proxenos_ipc::Listener::bind_pipe(pipe.clone()).expect("bind");
        let rig =
            WallClockRig::with_helper(HelperClient::new(pipe.clone()).with_stop_deadline(DEADLINE))
                .await;
        let supervisor = rig.spawn_supervisor(Duration::from_millis(1), retry_slow);
        tokio::time::timeout(Duration::from_secs(10), async {
            while rig.gate.cleanup_in_progress.try_lock().is_ok() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the wall clock's attempt holds the gate");

        let destroy = |pass| {
            rig.env
                .backend
                .destroy(pass, rig.sandbox_id, "operator cleanup".into())
        };
        let error =
            tokio::time::timeout(Duration::from_secs(20), destroy(destroy_pass(&rig).await))
                .await
                .expect("neither stop waits past its deadline")
                .expect_err("nobody confirmed the stop");
        assert!(error.to_string().contains("no answer"), "{error}");
        rig.assert_retained("after two stops with no answer").await;

        supervisor.abort();
        let _ = supervisor.await;
        drop(mute);
        let mut helper = ScriptedHelper::serve(&pipe);
        let (closed, ()) = tokio::join!(
            destroy(destroy_pass(&rig).await),
            helper.answer_next(rig.vm_id, FakeReply::Confirm, "destroy asks again")
        );
        closed.expect("the confirmed destroy succeeds");
        rig.assert_released(TerminationReason::Killed { signal: 9 })
            .await;
    }

    /// future/0118: repeated enforcement closes the row exactly once, on the
    /// first confirmed stop — still ACTIVE while attempt N awaits its answer
    /// after N-1 refusals, one terminal audit, and no helper call after it.
    #[tokio::test]
    async fn repeated_hcs_wall_clock_attempts_close_the_row_once() {
        let pipe = scripted_helper_pipe("wall-clock-repeated");
        let mut helper = ScriptedHelper::serve(&pipe);
        let rig = WallClockRig::new(&pipe).await;
        let supervisor = rig.spawn_supervisor(Duration::from_millis(20), retry_fast);

        for attempt in 1..=3 {
            let answer = helper
                .hold_next(rig.vm_id, &format!("attempt {attempt}"))
                .await;
            rig.assert_retained(&format!("attempt {attempt} awaiting its answer"))
                .await;
            answer.send(FakeReply::Refuse).unwrap();
        }
        helper
            .answer_next(rig.vm_id, FakeReply::Confirm, "attempt 4")
            .await;
        rig.wait_for_close().await;
        tokio::time::timeout(Duration::from_secs(10), supervisor)
            .await
            .expect("the supervisor ends at its close")
            .unwrap();
        rig.assert_released(TerminationReason::WallClockExceeded)
            .await;
        assert_eq!(rig.events("sandbox.unexpected_termination").await, 1);
        assert_eq!(rig.events("sandbox.destroyed").await, 0);
        helper.assert_no_request(Duration::from_millis(200)).await;
    }

    /// future/0238, the supervisor's side: a sandbox that the wall clock ends
    /// while the store refuses the terminal row leaves the row ACTIVE, and one ERROR
    /// says so. The terminal event is appended all the same.
    ///
    /// Discrimination: with the write's error dropped, no ERROR is logged.
    #[tokio::test]
    async fn a_supervisors_failed_row_write_says_so() {
        let pipe = scripted_helper_pipe("wall-clock-row-refused");
        let mut helper = ScriptedHelper::serve(&pipe);
        let rig = WallClockRig::new(&pipe).await;
        crate::test_support::refuse_sandbox_row_updates(rig.env.backend.store.pool_for_test())
            .await;
        let events = Arc::new(crate::test_support::SandboxEvents::for_target(
            "proxenos_sandbox::backend",
        ));
        let _subscriber = tracing::subscriber::set_default(events.clone());
        let supervisor =
            rig.spawn_supervisor(Duration::from_millis(20), crate::test_support::row_retry);
        helper
            .answer_next(rig.vm_id, FakeReply::Confirm, "the wall clock's stop")
            .await;
        tokio::time::timeout(Duration::from_secs(10), supervisor)
            .await
            .expect("the supervisor ends at its close")
            .unwrap();
        events.await_the_last_row_write(rig.sandbox_id).await;
        assert!(
            rig.row().await.sandbox.terminated_at.is_none(),
            "row ACTIVE"
        );
        assert_eq!(rig.events("sandbox.unexpected_termination").await, 1);
    }

    /// A `create` that fails with its control loop running waits for the loop
    /// before it clears the sandbox's channel, and keeps nothing of the UVM.
    #[tokio::test]
    async fn a_failed_create_waits_for_its_loop_and_keeps_nothing() {
        let pipe = scripted_helper_pipe("failed-create-forgets");
        let rig = WallClockRig::new(&pipe).await;
        let backend = &rig.env.backend;
        let (end, told) =
            crate::test_support::LoopEnd::watch(&backend.control, None, rig.sandbox_id).await;
        let mut accept = super::super::AcceptTasks::new();
        accept.spawn(end.run());
        backend
            .forget_failed_create(accept, rig.vm_id, rig.sandbox_id)
            .await;
        assert!(told.try_recv().unwrap().channel);
        let control = &backend.control;
        assert!(control.live_control_channels.read().await.is_empty());
        assert!(control.pending_nonces.read().await.is_empty());
        assert!(backend.vm_attribution.read().await.is_empty());
    }

    /// Both closes, the supervisor's and destroy's, take the egress policy away,
    /// then wait for the accept loops, and only then clear the sandbox's channel,
    /// which the control loop stores.
    #[tokio::test]
    async fn a_close_waits_for_its_loops_before_it_clears_the_channel() {
        for by_destroy in [false, true] {
            let pipe = scripted_helper_pipe("close-waits-for-loops");
            let mut helper = ScriptedHelper::serve(&pipe);
            let rig = WallClockRig::new(&pipe).await;
            let backend = &rig.env.backend;
            let id = rig.sandbox_id;
            let egress = backend.egress.clone();
            let (end, told) =
                crate::test_support::LoopEnd::watch(&backend.control, egress, id).await;
            let mut active = backend.active_vms.write().await;
            active.get_mut(&id).unwrap().accept.spawn(end.run());
            drop(active);
            if by_destroy {
                let pass = destroy_pass(&rig).await;
                let (result, ()) = tokio::join!(
                    backend.destroy(pass, id, "test".into()),
                    helper.answer_next(rig.vm_id, FakeReply::Confirm, "destroy's stop"),
                );
                result.unwrap();
            } else {
                let supervisor =
                    rig.spawn_supervisor(Duration::from_millis(20), crate::test_support::row_retry);
                helper
                    .answer_next(rig.vm_id, FakeReply::Confirm, "the wall clock's stop")
                    .await;
                tokio::time::timeout(Duration::from_secs(10), supervisor)
                    .await
                    .expect("the supervisor ends")
                    .unwrap();
            }
            let (channel, policy) = (true, false);
            let at_the_end = crate::test_support::AtLoopEnd { channel, policy };
            assert_eq!(told.try_recv(), Ok(at_the_end), "by_destroy: {by_destroy}");
            let channels = backend.control.live_control_channels.read().await;
            assert!(channels.is_empty(), "by_destroy: {by_destroy}");
        }
    }

    /// A row that a new try writes has its terminal event in the audit log: the
    /// event that the log did not take goes first.
    #[tokio::test]
    async fn a_supervisors_late_row_waits_for_its_event() {
        for event_too in [true, false] {
            let pipe = scripted_helper_pipe("wall-clock-event-late");
            let mut helper = ScriptedHelper::serve(&pipe);
            let rig = WallClockRig::new(&pipe).await;
            let supervisor =
                rig.spawn_supervisor(Duration::from_millis(20), crate::test_support::row_retry);
            crate::test_support::a_row_waits_for_its_event(
                &rig.env.backend.store,
                &*rig.env.backend.audit,
                rig.sandbox_id,
                event_too,
                helper.answer_next(rig.vm_id, FakeReply::Confirm, "the wall clock's stop"),
            )
            .await;
            tokio::time::timeout(Duration::from_secs(10), supervisor)
                .await
                .expect("the supervisor ends after its tries")
                .unwrap();
        }
    }

    /// future/0238, the supervisor's side: a terminal row that the store
    /// refuses once is written by a new try.
    #[tokio::test]
    async fn a_supervisor_writes_a_refused_row_later() {
        let pipe = scripted_helper_pipe("wall-clock-row-late");
        let mut helper = ScriptedHelper::serve(&pipe);
        let rig = WallClockRig::new(&pipe).await;
        let store = &rig.env.backend.store;
        crate::test_support::refuse_sandbox_row_updates(store.pool_for_test()).await;
        let supervisor =
            rig.spawn_supervisor(Duration::from_millis(20), crate::test_support::row_retry);
        helper
            .answer_next(rig.vm_id, FakeReply::Confirm, "the wall clock's stop")
            .await;
        let audit = &*rig.env.backend.audit;
        let reason =
            crate::test_support::a_row_is_written_late(store, audit, &rig.gate, rig.sandbox_id)
                .await;
        assert_eq!(reason, TerminationReason::WallClockExceeded);
        tokio::time::timeout(Duration::from_secs(10), supervisor)
            .await
            .expect("the supervisor ends after its row")
            .unwrap();
    }

    /// future/0118, one terminal writer: a `destroy()` between two wall-clock
    /// attempts owns the row (`Killed { 9 }`, one `sandbox.destroyed`), and the
    /// supervisor's next attempt is the silent loser — no helper call, no
    /// `sandbox.unexpected_termination`.
    ///
    /// Pre-0118 the refused attempt had already closed the row and removed the
    /// entry, so this destroy never reached the helper.
    #[tokio::test]
    async fn destroy_after_an_unconfirmed_hcs_wall_clock_stop_owns_the_row() {
        let pipe = scripted_helper_pipe("wall-clock-then-destroy");
        let mut helper = ScriptedHelper::serve(&pipe);
        let rig = WallClockRig::new(&pipe).await;
        let supervisor = rig.spawn_supervisor(Duration::from_millis(20), retry_slow);

        helper
            .answer_next(
                rig.vm_id,
                FakeReply::Refuse,
                "the wall clock's first attempt",
            )
            .await;
        let pass = destroy_pass(&rig).await;
        let destroy = {
            let backend = Arc::clone(&rig.env.backend);
            let sandbox_id = rig.sandbox_id;
            tokio::spawn(async move {
                backend
                    .destroy(pass, sandbox_id, "operator cleanup".into())
                    .await
            })
        };
        helper
            .answer_next(
                rig.vm_id,
                FakeReply::Confirm,
                "destroy must reach the helper: the entry survived the refused attempt",
            )
            .await;
        destroy
            .await
            .unwrap()
            .expect("the confirmed destroy succeeds");
        rig.assert_released(TerminationReason::Killed { signal: 9 })
            .await;
        assert_eq!(rig.events("sandbox.destroyed").await, 1);

        // The production supervisor is not the entry's (pending) handle, so
        // destroy's abort did not reach it: its next attempt finds the claim.
        tokio::time::timeout(Duration::from_secs(10), supervisor)
            .await
            .expect("the supervisor's next attempt sees destroy's claim and ends")
            .unwrap();
        helper.assert_no_request(Duration::from_millis(200)).await;
        assert_eq!(rig.events("sandbox.unexpected_termination").await, 0);
        assert_eq!(rig.events("sandbox.destroyed").await, 1);
    }

    /// future/0238: a destroy whose terminal-row write fails after the helper
    /// confirmed the stop says so, with one ERROR, and leaves the row ACTIVE
    /// with no entry.
    #[tokio::test]
    async fn a_failed_row_write_after_a_confirmed_shutdown_says_so() {
        let pipe = scripted_helper_pipe("destroy-row-refused");
        let mut helper = ScriptedHelper::serve(&pipe);
        let rig = WallClockRig::new(&pipe).await;
        let backend = &rig.env.backend;
        crate::test_support::refuse_sandbox_row_updates(backend.store.pool_for_test()).await;
        let events = Arc::new(crate::test_support::SandboxEvents::for_target(
            "proxenos_sandbox::backend",
        ));
        let _subscriber = tracing::subscriber::set_default(events.clone());
        let pass = destroy_pass(&rig).await;
        let (result, ()) = tokio::join!(
            backend.destroy(pass, rig.sandbox_id, "test".into()),
            helper.answer_next(rig.vm_id, FakeReply::Confirm, "destroy's stop"),
        );
        let err = result.expect_err("the row write was refused").to_string();
        assert!(
            err.contains("is stopped but its terminal row could not be written"),
            "{err}"
        );
        assert_eq!(events.row_write_errors(rig.sandbox_id), 1);
        assert!(
            rig.row().await.sandbox.terminated_at.is_none(),
            "row ACTIVE"
        );
        assert!(
            !backend
                .active_vms
                .read()
                .await
                .contains_key(&rig.sandbox_id)
        );
        assert_eq!(rig.events("sandbox.destroyed").await, 0);
    }

    /// future/0238, a survivor of a degraded start: a destroy whose
    /// terminal-row write fails keeps the survivor, so the next destroy closes
    /// the row, as the error says. For a row that names no VM the error does not
    /// speak of a stop.
    #[tokio::test]
    async fn a_survivors_failed_row_write_is_closed_by_the_next_destroy() {
        for named in [true, false] {
            let pipe = scripted_helper_pipe("survivor-row-refused");
            let mut helper = ScriptedHelper::serve(&pipe);
            let rig = WallClockRig::new(&pipe).await;
            let backend = &rig.env.backend;
            drop(backend.active_vms.write().await.remove(&rig.sandbox_id));
            backend.degraded_survivors.write().await.insert(
                rig.sandbox_id,
                Arc::new(DegradedSurvivor {
                    vm_id: named.then_some(rig.vm_id),
                    cleanup_in_progress: Mutex::new(()),
                }),
            );
            let pool = backend.store.pool_for_test();
            crate::test_support::refuse_sandbox_row_updates(pool).await;
            let events = Arc::new(crate::test_support::SandboxEvents::for_target(
                "proxenos_sandbox::backend::native_windows_vm",
            ));
            let _subscriber = tracing::subscriber::set_default(events.clone());
            let pass = destroy_pass(&rig).await;
            let (result, ()) = tokio::join!(
                backend.destroy(pass.clone(), rig.sandbox_id, "first".into()),
                async {
                    if named {
                        let what = "the first destroy's stop";
                        helper
                            .answer_next(rig.vm_id, FakeReply::Confirm, what)
                            .await;
                    }
                },
            );
            let err = result.expect_err("the row write was refused").to_string();
            assert!(err.ends_with("destroy it again to close the row"), "{err}");
            assert_eq!(err.contains("is stopped"), named, "{err}");
            assert_eq!(err.contains("none was stopped"), !named, "{err}");
            assert_eq!(events.row_write_errors(rig.sandbox_id), 1);
            assert_eq!(rig.events("sandbox.destroyed").await, 0);

            crate::test_support::allow_sandbox_row_updates(pool).await;
            let (result, ()) = tokio::join!(
                backend.destroy(pass, rig.sandbox_id, "second".into()),
                async {
                    if named {
                        let what = "the second destroy's stop";
                        helper
                            .answer_next(rig.vm_id, FakeReply::Confirm, what)
                            .await;
                    }
                },
            );
            result.expect("the second destroy closes the row");
            assert_eq!(
                rig.row().await.sandbox.termination_reason,
                Some(TerminationReason::Killed { signal: 9 })
            );
            assert!(backend.degraded_survivors.read().await.is_empty());
            assert_eq!(rig.events("sandbox.destroyed").await, 1);
        }
    }

    /// future/0118, the other ordering: an unconfirmed `destroy()` claims
    /// nothing, so the wall clock that fires after it owns the row
    /// (`WallClockExceeded`, one `sandbox.unexpected_termination`, no
    /// `sandbox.destroyed`). An ordering pin: the pre-0118 code passes it too.
    #[tokio::test]
    async fn an_hcs_wall_clock_stop_after_an_unconfirmed_destroy_owns_the_row() {
        let pipe = scripted_helper_pipe("destroy-then-wall-clock");
        let mut helper = ScriptedHelper::serve(&pipe);
        let rig = WallClockRig::new(&pipe).await;

        // destroy() runs to its unconfirmed end BEFORE the supervisor exists,
        // so the helper's first request is destroy's on any host's timing.
        let pass = destroy_pass(&rig).await;
        let destroy = {
            let backend = Arc::clone(&rig.env.backend);
            let sandbox_id = rig.sandbox_id;
            tokio::spawn(async move {
                backend
                    .destroy(pass, sandbox_id, "operator cleanup".into())
                    .await
            })
        };
        helper
            .answer_next(rig.vm_id, FakeReply::Refuse, "destroy's stop")
            .await;
        destroy
            .await
            .unwrap()
            .expect_err("an unconfirmed destroy must not claim success");
        rig.assert_retained("after an unconfirmed destroy").await;

        let supervisor = rig.spawn_supervisor(Duration::from_millis(20), retry_fast);
        helper
            .answer_next(
                rig.vm_id,
                FakeReply::Confirm,
                "the wall clock after destroy",
            )
            .await;
        rig.wait_for_close().await;
        tokio::time::timeout(Duration::from_secs(10), supervisor)
            .await
            .expect("the supervisor ends at its close")
            .unwrap();
        rig.assert_released(TerminationReason::WallClockExceeded)
            .await;
        assert_eq!(rig.events("sandbox.unexpected_termination").await, 1);
        assert_eq!(rig.events("sandbox.destroyed").await, 0);
    }

    async fn destroy_pass(rig: &WallClockRig) -> CapabilityCheckPass {
        rig.env
            .capabilities
            .check(
                rig.cap.id,
                &CapabilityGrant::SandboxExec {
                    sandbox_patterns: vec!["*".into()],
                },
                CheckContext {
                    calling_task: None,
                    calling_session: Some(rig.session),
                    calling_sandbox: None,
                    operation_summary: "test.wall-clock-destroy".into(),
                },
            )
            .await
            .unwrap()
    }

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
        seed_windows_sandbox_row_with_handle(
            pool,
            sandbox,
            owner,
            session,
            authorizing_capability,
            None,
        )
        .await;
    }

    /// As above, with the `backend_handle` `create` persists
    /// (`uvm_<guid>`) — the identity reconcile needs to ask the helper
    /// to shut a survivor down.
    async fn seed_windows_sandbox_row_with_handle(
        pool: &sqlx::SqlitePool,
        sandbox: SandboxId,
        owner: UserId,
        session: SessionId,
        authorizing_capability: &str,
        backend_handle: Option<String>,
    ) {
        let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        sqlx::query(
            "INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, \
                authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, \
                created_at, label, backend_handle) \
             VALUES (?, 'native_windows_vm', 'reconcile-test-uvm', ?, ?, ?, ?, ?, 1000, ?, \
                'reconcile-test', ?)",
        )
        .bind(sandbox.0.to_string())
        .bind(owner.0.to_string())
        .bind(session.0.to_string())
        .bind(authorizing_capability)
        .bind(Vec::<u8>::new())
        .bind(Vec::<u8>::new())
        .bind(&now)
        .bind(backend_handle)
        .execute(pool)
        .await
        .unwrap();
    }

    /// What `create`'s future/0155 rollback left behind on a seeded live UVM.
    struct RollbackOutcome {
        err: SandboxError,
        /// (pending nonce, pending credentials) when the helper saw the
        /// shutdown, or `None` if it never did.
        pending_at_shutdown: Option<(bool, bool)>,
        entry_kept: bool,
        row_reason: Option<TerminationReason>,
        egress_registered: bool,
        pending_after: (bool, bool),
        terminal_events: usize,
    }

    /// Drive `roll_back_failed_append` on a UVM seeded by
    /// [`register_live_uvm`], with an egress policy registered and a pending
    /// nonce and credentials, against a helper that parks the shutdown until
    /// the test has read the pending maps, then answers `shutdown_ok`. A
    /// hermetic `create` cannot reach the append (its HvSocket bind needs a
    /// real compute system), so `create`'s call is the live leg's.
    async fn roll_back_over(shutdown_ok: bool) -> RollbackOutcome {
        use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
        use proxenos_ipc::Listener;
        use proxenos_proto::hcs_helper::{HelperRequest, HelperResponse, helper_request};

        let pipe = format!(
            r"\\.\pipe\proxenos-create-rollback-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        );
        let listener = Listener::bind_pipe(pipe.clone()).expect("bind parking helper pipe");
        let (entered_tx, mut entered_rx) = tokio::sync::mpsc::channel::<()>(1);
        let release = Arc::new(tokio::sync::Notify::new());
        let server = {
            let release = Arc::clone(&release);
            tokio::spawn(async move {
                while let Ok((_peer, mut conn)) = listener.accept().await {
                    let Ok(Some(req)) = conn.recv::<HelperRequest>().await else {
                        continue;
                    };
                    let shutdown = matches!(req.body, Some(helper_request::Body::Shutdown(_)));
                    if shutdown {
                        let _ = entered_tx.send(()).await;
                        release.notified().await;
                    }
                    let ok = !shutdown || shutdown_ok;
                    let _ = conn
                        .send(&HelperResponse {
                            request_id: req.request_id,
                            ok,
                            error: if ok { String::new() } else { "injected".into() },
                            shares_added: None,
                        })
                        .await;
                }
            })
        };

        let tmp = TempDir::new().unwrap();
        let env = test_env_inner(&tmp, Some(HelperClient::new(pipe)), true).await;
        let egress = env
            .egress
            .clone()
            .expect("the fixture wires an egress proxy");
        let (user, session) = seed_user_session(&env.pool).await;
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
        let cap = env
            .capabilities
            .issue(
                CapabilityGrant::NetworkPolicy(policy.clone()),
                CapabilityBinding::Session(session),
                user,
                session,
                None,
                "create-rollback-test".into(),
            )
            .await
            .unwrap();
        let sandbox_id = SandboxId(Uuid::new_v4());
        let vm_id = Guid::from_bytes(*Uuid::new_v4().as_bytes());
        register_live_uvm(
            &env,
            sandbox_id,
            vm_id,
            user,
            session,
            &cap.id.0.to_string(),
        )
        .await;
        egress
            .register_sandbox_policy(
                sandbox_id,
                policy,
                crate::EgressCapabilities {
                    network_policy: Some(cap.id),
                    ssh_dial: None,
                },
                user,
                session,
                None,
                crate::egress::EgressNotice::slot().0,
            )
            .await;
        let control = &env.backend.control;
        control
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, [9u8; 32]);
        control.pending_credentials.write().await.insert(
            sandbox_id,
            PendingCredentials {
                owning_task: None,
                entries: vec![],
            },
        );
        let pending = |backend: Arc<NativeWindowsVmBackend>| async move {
            (
                backend
                    .control
                    .pending_nonces
                    .read()
                    .await
                    .contains_key(&sandbox_id),
                backend
                    .control
                    .pending_credentials
                    .read()
                    .await
                    .contains_key(&sandbox_id),
            )
        };

        let rollback = {
            let backend = Arc::clone(&env.backend);
            tokio::spawn(
                async move { backend.roll_back_failed_append(sandbox_id, "refused").await },
            )
        };
        let pending_at_shutdown =
            match tokio::time::timeout(Duration::from_secs(10), entered_rx.recv()).await {
                Ok(Some(())) => Some(pending(Arc::clone(&env.backend)).await),
                _ => None,
            };
        release.notify_one();
        let err = tokio::time::timeout(Duration::from_secs(10), rollback)
            .await
            .expect("the rollback returns")
            .unwrap();
        server.abort();

        let row_reason = SandboxStore::new(env.pool.clone())
            .get_sandbox(sandbox_id)
            .await
            .unwrap()
            .expect("the row")
            .sandbox
            .termination_reason;
        let terminal_events = env
            .backend
            .audit
            .query(AuditQuery::default())
            .await
            .unwrap()
            .into_iter()
            .filter(|e| {
                matches!(
                    e.event_kind.as_str(),
                    "sandbox.destroyed" | "sandbox.unexpected_termination"
                )
            })
            .count();
        RollbackOutcome {
            err,
            pending_at_shutdown,
            entry_kept: env
                .backend
                .active_vms
                .read()
                .await
                .contains_key(&sandbox_id),
            row_reason,
            egress_registered: egress.is_registered(sandbox_id).await,
            pending_after: pending(Arc::clone(&env.backend)).await,
            terminal_events,
        }
    }

    /// future/0155 (#701's arm): a confirmed shutdown closes the row
    /// `Killed { 9 }` and drops the entry; egress is released; nothing
    /// terminal is appended; the caller reads the bare audit error.
    #[tokio::test]
    async fn a_confirmed_create_rollback_closes_the_row_and_releases_egress() {
        let out = roll_back_over(true).await;
        assert_eq!(out.err.to_string(), "backend error: audit append: refused");
        assert_eq!(
            out.row_reason,
            Some(TerminationReason::Killed { signal: 9 })
        );
        assert!(!out.entry_kept);
        assert!(
            !out.egress_registered,
            "a sandbox nobody holds keeps no network"
        );
        assert_eq!(out.pending_after, (false, false));
        assert_eq!(out.terminal_events, 0);
    }

    /// future/0155 + the #773 shape: a shutdown the helper does not confirm
    /// claims nothing. The row and entry stay ACTIVE (for the wall clock, a
    /// destroy or the next start's reconcile), egress is released, and the
    /// nonce and credentials were already forfeited when the helper was asked
    /// to stop; the caller is told the sandbox may still be running.
    #[tokio::test]
    async fn an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_shutdown() {
        let out = roll_back_over(false).await;
        assert_eq!(
            out.pending_at_shutdown,
            Some((false, false)),
            "the shutdown must be asked with the nonce and credentials already forfeited"
        );
        assert!(
            out.err.to_string().contains("may still be running"),
            "{}",
            out.err
        );
        assert!(
            out.entry_kept,
            "the entry stays for the wall clock and destroy"
        );
        assert_eq!(out.row_reason, None, "row ACTIVE");
        assert!(!out.egress_registered);
        assert_eq!(out.pending_after, (false, false));
        assert_eq!(out.terminal_events, 0);
    }
}
