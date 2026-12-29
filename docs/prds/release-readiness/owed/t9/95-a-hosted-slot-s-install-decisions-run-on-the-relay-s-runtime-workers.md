# owed/release-readiness/t9/95 — A hosted slot's install decisions run on the relay's runtime workers

> **Status:** Owed
> **Kind:** hardening
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None, not a release gate (the arbiter's default under rr-join-r2b-local1-triage-1; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-26 — join-r2b, from #867's local review round 1 (finding F2, `crates/proxenos-agora/src/door.rs:431` at 413c0188), declined on that PR by the arbiter's ruling rr-join-r2b-local1-triage-1; number assigned by the orchestrator

## The gap

A hosted relay decides every install into a slot inline, on the async
task that received it. That covers both intakes:

- **A member's publish.** `CoordInstallSink::publish`
  (`crates/proxenos-agora/src/slots.rs:386-391` at origin/main 514da7c3)
  calls the slot's `install_by`. That runs the install gate,
  `AuthorizedSet::from_snapshot` included, which verifies the root's
  signature and every member certificate (ECDSA P-256), under the slot's
  `std::sync::Mutex` install lock. This is on main at 514da7c3.
- **The snapshot door's submission** (#867). `SnapshotDoor::handle`
  (`crates/proxenos-agora/src/door.rs:431` at 413c0188) calls
  `decide_attributed`, which runs the door's gate
  (`AgoraState::door_gate`). That checks the signature at step 6, verifies
  the full set at step 8, and takes the same install lock for its
  decision. Step 8's set verification checks the root's signature again, so a root-signed,
  strictly newer submission verifies that signature twice. #867's first review round kept it: a
  public entry that trusts a payload verified elsewhere would be a new surface, and the cost is one
  more ECDSA verify per such submission under the door's box-wide bound.

Neither intake moves this work off the runtime's worker threads, for
example with `tokio::task::spawn_blocking`. A decision that waits on a
contended install lock, or verifies a large member list, therefore parks
a worker that the relay's and the coordinator's other tasks share. On a
box with few cores, a burst of concurrent intakes into one slot can stall
unrelated tenants' connections for the length of those decisions.

This whole item is a reading of the code. Nothing in it was measured,
the stall included.

What bounds it today, from that reading:

- The door is capped at 16 live connections box-wide
  (`crates/proxenos-agora/src/door.rs:189-197` at 413c0188) and 4 per
  source (`crates/proxenos-agora/src/config.rs:139-145` at 413c0188).
- A publish reaches the gate only from a peer the slot admits.
- The door serves nowhere yet.

## What closing it takes

1. Measure the decision's cost first: its time on a worker for the largest
   request the door accepts (16 KiB, a 67-member snapshot by
   `door.rs:191` at 413c0188), and with the install lock contended by
   concurrent publishes. That gives the basis for deciding whether to move
   it and how.
2. If the measurement warrants it, move both intakes' decisions off the
   runtime workers, the door's and the publish path's together. Fixing one
   alone leaves the other.
3. Pin it with a test showing that a decision held inside the install lock
   does not stop another tenant's task on the same runtime, with that pin
   proved to discriminate.

*(Note, 2026-12-28: #1162 did step 2 for the certificate pass. Both intakes run it beside the workers, each in its mesh's turn
(`publish_in_turn`, `decide_in_turn`), after a measurement of the pass on one machine. Two tests hold the pass and show the
workers free: `a_held_pass_leaves_the_workers_to_other_meshes` and `a_door_offers_turn_ends_with_its_pass`. Still open: the
door's early check (`door_early`) takes the install lock on a worker; of step 1, neither the largest request the door
accepts nor the contended lock was measured; and no test holds that lock while another mesh's task runs on the same runtime,
as step 3 asks.)*
