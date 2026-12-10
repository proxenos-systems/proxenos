| Id | Date | Decision |
|---|---|---|
| rr-sbi-cap-order-1 | 2026-12-09 | Operator: on this PR's branch the `linux` job's guest cap comes off ahead of the shared base-image unpack, so the run before the fix is at the guests' full concurrency; on `main` the cap leaves only with the unpack. [§](#rr-sbi-cap-order-1--the-cap-comes-off-on-the-branch-ahead-of-the-unpack) |
| rr-sbi-round1-1 | 2026-12-09 | Spent. Arbiter: triaged the local round over the resource-sampler commit, fixed in one commit: owed t13/144's cap sentence is past tense, owed t13/149 says who assigned its number and that the sampler's overhead is not measured yet, an unchecked Windows clause and a plan clause are dropped, and the sampler's usage line prints no path; the fixer's one call outside its limits, a read-only search script from main, was recorded without voiding the round. |
| rr-sbi-plan-1 | 2026-12-09 | Spent. Arbiter: accepted the lane's plan, told to the operator: a test helper shares one base-image unpack per hash from the runner's disk into each test daemon, a pin is proved to discriminate on a native-Linux devbox, the first pushed head carries the resource sampler and the cap's removal as the measurement before the fix and the fix's head is the one after, and a results record with the cited verdicts and both `/tmp` peaks closes the item. |

### rr-sbi-cap-order-1 — the cap comes off on the branch ahead of the unpack

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** This PR's first commit removed the guests' 8-thread cap from the `linux` job's nextest step and its key from the gate table, ahead of the shared base-image unpack. rr-919-cap-1 kept the cap until the unpack lands, and rr-919-cap-5 had both pieces come out with the unpack. The order came from the lane's accepted plan (rr-sbi-plan-1), which the operator had been told of, and no entry recorded the change; the PR's review found it. Does the order stand?
- **Decision:** It stands. On this PR's branch the cap and its gate-table key come off before the shared unpack, so the run before the fix measures the guests at full concurrency without it; on `main` the cap leaves only with the unpack.
- **Why:** The fix's before-and-after measurement needs a guest run at full concurrency without the fix, and on `main` the order rr-919-cap-1 set is unchanged.
- **Supersedes:** rr-919-cap-1 (in part: the order of the cap's removal on this PR's branch); rr-919-cap-5 (in part: that both pieces come out with the unpack, on this PR's branch)
