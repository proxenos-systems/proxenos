| Id | Date | Decision |
|---|---|---|
| rr-k1-coordinator-gate-1 | 2026-11-29 | Arbiter, provisional pending the pull request's review: a coordinator client checks that its coordinator is a member at this instant before every dial and request, parks while it is not, and dials again when a later snapshot names it; a live coordinator session whose selected path transits a relay outside the ceiling is closed as relay-deauthorized and redialed; no source filter stands in front of the snapshot install gate, so a valid newer snapshot carried by a removed coordinator still installs; a directory listing from a non-member is dropped, and a non-member static coordinator's session and directory slice are pruned. [§](#rr-k1-coordinator-gate-1--what-stops-a-removed-coordinators-client) |
| rr-k1-lapse-handling-1 | 2026-11-28 | Operator: a mesh member whose certificate lapses after its snapshot installed is out at its expiry instant, with no clock-skew tolerance and the instant itself still in window; each lapse is logged, a warning per lapsed member and an error when every other member has lapsed; a lapsed member's connections close as revoked, the existing close code, with nothing added to an append-only set. [§](#rr-k1-lapse-handling-1--how-a-lapsed-members-membership-ends) |

### rr-k1-lapse-handling-1 — how a lapsed member's membership ends

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the options recommended to them
- **Status:** in force
- **Question:** Mesh membership was read from the installed snapshot without the clock, so a member whose certificate lapsed after the install stayed a member until a newer snapshot installed (`future/0120`). For the fix: is a lapse reported, and how; does the expiry allow for clock skew; and with which close code does a lapsed member's connection end?
- **Decision:** A lapse is logged: a warning for each lapsed member and an error when every other member has lapsed, log only; a warning before a certificate lapses is not built here. The expiry allows no clock skew, and the expiry instant is still in window. A lapsed member's connections close as revoked, with the existing close code and reason; nothing is added to an append-only set.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them: an advance warning needs a lead time with no measurement behind it, so it is filed as its own owed item; with no tolerance one predicate serves the install, the admission, the sweep and the agent tenant, and no number has to be measured; an expiry is a loss of membership, which the agent tenant already closes as revoked, so the close adds nothing new.
- **Supersedes:** none

### rr-k1-coordinator-gate-1 — what stops a removed coordinator's client

- **Date:** 2026-11-29
- **Decided by:** arbiter
- **Status:** provisional, pending the pull request's review
- **Question:** A static coordinator client was spawned once and never checked membership again, so a seat kept fetching from a coordinator a snapshot had removed, re-fed it the installed snapshot and kept the connection open (owed t13/92). What stops it, what happens when the coordinator's live path runs through a relay the seat no longer permits, and does the seat still take a snapshot such a coordinator carries?
- **Decision:** (i) A coordinator client checks that its coordinator is a member at this instant before every dial and every request, parks while it is not, and dials again when a later snapshot names it. (ii) A live coordinator session whose selected path transits a relay outside the ceiling is closed as relay-deauthorized and redialed. (iii) No source filter stands in front of the snapshot install gate: every source feeds the one gate, as the invariant says, so a valid newer snapshot carried by a removed coordinator still installs. (iv) A directory listing from a non-member is dropped, and a non-member static coordinator's session and directory slice are pruned.
- **Why:** A static entry is configuration, so it must stop on removal and come back on re-admission without a restart; derived clients run the same loop. The dial-time relay strip already says that seat traffic to a coordinator must not cross a relay outside the ceiling, and the live-path check holds that for the whole session with the registry sweep's own predicate and close code. A snapshot is root-signed and judged by the gate against the seat's own pinned root, so who carried it changes nothing, while the requests a removed coordinator would receive are what the item names. A listing is advisory but derives dials, and its source is always a coordinator the seat asked.
- **Supersedes:** none
