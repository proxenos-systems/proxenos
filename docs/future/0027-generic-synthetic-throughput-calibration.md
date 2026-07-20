# future/0027 — Generic synthetic throughput calibration

> **Status:** Open
> **Kind:** deferred-refinement
> **Severity:** low
> **Blocking:** Not blocking; an optimization. LM Studio (v1.0/phase-9) has no
> bench surface so its `trigger_bench` is `Unsupported` (`PreferFastest`
> data-free, as for hosted). A fixed-prompt tok/s probe over
> `/v1/chat/completions` would retrofit LM Studio + every OpenAI-compatible
> backend with one portable calibrator, riding the existing operator-triggered
> `calibrate` carve-out.
> **Note:** An optimization that widens throughput-aware routing to more
> backends; not a correctness or security defect. `PreferFastest` simply stays
> data-free for the affected pools today — exactly as it already is for every
> hosted pool — so routing degrades gracefully to the other factors. Documented;
> **no Proxenos change intended in v1.0**. Recorded at v1.0/phase-9 (LM Studio)
> so a future session doesn't re-derive the gap or wire a per-engine bench where
> a portable one belongs.

## Observation

The routing scorer's throughput factor (`effective_throughput`) has exactly one
writer: the operator-triggered `calibrate_pool` RPC (v1.0/6.4), which calls
`BackendAdapter::trigger_bench`. Only `MlxAdapter` overrides it — against oMLX's
own `/admin/api/bench` surface. Every other adapter inherits the default
`AdapterError::Unsupported`:

- **Hosted** (Anthropic / OpenAI-compatible) — by design: this system never
  measures a hosted provider's throughput.
- **LM Studio** (v1.0/phase-9) — because LM Studio exposes no bench endpoint.

So an LM-Studio-only (or any non-oMLX local) fleet has no throughput data, and
`PreferFastest` cannot discriminate its pools.

## The portable shape (why per-engine bench is the wrong fix)

LM Studio — and effectively every OpenAI-compatible backend — returns
per-request generation stats (`tokens_per_second` / TTFT) on a normal
completion. That makes a **generic synthetic calibrator** tractable and strictly
better than chasing a bespoke `/admin/bench` per engine:

- A fixed-prompt, concurrency-1 probe against the backend's own
  `/v1/chat/completions` (or `/v1/messages`), reading the returned tok/s, would
  retrofit **LM Studio AND every OpenAI-compatible backend** with one
  implementation — and could even measure hosted pools, if an operator opts in.
- It rides the **existing** `calibrate_pool` carve-out: still operator-triggered,
  still the deliberate "load a model + run real inference" exception to the
  never-fault-in-to-measure rule. The periodic probe stays measurement-free.
- It supersedes per-engine bench endpoints as the portable path; oMLX's native
  bench can remain the higher-fidelity override where present.

## Shape sketch

- A default `trigger_bench` (or a sibling) that issues one fixed-prompt
  completion and parses the standard usage/stats block into a
  `ThroughputSample { tok_per_s, measured_at_concurrency: 1 }`.
- Keep the typed `Unsupported` for backends that return no stats at all.
- No new audit kinds (the existing `calibrate`/`pool.*` surface covers it); no
  routing-score change (it just fills the existing factor for more pools).

Out of scope for v1.0/phase-9 to keep the milestone tight. See the routing
deep-dive (`docs/architecture/routing.md`) and the backends deep-dive
(`docs/architecture/backends.md`).
