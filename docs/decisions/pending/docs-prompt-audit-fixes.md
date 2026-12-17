| Id | Date | Decision |
|---|---|---|
| rr-docs-round-audit-1 | 2026-12-10 | Operator, on #926's review: a docs round that touches `CLAUDE.md`, `docs/architecture/invariants.md` or `docs/versioning.md` also runs `cargo nextest run -p proxenos-audit`. [§](#rr-docs-round-audit-1--a-docs-round-also-runs-proxenos-audit) |
| rr-prompt-audit-picks-1 | 2026-12-10 | Operator, on a prompt audit of the agent instruction files: a review round's gate counts for the commit holding the tree it gated, and the full gate runs before a PR's first push and before claiming ready, a docs-only PR included; the local-draft skill itself never commits, while committing follows the session's own rules; skipping a hook with `--no-verify` is the operator's call. [§](#rr-prompt-audit-picks-1--three-instruction-conflicts-settled) |
| rr-review-post-unasked-1 | 2026-12-09 | Operator: a session posts the PR-open `/review` and each `delta` its tier earns, as the review process sets them, without waiting for the operator; a Fable review stays the operator's call. [§](#rr-review-post-unasked-1--sessions-post-review-without-waiting) |

### rr-docs-round-audit-1 — a docs round also runs proxenos-audit

- **Date:** 2026-12-10
- **Decided by:** operator
- **Status:** in force
- **Question:** #926's review found that a review round's gate for docs (the review-round skill's step 3: the affected suites and `tracker.mjs lint`) never runs `proxenos-audit`, whose docs-currency tests read `CLAUDE.md`, `docs/architecture/invariants.md` and `docs/versioning.md`. The full gate runs only before a PR's first push and before claiming ready, so a docs fix pushed after that can turn CI red. Does a docs round run those tests?
- **Decision:** A docs round that touches `CLAUDE.md`, `docs/architecture/invariants.md` or `docs/versioning.md` also runs `cargo nextest run -p proxenos-audit`, as lane step 3 of the review process and the review-round skill's step 3 say.
- **Why:** CI runs these tests on every push and the merge queue needs them green, so the gap costs a red CI and a fix push, not a bad merge; one crate's tests catch it before the push.
- **Supersedes:** rr-prompt-audit-picks-1 (in part: what a docs round's gate runs)

### rr-prompt-audit-picks-1 — three instruction conflicts settled

- **Date:** 2026-12-10
- **Decided by:** operator
- **Status:** partly superseded by rr-docs-round-audit-1
- **Question:** A prompt audit found three pairs of instruction files that disagreed. The testing skill required the full gate on every commit while the review round gates its fix commit with its own, lighter gate; the local-draft skill said never to run `git commit` while CLAUDE.md has the session commit once the message is reviewed; the testing skill documented `--no-verify` without saying who may use it. Which rule stands in each?
- **Decision:** A review round's gate (its step 3: the fast tier, the affected crate's nextest run, or for tools and docs the affected suites and `tracker.mjs lint`) counts for the commit holding the tree it gated, as lane step 3 of the review process says, and the full gate runs before a PR's first push and before claiming ready. A docs-only PR is no exception. The local-draft skill itself never runs `git commit` or `gh pr create`; committing and opening the PR follow the session's own rules. `git push --no-verify` and `git commit --no-verify` are the operator's call, never a session's.
- **Why:** Each conflict left a session to pick a rule on its own; the picks match the process page and the existing commit flow, and keep hook bypasses with the operator. The first local round asked whether a docs-only PR could skip the full gate. The operator first exempted text-only PRs, then withdrew the exemption when the round's pre-check showed that Markdown and comments can still turn the gate red: `proxenos-audit`'s docs-currency tests read CLAUDE.md, invariants.md and versioning.md, and the app's type-check depends on a reference comment.
- **Supersedes:** none

### rr-review-post-unasked-1 — sessions post `/review` without waiting

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The review-round skill told a session to ask the operator before posting any `/review`, and CLAUDE.md and the review process page called the PR-open review a maintainer's request, asked for and never assumed. The operator's standing approval of 2026-12-07 says sessions post the reviews the process sets. Which rule stands?
- **Decision:** Sessions post the PR-open `/review` and each `delta` the PR's tier earns, as `docs/build/review-process.md` sets them, without waiting for the operator. The effort follows the process page; a review on the Fable model stays the operator's call. The third-delta go-ahead and the tier rules are unchanged.
- **Why:** The operator gave the standing approval on 2026-12-07 and restated it on 2026-12-09; three instruction files still told sessions to ask first, so a session following them waited on a question already answered.
- **Supersedes:** rr-review-tiers-2 (in part: the maintainer's offer of effort and model as what changes a T1 PR's first-review default)
