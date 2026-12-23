# owed/release-readiness/t13/118 — The relay ceiling is not applied to a relay that LAN discovery returns

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T13: the item names T13's lane as owner; its fate under REL-9): a seat
> can connect to a relay that its signed ceiling leaves out, and can then close a good connection to
> its coordinator for that reason, again and again.
> **Filed:** 2026-11-29 — the mesh-revocation lane (K1), from PR #891's first review, as "a coordinator connection's path at connect is unmeasured"; measured and widened 2026-12-22 by mesh-client
> **Fixed:** PR #1016 (2026-12-22) — shipped crates/proxenos-ipc/src/transport.rs::DirectAddrsOnly; deviation every relay URL that LAN discovery names is dropped, a permitted one too, because the mDNS record is not signed, and a seat also stops announcing its own relay on the LAN, and a peer that answers on no direct address is reached only through a relay that the directory or the config names (nothing warns about an entry without one, owed t13/204), and a relay that iroh remembers for a peer can still be used after it leaves the ceiling (owed t13/203), and the tests inject the lookup's answer, so real mDNS was not run; pin crates/proxenos-ipc/src/transport.rs::a_lan_answer_gives_a_dial_its_direct_address_and_no_relay; run 20261222-201506Z-36548-000000 MET 0/2; applies when a seat uses LAN discovery

## The gap

A seat holds the relay hints it composes to its relay ceiling. LAN discovery also returns a relay address, from the
other machine's mDNS record, and that one went to the connection library unchecked
(`crates/proxenos-ipc/src/transport.rs`, `build_endpoint`). The library uses a relay whether or not it is in the seat's
own relay list.

The seat then reads its connection as going through a relay outside the ceiling. `Gate::refusal`
(`crates/proxenos-mesh/src/coordinator.rs`) closes a coordinator connection for that, and the registry sweep closes the
others.

The mDNS record is not signed. Anyone on the same LAN can name a relay in it for a machine whose id they know.

## Measured

2026-12-22, on one Mac, with local relays and the lookup's answer injected; 50 seats per case, a first dial and a redial:

- Dialed by id alone, as every coordinator is once its excluded hint is stripped: 9 of 50 first dials and 20 of 50
  redials read as the excluded relay before the first request.
- A first dial left that relay within 8 ms. A redial was still on it 2 seconds later, when the reading stopped.
- The excluded relay got a connection from every seat that had a relay of its own, also where the path read direct.
- A seat bound without any relay: none seen in 300 dials, and no connection to the excluded relay.
- A seat that lost that relay from its list while it ran: 35 of 100 dials went through it. The control, where the lookup
  gave only the direct address: none in 100.
- With the relay addresses dropped from the lookup's answers: none in 700 dials, the cases above included.

## Bounds

- Who meets it: a seat that uses LAN discovery (on by default on Linux and Windows, off on macOS), with at least one relay
  in its ceiling, on one LAN with a machine that announces another relay.
- What the relay learns: the seat's network address and endpoint id. It cannot read the traffic or stand in for a peer.
- A seat that loses a relay from its ceiling while it runs is exposed too, because the relay transport stays until the
  next start. Run with one of two relays removed; the loss of the last one is read, not run.

## What is owed

Drop every relay address that LAN discovery returns, keep the direct addresses, and pin it for a bind and a rebind. The
gate and the sweep stay as the backstop.

## Related

- `owed/release-readiness/t13/203` (the relay addresses that iroh remembers of a peer: the same relay, another way).
- `owed/release-readiness/t13/92` (the relay check on coordinator connections).
- `future/0120` and `owed/release-readiness/t13/116` (the same coordinator client).
