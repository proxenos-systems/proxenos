# owed/release-readiness/t8/19 — The relay and the seats do not use relay protocol v3

> **Status:** Owed
> **Kind:** deferred-feature
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-12-15 — the iroh 1.7.0 bump lane (rr-iroh17-plan-1)

## The gap

Relay protocol v3 came in iroh-relay 1.6.0. From it on, the signature a seat
makes in the relay handshake also covers the relay URL the seat dialed, so a
hostile relay cannot pass that signature on to another relay. A 1.7.0 seat
already offers v3. A relay offers it only when its configuration names its own
relay URLs, and agora's names none, so after the move to iroh 1.7.0 every seat
and relay still agree on v2, a fleet running 1.5.0 and 1.7.0 at once included.
The interop matrix connects the two versions in every combination (record
T13ze).

## Bounds

Once a seat holds its mesh's signed snapshot it dials only the relays that
snapshot authorizes, so the hostile relay would have to be one of those.

## Candidate fix

1. agora's relay configuration names the URLs its seats dial, as iroh-relay
   asks: set explicitly, never taken from the request.
2. Decide on requiring v3. Offering it is not enough against a hostile relay,
   which can still choose v2; the minimum version that refuses v2 locks out
   every seat and relay older than iroh-relay 1.6.0.
3. Run the interop matrix again across the mixed fleet the rollout passes
   through.
