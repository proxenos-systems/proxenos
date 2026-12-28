| Id | Date | Decision |
|---|---|---|
| rr-entitlement-delete-3 | 2026-12-21 | Operator: a `root delete` that takes another mesh's ended row also takes the purchase's count of moves between meshes, which then starts at zero; accepted and documented, no code. [§](#rr-entitlement-delete-3--the-move-count-goes-with-the-row) |
| rr-posture-t6-06-1 | 2026-12-21 | Operator: owed `t6/06`, a Windows VM that a failed create may leave running untracked, is accepted as a known risk and named in the security posture statement; the item stays open. [§](#rr-posture-t6-06-1--a-windows-vm-left-by-a-failed-create) |
| rr-ios-storekit-check-1 | 2026-12-21 | Operator: one check by hand in Apple's sandbox, on a real device, is required before LLM Root's first App Store release: a new buyer sees the free-period words and a buyer who has used the free period does not (owed t14/04, line 2). [§](#rr-ios-storekit-check-1--one-check-by-hand-in-apples-sandbox) |
| rr-t13-10-gate-1 | 2026-12-21 | Operator: owed t13/10, a shutdown abort that skips the session teardown, stays after 1.0, with its sentence on what is still reachable corrected: a user-bound grant whose mint the abort interrupted stays usable by its owner. [§](#rr-t13-10-gate-1--t1310-stays-after-10-with-its-sentence-corrected) |
| rr-ci-bundle-caches-1 | 2026-12-21 | Operator: the caches restored by the jobs that feed `ci.yml`'s attested bundles are fixed after 1.0 (owed t9/155). [§](#rr-ci-bundle-caches-1--ciymls-attested-bundles-and-their-caches) |
| rr-release-wiring-no-check-1 | 2026-12-21 | Operator: owed t9/18 and t9/141 close as Fixed with no automatic check on the workflow edits; each item says that a later edit could undo its fix. [§](#rr-release-wiring-no-check-1--two-workflow-fixes-close-without-a-check) |
| rr-997-delta1-triage-1 | 2026-12-21 | Spent. Arbiter: the four findings of the pull request's delta review are declined there. Three are true, are test code only and cannot make a wrong result pass, so they join the owed item on the fixed sleeps (t13/177); the fourth is not true. |
| rr-997-review1-triage-1 | 2026-12-21 | Spent. Arbiter: of the pull request's first review, the live tests' wait for the guest's handshake becomes a poll with one deadline, the new Firecracker test reports a missing handshake as a result, and the tracker texts it names are corrected in the docs change; the other fixed 3 s sleeps go into one owed item (t13/177). |
| rr-fc-cgroup-flake-1 | 2026-12-21 | Spent. Arbiter: the timeout while systemd places a micro-VM's process in its cgroup, seen once in CI, gets one owed item (t11/13), written by reading first, with no longer wait and no retry proposed as the fix. |
| rr-ios-t1374-close-1 | 2026-12-21 | Spent. Arbiter: owed t13/74 closes as Fixed with its two StoreKitTest pins left out, because Apple's test session does not work on the simulator the tests run on. The close line names the three lines no test covers, and a new owed item (t14/04) holds those pins and one check by hand. |

### rr-entitlement-delete-3 — the move count goes with the row

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** A purchase may move between meshes three times in one paid period, and the count is held on its current row. Under rr-entitlement-delete-2 another mesh's row that is marked inactive goes with a deletion request without the second flag, and the count goes with it. Accept that and say so, or ask for the flag for every current row?
- **Decision:** Accept it, with a sentence in the service's README and no code. When the purchase is presented again, Apple is asked whether it is live, and the count starts at zero.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record is the arbiter's: it takes a deletion that an operator carried out, it allows at most three more moves in one paid period, and the other choice would refuse ordinary requests.
- **Supersedes:** none

### rr-posture-t6-06-1 — a Windows VM left by a failed create

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** partly superseded by rr-posture-rows-17
- **Question:** The security posture statement names every open item of its kind that is accepted rather than fixed. When a create on Windows fails and the stops asked for after it fail too, the VM may keep running untracked until the helper restarts, and if the daemon ends before such a VM is confirmed stopped, its harness image is released (owed t6/06, read from the code and not reproduced). A failed create alone can also leave a VM that was made and never started. Fix it first, or accept it and name it?
- **Decision:** Accept it and name it, in place of the t6/04 row, which goes because that item is fixed. The item stays open.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record is the arbiter's: a VM is left running only when a create fails and its stops fail or are cut short as well, no exec reaches a VM that a failed create left, and a running one's worker still blocks a second attach by its own exclusive open of the image.
- **Supersedes:** none

### rr-ios-storekit-check-1 — one check by hand in Apple's sandbox

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3109
- **Question:** LLM Root shows its free-period line only once the App Store has said this buyer can get the free period. Tests pin who sees the words for each answer, but three lines that touch StoreKit have no test, because Apple's test session does not work on the simulator the tests run on (owed t14/04). Is a check by hand on a real device in Apple's sandbox required before the first App Store release?
- **Decision:** Yes, one check: a new buyer sees the words, and a buyer who has used the free period does not. The missing automatic tests do not hold a release.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record is the arbiter's: the check covers the untested lines, and no release then waits on Apple's simulator.
- **Supersedes:** none

### rr-t13-10-gate-1 — t13/10 stays after 1.0, with its sentence corrected

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t13/10 was put after 1.0 on the words that no authority is reachable after the restart through what the shutdown abort leaves. Reading the code showed an exception: a user-bound grant whose mint the abort interrupted stays live, its owner can use it until it expires or is revoked, and the audit log never shows it being issued. Does the item stay after 1.0?
- **Decision:** Yes, with the sentence corrected in the item.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The item's reason: the grant gives nobody new authority, since its owner asked for it through a session that could issue it; what is missing is the audit row.
- **Supersedes:** rr-owed-bulk-1117-1 (in part: the sentence it ruled on for t13/10)

### rr-ci-bundle-caches-1 — ci.yml's attested bundles and their caches

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** The release workflow restores no cache since #1002. In `ci.yml`, the three jobs that build and attest the proxd bundles, and the jobs that feed them, still restore caches (owed t9/155). `selfhost update --from latest` installs those bundles on seats. When must that be fixed?
- **Decision:** After 1.0.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record is the arbiter's: planting a cache entry takes code that already ran in a job on `main`, and these bundles are not the release files. The operator was first asked without the fact that seats install them, was then told it, and kept the answer.
- **Supersedes:** none

### rr-release-wiring-no-check-1 — two workflow fixes close without a check

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** #1002 stopped the release jobs from restoring caches (owed t9/18) and made them take each other's files by artifact id (owed t9/141). A check could guard both edits, as new rows in the hand-written `scripts/ci-gate-table.py` or through an outside workflow linter, which would be a new CI dependency. The tracker's rule keeps an item Owed when a test could pin its fix and none does. Add a check, keep the items Owed, or close them without one?
- **Decision:** Close them without one, and say in each item that a later edit could undo the fix. This departs from the tracker's rule for these two items only.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record is the arbiter's: the check would widen a hand-written reader of workflow text, and what the edits do was read in the files or measured in a run.
- **Supersedes:** none
