# proxenos-backends

Backend **adapters** — the first *producer* of pool-registry data (v1.0/phase-2).
Phase-1 (`proxenos-pools`) defined the registry contract and its write surface but
left it inert; this crate drives it by probing real inference backends.

## What lives here

- **`BackendAdapter`** (`lib.rs`) — the adapter trait. `kind()` names the
  `BackendKind` it handles (so the daemon dispatches by a registered backend's
  kind); `probe(endpoint_url)` hits the backend and returns a `ProbeResult`.
- **`ProbeResult` / `DiscoveredPool`** — the registry-unaware value a probe
  produces: backend reachability + version + observed memory ceiling, and one
  `DiscoveredPool` per *generative* model (residency, model facts). The daemon's
  reconcile routine (milestone 2.4) maps these onto the phase-1
  `record_backend_probe` / `upsert_pool_from_probe` write surface.
- **`MlxAdapter`** (`mlx.rs`) — the oMLX implementation. oMLX is a demand-paged,
  continuously-batching MLX server on Apple Silicon with an OpenAI-compatible API.
- **`LmStudioAdapter`** (`lmstudio.rs`, v1.0/phase-9) — the second *local* engine,
  and the first that runs on Linux. Dual-flavor (OpenAI + native Anthropic
  `/v1/messages`) and `Local`, so Claude Code reaches it with no translation. Probes
  the native `/api/v1/models` via the shared `origin()` helper (one call = liveness +
  discovery; residency from `loaded_instances`; native object `quantization.name`;
  Vision from `capabilities.vision`; `key` as the model id). No bench surface →
  `trigger_bench` inherits `Unsupported`.

## The probe contract

- **The adapter is the only component that talks to a backend's endpoint.** The
  registry never makes network calls — adapters probe, the reconcile routine
  applies, the registry persists.
- **A down backend is `Ok(reachable: false)`, not an `Err`.** `AdapterError` is
  reserved for a genuine fault (an unparseable response, a misconfigured
  endpoint). Both lead the reconcile to mark the backend `Unreachable`, but the
  distinction keeps "backend is off" off the error path.
- **The probe never faults a model into memory to measure it.**
  `effective_throughput` is read opportunistically from oMLX's own benchmark if a
  route exposes a prior result, otherwise `None`. Probe-triggered measurement
  would evict the operator's working set on a demand-paged backend — exactly what
  the liveness-advisory contract forbids.
- **Pools are created for generative models only** (`llm` / `vlm`); embeddings,
  rerankers, and TTS are filtered out by the adapter (milestone 2.3).

The empirical oMLX 0.4.2 field mapping — the probe endpoint (`/v1/models/status`,
not `/v1/models`), the residency derivation, the version source, and the settled
decisions — is locked in
[`docs/prds/v1.0/phase-2-design-notes.md`](../../docs/prds/v1.0/phase-2-design-notes.md).

## Status

Milestone **2.1** ships the crate, the `BackendAdapter` trait + types, and the
`MlxAdapter` `/health` liveness probe. The `/openapi.json` + `/v1/models/status`
mapping (2.3), the reconcile routine + daemon wiring (2.4), and the phase close
(2.5) follow per [`phase-2-omlx-adapter.md`](../../docs/prds/v1.0/phase-2-omlx-adapter.md).

## Dependencies

`reqwest` (rustls + json, loopback-only in v1) is the crate's one external dep —
the first async HTTP client in the tree (the phase-3 egress proxy is a CONNECT
TCP-splicer, not a usable JSON client). `proxenos-pools` supplies the registry
types the adapter produces.
