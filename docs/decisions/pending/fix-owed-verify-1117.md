| Id | Date | Decision |
|---|---|---|
| rr-owed-verify-plan-1 | 2026-11-17 | Arbiter, provisional pending the PR's review round: the owed triage's verify lane proceeds on its plan; t13/15 stays Owed with its titled gap recorded as fixed; t13/50 closes Fixed naming its two accepted fail-closed shapes; t13/12 closes without a new live repro; t7/11 stays Owed with its evidence; the proofs land as an in-tree record. [§](#rr-owed-verify-plan-1--the-verify-lanes-plan-and-five-fates) |
| rr-owed-verify-closes-1 | 2026-11-17 | Arbiter, provisional pending the PR's review round: t13/11, t13/22, t13/60 and t13/99 close Fixed on their proofs, after #865's round-1 review found t11/07 set Fixed with no ruling naming its fate; rr-owed-verify-plan-1 named none of these four fates either. [§](#rr-owed-verify-closes-1--four-closes-on-their-proofs) |
| rr-owed-verify-fates-1 | 2026-11-17 | Operator: t11/07, t13/12, t13/03 and t13/50, whose records left their fates to the operator's close triage, close Fixed on their proofs; t11/07's claim is narrowed to the paths outside the two agent-config folders (Claude's and Codex's), and t13/12 carries its stated deviations. [§](#rr-owed-verify-fates-1--four-fates-the-operator-set) |
| rr-owed-verify-gate-rows-1 | 2026-11-17 | Operator: the local DMG build's package-manager check is a table of the script's exact known lines (any other line that reaches a package manager fails the check until the table changes with it), and the script carries a comment pointing to that check; the narrower pattern rows were not chosen. [§](#rr-owed-verify-gate-rows-1--the-local-dmg-builds-known-lines-table) |
| rr-owed-verify-seal-rows-1 | 2026-11-18 | Operator: t13/11's three short clause rows close as follows. Instantiate's refusal is proved by a seal table that names every failing row, and the seal before the snapshot by a test that fails the snapshot read (proved for that case only). The seal check sharing the insert's hold is accepted as checked by reading, for #865, and its by-construction fix is owed t9/71, Gate RELEASE. [§](#rr-owed-verify-seal-rows-1--t1311s-three-short-clause-rows) |

### rr-owed-verify-plan-1 — the verify lane's plan and five fates

- **Date:** 2026-11-17
- **Decided by:** arbiter
- **Status:** in force (provisional pending the PR's review round)
- **Question:** The owed triage flagged nine release-readiness items as looking fixed. The verify lane proposed closing each only with its pins proved to discriminate at main, and asked five things. Should t13/15, whose titled gap is fixed but whose snapshot exit is not, close or get a new number? What is t13/50's fate, given that its item calls itself the class record? Does t13/12 close on #779's recorded repro, or does it need a new live one? What happens to t7/11, whose only pin runs on Windows? And where do the proof files live?
- **Decision:** Proceed on the plan. t13/15 stays Owed, with no new number: a dated note records the titled gap as fixed and proved, and its Bounds narrow to the snapshot exit. t13/50 closes Fixed. Its Fixed line names, as not fixed, the two accepted fail-closed shapes (a path right after a newline; a generic local home refusing unrelated strings), each with the ruling it rests on, and that line supersedes the item's class-record note. t13/12 closes on #779's recorded repro plus this lane's proofs, with no new live repro. t7/11 stays Owed with the lane's evidence in it and joins the next mjolnir batch. The proofs go in-tree as a record (T13s) and are collected at a CI-accepted head, as T9c's were. Each Fixed line carries its run ids and counts.
- **Why:** A FIXED? flag is a claim, so an item closes only on its own proof. A residual stays carried, never closed in passing. A pin that cannot run on the hosts the lane may use is not proved by it.
- **Supersedes:** none

### rr-owed-verify-closes-1 — four closes on their proofs

- **Date:** 2026-11-17
- **Decided by:** arbiter
- **Status:** in force (provisional pending the PR's review round)
- **Question:** #865's round-1 review found that t11/07 was set Fixed with no ruling naming its fate. rr-owed-verify-plan-1 decided to proceed on the lane's plan, but among the closes it named only t13/50's and t13/12's. Which of the other closes rest on a ruling, and which need the operator?
- **Decision:** t13/11, t13/22, t13/60 and t13/99 close Fixed on their proofs. Their records leave no fate to the operator. t13/11's close also carries the round's three new splices (11-C, 11-D and 11-E), and t13/99's its two `ci-gate-table` rows, each proved by a splice. t11/07, t13/12, t13/03 and t13/50, whose records say their fate is the operator's close triage, go to the operator; if no answer came before the fix commit, they would go back to Owed with their proofs kept as evidence.
- **Why:** A Fixed status rests on a decision someone named. Where an item's own record reserved its fate for the operator, the arbiter does not set it.
- **Supersedes:** none

### rr-owed-verify-fates-1 — four fates the operator set

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** t11/07 (rr-t11-07-2), t13/12 (T13d's block), t13/03 and t13/50 each leave their fate to the operator's close triage. Each is proved at main (record T13s). Do they close Fixed, as the arbiter recommended?
- **Decision:** Yes, all four close Fixed on their proofs (the operator, first-hand, paraphrased). t11/07's claim is narrowed to every path outside the two agent-config folders (Claude's and Codex's), after the odin tree check read MISMATCH there. t13/12 carries its deviations: D2 retires the caches at the wake, not at first use (rr-t13-12-12), which the operator saw and did not veto; and the awake network-move repro was not reproduced. t13/50 names its two accepted fail-closed shapes as not fixed.
- **Why:** These are the operator's fates by the items' own records. Each item is closed with its proof and its stated limits.
- **Supersedes:** none

### rr-owed-verify-gate-rows-1 — the local DMG build's known-lines table

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** #865's first delta review found that t13/99's `ci-gate-table` rows over the local DMG build could be got round, and the arbiter found the class still open under pattern rows: a bun reached by a path, in quotes or through a variable, and package-changing commands such as `bun update` after the gate. Should the check be a table of the script's exact known lines, which turns red on any new way of reaching a package manager, at the cost of friction on harmless edits to those lines? Or should it keep pattern rows, with t13/99's close text narrowed to what they see? And should the script point to the check?
- **Decision:** The known-lines table, with a comment in the script pointing to the check (the operator, taking the arbiter's recommendation, paraphrased). The narrower pattern rows were not chosen.
- **Why:** A check that holds the script to its reviewed lines cannot be got round by a new spelling, and the comment tells whoever edits those lines to change the table with them.
- **Supersedes:** none

### rr-owed-verify-seal-rows-1 — t13/11's three short clause rows

- **Date:** 2026-11-18
- **Decided by:** operator
- **Status:** in force
- **Question:** After #865's seal-hold proof (11-G, 11-H and 11-I), three clauses of t13/11's close text were still stated, not proved: `instantiate_session_capabilities` refuses a sealed session (the seal table stopped at its first failing row, so 11-C never reached the Instantiate row); the close seals before its snapshot (both run under one write guard); and each mint's seal check reads the same hold as its insert. How should each close?
- **Decision:** As recommended (the operator, paraphrased). First, the seal table names every failing row, and 11-C is re-run against it. Second, a new test fails the close's snapshot read from the test side and then mints, with a new splice (11-J) that moves the seal after the read. It is proved for the failed-read case only, since inside the write guard the order shows nowhere else. Third, the same-hold half is accepted as checked by reading, for #865. Its by-construction fix, in which the insert requires the check's hold so the compiler enforces it, is filed as owed t9/71, which gates the release: its Blocking line reads Gate RELEASE (the operator, in a later answer, paraphrased).
- **Why:** The first two can be proved with test-only changes and no production code. The third cannot be pinned by a test without a production seam, and the guard that fixes it belongs in a change of its own.
- **Supersedes:** none
