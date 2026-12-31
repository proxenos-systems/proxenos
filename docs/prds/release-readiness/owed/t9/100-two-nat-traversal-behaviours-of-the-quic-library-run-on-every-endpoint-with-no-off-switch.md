# owed/release-readiness/t9/100 — On the relay's door, any peer can start path probes and learn the machine's addresses

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** A relay that serves outsiders does not turn its door on before this is fixed (operator, 2026-12-28;
> rr-operator-3288). If the phone delivers a revocation through the door, it is fixed before the public store release
> too. NOT a relay running the door for testing (rr-door-transport-defaults-1).
> **Filed:** 2026-11-28 — join-r2b, from #867's first review round (the security review), on the arbiter's triage rr-867-round1-triage-1; number assigned by the orchestrator

## The gap

ADR 0028's door amendment, rule 5, states it. Two transport behaviours of the QUIC library cannot be turned off at the
version that we use (iroh 1.7.0):

- a peer that has completed the handshake can make the endpoint send path probes to addresses that the peer names;
- the endpoint tells the peer the machine's interface addresses.

The door of a hosted relay answers strangers, so there any stranger can use both. The door needs neither: it is dialled
directly and never looks for a better path.

Until it was split (rr-operator-3288) this item also held a seat's and the coordinator's endpoints. They are
`owed/release-readiness/t9/186` now.

## Bounds

- Only on a relay whose door is switched on.
- On one connection a peer may name at most 8 addresses at a time, the fewest that the library allows
  (`door_transport_config`, `crates/proxenos-ipc/src/transport.rs`). The door serves at most 16 connections at a time;
  one more that completes its handshake is refused only after it.
- A door that is bound to `0.0.0.0` tells the IPv4 addresses of every interface that is up, as a rule without loopback
  and 169.254.x.x addresses. One that is bound to one address should tell that one alone: read in the code, no test
  shows it.

## Candidate fix

Both are needed, neither is built. They come with a plan of their own, and rule 5 changes with them:

- **The addresses:** the relay refuses to bind the door to all addresses.
- **The probes:** a firewall rule on the relay's machine lets the door's port send only to those who wrote to it. The rule
  and its own limits come with the plan.

This item records the behaviours only, not how to drive them.
