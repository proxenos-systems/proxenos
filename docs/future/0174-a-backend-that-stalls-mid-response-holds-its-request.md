# future/0174 — A backend that stalls mid-response holds its request until the client gives up

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. Nothing in proxd ends a response whose backend
> stops sending after its headers. The endpoint's dispatch client has a connect
> timeout only. On the fleet inference plane the requester has no application
> timeout after `InfRespHeader` (by design), and the serving seat limits only
> what it writes. The QUIC idle timeout does not end it either:
> iroh's 5 s transport keepalive stops it firing while the serving seat is
> reachable. The request holds its in-flight slot, and, cross-node, its mesh
> stream and connection on both seats, until the client gives up. Read from the
> code and the gortyn/4.1 P4-8 measurement; not reproduced.
> **First flagged:** the 0.28.1 inference connection-leak fix, 2026-10-01. It
> corrected `crates/proxenos-mesh/src/inference.rs`'s comment "a stalled stream
> is the QUIC idle timeout's to kill", which holds only for an unreachable peer.
> **Owner:** founder.

## What the code does

- **Local dispatch.** `proxenos_endpoint::dispatch_clients()`
  (`crates/proxenos-endpoint/src/state.rs`) sets a 5 s connect timeout and no
  read or total timeout. Relaying a backend's response waits for as long as the
  backend keeps its socket open.
- **Fleet dispatch.** The serving seat relays that same response into the
  `proxenos/inference/1` stream. The requester's reader, in `exchange`
  (`crates/proxenos-mesh/src/inference.rs`), has no timeout after
  `InfRespHeader` (the module docs: "Post-header the requester has no
  application timeout"). iroh 1.x sets a
  5 s transport keepalive on every connection, so the ~30 s QUIC idle timeout
  never fires while the peer is reachable. That was measured by
  `measure_a_silent_accepted_stream_against_the_quic_idle_timeout`
  (`crates/proxenos-mesh/src/ssh_agent.rs`).

These end a stalled response:

- the client walks away (its dropped connection runs the three-hop cancel);
- the backend closes its socket (truncation);
- the epoch sweep tears the connection down;
- the serving seat becomes unreachable (the idle timeout then does fire).

## What it costs

While the response is stalled:

- It holds an in-flight slot on the serving backend, and on the requester's
  routing state for a remote pool. A pool with `concurrency_budget` N whose
  backend wedges N responses refuses `saturated` until those clients give up.
- Cross-node, the request's mesh connection stays registered on both seats.
  Since 0.28.1 a connection closes when its request ends, and a stalled request
  has not ended.
- On a sandbox's channel it also holds one of that sandbox's 256 open requests
  (`docs/architecture/invariants.md`, "One sandbox's inference channel is bounded").
  256 stalled ones stop that sandbox's inference, and no other's.

## Options

An idle bound between body chunks after the response header, set either in the
dispatch client or in the serving seat's relay loop. Hitting it would surface
as truncation, which the no-mid-stream-failover rule already allows. The value
needs a measurement first: the longest gap a healthy backend leaves between
chunks, per backend kind. A long silent stretch mid-response is not by itself a
wedge.

The other side has a limit: a requester that does not take the next part of an
answer within 60 s loses the rest of it, and its request's place is free. That
does not help here, because a stalled backend gives nothing to write.
