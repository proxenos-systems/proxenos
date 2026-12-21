// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The loud failure for a lane that drops the `smt` feature.
//!
//! Every module of this crate and `tests/lattice_differential.rs` sit behind
//! `smt`, so a test run without it builds an empty crate and passes with the
//! SMT tests unrun. `scripts/gate.sh` and CI set `PROXENOS_REQUIRE_SMT=1`
//! beside `--features proxenos-prover/smt`; this test, always compiled,
//! fails when the variable is set and the feature is not. A plain test run
//! with neither stays green, so a person without libz3 is not asked for it.

#[test]
fn smt_feature_is_on() {
    let required = std::env::var_os("PROXENOS_REQUIRE_SMT").is_some_and(|v| v == "1");
    assert!(
        !required || cfg!(feature = "smt"),
        "PROXENOS_REQUIRE_SMT=1 but proxenos-prover was built without its `smt` feature, \
         so the SMT tests did not run: add `--features proxenos-prover/smt` (needs system libz3)"
    );
}
