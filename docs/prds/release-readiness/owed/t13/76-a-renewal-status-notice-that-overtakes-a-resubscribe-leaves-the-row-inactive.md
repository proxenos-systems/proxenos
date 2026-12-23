# owed/release-readiness/t13/76 — a renewal-status notice that overtakes a resubscribe leaves the row inactive

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE**: before the first paid public App Store release (operator ruling
> rr-rust-privacy-18). Not a line before outside distribution: a beta tester who hits it taps
> Restore.
> **Filed:** 2026-11-09 — the rr-rust-privacy builder, from #832's review round and the operator's ruling rr-rust-privacy-17; number assigned by proxenos-cf
> **Fixed:** PR #991 (2026-12-21) — shipped ee/crates/proxenos-entitlementd/src/appstore/fold.rs::fold; deviation none, the first candidate as ruled in rr-entitlement-notice-1, with "unexpired" judged by Apple's signing time and never a host clock; pin ee/crates/proxenos-entitlementd/tests/entitlementd.rs::a_resubscribe_entitles_in_either_delivery_order; run 20261222-024129Z-70454-000000 MET 0/1; applies when a renewal-status notice that is fresher than an inactive row, and not for a revoked transaction, names a later period that was still running when Apple signed it, on a host whose build holds the change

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

## At the close (2026-12-21)

- **What shipped.** Such a notice now makes the row active on the period it names. The two delivery orders end on the same row, and the mesh gets vouchers from the first notice that arrives. Any other renewal-status notice on an inactive row does what it did before.
- **The other pins,** each run at 98901b3f2170d506cee9ba7858c3de832e7a08eb with one splice, MET 0/1, beside a control of all seven tests (`20261222-024122Z-67639-000000`, VIOLATED 7/0):

| What the splice breaks | Test | Run |
|---|---|---|
| any later period counts, running or over | `a_status_change_revives_a_lapsed_row_only_for_a_running_later_period` | `20261222-024131Z-71888-000000` |
| a period that ends in the signing second counts as running | the same | `20261222-024134Z-73334-000000` |
| a revoked transaction is not refused | `a_status_change_does_not_undo_a_refund` | `20261222-024137Z-74854-000000` |
| the notice need not be newer than the row | the same | `20261222-024140Z-76162-000000` |
| the row keeps its old signing time | `a_refund_is_ordered_against_the_revival` | `20261222-024143Z-77514-000000` |
| the period need not be later | `a_revival_refills_the_rebind_budget_once` | `20261222-024145Z-78953-000000` |

- **What it changes of t13/67's close.** That close lets a renewal-status notice store a later period on an ACTIVE row only, and its splice E8 pinned that an inactive row is not revived. That no longer holds for a row that is paid again. The other half, that such a notice moves an ACTIVE row to a later period, still holds: splice E7 was cut again and turned both of its tests red (`20261222-024150Z-80859-000000` and `20261222-024153Z-82742-000000`, each MET 0/1).
- **Not tested.** Real delivery by Apple. No recorded Apple notice shows a resubscribe.
- *Later (2026-12-22, PR #1011): narrower. A notice for an earlier period than the row's stores nothing, its signing time included. A notice for a later, running period counts also when a word on an earlier purchase was signed after it (rr-op-answers-1221-5; t13/196).*
