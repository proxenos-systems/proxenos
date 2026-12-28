# owed/release-readiness/t14/04 — the free-period line's StoreKit half has no test

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE**, line 2 only: before the first App Store release that offers relay access (operator rulings rr-ios-storekit-check-1 and rr-operator-3109)
> **Filed:** 2026-12-21 — t13/74's fix, by the arbiter's ruling rr-ios-t1374-close-1

## The gap

LLM Root shows its free-period line only once the App Store has said this buyer can get the free period (rr-ios-free-period-1, `t13/74`). Tests pin who sees the words for each answer (`PeriodTextTests`), and that an answer is kept as given, is removed by a clear, and is not kept when it was asked for before a clear (`IntroEligibilityTests`). Three lines have no test:

- `SubscriptionStore.loadProducts` asks StoreKit for each product that has an introductory offer;
- `SubscriptionStore.handle` clears the answers when a transaction arrives;
- `SubscriptionView` hides the words when the answer says so.

If the first broke, no buyer would see the line. If the second or third broke, a buyer who has used the free period could be promised it again.

A `Product` and a `Transaction` cannot be built by hand. Apple's StoreKitTest supplies both, but its `SKTestSession` did not work on the iOS 26.5 simulator these tests run on. In one run on 2026-12-21 it logged that it could not save its configuration (`SKInternalErrorDomain` code 3), and the test purchase threw `notEntitled` in both tests. The products loaded all the same. Developers report the same errors on Apple's forum (threads 826971 and 826364), and that the session then falls through to the real App Store. Those are their reports, not Apple's statement.

## Bounds

- The rule itself, who sees the words, is pinned. What is open is the wiring between it and Apple's
  framework.
- The price and its period do not depend on any of this.
- What StoreKit answers when its own lookup fails is unknown: its call returns a plain yes or no.

## Candidate fix

**What is owed.**

1. **The StoreKitTest pins,** once a simulator runtime these tests use runs `SKTestSession`: a new buyer is answered yes; after a used offer the answer is no; a delivered transaction clears the answer. Until then no test may start an `SKTestSession` on that runtime, because it may reach the real App Store. A first try on a new runtime shows that the session took `Proxenos.storekit` before it loads a product.
2. **One check by hand on a real device in Apple's sandbox:** a new buyer sees the words, and a buyer who has used the free period does not.

**Close.** Line 1 closes on those pins, proved through panoptest `discriminate-ios`. Line 2 closes on the recorded check.
