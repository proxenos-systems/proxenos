# llama.cpp `/v1/models` capture — 2026-07-26

Captured verbatim from a real `llama.cpp` server (`ghcr.io/ggml-org/llama.cpp:server-vulkan`)
running on an **Intel Arc Pro B50** (`BMG G21`, 16 GiB, `xe` driver, Vulkan
backend) serving `qwen2.5-0.5b-instruct-q4_k_m.gguf`.

The capture exists because the response shape is genuinely surprising and a
hand-written fixture would likely encode the shape we *expected* rather than the
one served: **`/v1/models` returns two views of the same models in one body** —
an Ollama-style `models[]` array (whose fields are mostly empty strings in
practice, but which carries `capabilities`) *and* an OpenAI-style `data[]` array
whose `meta` block carries the facts worth having (`n_ctx`, `n_ctx_train`,
`n_params`, `size`, `ftype`).

Two things the adapter deliberately does with this body, both visible here:

- **`id` is a server-side path** (`/models/qwen0.5b.gguf`). It is used to
  correlate the two arrays and to derive the basename id — it is never stored
  (the vLLM never-store-`root` leak rule).
- **`meta` carries both `n_ctx` (4096) and `n_ctx_train` (32768).** The adapter
  reports the *served* 4096: `n_ctx_train` would promise capacity the running
  server rejects.

The same server was probed for wire-flavor support at capture time (this is what
justifies both-arm `flavor_admits_kind` admission):

- `POST /v1/messages` non-streaming → genuine Anthropic shape
  (`type:"message"`, `content[].type:"text"`, `stop_reason:"end_turn"`)
- `POST /v1/messages` with `"stream":true` → the complete Anthropic SSE event
  set: `message_start`, `content_block_start`, `content_block_delta`
  (`text_delta`), `content_block_stop`, `message_delta`, `message_stop`
- `POST /v1/messages` with `tools` → a `tool_use` content block with
  `stop_reason:"tool_use"`
