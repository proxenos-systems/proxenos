| Id | Date | Decision |
|---|---|---|
| rr-875-delta-triage-1 | 2026-11-24 | Spent. Arbiter: triaged the delta review of #875: seven findings fixed in one docs commit (owed t13/104's command scope, hit lines and the test's span; owed t14/01's future/0061 bullet; one row of this fragment), one answered with no change (in-place edits of this unmerged fragment stand, as rule 3 of the ledger says). |
| rr-875-review1-triage-1 | 2026-11-24 | Spent. Arbiter: triaged the first review of #875: eight findings fixed in one docs commit (owed t13/104's count paragraph, file list and cites; owed t14/01's future/0061 bullet; owed t9/76's bullet; two entries of this fragment; a row for the commit that carries no trailer), two answered with no change. |
| rr-docs-lane-h-1 | 2026-11-23 | Spent. Arbiter: ruled docs-lane-h's six entries: t14/01 re-cleared as an id-only copy of the cleared text and filed byte for byte; owed t13/73 gains one see-also paragraph pointing at it; four carried review items fixed in the same PR (the frigg wording in future/0124, one classification bullet in owed t9/76, the runner-lane wording in ci-runners.md, one blank line in owed t8/09). The file changed after that filing: its Filed line (rr-filed-date-1) and one bullet under What is owed (the first review of the PR). |
| rr-docs-lane-h-pass-1 | 2026-11-24 | Spent. Arbiter: after the record pass on this PR, ruled four sentences corrected to their sources (the Why of rr-fleet-plan2-2; three in owed t13/104) and the rest left as written. Commit 8416d816 made the corrections and carries no trailer. |
| rr-filed-date-1 | 2026-11-24 | Operator, on the arbiter's recommendation: an owed item's Filed date is the author date of the commit that files it, not the day the gap was found, and the tracker README says so. [§](#rr-filed-date-1--an-owed-items-filed-date-is-its-filing-commits-author-date) |
| rr-fleet-plan2-2 | 2026-11-19 | Operator: greenlit the fleet-channel plan for the next wave: fleet operations move to a new `stoa` channel, real A2A later reuses the `a2a` channel name, one hard cutover sitting, the ssh-agent channel is renamed, the pool-gate change is left out, two audit kinds are retired and two added, and the work blocks outside distribution. [§](#rr-fleet-plan2-2--the-fleet-channel-plan-is-greenlit-for-the-next-wave) |
| rr-t13-102-blocking-1 | 2026-11-18 | Operator: the subscription store's renewal-binding gap (filed as owed t14/01) is minor and not a release gate; if it is still unfixed when the release is cut, the close triage moves it to `docs/future/` as high priority with minor impact. [§](#rr-t13-102-blocking-1--the-renewal-binding-gap-is-minor-and-not-a-release-gate) |
| rr-t13-104-severity-1 | 2026-11-23 | Arbiter and operator: owed t13/104 is filed as a defect, since the operator described the current channel binding as an implementation mistake; the operator set its severity to low. [§](#rr-t13-104-severity-1--owed-t13104-is-a-low-defect) |

### rr-filed-date-1 — an owed item's Filed date is its filing commit's author date

- **Date:** 2026-11-24
- **Decided by:** operator, on the arbiter's recommendation
- **Status:** in force
- **Question:** The tracker README gives the shape of an owed item's Filed line but not which date it holds. Should the rule be recorded now, in the docs-lane-h PR, and what is it?
- **Decision:** An owed item's Filed date is the author date of the commit that files it, not the day the gap was found, and the tracker README says so. It is recorded now, in this PR, as one new sentence in the README.
- **Why:** The README gave the line's shape and not which date. A record pass on PR #874 read two owed items' dates against their filing commits, and three items were corrected on 2026-11-23 under the arbiter's reading (owed t8/10 and t8/11 in that PR, t14/01 in this one), before the operator decided the rule on 2026-11-24.
- **Supersedes:** none

### rr-t13-104-severity-1 — owed t13/104 is a low defect

- **Date:** 2026-11-23
- **Decided by:** arbiter and operator
- **Status:** in force
- **Question:** What kind and severity is the owed item about the mesh fleet operations riding the wrong channel?
- **Decision:** A defect, of low severity.
- **Why:** The operator had described the current channel binding as an implementation mistake, and set the level.
- **Supersedes:** none

### rr-fleet-plan2-2 — the fleet-channel plan is greenlit for the next wave

- **Date:** 2026-11-19
- **Decided by:** operator
- **Status:** in force
- **Question:** The fleet-channel plan moves the mesh's fleet operations (the audit-log and pool queries) off the agent-to-agent channel they are bound to today, which is named for a different protocol. Greenlight it, and on which names, which wire-name policy, which cutover shape, which audit-kind treatment and which blocking line?
- **Decision:** Greenlit for the next wave. The new channel is named `stoa`. Real agent-to-agent traffic, when it is built, reuses the `a2a` channel name; the operator's ground is that the current binding is an implementation mistake being corrected while the company's own seats are the only ones using it. One hard cutover in one sitting. The ssh-agent channel is renamed, with its config key. The change to the pool gate is left out. The two `a2a` audit kinds are retired and two `stoa` kinds are added. It blocks outside distribution: before the first proxd build distributed outside the company. The petname questions wait for the petname plan. Every normative wording the plan touches stays the operator's, by name, with the build lane; so do the merge and the sitting.
- **Why:** The operator's ground for reusing the `a2a` name is the one stated in the decision. The name `stoa` is the operator's pick over the plan's recommended `muster`; they gave no reason for it. For the other picks they took the recommended option and gave no reason of their own.
- **Supersedes:** none

### rr-t13-102-blocking-1 — the renewal-binding gap is minor and not a release gate

- **Date:** 2026-11-18
- **Decided by:** operator
- **Status:** in force
- **Question:** The arbiter recommended a release gate for the subscription store's renewal-binding gap. Should it block the release, and how severe is it?
- **Decision:** No gate: its Blocking is None and its severity is minor. If it is still unfixed at the release cut, the close triage moves it to `docs/future/` as high priority with minor impact. It is a candidate for a parallel session when capacity allows; none is launched now.
- **Why:** The operator's reason: they doubted that a minor fix should block the release, and it looked small.
- **Supersedes:** none
