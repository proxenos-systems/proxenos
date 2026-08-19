// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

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
//! | `locality` | the SOVEREIGNTY factor (byzantion/4.1): Local 1.0 · HostedTrusted 0.5 · HostedAggregator 0.25 — a mesh peer's pools arrive sovereignty-`Local` and score 1.0 |
//! | `cost` | blended = input + output \$/mtok; `≤ 0` (free/local) ⇒ 1.0; else `min(blended)/blended` over candidates (a free peer drives paid ones to 0) |
//! | `throughput` | `None` ⇒ 0.5 neutral; else `this / max(measured)`; no measured candidate ⇒ all 0.5 |
//! | `headroom` | `budget == 0` ⇒ 1.0; else `((budget − in_flight) / budget)` clamped to `[0,1]` |
//! | `capability` | class base (frontier 0.8 · large 0.6 · mid 0.4 · small 0.2 · unclassified 0.1) + a `[0,0.2]` size bonus (total_params, else context_window, normalized within candidates) |
//! | `network_distance` | (byzantion/4.1) local candidates 1.0 · hosted candidates = their own `locality` sub-score (the neutrality pin) · mesh peers RTT-and-request-shape-derived, `None` RTT ⇒ 0.5 neutral |
//!
//! Cost, throughput, and the capability bonus are **within-candidate
//! normalized** — request-relative and self-calibrating; deterministic because
//! the candidate set is fixed per request.
//!
//! ## The locality split and the neutrality property (byzantion/4.1)
//!
//! One axis used to do double duty: "local" meant both *in my trust domain*
//! and *zero network hops* — a mesh peer breaks that (sovereignty-`Local`,
//! network-distant; `future/0033` §3). The split: `locality` keeps its name
//! and per-sovereignty sub-score values as the sovereignty factor, and
//! `network_distance` is appended. Each preset's old locality weight is
//! **split exactly in half** between the two, and for every non-mesh
//! candidate the `network_distance` sub-score is PINNED to the candidate's
//! own `locality` sub-score. That construction makes the **neutrality
//! property** hold bit-exactly, not just approximately: with `w/2` a
//! power-of-two division (exact, commutes with IEEE-754 rounding),
//! `(w/2)·x + (w/2)·x` reproduces `fl(w·x)` bit-for-bit — and
//! [`RouteScorer::score`] sums the pair FIRST, preserving the pre-fleet
//! engine's exact addition sequence. So any candidate set containing no mesh
//! peer (hosted included) produces byte-identical totals and ranking to the
//! pre-4.1 engine (the table-pinned normative bar; the new factor only
//! discriminates where the old engine had no opinion). Request-shape scaling
//! happens factor-value-side — the weight tables stay static per preset.

use proxenos_pools::{CapabilityClass, Residency, SovereigntyClass};
use proxenos_types::PoolId;

use crate::types::{PolicyPreset, RouteExplanation};

/// Where a candidate's backend lives, for the `network_distance` factor
/// (byzantion/4.1). Structural — set by the engine from which snapshot map
/// the backend resolved in, never from a node-name comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateOrigin {
    /// A locally-owned backend (hosted providers included — the hop to a
    /// hosted API is priced into the `locality` sub-score the neutrality pin
    /// mirrors, not measured as mesh distance).
    Local,
    /// A mesh peer's backend, with the advisory smoothed RTT to that peer
    /// (`None` = unmeasured ⇒ the factor scores 0.5 neutral).
    MeshPeer {
        /// Advisory round-trip time to the owning peer, in milliseconds.
        rtt_ms: Option<u32>,
    },
}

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
    /// Whether the backend is local or a mesh peer's, with the advisory RTT
    /// (byzantion/4.1) — the `network_distance` factor's structural input.
    pub origin: CandidateOrigin,
    /// The request body size in bytes (byzantion/4.1) — request-level,
    /// replicated per candidate so the [`RouteScorer`] seam's signature stays
    /// put. `None` = unstated (dry-run) ⇒ no shape scaling.
    pub request_bytes: Option<u64>,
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
        //
        // Both folds drop non-finite inputs before they can set the context.
        // `f64::min` and `f32::max` IGNORE NaN (they return the other operand),
        // so a NaN never wins either fold on its own — but a `+Inf` throughput
        // becomes `max_tput` and then collapses every honest candidate's
        // sub-score to 0.0 while yielding `Inf/Inf = NaN` for itself, and a
        // `-Inf` cost becomes `min_cost` and zeroes every honest cost score.
        // Filtering is the only way the context stays a real normalizer.
        // Purely additive: for finite inputs both folds are unchanged, which
        // is what keeps the ADR 0017 neutrality pin exact.
        let min_cost = candidates
            .iter()
            .map(|c| c.blended_cost)
            .filter(|c| c.is_finite())
            .fold(f64::INFINITY, f64::min);
        let max_tput = candidates
            .iter()
            .filter_map(|c| c.throughput)
            .filter(|t| t.is_finite())
            .fold(0.0_f32, f32::max);
        let size = SizeMetric::choose(candidates);

        // Pass 2 — weight each candidate's sub-scores.
        candidates
            .iter()
            .map(|c| {
                let residency = w.residency * residency_score(c.residency);
                let locality = w.locality * locality_score(c.sovereignty);
                let network_distance = w.network_distance * network_distance_score(c);
                let cost = w.cost * cost_score(c.blended_cost, min_cost);
                let throughput = w.throughput * throughput_score(c.throughput, max_tput);
                let headroom = w.headroom * headroom_score(c.concurrency_budget, c.in_flight);
                let capability = w.capability * capability_score(c, size);
                // The (locality + network_distance) pair sums FIRST: for a
                // non-mesh candidate the two contributions are (w/2)·x each
                // (the half-split + the neutrality pin), so the pair
                // reproduces the pre-4.1 locality contribution fl(w·x)
                // bit-for-bit and the remaining addition sequence is exactly
                // the pre-fleet engine's — the neutrality property is
                // arithmetic, not approximate (module docs).
                let total = residency
                    + (locality + network_distance)
                    + cost
                    + throughput
                    + headroom
                    + capability;
                RouteExplanation {
                    residency,
                    locality,
                    cost,
                    throughput,
                    headroom,
                    capability,
                    network_distance,
                    total,
                }
            })
            .collect()
    }
}

/// A preset's weights over the seven factors. Each row sums to 1.0.
struct Weights {
    locality: f64,
    network_distance: f64,
    residency: f64,
    headroom: f64,
    throughput: f64,
    cost: f64,
    capability: f64,
}

/// The four documented weight tables (design-notes decision 5; the
/// byzantion/4.1 locality split). Each preset's pre-4.1 `locality` weight is
/// split EXACTLY in half between `locality` (sovereignty) and
/// `network_distance` — the halving is what makes the neutrality property
/// bit-exact (module docs), so a re-tune that changes the 50/50 ratio must
/// re-derive the neutrality argument, not just the literals. The match is
/// exhaustive in-crate; `PolicyPreset` is `#[non_exhaustive]` only for
/// downstream consumers.
fn weights(preset: PolicyPreset) -> Weights {
    match preset {
        PolicyPreset::PreferLocal => Weights {
            locality: 0.20,
            network_distance: 0.20,
            residency: 0.25,
            headroom: 0.15,
            throughput: 0.10,
            cost: 0.05,
            capability: 0.05,
        },
        PolicyPreset::PreferFastest => Weights {
            locality: 0.025,
            network_distance: 0.025,
            residency: 0.30,
            headroom: 0.20,
            throughput: 0.40,
            cost: 0.00,
            capability: 0.05,
        },
        PolicyPreset::PreferCheapest => Weights {
            locality: 0.10,
            network_distance: 0.10,
            residency: 0.15,
            headroom: 0.10,
            throughput: 0.00,
            cost: 0.50,
            capability: 0.05,
        },
        PolicyPreset::PreferLargestModel => Weights {
            locality: 0.05,
            network_distance: 0.05,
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

/// The RTT reference for the mesh-peer distance sub-score: an effective RTT of
/// this many milliseconds scores 0.5. Non-normative tuning constants (this and
/// [`SHAPE_REF_BYTES`]) — the normative properties are the ones the tables
/// pin: monotone-decreasing in RTT, monotone-nondecreasing in request size,
/// bounded `(0, 1]`, and 0.5-neutral when RTT is unmeasured.
const NEUTRAL_RTT_MS: f64 = 50.0;

/// The request-size scale for distance amortization: each additional
/// `SHAPE_REF_BYTES` of body (log₂-scaled) discounts the effective RTT — a
/// big-prefill request tolerates distance a short interactive one doesn't
/// (`future/0033` §3). 64 KiB.
const SHAPE_REF_BYTES: f64 = 65_536.0;

/// The `network_distance` sub-score (byzantion/4.1 — the locality split's
/// second half):
///
/// - **local candidates** (including hosted providers): the candidate's own
///   `locality` sub-score — 1.0 for `Local` sovereignty, the hosted values
///   for hosted. This pin is what makes the neutrality property hold by
///   construction (module docs): the factor only *discriminates* between
///   mesh peers, where the pre-4.1 engine had no opinion.
/// - **mesh peers, RTT unmeasured**: 0.5 neutral (the `throughput` idiom).
/// - **mesh peers, RTT measured**: `REF / (REF + rtt/shape)` where `shape`
///   grows logarithmically with the request body size — near beats far, and
///   a large-prefill request discounts the same RTT.
fn network_distance_score(c: &CandidateInput) -> f64 {
    match c.origin {
        CandidateOrigin::Local => locality_score(c.sovereignty),
        CandidateOrigin::MeshPeer { rtt_ms: None } => 0.5,
        CandidateOrigin::MeshPeer { rtt_ms: Some(rtt) } => {
            let shape = 1.0 + (1.0 + c.request_bytes.unwrap_or(0) as f64 / SHAPE_REF_BYTES).log2();
            let effective_rtt = f64::from(rtt) / shape;
            (NEUTRAL_RTT_MS / (NEUTRAL_RTT_MS + effective_rtt)).clamp(0.0, 1.0)
        }
    }
}

/// `min_cost` is the minimum blended cost across all candidates (it may be `0`
/// when a free pool is present, which is exactly when paid peers should score
/// `0` on cost).
fn cost_score(blended: f64, min_cost: f64) -> f64 {
    // A non-finite blended cost is not a price. Score it WORST rather than
    // neutral — an unusable cost must never out-rank a real one — and do it
    // before the `clamp`, which returns `self` when both comparisons are false
    // and therefore passes a NaN straight into `total`.
    if !blended.is_finite() {
        return 0.0;
    }
    if blended <= 0.0 {
        1.0
    } else if !min_cost.is_finite() || min_cost <= 0.0 {
        0.0
    } else {
        (min_cost / blended).clamp(0.0, 1.0)
    }
}

fn throughput_score(throughput: Option<f32>, max_tput: f32) -> f64 {
    match throughput {
        None => 0.5,
        // A non-finite sample is not a measurement: treat it exactly like an
        // uncalibrated pool (the `None` idiom) instead of letting it through
        // the `clamp`, which returns `self` on a NaN. Without this arm the NaN
        // reaches `RouteExplanation::total`, and `f64::total_cmp` — the
        // ranking comparator — is a totalOrder in which `+NaN` is the MAXIMUM,
        // so the poisoned candidate ranks FIRST.
        Some(v) if !v.is_finite() => 0.5,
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
