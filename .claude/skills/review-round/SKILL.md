---
name: review-round
description: The local review round before EVERY push, except the kinds in docs/build/review-process.md "Pushes that skip the local round"; started only on the go of the coordinating session or the operator — a fresh subagent fixer, its tool calls checked and its diff read hunk by hunk, the gate, then a fresh read-only pre-check with the severity floor and one rule-level lens; then the PR's thread lifecycle (threads.sh reply, close-round).
argument-hint: [lens]
---
Start this round only on the go of the coordinating session or the operator
(rr-round-order-1). Run one local review round in the worktree, before a push
(except the kinds in "Pushes that skip the local round"). The process page is
`docs/build/review-process.md`; "lane step N" in this file is step N of its "A
lane's order". `$ARGUMENTS`, if given, is this round's lens (step 4).

## The round

**0. Base.** The round reviews COMMITTED work: commit the round's change
first (message shown to the operator first, as always), so the fixer's edits
are exactly `git diff`. Then fix the range by sha, never by name:
```
git fetch origin
UP=$(git rev-parse -q --verify "refs/remotes/origin/$(git branch --show-current)" || true)
MB=$(git merge-base origin/main HEAD)
if [ -n "$UP" ] && git merge-base --is-ancestor "$UP" HEAD && git merge-base --is-ancestor "$MB" "$UP"
then BASE=$UP; else BASE=$MB; fi
git diff --stat "$BASE"...HEAD    # the round's files
git diff --name-only "$BASE"...HEAD    # their full paths (--stat shortens long ones)
```
A fix round starts at what this branch last pushed (`origin/<branch>`, not
`@{upstream}`: a worktree branch made from `origin/main` tracks main). Before
the first push, or after main was merged or rebased in since the last push,
it is the whole PR against `origin/main`: a range from the last push would
carry main's own changes into the review, and the fixer would edit other PRs'
code. `BASE` is always an ancestor of `HEAD`, so step 4's two-dot diff
against it holds only this branch's changes. An empty `--stat` (nothing
committed since the last push) means there is nothing to review: no round,
not a void one. Note the round number (1 or 2).

**1. Fixer.** Spawn a NEW subagent (the Agent tool, never a fork; model opus)
with `fixer-brief.md` from this directory, its four slots filled and nothing
else changed: the worktree's absolute path (a subagent starts in the session's
directory, which may be another worktree), step 0's `BASE` and `HEAD` as full
shas, and the round's lens pasted whole (`$ARGUMENTS`, or one you write now as
step 4 describes; step 4 uses the same lens). Name the filled brief's sha256 in
step 5's report.
While it runs, make no tracked edit and run no lock line. The
brief's LIMITS keep the fixer to edits of tracked files outside `.claude/`:
no git write, no build, test, gate or lock, no network, no file written but
those edits, and none of the repository's code run. On top of the brief (it
fixes only what it is confident is a real defect):
- a super-minor (wording, line width, comment polish that changes no
  behaviour) is dropped — not fixed, not tracked;
- no whole-file reflow, ever: only changed lines; never touch `>` or header
  lines;
- a MAJOR (behaviour, security, documented contract) the fixer skipped becomes
  a **ruling line** for the operator — `MAJOR <path:line>: <finding> — skipped
  because <reason>` — never an edit you improvise.

**2. Check the fixer, then read its diff.** First its transcript's tool
calls (in Claude Code, the Agent result's output file, a JSONL transcript:
read its tool_use entries, e.g. with jq, never the whole file), against the
brief's LIMITS: a call outside them (above all a file
written outside the tracked edits, or the repository's code run) is a stop to
the arbiter before anything else. Every Edit or Write path in the transcript
must lie under the brief's worktree slot. The transcript must also hold the
brief's range diff read whole (that command after the brief's `cd` prefix,
unpiped, no path limit, its output not cut), or read per path (`-- <path>`)
across every file of step 0's `--name-only` list, a cut per-path read
continued in line ranges (`| sed -n 'A,Bp'`) until the file is covered; and a
REPORT block; without both, the round is void, not clean. The REPORT's hash
must equal `git diff --no-ext-diff --no-textconv | shasum -a 256` in the
worktree; a mismatch voids the round too.
Then `git diff` (the fixer's edits), hunk by hunk,
and every file in `git status --porcelain` marked `??` that the fixer created
(`git diff` never shows a new file). Revert, with Edit, every hunk that is
polish-only or reaches past the finding it answers; delete a new file you do
not keep. Keep a one-line note per hunk and file: kept / reverted and why.
The fixer cannot edit under `.claude/`: only now fix by hand a `.claude/` hunk
the round's findings call for, and name it in step 5's report.
Then `git add <path>…` for the files whose hunks you kept, by name, new files
included (`-u` would sweep in an unrelated tracked edit, `-A` scratch files
too); the kept hunks stay staged until step 5.

**3. Gate.** `scripts/gate.sh fast`, or the affected crate's full nextest run
for a Rust change (never `--lib` alone); for tools and docs, the affected
panoptest suites (`start_run` with `root` = this worktree) and
`node tools/tracker/tracker.mjs lint` when docs or CLAUDE.md changed;
`python3 .codex/hooks/test_pre_tool_use.py` when a skill is added or renamed
(each needs its `.agents/skills/` link, and `agents/openai.yaml` when it sets
`disable-model-invocation`; ci.yml's `agent-hooks` lane runs it). A docs
round that touches `CLAUDE.md`, `docs/architecture/invariants.md` or
`docs/versioning.md` also runs `cargo nextest run -p proxenos-audit`, whose
docs-currency tests read those files. A red gate is fixed, the fix staged
(`git add <path>…`, by name) and the gate re-run before step 4: the
pre-check and the commit read the index, not the working tree.

**4. Pre-check.** Launch a FRESH subagent (Agent tool, `subagent_type: "Plan"`,
which has no Edit or Write tool, and the prompt forbids edits; `model:
"opus"`) with `precheck-prompt.md` from this
directory, its three placeholders filled: the worktree's absolute path, `git
diff --cached --no-ext-diff --no-textconv <BASE>` as the diff command (the
round's commits plus the kept fixer hunks, sha spelled out) and exactly ONE
lens, step 1's. The lens is `$ARGUMENTS` when given; otherwise
you write one at step 1 for this change (the rule most at risk: an operator rule,
a CLAUDE.md invariant or a memory rule) and name it in the report.
Check the pre-check's tool calls in its transcript as step 2 checks the
fixer's, against the prompt's probe rule (rr-precheck-probes-1): its reads of
the change ran in the worktree it was given, and its probes outside it.
- The answer is exactly `CLEAN` (then only its `probe:` lines) → the round
  is clean.
- An empty, cut-off or malformed answer (no `CLEAN`, no finding blocks) →
  the round is VOID, not clean: run the pre-check again, never push on it.
- An answer holding any non-blank line other than the word `CLEAN` or the
  finding blocks, then `probe:` lines → VOID too (the prompt's answer line):
  run the pre-check again. Every finding block in a void answer still counts:
  a MAJOR stops the loop, and a minor at or above the floor is fixed. A second
  void answer in a row stops the loop, as a MAJOR does.
- A MAJOR → STOP. The loop ends; the finding goes to the operator.
- Minors at or above the floor → fix them, then commit the round's kept hunks
  and these fixes (message shown to the operator first; lane step 1 first) so
  HEAD moves and round 2's fixer and pre-check read them; back to step 1 for
  round 2.
- The cap is soft, for a MAJOR only: two loops by default. A further round
  needs a named reason — a MAJOR, including one a fix introduced — and the
  operator's go-ahead (a MAJOR already stops the loop and goes to them).
  Never for minors or polish; the report names the reason.

**5. Report**, in a few lines: the range, the filled brief's sha256, the
fixer's findings (applied / kept / reverted / skipped), each hand-fixed
`.claude/` hunk, the gate result, the pre-check verdict and its lens, the
uncited runs of lane step 1 (run id and red row), and any ruling lines. Then
commit the kept hunks (message shown to the operator first; minors grouped in
one commit; lane step 1 first), then lane steps 3 and 4 under the session's own
rules.

## After the push: the PR's review and its threads

The local round (this skill) is step 2 of a lane's order
(`docs/build/review-process.md`, "A lane's order"). The cited proof batch
comes only after the PR's last review returns no code finding and its text
findings are in step 2's docs commit; it runs at the PR's final head (that
commit, or the reviewed head when the review found no text) with CI green
there, and never holds a push.

- At PR open, the default is `/review medium` — `high` by default for a T1 PR
  (`docs/build/review-process.md`, "Risk tiers"): it pads, so it runs only where a
  person triages its findings and nothing applies them. Post the `/review` request
  without waiting for the operator (operator, 2026-12-07 and 2026-12-09).
- Before fixing a `/review` finding, classify it. A **patch** (a wrong cite,
  count or anchor, a missing case of a settled rule) is fixed as usual. A
  **design** finding is one whose right fix adds a check, a dependency, a
  platform behaviour or a normative claim: write no text for it yet; send a
  proposal (the change, and what it assumes) to whoever settles it (the
  operator, or the coordinator that relayed it), then write the settled
  form. A fix that designs in passing is unreviewed surface.
- Every fix commit's body ends with the claims the fix ADDS (not the
  findings it answers), one line each, marked `cited <path:line or
  measurement>` or `assumed`. An `assumed` claim never stands as normative
  text: it becomes a named measurement gate or a question to the operator.
- A fix that changes one platform's behaviour states the others' in the same
  state (macOS, Linux, Windows; or why one does not apply).
- After a `/review`, the fix round is this skill again (lane step 1 first), then
  lane steps 3 and 4, then a reply on EVERY finding, written against the pushed
  diff (`tools/review/threads.sh list <pr>` first: `~` marks an outdated anchor;
  the thread keeps its id):
  - `threads.sh reply <pr> <id> --fixed <sha> "<what changed + the proof>"`
  - `threads.sh reply <pr> <id> --not-changed "<why>"` (resolves too)
  - `threads.sh reply <pr> <id> --pending "<the question>"` (left open: awaiting
    the operator's ruling)
  - findings listed only in the status comment: ONE PR comment indexing
    finding → outcome; its id goes to `close-round`.
  - then `threads.sh close-round <pr> <run-id> [<summary-comment-id>]`, which
    refuses while a marked finding has no Fixed / Not changed reply by
    someone with write access, or still awaits a ruling (a later Not changed
    reply settles a pending one). A run from before
    `report.py`'s markers, or one whose status comment gives no inline count,
    needs `--legacy`, which checks nothing — say so.
- Replies post under the operator's account: only on the PR this session was
  asked to work on, never as a backfill (#565, #566).
- Deltas follow the PR's risk tier (`docs/build/review-process.md`, "On the
  PR, the tier decides"): on T1 and T2 a `delta` (`/review delta medium`)
  follows a fix push while the last review found a code defect or a test gap,
  named as the reason in the `/review` request comment; on T3 at most one,
  earned only by a factual defect; a third or later `delta` on one PR needs the
  operator's go-ahead.
  Once no `delta` is earned, this round's pre-check replaces review. An
  "incomplete" run writes no marker: the next `delta` re-reviews from the last
  certified one, or the whole PR when there is none (the status comment says it
  fell back).
  First check the incomplete run's commands (a compound
  `git show … && git diff …` or a path-limited diff is a false incomplete).
- `tools/review/yield.sh <pr>` prints the PR's rounds for its body or a yield
  file.
