// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`SandboxRegistryImpl`] — milestone 4.7 composition of the host-OS
//! native backend behind the [`SandboxRegistry`] trait.
//!
//! The per-target native backends are `cfg`-mutually-exclusive
//! (`NativeLinuxBackend` on Linux, `NativeMacOsVmBackend` on macOS —
//! plain text since each type exists only on its own target), so the
//! registry holds the host-OS backend behind a per-target type
//! alias rather than a
//! `dyn` operations trait — trait-object dispatch would buy nothing
//! and would force the macOS backend off its `self: &Arc<Self>`
//! `create` receiver. Per CLAUDE.md "no premature abstraction".
//!
//! byzantion/8.1 (ADR 0023) makes Linux the FIRST runtime two-backend
//! target: beside the youki `native` backend, an `Option`al
//! `FirecrackerBackend` (absent when the daemon's startup probe finds
//! no KVM / no pinned binary) carries the separate-kernel tier.
//! Composition stays kind-keyed `match` dispatch at the call sites —
//! both backends are concrete types, no `dyn`, per the PRD's ledger 3
//! (revisit trigger: a third same-target backend).
//!
//! This module is gated to `any(target_os = "linux", target_os =
//! "macos")`; a hypothetical port without a native backend gets no
//! registry (the daemon holds `None` for it on such ports).
//! The WASM component host (`docs/future/0017`) is deferred: `invoke_wasm`
//! and a `Wasm` create request both return [`SandboxError::FeatureUnsupported`].

use crate::attach::{AttachCommand, AttachSession};
use crate::attribution::Attribution;
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecStop, ExecutionReport, Signal};
use crate::registry::SandboxRegistry;
use crate::sandbox::{Sandbox, SandboxKind};
use crate::spec::{SandboxKindRequest, SandboxSpec};
use crate::store::{NetworkConnectionRow, SandboxStore};
use async_trait::async_trait;
use proxenos_capabilities::CapabilityCheckPass;
use proxenos_types::{SandboxId, SessionId, TaskId, UserId};
use std::sync::Arc;

#[cfg(target_os = "linux")]
use crate::backend::NativeLinuxBackend as NativeBackend;
#[cfg(target_os = "macos")]
use crate::backend::NativeMacOsVmBackend as NativeBackend;
#[cfg(target_os = "windows")]
use crate::backend::NativeWindowsVmBackend as NativeBackend;

/// The concrete [`SandboxKind`] of this host's native backend, used for the
/// [`SandboxError::KindMismatch`] `expected` field.
#[cfg(target_os = "linux")]
const HOST_NATIVE_KIND: SandboxKind = SandboxKind::NativeLinux;
#[cfg(target_os = "macos")]
const HOST_NATIVE_KIND: SandboxKind = SandboxKind::NativeMacOsVm;
#[cfg(target_os = "windows")]
const HOST_NATIVE_KIND: SandboxKind = SandboxKind::NativeWindowsVm;

/// The single [`SandboxRegistry`] implementation: kind-based dispatch
/// over the host-OS native backend, `get`/`list` over the shared
/// [`SandboxStore`], and peer attribution over the shared
/// [`Attribution`] (the same instance the backend registers PIDs
/// into).
///
/// Startup reconciliation is **not** on this surface — the daemon
/// calls the backend's `reconcile_at_startup` directly before the
/// registry is consulted (the orphan-all logic lives in the backend).
#[derive(Debug)]
pub struct SandboxRegistryImpl {
    native: Arc<NativeBackend>,
    /// The separate-kernel tier (byzantion/8.1): present iff the
    /// daemon's startup probe passed AND guest artifacts resolved.
    /// `None` = the tier is absent and `NativeVm` requests refuse
    /// `unavailable` (never a silent container downgrade — ledger 4).
    #[cfg(target_os = "linux")]
    vm: Option<Arc<crate::backend::FirecrackerBackend>>,
    /// The probe finding when the tier is absent, threaded into the
    /// refusal so the error names the missing prerequisite.
    #[cfg(target_os = "linux")]
    vm_absent_reason: Option<String>,
    /// The container-tier opt-in (release-readiness T7f, ADR 0038). `None`
    /// until the daemon wiring states it, and `None` refuses exactly as an
    /// unset key does: a registry nobody configured never reaches the shared
    /// kernel.
    #[cfg(target_os = "linux")]
    container_opt_in: Option<ContainerOptIn>,
    store: SandboxStore,
    attribution: Arc<Attribution>,
}

impl SandboxRegistryImpl {
    /// Compose a registry over the host-OS `native` backend, a
    /// `store` cloned from the same pool the backend uses, and the
    /// **same** `attribution` the backend registers sandbox PIDs into.
    /// On Linux the micro-VM tier starts absent; the daemon wiring
    /// adds it via `with_firecracker` (cfg-gated with the tier, so no
    /// doc link on non-Linux builds) when the probe passes.
    pub fn new(
        native: Arc<NativeBackend>,
        store: SandboxStore,
        attribution: Arc<Attribution>,
    ) -> Self {
        Self {
            native,
            #[cfg(target_os = "linux")]
            vm: None,
            #[cfg(target_os = "linux")]
            vm_absent_reason: None,
            #[cfg(target_os = "linux")]
            container_opt_in: None,
            store,
            attribution,
        }
    }

    /// Offer the separate-kernel tier: `SandboxKindRequest::NativeVm`
    /// dispatches to this backend (byzantion/8.1).
    #[cfg(target_os = "linux")]
    pub fn with_firecracker(mut self, vm: Arc<crate::backend::FirecrackerBackend>) -> Self {
        self.vm = Some(vm);
        self
    }

    /// Record WHY the tier is absent (the probe finding), so the
    /// `TierUnavailable` refusal names the missing prerequisite
    /// instead of a generic pointer at the doctor.
    #[cfg(target_os = "linux")]
    pub fn with_vm_tier_absent_reason(mut self, reason: String) -> Self {
        self.vm_absent_reason = Some(reason);
        self
    }

    /// State the container-tier opt-in: `[sandbox] allow_container` as the
    /// daemon resolved it, and the config file it lives in (named by every
    /// refusal, so the fix is one edit away).
    #[cfg(target_os = "linux")]
    pub fn with_container_tier(mut self, opt_in: ContainerOptIn) -> Self {
        self.container_opt_in = Some(opt_in);
        self
    }

    /// The `TierUnavailable` refusal text (ledger 4: names the
    /// missing prerequisite + the remedy).
    #[cfg(target_os = "linux")]
    fn vm_absent_message(&self) -> String {
        vm_absent_message(
            self.vm_absent_reason.as_deref(),
            self.container_opt_in.as_ref(),
            self.native.state_dir_fits_sockets(),
        )
    }

    /// Honor the trait's documented `KindMismatch` contract before
    /// delegating to a native backend that only knows native
    /// sandboxes: look the row up, return [`SandboxError::NotFound`]
    /// for unknown ids and [`SandboxError::KindMismatch`] for WASM
    /// sandboxes. (Unreachable until 4.6 can create WASM rows; wired
    /// now so the registry is the layer that discriminates kind.)
    /// Returns the row's kind so the Linux call sites can route
    /// between the two resident backends (byzantion/8.1).
    async fn ensure_native(
        &self,
        sandbox_id: SandboxId,
        operation: &'static str,
    ) -> Result<SandboxKind, SandboxError> {
        match self.store.get_sandbox(sandbox_id).await? {
            None => Err(SandboxError::NotFound),
            Some(record) => match record.sandbox.kind {
                kind @ (SandboxKind::NativeLinux
                | SandboxKind::NativeLinuxVm
                | SandboxKind::NativeMacOsVm
                | SandboxKind::NativeWindowsVm) => Ok(kind),
                SandboxKind::WasmInstance => Err(SandboxError::KindMismatch {
                    operation,
                    expected: HOST_NATIVE_KIND,
                    actual: SandboxKind::WasmInstance,
                }),
            },
        }
    }
}

/// The platform door for the SSH-agent directive (gortyn/3.3 P3-30d):
/// `Mount::AgentSocket` is refused here, before any backend sees the spec,
/// on the ONE platform that has no agent transport — Windows HCS — with
/// the same text the codec translator answers. Linux and macOS admit it
/// to their backends, where each tier's own create-time gate decides
/// (a wired sink with an upstream + a resolved presence capability, else
/// `unavailable`). Pure over the mounts, so the table pins each lane's
/// own arm. `None` means "not this door's business".
///
/// The refusal/admission table (P3-30e) is four pins, one per door: this
/// door's Windows-only refusal
/// (`agent_socket_platform_door_refuses_on_windows_only`, the refusal arm
/// exercised on the Windows lane, the admission on Linux and macOS); the
/// codec translator's refusal
/// (`codec::tests::translate_windows_mounts_refuses_the_agent_socket_directive_verbatim`,
/// every lane); the AVF admission
/// (`backend::native_macos_vm::tests::avf_agent_gate_table`, the resolved
/// directive on an available sink opens a scope and installs 52007); and
/// the Firecracker admission
/// (`integration::firecracker::create_binds_the_agent_mux_iff_the_directive`,
/// the same directive binds `v.sock_52007` before start). HCS is the
/// one tier that refuses typed, and it does so at two doors.
pub(crate) fn agent_socket_refused_by_platform(mounts: &[crate::Mount]) -> Option<SandboxError> {
    let requested = mounts
        .iter()
        .any(|mount| matches!(mount, crate::Mount::AgentSocket { .. }));
    (requested && cfg!(target_os = "windows")).then(|| {
        SandboxError::FeatureUnsupported(crate::codec::WINDOWS_AGENT_SOCKET_REFUSAL.into())
    })
}

/// The text a backend that attaches no harness image answers one with.
pub(crate) const HARNESS_IMAGE_NOT_ATTACHED: &str =
    "a harness image attaches only on the Linux micro-VM and Windows HCS tiers";

/// The platform door for [`crate::Mount::HarnessImage`] (release-readiness
/// harness image): admitted on the tiers that attach one — Linux `NativeVm`
/// (Firecracker) and Windows HCS, both kinds — and refused typed everywhere
/// else (the Linux container, macOS AVF while `AVF_HARNESS_IMAGE` is off,
/// WASM), so no backend can drop one silently. Parametrized on the platform so every arm
/// unit-tests on every lane. `recipe_launch` never produces one off those
/// tiers (`launch_realization`); this is the create core's own answer.
pub(crate) fn harness_image_refused_by_platform(
    mounts: &[crate::Mount],
    linux: bool,
    windows: bool,
    kind: SandboxKindRequest,
) -> Option<SandboxError> {
    harness_image_door(crate::spec::AVF_HARNESS_IMAGE, mounts, linux, windows, kind)
}

/// [`harness_image_refused_by_platform`] with the AVF switch as an argument,
/// so the macOS row is pinned in both positions while the switch is off
/// (the operator's D3 ruling, 2026-10-20).
fn harness_image_door(
    avf_image: bool,
    mounts: &[crate::Mount],
    linux: bool,
    windows: bool,
    kind: SandboxKindRequest,
) -> Option<SandboxError> {
    let requested = mounts
        .iter()
        .any(|mount| matches!(mount, crate::Mount::HarnessImage { .. }));
    let macos_image = avf_image && !linux && !windows;
    let attaches = match kind {
        SandboxKindRequest::NativeVm => linux || windows || macos_image,
        SandboxKindRequest::Native => windows || macos_image,
        _ => false,
    };
    (requested && !attaches)
        .then(|| SandboxError::FeatureUnsupported(HARNESS_IMAGE_NOT_ATTACHED.into()))
}

/// The text the Windows door answers a fleet-seat destination with
/// (gortyn/5.1 P5-9). Pinned verbatim by the registry table below.
pub(crate) const WINDOWS_MESH_DESTINATION_REFUSAL: &str =
    "fleet-seat (.mesh) destinations are not available on the Windows backend";

/// The platform door for fleet-seat destinations (gortyn/5.1 P5-9), the
/// sibling of [`agent_socket_refused_by_platform`]: a `DnsAllowList` policy
/// declaring ANY `.mesh` row is refused on Windows HCS, typed at create and
/// never a runtime 502. HCS registers the egress policy and its HvSocket
/// loop runs the shared `serve`, so without this door the proxy's `.mesh`
/// branch would be reachable from a tier with no fleet-SSH parity (the
/// Windows fleet-SSH candidate's fourth gap). Every other tier admits the
/// declaration here; the kernel's gates decide (recipe-only, posture `on`).
///
/// On the recipe path the `SshDial` is minted before this fires — harmless:
/// it is session-bound, the tag-28 precedent.
pub(crate) fn mesh_destination_refused_by_platform(
    networking: &crate::NetworkingMode,
) -> Option<SandboxError> {
    let declared = matches!(
        networking,
        crate::NetworkingMode::DnsAllowList(policy) if policy.declares_mesh()
    );
    (declared && cfg!(target_os = "windows"))
        .then(|| SandboxError::FeatureUnsupported(WINDOWS_MESH_DESTINATION_REFUSAL.into()))
}

/// What a user reads when a sandbox asks for the computer's own network.
/// Pinned verbatim by `host_networking_is_refused_at_the_door`.
const HOST_NETWORK_REFUSAL: &str = "a sandbox cannot use this computer's own network. \
     Name the hosts that it may reach in its network policy instead.";

/// The door for host networking, on every platform and tier. No backend gives
/// a sandbox the host's network; a VM backend would take the request and start
/// a sandbox without any.
fn host_network_refused(networking: &crate::NetworkingMode) -> Option<SandboxError> {
    matches!(networking, crate::NetworkingMode::Host)
        .then(|| SandboxError::FeatureUnsupported(HOST_NETWORK_REFUSAL.into()))
}

/// The container-tier opt-in as the daemon resolved it (release-readiness
/// T7f, ADR 0038): `[sandbox] allow_container` and the file that holds it.
#[derive(Debug, Clone)]
pub struct ContainerOptIn {
    /// `allow_container = true` was set.
    pub allowed: bool,
    /// `<state_dir>/config.toml`, named in every refusal.
    pub config_path: std::path::PathBuf,
}

/// The key, spelled as the operator writes it.
const OPT_IN_KEY: &str = "`allow_container = true` under `[sandbox]`";

/// What a container request is told on macOS and Windows (words the operator
/// approved, 2026-12-22).
const NO_CONTAINER_TIER: &str = "this computer has no container tier: on macOS and Windows \
     every sandbox runs virtualized. For a recipe, turn on Require virtualized in the app's \
     recipe editor and save, or register it again with `--tier virtualized`; for a raw create, \
     use `--kind native-vm`. A recipe saved without a tier by an earlier version counts as a \
     container recipe";

/// The `Native` create gate, for the registry and for `recipe_launch`'s
/// pre-mint refusal: on Linux `Ok` iff the opt-in is stated AND set, elsewhere
/// never, since macOS and Windows have no container tier to opt into. Takes
/// the platform as an argument, so its table runs on every lane.
pub fn container_gate(linux: bool, opt_in: Option<&ContainerOptIn>) -> Result<(), SandboxError> {
    if !linux {
        return Err(SandboxError::TierUnavailable(NO_CONTAINER_TIER.into()));
    }
    if opt_in.is_some_and(|o| o.allowed) {
        return Ok(());
    }
    Err(SandboxError::TierUnavailable(format!(
        "the container tier is off on this daemon: it runs sandboxes on the host's \
         shared kernel and must be opted into. Request the virtualized tier instead \
         (`--tier virtualized` for a recipe, `--kind native-vm` for a raw create), or \
         set {OPT_IN_KEY} in {} and restart proxd",
        config_path_shown(opt_in)
    )))
}

/// The no-VM refusal (byzantion/8.1 ledger 4: the probe finding + the
/// remedy), plus where the container tier stands, since on a host without
/// the VM tier it is the only other one. `container_fits` is false on a state
/// directory too long for any container's sockets: that tier would refuse
/// too, so the text does not send the caller there.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn vm_absent_message(
    reason: Option<&str>,
    opt_in: Option<&ContainerOptIn>,
    container_fits: bool,
) -> String {
    let head = match reason {
        Some(r) => format!("the virtualized (micro-VM) tier is not offered by this daemon: {r}"),
        None => "the virtualized (micro-VM) tier is not offered by this daemon; \
                 see `proxenos-doctor virtualization` for the prerequisites"
            .to_string(),
    };
    if !container_fits {
        // The state directory's own reason already ends its sentence.
        format!("{}.", head.trim_end_matches('.'))
    } else if opt_in.is_some_and(|o| o.allowed) {
        format!(
            "{head}. The container tier is enabled here: request `--tier container` for a \
             recipe, `--kind native` for a raw create"
        )
    } else {
        format!(
            "{head}. The container tier (the host's shared kernel) is opt-in: set \
             {OPT_IN_KEY} in {}, restart proxd, and request `--tier container` for a \
             recipe, `--kind native` for a raw create",
            config_path_shown(opt_in)
        )
    }
}

fn config_path_shown(opt_in: Option<&ContainerOptIn>) -> String {
    opt_in.map_or_else(
        || "the daemon's `<state_dir>/config.toml`".to_string(),
        |o| o.config_path.display().to_string(),
    )
}

#[async_trait]
impl SandboxRegistry for SandboxRegistryImpl {
    async fn create(
        &self,
        pass: CapabilityCheckPass,
        spec: SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
        egress: crate::EgressCapabilities,
    ) -> Result<Sandbox, SandboxError> {
        // The ONE create door every backend shares: a guest mount path that
        // would split a Landlock list or forge a kernel-command-line token is
        // refused here, before dispatch and before any tier lookup, so the
        // answer is the spec's on every host (the backends re-check).
        crate::backend::validate_guest_mount_paths(&spec.mounts)?;
        if let Some(refusal) = agent_socket_refused_by_platform(&spec.mounts) {
            return Err(refusal);
        }
        if let Some(refusal) = host_network_refused(&spec.networking) {
            return Err(refusal);
        }
        if let Some(refusal) = mesh_destination_refused_by_platform(&spec.networking) {
            return Err(refusal);
        }
        if let Some(refusal) = harness_image_refused_by_platform(
            &spec.mounts,
            cfg!(target_os = "linux"),
            cfg!(target_os = "windows"),
            spec.kind_requested,
        ) {
            return Err(refusal);
        }
        match spec.kind_requested {
            // release-readiness T7f (ADR 0038): `Native` is the Linux
            // container tier, which shares the host kernel, and it is opt-in;
            // macOS and Windows have none and refuse it (t7/13). Only create
            // is gated — exec, attach, destroy and list on an
            // existing container row are untouched — and the refusal is never
            // a silent upgrade to the VM tier. The capability checks already
            // ran: the pass this create holds was built before the call.
            SandboxKindRequest::Native => {
                #[cfg(target_os = "linux")]
                let opt_in = self.container_opt_in.as_ref();
                #[cfg(not(target_os = "linux"))]
                let opt_in = None;
                container_gate(cfg!(target_os = "linux"), opt_in)?;
                self.native
                    .create(pass, spec, owner, owning_task, by_session, egress)
                    .await
            }
            // The separate-kernel floor (byzantion/8.1, ADR 0023). On
            // macOS/Windows the native backend IS a per-sandbox VM, so
            // the floor is met. On Linux the floor requires the Firecracker
            // backend; a tier-less daemon refuses with the typed
            // `TierUnavailable` naming the probe finding — never a
            // silent container downgrade.
            SandboxKindRequest::NativeVm => {
                #[cfg(not(target_os = "linux"))]
                {
                    self.native
                        .create(pass, spec, owner, owning_task, by_session, egress)
                        .await
                }
                #[cfg(target_os = "linux")]
                {
                    match &self.vm {
                        Some(vm) => {
                            vm.create(pass, spec, owner, owning_task, by_session, egress)
                                .await
                        }
                        None => Err(SandboxError::TierUnavailable(self.vm_absent_message())),
                    }
                }
            }
            // future/0017: component host, not a process-trait backend.
            SandboxKindRequest::Wasm => Err(SandboxError::FeatureUnsupported(
                "wasm sandbox backend is deferred to milestone 4.6".into(),
            )),
        }
    }

    async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError> {
        self.exec_in_until(pass, sandbox_id, command, ExecStop::new())
            .await
    }

    async fn exec_in_until(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
        stop: ExecStop,
    ) -> Result<ExecutionReport, SandboxError> {
        let _kind = self.ensure_native(sandbox_id, "exec_in").await?;
        // byzantion/8.1: kind-keyed routing between the two resident
        // Linux backends. A `NativeLinuxVm` row on a tier-less daemon
        // has no live channel by construction (the startup reconcile ends
        // its VMM, also where it could not close the row), so `NotFound`
        // is the honest answer there.
        #[cfg(target_os = "linux")]
        if _kind == SandboxKind::NativeLinuxVm {
            return match &self.vm {
                Some(vm) => vm.exec_in_until(pass, sandbox_id, command, stop).await,
                None => Err(SandboxError::NotFound),
            };
        }
        self.native
            .exec_in_until(pass, sandbox_id, command, stop)
            .await
    }

    async fn attach_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: AttachCommand,
    ) -> Result<AttachSession, SandboxError> {
        let _kind = self.ensure_native(sandbox_id, "attach_in").await?;
        #[cfg(target_os = "linux")]
        if _kind == SandboxKind::NativeLinuxVm {
            return match &self.vm {
                Some(vm) => vm.attach_in(pass, sandbox_id, command).await,
                None => Err(SandboxError::NotFound),
            };
        }
        self.native.attach_in(pass, sandbox_id, command).await
    }

    async fn invoke_wasm(
        &self,
        _pass: CapabilityCheckPass,
        _sandbox_id: SandboxId,
        _function: &str,
        _input: &[u8],
    ) -> Result<Vec<u8>, SandboxError> {
        // future/0017: invoke surface for the component host.
        Err(SandboxError::FeatureUnsupported(
            "wasm sandbox backend is deferred to milestone 4.6".into(),
        ))
    }

    async fn signal(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        signal: Signal,
    ) -> Result<(), SandboxError> {
        let _kind = self.ensure_native(sandbox_id, "signal").await?;
        #[cfg(target_os = "linux")]
        if _kind == SandboxKind::NativeLinuxVm {
            return match &self.vm {
                Some(vm) => vm.signal(pass, sandbox_id, signal).await,
                None => Err(SandboxError::NotFound),
            };
        }
        self.native.signal(pass, sandbox_id, signal).await
    }

    async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        // Kind-agnostic + idempotent per the trait contract; unknown
        // rows delegate to the host backend, which no-ops. On Linux a
        // `NativeLinuxVm` row routes to the Firecracker backend
        // (byzantion/8.1). The startup reconcile closes the rows of its
        // kind with or without the tier, so on a tier-less daemon a closed
        // row keeps the idempotent Ok(()). A row that is still ACTIVE there
        // is one the reconcile could not close: nothing here can stop or
        // observe its VMM, so that is an error, never a success.
        #[cfg(target_os = "linux")]
        if let Some(record) = self.store.get_sandbox(sandbox_id).await?
            && record.sandbox.kind == SandboxKind::NativeLinuxVm
        {
            return match &self.vm {
                Some(vm) => vm.destroy(pass, sandbox_id, reason).await,
                None if record.sandbox.terminated_at.is_some() => Ok(()),
                None => Err(SandboxError::TierUnavailable(format!(
                    "sandbox {sandbox_id} is still listed as active, and without the \
                     micro-VM tier ({}) this daemon cannot stop it; restart proxd, which \
                     ends it at startup",
                    self.vm_absent_reason.as_deref().unwrap_or("not offered")
                ))),
            };
        }
        self.native.destroy(pass, sandbox_id, reason).await
    }

    async fn get(&self, id: SandboxId) -> Result<Option<Sandbox>, SandboxError> {
        Ok(self.store.get_sandbox(id).await?.map(|r| r.sandbox))
    }

    async fn list(
        &self,
        owner: UserId,
        include_terminated: bool,
    ) -> Result<Vec<Sandbox>, SandboxError> {
        Ok(self
            .store
            .list_sandboxes(owner, include_terminated)
            .await?
            .into_iter()
            .map(|r| r.sandbox)
            .collect())
    }

    async fn attribute_connection(&self, pid: i32) -> Option<SandboxId> {
        self.attribution.lookup_pid(pid).await
    }

    async fn attribute_connection_vsock(&self, cid: u32) -> Option<SandboxId> {
        // The youki backend attributes by PID and never populates the
        // vsock map; since byzantion/8.1 the Firecracker backend
        // registers CIDs here, so this returns `Some` on Linux for
        // the first time (the ADR 0023 prediction — no trait change).
        self.attribution.lookup_vsock(cid).await
    }

    async fn list_recent_network_events(
        &self,
        owner: UserId,
        sandbox_filter: Option<SandboxId>,
        after_event_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<NetworkConnectionRow>, SandboxError> {
        self.store
            .list_recent_network_events(owner, sandbox_filter, after_event_id, limit)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mount;

    /// release-readiness harness image: the create core admits a
    /// `HarnessImage` only on the tiers that attach one (Firecracker; HCS,
    /// both kinds) and refuses it typed everywhere else, so no backend can
    /// drop one silently. Every platform row runs on every lane.
    #[test]
    fn harness_image_platform_door_admits_firecracker_and_hcs_only() {
        use SandboxKindRequest::{Native, NativeVm, Wasm};
        let with = [Mount::HarnessImage {
            image: "/c/rid/harness_image".into(),
            guest: "/harness".into(),
        }];
        // (linux, windows, kind) → admitted
        let cases = [
            (true, false, NativeVm, true),
            (true, false, Native, false),
            (true, false, Wasm, false),
            (false, true, NativeVm, true),
            (false, true, Native, true),
            (false, true, Wasm, false),
            (false, false, NativeVm, false),
            (false, false, Native, false),
        ];
        for (linux, windows, kind, admitted) in cases {
            let verdict = harness_image_refused_by_platform(&with, linux, windows, kind);
            match verdict {
                None => assert!(admitted, "linux={linux} windows={windows} {kind:?}"),
                Some(SandboxError::FeatureUnsupported(text)) => {
                    assert!(!admitted, "linux={linux} windows={windows} {kind:?}");
                    assert_eq!(text, HARNESS_IMAGE_NOT_ATTACHED);
                }
                Some(other) => panic!("expected FeatureUnsupported, got {other:?}"),
            }
            assert!(
                harness_image_refused_by_platform(&[Mount::DaemonSocket], linux, windows, kind)
                    .is_none(),
                "a spec without an image is never this door's business"
            );
        }
    }

    /// The AVF arm of the door: refused while the switch is off (the
    /// operator's D3 ruling), admitted on both macOS kinds once it is on, and
    /// no other platform's arm moves with it.
    #[test]
    fn harness_image_platform_door_admits_avf_only_with_its_switch() {
        use SandboxKindRequest::{Native, NativeVm, Wasm};
        let with = [Mount::HarnessImage {
            image: "/c/rid/harness_image".into(),
            guest: "/harness".into(),
        }];
        for kind in [Native, NativeVm] {
            assert!(harness_image_door(false, &with, false, false, kind).is_some());
            assert!(harness_image_door(true, &with, false, false, kind).is_none());
        }
        assert!(harness_image_door(true, &with, false, false, Wasm).is_some());
        for (linux, windows) in [(true, false), (false, true)] {
            for kind in [Native, NativeVm, Wasm] {
                assert_eq!(
                    harness_image_door(true, &with, linux, windows, kind).is_some(),
                    harness_image_door(false, &with, linux, windows, kind).is_some(),
                    "linux={linux} windows={windows} {kind:?}"
                );
            }
        }
    }

    fn opt_in(allowed: bool) -> ContainerOptIn {
        ContainerOptIn {
            allowed,
            config_path: "/state/config.toml".into(),
        }
    }

    /// release-readiness T7f: without the opt-in a `Native` create refuses
    /// `TierUnavailable` (`unavailable` on the wire) — and so does a registry
    /// the daemon never configured. The text names the key, the file and the
    /// virtualized alternative.
    #[test]
    fn a_native_create_refuses_typed_without_the_opt_in() {
        for (case, gate) in [("key unset", Some(opt_in(false))), ("never stated", None)] {
            let Err(SandboxError::TierUnavailable(text)) = container_gate(true, gate.as_ref())
            else {
                panic!("{case}: the gate must refuse TierUnavailable");
            };
            for needle in [
                "`allow_container = true` under `[sandbox]`",
                "--tier virtualized",
                "--kind native-vm",
                "restart proxd",
            ] {
                assert!(
                    text.contains(needle),
                    "{case}: {needle:?} missing from {text:?}"
                );
            }
            let path = if gate.is_some() {
                "/state/config.toml"
            } else {
                "`<state_dir>/config.toml`"
            };
            assert!(
                text.contains(path),
                "{case}: {path:?} missing from {text:?}"
            );
        }
    }

    #[test]
    fn the_opt_in_restores_the_container_tier() {
        assert!(container_gate(true, Some(&opt_in(true))).is_ok());
    }

    /// owed/release-readiness/t7/13: off Linux the gate refuses whatever the
    /// key says, in the approved words, and never names a key that would
    /// change nothing.
    #[test]
    fn off_linux_a_native_create_refuses_whatever_the_key_says() {
        for gate in [None, Some(opt_in(false)), Some(opt_in(true))] {
            let Err(SandboxError::TierUnavailable(text)) = container_gate(false, gate.as_ref())
            else {
                panic!("{gate:?}: the gate must refuse TierUnavailable");
            };
            assert_eq!(
                text,
                "this computer has no container tier: on macOS and Windows every sandbox runs \
                 virtualized. For a recipe, turn on Require virtualized in the app's recipe \
                 editor and save, or register it again with `--tier virtualized`; for a raw \
                 create, use `--kind native-vm`. A recipe saved without a tier by an earlier \
                 version counts as a container recipe",
                "{gate:?}"
            );
        }
    }

    /// A host without the VM tier names the opt-in when it is off, and the
    /// enabled container tier when it is on — the probe finding first either
    /// way.
    #[test]
    fn a_tierless_refusal_names_the_opt_in() {
        let off = vm_absent_message(Some("no /dev/kvm"), Some(&opt_in(false)), true);
        assert!(off.starts_with(
            "the virtualized (micro-VM) tier is not offered by this daemon: no /dev/kvm"
        ));
        for needle in [
            "`allow_container = true` under `[sandbox]`",
            "/state/config.toml",
            "`--tier container` for a recipe",
            "`--kind native` for a raw create",
        ] {
            assert!(off.contains(needle), "{needle:?} missing from {off:?}");
        }
        let on = vm_absent_message(None, Some(&opt_in(true)), true);
        assert!(on.contains("proxenos-doctor virtualization"), "{on:?}");
        assert!(
            on.contains("enabled here: request `--tier container` for a recipe"),
            "{on:?}"
        );
        assert!(on.contains("`--kind native` for a raw create"), "{on:?}");
        assert!(!on.contains("allow_container"), "{on:?}");
    }

    /// owed/release-readiness/t7/07: on a state directory too long for any
    /// container, the refusal does not send the caller to that tier, opted in
    /// or not, and ends in one full stop whether or not the reason has its own.
    #[test]
    fn a_tierless_refusal_never_offers_a_container_that_cannot_be_created() {
        for allowed in [false, true] {
            for reason in [
                "Fix: start proxd with a shorter --state-dir.",
                "no /dev/kvm",
            ] {
                let text = vm_absent_message(Some(reason), Some(&opt_in(allowed)), false);
                assert_eq!(
                    text,
                    format!(
                        "the virtualized (micro-VM) tier is not offered by this daemon: {}.",
                        reason.trim_end_matches('.')
                    ),
                    "allow_container {allowed}"
                );
            }
        }
    }

    /// gortyn/3.3 P3-30d: the registry's platform door is Windows-only.
    /// One table, every lane: on Windows the directive is refused with the
    /// codec's verbatim text; on Linux and macOS it passes to the backend;
    /// a spec without the directive is never this door's business.
    #[test]
    fn agent_socket_platform_door_refuses_on_windows_only() {
        let with = [
            Mount::DaemonSocket,
            Mount::AgentSocket {
                capability_id: Some(proxenos_types::CapabilityId(uuid::Uuid::nil())),
                forward_target_device_uuid: None,
                forward_capability_id: None,
            },
        ];
        let unresolved = [Mount::AgentSocket {
            capability_id: None,
            forward_target_device_uuid: None,
            forward_capability_id: None,
        }];
        // gortyn/4.3: a FORWARDING directive is the same platform answer.
        let forwarding = [Mount::AgentSocket {
            capability_id: Some(proxenos_types::CapabilityId(uuid::Uuid::nil())),
            forward_target_device_uuid: Some("6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b".into()),
            forward_capability_id: Some(proxenos_types::CapabilityId(uuid::Uuid::nil())),
        }];
        let without = [Mount::DaemonSocket, Mount::InferenceSocket];

        let refuses_here = cfg!(target_os = "windows");
        for (label, mounts) in [
            ("resolved", &with[..]),
            ("unresolved", &unresolved[..]),
            ("forwarding", &forwarding[..]),
        ] {
            let verdict = agent_socket_refused_by_platform(mounts);
            assert_eq!(verdict.is_some(), refuses_here, "{label}: {verdict:?}");
            if let Some(refusal) = verdict {
                match refusal {
                    SandboxError::FeatureUnsupported(text) => {
                        assert_eq!(text, crate::codec::WINDOWS_AGENT_SOCKET_REFUSAL);
                    }
                    other => panic!("{label}: unexpected {other:?}"),
                }
            }
        }
        assert!(agent_socket_refused_by_platform(&without).is_none());
        assert!(agent_socket_refused_by_platform(&[]).is_none());
    }

    /// gortyn/5.1 P5-9: the fleet-seat door refuses on Windows ONLY, typed
    /// with the pinned text, for any `.mesh` row (well-formed or not); every
    /// other lane pins that its tiers admit the declaration here. The arm
    /// that refuses runs on CI's Windows lane (and `gate.sh win` compiles
    /// it); a non-`.mesh` policy and a non-egress spec are never its
    /// business.
    #[test]
    fn mesh_destination_platform_door_refuses_on_windows_only() {
        use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
        let policy = |host: &str| {
            crate::NetworkingMode::DnsAllowList(
                NetworkPolicy::new(
                    vec![
                        AllowedDestination::new(
                            DnsHostPattern::parse(host).unwrap(),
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
        };
        let refuses_here = cfg!(target_os = "windows");
        for host in ["c41d6486-5f89-4b3e-9e51-357baef8e1da.mesh", "*.mesh"] {
            let verdict = mesh_destination_refused_by_platform(&policy(host));
            assert_eq!(verdict.is_some(), refuses_here, "{host}: {verdict:?}");
            if let Some(refusal) = verdict {
                match refusal {
                    SandboxError::FeatureUnsupported(text) => {
                        assert_eq!(text, WINDOWS_MESH_DESTINATION_REFUSAL);
                    }
                    other => panic!("{host}: unexpected {other:?}"),
                }
            }
        }
        assert!(mesh_destination_refused_by_platform(&policy("github.com")).is_none());
        assert!(mesh_destination_refused_by_platform(&crate::NetworkingMode::None).is_none());
    }
}
