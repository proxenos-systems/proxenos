# owed/release-readiness/t13/220 — a learned coordinator that moves to another relay is still dialed over the old one

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** None
> **Filed:** 2026-12-26 — the review of the change on two coordinators in one mesh; read in the code, not run; number assigned by the orchestrator

## The gap

A seat learns of a coordinator from another coordinator's directory and starts a client for it with the relay that the
row names (`reconcile_coordinator_clients`, `crates/proxenos-mesh/src/supervisor.rs`). That client keeps this relay for
as long as it lives: a later row with another relay does not reach it. So when the coordinator moves to another relay
and the session with it is lost, every dial goes to the old relay, or to none once that relay is no longer signed. It
ends when the seat restarts, or when the client is dropped and the coordinator is learned again.

Since the same date a seat drops a learned coordinator only on another one's live word, and not within 72 hours of its
last session. Before, such a client could end at once: on another coordinator's word where that one sorts first, or on
its silence where no listing of its own was held. A later row then started a new client with that row's relay. Now its
client stays, and so does the old relay.

## Bounds

- Only a coordinator that is learned and not configured, and only one that changes its relay.
- The seat's other coordinators serve it as before, with the member list and the directory. Dials to that machine for
  other uses take their relay from the directory at each dial.
- A coordinator in `[[mesh.coordinators]]` keeps the relay that is written there, by design.

## Candidate fix

Unverified:

- After failed dials let the client try the other relays of the signed list. It must not leave a relay that worked after
  one failed dial: after a short loss of the network, a round through the others takes far longer than one more try of
  the right one.
- Or let the client read the relay of the row that counts now at each dial.
