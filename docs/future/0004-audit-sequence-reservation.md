# future/0004 — Audit write-path: sequence-reservation to decouple `check` latency

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking; implement with the v1.0 network-policy /
> egress-proxy work. The fail-closed deny contract it carried landed early
> (commit `19f7508`)
> **Note:** Optimization (hot-path latency). Carried a security-adjacent
> contract (fail-closed denials) that has now been pinned independently —
> see "Split out now — DONE" below.
> **First flagged:** May 2026 design review of `engine::check` ↔ `proxenos-audit`.
> **Owner:** founder
> **Tracking:** not addressed in v1.0 foundation; sequence the implementation
> with the v1.0 network-policy / egress-proxy work (the consumer that creates
> the per-connection `check` load this addresses). The phase-independent
> fail-closed deny test already landed (commit `19f7508`).
> **Related:** [future/0104](0104-policy-scoped-audit-compliance-record.md)
> defines the proposed compliance profile's audit-before-effect durability
> requirement; a reserved sequence is not a persistence acknowledgment.

## Summary

`CapabilityEngineImpl::check` appends to the audit log on **both** outcomes —
`capability.checked` on success, `capability.denied` on failure (via
`emit_denied`). Each append goes through `SqliteAuditLog::append`, which holds a
process-wide `tokio::sync::Mutex<()>` (`write_lock`) across the full write
transaction:

```
append:  write_lock.lock().await
      →  pool.acquire().await
      →  "BEGIN IMMEDIATE"
      →  SELECT sequence, entry_hash … ORDER BY sequence DESC LIMIT 1   (read chain head)
      →  compute_entry_hash(…)                                          (SHA-256)
      →  INSERT …
      →  "COMMIT"
```

So a capability check is not an in-memory operation: it blocks on a global
mutex, a pooled connection, and a three-statement SQLite write transaction
whose `SELECT` of the chain head is mandatory because sequence `N+1`'s
`prev_hash` *is* `N`'s `entry_hash` — the hash chain is intrinsically serial.

Today this is fine: v1 is single-user, one task at a time, and the SQLite tuning
is already correct for it (WAL journal + `synchronous = NORMAL`, so commits
append to the WAL and only the periodic checkpoint fsyncs; the 8-connection pool
is collapsed to one writer by `write_lock`, which is the right call since the
chain cannot be sharded anyway).

The coupling becomes load-bearing once the **egress proxy calls `check` per
connection** (the v1.0 `NetworkPolicy` re-check). At that point a burst of N
concurrent connections becomes N serialized SQLite transactions, each waiting on
the prior's `COMMIT`, and authorization throughput is pinned to single-threaded
audit-append throughput. A second, load-independent problem also lives here: a
denial whose audit append fails currently propagates as `Err` (the `?` in
`emit_denied`), not as a denial — see "Split out now."

## The change

Split the audit write path by **cost**, not by table.

1. **Reservation (synchronous, serialized, no `.await`).** Keep the chain head
   in memory (`ChainHead { sequence, entry_hash }`) behind a `std::sync::Mutex`,
   initialized from the DB head at `open()` (the squashed migration `0001`
   seeds the genesis row; `0002` recreates the table preserving it byte-exact). To reserve: lock → `sequence = head.sequence + 1`,
   `prev_hash = head.entry_hash` → compute `entry_hash` via the **existing**
   `compute_entry_hash` / `HashInput` → advance the head → unlock. This is the
   only step that must serialize, and it costs a lock plus a SHA-256, with no
   DB round trip on the hot path.

2. **Persistence (single background writer task).** A `tokio` task owns one
   connection and drains an ordered queue, batching contiguous rows into one
   `BEGIN IMMEDIATE … COMMIT`. Because rows are enqueued **under the same lock**
   that assigns sequences, queue order == sequence order == commit order, so the
   DB never persists a gap after a commit. A lost row (see durability boundary)
   only shortens the persisted chain; it never forks it.

3. **Two caller paths on the `AuditLog` trait.**
   - `append` (durable, async): reserve → enqueue → **await** the row's commit.
     Returns `Err` on commit failure. Used by `emit_denied` and anything
     fail-closed.
   - `append_deferred` (synchronous, no `.await`): reserve → enqueue → return
     the `AuditEntry` (with a real, already-assigned `sequence`) immediately.
     Used by the `check` success path.
   - `flush` (async): a barrier that resolves only after all rows enqueued
     before it commit; call before `verify` and on graceful shutdown.
   - New `AuditError::WriterStopped` for "the writer task is gone."

The only shipped-code change is the engine seam:

```rust
// deny path — UNCHANGED: durable + fail-closed
self.emit_denied(id, &required_kind, reason, &context, true).await?;

// success path — was: self.audit.append(checked).await?
//                now: reserve + enqueue, return immediately
let entry = self.audit.append_deferred(build_event(/* checked payload */))?;
Ok(CapabilityCheckPass::new(id, entry.timestamp, entry.sequence))
```

The pass token still carries a real, monotonically-assigned `audit_sequence`, so
the forensic "this action was authorized by this entry" property holds — the row
simply persists a few milliseconds later. Ordering is total because both paths
assign sequences under the same lock.

## Durability boundary (the reason this is "later," not "free")

Deferred rows sitting in the queue at the moment of a crash are **lost**. This is
acceptable **only** for events whose authorized action either (a) also did not
durably happen, or (b) emits its own durable effect record downstream. A lost
`capability.checked` row qualifies: the action it authorized is performed by the
handler that consumes the `CapabilityCheckPass`, and that handler emits its own
audit events for any consequential effect. **Denials and authorization-relevant
failures must use the durable path** — you must never signal a deny you did not
record. Taking this crash-durability tradeoff before the per-connection load
exists is a cost for no benefit, which is why implementation is deferred.

## Why this is "do later" (but capture now)

- **No load today.** Single-user, one task at a time. The current synchronous
  path is correct and fast enough. The coupling only bites under the egress
  proxy's per-connection `check` calls.
- **It introduces a durability regression** (deferred-row loss on crash) that is
  only justified once the throughput it buys is needed.
- **It is genuinely cheap to land later** because it requires **no schema
  migration and no hash-format change** — `HashInput`, `compute_entry_hash`, the
  `audit_entries` columns, and `GENESIS_HASH` are all untouched; only the write
  path changes. Deferring costs nothing in future rework.

Recording the deferral here (per `docs/future/README.md`: "an existing v1/v2 PRD
deliberately defers something — record the deferral here") keeps the design from
getting lost between now and the proxy work.

## Split out now — DONE (commit `19f7508`)

The **fail-closed deny contract** did not depend on this refactor, so it was
pinned ahead of it:

- A fault-injecting `AuditLog` decorator (`FaultInjectingAuditLog`, test-local in
  `crates/proxenos-capabilities/tests/engine.rs`) flips `append` to `Err` on
  demand via an `AtomicBool`.
- The behavior **was** failing open — that was the finding. `check`'s deny arms
  used `emit_denied(...).await?`, so an audit-append failure during a denial
  short-circuited into `CapabilityError::AuditWrite`, which the dispatch layer
  maps to the retryable wire code `internal`. The denial was lost.
- The minimal fix landed **engine-side**, not at the dispatch boundary: by the
  time dispatch sees `AuditWrite` the deny reason is already gone, so the fix
  has to live where the deny reason and the audit error coexist. New
  `emit_denied_fail_closed` helper logs the audit failure but returns the
  substantive denial. The `denial_fails_closed_when_audit_append_fails` test
  guards it.

This test must continue to pass after the sequence-reservation refactor (the
deny path stays durable), so it also de-risks the refactor.

**Still open (deferred with this refactor):** whether an audit-write failure
during a denial should additionally trip a process-level health-degraded alarm
beyond the error log. It ties to the writer-task-death policy below.

## When this becomes worth implementing

- **The egress proxy starts calling `check` per connection** (v1.0 network-policy
  framework). This is the trigger.
- **Authorization latency shows up in a hot path** — e.g. per-connection checks
  visibly tracking WAL-commit latency under concurrent sandbox egress.

## What "addressed" looks like

- `SqliteAuditLog` reserves sequences synchronously under a `std::sync::Mutex`
  over an in-memory `ChainHead`; a background writer task persists rows in an
  ordered, batched fashion.
- `AuditLog` exposes `append` (durable), `append_deferred` (sync), and `flush`;
  `AuditError::WriterStopped` exists.
- `engine::check` uses `append_deferred` on success and keeps `append` on the
  deny path.
- The on-disk format is unchanged: existing chain-integrity, ordering, and
  genesis-hash round-trip tests pass **without modification, and without a new
  migration**.
- A new test asserts that durable and deferred appends interleaved on one chain
  produce a gap-free, hash-valid chain after `flush`.
- The fail-closed deny test (above) still passes.
- A decision is recorded for the two open questions below.

## Open questions (resolve before implementing)

- **Queue discipline.** Unbounded channel (simplest; `unbounded_send` keeps
  reservation non-blocking and non-async, but risks memory growth under
  sustained overload) vs. bounded channel with an inline-durable fallback on
  `Full` (backpressure; degrades to today's behavior under overload).
  *Recommendation: bounded with fallback.*
- **Writer-task death policy.** Fail-stop the daemon, or degrade all callers to
  inline-durable appends? Ties to whether an audit-write failure during a denial
  should also trip a process-level health-degraded alarm.
- **Poisoned reservation mutex.** A panic mid-reservation poisons the
  `std::sync::Mutex` and every later reserve panics — acceptable fail-stop for an
  integrity chain (better than silently forking), but it wants a watchdog /
  restart story.
- **Compliance-profile durability.** Under future/0104, an in-memory reservation
  or deferred enqueue cannot release a covered effect before the configured
  persistence barrier. Batch appends may still share that barrier, with callers
  waiting for acknowledgment. SQLite WAL with `synchronous = NORMAL` does not
  itself promise power-loss durability for every committed transaction; choose
  and fault-test the barrier for the profile's stated failure model. Auditing
  safety reductions remains best-effort with sticky degradation, so a failed
  write never requires retaining revoked authority. Sequence continuity alone
  cannot detect a missing event that was never assigned a sequence.

## Cross-references

- [future/0104](0104-policy-scoped-audit-compliance-record.md) — coverage,
  persistence barriers, degraded health and off-box delivery; this optimization
  must preserve the selected profile's guarantees.
- `crates/proxenos-audit/src/sqlite.rs` — `SqliteAuditLog::append`, `append_inner`,
  the `write_lock` and `BEGIN IMMEDIATE` transaction.
- `crates/proxenos-audit/src/hash.rs`, `lib.rs` — `HashInput`,
  `compute_entry_hash`, `GENESIS_HASH`, migration `0001` genesis seeding
  (preserved byte-exact through `0002`) — the format that must NOT change.
- `crates/proxenos-capabilities/src/engine.rs` — `check`, `emit_denied`; the
  success-path seam that switches to `append_deferred`.
- `crates/proxenos-capabilities/src/pass.rs` — `CapabilityCheckPass`, which
  carries the `audit_sequence` reserved synchronously.
- v1.0 network-policy / egress-proxy PRD (when written) — the consumer that
  triggers this work; the proxy's per-connection `NetworkPolicy` re-check is the
  load source.
