# owed/release-readiness/t13/76 — a renewal-status notice that overtakes a resubscribe leaves the row inactive

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE**: before the first paid public App Store release (operator ruling
> rr-rust-privacy-18). Not a line before outside distribution: a beta tester who hits it taps
> Restore.
> **Filed:** 2026-11-09 — the rr-rust-privacy builder, from #832's review round and the operator's ruling rr-rust-privacy-17; number assigned by proxenos-cf

## The gap

A subscriber who lapsed and paid again can stay without entitlement after Apple has told the
service about the new period.

The fold orders events by Apple's `signedDate`
(`ee/crates/proxenos-entitlementd/src/appstore/fold.rs`):

- A fresher `DID_CHANGE_RENEWAL_STATUS` on an INACTIVE row is a `Touch`: it stores the newer
  stamp and leaves the row inactive, whatever period its transaction names.
- A `SUBSCRIBED` or `DID_RENEW` that was signed EARLIER and is delivered later is then not
  fresher. The fold applies a late event that advances the period only on an ACTIVE row
  (`(false, true) if row.status == SubscriptionStatus::Active`); on an inactive row it is
  `stale_event` and nothing is written.

Apple does not order deliveries, so the renewal-status notice can overtake the purchase notice
it followed.

Measured on #832's branch with a test through the real fold (inputs and output in the PR's
record of this item): `EXPIRED` → `Deactivate`; a later-signed `DID_CHANGE_RENEWAL_STATUS` that
arrives first → `Touch` (row inactive, stamp advanced); the earlier-signed `SUBSCRIBED` →
`None { reason: "stale_event" }`. The row stayed inactive at its old period while the paid
period ran.

## Bounds

- It predates #832: the `Touch` on an inactive row and the Active-only late arm are both older.
  #832 narrowed its own new arm so as not to change this (a renewal-status notice folds a later
  period on an ACTIVE row only), and neither adds nor fixes the gap.
- The row heals when the phone presents the purchase (the same-root bind sets it active with the
  later period) or when a LATER-signed `SUBSCRIBED` or `DID_RENEW` arrives. Until then the mesh
  has no relay entitlement although Apple was paid.
- It needs a lapse, a resubscribe, and a renewal-status change signed after it and delivered
  before it.
- Retention: such a row is inactive, so the sweep deletes it 180 days after its STORED period
  end (the entitlementd README's "Retention and deletion" names this case).

## Candidate fixes (unverified)

- Let a fresher renewal-status notice that names a later, unexpired period reactivate an
  inactive row. It must not revive a row whose latest transaction is revoked or already
  expired, and it resets the rebind budget, so it needs its own read of the bind path's
  refusals (#832's review, finding 1).
- Or leave an inactive row's stamp alone on a renewal-status notice, so the earlier-signed
  purchase notice is still fresher when it arrives.
- Either needs the fold's table extended, both delivery orders tested, and a proof.
