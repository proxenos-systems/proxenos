# owed/release-readiness/t13/124 — P7-25's close text names an enforcement posture CLAUDE.md's Status no longer carries

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; the operator may set it)
> **Filed:** 2026-12-08 — #905's second delta review (finding 1), on text merged from main by #904; routed
> by the arbiter's triage; number assigned by the orchestrator

## The gap

gortyn/phase-7's close text P7-25 (`docs/prds/gortyn/phase-7-yubikey-approval.md`, the close's Shipped
list) says "CLAUDE.md's Status names the close and enforcement `on` at mac-dev AND odin-dev". #904's
Status trim, approved by the operator by name, removed the enforcement line, so the claim is false in
the tree, and no close-text note, ruling or `Re-verified` line says why or where the posture now lives.

## Bounds

The posture itself did not change; only the always-loaded place that named it. A re-verification of
P7-25 that reads CLAUDE.md finds the line missing and nothing that explains it.

## Candidate fix

A dated close-text note under P7-25: the Status line was removed from the public snapshot by #904, and
it names where the enforcement posture is now recorded.
