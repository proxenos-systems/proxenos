# owed/release-readiness/t9/127 — The change-text check's NOT FOUND parse, branch-name fallback and range forms; a release guard for t13/121

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; the operator may set it)
> **Filed:** 2026-12-08 — #905's second delta review (findings 2, 3, 4 and 6), on code merged from main by
> #900 and #907; routed by the arbiter's triage; number assigned by the orchestrator

## The gap

- `r3_class` in `scripts/checks.py` finds the FAIL classes (`owed`, `future`) by a regex over
  `scripts/check-change-text.py`'s human-readable `NOT FOUND <kind> <shown>` line. A change to that
  line's form makes every line read `unchecked`, and a missing owed or future id drops from FAIL to
  JUDGE (fail-open), with no test of the pair to catch it.
- In `check-change-text.py`, a path that is not found reads FOUND when a branch of the same name
  exists (`refs/heads/X` or `refs/remotes/origin/X`), so a mistyped or deleted file named like a branch
  passes the quote check (fail-open).
- `ref_sides` accepts a range only when each side is `refs/…`, `origin/…`, hex, `HEAD` or `main`:
  `main..feat/x`, `@{upstream}...HEAD` and `v1.0..HEAD` fall to the path check and read NOT FOUND
  (JUDGE noise), and a top-level `origin/` or `refs/` path is read as a ref (low).
- t13/121's Blocking line ("blocks the next release.yml run") is prose; nothing stops a release run
  while that item is Owed.

## Candidate fix

- check-change-text emits each line's class in a machine-readable field that `r3_class` reads, and a
  self-test row pins the pair.
- The branch-name fallback runs only for a token the text marks as a branch, or reads JUDGE, not FOUND.
- `ref_sides` takes any side `git rev-parse --verify` resolves, and a path that exists stays a path.
- A release.yml step (or a tracker check it runs) that refuses while a Blocking item naming release.yml
  is Owed.
