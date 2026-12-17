| Id | Date | Decision |
|---|---|---|
| rr-t9-46-run-1 | 2026-11-16 | Operator: the Windows runs that owed t9/46 and the fix of owed t9/38 wait on stay unscheduled for now, on condition that the items document the whole picture. [§](#rr-t9-46-run-1--the-windows-runs-stay-unscheduled-for-now) |
| rr-store-close-item-1 | 2026-11-16 | Operator: owed t9/46 states the possible consequence for a real Windows seat (a move or delete of the state folder straight after shutdown could fail), that it is unproven, and that no run to settle it is scheduled, with the run that would. [§](#rr-store-close-item-1--what-owed-t946-must-say) |
| rr-t9-38-report-1 | 2026-11-16 | Spent. Arbiter, provisional pending the PR's review round: accepted the investigator's report on owed t9/38 (the mechanism shown in one run on a Windows test machine; the cause not established). The item is rewritten from the report, its Blocking reads No in the arbiter's default form (the runner's disk refilling stops CI, not Gate BETA), and the product question moves to a new item, owed t9/46. |
| rr-t9-38-fix-1 | 2026-11-16 | Operator: the fix for the test rigs' leftover temp folders on Windows (owed t9/38) is built later and tracked on t9/38, once this week's gating work is through. [§](#rr-t9-38-fix-1--the-temp-folder-fix-is-built-later) |
| rr-tester-rule-dist-2 | 2026-11-16 | Operator: approved by name an added clause in DIST-13's list of required fixes: the "Relay changed" row shows both the old and the new address. [§](#rr-tester-rule-dist-2--dist-13-names-the-relay-changed-row) |
| rr-tester-rule-dist-1 | 2026-11-16 | Partly superseded by rr-tester-rule-dist-2. Operator: the outside-tester rule on the approval screen is recorded in the release plan's outside-distribution list as DIST-13, not in Gate BETA; its text, caveats included, approved by name. [§](#rr-tester-rule-dist-1--the-outside-tester-rule-goes-on-the-outside-distribution-list) |
| rr-hold-4 | 2026-11-15 | Operator: the hold on outside onboarding (owed t13/83) ends without the relay's submission door, once the phone's first slice and the join path with its by-hand copy have shipped; the door continues as its own track and does not gate onboarding. [§](#rr-hold-4--the-onboarding-hold-ends-without-the-relay-door) |
| rr-join-r2-flood-1 | 2026-11-15 | Operator: one source's share of connections is capped in the transport, before the handshake, at the relay's submission door and at the coordinator endpoint relay boxes run today (owed t9/43). [§](#rr-join-r2-flood-1--a-per-source-connection-cap-in-the-transport) |
| rr-test-orphan-1 | 2026-11-15 | Spent. Arbiter: a test rig that leaves its proxd running after a panic is a pre-existing defect, not the seat join builder's to fix in its PR (the file holds a pin it had just re-proved); filed as owed t9/40, Blocking none, and passed to the t9/38 investigation as a lead. |
| rr-sync-merge-2 | 2026-11-15 | Spent. Operator: the main-to-beta-2 sync's two doc conflicts were resolved by keeping both custody-table rows and the beta branch's test-mesh topology whole, with no new wording, after the arbiter read the merge. |
| rr-relay-row-gate-2 | 2026-11-15 | Operator: the approval-screen gate applies to outside testers only; an internal tester the operator chooses to onboard may get a build without the fix, with the defect stated as a caveat in that build's tester notes, and there is no rush to onboard. [§](#rr-relay-row-gate-2--internal-testers-may-get-a-build-with-a-caveat) |
| rr-relay-row-gate-1 | 2026-11-15 | Partly superseded by rr-tester-rule-dist-1. Operator: no build reaches an outside tester unless it holds the phone's fix to the approval screen's relay rows, recorded as a Gate BETA condition. [§](#rr-relay-row-gate-1--outside-tester-builds-need-the-approval-screen-fix) |
| rr-t9-38-timing-1 | 2026-11-15 | Operator: the cause of the Windows CI runner's temp-folder growth (owed t9/38) is diagnosed this week by one small investigator session that reproduces it on Windows and proposes a fix; the fix is a separate decision. [§](#rr-t9-38-timing-1--one-investigator-session-this-week-for-t938) |
| rr-saga-stopgap-1 | 2026-11-15 | Operator: no stopgap for the Windows CI runner's temp-folder growth (owed t9/38) while its cause is tracked and investigated: no scheduled cleanup and no CI change. [§](#rr-saga-stopgap-1--no-stopgap-for-the-runners-temp-folder-growth) |
| rr-sync-merge-1 | 2026-11-15 | Spent. Operator: the go-ahead given for two docs PRs also covered the main-to-beta-2 sync between them, only if it merged green and conflict-free after the arbiter checked the merge commit; a conflicted sync came back to the operator. |
| rr-heavy-lock-2 | 2026-11-15 | Arbiter: the recovered proptest seed is committed by the docs lane that files owed t9/37, in the same commit as the item; t9/37's Blocking line waits until each failing test has been re-run under the lock and read. [§](#rr-heavy-lock-2--the-seed-rides-t937s-commit) |
| rr-heavy-lock-1 | 2026-11-15 | Arbiter: two conditions on the rule that heavy local work on mac-dev runs inside one lock: a proof run outside it counts only if its predicted assertion fired with a green control, and no proptest regression file is reverted or deleted without the coordinator's word. [§](#rr-heavy-lock-1--conditions-on-the-mac-dev-lock-rule) |
| rr-fragment-mayedit-2 | 2026-11-15 | Arbiter: the relay-door builder may add one ledger fragment of its own, named for its branch, for its own rulings; rulings ruled after lane E's fragment closed get their rows in the PR that carries their change, as the arbiter assigns. [§](#rr-fragment-mayedit-2--the-relay-door-builder-adds-its-own-fragment) |
| rr-flip-list-1 | 2026-11-15 | Arbiter: the 2026-11-11 to 2026-11-15 fragment's rows that state security-relevant design facts are re-read before the repository is made public. [§](#rr-flip-list-1--security-relevant-rows-are-re-read-before-the-public-flip) |

### rr-t9-46-run-1 — the Windows runs stay unscheduled for now

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The proposed fix of owed t9/38 waits on a measurement of how long the store's files stay held after close on Windows, and owed t9/46's product question on a second run. Both need a Windows session that is not elevated, which the operator orders, and none is scheduled; the runner's disk keeps refilling meanwhile. Order a run now?
- **Decision:** Not now. Both runs stay unscheduled, provided the two items say what each run measures, what it needs, that the fix waits on it, and that the disk refills until then, recovered by a hand cleanup.
- **Why:** The operator's reason: the leak is slow.
- **Supersedes:** none

### rr-store-close-item-1 — what owed t9/46 must say

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The investigator's run showed a store's files still open on Windows after `Store::close` returned, in a test process. What must the owed item on it (t9/46) say?
- **Decision:** Three points: the possible product consequence (if a real Windows seat's store files stay locked for a moment after close, an upgrade or uninstall that moves or deletes the state folder straight after shutdown could fail); that this is unproven, since no proxd ran and the measurement is one run of a test process; and that no run to settle it is scheduled, with the run that would settle it stated.
- **Why:** None given beyond the direction itself.
- **Supersedes:** none

### rr-t9-38-fix-1 — the temp-folder fix is built later

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The investigator showed how Windows CI's test rigs leave temp folders behind (owed t9/38), and proposed a test-rig teardown that closes, retries briefly and fails loudly. When is the fix built?
- **Decision:** Later, tracked on t9/38: the item is updated now with the shown cause and the proposal, and the build waits until this week's gating work is through.
- **Why:** None given beyond the option picked. The cost stated with it: if the build is forgotten, the Windows lane's free-disk check fails loudly and a hand cleanup recovers it.
- **Supersedes:** none

### rr-tester-rule-dist-2 — DIST-13 names the "Relay changed" row

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** partly superseded by rr-dist13-relay-row-1
- **Question:** The first review of the docs PR found that DIST-13's list of required fixes left out the defect that started the gate: a build could meet all three listed fixes while its "Relay changed" row still read as one address. Add a clause?
- **Decision:** Yes. DIST-13's list of required fixes gains one clause, approved by name: the Relay changed row must show both the old and the new address. Nothing else in DIST-13 changes.
- **Why:** The reason the arbiter put to the operator: that row was the defect the rule was made for. The operator gave none of their own.
- **Supersedes:** rr-tester-rule-dist-1 (in part: the list of fixes the condition names)

### rr-tester-rule-dist-1 — the outside-tester rule goes on the outside-distribution list

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** partly superseded by rr-tester-rule-dist-2
- **Question:** Where does the outside-tester rule (rr-relay-row-gate-1, narrowed by rr-relay-row-gate-2) go in the release plan, and is its text approved by name? Gate BETA covers the internal beta and is done only when every item on it is met, so an item there would become a condition for closing the internal beta.
- **Decision:** It goes on the list for outside distribution, as DIST-13, after DIST-12. Its text was approved by name and lands word for word: the approval-screen fixes and a real-phone VoiceOver check before any outside tester gets a build, an explicit statement that it does not hold back Gate BETA, and the caveats for an internal tester's build.
- **Why:** The reason the arbiter put to the operator: Gate BETA's list closes the internal gate, and this rule is a condition on what outside testers get. The operator gave none of their own.
- **Supersedes:** rr-relay-row-gate-1 (in part: the list it is recorded in)

### rr-hold-4 — the onboarding hold ends without the relay door

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The relay's submission door ran in its own-key form, but still needed a per-source cap, a memory answer, a security review and measurements on a live relay, none of them sized. When does the hold on outside onboarding (owed t13/83) end?
- **Decision:** It ends without the door: once the phone's first slice and the join path with its by-hand copy have shipped. The door continues as its own track and does not gate onboarding. The separate gate on outside testers (DIST-13) is not changed.
- **Why:** The reason the arbiter put to the operator: the door's remaining work was unsized. The cost stated with it: an outside tester makes one by-hand copy for each machine they add until the door lands. The operator gave no reason of their own.
- **Supersedes:** rr-hold-3; rr-join-q3-1 (in part: the end point); rr-compose-q8-3 (in part: the end point)

### rr-join-r2-flood-1 — a per-source connection cap in the transport

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** At the relay's submission door, a few idle connections with no credential can hold every slot, so a real joiner is refused, and a shorter deadline does not help. Should one source's share of connections be capped?
- **Decision:** Yes, in the transport: refuse before the handshake, by validated source address, counting live connections only and keeping nothing after they close. The cap also covers the coordinator endpoint that relay boxes run today (owed t9/43). It applies to direct paths only. A direction for the door's build; its size is not yet known.
- **Why:** The reason the arbiter put to the operator: it answers a flood measured on one machine at its first step, and it fixes the existing coordinator endpoint too. Many source addresses still defeat it. The operator gave no reason of their own.
- **Supersedes:** none

### rr-relay-row-gate-2 — internal testers may get a build with a caveat

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Does the approval-screen gate (rr-relay-row-gate-1) also hold back internal testers the operator chooses to onboard?
- **Decision:** No. It gates outside testers only. An internal tester may get a build without the fix, and that build's tester notes state the defect as a caveat. Onboarding internal testers is not urgent.
- **Why:** An internal tester the operator chooses can work around a stated caveat.
- **Supersedes:** none

### rr-relay-row-gate-1 — outside-tester builds need the approval-screen fix

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** partly superseded by rr-tester-rule-dist-1
- **Question:** The phone's approval screen cut real relay addresses in the middle, and its "Relay changed" row hid the new address. This had been on `main` since July, and a fix was in progress. Should that fix be a recorded condition before any build reaches an outside tester?
- **Decision:** Yes. It is recorded as a Gate BETA condition: no build reaches an outside tester unless it holds the fix. The operator's own upload is not affected.
- **Why:** The reason the arbiter put to the operator: a person approves a relay change from that screen, and as built it did not show the new address. The operator gave none of their own.
- **Supersedes:** none

### rr-t9-38-timing-1 — one investigator session this week for t9/38

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** When should the cause of the Windows CI runner's temp-folder growth (owed t9/38) be diagnosed?
- **Decision:** This week, by one small investigator session. It reproduces the growth on a Windows machine and reports the cause and a proposed fix. The fix is a separate decision.
- **Why:** The reason the arbiter put to the operator: the growth will refill the runner's disk, and its cause is unknown. The operator gave none of their own.
- **Supersedes:** none

### rr-saga-stopgap-1 — no stopgap for the runner's temp-folder growth

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The Windows CI runner's temp folder (owed t9/38) will refill its disk. Which stopgap should run until the cause is fixed: a scheduled cleanup on the runner, a CI-side temp folder, both, or none?
- **Decision:** None. No scheduled cleanup and no CI change, as long as the cause is tracked and investigated.
- **Why:** The disk had taken a long time to fill, so tracking and investigating the cause was enough.
- **Supersedes:** none

### rr-heavy-lock-2 — the seed rides t9/37's commit

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Where does the recovered proptest seed from the mac-dev timing failures go, and what is owed t9/37's Blocking line?
- **Decision:** The seed is committed by the docs lane that files t9/37, in the same commit as the item. The seed file is test data, and the relay-door builder's scope does not reach that crate. The message says the case failed once under heavy load and passed when replayed alone. t9/37's Blocking line stays undetermined until each failing test has been re-run inside the lock and read, because the factor failures are in two-factor session code, where a real race would be a security question. That condition was met the same evening: the five tests passed five times out of five inside the lock at low load, and the arbiter then set the line to "No" in its default form, reading the factor failures in the code as the helper call outrunning the product's own 2 s timeout under heavy load (fail-closed; a reading, not proved by a run under load). It is to be put to the operator with owed t8/08's line.
- **Why:** A test-data line belongs with the item that explains it, and load could not yet be told apart from a race.
- **Supersedes:** none

### rr-heavy-lock-1 — conditions on the mac-dev lock rule

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The coordinator ruled that, for the rest of the wave, every heavy local command on mac-dev (gates, crate-wide test runs, discrimination and mutation runs, simulator tests, pushes) runs inside one lock. What does that mean for proofs already run outside it, and for the proptest seed that was reverted?
- **Decision:** A discrimination proof run outside the lock counts only if its record shows the predicted assertion fired, with its control green; any other proof is re-run inside the lock before it is cited. Gate passes already obtained stand. The reverted seed is recovered if it still exists, or owed t9/37 says it is lost. No proptest regression file is reverted or deleted again without the coordinator's word.
- **Why:** Heavy load makes timing tests fail, not pass, so a green run stands but a red one under load proves nothing by itself.
- **Supersedes:** none

### rr-fragment-mayedit-2 — the relay-door builder adds its own fragment

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Where do the rows go for rulings made after lane E's fragment closed, and may the relay-door builder add a ledger fragment of its own?
- **Decision:** Each id's row rides the PR that carries its change: the seat join builder, the phone composer, the relay-door builder and the design branches each carry their own. The relay-door builder may add exactly one fragment, named for its branch, for its own rulings, on the same terms as the others: paraphrase only, and the arbiter sweeps it before its commit. Process rows go to the next docs lane.
- **Why:** Ledger rule 6: an entry rides the PR that carries the ruling's change.
- **Supersedes:** none

### rr-flip-list-1 — security-relevant rows are re-read before the public flip

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Lane E's fragment (the rulings of 2026-11-11 to 2026-11-15) holds rows that state security-relevant design facts. What happens to them before the repository is made public?
- **Decision:** Each such row is re-read before the repository is made public.
- **Why:** A row that is fine in a private repository can disclose too much in a public one.
- **Supersedes:** none
