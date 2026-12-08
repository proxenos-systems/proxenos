# owed/release-readiness/t9/113 — evidence touched: a merge of the base whose resolution drops the base's change inside a pin reads as no change

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-01 — tooling-finish, on the operator's pick
> (rr-882-review1-1), from #882's first review (finding at `tools/evidence/evidence.mjs`
> `mergeOwnChange`); number assigned by the orchestrator

## The gap

`touched` reads a merge of the base after a `Re-verified:` trailer by its own resolution
(`mergeOwnChange` in `tools/evidence/evidence.mjs`; the README's sentence on merges, operator-approved
in rr-arb148-answered-1): a line of the merge's result inside the pin counts only where it differs
from every parent. A resolution that keeps the branch's side of a pinned line and drops the base's
later change to that line gives a result line equal to the first parent, so it is not counted. The
earlier trailer still covers the pin. Yet the pull request's whole diff, which is what `touched`
compares against its base, now reverts the base's change inside the pin. The check reads "ok" for a
pin the PR changed with no trailer after the change.

This is a false "ok" in a check, not in the product. By reading, the rule #882 replaced (any
trailer in the range covered) passed the same case: the new merge reading keeps the gap and does not
open it.

## Bounds

- The case needs a hand-resolved conflict, or a hand edit inside the merge, that keeps the branch's
  side of a line the base changed inside a cited pin, after a trailer that names the pin.
- A merge whose result takes the base's line, or one that changes the pin beyond both parents, is
  read correctly.
- A side branch's merge is a plain change from its first parent and is not affected.

## The smallest case (described, not run)

The self-test's `mainMoves` fixture: `main` holds pin `live_case`, cited by a record. A branch
commit changes line L1 inside it and carries the trailer. The base gains a commit changing line L2
inside it. The branch merges the base and restores L2 to its own side. `touched` against the base
should fail `live_case` (the whole diff has a hunk at L2) and reads it as covered.

## Candidate fix (not built)

For each base parent, find the lines the base changed since its merge base with the first parent,
and the lines the merge's result changes from that base parent. Where the two overlap inside the
pin's span, the merge dropped a base change, which counts as the branch's own change. The fix maps
lines across three trees, needs a self-test row with its splice, and changes the README sentence the
operator approved by name.
