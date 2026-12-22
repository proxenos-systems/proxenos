# owed/release-readiness/t13/35 — the backend-down 503's read-failure branch is unpinned: the pool registry has no fault seam

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None: Nothing for a user or tester: both answers on the read-failure branch are
> 5xx. The cost is a test gap (a change that swaps the two arms would pass the suite), which the
> operator ruled to owe on 2026-10-30 (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-30 — rr-endpoint-503 (future/0194), #786's review thread on the read-failure branch; the operator's ruling of 2026-10-30 (owe a fault seam rather than accept the branch unpinned); number reserved by proxenos-cf
> **Fixed:** PR #993 (2026-12-21) — shipped crates/proxenos-endpoint/tests/integration/common/failing_pools.rs::FailingListPools; deviation tests only, and the stand-in always fails list_pools instead of on demand; pin crates/proxenos-endpoint::a_failed_pool_read_answers_500_where_the_answer_would_be_404; run 20261222-031222Z-83107-000000 MET 1/1; applies when always

## The gap

future/0194's down check reads the pool registry (`list_pools` in `local_down_error`,
`crates/proxenos-endpoint/src/dispatch.rs`). The read happens only when some backend in the
snapshot is Local, reads `Unreachable` and admits the request's flavor: otherwise no pool can
qualify, and the check returns before reading (since a54e6fe3), so a request with nothing local
down never reaches it. When the read happens, a failure is answered two ways, on purpose:

- on the 404 and `Unresolved` paths it is a 500, as `build_snapshot`'s own read failure is: the
  endpoint cannot tell "never existed" (404) from "restarting" (503), and a 5xx keeps a retrying
  client alive;
- on the peer-unreachable path (the `NoEligible` arm at `dispatch.rs:213`, where the engine has
  already explained a 503 naming an asleep peer) a failed read keeps that 503 in hand.

No test pins either answer. Nothing can make `list_pools` fail inside the endpoint harness: the
`PoolRegistry` trait (`crates/proxenos-pools/src/registry.rs`, 15 methods) has one implementer,
the SQLite registry, and no fault-injection seam.

## Bounds

- Both answers are 5xx, so a retrying client keeps retrying either way; the branch decides only
  which 5xx and which message it sees.
- `build_snapshot` has just read the same store on the same request (`list_routable_pools`,
  `dispatch.rs:463`), so a failure here needs the store to fail between two reads on one
  request.

## What a pin needs

- A failing `PoolRegistry` stand-in for the endpoint harness: it delegates every method to a
  real registry and fails `list_pools` on demand, leaving `list_routable_pools` working so the
  request reaches the down check.
- Pins with it, each seeding a qualifying down backend (Local, `Unreachable`, admitting the
  flavor) so the check reaches the read:
  - the peer-unreachable path: a failed read keeps the 503 naming the asleep peer;
  - the 404 path and the `Unresolved` path: a failed read answers 500.
- A splice that swaps the two arms' handling (`?` on the peer-unreachable arm, or `Ok(..)` on the
  404 arm) must turn the pins red.

## Shipped

Tests only; both answers stay as they were. `FailingListPools` stands in for the pool registry in
the endpoint's tests: `list_pools` always fails, and the read that builds the snapshot still works,
so a request reaches the down check. Each test also checks that the check tried to read.

The cited runs, at 16749544 on macOS, predictions frozen first. Two tests, each run:
`a_failed_pool_read_keeps_the_503_naming_the_asleep_peer` and
`a_failed_pool_read_answers_500_where_the_answer_would_be_404` (a row for each way to the 404).
Control `20261222-031216Z-78581-000000` VIOLATED, 2 passed. Splices, each MET at the predicted
assertion:

- the asleep peer's 503 gives way to the read error: `20261222-031219Z-80684-000000`, 1 passed,
  1 failed;
- an alias with no pool to route to ignores the read error and answers 404:
  `20261222-031222Z-83107-000000`, 1 passed, 1 failed;
- a model that resolves to nothing ignores the read error and answers 404:
  `20261222-031226Z-85096-000000`, 1 passed, 1 failed.
