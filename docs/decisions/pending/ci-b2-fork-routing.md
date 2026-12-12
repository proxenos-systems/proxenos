| Id | Date | Decision |
|---|---|---|
| rr-go-public-b2-2 | 2026-12-11 | Arbiter: routing a fork's pull request to hosted runners is a requirement of the visibility flip, not of opening outside contributions; `preflight` decides once with a `self_hosted_ok` output that every lever reads, merge-queue runs included; this repository's own pull requests keep the self-hosted lanes; `enqueue.sh` gains a cross-repository refusal; and the pull request says the expression is not the security control. [§](#rr-go-public-b2-2--fork-routing-is-a-flip-requirement) |
| rr-kickoffs-b2-archive-1 | 2026-12-11 | Arbiter: the merge-queue decision covers every pull request in the group's tree, fails closed on any that cannot be determined, and reads no commit-message text; one queue entry built at a time is out of scope. [§](#rr-kickoffs-b2-archive-1--the-queue-decision-covers-the-whole-group) |
| rr-b2-plan-1 | 2026-12-11 | Arbiter: the plan is cleared: the queue decision walks the group head's first-parent chain down to `main` and reads the pull request behind each queue merge commit; the hosted `linux` lane is checked once, by a throwaway draft pull request, before the routing merges. [§](#rr-b2-plan-1--the-first-parent-walk-and-the-hosted-linux-probe) |
| rr-b2-r1-triage-1 | 2026-12-11 | Arbiter: the first local review's findings are fixed in one commit: the workflow table's runner check becomes an allow-list, the queue walk also requires an open pull request at each entry's head, is capped and time-bounded and writes its answer only at the end, and a fork pull request at, or built on, a queued pull request's head downgrading its queue run to hosted stays as a stated residual. [§](#rr-b2-r1-triage-1--the-first-local-reviews-fixes) |
| rr-b2-r2-triage-1 | 2026-12-11 | Arbiter: the second local review's findings are fixed in one commit: the workflow table fails closed on any trigger form it does not parse, and a queue run routed hosted when the entry ahead merges mid-run is a stated residual. [§](#rr-b2-r2-triage-1--the-second-local-reviews-fixes) |

### rr-go-public-b2-2 — fork routing is a flip requirement

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force; its merge-queue mechanism (the entry's own pull request, read from the queue ref) superseded by rr-kickoffs-b2-archive-1
- **Question:** The follow-ups' fleet item requires, at the visibility flip, that every pull-request and merge-queue job route a fork's pull request to a hosted runner, as the workflow files show. Is that work for the flip or for opening outside contributions, and what shape does it take?
- **Decision:** It is a flip requirement. `preflight` decides once and exports `self_hosted_ok`; each self-hosted lever and the timeout that reads it are guarded by it; merge-queue runs are decided too, on GitHub-hosted runners with a read-only token. This repository's own pull requests keep the self-hosted lanes. `enqueue.sh` refuses a cross-repository pull request as an extra. The pull request states that the expression is routing, and that the controls are the fork-approval setting and never approving a fork's run.
- **Why:** Relying on maintainers alone to keep fork pull requests out of the queue does not meet "as the workflow files show". A single decision that every lever reads keeps the nine lines consistent and pinned in one table.
- **Supersedes:** none

### rr-kickoffs-b2-archive-1 — the queue decision covers the whole group

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The queue builds up to three entries at once, and a group's tree holds every entry ahead of it. Is it enough to judge the entry's own pull request?
- **Decision:** No. A group may use self-hosted runners only if every pull request in its tree is from this repository; a cross-repository pull request, or one that cannot be determined, routes the group hosted. The mechanism is the plan's choice, but never commit-message text. Building one entry at a time is a ruleset change, out of scope, and goes to the operator if preferred.
- **Why:** A same-repository entry queued behind a fork's entry would otherwise run the fork's code on a self-hosted runner.
- **Supersedes:** the merge-queue mechanism of rr-go-public-b2-2

### rr-b2-plan-1 — the first-parent walk and the hosted linux probe

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** `merge_group.base_sha` is the entry just ahead, not `main`, so a range from it holds only the entry's own merge. Reading the queue's entries instead reads its state when `preflight` runs, not the tree under test. How is the group judged, and how is the hosted `linux` lane checked before forks route there?
- **Decision:** The `route` step walks the group head's first-parent chain down to `main`. Every commit on it must be a two-parent queue merge whose second parent's pull requests are all from this repository. Anything else routes hosted with a warning, and the step never fails the job. The table rows include a group of three with the fork's entry furthest ahead. The hosted `linux` lane is checked once by a draft pull request from `main` that forces it hosted, which is closed unmerged; a red result stops the lane. The pull request states the live gap: the rows prove the fork path before the flip, the pull request's own queue run is the first live read of the same-repository path, and the operator's fork pull request from an outside account after the flip is the fork path's live proof.
- **Why:** The walk reads only the immutable history of the commit under test, so an entry ejected after its group was built cannot hide a fork's code still in that tree.
- **Supersedes:** none

### rr-b2-r1-triage-1 — the first local review's fixes

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The first local review found that the workflow table's runner check was a deny-list on two strings, which a label-only list, a block list, a matrix value, a folded value or an alias slips past, and which missed workflows started by comments or other workflows; that the queue walk trusted the merge method without checking it, had no cap and no time bound; and that an outsider could downgrade a queue run to hosted with a fork pull request at, or built on, the same commit. Which are fixed?
- **Decision:** All but the last, in one commit. Every runner line in `ci.yml`, and in any workflow an event beyond push, schedule and dispatch can start, must be a GitHub-hosted image name or exactly that job's guarded lever; no self-hosted runner may carry a label of the hosted form, and none did when read. Each queue commit's pull requests must include an open one at exactly that commit, more than 10 queue commits route hosted, the step is bounded to 5 minutes without failing the job, and its answer is written once, last. That downgrade stays, stated as a residual.
- **Why:** An allow-list closes the class rather than one spelling at a time. A commit main already holds is no queue entry, so requiring an open pull request at it fails closed if the queue stops making merge commits. The downgrade only costs time, and telling the queued pull request from a fork that holds its commit would need the queue state the plan ruled out.
- **Supersedes:** none

### rr-b2-r2-triage-1 — the second local review's fixes

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The second local review found that the workflow table's check on other workflows could still be passed by how a workflow's trigger block is written (a list, another indent, a comment line, a comment after `on:`), and that an entry ahead merging during a queue run routes that run hosted while the text said it would not. Which are fixed?
- **Decision:** The table fails closed: a workflow counts as started only by push, schedule or dispatch in two narrow written forms, every other form has its runners checked, and a workflow whose jobs the table cannot find fails. The merge-during-the-run case keeps its code and is stated as a residual, with the text corrected; four wording fixes follow.
- **Why:** Failing closed on an unparsed form ends the chase after each new spelling. The race costs one slower run in a window of seconds, and closing it would need a second fetch and walk, or accepting merged pull requests, which weakens the check that a commit main already holds is no entry.
- **Supersedes:** none
