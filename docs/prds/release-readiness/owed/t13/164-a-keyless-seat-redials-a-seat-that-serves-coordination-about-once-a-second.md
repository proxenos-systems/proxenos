# owed/release-readiness/t13/164 — a keyless seat redials a seat that serves coordination about once a second

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** fix-optimization
> **Filed:** 2026-12-16 — coordinator-roles part 1, read from the code, not seen on a fleet
> **Fixed:** PR #1015 (2026-12-22) — shipped crates/proxenos-mesh/src/coordinator.rs::lengthens_the_wait; deviation the wait grows to about a minute when the coordinator ends a session before one whole pass is answered, not only before one completed request, and a keyless seat is not parked, so it still redials about once a minute, and a close that comes more than half a second (a chosen wait) after the stream ended counts as a lost connection and is redialed soon, and the tests run on a stand-in connection; pin crates/proxenos-mesh/src/coordinator.rs::a_coordinator_that_closes_before_any_answer_is_redialed_with_a_growing_wait; run 20261222-121713Z-43540-000000 MET 0/2; applies when always

## The gap

A seat whose own certificate holds no capability key may dial `proxenos/coord/1`, and another seat that
serves coordination refuses that connection after the handshake. The dial can return before the
refusal arrives. The client in `crates/proxenos-mesh/src/coordinator.rs` then counts a session as
connected, and when it ends it sets the backoff to its first step, 1 second plus jitter
(`backoff_delay`). So it can redial about once a second, with two INFO lines each time
(`coordinator_connected`, `coordinator_disconnected`), for as long as the seat has no key.

## Bounds

- Only a seat that is itself keyless does this, and only toward another SEAT. Agora serves such a
  member as before.
- Nothing is served and nothing is exposed. The cost is handshakes and log lines.
- Milestone 3 of coordinator-roles stops it for coordinators learned from the directory. One named in
  the config keeps retrying.

## Candidate fix

Either, both unverified:

- Raise the backoff when a session ends without one completed request, as a relay refusal does now.
- Park a target that closed with the keyless reason until the next installed snapshot, as a target
  that is not a member is parked.
