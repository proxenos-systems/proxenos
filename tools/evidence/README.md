# tools/evidence — referenced evidence records

An evidence record (`docs/prds/<track>/results/M<phase>.<milestone>.jsonl`) is
the artifact a milestone close leaves when its claim is one the gate cannot
express — *when* a work item owes one is the rule in
[`docs/plan-template.md`](../../docs/plan-template.md) §Evidence. This
directory is the whole mechanism for the **referenced** form of that record:
one zero-dep ESM script (node ≥ 18 and `git`) plus this README, which carries
the **normative record grammar** the validator enforces.

```
node tools/evidence/evidence.mjs build --record M4.4 --rev <sha> --base stub.json [--scrape-splices] [--note "<sentence>"]
node tools/evidence/evidence.mjs validate            # CI: docs-tracker; the pre-push `evidence` lane
node tools/evidence/evidence.mjs resolve M4.2 SR-1   # print the close text a criterion points at
node tools/evidence/evidence.mjs touched <base> [<head> | --from-merge]   # CI: docs-tracker, --from-merge, on PRs and queue entries
node tools/evidence/evidence.mjs verdicts --record T9v [--root <abs worktree>] [--from <dir>]... [--out <file>]
node tools/evidence/evidence.mjs census [<head>]           # once, before the public release: owed/release-readiness/t9/75
node tools/evidence/evidence.mjs archive-hash <dir> [--manifest]   # a raw capture's digest, for derivation.raw_archive
node tools/evidence/evidence.mjs archive-verify <dir> --record T13x --label screens
node tools/evidence/evidence.mjs --self-test         # hermetic; a throwaway git repo
```

It is an internal process tool, deliberately NOT a panoptest suite: panoptest
orchestrates test runs, and this checks a document against git history. It is
also not a `tracker.mjs` subcommand — tracker's `sync` runs on a shallow
checkout (`tracker.yml`), and this cannot. The older per-milestone validators
(`tools/gortyn-m2x`, `-m3x`) check the *copied* record form against committed
transcripts and are unaffected.

## Why "referenced"

The copied form carried each PRD close text verbatim in `criteria[].actual`.
For M4.3 that was 46 KB, 80 % of it prose the PRD already holds about things
the gate already checks, against 7 KB unique to the record (the tree pin, the
CI run, the host, the splice ids, the measured numbers, the verdict). A
referenced record INDEXES the close texts instead: the close text stays the
authority, and the record pins the tree it was true on.

The cost, paid deliberately: a line number is only stable because the record
pins a rev. **The rev is load-bearing and is never dropped**, and nothing here
ever reads the PRD from the working tree — always `git show <rev>:<file>`.

## Evidence tiers

A record's evidence comes in three tiers, and only the first two live in the
repository:

1. **The record**: `results/<name>.jsonl` and the scope's `evidence-registry.json`.
   `validate` and `touched` check them in CI.
2. **The proofs it cites**: `results/transcripts/<name>/evidence/verdicts.jsonl`
   and the splice patches a close text names. They are small text, and a reader
   needs them to re-run or check a cited splice.
3. **Raw captures**: screenshots, screen recordings, raw audit and telemetry
   dumps, long logs. They are most of the bytes (about 86 MB of
   `docs/prds/*/results/transcripts/`, 2026-12-07), no tool re-reads them after
   the close (the closed gortyn validators under `tools/gortyn-m*` excepted,
   some of them in `panoptest.toml`'s `gate.evidence` and some, such as
   `gortyn-m54` and `gortyn-m65`, in no suite), and they are the largest
   surface to scrub before
   the repository is public.

From 2026-12-07 a new capture that shows a sensitive operational surface (an
app store or developer console, a live fleet host or certificate, a billing or
account screen), and any new screenshot or screen recording, stays out of the
repository. Archive it privately, and name it in the record by its digest in
`derivation.raw_archive` (below). Text captures that are not sensitive may
still be committed as before. CI enforces the screenshot and recording half
(`touched`, below); a sensitive text capture can only be told apart by reading it, so that half
is the author's judgement and the review's question. The captures already committed stay where they
are: history is kept whole through the public flip
(`docs/release-engineering-followups.md`, provenance timestamps), and the
gortyn validators read theirs.

## Record grammar

One JSON object on one line. Keys, in this order:

| Key | Source | Meaning |
|---|---|---|
| `hypothesis` | author | the record's name; equals the filename stem (`M4.3`) |
| `run_id`, `ci_run`, `host`, `pin` | author | the collection run, the CI run that ACCEPTED the tree (in the docs-only form, the run that accepted H: see below), where the local legs ran, the commits |
| `criteria_source` | **built** | `{file, rev, note}` — see below |
| `derivation` | author | what the verdict was derived from (`gates_local`, `tests`, `splices`, plus whatever the milestone measured) |
| `criteria` | **built** | one entry per close-text item, in the PRD's order |
| `criteria_count` | **built** | `criteria.length` |
| `verdict`, `notes` | author | the judgement, and what a reader must know to trust it |

The author-sourced fields are **historical statements about runs that
happened**, and only the built fields are ever regenerated. `build` re-emits
the others from their RAW text, never through a parse → stringify round trip,
which is not the identity: it turned M4.1's measured `75.0` into `75` and
every `\u2014` into the character, in a conversion whose `jq` comparison
still said "identical". Every string and number keeps its bytes; only the
whitespace BETWEEN tokens is dropped, which is what makes a pretty-printed
stub one line. Re-collecting is a different act and gets a new `run_id`.

`criteria_source`:

- `file` — the PRD, repo-relative; equals the registry's `file`.
- `rev` — 8–40 hex digits naming the record's **own accepted head**: the tree
  CI accepted and the legs ran on, or, in the docs-only form ("What `validate`
  refuses"), the docs commit D. It must resolve to exactly one commit and be
  an **ancestor of HEAD** — so the feature branch that carries a record merges
  with a merge commit, never a squash or a rebase, which would orphan it.
- `note` — how to resolve a line, plus anything specific to this record (a
  converted record names the commit holding its pre-conversion form).

Each criterion is exactly `{id, expected, close_text_line, pass, status}`:

- `id` — the close-text item's id (`P4-32a`, `SR-1`).
- `expected` — the item's bold headline: whitespace collapsed, one trailing
  `.` removed.
- `close_text_line` — 1-based line of the item's `- **<id> — ` in `file`
  **as of `rev`**.
- `pass: true` — the close text holds: a close-text block only lists items
  that shipped; one that did not hold has an open question, not a close text.
- `status` — how it holds, read from the headline alone: `"partly_met"` when
  the headline carries `PARTLY MET` (the item holds in part), `"descoped"`
  when it carries `DESCOPED` (dropped by an operator ruling), `"evaluated"`
  otherwise. Uppercase only. `build` derives
  it; `validate` refuses a status that disagrees with the headline in either
  direction, a headline that carries both words, and any other value. The two
  values are additive: a record built before them is `"evaluated"` and still
  validates, unless its headline carries either word (M8.4's did, and it was
  re-emitted with this change) (operator-approved wording, 2026-10-22).
- **`actual` is refused.** The copied form does not creep back.

`derivation.splices.run_ids_in_close_texts` / `count_in_close_texts`, when
present (`--scrape-splices`), are the panoptest run ids backticked in the
block, and are re-scraped by `validate`.

`derivation.raw_archive`, when present, names the raw captures (tier 3, above)
the record kept outside the repository. It is a non-empty array of objects,
each exactly:

- `label`: the capture's name within the record (`screens`), unique in it.
- `sha256`: 64 lowercase hex digits, the digest of the capture's **manifest**,
  never of a tarball: `archive-hash <dir>` prints it. The manifest is one
  `<sha256 of the file>  <path>` line per file, `/`-separated, sorted by bytes;
  only plain files are allowed, named in printable ASCII other than `\`, and
  no name part may start with `-` (the one-liner's `shasum` would read it as
  an option), and the metadata the OS writes beside a capture (`.DS_Store`,
  `Thumbs.db`, `ehthumbs.db`, `desktop.ini` and `.directory`, and the
  `.fseventsd`, `.Spotlight-V100`, `.Trashes` and `$RECYCLE.BIN` directories,
  each at any depth and in any case, and an AppleDouble `._*` file from a
  copy onto SMB or exFAT) is refused, so the digest cannot change under a
  capture nobody edited: remove it and hash again. Files are read in chunks, so a recording
  past 2 GiB hashes too. A
  tarball's own hash depends on the tar and zstd versions and on mtimes, so the
  same capture would hash differently on two hosts. The manifest's digest does
  not, and it is the same for a public bundle and a private archive.
  `archive-hash <dir> --manifest` prints the manifest itself, and
  `(cd <dir> && find . -type f | sed 's|^\./||' | LC_ALL=C sort | while IFS= read -r f; do shasum -a 256 "$f"; done) | shasum -a 256`
  reproduces the digest without this tool (checked on two gortyn capture
  directories, 2026-12-07).
- `visibility`: `public` or `private`.
- `uri`: required for `public`, an `https://` link; optional for `private`,
  and then a name, never a link: `<store>:<path>`
  (`corporate-records:evidence/T13x`).
- `note`: optional prose.

`build` copies `derivation` byte for byte, so the field needs no flag.
`validate` checks the pointer's shape only: CI cannot reach a private archive.
`archive-verify <dir> --record <name> --label <label>` checks a capture's bytes
against it wherever the capture is (exit 0 match, 1 mismatch, 2 when the label
or the capture cannot be read).

## The registry

`validate` cannot take a record's word for where its own close texts are, so
each results directory carries an `evidence-registry.json` — reviewed data the
record cannot edit about itself:

```json
{
  "file": "docs/prds/gortyn/phase-4-mesh-agent-forwarding.md",
  "id_pattern": "P4-\\d+[a-z]?|SR-\\d+",
  "require_registered": "^M4\\.\\d+[a-z]?\\.jsonl$",
  "records": { "M4.3": { "anchor": "*Close texts (2026-09-19, gortyn/4.3 — " } }
}
```

- `anchor` — a literal that opens the record's close-text block in `file` **at
  the record's rev** (not today). The block runs to the next `## ` heading,
  the next `*Close texts (`, the next `**N.M — ` milestone group heading, or
  the record's own `end` (below), whichever is first. New blocks open with `*Close texts (<date>, <track>/<N.M> — `
  (the ` — ` keeps `4.3` from also matching `4.3a`);
  M4.2's anchor is its group heading because at `96526595` its close texts had
  replaced the normative items in place and no italic opener existed yet.
- `id_pattern` — the item ids, as a regex alternation. An item is
  `- **<id> — <headline>** <body>`; the ` — ` inside the bold is what separates
  it from a normative `- **P4-11** …` item sharing the list.
- `require_registered` — filenames in the directory that MUST appear under
  `records`. A record nobody registered is a record nothing checks.
- A record entry may carry its OWN `file` and `id_pattern`, which then replace
  the registry's for that record (and its `criteria_source.file` must name
  that file).
- A record entry may also carry an `end`: a literal line (e.g.
  `**Fleet-ops window**`) that closes its block when no milestone heading
  does. gortyn/5.3's block is followed by the fleet-ops window, whose
  normative `- **P5-6 — …**` item has the close-text shape and would
  otherwise be read into the record. A registered `end` absent after the
  anchor at the record's rev is refused, never skipped. This is how one results directory indexes more than one phase's
  PRD: gortyn/phase-5's `M5.x` records sit beside phase-4's `M4.x` in
  `docs/prds/gortyn/results/`, each entry naming
  `phase-5-sandbox-mesh-ssh.md` and `P5-\\d+[a-z]?`, and the directory's
  `require_registered` covers both prefixes.

A new results directory joins by carrying a registry and being added to
`SCOPES` in `tools/evidence/scopes.mjs`, which `evidence.mjs` and the
tracker's close-line check both read. `docs/prds/release-readiness/results/` joined
that way (T9, 2026-10-12): a later collector there opens its own
`*Close texts (<date>, release-readiness/<item> — ` block in that PRD's
§Close texts, before the appendices, and registers that opener as its
record's `anchor`. Its ids are the PRD's gate ids or a hoisted future's
number (`REL-4`, `BETA-2`, `0157`).

## Cited runs' verdicts

This section and the `verdicts` clause under "What `validate` refuses" are operator-approved
wording, 2026-11-03 (rr-cited-run-verdicts-3).

A close text cites a splice by its panoptest run id, but the run lives only in the local, git-ignored
store it ran in, which loses it when the worktree goes and when `[retention] runs = 100` prunes it
(`owed/release-readiness/t9/04`: 772 of 943 cited ids gone on 2026-10-19). So a record carries each
cited run's verdict object beside it:
`<scope>/transcripts/<record>/evidence/verdicts.jsonl`, one line per run id the record's close-text
block backticks at its rev (the ids `--scrape-splices` collects), in the block's order:

- `{"id": "<run id>", "show": {…}}` — `panoptest show <id> --json`, from the store under `--root`;
- `{"id": "<run id>", "meta": {…}}` — the run directory's `meta.json`, when the store no longer has
  it, from a copy under a `--from` dir (`<dir>/<id>/meta.json`: the testing skill's `.claude/runs/`,
  or a box run's `meta.json` copied back). `show --json` is `meta.json` plus the derived `run_dir`
  and `state` (one run diffed, 2026-11-03), so the arms differ only there.

The verdict object only: never logs or artifacts (about 1.1 KB per run measured, against about
100 KB for a full run directory). The bytes are panoptest's, minified,
except the strings that are shortened: each string is read as its decoded value, and the run's
worktree root becomes `<worktree>` and the home directory `~` only where it is the value's whole
leading path (the value itself, or followed by `/`, or by `\` when the path is a drive (`C:\`)
or UNC (`\\`) path), at the value's start, after
`panoptest:`, or after one `--flag=`; a shortened string is re-encoded, and every other byte is
left as panoptest wrote it. Any other occurrence (a path inside a longer one such as
`/var/home/<x>` or `C:/home/<x>`, a sibling such as `<root>+2`, `<root>:`, or a path after a space
or other text) is refused, not rewritten, and so is a line still holding the root, the home, or
any other home directory after that; a run whose strings hold one must be re-run from a
differently named tree (operator-approved wording, 2026-11-03 (rr-cited-run-verdicts-15); revised
2026-11-04 (rr-b20-record-10); revised 2026-11-04 (rr-b20-record-11)).
`--home <path>` (repeatable) names each further home directory to shorten, besides the local
home, which is always shortened and checked, for a record whose cited runs come from more than one
host; every other home-shaped string is still refused (operator-approved wording, 2026-11-04
(rr-b20-record-5); revised 2026-11-04 (rr-b20-record-11)).
panoptest records environment variable NAMES only, never values (measured on a real run; the
self-test keeps that sample). `verdicts` writes nothing when any cited id is found nowhere, and names
each one.

`verdicts` runs in the collect order below, after `build` and before `validate`, and its file is
committed with the record. Every record registered from this change on carries one; the records
registered before it (a frozen list in `evidence.mjs`, `PRE_VERDICTS`) are closed: a verdicts file they carry is checked line by line, never against their close texts, and `verdicts` will not write over their evidence directories (`--out` writes a salvage only to a new file, as the 2026-11-03 salvage did). CI has no store, so it checks the file's presence and shape against the close texts,
never that a verdict is true. A `Re-verified:` trailer's run is not covered
(`owed/release-readiness/t9/29`).

## What `validate` refuses

A missing, non-JSON or incomplete `evidence-registry.json` (a failed check,
exit 1 — never the instrument gap) · an unregistered record · a registered
record that is missing · more than one
JSON line · a missing key · `hypothesis` ≠ filename · `criteria_count` ≠ the
array · an `actual` key, or any criterion key set but the five · a duplicate
id · `pass` ≠ true · a `status` outside the three, one that disagrees
with its headline, or a headline carrying both words · a `file` that is not the registry's · a `rev` that is
absent, malformed, ambiguous or unknown · a `rev` that is not an ancestor of
HEAD · a missing, extra or reordered item against the block at `rev` · a
changed headline · a changed line · **a cited line that does not start its
item** (read straight from the file at `rev`, without the block parser, so a
defect `build` and `validate` share cannot pass both) · a splice-id list that
disagrees with the block · a record name another scope also registers · for a record outside `PRE_VERDICTS` whose block cites run ids: a missing
`verdicts.jsonl`, a line that is not JSON or not exactly `{id, show}` / `{id, meta}`, a `run_id`
that is not the line's id, a `verdict.kind` outside `met` / `violated` / `instrument_error`, a
duplicate id, a cited id with no line, or a line for an id the block does not cite. A
`derivation.raw_archive` that is not a non-empty array of objects with exactly the keys above · an
empty or non-string value · a duplicate label · a `sha256` that is not 64 lowercase hex · a
`visibility` outside the two · a `public` entry without an `https://` `uri` · a `private` `uri` that
is not `<store>:<path>` · a home directory (`HOME_SHAPED`) in any value · a `label` or `uri` that is
an absolute, `~`, `file:` or UNC path.

A shallow clone is exit 2 — an instrument gap, never a pass. The CI job that
runs this checks out with `fetch-depth: 0`.

Because every check resolves at the record's own rev, **editing the PRD at
HEAD can never turn this red**. What can: editing a record, landing a new one
(malformed, or unregistered), or rewriting history.

### The docs-only form

A record whose close texts land in a docs commit D after the code head H that
CI accepted may be built at D and pushed with it (ruling rr-onepush-1), when
every commit in H..D touches only `docs/` and `changelog.d/`. Its
`criteria_source.rev` is D, and its `ci_run` names H's run and carries,
anywhere in its text and exactly once, the parenthetical
`(accepted <H>; <H>..<D> docs-only)`: each of `<H>` and `<D>` is 8–40 lowercase
hex digits, and `<D>` is spelled as the rev is.

Any parenthetical in `ci_run` that holds no parenthesis, opens with the word
`accepted` and closes with `docs` and `only` (joined by `-`, `_`, whitespace or
nothing), in any case and with spaces allowed inside either end, is read as a
marker (`/\(\s*accepted\b[^()]*\bdocs[\s_-]*only\s*\)/gi`): a second one is
refused, and so is one off the grammar (`(accepted: …`, `docs only`, a 7-hex
H, uppercase hex). Text outside that form is prose and takes no check, such as
prose that only says "docs-only". With a marker, `validate` refuses: two
spellings of `<H>` · a `<D>` that is not the rev · an `<H>` that does not
resolve to one commit, or is D · an `<H>` that is not an ancestor of D · a
merge commit in H..D (`git rev-list --merges`; a merge of main brings code) · a
path outside `docs/` and `changelog.d/` in the net diff (`git diff --name-only
--no-renames -z <H> <D>`) or in any one commit's own paths (`git diff-tree -r
--no-commit-id --name-only --no-renames -z` for each commit of `git rev-list
H..D`; a code path added and later removed leaves the net diff clean) · an
empty net diff. A code file moved into `docs/` is refused: its old path is a
change outside the set. Each refusal names the record, the rule and what
offends (the first path or commit, or the marker's own text), never the
content of a file in the range.

The form changes only what the record cites, never the gate: D's own CI still
runs and must be green before any merge, which the merge queue enforces,
because CI reads files under `docs/` (`proxenos-audit`'s tests read
`docs/architecture/invariants.md` and `docs/versioning.md`, and the
docs-tracker job lints, cites and validates the tree), so a docs-only commit
can change CI's result. Once a merged record uses the form, the check is
permanent like the format's other keys: removing it would leave that record's
marker unchecked, and a later record could then claim the form falsely. The
check reads only a record that carries a marker: a record with none is checked
as before the form existed, and `validate` has never known which head CI
accepted.

## The parse defences (do not re-derive them)

`build` refuses to emit rather than record something short, and each refusal
is a defect that already happened once:

- items are split **by index**, never with a terminator lookahead —
  JavaScript has no `\Z`, so `(?=^- \*\*|\Z)` means "the next item, OR the
  letter Z", and every splice run id contains a Z: 37 of 43 bodies were
  truncated in a record that still claimed to be complete;
- the headline is matched with `[\s\S]`, because the docs are hard-wrapped and
  a `.`-based match dropped the 5 of 43 items whose headline spans two lines;
- a body with an **odd number of backticks** is a truncation and refuses;
- every `- **<id>` the block lists must have been scraped;
- the last item stops at the next italic section, not at the block end.

## `touched`: a later change and a closed record's pins

CI re-runs every pinning test on every push, so a pin that still passes is
covered. What it cannot see is a pin edited or deleted together with the code
it pins: the claim weakens and stays green. `touched <base> [<head>]` reads the
diff from `merge-base(<base>, <head>)` and:

- takes every backticked `lower_snake` name in each registered record's close
  texts (the block at the record's own rev; a `module::path::name` citation
  by its last segment) that is a **test fn** in a `.rs` file at the merge-base
  (a `#[…test]` attribute above it, multi-line attributes crossed whole): that
  is a **pin**. Its span runs from its first attribute or doc line, so an added
  `#[ignore]` or `#[cfg]` or a dropped `#[test]` lands inside it, to its closing
  brace, the `}` at the `fn` line's own indentation (rustfmt's layout), so a
  nested helper `fn` cannot end it early. In a changed file each pin's
  attribute and doc block is also re-walked at the head, so one added on top of
  the span (a multi-line attribute, one followed by a comment, one replacing
  the blank line) is a change to the pin. The diff is read with `--no-color --no-ext-diff`
  and explicit prefixes, so the user's git config cannot empty it;
- **fails** (exit 1) when the diff deletes or renames a pin's file, or a hunk
  lands inside a pin's span, unless a commit in the range, at or after the last
  commit that changes that pin, re-verifies it in one of three forms (operator
  ruling, 2026-10-17):
  `Re-verified: <record> <pin> — splice <text naming a panoptest run id> at <sha>`
  (re-proved to discriminate; a label or a note may sit before `at <sha>`,
  which ends the line, but since 2026-10-29 a prose "red" with no run id is
  refused, operator),
  `Re-verified: <record> <pin> — mechanical: <why the
  assertions are unchanged>`, or `Re-verified: <record> [<pin>] —
  operator ruling <YYYY-MM-DD>`.
  When a merge follows the trailer, the commits after it are read one by one,
  so a change a later commit reverts still counts. A merge of the base (every
  parent but the first is an ancestor of the base the check runs against)
  changes the pin only where a line of its result inside the pin differs from
  every parent, git's `--cc` reading: what it brings in was the base's own
  PR's to answer. Any other merge, a side branch's, is a plain change from its
  first parent. With no merge after the trailer, or a trailer on a commit off
  the tip's first-parent line, the whole diff from that commit to the tip is
  read, so a change reverted before the tip does not count.
  Only a ruling may name the record alone and
  cover all its pins. "CI run" is refused: CI passing a pin weakened with its
  code is the failure this exists for. A refused line is listed and covers
  nothing. A flag on a claim a later milestone deliberately superseded (a
  refusal removed, a bound moved) is neither a splice nor `mechanical:`: it
  takes `operator ruling <date> — superseded by <milestone>`, because changing
  a closed claim is the operator's call;
- **fails** (exit 1) when the diff adds, overwrites or changes the type of, on
  net, a screenshot or recording (`.png`, `.jpg`, `.jpeg`, `.heic`, `.heif`,
  `.avif`, `.gif`, `.webp`, `.bmp`, `.tif`, `.tiff`, `.mov`, `.mp4`, `.m4v`,
  `.webm`, `.mkv`, `.avi`, any case; a PDF is not on the list, being as often a
  document as a capture) under `docs/prds/<track>/results/transcripts/`
  ("Evidence tiers"), unless the newest commit that adds or changes it keeps it
  by name: a `Capture-kept: <path> — <ruling id>` line at column 0 naming the
  path exactly, whose id is also that commit's `Ruling:` trailer (read as git
  parses it: any case, a folded value), so CI's `ruling trailers` step checks
  its ledger row, and is never one of the rulings that set this policy
  (`rr-evidence-tiers-1`, `rr-evidence-tiers-review1-picks-1`). A bare
  `Ruling:` line keeps nothing; a path with a line terminator cannot be named
  on one line, so it cannot be kept. A capture added and removed again in the
  range is not flagged; an earlier kept commit does not cover bytes a later one
  wrote; a committed one moved to a new path is an add; a merge whose result
  differs at the path from every parent wrote it itself, counts as a writer
  only when its bytes are the head's, is the newest when it comes first in
  topological order, and fails, since a merge's write is never kept (taking
  one side's bytes as they are is no write of its own). Deleting a committed
  capture is not flagged. The captures committed before the rule are flagged
  only when a change writes them;
- prints, as advice, the records whose close texts backtick a path the diff
  touches: the rows of the PR template's "Evidence touched" block.

In CI the step runs `touched <base> --from-merge`. HEAD there is the merge
commit GitHub builds: the PR merged into its base, or a queue entry merged onto
the entry ahead of it. `--from-merge` takes the head from its second parent,
the PR head. Read from the merge itself, a PR commit is off the first-parent
line, so its trailer falls back to the diff from that commit to the merge,
which holds the base's changes: a pin the base changed on another line reads as
changed after its trailer (a self-test row pins that limit). A HEAD that is not
a two-parent merge is exit 2, never read as the head, so the flag assumes a
merge-commit queue. The self-test pins the resolver and its failure; no row
reads `ci.yml`, so the step's use of the flag is not pinned.

The rule that goes with it is plan-template §Evidence: a flagged pin of a
clause-1 or clause-3 record needs a re-run or an operator ruling before merge;
"not affected" with a reason stands only where nothing is flagged. Blind spots,
by construction: a pin cited only as a suite, a test generated by a macro, a
claim the close made in prose, a pin switched off from outside its own block
(a `#[cfg]` on its enclosing `mod`, a file-level `#![cfg]`, a Cargo `[[test]]`
or `required-features` edit; also `future/0314`), a pin whose body holds a line that is exactly
its own closing indentation plus `}` inside a multi-line string (the span ends
there; none of the 445 pins measured 2026-10-17 does), and a pin after its
rename — the record names
the old name, which matches nothing at the next merge-base, so the trailer that
re-verified the rename guards it once and nothing after (`future/0314`). The
on-demand review asks the closed-phase question for those
(`docs/build/review-process.md`). A same-named test in another file counts as
the pin too (1 of the pins measured 2026-10-17, a proptest/table twin pair of
one claim), and so does a test named like the last segment of a method
citation (`Type::method`); and the walk over an attribute block that ends in
`]` reaches up to the nearest `#[`, so above a proptest block it takes in the
module lines up to `#[cfg(test)]` — which is what keeps a cut
`proptest_config` case count inside the pin. Over-flagging is the safe
direction. Measured 2026-10-17 against
`main`: the 22 registered records name 445 pins, and `gortyn/phase-7` and
`gortyn/phase-8` each touch 17 of them (M4.x, M6.x) with no trailer; every one
inspected is a real edit.

## `census`: pins cited in closed docs, once

`touched` guards a later PR, and only for the pins a registered record names
(`owed/release-readiness/t9/74`). `census [<head>]` is the one-time look
back that `owed/release-readiness/t9/75` asks for before the repository goes
public; it is not wired into CI. At `<head>` (default `HEAD`) it reads:

- **the closed docs**: every `.md` under `docs/prds/gortyn/` (bar its
  `owed/`), `docs/prds/v1.0/` and `docs/foundation/`; byzantion's
  `phase-1` to `phase-10` files and `vllm-backend.md`;
  `docs/prds/repo-correctness-hardening.md`; the release-readiness PRD from its
  `## Close texts` line to the next `## `; and every owed or future item
  whose `Status` is `Fixed` or `Resolved` (`CENSUS_*` in `evidence.mjs`);
- in each, every backticked `lower_snake` name, as `touched` takes them;
- **the citing commit**: the oldest commit in the doc's history (renames
  followed) that added a line holding the name as a word;
- the name's test fns there (`touched`'s `pinAt`), each compared with
  `<head>` by `touched`'s span reading: a hunk in the span, a changed
  attribute or doc block, the file deleted or renamed;
- for a change, a cover: a `Re-verified:` line naming the pin (under any
  record) in a form `touched` accepts, on a commit after the citation, with
  no change to the pin after it. A line naming the pin in a refused form is
  listed beside it.

Beside each changed pin it also gives `since_last`: the change, if any,
since the NEWEST commit that wrote the name into the doc (`last_cited_at`);
a pin unchanged since then was edited before a later citation of it. A test
fn gone from a file that stays is named, never read as unchanged (`touched`'s
span reading sees no change when the fn is absent at both ends): its change
reads `its test fn is gone at <head>`, and `since_last` reads `gone` when it
was already gone at the later citation.

It prints one JSON line per (doc, name) to stdout and a count per class to
stderr: `unchanged`, `changed_covered`, `changed_uncovered`,
`test_after_citation` (no such test at the citing commit, one at `<head>`),
`not_a_test`, and `no_citing_commit`. `changed_uncovered` is the list each
hit is triaged from (re-verified or recorded).

Blind spots, besides `touched`'s own (a suite, a macro, prose, a cfg or
Cargo edit outside the span, `future/0314`):

- a doc whose text was copied in from another file dates its citations at
  the copy, so a change between the first citation and the copy is missed;
- a trailer that names a same-named pin of another claim covers this one;
- a cover is read at the pin's path at the citation, so when that file is
  renamed or deleted before the trailer, a later change to the test at its
  new path still reads covered;
- a name added as a word before it was a citation dates the citation
  earlier: that widens the comparison, and a `Re-verified:` trailer
  between the word and the citation then counts as cover, so a row can
  read covered that is not;
- a test fn is looked for only in `*.rs` files, so a cited node, Python or
  Swift test reads `not_a_test`;
- work merged after `<head>`: `touched`, and `t9/74` for the docs outside
  the registry.

## Collecting a new record

Order is the plan template's: push → every lane green → collect → commit →
push. In the docs-only form (above), the record is instead built at the docs
commit D and pushed with it, its `ci_run` naming H's run with the marker.
Then: add the record's `anchor` to the registry; write a stub JSON with
the author-sourced keys; `build --record … --rev <the accepted head, or D in
the docs-only form> --base
stub.json [--scrape-splices] > results/M….jsonl`; `verdicts --record …
--root <the worktree the runs ran in> [--from <worktree>/.claude/runs]`;
`validate`; commit the record, the registry line and `verdicts.jsonl`
together. A raw capture that stays out of the repository ("Evidence tiers") is
hashed with `archive-hash` before it is archived, and its entry goes into the
stub's `derivation.raw_archive`.
