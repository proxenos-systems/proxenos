# owed/release-readiness/t13/204 — nothing warns about a mesh entry that names no relay

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — mesh-client, from the fix for t13/118, on the operator's yes (rr-t13-118-answers-1); number assigned by the orchestrator

## The gap

`relay_url` is optional in a `[[mesh.peers]]` and a `[[mesh.coordinators]]` entry (`crates/proxenos-daemon/src/config.rs`).
On a mesh that has a relay, a machine whose entry leaves it out, and that answers on no direct address, is not reached.
LAN discovery no longer supplies a relay (t13/118), and nothing tells the user the cause. For a coordinator the log says
`coordinator dial timed out` at the normal level, or `coordinator dial failed` at debug level. For another machine, the
seat's own redial says `mesh dial failed`, at debug level only. A sandbox's `.mesh` connection to it logs
`egress mesh dial failed` as a warning, which does not name the missing relay either.

An entry can stop fitting without an edit. For a mesh with no relay, `proxd join` prints `[[mesh.peers]]` entries without
one. If that mesh gets a relay later, the old entries stay, and they win over the coordinator's directory, which would
know the relay (`crates/proxenos-mesh/src/supervisor.rs`, `dial_targets`).

## Bounds

- Read in the code, not seen on a fleet.
- Not affected: a machine with no entry of its own (its relay comes from the directory), a coordinator entry that
  `proxd join` printed (it always names its relay), and a mesh with no relay.
- The way out today: add `relay_url` to the entry. For a `[[mesh.peers]]` entry with no address hints, deleting it also
  works once the coordinator's directory lists that machine.

## Candidate fix

One warning at start for each entry without a `relay_url` when the mesh has a relay, naming the entry and the way out.
Open: an entry with `direct_hints` can leave the relay out on purpose, and a relay can also arrive while the seat runs.
