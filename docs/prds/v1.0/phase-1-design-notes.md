# Phase-1 design notes (1.1, with 1.2 pulled forward)

> **Status:** Locked. Output of milestone 1.1 of [`phase-1-pool-registry.md`](phase-1-pool-registry.md). The four milestone-1.2 contract decisions are **pulled forward into 1.1** because they shape the 1.1 types and are cheaper to settle than to migrate; this doc captures them plus the as-built reconciliations against the PRD. Subsequent milestones consume it.
> **Date:** 2026-06-05
> **Decided during:** the 1.1 build (`proxenos-pools` crate + types + `proto/pools.proto` + codec), grounded in a read of the existing tree (the `NetworkPolicy` codec, the centralized `proxenos-proto` build, the `proxenos-types` id family).

## Summary

| # | Decision | Outcome |
|---|---|---|
| 1 | `serving_variant` NULL-uniqueness | Rust `Option<String>` (`None` = plain). Codec maps `None` ↔ proto3 `""`; `Some("")`/whitespace **rejected** by `Pool::validate`. DB sentinel (1.3): store **`''` NOT NULL** (not `'plain'` — a real serving-variant could be literally `plain`; `''` can't) so `UNIQUE(backend, model, serving_variant)` bites. |
| 2 | `NodeId` storage | Typed newtype now, value `local` in v1; bare string column in 1.3; nothing branches on the value beyond construction. |
| 3 | `CrossNodeBackendView` | Type **defined** now (compiler-enforced `endpoint_url` omission — no URL field to leak); **no** `From<BackendInstance>` projection path until v2 mesh. |
| 4 | Read-surface gating | All pool RPCs will be `PoolManage`-gated, no owner-scoped fallback (the registry is global infra, unlike owner-scoped sandboxes/credentials). Type implication: `Pool`/`BackendInstance` carry **no owner field**. |
| 5 | Id placement | All three ids (`PoolId`, `BackendInstanceId` UUID; `NodeId` string) live in **`proxenos-types`** — the house pattern (cross-crate ids there) + the PRD's "depends on `proxenos-types` for the node-id." `NodeId` is a documented string-newtype exception to that crate's UUID family. |
| 6 | `proto/pools.proto` granularity | **Full** descriptor messages (`BackendInstanceProto`/`PoolProto` carry every field); the 1.1 codec round-trips full-domain ↔ full-proto. The 1.3 column-vs-blob split does not change them — recommend storing the full proto as the blob, columns as a denormalized cache. |
| 7 | `BackendKind` tag convention | Proto tags **1–99 = node-local engines, 100+ = hosted/remote API providers** (`kind >= 100` ⇒ remote API). "Hosted" dropped from the native-provider names. Authoritative locality stays on `sovereignty_default`; the tag range is a convenience signal. |

The rest is rationale + the PRD reconciliations.

## 1–4. The four contract decisions

**1. `serving_variant`.** The collision risk is the proto3 `Option<String>` ↔ `""` mapping: if `Some("")` were allowed it would round-trip to `None`. `Pool::validate` rejects `Some("")`/whitespace, making `None` the unique encoding of "plain". The storage sentinel is deferred to 1.3 but decided now: `''` NOT NULL (SQLite treats `NULL` as distinct in a `UNIQUE`, so two plain pools for one model would not collide; `''` makes the constraint bite, and unlike `'plain'` it can never collide with a real backend-reported serving variant).

**2. `NodeId`.** v1 is single-node. The type is used from day one (so the v2 mesh generalization adds rows, not columns) but carries the single value `local`. It is a `String` newtype, not a UUID — a node identity is an operator-meaningful name, not a random id — so it does not use `proxenos-types`'s `id_type!` macro; it has a hand-written `Display`/`FromStr`/`NodeIdError` (no new dep on the lean `proxenos-types`).

**3. `CrossNodeBackendView`.** Built now as a struct that *structurally* omits `endpoint_url` and the memory ceiling — the compiler enforces the omission because there is no field to populate. v1.0 never constructs one (single node); there is deliberately no `From<BackendInstance>` projection. The codec ships `cross_node_view_to_proto`/`proto_to_cross_node_view` so the v2 mesh wire path inherits a tested converter.

**4. Read-surface gating.** The pool registry is global system infrastructure, not per-user state, so there is no owner-scoping to fall back on — every pool RPC (including the reads) will be `PoolManage`-gated in 1.5. The type-level consequence, settled now: `Pool` and `BackendInstance` carry **no** `owner_user` field (a deliberate divergence from the owner-scoped sandbox/credential records).

## 5. Id placement — all three in `proxenos-types`

The PRD's §"Data model (Rust)" sketches `NodeId` inside `proxenos-pools`, but PRD line ~86 says `proxenos-pools` depends on `proxenos-types` "for the node-id and shared id types," and the house pattern is that cross-crate ids (referenced by kernel/phase-2/phase-6) live in `proxenos-types` (the `SandboxId` precedent). Resolution: `PoolId` and `BackendInstanceId` join the UUID `id_type!` family; `NodeId` lives there too as a documented string exception. `proxenos-types` stays at `uuid + serde` (the `NodeIdError` is hand-written, not `thiserror`-derived, to avoid a new dep on the foundational crate). `NodeId`'s serde is routed through `TryFrom<String>` (not `#[serde(transparent)]`) so its empty-string guard holds on the **deserialize** path — a DB row / wire value in 1.3 — not only through `new`/`FromStr`; a `transparent` `String` newtype would deserialize straight through and bypass the guard (review fix).

## 6. Proto granularity — full messages

The PRD's 0004 migration comments imply `descriptor_blob = prost BackendInstanceProto` is a *subset*, while the IPC section implies `BackendInstanceProto`/`PoolProto` are *full* wire messages — these collide. Resolution: `pools.proto` defines **full** descriptor messages; the 1.1 codec converts a whole domain value to/from a whole proto. The 1.3 storage layer is then free to either (a) store the full proto as the blob and treat indexed columns as a denormalized cache (recommended — the blob is self-contained), or (b) keep a column/blob split and assemble a full `BackendInstanceProto` before calling `decode_backend_instance`. The codec is agnostic to which 1.3 picks, so 1.1 is not blocked. This makes concrete the PRD's own "descriptor blob vs columns split could be wrong" risk.

## 7. `BackendKind` numeric tag convention

The proto enum encodes a durable split in its tag *values*: node-local inference engines take tags **1–99** (there will not be many — MLX, Lemonade, vLLM, room for a few more), hosted/remote API providers take **100+** (there may be a hundred-plus; `OPENAI_COMPATIBLE = 100` anchors the range, the native-protocol adapters follow at 101–103). So `kind >= 100` cheaply signals "remote API" and the two spaces grow independently under the append-only rule. The "Hosted" prefix is dropped from the native-provider names (Anthropic/OpenAI/Google are hosted by nature; the range conveys it).

This is the *engine-identity* axis only. A backend instance's authoritative trust/locality is carried by `sovereignty_default` (Local / HostedTrusted / HostedAggregator), so a self-hosted OpenAI-compatible engine is `OPENAI_COMPATIBLE` with `sovereignty_default = Local` and routes as local regardless of the kind's tag — the tag range is a convenience default, not the source of truth. (This supersedes the PRD §"Data model" sketch, which used `HostedAnthropic`/`HostedOpenAi`/`HostedGoogle` at sequential tags 5–7.)

## PRD reconciliations (drifts found against the tree)

- **A. The prover needs nothing for a unit grant.** The PRD (goal #8, milestone 1.4, acceptance #3, and a proposed invariant) says `PoolManage` must be "added to the prover's grant enumeration to keep the lattice differential test exhaustive." Verified false: `proxenos-prover/tests/lattice_differential.rs` models only the `HostPattern` lattice, not `CapabilityGrant` variants. A unit grant needs only its `Attenuable` match arm; the `#[non_exhaustive]` exhaustiveness compile-check is the safety net. **Action: correct the PRD's 1.4 text when 1.4 is planned.** (Not a 1.1 change.)
- **B. `Option` footguns the PRD under-specifies.** The PRD names only `memory_ceiling_bytes` as the `Option<u64>` ↔ `0` case, but `ModelFacts.{total_params, active_params, context_window}`, `CostVector.free_tier_quota_tok` (numeric) and `Acceleration.draft_model` (string) are the same footgun. Each owning type's `validate` rejects `Some(0)` / `Some("")`.
- **C. `ThroughputSample` / `CostVector` / `Pool` are `PartialEq` but not `Eq`.** They carry `f32`/`f64`, which do not implement `Eq`. The PRD sketch's `Eq` derive on those would not compile. Round-trip tests use `assert_eq!`, which needs only `PartialEq`; values are *copied* not computed through the codec, so they round-trip bit-exact (the tests exclude `NaN`/`Inf`).
- **D. `CapabilityClass` codec deferred to 1.3.** A private converter referenced only from `#[cfg(test)]` still trips `dead_code` under `clippy -D warnings` in the non-test lib build, so "the test is the caller" does not save it. 1.1 ships the `CapabilityClass` enum + `CapabilityClassProto`; the codec pair lands with its first real consumer (`model_class_overrides`) in 1.3.
- **E. `uuid` is a direct dep of `proxenos-pools`.** The codec parses id strings via `Uuid::parse_str` (the `NetworkPolicy` codec precedent), so `uuid` joins `proxenos-types`/`proxenos-proto`/`prost`/`thiserror` in the crate's deps. (The PRD's dep sketch omitted it.)

## Validation pattern (as-built)

Fields are public; each type with a codec-safety invariant exposes `validate(&self) -> Result<(), PoolError>` (rather than the `NetworkPolicy::new`-style validating constructor — at 15 fields a positional `BackendInstance::new` would be error-prone). The decode path runs `validate` after building the struct, so inbound values get the same invariants as direct construction; `Pool::validate` cascades into `model_facts`/`acceleration`/`cost_vector`. Beyond the proto-sentinel guards, `validate` also rejects domain-nonsensical-but-round-trip-safe values — an empty `endpoint_url` / `model_variant_id`, a `SerializesWithQueue` `depth` of 0, an `effective_throughput` measured at 0 concurrency — mirroring `NetworkPolicy::new`'s non-empty-destinations rule (review fix). Encode trusts the value was validated (the `network_policy_to_proto` precedent is likewise infallible).
