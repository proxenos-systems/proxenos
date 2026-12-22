| Id | Date | Decision |
|---|---|---|
| rr-windows-test-temp-2 | 2026-12-21 | Operator: the Windows lane uploads nextest's JUnit report, downloadable from the public repository for 14 days (owed t9/150). [§](#rr-windows-test-temp-2--the-windows-lanes-junit-report-is-uploaded) |
| rr-windows-test-temp-1 | 2026-12-21 | Operator: until owed t13/156 is fixed, the self-hosted Windows lane's tests keep their temp files in a folder inside the build folder that Defender skips, as a named mask. It ends rr-saga-stopgap-1's "no CI change". [§](#rr-windows-test-temp-1--the-windows-lanes-test-temp-files-as-a-named-mask) |

### rr-windows-test-temp-2 — the Windows lane's JUnit report is uploaded

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** When a Windows test fails its first try and passes the retry, the job log keeps nothing of the failure (owed t9/150). nextest's JUnit report does. Should the lane upload it, given that test output then becomes downloadable from a public repository?
- **Decision:** Yes, kept for 14 days.
- **Why:** The operator approved it as asked and gave no further reason. The plan's reason: without it, the mask of rr-windows-test-temp-1 could make that failure rarer and leave nothing to read when it returns.
- **Supersedes:** none

### rr-windows-test-temp-1 — the Windows lane's test temp files, as a named mask

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** partly superseded by rr-join-record-place-1
- **Question:** On the self-hosted Windows runner, join tests fail a try now and then. A probe there showed the rename over a freshly hard-linked file being refused only while Defender scanned the folder; that the tests fail for the same reason is inferred. Should CI move its tests' temp files into the build folder, which Defender already skips, before the product is fixed?
- **Decision:** Yes, as a mask named as one, until the fix for owed t13/156 lands. The item stays open. The step empties the folder before each run; nothing on the machine changes and no exclusion is added.
- **Why:** The operator approved it as asked and gave no further reason. The question said what it widens: files that tests write go unscanned too, on a runner whose repository is now public, and the runner document's older condition for the exclusion no longer holds. Four of the fourteen Windows lanes counted late that day had passed only on a retry, some of them on join tests.
- **Supersedes:** rr-saga-stopgap-1 (in part: its "no CI change"; its "no scheduled cleanup" stands)
