# owed/release-readiness/t9/139 — A seat that redials as its place frees can wait out a half hello

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** None
> **Filed:** 2026-12-15 — the iroh 1.7.0 bump lane, PR #946's review (rr-946-review-1)

## The gap

From iroh 1.7.0 on, a seat's QUIC ClientHello carries the post-quantum key share,
which makes it too large for one Initial datagram, so it comes in two. The
per-source cap (`SourceCap`, `crates/proxenos-ipc/src/transport.rs`) decides
once per incoming attempt, and noq-proto 1.7.0 starts a new attempt from the
second datagram once the first is refused. So one dial refused over its
source's share counts once or twice in `SourceCap::refused()`. And if a place
frees between the two datagrams, the second one takes it. That attempt can
never complete, because its first half was refused, so it holds the place as a
half hello until `INBOUND_HANDSHAKE_DEADLINE` (30 s) ends it, and for
`ENDED_HANDSHAKE_HOLD` (3 s) after that. Until then its source has one place
fewer, and a redial is refused unless another place frees.

## Bounds

The snapshot door's per-source share is 4. The coordinator's cap is off unless
set (`crates/proxenos-agora/src/config.rs:130-135`). A source is an IP address,
so seats behind one router share its four places. The case needs that source to
hold all four of them already, from one seat or several, and one of
its seats to redial just as one of them frees. The wait ends at 33 s. A hostile
peer gains nothing by it beyond its own share: the half hello takes a place its
source would have held anyway. `refused()` is read only by tests, and the cap
decides on the places a source holds, never on that count.

## Candidate fix

1. Remember a refused attempt briefly, so its second datagram is refused too.
   noq 1.7.0 has `Incoming::orig_dst_cid`, but nothing in iroh 1.7.0's source
   names it; the other candidate keys on the refused socket address for a short
   time.
2. The fix restores the exact refusal counts in T9d's three pins
   (`a_source_over_its_share_is_refused_before_any_handshake`,
   `closing_one_of_a_sources_two_connections_keeps_the_other_counted`,
   `the_wired_door_carries_the_relay_boxs_cap`) and the second one's short
   retry bound, which also removes the straddled redial PR #946's review raised.
   Each pin then needs its splice again and a `Re-verified` trailer.
