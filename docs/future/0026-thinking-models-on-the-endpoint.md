# future/0026 — Thinking/reasoning models on the inference endpoint

> **Status:** Open
> **Kind:** design-input
> **Severity:** low
> **Blocking:** Not blocking; output-quality/operability consideration for
> self-hosted reasoning models. The v1.0 endpoint is unaffected with
> non-thinking models or structured-reasoning backends; the gap is
> backend-side. No Proxenos change intended.
> **Note:** Documented; **no Proxenos change intended**. The clean paths
> already exist (below); the gap is purely backend-side, so this records the
> reasoning so a future session does not re-derive it — or "fix" it in the
> wrong layer. Output-quality + operability consideration for self-hosted
> reasoning models; not a correctness or security defect. The v1.0 endpoint is
> unaffected with non-thinking models, or with any backend that emits
> structured reasoning.

## Observation

A local "thinking"/"reasoning" model can emit its chain-of-thought (CoT) alongside
its answer. Whether that is separable depends entirely on the **backend's response
format** — not on Proxenos:

- **Structured** — the backend puts reasoning in the API's dedicated field:
  Anthropic `/v1/messages` `thinking`-type content blocks, or OpenAI
  `/v1/chat/completions` `reasoning_content`, separate from the answer's `text` /
  `content`. Cleanly separable downstream.
- **Inline plain text** — the backend folds the CoT into the answer text itself
  (e.g. a leading `Thinking process: 1. Analyze…`). **Not** separable: no delimiter,
  no structured field.

## Why Proxenos does not (and must not) strip it

The endpoint forwards body/content **verbatim** — the model-id rewrite is the only
body mutation, both directions (`endpoint.md`). That invariant is load-bearing: the
broker must not entangle itself with per-model, per-backend output quirks, and
stripping content would break the verbatim contract for every consumer. So the
**structured** form is already handled end-to-end *without Proxenos doing anything*
— the `thinking` / `reasoning_content` field passes through and the client keeps the
answer field. The **inline plain-text** form cannot be recovered by anyone
downstream, Proxenos included.

## Guidance

- For the endpoint, **non-thinking instruct models give the cleanest output** by
  default.
- A thinking model is fine **iff** its backend emits reasoning in the structured
  field (Proxenos passes it verbatim; the client drops it) **or** the backend
  disables thinking for that model.
- The fix for an inline-CoT model is **at the backend** — emit structured reasoning,
  or disable thinking — never in Proxenos.
- This is **backend-neutral**: it applies to any local reasoning backend equally
  (the v1.0 oMLX adapter and the planned Lemonade / vLLM / WASM backends alike). The
  control surface — a request flag, a server setting, the response schema — belongs
  to the backend and its `BackendAdapter`.

## Client-side safety net (informational)

A client cannot reconstruct an inline CoT, but it can **flag** one. The
`tools/offload` CLI strips `<think>…</think>` tags and warns when an answer still
looks like leaked CoT, so a "thinking re-enabled" regression is loud rather than
silent. That is a client convenience, not endpoint behavior.

## If a first-class control is ever wanted (not planned)

A Proxenos-level "reasoning policy" could exist without violating the verbatim
invariant: a per-pool capability bit (*emits structured reasoning* /
*thinking-controllable*) plus a request hint forwarded to the adapter, so routing
could prefer clean-output pools for endpoint traffic. It stays **adapter-mediated**
— each `BackendAdapter` maps the hint to its own backend's mechanism — and never
becomes content mutation in the broker.
