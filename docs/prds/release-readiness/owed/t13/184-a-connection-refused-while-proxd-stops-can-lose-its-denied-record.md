# owed/release-readiness/t13/184 — A connection refused while proxd stops can lose its denied record

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-12-22 — finding 1 of review 1 on PR #1009, which left it as it was

## The gap

While proxd stops, its egress proxy still takes new connections. One that is refused then writes a `network.connection_denied` audit event and a `denied` row in `network_connections`. Nothing waits for those two writes. If the database closes first, they fail, and the record of the refusal is lost or half there.

PR #1009 makes the stop wait for the closing records of connections that were allowed. It counts a connection just before its `allowed` row (`serve` in `crates/proxenos-sandbox/src/egress/proxy.rs`), so a refused one is never counted.

By reading; no run has shown it.

## Bounds

- The refusal itself stands: the connection is not opened.
- A write that fails logs an ERROR. One that never started because proxd exited leaves nothing.
- The `network.connection_attempted` event is written first, so an attempt without a decision may be all that is left.
- It needs a refusal in the last moments of a stop. A sandbox can cause refusals, but not the stop.
- Every tier: all four serve egress through the same function.

## Candidate fix

Unverified:

- Count inside `refuse`, around its two writes, and look at the stop there as the allowed path does.
- Not by counting from the attempted event on: the count would then cover the name lookup, which can take 30 s. A stop with a slow lookup would use its whole 2 s and warn about closing records that do not exist.
