# owed/release-readiness/t13/108 — an inbound mesh handshake has no deadline

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (the operator's pick of 2026-11-27).
> **Filed:** 2026-11-27 — the security review of PR #867, confirmed by a verifier; outside #867's scope, so fixed in its own PR to main; number assigned by the orchestrator

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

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
deadline bounds how long one handshake holds a slot, not how many a source opens.
