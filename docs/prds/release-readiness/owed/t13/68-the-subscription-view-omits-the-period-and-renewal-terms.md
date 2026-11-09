# owed/release-readiness/t13/68 — the subscription view omits the period and the renewal terms

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (external TestFlight, outside beta bundles).
> **Filed:** 2026-11-09 — the rr-owed-filing builder; found in the release-readiness privacy review (2026-11-08); number assigned by proxenos-cf

## The gap

On beta-2, `SubscriptionView`'s product row shows three things
(`ios/ProxenosRoot/ProxenosRoot/SubscriptionView.swift:170-188`):
- the product's display name;
- an introductory offer's length, as "N units free, then renews" (`:190-203`);
- the price (`product.displayPrice`).

It shows no subscription period beside the price, and no sentence on auto-renewal or how to
cancel. App Review Guideline 3.1.2 asks an auto-renewable subscription's purchase screen for both.

## Candidate fix

- Show the period beside the price (from `product.subscription?.subscriptionPeriod`).
- Add one sentence under the products: the subscription renews automatically until cancelled, and
  can be cancelled in the App Store account settings.
