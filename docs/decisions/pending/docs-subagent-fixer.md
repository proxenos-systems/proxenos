| Id | Date | Decision |
|---|---|---|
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
- **Question:** Until the headless fixer landed, the local round's fixer ran as a subagent under a first brief, and one such fixer wrote helper scripts and ran them against the repository's code. What may a subagent fixer do?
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
