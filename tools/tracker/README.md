# tools/tracker — docs-as-source-of-truth tracker

The markdown docs are the source of truth for tracked work; GitHub issues are a
generated one-way mirror ([ADR 0025](../../docs/decisions/0025-docs-as-source-of-truth-tracker.md)).
This directory is the whole mechanism: one zero-dep ESM script (runs under
`node` or `bun`, same file) plus this README, which carries the **normative
header grammar** the lint enforces.

```
node tools/tracker/tracker.mjs lint     # schemas + index freshness + citations + shape + changelog (CI: docs-tracker)
node tools/tracker/tracker.mjs cite     # the citation checks alone (they also run inside lint)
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

## Citation lint (`cite`)

A separate corpus and a separate grammar from the header lint above; it shares
only the findings/report/exit-code machinery. Scope is the **normative** docs —
`CLAUDE.md`, `.claude/rules/**.md` (CLAUDE.md's path-scoped overflow),
`docs/architecture/**.md`, `docs/decisions/**.md`. PRDs,
`docs/foundation/` and `docs/future/` are deliberately out: a PRD is a dated
record of what was planned and built, not a contract re-read before a change,
and stale citations there are history, not drift. That exclusion holds only
while a phase close recasts normative content into `invariants.md`.

The code index is **derived, not curated**: every git-tracked non-markdown text
file (`git ls-files`, binaries skipped by a NUL-byte probe). That inherits
`.gitignore`, needs no root list and no extension allow-list, picks up a new
crate the day it lands, and — because untracked files are invisible to it — a
citation can never be satisfied by a scratch file in the working tree. The one
curated path list left is the two-entry test deny-list below.

Fenced code blocks are blanked first (line numbers preserved). Three checks:

- **Resolution.** After a citation verb — `pinned` / `tripwired` / `asserted` /
  `guarded` / `enforced` / `proven` / `covered`, each followed by `by` or `in`
  (the list is append-only, and *not* adversary-proof: "checked by" evades it) —
  every backticked `lower_snake` identifier in the clause must resolve — the
  `#[test]` index first, then a whole-word token scan plus source-file
  basenames. **`spikes/` and `third_party/` are excluded from the *test* index
  on purpose** — an invariant pinned to a throwaway or a vendored upstream test
  silently unpins on a spike cleanup or a vendor bump, so citing one must fail;
  vendored code still contributes symbols, since invariants legitimately name
  vendored knobs. The identifier class is lowercase with at least one underscore, which is
  what keeps types, consts, errnos (`EROFS`), paths, crate names and CLI
  commands out; anything else in the clause is skipped silently. **The lint
  never requires a citation to exist** — a coverage rule over 199 normative
  bullets would need ~139 hand exemptions and the exemption list becomes the
  maintained artifact.
- **Containment.** Where the clause cites an in-repo `.sh` script, every
  backticked `CamelCase` / underscore-joined / `*.swift` / `*.rs` token in the
  *enclosing bullet* (column-0 `- ` to the next one) must appear literally in
  that script; a trailing `*` is a doc glob and is stripped. Shell only —
  substring containment is meaningless against structured logic. Kill trigger:
  if this arm produces two false positives, delete it. It exists on one measured
  true positive.
- **Constants.** A single backtick span of the form `` `NAME = N` `` must equal
  the Rust `const`/`static NAME` or proto enum member. The Rust side must be a
  **single integer literal**, so a computed initializer (`24 * 3600`) does not
  resolve and the citation is skipped rather than compared — never evaluate Rust
  expressions. Names with no code symbol at all (env vars, build flags) are
  skipped.

The clause window runs from the verb to the first blank line, new
bullet/heading/table row, unquoted `;`, or sentence end; backtick spans never
terminate it, so `foo.rs` and `v1.0` are safe.

**Why the verb gate is structural, not a convenience** (measured 2026-08-04, so
the experiment is not worth repeating). Dropping it — checking every backticked
`lower_snake` identifier in the corpus — puts **1283** identifiers in scope
instead of 21, and goes red with 19 distinct unresolved. Every one of the 19 was
inspected and every one is correct prose. They share a grammar: the identifier
appears inside a **negation, a rename history, or a forward reference** —
"`set_backend_reachability` *became* `record_backend_probe`", "`backend_memory_state`
*is not on the trait*", "*there is no general* `set_pool_override`", "the kernel
*no longer holds* a `sandbox_supervisor`", "`avf_guest_image_corrupted` — added
*when the code that emits it lands*", "e.g. `vm_3`, `vm_4`" — plus external
vocabulary (`num_ctx` is an Ollama field, `jetstream_p9` an upstream crate). A
normative doc names absent things precisely *in order to say they are absent*,
and no lint can tell that from drift without reading the sentence. The verb is
what separates a **claim** ("this name enforces the rule") from a **mention**.
Checking the replacement names in those same sentences is the useful test, and
all 11 of them resolve.

**The known decay mode:** the cheapest way to clear a dangling-citation failure
is to delete the citation, which makes the lint green and the doc worse. Nothing
mechanical sees that — watch the `N tests, M symbols` split in the OK line, and
treat a phase that lowers it as having traded an assertion for a green.

## CLAUDE.md shape (`lint`)

`lint` also checks CLAUDE.md's `## Normative invariants (checklist)`: every
`###` must be in `CLAUDE_MD_CHECKLIST_H3` (subtree headlines go in
`.claude/rules/`), and every bullet is at most `CLAUDE_MD_BULLET_MAX_LINES`
nonblank lines, including lazy continuations, continued paragraphs, and nested
content. Fenced examples cannot introduce headings or terminate the checklist;
LF and CRLF are equivalent. It checks shape, never a byte budget.
`lint` then runs four fixture suites and fails if any fails (so CI's
`docs-tracker` job runs them; it needs `node`, `git` and `python3`):
`node --test tools/tracker/shape.test.mjs` (this check's boundaries),
`node --test tools/tracker/changelog.test.mjs` (the next section's),
`node --test tools/tracker/index.test.mjs` (the slot-stable index, below)
and `python3 -m unittest discover -s tools/context-footprint -p 'test_*.py'`.

## CHANGELOG fragments (`lint`)

`lint` also runs `lintChangelog` from `tools/release/changelog.mjs` (the
format is [`changelog.d/README.md`](../../changelog.d/README.md)): every file in
`changelog.d/` but its README is a `<slug>.md` fragment that parses, with a
known section; `CHANGELOG.md` has no `## Unreleased` heading; and the
`[workspace.package]` version in `Cargo.toml` has its `## <version>` section,
so a bump that skipped `assemble` is red. All three read the tree alone, so
they need no diff and run wherever `lint` runs, `tools/fleet/wave-preview`
included.

## Generated index regions

Each corpus README's index lives between `<!-- tracker:index:begin -->` and
`<!-- tracker:index:end -->` and is written by `tracker.mjs index` from the doc
headers (entries in ID order, titles verbatim from the H1s). Edit the docs,
regenerate, commit — the lint fails if the region is stale, and hand-edits to
the region are overwritten. Prose outside the markers is hand-written.

The region is **slot-stable**, because `main` merges through the merge queue
and GitHub's merges run no custom merge driver:

- every entry is one line, and a blank line separates each line from the
  next;
- every ID from 0001 to a ceiling that is not yet filed holds a placeholder
  line, `<!-- future/0215: unfiled -->`, which renders as nothing.

Filing a note, or editing a header, rewrites that ID's line alone, and two such
edits are never adjacent, so concurrent PRs merge cleanly and the merge is
already fresh. The ceiling is the next multiple of `INDEX_SLOT_GRID` (50) above
the newest ID plus `INDEX_SLOT_MARGIN` (25). It moves only when a PR brings the
newest ID within the margin, and every PR that moves it writes the same new
tail. The margin has to exceed what concurrent PRs file past `main`'s newest
ID: the most measured in one merge is 20 futures (2026-10-08, the last 60
days). Two PRs that take the same ID, or edit the same note two ways, still
conflict. `index.test.mjs` merges real branches for each case.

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
