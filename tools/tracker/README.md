# tools/tracker — docs-as-source-of-truth tracker

The markdown docs are the source of truth for tracked work; GitHub issues are a
generated one-way mirror ([ADR 0025](../../docs/decisions/0025-docs-as-source-of-truth-tracker.md)).
This directory is the whole mechanism: one zero-dep ESM script (runs under
`node` or `bun`, same file) plus this README, which carries the **normative
header grammar** the lint enforces.

```
node tools/tracker/tracker.mjs lint [--no-fixtures]
                                        # schemas + index freshness + citations + shape + changelog (CI: docs-tracker, without the option)
node tools/tracker/tracker.mjs cite     # the citation checks alone (they also run inside lint)
node tools/tracker/tracker.mjs rulings <base> [<head>]   # each `Ruling:` trailer in base..head is one id with a ledger row at head (CI: docs-tracker)
node tools/tracker/tracker.mjs ruling-message <file>     # one message file: no `Ruling:` line outside git's trailer block, each value one id (the commit-msg hook's rule 6)
node tools/tracker/tracker.mjs index    # regenerate the README index regions in place
node tools/tracker/tracker.mjs triage <track>/<phase>
                                        # one phase-owed dir's items and fates (the close triage)
node tools/tracker/tracker.mjs owed new <track>/<phase> --title T --kind K [--severity S] --because B --source S [--nn NN]
                                        # print a new owed item: its filled header and empty sections
node tools/tracker/tracker.mjs sync [--dry-run] [--expect-clean]
                                        # reconcile GitHub issues to the docs (CI: tracker.yml)
```

Corpora in scope: `docs/decisions/` and `docs/future/` (the single `SCOPES`
switch in `tracker.mjs` gates lint, index, and sync together — a new corpus
joins by adding its config and flipping that one list), plus one phase-owed
corpus per `docs/prds/<track>/owed/<phase>/` dir, discovered rather than
listed, linted and indexed but never mirrored: `sync` loads only the corpora
whose config carries an `issue` spec, and an owed corpus has none
(`sync.test.mjs`). `sync` runs from
`.github/workflows/tracker.yml` (pushes to `main`, a daily cron, manual
dispatch); locally it rides your `gh` login and `--dry-run` is read-only.

## Header grammar

A tracked doc's machine-read surface is its **H1 plus the metadata blockquote
directly under it**. Everything else in the file is free.

- Filename: `NNNN-<lower-kebab-slug>.md`, zero-padded 4-digit ID (2-digit in a
  phase-owed dir, then three digits from the 100th item), unique within the
  corpus, append-only. Digit-prefixed *directories* (e.g.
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
> **Origin:** owed/<track>/<phase>/NN    (only on a future promoted from an owed item)
```

`Status:` is single-line as above; `Blocking:` (and the free fields) may wrap
across `> ` continuation lines — the full joined value is what the index and
issue mirror carry. Kind is the item's nature; Severity exists only where a
defect-style ranking makes sense. Issue state: Open → open, Resolved →
closed (completed), Declined → closed (not-planned); labels add `kind:*` and
`severity:*` to the `tracker:future` + `status:*` set.

### `docs/prds/<track>/owed/<phase>/` (phase-owed items)

A deferral found during a phase (its reviews, its builders, its fix rounds) is
filed here, under the phase's own path, never as `docs/future/NNNN`; it becomes
a future only if the phase's close triage promotes it, so an untriaged
deferral never costs a public issue. Two review-fix rules make an owed item
the expected path, not a failure (the builder agents' "Review-fix rounds",
operator-approved 2026-10-16): **rule A**, after a clean phase review a minor
from a second-opinion pass is owed by default, unless it is a one-commit fix
or contradicts a stated claim; **rule B**, a fix round makes only the simplest
correct fix, and an optimization proposed inside it (noise suppression, a rate
limit, a cache, a heuristic) is owed. Which bucket a gap belongs in at all is
the plan template's §Deferrals.

- **Path:** `docs/prds/<track>/owed/<phase>/NN-<lower-kebab-slug>.md`, where
  `<phase>` is `phase-N` under every track but release-readiness, and `tN` (a
  track, `t8`) under it; a dir of any other shape is a finding, since close
  rules 2 and 4 each key on one shape.
  `NN` is two digits, then three from the 100th item (`100-…` to `999-…`); it is
  unique in the dir and never reused, and a 1000th item is refused. Under
  release-readiness an item is filed in the dir of the track that owns its
  subject, by the PRD's track table (for example relay `t8`, Windows `t6`,
  tooling and CI `t9`, the phone app and its ceremonies `t14`); an item no other
  track owns goes to `t13`. An item already filed keeps its dir and number.
  When two sub-PRs take the same number, the one that integrates later renumbers
  its own item, so a number is stable once it is on the phase branch.
- **H1 and cited form:** `# owed/<track>/<phase>/NN — Title`; cite it as
  `owed/gortyn/phase-8/07` or `owed/release-readiness/t8/07`, never `8.7` (a
  milestone) and never a bare phase number.

```
# owed/<track>/<phase>/NN — Title
> **Status:** Owed | Fixed | Follow-up | Accepted | Promoted
> **Kind:** <the future Kind enum>
> **Severity:** <the future Severity enum>                (required iff Kind: defect)
> **Owed-because:** second-opinion | fix-optimization | cost | later-phase
> **Filed:** YYYY-MM-DD — <source: the round, PR or builder>
> **Fixed:** <PR or sha> (YYYY-MM-DD) — <close-text line>   (iff Status: Fixed)
> **Follow-up:** <kickoff path | PR #N>                     (iff Status: Follow-up)
> **Accepted:** <where the residual is stated> — <note>     (iff Status: Accepted)
> **Promoted-to:** future/NNNN                              (iff Status: Promoted)
```

`second-opinion` is rule A, `fix-optimization` rule B; `cost` is any other gap
too costly to fix at this stage, `later-phase` one a named later phase owns.
Each fate field appears on its status alone. **Filed**'s date is the author
date of the commit that files the item, not the day the gap was found; the
source after the dash says where it came from. **Fixed**'s close-text line is
the per-item one CLAUDE.md requires (what shipped, the deviation, the pin
proved to discriminate, or, for a fix no test can pin, `pin none` and the
reason). **Promotion** moves the content and leaves a pointer:
the future takes the whole body plus `> **Origin:** owed/<track>/<phase>/NN`;
the owed file keeps its header, gains `Promoted-to:`, and its body shrinks to
one nonblank line, so every citation of the owed path still resolves. The lint
checks both directions: `Promoted-to:` names a future whose `Origin:` names the
item back, and every future's `Origin:` names an item promoted to it. A
follow-up that is cut is promoted the same way, when it is cut.

`tracker.mjs lint` checks each owed item's **Filed** date against the commit
that files it: the oldest commit that added the item's file, renames followed,
dated in the author's own offset (git's `%as`). An item not yet committed is
checked against today's local date, except a staged rename (`git mv`), which is
judged against the filing commit of the file it renames. Two cases git does
not see as renames: a rename made with plain `mv` and not staged reads as a new
file, and a content swap between two paths in one commit reads as two edits, so
each path keeps its own filing. History is read in git's date order, so no
commit is read before its parents. Two known limits (`owed/release-readiness/t9/85`): a path
added on two lines of history takes the add the walk reads first, after git's
history simplification, which may not be the oldest by author date, so such an
item is flagged, and until t9/85 is fixed the finding clears only by writing the
date of the add the walk read, which is not the item's oldest add; and deletes
are not read, so a rename onto a deleted item's path, from a file with no filing
of its own, takes the deleted item's filing. The check reads the full history,
so a shallow clone or a tree without git is a finding, never a pass; `index`,
`sync` and `triage` do not read it.

**The body form.** An item whose **Filed** date is on or after 2026-12-06
(`OWED_FORM_SINCE` in `tracker.mjs`) holds its body in fixed sections, in this
order: `## The gap` (required), `## Bounds` and `## Candidate fix` (each
optional). No text comes before the first section, no other heading appears,
no section is empty, and a section holds at most 12 nonblank lines. Headings
and fences are read as CommonMark reads them: a heading inside a block quote
or a list item (`> ## h`) is a heading, never a section, a line underlined with
`=` or `-` is a (setext) heading, and a `#` line inside a code fence is not a
heading; a fence opens on three or more `` ` `` or `~` (a `` ` `` fence's info
string holds no `` ` ``), closes only on a run of the same character at least
as long, and one never closed is a finding. Where CommonMark's reading turns on
a container or on the renderer, the shape is refused instead of read: a heading
line with leading whitespace (a list item's continuation, or code), a fence
opened indented or behind a list or quote marker, a line underlined behind a
`>` or indented under a list item, and raw HTML are each a finding. Raw HTML is
any line outside a fence that opens, after at most three spaces, with `<` and a
letter, `/`, `!` or `?`: a tag, an HTML comment, `<?` or `<!`. Every HTML block
starts that way, so no HTML block can hide a heading and no spec version
decides what counts as one; a URL goes in a markdown link, and a wrapped line
that would open with `<` is rewrapped. Behind a `>` or a list marker such a
line is not refused: a heading there is never a section. The header holds its fields and their wrapped lines
only: a free-standing prose line in it, or a heading or underline line, is a
finding. The body is read
with a CRLF line's `\r` dropped; the header fields are not (a CRLF checkout of
an item fails its header). An item filed before that date keeps
the shape it was written in, and a Promoted item keeps its one-line tombstone.
`node tools/tracker/tracker.mjs owed new <track>/<phase> --title T --kind K
[--severity S] --because B --source S [--nn NN]` prints the filled header,
dated today, and the three empty sections, and names the path to save it at;
without `--nn` the number reads `NN` until it is assigned.

**The close line.** On an item filed from the same date, the `Fixed:` field's
close-text line (after `<PR or sha> (YYYY-MM-DD) — `) is fields, separated by
`; `, in this order, none empty and no `;` inside a value:

```
shipped <path>::<symbol>; deviation <none or text>; pin <crate or path>::<test>; run <run id> <MET|VIOLATED>[ <passed>/<failed>][; record <name>]; applies when <condition or always>
shipped <path>::<symbol>; deviation <none or text>; pin none <reason>; run none; applies when <condition or always>
```

The second form is for a fix no test can pin by design, where a test of the
effect would have to time a build or read the setting back: a build or
profile setting, or a toolchain or CI setting that changes how long something
takes, not its result. `pin none` gives the reason, `run none` cites no run,
and the evidence (the measurements, with their run or job ids where they have
them) is written as words in the item. It does not fit a fix a test could pin
but does not yet (that item stays Owed until the test is written), or a fix
outside the repository (Accepted). The two go together: `pin none` with no
reason, `pin none` with a run, `run none` with a pin, and a `record` beside
`run none` are each a finding. Only `none` as the whole word starts the
form: `pin none::<test>` names a crate called `none`, and `pin None …` or
`run none MET` read as any other malformed pin or run.

A close line is record text, so the lint resolves its names in the tree of the
last commit that changed the item file (`git log -1` on its path), never in
today's tree: a later rename leaves a closed item clean. While the item is
modified or not yet committed, they resolve in the working tree. Like the
Filed check, it needs the full history of this tree's own repository: a
shallow clone, a tree without git, or a tree whose git walks up to another
work tree's repository (both checks, which compare the directories by
identity, so another spelling of the same path is the same tree; on a file
system that reports no inode numbers they compare canonical paths) is a
finding. In that tree, every path is
in the repository (never absolute, never through `..`), and a symlink or a
path through one is not a file (a committed link is its target's text, and a
working-tree link could lead outside); each path ends at the first `::`.
`shipped` names a file that contains the symbol as a word (one name: a
path-qualified `Type::method` is a finding); `pin` names a crate under
`crates/` with a `fn <test>` (one name) under a `#[test]` or `#[<path>::test]`
attribute in one of its `.rs` files, none under a `target` or dot-directory, in
either tree (a doc comment or a plain fn of that name
is not a test; the attribute may share the fn's line, and comments and other
attributes may sit between), or a file path that contains the test's name as a
word; `run` is a panoptest run id with its verdict and, when the run counted
tests, its passed/failed counts; the optional
`record` names a record registered in a results directory (one
`tools/evidence/scopes.mjs` lists, as `evidence.mjs` reads it; its
`evidence-registry.json`), whose `transcripts/<name>/evidence/verdicts.jsonl`
holds the run (a `show` or a `meta` line) with that verdict, and with those
passed/failed counts when its verdict holds test counts or with none when it
holds none (only that file: a `verdicts*.jsonl` salvage file is not read).
`applies when` says on which setting, platform or state the fix holds. A
malformed registry or verdicts line, an unreadable file or a failed git call
is a finding on its item, never a crash that hides the other findings.

The check's git calls (`status`, `log`, `cat-file`, `ls-tree`, `rev-parse`)
pin `core.quotePath=false`, `--untracked-files=all`, `--no-show-signature`,
`--no-optional-locks` on `status` (a read-only check never takes
`index.lock` or rewrites the index), `cat-file` over `show` (no textconv) and
`ls-tree -z`. They inherit the rest of the environment, residuals none
isolates: the `GIT_*` variables (`GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
`GIT_CEILING_DIRECTORIES`, `GIT_CONFIG_*`), the repository's, global and
system config (`core.fsmonitor`, `status.*` among them), the repository's
attributes, the system attributes file (`$(prefix)/etc/gitattributes`; the
`GIT_ATTR_NOSYSTEM` switch is undocumented) and replace refs, the index's
assume-unchanged and skip-worktree flags (an edited item so flagged reads
unmodified, so its close line resolves at its last commit), `HOME` and
`XDG_CONFIG_HOME` (excludes and attributes) and `PATH` (which git runs). A
partial clone (`--filter=blob:none`) is not shallow: its `cat-file` and
`ls-tree` reads fetch missing objects over the network, or fail as findings
on their items (the Filed check reads the same way). The test match is by
pattern, not a Rust parse: an attribute and `fn` inside a `/* */` comment or
a raw string still count as a test, and an attribute holding `//` between the
test attribute and the `fn` is not read (the test reads as missing, a finding).
Each line between matches one way only, so a search that fails is linear.

Each dir has a `README.md`:

```
# owed/<track>/<phase> — owed items
> **Phase:** Open | Closed
> **Closed-at:** X.Y.Z        (iff Phase: Closed — the close's version)
```

then the generated index region (below), one line per item: status · kind ·
severity · owed-because, then its fate field. An owed dir's slot grid is 10
with a margin of 10, clamped at 999 (placeholders read
`<!-- owed/gortyn/phase-8/07: unfiled -->`).

#### The close triage

A phase close triages its owed items **before the capstone's evidence
collection**, so a Fixed item's code lands before the head is pinned:
`node tools/tracker/tracker.mjs triage <track>/<phase>` prints every item with
its status, kind, owed-because and fate; the operator rules each fate (Fixed ·
Follow-up · Accepted · Promoted); fixes land as ordinary sub-PRs and the fates
in one header-only triage sub-PR into the phase branch; the bump commit sets
the README to `Phase: Closed` and `Closed-at: <the new version>`. An item
filed during the capstone gets a second, small pass. `lint` enforces the rest,
with no flag to remember:

1. a `Closed` dir holds no item still `Owed`;
2. a `<track>/phase-N close` row in `docs/versioning.md`'s table, and that phase
   dir `Closed` at the row's version, go together (a release-readiness track
   dir has no row to match: rule 4);
3. once `Cargo.toml`'s workspace minor is past a dir's `Closed-at`, a
   `Follow-up` left there is a finding: mark it Fixed citing the PR, or
   promote it. Patches between closes don't count. This keys on pre-1.0
   minors (`docs/versioning.md`); the `1.0.0` cut must re-key it.
4. a release-readiness track has no versioning row: the cut of the gate its
   track row names closes it (BETA-6 / REL-9 in
   `docs/prds/release-readiness/README.md`), and from workspace `1.0.0` on,
   any item still `Owed` in a release-readiness dir is a finding (operator
   ruling, 2026-10-17).

The futures filed on the gortyn/phase-7 and phase-8 branches before this
corpus existed stay futures; their phases triage them with the future
statuses (operator ruling, 2026-10-16).

`owed.test.mjs` walks the worked example, one item through each fate and a
promotion with its tombstone, and every rule above in a throwaway repo.

## Citation lint (`cite`)

A separate corpus and a separate grammar from the header lint above; it shares
only the findings/report/exit-code machinery. Scope is the **normative** docs —
`CLAUDE.md`, `.claude/rules/**.md` (CLAUDE.md's path-scoped overflow),
`docs/architecture/**.md`, `docs/decisions/**.md` (the rulings ledger and its
`pending/` fragments excepted: their entries are immutable, rr-rulings-ledger-30,
rr-process-12). PRDs,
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
`lint` then runs seven fixture suites and fails if any fails (so CI's
`docs-tracker` job runs them; it needs `node`, `git` and `python3`):
`node --test tools/tracker/shape.test.mjs` (this check's boundaries),
`node --test tools/tracker/changelog.test.mjs` (the next section's),
`node --test tools/tracker/index.test.mjs` (the slot-stable index, below),
`node --test tools/tracker/owed.test.mjs` (the phase-owed corpus, above),
`node --test tools/tracker/sync.test.mjs` (the mirror skips it), `node --test tools/tracker/rulings.test.mjs tools/release/rulings-fold.test.mjs` (the rulings ledger's trailer check and privacy scan, below, and its fragments' lint and fold) and `python3 -m unittest discover -s tools/context-footprint -p 'test_*.py'`.

`lint --no-fixtures` skips these suites and prints `tracker fixtures: SKIPPED`
in place of their OK line. It is for a quick local read of the documents. A
change under `tools/tracker`, `tools/release` or `tools/context-footprint` runs
the plain `lint`, as CI always does.

## Files many PRs add to

**A file that many PRs add to in the same place** (the changelog, the rulings
ledger) **takes its new entries as per-PR fragments.** Each PR adds one new file
in a folder beside it; one writer folds them in the version-bump commit, with
the PR number read from git; lint checks the fragments as it checks the file. A
new file of this kind reuses the changelog tool's lookup and staging and names
each fragment's PR exactly as its `assemble` does, adding no label or branch
guard of its own. Count the collisions first: a few a month are merged by hand.

## CHANGELOG fragments (`lint`)

`lint` also runs `lintChangelog` from `tools/release/changelog.mjs` (the
format is [`changelog.d/README.md`](../../changelog.d/README.md)): every file in
`changelog.d/` but its README is a `<slug>.md` fragment that parses, with a
known section; `CHANGELOG.md` has no `## Unreleased` heading; and the
`[workspace.package]` version in `Cargo.toml` has its `## <version>` section,
so a bump that skipped `assemble` is red. All three read the tree alone, so
they need no diff and run wherever `lint` runs, `tools/fleet/wave-preview`
included.

## Ruling trailers (`rulings`)

A commit that rests on a ruling names it in a `Ruling: <id>` trailer, and the
PR carrying the ruling's change adds its entry as a fragment under
`docs/decisions/pending/`, folded into
[`docs/decisions/rulings.md`](../../docs/decisions/rulings.md) at the bump (that
file's header holds the rules). `rulings <base> [<head>]` reads the range's trailers
with git's own parser (`%(trailers:key=Ruling,unfold)`). The key is kept and
stripped case-insensitively, not dropped with `valueonly`, so a bare `Ruling:`
trailer reaches the check as an empty value and is refused
(rr-rulings-ledger-14). It also reads each full message (`%B`): a line that
starts `Ruling:` (any case, spaces or tabs allowed before the colon) which git
did not parse as a trailer, one in the body or in a last paragraph mixed with
prose, is refused as outside the trailer block (rr-rulings-ledger-28), since
the commit-msg hook accepts it and git's trailer read never shows it. git
itself parses `Ruling : x` as a trailer, and a value that starts on the
continuation line (`Ruling:`, then ` <id>`) is read whole, so both pass
(rr-rulings-ledger-34). git joins a fold with a space, so an id split across
the fold reaches the check as two words and is refused as not one id. An
indented line is prose and is not read.

Every trailer value must be exactly one id shaped `<track>-<n>` (lowercase
track, optional letter suffix: `rr-ledger-1`, `gortyn-8.5-16`,
`rr-avf-binding-spike-1a`); any other value (two ids, a note, a trailing
period) is refused, never skipped. Each id needs a row in the ledger's summary
table as `<head>` has it (`git show <head>:docs/decisions/rulings.md`, never
the working tree); a section heading alone does not count, nor a first cell in
any later table. A range with no `Ruling:` lines passes without reading the
ledger; trailers with no ledger at `<head>` fail. A `<base>` or `<head>` that
names no commit exits 2 (`tracker rulings: cannot resolve <ref>`), an
instrument error. CI's docs-tracker job runs it on every PR and queue entry
against the same base as `evidence.mjs touched`, and pushes have none. It
reads only the range (operator ruling rr-rulings-ledger-1; the strict grammar
and the head read are rr-rulings-ledger-9): every `Ruling:` line in the
range's messages is judged, and history's few free-text `Ruling:` lines
predate every range, so there is no grandfather set. Measured with this reader
between main at d0a2417e and beta-2 at d04b9e0f: beta-2 to main holds 18
commits and 5 trailers, main to beta-2 holds 132 commits and 8 trailers, none
outside the trailer block in either. The decision is table-tested in
`rulings.test.mjs`, which rides `lint`'s fixtures.

`lint` also scans the ledger for seven classes of its rule 4's private values
(`scanRulingsPrivacy`, operator ruling rr-rulings-ledger-10): a line holding an
email, a 16+ character hex run, a Team-ID-shaped token, a home path (`/root/`
included), a private `.claude/` path (the tracked `.claude/hooks/`, `rules/`,
`skills/` and `settings.json` are public and allowed), a tmp path
(`/var/folders/` and `/var/tmp/` included) or a chat or session link is
refused. There is no exemption list: a legitimate hit is rephrased. Times of
day are not scanned (rr-rulings-ledger-21): every commit already publishes its
author and commit times. LAN address literals are
`scripts/check-private-addresses.py`'s, which CI runs over every tracked file,
the ledger included. The rest of rule 4 is the review's privacy read, not the
lint's: hostnames, key or certificate bytes, account ids, keychain names, and
paraphrase (quoted words, a sensitive subject). The citation lint (`cite`) does
not read the ledger: its entries are immutable, so a later rename of a name one
cites could never be fixed there (rr-rulings-ledger-30).

**Pending fragments** (rr-process-12;
[`docs/decisions/pending/README.md`](../../docs/decisions/pending/README.md)): a
PR writes its new entries to its own file under `docs/decisions/pending/`, and
the version bump folds them in (`tools/release/rulings-fold.mjs`). Until then
the ledger is `rulings.md` plus every fragment: a trailer's id may have its row
in either at `<head>`; the privacy scan covers fragments (not the directory's
README); `lint` refuses a fragment that does not parse and an id with two
entries across them; `cite` skips them. `rulings <base> <head>` also refuses,
with or without trailers, a fragment that exists at `<base>` and has gained an
id by `<head>` (rr-process-12-6): the fold names a fragment's PR from the
commit that created it, so appended entries would take the earlier PR's
number. An in-place edit of an entry adds no id and passes.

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
