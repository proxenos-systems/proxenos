// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Error type for the harness-recipe registry.

use thiserror::Error;

/// Errors produced by the harness-recipe registry.
///
/// The codec/validation variants ([`RecipeError::InvalidDescriptor`],
/// [`RecipeError::InvalidEncoding`], [`RecipeError::Decode`],
/// [`RecipeError::Policy`]) cover the type/codec layer (milestone 4.1); the
/// storage variants ([`RecipeError::NotFound`], [`RecipeError::Conflict`],
/// [`RecipeError::Storage`], [`RecipeError::Audit`]) cover the
/// `SqliteRecipeRegistry` persistence layer (milestone 4.2). The enum is
/// `#[non_exhaustive]`, so later milestones add variants without a breaking
/// change (the `PoolError` precedent).
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum RecipeError {
    /// A descriptor failed validation — a [`crate::HarnessRecipe`] or one of
    /// its sub-descriptors ([`crate::RecipeMount`] / [`crate::EndpointConfig`]
    /// / [`crate::CredentialHandleRef`]). Covers the proto-round-trip guards
    /// (`Some("")` for an optional string) and the domain-sanity guards (an
    /// empty entrypoint, a relative guest path, a duplicate env name, …). The
    /// offending field is named in the message.
    #[error("invalid recipe descriptor: {0}")]
    InvalidDescriptor(&'static str),

    /// A proto enum decoded as its `*_UNSPECIFIED = 0` zero value or an
    /// unknown tag (a variant a newer writer emitted), or a required
    /// sub-message expected by the decoder was absent, or an id field was not
    /// a valid UUID.
    #[error("invalid recipe descriptor encoding: {0}")]
    InvalidEncoding(&'static str),

    /// A stored blob could not be decoded as its prost message — indicates DB
    /// corruption or schema drift.
    #[error("recipe descriptor decode error: {0}")]
    Decode(#[from] prost::DecodeError),

    /// The embedded [`NetworkPolicy`](proxenos_capabilities::NetworkPolicy)
    /// or a [`CredentialOperation`](proxenos_capabilities::CredentialOperation)
    /// failed its owning crate's decode/validation — surfaced as the typed
    /// capability error so the offending rule is preserved verbatim.
    #[error("invalid recipe network policy or credential operation: {0}")]
    Policy(#[from] proxenos_capabilities::CapabilityError),

    /// No row exists for the requested id.
    #[error("recipe registry: {0} not found")]
    NotFound(&'static str),

    /// A `UNIQUE`-constraint violation — an enabled recipe with the same
    /// name already exists (names are unique among enabled recipes).
    /// Surfaced as a typed error so callers can tell a duplicate apart from
    /// an arbitrary storage failure.
    #[error("recipe registry conflict: {0}")]
    Conflict(&'static str),

    /// A compare-and-swap lost: the stored recipe is not the revision the
    /// caller loaded (another session changed it, or the caller's client
    /// dropped a descriptor field it does not know, so its hash differs).
    /// Nothing was written (release-readiness T13).
    #[error("recipe registry: {0}")]
    Stale(&'static str),

    /// An underlying storage failure from the SQLite layer.
    #[error("recipe registry storage error: {0}")]
    Storage(#[from] sqlx::Error),

    /// Emitting an audit event for a registry write failed. Audit is
    /// appended *after* the row commits (the
    /// [`AuditLog`](proxenos_audit::AuditLog) takes its own connection and
    /// cannot enlist in the registry's transaction), so the row persists
    /// even when this is returned — the same post-commit window the
    /// capabilities engine and pool registry accept.
    #[error("recipe registry audit error: {0}")]
    Audit(#[from] proxenos_audit::AuditError),

    /// The launch-time params supplied to
    /// [`resolve_launch`](crate::launch::resolve_launch) do not satisfy the
    /// recipe's mount structure (a role with no host path, a duplicate or
    /// unused role, a relative host path).
    #[error("invalid launch params: {0}")]
    InvalidLaunchParams(&'static str),

    /// The recipe declares a feature the launch path does not wire yet.
    /// v1: `credential_handles` — the schema field round-trips and is
    /// validated, but handle issuance at launch lands with its first
    /// consumer (v1.0/phase-5 hosted backends).
    #[error("unsupported by the v1 launch path: {0}")]
    Unsupported(&'static str),

    /// A mount `guest_path` failed the sandbox crate's guest-path rules
    /// (`proxenos_sandbox::backend::check_guest_mount_path`): the message is
    /// that function's whole refusal, naming the escaped path and the rule.
    /// Raised at the writer doors and at launch, never at decode, so a row
    /// stored before the rules existed still lists.
    #[error("invalid recipe descriptor: {0}")]
    InvalidGuestPath(String),
}
