# Phase-9 design notes — LM Studio backend (locked)

> **Status:** Locked. The contract + decision record for [`phase-9-lmstudio-backend.md`](phase-9-lmstudio-backend.md). Adds LM Studio as a second *local* engine alongside oMLX, generalizing the backend layer toward the cross-platform (notably Linux) story the mesh work will build on. Each decision is grounded against the as-built tree and LM Studio's documented API (verified 2026-06; the executor re-grounds against a live instance — the oMLX fixture discipline).
> **Date:** 2026-06-15
>
> **Naming/versioning note (founder's call):** filed as `phase-9` (the first post-feature-complete phase); if other pre-mesh features share the phase, this is its first milestone. Close bumps the workspace minor (`0.9.0`) per the phase-as-minor convention — confirm before stamping.

## The two facts that make this clean

1. **LM Studio is a flavor-peer to oMLX, not an OpenAI-only backend.** As of v0.4.1 (2026-01-30) LM Studio serves a native **Anthropic-compatible `/v1/messages`** endpoint (streaming, tool calls, message-shape) *in addition to* the OpenAI `/v1/chat/completions` surface. So it speaks **both** wire flavors exactly as oMLX does — which means **Claude Code reaches it with no translation**, the phase-7 cross-flavor-translation deferral *stays deferred*, and the founding flagship (in-sandbox Claude Code → daemon → local model) **generalizes to Linux**, where oMLX (Apple-Silicon-only) cannot run.
2. **LM Studio's native REST API exposes everything the probe needs — more than oMLX does.** `GET {origin}/api/v1/models` returns per-model `state` (`loaded`/`not-loaded` — residency), `max_context_length`, a native `quantization` field (oMLX had none — it parses quant from the id), `type` (`llm`/`vlm`/`embeddings` — the generative filter), and a `capabilities` array. The OpenAI `/v1/models` surface lacks all of this; the native endpoint is the probe target.

## Decision 1 — A new `BackendKind::LmStudio` (Local, dual-flavor) — not a reuse of `OpenAiCompatible`

LM Studio gets its own `BackendKind` variant, mirroring **`Mlx`'s role** (a local, residency-aware, dual-flavor engine), *not* `OpenAiCompatible` (which exists for hosted aggregators). Reusing `OpenAiCompatible` would be wrong on four independent axes, each load-bearing:
- **Sovereignty:** `OpenAiCompatible` defaults to `Hosted`; LM Studio is `Local`. Mis-classifying it `Hosted` would put it behind the fail-closed `allow_hosted` gate (decision 1 of phase-6), so Claude Code couldn't reach a local engine without opting into "hosted." **`LmStudio` → `SovereigntyClass::Local`.**
- **Flavor:** `OpenAiCompatible` speaks only the OpenAI flavor; LM Studio speaks both. `flavor_admits_kind` gains `LmStudio` in **both** arms (the `Mlx` precedent) — the single most important code change, and a compile-checked exhaustiveness point.
- **Probe surface:** `OpenAiCompatible` probes `/v1/models` (no residency, no quant); LM Studio needs the native `/api/v1/models`. Different adapter.
- **Residency:** `OpenAiCompatible` pools are always `Resident` (hosted); LM Studio has real `loaded`/`not-loaded` state the scorer must see.

The two reserved local variants already in the enum (`Lemonade`, `Vllm`) confirm the pattern: each local engine is its own kind with its own adapter.

## Decision 2 — Probe the native `/api/v1/models`, normalize to the existing pool facts

A new `LmStudioAdapter` mirrors `MlxAdapter`'s shape, including the **`origin(endpoint_url)` helper** (the phase-2 pattern: derive `scheme://host:port` and build paths from the origin, *not* by joining onto the stored `/v1` base) — which is precisely what lets the probe hit `/api/v1/models` while inference rides `/v1/...` on the same origin, with **zero change to `inference_url`**. Liveness via a cheap GET; then `/api/v1/models` is **mandatory** (any failure is `Err`, never reachable-with-no-pools — the destructive-empty-result rule from phase-2). Normalization:

| LM Studio field | Proxenos pool fact |
|---|---|
| `type` (`llm`/`vlm`/`embeddings`) | the **generative filter** — keep `llm`/`vlm`, **skip `embeddings`** (the phase-2 generative-only rule, unchanged; embedding routing waits for `pool_kind`) |
| `state` (`loaded`/`not-loaded`) | residency (decision 3) |
| `max_context_length` | `context_window` (`Some(0)`→`None`, the codec rule) |
| `quantization` (native) | `quantization` — taken directly, not id-parsed |
| `capabilities` (e.g. `tool_use`), `type=vlm` | modality/flags (Vision from `vlm`; opportunistic, `None`-leaves-intact) |

Version-ground the exact paths and field presence against a **live LM Studio instance** before finalizing (the oMLX `openapi.json` discipline; note that v0.4.0 promoted the native API `/api/v0/*`→`/api/v1/*` — target `/api/v1` and record the version probed). Capture fixtures for **both** residency states (loaded + not-loaded) under a dated, version-stamped dir.

## Decision 3 — Residency: two-state mapping, honest about what's *not* known

LM Studio's REST `state` is binary (`loaded`/`not-loaded`); oMLX's three-way residency comes from `loaded × pinned`, and LM Studio exposes no pin/guarantee signal (a loaded model can be JIT-evicted under memory pressure or idle-TTL). Per the honest-facts posture (Amendment 07 — never claim a stronger fact than the source supports):

- `not-loaded` → **`PagedOut`**
- `loaded` → **`Evictable`** (loaded-but-not-guaranteed)
- `Resident` is **reserved** — never reported for LM Studio until/unless its API exposes a pin state.

This is correct, not a limitation: an oMLX *pinned* model genuinely is more guaranteed-available than an LM Studio JIT-loaded one, so in a mixed fleet the residency sub-score (Resident 1.0 / Evictable 0.75 / PagedOut 0.25) rightly favors the pinned pool; on an LM-Studio-only fleet, residency still discriminates loaded (0.75) from not-loaded (0.25). **Context nuance (recorded, not blocking):** report `max_context_length` as the `context_window` fact (parity with oMLX's `max_context_window`); the `loaded_context_length` refinement (a loaded instance may be allocated *less* than the model's max) is a future tightening, treated for now as a dispatch-time reality under the same "stale residency is a latency miss, not a routing fact" philosophy.

**JIT interaction (no special handling needed):** routing may target a `PagedOut` LM Studio model at the weighted load-cost; dispatch then JIT-loads it (latency — the Amendment-07 model) or, if JIT is disabled and nothing is loaded, fails clean before first byte and the phase-7 chain fails over to the next candidate. The existing mechanisms cover it.

## Decision 4 — Inference dispatch is unchanged; the deferral stays deferred

Because LM Studio speaks both flavors natively, the phase-7 endpoint dispatches `/v1/messages` and `/v1/chat/completions` to it with **byte-level pass-through, no translation** — `flavor_admits_kind` admitting `LmStudio` on both is the whole of it. The seeded `claude-code` recipe (`proxenos://broker`, anthropic flavor, `model_override: proxenos/small`) routes to an LM Studio pool with no recipe change, because the alias resolves to whatever the operator serves (`AliasTarget::Any`, phase-7). The **sandbox transport is untouched**: LM Studio is a backend the *daemon* dispatches to over a plain HTTP client (the hosted-adapter pattern); the harness→daemon hop (the broker channel, vsock/UDS) is unaffected. Cross-flavor translation remains the recorded v1.x item — LM Studio does not need it.

## Decision 5 — Credentials: optional, mirroring keyless-oMLX

LM Studio defaults to **no auth**; when the operator enables "Require Authentication" it accepts both `x-api-key` and `Authorization: Bearer <token>`. So the credential is **optional** (`BackendConfig.credential: Option<…>`, the phase-5 shape): none by default (keyless, like the local oMLX path); when set, the adapter authenticates the native-API probe with `Bearer`, and inference auth flows through the **existing bind-time resolver narrowing** (phase-7 decision 4 — client keys die at ingress, the backend's own credential attaches, consumer set unchanged). No new credential machinery.

## Decision 6 — Calibration: typed `Unsupported` now; a generic synthetic calibrator later

LM Studio has no oMLX-style `/admin/api/bench` endpoint, so `LmStudioAdapter::trigger_bench` returns the typed **`Unsupported`** (the hosted-adapter precedent) — `PreferFastest` stays data-free for LM Studio pools, which is acceptable (same as hosted today). But LM Studio's native API **returns per-request `tokens_per_second`/TTFT stats**, which makes a *generic* synthetic calibrator tractable and worth recording as a follow-up: a fixed-prompt probe against `/v1/chat/completions` reading the returned tok/s would retrofit **LM Studio and every OpenAI-compatible backend** (and could even measure hosted pools) — a reusable capability, not LM-Studio-specific. **Future-doc** (`docs/future/0027-generic-synthetic-throughput-calibration.md`): the gap, the shape (operator-triggered, the existing `calibrate` carve-out — the probe still never benches), and that it supersedes per-engine bench endpoints as the portable path. Out of scope here to keep the milestone tight.

## Decision 7 — The generalization seam (what is now generic vs per-backend)

This milestone makes the local-backend abstraction concrete, so the seam is worth stating for the engines that follow (Ollama and llama.cpp are the obvious next dual-flavor local backends — same shape as LM Studio; `Lemonade`/`Vllm` are reserved): the **`BackendAdapter` trait** (`kind` / `probe` / `trigger_bench`) is the generic boundary, and the **per-backend specifics** are exactly four — (a) the probe endpoint + response shape, (b) residency derivation, (c) flavor support (`flavor_admits_kind`), (d) calibration. Everything downstream (routing, the endpoint, the app's panes, audit) is already backend-generic and needs no per-engine code. Record an **`landscape.md`** entry: the local-engine field has consolidated on dual-flavor (OpenAI + Anthropic-compat) servers, which is what lets Proxenos broker any of them to Claude Code uniformly.

## Decision 8 — oMLX tenets generalize; minimal UI delta

The four oMLX adjacency tenets (phase-8 decision 1) apply per-engine: **never manage the engine** (no LM Studio model downloads/loads/quantization UI — deep-link/CLI-point out; `lms` and the LM Studio app own engine ops), the launch surface stays the *recipe* surface, routing stays fleet policy. The app's onboarding **detects a running LM Studio** (default `:1234`, like the oMLX detect-and-offer-register flow) and offers registration; the backend/pool panes already render any backend (kind, sovereignty, residency, the pools table), so the UI delta is detection + a kind label, not new panes.

## Decision 9 — Linux is the point; live-prove there

LM Studio runs headless on Linux (`lms server start` / the `llmster`/`llmster`-style daemon), so the milestone's flagship is the **youki + Claude Code → daemon → LM Studio** loop **on Linux** — the macOS flagship generalized to the platform that had no local backend, which is the concrete unblock for the mesh-era "UI/backends e2e on Linux" goal. macOS gets the same loop (LM Studio alongside oMLX, proving two local backends coexist in one fleet and route between each other).

## Amendments / as-built corrections (2026-06-20)

Re-grounded against a **live LM Studio `/api/v1/models`** before writing the
adapter (the oMLX fixture discipline — "re-ground, don't paper over"). The
central facts held — LM Studio serves a native Anthropic `/v1/messages` (verified
with a real `msg_*` body) and the native REST API is at `/api/v1` — but
**decisions 2 & 3 described the older `/api/v0` field shape**, which the `/api/v0`→
`/api/v1` promotion (LM Studio 0.4.0) changed. The adapter and the
`lmstudio-2026-06-20` fixtures track the live `/api/v1` shape; the corrections:

- **Residency source.** There is **no flat `state` string**. Residency comes from
  the **`loaded_instances`** array: non-empty → `Evictable`, empty → `PagedOut`.
  The decision-3 *semantic* is unchanged (`Resident` reserved — no pin signal);
  only the field read moved.
- **Quantization.** `quantization` is an **object** `{name, bits_per_weight}`;
  take `.name` (e.g. `"4bit"`, `"Q4_K_M"`). Still native (not id-parsed), as
  decision 2 intended — just a different JSON shape.
- **Type / modality.** `type ∈ {llm, embedding}` on the live instance — **no
  `vlm`**. Vision-capable models are `type:"llm"` with `capabilities.vision:true`.
  So the generative filter keeps `llm` (and `vlm` if a future version emits it)
  and Vision is read from **`capabilities.vision`**, NOT from `type`. The
  decision-2 modality/`vlm` row is superseded accordingly.
- **Model id.** The model identity is the **`key`** field (e.g.
  `qwen/qwen3.6-35b-a3b`) — the bare key, which is also exactly what
  `/v1/messages` accepts as `model`. `selected_variant` (`…@4bit`) maps to the
  pool's `serving_variant`.
- **Version / ceiling.** The model list carries no server-version or
  admission-ceiling field, so `backend_version` and `observed_memory_ceiling_bytes`
  are `None` (no second probe endpoint). `/api/v0/models` still returns 200 on the
  probed instance, but the adapter targets `/api/v1` and requires LM Studio ≥0.4.1
  (the `/v1/messages` + `/api/v1` floor) — no v0 fallback.

The **`loaded_context_length` refinement** (a loaded instance's
`config.context_length`, which can be smaller than `max_context_length`) is
present in `loaded_instances[].config` but, per decision 3, **deliberately
unread** in v1 — `context_window` reports `max_context_length`; the smaller loaded
allocation is a dispatch-time reality, not a routing fact.

Naming/version note resolved: shipped at **`0.9.0`** (the phase-as-minor
convention extended one past the eight planned v1.0 phases). Live-proof scope —
**stated honestly (the phase-8 youki lesson):** what ran live in-phase is the
**component checks** (`/api/v1/models` shape + a `/v1/messages` POST returning a
real `msg_*` body) and the **host-path dogfood** (the dogfood daemon → LM Studio
dispatch: a real `/v1/messages` round-trip through Proxenos's endpoint with the
model rewrite + keyless path, drafting this phase's own commit). The
**in-sandbox brokered flagship** (`live_macos_recipe_launch_claude_code_broker_lmstudio`:
recipe_launch → broker channel → daemon → LM Studio with `route.decided`
attribution) **PASSED live on macOS — recorded 2026-06-20** (against a fresh
same-day AVF guest image, harness-signed proxd; 1 passed in 27.25s). Transcript:
the LM Studio pool was probe-discovered (`qwen/qwen3.6-35b-a3b`),
`npm install -g @anthropic-ai/claude-code` ran in-guest through the egress proxy,
the in-guest env carried the broker pump address (`:52002`) + `proxenos/default`,
the brokered keyless `claude -p` replied `proxenos`, and `route.decided` recorded
`sandbox:42303de2-… → alias proxenos/default → the LM Studio pool`. So acceptance
#5 is met on macOS by a recorded run, not an assertion (the phase-8 youki lesson:
component-verified ≠ full-loop-recorded). The **Linux** youki→LM Studio run
remains the next phase's hard acceptance gate. Generic-calibrator follow-up filed
at `docs/future/0027` (NOT 0022 — that number was already taken).
