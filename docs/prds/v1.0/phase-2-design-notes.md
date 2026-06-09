# Phase-2 design notes — oMLX mapping (locked)

> **Status:** Locked; as-built and reconciled at **`0.2.0`** (v1.0/phase-2 close, milestone 2.5). The empirical foundation for [`phase-2-omlx-adapter.md`](phase-2-omlx-adapter.md); the shipped mapping is in `proxenos-backends/src/mlx.rs` and the subsystem deep-dive is [`docs/architecture/omlx-adapter.md`](../../architecture/omlx-adapter.md). The initial field mapping was drawn at oMLX **0.4.0**; the adapter targets the operator's current **0.4.2**, re-verified by milestone 2.3's fixture capture against the running server. The mapping keys on structural fields (`final_ceiling`, `.models[].loaded/is_loading/pinned`, `model_type`, `config_model_type`, `max_context_window`, `.info.version`) that a patch release does not rename; the realistic delta from a patch bump is additive fields or new `model_type` values, both absorbed by the adapter's allow-unknown-fields rule. If a future version moves a *structural* field, update this doc and the response models together.
> **Date:** 2026-06-07
> **Source:** direct inspection of a running oMLX (`jundot/omlx`, Apache-2.0) — `/health`, `/openapi.json`, `/v1/models`, `/v1/models/status`, `/admin/api/*`.

## The probe endpoint is `/v1/models/status`

`/v1/models` carries only `id` + `max_model_len` — it is the *catalog* (every discoverable model, including cold ones), not residency. The rich per-model state lives at **`/v1/models/status`**, which is the adapter's primary probe target.

## Backend-level mapping (`/v1/models/status` + `/health` + `/openapi.json`) → `BackendInstance`

| oMLX source | → phase-1 field | Notes |
|---|---|---|
| `/health.status == "healthy"` | `reachability = Reachable` | the cheap liveness ping |
| `/v1/models/status.final_ceiling` (e.g. `115448725504`) | `memory_ceiling_bytes` | ~107 GB; the admission ceiling |
| `/v1/models/status.current_model_memory` | (phase-6 admission input) | resident footprint sum; `0` when nothing loaded |
| `/openapi.json .info.version` (`0.4.2`) | `backend_version` | **not** in `server-info` (that's host/port/aliases); `update-check` reports the *latest available* version, not the running one |
| (fixed) | `kind = Mlx`, `paging_policy = DemandPaged` | confirmed demand-paged by the `loaded`/`estimated_size` model |
| `--max-concurrent-requests` (default 8) | `concurrency_budget`, `concurrency_profile = SerializesWithQueue { depth }` | oMLX continuous-batches via mlx-lm BatchGenerator |
| (fixed) | `batch_behavior = RewardsBatch` | continuous batching improves throughput |

`sovereignty_default = Local`, `trust_class_isolation = Shared`, `backend_management = External` are operator-set at register (defaults for a local oMLX).

## Per-model mapping (`/v1/models/status.models[]`) → `Pool` (one upsert per generative model)

| oMLX field | → phase-1 field |
|---|---|
| `id` | `model_variant_id` |
| `loaded` / `is_loading` / `pinned` | **`residency`** (derivation below) |
| `estimated_size` / `actual_size` | per-pool footprint (phase-6 admission; `actual_size` null until loaded) |
| `max_context_window` (= `/v1/models.max_model_len`) | `model_facts.context_window` |
| `config_model_type` (`qwen3_next`, `qwen3_tts`, …) | `model_facts.family` |
| `model_type` (`llm` / `vlm` / `audio_tts` / `embeddings` / `reranker`) | `model_facts.modality` **+ the generative filter** |
| `engine_type` (`batched` / `audio_tts`) | `concurrency_profile` hint |
| `last_access` | LRU signal (advisory; **not** a probe timestamp) |
| (none) | `effective_throughput = None` (see decision 2) |
| (none) | `serving_variant = None` (oMLX exposes no per-model draft/speculative variant) |
| (none) | `acceleration = { mtp_active: false, draft_model: None }` (not exposed per-model; conservative default) |
| (fixed) | `cost_vector = { 0.0, 0.0, None }` (local ≈ free) |

**Residency derivation:** `loaded && pinned → Resident` · `loaded && !pinned → Evictable` · `!loaded && !is_loading → PagedOut` (faultable) · `is_loading → PagedOut` (a brief load window routing treats as a load-cost target — no transitional enum state needed). `NotServed` never persists for oMLX: a model leaving the list entirely triggers `remove_pool`, not a residency change.

**The generative filter:** create a pool only for `model_type ∈ {llm, vlm}`. `embeddings`, `reranker`, and `audio_tts` are skipped in v1 (a different request surface; `pool_kind` is deferred until embedding routing is a committed item — see the PRD).

## Two field gaps (parse-or-None)

- **Quantization** is not a clean field — it's embedded in the `id` / `model_path` (`-4bit` / `-8bit` / `-fp16` / `OptiQ`). The adapter parses it from the name; unrecognized → `None`.
- **Params** (total / active) are not exposed. The `35B-A3B`-style naming hints at it but there's no field, so `total_params` / `active_params` stay `None` (optional name-parse is allowed but must not guess — unparseable → `None`, which the conservative class-default already handles).

## The three settled decisions

1. **Catalog vs residency / version:** `/v1/models/status` is the probe target (load state, sizes, types, context); `/v1/models` is catalog-only; version is `/openapi.json .info.version`. The list includes paged-out-but-loadable models (all 13 on the probed instance showed `loaded: false`), so cold models map to `PagedOut`, never `NotServed`.

2. **Calibration never faults in a model.** Metadata and a load-time *estimate* (`estimated_size × load_seconds_per_gb_estimate`) are free without loading, but a throughput (tok/s) number requires a real load + inference, which on a demand-paged backend evicts whatever is resident — exactly the cold-load churn the liveness-advisory invariant exists to avoid. So: `effective_throughput` is **read opportunistically** from oMLX's own prefix-cache-aware benchmark (`/admin/api/bench/*`) *if* a route exposes prior results, and is otherwise **`None`** until an operator-triggered calibration (deferred — no v1 consumer until phase-6 routing). The probe never triggers a bench itself.

3. **`last_probed_at` is stamped by the registry** (`now()` on every probe-driven write). oMLX supplies no probe timestamp (`last_access` is per-model usage, null when unused), and registry-stamping is forgetting-proof for every future adapter. Sub-second write-loop jitter is far below the staleness contract's ~30 s scale; no bucketing.

## Credentials (deferred)

oMLX runs keyless on loopback in v1 (the operator disables the token). The probe makes unauthenticated GETs. A credential reference on `BackendConfig` and the broker wiring are a **phase-5** addition — no inert field is added in phase-2.

## Boundaries recorded at phase-2 close

Two semantics worth naming explicitly so a later phase doesn't rediscover them. Neither changed any phase-2 code; both are deferred, revisitable decisions.

### `None`-leaves-intact is safe in phase-2 but is a phase-5 boundary

`record_backend_probe(id, reachable, version, ceiling)` treats a `None` `version`/`ceiling` as "leave the last-known value." That `None` does **double duty**: it means both *"couldn't read it"* (the backend was unreachable) and *"read it, and the field is genuinely absent"* (reachable, but the value isn't present). Preserve-on-`None` is exactly right for the first case. For the second it would preserve a **stale value while the backend is reachable** — and reachable descriptive facts *are* consumed downstream — so it would be subtly wrong.

It is safe in phase-2 only because a reachable oMLX **always** yields `Some(version)` (`.info.version`) and `Some(ceiling)` (`final_ceiling`), so for this adapter `None ⟺ unreachable` and the two meanings never diverge. The reconcile reinforces this by only ever passing `None`/`None` on the unreachable path. A future adapter with a *reachable-but-legitimately-absent* field wants one of: **reachable-gated preservation** (preserve only when unreachable; trust the probe verbatim when reachable), or a **tri-state** (`present` / `absent` / `unknown`) so the write surface can distinguish "clear it" from "leave it." This is a **phase-5 watch-item** (the first non-oMLX, possibly-hosted adapter), not a phase-2 change. The same boundary is noted in `invariants.md` alongside the `last_probed_at` rule.

### Why `backend_version` is recorded but not audited

The probe writes `backend_version` to the backend row, but no audit kind fires when it changes — only `backend.reachability_changed` (a routability transition) is audited. The reason is a **category line**, not a noise argument: `backend_version` is a *descriptive fact*, and v1 does not audit descriptive-fact changes; reachability is a *routability transition*, which is the kind of event the audit log exists to capture. (The "it would be noisy" objection doesn't hold up — it dissolves under the same transition-only discipline reachability already uses: audit `Some(old) → Some(new)` only where they differ, skip first-discovery. So noise is not the real reason.)

Recorded as **deferred, revisitable**: if version bumps ever prove forensically valuable, a transition-only `backend.version_changed` kind is a clean, append-only future addition (the audit-kind set is append-only by invariant, so adding it later breaks nothing). The review leans mildly toward eventually adding it. Until there is a consumer, the descriptive-fact category line holds and no kind is minted.
