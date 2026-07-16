# vLLM probe-surface capture — 2026-07-16

Real capture from a live **vLLM 0.25.1** on Odin (RTX PRO 6000 Blackwell,
`docker.io/vllm/vllm-openai:latest` under podman with
`--security-opt=label=disable`, `Qwen/Qwen3-0.6B`,
`--gpu-memory-utilization 0.25`), used by the `VllmAdapter` unit tests
(`crates/proxenos-backends/src/vllm.rs`) and the `vllm_wiremock_e2e` tests.
Three boots; every body is verbatim. This capture supersedes the abridged
bodies quoted in `docs/prds/byzantion/vllm-backend-design-notes.md` "Live
grounding" (same instance class, same shapes — these files carry the full,
un-elided `permission[]` stubs).

Not a fixture file (nothing to store): **`GET /health` → HTTP 200 with a
zero-byte body** (`content-length: 0`) once the engine is live — liveness is
the status code, never a body parse. A dead engine answers 503; a stopped
container refuses the connection.

## Boot 1 — plain (`--model Qwen/Qwen3-0.6B`)

- **`version.json`** — `GET /version` → `{"version":"0.25.1"}`. The only
  production-default endpoint naming the vLLM version (`backend_version`).
- **`models.plain.json`** — `GET /v1/models`, one `ModelCard`: `id` (the
  `model_variant_id`), `root` == `id` for a plain HF-id boot (read only for
  alias dedupe, **never stored**), `parent: null` (a base entry, not a LoRA),
  `max_model_len: 40960` (the `context_window`), `created` (query-time
  timestamp — ignored), `owned_by`/`object`/`permission[]` (OpenAI-legacy
  stubs — ignored).

## Boot 2 — aliases + auth (`--served-model-name vllm-probe-a vllm-probe-b --api-key <test key>`)

- **`models.aliases.json`** — `GET /v1/models` with
  `Authorization: Bearer <key>`: **two entries sharing
  `root:"Qwen/Qwen3-0.6B"`**, both `parent: null` — N alias entries ≠ N loaded
  models. The mapper dedupes by `root` keeping the FIRST alias (vLLM's own
  response convention: the `model` echo names the first alias).
- **`models.unauthorized.json`** — the same GET **keyless** → **HTTP 401**
  `{"error":"Unauthorized"}`. vLLM's `--api-key` guards `/v1`-prefixed routes,
  so the probe must attach `Bearer` when a credential is configured; 401 maps
  to `AdapterError::Unauthorized` (the reconcile's invalidate → re-resolve →
  retry-once path). `/health` and `/version` stayed 200 keyless on the same
  boot.

## Boot 3 — LoRA (`--enable-lora --lora-modules qwen3-test-lora=/lora/qwen3-0.6b-test-lora`)

The one decision-2 row that had rested on upstream source only, now
live-verified:

- **`models.lora.json`** — the base entry (unchanged) plus the adapter entry:
  - `parent: "Qwen/Qwen3-0.6B"` — **non-null is the LoRA discriminator**; the
    adapter is a genuinely dispatchable target and becomes its own pool.
  - `max_model_len: null` — present-but-**null** (the design notes said
    "absent"; same `Option` mapping outcome: `context_window: None`, honest).
  - `root: "/lora/qwen3-0.6b-test-lora"` — **the serving host's filesystem
    path**, exactly why `root` is never stored as a pool fact. Adapter roots
    are distinct paths, so the alias dedupe-by-`root` needs no LoRA carve-out.

The adapter artifact was a tiny untrained peft LoRA (r=8, `q_proj`/`v_proj`)
generated inside the vllm-openai container (`pip install peft`, then
`get_peft_model(...).save_pretrained(...)` against the cached base model) —
the listing shape is training-independent. Retained on Odin at
`~/vllm-lora-cap/qwen3-0.6b-test-lora`.

Re-capture against a live instance if vLLM's `/v1/models` shape changes (the
`omlx-0.4.2` / `lmstudio-2026-06-20` fixture discipline).
