// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`Sandbox`] (the persisted record), [`SandboxKind`] (the
//! runtime-resolved discriminant), and [`TerminationReason`].
//!
//! These shapes are normative per
//! `docs/foundation/phase-4-sandboxing-substrate.md` and are referenced by the
//! supervisor surface in [`crate::registry`] and the persistence
//! schema that lands in milestone 4.2.

use crate::spec::ResourceLimits;
use proxenos_types::{CapabilityId, SandboxId, SessionId, TaskId, UserId};
use time::OffsetDateTime;

/// The runtime kind of a live sandbox, resolved at create-time from
/// the caller's [`SandboxKindRequest`](crate::SandboxKindRequest)
/// against the host's available backends.
///
/// `#[non_exhaustive]`: future kinds (e.g., a Windows-specific
/// container variant) may land additively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SandboxKind {
    /// A Linux container, in stored rows only: the tier was removed (ADR
    /// 0039), and nothing creates one.
    NativeLinux,
    /// Firecracker micro-VM on native Linux — the capability-scoped
    /// separate-kernel tier (byzantion/8.1, ADR 0023). Tier-named,
    /// not vendor-named: the wire/store discriminant outlives VMM
    /// choices (Cloud Hypervisor is the recorded fallback).
    NativeLinuxVm,
    /// Apple Virtualization Framework lightweight VM on macOS.
    NativeMacOsVm,
    /// Windows Host Compute Service (HCS) Linux UVM (v1.0/phase-12).
    NativeWindowsVm,
    /// Wasmtime store hosting a single module instance.
    WasmInstance,
}

/// Why a sandbox transitioned from running to terminated. Set on
/// [`Sandbox::termination_reason`] alongside `terminated_at` at the
/// moment of termination; persisted across daemon restarts so the
/// audit trail and the orchestration layer can attribute outcomes.
///
/// `#[non_exhaustive]`: backend-specific termination causes may
/// extend the set in later milestones.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TerminationReason {
    /// The sandbox exited cleanly under its own steam (or the
    /// supervisor's `destroy` call ran to completion before any
    /// hard limit fired).
    Graceful,
    /// The supervisor sent a signal that caused termination. The
    /// integer is the signal number, retained verbatim because some
    /// callers care about the difference between SIGTERM and
    /// SIGKILL even though [`crate::Signal`] enumerates only the
    /// common set.
    Killed {
        /// POSIX signal number (e.g., 9 for SIGKILL, 15 for SIGTERM).
        signal: i32,
    },
    /// The kernel's cgroup memory controller (or the VM's memory
    /// ballooner) reported the configured cap was hit.
    MemoryLimitExceeded,
    /// CPU quota exhausted past the operator's tolerance.
    CpuLimitExceeded,
    /// The sandbox outlived [`ResourceLimits::wall_time`]; in an
    /// [`crate::ExecutionReport`], the exec's
    /// [`crate::ExecCommand::wall_time`] elapsed before its exit was
    /// observed (or before its request was delivered).
    WallClockExceeded,
    /// Wasmtime fuel ran out (WASM-only).
    FuelExhausted,
    /// Wasmtime epoch deadline tripped, cooperative interruption
    /// (WASM-only).
    Epoch,
    /// The backend itself reported an internal failure that ended
    /// the sandbox (e.g., a VZ host failure).
    BackendError(String),
    /// The daemon shut down while the sandbox was still alive; the
    /// supervisor cascade-terminated all live sandboxes.
    DaemonShutdown,
    /// Discovered at startup as a tasks-table row pointing at a
    /// PID/VM that no longer exists. Reconciliation revoked the row
    /// rather than leaving orphan metadata.
    Orphaned,
}

/// The persisted record of a sandbox: the canonical shape of a row
/// in the `sandboxes` table that lands in milestone 4.2.
///
/// All identifiers are `proxenos-types` newtypes and re-exported
/// from `proxenos_types` so external crates can build a `Sandbox`
/// without a direct dependency on this crate's internals.
#[derive(Debug, Clone)]
pub struct Sandbox {
    /// Stable identifier; the only handle external code holds onto
    /// across calls.
    pub id: SandboxId,
    /// Runtime kind, resolved at create-time.
    pub kind: SandboxKind,
    /// Human-readable name for logs and the audit trail (e.g.,
    /// `"task-abc123-agent-0"`). Not required to be unique.
    pub name: String,
    /// User that owns the sandbox. Sandboxes never cross users.
    pub owner_user: UserId,
    /// When the sandbox is bound to a single task's lifetime, the
    /// task identifier. `None` for session-bound or daemon-global
    /// sandboxes.
    pub owning_task: Option<TaskId>,
    /// Session that originated the create call.
    pub created_by_session: SessionId,
    /// The `SandboxLifecycle` capability the engine validated at
    /// create. Retained for forensic attribution; revoking the cap
    /// post-create does not implicitly revoke the sandbox (a later
    /// supervisor reconcile pass will tear it down on next boot).
    pub authorizing_capability: CapabilityId,
    /// Wall-clock create time, RFC 3339 'Z' on disk.
    pub created_at: OffsetDateTime,
    /// Wall-clock termination time. `None` while live.
    pub terminated_at: Option<OffsetDateTime>,
    /// Why the sandbox terminated. `None` while live; populated
    /// alongside `terminated_at`.
    pub termination_reason: Option<TerminationReason>,
    /// The limits enforced over the sandbox's lifetime. The record
    /// stores the limits at create-time; runtime adjustments (if
    /// they ever land) get a new record column rather than
    /// overwriting this field.
    pub limits: ResourceLimits,
    /// SHA-256 of the canonical recipe descriptor the sandbox was launched
    /// from (gortyn/3.2, PRD decision 9; ADR 0029's provenance duty made
    /// readable as `SandboxSummary.recipe_content_hash`). A READ-TIME
    /// projection of `SandboxSpec.recipe_content_hash` inside the
    /// persisted `spec_payload` — never stored separately, so a backend
    /// that sets it inconsistently with the spec it encodes is a bug, not
    /// a second source. Empty for raw creates and legacy rows.
    pub recipe_content_hash: String,
}
