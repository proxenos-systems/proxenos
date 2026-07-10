// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Differential test: the SMT encoding in `proxenos_prover::lattice_smt` is
//! an independent second implementation of the host-pattern lattice, checked
//! against the hand-written `HostPattern::is_subset_of` in
//! `proxenos_capabilities::grant`.
//!
//! For every generated `(child, parent)` pair we compare:
//!   - the Rust verdict `child.is_subset_of(parent)` (a `bool`); against
//!   - a one-step `host_leq` solve: assert the ground predicate, `check()`,
//!     and read `Sat` as "subset holds".
//!
//! Agreement on every input means a bug in the Rust `match` and a bug in the
//! SMT encoding cannot share a blind spot — the same spirit as the
//! `compile_fail` doctests that pin `CapabilityCheckPass` / `Secret`.
//!
//! Sibling to `proxenos-capabilities/tests/attenuation_proptest.rs`, which
//! checks the Rust impl against hand-written table expectations; this checks
//! it against an independent formalization. Default 1024 cases; override with
//! `PROPTEST_CASES` (the nightly lane runs `PROPTEST_CASES=10000`).

use proptest::prelude::*;
use proxenos_capabilities::HostPattern;
use proxenos_prover::lattice_smt::host_leq;
use z3::ast::{Int, String as Z3String};
use z3::{SatResult, Solver};

/// Default case count, matching the repo convention in
/// `attenuation_proptest.rs`. Override via `PROPTEST_CASES`.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// Fixed alphabet of host patterns, in the spirit of the `dns_host_strategy`
/// in `attenuation_proptest.rs`: a small, hand-picked set that exercises
/// apex/subdomain/suffix/exact relationships and keeps Z3's string theory
/// tractable. Includes a no-leading-dot `SuffixMatch` (apex-inclusive under
/// `ends_with`) to cover that corner.
fn host_pattern_strategy() -> impl Strategy<Value = HostPattern> {
    prop_oneof![
        Just(HostPattern::Any),
        Just(HostPattern::Exact("github.com".to_string())),
        Just(HostPattern::Exact("api.github.com".to_string())),
        Just(HostPattern::Exact("gitlab.com".to_string())),
        Just(HostPattern::SuffixMatch(".github.com".to_string())),
        Just(HostPattern::SuffixMatch(".com".to_string())),
        Just(HostPattern::SuffixMatch("github.com".to_string())),
        Just(HostPattern::SuffixMatch(".openai.com".to_string())),
    ]
}

/// Map a `HostPattern` to the `(tag, val)` SMT encoding used by `host_leq`.
fn host_to_smt(h: &HostPattern) -> (Int, Z3String) {
    use proxenos_prover::lattice_smt::{TAG_ANY, TAG_EXACT, TAG_SUFFIX};
    match h {
        HostPattern::Exact(s) => (Int::from_i64(TAG_EXACT), Z3String::from(s.as_str())),
        HostPattern::SuffixMatch(s) => (Int::from_i64(TAG_SUFFIX), Z3String::from(s.as_str())),
        HostPattern::Any => (Int::from_i64(TAG_ANY), Z3String::from("")),
    }
}

proptest! {
    #![proptest_config(cfg())]

    /// The hand-written `match` and the SMT encoding must agree on every pair.
    #[test]
    fn host_leq_matches_is_subset_of(
        child in host_pattern_strategy(),
        parent in host_pattern_strategy(),
    ) {
        let rust_says = child.is_subset_of(&parent);

        let (ct, cv) = host_to_smt(&child);
        let (pt, pv) = host_to_smt(&parent);
        let solver = Solver::new();
        solver.assert(host_leq(&ct, &cv, &pt, &pv));
        let smt_says = matches!(solver.check(), SatResult::Sat);

        prop_assert_eq!(
            rust_says,
            smt_says,
            "lattice disagreement: child={:?} parent={:?} (rust={}, smt={})",
            child,
            parent,
            rust_says,
            smt_says
        );
    }
}
