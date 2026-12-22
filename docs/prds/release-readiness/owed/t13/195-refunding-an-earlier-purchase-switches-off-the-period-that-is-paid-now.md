# owed/release-readiness/t13/195 — refunding an earlier purchase switches off the period that is paid now

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** second-opinion
> **Blocking:** **Gate RELEASE**: before the first paid public App Store release (operator, 2026-12-21)
> **Filed:** 2026-12-22 — the entitlement builder, from t13/76's local review round; number assigned by the orchestrator
> **Fixed:** PR #1011 (2026-12-22) — shipped ee/crates/proxenos-entitlementd/src/appstore/order.rs::next; deviation wider than the candidate, one rule for every kind of word and for both writers, and an ignored refund does not move the signing time; pin ee/crates/proxenos-entitlementd/tests/entitlementd.rs::the_order_of_arrival_does_not_decide_who_is_entitled; run 20261222-093407Z-70552-000000 MET 0/1; applies when always, on a host whose build holds the change

## The gap

A subscriber whose current period is paid lost relay entitlement when Apple refunded an EARLIER period's purchase of the same subscription.

The fold switched a row off for any refund that was newer than the row's signing time, and never looked at which period was refunded (`ee/crates/proxenos-entitlementd/src/appstore/fold.rs`). The row kept the current period's end but was inactive, so `/v1/voucher` answered 403 `subscription_inactive`. A renewal-status notice for the current period did not bring it back.

Measured on 2026-12-21 with a throwaway test through the real store: a purchase, a `DID_RENEW` into period 2, then a `REFUND` of period 1's transaction signed in period 2 left the mesh without entitlement, and a `DID_CHANGE_RENEWAL_STATUS` for period 2 did not restore it.

## Bounds

- It needed a refund of an earlier period while a later one was paid and running. One product is enough: an ordinary renewal, then a refund of the previous year.
- On its own it healed only at the next notice that named a later period, on the yearly plan up to a year away.
- The subscriber lost paid service. Nobody gained access, and no key, data or traffic was exposed.
- **Not tested:** real delivery by Apple. No recorded notice shows a refund. The fix rests on a refund notice naming the refunded purchase's own period.

## Candidate fix

Shipped wider than proposed. A row holds the newest word on its latest purchase: a word is compared first by the end of the purchase it names, and only then, for the same purchase, by the time Apple signed it. A refund of an earlier purchase changes nothing on the row.

The candidate left two questions open. A refunded transaction without an expiry date is read as being about the purchase the row holds, so a newer one switches the row off. An ignored refund does not move the row's signing time.

With refunds and expiries of an earlier purchase counted again, the pin fails on this item's own case: a renewal, then a refund of the first period, and the voucher request answers 403 where 200 is due.
