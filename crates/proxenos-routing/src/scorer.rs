// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The scorer seam and proxd's default impl (v1.0/phase-6 milestone 6.2;
//! design-notes decision 5).
//!
//! Hard filters have already run by the time a candidate reaches the scorer
//! (see [`crate::engine`]); scoring is pure *preference* over eligible pools.
//! Each of the six factors yields a sub-score in `[0, 1]`; a [`PolicyPreset`] is
//! a weight vector that sums to 1.0; the weighted contributions are recorded in
//! a [`RouteExplanation`] and sum to its `total`. The engine — not the scorer —
//! owns the final ranking and the pool-id tie-break, so determinism is a
//! property of the engine regardless of which scorer is installed.
//!
//! The scorer sits behind the [`RouteScorer`] trait: that is the
//! [`future/0017`](../../../docs/future/0017-wasm-component-host.md) seam — one
//! trait boundary, no plugin loading in v1, strategos later swaps the *policy*
//! while [`crate::decide`] stays the decision (and audit, 6.3) point.
//!
//! ## The sub-scores
//!
//! | Factor | Sub-score |
//! |---|---|
//! | `residency` | resident 1.0 · evictable 0.75 · paged_out 0.25 · not_served 0.0 (hosted is always resident ⇒ 1.0) |
//! | `locality` | Local 1.0 · HostedTrusted 0.5 · HostedAggregator 0.25 (discriminates only when the gate is open) |
//! | `cost` | blended = input + output \$/mtok; `≤ 0` (free/local) ⇒ 1.0; else `min(blended)/blended` over candidates (a free peer drives paid ones to 0) |
//! | `throughput` | `None` ⇒ 0.5 neutral; else `this / max(measured)`; no measured candidate ⇒ all 0.5 |
//! | `headroom` | `budget == 0` ⇒ 1.0; else `((budget − in_flight) / budget)` clamped to `[0,1]` |
//! | `capability` | class base (frontier 0.8 · large 0.6 · mid 0.4 · small 0.2 · unclassified 0.1) + a `[0,0.2]` size bonus (total_params, else context_window, normalized within candidates) |
//!
//! Cost, throughput, and the capability bonus are **within-candidate
//! normalized** — request-relative and self-calibrating; deterministic because
//! the candidate set is fixed per request.

use proxenos_pools::{CapabilityClass, Residency, SovereigntyClass};
use proxenos_types::PoolId;

use crate::types::{PolicyPreset, RouteExplanation};

/// One eligible candidate's raw scoring inputs, built by the engine from a pool
/// and its backend. The scorer sees the whole slice at once because cost,
/// throughput, and the capability bonus normalize within the candidate set.
#[derive(Debug, Clone)]
pub struct CandidateInput {
    /// The pool being scored (carried so a scorer may log; the engine maps back
    /// by index).
    pub pool_id: PoolId,
    /// Advisory residency on the pool.
    pub residency: Residency,
    /// The backend's sovereignty class (the authoritative locality signal).
    pub sovereignty: SovereigntyClass,
    /// Blended cost: `input_usd_per_mtok + output_usd_per_mtok`. `0` for
    /// local/free pools.
    pub blended_cost: f64,
    /// Last measured throughput in tok/s, if ever calibrated.
    pub throughput: Option<f32>,
    /// The backend's concurrency budget.
    pub concurrency_budget: u32,
    /// In-flight requests against the backend (from [`crate::RouterState`]).
    pub in_flight: u32,
    /// The pool's derived capability class; `None` = unclassified.
    pub class: Option<CapabilityClass>,
    /// Total parameter count, if known (the preferred capability size metric).
    pub total_params: Option<u64>,
    /// Context window in tokens, if known (the fallback capability size metric).
    pub context_window: Option<u32>,
}

/// The scorer seam (design-notes decision 5; the `future/0017` boundary).
/// proxd installs [`DefaultScorer`]; strategos later installs its own without
/// touching [`crate::decide`].
pub trait RouteScorer {
    /// The append-only discriminant recorded in `route.decided` (6.3). The
    /// default impl returns [`DEFAULT_SCORER_ID`].
    fn id(&self) -> &'static str;

    /// Score every candidate under `preset`. The returned vector is
    /// **index-parallel** to `candidates`. Ranking and tie-break are the
    /// engine's job, not the scorer's.
    fn score(&self, candidates: &[CandidateInput], preset: PolicyPreset) -> Vec<RouteExplanation>;
}

/// The append-only identifier for the v1 default scorer.
pub const DEFAULT_SCORER_ID: &str = "default_v1";

/// The append-only set of `scorer` discriminants that may appear in a
/// `route.decided` audit payload (design-notes decision 7; the future-proofing
/// against strategos — it replaces the *policy*, never the emission point, and
/// the chain records who decided). Strategos adds its own id here; renaming or
/// removing one is forbidden by the audit-stability invariant. Pinned by the
/// `scorer_set_is_append_only` tripwire so a rename of [`DEFAULT_SCORER_ID`]
/// breaks the build.
pub const ROUTE_SCORER_IDS: &[&str] = &[DEFAULT_SCORER_ID];

#[cfg(test)]
mod scorer_id_tests {
    use super::{DEFAULT_SCORER_ID, DefaultScorer, ROUTE_SCORER_IDS, RouteScorer};

    #[test]
    fn scorer_set_is_append_only() {
        // The exact set — adding a scorer is a deliberate edit to BOTH this
        // literal and the const, never an accident; renaming "default_v1"
        // (an append-only audit discriminant) breaks here.
        assert_eq!(ROUTE_SCORER_IDS, &["default_v1"]);
        // The const and the live default-scorer id never drift.
        assert_eq!(DEFAULT_SCORER_ID, "default_v1");
        assert!(ROUTE_SCORER_IDS.contains(&DefaultScorer.id()));
    }
}

/// proxd's default scorer: the four documented weight tables over the six
/// factors. Stateless.
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultScorer;

impl RouteScorer for DefaultScorer {
    fn id(&self) -> &'static str {
        DEFAULT_SCORER_ID
    }

    fn score(&self, candidates: &[CandidateInput], preset: PolicyPreset) -> Vec<RouteExplanation> {
        let w = weights(preset);

        // Pass 1 — the within-candidate normalization context.
        let min_cost = candidates
            .iter()
            .map(|c| c.blended_cost)
            .fold(f64::INFINITY, f64::min);
        let max_tput = candidates
            .iter()
            .filter_map(|c| c.throughput)
            .fold(0.0_f32, f32::max);
        let size = SizeMetric::choose(candidates);

        // Pass 2 — weight each candidate's sub-scores.
        candidates
            .iter()
            .map(|c| {
                let residency = w.residency * residency_score(c.residency);
                let locality = w.locality * locality_score(c.sovereignty);
                let cost = w.cost * cost_score(c.blended_cost, min_cost);
                let throughput = w.throughput * throughput_score(c.throughput, max_tput);
                let headroom = w.headroom * headroom_score(c.concurrency_budget, c.in_flight);
                let capability = w.capability * capability_score(c, size);
                let total = residency + locality + cost + throughput + headroom + capability;
                RouteExplanation {
                    residency,
                    locality,
                    cost,
                    throughput,
                    headroom,
                    capability,
                    total,
                }
            })
            .collect()
    }
}

/// A preset's weights over the six factors. Each row sums to 1.0.
struct Weights {
    locality: f64,
    residency: f64,
    headroom: f64,
    throughput: f64,
    cost: f64,
    capability: f64,
}

/// The four documented weight tables (design-notes decision 5). The match is
/// exhaustive in-crate; `PolicyPreset` is `#[non_exhaustive]` only for
/// downstream consumers.
fn weights(preset: PolicyPreset) -> Weights {
    match preset {
        PolicyPreset::PreferLocal => Weights {
            locality: 0.40,
            residency: 0.25,
            headroom: 0.15,
            throughput: 0.10,
            cost: 0.05,
            capability: 0.05,
        },
        PolicyPreset::PreferFastest => Weights {
            locality: 0.05,
            residency: 0.30,
            headroom: 0.20,
            throughput: 0.40,
            cost: 0.00,
            capability: 0.05,
        },
        PolicyPreset::PreferCheapest => Weights {
            locality: 0.20,
            residency: 0.15,
            headroom: 0.10,
            throughput: 0.00,
            cost: 0.50,
            capability: 0.05,
        },
        PolicyPreset::PreferLargestModel => Weights {
            locality: 0.10,
            residency: 0.15,
            headroom: 0.10,
            throughput: 0.05,
            cost: 0.05,
            capability: 0.55,
        },
    }
}

fn residency_score(r: Residency) -> f64 {
    match r {
        Residency::Resident => 1.0,
        Residency::Evictable => 0.75,
        Residency::PagedOut => 0.25,
        Residency::NotServed => 0.0,
        // A future residency variant scores like the coldest known state until
        // the scorer is taught about it (conservative; `Residency` is
        // `#[non_exhaustive]`).
        _ => 0.0,
    }
}

fn locality_score(s: SovereigntyClass) -> f64 {
    match s {
        SovereigntyClass::Local => 1.0,
        SovereigntyClass::HostedTrusted => 0.5,
        SovereigntyClass::HostedAggregator => 0.25,
        // A future sovereignty class scores least-local until taught.
        _ => 0.0,
    }
}

/// `min_cost` is the minimum blended cost across all candidates (it may be `0`
/// when a free pool is present, which is exactly when paid peers should score
/// `0` on cost).
fn cost_score(blended: f64, min_cost: f64) -> f64 {
    if blended <= 0.0 {
        1.0
    } else if min_cost <= 0.0 {
        0.0
    } else {
        (min_cost / blended).clamp(0.0, 1.0)
    }
}

fn throughput_score(throughput: Option<f32>, max_tput: f32) -> f64 {
    match throughput {
        None => 0.5,
        Some(v) if max_tput > 0.0 => f64::from((v / max_tput).clamp(0.0, 1.0)),
        Some(_) => 0.5,
    }
}

fn headroom_score(budget: u32, in_flight: u32) -> f64 {
    if budget == 0 {
        return 1.0;
    }
    (f64::from(budget.saturating_sub(in_flight)) / f64::from(budget)).clamp(0.0, 1.0)
}

fn class_base(class: Option<CapabilityClass>) -> f64 {
    match class {
        Some(CapabilityClass::Frontier) => 0.8,
        Some(CapabilityClass::Large) => 0.6,
        Some(CapabilityClass::Mid) => 0.4,
        Some(CapabilityClass::Small) => 0.2,
        // A future class is still "classified" (so it beats unclassified's 0.1)
        // but un-ranked, so it scores at the small-class floor until taught.
        Some(_) => 0.2,
        None => 0.1,
    }
}

fn capability_score(c: &CandidateInput, size: SizeMetric) -> f64 {
    (class_base(c.class) + size.bonus(c)).clamp(0.0, 1.0)
}

/// Which size metric drives the capability bonus, chosen once over the whole
/// candidate set so values are never compared across scales: `total_params` if
/// any candidate reports it, else `context_window`, else none.
#[derive(Debug, Clone, Copy)]
enum SizeMetric {
    Params { max: f64 },
    Context { max: f64 },
    None,
}

impl SizeMetric {
    fn choose(candidates: &[CandidateInput]) -> Self {
        if let Some(max) = candidates
            .iter()
            .filter_map(|c| c.total_params)
            .max()
            .filter(|&m| m > 0)
        {
            return SizeMetric::Params { max: max as f64 };
        }
        if let Some(max) = candidates
            .iter()
            .filter_map(|c| c.context_window)
            .max()
            .filter(|&m| m > 0)
        {
            return SizeMetric::Context {
                max: f64::from(max),
            };
        }
        SizeMetric::None
    }

    /// The `[0, 0.2]` bonus for one candidate under the chosen metric; `0` if
    /// the candidate lacks the metric.
    fn bonus(self, c: &CandidateInput) -> f64 {
        let (value, max) = match self {
            SizeMetric::Params { max } => (c.total_params.map(|v| v as f64), max),
            SizeMetric::Context { max } => (c.context_window.map(f64::from), max),
            SizeMetric::None => return 0.0,
        };
        match value {
            Some(v) if max > 0.0 => 0.2 * (v / max).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
}
