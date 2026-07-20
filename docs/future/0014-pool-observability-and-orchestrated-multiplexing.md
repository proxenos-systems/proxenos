# future/0014 — Pool observability and orchestrated multiplexing

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking v1.0; the design seam for phase-1's
> advisory-liveness fields. Metrics-fed liveness (§1) + orchestrated
> multiplexing of pinned backends (§2) are v1.x+.
> **Note:** Design seam recorded; no code in v1.0. Not blocking v1.0 — phase-1
> ships the registry with advisory liveness; phase-2's probe is the only
> liveness writer. Both sections below describe v1.x+ evolution paths whose
> seams phase-1 deliberately leaves open.
> **First flagged:** 2026-06-06, during v1.0/phase-1 (pool registry) design.
> **Owner:** founder
> **Related:** [architecture/amendments/07-paging-policy-and-residency.md](../architecture/amendments/07-paging-policy-and-residency.md), [prds/v1.0/phase-1-pool-registry.md](../prds/v1.0/phase-1-pool-registry.md).

Two related future capabilities share one root: a future orchestrator that pages models in and out using fresher-than-probe signal. Section 1 is the signal (metrics-fed liveness); section 2 is the orchestrator (multiplexing several model processes behind one endpoint). They are recorded together because the orchestrator needs the metrics to decide what to page.

Phase-1 is designed so both are *additive* — neither requires a schema migration or a change to the routing contract — because phase-1 fixes the liveness fields as **advisory** up front (Amendment 07 §3). This note records the seams so the deferral is explicit rather than implicit.

---

## §1 — Metrics-fed liveness

### The gap

In v1.0, a pool's fast-changing liveness fields — `residency`, `reachability`, last-measured `effective_throughput`, `last_probed_at` — are written by the startup/interval probe at a coarse cadence (Amendment 02's 30 s default). That is fine for "is this backend up" but far too coarse for "is this model resident *right now*" or "what is this pool's throughput *under current load*." Route a latency-sensitive leaf to a pool the probe marked `resident` 25 seconds ago and the model may have been paged out since, costing a cold-load spike.

### Why it is not a v1.0 problem

The routing contract already treats these fields as **advisory, point-in-time hints** (Amendment 07 §3): expected-resident-but-actually-cold is a latency miss to absorb, not an error. v1.0's coarse probe satisfies that contract. Nothing is *wrong*; the data is just coarse.

### The evolution path

Backends expose liveness signal at very different fidelities:

- **vLLM** publishes a rich Prometheus endpoint: `vllm:num_requests_running`, `vllm:num_requests_waiting`, KV-cache utilization, time-to-first-token histograms, per-model load state. Near-real-time and detailed.
- **oMLX** exposes less, but its model-swap events are observable.
- **Hosted providers** expose almost nothing beyond HTTP status.

The clean design holds three tiers, of which v1.0 ships only the first two:

1. **Descriptor** — slowly-changing facts and config (model facts, `paging_policy`, ceilings, endpoint, sovereignty). Probe rewrites occasionally. *Shipped in phase-1.*
2. **Liveness state** — the fast-changing advisory fields, written by the coarse probe in v1.0. *Shipped in phase-1, contractually advisory.*
3. **Observations** — a `pool_metrics` time-series table the descriptor does **not** embed. A backend-specific collector writes samples; the routing engine *may* read recent samples to refine a residency / throughput estimate; if no collector exists for a backend, routing falls back to the tier-2 advisory fields. *Deferred — nothing in v1.0 writes this.*

### Reserved shape (not yet created)

A future migration would add roughly:

```sql
CREATE TABLE pool_metrics (
    id              TEXT PRIMARY KEY NOT NULL,   -- UUID
    pool_id         TEXT NOT NULL REFERENCES pools(id) ON DELETE CASCADE,
    sampled_at      TEXT NOT NULL,               -- RFC 3339 'Z'
    metric_kind     TEXT NOT NULL,               -- 'queue_depth' | 'kv_cache_util' | 'ttft_ms' | 'tok_per_s' | ...
    value           REAL NOT NULL,
    source          TEXT NOT NULL                -- 'vllm_prometheus' | 'omlx' | 'probe' | ...
);
CREATE INDEX idx_pool_metrics_pool_time ON pool_metrics(pool_id, sampled_at DESC);
```

The first collector would be a **vLLM Prometheus scraper** that writes fresher tier-2 values (and tier-3 history) on a short interval. Because routing reads tier-2 fields regardless of whether they came from a 30 s probe or a 1 s scrape, the collector is purely additive: "add a collector that writes fresher values + an optional history," never "rewrite what routing depends on."

### What "addressed" looks like

- A `pool_metrics` table and at least one collector (vLLM scraper) writing it.
- The probe's tier-2 writes optionally superseded by collector writes where a collector exists.
- Routing reads recent tier-3 samples to refine residency/throughput estimates, falling back to tier-2 advisory fields where no collector exists.
- No change to the routing contract or the phase-1 descriptor schema.

---

## §2 — Orchestrated multiplexing (pinned backends behaving as demand-paged)

### The gap

A `pinned` backend (vLLM) serves exactly one model per process for that process's lifetime (Amendment 07 §2). Serving a different model means starting another process; moving models around requires an orchestrator the daemon does not provide in v1. So a host with one vLLM process can serve exactly one model until an operator manually starts another process — there is no fault-in.

### Why it is not a v1.0 problem

v1 treats vLLM models as pinned (the operator runs one process per model they want served). This is honest about `backend_management: external` (Amendment 02): the daemon does not load models into external backends, so it cannot page them. The registry models each vLLM process as one backend instance with one pool. That works; it is just not elastic.

### The evolution path

A future **model orchestrator** would front several vLLM processes behind one logical endpoint and page model processes in and out on demand — giving a vLLM-fronting backend `demand_paged` behavior instead of `pinned`. The entity that would conduct this pinned-backend multiplexing is the `strategos` brain (see [`future/0017`](./0017-wasm-component-host.md)). The orchestrator would:

- Hold a pool of GPU memory and a set of loadable model-variants.
- Start/stop vLLM processes to fault models in and evict them under pressure.
- Decide *what* to page using the §1 metrics (queue depth, recency of use, KV-cache pressure) — which is why the two sections share a root.
- Present to the daemon as a single backend instance whose `paging_policy` is `demand_paged` rather than `pinned`, with pools transitioning through `resident` / `paged_out` / `evictable` exactly as oMLX pools do.

The vocabulary from Amendment 07 already accommodates this with no new concepts: the orchestrator flips one backend instance's `paging_policy` from `pinned` to `demand_paged`, and its pools gain the non-`not_served` residency states. The "one URL, many processes, partitioned memory" topology — explicitly out of v1 scope — is what this orchestrator realizes.

### What "addressed" looks like

- A daemon-managed (or daemon-adjacent) orchestrator that starts/stops model processes behind one endpoint.
- That backend instance reports `paging_policy: demand_paged` and `backend_management: managed` (the v2+ managed mode Amendment 02 reserves).
- Pools under it transition residency states under load, driven by §1 metrics.
- The routing engine needs no change — it already reasons over `paging_policy` and `residency`.

### Relationship to the v2 mesh and managed-backend work

`backend_management: managed` is the field Amendment 02 reserved for "the daemon owns the backend lifecycle." This orchestrator is one realization of that mode. It is independent of the mesh (it is a single-node concern) but likely lands in the same era, since both are about the daemon taking more responsibility for inference capacity than v1's "point me at a running backend" posture.
