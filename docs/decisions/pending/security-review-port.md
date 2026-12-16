| Id | Date | Decision |
|---|---|---|
| rr-review-port-plan-1 | 2026-12-15 | Operator: the review probe's check of the action's restore code becomes a sha256 compare of the three files a person read, and the review's token moves to an environment only `main` deploys to, the repository secret becoming a second token for the probe alone. Arbiter: the review stays off pull requests from forks, and the change merges only once that environment and its secret exist. [§](#rr-review-port-plan-1--the-review-actions-new-pin-its-tripwire-and-its-token) |

### rr-review-port-plan-1 — the review action's new pin, its tripwire and its token

- **Date:** 2026-12-15
- **Decided by:** operator, choosing the options recommended to them, for the probe's check and the token; the arbiter for the rest
- **Status:** in force
- **Question:** The review action moves from v1.0.245 to v1.0.298. Its restore code changed shape, so the probe's pattern match of that source (P5) no longer reads it; the review's OAuth token is a repository secret; and the new version skips a comment on a fork's pull request unless an input allows it. What does the probe check, where does the token live, and does the review run on a fork's pull request?
- **Decision:** P5 compares the sha256 of the three action files a person read with the files at the pin, and its text says that it is a tripwire, not a proof of what the restore does. The review job takes its token from the `review` environment, which only `main` deploys to, with no required reviewer; the repository secret becomes a second token that only the probe uses. The fork input stays unset, so a fork's pull request gets no review. The change merges only once the environment, its branch rule and its secret exist. The first review after the merge has its permission mode read in the session's init event, before the repository is public; any mode but default stops further reviews until it is fixed.
- **Why:** A pattern match of another project's source is a hand-written reader that breaks whenever that source is reshaped, while a changed hash only asks a person to read the files again. A secret of an environment that only `main` deploys to is out of reach of a workflow run from another branch. Leaving forks out fails closed.
- **Supersedes:** none
