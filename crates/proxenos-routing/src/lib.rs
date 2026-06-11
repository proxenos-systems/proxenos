// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Routing domain types, class derivation, and the route-alias registry
//! (v1.0/phase-6).
//!
//! Phase-6 ships the selection engine: given a [`RouteRequest`] and the live
//! pool registry, produce a ranked candidate chain with per-candidate
//! explanations, or a [`NoEligiblePool`] that says exactly why. The design
//! basis is `docs/prds/v1.0/phase-6-routing.md` and its locked design notes.
//!
//! Milestone 6.1 ships the **types**, **class derivation** (override ▸
//! facts-thresholds ▸ unclassified — [`derive::derive_class`]), and the
//! **route-alias storage** (the [`RouteAliasRegistry`] over migration `0006`,
//! with its `route.alias_set` / `route.alias_removed` audit kinds and the
//! seeded `proxenos/{small,mid,large,frontier}` class aliases). Milestone 6.2
//! (this code) ships the **pure engine** — [`decide`] over an owned
//! [`RegistrySnapshot`] and a [`RouterState`]: the hard filters, the four weight tables behind the
//! [`RouteScorer`] seam (six factors — residency, locality, cost, throughput,
//! headroom, capability), and chain + explanation assembly. The kernel/IPC
//! surface and `route.decided` land in 6.3; the bench trigger in 6.4.
//!
//! The crate owns its alias storage exactly as `proxenos-pools` /
//! `proxenos-recipes` own theirs; the "no I/O" property the PRD calls out is a
//! property of the [`decide`] entry point (it takes an owned registry snapshot),
//! not of the crate.

#![deny(missing_docs)]

pub mod derive;
pub mod engine;
pub mod error;
pub mod registry;
pub mod registry_impl;
pub mod scorer;
pub mod snapshot;
pub mod state;
mod store;
pub mod types;

pub use derive::derive_class;
pub use engine::{RouteOutcome, decide};
pub use error::RoutingError;
pub use registry::RouteAliasRegistry;
pub use registry_impl::{SqliteRouteAliasRegistry, default_aliases};
pub use scorer::{CandidateInput, DEFAULT_SCORER_ID, DefaultScorer, RouteScorer};
pub use snapshot::RegistrySnapshot;
pub use state::RouterState;
pub use types::{
    AliasTarget, FilterStage, NearMiss, NoEligiblePool, PolicyPreset, Resolution, ResolvedKind,
    RouteAlias, RouteCandidate, RouteDecision, RouteExplanation, RouteRequest, resolve,
};
// Re-export the pool-registry types that appear in routing's public API so
// downstream crates import them from one place.
pub use proxenos_pools::{CapabilityClass, Modality, ModelFacts};
