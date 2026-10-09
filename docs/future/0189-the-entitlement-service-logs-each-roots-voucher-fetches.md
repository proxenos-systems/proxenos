# future/0189 — The entitlement service logs each root's voucher fetches, with no retention bound

> **Status:** Open
> **Kind:** hardening
> **Blocking:** **Gate RELEASE** via the free-tier track (T8) of the
> release-readiness PRD (docs/prds/release-readiness/README.md, hoisted
> 2026-10-06; the operator ruled the free tier a public-release gate
> 2026-10-05). Per-root fetch timing is a conceded datum (the byzantion/phase-10
> data inventory, "the recorded liveness concession"), but its retention is
> unbounded. It blocks the proposed free relay tier, which would multiply the
> roots recorded (`future/0190`).
> **Trigger:** the free-relay-tier phase, or the first paying customer beyond
> the operator's own `comp` row, whichever comes first.
> **Related:** `docs/prds/byzantion/phase-10-billing-and-subscription.md` (the
> data inventory, item 2), ADR 0012 §2's ADR 0028 note, `future/0188` (the same
> class of gap at the relay).

## What is true today

Each successful voucher mint logs the mesh's root hash at `info`:
`tracing::info!(root = %hash_hex, row = row.id, "voucher minted")` in the
entitlement service's `routes.rs`. `subscribe.rs` logs `root=` on the
subscribe path too.

The service's `compose.yaml` sets `RUST_LOG: "info"` and configures no logging
driver limits, so these lines are kept for as long as the container's logs
are.

Seats refresh their voucher daily. So the log builds, per root:
- which days the mesh was online;
- roughly how many seats it has (one fetch per seat per day).

## Why it matters

The phase-10 inventory concedes that the service sees per-root fetch timing.
It says nothing about keeping it. As written, the log is a durable per-mesh
activity history held next to the one table that says which roots pay.

## Options (none chosen)

1. **Drop the root from the mint line**, or move the line to `debug`. Keep a
   count, not an identity.
2. **Bound the log.** Configure a retention in days (a logging driver limit, or
   journald on the host) and state it in the inventory.
3. **Both.** Option 1 removes the identity; option 2 bounds whatever is left.
