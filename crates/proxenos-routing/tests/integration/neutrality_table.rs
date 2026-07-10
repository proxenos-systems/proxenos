// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The byzantion/4.1 neutrality table — the standing regression bar for the
//! locality split (PRD ledger entry 9, normative): **any candidate set
//! containing no mesh peer — hosted included — ranks BYTE-IDENTICALLY to the
//! pre-fleet engine.** "Byte-identically" is literal: per-candidate totals
//! compare via `f64::to_bits`, ranking via the pool-id sequence, and
//! near-miss reports via full equality, against `decide()` run over the
//! frozen [`OldReferenceScorer`] (the pre-4.1 scorer verbatim, installed
//! through the `RouteScorer` seam).
//!
//! The scenarios are the representative slice the PRD names — all-local,
//! local + hosted gate-closed, local + hosted gate-open — each ported from an
//! existing scorer/engine expectation shape and swept across all four
//! presets, plus the ported exact-total literals from the pre-4.1
//! `scoring_regression` snapshot. The proptest sibling
//! ([`neutrality_proptest`]) states the same property over arbitrary no-mesh
//! snapshots.

use crate::common::*;
use proxenos_pools::{CapabilityClass, Residency, SovereigntyClass};
use proxenos_routing::{
    AliasTarget, DefaultScorer, PolicyPreset, RegistrySnapshot, RouteAlias, RouteOutcome,
    RouteRequest, RouterState, decide,
};

/// Run one request through the live engine and the pre-4.1 reference and
/// assert byte-identical outcomes: same variant, same ranking (pool-id
/// sequence), bit-identical per-candidate totals, equal near-miss reports.
fn assert_neutral(snap: &RegistrySnapshot, req: &RouteRequest, state: &RouterState, what: &str) {
    for preset in PRESETS {
        let new = decide(req, snap, state, &DefaultScorer, preset);
        let old = decide(req, snap, state, &OldReferenceScorer, preset);
        match (&new, &old) {
            (RouteOutcome::Decided(n), RouteOutcome::Decided(o)) => {
                assert_eq!(
                    n.chain.iter().map(|c| c.pool_id).collect::<Vec<_>>(),
                    o.chain.iter().map(|c| c.pool_id).collect::<Vec<_>>(),
                    "{what} / {preset:?}: ranking diverged"
                );
                for (nc, oc) in n.chain.iter().zip(&o.chain) {
                    assert_eq!(
                        nc.score.to_bits(),
                        oc.score.to_bits(),
                        "{what} / {preset:?} / {}: total diverged ({} vs {})",
                        nc.pool_id,
                        nc.score,
                        oc.score
                    );
                    assert_eq!(
                        nc.explanation.total.to_bits(),
                        oc.explanation.total.to_bits(),
                        "{what} / {preset:?} / {}: explanation total diverged",
                        nc.pool_id
                    );
                    // The split pair reproduces the old locality contribution
                    // bit-for-bit (the half-split construction).
                    assert_eq!(
                        (nc.explanation.locality + nc.explanation.network_distance).to_bits(),
                        oc.explanation.locality.to_bits(),
                        "{what} / {preset:?} / {}: sovereignty pair diverged from old locality",
                        nc.pool_id
                    );
                    assert!(
                        nc.origin.is_none(),
                        "{what}: no-mesh candidate got an origin"
                    );
                }
                assert_eq!(n.resolution, o.resolution);
                assert_eq!(n.preset, o.preset);
            }
            (RouteOutcome::NoEligible(n), RouteOutcome::NoEligible(o)) => {
                assert_eq!(
                    n, o,
                    "{what} / {preset:?}: near-miss reports diverged (eliminations are covered \
                     by neutrality too — the new stages never fire without a remote pool)"
                );
            }
            (RouteOutcome::Unresolved, RouteOutcome::Unresolved) => {}
            (n, o) => panic!("{what} / {preset:?}: outcome variant diverged: {n:?} vs {o:?}"),
        }
    }
}

/// All-local: three local pools with mixed residency / throughput / classes /
/// in-flight — the everyday single-seat landscape.
#[test]
fn neutrality_all_local() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).budget(4).build())
        .backend(BackendBuilder::lm_studio(bid(2)).budget(2).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "warm-mid")
                .residency(Residency::Resident)
                .throughput(120.0)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(1), "cold-large")
                .residency(Residency::PagedOut)
                .context_window(131_072)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(3), bid(2), "warm-small")
                .residency(Residency::Evictable)
                .throughput(200.0)
                .build(),
        )
        .class("warm-mid", CapabilityClass::Mid)
        .class("cold-large", CapabilityClass::Large)
        .class("warm-small", CapabilityClass::Small)
        .alias(class_alias("proxenos/small", CapabilityClass::Small))
        .build();
    let state = RouterState::new();
    state.set_in_flight(bid(1), 2);

    assert_neutral(&snap, &request("proxenos/small"), &state, "all-local alias");
    assert_neutral(&snap, &request("warm-mid"), &state, "all-local exact");
}

/// Local + hosted with the gate CLOSED: the hosted pool near-misses at the
/// hosted gate — the elimination report must also be byte-identical (the new
/// stages sit before HostedGate and must not steal its attribution).
#[test]
fn neutrality_local_plus_hosted_gate_closed() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .backend(BackendBuilder::anthropic(bid(2)).budget(100).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "local-mid").build())
        .pool(
            PoolBuilder::new(pid(2), bid(2), "hosted-frontier")
                .cost(3.0, 15.0)
                .context_window(200_000)
                .build(),
        )
        .class("local-mid", CapabilityClass::Mid)
        .class("hosted-frontier", CapabilityClass::Frontier)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    // The alias admits only the mid pool by class; a frontier-floor alias
    // would leave the hosted pool as the sole target-match and gate-refuse
    // it — exercise both shapes.
    assert_neutral(
        &snap,
        &request("proxenos/mid"),
        &RouterState::new(),
        "gate-closed mid floor",
    );

    let frontier_only = SnapshotBuilder::new()
        .backend(BackendBuilder::anthropic(bid(2)).budget(100).build())
        .pool(
            PoolBuilder::new(pid(2), bid(2), "hosted-frontier")
                .cost(3.0, 15.0)
                .build(),
        )
        .class("hosted-frontier", CapabilityClass::Frontier)
        .alias(class_alias("proxenos/frontier", CapabilityClass::Frontier))
        .build();
    assert_neutral(
        &frontier_only,
        &request("proxenos/frontier"),
        &RouterState::new(),
        "gate-closed hosted-only (NoEligible)",
    );
}

/// Local + hosted with the gate OPEN: the pre-4.1 `scoring_regression`
/// fixture ported verbatim, with its exact-total literals re-pinned — the
/// before/after table's "before" column, now asserted against the live
/// engine.
#[test]
fn neutrality_gate_open_ported_regression_literals() {
    let gate_open = RouteAlias {
        name: "all".to_string(),
        target: AliasTarget::Class(CapabilityClass::Small),
        policy: None,
        allow_hosted: true,
    };
    let snap = SnapshotBuilder::new()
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
        .build();

    assert_neutral(&snap, &request("all"), &RouterState::new(), "gate-open");

    // The ported pre-4.1 exact totals (the before column): the live engine
    // still produces them, byte-for-byte irrelevant here — these are the
    // human-readable anchors (1e-9, the regression-snapshot idiom).
    let out = decide(
        &request("all"),
        &snap,
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let RouteOutcome::Decided(d) = out else {
        panic!("expected Decided");
    };
    assert_eq!(d.chain[0].pool_id, pid(1));
    assert!((d.chain[0].explanation.total - 0.9216384).abs() < 1e-9);
    assert_eq!(d.chain[1].pool_id, pid(2));
    assert!((d.chain[1].explanation.total - 0.70).abs() < 1e-9);

    let out = decide(
        &request("all"),
        &snap,
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLargestModel,
    );
    let RouteOutcome::Decided(d) = out else {
        panic!("expected Decided");
    };
    assert_eq!(d.chain[0].pool_id, pid(2));
    assert!((d.chain[0].explanation.total - 0.875).abs() < 1e-9);
    assert_eq!(d.chain[1].pool_id, pid(1));
    assert!((d.chain[1].explanation.total - 0.6630224).abs() < 1e-9);
}

/// Requests that constrain (min_context / modality / flavor / overrides) and
/// tie-break-heavy sets stay neutral too — the request surface, not just the
/// landscape.
#[test]
fn neutrality_across_request_shapes() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .backend(BackendBuilder::openrouter(bid(2)).budget(50).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "twin").build())
        .pool(PoolBuilder::new(pid(2), bid(1), "twin").build()) // exact tie → id tie-break
        .pool(
            PoolBuilder::new(pid(3), bid(2), "hosted-twin")
                .cost(1.0, 2.0)
                .build(),
        )
        .class("twin", CapabilityClass::Mid)
        .class("hosted-twin", CapabilityClass::Mid)
        .alias(RouteAlias {
            name: "open".to_string(),
            target: AliasTarget::Class(CapabilityClass::Small),
            policy: Some(PolicyPreset::PreferCheapest),
            allow_hosted: true,
        })
        .build();

    let mut constrained = request("open");
    constrained.min_context = Some(16_384);
    constrained.policy_override = Some(PolicyPreset::PreferFastest);
    assert_neutral(
        &snap,
        &constrained,
        &RouterState::new(),
        "constrained request",
    );

    let mut ctx_miss = request("open");
    ctx_miss.min_context = Some(1_000_000); // everything near-misses ContextWindow
    assert_neutral(&snap, &ctx_miss, &RouterState::new(), "all-context-miss");

    assert_neutral(
        &snap,
        &request("nonexistent-model"),
        &RouterState::new(),
        "unresolved",
    );
}
