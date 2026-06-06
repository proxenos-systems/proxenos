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
}
