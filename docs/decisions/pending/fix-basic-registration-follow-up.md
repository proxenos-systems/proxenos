| Id | Date | Decision |
|---|---|---|
| rr-operator-3138 | 2026-12-27 | Operator: ADR 0028 rule 6 says when a paid row counts as active, and the `hex` library replaces the entitlement service's two shared hex functions. [§](#rr-operator-3138--the-active-paid-row-and-the-hex-library) |

### rr-operator-3138 — the active paid row and the hex library

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** Two points were left open when the free relay registration was built (release-readiness T8.5). (1) ADR 0028 rule 6 calls a free registration for a root with "an active paid row" a no-op, and the code asks whether this server would give the root a paid voucher now. (2) The service's own hex reader for requests takes "+4" for "04".
- **Decision:** (1) The code stays, and rule 6 says that a paid row counts as active where the server gives it a paid voucher. (2) The service's two shared hand-written hex functions, the writer and the reader for requests, are replaced by the `hex` library. The reader of the issuer key file is a separate one and is not part of this. Putting it on a server is decided apart.
- **Why:** What was shown: the two readings in (1) differ only for a row this server does not honour, such as one of Apple's test purchases on the production server; by the letter of the rule such a mesh would get neither paid nor free relays. In (2) nobody gains by the other spelling, and a one-time number still works once; the library is in the lock file already, through other packages. The other way was one more check in the hand-written functions.
- **Supersedes:** none
