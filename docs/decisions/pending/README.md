# docs/decisions/pending — rulings-ledger fragments

A PR that adds rulings writes its new entries to **one new file here** instead
of editing [`../rulings.md`](../rulings.md). Every PR used to insert at the top
of that file's table and sections, so two PRs adding entries at once always
conflicted. A file per PR can't (operator ruling rr-process-12).

The version-bump commit folds the fragments into `rulings.md` and deletes
them. Until then, `rulings.md` plus this directory is the ledger: the trailer
check (`tracker.mjs rulings`), the lint and an id lookup read both.

## A fragment

`docs/decisions/pending/<slug>.md`. The slug is free-form: lowercase letters,
digits, `.`, `_` and `-`; by convention the branch name with `/` turned into
`-` (`release-readiness-process-12.md`). **A new file for each PR, never a
fragment already on `main`**, even from the same branch: the fold names a
fragment's PR from the commit that created it, so entries a later PR appended
would get the earlier PR's number. The CI trailer check (`tracker.mjs
rulings`) refuses a PR that adds an id to a fragment already at its base.

```markdown
| Id | Date | Decision |
|---|---|---|
| rr-example-2 | 2026-11-10 | Spent. Operator: approved the example's wording. |
| rr-example-1 | 2026-11-10 | Operator: the example decision, paraphrased. [§](#rr-example-1--the-example-decision) |

### rr-example-1 — the example decision

- **Date:** 2026-11-10
- **Decided by:** operator
- **Status:** in force
- **Question:** <what was asked, self-contained>
- **Decision:** <what was decided, paraphrased>
- **Why:** <the deciding reason>
- **Supersedes:** none
```

- **The ledger's own shapes, minus Lands in:** a three-column table (the
  ledger's summary rows without the `Lands in` cell), then a section for each
  entry that gets one (`rulings.md` rule 2), with every field but `Lands in`.
  A section's `Date` equals its row's, and `Supersedes` is required.
- **No PR number, ever.** The fold fills each entry's `Lands in` from git with
  one number: the PR whose merge brought the fragment onto the branch the fold
  runs against (`main`, or the ref `--main` names), exactly
  as `changelog.mjs assemble` links a changelog fragment.
- **Every other rule is `rulings.md`'s:** one entry per id, across the ledger
  and every fragment (the lint refuses a duplicate); paraphrase only, no private
  values (the privacy scan covers fragments).
- **An edit to an older entry stays in place.** A `Status` change or a dated
  `Correction` (rule 3) is made wherever that entry lives now: in `rulings.md`,
  or in the fragment that still holds it (arbiter ruling rr-process-12-1).
- **A merged fragment is not renamed, and no entry is removed from it**
  (rule 3). The reuse check matches fragments by file name, and nothing checks
  a row's `[§]` link against its section: check that by eye.

`node tools/tracker/tracker.mjs lint` checks every fragment (CI:
`docs-tracker`).

## Integration branches

Nobody folds on an integration or release branch. A PR into one
(`release-readiness/beta-2`) adds its own fragment there; the fragment reaches
`main` with the branch's PR and folds at the next bump, named by the PR that
brought it onto `main`. A fragment a fold deleted on `main` leaves an
integration branch with the next main-to-branch sync, as any deletion does.

A ruling made on an integration branch therefore names the branch's closing PR;
`git log --grep 'Ruling: <id>'` finds the PR that carried it.

- **Fold from a bump made on `main`.** Run `preview` first and read each
  fragment's PR before folding.
- **With `--main <another branch>`**, a fragment that `main` merged and has not
  yet folded gets the PR that brought it onto that branch (a sync PR's number),
  or is refused if it arrived by a plain merge, exactly as `assemble` treats a
  changelog fragment. So a bump made on an integration branch (a phase close)
  leaves the ledger fold for the next bump made on `main`.
- **Never fold the same fragment on two branches:** the two folds collide in
  `rulings.md` at the next merge.

## At the version bump

This is one of a bump's obligations in
[`docs/versioning.md`](../../versioning.md). In the bump commit, after taking
`main`, beside the changelog's `assemble`:

```sh
node tools/release/rulings-fold.mjs preview   # read each fragment's PR
node tools/release/rulings-fold.mjs fold
```

It inserts every entry at its place under `rulings.md` rule 1 (newest date
first; within a date, a higher number above a lower one of the same track, and
otherwise a later merge above an earlier one), fills its `Lands in`, then `git rm`s the
fragments and stages `rulings.md`. With no fragments it does nothing and exits
0. It refuses, writing nothing, what `assemble` refuses (a fragment that does
not parse, one whose PR it cannot name from git: not on the ref yet, committed
to it directly, or merged by something other than a "Merge pull request #N"; a
dirty `rulings.md` or `pending/`), an id the ledger already holds, and a result
that would change or drop any line of the old `rulings.md`. `--main <ref>` names
the ref (default `origin/main`); fetch first. `preview` prints each fragment's
`Lands in` and ids and touches nothing.
