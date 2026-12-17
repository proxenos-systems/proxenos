# owed/release-readiness/t13/164 — a keyless seat redials a seat that serves coordination about once a second

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** fix-optimization
> **Filed:** 2026-12-16 — coordinator-roles part 1, read from the code, not seen on a fleet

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
