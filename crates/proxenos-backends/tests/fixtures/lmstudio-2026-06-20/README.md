# LM Studio `/api/v1/models` capture — 2026-06-20

Real capture from a live LM Studio instance (the native REST API at
`GET http://localhost:1234/api/v1/models`), unauthenticated, used by the
`LmStudioAdapter` unit tests (`crates/proxenos-backends/src/lmstudio.rs`).

`models.warm.json` is the verbatim response body, capturing the full field shape
the adapter keys on, plus the residency states the mapper must distinguish:

- **`qwen/qwen3.6-35b-a3b`** — `type: llm`, **`loaded_instances` non-empty** →
  `Residency::Evictable`. `quantization` is an **object** (`{name:"4bit",
  bits_per_weight}`); `capabilities.vision == true` → `[Text, Vision]`; the bare
  `key` is the `model_variant_id`; `selected_variant` (`…@4bit`) is the
  `serving_variant`; `max_context_length` 262144 is the `context_window`.
- **`google/gemma-4-e2b` / `google/gemma-4-e4b`** — `type: llm`,
  **`loaded_instances` empty** → `Residency::PagedOut`.
- **`text-embedding-nomic-embed-text-v1.5`** — `type: embedding` → **skipped**
  (the generative-only allow-list). Note it **lacks** `capabilities`,
  `variants`, and `selected_variant` — which is why every field but `key` is
  `Option` / `#[serde(default)]` in the adapter's deserialize structs.

So 3 generative pools (all `llm`; one Evictable, two PagedOut) and 1 skipped
embedding.

## Why these field shapes (vs the design notes)

The phase-9 design notes (decisions 2 & 3) described LM Studio's older `/api/v0`
shape (a flat `state` string, a string `quantization`, a `type: vlm`, a
`capabilities` array). The native API was promoted `/api/v0`→`/api/v1` at LM
Studio 0.4.0, and the v1 shape differs: residency comes from `loaded_instances`,
`quantization` is an object (`.name`), `type` is `llm`/`embedding` (vision is
`capabilities.vision`), and the model id is `key`. The adapter + this fixture
track the live `/api/v1` shape; the design-notes amendment records the
correction. Re-capture against a live instance if LM Studio's REST shape changes
(the oMLX `omlx-0.4.2/` fixture discipline).
