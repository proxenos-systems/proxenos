# owed/release-readiness/t13/196 — a refunded subscription's row can become active again

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** second-opinion
> **Blocking:** **Gate RELEASE**: before the first paid public App Store release (operator ruling rr-entitlement-refund-1)
> **Filed:** 2026-12-22 — the entitlement builder, found on 2026-12-21 while t13/76's fix was planned; number assigned by the orchestrator
> **Fixed:** PR #1011 (2026-12-22) — shipped ee/crates/proxenos-entitlementd/src/appstore/order.rs::next; deviation none; pin ee/crates/proxenos-entitlementd/tests/entitlementd.rs::the_order_of_arrival_does_not_decide_who_is_entitled; run 20261222-092511Z-79332-000000 MET 0/1; applies when always, on a host whose build holds the change

## The gap

The entitlement service kept one signing time for each subscription, for words on all of its purchases. After a refund of the current period, a phone's copy of an EARLIER period's purchase that Apple signed after the refund looked newer than the refund, and switched the row on again. The row kept the refunded period's end, so the mesh got paid relay vouchers for up to the rest of that period.

## Bounds

- What was at stake is payment for relay use. No mesh key, subscriber data or traffic was exposed.
- It needed a refund, and a copy of an earlier purchase that Apple signed after it. Whether Apple signs such a copy without a revocation date is not measured.
- It was found by reading and shown in tests, never on a live service. No paid release was out.
- **What stays:** a mesh set up just after a renewal is refused until the phone has fetched that renewal. A later purchase that ends sooner counts as an older one (t13/197), and a reversed refund is not read from Apple's notice.
- **What it changes of t13/67's close:** a renewal-status notice for an earlier period now stores nothing, where that close has it store its signing time, and one that names a later period already over writes nothing on a row that is off. The pin was broken again under the new rule: `a_status_change_carrying_a_later_period_folds_the_period`, run `20261222-093007Z-74301-000000`, MET 0/1.
- **What it changes of byzantion/10.4:** a late renewal of a later period switches a row on, and an expiry or a refund of a later period counts although it was signed before the row's last word. The pins are `a_late_renewal_revives_a_row_only_for_a_later_period` (run `20261222-092435Z-48919-000000`) and `an_older_event_counts_only_for_a_later_period` (run `20261222-092439Z-52612-000000`), each MET 0/1. The change was made under rr-entitlement-refund-1 and rr-op-answers-1221-5.
- **Not tested:** real delivery by Apple.

## Candidate fix

Shipped: a row holds the newest word on its latest purchase. A word is compared first by the end of the purchase it names, then by the time Apple signed it. A copy of an earlier purchase changes nothing. A refund or an expiry of a later purchase takes the row to that purchase, off, so that purchase's late renewal cannot switch it on.

Found in review and fixed in the same PR: a copy of an earlier purchase from ANOTHER mesh could move an active row to it: once before this PR, and up to three times in its first version. It is refused now with the existing 409 `rebind_stale_artifact`, and writes nothing (`an_earlier_periods_copy_never_moves_a_row_to_another_mesh`, run `20261222-093013Z-77498-000000`, MET 0/1). The notice endpoint answers and logs `revived` when a notice switches a row on again (rr-entitlement-earlier-copy-1).

PR #1011 lists all 31 runs, each predicted before it was made. The control is `20261222-092418Z-34119-000000` (VIOLATED 17/0).
