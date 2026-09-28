# future/0161 — No Ollama adapter

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. Proxenos has backend adapters for oMLX, LM
> Studio, vLLM, llama.cpp, a generic hosted OpenAI-compatible endpoint, and
> Anthropic. It has none for Ollama, which is the most common local engine
> for the homelab and prosumer operator that fleet routing targets.
> `README.md:553` names Ollama only as a later candidate, and no future item
> tracks it.
> **Note:** Recorded 2026-09-28 from a review of engine coverage, run
> alongside that month's landscape review
> (`docs/architecture/landscape.md`).
> **Trigger:** Any release-scope decision about which engines the first
> public build supports.

## Why it fits cheaply

- **Catalog.** `GET /api/tags` lists the installed models.
- **Residency.** `GET /api/ps` lists the models that are **loaded**, with
  size and VRAM split. That answers residency without faulting a model in,
  which satisfies the probe rule "a probe never faults a model into memory
  to measure it" (invariants §Backends).
- **Inference.** Ollama serves OpenAI-compatible `/v1/chat/completions`, so
  dispatch uses the existing OpenAI-flavor path.
- **Flavor.** `Local`. Unlike LM Studio, vLLM and llama.cpp, Ollama is not
  dual-flavor.

## Rules the adapter inherits (normative, invariants §Backends)

- It follows no redirects.
- Every non-terminal pagination exit is an `Err`. `/api/tags` is not
  paginated, so this needs a test that a truncated body is an `Err`.
- The destructive-empty rules apply. An empty catalog from a pool that was
  previously populated is the same fault as a partial one.
- The adapter is the only component that talks to the endpoint.

## Open questions

- Does `/api/ps` carry enough to set the residency state without a
  heuristic? Its `expires_at` implies a keep-alive model, which the pool
  registry may want to represent.
- The adapter needs a new `BackendKind` variant and `backend_kind_str`
  discriminant. Both are append-only.

## References

- `crates/proxenos-backends/src/lib.rs`
- `crates/proxenos-pools/src/types.rs` (`BackendKind`)
- `docs/architecture/pool-registry.md`
- `future/0031`: Lemonade, the previous "next adapter".
