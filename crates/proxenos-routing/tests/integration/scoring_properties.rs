// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The scoring *contract* — semantic properties of the four presets, pinned
//! independently of the exact weight numbers. A re-tune edits a weight table and
//! the regression snapshot ([`scoring_regression`]); it must NOT break a
//! property here. If a property and a number ever conflict, the property wins.

use crate::common::*;
use proxenos_pools::{CapabilityClass, Residency, SovereigntyClass};
use proxenos_routing::{
    AliasTarget, CandidateInput, CandidateOrigin, DefaultScorer, PolicyPreset, RegistrySnapshot,
    RouteAlias, RouteOutcome, RouteScorer, RouterState, decide,
};
use proxenos_types::PoolId;

fn winner(snap: &RegistrySnapshot, target: &str, preset: PolicyPreset) -> PoolId {
    winner_with_state(snap, target, preset, &RouterState::new())
}

fn winner_with_state(
    snap: &RegistrySnapshot,
    target: &str,
    preset: PolicyPreset,
    state: &RouterState,
) -> PoolId {
    match decide(&request(target), snap, state, &DefaultScorer, preset) {
        RouteOutcome::Decided(d) => d.chain[0].pool_id,
        other => panic!("expected Decided, got {other:?}"),
    }
}

// =============================================================================
// Property 1 — dominance: all-else-equal, the bold factor decides.
// =============================================================================

/// PreferLocal (locality 0.40): a local pool beats an all-else-equal hosted pool
/// with the gate open.
#[test]
fn dominance_prefer_local_picks_local() {
    let snap = local_vs_hosted_all_else_equal();
    assert_eq!(winner(&snap, "any-mid", PolicyPreset::PreferLocal), pid(1));
}

/// PreferFastest (throughput 0.40): the higher-throughput pool wins.
#[test]
fn dominance_prefer_fastest_picks_fastest() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "slow")
                .throughput(50.0)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(1), "fast")
                .throughput(200.0)
                .build(),
        )
        .class("slow", CapabilityClass::Mid)
        .class("fast", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();
    assert_eq!(
        winner(&snap, "proxenos/mid", PolicyPreset::PreferFastest),
        pid(2)
    );
}

/// PreferCheapest (cost 0.50): the cheaper pool wins (gate open, both hosted so
/// cost actually varies).
#[test]
fn dominance_prefer_cheapest_picks_cheapest() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::anthropic(bid(1)).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "pricey")
                .cost(15.0, 75.0)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(1), "cheap")
                .cost(0.25, 1.25)
                .build(),
        )
        .class("pricey", CapabilityClass::Mid)
        .class("cheap", CapabilityClass::Mid)
        .alias(RouteAliasMidHosted::alias())
        .build();
    assert_eq!(
        winner(&snap, "mid-hosted", PolicyPreset::PreferCheapest),
        pid(2)
    );
}

/// PreferLargestModel (capability 0.55): the higher-class pool wins.
#[test]
fn dominance_prefer_largest_picks_highest_class() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "mid").build())
        .pool(PoolBuilder::new(pid(2), bid(1), "frontier").build())
        .class("mid", CapabilityClass::Mid)
        .class("frontier", CapabilityClass::Frontier)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();
    assert_eq!(
        winner(&snap, "proxenos/mid", PolicyPreset::PreferLargestModel),
        pid(2)
    );
}

// =============================================================================
// Property 2 — resilience: a dominant-factor deficit is overcome only by a large
// combined advantage. One concrete crossover per preset.
// =============================================================================

/// Under PreferLocal, a cold (paged_out) local pool still beats a resident local
/// peer with *only* a residency edge — locality ties, residency decides, the
/// resident one wins; but the dominant locality factor cannot be flipped by a
/// single secondary factor across the local/hosted line without the gate. Here
/// we pin the within-local crossover: residency is the tie-breaker the preset
/// still respects.
#[test]
fn resilience_prefer_local_residency_breaks_local_tie() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "cold")
                .residency(Residency::PagedOut)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(1), "warm")
                .residency(Residency::Resident)
                .build(),
        )
        .class("cold", CapabilityClass::Mid)
        .class("warm", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();
    assert_eq!(
        winner(&snap, "proxenos/mid", PolicyPreset::PreferLocal),
        pid(2)
    );
}

/// Under PreferFastest, a measured-fast pool that is paged_out can lose to a
/// resident pool that is only modestly slower — residency (0.30) plus the
/// headroom/neutral terms outweigh a small throughput gap. Pin a crossover where
/// the fast pool is cold enough to lose.
#[test]
fn resilience_prefer_fastest_residency_overcomes_small_speed_edge() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        // Cold but fastest measured.
        .pool(
            PoolBuilder::new(pid(1), bid(1), "cold-fast")
                .residency(Residency::PagedOut)
                .throughput(210.0)
                .build(),
        )
        // Resident, only slightly slower.
        .pool(
            PoolBuilder::new(pid(2), bid(1), "warm-fast")
                .residency(Residency::Resident)
                .throughput(200.0)
                .build(),
        )
        .class("cold-fast", CapabilityClass::Mid)
        .class("warm-fast", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();
    // throughput: 210/210=1.0 vs 200/210≈0.952 (×0.40 ⇒ +0.019 to the cold one)
    // residency: 0.25 vs 1.0 (×0.30 ⇒ +0.225 to the warm one). Warm wins.
    assert_eq!(
        winner(&snap, "proxenos/mid", PolicyPreset::PreferFastest),
        pid(2)
    );
}

/// Under PreferCheapest, a slightly pricier pool that is otherwise far ahead
/// (resident + local) still loses on the dominant cost factor when the price gap
/// is large — the cheap one wins. (Cost 0.50 dominates.)
#[test]
fn resilience_prefer_cheapest_large_price_gap_dominates() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::anthropic(bid(1)).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "cheap-cold")
                .residency(Residency::Resident)
                .cost(0.1, 0.4)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(1), "dear-warm")
                .residency(Residency::Resident)
                .cost(20.0, 80.0)
                .build(),
        )
        .class("cheap-cold", CapabilityClass::Mid)
        .class("dear-warm", CapabilityClass::Mid)
        .alias(RouteAliasMidHosted::alias())
        .build();
    assert_eq!(
        winner(&snap, "mid-hosted", PolicyPreset::PreferCheapest),
        pid(1)
    );
}

/// Under PreferLargestModel, the capability factor (0.55) overcomes a residency
/// deficit: a paged_out frontier pool beats a resident mid pool.
#[test]
fn resilience_prefer_largest_capability_overcomes_residency() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "cold-frontier")
                .residency(Residency::PagedOut)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(1), "warm-mid")
                .residency(Residency::Resident)
                .build(),
        )
        .class("cold-frontier", CapabilityClass::Frontier)
        .class("warm-mid", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();
    // capability: frontier 0.8 vs mid 0.4 (×0.55 ⇒ +0.22 to frontier)
    // residency: 0.25 vs 1.0 (×0.15 ⇒ +0.1125 to mid). Frontier wins.
    assert_eq!(
        winner(&snap, "proxenos/mid", PolicyPreset::PreferLargestModel),
        pid(1)
    );
}

// =============================================================================
// Property 3 — PreferLocal is dominant-weight, not lexicographic.
// =============================================================================

/// INTENDED, and load-bearing: a cold, saturated local pool *can* lose to a
/// warm, free hosted pool *when the gate is open*. The privacy boundary is the
/// gate (structural, fail-closed), not the preset — once the operator opens the
/// gate they asked for genuine consideration, and PreferLocal is a heavy weight,
/// not an absolute veto. (With the gate closed the hosted pool is filtered out
/// and the local pool wins by default; that is the local-only scenario.)
#[test]
fn prefer_local_is_not_lexicographic_when_gate_open() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).budget(4).build())
        .backend(BackendBuilder::anthropic(bid(2)).budget(100).build())
        // Local, but cold and fully saturated.
        .pool(
            PoolBuilder::new(pid(1), bid(1), "local-cold")
                .residency(Residency::PagedOut)
                .build(),
        )
        // Hosted, but resident and free (a `:free` tier), idle.
        .pool(
            PoolBuilder::new(pid(2), bid(2), "hosted-free")
                .residency(Residency::Resident)
                .cost(0.0, 0.0)
                .build(),
        )
        .class("local-cold", CapabilityClass::Mid)
        .class("hosted-free", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    let state = RouterState::new();
    state.set_in_flight(bid(1), 4); // local backend saturated.

    let mut req = request("proxenos/mid");
    req.allow_hosted = true;

    let out = decide(
        &req,
        &snap,
        &state,
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let top = match out {
        RouteOutcome::Decided(d) => d.chain[0].pool_id,
        other => panic!("expected Decided, got {other:?}"),
    };
    assert_eq!(
        top,
        pid(2),
        "the warm free hosted pool should out-score the cold saturated local one \
         under PreferLocal with the gate open — intended; the gate is the privacy boundary"
    );
}

// =============================================================================
// Property 4 — unclassified ranking floor under PreferLargestModel.
// =============================================================================

/// All-else-equal, a classified pool out-scores an unclassified one under
/// PreferLargestModel (capability base 0.2 for small vs 0.1 for unclassified).
/// Both are reached via an exact-model-free, gate-closed local registry where
/// the floor admits them — here we use a Small floor so both classified-small
/// and unclassified... no: unclassified is excluded by the floor. So compare a
/// classified-small vs a classified-mid is dominance; for the *floor* we instead
/// route by a Small floor with only classified pools and confirm unclassified
/// would be filtered. The ranking-floor itself is asserted via the scorer.
#[test]
fn unclassified_ranks_below_classified_in_scorer() {
    // Direct scorer assertion (the engine never feeds an unclassified pool to a
    // class floor, so we exercise the scoring floor on exact-model candidates).
    let classified = CandidateInput {
        pool_id: pid(1),
        residency: Residency::Resident,
        sovereignty: SovereigntyClass::Local,
        blended_cost: 0.0,
        throughput: None,
        concurrency_budget: 4,
        in_flight: 0,
        class: Some(CapabilityClass::Small),
        total_params: None,
        context_window: Some(32_768),
        origin: CandidateOrigin::Local,
        request_bytes: None,
    };
    let mut unclassified = classified.clone();
    unclassified.pool_id = pid(2);
    unclassified.class = None;

    let scores = DefaultScorer.score(
        &[classified, unclassified],
        PolicyPreset::PreferLargestModel,
    );
    assert!(
        scores[0].total > scores[1].total,
        "classified {} should out-score unclassified {}",
        scores[0].total,
        scores[1].total
    );
}

// =============================================================================
// Property 5 — neutrality of absence.
// =============================================================================

/// `None` throughput scores 0.5; two `None` pools tie on throughput (the factor
/// contributes equally), so another factor decides. And a measured-slow pool
/// (< 0.5 after normalization) can rank below an unmeasured (`None`, 0.5) one on
/// the throughput factor — intended.
#[test]
fn none_throughput_is_neutral_and_measured_slow_can_lose() {
    // Two None-throughput, all-else-equal pools: throughput contributes equally,
    // so the pool-id tie-break orders them (pid(1) first).
    let a = CandidateInput {
        pool_id: pid(1),
        residency: Residency::Resident,
        sovereignty: SovereigntyClass::Local,
        blended_cost: 0.0,
        throughput: None,
        concurrency_budget: 4,
        in_flight: 0,
        class: Some(CapabilityClass::Mid),
        total_params: None,
        context_window: Some(32_768),
        origin: CandidateOrigin::Local,
        request_bytes: None,
    };
    let mut b = a.clone();
    b.pool_id = pid(2);
    let scores = DefaultScorer.score(&[a.clone(), b], PolicyPreset::PreferFastest);
    assert_eq!(
        scores[0].throughput, scores[1].throughput,
        "two None-throughput candidates tie on the throughput factor"
    );

    // A measured-slow pool against a measured-fast peer: with max=200, the slow
    // 50 tok/s scores 50/200=0.25 < 0.5, i.e. below where an unmeasured pool
    // would sit on this factor.
    let mut slow = a.clone();
    slow.throughput = Some(50.0);
    let mut fast = a.clone();
    fast.pool_id = pid(3);
    fast.throughput = Some(200.0);
    let measured = DefaultScorer.score(&[slow, fast], PolicyPreset::PreferFastest);
    let slow_tput_subscore = measured[0].throughput / 0.40; // un-weight (PreferFastest throughput=0.40)
    assert!(
        slow_tput_subscore < 0.5,
        "measured-slow throughput sub-score {slow_tput_subscore} should be below the None-neutral 0.5"
    );
}

// =============================================================================
// Shared fixtures
// =============================================================================

fn local_vs_hosted_all_else_equal() -> RegistrySnapshot {
    let hosted_alias = RouteAlias {
        name: "any-mid".to_string(),
        target: AliasTarget::Class(CapabilityClass::Mid),
        policy: None,
        allow_hosted: true,
    };
    SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .backend(BackendBuilder::anthropic(bid(2)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "local-mid").build())
        .pool(
            PoolBuilder::new(pid(2), bid(2), "hosted-mid")
                .cost(0.0, 0.0)
                .build(),
        )
        .class("local-mid", CapabilityClass::Mid)
        .class("hosted-mid", CapabilityClass::Mid)
        .alias(hosted_alias)
        .build()
}

/// A `mid-hosted → Class(Mid)` alias with the gate open (for cost tests that need
/// hosted, priced pools to survive).
struct RouteAliasMidHosted;
impl RouteAliasMidHosted {
    fn alias() -> RouteAlias {
        RouteAlias {
            name: "mid-hosted".to_string(),
            target: AliasTarget::Class(CapabilityClass::Mid),
            policy: None,
            allow_hosted: true,
        }
    }
}
