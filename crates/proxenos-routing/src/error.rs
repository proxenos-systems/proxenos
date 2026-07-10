// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Error type for the routing crate.

use thiserror::Error;

/// Errors produced by the routing types and the route-alias registry.
///
/// The validation variant ([`RoutingError::InvalidAlias`]) covers the type
/// layer (a malformed [`crate::RouteAlias`]); [`RoutingError::InvalidEncoding`]
/// covers a stored row whose discriminant column does not decode (DB corruption
/// or schema drift); the storage variants ([`RoutingError::Storage`],
/// [`RoutingError::Audit`]) cover the [`crate::SqliteRouteAliasRegistry`]
/// persistence layer. `#[non_exhaustive]`, so the engine milestones (6.2+) add
/// variants without a breaking change.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum RoutingError {
    /// A [`crate::RouteAlias`] failed validation — an empty name, or a
    /// `Model` target with an empty `model_variant_id`. The `&'static str`
    /// names the offending field.
    #[error("invalid route alias: {0}")]
    InvalidAlias(&'static str),

    /// A stored discriminant column held a value outside its append-only set
    /// (an unknown `target_kind` or policy preset) — indicates DB corruption
    /// or schema drift, never a value this code writes.
    #[error("invalid route-alias encoding: {0}")]
    InvalidEncoding(&'static str),

    /// An underlying storage failure from the SQLite layer.
    #[error("route-alias storage error: {0}")]
    Storage(#[from] sqlx::Error),

    /// Emitting an audit event for an alias mutation failed. Audit is appended
    /// *after* the row commits (the [`AuditLog`](proxenos_audit::AuditLog)
    /// takes its own connection and cannot enlist in the store's transaction),
    /// so the row persists even when this is returned — the same post-commit
    /// window the pool registry accepts.
    #[error("route-alias audit error: {0}")]
    Audit(#[from] proxenos_audit::AuditError),
}
