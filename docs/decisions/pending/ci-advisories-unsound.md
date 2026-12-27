| Id | Date | Decision |
|---|---|---|
| rr-operator-advisory-scan-1 | 2026-12-27 | Operator: the daily advisory check reports every unsound and every unmaintained crate, also one that comes in through another crate, and the row of owed `release-readiness/t9/175` leaves the security posture statement. [§](#rr-operator-advisory-scan-1--the-daily-advisory-check-reports-every-unsound-crate) |

### rr-operator-advisory-scan-1 — the daily advisory check reports every unsound crate

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** In the root and `ee/` lockfiles the check reported an unsound crate only when a workspace names that crate itself. Does it report the others too, in all four configurations, and does the row about this gap leave the security posture statement?
- **Decision:** Yes to both. `unsound` and `unmaintained` are "all" in the four `deny.toml` files, and `yanked` is "deny" in `ee/` as it is in the others. The row of `release-readiness/t9/176` stays.
- **Why:** The operator gave no reason. The reasons shown: every such crate is heard of, at the price of more red mornings, each needing a fix or a written acceptance; and a newer cargo-deny would stop reporting unmaintained crates that come in through others.
- **Supersedes:** none
