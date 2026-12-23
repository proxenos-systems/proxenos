| Id | Date | Decision |
|---|---|---|
| rr-nonce-log-4 | 2026-12-23 | Operator: `owed/release-readiness/t9/172` is fixed before the first build that goes to an outside tester, and proxd may leave a console line out of its log when the line holds one of proxd's own two start-value tokens, saying that it did. Arbiter: the item, the fix and its tests are published in one pull request, and the changelog says that logs written before are not cleaned. [§](#rr-nonce-log-4--a-vm-guests-start-line-stays-out-of-proxds-log) |

### rr-nonce-log-4 — a VM guest's start line stays out of proxd's log

- **Date:** 2026-12-23
- **Decided by:** operator (the timing, and that a line may be left out); arbiter (one pull request, the changelog's words, and the reasons below)
- **Status:** in force
- **Question:** On the VM tiers proxd logged the guest's kernel command line, which carries a sandbox's literal environment values and its control nonce (owed release-readiness/t9/172). When is it fixed, and may proxd drop a console line from its log to do it?
- **Decision:** Before the first build that goes to an outside tester. proxd may leave out a console line that holds one of its own two start-value tokens, and logs a notice in its place. The item, the fix and its tests are published in one pull request, and the changelog says that logs written before are not cleaned.
- **Why:** A plain environment value can be one that its user would not want in a log, and proxd's log is often kept, by the systemd journal on Linux or in a file on a Mac, where a user may share it. The nonce is used up at the guest's first hello, so no way in is known, and no build is with an outside tester yet: that is why the first such build is the limit and nothing earlier waits. Leaving out the whole line needs no reader of its format, and also covers a cut or an escaped value. One pull request, so that the gap and its fix are read together.
- **Supersedes:** none
