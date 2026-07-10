// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Deterministic table tests for capability-class derivation (v1.0/6.1,
//! decision 3): override ▸ facts-thresholds ▸ unclassified, with the threshold
//! edges (8B / 40B / 120B) pinned exactly.

use proxenos_pools::{CapabilityClass, Modality, ModelFacts};
use proxenos_routing::derive_class;

/// Build a `ModelFacts` with the given total-parameter count and otherwise
/// empty/default facts (the derivation only reads `total_params`).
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

#[test]
fn override_wins_over_facts() {
    // An operator label beats whatever the params would imply — even a 1B
    // model labeled Frontier resolves Frontier.
    let got = derive_class(Some(CapabilityClass::Frontier), &facts(Some(1_000_000_000)));
    assert_eq!(got, Some(CapabilityClass::Frontier));
}

#[test]
fn override_wins_even_with_no_facts() {
    let got = derive_class(Some(CapabilityClass::Small), &facts(None));
    assert_eq!(got, Some(CapabilityClass::Small));
}

#[test]
fn no_override_no_params_is_unclassified() {
    // The conservative default: never claim capability from absent information.
    assert_eq!(derive_class(None, &facts(None)), None);
}

#[test]
fn threshold_edges_are_exact() {
    // (params, expected) — the `<` boundaries: 8B / 40B / 120B.
    let cases: &[(u64, CapabilityClass)] = &[
        (0, CapabilityClass::Small),
        (7_999_999_999, CapabilityClass::Small),
        (8_000_000_000, CapabilityClass::Mid), // 8B is NOT < 8B
        (39_999_999_999, CapabilityClass::Mid),
        (40_000_000_000, CapabilityClass::Large), // 40B is NOT < 40B
        (119_999_999_999, CapabilityClass::Large),
        (120_000_000_000, CapabilityClass::Frontier), // 120B is NOT < 120B
        (1_000_000_000_000, CapabilityClass::Frontier),
    ];
    for &(params, expected) in cases {
        assert_eq!(
            derive_class(None, &facts(Some(params))),
            Some(expected),
            "params = {params}",
        );
    }
}
