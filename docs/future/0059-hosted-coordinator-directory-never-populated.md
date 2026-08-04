# future/0059 — a hosted mesh's coordinator directory is never populated

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking any release. The directory is advisory — membership
> distribution, inference and relay transit are unaffected — so this costs
> hosted tenants derived dialing, not connectivity. Worth fixing before the
> hosted tier carries meshes that rely on hole-punching to peers whose addresses
> they cannot otherwise learn.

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

## Related

- [`future/0058`](0058-coordinator-publish-requires-an-admitted-fetch.md) — the
  same Phase-1 refusal surface, from the membership side.
- Corrected alongside this finding (byzantion/10, `929cba2`):
  `PHASE1_BIND_DEADLINE`'s docstring claimed the binding fetch was the client's
  first frame. It is the second — this defect is why.
