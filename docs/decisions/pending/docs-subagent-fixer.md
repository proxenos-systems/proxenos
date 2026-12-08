| Id | Date | Decision |
|---|---|---|
| rr-sf-review1-triage-1 | 2026-12-06 | Arbiter, with the operator's pick for a cut read: the PR review's ten findings on the written round are fixed in words, in one docs commit with no local round or delta review; the fixer may use no Skill or Agent tool, pins its log and show reads, and continues a cut per-path read in line ranges. [§](#rr-sf-review1-triage-1--the-prs-review-findings-are-fixed-in-one-docs-commit) |
| rr-sf-r2-triage-1 | 2026-12-06 | Arbiter, with the operator's picks: the pre-check prompt gains the worktree slot the fixer brief has; the fixer reads the whole range, or per path when the output is cut; the round-2 fix closes the local round at its cap, with no round 3. [§](#rr-sf-r2-triage-1--the-pre-check-names-the-worktree-and-the-local-round-closes-at-its-cap) |
| rr-sf-r1-triage-1 | 2026-12-06 | Arbiter, with the operator's picks: the fixer brief gains a fourth slot, the worktree's absolute path, and the after-check confirms every edit lies under it; the round is void unless the fixer's transcript holds the range diff read whole and a REPORT block; a pre-check's probe copy may be a pipe. [§](#rr-sf-r1-triage-1--the-fixer-brief-names-the-worktree-and-the-transcript-proves-coverage) |
| rr-precheck-probes-1 | 2026-12-06 | Arbiter: the local round's pre-check may run a probe to measure a claim only on temporary copies outside the worktree, never in it, with no build, test, gate, lock or network command and nothing the lens masks, and lists every run in its answer; the builder checks its tool calls as it checks the fixer's. [§](#rr-precheck-probes-1--the-pre-check-probes-only-on-copies-outside-the-worktree) |
| rr-hf-cut-1 | 2026-12-06 | Operator: the headless fixer is cut and its PR closed unmerged; the local round's fixer runs as a fresh subagent with the fixed brief, written into the review-round skill and the review process. [§](#rr-hf-cut-1--the-headless-fixer-is-cut-and-the-fixer-runs-as-a-subagent) |
| rr-subagent-fixer-form-2 | 2026-12-06 | Arbiter, with the operator's word: the local round's fixer runs as a new subagent with a fixed brief whose limits forbid any file but its tracked edits and any run of the repository's code, and its transcript is checked against them; it holds no lock. [§](#rr-subagent-fixer-form-2--the-fixer-as-a-subagent-with-a-fixed-brief) |
| rr-headless-fixer-v8-clear-1 | 2026-12-06 | Arbiter, with the operator's greenlight: builders run the local round's fixer themselves as one fixed headless command bound by a repo hook; once that hook is in force, the fixer needs no lock window. [§](#rr-headless-fixer-v8-clear-1--builders-run-the-fixer-as-one-fixed-command-with-no-lock-window) |

### rr-headless-fixer-v8-clear-1 — builders run the fixer as one fixed command, with no lock window

- **Date:** 2026-12-06
- **Decided by:** arbiter, with the operator's greenlight of the step
- **Status:** superseded by rr-hf-cut-1
- **Question:** May a builder run the local round's fixer itself, and does that run still need a lock window with every lane held?
- **Decision:** Yes. The builder runs the fixer as one fixed headless command, bound by a PreToolUse hook in the tracked settings: every session in the repo may start claude only in that form or two local forms, and while the fixer runs its shell is held to read-only git. Once the hook is in force on the branch a builder works from, the fixer needs no lock window and holds no lane, because it builds nothing and edits only its own worktree; the gate and `touched` after it still run in the lock. Until then a hand-typed round keeps its window.
- **Why:** Every round needed the operator to type the fixer and paused every lane; measured runs showed the bound fixer covers the range and edits only inside it.
- **Supersedes:** none

### rr-subagent-fixer-form-2 — the fixer as a subagent with a fixed brief

- **Date:** 2026-12-06
- **Decided by:** arbiter, with the operator's word
- **Status:** in force
- **Question:** While the headless fixer was pending, the local round's fixer ran as a subagent under a first brief, and one such fixer wrote helper scripts and ran them against the repository's code. What may a subagent fixer do?
- **Decision:** The builder spawns a new subagent, never a fork, on the opus model, with a fixed brief whose slots are the range and the round's lens. Its limits: edit only tracked files, none in the agents' configuration directory; no git write, build, test, gate, lock, network or message; no file created or written but those edits; no interpreter or program run on the repository's code; a lens's masked read only. The builder checks the subagent's tool calls against the limits before anything else, then reads its edits hunk by hunk, then runs the fresh pre-check. The fixer holds no lane and no lock window; the builder makes no tracked edit and runs no lock line while it runs.
- **Why:** A brief that forbade only the obvious left a fixer free to write and run code; limits stated as what it may do, checked in its transcript, close that.
- **Supersedes:** none

### rr-hf-cut-1 — the headless fixer is cut, and the fixer runs as a subagent

- **Date:** 2026-12-06
- **Decided by:** operator
- **Status:** in force
- **Question:** The headless fixer's PR was a review fix away from push, with a further review to come. Keep it, or run the local round's fixer as a subagent under the fixed brief?
- **Decision:** Cut it. The PR closes unmerged, and the fixer runs as a subagent under the fixed brief (rr-subagent-fixer-form-2), written into the review-round skill and the review process. The git guard's wrapper gaps that PR found stay owed.
- **Why:** The subagent fixer had run every one of that night's local rounds within its limits, and its fixer found the one real hole in the headless fixer's boundary; the headless fixer had run no real round, its hook had brought regressions into every session's shell commands that three local rounds missed, and it was still several steps from merge.
- **Supersedes:** rr-headless-fixer-v8-clear-1

### rr-precheck-probes-1 — the pre-check probes only on copies outside the worktree

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The pre-check's prompt forbade edits only, and in the headless fixer's rounds its pre-checks ran probes (an import of the guard calling its check, shell parse checks, echo-only shell runs), disclosed each time, while the fixer's brief forbids any run of the repository's code. Does the pre-check take the fixer's rule?
- **Decision:** No, a bounded rule. The pre-check may run a probe to measure a claim, only on a temporary copy outside the worktree taken with `git show`, never in it; no build, test, gate, lock or network command; no probe of a file the round's lens masks; every run listed in its answer. The builder checks the pre-check's tool calls as it checks the fixer's.
- **Why:** Those probes measured the shell behaviour behind three findings, and a copy outside the worktree leaves the reviewed tree untouched, as the arbiter's own probes do.
- **Supersedes:** none

### rr-sf-r1-triage-1 — the fixer brief names the worktree, and the transcript proves coverage

- **Date:** 2026-12-06
- **Decided by:** arbiter, with the operator's picks for the brief and the void rule
- **Status:** in force
- **Question:** The first round under the written text found two gaps. The fixed brief named no worktree, so a subagent starting in the session's directory could edit another worktree unseen; and the skill's void rule wanted a file list the brief's report does not carry. Change the brief, or the skill around it?
- **Decision:** The brief gains a fourth slot, the worktree's absolute path, used wherever it says "this worktree" and in its limits; the after-check confirms that every edit or write in the transcript lies under it. The file-list void rule goes: the round is void unless the transcript holds the brief's range diff read whole and a REPORT block. Under rr-precheck-probes-1 a pipe from `git show` is a copy, so a pre-check that may write no file can still probe, from outside the worktree.
- **Why:** A brief with no path is safe only when the session starts in the round's worktree, which a lane switch breaks; and a void rule the fixed report cannot meet would void every round.
- **Supersedes:** none

### rr-sf-r2-triage-1 — the pre-check names the worktree, and the local round closes at its cap

- **Date:** 2026-12-06
- **Decided by:** arbiter, with the operator's picks for the pre-check's slot, the read and the cap
- **Status:** in force
- **Question:** The second round found the pre-check prompt with no worktree slot, the gap the first round closed for the fixer, and a read rule a fixer could miss: the brief never said the read must be whole, and a range over the tool's output cap could not be read whole in one call. The round was at its cap. Fix and run a third round?
- **Decision:** The pre-check prompt gains the worktree slot, used as the prefix of its diff command and in its probe rule, and the builder checks that its commands ran there. The brief tells the fixer to read the whole range, unpiped and with no path limit, and per path when the output is cut, until every file is read; step 2 accepts either read. A pre-check's probe copy is a pipe only. No third round: the fix commit goes to the push path, and the PR's review covers it.
- **Why:** The same lane switch that misled the fixer misleads the pre-check, and its clean answer clears a push; and a void rule needs a read the fixer is told to make.
- **Supersedes:** none

### rr-sf-review1-triage-1 — the PR's review findings are fixed in one docs commit

- **Date:** 2026-12-06
- **Decided by:** arbiter, with the operator's pick for a cut per-path read
- **Status:** in force
- **Question:** The PR's review found ten gaps in the written round: among them, a fixer free to run the code-review skill or spawn its own subagents, no word on where the builder reads a transcript, a path list that `--stat` shortens, no read for a single file over the tool's output cap, and two pending entries amended to carry later rulings. Fix how, and with what review?
- **Decision:** All ten are fixed as words. The brief forbids the Skill and Agent tools, pins its log and show reads as its diff read, and lets a per-path read still cut continue in line ranges until the file is covered; the step-2 check reads the transcript's tool calls, takes its file list from `--name-only`, checks that coverage and compares the report's diff hash. The two in-place amendments are reverted, so each entry records only its own decision. Every finding changes words only, so the fix is one docs commit at the declared final head, with no local round and no delta review.
- **Why:** No finding has a code defect or test gap behind it, and the later entries already carry the changes the amendments had copied back.
- **Supersedes:** none
