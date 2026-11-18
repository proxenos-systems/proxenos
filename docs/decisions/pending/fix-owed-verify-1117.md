| Id | Date | Decision |
|---|---|---|
| rr-owed-verify-plan-1 | 2026-11-17 | Arbiter, provisional pending the PR's review round: the owed triage's verify lane proceeds on its plan; t13/15 stays Owed with its titled gap recorded as fixed; t13/50 closes Fixed naming its two accepted fail-closed shapes; t13/12 closes without a new live repro; t7/11 stays Owed with its evidence; the proofs land as an in-tree record. [§](#rr-owed-verify-plan-1--the-verify-lanes-plan-and-five-fates) |

### rr-owed-verify-plan-1 — the verify lane's plan and five fates

- **Date:** 2026-11-17
- **Decided by:** arbiter
- **Status:** in force (provisional pending the PR's review round)
- **Question:** The owed triage flagged nine release-readiness items as looking fixed. The verify lane proposed closing each only with its pins proved to discriminate at main, and asked five things. Should t13/15, whose titled gap is fixed but whose snapshot exit is not, close or get a new number? What is t13/50's fate, given that its item calls itself the class record? Does t13/12 close on #779's recorded repro, or does it need a new live one? What happens to t7/11, whose only pin runs on Windows? And where do the proof files live?
- **Decision:** Proceed on the plan. t13/15 stays Owed, with no new number: a dated note records the titled gap as fixed and proved, and its Bounds narrow to the snapshot exit. t13/50 closes Fixed. Its Fixed line names, as not fixed, the two accepted fail-closed shapes (a path right after a newline; a generic local home refusing unrelated strings), each with the ruling it rests on, and that line supersedes the item's class-record note. t13/12 closes on #779's recorded repro plus this lane's proofs, with no new live repro. t7/11 stays Owed with the lane's evidence in it and joins the next mjolnir batch. The proofs go in-tree as a record (T13s) and are collected at a CI-accepted head, as T9c's were. Each Fixed line carries its run ids and counts.
- **Why:** A FIXED? flag is a claim, so an item closes only on its own proof. A residual stays carried, never closed in passing. A pin that cannot run on the hosts the lane may use is not proved by it.
- **Supersedes:** none
