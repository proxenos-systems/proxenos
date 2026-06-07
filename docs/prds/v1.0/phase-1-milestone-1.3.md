# Milestone 1.3 — `0004` migration + `SqlitePoolRegistry`

> **Status:** **SHIPPED 2026-06-06** (PR #18 → `2462c87`). Expands milestone 1.3 of [`phase-1-pool-registry.md`](phase-1-pool-registry.md) into a full spec. Consumes the contract locked in [`phase-1-design-notes.md`](phase-1-design-notes.md). (The two error-type pre-work items this brief originally folded in landed in the 1.1 review, `2118780`; the rest shipped in PR #18 — see "As-built reconciliations".)
> **Target executor:** Claude Code (Opus 4.8, xhigh; no max-reasoning turn needed — the load-bearing decisions are settled below).
> **Estimated effort:** 3-4 days.
> **Sequencing:** Lands after 1.1 (types/proto/codec, shipped `2daaddb`; review refinements `2118780`). Followed by 1.4 (`PoolManage` capability), 1.5 (IPC + kernel dispatch), 1.6 (test-client), 1.7 (docs + phase close). Migration number is `0004` (`0003_network_policy.sql` is the latest on disk).

## Scope

This milestone makes the registry durable and operable. It ships:

1. The **storage error variants** added to the existing `#[non_exhaustive] PoolError` (`NotFound`, `Storage`, `Conflict`) — the registry's write path returns them. (The two contract-shaping pre-work fixes the original brief folded in here — encode/validate symmetry and the error-taxonomy collapse — **already landed** in the 1.1 review, `2118780`; only the storage variants remain.)
2. The **`0004` migration** — three tables (`backend_instances`, `pools`, `model_class_overrides`), full-descriptor-blob storage with denormalized filter columns.
3. The **`PoolRegistry` trait** (`registry.rs`) and the **`SqlitePoolRegistry` impl** (`registry_impl.rs`) in `proxenos-pools`, following the `proxenos-sandbox` registry split exactly.
4. The **input/support types** the trait needs (`BackendConfig`, `ProbedPool`, `PoolFilter`, etc.).
5. The **seven audit-kind payloads** registered in `proxenos-audit` + `proto/audit_events.proto`, with the emission code living in the registry methods.
6. The **`CapabilityClass` string discriminants** (`capability_class_str` / `capability_class_from_str` — the `model_class_overrides` column + the `pool.override_set` audit-payload representation) plus the `model_class_overrides` read/write. The `CapabilityClassProto` **wire** codec has no 1.3 consumer and stays deferred — now to **1.5** (its IPC consumer); see the as-built note.

It does **not** ship: the `PoolManage` capability (1.4), the IPC RPCs or the capability gate (1.5), the `proxenos-test-client` subcommands (1.6), or any backend probe (phase-2). The registry is built and unit/integration-tested by calling its methods directly — no daemon, no IPC, no backend, exactly how 1.1 was exercised without a probe.

## As-built reconciliations (1.3)

Four points where the implementation grounded — or corrected — this brief against the tree (full rationale in the milestone plan + `invariants.md`):

1. **Audit is appended after the row commits, not inside its transaction.** `AuditLog::append` takes its own connection + `BEGIN IMMEDIATE`/`COMMIT` and can't enlist in the store's transaction, so the registry commits the row then appends (the `CapabilityEngineImpl::revoke` pattern). Resolves the brief's "audit inside the same transaction" / "in-transaction vs after-commit" open question.
2. **No identity dependency for attribution.** Operator methods emit `build_event(payload, None, Some(actor), None, None)` — `actor_user = None`, `actor_session` = the `SessionId` (the `audit_entries.actor_session` FK to `sessions` is satisfied by the kernel's authenticated session in production; tests seed one). Probe methods are fully system-attributed (`None, None`). Supersedes "resolve the user from the session".
3. **The audit-kind count bump (29→36) landed in 1.3, not 1.7** — the `docs_cite_current_audit_kind_count` guard forces CLAUDE.md + invariants.md to cite 36 the moment the kinds register. (Workspace version stays `0.0.4`.)
4. **1.3 ships the `CapabilityClass` *string* mapping; the proto codec defers to 1.5** (scope item 6) — the override column + audit payload are strings, and `CapabilityClassProto` has no 1.3 consumer.

**Impl shape:** the two-layer house split — `PoolStore` (`store.rs`: raw SQL + blob/mirror-column sync, `UNIQUE`→`Conflict`) under `SqlitePoolRegistry` (`registry_impl.rs`: after-commit audit), mirroring `CapabilityEngineImpl` + `CapabilityStore`. `set_by_session` is left NULL in v1.3 (the audit event is the canonical actor; this avoids the users→auth_methods→sessions FK chain in tests).

## Error-type pre-work — already landed in 1.1 review (`2118780`)

The original brief folded two contract-shaping codec/error fixes in here as 1.3 pre-work. **Both already landed** in the post-1.1 review pass (commit `2118780`), ahead of this milestone, since they reshape the types the registry's write path builds on. Recorded here for traceability; **no action required in 1.3**:

- **A. `encode_*` validates and returns `Result` (symmetry with decode).** ✅ Done. `encode_backend_instance` / `encode_pool` now run `validate()?` before encoding and return `Result<Vec<u8>, PoolError>`, closing the write-valid/read-invalid gap (a probe could otherwise persist a `Pool` that fails to *decode* on next load). `cross_node_view_to_proto` stayed infallible. The registry's write path consumes this directly as `encode_pool(&p)?` — the fallibility rides the existing `Result` returns, off any hot path (encode is a store-time op).
- **B. Error taxonomy collapsed to one `InvalidDescriptor`.** ✅ Done. `InvalidPool` + `InvalidBackend` → a single `PoolError::InvalidDescriptor(&'static str)` (the shared sub-descriptors `ModelFacts`/`Acceleration`/`CostVector` are neither "pool" nor "backend"; the offending field is named in the message), and the `.map_err` patch in `Pool::validate` is gone. `InvalidEncoding` (UUID-parse / missing required sub-message / `*_UNSPECIFIED` enum) and `Decode(#[from] prost::DecodeError)` were kept; the `error.rs` doc comments already match.

### The one error-type change 1.3 *does* make

Extend the same `#[non_exhaustive]` `PoolError` with the **storage variants** the registry needs — `NotFound`, `Storage(#[from] sqlx::Error)`, and `Conflict(&'static str)` (a `UNIQUE`-constraint violation surfaced as a typed error rather than a raw sqlx one). `PoolError`'s doc comment already anticipates them ("the storage and not-found variants land with `SqlitePoolRegistry` in milestone 1.3"), so this is an additive change behind the existing `#[non_exhaustive]` marker.

## Decisions this milestone settles

These were either flagged as open in the PRD or surfaced by the 1.1 design notes / review. Settled here so the impl is unambiguous.

**1. Storage shape: full-descriptor blob is authoritative; columns are a denormalized filter cache.** Per design-note decision 6 (option A). Each row stores the full `BackendInstanceProto` / `PoolProto` in `descriptor_blob` (the authoritative value; decode = the whole value, so the codec contract holds), plus a few duplicated columns used **only** in `WHERE`/`JOIN`, never as the source of truth. The advisory-mirror columns (`reachability` on backend; `residency`, `enabled` on pool) change over time, so the methods that update them decode→mutate→re-encode the blob **and** update the mirror column in one transaction; a test asserts column == blob-field after each such write to catch drift. At v1 scale (<10 backends, tens of pools, a probe every ~30 s) the re-encode cost is negligible. (If metrics-fed liveness later makes advisory writes high-frequency — [future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md) §1 — revisit toward a config-blob/advisory-column split; not now.)

**2. `backend_memory_state` is deferred out of 1.3 (and likely to phase-6).** The PRD's READ surface listed it, but summing "resident footprints across a backend's pools" needs a per-pool resident-bytes figure that the 1.1 types don't carry (neither `Pool` nor `ModelFacts` has `resident_bytes`), and admission-control is a phase-6 non-goal of phase-1 anyway. Rather than invent a footprint field now, drop `backend_memory_state` from the 1.3 trait. The backend stores its `memory_ceiling_bytes` (in the blob); phase-6, with phase-2's footprint data, computes headroom and owns the method if it wants it on the registry. Additive trait methods are cheap later. (Resolves the PRD open question "Confirm when phase-6 is specced.")

**3. All audit *emission code* lands in 1.3; seven kinds (29 → 36).** Both operator-driven and probe-driven kinds are emitted by registry methods, so all emission code is in this milestone; phase-2 merely *drives* the probe-facing methods. Register all seven payloads now (append-only, ahead of phase-2 driving them — the `0003` precedent). **Correction:** the phase-1 PRD says "eight kinds (29→37)" in prose but lists seven in its table; the count is **seven → 36**. Fix the PRD's prose and acceptance-criterion arithmetic when 1.7 updates it.

**4. The registry is capability-unaware; gating is 1.5's.** `SqlitePoolRegistry` methods take an `actor: SessionId` for audit attribution but do **not** check `PoolManage`. The capability gate is the kernel dispatch layer's job (1.5, via `check_supplied_capability`), exactly as the sandbox registry executes while the dispatch handler gates. Consequence: 1.3 is fully testable without the capability system — call the methods with a session id and assert behavior + audit emission.

**5. `serving_variant` stores `''` NOT NULL (not NULL, not `'plain'`).** Per design-note decision 1. SQLite treats `NULL` as distinct in a `UNIQUE`, so two plain pools for one model wouldn't collide; `''` makes `UNIQUE(backend_instance_id, model_variant_id, serving_variant)` bite, and unlike `'plain'` it can never collide with a real backend-reported serving variant. The write path maps domain `None` → `''`; the read path maps `''` → `None`. This agrees with the codec's `None` ↔ proto `""` mapping, so blob and column stay consistent.

**6. Per-pool sovereignty/isolation override is dropped; those are backend-level. Management surface trimmed accordingly.** The PRD's `set_pool_override` assumed per-pool sovereignty/trust-isolation, but the 1.1 types put `sovereignty_default` and `trust_class_isolation` on `BackendInstance` (correctly — a single backend serves one sovereignty domain; you wouldn't have one Local and one HostedTrusted pool on the same oMLX process). So in v1 the only per-pool operator controls are **`enabled`** and the **model-keyed capability-class override**. Sovereignty/isolation are set at `register_backend` (in `BackendConfig`). Drop the generic `set_pool_override` from the trait; keep `set_pool_enablement` and `set_class_override`. The `pool.override_set` audit kind is retained for **class-override** changes (its payload carries the `model_variant_id`, not a pool id, since class is model-keyed). Post-register mutation of a backend's sovereignty/isolation is deferred (re-register in v1); note it.

## The migration

`crates/proxenos-store/migrations/0004_pool_registry.sql`. Heavily commented in the `0003` style; FK-cascade rationale inline; all timestamps RFC 3339 with `Z`.

```sql
-- Migration 0004: pool registry
--
-- v1.0/phase-1. Per Amendment 07 the flat (host × model × backend) pool
-- splits into backend_instances (operator config; owns the facts shared
-- across every model a backend serves) and pools (probe-derived; owns one
-- model-variant's per-model state), with capability class in a separate
-- model-keyed override table.
--
-- Storage shape: descriptor_blob holds the FULL prost message
-- (BackendInstanceProto / PoolProto) and is authoritative. The duplicated
-- columns are a denormalized cache used only for WHERE/JOIN filtering, never
-- as the source of truth; the registry keeps the advisory-mirror columns
-- (reachability / residency / enabled) in sync with the blob inside one
-- transaction.
--
-- At this migration's commit the tables are populated only by tests and the
-- 1.3 registry methods. The probe that drives pool discovery is phase-2; the
-- IPC surface and capability gate are 1.5. Schema lands up front so the
-- migration log stays monotonic, matching 0003.
--
-- FK rationale:
--   pools.backend_instance_id -> backend_instances(id) ON DELETE CASCADE:
--     remove_backend cascades pool removal.
--   model_class_overrides.set_by_session -> sessions(id): provenance only,
--     reserved. v1.3 writes NULL — the canonical "who set this override" is the
--     pool.override_set audit event's actor_session (the hash-chained audit log
--     is the canonical record, as for network_connections in 0003); a later
--     milestone may populate this column for in-table queryability. Sessions
--     are not row-deleted, so no cascade (matches the capabilities / sandboxes
--     FKs in 0002).

-- =============================================================================
-- 1. backend_instances — operator-configured, durable, per node
-- =============================================================================
CREATE TABLE backend_instances (
    id              TEXT PRIMARY KEY NOT NULL,                    -- BackendInstanceId UUID
    node_id         TEXT NOT NULL,                                -- 'local' in v1; filter/index (mesh-future)
    reachability    TEXT NOT NULL DEFAULT 'unreachable',          -- advisory mirror of the blob; filters the routable JOIN
    descriptor_blob BLOB NOT NULL,                                -- full BackendInstanceProto (authoritative): kind, paging_policy, endpoint_url, memory_ceiling, concurrency_budget/profile, batch_behavior, sovereignty_default, trust_class_isolation, backend_management, last_probed_at, backend_version
    created_at      TEXT NOT NULL,                                -- RFC 3339 'Z'
    updated_at      TEXT NOT NULL
);
CREATE INDEX idx_backend_instances_node  ON backend_instances(node_id);
CREATE INDEX idx_backend_instances_reach ON backend_instances(reachability);

-- =============================================================================
-- 2. pools — probe-derived, per (backend × model-variant × serving-variant)
-- =============================================================================
CREATE TABLE pools (
    id                  TEXT PRIMARY KEY NOT NULL,                            -- PoolId UUID (synthetic; the natural tuple is the UNIQUE below)
    backend_instance_id TEXT NOT NULL REFERENCES backend_instances(id) ON DELETE CASCADE,
    node_id             TEXT NOT NULL,                                        -- denormalized from backend for the routing query
    model_variant_id    TEXT NOT NULL,                                        -- backend-reported model id
    serving_variant     TEXT NOT NULL DEFAULT '',                             -- '' = plain (NOT NULL so it participates in UNIQUE; see decision 5)
    residency           TEXT NOT NULL DEFAULT 'not_served',                   -- advisory mirror of the blob
    enabled             INTEGER NOT NULL DEFAULT 1,                           -- operator mirror of the blob (third orthogonal axis)
    descriptor_blob     BLOB NOT NULL,                                        -- full PoolProto (authoritative): model_facts, acceleration, cost_vector, effective_throughput, last_probed_at, + residency/enabled/serving_variant
    created_at          TEXT NOT NULL,
    updated_at          TEXT NOT NULL,
    UNIQUE (backend_instance_id, model_variant_id, serving_variant)
);
CREATE INDEX idx_pools_backend  ON pools(backend_instance_id);
CREATE INDEX idx_pools_node     ON pools(node_id);
CREATE INDEX idx_pools_model    ON pools(model_variant_id);
CREATE INDEX idx_pools_routable ON pools(enabled, residency);                 -- routing hot-query prefilter

-- =============================================================================
-- 3. model_class_overrides — the thin, flexible capability-class layer
-- =============================================================================
-- Operator-editable model -> capability-class mapping, precedence over
-- phase-6's facts->class default. Reclassifying edits this table; it never
-- rewrites pool rows. Keyed by model id (not pool id) so the label follows the
-- model across pools/backends. Unclassified = row absence (-> conservative
-- default, owned by phase-6).
CREATE TABLE model_class_overrides (
    model_variant_id  TEXT PRIMARY KEY NOT NULL,
    capability_class  TEXT NOT NULL,                              -- 'small'|'mid'|'large'|'frontier'
    set_by_session    TEXT REFERENCES sessions(id),               -- reserved; NULL in v1.3 (provenance via the audit event)
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);
```

## Input / support types (defined in 1.3)

The trait references types 1.1 didn't define. Add them to `proxenos-pools` (a new `registry.rs`, alongside the trait):

```rust
/// Operator-supplied config to register a backend. The registry generates the
/// `BackendInstanceId` and sets `reachability = Unreachable` / `last_probed_at
/// = None` (the probe fills those in phase-2).
pub struct BackendConfig {
    pub node: NodeId,
    pub kind: BackendKind,
    pub paging_policy: PagingPolicy,
    pub endpoint_url: String,
    pub memory_ceiling_bytes: Option<u64>,
    pub concurrency_budget: u32,
    pub concurrency_profile: ConcurrencyProfile,
    pub batch_behavior: BatchBehavior,
    pub sovereignty_default: SovereigntyClass,
    pub trust_class_isolation: TrustClassIsolation,
    pub backend_management: BackendManagement,
}

/// What a phase-2 probe discovered about one model on a backend. The registry
/// upserts this into a `Pool`, generating the `PoolId` on first sight and
/// preserving the operator `enabled` flag on update.
pub struct ProbedPool {
    pub backend_instance: BackendInstanceId,
    pub model_variant_id: String,
    pub serving_variant: Option<String>,
    pub model_facts: ModelFacts,
    pub acceleration: Acceleration,
    pub cost_vector: CostVector,
    pub residency: Residency,
    pub effective_throughput: Option<ThroughputSample>,
}

/// Filter for `list_routable_pools`. All-None = every routable pool.
#[derive(Default)]
pub struct PoolFilter {
    pub model_variant_id: Option<String>,
    pub node: Option<NodeId>,
}
```

## The `PoolRegistry` trait (final 1.3 surface)

`registry.rs`, `#[async_trait]`, three groups. Reflects decisions 2 (`backend_memory_state` dropped) and 6 (`set_pool_override` dropped).

```rust
#[async_trait]
pub trait PoolRegistry: Send + Sync {
    // ---- READ (phase-6 routing; also management observability) ----
    async fn list_routable_pools(&self, filter: PoolFilter) -> Result<Vec<Pool>, PoolError>;
    async fn get_pool(&self, id: &PoolId) -> Result<Option<Pool>, PoolError>;
    async fn get_backend(&self, id: &BackendInstanceId) -> Result<Option<BackendInstance>, PoolError>;
    async fn list_pools(&self, include_disabled: bool) -> Result<Vec<Pool>, PoolError>;
    async fn list_backends(&self) -> Result<Vec<BackendInstance>, PoolError>;

    // ---- WRITE (phase-2 probe drives these; the emission code is here in 1.3) ----
    async fn upsert_pool_from_probe(&self, probed: ProbedPool) -> Result<PoolId, PoolError>;
    async fn set_backend_reachability(&self, id: &BackendInstanceId, r: Reachability) -> Result<(), PoolError>;
    async fn set_pool_residency(&self, id: &PoolId, r: Residency) -> Result<(), PoolError>;
    async fn record_pool_throughput(&self, id: &PoolId, sample: ThroughputSample) -> Result<(), PoolError>;
    async fn remove_pool(&self, id: &PoolId) -> Result<(), PoolError>;

    // ---- MANAGEMENT (1.5 gates these on PoolManage; the registry only records `actor`) ----
    async fn register_backend(&self, cfg: BackendConfig, actor: SessionId) -> Result<BackendInstanceId, PoolError>;
    async fn remove_backend(&self, id: &BackendInstanceId, actor: SessionId) -> Result<(), PoolError>;
    async fn set_pool_enablement(&self, id: &PoolId, enabled: bool, actor: SessionId) -> Result<(), PoolError>;
    async fn get_class_override(&self, model_variant_id: &str) -> Result<Option<CapabilityClass>, PoolError>;
    async fn set_class_override(&self, model_variant_id: &str, class: Option<CapabilityClass>, actor: SessionId) -> Result<(), PoolError>;
}
```

## `SqlitePoolRegistry` impl notes

`registry_impl.rs` + `store.rs`. As built, the **two-layer house split** (mirroring `CapabilityEngineImpl` + `CapabilityStore`, per the impl-shape note): a private `PoolStore` owns the SQL; `SqlitePoolRegistry` adds audit emission. `new` still takes a `SqlitePool` and builds the store internally, so `proxenos-store` stays a non-dep.

```rust
struct PoolStore { pool: SqlitePool }   // store.rs: raw SQL + blob/mirror-column sync
pub struct SqlitePoolRegistry {
    store: PoolStore,
    audit: Arc<dyn AuditLog>,
}
impl SqlitePoolRegistry {
    pub fn new(pool: SqlitePool, audit: Arc<dyn AuditLog>) -> Self {
        Self { store: PoolStore::new(pool), audit }
    }
}
```

New `proxenos-pools` deps (the `proxenos-sandbox` precedent — the types+registry crate carries these): `sqlx`, `async-trait`, `proxenos-audit`, `time` (RFC 3339 formatting). `proxenos-store` is *not* a dep — the registry takes a `SqlitePool` directly, like `CapabilityStore::new(pool)`.

Implementation points that matter:

- **Transaction discipline.** All read-modify-writes use `BEGIN IMMEDIATE` / `COMMIT` (the `CapabilityStore` pattern) so the reserved lock is taken atomically. Audit `append` happens **after** the row commits (recon 1) — `AuditLog::append` takes its own connection and can't enlist in the store's transaction, so the registry commits then appends (the `CapabilityEngineImpl::revoke` pattern); the single-process row-committed-but-audit-pending window is accepted, as in capabilities/sandbox.
- **Column-list consts — not as-built.** Reads `SELECT descriptor_blob` only (the columns are never the source of truth), so no `BACKEND_COLUMNS` / `POOL_COLUMNS` const or `FromRow` struct is needed — the codec rebuilds the whole value from the blob.
- **`upsert_pool_from_probe` must preserve operator state.** Look up by `(backend_instance_id, model_variant_id, serving_variant)`. On **insert**: generate `PoolId`, `enabled = true`, encode the full `PoolProto`, write blob + mirror columns, emit `pool.discovered`. On **update**: rewrite only probe-derived fields (`model_facts`, `acceleration`, `cost_vector`, `residency`, `effective_throughput`, `last_probed_at`) — **preserve the existing `enabled` flag**; do **not** emit `pool.discovered` (it's not new). Re-encode the blob from the merged value so blob and the `residency`/`enabled` columns stay consistent.
- **`set_backend_reachability` emits only on transition.** Read current reachability, compare, write (blob re-encode + column), and emit `backend.reachability_changed` **only if it changed**. No-op writes (probe confirms still-reachable) emit nothing — keeps the hash chain free of advisory churn.
- **`set_pool_residency` / `record_pool_throughput` emit nothing.** Advisory state; row-only (blob re-encode + the `residency` mirror column for residency; blob-only for throughput). This is the normative "residency transitions are not audited" line.
- **`remove_backend` cascades.** The FK `ON DELETE CASCADE` removes the pools; count them first for the `backend.removed` payload's `pools_removed`. One `backend.removed` audit (not N `pool.removed`) — the cascade is implied by the count.
- **`set_class_override(.., None, ..)` clears** (DELETE the row); `Some(c)` upserts. Emits `pool.override_set` with the `model_variant_id`.
- **`list_routable_pools`** = `SELECT … FROM pools p JOIN backend_instances b ON p.backend_instance_id = b.id WHERE p.enabled = 1 AND b.reachability = 'reachable'` + optional `model_variant_id` / `node_id`. Does **not** filter on residency — a `paged_out` pool is still routable (at a latency cost); the router weights residency, the registry doesn't hide it. Decode each row's blob (which re-validates) into a `Pool`.
- **`Conflict` on the unique constraint.** A `register_backend` can't conflict (UUID id), but a manual/test double-insert of the same `(backend, model, serving_variant)` should surface as `PoolError::Conflict`, not a raw sqlx error — map the SQLite `UNIQUE` violation.

## Audit emission

Seven payloads. Add the proto messages to `proto/audit_events.proto` (each with its `// AUDITED: kind = "…"` marker) and the `AuditPayload` impls (`const KIND`) + `REGISTERED_AUDIT_KINDS` entries in `proxenos-audit/src/lib.rs`. The registry constructs each via `build_event(&payload)` (derives the kind from `AuditPayload::KIND`, avoids drift) and `audit.append(event)`. The proto-marker-vs-`REGISTERED_AUDIT_KINDS` test goes from 29 to 36.

| Kind | Method that emits it | Payload fields |
|---|---|---|
| `backend.registered` | `register_backend` | backend_id, node_id, backend_kind, paging_policy |
| `backend.removed` | `remove_backend` | backend_id, pools_removed |
| `backend.reachability_changed` | `set_backend_reachability` (on transition) | backend_id, from, to |
| `pool.discovered` | `upsert_pool_from_probe` (insert only) | pool_id, backend_id, model_variant_id |
| `pool.removed` | `remove_pool` (and the `remove_backend` cascade need not re-emit per pool) | pool_id, reason |
| `pool.override_set` | `set_class_override` | model_variant_id, override_kind (`"class"`), value (or empty when cleared) |
| `pool.enablement_changed` | `set_pool_enablement` | pool_id, enabled |

Attribution (recon 2 — no identity dependency): operator methods emit `build_event(payload, None, Some(actor), None, None)` — `actor_session` = the received `SessionId`, `actor_user = None` (the session→user join recovers it; the egress-proxy precedent). The `audit_entries.actor_session` FK to `sessions` is satisfied by the kernel's authenticated session in production (tests seed one). Probe-driven emitters (`backend.reachability_changed`, `pool.discovered`, probe-initiated `pool.removed`) have no session and pools are ownerless, so they emit `(None, None)` — fully system-attributed.

## Testing strategy

All against a temp SQLite DB via `proxenos_store::Store::open` (which runs `0004`); no daemon, IPC, or backend.

- **Error variants:** the registry returns `NotFound` for a missing id, maps a `UNIQUE` violation to `Conflict` (not a raw sqlx error), and propagates other sqlx failures as `Storage`. (The encode-validates and taxonomy-collapse tests already shipped with the pre-work in `2118780`; the registry write path relies on `encode_pool(&p)?` rejecting an invalid value before it can persist.)
- **Migration:** `Store::open` on a fresh dir applies `0004` clean; the `UNIQUE(backend, model, serving_variant)` rejects a duplicate plain pool (proves the `''` sentinel bites); the FK cascade removes pools on backend delete.
- **Write surface (the phase-2-facing contract):** `upsert_pool_from_probe` inserts then updates, preserving `enabled` across an update and emitting `pool.discovered` only on insert; `set_backend_reachability` emits only on transition; `set_pool_residency`/`record_pool_throughput` emit nothing and update the row; blob/column sync holds after each advisory write (assert column == decoded-blob field).
- **Read surface:** `list_routable_pools` excludes disabled pools and pools on unreachable backends, includes `paged_out` pools, honors the model/node filter; `get_pool`/`get_backend` round-trip the full value through the blob.
- **Management:** `register_backend` → `get_backend` round-trips the config; `remove_backend` cascades and emits one `backend.removed` with the right `pools_removed`; `set_pool_enablement` flips the flag and the routable set; `set_class_override` upsert/clear + `get_class_override`.
- **Audit:** each operator-driven kind appears in the hash chain in order; advisory writes do **not**; the proto-marker test passes at 36; `verify_chain` stays valid across a sequence of registry ops.
- **`CapabilityClass` string mapping (recon 4):** `capability_class_str` / `capability_class_from_str` round-trip; an unknown discriminant is rejected. (The `CapabilityClassProto` *wire* codec is deferred to 1.5.)

## Acceptance criteria

1. `PoolError` gains the storage variants (`NotFound`, `Storage`, `Conflict`) behind `#[non_exhaustive]`. (Pre-work A — encode-validates — and B's taxonomy collapse already landed in the 1.1 review, `2118780`; no codec change is needed here.)
2. `0004_pool_registry.sql` applies via `Store::open`; the `''`-sentinel UNIQUE and the FK cascade are proven by tests.
3. `PoolRegistry` trait (`registry.rs`) + `SqlitePoolRegistry` (`registry_impl.rs`) implement all three method groups per the surface above; `proxenos-pools` gains `sqlx`/`async-trait`/`proxenos-audit`/`time`.
4. `upsert_pool_from_probe` preserves `enabled` and emits `pool.discovered` only on insert; `set_backend_reachability` emits only on transition; advisory writes emit nothing; blob/column sync holds.
5. Seven audit payloads registered (29 → 36); emission code in the registry; proto-marker test passes.
6. `CapabilityClass` string discriminants (`capability_class_str` / `_from_str`) + `model_class_overrides` read/write shipped (the `CapabilityClassProto` wire codec defers to 1.5 — recon 4).
7. `backend_memory_state` and `set_pool_override` are absent from the trait (deferred / dropped per decisions 2 and 6), with a one-line rationale in the design notes.
8. The registry is capability-unaware (takes `actor` for audit; no `PoolManage` check) — gating is 1.5.
9. Standard acceptance gate (`fmt` + `clippy --workspace --all-targets -D warnings` + `test --workspace` + `doc -D warnings`) green. Workspace version unchanged at `0.0.4` (the `0.1.0` bump is phase close, 1.7).

## What 1.3 does NOT cover

- **`PoolManage` capability** — 1.4.
- **IPC RPCs + the capability gate** — 1.5 (the registry methods take `actor` but don't check).
- **`proxenos-test-client` subcommands** — 1.6.
- **Backend probing / discovery / calibration** — v1.0/phase-2 (which *drives* the write surface this milestone ships).
- **`backend_memory_state` / admission control** — v1.0/phase-6.
- **Routing / ranking** — v1.0/phase-6 (consumes `list_routable_pools`).

## Open questions deferred to implementation

- **Audit-inside-transaction vs after-commit — resolved (recon 1).** `AuditLog::append` can't enlist in the caller's transaction, so emission is after-commit; the tiny single-process window is accepted and documented.
- **`update_backend_policy`** (post-register sovereignty/isolation mutation) — still deferred; re-register in v1. Add if a concrete need appears.
- **Reason strings for `pool.removed` — resolved.** `POOL_REMOVAL_REASONS = ["backend_removed", "probe_unserved"]` shipped in `proxenos-audit` (+ round-trip smoke test). In v1.3 only `probe_unserved` is emitted (by `remove_pool`); `backend_removed` is **reserved** — the `remove_backend` cascade emits one `backend.removed`, not per-pool `pool.removed`.

## Carry-forward obligations (raised in the 1.3 review)

Recorded here so they become explicit line items in the milestones that own them — the detailed sketches above are the original plan, and where they differ from the shipped code (`store.rs` / `registry_impl.rs` / `0004_pool_registry.sql`), **the code is authoritative**.

- **`last_probed_at` is inert in 1.3 → v1.0/phase-2 (top obligation).** Neither `last_probed_at` field is ever written: `ProbedPool` doesn't carry it, the upsert insert path sets `None` and the update path preserves the prior `None`, and `set_backend_reachability` doesn't touch the backend's. The staleness contract ("advisory, point-in-time") has no timestamp to be stale against until v1.0/phase-2 designs the surface. Two options, **decision deferred to the phase-2 PRD** (must be an explicit line item there or the field rots): (a) the registry stamps `now()` on every probe-driven write — simplest, kills the obligation, but weaker for batched probes; or (b) the probe supplies the timestamp (a `ProbedPool` field + a `probed_at` param on `set_backend_reachability`) — better for batching. The review leans (a).
- **Backend natural-key uniqueness + `PoolError::Conflict`'s first real caller → 1.5.** The upsert is check-then-insert under `BEGIN IMMEDIATE` (race-free; the `UNIQUE` can't fire through it) and `register_backend` mints fresh UUIDs, so `map_unique`'s `Conflict` branch has no live caller in v1.3 (only the raw-SQL sentinel test exercises the constraint). Worse, two `register_backend` calls with the same `(node, endpoint_url)` create twin backends — made a plausible *accident* by the `Err(Audit)`-after-commit window (an operator retries a "failed" register that actually committed). Nothing declared that tuple unique, and `endpoint_url` lives only in the blob so a SQL `UNIQUE` isn't free. Cheapest fix: the 1.5 register handler checks `list_backends` for a same-`(node, endpoint_url)` backend and returns `Conflict` — giving the variant its first real caller. Add to the 1.5 scope.
- **`introduced_in_version` + the prover correction → 1.4.** The seeded `PoolManage` template's `introduced_in_version` should be **`"0.1.0"`** (the version the phase whose close *is* 0.1.0 ships at), not the dev-time `0.0.4`. And design-note recon A comes due: fix the PRD's prover claims (goal #8, acceptance #3, the proposed invariant) — the differential test models only the `HostPattern` lattice, so a unit grant needs only its `Attenuable` arm, not an entry in a grant enumeration.
- **Smaller notes (no 1.3 action; recorded).** `actor_user = None` means audit tooling that filters by user won't surface pool-management events (recoverable via the session→user join) — don't forget it when audit-query UX is built. `set_pool_enablement` always emits, including no-ops, while reachability is transition-only (operator *intent* vs probe *churn*) — now de-facto policy. Residency-vs-`paging_policy` consistency is unenforced (nothing stops `set_pool_residency(PagedOut)` on a `Pinned` backend's pool) — make "the probe respects Amendment 07 §3's per-policy residency states" an explicit **v1.0/phase-2** responsibility rather than adding a backend lookup to every residency write. Test gap: no upsert-path test that `(backend, model, None)` and `(backend, model, Some("draft"))` yield two distinct routable pools (the serving-variant discriminator is only proven at raw-SQL level) — fold one into the 1.4/1.5 suite.
- **1.7 cleanup.** Strike the PRD §1.7 hedge "phase-2 may be the more natural 0.1.0 marker" — settled: `0.1.0` is the version the phase whose close it is ships at.
