| Id | Date | Decision |
|---|---|---|
| rr-console-reader-4 | 2026-12-23 | Operator: both halves of `owed/release-readiness/t9/174`, the unbounded console line and the reading that ends at a bad byte, are fixed in one pull request before the first build that goes to an outside tester, with tokio-util's line splitter and a few lines of our own around it. Arbiter: the unbounded line is named in public only with its fix. [§](#rr-console-reader-4--one-bounded-reader-for-a-vm-guests-console) |
| rr-1064-review-2 | 2026-12-24 | Spent. Arbiter: a console line that is not UTF-8 is left out whole, with a notice, on all three hosts, because a bad byte inside a start-value token hid it from the check. Linux and macOS used to stop reading there; Windows loses the readable rest of such a line. |

### rr-console-reader-4 — one bounded reader for a VM guest's console

- **Date:** 2026-12-23
- **Decided by:** operator (the timing, both halves in one pull request, and the few lines of our own); arbiter (what is public when)
- **Status:** in force
- **Question:** proxd read a VM guest's console line by line with no limit on a line, so a guest could make it hold more and more memory. On Linux and macOS a line that is not UTF-8 ended the reading for good (owed release-readiness/t9/174). When is this fixed, and with which reader, given that a hand-written one needs the operator's approval?
- **Decision:** Both halves in one pull request, before the first build that goes to an outside tester. The lines are found, bounded and skipped by tokio-util's `AnyDelimiterCodec`; about 12 lines of our own feed it. A wider reader of our own needs a new question. Until that pull request opens, public text names the bad byte only.
- **Why:** The operator gave no reason. The reasons shown: one guest reaches the proxd that serves every sandbox, and no build is with an outside tester yet. Ours: the library is in use here already and adds no dependency; its usual partner `FramedRead` ends the stream after an error, which would be the same gap again.
- **Supersedes:** none
