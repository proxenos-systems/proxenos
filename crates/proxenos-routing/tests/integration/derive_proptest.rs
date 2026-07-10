// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property tests for capability-class derivation (v1.0/6.1, decision 3).
//!
//! Default case count is 1024 per test (set in code so PR runs are
//! deterministic). The `PROPTEST_CASES` environment variable still takes
//! precedence — the planned nightly CI lane runs with `PROPTEST_CASES=10000`.

use proptest::prelude::*;
use proxenos_pools::{CapabilityClass, Modality, ModelFacts};
use proxenos_routing::derive_class;

/// Default case count for these property tests. Override via `PROPTEST_CASES=N`.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

fn facts(total_params: Option<u64>) -> ModelFacts {
    ModelFacts {
        total_params,
        active_params: None,
        context_window: None,
        modality: vec![Modality::Text],
        quantization: None,
        mtp_capable: false,
        family: None,
        size_bytes: None,
    }
}

/// A total order on the classes (Small < Mid < Large < Frontier) for the
/// monotonicity property.
fn rank(c: CapabilityClass) -> u8 {
    match c {
        CapabilityClass::Small => 0,
        CapabilityClass::Mid => 1,
        CapabilityClass::Large => 2,
        CapabilityClass::Frontier => 3,
        _ => unreachable!("CapabilityClass is exhaustive in v1"),
    }
}

fn class_of_rank(r: u8) -> CapabilityClass {
    match r {
        0 => CapabilityClass::Small,
        1 => CapabilityClass::Mid,
        2 => CapabilityClass::Large,
        _ => CapabilityClass::Frontier,
    }
}

proptest! {
    #![proptest_config(cfg())]

    /// An operator override always wins outright, regardless of facts.
    #[test]
    fn override_always_wins(r in 0u8..4, params in any::<Option<u64>>()) {
        let o = class_of_rank(r);
        prop_assert_eq!(derive_class(Some(o), &facts(params)), Some(o));
    }

    /// The facts-threshold derivation is monotonic non-decreasing in
    /// `total_params`: more params never yields a lower class.
    #[test]
    fn threshold_monotonic(a in any::<u64>(), b in any::<u64>()) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let clo = derive_class(None, &facts(Some(lo))).expect("params present => Some");
        let chi = derive_class(None, &facts(Some(hi))).expect("params present => Some");
        prop_assert!(rank(clo) <= rank(chi));
    }

    /// Absent both an override and params, the result is always unclassified.
    #[test]
    fn no_information_is_unclassified(_seed in any::<u8>()) {
        prop_assert_eq!(derive_class(None, &facts(None)), None);
    }
}
