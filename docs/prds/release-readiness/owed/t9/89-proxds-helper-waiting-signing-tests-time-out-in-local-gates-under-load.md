# owed/release-readiness/t9/89 — proxd's helper-waiting signing tests time out in local gates under load

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-26 — the tooling lane, from join-j2's local gates on mac-dev of 2026-11-25 and
> 2026-11-26, on the arbiter's rulings rr-gate-flake-2, rr-gate-flake-3 and rr-gate-flake-5; number
> assigned by the orchestrator

## The gap

Tests in proxd's `grants::signing::ask` module wait for a stub signing helper to start. Twice in
two days a local gate on mac-dev failed on that wait, or on an assertion after it, in code neither
side of the change touched. Each test then passed alone and in the next gate. Every cause below is
NOT measured.

1. **2026-11-25, `scripts/gate.sh fast`:**
   `grants::signing::ask::two_factor::tests::the_helper_drops_while_the_sheet_and_line_permits_are_held`
   (`crates/proxenos-daemon/src/grants/signing/ask_tests.rs:1093`) failed after 15.017 s at the
   rig's wait (`ask_tests.rs:729`): "timed out waiting for helper 1 to start", no helper started.
   The load averages were near 4. The same gate re-run passed, and the test passed alone five times
   (rr-gate-flake-2, rr-gate-flake-4).
2. **2026-11-26, `scripts/gate.sh` full, on #856's staged merge of main:** four tests failed.
   Three at the same wait (`ask_tests.rs:729`), after about 15 s:
   `token_first::tests::a_withdrawn_waiter_leaves_the_queue_in_order`,
   `a_withdrawal_mid_sheet_dismisses_it_and_keeps_the_spend` and `an_approval_resets_the_streak`.
   One at a new site, `factor_sets::the_one_deadline_holds_through_a_later_readiness`
   (`crates/proxenos-daemon/src/grants/signing/ask_factor_tests.rs:783`), at the assertion "the later
   try ran" (`:772`, in the shared body `the_one_deadline_holds_when_the_first_factor_fails_late` at
   `:753` that the test calls), 0 where 1 was expected, after 6.0 s. The load averages were near 7
   to 9. All four passed alone and in the next full gate, and they had passed in CI run 45754027346
   at #856's head before the merge (rr-gate-flake-5).

The rig's wait is 15 s plus 3 s of slack (`ask_tests.rs:272-273`). All five are named pins of
closed records:
`docs/prds/gortyn/phase-6-touch-approval.md:3520`, `:3526`, `:3592-3594` and `:3672`,
`docs/prds/gortyn/phase-6-code-security-review.md:305-313`, and
`docs/prds/gortyn/phase-7-yubikey-approval.md:1931`. A change to any of them is a record question
with a `Re-verified:` proof, not a test edit.

Related: owed/release-readiness/t9/87, the approval runner's cap pin, another helper-timing test
that failed once in a local gate on 2026-11-25; no shared cause is claimed.

## What closes it

A measured cause for the failures above: for example a run of these tests under a recorded load
that reproduces the timeout, or a reading that shows what the wait depends on. Then a fix ruled on
as a record question. Until then, a red from these tests in a local gate is re-run once and both
runs are stated; a red in CI goes to the arbiter.
