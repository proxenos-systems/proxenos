# owed/release-readiness/t13/167 — a coordinator client on a slow link redials at the same short delay

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** fix-optimization
> **Blocking:** None
> **Filed:** 2026-12-17 — agora-deadline, the local review round of t13/165's fix; read in the code and computed, not run

## The gap

A coordinator gives each wait on a peer 30 seconds (`REQUEST_EXCHANGE_DEADLINE`,
`crates/proxenos-mesh/src/coord_server.rs`). The limit covers the whole frame, not progress on it. A client whose link
is too slow for its frame loses the session, redials, and starts the same frame again.

- The client's back-off starts again at 1 second after every session that ends this way
  (`crates/proxenos-mesh/src/coordinator.rs`, the end of `run`), so the delay never grows.
- The cause does not show at the default log level. The coordinator logs it at debug. The client logs that the
  coordinator disconnected, without the close code or its reason.

## Bounds

- What a client sends, such as a published snapshot, must arrive whole within the limit. At about 320 bytes a member, a
  snapshot of 1,000 members needs about 85 kbit/s; a 4 MiB frame, the largest allowed, needs about 1.1 Mbit/s.
- What a client is sent waits on the link only past the default stream window, about 1.25 MB. A smaller answer is handed
  over at once.
- The seat keeps its installed snapshot and its other connections.

## Candidate fix

Unverified: let the client's delay grow while its sessions keep ending on the request limit, and log the close reason
at the default level, once for each change of reason.
