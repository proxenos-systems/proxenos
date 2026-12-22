| Id | Date | Decision |
|---|---|---|
| rr-agora-journal-lines-1 | 2026-12-21 | Operator: agora's journal leaves out only the library error lines a stranger can cause at will, told apart by target and field name; the accept failure's line stays. [§](#rr-agora-journal-lines-1--which-library-error-lines-agoras-journal-leaves-out) |

### rr-agora-journal-lines-1 — which library error lines agora's journal leaves out

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** Anyone who can reach a relay can make iroh and iroh-relay write error lines, and enough of them could meet the system journal's rate limit and drop agora's own lines. Leave out only those lines, leave out everything the three targets that carry them write, or change nothing?
- **Decision:** Leave out only the lines a stranger can cause, told apart by target and field name and never by message text. One rare line about a panicked task shares a target with them and goes too.
- **Why:** The arbiter recommended it because leaving out the whole targets would also hide the line that tells an operator the box is out of file descriptors. An operator no longer sees a client's failed TLS handshake in the journal; iroh-relay still counts it.
- **Supersedes:** none
