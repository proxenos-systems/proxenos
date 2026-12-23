# owed/release-readiness/t9/149 — The whole-workspace mutation suites do not run the prover's differential test

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-21 — z3-optional, from #979's review (finding 1), on the arbiter's ruling; number assigned by the orchestrator

## The gap

`crates/proxenos-prover/tests/lattice_differential.rs` is the second,
independent check on `HostPattern::is_subset_of`
(`crates/proxenos-capabilities/src/grant.rs`) and
`Binding::is_at_most_as_permissive_as` (`crates/proxenos-grants/src/binding.rs`).
Since #979 it sits behind the prover's `smt` feature. `mutants-file-workspace`
and `mutants-one-workspace` build without that feature, so a mutant in either
file that only the differential kills reads MISSED. The feature cannot simply be
added: cargo-mutants builds its baseline with `--package=<the mutated crate>`,
and cargo refuses another crate's feature there.

## Bounds

The gap is limited to mutation sweeps and to splices run through the plain
`discriminate` suite, which also builds without `smt`; the gate and CI still run
the differential. How many mutants only it kills is not measured; both crates
have their own tests of these orders. One mutant at a time has a route: make it a
patch and run `discriminate-package` with `package=proxenos-prover`,
`features=smt`. `panoptest.toml` and the testing skill name it. It was tried
on 2026-12-21 with one splice in each file (runs
`20261221-204329Z-58675-000000` and `20261221-204341Z-60116-000000`, both MET, and
the control `20261221-204344Z-60533-000000`, VIOLATED).

## Candidate fix

A sweep route for these two files. cargo-mutants 27.1.0 has `--baseline`,
`--test-package` and `--features`; none was tried for this. A route counts only if
a mutant the differential alone kills reads CAUGHT, and the unmutated tree is shown
to pass.
