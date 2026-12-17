| Id | Date | Decision |
|---|---|---|
| rr-review-port-plan-1 | 2026-12-15 | Operator: the review probe's check of the action's restore code becomes a sha256 compare of the four files a person read; the review and the probe share one Claude token, the repository secret; and the review's report step reads the session's permission mode and withholds a review that did not run in default mode. Arbiter: the review stays off pull requests from forks. [§](#rr-review-port-plan-1--the-review-actions-new-pin-its-tripwire-and-its-token) |

### rr-review-port-plan-1 — the review action's new pin, its tripwire and its token

- **Date:** 2026-12-15
- **Decided by:** operator for the probe's check, the token and the mode check; the arbiter for the rest
- **Status:** in force
- **Question:** The review action moves from v1.0.245 to v1.0.298. Its restore code changed shape, so the probe's pattern match of that source (P5) no longer reads it; its agent mode now asks for auto mode unless told otherwise; the review's OAuth token is a repository secret; and the new version skips a comment on a fork's pull request unless an input allows it. What does the probe check, what makes sure of the permission mode, where does the token live, and does the review run on a fork's pull request?
- **Decision:** P5 compares the sha256 of the four action files a person read with the files at the pin, and its text says that it is a tripwire, not a proof of what the restore does. The workflow asks for default mode, and `tools/review/report.py` reads the mode the session reports and withholds the review on any other, or on none. The token stays the repository secret, shared by the review and the probe. An environment of its own for the review's token was built and dropped before the merge. The fork input stays unset, so a fork's pull request gets no review. The first review after the merge is read by a person, before the repository is public.
- **Why:** A pattern match of another project's source is a hand-written reader that breaks whenever that source is reshaped, while a changed hash only asks a person to read the files again. A check on every run still works once the repository is public and the full log is off. The probe runs on a pull request's own branch, so its token cannot live in an environment only `main` deploys to; a second token there would leave one of the same power within a branch's reach. Leaving forks out fails closed.
- **Supersedes:** none
