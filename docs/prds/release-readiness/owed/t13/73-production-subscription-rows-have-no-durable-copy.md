# owed/release-readiness/t13/73 — production subscription rows have no durable copy

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE**: before the first paid public App Store release. Not a line
> before outside distribution: the beta ring runs without a backup by the operator's ruling.
> **Filed:** 2026-11-09 — the rr-rust-privacy builder, from the operator's ruling of 2026-11-09 (rr-rust-privacy-13); number assigned by proxenos-cf

## The gap

A lost or wrongly deleted `app_store` row has no way back that does not need the subscriber:

- The entitlement database is not backed up on either ring
  (`ee/crates/proxenos-entitlementd/README.md`, "Retention and deletion").
- LLM Root presents a purchase to the service only when the subscriber opens the subscription
  screen and taps Restore, at a new purchase, or at a renewal delivered while that screen has
  been opened (beta-2 `ios/ProxenosRoot/ProxenosRoot/Subscription.swift:106-109, 163-170`,
  `SubscriptionView.swift:94, 131`). It never does so by itself at launch.
- The service cannot rebuild a row on its own. A notification never creates a row
  (`ee/crates/proxenos-entitlementd/src/appstore/fold.rs`, rule 1), and Apple's history
  endpoints are asked by the transaction id the lost database held.

So until a subscriber acts, their mesh has no relay entitlement while Apple keeps billing.

## Bounds

- Production holds only the house comp row today (beta-2
  `ee/crates/proxenos-entitlementd/README.md:533-536`), so nothing paid is at risk before the
  first paid release.
- The beta ring stays without a backup. Its testers are told to tap Restore.
- The retention sweep cannot cause this for a subscriber's row by a wrong host clock: see the
  sweep's rule in the same README section.

## What is owed

For production, before the first paid public release:

- **A short-retention encrypted backup** of the entitlement database, kept at most N days. N is
  the operator's number, and the privacy page states it as a ceiling: a row the sweep or the
  operator deleted lives on in a backup for at most N days more.
- **A restore drill** that proves a backup restores: a copy is restored into a fresh store and
  serves the rows it held.

Not owed, by the operator's ruling: LLM Root presenting its purchase by itself at launch. A bind
needs the root's signature, so it would ask for Face ID at every launch and add a contact with
the service at every launch.

See also owed/release-readiness/t14/01 (the store binds a renewal only while the subscription page is open).
