# owed/release-readiness/t13/74 — the introductory line is shown without an eligibility check
> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Gate:** before the first App Store release
> **Filed:** 2026-11-09 — PR #828, a fresh read-only pre-check of its diff, by the operator ruling rr-ios-subscription-period-2 (arbiter tab, 14:02-14:03 PST); number assigned by proxenos-cf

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
