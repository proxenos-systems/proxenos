// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Error type for the pool registry.

use thiserror::Error;

/// Errors produced by the pool registry.
///
/// v1.0/phase-1 milestone 1.1 defines only the codec/validation variants; the
/// storage and not-found variants land with `SqlitePoolRegistry` in milestone
/// 1.3 (behind the `#[non_exhaustive]` marker, so adding them is not a
/// breaking change).
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PoolError {
    /// A [`crate::Pool`] failed validation — e.g. an empty or whitespace
    /// `serving_variant`, which must be `None` for the plain case so the
    /// `None` ↔ empty-string proto mapping round-trips losslessly.
    #[error("invalid pool: {0}")]
    InvalidPool(&'static str),

    /// A [`crate::BackendInstance`] / [`crate::ModelFacts`] /
    /// [`crate::CostVector`] / [`crate::Acceleration`] failed validation —
    /// e.g. `Some(0)` for a count whose proto3 zero encoding is the `None`
    /// sentinel, or `Some("")` for an optional string.
    #[error("invalid backend descriptor: {0}")]
    InvalidBackend(&'static str),

    /// A proto enum decoded as its `*_UNSPECIFIED = 0` zero value, or a
    /// required `oneof` / sub-message expected by the decoder was absent, or
    /// an id field was not a valid UUID.
    #[error("invalid pool descriptor encoding: {0}")]
    InvalidEncoding(&'static str),

    /// A stored blob could not be decoded as its prost message — indicates DB
    /// corruption or schema drift.
    #[error("pool descriptor decode error: {0}")]
    Decode(#[from] prost::DecodeError),
}
