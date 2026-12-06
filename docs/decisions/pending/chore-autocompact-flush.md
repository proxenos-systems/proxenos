| Id | Date | Decision |
|---|---|---|
| rr-autocompact-wake-1 | 2026-12-05 | Arbiter: after an automatic pair's queued compaction goes ahead, the module submits one prompt telling the session to handle what its flush recorded as arrived and not handled; a typed /flushcompact submits none. [§](#rr-autocompact-wake-1--one-wake-prompt-after-an-automatic-pairs-compaction) |
| rr-autocompact-round2-triage-1 | 2026-12-05 | Arbiter: local round 2's findings: a waited-out send is skipped once another compaction goes ahead, the no-growth rule holds inside one main-loop turn, three reset rows added, and four small fixes. [§](#rr-autocompact-round2-triage-1--local-round-2s-findings-on-the-opt-in-auto-compaction-chain) |
| rr-autocompact-major2-reading-1 | 2026-12-05 | Arbiter: the no-growth rule compares an auto attempt only with the module's previous auto skip in the cycle, never with a refused queued compaction or a subagent's reading. [§](#rr-autocompact-major2-reading-1--the-no-growth-rule-compares-with-the-previous-auto-skip-only) |
| rr-autocompact-round1-triage-1 | 2026-12-05 | Arbiter: local round 1's findings on the opt-in chain: a main-loop precompute is skipped when opted in, an auto attempt that did not grow goes ahead, the opt-in is read once and gates every new line, and four smaller fixes. [§](#rr-autocompact-round1-triage-1--local-round-1s-findings-on-the-opt-in-auto-compaction-chain) |
| rr-autocompact-suites-1 | 2026-12-05 | Arbiter: the flush guard's two test files get one expect-pass panoptest suite each, registered with the code; a splice reads VIOLATED only with the runner's own failure line naming the targeted test. [§](#rr-autocompact-suites-1--the-flush-guards-two-test-files-get-one-expect-pass-suite-each) |
| rr-autocompact-step2-1 | 2026-12-05 | Arbiter: the opt-in flush before an auto-compaction is built in the /flushcompact module; while a flush is pending every attempt is skipped, at most two flushes per compaction, and it goes ahead at 85% of the context window. [§](#rr-autocompact-step2-1--the-opt-in-flush-before-an-auto-compaction-is-built-in-the-flushcompact-module) |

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
