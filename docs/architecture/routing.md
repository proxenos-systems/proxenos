# Routing engine + policy

The [`proxenos-routing`](../../crates/proxenos-routing/src/lib.rs) crate: the
**decision layer**. Given a request (a model string or alias, requirements,
requestor attribution, and a fail-closed hosted flag) and a snapshot of the
live [pool registry](pool-registry.md), it produces a **ranked candidate chain
with per-candidate explanations** — or a `NoEligiblePool` whose near-miss report
says exactly which filter eliminated each almost-candidate. It is the consumer
the registry (v1.0/phase-1), the [backend adapters](backends.md) (phase-2, 5),
and the class-override layer were built for.

The crate is **pure** — no I/O. The kernel hands it owned snapshots and the
`RouterState`; it returns a decision. That is what makes the whole engine
table-testable against synthetic registry states (the milestone-6.2 scenario
table is the phase's center of mass). Phase-6 shipped and proved the engine
through `route_dry_run` (the operator's what-if tool), the test-client, and the
table tests; since v1.0/phase-7 the brokered endpoint
([`endpoint.md`](endpoint.md)) dispatches live traffic over the chain and feeds
`RouterState`.

**byzantion/4.1 generalized the engine off `host = local`**: the snapshot grew
a remote-view side (mesh peers' pools, `CrossNodeBackendView`-typed —
`endpoint_url` structurally absent), the `locality` factor split into
sovereignty + network-distance under the normative **neutrality property**
(below), and presence/fleet-scope joined the hard filters as named near-miss
stages. The engine stays pure and iroh-free; the fleet view that feeds real
remote snapshots arrives at byzantion/4.2, the dispatch divert at 4.3.

Design basis: [Amendment 01](amendments/01-worker-pools.md)'s routing dimensions
and [Amendment 07](amendments/07-paging-policy-and-residency.md)'s normative
routing contract (stale residency is a latency miss, not an error; class floors
exclude unclassified pools; `paging_policy` is what lets the engine reason about
a backend serving B while holding A). The locked decision record is
[`prds/v1.0/phase-6-design-notes.md`](../prds/v1.0/phase-6-routing.md)'s sibling
notes; the engine implements that contract, it does not relitigate it.

## The pipeline

`decide(request, snapshot, router_state, scorer, default_preset) -> RouteOutcome`
([`engine.rs`](../../crates/proxenos-routing/src/engine.rs)). One request runs
four stages:

1. **Resolve the target** — registered alias name ▸ exact `model_variant_id` ▸
   `NotFound`. Deterministic and total-ordered. An alias contributes its target
   (a class floor or an exact model), an optional preset, and `allow_hosted`. An
   alias may therefore *shadow* a real model id — the operator's explicit choice
   (the seeded `proxenos/` prefix makes accidental collision unlikely; note
   OpenRouter ids are also `vendor/model`-shaped). The three outcomes map 1:1
   onto `RouteOutcome::{Decided, NoEligible, Unresolved}`.
2. **Hard filters** over `list_routable_pools` (enabled AND on a reachable
   backend), in order: target match (a class floor with **unclassified pools
   excluded**, or an exact `model_variant_id`); flavor; `context_window` fit
   (request `min_context` vs facts — `None` facts is a conservative *fail* for
   a stated requirement, and a *pass* when unstated); modality;
   **`PeerUnreachable`** (byzantion/4.1 — the pool's origin peer is gone:
   presence gates *candidacy* with a named near-miss, never authorization);
   **`CapabilityGate`** (byzantion/4.1 — the remote pool's model is outside
   the operator's fleet-use scope; never fires under the blanket default); and
   **the hosted gate** (below) last. The request-shape filters run first
   (their attribution is the more informative one), absence beats scope for a
   dead peer, and the hosted gate keeps its "would have matched but for the
   flag" position — the two fleet stages fire only for remote pools, so
   near-miss reports for no-mesh sets are unchanged.
3. **Score** the survivors via the `RouteScorer` trait — the default impl is the
   preset's weight table (below).
4. **Emit** a `RouteDecision`: the ranked `chain` (the explicit fallback list),
   each candidate carrying its `RouteExplanation` (every factor's contribution)
   and — for a remote candidate — its structural origin (the owning peer's
   `device_uuid`, canonical; the node name, display-only), and the
   resolved-target record — or a `NoEligiblePool` carrying the near-miss
   explanations (which `FilterStage` eliminated each almost-candidate; hosted
   near-misses name `FilterStage::HostedGate`).

Every `decide()` emits `route.decided` (see below) — dry-run included.

### The registry snapshot

The kernel assembles an **owned** `RegistrySnapshot` per decide — routable
pools, their backends (a point-lookup map), the per-model class overrides, and
the aliases. Tens of pools; a fresh snapshot per decide is the deliberate
simplicity choice over a borrowed live query (recorded in the PRD's open
questions). The engine never touches the registry or the network itself.

**The remote side (byzantion/4.1).** The snapshot carries a second backend
map: remote pools merge into `pools` (a `Pool` already carries `node` and no
`endpoint_url`) and their backends resolve as `RemoteBackendEntry` — a
[`CrossNodeBackendView`](pool-registry.md) plus the advisory presence + RTT
the fleet view stamps, keyed by the owning peer's `device_uuid` (a `NodeId`
is a hostname pin, NOT fleet-unique — display-only everywhere). The engine
reasons over both maps through an internal `BackendRef`; a view is **never
widened into a `BackendInstance`** — there is no `endpoint_url` to invent,
and `backend_for` (the dispatch-side lookup that reaches `endpoint_url`)
stays local-only, which is what keeps the byzantion/4.3 divert structural.
The view's `concurrency_budget` (appended at 4.1, `0` = unbounded) feeds the
headroom factor — a pre-4.1 peer's budget-less view honestly means "no
stated bound". Until 4.2 feeds the fleet view, only synthetic test snapshots
populate the remote side.

### Merge refusals are first-writer-wins, and visible

Ids in a peer's slice are SELF-REPORTED, so `merge_fleet` refuses a view whose
backend id is already claimed (locally, or by an earlier slice) along with that
slice's pools referencing it, and refuses a pool whose id is already claimed.
Slices merge in `device_uuid` order and a `device_uuid` is phone-allocated
(ADR 0030), so a peer can only ever be shadowed by a member whose uuid sorts
lower — never by an identity an attacker chose.

Each refusal makes a peer's models un-routable for that decision, so it must not
be invisible. Backend and pool ids are freshly minted v4 UUIDs: a collision is
a cloned `state.db` or a member claiming an id it does not own, never chance —
and what the operator sees is "that machine's models disappeared".
`merge_fleet` therefore RETURNS per-merge `FleetMergeRefusals` occurrence counts
(`#[must_use]`) rather than warning at the refusal site. It runs once per routing
decision over a snapshot rebuilt per request, so a persistent collision is
counted again on later decisions, a per-event `warn!` would be noise, and
nothing in the snapshot outlives the decision. Callers fold the occurrences
into the persistent `FleetView`, which WARNs on the first of each kind and
answers tag 97 with historical totals since daemon start — not a gauge of
distinct currently-colliding objects. The app's Fleet pane labels them as such
in a permanently reserved line and clears them when its daemon session changes.
Neither surface names the offending peer or id — that lives in `merge_fleet`'s
`debug!`, and `future/0092` records the identity-keyed shape that would fix
both the naming and the unbounded growth.

## The fail-closed hosted gate

`RouteRequest.allow_hosted` defaults **false**. When false, pools on
`HostedTrusted` / `HostedAggregator` backends are excluded at the *hard-filter*
stage — **including when nothing local matches**: the result is `NoEligiblePool`
naming the flag (and the near-miss report shows the hosted pools that *would*
have matched), never a silent widening. No prompt egresses to a hosted provider
by fallback surprise. The flag is request-level OR alias-level (decision 1); the
seeded class aliases do **not** set it. This is why `HostedOnlyWhenFlagged` was
**retired as a preset** — the gate is *structural*, not a policy choice, so it
cannot be a weight table.

## Class derivation

Override ▸ facts ▸ unclassified-excluded (decision 3; Amendment 07's fixed
contract). `model_class_overrides` (the [pool registry](pool-registry.md)'s
operator layer) wins. Behind it, a minimal facts→class function over
`total_params` *when present* (`<8B → small`, `<40B → mid`, `<120B → large`,
`≥120B → frontier` — named constants, operator-overridable per model, and mostly
vestigial in practice since params are `None` for every current adapter). A
model with neither is **unclassified** and is *excluded* from class-floored
selection — the conservative default never claims capability from absent
information. Exact-model and `Model(..)`-alias requests bypass class entirely.

**The override lookup runs AFTER the fleet merge, over the merged pool set**
(repo-correctness hardening, R12). Both snapshot builders — the endpoint's
`build_snapshot` and the kernel's `route_dry_run` — used to compute their
unique-model set from the LOCAL pools and populate `class_overrides` before
`merge_fleet` appended the peers' rows, so a model that exists only on a peer
never had an entry. Since params are `None` for every current adapter, that
made every remote-only model unclassified, and the class-floor filter rejects
unclassified unconditionally: the four seeded `proxenos/{small,mid,large,frontier}`
aliases could not select a fleet pool at all. A hard filter, not a scoring
nuance. The cost of the fix is one `get_class_override` per remote-only model.

## The scorer seam and the weight tables

Scoring sits behind the [`RouteScorer`](../../crates/proxenos-routing/src/scorer.rs)
trait — proxd's `DefaultScorer` is the weight tables; this is the
[`future/0017`](../future/0017-wasm-component-host.md) seam, one trait boundary,
no plugin loading in v1. Strategos later replaces *who scores*, never *whether
the chain records it* — `decide()` in proxd remains the emission point
regardless. The scorer's `id()` is recorded in every decision; the append-only
set starts `"default_v1"` (`ROUTE_SCORER_IDS`, with a tripwire test).

Hard filters have already run — scoring is **pure preference** over eligible
candidates. Each factor yields a sub-score in `[0,1]`; a preset is a weight
vector summing to 1.0; `total = Σ wᵢ·sᵢ`; ties break **pool-id-lexicographic**
(boring and reproducible). Cost, throughput, and the capability bonus use
**within-candidate normalization** (request-relative, self-calibrating;
deterministic because the candidate set is fixed per request).

The seven factors (`RouteExplanation` carries each contribution;
`network_distance` appended at byzantion/4.1 — the fields never rename):

| Factor | Sub-score |
|---|---|
| `residency` | resident 1.0 · evictable 0.75 · paged_out 0.25 · not_served 0.0 (hosted is always resident ⇒ 1.0) |
| `locality` | **the SOVEREIGNTY factor** (byzantion/4.1): Local 1.0 · HostedTrusted 0.5 · HostedAggregator 0.25 — a mesh peer's pools arrive sovereignty-`Local` (your hardware, your trust domain) and score 1.0 |
| `cost` | blended = input + output \$/mtok; `≤ 0` (free/local/unknown) → 1.0; else `min(blended)/blended` over candidates (a free peer drives paid pools to 0) |
| `throughput` | `None` → 0.5 neutral; else `this / max(measured)`; no measured candidate → all 0.5 |
| `headroom` | `budget == 0` → 1.0; else `((budget − in_flight) / budget)` clamped to `[0,1]` |
| `capability` | class base (frontier 0.8 · large 0.6 · mid 0.4 · small 0.2 · unclassified 0.1) + a `[0,0.2]` size bonus (`total_params`, else `context_window`, normalized within candidates) |
| `network_distance` | (byzantion/4.1) local 1.0 · hosted = its own `locality` sub-score (**the neutrality pin**) · mesh peer RTT-and-request-shape-derived (`None` RTT → 0.5 neutral; a bigger request body discounts the same RTT — big prefill amortizes the hop, `future/0033` §3; the scaling is factor-value-side, the weight tables stay static) |

The `capability` factor was **added at 6.2**: the original five factors could
not express `PreferLargestModel` — none of residency/locality/cost/throughput/
headroom is *model size*. Capability *scoring* is distinct from class
*filtering* and leaves the Amendment 07 contract intact: filtering still
excludes unclassified pools from class floors (unchanged, normative), while
scoring merely *ranks* eligible candidates, scoring an unclassified pool at a
floor (conservative in the same spirit, never an upgrade).

**The locality split and the neutrality property (byzantion/4.1, normative).**
One axis used to do double duty: "local" meant both *in my trust domain* and
*zero network hops*, which a mesh peer breaks (sovereignty-equivalent to
Local, network-distant — `future/0033` §3). The split keeps `locality`'s name
and per-sovereignty sub-score values as the sovereignty factor and appends
`network_distance`; each preset's pre-split locality weight is divided
**exactly in half** between the two. The halving is deliberate arithmetic,
not taste: `w/2` is a power-of-two division (exact, commutes with IEEE-754
rounding), so with the hosted pin (`s_nd = s_locality` for every non-mesh
candidate) the pair `(w/2)·x + (w/2)·x` reproduces the pre-split contribution
`fl(w·x)` **bit-for-bit**, and the scorer sums the pair first to preserve the
old addition sequence. Hence the neutrality property: **any candidate set
containing no mesh peer — hosted included — produces byte-identical totals
and ranking to the pre-fleet engine.** The new factor only discriminates
where the old engine had no opinion (between mesh peers). Pinned by the
standing regression bar (`neutrality_table` + `neutrality_proptest`,
`f64::to_bits` comparisons against the frozen pre-4.1 reference scorer); a
re-tune that changes the 50/50 split must re-derive the argument, not just
the literals.

The four presets (columns sum to 1.0; `PROXENOS_ROUTE_POLICY` /
`--route-policy` sets the daemon default, a request or alias may override;
the locality/network_distance rows are the byzantion/4.1 half-split of the
pre-split locality weights 0.40 / 0.05 / 0.20 / 0.10):

| Factor | PreferLocal *(default)* | PreferFastest | PreferCheapest | PreferLargestModel |
|---|---|---|---|---|
| locality   | **0.20** | 0.025 | 0.10 | 0.05 |
| network_distance | **0.20** | 0.025 | 0.10 | 0.05 |
| residency  | 0.25 | 0.30 | 0.15 | 0.15 |
| headroom   | 0.15 | 0.20 | 0.10 | 0.10 |
| throughput | 0.10 | **0.40** | 0.00 | 0.05 |
| cost       | 0.05 | 0.00 | **0.50** | 0.05 |
| capability | 0.05 | 0.05 | 0.05 | **0.55** |

The **pinned properties** are the contract; the numbers are defaults. The tests
pin *semantic properties* and regression-pin the numeric outcomes separately, so
a re-tune edits one table and one snapshot, not the contract. If a property and
a number ever conflict, the property wins — re-tune the number, never bend the
property:

1. **Dominance** — all-else-equal, the bold factor decides.
2. **Resilience** — a deficit in the dominant factor is overcome only by a large
   combined advantage (one concrete crossover pinned per preset).
3. **`PreferLocal` is dominant-weight, not lexicographic** — a cold, saturated
   local pool *can* lose to a warm free hosted pool *when the gate is open*; the
   privacy boundary is the gate (structural, fail-closed), not the preset. Once
   the operator opens the gate they asked for genuine consideration.
4. **Unclassified ranking floor** — under `PreferLargestModel`, an unclassified
   pool loses to any classified one all-else-equal (and, the filtering contract
   unchanged, still never *matches* a class floor).
5. **Neutrality of absence** — `None` throughput beats nothing and loses to
   nothing on that factor alone; a measured-slow pool *can* rank below an
   unmeasured one (intended).

Amendment 01's **prefill/decode-ratio** and **latency-budget** dimensions are
**reserved, unscored fields** on `RouteRequest` in v1 — phase-7 cannot infer
them reliably yet; scoring them is v1.x.

## Route aliases

The ergonomic, drift-tolerant, strategos-replaceable layer (decision 2): the
model-string → selection mapping is a first-class **operator-editable object**,
not enum plumbing, because the class landscape drifts ("today's mid is
tomorrow's small").

```
RouteAlias {
    name: String,                 // what a client puts in the `model` field
    target: AliasTarget,          // Class(..) | Model(model_variant_id) | Any (v1.0/7.4)
    policy: Option<PolicyPreset>, // None = the request/daemon default
    allow_hosted: bool,           // default false; an explicit operator opt-in
}
```

- **Storage:** migration `0006_route_aliases` — a small plain name-keyed table
  (four columns, no blob: the small-store pattern, not the descriptor-blob
  pattern), CRUD over IPC, `pool`-family gating (manage-gated writes, read-gated
  reads; routing needs no new grant — it is pool-registry-adjacent global
  infrastructure).
- **Seeded defaults:** `proxenos/{small,mid,large,frontier}` → `Class(..)` plus
  **`proxenos/default` → `Any`** (v1.0/7.4 — the fifth seed, behind its own
  generation sentinel), no policy overrides, `allow_hosted: false` (idempotent,
  the recipe-seed pattern). Everything beyond the five is operator-defined —
  `proxenos/haiku → Model("qwen3-…")` or `fast-local → Class(Mid) +
  PreferFastest` is one CLI line.
- **`AliasTarget::Any`** (`target_kind = "any"`, append-only; v1.0/7.4) declares
  **no class floor**: a *policy* target ("my best available"), under which every
  routable pool target-matches — unclassified included, because no floor means
  no capability claim. The other hard filters (flavor, context, modality, the
  fail-closed hosted gate) and the scorer's ranking (unclassified at the
  capability floor) apply unchanged — `Any` widens the target match, never the
  gate or the floors. This is what lets a fresh install (whose probed pools are
  unclassified — no adapter reports parameter counts) route the seeded
  `claude-code` recipe with zero operator action; classifying via the override
  table is the *graduation* path to the class floors. Pinned by the 7.4
  scenario rows.
- **The drift story:** harnesses and recipes pin an alias once
  (`model_override = "proxenos/small"`); when the landscape shifts, the operator
  re-labels models (`pool class set`) or redefines the alias — no recipe,
  harness, or schema touch. Strategos later assumes exactly this layer.
- Alias mutations are audited (`route.alias_set` / `route.alias_removed` — the
  `pool.override_set` precedent for operator config edits).

## No memory admission, deliberately

Decision 4: `Pool` carries no footprint field, oMLX runs its own prefill
admission control, and daemon-side double bookkeeping would diverge from the
backend's ground truth. Routing weights *residency* (a `paged_out` candidate
carries Amendment 07's load-cost penalty) and absorbs a stale-residency miss as
latency, never an error. Concurrency is the one live interface: `RouterState`
([`state.rs`](../../crates/proxenos-routing/src/state.rs)) ships per-backend
in-flight counters the scorer weighs headroom against — **fed by the
endpoint's live dispatch since v1.0/7.2**, balanced on every exit path (the
endpoint invariant). Real memory admission, if ever wanted, belongs
to the metrics-fed / orchestrator era
([`future/0014`](../future/0014-pool-observability-and-orchestrated-multiplexing.md)).

## The bench trigger (throughput's only writer)

As-built through phase-5, `effective_throughput` was always `None` — the probe
never measures (a measurement would fault a model into memory and evict the
operator's working set, the normative
[never-fault-in-to-measure](backends.md) rule), and oMLX exposes no
bench-*read* route. v1.0/6.4 ships the only path to throughput data: the
**operator-explicit calibration**, the carve-out the invariant always reserved.

`pool calibrate <id>` → IPC tag 86 `calibrate_pool` (`gate_pool_manage`: it
perturbs the backend — manage, not read) → the kernel resolves the pool → its
backend → the [adapter](backends.md) for that backend's kind →
`BackendAdapter::trigger_bench` → `record_pool_throughput` (which stamps
`last_probed_at`, the phase-2 rule), returning the recorded sample. The CLI
states the consequence plainly before running: *this faults the model into
memory and may evict currently-resident models*.

**The oMLX bench contract** (grounded against a live 0.4.2 instance, not the
openapi.json's untyped dicts): a **trigger → poll** shape.
`POST /admin/api/bench/start` with `{model_id, prompt_lengths:[1024],
generation_length:128, batch_sizes:[]}` (one prompt length, no batch sizes ⇒
exactly one single-request result row) returns a `bench_id`;
`GET /admin/api/bench/{bench_id}/results` is polled to a terminal `status`
(`"completed"` → the single row; `"error"` → the backend's message). The adapter
polls `/results` (plain JSON) rather than the SSE stream the admin UI uses — no
stream parser, and it need not wait on oMLX's post-run community upload. The
single row's **`gen_tps`** (text-generation / decode tok/s — the routing-relevant
throughput) maps to `ThroughputSample.tok_per_s` at `measured_at_concurrency: 1`
(an idle, non-batched calibration). `processing_tps` (prefill / PP) is captured
by oMLX but unused in v1 (prefill/decode-ratio scoring is reserved-unscored); a
PP field on `ThroughputSample` would be a clean additive change. Real captures
live in
[`crates/proxenos-backends/tests/fixtures/omlx-bench-2026-06-11/`](../../crates/proxenos-backends/tests/fixtures/omlx-bench-2026-06-11/).

**Hosted backends are typed-unsupported** — `BackendAdapter::trigger_bench`'s
default impl returns `AdapterError::Unsupported`; hosted throughput is whatever
the provider gives, never something this system measures.

### A credential-resolution note

When a backend has a bind-time credential (a keyed oMLX is a valid
configuration — operator `--api-key`), the calibrate handler resolves it through
the daemon-internal `CredentialResolver` and passes it to the adapter. This is
the **one dispatch-reachable use** of `Broker::resolve_for_daemon`, and a
deliberate **narrowing** of its "never reachable from IPC dispatch" invariant
(see [invariants.md](invariants.md)): the caller names a `pool_id`, never a
credential id, so the only resolvable secret is the one an operator already bound
to that backend via the `PoolManage`-gated register RPC; the plaintext flows only
to the adapter and is never returned; and calibrate is itself `PoolManage`-gated.
The bind-time authority model holds, so the "unauthenticated secret oracle"
threat the invariant guards against does not arise. The resolution is honestly
attributed in the audit by a distinct `credential.resolved` consumer,
`"pool_calibrate"` (not the periodic `"backend_probe"`).

calibrate is the **second long synchronous RPC** (model fault-in + bench can run
minutes) after `recipe_launch`'s ready-wait; the generic async-status pattern
for both is recorded as [`future/0018`](../future/0018-async-long-rpc-status.md).

> **Operator-perturbation auditing (recorded deferral).** A calibration is an
> operator action that perturbs the backend (faults a model in, may evict), yet
> it writes no audit kind — `record_pool_throughput` is an advisory throughput
> write, deliberately unaudited (the [pool-registry invariant](invariants.md)),
> and the registered-kind count stays 43. If operator-perturbation auditing is
> ever wanted, `pool.calibrated` would be a clean append-only addition — recorded
> here so the option does not evaporate.

## `route.decided`, built to outlive strategos

One kind, emitted at **every** `decide()` — dry-run included (an operator probing
routes is operator action) — with requestor attribution (Principle 14). Payload:
the requestor session, the request's target string, how it resolved (the
alias/model discriminant), the selected `pool_id` (or none + the no-eligible
reason), the policy preset, the candidate count, and a **`scorer` discriminant**
(append-only set, starting `"default_v1"`). The scorer field is the
future-proofing: strategos replaces the *policy*, not the *mechanism* — `decide()`
in proxd remains the emission point, and the chain records who decided. With the
two alias kinds (`route.alias_set` / `route.alias_removed`), phase-6 added three
kinds (40 → **43**).

The emitter is warn-and-continue on an audit-append failure: `route_dry_run` is a
read-only what-if, so it must still answer; the fail-closed-on-audit posture is
reserved for credential plaintext, not decisions.

## Invariants

The rules this subsystem must not break (full text in
[`invariants.md`](invariants.md)):

1. **The hosted gate is fail-closed** — absent the explicit flag (request or
   alias), hosted pools are filter-excluded; `NoEligiblePool` over silent
   widening, always.
2. **Unclassified pools never match a class floor**, and the facts→class default
   never upgrades on absent information.
3. **Stale residency is a latency miss, never a routing error**; `paged_out` is
   routable at a weighted cost.
4. **Alias resolution is deterministic and total-ordered** (alias ▸ exact model ▸
   not-found); shadowing is documented operator choice.
5. **The probe still never benchmarks**; `trigger_bench` is operator-explicit,
   manage-gated, and the only throughput writer.
6. **Every `decide()` emits `route.decided`** with requestor attribution; the
   `scorer` discriminant set is append-only.
7. **Routing performs no memory admission** — backend self-enforcement is
   authoritative.
8. **A fleet-merge refusal is first-writer-wins AND counted** — per-decision
   occurrences ride back to the persistent `FleetView` as historical totals
   (tag 97 + the Fleet pane); a new refusal reason means a new counter, never a
   silent `continue`.
9. **The neutrality property (byzantion/4.1)** — any candidate set containing
   no mesh peer ranks byte-identically to the pre-fleet engine; remote
   candidates enter only through the snapshot's remote-view side (a
   `CrossNodeBackendView` is never widened into a `BackendInstance`); presence
   gates candidacy with a named near-miss, never authorization.

## Testing

- **6.1** — derivation precedence, class-threshold edges, alias resolution order
  incl. shadowing, seed idempotency.
- **6.2** — the scenario table (the phase's center of mass): a fixture registry
  (local oMLX-shaped + hosted Anthropic/OpenRouter-shaped pools across
  residency/class/cost states) × every preset × every filter dimension
  (local-only, hosted-flagged, class-floor, exact-model, unclassified-exclusion,
  context-fit, headroom-exhausted, paged-out-penalty, no-eligible-with-near-
  misses), plus a determinism test (same inputs ⇒ identical chain, stable
  tie-break) and per-preset dominance/resilience crossovers.
- **6.3** — the daemon e2e through the socket (dry-run against seeded aliases;
  alias CRUD round-trip + audit assertions; the gate-denial sweep over the new
  tags, the 1.6 pattern).
- **6.4** — the wiremock bench (trigger → poll → record, visible via `get_pool`;
  hosted typed-`Unsupported`) + one `#[ignore]`d live bench against a real oMLX.
- **byzantion/4.1** — the neutrality suite, the standing regression bar:
  `neutrality_table` (the ported scenario slice — all-local, local+hosted
  gate-closed/open — compared bit-for-bit against the frozen
  `OldReferenceScorer` across every preset, plus the ported pre-split exact
  totals) and `neutrality_proptest` (arbitrary no-mesh snapshots, new ≡ old);
  `remote_table` (access / locality / near-vs-far / shape scaling /
  `PeerUnreachable` + `CapabilityGate` near-misses / target admission / the
  view-budget headroom semantics); the `route.decided` payload-shape tests for
  the appended remote-attribution pair.
- Count guards at **43**; the scorer-set tripwire.

## What's deferred

- ~~**Live request dispatch / streaming / the brokered endpoint**~~ — **shipped
  at v1.0/phase-7** ([`endpoint.md`](endpoint.md)): `RouterState` fed, real-volume
  `route.decided` with structural requestor attribution.
- **Prefill/decode-ratio + latency-budget scoring** → v1.x (reserved-unscored
  fields now).
- **Memory admission / footprint accounting** →
  [`future/0014`](../future/0014-pool-observability-and-orchestrated-multiplexing.md).
- **Strategos / plugin scorer loading** → the seam is one trait boundary; the
  WASM host is [`future/0017`](../future/0017-wasm-component-host.md).
- **A policy DSL / config-file scorer authoring** → the four presets are
  code-defined; phase-8's app *selects* among presets and edits aliases, it does
  not author scorers.
- **Hosted throughput measurement; embedding routing** (no embedding pools exist
  — the phase-2 generative filter).
- ~~**Mesh / cross-node routing** (Amendment 07)~~ — **the engine half shipped
  at byzantion/4.1** (remote candidates, the locality split, the two
  candidacy stages); the fleet-view feed is byzantion/4.2, the dispatch
  divert over `proxenos/inference/1` is 4.3
  (`prds/byzantion/phase-4-fleet-aware-routing.md`).
- **Generic async status for long RPCs** (calibrate, recipe_launch) →
  [`future/0018`](../future/0018-async-long-rpc-status.md).
- **An operator-perturbation `pool.calibrated` audit kind** — append-only when
  wanted (above).
