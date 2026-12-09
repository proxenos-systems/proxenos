| Id | Date | Decision |
|---|---|---|
| rr-rct-plan-1 | 2026-12-09 | Arbiter: the plan for the self-hosted Windows and macOS runners' nightly target/ wipe and warm is accepted, with a target/ size warning in the cache report, the runner docs' eviction lines corrected in the same change, and two owed items. Unsetting a lane's routing variable must not fail the workflow. [§](#rr-rct-plan-1--the-nightly-wipe-and-warm-of-the-windows-and-macos-runners-target) |

### rr-rct-plan-1 — the nightly wipe and warm of the Windows and macOS runners' target/

- **Date:** 2026-12-09
- **Decided by:** arbiter
- **Status:** in force
- **Question:** How do the self-hosted Windows and macOS runners' in-tree target/ dirs, which grew to 298.5 GB and 146 GB, get wiped and re-warmed each night in nightly-cache-refresh.yml (the operator's option A), and what goes with it?
- **Decision:** One job per runner, keyed on its lane's routing variable: the target/ path checks before any rename, a rename aside, the delete of that exact path, then the lane's own build commands. The cache report gains a target/ size warning that never fails a job; the windows lane's missing guard and a warm macOS job's observed rebuild of proxenos-sandbox are filed as owed items; the two runner docs' eviction limits are corrected. Conditions: an unset routing variable must not fail the workflow at parse or start, the claim that the delete does not descend into an inner link or junction is stated as design, and the review and merge steps follow the push.
- **Why:** the arbiter's reasons: the plan's options as recommended; the conditions keep the guest refresh jobs safe from a parse failure and keep a design claim from reading as a measurement.
- **Supersedes:** none
