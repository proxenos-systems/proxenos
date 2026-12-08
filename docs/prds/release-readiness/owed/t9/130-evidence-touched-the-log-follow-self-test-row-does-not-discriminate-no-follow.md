# owed/release-readiness/t9/130 — evidence touched: the log.follow self-test row does not discriminate --no-follow

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; the operator may set it)
> **Filed:** 2026-12-08 — #905's cited-batch pre-run (splices Q and R), routed by the arbiter; number
> assigned by the orchestrator

## The gap

`touched`'s per-capture `git log` in `tools/evidence/evidence.mjs` passes `--no-follow` so that a
user's `log.follow` cannot credit a moved capture to a ruled add at its old path. efb9c479's Claims
line says that case "is now a self-test row" ("a ruled add, then moved with no trailer, under
log.follow"). At 8cca39ba the row does not depend on the flag. With `--no-follow` dropped, the
self-test is met (panoptest run 20261208-114256Z-55685-000000). It is also met with `--no-renames`
dropped as well (20261208-114415Z-10460-000000; control 20261208-114339Z-80838-000000). Both are
uncited runs. Why the row's answer holds without either flag is not measured. So the flag is unpinned,
and the Claims line overstates it.

## Candidate fix

Measure why the row passes without the flag (the `:(literal)` pathspec and the range are the first
suspects), then reshape the row until a splice that drops `--no-follow` turns it red, and cite that
run.
