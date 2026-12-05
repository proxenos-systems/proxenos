# owed/release-readiness/t13/110 — A seat gives no warning before the mesh certificates lapse

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** After 1.0 (rr-k1-docs-picks-1).
> **Filed:** 2026-11-29 — the mesh-revocation lane (K1), from the operator's pick on how a lapse is reported (rr-k1-lapse-handling-1); number assigned by the orchestrator

## The gap

Since `future/0120`'s fix, a member is out of the mesh at its certificate's expiry instant: each seat
refuses it at the handshake and closes its connections within a tick
(`AuthorizedSet::contains_at`, crates/proxenos-mesh-cert/src/lib.rs; the transport gate in
crates/proxenos-ipc/src/transport.rs; the sweep in crates/proxenos-mesh/src/supervisor.rs). A seat
logs a WARN for each member whose certificate has lapsed and one ERROR when every other member's has
(`report_lapsed_members`). Both come AT the lapse. Nothing warns BEFORE it.

That matters most when every certificate lapses together, as a fleet's do when one ceremony minted
them all (this fleet's next deadline is 2027-02-11). From the lapse instant no member list can reach a
seat over the mesh: every seat refuses every peer, a coordinator included, so neither a coordinator
fetch nor an inbound publish delivers one. The one way in left is the snapshot file on each seat: the
new list copied there, which the seat's poll installs without the mesh
(tools/fleet/test-mesh.md, "Install without a restart"). A warning that comes only at the lapse
leaves that per-seat copy as the only remedy.

The grant plane's aging band is the nearest instrument: it fires when the seat's OWN certificate
expires within half the set's staleness ceiling, and its message names only the set's age
(`future/0116`). It does not look at the other members' certificates.

## What is owed

A warning, before the lapse, that names the members whose certificates lapse within a lead time, with
the lead time chosen on a stated basis, and a pin that it fires inside the window and not outside it.
Whether it reuses the aging band (and so rides `future/0116`'s fix) or stands beside it is the
builder's plan to propose.

## Related

- `future/0120` (resolved: membership judged at the clock) and `future/0116` (the aging warning's
  wording).
- rr-k1-lapse-handling-1 (the lapse logged at the lapse; this warning filed as its own item).
- `owed/release-readiness/t13/111` (agora's membership checks, still without the clock).
