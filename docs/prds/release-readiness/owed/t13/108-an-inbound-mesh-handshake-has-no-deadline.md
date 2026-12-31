# owed/release-readiness/t13/108 — an inbound mesh handshake has no deadline

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (the operator's pick of 2026-11-27).
> **Filed:** 2026-11-27 — the security review of PR #867, confirmed by a verifier; outside #867's scope, so fixed in its own PR to main; number assigned by the orchestrator
> **Fixed:** e79c4000 (2026-11-27), with bf1a799c (2026-11-27), 3d0b383f (2026-11-28) and
> 131a919f (2026-11-28) — each inbound handshake `IrohTransport::accept` drives has a deadline,
> `INBOUND_HANDSHAKE_DEADLINE` (30 s, a stated reason equal to proxenos-mesh's dial bounds, not a
> measurement): one not complete by it fails, is logged at debug and frees its slot, in the
> accept arm and the endpoint-closed drain. A compile-time check beside each of the five dial
> bounds holds it not above the deadline. Pinned by
> `a_handshake_that_never_completes_frees_its_slot_by_the_deadline`, proved to discriminate at
> 131a919f (record T13za): splice S1r (`cf3f982f73ab6e4c`, the deadline removed)
> `20261128-162531Z-53076-000000` MET, 1 selected / 1 failed; splice S2 (`a6960b6677cb5cd3`, the
> stalled dialers take no slot) `20261128-162525Z-52933-000000` MET, 1 selected / 1 failed;
> control `20261128-162544Z-53274-000000` VIOLATED, 1 selected / 0 failed.
> Not pinned: the abandoned connection's release on expiry, read from iroh 1.5.0's and noq
> 1.5.0's source. Deviations: the constant is public; an expired handshake logs its own
> message; the pin asserts more than `MAX_INFLIGHT_HANDSHAKES` started, not exactly one more.
> The full close text is T13za's (README).

## The gap

`IrohTransport::accept` (`crates/proxenos-ipc/src/transport.rs`) drives inbound handshakes
concurrently, up to `MAX_INFLIGHT_HANDSHAKES` (64), and awaits each one with no deadline of its
own. The comment on the `inflight` field assumes the QUIC idle timeout bounds a stalled peer.
It does not: a peer can keep a handshake from completing, and that handshake keeps its slot.
With every slot held this way, the loop takes no new connection on that endpoint, and no
counter moves. The endpoint-closed drain in the same loop awaits the same futures the same way.

Every endpoint built on this transport shares the loop: a seat's mesh ingress (proxd) and the
relay box's coordinator endpoint (agora). The concurrent accept loop and its bound came in with
PR #47.

## Its bounds

It denies new connections on one endpoint, and it is reachable by anyone who can reach that
endpoint. Nothing is read, written or admitted that should not be: a handshake that never
completes never reaches the admission hook, and no connection the loop already returned is
touched.

## What is owed

A deadline on each inbound handshake, one named constant beside `MAX_INFLIGHT_HANDSHAKES`
with its basis stated: a handshake that has not completed by it fails, is logged like any
failed handshake, and frees its slot, in both the accept arm and the drain. A test pins it,
proved to discriminate by a splice that removes the deadline.

Not in this item: a per-source cap on handshake slots (PR #867's change) and a rate limit. The
deadline bounds how long one handshake holds a slot, not how many a source opens; that limit is
owed t13/109.

*(2026-12-29: at a seat a handshake whose first message came by relay is now given up after 10
seconds, `SEAT_RELAYED_HANDSHAKE_DEADLINE`; every other one keeps the 30.)*
