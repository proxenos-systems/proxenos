# future/0059 — a hosted mesh's coordinator directory is never populated

> **Status:** Resolved
> **Kind:** defect
> **Severity:** medium
> **Resolved:** byzantion/10.6b (2026-08-06) — commit `74e9c47`, via fix (1)
> below, the prescription this note already preferred.
> **Blocking:** Was not blocking a release, but it DID break the running fleet
> the moment fsn1 turned the hosted gate on. The original **minor** rating was
> corrected upward from live evidence — see "What the severity call got wrong"
> below (the scale here tops out at `medium`; the blast radius was fleet-wide).

Found reviewing the byzantion/10 audit fixes (tranche B, 2026-08-03); filed
there as **P31**. Pre-existing since byzantion/10.2 — not a tranche-B
regression.

## The defect

`proxenos-mesh/src/coordinator.rs::session` sends its `DirPublish` self-publish
as the **first** frame of a session, before the poll interval whose first tick
issues the fetch. On the hosted router that lands in Phase 1, where directory
requests are refused (`refused_before_fetch(true)` in `coord_server.rs`) because
no slot is bound yet. The client debug-logs the refusal and never re-publishes —
the self-publish happens exactly once per session.

So on a hosted relay **no member's `NodeAddr` ever enters the coordinator
directory**, and derived dialing has nothing to work with for a paying tenant.
The single-mesh persona is unaffected: `serve_conn` has a fixed authority and no
Phase 1, so the same first frame is served normally.

## Fixes, in preference order

1. **Publish after the first successful fetch, not before it.** A client change
   in `session`, correct for both personas, and it makes the frame order match
   what the protocol actually requires. The self-publish is already
   "advisory-layer noise, never fatal" by its own comment, so moving it costs
   nothing.
2. **Let Phase 1 accept `DirPublish` from a peer whose slot has already been
   resolved.** Smaller diff, but it needs an H1 read: Phase 1 currently refuses
   every directory request identically regardless of slot state, and making that
   answer state-dependent is the shape that creates an enumeration oracle. If
   taken, the answer must stay constant and only the side effect may vary —
   the same discipline [`future/0058`](0058-coordinator-publish-requires-an-admitted-fetch.md)
   proposes for `Publish`.

(1) is independent of 0058 and can land on its own. (2) should only be
considered as part of 0058, which is already rethinking this exact surface.

## What the severity call got wrong (byzantion/10.6b, recorded)

This note rated the defect **minor**, reasoning that the directory is advisory
and that "membership distribution, inference and relay transit are unaffected —
so this costs hosted tenants derived dialing, not connectivity." The first
clause is true and the conclusion still does not follow.

When fsn1 flipped to `[relay.entitlement]` on 2026-08-06T05:25:34Z, the fleet
went **presence-dark for ~45 minutes**. The chain the assessment missed:
derived dial targets come from the directory (`supervisor::dial_targets`), so an
empty directory leaves `reconcile_redials` with no candidates; no seat redials
another; and seat-to-seat presence cannot re-form after ANY disruption. The
flip was itself the disruption — every relay connection dropped on restart, and
frigg's A1a voucher rebind additionally replaced its endpoint, tearing down its
presence connections as `local_shutdown`. Twenty-five minutes later every peer
still read `present=false`, and cross-node inference routing eliminated their
pools as `peer_unreachable` — a `/v1/chat/completions` to a peer model returned
`no eligible pool for this model (17 candidate(s) filtered out)`.

So "advisory" described the DIRECTORY correctly and the BLAST RADIUS not at
all: presence and cross-node routing are downstream consumers, and losing the
directory silently disables both while every seat still looks healthy (relay
admitted, coordinator polling, voucher valid). The honest reading is that this
was a latent fleet-wide outage armed by the hosted flip.

Two things generalize:

- **This was a seat-side gap, and byzantion/10.2 only widened the server side.**
  The hosted router, the slot registry and `bind_endpoint_view` all grew
  multi-tenant awareness; the seat's coordinator client did not, and no test ran
  the real client against the hosted router. The same shape produced the other
  10.6b surprise (a tenant seat's own admission hook refusing the hosted
  coordinator), so expect further instances at this seam.
- **Severity for an advisory surface should be argued from its consumers**, not
  from the surface's own contract.

Regression coverage added with the fix, one per router persona:
`the_real_client_publishes_its_node_addr_to_a_hosted_directory` and
`the_real_client_still_publishes_to_a_single_mesh_directory`
(`proxenos-agora/tests/coord/main.rs`) — both boot a real `MeshSupervisor`
against a real served agora. Discrimination was proved by splicing the pre-fix
order back: the hosted arm fails, the single-mesh arm still passes.

## Related

- [`future/0058`](0058-coordinator-publish-requires-an-admitted-fetch.md) — the
  same Phase-1 refusal surface, from the membership side.
- Corrected alongside this finding (byzantion/10, `929cba2`):
  `PHASE1_BIND_DEADLINE`'s docstring claimed the binding fetch was the client's
  first frame. It is the second — this defect is why.
