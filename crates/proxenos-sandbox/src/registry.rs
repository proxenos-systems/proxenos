// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`SandboxRegistry`] — the single supervisor surface every other
//! crate (kernel, dispatch, orchestration) reaches sandboxes
//! through.
//!
//! The trait shape is final as of milestone 4.1. Implementations
//! land in milestone 4.7 by composing
//! [`NativeSandboxBackend`](crate::NativeSandboxBackend) (4.4 / 4.5)
//! and [`WasmSandboxBackend`](crate::WasmSandboxBackend) (4.6).

use crate::attach::{AttachCommand, AttachSession};
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecStop, ExecutionReport, Signal};
use crate::sandbox::Sandbox;
use crate::spec::SandboxSpec;
use crate::store::NetworkConnectionRow;
use async_trait::async_trait;
use proxenos_capabilities::CapabilityCheckPass;
use proxenos_types::{CapabilityId, SandboxId, SessionId, TaskId, UserId};

/// The egress authority a create hands its backend to register with the
/// proxy beside the spec's policy. Each id is one the create gate already
/// value-checked against the spec, so the proxy's per-CONNECT re-checks
/// authorize against grants that name exactly what the spec declares.
///
/// A struct rather than one more positional `create` argument (gortyn/5.1,
/// the kickoff's Q2): the v1.0/3.7 precedent added a plain parameter, but a
/// second one puts `create` past clippy's argument ceiling on the trait and
/// all four backends, and the named fields read better at every call site.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EgressCapabilities {
    /// The `NetworkPolicy` capability (v1.0/3.7): `Some` iff
    /// `spec.networking` is `DnsAllowList`. The backend registers it with
    /// the egress proxy so the per-connection re-check authorizes against
    /// the real network-policy grant, not the `SandboxLifecycle` `pass`.
    pub network_policy: Option<CapabilityId>,
    /// The `SshDial` capability `recipe_launch` pre-issued for the policy's
    /// declared fleet seats (gortyn/5.1 P5-1b): `Some` iff the policy
    /// declares one. A raw create never carries one — it cannot declare a
    /// seat at all (P5-12). Registered beside the policy; the proxy's
    /// `.mesh` branch re-checks it per CONNECT (gortyn/5.3).
    pub ssh_dial: Option<CapabilityId>,
}

/// Single point of contact for sandbox creation, exec, signal,
/// destroy, list, and peer-credential attribution.
///
/// Implementations must be `Send + Sync` (every method is awaited
/// from the kernel's per-connection dispatch worker).
#[async_trait]
pub trait SandboxRegistry: Send + Sync {
    /// Create a new sandbox. The caller has already presented an
    /// authorizing `SandboxLifecycle` capability and the engine has
    /// returned [`CapabilityCheckPass`]; the registry uses
    /// `pass.capability_id()` to attribute the create in the audit
    /// trail.
    ///
    /// `egress` carries the egress capabilities the create-time gate
    /// already validated against the spec ([`EgressCapabilities`]); both
    /// are `None` for `None`/`DaemonOnly`/`Host` sandboxes. The backend
    /// registers them, with `owner`, beside the spec's policy.
    ///
    /// `owning_task = None` produces a session-bound sandbox
    /// (cascades on session close); `Some(...)` produces a
    /// task-bound sandbox.
    async fn create(
        &self,
        pass: CapabilityCheckPass,
        spec: SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
        egress: EgressCapabilities,
    ) -> Result<Sandbox, SandboxError>;

    /// Run a one-shot command inside an existing native sandbox.
    /// Requires `SandboxExec { sandbox_patterns }` covering the
    /// sandbox. Returns [`SandboxError::KindMismatch`] for WASM
    /// sandboxes — use [`Self::invoke_wasm`] instead.
    async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError>;

    /// [`Self::exec_in`] for a caller that may go away mid-exec: when
    /// `stop` fires (the dispatch door's client disconnected, sent a
    /// request mid-exec, or the daemon is shutting down) the exec is
    /// stopped (SIGTERM, then SIGKILL, to that exec only), its one
    /// `sandbox.exec_failed` row names the stop's cause
    /// ([`crate::ExecStopCause`]), and the call returns an error nobody
    /// reads. `exec_in` is this with a stop that never fires.
    ///
    /// (Method added 2026-10-20, `owed/release-readiness/t13/03`, on the
    /// operator's ruling: a sibling, so `exec_in`'s phase-4 signature
    /// stays as specified.)
    async fn exec_in_until(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
        stop: ExecStop,
    ) -> Result<ExecutionReport, SandboxError>;

    /// Start an interactive PTY exec inside an existing native
    /// sandbox (v1.0/8.1) — [`Self::exec_in`]'s attach sibling. Same
    /// authority (`SandboxExec { sandbox_patterns }` covering the
    /// sandbox; the mode-switched connection downstream adds none);
    /// instead of awaiting a report, returns the live
    /// [`AttachSession`] the caller pumps terminal I/O through.
    /// Returns [`SandboxError::KindMismatch`] for WASM sandboxes.
    ///
    /// (Method added at v1.0/8.1 — the phase-8 PRD's daemon-side
    /// delivery; the "shape final as of 4.1" note above predates it.)
    async fn attach_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: AttachCommand,
    ) -> Result<AttachSession, SandboxError>;

    /// Invoke a function on a WASM sandbox. Requires
    /// `WasmModuleExec { module_patterns }` covering the module the
    /// sandbox is running. `function` is a WASM export name;
    /// `input` is opaque bytes the host functions on the module
    /// side decode.
    async fn invoke_wasm(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        function: &str,
        input: &[u8],
    ) -> Result<Vec<u8>, SandboxError>;

    /// Send a signal to a native sandbox. Requires
    /// `SandboxLifecycle`.
    async fn signal(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        signal: Signal,
    ) -> Result<(), SandboxError>;

    /// Destroy a sandbox (graceful shutdown then SIGKILL after
    /// grace, or VM stop, or Wasmtime store drop). Requires
    /// `SandboxLifecycle`. Idempotent on already-terminated
    /// sandboxes.
    async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError>;

    /// Look up a single sandbox by id. Returns `Ok(None)` for ids
    /// that never existed; returns the persisted record (with
    /// `terminated_at` populated) for terminated sandboxes.
    async fn get(&self, id: SandboxId) -> Result<Option<Sandbox>, SandboxError>;

    /// Enumerate sandboxes owned by `owner`.
    /// `include_terminated = false` returns only live sandboxes.
    async fn list(
        &self,
        owner: UserId,
        include_terminated: bool,
    ) -> Result<Vec<Sandbox>, SandboxError>;

    /// Look up the sandbox that owns the supplied PID, used by the
    /// IPC listener after `SO_PEERCRED` to tag a peer connection's
    /// session with `Session::sandbox_id`. Returns `None` for PIDs
    /// that are not currently any sandbox's payload (the daemon
    /// itself, an external CLI client, etc.).
    async fn attribute_connection(&self, pid: i32) -> Option<SandboxId>;

    /// Vsock counterpart of [`Self::attribute_connection`] for the
    /// macOS Apple-Virtualization-Framework backend (milestone
    /// 4.5). Native-Linux backends never populate this map; on
    /// Linux this method always returns `None`. The kernel
    /// composition in milestone 4.7 owns the vsock map alongside
    /// the PID map; see [`crate::Attribution`].
    async fn attribute_connection_vsock(&self, cid: u32) -> Option<SandboxId>;

    /// List recent egress connection events for `owner`, newest first
    /// (v1.0/3.8). `sandbox_filter = None` spans all of the owner's
    /// sandboxes; `Some(id)` restricts to one. `after_event_id` pages
    /// forward from a previously-returned event_id; `limit` caps the
    /// page (the dispatch layer applies the server ceiling before
    /// calling). Owner-scoping is enforced in the store via a JOIN to
    /// `sandboxes`, so a caller never sees another user's events.
    async fn list_recent_network_events(
        &self,
        owner: UserId,
        sandbox_filter: Option<SandboxId>,
        after_event_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<NetworkConnectionRow>, SandboxError>;
}
