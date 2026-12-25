# owed/release-readiness/t13/115 — the suspend-safe expiry wait is copied in the host ssh relay and the egress proxy

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** fix-optimization
> **Blocking:** After 1.0, fixed with owed/release-readiness/t13/113 (rr-k2-review1-picks-1).
> **Filed:** 2026-11-29 — the grant-plane-live lane, from the operator's pick on a finding in its fix's first review; number assigned by the orchestrator

## The gap

The host ssh relay's re-judge wait (`HeldCapability::refusal` and `EXPIRY_POLL` in
`crates/proxenos-kernel/src/dispatch/held.rs`, owed/release-readiness/t13/14)
is a near-verbatim copy of the egress proxy's (`tunnel_refusal` and
`EXPIRY_POLL` in `crates/proxenos-sandbox/src/egress/proxy.rs`,
owed/release-readiness/t13/04): the same backoff flag, the same wall-clock
expiry wait in slices of at most 1 s, and the same select on the revocation
generation. A change to either, such as t13/113's bounded retry or a change to
how a host suspend is handled, must be made in both and can drift.

## Bounds

- *Since 2026-12-24 (owed/release-readiness/t13/219):* the host ssh relay's copy is
  `HeldCapability::refusal` in `crates/proxenos-kernel/src/dispatch/held.rs`, which the PTY attach
  uses too. There are still two copies: that one and the egress proxy's.
- The two copies agree today; each is pinned by its own door's tests.
- Nothing is wrong at runtime; the cost is a future change made twice.

## Candidate fixes (unverified)

- One shared wait, for example in `proxenos-capabilities`, that returns when
  a re-check is due, used by both doors; made with t13/113, which changes both
  loops anyway. The egress pins and the ssh pins are re-proved with it.
- The PR that changes both loops also adds the egress pin the ssh relay has
  and the egress tunnels lack, with its splice: closing another session that
  holds the parent of a live tunnel's capability cuts the tunnel.
