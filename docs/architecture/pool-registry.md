# Pool registry

v1.0/phase-1. The durable, observable data structure the whole inference
pipeline routes over: a registry of **backend instances** (operator-configured,
per node) and the **pools** derived from them (one per backend × model-variant ×
serving-variant). It is the contract every downstream phase reads — phase-2
(oMLX) populates it by probing a backend, phase-5 (hosted adapters) adds priced
pools, phase-6 (routing) ranks pools to pick a target, phase-8 (Mac app) renders
it — and it ships **ahead of any code that talks to a backend**. Phase-1 defines
and gates the structure; nothing in it issues an HTTP request.

The whole point is that several facts the router needs are **shared across every
model a backend serves** and cannot be expressed per-pool without becoming
impossible to sum (a 96 GB memory ceiling, a concurrency budget, process
reachability). So the flat `(host × model × backend)` pool of Amendments 01/02
is refined by [Amendment 07](amendments/07-paging-policy-and-residency.md) into a
small layered model that lands in one reviewed migration.

The domain types live in
[`proxenos-pools/src/types.rs`](../../crates/proxenos-pools/src/types.rs); the
`PoolRegistry` trait in
[`registry.rs`](../../crates/proxenos-pools/src/registry.rs); the SQLite impl in
[`registry_impl.rs`](../../crates/proxenos-pools/src/registry_impl.rs) +
[`store.rs`](../../crates/proxenos-pools/src/store.rs). The normative PRD is
[`docs/prds/v1.0/phase-1-pool-registry.md`](../prds/v1.0/phase-1-pool-registry.md).

## The concept model

[Amendment 07](amendments/07-paging-policy-and-residency.md) gives four layers,
each owning exactly the state at its grain:

| Layer | Grain | Owns | Source |
|---|---|---|---|
| **Node** | a mesh-routable identity | nothing yet (single value `local`) | the `NodeId` type; the table is v2.0 mesh |
| **Backend instance** | operator config, per node | `paging_policy`, memory ceiling, concurrency budget/profile, batch behavior, sovereignty default, trust-class isolation, the node-local `endpoint_url`, **reachability** | operator (register) + probe (reachability) |
| **Pool** | per `(backend × model × serving-variant)` | **residency**, `effective_throughput`, denormalized model facts/acceleration/cost, the operator `enabled` flag | the phase-2 probe |
| **Capability class** | per model identity | the `small`/`mid`/`large`/`frontier` override | operator (`model_class_overrides`) |

The cardinality of backend → pool differs **by `paging_policy`, and that is the
point**: a `demand_paged` oMLX backend is one instance to many pools (one shared
ceiling, models swap in and out); a `pinned` v1 vLLM process is one instance to
one pool (per-process ceiling, model fixed for the process lifetime); a `fronted`
Lemonade backend sits between. Memory ceiling, concurrency budget, and
reachability are per-backend because admission (phase-6) must **sum** resident
footprints across all of a backend's pools — a sum that is impossible if the
ceiling is copied onto each pool.

`NodeId` ([`types.rs`](../../crates/proxenos-pools/src/types.rs)) is a validated
DNS-label newtype with a single v1.0 value, `local`. The type is used everywhere
a pool or backend is addressed so the v2.0 mesh generalization adds **rows** (more
nodes), not **columns** — and the daemon resolves and pins its own node identity
once at startup (CLI/env → a `node-name` state-file pin → sanitized hostname →
`local`), so the `register_backend` handler stamps it and clients never assert it.

## Three orthogonal axes, never one health enum

The single most load-bearing modeling decision: a pool's routability is three
independent facts, deliberately never collapsed.

- **`reachability`** (backend) — is the process up and answering? `Reachable` /
  `Unreachable`. Advisory; the phase-2 probe writes it.
- **`residency`** (pool) — what state is *this model* in right now? `Resident` /
  `Evictable` / `PagedOut` / `NotServed`. Advisory; the probe writes it.
- **`enabled`** (pool) — the operator toggle. A disabled pool is excluded from
  routing regardless of the other two.

A pool is **routable** iff it is `enabled` **and** on a `Reachable` backend —
`list_routable_pools` is exactly that JOIN. Residency is returned as-is for the
router to *weight* (a `PagedOut` pool is still routable, at a cold-load latency
cost); it is never a filter, because treating "expected resident but cold" as an
error is precisely the mis-routing Amendment 07 §3 calls out.

**Why `paging_policy` and `residency` are two fields, not one.**
`paging_policy` (backend) answers *can this backend serve a different model than
it serves now, and does it fault models in/out automatically?* — `Pinned`,
`DemandPaged`, `Fronted`. `residency` (pool) answers *what state is this specific
model in?* A `pinned` backend's pools are only ever `Resident` or `NotServed`; a
`demand_paged` backend's pools move through all four. Conflating them
re-introduces the mis-routing.

## Liveness is advisory

`residency`, `reachability`, `effective_throughput`, and `last_probed_at` are
**point-in-time hints, not ground truth.** A `residency` written by a 30 s probe
is stale between probes; treating it as authoritative causes cold-load latency
spikes on `demand_paged` backends. The contract (Amendment 07 §3, restated in
[invariants.md](invariants.md)) is that authoritative readiness is known only at
dispatch — routing must treat expected-resident-but-cold as a latency miss, never
an error. This is forward-compatible: the metrics-fed source in
[future/0014](../future/0014-pool-observability-and-orchestrated-multiplexing.md)
§1 satisfies the same contract with fresher data, a strictly additive change.

## The `PoolRegistry` trait

One trait, three method groups, matching its three consumers. The kernel holds
`Option<Arc<dyn PoolRegistry>>` (the additive `Option<...>` pattern the
`sandbox_registry` set); the daemon constructs one `SqlitePoolRegistry` over
`proxenos_store::Store`. The split makes the phase boundaries legible — each
downstream phase touches exactly one group:

- **READ** (phase-6 routing; also management observability) —
  `list_routable_pools(filter)`, `get_pool`, `get_backend`, `list_pools(include_disabled)`,
  `list_backends`.
- **WRITE** (the phase-2 probe drives these) — `upsert_pool_from_probe` (the
  **only** path that creates a pool), `record_backend_probe` (reachability +
  observed version/ceiling; v1.0/phase-2 milestone 2.2 extended the original
  `set_backend_reachability` here), `set_pool_residency`,
  `record_pool_throughput`, `remove_pool`. Every probe write stamps
  `last_probed_at = now()` — the registry owns the timestamp.
- **MANAGEMENT** (the `PoolManage`-gated RPCs back these; the impl records the
  acting `actor: SessionId`) — `register_backend`, `remove_backend`,
  `set_pool_enablement`, `get_class_override`, `set_class_override`.

Two as-built notes where the shipped trait is leaner than the PRD's pre-impl
sketch: **`backend_memory_state` is not on the trait** — the resident-footprint
sum is phase-6's to derive from the read surface when admission is specced, so
phase-1 does not pre-build it; and **there is no general `set_pool_override`** —
the only operator override that survived milestone 1.2's decision-6 is the
capability-class override (`get`/`set_class_override`), keyed by model identity in
`model_class_overrides`, not by pool.

## Storage: migration `0004`

[`0004_pool_registry.sql`](../../crates/proxenos-store/migrations/0004_pool_registry.sql)
lands three tables, full descriptor schema up front (the `0003_network_policy.sql`
precedent — schema ships ahead of the code that drives it, so the migration log
stays monotonic across phases 1/2/5). The split is **routing hot-query keys are
indexed columns; the rich descriptor rides in a prost blob** — the router
prefilters on columns (`node`, `model`, `enabled`, `residency`, `reachability`)
and reads cost/throughput/acceleration from the blob only after the prefilter
narrows the set.

- **`backend_instances`** — operator config; columns for `node_id`,
  `backend_kind`, `paging_policy`, `endpoint_url`, `memory_ceiling_bytes`,
  `concurrency_budget`, `reachability`, plus a `BackendInstanceProto` blob for the
  rest.
- **`pools`** — probe-derived; columns for `backend_instance_id`
  (`ON DELETE CASCADE` — removing a backend removes its pools), `node_id`,
  `model_variant_id`, `serving_variant`, `residency`, `enabled`, plus a blob for
  model facts / acceleration / cost. The identity is
  **`UNIQUE(backend_instance_id, model_variant_id, serving_variant)`** — encoding
  Amendment 07's rule that `(backend × model)` is *not* unique: a draft-mode pool
  and the plain pool for the same model are distinct rows, disambiguated by
  `serving_variant`. The registry normalizes the "plain" case to an `''` NOT NULL
  sentinel (decided in milestone 1.2) to avoid SQLite's NULL-uniqueness footgun.
- **`model_class_overrides`** — the thin capability-class layer, keyed by
  `model_variant_id` (so the label follows the model across pools/backends), with
  `set_by_session` provenance. Absence ⇒ unclassified ⇒ phase-6's conservative
  default; a missing classification never claims high capability.

## Capability gating

The management surface is gated by **`CapabilityGrant::PoolManage`**, a unit grant
at capabilities wire tag **23** (issued/attenuated through the existing
`IssueCapability` / `AttenuateCapability` RPCs — there is no policy-mutation RPC).
A `PoolManage` template is seeded for the `owner` role
(`introduced_in_version = "0.1.0"`); the single local owner holds it, no other
principal does in v1.

Unlike sandboxes/capabilities/credentials, **the read RPCs are gated too** — the
registry is global system infrastructure with no per-user scoping to fall back on,
so even `list_backends` requires `PoolManage`. Dispatch
([`dispatch.rs`](../../crates/proxenos-kernel/src/dispatch.rs)) routes reads
through `gate_pool_read` and writes through `gate_pool_manage`; both check
`PoolManage` today, but the split is the deliberate **`PoolObserve` seam** — when a
read-only observer grant is wanted, only `gate_pool_read` changes. Being a unit
grant, `PoolManage` needs no `proxenos-prover` change: its lattice row is reflexive
equality, guarded by the explicit `(PoolManage, PoolManage) => true` `Attenuable`
arm and its unit test (the differential prover models the `HostPattern` lattice,
not grant variants, so the trailing `_ => false` would silently absorb a missing
same-variant arm — the unit test is the net).

## The IPC surface and the CLI

Ten request/response pairs at IPC tags **70–79** (`ipc.proto` imports
`pools.proto` via an `extern_path`, the `capabilities.proto` precedent), every one
carrying a `string capability_id`:

| Tag | RPC | Gate |
|---|---|---|
| 70 | `register_backend` | manage |
| 71 | `remove_backend` | manage |
| 72 | `list_backends` | read |
| 73 | `get_backend` | read |
| 74 | `list_pools` | read |
| 75 | `get_pool` | read |
| 76 | `list_routable_pools` | read |
| 77 | `set_pool_enablement` | manage |
| 78 | `get_class_override` | read |
| 79 | `set_class_override` | manage |

`register_backend` carries a `BackendConfigProto` with the operator-input fields
and **no node** — the dispatch handler stamps the daemon's pinned node identity
into `BackendConfig.node`, so clients never assert node identity (cross-node
registration is a v2 question). A duplicate `(node, endpoint_url)` is rejected
`bad_request`; the URL is normalized (`http`/`https` + host required) at insert.
A LOCAL backend (local-engine kind OR `sovereignty_default = Local`) whose
`endpoint_url` host is not loopback is also rejected `bad_request` at the
handler (the ADR 0012 addendum — off-box models are served over the mesh, never
a plaintext LAN registration; dev hatch `PROXENOS_ALLOW_NONLOCAL_BACKENDS`;
full text in `invariants.md`).
`set_class_override` uses an explicit-bool clear/set encoding (`clear = true`
requires `class = UNSPECIFIED`; `clear = false` requires a valid class), so
`UNSPECIFIED` never has to mean two things.

The operator surface is
[`proxenos-test-client`](../../crates/proxenos-test-client)'s `backend` and `pool`
subcommands. One wrinkle worth knowing: owner caps are **session-bound**, and each
one-shot CLI invocation opens a fresh session, so a `pool_manage` cap id obtained
in one invocation is rejected by the binding check in the next. The gated
subcommands therefore **auto-discover** their session's `pool_manage` cap (via an
ungated `ListCapabilities`) rather than taking a cross-invocation `--cap` flag —
the daemon still gates every call on a real, binding-checked capability.

## Audit and observability

**Seven append-only audit kinds**
([`proxenos-audit/src/lib.rs`](../../crates/proxenos-audit/src/lib.rs)), split by
who drives them:

| Kind | Driven by | Trigger |
|---|---|---|
| `backend.registered` | operator (phase-1) | `register_backend` |
| `backend.removed` | operator (phase-1) | `remove_backend` (cascades `pool.removed`) |
| `backend.reachability_changed` | probe (phase-2) | an actual up↔down transition |
| `pool.discovered` | probe (phase-2) | first sight of a `(backend × model × variant)` |
| `pool.removed` | phase-1 + phase-2 | backend removed / model no longer served |
| `pool.override_set` | operator (phase-1) | `set_class_override` |
| `pool.enablement_changed` | operator (phase-1) | `set_pool_enablement` (carries the new `enabled` bool — one kind with a direction field, the `sandbox.signal_sent` precedent) |

Operator-driven kinds carry the acting session; probe-driven kinds are
system-attributed (no session — pools are ownerless infrastructure). The
`POOL_REMOVAL_REASONS` set (`backend_removed`, `probe_unserved`) and the
discriminant strings (`backend_kind_str`, `paging_policy_str`, `reachability_str`,
`residency_str`, `capability_class_str`) are append-only, pinned by round-trip
tripwire tests.

**Residency transitions are deliberately not audited.** A `demand_paged` backend
swaps models constantly; auditing every transition would flood the hash chain with
advisory churn. Residency (and throughput) is written to the pool row only.
Reachability transitions *are* audited — coarse, operationally significant. This is
the line between advisory state (row only) and consequential events (hash chain).

## `CrossNodeBackendView`: the mesh-safe projection

`endpoint_url` is **node-local and never crosses a node boundary** — it is a
loopback address (`http://127.0.0.1:<port>/v1`) that only means anything on the
owning node. The only cross-node projection is `CrossNodeBackendView`
([`types.rs`](../../crates/proxenos-pools/src/types.rs)), which **structurally has
no `endpoint_url` field** (nor `memory_ceiling`) — the compiler enforces the
omission; there is no field to leak, so a remote node can never dial the owning
node's loopback. v1.0 never builds these (single node); the type exists so the
v2.0 mesh has the safe projection from day one. Remote inference, when it lands,
routes through the owning daemon, not a leaked URL.

## Deferred

Everything that *consumes or fills* the registry is a later phase — phase-1 only
defines and gates the structure:

- **Probing, discovery, calibration, reachability/residency writes** — phase-2
  (the oMLX adapter drives the WRITE surface).
- **Routing, ranking, the facts→class default, admission *enforcement*** —
  phase-6. Phase-1 stores the memory ceiling; it does not gate dispatch on it.
  `backend_memory_state` (the resident-footprint sum) is phase-6's to derive.
- **Hosted-provider pools and `cost_vector` population** — phase-5 (phase-1 lands
  the field, defaulting to local≈free).
- **The `nodes` table and cross-node forwarding** — v2.0 mesh (the `NodeId` type
  ships now; the table and routing do not).
- **A `pool_metrics` time-series + metrics-fed liveness, and orchestrated
  multiplexing** (one endpoint, many model processes, daemon-paged) —
  [future/0014](../future/0014-pool-observability-and-orchestrated-multiplexing.md)
  §1–2. v1 vLLM is `pinned`; v1 liveness comes from the probe only.
- **Pattern-matching / cross-quant class overrides** — v1 keys on the exact
  backend-reported model id; matching across quant variants is a phase-6 concern.

## Where to look

- [`crates/proxenos-pools/src/types.rs`](../../crates/proxenos-pools/src/types.rs)
  — the domain types (`BackendInstance`, `Pool`, the enums, `CrossNodeBackendView`)
  and the `*_str` discriminants.
- [`crates/proxenos-pools/src/registry.rs`](../../crates/proxenos-pools/src/registry.rs)
  — the `PoolRegistry` trait and the input types (`BackendConfig`, `ProbedPool`,
  `PoolFilter`); [`registry_impl.rs`](../../crates/proxenos-pools/src/registry_impl.rs)
  / [`store.rs`](../../crates/proxenos-pools/src/store.rs) — `SqlitePoolRegistry`
  and the SQL; [`codec.rs`](../../crates/proxenos-pools/src/codec.rs) — the proto
  codec.
- [`crates/proxenos-store/migrations/0004_pool_registry.sql`](../../crates/proxenos-store/migrations/0004_pool_registry.sql)
  — the three-table schema.
- [`proto/pools.proto`](../../proto/pools.proto) / [`proto/ipc.proto`](../../proto/ipc.proto)
  — the descriptor protos and the tag-70–79 RPCs; the `PoolManage` grant is in
  [`proto/capabilities.proto`](../../proto/capabilities.proto) (tag 23).
- [`crates/proxenos-kernel/src/dispatch.rs`](../../crates/proxenos-kernel/src/dispatch.rs)
  — the `gate_pool_read` / `gate_pool_manage` seam and the ten handlers.
- [`crates/proxenos-audit/src/lib.rs`](../../crates/proxenos-audit/src/lib.rs) —
  the seven `backend.*` / `pool.*` kinds and `POOL_REMOVAL_REASONS`.
- [`docs/prds/v1.0/phase-1-pool-registry.md`](../prds/v1.0/phase-1-pool-registry.md)
  — the normative PRD; [Amendment 07](amendments/07-paging-policy-and-residency.md)
  — the concept-model reshape; [invariants.md](invariants.md) — the consolidated
  do-not-break rules; [capabilities.md](capabilities.md) — the grant lattice.
```
