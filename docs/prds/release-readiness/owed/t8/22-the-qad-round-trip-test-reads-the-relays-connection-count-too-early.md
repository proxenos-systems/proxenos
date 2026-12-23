# owed/release-readiness/t8/22 — the QAD round-trip test reads the relay's connection count too early

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** None (the arbiter's default; the operator may set it).
> **Filed:** 2026-12-22 — the orchestrator, from first-try failures in CI's `macos` job
> **Fixed:** the commit that files this item (2026-12-22) — shipped crates/proxenos-agora/src/relay.rs::the_qad_listener_returns_the_probers_own_address; deviation none; pin proxenos-agora::the_qad_listener_returns_the_probers_own_address; run 20261223-073226Z-60712-000000 MET 0/1; applies when always

## The gap

`the_qad_listener_returns_the_probers_own_address` (`crates/proxenos-agora/src/relay.rs`) asserted
`qad_connections >= 1` as soon as the client had its address. iroh-relay 1.7.0 counts a connection in that
connection's own task, once the task wakes from the finished handshake (`src/quic.rs`, `handle_connection`). The
client can have its address before that, and then the test failed although the relay worked.

Four `macos` jobs on GitHub's runners failed on it and passed on the second try: 158339578242, 158354095139,
158356560878 and 158374780668, all of 2026-12-23 (UTC).

## Bounds

- A fault of the test. The relay counts every connection whose handshake finishes, but it can do so after the test
  read the count.
- **The cause, shown:** with the relay's count delayed by 500 ms, the old test fails at that assertion (run
  20261223-073339Z-76509-000000, MET 0/1) and the new one passes (run 20261223-073309Z-63605-000000, VIOLATED 1/0).
- **On the published relay:** on a loaded Mac (36 busy loops on 18 cores, 36 tests at once at utility priority) the
  old test failed at that assertion in 10 of 138 runs, the new one in none of 424. Without that load the old one
  passed 2,000 of 2,000.
- With the tests at background priority under that load, the address itself took more than 15 s in all four runs that
  finished. The fix does not change that.
- The test's client still asks the local router for a port (t8/21). These runs were held to loopback.

## Candidate fix

Shipped: the test waits for the count inside the 15 s that it already had for the address. No longer limit, no retry.

The test still fails when the relay does not count: with `metrics.qad_connections.inc()` taken out of a copy of
iroh-relay 1.7.0, it fails with "the relay counts the QAD connection in time" (the run in the close line). Control on
the published relay: run 20261223-073217Z-60378-000000, VIOLATED 1/0.
