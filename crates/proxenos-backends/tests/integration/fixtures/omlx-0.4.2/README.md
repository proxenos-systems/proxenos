<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Copyright 2026 Proxenos Systems PBC -->

# oMLX 0.4.2 probe fixtures

Real, unauthenticated GET captures from a running oMLX **0.4.2** instance
(`jundot/omlx`, Apache-2.0), taken for milestone 2.3's re-verification of the
locked field mapping in `docs/prds/v1.0/phase-2-design-notes.md`. These feed the
adapter unit tests (`src/mlx.rs`) and the milestone-2.5 `wiremock` integration
test.

| File | Endpoint | Role |
|---|---|---|
| `health.json` | `GET /health` | liveness body (the adapter keys on HTTP 2xx, not the body) |
| `openapi-info.json` | `GET /openapi.json` → `.info` | `backend_version` source (`.version == "0.4.2"`) |
| `models-status.warm.json` | `GET /v1/models/status` | the per-model probe target |
| `models-status.second-pass.json` | `GET /v1/models/status` (2nd probe) | a strict subset of the warm capture, for the two-pass vanished-model removal test |

## The second-pass fixture

`models-status.second-pass.json` is **not** a separate live capture — it is a
verbatim 4-of-14 subset of `models-status.warm.json` (the same model objects,
unedited; only the cosmetic top-level counters were adjusted to stay internally
consistent). The `wiremock` integration test serves the warm body on the first
probe and this reduced body on the second, so the reconcile sees eight generative
models *vanish* and must remove their pools. The retained four are
`Qwen3.6-35B-A3B-OptiQ-4bit` (Resident), `Qwen3-Coder-Next-8bit` (PagedOut, llm),
`Qwen3.5-9B-MLX-4bit` (PagedOut, vlm), and `bge-m3-mlx-fp16` (embedding — kept to
prove the generative filter stays consistent across passes; it produces no pool),
so the second pass upserts **3** pools and removes **8**.

## Why this capture spans every residency branch

At capture time the operator had one model **pinned** and one other generative
model **loaded but unpinned**, so the single `models-status.warm.json` exercises
all three oMLX residency states for generative pools in one body — no synthetic
"warm" fixture was needed:

- `Qwen3.6-35B-A3B-OptiQ-4bit` — `loaded:true, pinned:true` → **Resident**
- `gpt-oss-120b-MXFP4-Q8` — `loaded:true, pinned:false` → **Evictable**
- the remaining 9 generative models — `loaded:false` → **PagedOut**

`MarkItDown` is also `loaded:true, pinned:false`, but its `markitdown` type is
removed by the generative filter, so it produces no pool. The `is_loading:true`
transient maps to `PagedOut` as well (covered by a unit test, not observable in a
steady-state capture).

## Why this capture refines the design notes

The live 0.4.2 data widened two things the notes had drawn at 0.4.0, both
absorbed by the adapter's allow-unknown-fields rule:

- **`model_type` vocabulary**: `llm`, `vlm`, `embedding` (singular — the notes
  said "embeddings"), `audio_tts`, and `markitdown` (a builtin doc-converter, new
  at 0.4.2). The generative filter is an **allow-list** `{llm, vlm}`, so the new
  `markitdown`/`embedding` types are skipped without a code change — a deny-list
  would have wrongly admitted `markitdown`.
- **quantization tokens**: real generative ids carry `bf16` and `mxfp4` (e.g.
  `gemma-4-…-bf16`, `gpt-oss-120b-MXFP4-Q8`) beyond the notes' `4bit`/`8bit`/`fp16`.
  `OptiQ` is a vendor marker that co-occurs with the real `-4bit` precision.

## Fidelity

Every field the adapter consumes (`final_ceiling`, and per model `id`, `loaded`,
`is_loading`, `pinned`, `model_type`, `config_model_type`, `max_context_window`)
is **verbatim** from the live capture. The only edit: each `model_path` had its
`/Users/<user>/.omlx/models/` prefix neutralized to `/models/` — `model_path` is
never read by the adapter, and committing the operator's home path / username
serves no purpose.
