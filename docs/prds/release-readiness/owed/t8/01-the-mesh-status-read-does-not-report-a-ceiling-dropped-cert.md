# owed/release-readiness/t8/01 — The mesh-status read does not report a ceiling-dropped cert
> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A seat whose clock runs more than a day behind the signer shows a peer
> as absent with the cause only in the daemon log; it heals when the clock corrects
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — T8.3 (B2), operator ruling D-d on N23 (2026-10-18)

T8.3 makes `verify_cert` refuse a member cert whose `not_after` is more than
the ceiling (90 days, plus a 1-day clock-skew allowance) past the verifier's
clock. A seat whose clock runs behind the signer's by more than the allowance
drops that member from its installed set. Today the only trace is a WARN in
the seat's log, `snapshot cert dropped: verification failed`, which carries
`not_after_unix`, `now_unix` and `behind_signer_at_least_secs`. The seat heals
on its own once its clock corrects (D-c), but nothing on the mesh-status read
(tag 98) tells the operator, or the app, that a member is missing for this
reason.

The gap: an operator looking at the app sees a peer as absent, with no cause
named, until they read the daemon log.

Candidate fixes (the operator ruled the item, not its shape):
- a "this clock runs behind the signer by at least X" figure on the status
  read, taken from the largest `behind_signer_at_least_secs` among the
  installed set's ceiling drops;
- or the count of ceiling-dropped certs in the installed set.

Either is a count on the existing RAM-only status read, not a metrics
stack. A per-peer figure would name which member is missing; that needs a
ZDR pass first.
