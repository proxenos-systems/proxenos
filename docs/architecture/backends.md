# Backend adapters

The `proxenos-backends` crate: the **producers** of pool-registry data.
[Phase-1](pool-registry.md) defined and gated the registry but shipped it inert
— "nothing in it issues an HTTP request." This subsystem is the thing that
does: adapters probe a registered backend's endpoints, map what they observe
onto the phase-1 types, and a periodic reconcile keeps the registry current. It
produces registry state and nothing else — it does not route over it (phase-6)
or expose an inference endpoint (phase-7).

The abstraction is the
[`BackendAdapter`](../../crates/proxenos-backends/src/lib.rs) trait; v1.0
ships **four** implementations across three phases:

| Adapter | `BackendKind` | Phase | Probes | Auth |
|---|---|---|---|---|
| [`MlxAdapter`](../../crates/proxenos-backends/src/mlx.rs) | `Mlx` | v1.0/2 | [oMLX](https://github.com/jundot/omlx) — local, demand-paged, Apple Silicon | none (keyless loopback) |
| [`LmStudioAdapter`](../../crates/proxenos-backends/src/lmstudio.rs) | `LmStudio` | v1.0/9 | LM Studio — local, dual-flavor, cross-platform; native `/api/v1/models` | none (keyless default; optional Bearer) |
| [`AnthropicAdapter`](../../crates/proxenos-backends/src/anthropic.rs) | `Anthropic` | v1.0/5 | Anthropic's native API (`/v1/models`) | `x-api-key` + `anthropic-version` |
| [`OpenAiCompatibleAdapter`](../../crates/proxenos-backends/src/openai_compatible.rs) | `OpenaiCompatible` | v1.0/5 | any OpenAI-shape provider (`/models`); first instance **OpenRouter** | `Authorization: Bearer` |

The reconcile routine is
[`reconcile_pools`](../../crates/proxenos-backends/src/reconcile.rs); the
daemon owns the interval/spawn wiring. Normative PRDs:
[`phase-2-omlx-adapter.md`](../prds/v1.0/phase-2-omlx-adapter.md) and
[`phase-5-hosted-adapters.md`](../prds/v1.0/phase-5-hosted-adapters.md), each
with empirically-grounded design notes (the locked field mappings live there).
Design basis: [Amendment 02](amendments/02-inference-backends.md)'s adapter
pattern + [Amendment 07](amendments/07-paging-policy-and-residency.md)'s
paging/residency model (which `PagingPolicy::Hosted` extends).

## The shape: adapter → ProbeResult → reconcile → registry

The pipeline is three components with a deliberately narrow seam between each:

```
                 ┌────────────────┐   ProbeResult    ┌─────────────────┐  write surface  ┌──────────────┐
 endpoint ──────▶│ BackendAdapter │ ───────────────▶ │ reconcile_pools │ ──────────────▶ │ PoolRegistry │
 (+ credential)  │   ::probe()    │  (registry-      │ (resolve creds, │  (record_probe, │  (SQLite)    │
                 └────────────────┘   unaware)       │  filter, diff)  │   upsert, remove)└──────────────┘
                                                     └─────────────────┘
```

- **`probe(endpoint_url, credential: Option<&Secret>) -> Result<ProbeResult,
  AdapterError>`** does all the backend I/O and all the field mapping, then
  returns a **registry-unaware**
  [`ProbeResult`](../../crates/proxenos-backends/src/lib.rs): backend
  reachability, version, observed ceiling, and a `Vec<DiscoveredPool>` (which
  since phase-5 carries an optional probe-derived `cost_vector`). It never
  touches the registry.
- **`reconcile_pools(&registry, &adapters, &resolver)`** is a plain async
  function over a registry handle, a slice of boxed adapters, and the
  daemon-internal `CredentialResolver`. It dispatches each registered backend
  to the adapter matching its `BackendKind`, resolves the backend's credential
  if it has one, applies the `ProbeResult` through the phase-1 write surface
  (after `model_filter`), and diffs away pools that have vanished. It owns no
  timers — the daemon does.
- **The daemon** builds the adapters, clones the `Arc<dyn PoolRegistry>`
  before it moves into the kernel, and spawns one periodic task.

That the adapters are registry-unaware and the reconcile is a pure function
are not incidental — they are what make the whole pipeline testable against
recorded fixtures (only a `probe` needs a live or mocked backend; everything
else is exercised against a tempdir registry). The corresponding rule —
**a `BackendAdapter` is the only component that talks to a backend's endpoint;
the registry and daemon make no network calls** — is a normative invariant.

## `MlxAdapter`: the local oMLX probe (v1.0/phase-2)

`MlxAdapter::probe` issues up to three unauthenticated GETs against the server
**origin** (oMLX is keyless on loopback in v1; the `credential` argument is
ignored):

| GET | Drives | Failure behavior |
|---|---|---|
| `/health` | `reachable` (HTTP 2xx, not a body match) | a connection failure is a clean `reachable: false`, **not** an `Err` |
| `/openapi.json` → `.info.version` | `backend_version` | best-effort: a missing/garbled doc yields `None`, never an `Err` |
| `/v1/models/status` | the per-model snapshot + `final_ceiling` | **mandatory once live**: any failure, an empty list included, is an `Err` |

Two subtleties are load-bearing:

- **The origin, not the `/v1` base.** oMLX serves `/health` and
  `/openapi.json` at the server *root* and `/v1/...` beneath it. The adapter
  parses the registered `endpoint_url` (`http://127.0.0.1:8000/v1`) down to
  its origin and builds absolute paths from there, so a missing trailing slash
  can never silently drop the `/v1` segment. A non-tuple origin (e.g.
  `file://`) is an `InvalidEndpoint` error.
- **`/v1/models/status` is the probe target — not `/v1/models`.** The latter
  is the *catalog* (`id` + `max_model_len` only). The rich per-model load
  state — `loaded` / `is_loading` / `pinned`, sizes, types, context window —
  lives only at `/v1/models/status`.

The mapping (full field-by-field table in the
[phase-2 design notes](../prds/v1.0/phase-2-design-notes.md)):

- **Residency** from the load flags: `loaded && pinned → Resident`,
  `loaded && !pinned → Evictable`, `!loaded → PagedOut` (`is_loading`
  collapses into `PagedOut`). A model that leaves the list entirely is
  *removed*, never mapped to `NotServed`.
- **The generative filter is an allow-list `{llm, vlm}`** (`llm → [Text]`,
  `vlm → [Text, Vision]`); every other `model_type` — `embedding`,
  `audio_tts`, `reranker`, `markitdown`, anything future — is skipped. An
  allow-list means a *new* non-generative type is filtered for free; a
  deny-list would have wrongly admitted the 0.4.2 `markitdown` builtin.
- **Two parse-or-None gaps.** Quantization is parsed from precision tokens in
  the `id` (`-4bit`, `OptiQ-4bit`, `MXFP4-Q8`, `…-bf16`; named format beats a
  trailing generic bit-width), unrecognized → `None` — never a guess. Param
  counts are not exposed; they stay `None`.
- `final_ceiling` → the observed `memory_ceiling_bytes` (`0`/absent → `None`);
  `cost_vector` is local-free zeros, supplied by the reconcile, not the
  adapter; `paging_policy = DemandPaged` is fixed.

### The load-bearing commitment: a probe never faults a model in to measure it

oMLX is demand-paged. Reading metadata is free — but a real throughput (tok/s)
number requires loading the model and running inference, which **evicts
whatever is currently resident**. A background probe that measured throughput
would repeatedly trash the operator's working set. So the probe never loads
and never benchmarks: `effective_throughput` is populated *only* if oMLX's own
prefix-cache-aware benchmark already exposes a prior result, else `None` (its
first consumer is phase-6 routing). This is the adapter's defining behavioral
commitment and a normative invariant.

## `LmStudioAdapter`: the second local engine (v1.0/phase-9)

LM Studio is the second *local* engine — and the first that runs on **Linux**,
which makes it the concrete unblock for running the UI + backends e2e there. It
is a **flavor-peer to oMLX, not an OpenAI-only backend**: as of v0.4.1 it serves
a native Anthropic-compatible `/v1/messages` *in addition to* the OpenAI
`/v1/chat/completions`, so Claude Code reaches it with **no translation** and the
phase-7 cross-flavor-translation deferral stays deferred. It is therefore
`BackendKind::LmStudio` (mirroring `Mlx`'s role — local, residency-aware,
dual-flavor), **not** a reuse of `OpenAiCompatible` (which is `Hosted`,
OpenAI-only, and probes a different surface). `flavor_admits_kind` admits
`LmStudio` on **both** arms — a `matches!` allow-list, *not* a compile-checked
exhaustive match, so a direct guard test pins both-flavor admission (forgetting
an arm would silently sever Claude Code from LM Studio).

The adapter is a near-structural copy of `MlxAdapter`, differing only in the four
per-engine specifics (decision 7's seam):

1. **Probe.** `GET {origin}/api/v1/models` via the shared
   [`origin()`](../../crates/proxenos-backends/src/lib.rs) helper (the second user
   that justified hoisting it out of `mlx.rs`) — the native REST API, richer than
   the OpenAI `/v1/models` list. LM Studio has **no `/health`**, so this single
   call is *both* liveness and discovery: a connection failure is a clean
   `reachable:false` (no-churn); a backend that *answered* with a non-success
   status, an unparseable body or an empty model list is an `Err` (the
   destructive-empty rule: such an answer never removes pools). The discovery
   path lives at the server root (`/api/v1/...`) while inference rides
   `/v1/...` on the same origin, so `inference_url` is unchanged.
2. **Residency.** From the **`loaded_instances`** array (no flat `state` field):
   non-empty → `Evictable`, empty → `PagedOut`. **`Resident` is reserved** — LM
   Studio exposes no pin/lock guarantee (a loaded model can be JIT-evicted), and
   Amendment 07 forbids claiming a stronger fact than the source supports. (So in
   a mixed fleet an oMLX *pinned* `Resident` pool rightly outranks an
   LM-Studio-loaded `Evictable` one on the residency sub-score.) Register LM
   Studio with `PagingPolicy::DemandPaged` so `Evictable` is policy-legal.
3. **Flavor.** Admitted on both `ApiFlavor` arms (above); `SovereigntyClass::Local`
   so it routes **without** `allow_hosted` — mis-classifying it `Hosted` would put
   a local engine behind the fail-closed hosted gate.
4. **Calibration.** No `trigger_bench` override → the default
   `AdapterError::Unsupported` (LM Studio has no `/admin/bench`). `PreferFastest`
   stays data-free for LM Studio pools, as for hosted today; a portable
   synthetic calibrator is recorded at [`docs/future/0027`](../future/0027-generic-synthetic-throughput-calibration.md).

Normalization (grounded against a live `/api/v1/models`, 2026-06-20 — the
design-notes' decisions 2 & 3 described the older `/api/v0` shape, see the
design-notes amendment): `type ∈ {llm, embedding}` (no `vlm` — the generative
allow-list keeps `llm`, and Vision comes from **`capabilities.vision`**, not the
type); `quantization` is an **object** whose `.name` is the precision token (taken
directly, *not* id-parsed as oMLX must); `max_context_length` → `context_window`
(`Some(0)`→`None`); the bare **`key`** is the `model_variant_id` (exactly what
`/v1/messages` accepts as `model`), `selected_variant` → `serving_variant`;
`size_bytes` is the on-disk weight size. No server-version or admission-ceiling
field exists, so `backend_version` / `observed_memory_ceiling_bytes` are `None`.

Everything downstream — inference dispatch, the sandbox transport, credentials,
routing, audit, the app's panes — is reused **unchanged** (audit kinds stay 43).
The seeded `claude-code` recipe routes to an LM Studio pool with no edit (the
`proxenos/default` Any alias). Credentials are optional: keyless by default; when
the operator enables LM Studio auth, the backend's own key attaches via the
phase-7 bind-time resolver (no new credential code).

## `VllmAdapter`: the third local engine (byzantion-arc `0.19.1` patch)

vLLM is the third *local* engine and the first **CUDA-class GPU server
backend** — the fleet's GPU seats gain a first-party serving engine. Like its
peers it is a **flavor-peer, not an OpenAI-only backend**: vLLM core ships a
native Anthropic `/v1/messages` on the default server since v0.11.1 (an
adapter over the chat path, streaming in Anthropic's own SSE vocabulary — the
response `id` is cosmetically `chatcmpl-*`, harmless under byte pass-through),
so Claude Code reaches it with no translation. `BackendKind::Vllm` had been
wire-reserved since v1.0/phase-1 (proto tag 3, codec, `"vllm"` discriminant)
and was activated with **zero wire change**; the one trap was
`flavor_admits_kind` — wired everywhere else, admitted nowhere, i.e. silently
unroutable — closed with both-arm admission + the direct
`flavor_admits_vllm_on_both_flavors` guard.

The four per-engine specifics (decision 7's seam, holding at the third engine):

1. **Probe.** The oMLX three-call shape via `origin()`: `GET {origin}/health`
   (liveness — 200 with a zero-byte body; a connection failure OR an answered
   non-2xx — a dead engine answers 503 — is a clean `reachable:false`);
   `GET /version` (best-effort `backend_version`); `GET /v1/models` mandatory
   once live — non-2xx/unparseable → `Err` (destructive-empty), **and a
   parseable-but-EMPTY `data[]` → `Err` too** (structurally impossible under
   one-model-per-process `Pinned`; pools preserved). The probe attaches
   **`Authorization: Bearer`** when a credential is configured — vLLM's
   `--api-key` guards `/v1/models` while `/health`/`/version` stay open; a 401
   maps to `Unauthorized`, making vLLM the first LOCAL adapter on the
   reconcile's invalidate → re-resolve → retry-once path.
2. **Residency.** The **degenerate honest case**: `PagingPolicy::Pinned` (one
   model per process, no fault-in, no eviction), so every listed model is
   `Resident` — never `Evictable`/`PagedOut` (claiming dynamics the engine
   doesn't have; Amendment 07 cutting the opposite way from LM Studio).
   `ensure_loaded` keeps the default no-op. Register with
   `ConcurrencyProfile::SerializesWithQueue` (continuous batching).
3. **Flavor.** Both `ApiFlavor` arms; `SovereigntyClass::Local` — it routes
   **without** `allow_hosted`; mis-classifying it `Hosted` severs Claude Code
   from the GPU engine.
4. **Calibration.** No `trigger_bench` override → `Unsupported`
   ([`future/0027`](../future/0027-generic-synthetic-throughput-calibration.md);
   vLLM's 0.25.0 per-request `metrics` field strengthens its case).

Normalization (grounded against the live `vllm-2026-07-16/` captures,
LoRA arm included): `id` → `model_variant_id` (an alias or a LoRA name —
exactly what both flavors accept as `model`); `--served-model-name` aliases
are N entries sharing `root`, deduped by `root` keeping the FIRST (vLLM's own
echo convention); **`root` is never stored** — it can leak the serving host's
filesystem paths (a LoRA entry's `root` IS the adapter path); `parent != null`
is the LoRA discriminator, and adapter entries become their own pools with an
honest `None` context (`max_model_len` is present-but-null on them);
`max_model_len` → `context_window`; `created` is query-time noise, ignored;
quantization via the shared HF-style id-token parse (hoisted from `mlx.rs` at
its second user; `awq`/`gptq`/`fp8` added); modality Text-only (no capability
facts in the listing — a recorded limitation). **The generative assertion is
registration-scoped** (the listing has no type/task field, so the `{llm,vlm}`
allow-list cannot apply at probe level; the operator's registration is the
generative claim and a mis-registered embedding server fails dispatch cleanly
→ failover — a mechanism narrowing recorded in the PRD's normative
invariants, never to be silently generalized).

Everything downstream is reused **unchanged** (audit kinds stay 51; no IPC
tag, proto, migration, or dep); dispatch needed zero code (`build_request`'s
non-Anthropic arm already attaches Bearer; `inference_url` derives both flavor
paths). The seeded `claude-code` recipe routes to a vLLM pool with no edit.
The flagship is recorded live (Odin, 2026-07-16): in-sandbox Claude Code →
daemon → vLLM `/v1/messages` on gpt-oss-120b, plus the Pi OpenAI-flavor arm —
PRD `docs/prds/byzantion/vllm-backend.md`.

## `LlamaCppAdapter`: the fourth local engine

`llama.cpp`'s bundled server is the fourth *local* engine, and it earns its
place on **acceleration breadth** rather than on peak throughput: the Vulkan
build reaches GPUs none of the other three do. Intel Arc / Battlemage is the
motivating case — verified live on an Arc Pro B50 (`BMG G21`, 16 GiB), where
it needs only `/dev/dri/renderD128`, runs rootless, and ships its own userspace
driver stack so the host needs no vendor runtime.

Like its peers it is a **flavor-peer, not an OpenAI-only backend**. That claim
is grounded in live probes rather than upstream docs, because it is the one
thing that decides whether Claude Code can reach it at all:

- non-streaming `/v1/messages` returns the genuine Anthropic shape
  (`type: "message"`, `content[].type: "text"`, `stop_reason: "end_turn"`);
- streaming returns the complete Anthropic SSE event set — `message_start`,
  `content_block_start`, `content_block_delta` (`text_delta`),
  `content_block_stop`, `message_delta`, `message_stop`;
- tool calls return `tool_use` content blocks with `stop_reason: "tool_use"`.

Hence both-arm admission plus the direct `flavor_admits_llama_cpp_on_both_flavors`
guard — the same non-compile-checked `matches!` trap that left vLLM silently
unroutable for six phases.

### The response shape, and why the vLLM adapter can't be reused

`GET {origin}/v1/models` returns **two views of the same models in one body**:
an Ollama-style `models[]` array (carrying `capabilities`) *and* an
OpenAI-style `data[]` array whose `meta` block carries the facts:

```json
{"models":[{"model":"/models/qwen.gguf","capabilities":["completion"]}],
 "object":"list",
 "data":[{"id":"/models/qwen.gguf","owned_by":"llamacpp",
          "meta":{"n_ctx":4096,"n_ctx_train":32768,"n_params":630167424,
                  "size":485452288,"ftype":"Q4_K - Medium"}}]}
```

This is neither the plain OpenAI shape nor the plain Ollama one, which is
exactly why `VllmAdapter` (which expects `data[].root` / `parent`) cannot serve
it. `data[]` supplies the facts; `models[]` supplies the generative allow-list,
correlated by id.

### Four per-engine specifics

- **Ids are basenames, never paths.** `id` is the server-side model path
  (`/models/qwen0.5b.gguf`); storing it repeats the leak `VllmAdapter` forbids
  (its `root` is never stored because LoRA roots are host paths). The
  `model_variant_id` is the basename minus `.gguf`. Safe because the server
  ignores the request's `model` field when serving a single model — the only
  deployment v1 claims. A multi-model router deployment is out of scope; the
  revisit trigger is someone running one. The split takes **both** separators
  (`rsplit(['/', '\\'])`, repo-correctness hardening R31): a llama.cpp server
  on the Windows seat reports `C:\Users\<name>\models\M.gguf`, and splitting
  on `/` alone stored the whole path — operator username included — which
  `pool_cross_node_proto` then copied verbatim to every mesh peer.
- **Context is the SERVED window.** `meta` offers `n_ctx` (what this instance
  accepts, set by `-c`) and `n_ctx_train` (what the model was trained for).
  Reporting the latter would promise capacity the running server rejects, so
  `n_ctx` is used — Amendment 07's never-claim-more rule, the same cut that
  gives vLLM `Resident` and LM Studio `Evictable`.
- **Residency is degenerate `Resident`** — one process, one model, held for the
  process lifetime (the vLLM `Pinned` precedent). No load/evict surface, so
  `ensure_loaded` keeps the default no-op and `trigger_bench` stays
  `Unsupported`.
- **Generative filtering is capability-based** — admit only when the correlated
  `capabilities` contains `completion`, so an embedding-only server is skipped.
  Note this is *stronger* than vLLM's registration-scoped narrowing: llama.cpp
  actually publishes capabilities, so the allow-list applies at probe level.
  When no `models[]` row correlates the entry is still admitted — `data[]` is
  authoritative and treating a shape change as "not generative" would blank
  every pool.

The probe attaches `Authorization: Bearer` when a credential is configured
(llama.cpp's optional `--api-key`); a 401 maps to `AdapterError::Unauthorized`
for the reconcile's invalidate → re-resolve → retry-once. Keyless is the
default and the normal loopback posture. Destructive-empty applies: a reachable
server listing nothing is an `Err`, never zero pools.

Everything downstream is reused unchanged (audit kinds stay 51; no IPC tag,
migration, or dep). The one wire addition is the append-only enum value
`BACKEND_KIND_LLAMA_CPP = 5`, inside the proto's documented local-engine range
(1–99).

### A new `BackendKind` value is a FLEET ROLLOUT-ORDERING concern

Append-only is necessary but not sufficient once a pool descriptor can cross a
node boundary. The fleet-view puller (byzantion/4.2) carries `PoolDescriptor`
rows between seats, and `proto_to_backend_kind` maps an unknown enum value to
`Unspecified` — so a seat serving a kind its **consumers** do not yet know has
its pools **dropped at ingest on every poll**, fail-closed and loud:

```
WARN mesh: dropping undecodable view row peer=<name>
     error=invalid pool descriptor encoding: backend_kind UNSPECIFIED
WARN mesh: fleet-view ingest rejected rows peer=<name> views_rejected=0 pools_dropped=1
```

That is the correct behaviour — refusing a descriptor it cannot decode beats
guessing a kind, and the row-level drop keeps the peer's other pools usable.
But it means **`BackendKind` additions inherit the binary-before-config
rollout rule** (`serve_inference` / `serve_coordinator`), for the same reason
in a different place: there the new key was config, here it is a proto enum on
a data-plane descriptor. **Deploy the new binary to every CONSUMER seat before
any seat serves a pool of the new kind.** A serving-only seat is not enough —
it is the puller side that decodes.

Recorded because it is invisible until a fleet actually has a mixed-version
consumer: `Vllm = 3` and `LmStudio = 4` both predate the fleet view, so
`LlamaCpp = 5` is the first value added since it existed, and it surfaced
immediately — frigg (this adapter's build) served its `gpt-oss-20b` pool to a
mac-dev running a pre-adapter binary, which dropped it once per 30 s poll while
presence, the coordinator, and local routing all stayed perfectly healthy
(2026-07-26, epoch 17). Local inference on the serving seat is unaffected; only
cross-node consumption is gated on the consumer's binary.

## The hosted adapters (v1.0/phase-5)

Both hosted adapters are **one authenticated GET** against the provider's
model catalog; both map onto **hosted pool semantics** (below). Their response
structs — like phase-2's — are **allow-unknown** (no `deny_unknown_fields`):
provider catalogs gain fields and capability flags over time, and a new one
must never fail the probe.

### `AnthropicAdapter`

`GET {endpoint}/v1/models` with `x-api-key: <secret>` +
`anthropic-version: 2023-06-01`. The endpoint is the API base WITHOUT a
version suffix (`https://api.anthropic.com`); the adapter appends the path.
The response is cursor-paginated (`has_more` + `last_id` → `after_id`); the
adapter requests the max page size (`limit=1000`) and still follows
continuation pages — the stitch is fixture-proven against live two-page
captures.

**Every non-terminal exit from the follow is an `Err`** (repo-correctness
hardening, R30). A probe that reports a partial catalog is destructive:
`reconcile_one_backend` removes every pool the probe did not name, and its only
no-churn branch is the `!reachable` one. So `has_more: true` with an
absent/empty `last_id` is an INCOMPLETE read rather than a last page; a cursor
that does not advance is refused rather than followed (`PROBE_TIMEOUT` is
per-request, not per-loop, so a fixed cursor would otherwise spin the daemon's
single reconcile task forever); and the follow is capped at `MAX_PAGES = 32`.
An empty stitched catalog is the same fault — the destructive-empty rule the
local adapters already implemented and this one did not.

The facts mapping carries a **grounding-forced revision** (approved at 5.3):
the design notes assumed the catalog reports no context window, but the live
API returns per-model `max_input_tokens` and a `capabilities` tree — so
`context_window` comes from `max_input_tokens` (`0` → `None`) and Vision
modality from `capabilities.image_input.supported`. Cost vectors are zeros:
the model list reports no pricing, and static price tables rot.

### `OpenAiCompatibleAdapter`

`GET {endpoint}/models` with `Authorization: Bearer <secret>` — the catch-all
for the hosted long tail (Cerebras, Groq, Together, …), instances
distinguished by `endpoint_url`. The first registered instance is
**OpenRouter** (`https://openrouter.ai/api/v1`, sovereignty
`HostedAggregator`). The required shape is just `data[] { id }`; on top, the
adapter reads the **optional enrichment** OpenRouter returns and vanilla
providers omit:

| response field | → phase-1 field |
|---|---|
| `context_length` | `model_facts.context_window` |
| `pricing.prompt` / `.completion` (USD-per-token strings) | `cost_vector.{input,output}_usd_per_mtok` (× 1e6) |
| `architecture.modality` | `model_facts.modality` (image → +Vision; unknown → Text, conservatively) |

A vanilla provider (enrichment absent) yields `None` context, zero cost, Text
modality — correct, not a failure. Free-tier OpenRouter models arrive with
genuine zero cost vectors — the first probe-derived cost-aware routing input
(phase-6's consumer). An **empty** `data[]` is an `Err`, not zero pools
(repo-correctness hardening, N2 — the same destructive-empty rule).

The adapter follows no pages, so `has_more: true` is an `Err`: a cut list would
make the reconcile remove every pool it does not name. Absent or `null` reads as
`false`; most providers don't send the field. Any other value fails the parse,
which is an `Err` too. No other sign of more pages is read, so a list that is cut
under another sign still counts as whole.

**Anthropic's address gets two more things.** Where the endpoint's host is
exactly `api.anthropic.com` (`https`, default port), the probe also sends
`anthropic-version: 2023-06-01` and `limit=1000`, and an inference request sends
the version if the client sent none. Every other provider gets the same requests
as before. Register it as `https://api.anthropic.com/v1`, since the adapter asks
for `/models` under the address it is given.

### Hosted pool semantics

- **`PagingPolicy::Hosted`** (proto tag 4, discriminant `"hosted"`,
  Amendment 07): the provider keeps everything resident; nothing is faulted in
  or evicted by anything in this system. Hosted pools' residency is **always
  `Resident`**; hosted backends never emit residency churn, and the probe
  never measures hosted throughput.
- `backend_version` / ceiling: hosted APIs report neither → `None`, and the
  phase-2 `None`-leaves-intact write boundary preserves the register-time
  `None` (verified by test, not assumed — the phase-2 watch-item).
- **`model_filter`** (`BackendConfig.model_filter: Vec<String>`): a
  case-sensitive **prefix** match against `model_variant_id`, applied by the
  **reconcile** before upsert — the adapter stays filter-unaware. Empty = no
  filter. A filtered-out model is indistinguishable from an unserved one, so
  **narrowing the filter removes existing pools on the next pass**
  (`pool.removed`, `probe_unserved`) — correct and documented. Motivation:
  OpenRouter's ~300-model catalog vs a registry designed for tens of pools;
  generic enough for an oMLX operator too.

## Credentials: the daemon-internal resolver (v1.0/5.2)

A hosted backend's `BackendConfig.credential` names a broker credential. The
probe resolves it through
[`CredentialResolver`](../../crates/proxenos-credentials/src/resolver.rs), a
resolve-and-cache layer over `Broker::resolve_for_daemon`:

- **`resolve_for_daemon` is daemon-internal — never reachable from IPC
  dispatch** (a normative invariant). It is the kernel acting as a credential
  consumer (`Requestor::Kernel`), not a session-facing handle path.
- **Plaintext lifetime is bounded and silent**: the secret lives in the
  resolver's `Zeroizing` cache and the short `Option<&Secret>` borrow into
  `probe` — never in a log, error, audit payload, or panic message. Audit
  carries ids, never bytes.
- **`credential.resolved`** (kind 40) fires per store egress — a resolver
  cache MISS — never per probe/hit, so the chain records plaintext leaving the
  store without an advisory drumbeat. Its `consumer` discriminant set
  (`CREDENTIAL_RESOLVE_CONSUMERS`) is append-only.
- **The 401 orchestration**: on `AdapterError::Unauthorized` the reconcile
  invalidates the cache entry, re-resolves once, and retries the probe once —
  a rotated key self-heals within one pass. A *persistently* rejected
  credential is a probe failure like any other.
- **Credential failure IS probe failure**: unresolvable (missing / revoked /
  store fault) or persistently-401 backends record `Unreachable` with a fresh
  `last_probed_at` and a distinguishing log — never an abort, never a new
  reachability state, pools left intact (failure isolation at the backend
  grain).

Relatedly, the broker **never stores a subscription OAuth token**: `enroll`
and `rotate` hard-refuse `sk-ant-oat*` values, pointing at the
`claude-code-subscription` mount-pattern runbook
([harness-recipes.md](harness-recipes.md)).

## The reconcile

`reconcile_pools` is one pass of the keep-current loop. It lists backends
once, takes one grouped `list_pools(include_disabled: true)` snapshot keyed by
backend (so the vanished-model diff is two queries, not N+1), then reconciles
each backend independently. Per backend:

1. **No adapter for its `kind`** → skip, untouched.
2. **Credential named but unresolvable** → the credential-failure path above.
3. **Probe `Err`** (a fault, incl. a persistent 401 after the one retry) →
   log, then `record_backend_probe(id, false, None, None)` and leave the
   pools. Routing the `Err` through the *same* write path guarantees a fresh
   `last_probed_at` even on failure, while the `None` arguments keep the
   last-known version/ceiling.
4. **`reachable: false`** (a clean down) → record the Unreachable transition
   and leave the pools — **down-backend no-churn**. A transient outage must
   not wipe a backend's pools; the routability gate (reachable AND enabled)
   already stops them being served.
5. **`reachable: true`** → record the probe, apply `model_filter`, upsert
   every surviving pool, and **remove the ones that vanished** from the
   backend's live set (`remove_pool`, reason `probe_unserved`), tracked by a
   `(model, serving_variant)` key set. Pool removal happens *only* here, on a
   reachable probe.

The down-vs-fault distinction is the whole reason `ProbeResult.reachable` and
`AdapterError` are different types. **A backend that is simply down is a
normal `Ok(reachable: false)` with empty pools.** **An `Err` is reserved for a
genuine fault** — a response the adapter cannot parse, or a rejected
credential. Critically, a reachable backend whose model list is unreadable or
empty returns `Err`, **never** `Ok(reachable: true)` with no pools: an
empty-but-reachable result would make the reconcile remove *every* pool on the
backend over a single transient blip. Every adapter checks the list as the
backend sent it, before any generative filter: a list of embedding models alone
is a complete answer, and pools it no longer names are removed.

Failure is isolated at the backend grain: a registry/DB error for one backend
is logged, counted in the `ReconcileReport`, and the pass continues. Only an
initial `list_backends` / `list_pools` failure propagates as `Err`.

### The daemon wiring

The pool reconcile is the daemon's **first periodic background task**. It
spawns into the existing `JoinSet` as a `tokio::interval` loop with
`MissedTickBehavior::Delay` and a `select!` on the shutdown cancel token. The
interval is `PROXENOS_POOL_PROBE_INTERVAL` (`--pool-probe-interval-secs`,
default 30s — both hosted probes are one cheap authenticated GET, so the
shared cadence holds). The key trick: **`tokio::interval` fires its first tick
immediately**, so the startup probe is just the loop's first iteration — no
separate startup path, and a slow or down backend can never block daemon boot
(the probe is timeout-bounded and failure-isolated).

## The phase-1 write-surface extension (milestone 2.2)

The only change to closed phase-1 code, and deliberately minimal — **blob-only,
no migration, no new IPC tag, not exposed over the wire**:

- `set_backend_reachability` became **`record_backend_probe(id, reachable,
  backend_version, ceiling)`**. `Some` sets a field; `None` leaves the
  last-known value (so an unreachable probe never clobbers version/ceiling).
  It always stamps `last_probed_at` and preserves the transition-only
  `backend.reachability_changed` audit.
- `last_probed_at = now()` is stamped by the **registry** on every
  probe-driven write, never threaded in from the adapter — forgetting-proof
  for every adapter, present and future.

## Invariants

The rules this subsystem must not break (full text in
[`invariants.md`](invariants.md)):

1. **A probe never faults a model into memory to measure it** (and never
   measures hosted throughput).
2. **A `BackendAdapter` is the only component that talks to a backend's
   endpoint.**
3. **A pool is created only for a generative model, by an allow-list
   `{llm, vlm}`** (oMLX; the hosted catalogs are generative by construction).
4. **A clean down-probe never churns a backend's pools (down-backend
   no-churn).**
5. **`last_probed_at` is stamped by the registry, never threaded from the
   adapter** — including the failure path.
6. **Hosted pools are always `Resident` under `PagingPolicy::Hosted`**; no
   residency churn, no throughput measurement.
7. **`model_filter` is reconcile-applied; filtered-out ⇒ unserved**; adapters
   stay filter-unaware.
8. **Credential failure is probe failure** (`Unreachable` + fresh stamp),
   never an abort; **`resolve_for_daemon` is daemon-internal**;
   **`credential.resolved` fires per store egress**, never per probe; the
   secret never reaches a log/error/audit payload.

One audit kind was added across both phases (**`credential.resolved`**, kind
40, at 5.2); the probes otherwise reuse the phase-1 `backend.*` / `pool.*`
kinds, and advisory residency/throughput writes are deliberately unaudited.

## Testing

Three layers, no live backend required in CI:

- **Unit** (`src/{mlx,anthropic,openai_compatible}.rs`) — the pure mappers:
  oMLX residency branches / generative filter / quant parsing; Anthropic
  pagination stitching + the `max_input_tokens`/`capabilities` mapping;
  OpenRouter enrichment present/absent, pricing × 1e6, modality fallback,
  free-model zero cost.
- **Reconcile** (`tests/reconcile.rs`) — `reconcile_pools` against a real
  tempdir `SqlitePoolRegistry` driven by scripted fake adapters:
  upsert-on-reachable, vanished-model removal, down-backend no-churn,
  the probe-`Err` fresh-stamp path, the no-adapter skip, `model_filter`
  exclusion + narrowing-removes-pools, the 401 → re-resolve → retry-once
  orchestration, persistent-401 → Unreachable-keeps-pools, and
  credential-failure isolation across backends.
- **End-to-end** (`tests/wiremock_e2e.rs` + `tests/hosted_e2e.rs`) — the
  **real** adapters probing `wiremock` servers through `reconcile_pools`
  against a real registry: the full oMLX field mapping over the wire;
  two-pass vanished-model removal; malformed-body → Unreachable-preserves-
  pools; the hosted path end-to-end (credential resolve → pinned auth
  headers → decode → filter → registry) incl. the live-capture two-page
  Anthropic stitch and the 401 recovery over the wire.

Fixtures: [`tests/fixtures/omlx-0.4.2/`](../../crates/proxenos-backends/tests/fixtures/omlx-0.4.2/)
(real unauthenticated captures, model paths neutralized) and
[`tests/fixtures/{anthropic,openrouter}-2026-06-10/`](../../crates/proxenos-backends/tests/fixtures/)
(real authenticated captures, keys redacted; capture commands in each
`README.md` — the Anthropic set includes a genuine continuation page so the
stitch test is not fiction).

## What's deferred

- **Throughput / on-demand benchmarking** → phase-6 (its first consumer).
- **Routing/selection over this data** → phase-6; **the brokered inference
  endpoint** → phase-7.
- **Google / OpenAI-direct adapters** → v1.x (the OpenAI-compatible adapter
  covers OpenAI-shape providers meanwhile); **Lemonade / vLLM** → v1.1 / v1.2.
- **Operator price overrides** — phase-6 decides if it wants a surface;
  probe-derived costs only until then.
- **`backend.version_changed`** — version is recorded but not audited; a
  transition-only kind is a clean append-only future addition.
- **Subscription-token brokering** — never (the `sk-ant-oat*` refusal is
  policy, not a gap).
