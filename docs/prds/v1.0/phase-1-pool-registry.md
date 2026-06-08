# PRD: v1.0/phase-1 — Pool registry (single-machine)

> **Status:** **CLOSED — v1.0/phase-1 shipped at version `0.1.0`.** All seven milestones landed: 1.1 (the `proxenos-pools` types + `proto/pools.proto` + codec), 1.2 (contract decisions, locked in [`phase-1-design-notes.md`](phase-1-design-notes.md)), 1.3 (the `0004` migration + `SqlitePoolRegistry` + 7 audit kinds, [`1.3`](phase-1-milestone-1.3.md)), 1.4 (the `PoolManage` capability + owner template, [`1.4`](phase-1-milestone-1.4.md)), 1.5 (the IPC surface + `PoolManage` gate + register-time hardening, [`1.5`](phase-1-milestone-1.5.md)), 1.6 (the `proxenos-test-client` `backend`/`pool` subcommands + live e2e, [`1.6`](phase-1-milestone-1.6.md) → PR #21), and 1.7 (the [`pool-registry.md`](../../architecture/pool-registry.md) subsystem deep-dive, the five normative invariants, and the `0.0.4 → 0.1.0` version bump, → PR #22). Subsystem deep-dive: [`docs/architecture/pool-registry.md`](../../architecture/pool-registry.md).
> **Priority:** v1.0 (hard prerequisite for v1.0/phase-2 oMLX adapter, which populates what this defines; the routing engine in phase-6 reads this contract)
> **Target executor:** Claude Code (Opus 4.7, xhigh reasoning by default; bump to max for milestone 1.2, the schema/trait contract decisions)
> **Sequencing:** Independent of v1.0/phase-3 (network policy) — per the v1.0 README, phases 1, 2, 3 are parallel after foundation close-out. Phase-1 lands before phase-2. Migration number is `0004` (`0003_network_policy.sql` shipped in v1.0/3.1).
> **Estimated effort:** 1.5–2 weeks for one engineer. The work is schema + trait + management surface; no novel algorithms, but the contract is load-bearing for the whole inference pipeline so the design milestone matters.

## Phase summary

This phase ships the durable, observable data structure that the inference pipeline routes over. It is the contract every downstream phase reads: phase-2 (oMLX) populates it by probing a backend; phase-5 (hosted adapters) adds priced hosted pools; phase-6 (routing) ranks pools to pick a target; phase-8 (Mac app) renders it.

Per [Amendment 07](../../architecture/amendments/07-paging-policy-and-residency.md), the flat `(host × model × backend)` pool of Amendments 01/02 is refined into a small layered model:

- **Node** — a mesh-routable identity. v1.0 has exactly one value, `local`. The `nodes` table itself is deferred to v2.0 mesh; the *node-id type* is used from day one so the mesh generalization adds rows, not columns.
- **Backend instance** — durable, operator-configured per node. Owns the facts that are shared across every model a backend serves: `paging_policy`, memory ceiling, concurrency budget/profile, batch behavior, sovereignty default, `trust_class_isolation`, `backend_management`, the node-local `endpoint_url`, and **reachability**.
- **Pool** — derived by the phase-2 probe, one per `(backend_instance × model-variant × serving-variant)`. Owns per-model state: **residency**, measured `effective_throughput` (with its measurement condition), denormalized **model facts**, and an operator `enabled` flag.
- **Capability class** — a thin operator-editable override layer (`model_class_overrides`) on top of a facts→class default that phase-6 owns.

Concretely this phase ships: the `0004` migration (three tables, full descriptor schema landed up front per the `0003` precedent); the `PoolRegistry` trait with three method groups (read for routing, write for the probe, management for operators); the `PoolManage` capability grant at proto tag 23; pool/backend management IPC RPCs at tags 70+; the audit kinds for backend and pool lifecycle; `proxenos-test-client pool` and `proxenos-test-client backend` subcommands; and the `Arc<dyn PoolRegistry>` handle wired into the kernel via the existing additive `Option<...>` pattern.

**What this phase does not do is talk to any backend.** Pool *creation* is the phase-2 probe's job. Phase-1 is testable end-to-end without a running inference backend: operators register backend-instance config; the probe's write surface is exercised directly by tests simulating what phase-2 will call; `PoolManage` overrides are tested against pools inserted through that write surface. This is the same "schema and surface ship ahead of the code that drives them" discipline `0003_network_policy.sql` used across phase-3's ten milestones.

## Goals

1. A durable registry of backend instances and pools, with the full descriptor schema from Amendment 07 landed in one migration.
2. A `PoolRegistry` trait whose **read surface** gives phase-6 the routing inputs it needs, whose **write surface** gives phase-2's probe everything it needs to populate and update pools, and whose **management surface** backs the operator RPCs.
3. A `PoolManage` capability grant gating the management surface; reads of the registry over IPC are part of that surface (the registry is global system infrastructure, not per-user state, so there is no owner-scoping to fall back on — unlike sandboxes/capabilities/credentials).
4. Reachability (backend), residency (pool), and operator enable/disable modeled as three orthogonal axes, never one health enum.
5. Liveness fields (`residency`, `reachability`, `effective_throughput`, `last_probed_at`) defined as **advisory, point-in-time** in the trait contract and the normative invariants, so a future metrics-fed source ([future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md) §1) is additive.
6. `host` modeled as a stable node identity (single value `local` in v1.0) so mesh adds rows, not columns; `endpoint_url` structurally excluded from any cross-node descriptor projection.
7. Capability class as an override table, not a baked-in classifier; an unclassified model never claims high capability.
8. No `proxenos-prover` change for `PoolManage`: the lattice differential test models only the `HostPattern` lattice, not `CapabilityGrant` variants, so a unit grant needs only its explicit `Attenuable` reflexive arm — guarded by a unit test (the trailing `_ => false` wildcard means the compiler does *not* catch a missing same-variant arm).

## Non-goals

- **Probing any backend.** No HTTP client, no `GET /v1/models`, no calibration prompt. That is phase-2.
- **Routing.** No pool ranking, no policy table, no leaf-to-pool decision. That is phase-6. Phase-1 only *exposes* the read surface routing will consume.
- **Hosted-provider pools.** Phase-5 adds priced hosted backends and the `cost_vector` population. Phase-1 lands the `cost_vector` field in the schema (defaulting to local≈free) but does not populate it for hosted providers.
- **The `nodes` table and mesh routing.** v1.0 has one node, `local`. The node-id type is used; the table and cross-node forwarding are v2.0.
- **A metrics time-series (`pool_metrics`) table or any collector.** Deferred — [future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md) §1. v1.0 liveness comes from the phase-2 probe only.
- **Orchestrated multiplexing** (one endpoint, many model processes, daemon-paged). Deferred — [future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md) §2. v1 vLLM is `pinned`.
- **A facts→class classifier.** Phase-6 owns the default function. Phase-1 ships the override table and the contract that unclassified ⇒ conservative.
- **Memory-ceiling *enforcement* (admission control).** Principle 11's admission check is phase-6's (it runs against the backend instance's ceiling, which phase-1 stores). Phase-1 stores the ceiling; it does not gate dispatch on it.

## Background

### Why this is its own phase

The pool descriptor is the contract the entire inference pipeline hangs on. Three phases read it (2 populates, 5 extends, 6 consumes) and one renders it (8). Defining it as its own phase — ahead of the probe that fills it — keeps the contract coherent and lets the schema land in one reviewed migration rather than accreting across the backend and routing work. It mirrors how phase-3 landed `0003_network_policy.sql` before any code issued a `DnsAllowList` sandbox.

### The concept model (per Amendment 07)

The reshape from a flat pool to node → backend-instance → pool exists because several facts the routing engine needs are **shared across all models a backend serves** and cannot be expressed per-pool without becoming impossible to sum:

- **Memory ceiling** is per-backend. Three oMLX models behind one 96 GB endpoint draw from one ceiling; admission (phase-6) must sum resident footprints across the backend.
- **Concurrency budget** is per-backend. oMLX near-serializes; vLLM has a bounded continuous-batching queue.
- **Reachability** (process up/answering) is per-backend.
- **`endpoint_url`** is per-backend and node-local (`127.0.0.1`); it must never appear in a cross-node descriptor projection.

The cardinality of backend-instance → pool differs by `paging_policy` and that is the point: a `demand_paged` oMLX backend is one instance to many pools (shared ceiling, models swap in and out); a `pinned` v1 vLLM process is one instance to one pool (per-process ceiling, model fixed for the process lifetime).

### Why `paging_policy` and `residency` are two fields, not one

`paging_policy` (backend) answers *can this backend serve a different model than it is serving now, and does it fault models in/out automatically?* — `pinned` (vLLM), `demand_paged` (oMLX), `fronted` (Lemonade). `residency` (pool) answers *what state is this specific model in right now?* — `resident`, `evictable`, `paged_out`, `not_served`. A `pinned` backend's pools are only ever `resident` or `not_served`; a `demand_paged` backend's pools move through all four. Conflating the two re-introduces exactly the mis-routing Amendment 07 §3 calls out. See the amendment for the full taxonomy.

### Why liveness is advisory

`residency` written by a 30 s probe is stale between probes; treating it as ground truth causes cold-load latency spikes on `demand_paged` backends. The contract (Amendment 07 §3, restated in this PRD's normative invariants) is that liveness fields are advisory hints; authoritative readiness is known only at dispatch. This is forward-compatible: the metrics-fed source in [future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md) §1 satisfies the same contract with fresher data.

### Existing infrastructure this phase builds on

- **`proxenos_store::Store` + sqlx migrations.** `0004` follows `0003`'s heavily-commented, FK-rationale, RFC-3339-`Z`, prost-blob style.
- **`proxenos_capabilities`** — the grant enum + proto + `grant_kind` discriminant + `Attenuable` impl + seeded template machinery. `PoolManage` is a unit grant at proto tag 23 (next free).
- **`proxenos_kernel::Kernel`** — holds subsystem handles as `Arc<dyn …>`, with later-added registries as `Option<...>` (the `sandbox_registry` precedent). `pool_registry: Option<Arc<dyn PoolRegistry>>` is added the same way.
- **`proxenos_kernel::dispatch`** — the `check_supplied_capability` helper is the management-RPC gate; the `handle_sandbox_*` functions are the dispatch-handler template.
- **`proxenos-audit`** — `const KIND` on payload structs, the `REGISTERED_AUDIT_KINDS` array, and the `// AUDITED: kind = "…"` markers in the proto that a test cross-checks against the array. New kinds register here.
- **`proxenos-ipc`** — the `ClientFrame`/`ServerFrame` oneof; pool RPCs take tags 70+ (40–45 sandbox, 60–61 network).
- **`proxenos-test-client`** — the clap `Subcommand` pattern (`cap`, `cred`, `handle`, `sandbox`, `network`); `pool` and `backend` are added the same way.
- **`proxenos-prover`** — the Z3 lattice model; **unchanged** by `PoolManage` (the differential test models the `HostPattern` lattice, not `CapabilityGrant` variants — a unit grant has no prover row).

## Architecture

### Data model (Rust)

Types live in a new crate **`proxenos-pools`** (mirrors how the network-policy types live in `proxenos-capabilities`; the registry is large enough and semantically distinct enough to warrant its own crate, and phase-2/5/6 all depend on it). The crate depends on `proxenos-types` (for the node-id and shared id types) and is depended on by `proxenos-kernel`, the phase-2 backend adapter, and the phase-6 router.

```rust
// proxenos-pools/src/lib.rs (sketch)

/// A mesh-routable node identity. v1.0 constructs exactly one,
/// NodeId::LOCAL. The type is used everywhere a pool or backend is
/// addressed so the v2.0 mesh generalization adds rows (more NodeIds),
/// not columns.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NodeId(String);

impl NodeId {
    /// The single node in a v1.0 single-machine deployment.
    pub fn local() -> Self { NodeId("local".into()) }
}

/// How a backend manages the set of models it can serve. Amendment 07 §2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PagingPolicy {
    /// One model per process, no fault-in, no eviction. vLLM.
    /// Pools are only ever `resident` or `not_served`.
    Pinned,
    /// Faults models in/out automatically under memory pressure. oMLX.
    DemandPaged,
    /// Multiple engines behind one endpoint, load semantics between
    /// the other two. Lemonade.
    Fronted,
}

/// A model's current serving state on its pool. Advisory — see the
/// liveness contract. Amendment 07 §3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Residency {
    /// Loaded and ready to serve now.
    Resident,
    /// Loaded but may be paged out under pressure (demand_paged only).
    Evictable,
    /// Known to the backend, not in memory, faultable in on demand
    /// (demand_paged / fronted only); routing here incurs load latency.
    PagedOut,
    /// No process/slot exists for this model on this backend. The only
    /// non-resident state a `pinned` backend ever shows.
    NotServed,
}

/// Whether the backend process is up and answering. Orthogonal to
/// residency and to the operator enabled flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reachability {
    Reachable,
    Unreachable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BackendKind {
    Mlx,                 // oMLX (Apple Silicon)
    Lemonade,            // AMD
    Vllm,                // Nvidia
    OpenAiCompatible,    // generic OpenAI-compatible (hosted fast-inference; phase-5)
    HostedAnthropic,     // native adapters (phase-5)
    HostedOpenAi,
    HostedGoogle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SovereigntyClass { Local, HostedTrusted, HostedAggregator }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TrustClassIsolation { Shared, Partitioned }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BackendManagement { External, Managed }   // Managed reserved for v2+ (future/0014 §2)

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConcurrencyProfile {
    ConcurrentOk,
    SerializesWithQueue { depth: u32 },
    SerializesStrict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BatchBehavior { RewardsBatch, Neutral, PenaltyOnBatch }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CapabilityClass { Small, Mid, Large, Frontier }

/// Operator-configured, durable. Owns everything shared across the
/// models this backend serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendInstance {
    pub id: BackendInstanceId,        // UUID
    pub node: NodeId,                 // `local` in v1.0
    pub kind: BackendKind,
    pub paging_policy: PagingPolicy,
    /// Node-local. NEVER included in a cross-node projection of this
    /// backend (see `CrossNodeBackendView`). For local backends this is
    /// `http://127.0.0.1:<port>/v1`.
    pub endpoint_url: String,
    pub memory_ceiling_bytes: Option<u64>,   // None = unknown/unbounded (hosted)
    pub concurrency_budget: u32,
    pub concurrency_profile: ConcurrencyProfile,
    pub batch_behavior: BatchBehavior,
    pub sovereignty_default: SovereigntyClass,
    pub trust_class_isolation: TrustClassIsolation,
    pub backend_management: BackendManagement,
    /// Advisory; written by the phase-2 probe. See the liveness contract.
    pub reachability: Reachability,
    pub last_probed_at: Option<String>,      // RFC 3339 'Z'
    pub backend_version: Option<String>,
}

/// Intrinsic model attributes — facts, not judgments. Denormalized into
/// the pool descriptor (per the <10-hosts decision; no catalog table).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFacts {
    pub total_params: Option<u64>,
    pub active_params: Option<u64>,          // MoE active-parameter count
    pub context_window: Option<u32>,
    pub modality: Vec<Modality>,             // text, vision, ...
    pub quantization: Option<String>,        // "mxfp4", "q4_k_m", ...
    pub mtp_capable: bool,                    // model has MTP heads (a fact)
    pub family: Option<String>,               // "llama-3.3", "gpt-oss", ...
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Modality { Text, Vision, Audio }

/// Acceleration *realized* on this pool (distinct from the model fact
/// `mtp_capable`): whether the backend has MTP active and whether a
/// draft model is loaded. Amendment 01.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acceleration {
    pub mtp_active: bool,
    pub draft_model: Option<String>,
}

/// A measured throughput sample with its condition, so values are only
/// compared within-condition (the adversarial analysis's stress-case 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThroughputSample {
    pub tok_per_s: f32,
    pub measured_at_concurrency: u32,        // 1 = idle calibration
}

/// Cost vector. Local ≈ free; hosted priced in phase-5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CostVector {
    pub input_usd_per_mtok: f64,
    pub output_usd_per_mtok: f64,
    pub free_tier_quota_tok: Option<u64>,
}

/// Probe-derived. Owns per-model state. One per
/// (backend_instance × model-variant × serving-variant).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pool {
    pub id: PoolId,                          // UUID
    pub backend_instance: BackendInstanceId,
    pub node: NodeId,                         // denormalized from the backend for the routing query
    /// The backend-reported model identity (v1: the `/v1/models` string).
    /// Cross-backend equivalence ("same model on two hosts") is deferred
    /// to mesh — Amendment 07 §5.
    pub model_variant_id: String,
    /// Discriminates pools that share a (backend, model) but differ in
    /// serving config — a draft-mode pool vs the same model without it,
    /// or a partitioned pool. `None` for the plain case. This is why
    /// (backend × model) is NOT a unique key (stress-case 2).
    pub serving_variant: Option<String>,
    pub model_facts: ModelFacts,
    pub acceleration: Acceleration,
    pub cost_vector: CostVector,
    /// Advisory; written by the phase-2 probe. See the liveness contract.
    pub residency: Residency,
    pub effective_throughput: Option<ThroughputSample>,
    /// Operator enable/disable — the third orthogonal axis. A disabled
    /// pool is excluded from routing regardless of residency/reachability.
    pub enabled: bool,
    pub last_probed_at: Option<String>,
}

/// The projection a remote node is allowed to see. STRUCTURALLY omits
/// `endpoint_url` and any node-local field, so a remote node can never
/// dial the owning node's loopback (stress-case 1). v1.0 never builds
/// these (single node); the type exists so the mesh work in v2.0 has the
/// safe projection from day one. The compiler enforces the omission —
/// there is no field to leak.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossNodeBackendView {
    pub id: BackendInstanceId,
    pub node: NodeId,
    pub kind: BackendKind,
    pub paging_policy: PagingPolicy,
    pub sovereignty_default: SovereigntyClass,
    pub trust_class_isolation: TrustClassIsolation,
    pub reachability: Reachability,
    // NO endpoint_url. NO memory_ceiling (node-local capacity detail).
}
```

### The `PoolRegistry` trait

One trait, three method groups, matching its three consumers. `proxenos-kernel` holds `Option<Arc<dyn PoolRegistry>>`.

```rust
#[async_trait]
pub trait PoolRegistry: Send + Sync {
    // ---- READ surface (phase-6 routing consumes this) ----
    /// Pools eligible for routing: enabled, on a reachable backend,
    /// optionally filtered. Residency is returned as-is (advisory) for
    /// the router to weight; this method does NOT filter on residency,
    /// because a `paged_out` pool is still routable (at a latency cost).
    async fn list_routable_pools(&self, filter: PoolFilter) -> Result<Vec<Pool>, PoolError>;
    async fn get_pool(&self, id: &PoolId) -> Result<Option<Pool>, PoolError>;
    async fn get_backend(&self, id: &BackendInstanceId) -> Result<Option<BackendInstance>, PoolError>;
    /// Resident footprints summed across a backend's pools — the input
    /// to phase-6's Principle-11 admission check. Returns the backend's
    /// ceiling and the current sum so the caller can compute headroom.
    async fn backend_memory_state(&self, id: &BackendInstanceId)
        -> Result<BackendMemoryState, PoolError>;

    // ---- WRITE surface (phase-2 probe drives this) ----
    /// Upsert a pool discovered by a probe. Creates on first sight of a
    /// (backend × model × serving-variant); updates facts/acceleration
    /// on subsequent probes. This is the ONLY path that creates pools
    /// (PoolManage cannot — decision 2).
    async fn upsert_pool_from_probe(&self, pool: ProbedPool) -> Result<PoolId, PoolError>;
    /// Advisory liveness writes. Cheap; called every probe interval.
    async fn set_backend_reachability(&self, id: &BackendInstanceId, r: Reachability)
        -> Result<(), PoolError>;
    async fn set_pool_residency(&self, id: &PoolId, r: Residency) -> Result<(), PoolError>;
    async fn record_pool_throughput(&self, id: &PoolId, sample: ThroughputSample)
        -> Result<(), PoolError>;
    /// Remove a pool the backend no longer serves (model unloaded on a
    /// `pinned` backend whose process stopped, or backend removed).
    async fn remove_pool(&self, id: &PoolId) -> Result<(), PoolError>;

    // ---- MANAGEMENT surface (PoolManage-gated IPC RPCs back these) ----
    async fn register_backend(&self, cfg: BackendConfig, actor: SessionId)
        -> Result<BackendInstanceId, PoolError>;
    async fn remove_backend(&self, id: &BackendInstanceId, actor: SessionId)
        -> Result<(), PoolError>;          // cascades pool removal
    async fn list_backends(&self) -> Result<Vec<BackendInstance>, PoolError>;
    async fn list_pools(&self, include_disabled: bool) -> Result<Vec<Pool>, PoolError>;
    /// Operator overrides on a probe-discovered pool: sovereignty class,
    /// trust-class isolation, capability-class label (writes the override
    /// table), partition tag. Never creates a pool.
    async fn set_pool_override(&self, id: &PoolId, ov: PoolOverride, actor: SessionId)
        -> Result<(), PoolError>;
    async fn set_pool_enablement(&self, id: &PoolId, enabled: bool, actor: SessionId)
        -> Result<(), PoolError>;
    async fn get_class_override(&self, model_variant_id: &str)
        -> Result<Option<CapabilityClass>, PoolError>;
    async fn set_class_override(&self, model_variant_id: &str, class: Option<CapabilityClass>, actor: SessionId)
        -> Result<(), PoolError>;
}
```

The split makes the phase boundaries legible: phase-2 touches only the WRITE group; phase-6 touches only the READ group; the PoolManage RPCs touch only the MANAGEMENT group. The `v1.0` daemon constructs a single SQLite-backed impl (`SqlitePoolRegistry`) over `proxenos_store::Store`.

### Capability grant

`PoolManage` is a **unit grant** (no scope payload) — it authorizes the management surface as a whole, like `CredentialManage` / `SandboxLifecycle`. Proto tag **23** (next free; see `proto/capabilities.proto` — phase-3 used 22 for `network_policy`).

```protobuf
// proto/capabilities.proto — append to the oneof
    // ---- v1.0/phase-1 (pool registry) ----
    UnitGrant pool_manage = 23;
```

```rust
// proxenos-capabilities/src/grant.rs — append to CapabilityGrant
    /// Authority over the pool/backend management surface: register and
    /// remove backend instances, set pool overrides, enable/disable
    /// pools, edit capability-class overrides, and read the registry
    /// over IPC. The pool registry is global system infrastructure with
    /// no per-user scoping, so even listing is gated here (unlike the
    /// owner-scoped ListCapabilities / ListSandboxes reads).
    PoolManage,
```

Attenuation: a unit grant's lattice row is reflexive equality (`PoolManage` is-at-most-as-permissive-as `PoolManage`; not comparable to any other variant), identical to the other unit grants. **No `proxenos-prover` change is needed** — `tests/lattice_differential.rs` models only the `HostPattern` lattice, not `CapabilityGrant` variants. The guard is the explicit `(PoolManage, PoolManage) => true` arm in `Attenuable` plus its unit test: the trailing `_ => false` covers only cross-variant pairs and would silently absorb a missing same-variant arm, so the compiler does *not* catch its omission — the unit test is the net.

Seeded template: a `PoolManage` template bound to the `owner` role, `introduced_in_version = "0.1.0"` (its owning phase's close version, per CLAUDE.md's phase-tracked versioning convention — the pre-1.0 minor tracks the v1.0 phase number, so phase-1 work is `0.1.0`-era regardless of when during the phase it lands in code). The single local owner holds it; no other principal does in v1.

### IPC additions

Pool/backend RPCs take the **70-band** (40–45 sandbox, 60–61 network). All are `PoolManage`-gated (the registry is global infra; there is no owner-scoped read fallback). **Ten** request/response pairs at tags 70–79, mirroring the as-built trait. (This supersedes an earlier eight-at-70–77 sketch that predated 1.3's decision-6 drop of `set_pool_override` and the `get_backend` / `list_routable_pools` / `get_class_override` trait methods.)

```protobuf
// proto/ipc.proto — ClientFrame.body oneof (+ matching responses at the same tags)
    RegisterBackendRequest   register_backend     = 70;  // manage
    RemoveBackendRequest     remove_backend       = 71;  // manage
    ListBackendsRequest      list_backends        = 72;  // read
    GetBackendRequest        get_backend          = 73;  // read
    ListPoolsRequest         list_pools           = 74;  // read
    GetPoolRequest           get_pool             = 75;  // read
    ListRoutablePoolsRequest list_routable_pools  = 76;  // read
    SetPoolEnablementRequest set_pool_enablement  = 77;  // manage
    GetClassOverrideRequest  get_class_override   = 78;  // read
    SetClassOverrideRequest  set_class_override   = 79;  // manage
```

`ipc.proto` imports `pools.proto` (the `capabilities.proto` precedent + an `extern_path` in the proto build): list/get responses carry full `BackendInstanceProto` / `PoolProto` descriptors, `register_backend` carries a `BackendConfigProto` (operator-input fields, **no node** — the handler stamps the daemon's pinned node), and the class-override RPCs carry `CapabilityClassProto`. Every request carries a `string capability_id`; reads and writes gate through two wrappers (the future-`PoolObserve` seam). Append-only tag discipline as everywhere.

### Audit kinds

Seven new kinds (29 → 36). Phase-1 *registers* all seven (they are append-only; the `// AUDITED` proto markers and `REGISTERED_AUDIT_KINDS` must exist) and *emits* the operator-driven ones; the probe-driven ones (`backend.reachability_changed`, `pool.discovered`, `pool.removed`) have their emission code in 1.3 too but only *fire* once the phase-2 probe drives the methods — same as `0003` registering network kinds ahead of emission. (As built, registration landed in 1.3, not the IPC milestone — the `docs_cite_current_audit_kind_count` guard forces the count bump the moment the kinds register.)

| Kind | Emitted by | Trigger |
|---|---|---|
| `backend.registered` | phase-1 (operator) | `register_backend` |
| `backend.removed` | phase-1 (operator) | `remove_backend` (also cascades `pool.removed`) |
| `backend.reachability_changed` | phase-2 (probe) | up→down or down→up transition |
| `pool.discovered` | phase-2 (probe) | first sight of a (backend × model × variant) |
| `pool.removed` | phase-1 + phase-2 | backend removed / model no longer served |
| `pool.override_set` | phase-1 (operator) | `set_pool_override` or `set_class_override` |
| `pool.enablement_changed` | phase-1 (operator) | `set_pool_enablement` (carries the new `enabled` bool — single kind with a direction field, matching the `sandbox.signal_sent` precedent rather than separate enabled/disabled kinds) |

**Residency transitions are NOT audited.** A `demand_paged` backend swaps constantly; auditing every transition would flood the hash chain with advisory churn. Residency is written to the pool row, not the audit log. Reachability transitions *are* audited (coarse, operationally significant). This is the deliberate line between advisory state (row only) and consequential events (hash chain).

## Data model summary

### SQLite migration `0004`

Three tables, full descriptor schema landed up front. Indexed columns are the routing hot-query keys; the rich descriptor rides in prost blobs (the `0003` pattern). Heavily commented with FK-cascade rationale; all timestamps RFC 3339 with `Z`.

```sql
-- Migration 0004: pool registry
--
-- Lands the schema for v1.0/phase-1 (pool registry). Per Amendment 07,
-- the flat (host × model × backend) pool splits into backend_instances
-- (operator config; owns shared ceiling/budget/reachability/endpoint)
-- and pools (probe-derived; owns per-model residency/throughput/facts),
-- with capability class in a separate override table.
--
-- At this migration's commit the tables are populated only by tests and
-- the management RPCs (backend config + overrides). Pool *rows* are
-- created by the phase-2 probe via PoolRegistry::upsert_pool_from_probe;
-- no probe ships in phase-1. Schema lands up front so the migration log
-- stays monotonic across phase-1/2/5, matching 0003_network_policy.
--
-- FK rationale:
--   pools.backend_instance_id -> backend_instances(id) ON DELETE CASCADE:
--     removing a backend removes its pools (remove_backend cascades).
--   *_overrides.set_by_session -> sessions(id): provenance; sessions are
--     not row-deleted, so no cascade needed (matches capabilities FKs).

-- =============================================================================
-- 1. backend_instances — operator-configured, durable, per node
-- =============================================================================
CREATE TABLE backend_instances (
    id                      TEXT PRIMARY KEY NOT NULL,   -- UUID v4
    node_id                 TEXT NOT NULL,               -- 'local' in v1.0; node identity (Amendment 07 §1)
    backend_kind            TEXT NOT NULL,               -- 'mlx'|'lemonade'|'vllm'|'openai_compatible'|'hosted_anthropic'|...
    paging_policy           TEXT NOT NULL,               -- 'pinned'|'demand_paged'|'fronted'
    endpoint_url            TEXT NOT NULL,               -- NODE-LOCAL; never in a cross-node projection
    memory_ceiling_bytes    INTEGER,                     -- NULL = unknown/unbounded (hosted)
    concurrency_budget      INTEGER NOT NULL,
    reachability            TEXT NOT NULL DEFAULT 'unreachable',  -- advisory; probe writes (phase-2)
    descriptor_blob         BLOB NOT NULL,               -- prost BackendInstanceProto: concurrency_profile, batch_behavior, sovereignty_default, trust_class_isolation, backend_management, backend_version
    created_at              TEXT NOT NULL,               -- RFC 3339 'Z'
    updated_at              TEXT NOT NULL,
    last_probed_at          TEXT                         -- nullable; set by probe (phase-2)
);
CREATE INDEX idx_backend_instances_node ON backend_instances(node_id);
CREATE INDEX idx_backend_instances_reach ON backend_instances(reachability);

-- =============================================================================
-- 2. pools — probe-derived, per (backend × model-variant × serving-variant)
-- =============================================================================
CREATE TABLE pools (
    id                      TEXT PRIMARY KEY NOT NULL,   -- UUID v4 (synthetic PK: the natural tuple is NOT unique — stress-case 2)
    backend_instance_id     TEXT NOT NULL REFERENCES backend_instances(id) ON DELETE CASCADE,
    node_id                 TEXT NOT NULL,               -- denormalized from backend for the routing query
    model_variant_id        TEXT NOT NULL,               -- backend-reported model id (Amendment 07 §5)
    serving_variant         TEXT,                        -- NULL plain; else draft-model / partition discriminator
    residency               TEXT NOT NULL DEFAULT 'not_served',  -- advisory; probe writes (phase-2)
    enabled                 INTEGER NOT NULL DEFAULT 1,  -- operator toggle (third orthogonal axis)
    effective_throughput_blob BLOB,                      -- prost ThroughputSample (value + measured_at_concurrency); NULL until calibrated
    descriptor_blob         BLOB NOT NULL,               -- prost PoolDescriptorProto: ModelFacts, Acceleration, CostVector
    created_at              TEXT NOT NULL,
    updated_at              TEXT NOT NULL,
    last_probed_at          TEXT,
    UNIQUE (backend_instance_id, model_variant_id, serving_variant)  -- the real identity; serving_variant disambiguates
);
CREATE INDEX idx_pools_node ON pools(node_id);
CREATE INDEX idx_pools_backend ON pools(backend_instance_id);
CREATE INDEX idx_pools_model ON pools(model_variant_id);
CREATE INDEX idx_pools_routable ON pools(enabled, residency);  -- routing hot-query prefilter

-- =============================================================================
-- 3. model_class_overrides — the thin, flexible capability-class layer
-- =============================================================================
-- Operator-editable mapping from model identity to capability class,
-- taking precedence over phase-6's facts->class default. Reclassifying
-- edits this table; it never rewrites pool rows. Keyed by model id (not
-- pool id) so the label follows the model across pools/backends. NULL is
-- expressible by row absence (unclassified -> conservative default).
CREATE TABLE model_class_overrides (
    model_variant_id        TEXT PRIMARY KEY NOT NULL,
    capability_class        TEXT NOT NULL,               -- 'small'|'mid'|'large'|'frontier'
    set_by_session          TEXT REFERENCES sessions(id),
    created_at              TEXT NOT NULL,
    updated_at              TEXT NOT NULL
);
```

Note on the `UNIQUE` constraint: it encodes Amendment 07's rule that `(backend × model)` is *not* unique — `serving_variant` is what makes a draft-mode pool distinct from the plain pool for the same model. A `NULL` `serving_variant` participates in the unique constraint as a distinct value under SQLite semantics; the registry normalizes "plain" to a sentinel if needed to avoid the NULL-uniqueness footgun (decided in milestone 1.2).

## API surface

The new public types in `proxenos-pools` (above): `NodeId`, `PagingPolicy`, `Residency`, `Reachability`, `BackendKind`, `SovereigntyClass`, `TrustClassIsolation`, `BackendManagement`, `ConcurrencyProfile`, `BatchBehavior`, `CapabilityClass`, `Modality`, `BackendInstance`, `ModelFacts`, `Acceleration`, `ThroughputSample`, `CostVector`, `Pool`, `CrossNodeBackendView`, the `PoolRegistry` trait, `SqlitePoolRegistry`, and the input/error types (`BackendConfig`, `ProbedPool`, `PoolOverride`, `PoolFilter`, `BackendMemoryState`, `PoolError`).

New public grant variant in `proxenos-capabilities`: `CapabilityGrant::PoolManage`.

New kernel field: `proxenos_kernel::Kernel.pool_registry: Option<Arc<dyn PoolRegistry>>`, wired in `Kernel::new` after `sandbox_registry`.

## Audit events

Payloads in `proto/audit_events.proto`, each with its `// AUDITED: kind = "…"` marker:

```protobuf
message BackendRegisteredPayload { string backend_id = 1; string node_id = 2; string backend_kind = 3; string paging_policy = 4; }
message BackendRemovedPayload { string backend_id = 1; uint32 pools_removed = 2; }
message BackendReachabilityChangedPayload { string backend_id = 1; string from = 2; string to = 3; }  // emitted phase-2
message PoolDiscoveredPayload { string pool_id = 1; string backend_id = 2; string model_variant_id = 3; }  // emitted phase-2
message PoolRemovedPayload { string pool_id = 1; string reason = 2; }
message PoolOverrideSetPayload { string pool_id = 1; string override_kind = 2; }  // also used for class overrides (pool_id empty, model id in a field)
message PoolEnablementChangedPayload { string pool_id = 1; bool enabled = 2; }
```

## Implementation plan

Estimated 1.5–2 weeks. Single phase; milestones organize the work.

### Milestone 1.1 — `proxenos-pools` crate + types (2-3 days) — **SHIPPED 2026-06-06** (PR #17 → `2daaddb`; encode/validate + error-taxonomy refinements in `2118780`)

- Create the `proxenos-pools` crate; add to the workspace members and `[workspace.dependencies]`.
- Define all types from §"Data model (Rust)". Mark enums `#[non_exhaustive]`.
- `proto/pools.proto` with `BackendInstanceProto`, `PoolDescriptorProto`, `ModelFactsProto`, `ThroughputSampleProto`, and the enum protos. Codec (to/from prost) for the blob types, with round-trip unit tests (the proto3-default footguns: `memory_ceiling_bytes` `Option` ↔ `0`, enum `_UNSPECIFIED = 0` rejected on decode — mirror the `NetworkPolicy` precedent).
- Acceptance gate: build, test, clippy `-D warnings`, doc.

### Milestone 1.2 — Contract decisions (1 day; max reasoning) — **SHIPPED 2026-06-06** (decisions pulled forward into 1.1)

**Resolved during 1.1 — see [`phase-1-design-notes.md`](phase-1-design-notes.md) §1–4 (Locked)**, the source of truth for these decisions and their rationale. In brief: (1) `serving_variant` is `Option<String>` (`None` = plain) with an `''` NOT NULL DB sentinel — not `'plain'`, which could be a real serving variant; (2) `NodeId` is a validated `String` newtype, single value `local` in v1, nothing branches on the value beyond construction; (3) `CrossNodeBackendView` is defined now (compiler-enforced `endpoint_url` omission), with no `From<BackendInstance>` projection path until v2 mesh; (4) all pool RPCs are `PoolManage`-gated with no owner-scoped fallback, so `Pool`/`BackendInstance` carry no owner field. (The design-notes also records decisions 5–7 — id placement, full-proto granularity, and the `BackendKind` 1–99 / 100+ tag convention — plus the PRD reconciliations found during 1.1.)

### Milestone 1.3 — `0004` migration + `SqlitePoolRegistry` (3-4 days) — **SHIPPED 2026-06-06** (PR #18 → `2462c87`)

- Write `0004_pool_registry.sql` per §"Data model summary".
- Implement `SqlitePoolRegistry` over `proxenos_store::Store`: all three method groups.
- WRITE-surface methods (`upsert_pool_from_probe`, `set_*`, `remove_pool`) — the surface phase-2 will drive; unit-test them directly (this is how phase-1 is exercised without a backend).
- READ-surface methods (`list_routable_pools` with the enabled+reachable filter, `backend_memory_state` summing resident footprints across a backend's pools).
- MANAGEMENT-surface methods (`register_backend`, overrides, enablement, class overrides) with audit emission.
- Integration tests against a temp SQLite DB: register backend → upsert pools via the write surface → assert routable list, memory-state sum, override application, enablement filtering, cascade-on-backend-remove.
- Acceptance gate.

### Milestone 1.4 — `PoolManage` capability (1-2 days) — **SHIPPED 2026-06-06** (PR #19 → `0060235`)

- Add `PoolManage` to `proto/capabilities.proto` (tag 23), the `CapabilityGrant` enum, the `grant_kind` discriminant, the codec, and the `Attenuable` impl (reflexive unit-grant row).
- Seed a `PoolManage` template for the `owner` role (`introduced_in_version` = `"0.1.0"`, its owning phase's close version per the phase-tracked convention).
- **No `proxenos-prover` change.** The differential test models only the `HostPattern` lattice; the guard for a unit grant is the explicit `(PoolManage, PoolManage) => true` `Attenuable` arm + its unit test (the `_ => false` wildcard hides a missing same-variant arm from the compiler).
- Unit tests: a `PoolManage` capability checks/attenuates like the other unit grants.
- Acceptance gate.

### Milestone 1.5 — IPC + kernel dispatch (2-3 days) — **SHIPPED 2026-06-07** (PR #20 → `710c2b9`)

- `proto/ipc.proto`: the ten RPC request/response pairs at tags 70–79, referencing `proto/pools.proto` messages (`ipc.proto` imports `pools.proto`).
- `proxenos_kernel::Kernel.pool_registry: Option<Arc<dyn PoolRegistry>>`; wire in `Kernel::new`.
- Dispatch handlers in `proxenos-kernel/src/dispatch.rs` following the `handle_sandbox_*` template; each gates via `check_supplied_capability(..., &CapabilityGrant::PoolManage, "…")`, then calls the management surface, then maps errors to wire. An `UNAVAILABLE` arm for when `pool_registry` is `None` (mirrors the `sandbox_registry` guard).
- The seven audit kinds are already registered in `proxenos-audit` (`const KIND`, `REGISTERED_AUDIT_KINDS`, `// AUDITED` proto markers) as of 1.3; the proto-marker-vs-array test passes at 36 kinds.
- Acceptance gate.

### Milestone 1.6 — `proxenos-test-client` subcommands (1-2 days) — **SHIPPED 2026-06-08** (PR #21 → `f07762c`)

- `proxenos-test-client backend register|remove|list` and `proxenos-test-client pool list|get|override|enable|disable|class` following the existing clap `Subcommand` pattern.
- Each drives the corresponding IPC RPC; output formatting consistent with the `sandbox`/`network` subcommands.
- A scripted integration test: register a backend, insert a pool via the write surface (test helper), list/get/override/disable through the client, assert observable effects.
- Acceptance gate.

### Milestone 1.7 — Docs + amendment + future doc + phase close (1-2 days) — **SHIPPED 2026-06-08** (PR #22 → `e28ed4a`; phase close, version `0.1.0`)

> As-built reconciliation: **Amendment 07 and `future/0014` were pulled forward** — both
> landed (and were indexed in `principles.md` / `future/README.md`) during the earlier
> milestones, and the `backend.*`/`pool.*` audit-kind + `PoolManage` invariants landed in
> 1.3–1.5. So 1.7 as-built was: the `docs/architecture/pool-registry.md` deep-dive (+ the
> `architecture/README.md` index), the five normative invariants (liveness-advisory,
> three-axes, probe-only-creates, node-local-`endpoint_url`, class-conservatism) in
> `invariants.md`, the `0.0.4 → 0.1.0` version bump, and the CLAUDE.md / `v1.0/README.md`
> status pass.

- Land **Amendment 07** (`docs/architecture/amendments/07-paging-policy-and-residency.md`) and add it to the "Amendments applying to this doc" block at the top of `docs/architecture/principles.md`.
- Land **`docs/future/0014-pool-observability-and-orchestrated-multiplexing.md`** and add its row to `docs/future/README.md`'s index.
- Add a `docs/architecture/pool-registry.md` subsystem deep-dive (the network-policy precedent).
- Update `docs/prds/v1.0/README.md` to mark phase-1's status and point at this PRD.
- Update `CLAUDE.md`: the status snapshot (phase-1 shipped; audit kinds 29→36 (the count was bumped in 1.3); the `proxenos-pools` crate; the workspace version bumps to `0.1.0` at phase-1 close — the phase-tracked convention (the pre-1.0 minor tracks the v1.0 phase number; `0.2.0` then opens at v1.0/phase-2), per CLAUDE.md's versioning convention), and the relevant normative invariants (the liveness-is-advisory contract; the three-orthogonal-axes rule; `endpoint_url` never crosses nodes; class-override conservatism).
- Acceptance gate.

## Normative invariants (what reviewers must protect)

These land in `docs/architecture/invariants.md` (and the CLAUDE.md checklist points there):

- **Liveness is advisory.** `residency`, `reachability`, `effective_throughput`, `last_probed_at` are point-in-time hints, not ground truth. Routing must treat expected-resident-but-cold as a latency miss, never an error. (Amendment 07 §3.)
- **Three orthogonal axes.** `reachability` (backend), `residency` (pool), `enabled` (operator) are never collapsed into one health enum.
- **Pools are created only by the probe write surface.** `PoolManage` and the management RPCs never create a pool (`backend_management: external` means the daemon can't load models, so an operator-created pool would be permanently cold). Operators register *backends* and set *overrides*; the probe discovers *pools*.
- **`endpoint_url` is node-local and never crosses a node boundary.** The only cross-node projection is `CrossNodeBackendView`, which structurally has no URL field. Remote inference routes through the owning daemon.
- **`(backend × model)` is not unique; `serving_variant` disambiguates.** A draft-mode pool and the plain pool for the same model are distinct rows.
- **Unclassified models route conservatively.** Absence from `model_class_overrides` plus phase-6's facts→class default must never claim high capability from missing information.
- **Residency transitions are not audited; reachability transitions are.** Advisory churn stays out of the hash chain.
- **Every `CapabilityGrant` variant has an explicit same-variant `Attenuable` arm.** The trailing `_ => false` covers only cross-variant pairs and must never absorb a same-variant comparison; each unit grant's reflexive arm is pinned by a unit test (the prover differential test models the `HostPattern` lattice, not grant variants, so it is *not* the net here).
- **The descriptor schema is the contract; new fields are append-only** in the prost messages, mirroring the proto-tag discipline.

## Testing strategy

- Codec round-trip tests for every blob proto (the proto3-default footguns).
- `SqlitePoolRegistry` integration tests against temp DBs: write-surface upsert/update/remove; read-surface routable-filter and memory-state sum; management overrides and enablement; backend-remove cascade.
- Capability tests: `PoolManage` check/attenuate; the seeded template (owner-only, `introduced_in_version` 0.1.0); the explicit reflexive-arm unit test.
- IPC tests through a real daemon: each RPC, the `PoolManage` gate (authorized and denied), the `UNAVAILABLE` arm when no registry.
- Audit tests: each operator-driven kind appears in the hash chain in order; the proto-marker-vs-`REGISTERED_AUDIT_KINDS` test at 36 kinds; residency writes do NOT appear in the chain.
- Test-client scripted integration (milestone 1.6).
- No backend, no probe, no routing — those are phase-2 and phase-6.

## Acceptance criteria for the phase as a whole

1. `proxenos-pools` crate exists with the full type set and codec.
2. `0004_pool_registry.sql` lands the three-table schema; `SqlitePoolRegistry` implements all three method groups; the write surface is exercised by tests (no backend needed).
3. `PoolManage` grant at proto tag 23, in the enum, discriminant, codec, and `Attenuable` (the explicit reflexive arm + its unit test), and a seeded `owner` template (`introduced_in_version` 0.1.0); **no `proxenos-prover` change**.
4. Seven audit kinds registered (29→36); the proto-marker test passes; operator-driven kinds emit; residency transitions do not.
5. Pool/backend RPCs at tags 70–79, all `PoolManage`-gated, dispatched with the `UNAVAILABLE`-when-absent arm; `pool_registry` wired into the kernel.
6. `proxenos-test-client backend` and `pool` subcommands work end-to-end.
7. Amendment 07 landed and indexed in `principles.md`; `future/0014` landed and indexed; `docs/architecture/pool-registry.md` exists; `CLAUDE.md` and `invariants.md` updated.
8. The liveness-advisory contract, three-axes rule, probe-only-creates rule, node-local-`endpoint_url` rule, and class-conservatism are written into `invariants.md`.
9. Standard acceptance gate (`cargo fmt` + `clippy -D warnings` + `test` + `doc -D warnings`) green at HEAD.

## Risks and open questions

- **Over-building for mesh.** The node-id type and `CrossNodeBackendView` are v2 scaffolding landing in v1. Mitigation: the type costs ~nothing (a string newtype) and the view is a struct with no runtime path; both prevent a migration/contract change later (the whole point of the "build mesh in from the ground up" decision). If milestone 1.2 finds the view adds real complexity, stub it to a doc note instead.
- **Descriptor blob vs columns split could be wrong.** If phase-6 turns out to filter on a field that's in the blob (not a column), it pays a deserialize cost or wants a new index. Mitigation: the routing hot-query keys (node, model, enabled, residency, reachability) are columns by design; everything phase-6 *ranks* on (cost, throughput, acceleration) is read after the prefilter narrows the set, so blob-resident is fine. Revisit if phase-6 surfaces a filter need.
- **`0.1.0` bump placement — settled (phase-tracked).** `0.1.0` lands at **v1.0/phase-1 close** (milestone 1.7): the pre-1.0 minor tracks the v1.0 phase number, so each `0.N.0` marks phase-N done. The seeded `PoolManage` template carries `introduced_in_version = "0.1.0"` accordingly — its owning phase's close version. (v1.0/phase-3 shipped early under the older patch-per-close scheme; `0.3.0` is its retroactive marker — see CLAUDE.md §"Versioning conventions".)
- **Class-override keyed by exact model id** won't match across quant variants (`gpt-oss-120b` vs `gpt-oss-120b-mxfp4`). Mitigation: v1 keys on the exact backend-reported id; pattern-matching class overrides are a phase-6 concern if needed. Documented.

## What this phase does NOT cover

- Probing, discovery, calibration, health-checking — phase-2.
- Routing, ranking, policy, admission *enforcement* — phase-6.
- Hosted-provider pools and cost population — phase-5.
- The `nodes` table and cross-node forwarding — v2.0 mesh.
- `pool_metrics` and metrics-fed liveness — [future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md) §1.
- Orchestrated multiplexing / `managed` backends — [future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md) §2.

## Open questions deferred to implementation

- **`serving_variant` sentinel vs NULL** — milestone 1.2.
- **Whether `backend_memory_state` lives on the trait or is computed by phase-6** from `list_routable_pools` + per-pool footprint. Lean: on the trait (the registry owns the sum; phase-6 shouldn't re-derive it). Confirm when phase-6 is specced.
- **Per-model-class calibration prompts** (carried from Amendment 02) — phase-2.
- **Canonical cross-backend model identity** (Amendment 07 §5) — mesh.
