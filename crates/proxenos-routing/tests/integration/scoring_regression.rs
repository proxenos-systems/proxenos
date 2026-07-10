// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Numeric regression — exact weighted totals for one fixed snapshot under two
//! presets, hand-computed from the weight tables and the sub-score definitions.
//! Kept separate from the semantic properties ([`scoring_properties`]) on
//! purpose: re-tuning a weight edits one table and the literals here, not the
//! contract. If a property and a literal ever disagree, the property wins.

use crate::common::*;
use proxenos_pools::{CapabilityClass, SovereigntyClass};
use proxenos_routing::{
    AliasTarget, DefaultScorer, PolicyPreset, RegistrySnapshot, RouteAlias, RouteOutcome,
    RouterState, decide,
};

/// `|a − b| < 1e-9` — generous against f64 rounding, tight enough to catch any
/// weight change.
fn approx(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 1e-9, "{what}: {a} != {b}");
}

/// A local-mid pool (free, resident, ctx 32_768) and a hosted-trusted frontier
/// pool (priced, resident, ctx 200_000), both admitted by a gate-open Small
/// floor. `RouterState` empty (both backends idle).
fn fixed_snapshot() -> RegistrySnapshot {
    let gate_open = RouteAlias {
        name: "all".to_string(),
        target: AliasTarget::Class(CapabilityClass::Small),
        policy: None,
        allow_hosted: true,
    };
    SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).budget(4).build())
        .backend(
            BackendBuilder::anthropic(bid(2))
                .sovereignty(SovereigntyClass::HostedTrusted)
                .budget(100)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(1), bid(1), "local-mid")
                .context_window(32_768)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(2), "hosted-frontier")
                .cost(3.0, 15.0)
                .context_window(200_000)
                .build(),
        )
        .class("local-mid", CapabilityClass::Mid)
        .class("hosted-frontier", CapabilityClass::Frontier)
        .alias(gate_open)
        .build()
}

#[test]
fn prefer_local_exact_totals() {
    let snap = fixed_snapshot();
    let out = decide(
        &request("all"),
        &snap,
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let chain = match out {
        RouteOutcome::Decided(d) => d.chain,
        other => panic!("expected Decided, got {other:?}"),
    };

    // local-mid wins under PreferLocal (the sovereignty + distance pair —
    // the byzantion/4.1 half-split of the old 0.40 locality weight —
    // dominates; the TOTALS are the pre-split literals, unchanged: the
    // neutrality property).
    assert_eq!(chain[0].pool_id, pid(1));
    let e0 = &chain[0].explanation;
    approx(e0.residency, 0.25, "local residency"); // 0.25 × 1.0
    approx(e0.locality, 0.20, "local locality"); // 0.20 × 1.0 (sovereignty half)
    approx(e0.network_distance, 0.20, "local network_distance"); // 0.20 × 1.0 (local pin)
    approx(e0.cost, 0.05, "local cost"); // 0.05 × 1.0 (free)
    approx(e0.throughput, 0.05, "local throughput"); // 0.10 × 0.5 (None)
    approx(e0.headroom, 0.15, "local headroom"); // 0.15 × 1.0 (idle)
    approx(e0.capability, 0.0216384, "local capability"); // 0.05 × (0.4 + 0.2×32768/200000)
    approx(e0.total, 0.9216384, "local total"); // pre-4.1 literal, unchanged
    approx(chain[0].score, e0.total, "score == total");

    // hosted-frontier second: cost 0 (a free peer exists), the sovereignty
    // pair halved by the HostedTrusted sub-score (and the hosted pin mirrors
    // it onto network_distance).
    assert_eq!(chain[1].pool_id, pid(2));
    let e1 = &chain[1].explanation;
    approx(e1.locality, 0.10, "hosted locality"); // 0.20 × 0.5
    approx(e1.network_distance, 0.10, "hosted network_distance"); // 0.20 × 0.5 (the pin)
    approx(e1.cost, 0.0, "hosted cost"); // 0.05 × 0.0 (min_cost == 0)
    approx(e1.capability, 0.05, "hosted capability"); // 0.05 × (0.8 + 0.2×1.0)
    approx(e1.total, 0.70, "hosted total"); // pre-4.1 literal, unchanged
}

#[test]
fn prefer_largest_flips_the_winner() {
    let snap = fixed_snapshot();
    let out = decide(
        &request("all"),
        &snap,
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLargestModel,
    );
    let chain = match out {
        RouteOutcome::Decided(d) => d.chain,
        other => panic!("expected Decided, got {other:?}"),
    };

    // Under PreferLargestModel (capability 0.55), the frontier pool wins despite
    // being hosted and priced.
    assert_eq!(chain[0].pool_id, pid(2));
    approx(chain[0].explanation.capability, 0.55, "frontier capability"); // 0.55 × 1.0
    approx(chain[0].explanation.total, 0.875, "frontier total");

    assert_eq!(chain[1].pool_id, pid(1));
    approx(chain[1].explanation.capability, 0.2380224, "mid capability"); // 0.55 × 0.432768
    approx(chain[1].explanation.total, 0.6630224, "mid total");
}
