# owed/release-readiness/t13/165 — agora's single-mesh coordinator puts no time limit on one request

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Before the repository goes public (the arbiter's default; not an operator ruling, and the operator
> may set it).
> **Filed:** 2026-12-16 — #864's review, finding 2; on main since the loop was written
> **Fixed:** PR #961 (2026-12-17) — shipped crates/proxenos-mesh/src/coord_server.rs::serve_conn; deviation the notice after an install is limited too, in both loops, the limit covers a whole frame and not progress on it, so a frame at the 4 MiB cap needs a link of about 1.1 Mbit/s (computed) and a client on a slower link redials (owed t13/167), a seat's loop that ends for another reason does not close its connection (owed t13/166), and no splice shows a seat row red alone; pin crates/proxenos-mesh/src/coord_server.rs::a_single_mesh_request_stalled_mid_frame_is_closed_at_the_deadline; run 20261217-093013Z-45340-000000 MET 0/1; applies when a coordinator serves in single-mesh mode, on agora or on a seat

## The gap

`serve_conn` (`crates/proxenos-mesh/src/coord_server.rs`) reads a request and writes its answer inside
one arm of its select loop, with no deadline. While it waits, the loop's shutdown and membership arms do
not run. The hosted loop in the same file, `serve_conn_routed`, bounds both with
`REQUEST_EXCHANGE_DEADLINE`, whose comment gives the reason.

## Bounds

- Agora in single-mesh mode only. A seat that serves coordination checks its installed set at every request,
  and its sweep closes the connection. The hosted mode has the deadline.

## Candidate fix

Unverified: bound both awaits as the hosted loop does, and ask the membership question again before the
request is answered.
