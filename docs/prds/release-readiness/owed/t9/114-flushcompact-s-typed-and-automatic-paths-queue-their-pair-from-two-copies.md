# owed/release-readiness/t9/114 — /flushcompact's typed and automatic paths queue their pair from two copies

> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** fix-optimization
> **Blocking:** None: agent tooling, not shipped in the product; both copies are pinned by tests.
> **Filed:** 2026-12-05 — autocompact, on the operator's pick (rr-autocompact-review1-picks-1),
> from #898's first review (finding at `.claude/skills/flush-state/hooks/register.ts`, the auto
> path's queueing block); number assigned by the orchestrator

## The gap

`.claude/skills/flush-state/hooks/register.ts` queues a `/flush-state` + tagged `/compact` pair in two
places:

- the typed `/flushcompact` handler (`command.run`): a timer, the two runs, a toast on a failed run, and
  the send dropped when its `/compact` is refused; it appends the user's arguments to the `/compact`;
- the opt-in automatic path (`session.compact`, trigger `auto`): the same timer and runs, inline toasts,
  and, on a refused `/compact`, its automatic pair's entry dropped too.

The copies differ on purpose (the user's arguments; the automatic path's own state), but a later change to
one (the command names, the tag form, owed `t9/73`'s bare-arguments case) can miss the other.

## Bounds

No behaviour defect today: each copy is pinned (the typed path by the module's original rows, the
automatic path by its queueing and refused-`/compact` rows). The typed path is on main and used daily, so a
shared function moves code that this PR did not otherwise touch.

## Candidate fixes

- One top-level function (`$` may be passed only to top-level functions in a hooks module) taking the tag,
  the `/compact` arguments and a callback for a refused `/compact`; both handlers call it. Its own splices
  on the new lines; the module's rows unchanged. It must keep queueing an automatic pair only when none is
  pending: today that holds by construction (the guard queues only when nothing is pending, and the
  automatic path is the one place that sets a pair pending), and a second caller must not break it.
- Leave the two copies and add a comment in each naming the other.
