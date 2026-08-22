# future/0040 — Typed `Requestor` introduction + delegation (on-behalf-of) attribution

> **Status:** Open
> **Kind:** deferred-refinement
> **Severity:** low
> **Blocking:** Not blocking; the concept is expressible today, untyped.
> Tracks introducing Amendment 03 Principle 14's typed `Requestor` (never
> built — v1 flattened it to the four nullable actor columns + a threaded
> `SessionId`; the immediate-requestor kind is recorded implicitly by column
> population: user-direct / agent-via-`actor_sandbox` / kernel-all-`None`)
> and the first-class delegation (on-behalf-of) chain, which today is
> derivable via capability issuance + sandbox ownership joins. Triggers: the
> mesh ingress (`Requestor::FleetPeer` + the `future/0022` envelope) or
> strategos agent-spawns-agent (`future/0017`) — whichever lands first.
> **Note:** PARTIALLY LANDED — the typed `Requestor` half shipped at
> byzantion/3.2 (`Session`/`Kernel`/`FleetPeer`, `#[non_exhaustive]`;
> trigger 1, the mesh ingress, fired); the delegation (on-behalf-of) half
> remains open. (Pre-3.2 header text:) Deferred — trigger-bound (two named
> triggers below). Low — deferred refinement; the concept is expressible
> today, untyped.
> **Date:** 2026-07-03
> **Depends on:** `docs/architecture/amendments/03-fleet-product-v1.md` Principle 14
> (the original `Requestor` design this note tracks the introduction of).
> **Related:** [`future/0022`](0022-cross-host-capability-token.md) (the signed
> envelope that makes `FleetPeer` non-forgeable); [`future/0017`](0017-wasm-component-host.md)
> (strategos — the local agent-spawns-agent era); [`future/0006`](0006-issuance-authority-bounding.md)
> (the *authorization* side of delegation); `docs/architecture/invariants.md`
> "Every consequential audit event carries a requestor"; ADR 0031 (Draft)
> proposes a `Requestor::Agent` variant — the typed half's next growth.

## History (why this note exists)

Amendment 03 Principle 14 specified a typed requestor: `enum Requestor {
Session, Task, Sandbox, Kernel{reason}, FleetPeer{node_id, on_behalf_of} }`
(`#[non_exhaustive]`) recorded via `requestor_kind`/`requestor_id` audit
columns. The v1 implementation flattened this to the four nullable actor
columns `(actor_user, actor_session, actor_task, actor_sandbox)` plus a
threaded requestor parameter (a plain `SessionId`); the enum never
materialized, and the normative docs described it as present until the drift
was corrected (2026-07-03). This note keeps the *concept* — "who, exactly, is
making this call right now: a user directly, an agent on their behalf, or the
kernel" — tracked, so it is re-introduced deliberately rather than
rediscovered.

## What the tuple already expresses (verified against the tree)

The immediate-requestor **kind** is recorded today, implicitly, by column
population:

- **User-direct** — session dispatch stamps `actor_user` + `actor_session`.
- **Agent-originated** — sandbox-channel inference stamps `actor_sandbox` on
  the `route.decided` envelope (`proxenos-endpoint/src/dispatch.rs`,
  `emit_route_decided`) plus the `requestor_context` payload field; the
  attribution is structural (the per-sandbox channel), not self-asserted.
- **Kernel-initiated** — all-`None` actors.

So nothing is architecturally unsupported; the enum would today be a
one-live-variant wrapper (the no-premature-abstraction rule; the v1.0/8r
review reached the same verdict).

## What is deferred, not missing: the delegation chain

"Agent B acting for agent A acting for user U" has no first-class record; it
is *derivable* by joining `actor_sandbox` → `sandboxes(owner_user,
created_by_session, owning_task)` and capability → `issued_by_session` /
recipe pre-issuance — the grant chain IS the provenance chain (the
object-capability posture). The runtime phenomenon itself does not exist in
v1: no path lets an agent spawn or call another agent except through the
daemon. It arrives at exactly the two doors below.

## Introduction triggers (build the typed `Requestor` at the FIRST of)

1. **The mesh ingress** — `Requestor::FleetPeer` over the `future/0022` signed
   envelope (byzantion phase-3 sketch). `on_behalf_of` lands here: the first
   requestor kind that is *behaviorally distinct* at dispatch (quota/RBAC
   bound to a verified remote principal).
2. **Resident orchestrators** — strategos / agent-spawns-agent
   (`future/0017`; Amendment 03's v3+ `Task`/`Sandbox` variants): the first
   time an agent's request must be policy-differentiated from its owner's at
   decision time, or an on-behalf-of chain is needed at decision time rather
   than forensically.

When introduced: the enum wraps the existing threading seam (the invariant is
already "the routing entry point takes the requestor as a parameter, never a
hardcoded constant"); on-record delegation is an additive nullable column or
an append-only payload field — no rework of existing rows, no re-encode.

## Non-goals now

No `requestor_kind`/`requestor_id` columns (superseded by the actor tuple); no
schema change; no enum ahead of a trigger.
