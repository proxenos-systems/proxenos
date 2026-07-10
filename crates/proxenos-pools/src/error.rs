// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Error type for the pool registry.

use thiserror::Error;

/// Errors produced by the pool registry.
///
/// The codec/validation variants ([`PoolError::InvalidDescriptor`],
/// [`PoolError::InvalidEncoding`], [`PoolError::Decode`]) cover the type/codec
/// layer (milestone 1.1); the storage variants ([`PoolError::NotFound`],
/// [`PoolError::Conflict`], [`PoolError::Storage`]) cover the
/// `SqlitePoolRegistry` persistence layer (milestone 1.3). The enum is
/// `#[non_exhaustive]`, so later milestones add variants without a breaking
/// change.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PoolError {
    /// A descriptor failed validation — a [`crate::BackendInstance`],
    /// [`crate::Pool`], or one of a pool's shared sub-descriptors
    /// ([`crate::ModelFacts`] / [`crate::Acceleration`] / [`crate::CostVector`]).
    /// Covers the proto-round-trip guards (`Some(0)` for a count whose proto3
    /// zero encoding is the `None` sentinel; `Some("")` for an optional string)
    /// and the domain-sanity guards (an empty required string, a zero-depth
    /// queue, …). One variant for all of them: the sub-descriptors are shared,
    /// not "pool" or "backend", and the offending field is named in the message.
    #[error("invalid pool descriptor: {0}")]
    InvalidDescriptor(&'static str),

    /// A proto enum decoded as its `*_UNSPECIFIED = 0` zero value or an unknown
    /// tag (a variant a newer writer emitted), or a required `oneof` /
    /// sub-message expected by the decoder was absent, or an id field was not a
    /// valid UUID.
    #[error("invalid pool descriptor encoding: {0}")]
    InvalidEncoding(&'static str),

    /// A stored blob could not be decoded as its prost message — indicates DB
    /// corruption or schema drift.
    #[error("pool descriptor decode error: {0}")]
    Decode(#[from] prost::DecodeError),

    /// No row exists for the requested id. The `&'static str` names the entity
    /// (e.g. `"pool"`, `"backend"`).
    #[error("pool registry: {0} not found")]
    NotFound(&'static str),

    /// A `UNIQUE`-constraint violation — e.g. a second pool for the same
    /// `(backend_instance, model_variant, serving_variant)` tuple. Surfaced as
    /// a typed error (rather than a raw [`sqlx::Error`]) so callers can tell a
    /// duplicate apart from an arbitrary storage failure.
    #[error("pool registry conflict: {0}")]
    Conflict(&'static str),

    /// An underlying storage failure from the SQLite layer.
    #[error("pool registry storage error: {0}")]
    Storage(#[from] sqlx::Error),

    /// Emitting an audit event for a registry write failed. Audit is appended
    /// *after* the row commits (the [`AuditLog`](proxenos_audit::AuditLog)
    /// takes its own connection and cannot enlist in the registry's
    /// transaction), so the row persists even when this is returned — the same
    /// post-commit window the capabilities engine accepts.
    #[error("pool registry audit error: {0}")]
    Audit(#[from] proxenos_audit::AuditError),
}
