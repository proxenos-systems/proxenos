// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The property formulation of the byzantion/4.1 neutrality bar: over
//! ARBITRARY no-mesh snapshots and requests, `decide()` with the live scorer
//! ≡ `decide()` with the frozen pre-4.1 [`OldReferenceScorer`] — same outcome
//! variant, same ranking, bit-identical totals (`f64::to_bits`), equal
//! near-miss reports. The deterministic scenario slice lives in the sibling
//! [`neutrality_table`]; default case count 1024 (in code; `PROPTEST_CASES`
//! overrides — the nightly lane runs 10000).

use proptest::prelude::*;

use crate::common::*;
use proxenos_pools::{CapabilityClass, Residency, SovereigntyClass};
use proxenos_routing::{
    AliasTarget, DefaultScorer, PolicyPreset, RouteAlias, RouteOutcome, RouterState, decide,
};

const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

fn residency_of(sel: u8) -> Residency {
    match sel % 4 {
        0 => Residency::Resident,
        1 => Residency::Evictable,
        2 => Residency::PagedOut,
        _ => Residency::NotServed,
    }
}

fn class_of(sel: u8) -> CapabilityClass {
    match sel % 4 {
        0 => CapabilityClass::Small,
        1 => CapabilityClass::Mid,
        2 => CapabilityClass::Large,
        _ => CapabilityClass::Frontier,
    }
}

fn sovereignty_of(sel: u8) -> SovereigntyClass {
    match sel % 3 {
        0 => SovereigntyClass::Local,
        1 => SovereigntyClass::HostedTrusted,
        _ => SovereigntyClass::HostedAggregator,
    }
}

proptest! {
    #![proptest_config(cfg())]

    /// New engine ≡ old engine on every no-mesh snapshot: variant, ranking,
    /// bit-exact totals, near-miss equality.
    #[test]
    fn no_mesh_snapshots_rank_byte_identically(
        backends in prop::collection::vec((0u8..6, 0u32..6, 0u32..8), 1..4),
        pools in prop::collection::vec(
            (
                0usize..4,
                0usize..4,
                0u8..4,
                0.0f64..50.0,
                prop::option::of(1.0f32..300.0),
                prop::option::of(1u32..300_000),
                prop::option::of(1u64..200_000_000_000),
                prop::option::of(0u8..4),
            ),
            1..7,
        ),
        target_sel in 0usize..7,
        allow_hosted in any::<bool>(),
        min_context in prop::option::of(1u32..300_000),
        preset_sel in 0usize..4,
        request_bytes in prop::option::of(0u64..10_000_000),
    ) {
        let models = ["m0", "m1", "m2", "m3"];

        // Backends: mixed sovereignty (hosted included — the neutrality bar
        // explicitly covers hosted candidates), varied budgets + load.
        let mut builder = SnapshotBuilder::new();
        let state = RouterState::new();
        for (i, (sov_sel, budget, in_flight)) in backends.iter().enumerate() {
            let id = bid(i as u128 + 1);
            builder = builder.backend(
                BackendBuilder::local(id)
                    .sovereignty(sovereignty_of(*sov_sel))
                    .budget(*budget)
                    .build(),
            );
            state.set_in_flight(id, *in_flight);
        }

        // Pools: assigned round-robin-by-generation onto the backends.
        for (i, (b_idx, m_idx, res, cost, tput, ctx, params, class)) in pools.iter().enumerate() {
            let backend = bid((b_idx % backends.len()) as u128 + 1);
            let model = models[*m_idx];
            let mut pb = PoolBuilder::new(pid(i as u128 + 1), backend, model)
                .residency(residency_of(*res))
                .cost(*cost, *cost);
            if let Some(t) = tput {
                pb = pb.throughput(*t);
            }
            pb = match ctx {
                Some(c) => pb.context_window(*c),
                None => pb.no_context_window(),
            };
            if let Some(p) = params {
                pb = pb.total_params(*p);
            }
            builder = builder.pool(pb.build());
            if let Some(c) = class {
                builder = builder.class(model, class_of(*c));
            }
        }

        let snap = builder
            .alias(class_alias("floor", CapabilityClass::Mid))
            .alias(RouteAlias {
                name: "open".to_string(),
                target: AliasTarget::Any,
                policy: Some(PolicyPreset::PreferCheapest),
                allow_hosted: true,
            })
            .build();

        // The request: an alias, a model (known or not), gate + constraints.
        let targets = ["floor", "open", "m0", "m1", "m2", "m3", "bogus"];
        let mut req = request(targets[target_sel]);
        req.allow_hosted = allow_hosted;
        req.min_context = min_context;
        req.request_bytes = request_bytes;
        let preset = PRESETS[preset_sel];

        let new = decide(&req, &snap, &state, &DefaultScorer, preset);
        let old = decide(&req, &snap, &state, &OldReferenceScorer, preset);

        match (&new, &old) {
            (RouteOutcome::Decided(n), RouteOutcome::Decided(o)) => {
                prop_assert_eq!(
                    n.chain.iter().map(|c| c.pool_id).collect::<Vec<_>>(),
                    o.chain.iter().map(|c| c.pool_id).collect::<Vec<_>>()
                );
                for (nc, oc) in n.chain.iter().zip(&o.chain) {
                    prop_assert_eq!(
                        nc.explanation.total.to_bits(),
                        oc.explanation.total.to_bits(),
                        "total diverged on {}: {} vs {}",
                        nc.pool_id,
                        nc.explanation.total,
                        oc.explanation.total
                    );
                    prop_assert!(nc.origin.is_none());
                }
                prop_assert_eq!(&n.resolution, &o.resolution);
                prop_assert_eq!(n.preset, o.preset);
            }
            (RouteOutcome::NoEligible(n), RouteOutcome::NoEligible(o)) => {
                prop_assert_eq!(n, o);
            }
            (RouteOutcome::Unresolved, RouteOutcome::Unresolved) => {}
            (n, o) => prop_assert!(false, "outcome variant diverged: {:?} vs {:?}", n, o),
        }
    }
}
