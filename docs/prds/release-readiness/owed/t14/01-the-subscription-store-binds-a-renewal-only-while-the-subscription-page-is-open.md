# owed/release-readiness/t14/01 — the subscription store binds a renewal only while the subscription page is open

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None (the operator's ruling, 2026-11-18): not a release gate. If it is still
> unfixed when the release is cut, it moves to `docs/future/` as high priority, minor impact.
> **Filed:** 2026-11-23 — docs-lane-h, from rr-w2b-distribution's future/0061 relaunch read (W2b sitting 2);
> number assigned by proxenos-cf

Anchors: build 4623 = `0b80cedaf5b2139e752667cc10ffdcb026a2c734` (the TestFlight build the read
ran on) and `release-readiness/beta-2` `33271eb7`. The Swift lines cited read the same at both,
except `ContentView.swift` (`:129` at 4623, `:128` at `33271eb7`).

## The gap

LLM Root listens for StoreKit transactions only while its Relay subscription page has been
opened in the current process:

- The listener starts in the page's `.task` (`ios/ProxenosRoot/ProxenosRoot/SubscriptionView.swift:135-137`,
  `store.startObservingTransactions()`). Nothing else in the app calls it.
- The store is that page's own `@State` (`SubscriptionView.swift:21`), and the page is a
  `NavigationLink` destination (`ContentView.swift:128`). The code says the store is not
  app-scoped, and names the fix it did not make (`Subscription.swift:87-100`).
- The listening loop is never cancelled, but it holds the store weakly (`Subscription.swift:106-110`).
  Once the page is popped and its store is gone, a later delivery reaches the loop and is dropped.
  The transaction stays unfinished and waits for the next visit.
- StoreKit hands an unfinished transaction to `Transaction.updates` once per app process. A bind
  that fails on the page is therefore not retried in the same process: leaving and reopening the
  page does nothing; only a relaunch followed by a page visit, or Restore, retries it. Observed at
  W2b sitting 2 (2026-11-18): the first visit's bind failed offline (NSURLErrorDomain -1009), the
  second visit in the same process bound nothing and asked for nothing, and a relaunch followed by
  one visit bound the newest renewal with one Touch ID prompt.

future/0061's wording needs the same correction for this build. It says the queued renewals are
spent "on next launch"; at build 4623 they are delivered on the first visit to the Relay
subscription page after a launch, and the relaunch read counted its prompt there. t13/73 already
says it: the app presents a purchase "at a renewal delivered while that screen has been opened ...
It never does so by itself at launch."

## Why it matters, and how much

By design the bind is needed once. `/v1/subscribe` creates the row; Apple's server notifications
keep it current and never create one (`ee/crates/proxenos-entitlementd/src/appstore/fold.rs`,
rule 1). So the page-only listener is the fallback path, not the main one.

It matters only when the notifications fail. Then the row lapses at its `current_period_end`
(yearly in production, daily under TestFlight), and stays lapsed until the subscriber happens to
open the Relay subscription page, while Apple keeps billing.

The measurement: at W2b sitting 2 the app stayed closed for three days across three TestFlight
renewals. Three `DID_RENEW` notifications were folded within about five minutes of each due time,
and they advanced the row with no bind. The relaunch's later bind changed nothing
(`outcome="updated"`, the same period end).

## What is owed

A path that notices a row the service no longer honours, without waiting for the subscriber to
find the page. The fix needs a plan and its own PR; neither is given here.

- **The operator's direction.** The app asks the service whether this mesh is entitled, and
  compares the answer with StoreKit's current entitlement for the Apple Account. When the App
  Store says active and the service says not entitled, the home page shows a specific warning,
  and one tap re-presents the subscription (Restore).
  - It covers this gap and t13/73's lost row with one mechanism: only `Transaction.currentEntitlements`,
    through `restore()` (`Subscription.swift:163-180`), can re-present a transaction that was
    already finished.
  - It replaces t13/73's "testers are told to tap Restore" with an in-app prompt.
  - It asks for no Touch ID until the tap. Restore binds only the newest transaction of a
    lineage, so it stays within future/0061's one prompt.
  - Open for the plan: which read the app makes. The service has no entitlement-status route the
    app calls today. The app's only calls are the subscribe nonce and the bind
    (`EntitlementClient.swift:164, 182`); `/v1/voucher` answers `subscription_inactive`, but it
    mints vouchers for seats and is not an app read today.
- **The alternative: hoist the store to app scope** (Apple's pattern; the code's comment names it).
  Every delivery then binds when it arrives, page or not. Trade-off: the bind asks for Touch ID
  at launch with no tap. That is close to what t13/73 records as not owed by the operator's
  ruling ("presenting its purchase by itself at launch"), so choosing it would reopen that ruling.
- **future/0061's wording.** The correction named under The gap (where the queued renewals are
  delivered at build 4623) is owed to future/0061's title and body, with future/0061's own fix or
  with this item, whichever is worked first. The byzantion/phase-10 close text that records the
  filing of future/0061 (`docs/prds/byzantion/phase-10-billing-and-subscription.md:1405-1407`) is a
  closed record of its own observation and is not edited; this item measured build 4623 only.
  (2026-12-12) future/0061's body carries the correction; its title is unchanged; the title's
  correction stays owed, with this item's fix or future/0061's.

## Severity

- **Minor** (the operator's ruling, 2026-11-18). The notification rail alone kept the entitlement
  current across three renewals (W2b H4 PASS); this path matters only when that rail fails.
- In production, a failure of Apple's notifications costs a paying subscriber their relays until
  they open the subscription page or tap Restore, with nothing in the app to say so.
