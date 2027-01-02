# Review process — the round before a push, the threads after it

How a change gets reviewed between the author's worktree and `main`: a local
round before every push (except the kinds under "A lane's order"), the
on-demand Claude review at PR open, and a lifecycle that leaves every finding
answered and the handled ones collapsed.
The review workflow itself (trigger, posture, certification) is in
[`release-engineering-followups.md`](../release-engineering-followups.md)
§ "Claude Code PR review — on demand"; the measurements this process rests
on are under Metrics below.

## When to run what

| moment | what | effort |
|---|---|---|
| before EVERY push | the `review-round` skill (`/review-round [lens]`) in the worktree, unless the push is one of the kinds in [A lane's order](#a-lanes-order) | `medium` |
| PR open | `/review medium`, posted by the PR's session without waiting for the operator (operator, 2026-12-07 and 2026-12-09) | `medium`; `high` by default for a T1 PR |
| after each review's fix push | the round again, a reply on every finding, `close-round`, then `/review delta medium` when the PR's tier earns it (below) | `medium` |

**Risk tiers.** Every PR carries one, named in its first body and judged
again whenever its diff changes; anyone may raise it, and only the operator
lowers it.

- **T1, security or normative:** keys, trust files, the relay or seat door,
  `docs/architecture/invariants.md`, `CLAUDE.md`, `.claude/rules/`, ADRs,
  `.github/workflows/`, publication.
- **T2, ordinary code, tooling included:** crates, the app, tools, hooks,
  `.claude/skills/`, dependency bumps.
- **T3, docs or record only:** docs, owed items, READMEs, ledger fixes.

A PR takes the highest tier any of its changes falls in.

**The local round** (`.claude/skills/review-round/SKILL.md` has the steps):
commit the work; fix the range by sha (the last push for a fix round; the
whole PR against `origin/main` before the first push or after main was merged
in); a fresh subagent fixer with the skill's fixed brief (`fixer-brief.md`),
its tool calls then checked against the brief's limits; read the fixer's
diff hunk by hunk, new files included, and revert anything polish-only or
over-reaching; the gate (`scripts/gate.sh fast`, or the affected crate or
panoptest suites); then a fresh read-only pre-check subagent with the
severity floor and ONE rule-level lens (it may probe a claim only through
a pipe from `git show`, writing no file, every run listed:
rr-precheck-probes-1, rr-sf-r2-triage-1). Only an answer of exactly `CLEAN`, followed by
nothing but its probe lines, is a clean round;
an empty or malformed one, or one holding any non-blank line besides `CLEAN`,
the finding blocks and the probe lines, is void, and its finding blocks still
count. A MAJOR stops the loop and goes to the
operator, as does a second void answer in a row; minors are fixed and
committed before round 2.

**The fixer holds no lock** (rr-subagent-fixer-form-2). It builds and tests
nothing and edits only the builder's own worktree, so it needs no lane-wide
hold and no lock window. While it runs, the builder makes no tracked edit and
runs no lock line.

A PR touching docs/decisions/rulings.md or docs/decisions/pending/: the
pre-check's lens includes a privacy read of each added or corrected entry
(rule 4).

**Why `medium` wherever findings are applied or posted.** The CLI's recipes
(read from the binary of CLI 2.1.293; at 2.1.345, which the review job now
pins, the high recipe is rewritten as recall-first with no verify vote, and
the medium and low recipes are not found as text, so the targets below are
2.1.293's; owed t9/138): `low` targets min(files
changed, 4) findings and does one more pass if it has fewer; `high` targets at
least 5; `medium` asks that every finding be one a maintainer would act on,
with a verify vote. A fixer applies whatever survives, so a padded recipe
writes padding into the commit. `high` is for a read-only pass a person
triages: the PR-open review of a T1 PR (its default, which the operator
can still change), or an extra local pass the author
asks for. `low` is never used, and `/review` refuses it: at CLI 2.1.345 it ends
in plain lines, not in the list that the Report step reads.
(2026-12-22: the `medium` and `high` recipes of 2.1.345 have been read since, in
`owed/release-readiness/t9/138`. Both words send the same request, with no
verify step. The rule above is unchanged until that item settles it.)

**The severity floor**, in every pre-check and (with S2) every `delta`:
report only behaviour, security or documented-contract defects; wording, line
width, comment polish and restatements of settled findings are not findings;
an empty list is a valid result. A super-minor is dropped, not fixed and not
tracked.

**Findings about third-party packaging and metadata.** A finding about how we
handle what third parties publish about their packages (a dependency's
metadata, packaging, licence or notice files, or an upstream tool's report on
them) that nothing we ship reaches today is fixed if the fix is small, or
filed as an owed item. It is not a MAJOR and never extends a cap, unless it
would be a deal breaker if it fired (plan-template §Warrant). A security or
privacy finding is never covered by this paragraph, and neither is how our
code handles untrusted input at run time. "Passes silently" says how such a
defect would be noticed, not how bad it is.

**The closed-phase question** rides every on-demand review: the request in
`claude-code-review.yml` asks whether the diff weakens or contradicts any
claim a phase or milestone close made (its close texts, its evidence record),
and a yes is a finding. It covers what `evidence.mjs touched` cannot see: a
claim made in prose, a pin cited only as a suite (plan-template §Evidence).

**The local cap is soft, for a MAJOR only** (operator, 2026-10-09): two
loops by default; a further round needs a named reason — a MAJOR, including
one a fix introduced — and the operator's go-ahead.

**On the PR, the tier decides** (operator, 2026-11-26). On T1 and T2, a
`delta` follows a fix push while the last review found a code defect or a
test gap (one a fix introduced counts), and the `/review` request comment
names that finding as its reason. On T3, at most one `delta`, earned only by
a factual defect (a wrong cite, run id or pin). A wording or polish finding
never earns a `delta`. A third or later `delta` on one PR
also needs the operator's go-ahead. Once no `delta` is earned, the local
pre-check replaces review. An "incomplete" run writes no `reviewed=` marker,
so the next `delta` starts again from the last certified one (the same range);
on a PR with no certified review at all, `delta` reviews the whole PR and its
status comment says so (S1, #573). Either way, first read the incomplete run's commands: a compound
`git show … && git diff …` or a path-limited diff is a false incomplete, and
its findings stand.

**A red review without a readable list.** When the Report step could not read
the findings list, the run is red, writes no `reviewed=` marker and shows the
session's final message, if there is one. It does not count as the PR's
review. Answer the findings its final message states, by number, in one reply,
then ask for `/review` once more at the same range; that repeat is not an
earned `delta`. A second red of this kind is a stop: ask the coordinating
session. `close-round` needs `--legacy` for such a run, for a withheld one,
and for a run none of whose findings got a thread, because no thread holds
their answers.

## A lane's order

Every change runs these steps in this order (step 2 except for the pushes
listed below), and each fix a review asks for runs them again from step 1:

1. **The commit.** Each new or changed pin's splice runs once, uncited, before
   it (red, with a parsed row), and the round's report names that run. A commit
   that changes a splice's own lines re-cuts that splice in that commit, its
   uncited run before it.
2. **The local round and its fixes** (the round's steps are above; a builder
   starts the skill itself, or runs its steps by hand, whole and in order, on
   its coordinator's go). Text a review triage already names goes in that
   round's fix commit, whose message names both the code and the text; later
   text goes in one docs commit before step 6's freeze. That commit takes the
   local round unless it is kind (a); it, or that round's fix commit when the
   round makes one, is the head the cited batch and the range scan run at.
3. **The gate and `touched`.** The gate runs on the tree that will be pushed (a
   local round's gate counts when the commit holds the tree it gated; the full
   gate, `scripts/gate.sh`, runs before a PR's first push and before claiming
   ready, a docs-only PR included); `evidence.mjs touched` runs in CI's form, at the head that will be pushed.
   A docs round that touches `CLAUDE.md`, `docs/architecture/invariants.md` or
   `docs/versioning.md` also runs `cargo nextest run -p proxenos-audit`, whose
   docs-currency tests read those files.
4. **The push.** A push never waits for a proof batch.
5. **The PR's reviews and deltas** (the tier rules above). While a review is
   open, the PR body names no proof table for the newest fixes.
6. **The proof batch, once.** The uncited pre-run and the materials for the
   predictions may start at the last push, once the last local round before
   that push closed with no code finding, alongside CI. Once the last review
   returns no code finding and its text findings are in step 2's docs commit,
   the predictions are frozen at the PR's final head (that commit, or the
   reviewed head when the review found no text) with CI green there, and ONE
   cited proof batch runs at it, with the PR's one `scripts/checks.sh range`
   scan. At the end, every earlier cited splice is re-checked, uncited, for
   its offsets only; a difference joins the batch.
7. **The body's proof table**, then the merge clear and the merge.

**Pushes that skip the local round.** A push skips the round only when every
commit in it is one of these:

- (a) a docs change that the arbiter (the session that rules on a lane's
  questions for the operator) dictated word for word and has read against its
  ruling;
- (b) a record rebuilt by machine;
- (c) record texts or proof files (predictions, tables, splice patches) that
  the arbiter accepted by hash;
- (d) a merge of `main` that git completed with no conflict and no hand edit,
  which the arbiter has checked (`git show --remerge-diff --format=` on the
  merge prints nothing).

Every other push runs the round first. Skipping the round skips nothing else
a push needs.

## The thread lifecycle

Every finding gets an answer, on the PR, after the fix is pushed — written
against the pushed diff, because a reader looks at the PR, not at commit
bodies (#565: 15 findings fixed, 0 threads resolved).

1. `tools/review/threads.sh list <pr>` — the bot's threads: thread id,
   comment id, finding marker (`<run>/<n>`, or `-` before markers existed),
   `path:line` (`~` = outdated: the anchor moved; the thread keeps its id),
   open/resolved, replies.
2. One reply per finding, which also resolves the thread:
   - `threads.sh reply <pr> <id> --fixed <sha> "<what changed + the proof>"`
   - `threads.sh reply <pr> <id> --not-changed "<why>"`
   - `threads.sh reply <pr> <id> --pending "<the question>"` — the one
     outcome that stays open, awaiting the operator's ruling.
3. Findings listed only in the status comment (no thread): ONE PR comment
   indexing finding → outcome.
4. `threads.sh close-round <pr> <run-id> [<that comment's id>]` minimizes the
   run's status comment and the index comment as RESOLVED — collapsed, still
   expandable; the API still returns the whole body (checked on #569's
   minimized status comments), so the `reviewed=<sha>` marker the next
   `delta` reads survives. It refuses while a marked finding is unanswered
   or awaits a ruling, and checks that every summary id is your own comment
   on this PR before it minimizes anything. `threads.sh unminimize <comment-id>`
   reverses it.

**What counts as an answer** (operator ruling, 2026-10-09): a finding's
latest reply that opens with one of the three texts `reply` writes AND is by
someone with write access (admin, maintain or write, read per author; an
unreadable permission does not count). A question, a stranger's "done" or a
thread resolved by hand without a reply answers nothing; an "awaiting ruling"
reply holds the round open until a later Fixed / Not changed settles it.
`threads.sh list` shows each finding's answer.

Replies post under the agents' account, `@tayne-bot`: only on the PR the session was
asked to work on, and never as a backfill of PRs from before this process.

**Limits.** `close-round` checks only threads that carry the finding marker,
which only the Report step's `report.py` writes (S1, #573). A run from before
it that posted inline findings needs `--legacy`, which checks nothing and only
collapses, and so does a run with a status comment (a re-run on GitHub posts
another) that gives no inline count: its findings were not read, were withheld,
none of them got a thread, more than 32 were reported, or its Report step
crashed. Of more than 32, the Report step handles the first 32; the rest are
only in the final message and are answered by number. A run that
says `0 inline finding(s)` had none, or did not complete and left no session
record, and needs no flag; a run from the gap under "Metrics" says 0 whatever
it found, so its findings are answered by number from its status comment.
Status-comment-only findings are answered in the index comment; nothing checks
them (`owed/release-readiness/t9/160`).

## The tools

| tool | what it does | tested by |
|---|---|---|
| `tools/review/report.py` (S1, #573, merged 2026-10-09) | the workflow's Report step: takes the findings from the review agent's own last message in the session's record (red when it cannot read them), posts the anchorable ones as ONE review ending each body with the finding marker, lists the rest in the status comment | `tools/review/test_report.py`, in ci.yml's `agent-hooks` lane |
| `tools/review/threads.sh` | `list`, `reply`, `close-round`, `unminimize` (above) | `panoptest run threads-table` |
| `tools/review/yield.sh <pr>...` | one Markdown row per review run: run id, when, kind, range, model, effort, state, inline/listed counts, marked threads replied/resolved; then rounds per PR | `panoptest run yield-table` |
| `.claude/skills/review-round/` | the local round; `fixer-brief.md` is the fixer's brief and `precheck-prompt.md` the pre-check's prompt | used before each push (except the kinds under "A lane's order") |
| `tools/review/probe-permissions.py` | the review job's tool posture against the pinned CLI, judging every call that matches a probe (a deny fails on any call not refused, an allow on any call that leaks); prints a redacted record line for each failed call once its session is over (a Read error result without the planted secret adds its text, redacted, escaped and cut at 400 characters of the escaped form, a cut that may fall inside an escape; no other result's text is printed), a later call's line naming the call and the session, before the probe verdict lines, so a retry that dies (exit 2) leaves the first run's records without their verdict lines | the `review-probe` lane |
| `tools/review/test_probe_record.py` | the table over the probe's record line: redaction, one printable line, failed probes only, a Read error result's text (redacted, escaped and capped; none for a non-error result, none when it holds the planted secret, and none for Bash or any other unlisted tool; under a redaction that raises only on the error text, the not-printed line, while the same Read call with a non-error result, judged as a deny probe, still prints its normal line), a retry that dies, a re-run probe's record after the retry, a probe skipped in both runs, a null or non-string path (one that is neither a string nor null matches no probe; a Skill call is matched on its skill alone), whether the probe judged a call refused, a deny or a leak on a repeated call (an allow outside the retry leaking in it included), a file left in either session, named once (in the retry, only a file new since run 1; a file that appears just after run 1's transcript is judged is named in run 1; a file left in run 1 keeps its record when the retry dies), each line flushed; and what the workflow's own parse script does, with a fake `gh`, for `low`, every other effort, `help` and an unknown word | ci.yml's `agent-hooks` lane; `panoptest run probe-record-table` |

The shell tables run through panoptest, not in CI: run them before every push
that touches `tools/review/`.

## Metrics

`yield.sh` prints the mechanical half; classing each finding as real /
earlier-fix (about an earlier round's own fix) / polish / false stays manual,
in a yield file kept outside the repository: per round, the run, model,
effort and range; per finding, its class, `path:line`, one-line summary and
outcome (fixed in `<sha>` / ruled / deferred). Before
`report.py`, `listed` counts every finding in the summary's JSON (the run's
total); after it, only the findings that could not be anchored inline.

**A gap in the counts.** From 2026-12-16 (#948's first review) until the fix for
`owed/release-readiness/t9/159` merged, the status comments and `yield.sh` show
0 findings whatever a review found: the Report step did not see the list. What a
review did find stands, numbered, in its status comment's text. Those runs are not
rewritten, so leave them out of any count.

**Baseline, 2026-10-09** (before this process):

- Posting: of 22 runs, 8 posted inline and 14 printed every finding in the
  summary instead — the same request posted or printed from run to run.
- Coverage: 6 of 22 runs "incomplete"; 5 of the 6 because the session
  path-limited its diff and read the rest with `sed`/Read, 1 a compound
  command the certification did not credit.
- Yield (#551, #563, #565, #566; 11 rounds, 79 findings): 19 real, 35
  earlier-fix, 22 polish, 3 false. Real defects by round: 12, 5, 2.
- Deltas: 26 findings, 22 of them about an earlier round's fix.

What should move: posted = anchorable on every run (S1), no false incompletes
(S2), deltas with ≤ 3 findings and none polish (S2), every finding replied and
every round closed (this page), and findings per PR-open review once the local
round runs before every push (except the kinds under "A lane's order").

## Next

- **S1 — Report-step posting** (merged, #573): the workflow posts the
  findings itself, one review per run, each with its marker; a `delta` with
  no certified review falls back to the whole PR. It turned `close-round`'s
  reply check on: #574's own review was the first run with markers.
- **The diff channel** (future/0218; it replaced S2's first item): the
  workflow writes the pinned diff to `./.review-diffs/` for the session to
  Read, and certification credits a Read whose lines match what
  `report.py` recomputes. Before it, 5 of 6 runs on 2026-10-11/12 were
  uncertified. A local replay of #584's and #586's ranges (Opus 5.5, medium
  and high) certified 5/10, 8/10, 11/23 and 10/23 on the old channel, and
  10/10, 10/10, 23/23 and 23/23 on the new one, every file through the
  Reads.
- **S2 — quiet deltas**: every `delta` gets the severity floor and the PR's settled
  rulings ("Not changed" replies by a maintainer), so they are not raised
  again.
- **Revisit**: if a PR-open review finds ~0 after a clean local round over
  several PRs, whether the local round can replace it.
