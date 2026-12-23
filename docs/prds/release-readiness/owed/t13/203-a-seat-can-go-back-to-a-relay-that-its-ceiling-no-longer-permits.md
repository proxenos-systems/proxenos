# owed/release-readiness/t13/203 — a seat can go back to a relay that its ceiling no longer permits

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — mesh-client, from the measurements for t13/118

## The gap

When a relay leaves a running seat's ceiling, the seat takes it out of the endpoint's relay map and strips it from every
hint (`crates/proxenos-mesh/src/supervisor.rs`, `reconcile_relay_map`, `filter_relay_hint`). The connection library
still remembers it as an address of each peer it knew there, and uses it although it is not in the map. So a new dial
can go through it with nothing naming it. The gate or the sweep then closes the connection, and the seat dials again.

Measured on one Mac with local relays, 50 seats: each connected to a peer through a relay, closed, lost that relay, and
dialed the peer twice more by id, with a lookup that gave only its direct address. 20 of 50 first dials and 22 of 50
redials went through the removed relay, and 37 of these 42 still did after 2 seconds. Without the earlier connection:
none in 100 dials.

## Bounds

- Any peer this seat reached through that relay. Read, not run: also a peer for which a dial only named it, even if the
  connection went direct. The library keeps the relays a dial names and never prunes them.
- Read, not run: a restart of the seat clears the memory. So do 60 seconds with no connection to that peer and no dial.
  The first redials come sooner, so it can outlast several closes, and any other open connection to that peer keeps it.
- The relay was permitted before. It learns that the seat still dials, and whom. It cannot read the traffic.
- A coordinator connection can be hit too: a session on that relay is closed, and until a dial takes another path the
  seat gets no newer member list from that coordinator. Read in the code; how long it lasts was not measured.
- It counted no new connection: the seats most likely used the one they still had. Whether the library would open a new
  one from memory was not seen.
- One of two relays was removed. The loss of the last one is read, not run.
- `owed/release-readiness/t13/118` is the same relay, learned from LAN discovery.

## Candidate fix

Unverified: rebuild the endpoint when a relay leaves the ceiling (`IrohTransport::rebind`). It starts with an empty
memory, but it drops every live connection, and today such a change applies without that: the cost needs a decision. Or
ask the library for a way to forget one relay, or to refuse any relay outside its map.
