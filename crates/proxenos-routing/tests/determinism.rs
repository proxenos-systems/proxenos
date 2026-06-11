// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Determinism: identical inputs ⇒ identical chain, and the documented
//! pool-id-lexicographic tie-break for equal scores. Routing is the decision
//! layer phase-7 dispatches through, so a stable, reproducible chain is the
//! contract.

mod common;

use common::*;
use proxenos_pools::CapabilityClass;
use proxenos_routing::{
    DefaultScorer, PolicyPreset, RegistrySnapshot, RouteOutcome, RouterState, decide,
};

fn route(snap: &RegistrySnapshot, target: &str, preset: PolicyPreset) -> RouteOutcome {
    decide(
        &request(target),
        snap,
        &RouterState::new(),
        &DefaultScorer,
        preset,
    )
}

/// Two all-else-equal pools have equal totals; the chain orders them by pool id
/// ascending, regardless of the order they appear in the snapshot.
#[test]
fn equal_scores_break_by_pool_id_lexicographic() {
    // pid(2) is added to the pools Vec *before* pid(1), so a correct result
    // comes from the sort, not insertion order.
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(PoolBuilder::new(pid(2), bid(1), "twin-b").build())
        .pool(PoolBuilder::new(pid(1), bid(1), "twin-a").build())
        .class("twin-a", CapabilityClass::Mid)
        .class("twin-b", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    let chain = match route(&snap, "proxenos/mid", PolicyPreset::PreferLocal) {
        RouteOutcome::Decided(d) => d.chain,
        other => panic!("expected Decided, got {other:?}"),
    };
    assert_eq!(chain.len(), 2);
    // Equal totals…
    assert!((chain[0].score - chain[1].score).abs() < 1e-12);
    // …ordered by id ascending.
    assert_eq!(chain[0].pool_id, pid(1));
    assert_eq!(chain[1].pool_id, pid(2));
}

/// The same request decided twice yields an identical outcome.
#[test]
fn repeated_decisions_are_identical() {
    let snap = mixed_snapshot();
    for preset in PRESETS {
        let a = route(&snap, "proxenos/small", preset);
        let b = route(&snap, "proxenos/small", preset);
        assert_eq!(a, b, "preset {preset:?} not reproducible");
    }
}

/// Pool input order does not affect the result: a snapshot with the pools in
/// reverse Vec order produces the identical sorted chain (and near-miss order).
#[test]
fn input_order_does_not_change_the_chain() {
    let forward = mixed_snapshot();
    let reversed = mixed_snapshot_reversed();
    for preset in PRESETS {
        let a = route(&forward, "proxenos/small", preset);
        let b = route(&reversed, "proxenos/small", preset);
        assert_eq!(a, b, "preset {preset:?} depends on input order");
    }
}

// Three local pools across classes/residencies on one backend, plus a gate-open
// small floor so all three survive and the chain is non-trivial.
fn mixed_snapshot() -> RegistrySnapshot {
    use proxenos_pools::Residency;
    SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "s")
                .residency(Residency::Resident)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(1), "m")
                .residency(Residency::Evictable)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(3), bid(1), "l")
                .residency(Residency::PagedOut)
                .build(),
        )
        .class("s", CapabilityClass::Small)
        .class("m", CapabilityClass::Mid)
        .class("l", CapabilityClass::Large)
        .alias(class_alias("proxenos/small", CapabilityClass::Small))
        .build()
}

fn mixed_snapshot_reversed() -> RegistrySnapshot {
    use proxenos_pools::Residency;
    SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(
            PoolBuilder::new(pid(3), bid(1), "l")
                .residency(Residency::PagedOut)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(1), "m")
                .residency(Residency::Evictable)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(1), bid(1), "s")
                .residency(Residency::Resident)
                .build(),
        )
        .class("s", CapabilityClass::Small)
        .class("m", CapabilityClass::Mid)
        .class("l", CapabilityClass::Large)
        .alias(class_alias("proxenos/small", CapabilityClass::Small))
        .build()
}
