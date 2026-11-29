| Id | Date | Decision |
|---|---|---|
| rr-k1-lapse-handling-1 | 2026-11-28 | Operator: a mesh member whose certificate lapses after its snapshot installed is out at its expiry instant, with no clock-skew tolerance and the instant itself still in window; each lapse is logged, a warning per lapsed member and an error when every other member has lapsed; a lapsed member's connections close as revoked, the existing close code, with nothing added to an append-only set. [§](#rr-k1-lapse-handling-1--how-a-lapsed-members-membership-ends) |

### rr-k1-lapse-handling-1 — how a lapsed member's membership ends

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the options recommended to them
- **Status:** in force
- **Question:** Mesh membership was read from the installed snapshot without the clock, so a member whose certificate lapsed after the install stayed a member until a newer snapshot installed (`future/0120`). For the fix: is a lapse reported, and how; does the expiry allow for clock skew; and with which close code does a lapsed member's connection end?
- **Decision:** A lapse is logged: a warning for each lapsed member and an error when every other member has lapsed, log only; a warning before a certificate lapses is not built here. The expiry allows no clock skew, and the expiry instant is still in window. A lapsed member's connections close as revoked, with the existing close code and reason; nothing is added to an append-only set.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them: an advance warning needs a lead time with no measurement behind it, so it is filed as its own owed item; with no tolerance one predicate serves the install, the admission, the sweep and the agent tenant, and no number has to be measured; an expiry is a loss of membership, which the agent tenant already closes as revoked, so the close adds nothing new.
- **Supersedes:** none
