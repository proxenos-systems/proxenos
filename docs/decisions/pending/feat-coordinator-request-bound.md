| Id | Date | Decision |
|---|---|---|
| rr-operator-3469-2 | 2026-12-29 | Operator: a request to a coordinator holds at most 2 KiB beside the bytes of the member list it publishes; a larger one ends the connection without an answer. [§](#rr-operator-3469-2--the-largest-request-to-a-coordinator) |

### rr-operator-3469-2 — the largest request to a coordinator

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** May a coordinator, on a relay or on a seat that serves its own mesh, refuse a request that holds more than 2 KiB beside the bytes of a member list, known that a machine whose own directory entry is larger than that then loses the connection each time it sends the entry, where it heard a refusal before?
- **Decision:** Yes, that number, and the connection ends without an answer, as it does with a request that cannot be read.
- **Why:** The largest request that is accepted beside a list is a machine's own directory entry of at most 1,024 bytes. Twice that lets an entry that is a little too large still hear why it is refused.
- **Supersedes:** rr-t13-165-limit-1 (in part: an entry that takes its request over 2 KiB is not refused in words, the connection ends; up to that the refusal and its words stand)
