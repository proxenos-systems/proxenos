# owed/release-readiness/t9/85 — The Filed check's history walk has two known limits

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-25 — hook-lints, from PR #877's third review round (the walk's known limits, ruled to be stated rather than fixed); number assigned by the orchestrator

## The gap

`readFilings` in `tools/tracker/tracker.mjs` builds each owed item's filing from one
`git log --date-order -M --diff-filter=AR` read of `docs/prds`. Two cases give an item a filing
that is not its oldest add.

1. **A deleted item's stale filing.** Deletes are not read (`--diff-filter=AR`), so a deleted
   item's path keeps its entry. A rename onto that path, whose own source has no filing (a file
   that only a merge's own change added, or a staged `git mv` of one), takes the deleted item's
   filing through the target fallback, and the lint judges the new item against an unrelated
   commit. No such path exists on main, on release-readiness/beta-2 or on this PR's branch: reading
   deletes changes no tracked path's filing at any of the three (measured with a throwaway reader
   for PR #877's third round).
2. **One path added on two lines of history.** The walk keeps the add it reads first. That is not
   always the oldest by author date, the date the lint compares: git's history simplification
   can leave out a merged-in line whose only `docs/prds` change equals the other side's, and
   `--date-order` orders parallel lines by commit date, so a rebased add with an old author date
   can lose to a newer-authored one. The lint then flags an item whose Filed date is right, and
   until this item is fixed the finding clears only by writing the date of the add the walk read,
   which is not the item's oldest add.

## Bounds

Each case needs a rare history shape (an item deleted and its path reused through a rename of a
file with no filing; the same item filed on two lines). When it happens the lint judges one item
against the wrong commit: it flags a right Filed date and accepts that commit's date.

## Candidate fixes

- For 1: read deletes (`--diff-filter=ADR`, a delete drops the path's filing). This trades the
  limit for two others: an item deleted and later restored (a revert) takes the restore as its
  filing, against rr-filed-date-1's oldest add; and a delete read on one line of history, where a
  merge that was not simplified kept the file, leaves a tracked item with no filing, which the
  lint's "no commit adds this item's file" finding can never clear. Or limit the target fallback
  to a rename the walk has already seen for that target.
- For 2: `git log --full-history`, so every line is walked (it changes what every history read
  walks); or take the minimum author date over all of a path's adds, not the first one read; or
  an exception route, a recorded list of items whose Filed date the lint accepts against its
  finding. A list was once ruled out: rr-hook-lints-filed-fix-1 declined a grandfather list for
  the 17 Filed dates corrected when the lint was added, as a permanent exception for the lint to
  carry.
