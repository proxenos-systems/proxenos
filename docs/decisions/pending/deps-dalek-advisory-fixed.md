| Id | Date | Decision |
|---|---|---|
| rr-operator-3628 | 2026-12-30 | Operator: the accepted risk RUSTSEC-2026-0620 (`curve25519-dalek`) ends: the three ignores and its row on the security page go, the version guards stay. [§](#rr-operator-3628--the-accepted-risk-of-rustsec-2026-0620-ends) |

### rr-operator-3628 — the accepted risk of RUSTSEC-2026-0620 ends

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** The advisory now names `curve25519-dalek` 4.1.4 as fixed, which was the trigger to look at this accepted risk again; every `Cargo.lock` that holds the crate has 4.1.4 or 5.1.0. May the three ignores (root, `ee/`, `ios/mesh-cert-ffi`) and the row on the security page go? And do the four version guards in `[bans]` stay, with corrected comments, or go with them?
- **Decision:** The ignores and the row go. The guards stay.
- **Why:** The operator gave no reason of their own; shown was this. An ignore is keyed by the advisory's number, so if it stayed it would also hide an affected version that comes in later. CI's check on a pull request reads `bans`, not `advisories`: with the guards it refuses such a version, without them only the daily check would report it, after the merge.
- **Supersedes:** rr-advisories-dispositions-1 (in part: the acceptance of RUSTSEC-2026-0620; its version guard stays); rr-posture-rows-17 (in part: the row for owed t9/142)
