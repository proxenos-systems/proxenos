# owed/release-readiness/t9/138 — the review's medium and low recipes are unread at the new pin

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None
> **Filed:** 2026-12-15 — the review-port lane (the action bump to v1.0.298), on the arbiter's pick

## The gap

`docs/build/review-process.md` runs every review whose findings are applied or posted at
`medium`, because CLI 2.1.293's medium recipe asks that every finding be one a maintainer would
act on, with a verify vote. The action at v1.0.298 bundles CLI 2.1.345. Its binary holds a
rewritten high recipe (recall-first, no verify vote) and no medium or low recipe text, so their
targets at this pin were unread when this was filed (read since: Bounds). A prompt put together at run time would
not show up as text in the binary.

## Bounds

The rule stands on 2.1.293's reading until its basis is re-worded. The re-read also re-judges
`high` as the review's default effort and the T1 pull-request-open review's, now that 2.1.345's
high recipe is recall-first with no verify vote.

**2026-12-22: read,** in real 2.1.345 sessions run through the pinned action's code, on five models. `medium` and
`high` send the review agent the same request, byte for byte once the commit ids are replaced: recall first, at most
10 findings, no verify step. So 2.1.293's medium recipe, with its verify vote, is gone at this pin. `low` has its own:
one pass over the diff, at most 4 findings, in plain lines. Whether the CLI also sets the model's thinking effort
from the word was not measured. What is left is to judge the rule's basis in review-process.md again.

## Candidate fix

The recipes are read (Bounds). What is left: re-word the basis of the `medium` rule in
review-process.md, which still rests on 2.1.293's verify vote, and judge `high` again, as the default
of a bare `/review` and for a T1 PR's first review. Whether any of this changes is the operator's.
