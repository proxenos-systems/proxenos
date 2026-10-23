// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P7-16's property twin (gortyn/7.3): over any enrolled set and any
//! preference, [`ordered`] is a permutation of its input; the preferred kind
//! (when enrolled) is exactly its prefix; Touch ID precedes the YubiKey
//! everywhere else; and within one kind the input's (file-name) order holds.
//! The table (`ask_factor_tests.rs`) pins named orders; this pins the rule.
//!
//! In `src/`, like every daemon property test: proxd is a binary crate.

use proptest::prelude::*;

use super::*;

fn kind() -> impl Strategy<Value = FactorKind> {
    prop::sample::select(proxenos_grants::approval::FACTOR_KINDS.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn the_order_is_a_stable_preferred_then_native_permutation(
        kinds in prop::collection::vec(kind(), 0..8),
        prefer in prop::option::of(kind()),
    ) {
        // Each item is (kind, its file-name position).
        let items: Vec<(FactorKind, usize)> = kinds.into_iter().zip(0..).collect();
        let out: Vec<(FactorKind, usize)> =
            ordered(&items, prefer, |(k, _)| *k).into_iter().copied().collect();

        let mut sorted_in = items.clone();
        sorted_in.sort_by_key(|(_, i)| *i);
        let mut sorted_out = out.clone();
        sorted_out.sort_by_key(|(_, i)| *i);
        prop_assert_eq!(sorted_out, sorted_in, "a permutation");

        let preferred = out.iter().take_while(|(k, _)| Some(*k) == prefer).count();
        prop_assert_eq!(
            preferred,
            items.iter().filter(|(k, _)| Some(*k) == prefer).count(),
            "the preferred kind is exactly the prefix"
        );
        for pair in out[preferred..].windows(2) {
            let [(a, i), (b, j)] = pair else { unreachable!() };
            prop_assert!(
                native_rank(*a) <= native_rank(*b),
                "native first after the preference"
            );
            if a == b {
                prop_assert!(i < j, "file-name order within a kind");
            }
        }
        for pair in out[..preferred].windows(2) {
            prop_assert!(pair[0].1 < pair[1].1, "file-name order within the preference");
        }
    }
}
