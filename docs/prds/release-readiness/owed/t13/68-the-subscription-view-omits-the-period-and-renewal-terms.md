# owed/release-readiness/t13/68 — the subscription view omits the period and the renewal terms

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (external TestFlight, outside beta bundles).
> **Filed:** 2026-11-09 — the rr-owed-filing builder; found in the release-readiness privacy review (2026-11-08); number assigned by proxenos-cf
> **Fixed:** #828 (2026-11-09) — the purchase screen shows the price with its period ("$9.99 / year"; the price alone for a product with no subscription period) and one auto-renew sentence under the consent sentence (it renews automatically unless cancelled at least 24 hours before the current period ends; manage or cancel it in the subscription settings of the Apple Account), and says "free" only for a free-trial offer, a paid introductory offer showing no line; the wording and scope are operator-ruled (rr-ios-subscription-period-1, -2), and the three user-facing "Apple ID" strings became "Apple Account" in the same PR; deviations: the candidate fix said "the App Store account settings" and the ruled sentence names the Apple Account's subscription settings, and a free trial in a unit StoreKit adds later now shows no intro line; pinned by seven `@Test`s in `PeriodTextTests` (the period words, the price with and without a period, the free-trial line, no line for a paid offer), each red under at least one of six hand splices: patches `git apply`'d to `PeriodText.swift` and run through `ios/tools/simulator-tests.sh`, control 202 of 202, each splice failing only its named tests (A 2, B 4, C 1, D 2, E 1, F 1 of 202), outputs saved outside the repository (in the builder's worktree, not retained); these are xcodebuild results, NOT panoptest runs, since no Swift suite exists: the operator accepted them for this PR and ruled the suite owed (rr-ios-subscription-period-2, owed/release-readiness/t9/34); residuals: the wiring is unpinned (no test shows that `SubscriptionView` calls `PeriodText`, maps `paymentMode` or shows the new sentence; one simulator screenshot with `Proxenos.storekit` shows the yearly product with a free trial), and whether a returning subscriber is eligible for the introductory offer is not checked (owed/release-readiness/t13/74).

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
