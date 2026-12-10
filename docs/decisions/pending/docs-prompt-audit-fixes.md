| Id | Date | Decision |
|---|---|---|
| rr-prompt-audit-picks-1 | 2026-12-09 | Operator, on a prompt audit of the agent instruction files: a review round's fast gate counts for the commit holding the tree it gated, and the full gate runs before a PR's first push and before claiming ready; the local-draft skill itself never commits, while committing follows the session's own rules; skipping a hook with `--no-verify` is the operator's call. [§](#rr-prompt-audit-picks-1--three-instruction-conflicts-settled) |
| rr-review-post-unasked-1 | 2026-12-09 | Operator: a session posts the PR-open `/review` and each `delta` its tier earns, as the review process sets them, without waiting for the operator; a Fable review stays the operator's call. [§](#rr-review-post-unasked-1--sessions-post-review-without-waiting) |

### rr-review-post-unasked-1 — sessions post `/review` without waiting

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The review-round skill told a session to ask the operator before posting any `/review`, and CLAUDE.md and the review process page called the PR-open review a maintainer's request, asked for and never assumed. The operator's standing approval of 2026-12-07 says sessions post the reviews the process sets. Which rule stands?
- **Decision:** Sessions post the PR-open `/review` and each `delta` the PR's tier earns, as `docs/build/review-process.md` sets them, without waiting for the operator. The effort follows the process page; a review on the Fable model stays the operator's call. The third-delta go-ahead and the tier rules are unchanged.
- **Why:** The operator gave the standing approval on 2026-12-07 and restated it on 2026-12-09; three instruction files still told sessions to ask first, so a session following them waited on a question already answered.
- **Supersedes:** none

### rr-prompt-audit-picks-1 — three instruction conflicts settled

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** A prompt audit found three pairs of instruction files that disagreed. The testing skill required the full gate on every commit while the review round gates its fix commit with the fast tier; the local-draft skill said never to run `git commit` while CLAUDE.md has the session commit once the message is reviewed; the testing skill documented `--no-verify` without saying who may use it. Which rule stands in each?
- **Decision:** A review round's gate (the fast tier) counts for the commit holding the tree it gated, as lane step 3 of the review process says, and the full gate runs before a PR's first push and before claiming ready. The local-draft skill itself never runs `git commit` or `gh pr create`; committing and opening the PR follow the session's own rules. `git push --no-verify` and `git commit --no-verify` are the operator's call, never a session's.
- **Why:** Each conflict left a session to pick a rule on its own; the picks match the process page and the existing commit flow, and keep hook bypasses with the operator.
- **Supersedes:** none
