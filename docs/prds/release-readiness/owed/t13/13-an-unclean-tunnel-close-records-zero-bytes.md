# owed/release-readiness/t13/13 — an unclean tunnel close records zero bytes

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** fix-optimization
> **Blocking:** after 1.0: A tunnel that is cut, shut down or errors writes 0 bytes up and down on
> its close row, so the audit cannot say how much a revoked capability moved; the row still exists
> with `clean_close = false`, and `docs/architecture/network-policy.md:217` states the gap
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-25 — the owed/release-readiness/t13/04 builder (rr-t13-04), on the arbiter's ruling of the same day: file it now rather than fold it into t13/04's fix

## The gap

An egress tunnel that ends any way but a clean close in both directions
records `bytes_uploaded = 0` and `bytes_downloaded = 0` on its
`network.connection_closed` audit row and its `network_connections` mirror
row, however much it carried. `copy_bidirectional` returns its counts only
when it completes; the splice drops the copy future on the early exits, and an
I/O error carries no counts (`crates/proxenos-sandbox/src/egress/proxy.rs`,
`splice`).

Three paths write 0/0:

- **The revocation cut** (owed/release-readiness/t13/04): a live tunnel
  whose capability is revoked or expires is cut. So on exactly the event that
  fix records, the log can't say how much the revoked authority moved before
  the cut.
- **The daemon-shutdown arm** of a `.mesh` tunnel (`mesh_shutdown`).
  *Later (2026-12-22, PR #1009): the stop now ends plain tunnels too, so they
  also record 0/0 when proxd stops. Before, a plain tunnel still open at the
  stop got no close row. The field is now `shutdown`.*
- **A mid-stream copy error** on either branch.
  *Later (2026-12-31): a fourth path. A tunnel that is still open 5 s after proxd has seen
  its sandbox end is cut, and that close records 0/0 too.*

## Bounds

- The cut, the shutdown and the error are each still audited: the
  `network.connection_allowed` row, the close's time and duration, and
  `clean_close = false`. A cut also has its `capability.denied` row (reason
  `revoked` or `expired`). Only the byte counts are missing.
- A clean close records real counts.
- Every backend: the splice is shared by all four.

## Candidate fixes (unverified)

- Wrap both streams in a counting `AsyncRead`/`AsyncWrite` adapter whose
  counters live outside the copy future, so every exit path reads them. This
  changes the copy-error path's record from 0/0 to real counts, which is a
  behaviour change to state in its close.
- Or a hand-rolled bidirectional copy loop that keeps its counts in the
  splice's frame.
