# tools/tracker — docs-as-source-of-truth tracker

The markdown docs are the source of truth for tracked work; GitHub issues are a
generated one-way mirror ([ADR 0025](../../docs/decisions/0025-docs-as-source-of-truth-tracker.md)).
This directory is the whole mechanism: one zero-dep ESM script (runs under
`node` or `bun`, same file) plus this README, which carries the **normative
header grammar** the lint enforces.

```
node tools/tracker/tracker.mjs lint     # validate schemas + index freshness (CI: docs-tracker)
node tools/tracker/tracker.mjs index    # regenerate the README index regions in place
node tools/tracker/tracker.mjs sync [--dry-run] [--expect-clean]
                                        # reconcile GitHub issues to the docs (CI: tracker.yml)
```

Corpora in scope: `docs/decisions/` and `docs/future/` (the single `SCOPES`
switch in `tracker.mjs` gates lint, index, and sync together — a new corpus
joins by adding its config and flipping that one list). `sync` runs from
`.github/workflows/tracker.yml` (pushes to `main`, a daily cron, manual
dispatch); locally it rides your `gh` login and `--dry-run` is read-only.

## Header grammar

A tracked doc's machine-read surface is its **H1 plus the metadata blockquote
directly under it**. Everything else in the file is free.

- Filename: `NNNN-<lower-kebab-slug>.md`, zero-padded 4-digit ID, unique within
  the corpus, append-only. Digit-prefixed *directories* (e.g.
  `0013-evidence/`) and `README.md` are not tracked docs.
- H1 is the first content line and its number must equal the filename number.
- Blockquote fields are `> **Field:** value` — colon **outside** the bold.
  Fields may wrap across `> ` continuation lines; blank `>` lines separate
  paragraphs; non-field prose is allowed. Only the fields below are validated —
  everything else is unconstrained by design.

### `docs/decisions/` (ADRs)

```
# ADR NNNN — Title
> **Status:** Draft | Proposed | Accepted | Superseded | Deprecated
> **Date:** YYYY-MM-DD
> **Superseded-by:** ADR NNNN        (required iff Status: Superseded)
```

`Status:` and `Date:` must be single lines with **bare** values — no trailing
prose, no continuation line directly beneath them. Ratification narrative,
implementation notes, and backfill caveats live in other fields (`Ratified:`,
`Note:`, `Original decision:`, …) or the body.

### `docs/future/` (deferred-item tracker)

```
# future/NNNN — Title
> **Status:** Open | Resolved | Declined
> **Kind:** defect | deferred-feature | deferred-refinement | hardening | limitation | design-input
> **Severity:** trivial | low | minor | moderate | medium    (required iff Kind: defect, else optional)
> **Blocking:** <hoisted verbatim into the README index — may wrap>
> **Resolved:** <milestone> (<YYYY-MM-DD>) — <note>          (required iff Status: Resolved)
```

`Status:` is single-line as above; `Blocking:` (and the free fields) may wrap
across `> ` continuation lines — the full joined value is what the index and
issue mirror carry. Kind is the item's nature; Severity exists only where a
defect-style ranking makes sense. Issue state: Open → open, Resolved →
closed (completed), Declined → closed (not-planned); labels add `kind:*` and
`severity:*` to the `tracker:future` + `status:*` set.

## Generated index regions

Each corpus README's index table lives between `<!-- tracker:index:begin -->`
and `<!-- tracker:index:end -->` and is written by `tracker.mjs index` from the
doc headers (rows sorted by ID, titles verbatim from the H1s). Edit the docs,
regenerate, commit — the lint fails if the region is stale, and hand-edits to
the region are overwritten. Prose outside the markers is hand-written.

## Sync semantics (the reconciler contract)

The `sync` subcommand reconciles GitHub issues to the docs — one-way, always:

- **Identity** is an HTML-comment marker in the issue body
  (`<!-- proxenos-tracker:v1 id=decisions/0009 -->`), never the title or
  labels. IDs come from filenames, so slug renames don't orphan issues.
- **The issue body is machine-owned** and regenerated each run; the human
  space is comments. Labels: `tracker:<corpus>` + `status:*`.
- **The body carries the doc's full text**, so an item reads (and is indexed by
  GitHub's issue search) on the issue page without a round trip to the repo.
  The H1 is dropped — the issue title carries it — and relative markdown links
  are rewritten to absolute `blob/main` URLs, since a doc-relative path means
  nothing inside an issue. Bodies over ~60 000 chars truncate with a link to
  the doc (GitHub's hard cap is 65 536; the largest note today is ~25 KB).
- **State** follows the Status enum — ADRs: Draft/Proposed → open,
  Accepted → closed (completed), Superseded/Deprecated → closed (not-planned).
- **Manual issue edits are drift** and get reverted; state reverts post one
  explanatory comment (deduped via its own marker). To change an item's state,
  land a PR that edits its doc.
- Runs on plain `GITHUB_TOKEN` (`issues: write`), on pushes to `main`, a daily
  cron, and manual dispatch; zero API writes when nothing changed.
