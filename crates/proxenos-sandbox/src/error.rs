// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`SandboxError`] — the single error type returned across every
//! trait in this crate.
//!
//! Per Phase-3 discipline, the enum is `#[non_exhaustive]` — code
//! outside this crate must not match on it exhaustively. Later
//! milestones (4.4, 4.5, 4.6) may add variants additively as the
//! backend surfaces mature.
//!
//! Wire-code mapping is deferred to milestone 4.8 (when IPC RPCs
//! land); the mapping function will live alongside the existing
//! `map_credential_error_to_wire` and `map_capability_error_to_wire`
//! pair in `proxenos-kernel::dispatch`. Phase 4 inherits the eight
//! existing wire codes (`unauthenticated`, `bad_request`,
//! `session_expired`, `not_found`, `unavailable`, `internal`,
//! `permission_denied`, `revoked`) and adds none.

use crate::sandbox::SandboxKind;

/// The single error returned by every [`SandboxRegistry`](crate::SandboxRegistry),
/// [`NativeSandboxBackend`](crate::NativeSandboxBackend),
/// [`WasmSandboxBackend`](crate::WasmSandboxBackend), and
/// [`WasmRuntime`](crate::WasmRuntime) method.
///
/// `#[non_exhaustive]`: external matches must include a `_ => ...`
/// arm so additive variants in later milestones do not break callers.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SandboxError {
    /// No sandbox row matched the supplied id (or it has been
    /// destroyed and pruned from the active map).
    #[error("sandbox not found")]
    NotFound,
    /// The capability supplied to authorize the operation failed
    /// the engine's `check`. The original [`CapabilityError`] is
    /// retained for audit attribution.
    ///
    /// [`CapabilityError`]: proxenos_capabilities::CapabilityError
    #[error("capability denied")]
    CapabilityDenied(#[from] proxenos_capabilities::CapabilityError),
    /// The host platform or kernel version cannot satisfy the
    /// requested feature (e.g., a harness image on a tier that attaches
    /// none, a kernel feature unavailable below the supported floor).
    /// Non-degrading: callers must treat this as a hard error
    /// rather than fall back silently.
    #[error("feature not supported on this platform: {0}")]
    FeatureUnsupported(String),
    /// The supplied [`ResourceLimits`](crate::ResourceLimits) is
    /// internally inconsistent. Nothing produces it today: the spec-shape
    /// refusals that used it moved to [`InvalidSpec`](SandboxError::InvalidSpec)
    /// (`future/0187`); it stays for a future resource-limit check.
    #[error("resource limit configuration invalid: {0}")]
    InvalidLimits(String),
    /// The spec has a shape the targeted backend cannot carry: an env
    /// literal that cannot ride a guest kernel command line (R24), a
    /// command line over the backend's
    /// ceiling, or a guest mount destination that is malformed or overlaps
    /// the reserved guest run directory. The request is refused before any
    /// sandbox exists; maps to `bad_request`. Its own variant so the wire
    /// message names the spec rather than "resource limits" or "feature not
    /// supported" (`future/0187`).
    #[error("invalid sandbox spec: {0}")]
    InvalidSpec(String),
    /// A backend implementation reported a host-side error
    /// (a VMM that did not start, virtualization-framework
    /// allocation failure, Wasmtime trap, etc.). The string is
    /// opaque; structured backend errors will be added in later
    /// milestones if dispatch needs to discriminate.
    #[error("backend error: {0}")]
    Backend(String),
    /// A fault of proxd's own lost an exec's captured output. It does not say
    /// that the command ended: past the wall time its exit may not have been
    /// seen. Apart from [`Backend`](Self::Backend), because the sandbox is not
    /// lost with it: a launch goes on when the install command for the
    /// agent instructions ends like this (`future/0214`).
    #[error("the exec's captured output was lost; its outcome is in the audit log")]
    ExecOutputLost,
    /// The targeted sandbox was already destroyed; no further
    /// operations may be issued against it.
    #[error("sandbox already terminated")]
    AlreadyTerminated,
    /// The caller invoked an operation that does not apply to the
    /// sandbox's [`SandboxKind`] (e.g., `exec_in` on a WASM sandbox,
    /// `invoke_wasm` on a native one).
    #[error("kind mismatch: operation {operation} requires {expected:?}, sandbox is {actual:?}")]
    KindMismatch {
        /// The trait-method name the caller invoked, for context.
        operation: &'static str,
        /// The kind required by `operation`.
        expected: SandboxKind,
        /// The kind the targeted sandbox actually has.
        actual: SandboxKind,
    },
    /// The requested isolation tier is not offered by this daemon
    /// (byzantion/8.1, ADR 0023): a
    /// [`SandboxKindRequest::NativeVm`](crate::SandboxKindRequest::NativeVm)
    /// floor on a host where the separate-kernel tier is absent. The
    /// string names the missing prerequisite (no KVM, no firecracker
    /// binary, a version outside the pinned line or below its floor)
    /// and the remedy. A typed refusal by design, never a sandbox
    /// of a lesser kind (ADR 0008: degraded hosts are observable).
    /// Maps to the `unavailable` wire code, unlike [`FeatureUnsupported`].
    ///
    /// [`FeatureUnsupported`]: SandboxError::FeatureUnsupported
    #[error("isolation tier unavailable: {0}")]
    TierUnavailable(String),
    /// A bounded host resource required by the requested sandbox is currently
    /// exhausted. The request is valid and may succeed after another sandbox
    /// terminates, so this maps to the existing `unavailable` wire code.
    #[error("sandbox resource unavailable: {0}")]
    ResourceUnavailable(String),
    /// The supervisor failed to resolve a credential handle into a
    /// [`Secret`](proxenos_credentials::Secret) at sandbox-spawn
    /// time. The original [`CredentialError`] is retained for audit
    /// attribution.
    ///
    /// [`CredentialError`]: proxenos_credentials::CredentialError
    #[error("credential injection failed: {0}")]
    CredentialInjection(#[from] proxenos_credentials::CredentialError),
    /// The persistence layer (sqlx via proxenos-store) returned an
    /// error. Most often a transaction conflict; occasionally a
    /// schema-level integrity violation.
    #[error("storage error: {0}")]
    Storage(#[from] sqlx::Error),
}
