// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The down set's invariants over random pull sequences from one peer that
//! behaves like a real serving seat: every backend it still has is projected
//! with its reachability, and pools are listed only for reachable backends.

use std::collections::BTreeSet;

use proptest::prelude::*;
use proxenos_pools::{FleetView, Reachability};

use super::{POLL, node, pool, t, view};

const BACKENDS: u8 = 3;
const MODELS: [&str; 3] = ["m0", "m1", "m2"];

/// One backend in one pull.
#[derive(Debug, Clone)]
enum Backend {
    Removed,
    Down,
    /// Reachable, serving the models whose bit is set.
    Up(u8),
}

fn backend() -> impl Strategy<Value = Backend> {
    prop_oneof![
        1 => Just(Backend::Removed),
        3 => Just(Backend::Down),
        3 => (0u8..8).prop_map(Backend::Up),
    ]
}

type Pull = Vec<Backend>;

/// (model index, backend number) pairs.
type Keys = BTreeSet<(usize, u8)>;

fn served(pull: &Pull) -> Keys {
    let mut keys = Keys::new();
    for (i, b) in pull.iter().enumerate() {
        if let Backend::Up(bits) = b {
            for (m, _) in MODELS.iter().enumerate() {
                if bits & (1 << m) != 0 {
                    keys.insert((m, i as u8 + 1));
                }
            }
        }
    }
    keys
}

fn observed_down(fv: &FleetView, now: i64) -> Keys {
    let mut keys = Keys::new();
    for (m, model) in MODELS.iter().enumerate() {
        for e in fv.down_backends_for(model, t(now)) {
            assert_eq!(e.model_variant_id, *model);
            let b = (1..=BACKENDS).find(|b| node(*b) == e.node).unwrap();
            keys.insert((m, b));
        }
    }
    keys
}

/// [`observed_down`] through `down_backends_any`, one key per entry: no entry
/// merged or repeated, each keyed by its own `model_variant_id`.
fn observed_down_any(fv: &FleetView, now: i64) -> Vec<(usize, u8)> {
    let mut keys: Vec<_> = fv
        .down_backends_any(t(now))
        .into_iter()
        .map(|e| {
            let m = MODELS
                .iter()
                .position(|x| *x == e.model_variant_id)
                .unwrap();
            let b = (1..=BACKENDS).find(|b| node(*b) == e.node).unwrap();
            (m, b)
        })
        .collect();
    keys.sort();
    keys
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn the_down_set_is_exactly_the_carried_unserved_models_of_down_views(
        pulls in prop::collection::vec(prop::collection::vec(backend(), BACKENDS as usize), 1..12),
    ) {
        let fv = FleetView::new(POLL);
        let mut prev_served = Keys::new();
        let mut prev_down = Keys::new();
        for (step, pull) in pulls.iter().enumerate() {
            let mut views = Vec::new();
            let mut pools = Vec::new();
            for (i, b) in pull.iter().enumerate() {
                let n = i as u8 + 1;
                match b {
                    Backend::Removed => {}
                    Backend::Down => views.push(view(n, Reachability::Unreachable)),
                    Backend::Up(_) => views.push(view(n, Reachability::Reachable)),
                }
            }
            let now_served = served(pull);
            for (m, b) in &now_served {
                pools.push(pool(*b, MODELS[*m]));
            }
            let now = 1000 + 30 * step as i64;
            fv.ingest("dev-a", views, pools, None, t(now));
            let down = observed_down(&fv, now);
            // An Any alias asks for exactly the union of the per-model sets.
            prop_assert_eq!(observed_down_any(&fv, now), down.iter().copied().collect::<Vec<_>>());

            let is_down = |b: u8| matches!(pull[b as usize - 1], Backend::Down);
            for (m, b) in &down {
                // Only a backend whose view is in this pull and reads Unreachable.
                prop_assert!(is_down(*b), "{:?} down on a view that is not Unreachable", (m, b));
                // Never a model this pull still lists.
                prop_assert!(!now_served.contains(&(*m, *b)));
                // Only something the peer advertised before, or already carried.
                prop_assert!(prev_served.contains(&(*m, *b)) || prev_down.contains(&(*m, *b)));
            }
            // Complete: everything advertised last pull on a now-down view is down.
            for (m, b) in &prev_served {
                if is_down(*b) {
                    prop_assert!(down.contains(&(*m, *b)), "{:?} lost on its first down pull", (m, b));
                }
            }
            // The routable read is exactly this pull's pools: nothing carried leaks in.
            let read: Keys = fv.read(t(now))[0]
                .pools
                .iter()
                .map(|p| {
                    let m = MODELS.iter().position(|x| *x == p.model_variant_id).unwrap();
                    let b = (1..=BACKENDS).find(|b| node(*b) == p.node).unwrap();
                    (m, b)
                })
                .collect();
            prop_assert_eq!(&read, &now_served);

            prev_served = now_served;
            prev_down = down;
        }
    }
}
