# future/0189 — The entitlement service logs each root's voucher fetches, with no retention bound

> **Status:** Resolved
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
> **Resolved:** release-readiness/T8.1 (2026-10-16) — option 3: no per-root
> identifier at `info` or above on any route, and a 14-day retention through
> journald (N17). The host's own setting is ops (`future/0283`). See the close.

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

## Close (release-readiness/T8.1, 2026-10-16)

- **Shipped:** option 3.
  - Every `info`/`warn`/`error` line on every route drops its per-root
    identifiers, matching ADR 0028 binding rule 10's list: the root hash,
    row ids (the mint line, the notification fold, the environment-scope
    warning, the rebind refusals) and the purchase's transaction id.
  - reqwest renders a request URL into its transport error. The App Store
    status URL ends in the original transaction id, so the bind path's
    rail-unavailable `error` line now takes the error `without_url()`.
  - `compose.yaml` sends the container's logs to journald and names the
    bound: 14 days, through the host's `MaxRetentionSec` (N17, ruled
    2026-10-15). Docker's `json-file` and `local` drivers rotate by size
    only, so a bound in days lives in the host's journal.
- **Deviation:** the 14 days is configured in the repo but enforced on the
  host, and a host setting is ops. `future/0283` carries it with the move
  of the hosting infrastructure. journald's default has no age limit, so
  until then the bound is unenforced. Both entitlementd compose projects
  share that host's journal and its one bound.
- **Pinning test, proved to discriminate:**
  `entitlementd::no_route_logs_a_per_root_identifier` runs a bind, a rebind
  to another root, mints, an unknown root and a folded notification at
  `info`. It greps the log for each root's hash and key (as hex prefixes),
  the hash as a `[u8]` array, and the transaction id. It fails with
  `root = %hash_hex` spliced back into the mint line, and again into the
  bind line. Row ids are small integers no value grep can tell apart from
  other digits; their removal is pinned by review.
