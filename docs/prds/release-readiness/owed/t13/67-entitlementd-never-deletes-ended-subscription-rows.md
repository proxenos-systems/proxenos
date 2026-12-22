# owed/release-readiness/t13/67 — entitlementd never deletes ended subscription rows

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (external TestFlight, outside beta bundles).
> **Filed:** 2026-11-09 — the rr-owed-filing builder, from the operator's decisions of 2026-11-08; number assigned by proxenos-cf
> **Fixed:** 2fda287b, b3b55b5e, 07fd82f7, #832 (2026-11-09) — entitlementd deletes a row 180 days after its paid period ends, on both rails, with `secure_delete` and the write-ahead log emptied after each delete; the sweep holds an `app_store` row Apple never reported as ended; `root delete <hash>` deletes one root's rows on request. Close text and proofs: the release-readiness PRD's T13q block (`results/T13q.jsonl`). True on a host once it runs a build that holds the change; production at the `future/0325` redeploy.

## The gap

entitlementd has no retention rule for its rows:
- An `app_store` row that goes `Inactive` is kept, not deleted, by design: the rebind bookkeeping
  needs the prior row (`ee/crates/proxenos-entitlementd/src/store.rs:58-60`, the same on beta-2).
- A comp row is deleted only by the operator's `comp remove` (`store.rs:912`). An expired comp row
  stays (beta-2 `docs/prds/release-readiness/README.md:551`).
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

## Corrections (2026-11-09, at the close)

- **The rule reads the period end alone.** "What is owed" says 180 days after "the later of the
  day it went inactive and its period end". The operator replaced that (rr-rust-privacy-4): the
  store has no column for the day a row went inactive, and its last-write stamp moves on later
  Apple events. A row that expired after Apple's billing retry is deleted up to about 60 days
  sooner than under the filed wording.
- **One row is held past the 180 days** (rr-rust-privacy-9, -14): an `app_store` row still marked
  active whose newest Apple-signed stamp is dated before its period end, until the operator
  deletes it. The filed text has no such exception.
- **No backup.** "A stated backup cadence: one rolling copy" and "Hetzner's backups: either
  turned off, or stated" are superseded (rr-rust-privacy-6): the database is not backed up on
  either ring today and the host provider's backups and snapshots stay off. Production's backup
  before the first paid release is `owed/release-readiness/t13/73`.
- **The code lines the gap cites have moved**: `store.rs:58-60` and `:912` are the lines this
  change rewrote, and the comp row the gap cites (`README.md:551`) now states the 180-day rule.

## Later (2026-12-21)

`root delete <hash>` now also deletes the rows under other roots that hold the same Apple purchase
(#1003, owed/release-readiness/t13/80). A lapsed row that is paid again can be made active by a
renewal-status notice (#991, owed/release-readiness/t13/76).
