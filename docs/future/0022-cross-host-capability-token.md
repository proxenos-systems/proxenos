# future/0022 — Cross-host capability token (signed envelope for v2 mesh delegation)

> **Status:** Resolved
> **Kind:** deferred-feature
> **Resolved:** byzantion/3.1–3.2 (2026-07-07) — the Ed25519 capability
> envelope + the envelope-gated mesh ingress shipped (`Requestor::FleetPeer`;
> see ADR 0017 and the byzantion/phase-3 PRD).
> **Blocking:** Not blocking v1.0/v1.x; v2.0 mesh. The signed Ed25519 envelope
> (issuing-node + audience) over the grant that makes `Requestor::FleetPeer`
> non-forgeable. Converts the orphaned phase-2 "verify during Phase 7"
> checkpoint into a tracked seam (Finding B).
> **Note:** (pre-build header text:) the seam is decided-on-paper here; the
> token machinery is **not** built in v1.x (no consumer exists — mesh is v2.0,
> ADR-0005). This converts the orphaned
> `docs/foundation/phase-2-capability-system.md:778` checkpoint ("Verify during
> Phase 7 design") into a tracked forward-compat note. (Pre-build severity:)
> deferred feature (v2.0 mesh; not blocking v1.0 / v1.x).
> **First flagged:** `phase-2-capability-system.md` (foundation), as a "verify
> during Phase 7 design" checkpoint that never ran — v1.0/phase-7 was
> repurposed to the inference endpoint and mesh moved to v2.0 (ADR-0005).
> Reconciled at v1.0/8r (2026-06-14, the Fable-5 review's Finding B).

## What v1.0 has

- `Capability` (`crates/proxenos-capabilities/src/lib.rs`) derives `Debug, Clone`
  only — no `Serialize`, no issuing-node field, no audience field. Its identity
  fields (`owner_user`, `issued_by_session`) are **DB-local UUIDs**, meaningless
  across a node boundary.
- The *grant* (`CapabilityGrant`), however, already has a **stable protobuf wire
  form** (`codec::encode_grant` → `CapabilityGrantProto`, persisted as a BLOB).
  The A2A grant variants (`a2a_task`, `a2a_peer_manage`) are forward-declared but
  unseeded.
- So the v1 state is *not* "the capability is unserializable". The grant payload
  is serializable today.

## The actual v2 gap — a signed *envelope*, not serializability

Cross-host delegation needs an **Ed25519-signed envelope** over the grant:

```
sign(node_key, { grant_payload, issuing_node_id, audience_peer, issuance_metadata })
```

- **issuing_node_id** — which node minted/attenuated this (local
  `owner_user`/`issued_by_session` UUIDs do not survive a node boundary; `NodeId`
  is the cross-node identity, already validated in `proxenos-types`).
- **audience_peer** — the peer this token is *for* (so a leaked token is not a
  universal bearer credential).
- **issuance_metadata** — issued-at / expiry / parent-chain, as today.
- The signature makes a `Requestor::FleetPeer` attribution **non-forgeable** —
  i.e. this envelope is the primitive on the critical path for the multi-seat
  product (it is what lets a shared node trust a remote principal). See the
  "seat boundary is the mesh ingress" invariant (`invariants.md`, Capabilities)
  and `docs/future/0021`.

## Schema / proto cost (append-only-safe either way)

Both extension shapes are append-only-safe, so the wire/schema is **not** frozen
against this:

- A `node_id` / `audience` **column** on `capabilities` is a new (append-only)
  migration.
- The signed envelope is a **new wrapper proto message**, not a re-encoding of
  the existing `CapabilityGrantProto`.

The only mid-v2 cost is an interpretation/backfill rule for pre-existing
local-only rows (they have no `node_id`). Recording the seam now keeps that cost
at "decide it", not "rebuild a frozen wire format".

## Deliberately NOT done now

- **Do not add `serde` derives speculatively.** The grant has a stable protobuf
  form; the v2 need is the signed envelope, not a second encoding. (The unused
  `serde` dep on `proxenos-capabilities` is dead and removed separately.)
- **Do not reserve a `node_id` / `audience` column or proto tag now.** The
  envelope is a new wrapper message, not a grant field; an inert reserved column
  with no v1 writer just adds auditable surface. Recording the seam here keeps the
  option open at zero cost (the reversibility-conservative choice).
- **Do not build the token / signing key.** An at-rest node signing key is a
  categorically new security liability (cf. the MITM CA of `docs/future/0013`)
  with no current consumer.

## Revisit trigger

v2.0 mesh work / A2A peers that hold issue authority — pairs with
`docs/future/0006` (issuance-authority bounding, which becomes load-bearing the
moment non-root / remote principals can hold `CapabilityIssue`).

## Pointers

- `crates/proxenos-capabilities/src/lib.rs` (`Capability` struct),
  `src/codec.rs` (`encode_grant`), `proto/capabilities.proto`
  (`CapabilityGrantProto`, A2A tags 16–17).
- `docs/architecture/capabilities.md` (the "Signed cross-host tokens" note),
  `docs/foundation/phase-2-capability-system.md:778` (the original checkpoint),
  `docs/decisions/0005-defer-mesh-to-v2.md`, `docs/future/0006`,
  `docs/future/0021`, `docs/future/0033` (the v2 mesh data plane that consumes
  this capability token).
