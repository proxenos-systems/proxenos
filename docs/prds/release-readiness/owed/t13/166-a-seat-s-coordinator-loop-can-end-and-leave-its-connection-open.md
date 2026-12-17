# owed/release-readiness/t13/166 — a seat's coordinator loop can end and leave its connection open

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-17 — agora-deadline, found while planning t13/165; read in the code, not run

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
