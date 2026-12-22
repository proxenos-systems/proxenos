# owed/release-readiness/t13/74 — the introductory line is shown without an eligibility check
> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Gate:** before the first App Store release
> **Filed:** 2026-11-09 — PR #828, a fresh read-only pre-check of its diff, by the operator ruling rr-ios-subscription-period-2 (arbiter tab, 14:02-14:03 PST); number assigned by proxenos-cf
> **Fixed:** PR #995 (2026-12-21) — shipped ios/ProxenosRoot/ProxenosRoot/PeriodText.swift::introLine; deviation three lines that touch StoreKit have no test, that loadProducts asks, that handle clears the answers and that the view obeys them, nor has the modifier that hides the words from VoiceOver, and owed t14/04 carries the StoreKit three (rr-ios-t1374-close-1); pin ios/ProxenosRoot/ProxenosRootTests/PeriodTextTests.swift::theFreeTrialIsNotShownToABuyerWhoCannotGetIt; run 20261222-031827Z-14498-000000 MET 0/1; applies when always

## The gap

`SubscriptionView`'s product row draws the introductory line from `product.subscription?.introductoryOffer`
(`PeriodText.introLine`, "14 days free, then renews" for the free trial in `Proxenos.storekit`)
without asking StoreKit whether this buyer is still eligible for the offer. A search of `ios/` for
`isEligible` finds nothing (2026-11-09, `scripts/prose-grep.sh 'isEligible' ios`).

A returning subscriber who already used the trial would see a line promising a free period. Whether
StoreKit then charges at once for such a buyer is `assumed` here: it needs a sandbox or StoreKit-test
run with a used offer to measure.

This is the same App Review 3.1.2 truth question #828 addresses for the offer's type; #828 settles
"free only for a free trial" and is not widened to eligibility (rr-ios-subscription-period-2).

## Severity (a proposal for the operator)

`moderate`: a user-visible price expectation that can be wrong for exactly the buyers who resubscribe,
and a plausible App Review finding. It does not reach the daemon or a credential.

## Candidate fixes

- Ask `Product.SubscriptionInfo.isEligibleForIntroOffer` (per product, async) before drawing the
  line, held in the view's state until it answers, showing nothing meanwhile. This adds an async
  StoreKit call and view state, which is why #828 does not carry it.
- Drop the introductory line, leaving the price and the period.

The other pins' runs are 20261222-031726Z-74289-000000, 20261222-031927Z-48061-000000, 20261222-032019Z-73001-000000 and 20261222-032111Z-85375-000000, each MET 0/1; the controls are 20261222-032200Z-94228-000000 VIOLATED 9/0 and 20261222-032256Z-5999-000000 VIOLATED 3/0.
