| Id | Date | Decision |
|---|---|---|
| rr-917-texts-1 | 2026-12-09 | Spent. Operator, on the arbiter's triage of the local round over the delta fix, fixed in one commit: both runners' disk-floor messages say the nightly wipe bounds target/ on each night its wipe step succeeds, not while it refuses or fails, and that a leftover aside stays until removed by hand; the macOS root guard names an unreadable uid separately. |
| rr-917-delta-triage-1 | 2026-12-09 | Spent. Operator, on the arbiter's triage of the PR's delta review, fixed in one commit with no further delta review: the macOS wipe step refuses to run as root, since the bootstrap's root refusal now runs after it; the macOS job no longer sizes target/ before the delete either; the copied identity tests and eol step carry lockstep markers on both sides; the Windows floor message names when the wipe does not bound target/ and keeps the floor as the backstop; and both execution-policy comments say assumed. Moving the Windows identity check before checkout, splitting the bootstrap scripts, and merging the two PowerShell starts are declined. |
| rr-917-round-triage-1 | 2026-12-09 | Spent. Arbiter: triaged the local round over the PR review's fixes, fixed in one commit: with the bootstrap assertions now after the wipe, the Windows wipe step itself refuses unless it runs as the lanes' unelevated service account, so on a misconfigured elevated runner the wipe deletes nothing; both bootstrap scripts' headers say the nightly jobs run them after their wipe. |
| rr-917-triage-1 | 2026-12-09 | Spent. Operator, on the arbiter's triage of the PR review of the nightly target/ wipe, fixed in one commit: both runner jobs run the bootstrap assertions, which hold the disk floor, after the wipe, so a runner under the floor is still wiped; the Windows floor message and runner doc say the wipe does not bound the runner account's temp folder (owed t9/38); the Windows job no longer sizes target/ before the delete; the windows lane's eol=lf heal step is copied into the Windows job; and the doc heading and workflow header are corrected. One shared wipe script and a resolved-path comparison on macOS are declined. |
| rr-nightly-cron-1 | 2026-12-09 | Operator: the nightly cache refresh moves three hours later, to `17 14 * * *` (06:17 PST, 07:17 PDT), so its cold rebuild of the guests stays out of the hours merges are most often queued. [§](#rr-nightly-cron-1--the-nightly-refresh-moves-three-hours-later) |
| rr-rct-plan-1 | 2026-12-09 | Arbiter: the plan for the self-hosted Windows and macOS runners' nightly target/ wipe and warm is accepted, with a target/ size warning in the cache report, the runner docs' eviction lines corrected in the same change, and two owed items. Unsetting a lane's routing variable must not fail the workflow. [§](#rr-rct-plan-1--the-nightly-wipe-and-warm-of-the-windows-and-macos-runners-target) |
| rr-rct-triage-1 | 2026-12-09 | Spent. Arbiter: triaged local round 1 of the nightly target/ wipe, fixed in one commit: the Windows reparse check and the macOS mount check fail closed on a read error, and the rename comment is corrected. Commit 2's message stays, corrected in the fix commit's body; the 60-minute timeout stays, since both caches were cleared on the evening of 2026-12-08; a timeout during the delete reds the run and leaves an aside to remove by hand (owed t13/143). |
| rr-rct-triage-2 | 2026-12-09 | Spent. Arbiter: triaged local round 2 of the nightly target/ wipe, the last round, fixed in one commit: the schedule's reason names the merge-queue app jobs that can reach the guests, the macOS disk-floor message names the nightly wipe, and a leftover aside that nothing removes is filed as owed t13/143 and named in both runner docs' limits. |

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
