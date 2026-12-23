# owed/release-readiness/t13/197 — a new purchase that ends before a refunded one is ignored

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** **Before the first offer whose period is shorter than a year** (operator ruling rr-op-answers-1221-5, 2026-12-21)
> **Filed:** 2026-12-22 — the entitlement builder, from the refund fix's local review round; number assigned by the orchestrator

## The gap

The entitlement service keeps one row for a subscription, with the end of its latest purchase. It tells which purchase is the latest by that end. So a purchase that is made later but ENDS sooner counts as an older one, and the row does not take it.

That matters after a refund. The row holds the refunded period and is off. If the subscriber buys again, and the new period ends before the refunded one would have, the row stays off: a Restore in the app answers `unchanged`, and `/v1/voucher` answers 403.

Another mesh cannot claim such a purchase either, on a row that is on or off: a copy that ends before the held period is refused with `rebind_stale_artifact` (operator ruling rr-entitlement-earlier-copy-1). So a subscriber who moves to a new mesh with it stays refused until a purchase that ends later than the held period.

Two ways to get there:

- **A shorter offer.** ADR 0028 plans offer codes on the one yearly product. An offer period shorter than what was left of the refunded year ends first.
- **Buying again within about a day.** Apple starts renewing in the 24 hours before a period ends. If that renewal is refunded and the subscriber buys again before the old period is over, the new year can end a little before the refunded one. Whether Apple gives such dates is not measured.

## Bounds

- It needs a new purchase that ends before the one the row holds: after a refund of the running or the coming period, or, for a move to another mesh, with no refund at all.
- The subscriber has paid and gets no paid relay. It heals at the next renewal that ends later than the held period, which can be a year away.
- Nobody gains access. No key, data or traffic is exposed.
- A late refund notice does the same to a new, shorter purchase that was already taken: it switches it off.
- The 14-day trial is not a case by itself: it comes before the first paid period.
- **By hand until then:** `root delete` for that root, then Restore in the app. The first bind asks Apple and creates the row with the new purchase's end. Run once in a test (2026-12-21), with the store's delete and not the command: 403 before, 200 after. Its limit: if Apple's late renewal notice for the refunded period arrives after that, the row takes the refunded period's end.

## Candidate fix

Unverified:

- Tell the latest purchase by Apple's `purchaseDate`, in a new column. Not taken in the refund fix: Apple's text counts a restored purchase too, so a restored older purchase might then count as the latest and undo a refund, and what date an on-time renewal carries is not stated. Both have to be measured first. It changes the stored format and the data inventory.
- A repair command for one root that asks Apple for the subscription's current status and stores the answer.
- Keep offers at a year or longer, which avoids the first way and leaves the second.
