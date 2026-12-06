| Id | Date | Decision |
|---|---|---|
| rr-autocompact-suites-1 | 2026-12-05 | Arbiter: the flush guard's two test files get one expect-pass panoptest suite each, registered with the code; a splice reads VIOLATED only with the runner's own failure line naming the targeted test. [§](#rr-autocompact-suites-1--the-flush-guards-two-test-files-get-one-expect-pass-suite-each) |
| rr-autocompact-step2-1 | 2026-12-05 | Arbiter: the opt-in flush before an auto-compaction is built in the /flushcompact module; while a flush is pending every attempt is skipped, at most two flushes per compaction, and it goes ahead at 85% of the context window. [§](#rr-autocompact-step2-1--the-opt-in-flush-before-an-auto-compaction-is-built-in-the-flushcompact-module) |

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
