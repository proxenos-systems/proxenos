# future/0264 — Apple's billing grace and billing retry are not modelled

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** not blocking. Billing Grace Period stays OFF in App Store
> Connect (operator ruling 2026-10-15, on PR #666's review); this item is
> what turning it on would need first.
> **Trigger:** a decision to enable Billing Grace Period for the relay
> subscription.
> **First flagged:** PR #666's Claude review (release-readiness T8.1,
> 2026-10-16), finding on `ee/crates/proxenos-entitlementd/src/routes.rs`
> `voucher_expiry`.
> **Owner:** founder
> **Related:** `ee/crates/proxenos-entitlementd/src/appstore/liveness.rs`
> (`confirm_live`'s note that grace is not modelled), RT2-03's expiry clamp
> (`VOUCHER_PERIOD_GRACE_SECS`), `docs/prds/release-readiness/t8-free-relay-tier.md`
> §Calls 2.

## What is true today

- **No grace or billing-retry state is stored.** No column records it
  (migrations 0001 and 0002). `TransactionPayload` decodes no grace field.
  `signedRenewalInfo`, which carries `gracePeriodExpiresDate` and
  `isInBillingRetryPeriod`, is kept as an opaque string and never verified or
  decoded (`appstore/model.rs`).
- **The fold ignores the failure events.** It acts on `SUBSCRIBED`/`DID_RENEW`,
  `EXPIRED`/`REFUND` and `DID_CHANGE_RENEWAL_STATUS`. `DID_FAIL_TO_RENEW`,
  with or without the `GRACE_PERIOD` subtype, folds to nothing
  (`appstore/fold.rs`).
- **A row stops redeeming at its period end** (`Subscription::active_at`), so
  no voucher is minted during billing retry. Since RT2-03, the last voucher
  minted before the period end lasts at most 48 hours past it
  (`voucher_expiry`); before RT2-03 it could last up to 7 days.

## Why it matters only with grace on

With Billing Grace Period off, Apple itself treats a failed renewal as not
entitled during billing retry, and the clamp matches that.

With it on, Apple keeps the subscriber entitled for 3, 16 or 28 days while
it retries the card, but the relay loses them 48 hours after the period end.
The phone shows an active subscription; the mesh has no relay.

## What modelling it takes

- Verify and decode `signedRenewalInfo` with `verify_apple_jws` (the same
  anchors), and read `gracePeriodExpiresDate`.
- Migration 0003: a nullable `grace_expires` column.
- A fold arm for `DID_FAIL_TO_RENEW`/`GRACE_PERIOD` that sets it. Its
  clearing on `DID_RENEW`, `EXPIRED` and `GRACE_PERIOD_EXPIRED`, under the
  same `last_event_signed_date` replay guard.
- `active_at` and `liveness::confirm_live` (the first-bind check) honouring
  grace. Otherwise the row is inactive and nothing mints.
- The clamp to `max(period_end, grace_expires) + VOUCHER_PERIOD_GRACE_SECS`.
- Sandbox JWS fixtures for the grace lifecycle.

## Done when

Either Billing Grace Period is enabled with all of the above shipped and
tested, or the operator rules grace stays off for good and this closes as
Declined.
