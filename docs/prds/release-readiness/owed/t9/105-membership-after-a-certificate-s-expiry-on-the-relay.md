# owed/release-readiness/t9/105 — Membership after a certificate's expiry on the relay

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-11-28 — join-r2b, from #867's first review round (the security review), on the operator's ruling rr-867-round1-triage-1; number assigned by the orchestrator

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

**NOT VERIFIED.** This item records a reading that no test or run has checked.

## The gap, by reading

- `AuthorizedSet::contains` (`crates/proxenos-mesh-cert/src/lib.rs`) answers from the set as verified,
  with no check of a certificate's expiry at the time of the question.
- The hosted relay's tick re-verifies a slot's installed set only when a ceiling heal is due
  (`Intake::Reevaluate` in `crates/proxenos-agora/src/store.rs` returns early otherwise).

So a member whose certificate expires after its snapshot was installed seems to stay a member on the
relay until the next install. Whether another check covers it (the invariants' member-cert ceiling text)
was not established.

## Next

A test that installs a set, moves the clock past one certificate's expiry, and asks the relay's admission.
