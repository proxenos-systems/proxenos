# PRD: v1.0/phase-2 — oMLX backend adapter

> **Status:** **SHIPPED `0.2.0`** (milestones 2.1–2.5). As-built deep-dive: [`docs/architecture/omlx-adapter.md`](../../architecture/omlx-adapter.md); empirical mapping: [`phase-2-design-notes.md`](phase-2-design-notes.md). This PRD is the spec the implementation matches; deviations resolved during build are recorded in the commit bodies and the design-notes "Boundaries recorded at phase-2 close" section.
> **Priority:** v1.0 — the first backend adapter; the first *producer* of pool-registry data (phase-1 defined the contract, phase-6 will consume it). Phase-2 close bumps the workspace to **`0.2.0`** (the minor tracks the v1.0 phase number).
> **Target executor:** Claude Code (Opus 4.8, xhigh; bump to max for milestone 2.2, the write-surface extension to closed code).
> **Sequencing:** After v1.0/phase-1 (pool registry, closed at `0.1.0`, PR #22). Independent of phase-3 (network policy). Builds directly on the phase-1 write surface and the daemon's reconcile seam. The empirical foundation is [`phase-2-design-notes.md`](phase-2-design-notes.md) (the locked oMLX 0.4.2 mapping).
> **Estimated effort:** 1.5–2 weeks.

## Phase summary

This phase ships the first backend adapter: it discovers a registered oMLX backend by probing its OpenAI-compatible and admin endpoints, maps the result onto the phase-1 pool registry — backend reachability and version, one pool per generative model, each pool's residency and model facts — and keeps the registry current via a startup + periodic reconcile, exactly where the credential-broker reconcile already runs in the daemon.

It is deliberately narrow. It produces registry state; it does not route over it (phase-6) or expose an inference endpoint (phase-7). It covers oMLX only (Lemonade and vLLM adapters are later). It creates pools for generative models only (`llm`/`vlm`); embeddings, rerankers, and TTS are filtered out until `pool_kind` exists. And — the load-bearing behavioral commitment — **the probe never faults a model into memory to measure it**: throughput is read opportunistically from oMLX's own benchmark if exposed, otherwise left `None`; calibration that would evict the operator's working set is never triggered by the probe.

Per [Amendment 02](../../architecture/amendments/02-inference-backends.md)'s adapter pattern and [Amendment 07](../../architecture/amendments/07-paging-policy-and-residency.md)'s paging/residency model, the work lands in a new `proxenos-backends` crate (the `BackendAdapter` trait + `MlxAdapter`), a reconcile routine in the daemon, and a small extension to the phase-1 write surface so the probe can report what it observed (backend version, ceiling, and the `last_probed_at` stamp the registry owns).

## Goals

1. A `proxenos-backends` crate: a `BackendAdapter` trait and an `MlxAdapter` implementing it against oMLX 0.4.2.
2. A daemon reconcile routine that lists registered backends, probes each one it has an adapter for, and applies the result to the registry — wired at startup and on a configurable periodic interval.
3. Backend liveness from the probe: `reachability` (via `/health`), `backend_version` (via `/openapi.json`), and the observed `memory_ceiling` (via `/v1/models/status.final_ceiling`).
4. One pool per generative model from `/v1/models/status`, with residency derived from oMLX load state, model facts mapped per the design-notes, and the `llm`/`vlm` generative filter.
5. Throughput populated **only** opportunistically (reading oMLX's own bench results if a route exposes them) — never by probe-triggered measurement; `None` otherwise.
6. A minimal extension to the phase-1 write surface (the registry stamps `last_probed_at = now()` on probe-driven writes per the settled decision, and accepts the probe's observed `backend_version`/`ceiling`).
7. Keyless operation against a loopback oMLX (no credential; the broker is phase-5).
8. Failure isolation: an unreachable or misbehaving backend marks `Unreachable` and is logged; it never aborts the reconcile pass or the daemon.

## Non-goals

- **Routing / ranking / admission** — phase-6 (consumes `list_routable_pools` and the per-pool footprints this populates; the memory ceiling this records is admission's input, but enforcement is phase-6's).
- **The OpenAI/Anthropic inference endpoint** Claude Code connects to — phase-7.
- **Lemonade and vLLM adapters** — v1.x / later; the trait makes them additive.
- **Embedding / reranker / TTS pools** — filtered out; `pool_kind` is deferred until embedding routing is a committed item.
- **Operator-triggered on-demand benchmarking** — deferred to its first consumer (phase-6 routing). v1 reads prior bench results if exposed, else leaves throughput `None`.
- **Hosted-provider credentials / the broker wiring** — phase-5. v1 oMLX is keyless; no credential field is added to `BackendConfig` now.
- **Backend config mutation post-register** (sovereignty/isolation/etc.) — still "re-register" in v1; the only post-register writes are the probe's liveness reports.

## Background

### Why now, and why its own phase

Phase-1 defined the pool-registry contract and shipped its entire write surface, but nothing drives it — the registry is inert without a producer. Phase-2 is the first producer, and oMLX is the natural first backend (it's the local Apple-Silicon engine the project targets first). Keeping it a distinct phase mirrors how phase-1 kept the contract separate from its consumers: the adapter and reconcile loop are a coherent unit that can be built and tested against recorded oMLX responses without any routing or endpoint work existing yet.

### The empirical foundation

[`phase-2-design-notes.md`](phase-2-design-notes.md) is the locked mapping from oMLX 0.4.2's actual API onto the phase-1 types — the probe endpoint (`/v1/models/status`, not `/v1/models`), the backend- and per-model field mappings, the residency derivation, the two field gaps (quantization parsed from the id; params left `None`), and the three settled decisions (the probe target/version source; throughput never faults in; the registry stamps `last_probed_at`). This PRD assumes that mapping; read it first.

### The reconcile seam

The daemon already runs a one-shot reconcile at startup (the credential broker's `reconcile()` in `main.rs`, which walks active credentials and marks orphans). The pool reconcile is a sibling: it runs in the same startup sequence, after the registry is constructed, and additionally on a periodic interval (the `tasks.spawn` / JoinSet pattern the daemon already uses). The credential reconcile is the structural precedent to follow.

### What oMLX is

oMLX is a demand-paged, continuously-batching MLX inference server for Apple Silicon with an OpenAI/Anthropic-compatible API and a rich admin surface (per-model load state, pinning, TTL, LRU eviction, a memory enforcer, and a prefix-cache-aware benchmark). The design-notes capture the fields the probe uses; the key consequences for the adapter are that residency is observable (so pools get real `resident`/`evictable`/`paged_out` states), the backend is `demand_paged` with `rewards_batch` batching, and the model catalog includes cold-but-loadable models.

## Architecture

### The `proxenos-backends` crate

A new crate holding the adapter abstraction and the oMLX implementation. Depends on `proxenos-pools` (the registry types it produces and the write surface it drives), `proxenos-types`, and an async HTTP client. Depended on by `proxenos-daemon` (which owns the reconcile routine and wiring).

```rust
/// What a probe observed about a backend and the models it serves. The
/// reconcile routine applies this to the registry; the adapter itself is
/// registry-unaware beyond producing this value.
pub struct ProbeResult {
    pub reachable: bool,
    pub backend_version: Option<String>,
    pub observed_memory_ceiling_bytes: Option<u64>,
    /// One entry per generative model the backend currently serves
    /// (embeddings/rerankers/TTS already filtered out by the adapter).
    pub pools: Vec<DiscoveredPool>,
}

/// A generative model discovered on a backend, mapped onto the phase-1
/// `ProbedPool` shape. `effective_throughput` is `None` unless the adapter
/// read a prior bench result (it never measures).
pub struct DiscoveredPool {
    pub model_variant_id: String,
    pub serving_variant: Option<String>,   // None for oMLX (no exposed variants)
    pub model_facts: ModelFacts,
    pub acceleration: Acceleration,
    pub residency: Residency,
    pub effective_throughput: Option<ThroughputSample>,
}

#[async_trait]
pub trait BackendAdapter: Send + Sync {
    /// The backend kind this adapter handles (the reconcile routine dispatches
    /// on `BackendInstance.kind`).
    fn kind(&self) -> BackendKind;

    /// Probe a backend's endpoint and report what it observed. A network
    /// failure is reported as `reachable: false`, not an `Err` — only a bug
    /// (e.g. a malformed response the adapter can't parse at all) is an `Err`.
    async fn probe(&self, endpoint_url: &str /*, creds: phase-5 */) -> Result<ProbeResult, AdapterError>;
}
```

`MlxAdapter` implements `probe` by hitting three oMLX endpoints (per the design-notes):

- `GET /health` → `reachable`.
- `GET /openapi.json` → `.info.version` → `backend_version`.
- `GET /v1/models/status` → `final_ceiling` → `observed_memory_ceiling_bytes`; `.models[]` → one `DiscoveredPool` per `model_type ∈ {llm, vlm}`, with the residency derivation, `config_model_type` → family, `max_context_window` → context window, quantization parsed from the id, params `None`.
- Opportunistic throughput: if (and only if) a `/admin/api/bench/*` route exposes a *prior* result readably, map it to `effective_throughput`; otherwise `None`. **The adapter never triggers a bench.** Whether such a read route exists on 0.4.2 is confirmed during 2.2 (introspect `/openapi.json`); if it doesn't, throughput is simply `None` and there is no further work.

HTTP client: the workspace has no async HTTP client today. **Before adding one, confirm there isn't an existing client in the tree** (the phase-3 egress proxy may have introduced hyper machinery). If there genuinely isn't, add `reqwest` (rustls + json features) as a new workspace dependency — flag it explicitly in the milestone commit as the phase's one new external dep, with the rationale (async JSON GETs to the loopback oMLX endpoint). The probe talks only to loopback in v1.

### The reconcile routine (daemon)

```
reconcile_pools(registry, adapters):
    for backend in registry.list_backends():
        adapter = adapters.get(backend.kind)        # None for kinds with no v1 adapter
        if adapter is None:
            log "no adapter for {kind}, skipping"; continue
        match adapter.probe(backend.endpoint_url).await:
            Err(e)  -> log per-backend error; mark Unreachable; continue
            Ok(result):
                registry.record_backend_probe(backend.id, result.reachable,
                                               result.backend_version,
                                               result.observed_memory_ceiling_bytes)
                if not result.reachable: continue    # don't churn pools for a down backend
                seen = {}
                for dp in result.pools:
                    pid = registry.upsert_pool_from_probe(ProbedPool::from(dp, backend.id))
                    registry.set_pool_residency(pid, dp.residency)
                    if dp.effective_throughput: registry.record_pool_throughput(pid, ...)
                    seen.insert((dp.model_variant_id, dp.serving_variant))
                # vanished-model removal: pools the backend no longer serves
                for pool in registry.list_pools_for_backend(backend.id):
                    if (pool.model_variant_id, pool.serving_variant) not in seen:
                        registry.remove_pool(pool.id)    # reason: probe_unserved
```

Notes:

- **Failure isolation is the rule.** A backend that's unreachable, slow, or returns garbage marks `Unreachable` (or logs an adapter `Err`) and the loop moves on. One bad backend never aborts the pass or the daemon. The probe uses a short timeout (a down oMLX shouldn't stall the interval).
- **Don't churn a down backend's pools.** When `reachable: false`, record the reachability transition and stop — leave the existing pools as they were (their residency is stale, which the advisory contract already covers; deleting and re-discovering them on every flap would be worse).
- **Vanished-model removal** needs a per-backend pool listing. The registry's read surface has `list_pools(include_disabled)` (all pools) and `list_routable_pools(filter)`. A per-backend listing is needed here; see §"Write-surface extension" — add `list_pools_for_backend(id)` (a thin read, no audit) if one isn't already derivable cheaply. (Filtering `list_pools` client-side by `backend_instance` is acceptable at v1 scale if you'd rather not extend the trait — executor's call; note which.)
- **Audit** is emitted by the registry methods exactly as in phase-1 — `backend.reachability_changed` on transition only, `pool.discovered` on insert, `pool.removed` on vanish; residency and throughput writes stay silent. The reconcile routine adds no new audit kinds.
- Wired at startup after the registry is constructed (sibling to the credential reconcile) and on a periodic interval — default 30s per Amendment 02, configurable via a `PROXENOS_POOL_PROBE_INTERVAL` env / CLI flag per the daemon's config house pattern. The periodic task uses the existing `tasks.spawn`/JoinSet machinery; it holds an `Arc<dyn PoolRegistry>` and the adapter set.

### Write-surface extension (milestone 2.2 — touches closed `proxenos-pools`)

The probe needs to report backend liveness the existing surface can't express, and the `last_probed_at` decision requires the registry to stamp it. This is the first change to `proxenos-pools` since phase-1 closed — additive, no schema change (all affected fields are blob-only), and `0.2.0` will mark it.

- **`record_backend_probe(id, reachable, backend_version, observed_ceiling)`** replaces/extends `set_backend_reachability`: it stamps `reachability` (emitting `backend.reachability_changed` only on transition, unchanged), `backend_version`, the observed `memory_ceiling_bytes`, and `last_probed_at = now()`, all in the blob within the one transaction. (This method is write-surface-only — not exposed over IPC — so the rename has no wire impact.)
- **Pool probe-writes stamp `last_probed_at = now()`**: `upsert_pool_from_probe`, `set_pool_residency`, and `record_pool_throughput` each set `last_probed_at` in the blob as part of the decode→mutate→re-encode they already do.
- **`list_pools_for_backend(id)`** (if added per the reconcile note): a thin read returning a backend's pools for the vanished-model diff.
- Tests: `last_probed_at` advances on each probe write; `backend_version`/`ceiling` round-trip through `get_backend`; the reachability transition-audit semantics are unchanged (no audit on a no-op reachability write, audit on a flip).

The observed-ceiling write is authoritative — the probe's `final_ceiling` is what oMLX actually enforces, so it overrides whatever was set at register (operators may register with `memory_ceiling = None` and let the probe fill it).

### Credentials (deferred, no v1 surface)

oMLX runs keyless on loopback in v1 (the operator disables the token). The adapter makes unauthenticated GETs. No credential field is added to `BackendConfig` and no broker wiring is done — both are a phase-5 addition, where hosted providers force the credential question and the right shape is known. The `BackendAdapter::probe` signature reserves the conceptual slot in a comment; it gains a real parameter in phase-5.

## Implementation plan

### Milestone 2.1 — `proxenos-backends` crate + trait + types (2-3 days)

- Create the crate; add to the workspace. Define `BackendAdapter`, `ProbeResult`, `DiscoveredPool`, `AdapterError`. `MlxAdapter` skeleton (`kind()` → `Mlx`; `probe` stubbed).
- Resolve the HTTP-client question (confirm-or-add per §architecture); the new dep, if any, is flagged here.
- Acceptance gate.

### Milestone 2.2 — Write-surface extension (1-2 days; max reasoning — closed code)

- The `proxenos-pools` changes above: `record_backend_probe`, `last_probed_at` stamping on the three pool probe-writes, `list_pools_for_backend` if needed.
- Confirm whether a bench-result *read* route exists, against the operator's live 0.4.2 instance — enumerate the bench routes and inspect, **without triggering a run**:
  ```
  curl -s $BASE/openapi.json | jq '.paths | keys[] | select(startswith("/admin/api/bench"))'
  ```
  For any GET-shaped result route, capture a sample response shape. Record the finding: it decides whether 2.3 maps `effective_throughput` or leaves it `None`. (A trigger-only bench surface ⇒ `None` in v1, no further work.)
- Tests per §write-surface-extension.
- Acceptance gate.

### Milestone 2.3 — `MlxAdapter::probe` (3-4 days)

- Implement the three-endpoint probe → `ProbeResult`, with the response models (serde structs for `/health`, `/openapi.json` info, `/v1/models/status`), the residency derivation, the generative filter, quantization name-parsing, and the model-facts mapping per the design-notes.
- Opportunistic throughput read iff 2.2 found a route; else `None`.
- Unit tests against **recorded oMLX 0.4.2 JSON fixtures** (captured per the procedure below — committed): assert the field mappings, every residency branch (pinned/loaded/loading/cold), the filter (an embeddings/TTS entry produces no pool), quantization parsing (`-4bit`/`-8bit`/`-fp16`/`OptiQ` and an unrecognized → `None`), and params `None`.
- Acceptance gate.

**Fixture capture — run once against the operator's live oMLX, commit the outputs:**

```
BASE=http://localhost:8000          # adjust if --port differs
V=$(curl -s $BASE/openapi.json | jq -r '.info.version')   # pins the fixture set, e.g. 0.4.2
DIR=crates/proxenos-backends/tests/fixtures/omlx-$V
mkdir -p $DIR

# 1. Liveness + version
curl -s $BASE/health                     > $DIR/health.json
curl -s $BASE/openapi.json | jq '.info'  > $DIR/openapi-info.json

# 2. COLD state (nothing loaded — the default right after start): covers the
#    PagedOut branch for every model.
curl -s $BASE/v1/models/status           > $DIR/models-status.cold.json

# 3. WARM state — REQUIRED to exercise Resident + Evictable, which never appear
#    cold. Via the admin UI: load + pin one model (-> Resident), and load one
#    leaving it unpinned (-> Evictable), then re-capture:
curl -s $BASE/v1/models/status           > $DIR/models-status.warm.json
```

The warm capture is not optional: cold fixtures give `PagedOut`/`is_loading` for free, but the `loaded && pinned → Resident` and `loaded && !pinned → Evictable` arms are only covered if a model is actually loaded first — without it, two of the four residency branches ship untested. The version is in the directory name; a later patch bump needs new fixtures only if a *structural* field moved (re-run, diff against the committed set).

### Milestone 2.4 — Reconcile routine + daemon wiring (2-3 days)

- `reconcile_pools` per §reconcile, in `proxenos-backends` or the daemon (executor's call — it needs the registry handle and the adapter set).
- Wire at startup (sibling to the credential reconcile, after registry construction) and as a periodic task (`PROXENOS_POOL_PROBE_INTERVAL`, default 30s) via the JoinSet pattern.
- Failure isolation, the down-backend no-churn rule, vanished-model removal, the short probe timeout.
- Acceptance gate.

### Milestone 2.5 — Integration test + docs + phase close (2-3 days)

- **Integration test against a mock oMLX HTTP server** (a small `axum`/`hyper` stub, or `wiremock`, serving the recorded fixtures): run a full reconcile against a registered `Mlx` backend and assert the registry state — backend `Reachable` + version + ceiling, pools created with correct residency and facts, the generative filter, vanished-model removal across two passes (drop a model from the second fixture → pool removed), throughput `None` (or the read value), and `last_probed_at` advancing. No live oMLX in CI; an ignored/manual test may target a real instance.
- Docs: a `docs/architecture/omlx-adapter.md` subsystem note (or a `backends.md` covering the trait + the oMLX impl, the network-policy.md precedent); finalize `phase-2-design-notes.md` status; update `docs/prds/v1.0/README.md` (phase-2 SHIPPED `0.2.0`); CLAUDE.md status snapshot (the `proxenos-backends` crate; the reconcile; version `0.2.0`); any new invariants (the never-fault-in-to-measure rule; generative-only pools).
- **The `0.2.0` bump** — workspace version, the `docs_cite`/`CARGO_PKG_VERSION` lockstep, the Progression ledger gains `0.2.0`.
- Acceptance gate.

## Normative invariants (what reviewers must protect)

These land in `docs/architecture/invariants.md`:

- **The probe never faults a model into memory to measure it.** `effective_throughput` is read-only (opportunistic, from oMLX's own bench) or `None`; any measurement that loads a cold model is operator-triggered, never probe-driven. This is the runtime expression of the liveness-advisory contract on a demand-paged backend.
- **The adapter is the only component that talks to a backend's endpoint; the registry never makes network calls.** Clean separation: adapters probe, the reconcile routine applies, the registry persists.
- **Pools are created only for generative models** (`llm`/`vlm`) in v1. Embeddings/rerankers/TTS are filtered at the adapter; routing can never receive a chat request destined for a non-generative pool because no such pool exists.
- **A down backend's pools are not churned.** On `Unreachable`, the reconcile records the transition and leaves pools intact (stale residency is the advisory contract's job); it does not delete-and-rediscover on flaps.
- **`last_probed_at` is registry-stamped on every probe write** (carried from the phase-2 decision; reinforces that the field is no longer inert).
- (Unchanged, reaffirmed) reachability transition-only audit; residency/throughput writes unaudited; `endpoint_url` node-local (the probe runs on the owning node).

## Testing strategy

- **`MlxAdapter` unit tests against recorded 0.4.2 fixtures** — the field mappings, every residency branch, the generative filter, quantization parsing, params `None`. Fixtures are real captured payloads, committed.
- **Reconcile integration test against a mock HTTP server** — full apply-to-registry, vanished-model removal across two passes, down-backend no-churn, throughput `None`/read, `last_probed_at` advance.
- **Write-surface extension tests** — `last_probed_at` advances; version/ceiling round-trip; reachability transition-audit unchanged.
- **No live oMLX in CI** (fixtures + mock). An ignored manual test may target the operator's real oMLX for end-to-end confidence.

## Acceptance criteria

1. `proxenos-backends` crate with `BackendAdapter` + `MlxAdapter`; the HTTP-client dep (if added) flagged.
2. `MlxAdapter::probe` maps `/health` + `/openapi.json` + `/v1/models/status` onto `ProbeResult` per the design-notes, with the residency derivation, generative filter, and quantization parsing, unit-tested against recorded fixtures.
3. The reconcile routine is wired at startup and on the configurable interval, with failure isolation, down-backend no-churn, and vanished-model removal; it emits no new audit kinds.
4. The write-surface extension is in: `record_backend_probe` (version/ceiling/`last_probed_at`, transition-only reachability audit), `last_probed_at` stamping on pool probe-writes, tests green; no schema change.
5. Throughput is `None` or opportunistically read — never probe-measured; the never-fault-in invariant is documented and the code has no path that loads a model to benchmark it.
6. Embedding/reranker/TTS models produce no pools.
7. Keyless: the probe authenticates with nothing; no credential field added to `BackendConfig`.
8. The integration test passes against a mock oMLX; an `omlx-adapter` doc and the design-notes are landed; CLAUDE.md/invariants/README updated.
9. Standard gate green; workspace version `0.2.0` at close (the first `0.N.0` for a phase whose number it matches under the convention).

## Risks and open questions

- **Bench-result read route** — whether 0.4.2 exposes prior PP/TG results readably is confirmed in 2.2; if not, throughput is `None` (no fallback needed, no consumer until phase-6).
- **New HTTP dependency** — `reqwest` if the tree has no client; flagged for sign-off, loopback-only use.
- **oMLX version drift** — fixtures pin the version they were captured at (0.4.2, the operator's current), in the fixture directory name. The response models must **allow unknown fields** (serde, *not* deny-unknown), so an additive patch bump or a new `model_type` value doesn't break the probe; only a moved *structural* field requires re-capture + a model update, with the design-notes as the anchor.
- **Probe interval vs. load** — the probe is cheap GETs against the admin surface (oMLX's admin snapshot is explicitly lock-free under load), so a 30s interval won't contend; no fault-in means no eviction pressure.
- **Multiple oMLX backends** — the reconcile loops all registered backends of a known kind; N oMLX instances work without special handling.

## What this phase does NOT cover

- Routing, ranking, admission enforcement — phase-6.
- The inference endpoint Claude Code connects to — phase-7.
- Lemonade / vLLM adapters — later (the trait makes them additive).
- On-demand bench triggering — deferred to phase-6 (its first throughput consumer).
- Embedding/reranker/TTS pools and `pool_kind` — until embedding routing is committed.
- Hosted credentials / broker wiring — phase-5.

## Open questions deferred to implementation

- **Reconcile routine home** (`proxenos-backends` vs the daemon) — executor's call based on the registry-handle wiring; lean daemon, since it owns the registry `Arc` and the task machinery.
- **`list_pools_for_backend` on the trait vs client-side filter of `list_pools`** — lean the trait method (clean, the reconcile's natural query), but a v1-scale client-side filter is acceptable; note which.
- **On-demand calibration shape** (the operator-triggered bench that populates throughput) — designed when phase-6 needs throughput; likely a test-client command → IPC → adapter triggers `/admin/api/bench/*` → `record_pool_throughput`.
