| Id | Date | Decision |
|---|---|---|
| rr-t9-170-absent-1 | 2026-12-22 | Arbiter: in proxd's check of its trusted files on Windows, a file whose security read fails with "file not found" (code 2) is absent; every other error refuses the start. [§](#rr-t9-170-absent-1--which-error-means-that-a-trusted-file-is-gone) |
| rr-t9-170-absent-2 | 2026-12-22 | Arbiter: in proxd's check of its trusted files on Windows, only `state.db-wal` and `state.db-shm` may be found absent after the first look, and only when both the security read and a second look say "file not found" (code 2). [§](#rr-t9-170-absent-2--which-trusted-files-may-be-found-gone-after-the-first-look) |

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
