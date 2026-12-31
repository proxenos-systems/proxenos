# owed/release-readiness/t9/186 — A peer can start path probes from a seat or the coordinator, and learns the machine's addresses

> **Status:** Accepted
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-28; rr-operator-3288).
> **Filed:** 2026-12-31 — split from owed t9/100 (rr-operator-3288)
> **Accepted:** this item's Bounds — two machines need both behaviours to find a direct path to each other; looked at
> again at each update of iroh

## The gap

The two behaviours that `owed/release-readiness/t9/100` names for the relay's door run on a seat's endpoint and on the
coordinator's too (`build_endpoint`, `crates/proxenos-ipc/src/transport.rs`):

- a peer that has completed the handshake can make the endpoint send path probes to addresses that the peer names;
- the endpoint tells the peer the machine's interface addresses.

## Bounds

- **Between members this is how a direct path is found.** Without it their connections would stay on the relay, or on an
  address that is already known.
- **Who can use it:** a member of the mesh; and, in the short time before a seat refuses it, somebody who dials the
  seat directly and knows its address and port (`owed/release-readiness/t8/13`). The same holds for the coordinator's
  endpoint. On a hosted relay that is a member of any mesh there and, while a mesh's place waits for its first list, a
  stranger too (`future/0058`). Except for the relay operator's own mesh, a place is new again after
  the relay restarted or dropped it; each such wait is 2 minutes at most by default. A stranger whose dial comes over
  a relay gets no answer from a seat, unless the relay names a member's id for it (`owed/release-readiness/t8/11`).
- On one connection a peer may name up to 32 addresses at a time, the library's default.
- Read in the code of iroh and noq-proto 1.7.0, and for the hosted relay in `SlotRegistry::any_admits` and
  `MeshSlot::is_warming` (`crates/proxenos-agora/src/slots.rs`). No run is recorded in which a peer names
  addresses of its own choice.
