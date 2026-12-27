| Id | Date | Decision |
|---|---|---|
| rr-operator-advisory-scan-1 | 2026-12-27 | Operator: the daily advisory check reports every unsound and every unmaintained crate, also one that comes in through another crate, and the row of owed `release-readiness/t9/175` leaves the security posture statement. [§](#rr-operator-advisory-scan-1--the-daily-advisory-check-reports-every-unsound-crate) |
| rr-operator-advisory-close-1 | 2026-12-27 | Operator: owed `release-readiness/t9/175` closes as Fixed with no automatic check that guards its settings; the item says that a test is possible, that none is built, and that a later edit could undo the fix unseen. [§](#rr-operator-advisory-close-1--t9175-closes-without-an-automatic-check) |

### rr-operator-advisory-scan-1 — the daily advisory check reports every unsound crate

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** In the root and `ee/` lockfiles the check reported an unsound crate only when a workspace names that crate itself. Does it report the others too, in all four configurations, and does the row about this gap leave the security posture statement?
- **Decision:** Yes to both. `unsound` and `unmaintained` are "all" in the four `deny.toml` files, and `yanked` is "deny" in `ee/` as it is in the others. The row of `release-readiness/t9/176` stays.
- **Why:** The operator gave no reason. The reasons shown: every such crate is heard of, at the price of more red mornings, each needing a fix or a written acceptance; and a newer cargo-deny would stop reporting unmaintained crates that come in through others.
- **Supersedes:** none

### rr-operator-advisory-close-1 — t9/175 closes without an automatic check

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The fix of t9/175 is settings in the four `deny.toml` files. If one that covers unsound crates is taken out later, the daily check no longer reports those that come in through another crate, and nothing notices. A test with made-up advisories is possible and none is built, and the tracker then keeps an item open until the test is written. Does t9/175 close without it?
- **Decision:** Yes, with those words in the item.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record is the arbiter's: somebody would have to take a line out of one of four short files, and the reason for it stands beside it.
- **Supersedes:** none
