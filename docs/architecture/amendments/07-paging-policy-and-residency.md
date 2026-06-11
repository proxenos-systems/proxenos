# Architecture Amendment 07 — Paging policy and model residency

> **Status:** Accepted
> **Date:** 2026-06-06
> **Amends:** [architecture/principles.md](../principles.md) Principle 11; extends the pool-descriptor model of [amendments/01-worker-tiering-and-provider-boundary.md](./01-worker-tiering-and-provider-boundary.md) and [amendments/02-inference-backends.md](./02-inference-backends.md).
> **Related:** [decisions/0003-inference-backends.md](../../decisions/0003-inference-backends.md), [prds/v1.0/phase-1-pool-registry.md](../../prds/v1.0/phase-1-pool-registry.md), [future/0014-pool-observability-and-orchestrated-multiplexing.md](../../future/0014-pool-observability-and-orchestrated-multiplexing.md).

Amendments 01 and 02 modeled inference capacity as `(host × model × backend)` pool descriptors with attributes for cost, sovereignty, concurrency, throughput, and acceleration. That model is correct but under-specifies one axis that turns out to be load-bearing for routing: **different backends manage the set of models they can serve in fundamentally different ways**, and a single flat "pool" concept cannot express the difference without conflating a backend's behavior with a model's current state.

This amendment makes that axis explicit. It introduces the operating-system framing the rest of the system already uses (capabilities, sandboxes, audit) and applies it to model serving: a model on a backend is *paged*, the backend has a *paging policy*, and a pool advertises a model's current *residency*.

Nothing in the security-critical core changes. This refines Principle 11's worker-pool model.

## Context the amendment is responding to

The three supported v1 backends (Amendment 02) manage models incompatibly:

- **oMLX (Apple Silicon)** pins and unpins models on demand: it keeps a working set resident, swaps models in and out automatically under memory pressure, and supports batching. One endpoint fronts many models, only some of which are resident at any instant. This is a demand-paged model store.
- **Lemonade (AMD)** fronts ROCm / Vulkan / FastFlowLM behind one endpoint with model-load semantics between the other two and weaker batching than oMLX. Multiple models reachable through one endpoint, loaded on a coarser cadence.
- **vLLM (Nvidia)** is static: one process serves exactly one model for its lifetime. Serving a different model means starting another process. There is no fault-in; a model is either the one this process holds, or it is not served here at all. Moving models around requires an external orchestrator the daemon does not provide in v1.

A routing engine that cannot tell these apart will mis-route. It will ask a vLLM process to serve a model it does not hold (impossible), treat an oMLX model that was swapped out 5 seconds ago as instantly available (a cold-load latency spike), or fail to understand that three oMLX "pools" share one memory ceiling and one concurrency budget.

The amendments' flat pool model has no field for this. This amendment adds it, and in doing so splits the flat pool into a small layered model.

## Decisions

### 1. A backend instance is a first-class concept, distinct from a pool

Amendments 01/02 treated `backend` as one coordinate of the pool triple. That is insufficient because several pool-level facts are actually **shared across all models a backend serves** and cannot be expressed per-pool without making them impossible to sum:

- The **memory ceiling** (Principle 11's hard per-box limit) belongs to the backend instance. Three oMLX models sharing one 96 GB endpoint draw from one ceiling; the admission check must sum resident footprints across the backend, not per-pool.
- The **concurrency budget** belongs to the backend instance for the same reason. oMLX near-serializes; vLLM has a bounded continuous-batching queue. Dispatch decisions must respect the backend-wide limit.
- **Reachability** (is the backend process up and answering) is a property of the backend, not of any one model it serves.
- The **endpoint URL** is owning-node-local (Amendment 02: backends bind `127.0.0.1`) and belongs to the backend instance. It must never appear in the cross-mesh projection of a descriptor — a remote node routes to a pool through the *owning daemon*, never by dialing a URL that resolves to the remote node's loopback.

So the model is layered: a **node** owns **backend instances**; a backend instance owns **pools**. The cardinality differs by backend and that is the point — oMLX is one backend instance to many pools (shared ceiling); v1 vLLM is one backend instance per process, hence one pool each (per-process ceiling).

### 2. `paging_policy` — how a backend manages its model set

Each backend instance carries a `paging_policy`:

- **`pinned`** — one model per process, no fault-in, no eviction. vLLM. The backend serves exactly the models it has processes for; a model is `resident` or `not_served`, never anything between. (The OS analogy: the model's pages are `mlock`'d for the process lifetime.)
- **`demand_paged`** — the backend faults models in and out automatically under memory pressure, keeping a working set resident. oMLX. A model may be `resident`, `evictable`, or `paged_out` (loadable on demand). (The OS analogy: a normal pager with a working set and an inactive list.)
- **`fronted`** — multiple engines behind one endpoint with load semantics between the two above. Lemonade.
- **`hosted`** *(added v1.0/phase-5)* — a hosted API provider keeps its whole catalog resident; nothing is faulted in or evicted by anyone in this system. Anthropic, OpenRouter, and the OpenAI-compatible long tail. Pools on a `hosted` backend are always `resident`, the backend never emits residency churn, and the probe never measures hosted throughput (`effective_throughput` stays unset). (The OS analogy: someone else's machine — there is no pager to reason about.)

This is the field that lets routing reason about whether a backend can serve model B while already serving model A: a `demand_paged` backend can (swap); a `pinned` backend cannot without another process. The eventual external orchestrator that would give vLLM oMLX-like behavior (deferred — see [future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md)) is precisely the thing that would let a vLLM-fronting backend present as `demand_paged` rather than `pinned`; the vocabulary already has the slot.

### 3. `residency` — a model's current serving state on its pool

Each pool carries a `residency`, distinct from the backend's reachability:

- **`resident`** — loaded and ready to serve now.
- **`evictable`** — loaded but the backend may page it out under pressure (`demand_paged` backends only).
- **`paged_out`** — known to the backend, not currently in memory, faultable back in on demand (`demand_paged` / `fronted` only). Routing to a `paged_out` pool incurs a load latency.
- **`not_served`** — no process/slot exists for this model on this backend (`pinned` backends that aren't running this model; the only non-`resident` state a `pinned` backend ever shows).

**Residency is an advisory, point-in-time hint, not authoritative ground truth.** It is written by a probe at a coarse cadence (Amendment 02's 30 s default) and will be stale between probes. The routing contract must treat an expected-`resident`-but-actually-cold pool as a latency miss to absorb, never as an error. Authoritative readiness is known only at dispatch. This advisory contract is deliberate and forward-compatible: a metrics-fed liveness source (deferred — [future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md)) satisfies the same contract with fresher data, so turning it on later is additive, not a contract change.

`reachability` (backend up/down), `residency` (model state), and an operator `enabled`/`disabled` flag are **three orthogonal axes**, never collapsed into one health enum. Collapsing them mis-classifies a swapped-out-but-loadable model as "unhealthy" and wrongly drops a usable (if slower) target.

### 4. Model facts are data; capability class is a thin label on top

The pool descriptor records **model facts** — intrinsic attributes the probe can extract or that are known from the model identity: parameter count, active-parameter count (MoE), context window, modality, quantization, MTP-capable, model family. These are facts, not judgments.

**Capability class** (small / mid / large / frontier) is a *labeling* layer on top of the facts, held in a small operator-editable `model_class_overrides` mapping that takes precedence over a facts→class default function. Reclassifying a model is editing the override table — it never rewrites pool rows and never requires a migration. An *unclassified* model must route conservatively: the facts→class default must never claim high capability from absent information, and class-floored routing excludes unclassified pools unless explicitly targeted. (Routing policy is phase-6's; this amendment only fixes that phase-1 must not bake a bad default into the schema.)

This separation is why MTP lives in three places without contradiction: the *fact* (model has MTP heads) is a model fact; the *realization* (this backend supports them) is a backend/pool property; the *measurement* (actual tok/s with them active) is the pool's `effective_throughput`. Three layers, three homes.

### 5. Model identity is the backend-reported string in v1; cross-backend equivalence is deferred

A model is really a *model-variant*: the identity folds in quantization and any serving-config that changes what the bytes are (`gpt-oss-120b-mxfp4` ≠ full precision). In v1 (single backend per host, <10 hosts), model identity is the string the backend reports via `GET /v1/models`. Recognizing that "the same model" served by oMLX on one node and vLLM on another are equivalent — needed for mesh routing — is a canonical-identity problem deferred to the mesh work; it does not bite at v1's single-backend-per-host scale.

## Consequences

**The pool descriptor splits into node → backend-instance → pool**, with shared resource limits (memory ceiling, concurrency budget) and reachability owned by the backend instance, and per-model residency, measured throughput, and enable/disable owned by the pool. Model facts denormalize into the pool descriptor; capability class is a separate override table. The full schema lands in [phase-1](../../prds/v1.0/phase-1-pool-registry.md); the probe ([phase-2](../../prds/v1.0/README.md)) populates the discoverable subset.

**Cross-mesh descriptor projection omits `endpoint_url`.** The owning-node-local URL is structurally excluded from what a remote node sees; remote inference routes through the owning daemon (Amendment 02's cross-machine reachability rule). With `host` modeled as a stable node identity from day one (v1 has the single value `local`), the mesh generalization adds rows, not columns.

**Routing (phase-6) gains the inputs it needs**: `paging_policy` to know whether a backend can take a different model, `residency` to prefer resident over cold over not-served, the backend-wide ceiling/budget to admit and dispatch without over-committing shared resources, and the facts/class split to floor on capability without a brittle name heuristic.

## Open questions deferred to implementation

- **Canonical cross-backend model identity** for mesh "same model on two hosts." Deferred to the mesh work; v1 uses the backend-reported string.
- **Metrics-fed residency/throughput** (e.g. scraping vLLM's Prometheus endpoint to make residency near-real-time). Seam defined now (residency is advisory); collector deferred — [future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md) §1.
- **External orchestrator giving `pinned` backends `demand_paged` behavior** (one endpoint, many vLLM processes, daemon pages models in/out). Deferred — [future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md) §2.
- **Per-model-class calibration prompts** for comparable effective-throughput (carried over from Amendment 02's open questions).
