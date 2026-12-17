# owed/release-readiness/t13/165 — agora's single-mesh coordinator puts no time limit on one request

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Before the repository goes public (the arbiter's default; not an operator ruling, and the operator
> may set it).
> **Filed:** 2026-12-16 — #864's review, finding 2; on main since the loop was written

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
