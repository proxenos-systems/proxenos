| Id | Date | Decision |
|---|---|---|
| rr-t7-06-readonly-gate-1 | 2026-12-26 | Operator: read-only folders on the Linux micro-VM tier (owed t7/06) come before the first public release; until now the item had no gate. [§](#rr-t7-06-readonly-gate-1--read-only-folders-on-the-linux-micro-vm-tier-come-before-the-first-public-release) |

### rr-t7-06-readonly-gate-1 — read-only folders on the Linux micro-VM tier come before the first public release

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** in force
- **Question:** The Linux micro-VM tier refuses a folder that is to be shared read-only (owed release-readiness/t7/06), while macOS and Windows serve one. The item stood at "after 1.0". Does it stay there?
- **Decision:** No. Serving a read-only folder there is a condition of the first public release, in a PR of its own.
- **Why:** The operator gave no reason. The reasons shown: macOS and Windows serve one, no recipe of ours needs it today, and the work is smaller than first thought, one PR with a security review.
- **Supersedes:** rr-owed-bulk-1117-1 (in part: t7/06 alone)
