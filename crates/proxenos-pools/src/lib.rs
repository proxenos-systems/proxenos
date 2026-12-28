// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Pool-registry domain types and their prost codec (v1.0/phase-1).
//!
//! This crate defines the durable descriptor types the inference pipeline
//! routes over — backend instances, pools, and their sub-descriptors — plus
//! the codec that round-trips them through the `proxenos.pools.v1` proto
//! encoding. The design basis is Architecture Amendment 07 (paging policy and
//! model residency).
//!
//! Milestone 1.1 shipped the types + proto + codec; milestone 1.3 adds the
//! durable [`PoolRegistry`] (the [`SqlitePoolRegistry`] over the `0004`
//! migration) plus its audit kinds. The `PoolManage` capability gate and the
//! IPC surface arrive in 1.4 / 1.5.

#![deny(missing_docs)]

pub mod codec;
pub mod error;
pub mod fleet;
pub mod registry;
pub mod registry_impl;
mod store;
pub mod types;

pub use error::PoolError;
pub use fleet::{DownEntry, FleetMergeRefusals, FleetView, IngestOutcome, PeerFleetSlice};
pub use registry::{
    BackendConfig, PoolFilter, PoolRegistry, ProbedPool, is_anthropic_api, is_local_backend,
    is_loopback_url,
};
pub use registry_impl::SqlitePoolRegistry;
pub use types::{
    Acceleration, BackendInstance, BackendKind, BackendManagement, BatchBehavior, CapabilityClass,
    ConcurrencyProfile, CostVector, CrossNodeBackendView, Modality, ModelFacts, PagingPolicy, Pool,
    Reachability, Residency, SovereigntyClass, ThroughputSample, TrustClassIsolation,
};
// Re-export the id newtypes so downstream crates import them from one place.
pub use proxenos_types::{BackendInstanceId, NodeId, PoolId};
