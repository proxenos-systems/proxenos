| Id | Date | Decision |
|---|---|---|
| rr-z3-optional-2 | 2026-12-21 | Operator: the prover's z3 dependency goes behind an `smt` feature, off by default, so building from source needs no libz3; the Prerequisites line names libz3 only for the full gate and CI. [§](#rr-z3-optional-2--libz3-only-for-the-provers-smt-tests) |

### rr-z3-optional-2 — libz3 only for the prover's SMT tests

- **Date:** 2026-12-21
- **Decided by:** operator (the option and the Prerequisites wording); arbiter (the guard's form)
- **Status:** in force
- **Question:** libz3 was a prerequisite of the workspace build only because `proxenos-prover` links it. Which of three options removes it: an `smt` feature on the prover, off by default; leaving the prover out of `default-members`; or moving the prover into its own workspace?
- **Decision:** The `smt` feature, off by default, with the gate and CI turning it on, and CLAUDE.md's Prerequisites line as it now reads. The arbiter ruled the guard's form: it fails only where the gate or CI sets `PROXENOS_REQUIRE_SMT`. That ruling is recorded in this entry.
- **Why:** Asking someone who builds from source to install libz3 is an odd step, and the docs should name it only where it is needed. Build time is secondary.
- **Supersedes:** none
