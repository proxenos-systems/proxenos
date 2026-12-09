| Id | Date | Decision |
|---|---|---|
| rr-nightly-cron-1 | 2026-12-09 | Operator: the nightly cache refresh moves three hours later, to `17 14 * * *` (06:17 PST, 07:17 PDT), so its cold rebuild of the guests stays out of the hours merges are most often queued. [§](#rr-nightly-cron-1--the-nightly-refresh-moves-three-hours-later) |
| rr-rct-plan-1 | 2026-12-09 | Arbiter: the plan for the self-hosted Windows and macOS runners' nightly target/ wipe and warm is accepted, with a target/ size warning in the cache report, the runner docs' eviction lines corrected in the same change, and two owed items. Unsetting a lane's routing variable must not fail the workflow. [§](#rr-rct-plan-1--the-nightly-wipe-and-warm-of-the-windows-and-macos-runners-target) |
| rr-rct-triage-1 | 2026-12-09 | Arbiter: local round 1's findings on the nightly target/ wipe are fixed in one commit: the Windows reparse check and the macOS mount check fail closed on a read error, the rename comment says what the rename buys, and the 60-minute timeout stays. [§](#rr-rct-triage-1--local-round-1s-findings-on-the-nightly-target-wipe) |

### rr-rct-plan-1 — the nightly wipe and warm of the Windows and macOS runners' target/

- **Date:** 2026-12-09
- **Decided by:** arbiter
- **Status:** in force
- **Question:** How do the self-hosted Windows and macOS runners' in-tree target/ dirs, which grew to 298.5 GB and 146 GB, get wiped and re-warmed each night in nightly-cache-refresh.yml (the operator's option A), and what goes with it?
- **Decision:** One job per runner, keyed on its lane's routing variable: the target/ path checks before any rename, a rename aside, the delete of that exact path, then the lane's own build commands. The cache report gains a target/ size warning that never fails a job; the windows lane's missing guard and a warm macOS job's observed rebuild of proxenos-sandbox are filed as owed items; the two runner docs' eviction limits are corrected. Conditions: an unset routing variable must not fail the workflow at parse or start, the claim that the delete does not descend into an inner link or junction is stated as design, and the review and merge steps follow the push.
- **Why:** the arbiter's reasons: the plan's options as recommended; the conditions keep the guest refresh jobs safe from a parse failure and keep a design claim from reading as a measurement.
- **Supersedes:** none

### rr-nightly-cron-1 — the nightly refresh moves three hours later

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The nightly refresh wipes and rebuilds the four guests cold at 03:17 PST, up to about 90 min each; a merge-queue linux job routed to those guests in that window waits and then builds cold. Does the schedule move?
- **Decision:** It moves three hours later, to `17 14 * * *` (06:17 PST, 07:17 PDT), and the schedule's comment says it also keeps the guests' cold rebuild out of the hours merges are most often queued (the operator's pick, paraphrased: factor it in, though it is likely not a big deal).
- **Why:** the operator: a later time is unlikely to conflict with anything, while the early-morning slot is more likely to.
- **Supersedes:** none

### rr-rct-triage-1 — local round 1's findings on the nightly target/ wipe

- **Date:** 2026-12-09
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Local round 1 found that the Windows reparse-point check passed when target/ could not be read, that a comment said the rename takes the delete off the next job's path, and that the macOS mount-point check compared two values a failed stat could leave empty. A fixer also found commit 2's message overstating which jobs run the cache report. What is fixed, and how?
- **Decision:** The reparse check stops on a read error; the mount check reads both device numbers first and refuses an empty one; the comment says the rename keeps a half-deleted target/ from cargo and that the next lane job removes a leftover aside. Commit 2's message stays; the fix commit's body corrects it. The 60-minute timeout stays, and the other declines are accepted.
- **Why:** The rule is that a wrong or unread path never leads to a delete. Both caches were cleared on the evening of 2026-12-08, so the first night wipes about one day's growth, and a timeout during the delete only reds the run.
- **Supersedes:** none
