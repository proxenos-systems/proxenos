| Id | Date | Decision |
|---|---|---|
| rr-autocompact-review2-picks-1 | 2026-12-05 | Operator: on the PR's second review, one missing pin gets a row, and six findings are not changed in code, each for a stated reason; their written lines come in the docs commit. [§](#rr-autocompact-review2-picks-1--the-second-reviews-picks-one-row-and-six-findings-not-changed-in-code) |
| rr-autocompact-review1-picks-1 | 2026-12-05 | Operator: on the PR's first review, the automatic pairs' state becomes one map in this PR, a shared queueing function is owed, and the whole-window ceiling and the size recovery each get one written line, no code. [§](#rr-autocompact-review1-picks-1--the-first-reviews-picks-one-state-map-an-owed-queueing-function-and-two-written-lines) |
| rr-autocompact-review1-triage-1 | 2026-12-05 | Arbiter: on the PR's first review, any compaction that goes ahead on the main loop, except a background precompute, ends the cycle; the waited-turns count restarts at the pair's own flush turn; the shadowed name goes, and the two core calls share one forward value. [§](#rr-autocompact-review1-triage-1--the-first-reviews-code-findings-the-general-reset-the-count-restart-and-two-cleanups) |
| rr-autocompact-fix1-reading-1 | 2026-12-05 | Partly superseded by rr-autocompact-review1-triage-1. Arbiter: the cycle resets after a typed /compact, an accepted queued compaction and an automatic attempt the module lets go ahead, each only when it went ahead; a precompute and any other trigger never touch the state. |
| rr-autocompact-wake-1 | 2026-12-05 | Arbiter: after an automatic pair's queued compaction goes ahead, the module submits one prompt telling the session to handle what its flush recorded as arrived and not handled; a typed /flushcompact submits none. [§](#rr-autocompact-wake-1--one-wake-prompt-after-an-automatic-pairs-compaction) |
| rr-autocompact-round2-triage-1 | 2026-12-05 | Arbiter: local round 2's findings: a waited-out send is skipped once another compaction goes ahead, the no-growth rule holds inside one main-loop turn, three reset rows added, and four small fixes. [§](#rr-autocompact-round2-triage-1--local-round-2s-findings-on-the-opt-in-auto-compaction-chain) |
| rr-autocompact-major2-reading-1 | 2026-12-05 | Arbiter: the no-growth rule compares an auto attempt only with the module's previous auto skip in the cycle, never with a refused queued compaction or a subagent's reading. [§](#rr-autocompact-major2-reading-1--the-no-growth-rule-compares-with-the-previous-auto-skip-only) |
| rr-autocompact-round1-triage-1 | 2026-12-05 | Arbiter: local round 1's findings on the opt-in chain: a main-loop precompute is skipped when opted in, an auto attempt that did not grow goes ahead, the opt-in is read once and gates every new line, and four smaller fixes. [§](#rr-autocompact-round1-triage-1--local-round-1s-findings-on-the-opt-in-auto-compaction-chain) |
| rr-autocompact-suites-1 | 2026-12-05 | Arbiter: the flush guard's two test files get one expect-pass panoptest suite each, registered with the code; a splice reads VIOLATED only with the runner's own failure line naming the targeted test. [§](#rr-autocompact-suites-1--the-flush-guards-two-test-files-get-one-expect-pass-suite-each) |
| rr-autocompact-step2-1 | 2026-12-05 | Arbiter: the opt-in flush before an auto-compaction is built in the /flushcompact module; while a flush is pending every attempt is skipped, at most two flushes per compaction, and it goes ahead at 85% of the context window. [§](#rr-autocompact-step2-1--the-opt-in-flush-before-an-auto-compaction-is-built-in-the-flushcompact-module) |

### rr-autocompact-review2-picks-1 — the second review's picks: one row, and six findings not changed in code

- **Date:** 2026-12-05
- **Decided by:** operator
- **Status:** in force
- **Question:** The PR's delta review found eight things. Which change the code or the tests, and which do not?
- **Decision:** The missing pin gets a row: a typed /flushcompact's flush turn that starts while an automatic pair is pending counts as another turn for that pair. Six findings are not changed in code.
  - Three or more turns before the pair's flush turn cost at most one flush turn; this gets a written line.
  - A core result with neither skip nor messages cannot be pinned: the engine's test kit refuses such a result.
  - "At most one pending" holds by construction.
  - The lookup's re-check narrows the type.
  - The early return and the opt-in guard are the literal gate (rr-autocompact-round1-triage-1).

  The written lines come in the docs commit at the final head.
- **Why:** The row pins a branch no row could tell from a wrong one; each finding not changed either costs at most one flush turn, holds already, or is kept by an earlier ruling.
- **Supersedes:** none

### rr-autocompact-review1-picks-1 — the first review's picks: one state map, an owed queueing function and two written lines

- **Date:** 2026-12-05
- **Decided by:** operator
- **Status:** in force
- **Question:** The PR's first review proposed two refactors, one map for the automatic pairs' state and one shared queueing function for the typed and automatic paths, and named two cases the chain does not cover: the ceiling when the auto-compact window sits at or above 85% of the context, and a size recovery from below the threshold. Which refactors are taken now, and do the two cases get code?
- **Decision:** The automatic pairs' state becomes one map in this PR, so each transition is a single write. The shared queueing function is owed (`owed/release-readiness/t9/114`); the typed path is not touched. The ceiling at a whole-window setting and the size recovery from below the threshold get one written line each, no code. Every existing test row stays green except the other-trigger row, which rr-autocompact-review1-triage-1 flips; each changed pin is re-proved on the new lines.
- **Why:** Each miss in this state so far was a transition that updated one record and not another, and nothing depends on this code yet; the typed path is in daily use and the shared function can land on its own.
- **Supersedes:** none

### rr-autocompact-review1-triage-1 — the first review's code findings: the general reset, the count restart and two cleanups

- **Date:** 2026-12-05
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The PR's first review also found that a compaction with a trigger other than `auto` or `manual` left the pending pair able to compact a second time, that the waited-turns count did not restart on the pair's own flush turn, a shadowed name, and a duplicated core call. What is fixed, and how?
- **Decision:** Any compaction that goes ahead on the main loop, except a background precompute, ends the cycle; this replaces the earlier rule that other triggers never touch the state, the other-trigger test row is flipped to expect the reset, and a row keeps the pair pending when core declines such a compaction. The waited-turns count restarts when the pair's own flush turn starts, with a row. The shadowed name goes; the two core calls share one forward value, and the early return stays as the literal gate; no change in behaviour.
- **Why:** The event's trigger is not a closed set (the /compact path passes its caller's trigger through), so ending the cycle on any compaction that went ahead fails safe: a trigger that did not replace the conversation costs one flush turn, never a second compaction. Fewer than MAX_TURNS_WAITING turns queued before the pair's flush turn must not mark a running pair stale.
- **Supersedes:** rr-autocompact-fix1-reading-1 (in part: other triggers now end the cycle)

### rr-autocompact-wake-1 — one wake prompt after an automatic pair's compaction

- **Date:** 2026-12-05
- **Decided by:** arbiter
- **Status:** in force
- **Question:** In the interactive check, a message from another session that reached the automatic flush turn was recorded in the state block as arrived and not handled, and after the compaction nothing woke the session to act on it. What closes that gap?
- **Decision:** For a pair the automatic chain queued, once its queued compaction is accepted and goes ahead, the module submits one prompt. The prompt says it comes from the module, not the operator, asks the session to re-read its newest pre-compact block and handle what it records as arrived and not handled, as its kickoff says, and to answer in one line and stop if there is nothing. A typed /flushcompact keeps its hold: no prompt. Test rows: an accepted automatic pair submits exactly one; a refused automatic pair, a typed /flushcompact, a compaction core declined and the variable unset submit none. The interactive check runs again on the new head.
- **Why:** Unattended, a message recorded but not acted on can wait indefinitely; with a typed /flushcompact the operator is present to say what comes next.
- **Supersedes:** none

### rr-autocompact-round2-triage-1 — local round 2's findings on the opt-in auto-compaction chain

- **Date:** 2026-12-05
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Local round 2 found that round 1's waited-out fix let a late queued compaction run after another compaction (a second compaction in one cycle, or one in a new session), and that the no-growth rule also fires after an interrupted or errored request. What is fixed, and how?
- **Decision:** A waited-out send is kept aside: the guard still judges its queued compaction until another compaction goes ahead, after which that compaction is skipped. The no-growth comparison holds only inside one main-loop turn: each main-loop turn start forgets the last skipped reading. The header names "the size recovery runs in the failed request's turn" as cited and unmeasured, and "an errored request is retried below the compaction check or ends the turn" as assumed, with a residual line for the in-turn case. Three test rows are added for the reset branches; the opt-in read is safe against a thrown error; three declines are accepted, one with a residual line in the header.
- **Why:** A fix must not reopen the double compaction the chain was built to prevent; an interrupt ends the turn, while the size recovery runs inside it.
- **Supersedes:** none

### rr-autocompact-major2-reading-1 — the no-growth rule compares with the previous auto skip only

- **Date:** 2026-12-05
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The lab logs hold equal usage readings, each a refused queued compaction followed by the next turn's auto attempt, and two subagent attempts. Does the rule "an auto attempt whose usage did not grow goes ahead" compare with those?
- **Decision:** It compares an auto attempt only with the module's previous auto skip in the cycle (a queue or a wait), never with a refused queued compaction or a subagent's reading; the attempt goes ahead when its reading is not greater. The header states the lab's numbers (no two consecutive main-loop auto attempts read equal usage; the smallest growth between them about 200 tokens) and names the failed-request side as assumed. One test row for each: an equal reading after an auto skip goes ahead; an equal reading after a refused queued compaction does not trigger it.
- **Why:** In every lab run, consecutive main-loop auto attempts read growing usage; only those other pairs read equal.
- **Supersedes:** none

### rr-autocompact-round1-triage-1 — local round 1's findings on the opt-in auto-compaction chain

- **Date:** 2026-12-05
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Local round 1 found two major defects (an interactive background precompute counted as a compaction; the prompt-too-long recovery skipped like a proactive attempt, with no override for a plugin skip) and four minor ones. What is fixed, and how?
- **Decision:** A compaction resets the cycle only when one went ahead; in an opted-in session a main-loop precompute is skipped without touching any state, and with the variable unset it passes untouched; the pause this adds at the compaction is accepted, and the interactive check gains precompute steps. An auto attempt whose usage did not grow since the previous skip in the cycle goes ahead; the header names the failed-request side as assumed and states the residual (the two-flush cap ends it; reach is one step adding over 15% of the context); an absolute headroom is declined for want of a measurement, and the header says the opt-in is for 1M-context models. The four minors are fixed with a row each; three declines are accepted. The opt-in is read once and cached, every new line is gated on it, and with it unset no new code runs.
- **Why:** The module cannot tell either interactive event apart from what it decides, so the fail-open direction is chosen for both.
- **Supersedes:** none

### rr-autocompact-suites-1 — the flush guard's two test files get one expect-pass suite each

- **Date:** 2026-12-05
- **Decided by:** arbiter
- **Status:** in force
- **Question:** No panoptest suite ran either test file of the /flushcompact guard (the bun file CI runs, and the engine-kit file `claude plugin test` runs locally), so no splice could be proved. Register plain suites, or filtered discriminate twins with a selection-checking wrapper?
- **Decision:** One expect-pass suite per file, generic parser, registered in the same commit as the code they test; filtered twins are declined. A splice reads VIOLATED, and its row is the runner's own failure line naming the test the splice targets, with the failed count; a VIOLATED without that line is an instrument fault. The control is the suite MET at the unspliced head. The engine-kit suite's entry states that it needs the `claude` binary, the version it was measured on, and that it makes no model or network call.
- **Why:** Each suite runs its whole file, so a run cannot select nothing; a wrapper would add a script and its own table for no gain in this lane.
- **Supersedes:** none

### rr-autocompact-step2-1 — the opt-in flush before an auto-compaction is built in the /flushcompact module

- **Date:** 2026-12-05
- **Decided by:** arbiter
- **Status:** in force
- **Question:** After the scratch-project measurements (a blocked auto-compaction is retried before every later request, in-turn too; a module can skip it and queue a flush and a compaction), which design is built, and how is a session kept from being held uncompacted?
- **Decision:** The /flushcompact module's branch, opt-in by an environment variable; the design with a PreCompact block and a Stop hook is dropped. While a flush is pending every attempt is skipped; at most two flushes are queued per compaction; the attempt goes ahead once the context reaches a named 85% of the window, and unreadable usage or any error lets it go ahead. The queued compaction is skipped when the conversation already compacted since it was queued, never a /flushcompact the user typed. Every way the pending state ends has a test, the variable-unset path is shown unchanged by a lab run on the built module and a test, and one interactive check in a scratch tab comes before the merge clear. No settings, CI workflow or compact-handoff change.
- **Why:** A cap counted per attempt is used up within a turn before the queued flush can run; the module path reuses the guard already measured and tested. The bound keeps a turn that never ends no worse than today's whole-window pin.
- **Supersedes:** none
