# PRD: v1.0/phase-7 — Unified inference endpoint

> **Status:** **CLOSED** (7.1–7.5; workspace `0.7.0`). The flagship (acceptance #8,
> no fallback clause) is live-recorded on BOTH backends, 2026-06-12: AVF (the
> flagship + the hosted-bound variant, one 46.5s pass) and youki (07:02:47 UTC,
> 14.97s, against oMLX over LAN). As-built deltas from this spec, each recorded in
> the §as-built notes at the bottom and in the amended
> [design notes](phase-7-design-notes.md): decision 7's seed targets the new
> `proxenos/default` / `AliasTarget::Any` alias (not the `proxenos/small` class
> floor); NO_PROXY is injected, not assumed; client request headers forward
> verbatim minus the ingress strip; the broker translation is the suffix
> convention's FOURTH site. Subsystem deep-dive:
> [`docs/architecture/endpoint.md`](../../architecture/endpoint.md).
> **Priority:** v1.0 — the phase the project has pointed at since the README's first sketch: live traffic meets routing, `RouterState` gets fed, `route.decided` goes per-request, and **`future/0016` resolves** — in-sandbox Claude Code talking to local oMLX through the broker is this phase's flagship. Phase-7 close bumps the workspace to **`0.7.0`**.
> **Executor plan (two sessions, one switch):**
> - **Session A = 7.1 + 7.2 + 7.3** — Claude Opus 4.8, **xhigh**: all daemon-side HTTP work (server, dispatch, streaming) — wiremock-testable, design weight in this PRD, one warm context.
> - **Session B = 7.4 + 7.5** — Claude **Fable 5, high**, with **per-turn max reserved** for live-found deep bugs: the in-guest transport on both platforms + the flagship live validation is the 4.7-class territory (a new execution path into guests found five bugs there, one on the youki half). Escalate the specific turn, never pre-commit the session.
> - No Sonnet: nothing here is trivial enough to justify the switches.
> **Sequencing:** After phase-6 (`0.6.0`). Phase-8 consumes the endpoint (the app's chat/test surface) and the async-status pattern ([`future/0018`](../../future/0018-async-long-rpc-status.md)) may arrive adjacent to streaming. Read [`phase-7-design-notes.md`](phase-7-design-notes.md) first; its eight decisions are locked.
> **Estimated effort:** 2–2.5 weeks.

## Phase summary

This phase ships the daemon's inference endpoint: both API flavors (`/v1/messages` Anthropic, `/v1/chat/completions` OpenAI) served over a per-sandbox inference channel (Linux: a second UDS bind-mount; AVF: a third per-VM vsock port; in-guest: an agent-spawned loopback byte pump) and an opt-in host loopback listener. Requests are routed through the phase-6 engine (a new flavor hard-filter; aliases become usable model names), the `model` field is rewritten to the selected pool's id (the only body mutation), responses pass through byte-for-byte including SSE streams, failover walks the ranked chain before-first-byte-only, `RouterState` is finally fed, and every request emits `route.decided` with structural attribution (`sandbox:<id>` / `host-loopback`).

The recipe arc completes: plain **`claude-code`** is seeded against `proxenos://broker` with `model_override: "proxenos/small"` — the alias resolving to whatever the operator actually serves — and the flagship live validation is **in-sandbox Claude Code → the daemon → local oMLX on both platforms**, the goal the project started with. `future/0016`'s both prongs die structurally (the proxy is not on the path; loopback is the design); the CONNECT-only egress posture is not touched.

## Goals

1. An `axum` HTTP server (the phase's one new dep) hosting both flavor surfaces + `/v1/models` (aliases first, then routable ids) + flavor-correct error bodies; host listener opt-in via `PROXENOS_HTTP_LISTEN` (default off, loopback-only).
2. The **flavor hard-filter** on `RouteRequest` (messages → `Mlx`/`Anthropic`; chat/completions → `Mlx`/`OpenAiCompatible`), with its own `FilterStage` discriminant for near-miss attribution. No cross-flavor translation (recorded v1.x).
3. Non-streaming dispatch: lenient `{model, stream}` parse → route → **model rewrite** (the only body mutation) → forward verbatim → pass the response through; backend credentials attached via the resolver's bind-time narrowing, consumer **`"endpoint_dispatch"`** appended (tripwire updated); client-supplied auth stripped at ingress, never logged or forwarded.
4. Streaming: byte-level SSE pass-through, client-disconnect cancels the backend request, `RouterState` increments/decrements balanced on every exit path (completion, cancel, error, each failover hop).
5. Failover **before-first-byte only**, walking the ranked chain; flavor-correct `NoEligiblePool`/exhaustion errors naming `allow_hosted` when hosted near-misses exist.
6. `route.decided` per request with the append-only requestor-context field (`sandbox:<id>` / `host-loopback`); kinds stay **43**.

   *Dated note (2026-12-24, the review of #1075):* a request that is refused before it reaches routing leaves no `route.decided` row. Since #1074 (rr-operator-sandbox-bound-1) that includes a request over one sandbox's limits; before it, a body over the cap, one that is no JSON and one without a model. The same holds for acceptance item 5 and for the line on attribution in the list of invariants. The text stands as recorded.

7. The per-sandbox inference channel: `Mount::InferenceSocket` (`/run/proxenos/inference.sock`, the `DaemonSocket` precedent), the third AVF vsock port (the control+egress pattern), the agent's guest-loopback byte pump — all injected by `resolve_launch` as platform plumbing (the fix-#6 principle), present iff the recipe's `endpoint_config` targets the broker.
8. `proxenos://broker` sentinel: validated at registration, translated at launch per the flavor's `/v1`-suffix convention (the third translation site; translate-never-concatenate).
9. The recipe re-convergence: seed **`claude-code`** (broker, anthropic flavor, `model_override: "proxenos/small"`); `-local`/`-api` kept as documented variants.
10. The flagship live validation on **both** backends: in-sandbox `claude` → daemon → local oMLX (0016's resolution proven, both prongs); a hosted-bound live variant when a key is present.
11. `/v1/embeddings` typed not-supported (generative-only); 0016 status updated (resolved-for-brokered; direct plain-HTTP stays refused **by design**); docs, invariants, README as-built, **`0.7.0`**.

## Non-goals

- **Cross-flavor translation** (Anthropic request → OpenAI-only backend or vice versa) — v1.x; the flavor filter is the honest v1 answer.
- **Embedding/reranker routing** — no such pools exist (phase-2 generative filter); arrives with `pool_kind` if ever.
- **An `LlmInference` capability** — possession of the per-sandbox channel is the grant in v1; first-class inference capabilities are a v2 multi-principal question (recorded in the design-notes).
- **TLS, non-loopback host listening, or any egress-proxy change** — the channel design makes all three unnecessary; the CONNECT-only invariant is untouched.
- **Request/response content inspection** beyond `{model, stream}` — no prompt logging, no content policy, no token accounting (v1.x/phase-8 concerns).
- **The async-status pattern** (`future/0018`) — streaming responses are the *response*, not a status channel; 0018's trigger remains phase-8 unless 7.x finds the machinery adjacent enough to land early (executor may flag, not build).
- **Prefill/decode-ratio + latency scoring** — the reserved `RouteRequest` fields stay unscored (phase-6's deferral holds; the endpoint does not guess them from request shape in v1).

## Background

### What it consumes

Everything is in place: the routing engine with ranked chains and explanations (6), aliases as the drift-tolerant naming layer (6), `RouterState` as the deliberately-unfed interface (6.3's bare-`Arc` comment names this phase as the wrapper-swapper), the resolver with its bind-time narrowing and append-only consumer set (5, narrowed at 6.4), the per-sandbox channel *precedents* on both platforms (`Mount::DaemonSocket` from fix #6; the AVF control+egress two-port pattern), the agent entrypoint (which already spawns per-exec worker threads — the pump is one more), and the `/v1`-suffix convention with its two existing translation sites (4.7).

### The 0016 resolution, precisely scoped

0016 documented two prongs that block in-sandbox plain-HTTP *direct-to-backend* inference: proxy-aware clients bypass the proxy for loopback targets, and plain-HTTP through a proxy means absolute-form requests the CONNECT-only egress refuses. The brokered channel kills both *for the brokered path*: the proxy is simply not on the path, and guest-loopback is the design rather than the bug. **Direct plain-HTTP to a host-local backend remains refused, and that is correct** — 0016's status moves to resolved-for-the-brokered-path with the direct path's refusal documented as posture, not gap. The `claude-code-local` variant (which targets the oMLX host directly) remains subject to it — that recipe works at host level and stays the documented escape hatch, not the default.

### Why the flagship matters

In-sandbox Claude Code → daemon → local oMLX is the project's founding goal: a sandboxed harness on local inference with brokered policy. Phase-4 proved the harness half (sandboxed Claude Code works, hosted); phase-5 proved the hosted loop end-to-end; phases 1–6 built the registry/routing substrate. This phase closes the loop on local — and via an alias default, so the seeded recipe works out-of-box on whatever the operator serves.

## Architecture

### The server (7.1)

`axum` router in the daemon: `POST /v1/messages`, `POST /v1/chat/completions`, `GET /v1/models`, `POST /v1/embeddings` (typed not-supported), a health route. Two ingress sources feed the same router: the opt-in host TCP listener and the per-sandbox channels (each accepted channel connection is served with the sandbox's identity bound into request extensions — attribution is structural, decision 5). Flavor-correct error-body helpers (the OpenAI `{"error":{...}}` and Anthropic `{"type":"error",...}` shapes) used by every failure path.

### Dispatch (7.2)

Per request: lenient parse (`{model, stream}` via `serde_json::Value` — the body is otherwise opaque), build `RouteRequest` (target = the model string; flavor from the path; `allow_hosted` from the alias only — no request-level widening surface exists over HTTP in v1, deliberately), `decide()` against a fresh snapshot, emit `route.decided` (requestor-context appended), rewrite `model`, attach the backend credential iff bound (resolver, `"endpoint_dispatch"`), forward via `reqwest`, stream/return the response. `RouterState.increment(backend)` before the forward, balanced decrement on every exit. Failover per decision 6.

*Dated note (2026-12-24, the review of #1069):* a body is no longer parsed into a `serde_json::Value`. It is checked as JSON whole, and only its top level is read (`docs/architecture/invariants.md`, the bullet on the model rewrite). The text above stands as recorded.

### Streaming (7.3)

`stream: true` → the backend's SSE response body is forwarded as a byte stream (`reqwest` bytes stream → `axum` body), no SSE parsing, no buffering beyond transport chunks. Client disconnect drops the axum body → the reqwest request aborts → the backend sees cancellation → decrement. The wiremock suite covers: both flavors streaming, mid-stream backend death (propagates, no retry), client cancel (backend request observed-cancelled, counter balanced).

### The channel (7.4)

- `Mount::InferenceSocket` → `/run/proxenos/inference.sock` (Linux): the daemon binds one UDS per sandbox (per-sandbox socket files under the runtime dir), `resolve_launch` appends the mount after recipe binds iff the recipe targets the broker (the fix-#6 site, same placement).
- AVF: a third per-VM vsock listener port, allocated alongside control + egress (the existing per-VM port plumbing).
- The agent pump: on a spec directive (rides the existing spec→cmdline/JSON plumbing), listen `127.0.0.1:<const>` in-guest, forward bytes to the channel per accepted connection (a thread per connection, the exec-worker thread precedent). Dies with the agent; no lifecycle of its own.
- `proxenos://broker` translation in `resolve_launch`: anthropic flavor → `http://127.0.0.1:<const>` (no `/v1` — the SDK appends), openai flavor → `http://127.0.0.1:<const>/v1` (the suffix convention's third site, with the 4.7 rule cited at the code).

### The live validation (7.4, the flagship)

Both platforms: `recipe_launch` the seeded `claude-code` → in-guest `claude -p` round-trip → assert the response came **through the daemon** (a `route.decided` entry with `sandbox:<id>` attribution and the selected local pool) → oMLX served it. Plus: the alias default proven (no `model_override` edit needed), the dummy-key strip proven (oMLX keyless sees no auth header; a keyed variant if cheap), and a hosted-bound variant (`allow_hosted` alias) when `PROXENOS_LIVE_INTERNET_TESTS` + a key are present. Manual/ignored gating per the 4.7/5.5 pattern.

## Implementation plan

### Milestone 7.1 — Server skeleton (Session A; 2 days)
`axum` dep (flagged), the router + both ingress paths (host listener opt-in; a stub channel acceptor the 7.4 transport will feed), `/v1/models`, embeddings-not-supported, error-body helpers, request-extension attribution plumbing. Wiremock-free unit tests of shapes; the host listener e2e'd directly.

### Milestone 7.2 — Non-streaming dispatch (Session A; 3 days)
The flavor filter stage (routing crate: one new `FilterStage` + `RouteRequest` field + scenario-table rows), the dispatch path per §architecture, the consumer-set append + tripwire, failover, `route.decided` with requestor context (append-only payload field), flavor-correct errors. Wiremock both flavors: success, rewrite asserted at the mock, dummy-key stripped, failover hop, exhaustion, no-eligible.

### Milestone 7.3 — Streaming (Session A; 2–3 days)
Byte pass-through, cancellation propagation, counter balance on all exits, no-mid-stream-retry pinned by test. Wiremock SSE suites per §architecture.

### Milestone 7.4 — The channel + re-convergence + the flagship (Session B; 3–4 days; Fable 5 high, max reserve)
The Linux mount + AVF port + agent pump + sentinel translation + the `claude-code` seed + the live validations on both platforms. This is the unknown-unknowns milestone — live-found bugs get the fix+pinned-test+commit-entry treatment, with stop-and-ask if any fix would touch a normative posture (the 4.7 discipline verbatim).

### Milestone 7.5 — Close (Session B; 1–1.5 days)
`docs/architecture/endpoint.md` (the surface, the channel, the flavor filter, the rewrite, the credential rules, failover, attribution); 0016 status update per §background; invariants (below); README as-built (embeddings delta; the recipe arc completion); CLAUDE.md; **`0.7.0`** + ledger + the PRD as-built pass.

## Normative invariants (what reviewers must protect)

- **The egress proxy is not on the inference path and is not modified.** The channel is dedicated per-sandbox plumbing; CONNECT-only stands.
- **Client-supplied credentials die at ingress** — stripped, never logged, never forwarded, never compared. Backend credentials attach only via the bind-time resolver narrowing (consumers now `["backend_probe","pool_calibrate","endpoint_dispatch"]`, append-only).
  *(2026-12-24, rr-operator-http-key-1: the host listener now asks every caller for one key. The key names no caller. See `future/0179`.)*
- **The model rewrite is the only body mutation**; everything else forwards verbatim, both directions.
- **No mid-stream failover, ever.** Before-first-byte chain-walking only.
- **Attribution is structural** (the channel is the identity); `route.decided` fires per request.
- **`RouterState` counters balance on every exit path.**
- **The channel exists iff the recipe targets the broker** — injected by `resolve_launch` as platform plumbing, never recipe content (fix-#6 extended).
- (Reaffirmed) the `/v1`-suffix convention: translate, never concatenate — now three sites.

## Testing strategy

Wiremock is the phase's center of mass (7.2/7.3: both flavors × success/streaming/failover/cancel/exhaustion, the rewrite and the strip asserted at the mock); routing scenario rows for the flavor stage; the channel proven by the live suites on both platforms (the only honest test of guest plumbing — the 4.7 lesson); the host listener e2e'd in CI (it needs no guest); tripwires (consumer set, filter stages if enumerated); counter-balance asserted via wiremock exits.

## Acceptance criteria

1. Both flavor surfaces + `/v1/models` + embeddings-not-supported on the opt-in host listener (default off, loopback-only enforced).
2. The flavor hard-filter with near-miss attribution; scenario rows landed.
3. Dispatch per the locked decisions: rewrite-only mutation, ingress strip, resolver attach with the appended consumer + tripwire, failover before-first-byte, flavor-correct errors naming the gate when applicable.
4. Streaming pass-through with cancellation and balanced counters, pinned by wiremock.
5. `route.decided` per request with requestor context; kinds stay **43**.
6. The channel on both platforms (mount / third port / pump), injected iff broker-targeted; the sentinel translated per the suffix convention.
7. `claude-code` seeded per decision 7; `-local`/`-api` documented as variants.
8. **The flagship passes on both backends**: in-sandbox `claude` → daemon → local oMLX, attribution and pool selection asserted via `route.decided`. (Any failure is a finding to triage, not an auto-close — this one *is* the phase's goal; the 4.7 goal-with-fallback framing does not apply here.)
9. 0016 updated (resolved-for-brokered; direct refusal documented as posture); `endpoint.md`; invariants; README as-built; **`0.7.0`** with the PRD as-built pass.
10. Standard gate green; `axum` the only new dep; no egress-proxy diff.

## Risks and open questions

- **Claude Code against the brokered Anthropic surface** — the residual unknown: the dummy key + base-URL pattern is proven at 4.7/5.5, but the brokered hop adds the rewrite and the strip; the alias default should *retire* the model-name friction rather than add to it. The flagship is acceptance #8 with no fallback clause — if Claude Code balks, that is a finding to fix, not route around.
- **The AVF third port + pump** — the 4.7-class plumbing risk; Session B's config exists for exactly this.
- **Streaming subtleties** (cancellation propagation through two HTTP hops, chunked-transfer edge cases) — wiremock-pinned; the live flagship is the integration truth.
- **Per-sandbox UDS lifecycle** (socket files orphaned on crash) — the daemon's existing runtime-dir hygiene extends; executor grounds the cleanup path.
- **`axum`** — the one new dep; version-pinned, workspace-managed.

## What this phase does NOT cover

Cross-flavor translation (v1.x); embeddings/`pool_kind`; an inference capability (v2); TLS/non-loopback exposure; content inspection/token accounting; the 0018 async pattern (phase-8 trigger); PTY attach (phase-8's first milestone, per the harness-architecture discussion).

## Open questions deferred to implementation

- The in-guest pump port constant (lean: one well-known constant, documented; per-recipe override only if a real collision appears).
- `RouterState` interior-mutability shape (atomics vs `RwLock` — executor's call, note which; balance is the invariant either way).
- Whether the host listener serves `/v1/models` without any sandbox running (it should — it is the operator's smoke-test surface; lean yes).
- Per-sandbox UDS path scheme under the runtime dir (executor grounds against the existing socket hygiene).

## As-built notes (7.5 close-out pass)

Resolved open questions: the pump constant is **52002** — one number for the AVF
vsock port AND the guest-loopback TCP port (`proxenos_sandbox::inference::INFERENCE_PORT`);
`RouterState` is a `Mutex<HashMap>` with an RAII `InFlightGuard` (balance pinned by the
wiremock exit-path suite); the host listener serves `/v1/models` with nothing running;
the inference UDS lives in the per-sandbox control dir (`inference.sock` beside
`daemon.sock` — the egress.sock carry, zero new OCI mounts, cleanup rides the existing
dir wipes).

Deviations from this spec, each planner-reviewed:

1. **Decision 7 corrected** (the substantive one): the seed's `model_override` is
   `"proxenos/default"` — a new fifth seeded alias of new target kind
   `AliasTarget::Any` (no class floor; a policy target) — not `"proxenos/small"`,
   whose class floor correctly excludes the unclassified pools every fresh install
   has (no adapter reports parameter counts). Floors/gate/scorer untouched; full
   rationale in the amended design notes. Goal #9 / acceptance #7 read with this
   substitution.
2. **NO_PROXY injected, not assumed** (decision 1's amendment; live-found bug #1).
3. **Client request headers forward verbatim** minus the ingress strip +
   hop-by-hop (live-found bug #3 at the hosted run — `anthropic-beta` gates body
   fields). The §architecture "forward verbatim" language always covered this; the
   7.2 as-built under-delivered until 7.4.
4. **The suffix convention's site count**: §"The channel (7.4)" calls the broker
   translation "the third site" — it is the **fourth** (7.2's dispatch
   `inference_url` was already the third).
5. **Seed generations are sentinel-gated per-generation** (recipes v2 + aliases v2)
   so the new seeds land once on existing state dirs while operator removals keep
   surviving restarts — an unspecced mechanism the seeding rule required.
6. Goal #10's hosted-bound variant is recorded on AVF (the `allow_hosted` alias
   path, bind-time credential); two test-side live findings rode it (dated catalog
   ids; harness-visible alias names → the `harness-recipes.md` runbook note).

Live-found bugs: four, each fix + pinned test + commit-body entry (`ce4a492`).
Audit kinds stayed **43**; `axum` stayed the only new dep; the egress-proxy diff
across the phase is **empty**.
