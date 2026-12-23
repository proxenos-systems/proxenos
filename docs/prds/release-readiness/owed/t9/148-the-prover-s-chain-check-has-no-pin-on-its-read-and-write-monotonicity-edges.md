# owed/release-readiness/t9/148 — The prover's chain check has no pin on its read and write monotonicity edges

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-21 — z3-optional, on the arbiter's ruling; number assigned by the orchestrator

## The gap

`check_exfil_recombination` (`crates/proxenos-prover/src/chain.rs`, lines 101-105)
asserts three attenuation edges per step: read-of-S, the write method, the host
pattern. No test fails when the first two are removed. The documented route
(`mutants-file-features`, chain.rs, `features=smt`; panoptest run
`20261221-111630Z-43975-000000`, base 1e176be8 plus z3-optional's change) caught
6 of 9, 1 unviable, and MISSED `chain.rs:102:53` and `chain.rs:103:51`, both
`replace - with / in check_exfil_recombination`: `i / 1` is `i`, so the read
and write edges become `x[i] ⇒ x[i]`, always true. The reference queries turn on
the host edge (line 104), whose mutants are caught.

## Bounds

Test coverage only: no shipped code path uses the prover. `chain.rs` is
byte-identical to origin/main, so the gap is expected to predate z3-optional,
but the MISSED pair was not measured on main.

See also: the mutation-survivor items `owed/release-readiness/t13/159` and
`owed/release-readiness/t13/160`.

## Candidate fix

One chain query per edge whose verdict depends on that edge alone. For example, a
root that grants no read-of-S cannot reach a chain that holds it. Pin each with
`Unreachable`, and prove the pin discriminates with the two mutants above:
`mutants-file-features`, `features=smt`.
