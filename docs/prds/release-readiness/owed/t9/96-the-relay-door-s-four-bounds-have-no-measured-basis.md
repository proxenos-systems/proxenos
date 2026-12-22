# owed/release-readiness/t9/96 — The relay door's six bounds have no measured basis

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None (the operator's pick, rr-arb172-answered-1)
> **Filed:** 2026-11-26 — join-r2b, from the relay door's held ADR text (ADR 0028's door amendment, rule 7), on the operator's ruling rr-arb171-answered-1; number assigned by the orchestrator

## The gap

The snapshot door's five bounds are the build's values, marked provisional
in code (`DoorBounds::PROVISIONAL`, `crates/proxenos-agora/src/door.rs:189-198`
at f30504e3; the answer linger, a private constant until then, joined it at
e33910e4, `door.rs:206-219`):

| Bound | Value | Basis |
|---|---|---|
| Request size, capped before any parse | 16 KiB | Chosen. The code's doc says it holds a 67-member snapshot, or 59 members with capability keys (`door.rs:190-192`). |
| Read deadline, accept to a complete request | 10 s | Chosen |
| Answer deadline, the answer's write and the stream's shutdown | 5 s | Chosen |
| Answer linger, the wait for the submitter's close after a delivered answer, its permit held through it | 2 s | Chosen |
| Live door connections on the box | 16 | Chosen |

None of the five was measured. The door's default per-source share of 4
(`DOOR_CAP_WHEN_ABSENT`, `crates/proxenos-agora/src/config.rs`) is computed
from the last: a quarter of 16. ADR 0028's door amendment, rule 7, says so
and names this item.

Since #867's first review round the door's endpoint also has QUIC limits of its own, derived from
the request cap (`door_transport_config`, `crates/proxenos-ipc/src/transport.rs`):

| Limit | Value | Basis |
|---|---|---|
| Bidirectional streams per connection | 1 | Chosen: a request is one stream |
| Unidirectional streams per connection | 0 | Chosen: the door uses none |
| Stream and connection receive windows | the request cap + 1 byte | Derived from the cap: the most one connection can make the door buffer unread. The windows bound buffering, not a request's size (the cap is the door's read limit). |
| Incoming datagram buffer | none | Chosen: the door uses no datagrams |

By reading the settings and the library's source, not measured: one connection can then hold about
16 KiB of stream data plus the library's 16 KiB handshake buffer. Its pin
(`the_door_endpoint_bounds_a_strangers_buffering_near_its_request_cap`) shows only that a 1 KiB
write stays blocked for a second against a 16-byte cap, and that a second stream cannot open.

Since #867's second security review the door's `serve` also waits for its endpoint's close for at
most `ENDPOINT_CLOSE_BOUND`, 3 s, a private constant in `crates/proxenos-agora/src/door.rs`. It is
chosen from the QUIC library's own comment, which puts its probe timeout at "usually 3 seconds", and
it is unmeasured. The library's own wait for its peers has no bound. The bound equals the library's
usual probe timeout, so it has no headroom over a close that needs the whole of it.

Since #1001 (2026-12-21) `ENDPOINT_CLOSE_BOUND` is shared inside the crate, and agora's two coordinator loops wait on it too when they stop. The measurement asked for below covers their peers as well: members of a mesh, not only submitters at the door. A stopping seat has a bound of its own, `STOP_CLOSE_BOUND`, 1 s (`crates/proxenos-mesh/src/supervisor.rs`), also chosen and unmeasured.

The answer linger holds the door's permit, so whether another submitter's attempt was answered or
refused shows in the door's capacity while its linger runs. That is one bit about an attempt the
observer must already be able to attribute; the refusing step, the epoch and the slot stay hidden.
#867's second security review found it; the operator chose a stated limit here over freeing the
permit before the linger, which the linger's ruling (rr-867-door-linger-1) and its pin keep.

Those limits do not reach the endpoint's queue of waiting attempts (#867's second outside round,
rr-867-outside2-1). At noq-proto 1.5.0's defaults (`config/mod.rs` 254-256) it holds 10 MiB per
waiting attempt, and 100 MiB and 65,536 attempts per endpoint. Attempts wait there from the bind to
the first accept, and while `MAX_INFLIGHT_HANDSHAKES` (64) handshakes are in flight, as accept is
then not polled. iroh 1.5.0 exposes no setting for it. Read from the library's source, unmeasured;
the door's endpoint doc (`door_transport_config`) says the same.

This item is a reading of the code and the held ADR text. Nothing in it was
measured.

## What closing it takes

1. For each bound, a measured basis, recorded in rule 7 in place of
   "chosen":
   - the request cap against the snapshot sizes real meshes send;
   - the read deadline against a join's time from accept to a complete
     request over a real relay path;
   - the answer deadline against a joining machine's read of the answer;
   - the answer linger against a joining machine's close after it reads
     the answer;
   - the endpoint-close bound against how long real peers take to
     acknowledge a close;
   - the box-wide bound against what concurrent joins need, and the door's
     memory per connection, its QUIC limits' per-connection figure included;
   - the waiting-attempt queue's memory per endpoint, before the first
     accept and at the handshake bound.
2. Any bound the measurement moves is changed in code with a pin, and the
   door's default share is recomputed if the box-wide bound moves.
3. Each measurement is cited by run id in rule 7's text and in this item's
   close.
