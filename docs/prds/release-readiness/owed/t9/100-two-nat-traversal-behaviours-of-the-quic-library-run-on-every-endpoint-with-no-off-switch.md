# owed/release-readiness/t9/100 — Two NAT-traversal behaviours of the QUIC library run on every endpoint, with no off switch

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** NOT a relay running the door for testing. Its Blocking for the public store release is set once the fix is sized (the operator's pick, rr-door-transport-defaults-1).
> **Filed:** 2026-11-28 — join-r2b, from #867's first review round (the security review), on the operator's ruling rr-867-round1-triage-1; number assigned by the orchestrator

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

## The gap

ADR 0028's door amendment, rule 5, now states the gap. At the pinned version of the QUIC
library, two transport behaviours cannot be turned off:

- a peer that has completed the handshake can make the endpoint send path probes to addresses
  that peer names;
- the endpoint tells the peer the machine's interface addresses.

Both run on every endpoint the shared builder makes (`build_endpoint` in
`crates/proxenos-ipc/src/transport.rs`), not only on the door's. The door's own limits (#867's
first review round) bound what one connection can make it buffer; they do not turn these off.
On the door, any stranger who completes a handshake can use them. Whether a peer the admission
hook refuses can use them on a seat or the coordinator was not traced.

## Options

- An upstream change to the library that makes both behaviours switchable.
- A patched copy of the library.
- Binding one specific address, which narrows what the second behaviour discloses but does not
  stop the first.
- Narrowing the addresses a peer may name for NAT traversal to the library's floor, which
  narrows the first behaviour without stopping it. Done on the door's endpoint since #867's
  second security review (`door_transport_config`); not on the other endpoints.

This item records the behaviours only, not how to drive them.
