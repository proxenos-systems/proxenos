| Id | Date | Decision |
|---|---|---|
| rr-entitlementd-debian-image-1 | 2026-12-22 | Operator: the entitlement server's image moves to a current Debian image now, in a pull request of its own. [§](#rr-entitlementd-debian-image-1--the-entitlement-servers-image-moves-to-a-current-debian-image-now) |

### rr-entitlementd-debian-image-1 — the entitlement server's image moves to a current Debian image now

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The guests' Debian image moves to a current one in the pull request of their kernels' update. The entitlement server's image starts from the same older one. Is that kept as an owed item with a gate, or does the server's image move now?
- **Decision:** Now, in a small pull request of its own, after one local build and test start.
- **Why:** The operator asked why it should wait. Facts at the time: 33 of the older image's 78 packages were older than Debian's of that day, the C library among them, and the build upgrades only two OpenSSL packages.
- **Supersedes:** none
