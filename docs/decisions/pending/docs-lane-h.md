| Id | Date | Decision |
|---|---|---|
| rr-docs-lane-h-1 | 2026-11-23 | Spent. Arbiter: ruled docs-lane-h's six entries: t14/01 re-cleared as an id-only copy of the cleared text and filed byte for byte; owed t13/73 gains one see-also paragraph pointing at it; four carried review items fixed in the same PR (the frigg wording in future/0124, one classification bullet in owed t9/76, the runner-lane wording in ci-runners.md, one blank line in owed t8/09). |
| rr-fleet-plan2-2 | 2026-11-19 | Operator: greenlit the fleet-channel plan for the next wave: fleet operations move to a new `stoa` channel, real A2A later reuses the `a2a` channel name, one hard cutover sitting, the ssh-agent channel is renamed, the pool-gate change is left out, two audit kinds are retired and two added, and the work blocks outside distribution. [§](#rr-fleet-plan2-2--the-fleet-channel-plan-is-greenlit-for-the-next-wave) |
| rr-t13-102-blocking-1 | 2026-11-18 | Operator: the subscription store's renewal-binding gap (filed as owed t14/01) is minor and not a release gate; if it is still unfixed when the release is cut, the close triage moves it to `docs/future/` as high priority with minor impact. [§](#rr-t13-102-blocking-1--the-renewal-binding-gap-is-minor-and-not-a-release-gate) |
| rr-t13-104-severity-1 | 2026-11-23 | Arbiter and operator: owed t13/104 is filed as a defect, since the operator described the current channel binding as an implementation mistake; the operator set its severity to low. |

### rr-fleet-plan2-2 — the fleet-channel plan is greenlit for the next wave

- **Date:** 2026-11-19
- **Decided by:** operator
- **Status:** in force
- **Question:** The fleet-channel plan moves the mesh's fleet operations (the audit-log and pool queries) off the agent-to-agent channel they are bound to today, which is named for a different protocol. Greenlight it, and on which names, which wire-name policy, which cutover shape, which audit-kind treatment and which blocking line?
- **Decision:** Greenlit for the next wave. The new channel is named `stoa`. Real agent-to-agent traffic, when it is built, reuses the `a2a` channel name; the operator's ground is that the current binding is an implementation mistake being corrected while the company's own seats are the only ones using it. One hard cutover in one sitting. The ssh-agent channel is renamed, with its config key. The change to the pool gate is left out. The two `a2a` audit kinds are retired and two `stoa` kinds are added. It blocks outside distribution: before the first proxd build distributed outside the company. The petname questions wait for the petname plan. Every normative wording the plan touches stays the operator's, by name, with the build lane; so do the merge and the sitting.
- **Why:** The operator's ground for reusing the `a2a` name is the one stated in the decision. For the other picks they took the recommended option and gave no reason of their own.
- **Supersedes:** none

### rr-t13-102-blocking-1 — the renewal-binding gap is minor and not a release gate

- **Date:** 2026-11-18
- **Decided by:** operator
- **Status:** in force
- **Question:** The arbiter recommended a release gate for the subscription store's renewal-binding gap. Should it block the release, and how severe is it?
- **Decision:** No gate: its Blocking is None and its severity is minor. If it is still unfixed at the release cut, the close triage moves it to `docs/future/` as high priority with minor impact. It is a candidate for a parallel session when capacity allows; none is launched now.
- **Why:** The operator's reason: they doubted that a minor fix should block the release, and it looked small.
- **Supersedes:** none
