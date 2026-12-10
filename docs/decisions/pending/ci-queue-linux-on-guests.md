| Id | Date | Decision |
|---|---|---|
| rr-919-round3-triage-1 | 2026-12-09 | Spent. Arbiter: triaged the third and last local round, fixed in one commit with no further round: rr-919-triage-1's correction no longer says a dispatch runs hosted `linux`, owed t13/144 regains draft facts the condensing dropped, the rr-guest-fail-1 and rr-guest-fail-2 rows name their decider, and rr-919-cap-5's reason names every hosted run of the step. |
| rr-919-round2-triage-1 | 2026-12-09 | Spent. Arbiter: triaged the second local round over the cap commit, fixed in one commit: the cap's hosted value per rr-919-cap-5, the fixer's three text fixes, owed t13/144 filed where the code cites it, and a dated correction on rr-919-triage-1's row; the unrecorded guest figures go into t13/144. |
| rr-919-cap-5 | 2026-12-09 | Arbiter: the cap is a guest-only value, 8 on the guests and nextest's own CPU-count default on hosted runners, because a bare 8 raised hosted runs' concurrency; the gate table pins that expression beside the four REQUIRE keys. [§](#rr-919-cap-5--the-cap-is-8-on-the-guests-and-the-cpu-count-on-hosted-runners) |
| rr-919-cap-3 | 2026-12-09 | Superseded by rr-919-cap-5. Arbiter: the cap sits on the `linux` job's nextest step, not the job's env, which the gate table pins equal to the hosted cache refresh's; the gate table's nextest-env row pins the cap beside its four REQUIRE keys, and both come out with t13/144. |
| rr-919-cap-1 | 2026-12-09 | Operator: until owed t13/144's shared base-image unpack lands, the `linux` job runs its tests at 8 threads, so the guests' concurrent daemon tests stay inside the runner's /tmp share. [§](#rr-919-cap-1--the-guest-tests-run-at-8-threads-until-t13144-lands) |
| rr-919-round-triage-1 | 2026-12-09 | Spent. Arbiter: triaged the local round over the PR review's fix commit, fixed in one commit: the hosted-lane texts say what holds while LINUX_RUNNER is set, t13/146 says a weaker refresh schedule can let the entry age out, and rr-919-triage-1 becomes a row only. |
| rr-919-triage-1 | 2026-12-09 | Spent. Operator, on the arbiter's triage of the queue change's PR review: the landing gate on warm guests is accepted, with a line in the runner doc's risk row; the hotfix runbook says hosted `linux` is untested while the lever is set; owed items are filed for a hosted canary and for the hosted cache refresh's schedule; the stale guest labels and two cache comments are fixed; the other six findings are declined, each reply saying why. Correction (2026-12-09): while the lever is set, no pull-request or merge-queue run tests hosted `linux`; ci.yml still runs it on a `main` push that preflight does not skip, and never on a dispatch. |
| rr-guest-fail-2 | 2026-12-09 | Spent. Arbiter: the unpack failure was pool-wide (five red runs on four guests, one signature); the hold on this PR's merge clear stood until the cause was fixed or shown; on other PRs a red with that signature was read as the runner's, not as CI green; the fix was new scope, filed as owed t13/144. |
| rr-guest-fail-1 | 2026-12-09 | Partly superseded by rr-guest-fail-2. Arbiter: a guest `linux` red on #916 (proxd's image unpack into /tmp failing with no errno) did not stop this PR's fix commit or push, since a branch push changes no runner routing, but held the arbiter's merge clear for this PR until the cause was known and the guest pool showed green runs. |
| rr-lock-miss-1 | 2026-12-09 | Spent. Arbiter: a gate the coordinator reported as run inside the mac-dev lock ran under the plain fleet lock instead. Its pass stands as a pass, but the commit body's line saying where it ran is false. No amend: the next fix commit's gate runs inside the mac-dev lock, and its body corrects the earlier line. |
| rr-queue-r3-triage-1 | 2026-12-09 | Spent. Arbiter: the queue change's third and last local round is triaged. The fixer's nine fixes stand. The rollback cells in the runner docs, an open-question rationale and the cache report's low-disk note now say an unset moves only jobs queued after it, and that a queue entry is enqueued again on fresh merge words. The guests' disk-floor item says the same. |
| rr-queue-triage-3 | 2026-12-09 | Operator, on the new fact that unsetting the lever moves only jobs queued after it: queue runs stay on the guests with the corrected wording, and a queue entry of the same unchanged head that is dequeued after a pool outage is enqueued again only on fresh merge words. [§](#rr-queue-triage-3--an-outage-re-enqueue-needs-fresh-merge-words) |
| rr-queue-triage-2 | 2026-12-09 | Spent. Arbiter: the queue change's second local round is triaged. The runbook says an unset moves only jobs queued later, and an entry already waiting is dequeued and enqueued again or times out. The stall watch is a session's and report-only. An owed item is filed for a job-level stall check in the queue watch, and the guests' disk-floor item is restated now that queue runs share it. |
| rr-queue-guests-stall-1 | 2026-12-09 | Operator, on a stated trade-off: the merge queue's `linux` job moves to the guest pool although nothing fails the pool over on its own; a pool outage stalls landings until the lever is unset by hand. A watch kept during landings reports a `linux` job left waiting with no runner; after the unset, runs queued later go hosted, and an entry already waiting is dequeued and enqueued again or waits out the queue's check timeout. [§](#rr-queue-guests-stall-1--a-pool-outage-stalls-the-queue) |
| rr-queue-guests-plan-2 | 2026-12-09 | Spent. Arbiter: the plan to route merge-queue runs of `linux` through the same lever as pull requests is accepted at T2, below the earlier bar of three to five green guest runs by the operator's choice, with a shared pool of four guests, main-push runs left hosted, the gate table's pin changed with it, and every prose hit about queue routing and the watchdog classified in the same commit. |

### rr-919-cap-5 — the cap is 8 on the guests and the CPU count on hosted runners

- **Date:** 2026-12-09
- **Decided by:** arbiter
- **Status:** partly superseded by rr-sbi-cap-order-1
- **Question:** The cap sat on the `linux` job's nextest step as a bare 8. The CI profile sets no thread count, so nextest's default is the runner's CPU count, and GitHub's documented hosted Linux runner for a private repository has 2 vCPUs: a bare 8 raised every hosted run of the step, main pushes and the failover among them, from 2 concurrent tests to 8. What value keeps the guests' relief and leaves hosted runs as they were?
- **Decision:** The step sets `NEXTEST_TEST_THREADS` to an expression: nextest's `num-cpus` on a GitHub-hosted runner and 8 on any other. The gate table's row for the step's env pins that exact expression beside the four REQUIRE keys. Both come out with owed t13/144's shared base-image unpack.
- **Why:** `num-cpus` is nextest's own default, so hosted runs keep their concurrency by construction; a hosted change on every hosted run of the step would be unmeasured.
- **Supersedes:** rr-919-cap-3; rr-919-cap-1 (in part: where the cap applies, the guests only)

### rr-919-cap-1 — the guest tests run at 8 threads until t13/144 lands

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** partly superseded by rr-919-cap-5; rr-sbi-cap-order-1
- **Question:** The guests went from 8 to 12 vCPUs with the same RAM, and at 12 concurrent daemon tests the per-daemon base-image unpacks overrun the runner's share of `/tmp`. The fix, a shared base-image unpack (owed t13/144), is its own change. What relieves the guests' `linux` runs until it lands?
- **Decision:** The `linux` job sets `NEXTEST_TEST_THREADS` to 8 until owed t13/144's shared base-image unpack lands, then the cap comes out.
- **Why:** At 8 concurrent tests the guests ran green; hosted runners have fewer vCPUs, so the cap changes nothing there.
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
