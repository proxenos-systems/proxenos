# owed/release-readiness/t13/05 — no revisions table for a launched recipe's values

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** None: Nothing today. The approval sheet says a recipe was edited since launch but
> cannot show the launched values, and no operator task needs them (the item's Bounds). The table
> is an added migration, so waiting costs nothing (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-19 — release-readiness T13 / 0268 PR 1 builder (the design's label `t13/02`; the operator's 2026-10-19 R-6 ruling)

## The gap

Every launch records the revision it ran (`recipe_content_hash` on
`sandbox.created`, `recipe.launched` and the sandbox spec), and every in-place
edit records a `recipe.updated` diff. Nothing keeps a revision's VALUES: once a
recipe is edited, the descriptor a running or past sandbox was launched from
can be reconstructed only by replaying the `recipe.updated` rows backwards from
the current descriptor, and only for the value-recorded fields (changed-only
fields such as `setup_command` record their name alone). The approval sheet
names an edited recipe "edited since launch" but cannot show what it was.

## Bounds

R-6 ruled the table out of T13: the sheet's naming need is met by the recipe id
on the spec (R-5 (i)), and the diff rows say what changed. Nothing an operator
does today needs the values.

## The candidate fix

Design option (d): an append-only `recipe_revisions` table keyed by content
hash, written in the same transaction as each insert or update, holding the
encoded descriptor. Any two revisions then diff on demand, and the sheet (or a
`recipe show-revision <hash>`) could show a launched revision. A new migration
(append-only) and a retention rule (revisions of removed recipes) come with it.

## Trigger

An operator needs a launched revision's values.
