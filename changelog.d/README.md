# changelog.d — CHANGELOG fragments

A user-visible change adds **one new file here** instead of editing
`CHANGELOG.md`. Every PR used to insert under the same `## Unreleased`
heading, so two in one merge wave collided almost every time and the merge
queue ejected the second. A new file per change can't collide.

The version-bump commit folds the fragments into `CHANGELOG.md` and deletes
them. Until then, this directory is the unreleased section.

## A fragment

`changelog.d/<slug>.md`. The slug is free-form: lowercase letters, digits,
`.`, `_` and `-`. Name the change, not the PR, which has no number yet.

```markdown
section: Fixed

- **`selfhost update --from latest` no longer trusts GitHub's stale run
  listing.** It takes the newest main commit with a green
  `proxd-artifact-<os>` push build.
```

- **The first line names the section:** `Added`, `Changed`, `Fixed` or
  `Security`. Blank lines after it are optional.
- **The rest is the entry exactly as it appears in `CHANGELOG.md`:** one
  bullet that opens with a bold lead sentence, continuation lines indented two
  spaces, and no blank line inside.
- **Keep it tight:** the bold lead, then at most two short sentences, and only
  for an operator action, a breaking change or security. Aim for ≤ 40 words.
  That's a target, not a lint.
- **Leave the PR link off.** `assemble` appends `([#N](…/pull/N))`, read from
  the merge that brought the fragment onto `main`. A fragment brought in by a
  phase-integration PR links that PR.
- **One change, one fragment.** Two changes in one PR are two files.

`node tools/tracker/tracker.mjs lint` checks every fragment's shape (CI:
`docs-tracker`), and refuses a `## Unreleased` heading in `CHANGELOG.md`.

## See the next section

```sh
node tools/release/changelog.mjs preview
```

This prints the section the next bump would write. A fragment not yet on
`origin/main` shows `[#?]` in place of its link. It changes nothing.

## At the version bump

This is one of a bump's obligations in
[`docs/versioning.md`](../docs/versioning.md). In the bump commit, after taking
`main`:

```sh
node tools/release/changelog.mjs assemble <version> <YYYY-MM-DD>
node tools/release/rulings-fold.mjs fold
```

The second command folds the rulings-ledger fragments the same way
([`docs/decisions/pending/README.md`](../docs/decisions/pending/README.md)).
A bump made on an integration branch leaves the fold to the next bump on `main`
(`docs/decisions/pending/README.md`).

It inserts `## <version> — <date>` above the newest version, with its
sections in the order above and the newest PR first within each. Then it
`git rm`s the fragments and stages `CHANGELOG.md`. It writes nothing, and says
why, when any of these hold:

- there are no fragments, or one doesn't parse;
- the version already has a section or isn't newer than the newest one;
- `CHANGELOG.md` or this directory has uncommitted changes;
- a fragment has no PR to link: it isn't on `origin/main` yet, or it reached
  `main` other than through a "Merge pull request #N" merge, that merge's
  tree omitted the fragment (for example, an `ours` merge), or a merge
  created it while being finalized, so no commit adds it.

For a fragment that reached `main` without a merge commit (a rebase, squash or
direct push), or whose merge history is ambiguous, add its link by hand as the
entry's last line,
`  ([#N](https://github.com/proxenos-systems/proxenos/pull/N))`, commit it, and
run `assemble` again.

`--main <ref>` names a ref other than `origin/main`. Fetch first: a fragment
merged after your last fetch has no PR yet.

`tracker.mjs lint` also requires a `## <version>` section for the workspace
version in `Cargo.toml`, so a bump that skips `assemble` is red.

A fragment that lands after `assemble` ran, while the bump PR waits, stays
here. It goes into the next version.

## Converting a branch's `## Unreleased` entries

A branch written before fragments may still add a `## Unreleased` section.
At its next take-main, convert it:

1. Move each entry under `## Unreleased` into its own fragment: its section
   on the first line, the bullet as written.
2. If the entry already ends with its PR link, the link may stay. `assemble`
   keeps a fragment's own link and appends none.
3. Delete the `## Unreleased` section, heading included.
4. Run `node tools/tracker/tracker.mjs lint`.
