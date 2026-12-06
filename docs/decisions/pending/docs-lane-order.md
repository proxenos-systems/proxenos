| Id | Date | Decision |
|---|---|---|
| rr-docs-review1-triage-1 | 2026-12-06 | Spent. Arbiter, with the operator's word on the declines: #899's first review; seven text findings fixed in one docs commit whose text the arbiter dictated; three declined (a clean merge of main keeps its skip as decided earlier; the pre-run's timing does not conflict with the template's rule for evidence records; CLAUDE.md stays out of this PR by decision and points to the review page). No delta review: no code finding. |
| rr-docs-round3-triage-1 | 2026-12-06 | Spent. Arbiter: the docs PR's third local round: the pre-check's two findings are fixed, the review skill's batch line takes step 6's final head, and each of the round's rulings gets its row. |
| rr-docs-step6-sentence-1 | 2026-12-06 | Spent. Arbiter: dictated, word for word, step 6's sentence: the predictions freeze and the cited batch runs at the PR's final head, the late docs commit or the reviewed head when the last review found no text, with CI green there. |
| rr-docs-fixer3-read-1 | 2026-12-06 | Spent. Arbiter: the docs PR's third local round: three of the fixer's edits are kept, its move of the late docs commit is declined, and step 6 freezes the predictions at the PR's final head. |
| rr-docs-round2-triage-1 | 2026-12-06 | Spent. Arbiter: the docs PR's second local round: the fixer's one real edit is kept, the pre-check's finding is fixed, and three steps of the lane's order are worded to say when each happens. |
| rr-docs-round1-triage-1 | 2026-12-06 | Spent. Arbiter: the docs PR's first local round: every pre-check finding is fixed, and the fixer's edits are kept except one that changed only wording. |
| rr-docs-scope-89-1 | 2026-12-06 | Spent. Operator: the docs PR's lane order also carries two step changes from rr-streamlining-picks-1, past the plan's greenlit scope. |
| rr-rule61-sentence-2 | 2026-12-06 | Spent. Arbiter: dictated, word for word, the corrected sentence (the merge check's command takes --format=). |
| rr-rule61-sentence-1 | 2026-12-06 | Superseded by rr-rule61-sentence-2. Arbiter: dictated, word for word, the written sentence in the review process page on which pushes skip the local round. |
| rr-arb353-picked-1 | 2026-12-06 | Operator: a merge of main that git completed with no conflict and no hand edit, once the arbiter has checked it, is a fourth kind of push that needs no local round; the tooling-plan step lands as part of the plan template's Evidence line. [§](#rr-arb353-picked-1--a-clean-merge-of-main-needs-no-local-round-the-tooling-step-joins-the-evidence-line) |
| rr-streamlining-picks-1 | 2026-12-05 | Operator: the uncited pre-run may start at the last push; text a triage already names goes in that round's fix commit; a splice is re-cut in the commit that changes its lines; a tooling plan names its environment allow-list first, then the program's documented inputs, the residuals and one hostile-setup test. [§](#rr-streamlining-picks-1--four-streamlining-changes-to-a-lanes-steps-and-to-tooling-plans) |
| rr-proof-timing-1 | 2026-12-05 | Operator: one cited proof batch per PR, at the final head, after the last review round closes; a push never waits for it. [§](#rr-proof-timing-1--one-cited-proof-batch-per-pr-after-the-last-review-round) |
| rr-round-order-1 | 2026-11-29 | Operator: the cited splice runs come after the first local review round, once, at the last code commit, before the push; a local round starts on the coordinating session's go, with no typed command from the operator. [§](#rr-round-order-1--cited-runs-after-the-first-local-round-and-a-local-round-needs-no-typed-command) |

### rr-arb353-picked-1 — a clean merge of main needs no local round; the tooling step joins the Evidence line

- **Date:** 2026-12-06
- **Decided by:** operator
- **Status:** in force
- **Question:** Does a merge of main into a PR branch need a local review round before its push? And does the step for tools that shell out to a configurable program get its own required block in the plan template, or go inside the Evidence line?
- **Decision:** A merge of main that git completed with no conflict and no hand edit, which the arbiter has checked, needs no local round; a merge that resolves any conflict keeps its round. The gate, `touched` and CI are unchanged. The tooling step is part of the Evidence line, so the template's list of required blocks stays as it is. The same pick also set which lanes start first and approved this docs PR's plan; both of those are spent.
- **Why:** A clean merge brings in only reviewed code from main, so a round over it reviews nothing new. A required block of its own would make CLAUDE.md's list of the template's required blocks incomplete, and editing CLAUDE.md would raise the PR's tier.
- **Supersedes:** none

### rr-streamlining-picks-1 — four streamlining changes to a lane's steps and to tooling plans

- **Date:** 2026-12-05
- **Decided by:** operator
- **Status:** in force
- **Question:** Which of five proposed changes to a lane's steps should be taken?
- **Decision:** Four of the five are taken, and one is declined.
  - The uncited pre-run and the materials for the predictions may start at the last push, once the last round closed with no code finding. The freeze and the cited batch still wait for CI green.
  - Text a review triage already names goes in that round's fix commit, whose message names both the code and the text. Later text still goes in one docs commit.
  - A commit that changes a splice's own lines re-cuts the splice in the same stage, with its uncited run.
  - A plan for a tool that shells out to git or another configurable program names, in order: the environment it builds from an allow-list, the program's documented inputs, the accepted residuals, and one test under a hostile setup.
- **Why:** Each change removes a wait or a repeated review round. The last addresses inputs that surfaced one review round at a time when a deny-list was used.
- **Supersedes:** none

### rr-proof-timing-1 — one cited proof batch per PR, after the last review round

- **Date:** 2026-12-05
- **Decided by:** operator
- **Status:** in force
- **Question:** Should the cited proof runs wait until the PR's review rounds have closed?
- **Decision:** Yes. Each PR runs one cited proof batch, at its final head, after the last review round closes (the local rounds, and the PR's reviews and deltas) and before the merge clear. A fix push no longer waits for a cited batch.
  - Each new or changed pin's splice still runs uncited before its commit.
  - While a review is open, the PR body names no proof table for the newest fixes.
  - At the end, every earlier cited splice is re-checked, uncited, for its offsets at that head. A difference joins the batch.
- **Why:** Proof checks run before the review rounds closed were taking far too long.
- **Supersedes:** rr-round-order-1 (in part: when the cited runs happen relative to the push and the PR's reviews)

### rr-round-order-1 — cited runs after the first local round, and a local round needs no typed command

- **Date:** 2026-11-29
- **Decided by:** operator
- **Status:** partly superseded by rr-proof-timing-1
- **Question:** Should the expensive cited splice runs come after the first local review round, and must a local round wait for the operator to start it?
- **Decision:** Two parts.
  - The order: the code commit, the local review round over it, its fixes, the predictions frozen, the cited splice runs once at the last code commit, then the push.
  - A local round is started by the builder on the coordinating session's go, with no typed command from the operator. The PR's own review rounds, pushes and merges are unchanged.
- **Why:** Simple review fixes were being declined only because the costly cited runs had already been made; running the round first lets them land. A local round need not wait for the operator's word to start.
- **Supersedes:** none
