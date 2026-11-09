# owed/release-readiness/t13/67 — entitlementd never deletes ended subscription rows

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (external TestFlight, outside beta bundles).
> **Filed:** 2026-11-09 — the rr-owed-filing builder, from the operator's decisions of 2026-11-08; number assigned by proxenos-cf

## The gap

entitlementd has no retention rule for its rows:
- An `app_store` row that goes `Inactive` is kept, not deleted, by design: the rebind bookkeeping
  needs the prior row (`ee/crates/proxenos-entitlementd/src/store.rs:58-60`, the same on beta-2).
- A comp row is deleted only by the operator's `comp remove` (`store.rs:912`). An expired comp row
  stays (beta-2 `docs/prds/release-readiness/README.md:377`).
- The store sets no `secure_delete`.

## What is owed

- **Prune ended `app_store` rows.** Each is deleted 180 days after its subscription ends: the
  later of the day it went inactive and its period end. The deletes run with SQLite's
  `secure_delete` on.
- **Prune expired comp rows** on the same rule.
- **An operator delete-by-root command.**
- **A stated backup cadence:** one rolling copy.
- **Hetzner's backups:** either turned off, or stated.

## Bounds

The rebind bookkeeping that keeps inactive rows must still hold within the 180 days. The pruning
change checks what the bookkeeping reads from an inactive row, and when.
