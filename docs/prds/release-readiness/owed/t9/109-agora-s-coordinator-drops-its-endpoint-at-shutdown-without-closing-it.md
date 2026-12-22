# owed/release-readiness/t9/109 — Agora's coordinator drops its endpoint at shutdown without closing it

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** After 1.0.
> **Filed:** 2026-11-30 — join-r2b, from #867's third outside round, on the operator's answer rr-867-outside3-1; number assigned by the orchestrator
> **Fixed:** PR #1001 (2026-12-21) — shipped crates/proxenos-agora/src/coord.rs::close_within; deviation each serve loop closes the endpoint itself before it returns, as the door's does, and a stopping seat had the same drop and is fixed too (crates/proxenos-mesh/src/supervisor.rs, close_by), and the waits (at most 3 s in agora, 1 s on a seat) are unmeasured, and a loop whose own task is aborted from outside still drops its endpoint unclosed, and the lost closes were read in the code and never seen; pin crates/proxenos-agora/tests/coord/main.rs::the_single_mesh_coordinator_closes_its_endpoint_when_it_stops; run 20261222-045426Z-83850-000000 MET 0/1; applies when always

## The gap

Both of agora's coordinator loops, `serve` and `serve_hosted`
(`crates/proxenos-agora/src/coord.rs:52-98` and `104-141`, as on main), end on the shutdown token
by letting each live connection's task close it with `CLOSE_SHUTDOWN` and the reason
`"shutdown"` (`crates/proxenos-mesh/src/coord_server.rs:403`, `525`, `626`), waiting up to 5 s for
those tasks. Then they return. Neither closes the endpoint. The serve task holds the
coordinator's only `Arc<IrohTransport>` (`lib.rs:223` in `run`, `lib.rs:571` in `run_hosted`),
so the endpoint is dropped when the task ends. `IrohTransport` has no close of its own.

iroh 1.5.0 handles a dropped endpoint that was never closed with `abort`
(`socket.rs:1198-1212`), which "does not wait for any current connections or tasks to close
gracefully". Its comment in `close`, below the `close(0)` call at `socket.rs:1145`, says that only
`close` flushes queued close frames and waits for them to be acknowledged, for as long as the
peers take: iroh sets no bound of its own. So a member connected when agora stops can miss the
coordinator's shutdown close. Its client then times out instead of reading `CLOSE_SHUTDOWN`.

#867's third outside round found this on the snapshot door's endpoint, and #867 fixed it there:
the door's `serve` closes its endpoint before it returns
(`crates/proxenos-agora/src/door.rs`, at 092a7c53). The coordinator's loops are main's code. The
operator ruled them outside #867's lane and filed this item.

Not read: whether proxd's embedded coordinator (ADR 0020) drops its endpoint the same way.

This item is a reading of the code. Nothing in it was measured.

## What closing it takes

1. Agora closes the coordinator's endpoint after its serve task ends and before `run` or
   `run_hosted` returns, awaiting the close under a bound, as the door's `serve` does. Shutdown
   can then take up to that bound longer.
2. A pin that fails when the close is removed. The door's shutdown test is the model: it serves a
   transport it keeps and asserts the endpoint is closed when the serve returns.
3. proxd's embedded coordinator is read for the same drop, and either fixed here or named.

The other pins, all MET 0/1: the hosted loop, `the_hosted_coordinator_closes_its_endpoint_when_it_stops` (20261222-045435Z-94527-000000); a seat, `a_stopping_seat_closes_its_endpoint` (20261222-045442Z-7872-000000); the seat's bound, `a_seats_close_that_never_finishes_returns_at_the_lesser_bound` (20261222-045457Z-21382-000000, 20261222-045509Z-36860-000000, 20261222-045525Z-53683-000000). That answers the item's third point: proxd's embedded coordinator did drop its endpoint the same way.
