# vLLM backend design notes (locked)

> **Status:** Locked. The contract + decision record for
> [`vllm-backend.md`](vllm-backend.md). Adds vLLM as the third *local* engine
> (after oMLX and LM Studio) — the first CUDA-class GPU server backend. Each
> decision is grounded against the as-built tree and vLLM's current documented
> API (researched 2026-07-16 against vLLM 0.25.1 docs + source; the field
> shapes below carry live-capture provenance from a real instance — see
> "Live grounding"). The executor still re-grounds at implementation time (the
> oMLX/LM-Studio fixture discipline).
> **Date:** 2026-07-16
>
> **Track/versioning note (founder's call, 2026-07-16):** filed under the
> **byzantion arc** as a **patch-scoped item, not a phase** — it closes at the
> next patch (e.g. `0.19.1`), never a minor (phase closes own the minors;
> feature-bearing-patch precedent: `0.10.5` interactive-broker recipe,
> `0.18.1` fix batch). The v1.0 README's `v1.2/phase-1` +
> `proxenos-backend-vllm`-separate-crate sketch is superseded (update that
> section at close); `docs/naming.md` reserves `vX.Y` for SemVer releases and
> the phase-9-established in-crate adapter pattern replaced the
> crate-per-engine idea.

## The two facts that make this clean

1. **vLLM is a flavor-peer to oMLX and LM Studio, not an OpenAI-only
   backend — as of v0.11.1 (2025-11).** vLLM core ships a native
   **Anthropic-compatible `/v1/messages`** endpoint (plus
   `/v1/messages/count_tokens`), served **by default** on the same
   `vllm serve` server as the OpenAI endpoints, no flag (PR #22627 introduced
   it; PR #27882 integrated it into the default server as an adapter over the
   chat path, streaming in Anthropic's own SSE event vocabulary; the docs
   carry a dedicated "Claude Code" integration page). So Claude Code reaches
   vLLM with **no translation**, the phase-7 cross-flavor-translation deferral
   *stays deferred*, and the founding flagship (in-sandbox Claude Code →
   daemon → local model) extends to the CUDA GPU class. **This supersedes the
   in-repo expectation**: `flavor_admits_kind`'s comment ("the v1.x
   vLLM/Lemonade backends will extend the OpenAI-compatible arm") predates
   vLLM 0.11.1 — the comment is corrected in this work.
2. **vLLM's probe surface is the oMLX three-call shape with a simpler
   mapping.** `GET /health` (200 empty body when live, 503 on a dead engine)
   is a real liveness endpoint; `GET /version` returns
   `{"version": "<semver>"}` (the only production-default endpoint naming the
   vLLM version); `GET /v1/models` lists the served model with the vLLM
   extension field **`max_model_len`** (the engine's effective context
   ceiling). What the listing does NOT carry shapes the decisions below: no
   quantization (dev-mode-only `/server_info`), no vision/modality/task field,
   no per-model state — which is fine, because under vLLM's pinned lifecycle
   there is no state to track (fact 2 of decision 3).

## Decision 1 — Activate the reserved `BackendKind::Vllm` (Local, dual-flavor)

`BackendKind::Vllm` has existed since v1.0/phase-1 (proto
`BACKEND_KIND_VLLM = 3`, codec + audit discriminant `"vllm"` wired and
round-trip-tested) — this work activates it; **zero wire change**. The
LM-Studio decision-1 axes replay with one twist each:

- **Sovereignty:** `SovereigntyClass::Local` — a GPU box on the operator's LAN
  is local inference; putting it behind the fail-closed `allow_hosted` gate
  would sever Claude Code from the flagship GPU engine.
- **Flavor:** **both** `flavor_admits_kind` arms (fact 1). The membership is a
  `matches!` allow-list, NOT compile-checked — `Vllm` is fully wired
  everywhere else and admitted nowhere, i.e. **silently unroutable today**
  (the exact trap the phase-9 guard test exists for). A direct
  `flavor_admits_vllm_on_both_flavors` test pins both arms.
- **Probe surface:** the OpenAI `/v1/models` + the operational `/health` +
  `/version` endpoints (decision 2) — different from both oMLX (`/v1/models/
  status`) and LM Studio (`/api/v1/models`). Own adapter.
- **Residency:** no dynamic state at all — `PagingPolicy::Pinned` (decision
  3), unlike `DemandPaged` oMLX/LM Studio and unlike always-`Resident` Hosted.

The reconcile already anticipates the missing piece: the no-adapter skip
comment in `reconcile.rs` names "a vLLM backend in a v1 build that only ships
the oMLX adapter" verbatim.

## Decision 2 — Probe the OpenAI surface + the operational endpoints, normalize to existing pool facts

A new `VllmAdapter` (`crates/proxenos-backends/src/vllm.rs` — the phase-9
in-crate precedent, zero new deps) mirrors `MlxAdapter`'s three-call shape via
the shared `origin()` helper:

| GET | Drives | Failure behavior |
|---|---|---|
| `{origin}/health` | `reachable` (2xx; body is empty by design) | connection failure → clean `reachable: false` (down-backend no-churn) |
| `{origin}/version` → `.version` | `backend_version` | best-effort; missing/garbled → `None`, never `Err` (the oMLX `openapi.json` idiom) |
| `{origin}/v1/models` | the pool list | **mandatory once live**: non-2xx or unparseable → `Err` (the destructive-empty rule); 401 → `Unauthorized` (decision 5) |

Normalization (fields per the live capture + `ModelCard` source):

| vLLM `/v1/models` field | Proxenos pool fact |
|---|---|
| `id` | **`model_variant_id`** — exactly what both dispatch flavors accept as `model` (an alias or a LoRA name) |
| `max_model_len` | `context_window` (`>0` filter; **absent on LoRA entries → `None`**, honest) |
| `root` | **never stored** (it can leak the serving host's filesystem path — the `endpoint_url`-stays-node-local posture); used only to **dedupe aliases** (below) |
| `parent` | the **LoRA discriminator**: `null` → base entry; non-null → adapter entry (kept as its own pool — a genuinely dispatchable target) |
| `created` | **ignored** — vLLM generates it at query time (it is not a load timestamp) |
| `owned_by`, `object`, `permission[]` | ignored (OpenAI-legacy stubs) |
| *(no quantization field)* | `quantization` via the **hoisted oMLX id-token parse** over HF-style ids (`-AWQ`, `-GPTQ`, `FP8`, `-bf16`, …): the token must literally appear, unrecognized → `None`, never a guess. (vLLM exposes quantization over HTTP only on the dev-mode `/server_info` — not a production probe target.) The hoist is legal now: `vllm.rs` is the parser's **second user** (the no-premature-abstraction rule satisfied, the `origin()` precedent). |
| *(no type/task/modality field)* | modality **`Text` only** (recorded limitation — a vision-capable model on vLLM is not routable for Vision requests until the listing exposes capability facts); `total_params`/`family` `None` → pools arrive **unclassified** and graduate via the operator override table, same as every adapter today |

**Alias dedupe (`--served-model-name A B`):** every alias is its own
`/v1/models` entry sharing `root` — N entries ≠ N loaded models. Dedupe by
`root`, keep the **first** alias (vLLM's own response convention: the `model`
echo uses the first alias). Skipped aliases are recorded at debug level, not
as pools.

**The generative-filter gap (invariant tension, stated here deliberately):**
the listing carries **no type/task field**, so the phase-2 generative
allow-list `{llm, vlm}` is *unapplicable at probe level* — an
embedding/pooling-serving vLLM is indistinguishable from a generative one in
`/v1/models`. The reconciliation: **the generative assertion moves to
registration scope** — the operator registers a generation-serving vLLM (one
model per process makes this a per-instance fact the operator knows at
registration time), and a mis-registered embedding server fails generation
dispatch cleanly before first byte → the phase-7 chain fails over. This is a
narrowing of the allow-list rule's *mechanism*, not its intent (nothing is
wrongly admitted as a stronger fact; the pool is exactly as generative as the
registration claim), and it is recorded in the PRD's normative-invariants
section rather than silently weakened.

**Empty-but-parseable list → `Err`.** Under `Pinned` (one model per process,
always present) an empty `data[]` is structurally impossible on a healthy
server — treat it as an anomaly (`Err`, pools preserved via the
adapter-`Err`-is-down-for-churn rule), never as "remove every pool."

## Decision 3 — Residency: `Pinned`, every listed model `Resident`

`PagingPolicy::Pinned`'s doc has named this backend since v1.0/phase-1: *"One
model per process, no fault-in, no eviction (vLLM). Pools are only ever
`Residency::Resident` or `Residency::NotServed`."* The adapter's mapping is
the degenerate (and honest) case: **every listed model → `Resident`** — the
process holds its weights for its lifetime; there is no JIT, no eviction, no
pin flag to interrogate. `NotServed` is the registry's business (a vanished
model is *removed* by reconcile, `probe_unserved`, like every backend), never
an adapter output. No `Evictable`/`PagedOut` ever — emitting them for a
`Pinned` backend would claim dynamics the engine doesn't have (the same
Amendment-07 honesty that reserved `Resident` for LM Studio cuts the other way
here). `ensure_loaded` keeps the **default no-op** — there is nothing to load.

Registration pairs the policy with
**`ConcurrencyProfile::SerializesWithQueue { depth ≥ 1 }`** — its doc names
"vLLM continuous batching" verbatim — an operator-supplied registration fact,
not an adapter output. Routing performs **no memory admission** (the recorded
invariant): vLLM's own scheduler/admission control is authoritative, exactly
the posture the engine's strict GPU-memory management wants.

## Decision 4 — Inference dispatch is unchanged; two recorded caveats

Both flavors pass through **byte-for-byte** — `flavor_admits_kind` admitting
`Vllm` on both arms is the whole of it. `inference_url` already derives
`{origin}/v1/messages` and `{origin}/v1/chat/completions` from the stored
`/v1`-suffixed `endpoint_url` (the four-site convention); the model rewrite
stays the only body mutation; the sandbox transport, broker channel, and
egress posture are untouched. The seeded `claude-code` recipe routes to a vLLM
pool with no edit (`proxenos/default` → `AliasTarget::Any`).

Recorded caveats (operator guidance + risk rows, **not** probe/dispatch
logic):

- **Version floor:** the Anthropic flavor needs **vLLM ≥ 0.11.1**. No
  probe-time version gate (current releases are ~14 minors past the floor;
  `/version` is recorded as a pool fact for forensics — parse it numerically
  if ever needed, never enumerate versions: vLLM ships a minor every 2–3
  weeks).
- **Tool use over `/v1/messages` rides vLLM's OpenAI tool-parser machinery**:
  Claude Code needs the server launched with `--enable-auto-tool-choice
  --tool-call-parser <model-appropriate parser>` (vLLM's own Claude Code
  integration page says the same). A launch-flag matter, not a Proxenos one.
- **The opt-in Rust frontend lacks `/v1/messages`** (`VLLM_USE_RUST_FRONTEND=1`,
  default **off**; upstream RFC #47753 tracks parity). An operator running it
  gets a 404 on the Anthropic flavor — the before-first-byte failover covers
  the instance-level gap; the runbook names the env var.
- **Anthropic-surface churn is real**: Claude Code CLI ≥ 2.1.154 briefly broke
  vLLM's `/v1/messages` role validation (upstream #44000); thinking blocks are
  modeled in vLLM's protocol but historically not emitted (#29915). The live
  flagship pins the Claude Code version it ran against.

## Decision 5 — Credentials: optional Bearer; the probe attaches it

vLLM's `--api-key` (or `VLLM_API_KEY`) is **`Authorization: Bearer`**,
guarding the `/v1`/`/v2`/`/inference` prefixes — so **`/v1/models` requires
the key when auth is on**, while `/health` and `/version` stay open. The
credential is therefore **optional** (keyless default, the LM Studio shape)
with one delta: **the probe itself attaches `Bearer` when a credential is
configured** (LM Studio's probe ignores its credential; the in-crate wire
precedent is `OpenAiCompatibleAdapter` + `MlxAdapter::trigger_bench`). A 401
on `/v1/models` maps to `AdapterError::Unauthorized`, which makes vLLM the
**first local adapter to exercise the reconcile's
401 → invalidate → re-resolve → retry-once path** (a hosted-only path until
now — worth a wiremock case). Inference auth flows through the existing
bind-time resolver narrowing; consumer set unchanged; no new credential code.

## Decision 6 — Calibration: typed `Unsupported`; `future/0027` already names the portable path

No bench endpoint; `trigger_bench` inherits the default typed `Unsupported`
(the LM Studio/hosted precedent) — `PreferFastest` stays data-free for vLLM
pools. The follow-up is **already filed**: `docs/future/0027` (recorded at
phase-9) sketches the generic synthetic calibrator — a fixed-prompt
completion reading returned tok/s — and vLLM strengthens its case (0.25.0
added a per-request `metrics` field on chat/completions responses). Nothing
new to file; this work just adds one more backend the calibrator would
retrofit.

## Decision 7 — The generalization seam holds at the third engine

The per-backend surface stays exactly the four specifics phase-9 named: (a)
probe endpoint + response shape, (b) residency derivation, (c) flavor support,
(d) calibration. vLLM is the first engine whose (b) is the *degenerate*
mapping — evidence the seam is right-sized, not evidence it can shrink.
Everything downstream (routing, endpoint, panes, audit) stays backend-generic;
audit kinds stay **51**; no IPC tag, proto, or migration change
(`BACKEND_KIND_VLLM = 3` has been on the wire since v1.0/phase-1). The one
comment correction: `flavor_admits_kind`'s "will extend the OpenAI-compatible
arm" note is rewritten to match the dual-flavor reality (fact 1). Update the
`landscape.md` dual-flavor-consolidation entry: vLLM joining the
OpenAI+Anthropic dual-surface club is further confirmation of the trend the
LM Studio entry recorded.

## Decision 8 — Minimal UI delta: a kind label, no detect-and-offer

The backend/pool panes already render any backend; the delta is the `vllm`
kind label rendering correctly — no new panes. **No onboarding
detect-and-offer** (deliberate divergence from the oMLX/LM Studio flow):
those are desktop engines that plausibly run beside the app; vLLM is a
server-class engine that typically runs on a GPU box across the LAN, and
probing `localhost:8000` from the app would mostly find other people's dev
servers. Registration is the explicit `backend register --kind vllm
--endpoint http://<host>:8000/v1` path (the test-client CLI already parses
`vllm` — verify at implementation). Engine management stays out: `vllm serve`
owns the engine lifecycle; the app never starts/stops/loads anything
(the oMLX tenets, per-engine).

## Decision 9 — Live-prove on Odin; the flagship pairing

The live proof runs on **Odin** (the Linux/CUDA devbox — RTX PRO 6000, the
fleet's GPU seat): in-sandbox **Claude Code → daemon → vLLM `/v1/messages`**
with `route.decided` sandbox attribution and the unedited `proxenos/default`
alias, plus an **OpenAI-flavor arm** (Pi or OpenCode, the v1.0/phase-11
brokered recipes) exercising `/v1/chat/completions` — the phase-9 pairing.
Env-gated (`PROXENOS_LIVE_*` idiom, vLLM-reachability skip). One operational
gotcha the runbook must carry: vLLM defaults to `--gpu-memory-utilization
0.9` — co-residency with LM Studio's models on the same GPU requires an
explicit low fraction (the capture below used `0.25`). Anything device-bound
that doesn't land in-phase is named honestly in the close text and becomes
the next hard gate (the standing rule).

## Live grounding (2026-07-16)

Captured against a real **vLLM 0.25.1** on Odin (RTX PRO 6000 Blackwell,
`docker.io/vllm/vllm-openai:latest` under podman, `Qwen/Qwen3-0.6B`,
`--gpu-memory-utilization 0.25`; two boots — plain, then
`--served-model-name vllm-probe-a vllm-probe-b --api-key <test key>`). The
researched shapes in decisions 2/4/5 all held; verbatim bodies:

- **`GET /health`** → `HTTP 200`, **zero-byte body** (fact 2 confirmed).
- **`GET /version`** → `{"version":"0.25.1"}`.
- **`GET /v1/models`** (plain boot) — the exact `ModelCard` shape decision 2
  maps:

  ```json
  {"object":"list","data":[{"id":"Qwen/Qwen3-0.6B","object":"model",
    "created":1784229566,"owned_by":"vllm","root":"Qwen/Qwen3-0.6B",
    "parent":null,"max_model_len":40960,"permission":[{"id":"modelperm-…",
    "allow_sampling":true,"…":"…"}]}]}
  ```

- **`POST /v1/messages`** (keyless smoke) → a real Anthropic-shape body on the
  default server, no flag:

  ```json
  {"id":"chatcmpl-8a11943d0b8e741b","type":"message","role":"assistant",
   "content":[{"type":"text","text":"<think>\nOkay, the user wants…"}],
   "model":"Qwen/Qwen3-0.6B","stop_reason":"max_tokens",
   "usage":{"input_tokens":17,"output_tokens":32}}
  ```

  Note the **`chatcmpl-*` id prefix** (not `msg_*` — LM Studio returns real
  `msg_*` ids): cosmetic evidence of the adapter-over-chat implementation
  (PR #27882), harmless under byte pass-through, recorded so nobody reads it
  as a broken flavor. `POST /v1/messages/count_tokens` also live on 0.25.1
  (`{"input_tokens":9,"context_management":{…}}`) — the researched
  which-release-did-count_tokens-land question is moot at our floor.
- **Alias arms** (`--served-model-name vllm-probe-a vllm-probe-b`):
  `/v1/models` returns **two entries sharing `root:"Qwen/Qwen3-0.6B"`**, both
  `parent:null` — the decision-2 dedupe-by-`root` design confirmed. And the
  first-alias convention is real: a `/v1/messages` request for
  `"model":"vllm-probe-b"` answered with `"model":"vllm-probe-a"` in the body.
  **Dispatch implication, recorded:** the response's `model` echo may name a
  *different alias* than the one the router selected and rewrote in —
  attribution reads our own rewrite (`route.decided`), never the response
  echo, so this is a non-event for Proxenos; noted so the live-flagship
  transcript reader isn't surprised.
- **Auth arms** (`--api-key` set): `/health` and `/version` stay **200
  keyless**; `/v1/models` keyless → **`HTTP 401` `{"error":"Unauthorized"}`**;
  `Authorization: Bearer <key>` → 200. Decision 5's probe-attaches-Bearer
  shape confirmed end-to-end.
- **`GET /load`** → `HTTP 200` `{"server_load":0}` **with the tracking flag
  OFF** — settles the researched unknown (the route is always registered, not
  404-when-unflagged). Still not a probe target (no pool fact it drives).
- **`/v1/chat/completions`** carries `"metrics":null` (the 0.25.0 per-request
  metrics field — the `future/0027` strengthener) and
  `"system_fingerprint":"vllm-0.25.1-09cffdea"` (a second version source;
  `/version` remains the probe's — it needs no inference call).
- **The LoRA arm — captured live at M1 (2026-07-16), decision 2 CONFIRMED**
  (a real `--enable-lora --lora-modules` boot against 0.25.1 on Odin; body in
  `crates/proxenos-backends/tests/integration/fixtures/vllm-2026-07-16/models.lora.json`):
  the adapter entry carries `parent:"Qwen/Qwen3-0.6B"` (non-null — the
  discriminator holds) and `root:"/lora/qwen3-0.6b-test-lora"` — the serving
  host's **filesystem path**, confirming both the never-store-`root` posture
  and that the alias dedupe-by-`root` needs no LoRA carve-out (adapter roots
  are distinct paths). One as-built precision: `max_model_len` is
  present-but-**`null`** on the LoRA entry, not absent — the mapping outcome
  (`context_window: None`) is unchanged.

Operational notes for the M1 fixture capture + M3 flagship on Odin (all hit
this session): podman + CDI needs **`--security-opt=label=disable`** on
Fedora Atomic (SELinux blocks the injected NVIDIA devices — the symptom is
`Can't initialize NVML` → `RuntimeError: Failed to infer device type` at
boot); the image is `docker.io/vllm/vllm-openai:latest` (18.8 GB, pulled +
retained on Odin, HF cache mounted at `~/.cache/huggingface`); cold boot to
`/health` 200 is ~2 min for the 0.6B model. GPU co-residency with LM Studio
worked at `--gpu-memory-utilization 0.25` with LM Studio's models idle —
re-check headroom when gpt-oss-120b is resident.

## Amendments / as-built corrections

- **2026-07-16 (M3, amends the decision-4 churn caveat):** "thinking blocks
  are modeled but historically not emitted (#29915)" is superseded for
  harmony-format models — the recorded flagship's engine (gpt-oss-120b on
  0.25.1) DOES emit `{"type":"thinking","thinking":…,"signature":…}` content
  blocks on `/v1/messages`. A non-event under byte pass-through (the client
  owns the vocabulary), recorded so a transcript reader isn't surprised.
- No other corrections: the M1 fixture capture and the M3 live flagship both
  matched the decisions as written (the LoRA `max_model_len` null-vs-absent
  precision is recorded inline in "Live grounding").
