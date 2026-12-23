| Id | Date | Decision |
|---|---|---|
| rr-t9-170-absent-1 | 2026-12-22 | Arbiter: in proxd's check of its trusted files on Windows, a file whose security read fails with "file not found" (code 2) is absent; every other error refuses the start. [§](#rr-t9-170-absent-1--which-error-means-that-a-trusted-file-is-gone) |
| rr-t9-170-absent-2 | 2026-12-22 | Arbiter: in proxd's check of its trusted files on Windows, only `state.db-wal` and `state.db-shm` may be found absent after the first look, and only when both the security read and a second look say "file not found" (code 2). [§](#rr-t9-170-absent-2--which-trusted-files-may-be-found-gone-after-the-first-look) |
| rr-posture-0309-link-1 | 2026-12-22 | Operator: the security posture statement's row for `future/0309` also says that the check of the store's files judges a link itself, not the file behind it. [§](#rr-posture-0309-link-1--a-link-in-the-stores-folder-named-in-the-posture-statement) |
| rr-custody-second-look-1 | 2026-12-22 | Operator: the architecture invariants state the rule for a store file that goes away during proxd's check on Windows, and that this check judges a junction itself. [§](#rr-custody-second-look-1--the-second-look-written-into-the-invariants) |
| rr-posture-t9-171-1 | 2026-12-22 | Operator: owed release-readiness/t9/171 does not hold the release, and the security posture statement gets a row for it. [§](#rr-posture-t9-171-1--a-drive-that-drops-out-during-the-check-of-the-trusted-files) |

### rr-t9-170-absent-1 — which error means that a trusted file is gone

- **Date:** 2026-12-22
- **Decided by:** arbiter
- **Status:** superseded by rr-t9-170-absent-2
- **Question:** On Windows proxd first looks at each file in the state folder that it trusts and then reads who may write to it. A file that goes away between the two steps ended the start (owed release-readiness/t9/170). Which failures of the read may count as "the file is absent"?
- **Decision:** Only Windows' error 2, "file not found". Path not found, access denied, a drive or share that was not found, and every other error refuse the start. There is no second look at the name.
- **Why:** An absent file has nothing to check. The broader "not found" of the standard library also covers errors that do not say that the file is gone, and with them a file that is there could be skipped unchecked. A second look would not close the gap: a file that appears right after it is still not checked.
- **Supersedes:** none

### rr-t9-170-absent-2 — which trusted files may be found gone after the first look

- **Date:** 2026-12-22
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Under rr-t9-170-absent-1 any of the five trusted files was absent when the read of its security said "file not found". Can that be said of a name that is still there, and which files need the exception at all?
- **Decision:** Only `state.db-wal` and `state.db-shm` may be found absent after the first look, and only when the read says code 2 and a second look at the name, which does not follow a link, says code 2 too. In every other case the read's own error refuses the start. `state.db`, `state.db-journal` and `config.toml` refuse as they did before this change.
- **Why:** SQLite removes those two when the last connection to the store closes, so only they need the exception. The read could give code 2 for a name that is still there, and what Windows answers for each kind of link and for long paths was not measured. The second look makes the skip depend on the name being gone. The cost: a start fails once, as before, when one of the two goes away and comes back between the looks, or when `state.db-journal` goes away.
- **Supersedes:** rr-t9-170-absent-1

### rr-posture-0309-link-1 — a link in the store's folder named in the posture statement

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The row for `future/0309` names two gaps in how proxd checks its trusted files on Windows. While fixing owed release-readiness/t9/170 a third was measured: the check of the store's files looks at a link itself, and not at the file behind it. Name it in the row, and in which words?
- **Decision:** Name it, in the words put to the operator. The row's reason, its table and the count stay.
- **Why:** The operator approved the recommended words and gave no reasons of their own. The reason put to them: without the clause the row would leave out a gap that is known.
- **Supersedes:** none

### rr-custody-second-look-1 — the second look written into the invariants

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The invariants said only that "not found" is absent. Since rr-t9-170-absent-2 the check of the store's files on Windows holds a narrower rule for a file that goes away after the first look, and it reads by name, so that it judges a junction and not what it leads to. Write both into the invariants, and in which words?
- **Decision:** Yes, two sentences after "Only NotFound is absent.", in the words put to the operator. The line in CLAUDE.md stays as it is.
- **Why:** The operator approved the recommended words and gave no reasons of their own. The reason put to them: the code already does this, and a changed rule has to stand in full in that file.
- **Supersedes:** none

### rr-posture-t9-171-1 — a drive that drops out during the check of the trusted files

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** On Windows the first look at each trusted file skips the file on every kind of "not found", also when its drive or share is gone for a moment. The review of #1032 found it; it is older than that change. Does the item hold the release, and does the security posture statement name it?
- **Decision:** It does not hold the release. The statement gets a row under faults and races, in the words put to the operator, and the count of that table goes up by one.
- **Why:** The operator approved the recommendation and gave no reasons of their own. The reason put to them: it needs a drive or share that fails and comes back within one check of a start, and a file that another account can write in a folder that has just passed its own check.
- **Supersedes:** none
