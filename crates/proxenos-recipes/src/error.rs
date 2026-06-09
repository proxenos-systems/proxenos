// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Error type for the harness-recipe registry.

use thiserror::Error;

/// Errors produced by the harness-recipe registry.
///
/// The codec/validation variants ([`RecipeError::InvalidDescriptor`],
/// [`RecipeError::InvalidEncoding`], [`RecipeError::Decode`],
/// [`RecipeError::Policy`]) cover the type/codec layer (milestone 4.1); the
/// storage variants arrive with the `SqliteRecipeRegistry` in 4.2. The enum
/// is `#[non_exhaustive]`, so later milestones add variants without a
/// breaking change (the `PoolError` precedent).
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
}
