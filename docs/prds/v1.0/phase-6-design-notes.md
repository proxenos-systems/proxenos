# Phase-6 design notes — routing engine + policy (locked)

> **Status:** Locked. The contract + decision record for [`phase-6-routing.md`](phase-6-routing.md). Captures the hosted gate, the route-alias layer (the ergonomic, strategos-replaceable knob), class derivation, the deliberate absence of memory admission, the policy/scorer architecture, the bench trigger, and the `route.decided` audit treatment — each grounded against Amendment 07's normative routing contract and the as-built registry.
> **Date:** 2026-06-11

## Decision 1 — The hosted gate is fail-closed

A `RouteRequest` carries `allow_hosted: bool` (default **false**). When false, pools on `HostedTrusted` / `HostedAggregator` backends are excluded at the *hard-filter* stage — including when nothing local matches: the result is `NoEligiblePool` naming the flag (and the explanation shows the hosted pools that *would* have matched), never a silent widening. No prompt egresses to a hosted provider by fallback surprise. Rationale: local-only is the primary v1 use case, and the operator's local models are expected to beat the free hosted tier anyway — hosted routing is an explicit, per-request (or per-alias, decision 2) opt-in. The seeded class aliases do **not** set it.

## Decision 2 — Route aliases: the ergonomic, drift-tolerant, strategos-replaceable layer

The class landscape drifts ("today's mid is tomorrow's small"), so the model-string → selection mapping is a first-class *operator-editable object*, not enum plumbing:

```
RouteAlias {
    name: String,                    // unique; what a client puts in the `model` field
    target: AliasTarget,             // Class(CapabilityClass) | Model(model_variant_id)
    policy: Option<PolicyPreset>,    // None = the request/daemon default
    allow_hosted: bool,              // default false; an explicit operator opt-in when set
}
```

- **Storage:** migration `0006_route_aliases` (a small plain table — name-keyed, no blob needed at four fields), CRUD over IPC, `pool`-family gating (manage-gated writes, read-gated reads).
- **Seeded defaults:** `proxenos/small|mid|large|frontier` → `Class(..)`, no policy override, `allow_hosted: false`. Everything beyond the four is operator-defined: `proxenos/haiku → Model("qwen3-…")` or `fast-local → Class(Mid) + PreferFastest` are one CLI line each.
- **Resolution order (deterministic, documented):** registered alias name → else exact `model_variant_id` → else `NotFound`. An alias may therefore shadow a real model id; that is the operator's explicit choice (the seeded `proxenos/` prefix makes accidental collision unlikely — though note OpenRouter ids are also `vendor/model`-shaped).
- **The drift story:** harnesses and recipes pin an alias once (`model_override = "proxenos/small"`); when the landscape shifts, the operator re-labels models (`pool class set`) or redefines the alias — no recipe, harness, or schema touch. **Strategos later assumes exactly this layer**: alias resolution is a policy decision, and the scorer seam (decision 5) is where the resident brain takes it over; the alias table remains the fallback/default mechanism per the 0017 boundary.
- Alias mutations are audited (`route.alias_set` / `route.alias_removed` — the `pool.override_set` precedent for operator config edits).

## Decision 3 — Class derivation: override ▸ facts ▸ unclassified-excluded

Per Amendment 07's fixed contract: `model_class_overrides` wins; behind it a minimal facts→class function (documented thresholds over `total_params` *when present*: <8B → small, <40B → mid, <120B → large, ≥120B → frontier — operator-overridable per model, and mostly vestigial in practice since params are `None` for every current adapter); a model with neither is **unclassified** and is *excluded* from class-floored selection — the conservative default never claims capability from absent information. Exact-model and `Model(..)`-alias requests bypass class entirely.

## Decision 4 — No memory admission, deliberately

The ledger's "admission vs `final_ceiling`" question closes as **not Proxenos's job in v1**: `Pool` carries no footprint field (the 1.3 deferral held), oMLX runs its own memory enforcer with prefill admission control, and daemon-side double bookkeeping would diverge from the backend's ground truth. Routing weights *residency* (a `paged_out` candidate carries Amendment 07's load-cost penalty) and absorbs a stale-residency miss as latency, never an error. Concurrency is different: `RouterState` ships per-backend in-flight counters as an *interface* — the scorer consumes headroom against `concurrency_budget`; phase-7 feeds the counters with live traffic (dry-run and tests feed them synthetically). If real memory admission is ever wanted, it belongs to the metrics-fed / orchestrator era ([future/0014](../../future/0014-pool-observability-and-orchestrated-multiplexing.md)).

## Decision 5 — Policies as weight tables behind the scorer seam

The five sketch-named presets — `PreferLocal` (the default), `PreferFastest`, `PreferCheapest`, `PreferLargestModel`, `HostedOnlyWhenFlagged` is subsumed by decision 1 and retired as a *preset* (the gate is structural, not a policy) — so **four presets** plus the gate. Each preset is a documented weight table over: residency (resident ▸ evictable ▸ paged_out), locality (Local sovereignty preferred), cost vector (probe-derived where it exists), `effective_throughput` (`None` = neutral), and concurrency headroom. The engine: hard filters (routable ∘ target match ∘ context fit ∘ modality ∘ the hosted gate) → score → **ranked candidate chain** (the explicit fallback list) → per-candidate **explanation** (every factor's contribution; doubles as the `NoEligiblePool` near-miss report). The scorer sits behind a `RouteScorer` trait — proxd's default impl is the weight tables; this is the 0017 seam, one trait boundary, no plugin loading in v1. Amendment 01's prefill/decode-ratio and latency-requirement dimensions are **reserved fields on `RouteRequest`, unscored in v1** (phase-7 cannot infer them reliably yet).

### As-built (specified at milestone 6.2)

Implementation found the five factors could not express `PreferLargestModel` — none of residency/locality/cost/throughput/headroom is *model size*. So a **sixth factor, `capability`, was added**: a `capability: f64` field on `RouteExplanation`, and a sixth column on every weight table. Capability *scoring* is distinct from class *filtering* and leaves the Amendment 07 contract intact — filtering still excludes unclassified pools from class floors (unchanged, normative), while scoring merely *ranks* eligible candidates, with an unclassified pool scored at a floor (conservative in the same spirit, never an upgrade). The weight numbers (left to the deep-dive in the original draft) are specified here so 6.5's `routing.md` copies them verbatim rather than authoring them.

**The scoring model.** Each factor yields a sub-score in `[0,1]`; a preset is a weight vector summing to 1.0; `total = Σ wᵢ·sᵢ`; ties break pool-id-lexicographic. Hard filters have already run — scoring is pure preference over eligible candidates. Cost, throughput, and the capability bonus use **within-candidate normalization** (request-relative, self-calibrating; deterministic because the candidate set is fixed per request).

| Factor | Sub-score |
|---|---|
| `residency` | resident 1.0 · evictable 0.75 · paged_out 0.25 · not_served 0.0 (hosted is always resident ⇒ 1.0) |
| `locality` | Local 1.0 · HostedTrusted 0.5 · HostedAggregator 0.25 (discriminates only when the gate is open) |
| `cost` | blended = input + output \$/mtok; `≤ 0` (free/local/unknown) → 1.0; else `min(blended)/blended` over candidates (a free peer drives paid pools to 0) |
| `throughput` | `None` → 0.5 neutral; else `this / max(measured)`; no measured candidate → all 0.5 |
| `headroom` | `budget == 0` → 1.0; else `((budget − in_flight) / budget)` clamped to `[0,1]` |
| `capability` | class base (frontier 0.8 · large 0.6 · mid 0.4 · small 0.2 · unclassified 0.1) + a `[0,0.2]` size bonus (`total_params`, else `context_window`, normalized within candidates) |

**The four weight tables** (columns sum to 1.0):

| Factor | PreferLocal *(default)* | PreferFastest | PreferCheapest | PreferLargestModel |
|---|---|---|---|---|
| locality   | **0.40** | 0.05 | 0.20 | 0.10 |
| residency  | 0.25 | 0.30 | 0.15 | 0.15 |
| headroom   | 0.15 | 0.20 | 0.10 | 0.10 |
| throughput | 0.10 | **0.40** | 0.00 | 0.05 |
| cost       | 0.05 | 0.00 | **0.50** | 0.05 |
| capability | 0.05 | 0.05 | 0.05 | **0.55** |

**The pinned properties** (the contract; the numbers above are defaults). The tests pin *semantic properties*, then regression-pin the numeric outcomes separately, so a re-tune edits one table and one snapshot, not the contract:

1. **Dominance** — all-else-equal, the bold factor decides.
2. **Resilience** — a deficit in the dominant factor is overcome only by a large combined advantage (one concrete crossover pinned per preset).
3. **`PreferLocal` is dominant-weight, not lexicographic** — a cold, saturated local pool *can* lose to a warm free hosted pool *when the gate is open*; the privacy boundary is the gate (structural, fail-closed), not the preset. Once the operator opens the gate they asked for genuine consideration.
4. **Unclassified ranking floor** — under `PreferLargestModel`, an unclassified pool loses to any classified one all-else-equal (and, the filtering contract unchanged, still never *matches* a class floor).
5. **Neutrality of absence** — `None` throughput beats nothing and loses to nothing on that factor alone; a measured-slow pool *can* rank below an unmeasured one (intended).

If a property and a table number ever conflict, the property wins — re-tune the number, never bend the property.

## Decision 6 — The bench trigger (throughput's first writer)

As-built, `effective_throughput` is always `None` — 2.2 found no bench-*read* route, and the probe never measures (normative). The only path to throughput data is the operator-explicit trigger, which is the carve-out the invariant always reserved: `pool calibrate <id>` → IPC → a new `BackendAdapter::trigger_bench` (oMLX drives its own prefix-cache-aware `/admin/api/bench/*`; the adapter polls/reads the result) → `record_pool_throughput`. The CLI states the consequence plainly (*this faults the model in and may evict others*). Hosted adapters return a typed unsupported error (hosted throughput is whatever the provider gives; never measured).

## Decision 7 — `route.decided`, built to outlive strategos

One new kind (40 → 41 for routing decisions; 43 total with the two alias kinds): emitted at every `decide()` — dry-run included (an operator probing routes is operator action) — with requestor attribution per Principle 14. Payload: requestor session, the request's target string, how it resolved (alias/model discriminant), selected `pool_id` (or none + the no-eligible reason), the policy preset, candidate count, and a **`scorer` discriminant** (append-only set, starting `"default_v1"`). The scorer field is the future-proofing the user asked about: strategos replaces the *policy*, not the mechanism — `decide()` in proxd remains the emission point regardless of who scored, and the chain records who decided.
