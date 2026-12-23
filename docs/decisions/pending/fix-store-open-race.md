| Id | Date | Decision |
|---|---|---|
| rr-t9-170-absent-1 | 2026-12-22 | Arbiter: in proxd's check of its trusted files on Windows, a file whose security read fails with "file not found" (code 2) is absent; every other error refuses the start. [§](#rr-t9-170-absent-1--which-error-means-that-a-trusted-file-is-gone) |

### rr-t9-170-absent-1 — which error means that a trusted file is gone

- **Date:** 2026-12-22
- **Decided by:** arbiter
- **Status:** in force
- **Question:** On Windows proxd first looks at each file in the state folder that it trusts and then reads who may write to it. A file that goes away between the two steps ended the start (owed release-readiness/t9/170). Which failures of the read may count as "the file is absent"?
- **Decision:** Only Windows' error 2, "file not found". Path not found, access denied, a drive or share that was not found, and every other error refuse the start. There is no second look at the name.
- **Why:** An absent file has nothing to check. The broader "not found" of the standard library also covers errors that do not say that the file is gone, and with them a file that is there could be skipped unchecked. A second look would not close the gap: a file that appears right after it is still not checked.
- **Supersedes:** none
