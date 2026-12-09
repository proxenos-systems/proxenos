| Id | Date | Decision |
|---|---|---|
| rr-919-triage-1 | 2026-12-09 | Operator, on the arbiter's triage of the queue change's PR review: the landing gate on warm guests is accepted, with a line in the runner doc's risk row; the hotfix runbook says hosted `linux` is untested since the move; owed items are filed for a hosted canary and for the hosted cache refresh's schedule; the other six findings are declined, each reply saying why. [§](#rr-919-triage-1--the-queue-changes-pr-review) |
| rr-lock-miss-1 | 2026-12-09 | Spent. Arbiter: a gate the coordinator reported as run inside the mac-dev lock ran under the plain fleet lock instead. Its pass stands as a pass, but the commit body's line saying where it ran is false. No amend: the next fix commit's gate runs inside the mac-dev lock, and its body corrects the earlier line. |
| rr-queue-r3-triage-1 | 2026-12-09 | Spent. Arbiter: the queue change's third and last local round is triaged. The fixer's nine fixes stand. The rollback cells in the runner docs, an open-question rationale and the cache report's low-disk note now say an unset moves only jobs queued after it, and that a queue entry is enqueued again on fresh merge words. The guests' disk-floor item says the same. |
| rr-queue-triage-3 | 2026-12-09 | Operator, on the new fact that unsetting the lever moves only jobs queued after it: queue runs stay on the guests with the corrected wording, and a queue entry of the same unchanged head that is dequeued after a pool outage is enqueued again only on fresh merge words. [§](#rr-queue-triage-3--an-outage-re-enqueue-needs-fresh-merge-words) |
| rr-queue-triage-2 | 2026-12-09 | Spent. Arbiter: the queue change's second local round is triaged. The runbook says an unset moves only jobs queued later, and an entry already waiting is dequeued and enqueued again or times out. The stall watch is a session's and report-only. An owed item is filed for a job-level stall check in the queue watch, and the guests' disk-floor item is restated now that queue runs share it. |
| rr-queue-guests-stall-1 | 2026-12-09 | Operator, on a stated trade-off: the merge queue's `linux` job moves to the guest pool although nothing fails the pool over on its own; a pool outage stalls landings until the lever is unset by hand. A watch kept during landings reports a `linux` job left waiting with no runner; after the unset, runs queued later go hosted, and an entry already waiting is dequeued and enqueued again or waits out the queue's check timeout. [§](#rr-queue-guests-stall-1--a-pool-outage-stalls-the-queue) |
| rr-queue-guests-plan-2 | 2026-12-09 | Spent. Arbiter: the plan to route merge-queue runs of `linux` through the same lever as pull requests is accepted at T2, below the earlier bar of three to five green guest runs by the operator's choice, with a shared pool of four guests, main-push runs left hosted, the gate table's pin changed with it, and every prose hit about queue routing and the watchdog classified in the same commit. |

### rr-919-triage-1 — the queue change's PR review

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The PR review of the queue change found ten things. Which are fixed, which declined, and which become owed items, where a decline or a doc the operator follows is their call?
- **Decision:** Accept that the landing gate runs on warm guests, with a line saying so in the runner doc's warm-cache risk row. Qualify the hotfix runbook: hosted `linux` was green until queue runs left it, and no routine run tests it since; file owed t13/145 for a hosted canary. Decline a change to the hosted cache refresh here and file owed t13/146 for its schedule. Decline the fork-routing, pool-load, pre-job-floor, fragment-wording, live-tier and stall-watch findings. Fix the stale guest labels and the two cache comments.
- **Why:** The operator took the arbiter's recommendations: PR runs already carry the warm-cache risk and the nightly rebuild is cold; the declined points are settled by earlier rulings, fail closed, or are tracked by owed items already filed.
- **Supersedes:** none

### rr-queue-triage-3 — an outage re-enqueue needs fresh merge words

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** A job's runner is chosen when the job is queued, so unsetting `vars.LINUX_RUNNER` during a pool outage moves only jobs queued after the unset; a queue entry already waiting stays on the pool label until it is dequeued or the queue's check timeout ejects it. Does that change the choice to run queue runs on the guests, and does re-enqueueing the same unchanged head after such a dequeue need fresh merge words?
- **Decision:** Queue runs stay on the guests, with the runbook and rr-queue-guests-stall-1 corrected to say what the unset moves. A re-enqueue of the same unchanged head after an outage dequeue needs fresh merge words.
- **Why:** The operator took the arbiter's recommendations: the correction changes a stall's cost (a re-enqueue, not a timeout) but not the gain, and fresh words match the runbook's rule for enqueueing again after a dequeue, failing closed.
- **Supersedes:** none

### rr-queue-guests-stall-1 — a pool outage stalls the queue

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The runner watchdog holds no GitHub credential, so it stops runners but never unsets `vars.LINUX_RUNNER`, and the guests do not run it; all four guests sit on one host. With queue runs on the pool, a pool outage leaves each queued `linux` job waiting until the queue's check timeout. Go ahead anyway, and how is the stall caught?
- **Decision:** Go ahead. A watch kept during landings reports a queue run whose `linux` job is waiting with no runner; it reports only. The operator unsets the lever by hand: runs queued after that go hosted at once; an entry already waiting is dequeued and enqueued again, or waits out the queue's check timeout.
- **Why:** Each landing gains about 15 to 20 minutes and the landing tree gets the Firecracker live tier; a watched stall costs minutes plus a re-enqueue, not the two-hour timeout.
- **Supersedes:** none
