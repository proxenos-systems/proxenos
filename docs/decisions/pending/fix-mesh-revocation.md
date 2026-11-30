| Id | Date | Decision |
|---|---|---|
| rr-891-delta1-1 | 2026-11-30 | Operator, with the arbiter's triage of PR #891's delta review: when this seat is no longer a member at its own clock (its certificate lapsed, or a newer set no longer binds it), the closes its sweep already makes read `revoked`, a membership loss, never `grant-revoked`, which stays grant omission's; the seat itself closes only ssh connections holding an admission and agent connections holding a recorded key; the closed byzantion/phase-3 contract gains a second dated errata block beside its unedited clauses, and future/0120 states that an own-lapse envelope refusal's audit row does not name its cause; a second delta review follows the push. [§](#rr-891-delta1-1--pr-891s-delta-review-triaged) |
| rr-891-review1-triage-1 | 2026-11-29 | Arbiter, with the operator's picks on five findings: the first review's fixes are one commit (the backoff follows the refusal that closed the session; one relay-transit predicate and one bootstrap-window membership rule, no behaviour change; the clock proptest's wording; future/0120's agora clause); the relay check before a session's first request is unchanged and a new owed item that blocks the release measures it on a real mesh (t13/118); the closed gortyn/phase-4 texts are left; three findings are declined, and pushed history is not rewritten for a missing trailer. [§](#rr-891-review1-triage-1--pr-891s-first-review-triaged) |
| rr-891-review2-1 | 2026-11-30 | Operator, with the arbiter's triage of PR #891's full review: three membership checks that predate this pull request are judged at the seat's clock here, each with the existing refusal reason: an envelope whose issuer's certificate has lapsed is refused `unknown_issuer`, a seat whose own certificate has lapsed refuses every envelope addressed to it `audience_mismatch`, and the grant plane denies a seat whose own certificate has lapsed `subject_seat_not_member`; no wire format, format version or golden vector changes; the sweep takes its tick's instant, a refused coordinator session is closed once, and a second lapse in one epoch is reported again; future/0122 gains a dated correction; the linear membership scan and the closed gortyn/phase-4 texts are left; one delta review follows the push. [§](#rr-891-review2-1--pr-891s-full-review-triaged) |
| rr-agora-lapse-blocking-1 | 2026-11-28 | Operator: agora's membership checks, still without the clock in both its modes, are one new owed item (t13/111), not built in this pull request; it is fixed before the first public production release (a gate), with the aim of a fix while the testing releases are still running (a goal, not a gate). [§](#rr-agora-lapse-blocking-1--agoras-time-blind-membership-is-its-own-owed-item) |
| rr-k1-coordinator-gate-1 | 2026-11-29 | Arbiter, provisional pending the pull request's review: a coordinator client checks that its coordinator is a member at this instant before every dial and request, parks while it is not, and dials again when a later snapshot names it; a live coordinator session whose selected path transits a relay outside the ceiling is closed as relay-deauthorized and redialed; no source filter stands in front of the snapshot install gate, so a valid newer snapshot carried by a removed coordinator still installs; a directory listing from a non-member is dropped, and a non-member static coordinator's session and directory slice are pruned. [§](#rr-k1-coordinator-gate-1--what-stops-a-removed-coordinators-client) |
| rr-k1-docs-picks-1 | 2026-11-29 | Operator: the invariants sentence on the agent tenant's snapshot states that its cert-expiry check is the tenant's own, on the request's snapshot, and that since `future/0120`'s fix the transport gate, the sweep and the grant plane's peer check also judge expiry at the seat's clock; owed t13/110 (a warning before the certificates lapse) is After 1.0; owed t13/111 (agora's membership checks) is medium severity. [§](#rr-k1-docs-picks-1--the-expiry-sentence-and-two-owed-items-fields) |
| rr-k1-lapse-handling-1 | 2026-11-28 | Operator: a mesh member whose certificate lapses after its snapshot installed is out at its expiry instant, with no clock-skew tolerance and the instant itself still in window; each lapse is logged, a warning per lapsed member and an error when every other member has lapsed; a lapsed member's connections close as revoked, the existing close code, with nothing added to an append-only set. [§](#rr-k1-lapse-handling-1--how-a-lapsed-members-membership-ends) |
| rr-k1-own-lapse-error-1 | 2026-11-29 | Operator: when this seat's own certificate lapses, it also logs one error naming the remedy, the new snapshot file copied onto this seat; this adds to rr-k1-lapse-handling-1 and supersedes nothing. [§](#rr-k1-own-lapse-error-1--a-seats-own-lapse-is-an-error-too) |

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

### rr-agora-lapse-blocking-1 — agora's time-blind membership is its own owed item

- **Date:** 2026-11-28
- **Decided by:** operator
- **Status:** in force
- **Question:** `future/0120`'s fix judges a member at the clock on every seat, but agora, a separate binary, still asks only whether an id is in its installed set: its hosted gate and slot sweep, and its single-mesh sweep. A member whose certificate has lapsed stays admitted there and can keep receiving the mesh's member lists and reading the slot's directory, though it reaches no seat. Is that built in this pull request, a residual, or its own owed item, and what does it block?
- **Decision:** One new owed item covering both agora modes (owed release-readiness/t13/111); nothing is built for agora in this pull request. It is fixed before the first public production release (a gate), with the aim of a fix while the testing releases are still running (a goal, not a gate). The item's fix also moves agora's fixed-time test fixtures to the real clock.
- **Why:** The operator gave no reason of their own. The finding that prompted it: the exposure is the same class owed t13/92 closes for a seat, seen from agora's side, and the fix's shape is known, but agora is a separate binary with its own record and pins.
- **Supersedes:** none

### rr-k1-docs-picks-1 — the expiry sentence and two owed items' fields

- **Date:** 2026-11-29
- **Decided by:** operator
- **Status:** in force
- **Question:** Three points the fix's docs left to the operator. The invariants text on the agent tenant's snapshot said membership is otherwise time-blind between snapshot installs (`future/0120`), which the fix makes untrue: how is it worded now? What does the new owed item for a warning before the certificates lapse (t13/110) block? What is the severity of the new owed item for agora's membership checks (t13/111)?
- **Decision:** The sentence now says the cert-expiry check is the tenant's own, on the request's snapshot, and that since `future/0120`'s fix the transport gate, the sweep and the grant plane's peer check also judge expiry at the seat's clock; nothing else in the invariants file changes. Owed t13/110 is After 1.0. Owed t13/111 is medium severity.
- **Why:** The operator gave no reason of their own. The reworded sentence is true of the built code.
- **Supersedes:** none

### rr-k1-own-lapse-error-1 — a seat's own lapse is an error too

- **Date:** 2026-11-29
- **Decided by:** operator, choosing the option recommended to them
- **Status:** in force
- **Question:** rr-k1-lapse-handling-1 logs a warning for each lapsed member and an error when every other member has lapsed. A seat whose own certificate lapses first logs only the warning. Should its own lapse also log an error?
- **Decision:** Yes: this seat's own lapse also logs one error, naming the remedy, the new snapshot file copied onto this seat. It adds to rr-k1-lapse-handling-1; log only, with nothing added to an append-only set.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: a seat that lapses first is refused by every peer, so no snapshot reaches it over the mesh, and it would otherwise see one warning and no remedy.
- **Supersedes:** none

### rr-891-review1-triage-1 — PR #891's first review, triaged

- **Date:** 2026-11-29
- **Decided by:** arbiter; the operator picked the fates of findings 1, 2, 7, 8 and 10
- **Status:** in force
- **Question:** PR #891's first review returned ten findings, its coverage incomplete. Which are fixed in this pull request, and how; which are filed, left or declined?
- **Decision:** One fix commit: a coordinator client's backoff follows the refusal that closed its session, never a fresh read of a path or ceiling that may have moved, with a pin for each direction; the relay-transit check and the bootstrap-window membership rule each become one shared function, with no behaviour change; the clock proptest and its table twin say they assert no start bound; future/0120's deviation says agora's relay access control and slot checks are unchanged while single-mesh agora's new coordinator handshake does judge at the clock. The relay check before a session's first request is not changed: a new owed item, which blocks the release, measures on a real mesh what a coordinator connection's path reads at connect under a ceiling that excludes the peer's relay, and fixes the check if it ends sessions (t13/118). The closed gortyn/phase-4 texts are not edited. Three findings are declined: no measured cost at the fleet's size, a gate shape already decided, and a missing `Introduced-in` trailer on two pushed commits, which this pull request's fix commit carries instead of a history rewrite.
- **Why:** The operator gave no reason of their own for the picks. The arbiter's reasons: the backoff fix and the two shared functions are small and remove copies that can drift; the path at connect was read, never measured, so no fix has a basis yet; pushed history is not rewritten.
- **Supersedes:** none

### rr-891-review2-1 — PR #891's full review, triaged

- **Date:** 2026-11-30
- **Decided by:** operator for the three membership gaps that predate this pull request and for a further review; arbiter for the rest, the earlier picks standing
- **Status:** in force
- **Question:** PR #891's full review returned eight findings. Two, and a third found while answering them, say that a membership check still reads no clock: the envelope's issuer, the verifying seat's own certificate in the envelope's audience check, and the seat's own membership on the grant plane. Are they fixed in this pull request, with which refusal reasons; and what happens to the other findings?
- **Decision:** All three are fixed here, each lapsed certificate treated as if it had never entered the set, with an existing reason and nothing added to an append-only set: an envelope whose issuer's certificate has lapsed at the verifier's clock is refused `unknown_issuer`; a seat whose own certificate has lapsed refuses every envelope addressed to it `audience_mismatch`; the grant plane denies a seat whose own certificate has lapsed `subject_seat_not_member`. No wire format, envelope format version or golden vector changes, and the closed byzantion/phase-3 text is not edited. In the same commit: the membership sweep judges at its tick's own instant; a coordinator session a refusal closed is not closed a second time on a simultaneous shutdown; a member that lapses again in one epoch after a backward clock step is reported again. future/0122 gains a dated correction. The linear membership scan and the closed gortyn/phase-4 texts are left, as picked after the first review. One delta review runs after the push, and the merge no longer waits on another pull request.
- **Why:** The operator picked the recommended fixes and gave no reason of their own. The reasons shown with them: each check only tightens and needs no new reason string; without them future/0120's resolution, that membership is judged at the clock wherever a seat judges it, would be false; and a seat that is no longer a member would keep serving envelopes and local verdicts until a restart.
- **Supersedes:** none

### rr-891-delta1-1 — PR #891's delta review, triaged

- **Date:** 2026-11-30
- **Decided by:** operator
- **Status:** in force
- **Question:** PR #891's delta review found that, since the grant plane judges this seat's own membership at the clock, a seat whose own certificate has lapsed closes the ssh and agent connections it judges `grant-revoked`, the reason for a grant omission; and that the closed byzantion/phase-3 contract's clauses 2 and 4 still read no clock. Which close does a seat's own lapse give, what does the seat close itself, does the same hold when a newer set removes the seat, and is the closed contract annotated?
- **Decision:** When this seat is not a member at its own clock, its certificate lapsed or a newer installed set no longer binding it, the closes its sweep and its record-time check already make read `revoked`, a membership loss, on both clauses; no connection closes that did not close before, and a grant withdrawn while the seat is a member in window still closes `grant-revoked`. The seat itself closes only ssh connections holding an admission and agent connections holding a recorded key; its other connections are left to its peers, which close them within their own sweep. Until then each new agent, stoa or inference request on them is refused, and each new ssh stream too unless ssh grant enforcement is `audit`, where the check is advisory: a new stream is admitted and the seat closes no ssh connection. The embedded coordinator's connections carry no such check (owed t13/111). The closed byzantion/phase-3 PRD gains a second dated errata block beside its unedited clauses, pointing at the invariants sentence, and future/0120 states as a limitation that an own-lapse envelope refusal's audit row does not name the cause. No reason string, close code or audit kind is added. A second delta review, scoped to this fix, follows the push.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them: the closes a seat makes once it is no longer a member should carry the membership attribution the closed gortyn/phase-4 text gives an expiry; closing nothing would leave a held ssh stream open toward a peer that skips its own check; and editing a closed phase's body would rewrite the record of what that phase believed.
- **Supersedes:** none
