| Id | Date | Decision |
|---|---|---|
| rr-operator-3725 | 2026-12-31 | Spent. Operator: approved the wording of the two sentences in `docs/architecture/invariants.md` and of the short line in `.claude/rules/mesh.md` that carry rr-operator-3724. The admission sentence says "before any application byte is read" now; the rule does not change. |
| rr-operator-3724 | 2026-12-31 | Operator: until the admission hook has let a peer in, its mesh connection has room for 64 KiB of unread data and one stream both ways; then 32 MiB and 100 streams, as before. [§](#rr-operator-3724--a-peer-starts-with-64-kib-and-one-stream) |

### rr-operator-3724 — a peer starts with 64 KiB and one stream

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** Which limits does a mesh connection have before the admission hook has let its peer in?
- **Decision:** 64 KiB that the peer has sent and nobody has read yet, and one stream both ways. Once the peer is let in: 32 MiB and 100 streams, as before. A hosted relay's coordinator and the snapshot door keep the limits they bind with.
- **Why:** The operator accepted the recommendation. The reasons shown with it: an honest machine sends about 12 KB in that time, so 64 KiB leaves room, and one stream is the smallest number that works. Shown as its price: of two requests sent at the same moment on a new connection, the second can wait one round trip, once.
- **Supersedes:** none
