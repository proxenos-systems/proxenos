# owed/release-readiness/t13/21 — the seal lock is daemon-wide: every revoke pauses every mint

> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** fix-optimization
> **Blocking:** after 1.0: Any revoke pauses every mint in every session for its walk: measured on
> the Mac at 110-137 ms for a 7-grant close under load and up to 277 ms for a 400-grant close.
> Accepted as measured (rr-t13-11-15, in the item). Linux and Windows are unmeasured, and the item
> requires a Linux measurement before anything is built (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — rr-t13-11 builder; the operator's ruling rr-t13-11-15 (accept the general lock as measured, file the narrower lock); number confirmed by proxenos-cf

## The gap

owed/release-readiness/t13/11's fix guards the capability engine with ONE
daemon-wide `tokio::sync::RwLock` (`CapabilityEngineImpl::sealed`,
`crates/proxenos-capabilities/src/engine.rs`). Every mint holds the read
side across its check, insert and audit row; both revoke paths (`revoke`,
and `revoke_session_capabilities` from its seal on) hold the write side
across their whole subtree walk and `capability.revoked` rows. The lock is
write-preferring, so while any revoke runs or waits, every new mint in every
session queues behind it, for a time that grows with the revoked subtree.

## Bounds (the trigger)

Measured with `session_seal_measure.rs` on an Apple M5 Max (macOS 27.2,
APFS), a file-backed SQLite store in a tempdir with the real audit log,
release build, three runs each, 8 concurrent minters:

- Closes of 7 grants every 20 ms: a mint started while a close was pending
  waited p50 20-22 ms, p99 88-111 ms, max 110-137 ms.
- One close of N grants (`seal_lock_costs_of_a_large_close`): 50 grants, the
  close 15-19 ms, the longest stalled mint 64-136 ms; 200 grants, 57-112 ms
  and 130-184 ms; 400 grants, 122-136 ms and 164-277 ms. About 0.3 ms per
  revoked grant. The stalled-mint maxima include the minters' own SQLite
  contention (max 106-205 ms with no close at all).
- The app keeps one long-lived session; each launch adds roughly 5-8
  session-bound grants, all revoked by that session's close.
- Linux and Windows are unmeasured. **A Linux measurement (odin) is required
  before a narrower lock is built**, so the change is judged on the release
  platform's numbers.

## Candidate fixes (unverified)

- The cheapest: keep the one lock but hold the write side only for the seal,
  the snapshot and each root's `mark_descendants_revoked` transaction, then
  release it and append the `capability.revoked` rows (the revocation
  generation still moves after them). `attenuate`'s ordering rests on the
  parent's `revoked_at`, read inside its read hold, so it still lands wholly
  before a walk's commit or sees the revoked parent; the stall shrinks by the
  audit-append share of the ~0.3 ms per grant. Consequence: a concurrent
  mint's `capability.issued` row can land between a cascade's commit and its
  `capability.revoked` rows, so the audit chain no longer orders those rows
  ahead of other sessions' later mints; and the ordering tests that park a
  revoke inside its first `capability.revoked` row must park inside the
  store walk instead. Raised by #778's `/review high fable` (finding 1);
  not taken there (arbiter ruling rr-t13-11-16, applying the operator's
  rr-t13-11-15).
- A per-session lock: a map of `SessionId` → lock. A mint takes the read
  side of its binding's and its issuer's sessions (two locks, ordered by id);
  a close takes its session's write side. The by-id revoke (`revoke`) and the
  attenuate race it closes need their own scope: the parent's session, or a
  per-subtree lock.
- An in-transaction persisted seal: a `sealed_at` on the session row (a
  migration) checked inside the mint's insert transaction, with the parent's
  `revoked_at` re-read there too. No in-process lock, no cross-session stall,
  and it would also answer owed t13/17 (no in-memory set to prune).
- Either must keep every guarantee the current tests pin:
  `session_seal_table.rs` (the per-path refusals, the four hold tests, the
  four revoke/attenuate ordering tests) and `session_seal_proptest.rs`.
