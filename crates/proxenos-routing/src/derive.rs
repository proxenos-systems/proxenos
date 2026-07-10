// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Capability-class derivation (v1.0/phase-6 milestone 6.1; decision 3).
//!
//! The precedence is **override ▸ facts-thresholds ▸ unclassified**, per
//! Amendment 07 §4's fixed contract: an operator [`override`](derive_class) wins
//! outright; behind it a minimal facts→class function maps `total_params` to a
//! class **when present**; a model with neither is **unclassified** ([`None`])
//! and the engine (6.2) excludes it from class-floored selection. The default
//! never claims capability from absent information.

use proxenos_pools::{CapabilityClass, ModelFacts};

/// Upper bound (exclusive) of the **Small** class, in total parameters.
pub const SMALL_MAX_PARAMS: u64 = 8_000_000_000;
/// Upper bound (exclusive) of the **Mid** class, in total parameters.
pub const MID_MAX_PARAMS: u64 = 40_000_000_000;
/// Upper bound (exclusive) of the **Large** class, in total parameters; at or
/// above it a model is **Frontier**.
pub const LARGE_MAX_PARAMS: u64 = 120_000_000_000;

/// Derive a model's capability class: **override ▸ facts-thresholds ▸
/// unclassified**.
///
/// - `Some(override_class)` wins outright (the operator label).
/// - else, if `facts.total_params` is present, the threshold table over the
///   [`SMALL_MAX_PARAMS`] / [`MID_MAX_PARAMS`] / [`LARGE_MAX_PARAMS`] constants
///   (`<8B → Small`, `<40B → Mid`, `<120B → Large`, `≥120B → Frontier`).
/// - else `None` — **unclassified**; never upgraded from absent information.
///
/// The thresholds are **defaults, not doctrine** (operator-overridable per
/// model) and are mostly vestigial in practice: `total_params` is `None` for
/// every current adapter, so real classification flows through the override
/// table. They exist so a backend that *does* report params gets a sane default.
pub fn derive_class(
    override_class: Option<CapabilityClass>,
    facts: &ModelFacts,
) -> Option<CapabilityClass> {
    if let Some(c) = override_class {
        return Some(c);
    }
    let params = facts.total_params?;
    Some(if params < SMALL_MAX_PARAMS {
        CapabilityClass::Small
    } else if params < MID_MAX_PARAMS {
        CapabilityClass::Mid
    } else if params < LARGE_MAX_PARAMS {
        CapabilityClass::Large
    } else {
        CapabilityClass::Frontier
    })
}
