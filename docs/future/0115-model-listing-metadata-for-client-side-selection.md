# future/0115 — per-id metadata on `/v1/models` for client-side model selection (evaluated, shelved)

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking; no Proxenos change intended until a trigger
> below fires. Evaluated 2026-09-15 as the follow-up to PR #317 (offload's
> `offload.models` picks models by name): a `proxenos` object on each
> `/v1/models` entry feeding attribute selectors in `tools/offload`. Shelved
> by the operator — the code is small, but a key on the OpenAI-shaped listing
> is permanent once a client reads it, the only consumer was one dogfood tool,
> and an engine-kind field moves selection out of the router. Records the
> traps a future design must honor and the triggers that reopen it.
> **Related:** [ADR 0018](../decisions/0018-cross-node-model-namespace.md)
> (the namespace and the listing), [`future/0026`](0026-thinking-models-on-the-endpoint.md)
> (per-model request knobs), [`future/0027`](0027-generic-synthetic-throughput-calibration.md)
> (GPU throughput), [`future/0033`](0033-federation-routing-capability-performance.md)
> §5 (local-preferred), [`future/0041`](0041-phone-app-packaging-and-third-party-surfacing.md)
> (the listing's external exposure), `tools/offload/README.md` ("What it can't see").

## What was proposed

`GET /v1/models` entries carry `{id, object, owned_by}` only, so offload
selects by name: a model on a seat or backend that no line or glob names is
never tried, several glob matches run in list order, and a glob cannot tell a
remote GPU model from a local one. The proposal gave each non-alias entry an
optional `proxenos` object — `context_window_min`, `kinds`, `local`, `fleet`,
`family`, `throughput_tok_s` — plus `kind=` / `ctx>=input` selectors in
`offload.models`. Verification against the tree narrowed it to two keys before
it was shelved: `backend_kind` (emitted only when every eligible pool shares
one engine kind) and `context_window_min` (absent when any window is unknown).

## Why it was shelved

- **Offload's gaps close without it.** vLLM units are named `*-vllm` at the
  seat, so the glob picks up a new one; a context overflow hands over after one
  quick refusal; a seat whose ids follow no convention takes one line in
  `offload.models` — and whether it belongs there is a measurement, not an
  attribute. frigg's llama.cpp `gpt-oss-20b`, which a `kind=llama_cpp`
  selector would have pulled in ahead of the Mac floor, measured slower on large
  inputs (132 s vs 71 s on a 23.6K-token diff) and scored lower on every task
  (2026-09-15), so it stays out of the defaults.
- **An engine-kind field moves selection out of the router.** It teaches
  clients to route around routing, with the kind standing in for speed, where
  the architecture puts selection in the router: aliases are the stable,
  operator-owned surface (ADR 0018 item 3), and the Pi recipe deliberately
  mirrors the endpoint's own list rather than re-deriving routing policy
  (`docs/architecture/harness-recipes.md`).
- **The commitment outweighs the consumer.** Roughly a hundred lines of Rust,
  but a key on the listing freezes on the first external read (ADR 0018's
  quasi-freeze), plus an ADR amending ADR 0018 item 4, an invariant edit, and a
  second place that must track routing's hard filters — for one dogfood tool.
- **"Use the faster endpoint" cannot be answered client-side today.** Only
  oMLX pools carry measured throughput (trap 6).

## Traps a future design must honor (verified at `42da7048`)

1. **Hosted pools are listed but unreachable by exact id.**
   `list_routable_pools` includes them, while exact-model resolution forces
   `allow_hosted=false` and the stage-7 hosted gate drops non-`Local`
   sovereignty (`crates/proxenos-routing/src/engine.rs`). Metadata over every
   listed pool describes candidates a request can never land on.
2. **The listing is not the routing view.** `/v1/models` reads raw fleet
   slices (`crates/proxenos-endpoint/src/models.rs`); routing merges them with
   `merge_fleet`, which refuses colliding backend views and pool ids
   (`crates/proxenos-routing/src/snapshot.rs`). Metadata over raw slices can
   attach a peer's pool to the wrong backend. Merging in the listing is the
   fix, but `merge_fleet`'s refusals are `#[must_use]` and the merge-refusal
   invariant has callers fold them per routing decision — the invariant would
   have to say a listing merges without folding.
3. **Never compute it through `decide()`.** Every `decide()` emits
   `route.decided` (`docs/architecture/invariants.md`, Routing), so a listing
   would append a row per id per call.
4. **Presence cuts both ways.** An absent peer's slice stays listed (slices are
   never deleted on presence loss). Metadata that counts it names an engine a
   request cannot reach now; metadata that skips it turns the object's presence
   into a free presence signal (observable today by sending one request).
5. **Flavor.** A `Local` `openai_compatible` pool is OpenAI-flavor only
   (`flavor_admits_kind`), so per-id metadata must hold for both API flavors or
   be omitted.
6. **The facts are thin.** `family` is populated only by oMLX, as raw HF
   `model_type` strings (`qwen3_5_moe`, `gpt_oss`). `effective_throughput` is
   written only by oMLX calibration — f32 decode tok/s at concurrency 1, with
   no measured-at time — so ranking on it puts the Mac floor above every
   unmeasured GPU unit. `Pool.acceleration` is MTP state, not hardware: no
   field says "GPU".
7. **"local" has three disagreeing signals**: sovereignty (fleet pools are
   `Local` too), `is_local_engine()`, and structural origin. Only origin is
   sound, and origin is exactly the topology ADR 0018 item 5 keeps out.
8. **Context windows mean different things per engine.** LM Studio reports the
   model's maximum, not the loaded instance's; vLLM's `max_model_len` bounds
   prompt plus output and is null on LoRA entries; llama.cpp's `n_ctx` may be a
   total across `--parallel` slots.
9. **Flag-off byte identity.** `models_union_is_flag_gated_and_dedups_by_exact_string`
   asserts the flag-off body equals a present-but-empty fleet view byte for
   byte, so no key may depend on the fleet flag.
10. **Consumers.** Pi's generator (`PI_MODELS_JS`) reads ids only and silently
    falls back to one model on any non-2xx, so a new read that can fail must
    degrade rather than 500; `tools/selfhost/selfhost status` greps `"id":"…"`
    out of the raw body.
11. **The external door is not proxd's listing yet.** The mesh inference plane
    enters serve-core directly, not the router, so a phone adapter
    (`future/0041`) reading fleet models needs its own list source; what it
    re-serves to third parties is its own decision.
12. **Governance precedent.** A decision change to a closed-phase ADR has
    landed as a new ADR carrying `Amends:`, with an `Amended by:` marker in the
    old one (ADRs 0010→0009, 0027→0026, 0028→0012).

## Triggers

- **A harness recipe needs per-model context windows** (a generated Pi or
  OpenCode model config): ship `context_window_min` alone — the smallest
  backend-reported window over the pools an exact-id request is eligible for,
  absent when any is unknown — with that recipe as the acceptance consumer and
  an ADR amending ADR 0018 item 4.
  - *Recorded case, 2026-09: the `hermes` recipe.* Hermes budgets its context
    from the window and refuses one under 64K. With no metadata on the listing,
    the recipe claims a fixed `context_length: 131072`. That claim is right
    only for a model whose window is at least that large; a smaller one
    overflows mid-task instead of being refused
    ([`harness-recipes.md`](../architecture/harness-recipes.md) §Hermes). It
    suffices for the demo's pinned model, so no change is made for it yet.
- **`future/0027` lands** and the GPU engines carry throughput: revisit "use
  the faster endpoint" router-side — offload names one `PreferFastest` alias
  instead of selecting client-side, with per-model request knobs the open half
  (`future/0026`). Speed is not the only axis to carry into that revisit: the
  operator prefers a same-class fleet unit over the laptop's own copy even at
  2–8× the wall time (heat, and battery when unplugged — frigg's `gpt-oss-20b`
  against the Mac's, 2026-09-15), a "prefer off-device" preference that
  neither throughput ranking nor `future/0033` §5's local-preferred doctrine
  expresses.
- **The phone adapter settles its list source** (`future/0041`): if it
  re-serves proxd's listing to third-party clients, decide the listing's
  metadata contract before that ships.

**2026-10-04, the other direction (hermes-daily).** Served on odin with
`--max-model-len 262144`, Flash-Next has twice the window the recipe claims,
so Hermes budgets against half of it. One 113-turn coding session compacted
once, about 11 minutes in (`docs/prds/gortyn/results/hermes-daily.md` §S3
step 3); whether the true window would have avoided that was not measured.
