# oMLX backend adapter

v1.0/phase-2. The first **producer** of pool-registry data. [Phase-1](pool-registry.md)
defined and gated the registry but shipped it inert — "nothing in it issues an
HTTP request." This phase is the thing that does: a `proxenos-backends` crate
that probes a registered backend's endpoints, maps what it observes onto the
phase-1 types, and keeps the registry current through a periodic reconcile. It
produces registry state and nothing else — it does not route over it (phase-6)
or expose an inference endpoint (phase-7).

The abstraction is the [`BackendAdapter`](../../crates/proxenos-backends/src/lib.rs)
trait; [`MlxAdapter`](../../crates/proxenos-backends/src/mlx.rs) is the first (and,
in v1.0, only) implementation, against [oMLX](https://github.com/jundot/omlx) — a
demand-paged, continuously-batching MLX inference server for Apple Silicon with an
OpenAI-compatible API. The reconcile routine is
[`reconcile_pools`](../../crates/proxenos-backends/src/reconcile.rs); the daemon
owns the interval/spawn wiring. The normative PRD is
[`docs/prds/v1.0/phase-2-omlx-adapter.md`](../prds/v1.0/phase-2-omlx-adapter.md);
the locked, empirical oMLX field mapping is
[`phase-2-design-notes.md`](../prds/v1.0/phase-2-design-notes.md) — read it for the
field-by-field table this document summarizes. Design basis:
[Amendment 02](amendments/02-inference-backends.md)'s adapter pattern +
[Amendment 07](amendments/07-paging-policy-and-residency.md)'s paging/residency
model.

## The shape: adapter → ProbeResult → reconcile → registry

The pipeline is three components with a deliberately narrow seam between each:

```
            ┌───────────────┐   ProbeResult    ┌────────────────┐  write surface  ┌──────────────┐
 endpoint ─▶│  MlxAdapter   │ ───────────────▶ │ reconcile_pools │ ──────────────▶ │ PoolRegistry │
   (HTTP)   │  ::probe()    │  (registry-      │  (apply + diff) │  (record_probe, │  (SQLite)    │
            └───────────────┘   unaware)       └────────────────┘   upsert, remove)└──────────────┘
```

- **`MlxAdapter::probe(endpoint_url) -> Result<ProbeResult, AdapterError>`** does
  all the backend I/O and all the field mapping, then returns a **registry-unaware**
  [`ProbeResult`](../../crates/proxenos-backends/src/lib.rs): backend reachability,
  version, observed ceiling, and a `Vec<DiscoveredPool>`. It never touches the
  registry.
- **`reconcile_pools(&registry, &adapters)`** is a plain async function over a
  registry handle and a slice of boxed adapters. It dispatches each registered
  backend to the adapter matching its `BackendKind`, applies the `ProbeResult`
  through the phase-1 write surface, and diffs away pools that have vanished. It
  owns no timers — the daemon does.
- **The daemon** builds an `MlxAdapter`, clones the `Arc<dyn PoolRegistry>` before
  it moves into the kernel, and spawns one periodic task.

That the adapter is registry-unaware and the reconcile is a pure function are not
incidental — they are what make the whole pipeline testable against recorded
fixtures (only `MlxAdapter::probe` needs a live or mocked backend; everything else
is exercised against a tempdir registry). The corresponding rule —
**a `BackendAdapter` is the only component that talks to a backend's endpoint;
the registry and daemon make no network calls** — is a normative invariant.

## The probe: three GETs, and the down-vs-fault distinction

`MlxAdapter::probe` issues up to three unauthenticated GETs against the server
**origin** (oMLX is keyless on loopback in v1):

| GET | Drives | Failure behavior |
|---|---|---|
| `/health` | `reachable` (HTTP 2xx, not a body match) | a connection failure is a clean `reachable: false`, **not** an `Err` |
| `/openapi.json` → `.info.version` | `backend_version` | best-effort: a missing/garbled doc yields `None`, never an `Err` |
| `/v1/models/status` | the per-model snapshot + `final_ceiling` | **mandatory once live**: any failure is an `Err` |

Two subtleties are load-bearing:

- **The origin, not the `/v1` base.** oMLX serves `/health` and `/openapi.json` at
  the server *root* and `/v1/...` beneath it. The adapter parses the registered
  `endpoint_url` (`http://127.0.0.1:8000/v1`) down to its origin
  (`http://127.0.0.1:8000`) and builds absolute paths from there, so a missing
  trailing slash can never silently drop the `/v1` segment. A non-tuple origin
  (e.g. `file://`) is an `InvalidEndpoint` error.
- **`/v1/models/status` is the probe target — not `/v1/models`.** The latter is the
  *catalog* (`id` + `max_model_len` only, every discoverable model). The rich
  per-model load state — `loaded` / `is_loading` / `pinned`, sizes, types, context
  window — lives only at `/v1/models/status`.

The down-vs-fault distinction is the whole reason `ProbeResult.reachable` and
`AdapterError` are different types. **A backend that is simply down is a normal
`Ok(reachable: false)` with empty pools**, so the reconcile marks it Unreachable
and leaves its pools alone. **An `Err` is reserved for a genuine fault** — a
response the adapter cannot parse. Critically, a reachable backend whose
`/v1/models/status` is unreadable returns `Err`, **never** `Ok(reachable: true)`
with no pools: an empty-but-reachable result would make the reconcile remove
*every* pool on the backend over a single transient blip. (The wiremock E2E proves
this: a 200 with an unparseable body marks the backend Unreachable and preserves
all 11 pools.)

The response structs are **allow-unknown** (no `deny_unknown_fields`): the mapping
keys only on structural fields a patch release does not rename, so an additive
field or a new `model_type` value cannot fail the probe. This is what let the
0.4.2 `markitdown` builtin and the `bf16`/`mxfp4` quant tokens appear without a
code change.

## The mapping

The full field-by-field table is in the [design notes](../prds/v1.0/phase-2-design-notes.md);
the shape:

**Backend level** → `BackendInstance`: `/health` → `reachability`;
`/openapi.json .info.version` → `backend_version`; `final_ceiling` → the observed
`memory_ceiling_bytes` (`0`/absent filtered to `None`). `kind = Mlx` and
`paging_policy = DemandPaged` are fixed; the rest (sovereignty, isolation,
concurrency) are operator-set at register and untouched by the probe.

**Per generative model** → one `DiscoveredPool`:

- **Residency** is derived from the load flags:
  `loaded && pinned → Resident`, `loaded && !pinned → Evictable`,
  `!loaded → PagedOut`. `is_loading` collapses into `PagedOut` — a brief load
  window is just a load-cost target, with no transitional enum state. A model that
  leaves the list entirely is *removed* (below), never mapped to `NotServed`, which
  consequently never persists for oMLX.
- **The generative filter is an allow-list `{llm, vlm}`.** `map_model` yields a pool
  only for those two `model_type`s (`llm → [Text]`, `vlm → [Text, Vision]`); every
  other type — `embedding`, `audio_tts`, `reranker`, `markitdown`, anything future
  — is skipped. An allow-list (not a deny-list of known non-generative types) means
  a *new* non-generative type is filtered for free; a deny-list would have wrongly
  admitted the 0.4.2 `markitdown` builtin. Embedding/rerank/TTS routing needs a
  `pool_kind` discriminant deferred until it is a committed item.
- **Two parse-or-None gaps.** Quantization is not a field — it is embedded in the
  `id` (`-4bit`, `OptiQ-4bit`, `MXFP4-Q8`, `…-bf16`); the adapter parses a
  recognized precision token, preferring a named format over a trailing generic
  bit-width (`MXFP4-Q8 → mxfp4`), and an unrecognized id yields `None` — never a
  guess. Param counts (`total`/`active`) are not exposed at all, so they stay
  `None`; the conservative class-default handles the absence.
- **`effective_throughput` is `None`** unless read from a *prior* benchmark — see
  the commitment below.
- `config_model_type` → `family`; `max_context_window` (`Some(0)`/`null` → `None`);
  `serving_variant`, `acceleration` are conservative defaults (oMLX exposes no
  per-model draft/speculative variant); `cost_vector` is local-free `{0.0, 0.0,
  None}`, supplied by the reconcile, not the adapter.

### The load-bearing commitment: a probe never faults a model in to measure it

oMLX is demand-paged. Reading metadata, a model's `estimated_size`, and a
load-time *estimate* is free — but a real throughput (tok/s) number requires
loading the model and running inference, which on a demand-paged backend **evicts
whatever is currently resident**. That is exactly the cold-load churn the
liveness-advisory contract exists to avoid: a background probe that measured
throughput would repeatedly trash the operator's working set. So the probe never
loads and never benchmarks. `effective_throughput` is populated *only* if oMLX's
own prefix-cache-aware benchmark already exposes a prior result, and is otherwise
left `None` (its first consumer is phase-6 routing; there is no v1 consumer). This
is the adapter's defining behavioral commitment and a normative invariant.

## The reconcile

`reconcile_pools` is one pass of the keep-current loop. It lists backends once,
takes one grouped `list_pools(include_disabled: true)` snapshot keyed by backend
(so the vanished-model diff is two queries, not N+1), then reconciles each backend
independently. Per backend:

1. **No adapter for its `kind`** → skip, untouched (a vLLM backend in a build that
   only ships the oMLX adapter cannot be probed, so nothing is asserted about it).
2. **Probe `Err`** (a fault) → log, then `record_backend_probe(id, false, None,
   None)` and leave the pools. Routing the `Err` through the *same* write path
   guarantees a fresh `last_probed_at` even on failure, while the `None` arguments
   keep the last-known version/ceiling.
3. **`reachable: false`** (a clean down) → record the Unreachable transition and
   leave the pools — **down-backend no-churn**. A transient outage must not wipe a
   backend's pools; the routability gate (reachable AND enabled) already stops them
   being served, so removal would only force a needless rediscover on recovery.
4. **`reachable: true`** → record the probe, then upsert every discovered pool and
   **remove the ones that vanished** from the backend's live set (`remove_pool`,
   reason `probe_unserved`), tracked by a `(model, serving_variant)` key set. Pool
   removal happens *only* here, on a reachable probe.

Failure is isolated at the backend grain: a registry/DB error for one backend is
logged, counted in the `ReconcileReport`, and the pass continues. Only an initial
`list_backends` / `list_pools` failure — without which no per-backend work is
possible — propagates as `Err`.

### The daemon wiring

The pool reconcile is the daemon's **first periodic background task** (the
credential broker's one-shot startup `reconcile()` was the structural precedent;
this one repeats). It spawns into the existing `JoinSet` as a `tokio::interval`
loop with `MissedTickBehavior::Delay` and a `select!` on the shutdown cancel
token. The interval is `PROXENOS_POOL_PROBE_INTERVAL` (`--pool-probe-interval-secs`,
default 30s). The key trick: **`tokio::interval` fires its first tick immediately**,
so the startup probe is just the loop's first iteration — no separate startup path,
and a slow or down backend can never block daemon boot (the probe is timeout-bounded
and failure-isolated).

## The phase-1 write-surface extension (milestone 2.2)

The only change to closed phase-1 code, and deliberately minimal — **blob-only, no
migration, no new IPC tag, not exposed over the wire**:

- `set_backend_reachability` became **`record_backend_probe(id, reachable,
  backend_version, ceiling)`**. `Some` sets a field; `None` leaves the last-known
  value (so an unreachable probe never clobbers version/ceiling). It always stamps
  `last_probed_at` and preserves the transition-only `backend.reachability_changed`
  audit (emitted only on an actual flip).
- `last_probed_at = now()` is stamped by the **registry** on every probe-driven
  write (`record_backend_probe` and `upsert_pool_from_probe`), never threaded in
  from the adapter. oMLX supplies no probe timestamp of its own (`last_access` is
  per-model LRU usage), and registry-stamping is forgetting-proof for every future
  adapter.

## Invariants

The five rules this subsystem must not break (full text in
[`invariants.md`](invariants.md)):

1. **A probe never faults a model into memory to measure it.**
2. **A `BackendAdapter` is the only component that talks to a backend's endpoint.**
3. **A pool is created only for a generative model, by an allow-list `{llm, vlm}`.**
4. **A clean down-probe never churns a backend's pools (down-backend no-churn).**
5. **`last_probed_at` is stamped by the registry, never threaded from the adapter**
   — including the failure path.

No new audit kinds were added (the total stays 36): the probe reuses the phase-1
`backend.*` / `pool.*` kinds, and advisory residency/throughput writes are
deliberately unaudited.

## Testing

Three layers, no live oMLX required in CI:

- **Unit** (`src/mlx.rs`) — the pure mappers (residency branches, the generative
  filter incl. `markitdown`, quant parsing incl. unrecognized → `None`), and a test
  that maps the real committed 0.4.2 capture and asserts all three residency states.
- **Reconcile** (`tests/reconcile.rs`) — `reconcile_pools` against a real tempdir
  `SqlitePoolRegistry` driven by a scripted fake adapter: upsert-on-reachable,
  vanished-model removal, down-backend no-churn (byte-identical `last_probed_at`),
  the probe-`Err` fresh-stamp path, and the no-adapter skip.
- **End-to-end** (`tests/wiremock_e2e.rs`) — the **real** `MlxAdapter` probing a
  `wiremock` server that serves the committed fixtures, through `reconcile_pools`
  against a real registry: the full field mapping over the wire; two-pass
  vanished-model removal (warm capture → reduced subset, 8 removed); and a
  malformed-`/v1/models/status` pass that marks Unreachable while preserving the
  version and all pools.

The fixtures under
[`tests/fixtures/omlx-0.4.2/`](../../crates/proxenos-backends/tests/fixtures/omlx-0.4.2/)
are real unauthenticated GET captures from a running 0.4.2 instance (model paths
neutralized; see that directory's `README.md` for provenance). The single warm
capture spans every generative residency state because the operator had one model
pinned (Resident) and one loaded-unpinned (Evictable) at capture time.

## What's deferred

- **Throughput / on-demand benchmarking** → phase-6 (its first consumer). v1 reads
  a prior bench if exposed, else `None`.
- **Credentials** → phase-5. oMLX is keyless on loopback; no inert credential field
  is added to `BackendConfig` in phase-2.
- **The `None`-leaves-intact boundary.** `record_backend_probe`'s `None` doubles as
  "couldn't read" and "read, genuinely absent." Safe in phase-2 because a reachable
  oMLX always yields `Some(version)` + `Some(ceiling)`, so `None ⟺ unreachable`. A
  future reachable-but-legitimately-absent field wants reachable-gated preservation
  or a tri-state — a phase-5 watch-item (design notes, "Boundaries recorded at
  phase-2 close").
- **`backend.version_changed`.** Version is recorded but not audited (a descriptive
  fact, not a routability transition). A transition-only kind is a clean,
  append-only future addition if version bumps prove forensically valuable.
- **Lemonade / vLLM adapters** → v1.1 / v1.2, as additional crates implementing the
  same `BackendAdapter` trait.
