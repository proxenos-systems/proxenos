# owed/release-readiness/t13/166 — a seat's coordinator loop can end and leave its connection open

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-17 — agora-deadline, found while planning t13/165; read in the code, not run
> **Fixed:** PR #1001 (2026-12-21) — shipped crates/proxenos-mesh/src/coord_server.rs::serve_conn; deviation each of the three ends closes with its own reason (bad-frame, no-body, answer-failed) under the protocol-error code, and agora's hosted loop, which the item does not cover, still ends by dropping its connection; pin crates/proxenos-mesh/src/coord_server.rs::a_single_mesh_session_that_cannot_go_on_closes_its_connection; run 20261222-045300Z-85113-000000 MET 0/1; applies when a seat serves coordination or agora runs a single mesh

## The gap

On a seat that serves coordination, `serve_conn` (`crates/proxenos-mesh/src/coord_server.rs`) ends its loop when a
request cannot be read as a frame, when it has no body, or when the answer cannot be written. It does not close the
connection. The supervisor's registry also holds the connection, so one that is still up stays registered with nobody
serving it.

## Bounds

- Only a seat with `serve_coordinator` on, which is off by default, and only a peer the seat admitted.
- The connection still ends when the peer closes it, when the sweep closes it, or when the seat stops.
- A wait that passes its time limit is not part of this: that path closes the connection.

## Candidate fix

Unverified: close the connection on those three exits too, with `CLOSE_PROTOCOL_ERROR`, and pin each one.

The cited run is for bad-frame. The same pin was proved for no-body (20261222-045322Z-5536-000000) and answer-failed (20261222-045335Z-17961-000000), both MET 0/1.
