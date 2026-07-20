# future/0031 — Lemonade backend integration (Strix Halo) and the reasoning-preservation fork

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking v1.0/v1.x; `BackendKind::Lemonade` is reserved
> (`proxenos-pools` codec + `types.rs`) with no adapter. Forks into two
> differently-sized paths pending how Lemonade upstream resolves its
> Anthropic-endpoint reasoning handling (issue #1370 / PR #1423→#2187). **Build-vs-adopt
> spike resolved 2026-06-30: stopgap-and-wait; build-pairwise-not-adopt if
> forced.** Trigger = upstream native `/v1/messages` preserves thinking (vLLM +
> llama.cpp already do; Lemonade in-flight), or v1.x AMD / Strix Halo demand.
> **Note:** **Deferred pending upstream.** `BackendKind::Lemonade` is reserved
> (`proxenos-pools` codec `BackendKindLemonade`; `types.rs` — "Lemonade on AMD,
> fronts ROCm / Vulkan / FastFlowLM"); no adapter exists. The integration forks
> into two very differently-sized paths depending on how Lemonade upstream
> resolves its Anthropic-endpoint reasoning handling (issue #1370 / PR #1423).
> This stub records the decision, the locked findings from the deployment +
> integration deep-dive, and the trigger — so a future session does not
> re-derive them, or commit to the expensive path while the cheap one is about
> to become available. A **build-vs-adopt spike (resolved 2026-06-30, § below)**
> additionally settled *how* Path B's translation would land if it is ever
> built: **stopgap-and-wait now; build-pairwise-natively (not adopt) if
> reasoning-fidelity-now is ever forced; never a permanent IR subsystem.**

## What this is

Lemonade (AMD-sponsored, Apache-2.0, `lemonade-sdk/lemonade`) is the AMD-native
local inference server and the optimal backend for Strix Halo (Ryzen AI Max+
395): it fronts the iGPU via `llamacpp` vulkan/rocm (gfx1151) and — uniquely among
the candidates — the XDNA2 NPU via `flm`. It speaks OpenAI, Anthropic, and Ollama
APIs. `BackendKind::Lemonade` was reserved for it long ago (proto tag 4, local
1–99 range).

Deployment is the **operator's** concern, already settled in the deep-dive
("Running Lemonade server on Bazzite for Strix Halo"): rootless podman with device
passthrough (`/dev/dri` + `/dev/kfd` for the GPU, `/dev/accel/accel0` for the
NPU), managed via Quadlet/systemd-user units, with the GPU and NPU run as
**separate server processes on separate ports** (→ two `Lemonade` registrations in
proxd, not one). The NPU path additionally needs host `iommu=pt` + a compatible
`amdxdna` kernel/firmware that cannot be containerized away. proxd's only job is to
broker to the resulting endpoint(s); it never manages the engine (the standing
"never manage the engine" tenet — cf. `future/0028`).

So the *backend-adapter* shape is the familiar one. What makes this its own phase
— and what defers it — is the reasoning fork.

## The fork that defers it

The deep-dive's load-bearing finding: **Lemonade's Anthropic endpoint
structurally drops model reasoning.** The `thinking` parameter is ignored, and the
endpoint is documented as an "initial Anthropic Messages compatibility endpoint"
whose scope is "common fields (model, messages, system, max_tokens, temperature,
stream, basic tools)," with "unsupported Anthropic-specific fields ignored and
surfaced via warning" (`server_spec.md`). Extended thinking is in that ignored
bucket. Meanwhile the **OpenAI endpoint emits `reasoning_content`** as a separate
delta field — but in a **non-standard** form (it streams `reasoning_content`
*instead of* `content` during the reasoning phase), which is exactly why standard
OpenAI clients break on it (issue #1370: `@ai-sdk/openai-compatible` resets the
connection because it never sees a `content` field).

The product goal is thinking end-to-end, surfaced as a separate intermediate block
in the UX (the thinking-stripping in current work is an accommodation, not the
end-state). That goal forks the integration into two paths of very different cost.

## Path A — Lemonade as an LM-Studio-style drop-in (preferred, cheap)

**If** upstream makes Lemonade's Anthropic endpoint preserve reasoning (emit
`thinking`-type content blocks), Lemonade becomes a dual-flavor backend exactly
like LM Studio (v1.0/phase-9). proxd consumes the **native Anthropic endpoint**,
forwards verbatim (the model-id rewrite stays the only body mutation —
`future/0026`, `endpoint.md`), and `flavor_admits_kind` admits `Lemonade` on
**both** the Anthropic and OpenAI arms. No translation. This is essentially a
phase-9 template fill: the adapter (probe Lemonade's model list, residency from
whatever load state it exposes, the dual-flavor wiring), the auth boundary, the
NPU-fallback routing, the version pin. Small — and it keeps the endpoint's
**verbatim-forwarding invariant** (`future/0026`) intact.

## Path B — OpenAI endpoint + reasoning translation (fallback, expensive, invariant-breaking)

**If** upstream does *not* fix the Anthropic endpoint, preserving reasoning forces
proxd to consume the **OpenAI endpoint** and build the bidirectional
**Anthropic↔OpenAI translation** that phase-7 explicitly deferred as "not easy; a
half-faithful layer is worse than an honest filter." The translation maps
Anthropic requests → OpenAI requests (system/messages/tools/params) and OpenAI
responses → Anthropic responses (`reasoning_content` → `thinking` blocks,
`content` → text, `tool_calls` → `tool_use`, `finish_reason` → `stop_reason`),
including the hard part — **streaming SSE delta mapping** with faithful
reasoning/content/tool-call interleaving.

Two things make Path B much heavier than its LOC suggests:

1. **It overturns `future/0026`'s verbatim-forwarding invariant.** Today the
   endpoint forwards body/content verbatim and "must not entangle itself with
   per-model, per-backend output quirks" — the model-id rewrite is the only body
   mutation, both directions. Path B is precisely that entanglement: the first
   semantic body translation in the broker. `0026` drew this line deliberately;
   Path B crosses it. That is an architectural commitment, not just a feature.

2. **It changes the flavor/routing model.** `flavor_admits_kind` is currently a
   *hard filter* — an Anthropic request only routes to a backend that natively
   speaks Anthropic. Translation *decouples* harness flavor from backend flavor
   (an Anthropic Claude Code request reaches an OpenAI-only backend via
   translation), which means a "reachable-via-translation" notion in the routing
   filter and a translation step in dispatch — a routing-core change, deserving
   its own ADR. (Upside: the translation is reusable for any OpenAI-only /
   `reasoning_content`-emitting backend — vLLM-CUDA, DeepSeek-served models — so
   it is not strictly Lemonade-specific work, and a second such backend would
   share the cost.)

Path B is plausibly the largest phase since the early ones.

## Why this is deferred now, not built

The reasoning behavior is in **active upstream flux**, and Path B's justification
has a credible expiry:

- **Issue #1370** (opened 2026-03-14; **open, no assignee / label / milestone /
  linked PR**) — the `reasoning_content`-in-deltas breakage, and confirms
  `thinking: false` is ignored. Filed and visible, but unowned and uncommitted.
- **Issue #1511** (2026-04-02) — the inverse: `enable_thinking=false` is also
  ignored (fixable only via `LEMONADE_LLAMACPP_ARGS`). The thinking-control flags
  are broken in both directions.
- **PR #1423** (`sawansri/anthropic-api`, "Use llama.cpp's Anthropic API
  implementation," CI failing at time of writing) — **active work rewriting the
  very endpoint** whose reasoning behavior Path B routes around. If this (or a
  successor) lands and the Anthropic endpoint preserves thinking, Path A becomes
  available and Path B's Lemonade-specific motivation evaporates.
  **(Update 2026-06-30: #1423 has since closed in favour of the draft **PR #2187**,
  which *does* parse `<think>` → `thinking` content blocks with streaming support —
  and #1423 itself moves Lemonade to *delegate* `/v1/messages` to llama.cpp/vLLM via
  an `IAnthropicServer` capability, deleting ~750 lines of its own in-process
  translation. Meanwhile vLLM (#33671, merged) and llama.cpp (#20090, fixed) already
  preserve reasoning on their native `/v1/messages`. The gap is closing on all three
  local engines — see the Trigger.)**

Building Path B now risks investing in an invariant-overturning subsystem that
upstream is about to make unnecessary. The correct move is to wait for #1423 (or
its successor) to resolve, pin and validate that Lemonade version, and *then*
choose Path A (cheap, invariant-preserving) or Path B (expensive,
invariant-breaking) based on whether the pinned build preserves thinking on the
Anthropic endpoint. Until then, if a Lemonade backend is wanted at all, the honest
stopgap is the **thinking-dropping Anthropic-endpoint pass-through** (Path A's
mechanics without the reasoning), explicitly labeled as the accommodation it is.

## Build-vs-adopt spike (resolved 2026-06-30)

Before ever committing to Path B's cost, a focused spike settled one question: if the
translation is built, does proxd **adopt** an existing Rust conversion core in-process,
**build** it natively, or keep **deferring**? Method: five Rust vendoring candidates
inspected at pinned commits (one Sonnet-5 subagent each, file-level evidence) against five
axes — extractability (a clean in-process cut, or welded to a server/runtime?), license
(AGPL-vendor-compatible?), fidelity (request / response / **streaming SSE delta** /
`reasoning_content`→`thinking` / `tool_calls`→`tool_use` interleave / **thinking+signature
across a tool round-trip** / the non-standard #1370 shape), maturity/supply-chain, and
removability — plus an oracle/reference survey.

**Verdict: keep deferring (stopgap-and-wait). If reasoning-fidelity-now ever becomes a hard
requirement before upstream lands, BUILD pairwise natively — do NOT adopt. Never a permanent
IR subsystem.**

### Why adopt is rejected

Four of five candidates lack the load-bearing half — the **reverse, Anthropic-as-a-server
direction** (parse an inbound Anthropic request; emit an outbound Anthropic SSE response with
`content_block_start/delta/stop` + thinking-block bookkeeping). They are *client* libraries or
gateways that assume the upstream already speaks the client's wire format:

- **llm-connector** (MIT, `lipish/llm-connector`@16a9269) — every provider adapter only
  builds-request-*to* / parses-response-*from* that provider; the reverse Anthropic-emission
  direction does not exist anywhere. Would supply only the OpenAI-facing half proxd's
  `OpenAiCompatibleAdapter` already covers. (Its incremental `<think>`-tag / reasoning-only-chunk
  parser in `src/sse.rs` is worth reading as a reference.) Solo-maintained; pulls `chrono`
  (proxd is `time`-only).
- **temm1e-providers** (MIT *declared, no LICENSE file* — trust-path blocker, `temm1e-labs/temm1e`@7cb5b5c)
  — its IR `ContentPart` has **no thinking variant**; Anthropic thinking blocks hit an `Unknown`
  catch-all and are silently dropped (tested behaviour, not an oversight).
- **AISIX** (Apache-2.0, `api7/aisix`@fd80c72) — **zero** thinking/signature support
  (grep-confirmed across the proxy handler + both provider files); its IR carries a
  `reasoning_content` field that *nothing reads* (dropped at the Anthropic encoder). Text +
  tool_calls only.
- **smg** (Apache-2.0, `lightseekorg/smg`@7ff6e03) — **welded**: no A↔O conversion exists at
  all; each protocol is built independently off smg's own gRPC generation stream, and its HTTP
  path relays bytes verbatim. "These are not translation layers — each is a first-class
  implementation" (its own docs). Architecturally built to *avoid* what proxd needs.

The one fidelity-complete candidate — **TensorZero** (Apache-2.0, `tensorzero/tensorzero`@62eb8f6:
full thinking+signature round-trip, separate `ThinkingDelta`/`SignatureDelta`, a `(type,id)`-keyed
order-agnostic streaming merge, #1370 handled via independent per-field checks, production-tested) —
is **archived / company-defunct since 2026-06-12**. Adopting it means vendoring ~4–8 K LOC of
reshimmed extract into a security daemon's trust path that *nobody maintains* — failing the
spike's "nearly-free, trivially-removable" bar. The genuinely-reusable small pieces (the #1370
independent-per-field fix) are trivially writable.

### Two structural findings that outlast the candidate choice

1. **The thinking-block `signature` is fabricated for every local-model approach** (vLLM emits
   `uuid.uuid4().hex`; universal across the surveyed implementations — no OSS model has real
   cryptographic provenance to forward). "Faithful thinking-across-tool-turns with *real*
   signatures" is **structurally unavailable** whether proxd builds, adopts, or waits. If proxd
   ever emits one, it is a **locally-synthesized / opaque** token from day one (the
   `SandboxControlHello.nonce` / `Secret` discipline), never an authenticity claim.
2. **Three independent codebases converge on the identical #1370 fix** (LiteLLM
   `is_chunk_non_empty` / PR #23694, vLLM's reasoning handling, anthropic-proxy-rs `stream.rs`):
   treat each delta field (`content` / `reasoning_content` / `tool_calls`) as independently
   present-or-absent per chunk; never gate emission of one on the presence of another. That is
   the known structural answer for a native build — small and clear.

### The build (if forced): pairwise, not IR; with an oracle harness, not a live dependency

- **Pairwise Anthropic↔OpenAI, not a general IR.** At two wire flavors (v1.1 Lemonade + v1.2
  vLLM are *both* OpenAI-compatible-flavored — no third distinct wire format on the roadmap), an
  IR is premature abstraction (the repo's own "no generic parameters before a second call site").
  Keep llm-rosetta's reasoning-aware hub-and-spoke IR design *on file* as the architecture to
  switch to **iff** a genuine third wire format appears (a native Gemini backend, or the mesh
  cross-node protocol per ADR 0010/0012) — that is the crossover trigger, not before.
- **Canonical reference:** vLLM's `vllm/entrypoints/anthropic/serving.py` (Apache-2.0) — the
  architectural mirror (Anthropic ingress → internal OpenAI → back to Anthropic SSE), small
  enough to read end-to-end; copy its `BlockState` SSE sequencer, *not* its synthetic signature.
- **Differential oracles + fixtures:** LiteLLM (primary) + anthropic-proxy-rs (secondary, Rust)
  driven against a hand-written stub OpenAI-compatible backend emitting the six real shapes
  (interleaved text+tool_calls; reasoning co-occurring with content; the literal #1370
  reasoning-only phase; a multi-turn tool round-trip echoing a prior thinking block + signature;
  redacted_thinking; parallel tool_calls); agreed diffs promoted to committed golden `*_table.rs`
  fixtures replayed with no network at `cargo nextest` time (the no-live-network-in-tests
  discipline). The oracle harness is curation-time only — valuable for a native build *and* as
  regression fixtures if proxd ends up consuming upstream's native endpoints instead.

### What proxd owns regardless (no candidate provides these)

The **fidelity-driven cross-flavor routing** (relax the `flavor_admits_kind` hard filter for a
deliberate *consume-the-OpenAI-endpoint-to-preserve-reasoning* path — its own ADR; a new
`FilterStage`, `FilterStage` already being `#[non_exhaustive]`) · the `backend_flavor` threading
distinct from the request flavor (`dispatch.rs` forward path) · the verbatim-forwarding
**carve-out** (translation only on that path; same-flavor stays byte-verbatim — a scoped
exception to `future/0026`, not a deletion) · the #1370 shim · audit attribution (`route.decided`)
· the auth boundary · the signature-as-opaque discipline · the common groundwork below · and the
**removal/teardown plan** for when upstream closes the gap.

## Locked decisions from the deep-dive (common to both paths unless noted)

- **proxd owns the auth boundary.** Lemonade fail-opens (warning only) when bound
  to `0.0.0.0` without a key; proxd must enforce auth (`LEMONADE_API_KEY` /
  `LEMONADE_ADMIN_API_KEY`, or bind localhost-only). Both paths.
- **NPU endpoint = fallback-with-retry.** The FLM `substr` crash on short prompts
  makes the NPU instance less reliable than the GPU one; route GPU-primary,
  NPU-fallback-with-retry. Both paths (a routing/failover concern, orthogonal to
  flavor — two `Lemonade` registrations, one preferred).
- **Pin the Lemonade version.** The `reasoning_content` shape *and* the endpoint
  semantics are tied to #1370/#1423 and moving; pin and validate. Doubly true
  here — the pinned version is also what decides Path A vs Path B.
- **OpenAI endpoint; `reasoning_content` → `thinking`, `content` → text** —
  Path B only.
- **Deployment (operator):** podman rootless + device passthrough + Quadlet;
  GPU+NPU as two processes = two registrations; NPU needs host `iommu=pt` +
  `amdxdna` kernel/firmware. (The Quadlet silent-comment-stripping →
  SELinux-confinement → silent-NPU-loss footgun and the FLM short-prompt crash
  were both found only by an actual reboot, not by reasoning from config — verify
  against a live instance, the standing fixture-vs-live discipline.)
- **Operational (runbook, not code):** Claude Code's first-turn prefill (65–77s on
  a 30B) is the real UX bottleneck, not decode — KV-cache slot reuse across
  agentic turns is load-bearing for the Claude-Code-through-proxd path.

## Trigger / revisit condition

Revisit when **Lemonade PR #2187 (or the Anthropic-endpoint rework that supersedes
it) merges** and a pinned Lemonade release can be validated for one question: *does
the native `/v1/messages` endpoint preserve reasoning as `thinking` content blocks?*
Yes → Path A (the phase-9 drop-in). No → reassess Path B against its full cost (the
`0026` invariant + the routing-model change + the streaming translation) — and, per
the spike above, **build pairwise natively, do not adopt**. Either way,
`BackendKind::Lemonade` + the auth boundary + the NPU-fallback routing + the version
pin are common groundwork.

**Status check 2026-07-15 — the trigger has NOT fired.** #2187 is out of draft
(ready for review, last commit 2026-07-14) but still open. What *did* merge
(2026-07-12) is the sibling fix **PR #2664** ("forward ctx_size to auto-loaded
models," closes #2663): its sole `/v1/messages` touch threads the request
body's `ctx_size` into auto-load — real progress on the auto-load-at-4096
failure class, but the Anthropic wire format carries no `ctx_size`, so Claude
Code gains nothing directly. The actual Claude-Code blocker, **issue #2662**
(the endpoint silently drops inline `role: system` messages,
`thinking: {type: adaptive}`, and top-level `metadata` → empty `end_turn`
responses), remains OPEN — its fix **PR #2673 was closed UNMERGED** (only its
ctx_size portion re-landed as #2664). #1370 is also still open (its
claimed-fix PR #2450 likewise closed unmerged; successor #2452 open).
Stopgap-and-wait stands; the event to watch is #2187 merging.

The broader signal strengthens the wait: the reasoning gap is closing on **all three**
local engines, not just Lemonade. vLLM's native `/v1/messages` already emits `thinking`
(issue #29915 → **PR #33671, merged**); llama.cpp added thinking-block support to its
Anthropic Messages API (**issue #20090, fixed**); and Lemonade's own in-flight work
(**PR #2187**, draft) both parses `<think>`→`thinking` *and* moves to delegate
`/v1/messages` to llama.cpp/vLLM (**PR #1423**). The industry's convergent answer is a
native Anthropic endpoint that preserves reasoning — not broker-side translation — which
is exactly why Path B stays deferred and, if ever forced, stays a deliberately
time-boxed, cheap-to-delete bridge.

## References

- `future/0026` (thinking-models-on-the-endpoint) — the general structured-vs-inline
  reasoning concern and the **verbatim-forwarding invariant** Path B would overturn.
- v1.0/phase-9 (`BackendKind::LmStudio`) — the dual-flavor drop-in template (Path A).
- v1.0/phase-7 — the deferred cross-flavor translation (Path B finally builds it).
- Deep-dive: "Running Lemonade server on Bazzite for Strix Halo" — deployment eval
  + the proxd integration decisions distilled above.
- Upstream: `lemonade-sdk/lemonade` issues #1370, #1511, #2662 (Claude Code
  empty responses — dropped fields), PRs #1423 (closed) / #2187 (open,
  ready-for-review as of 2026-07-15) / #2664 (merged — ctx_size auto-load
  forwarding only) / #2673 + #2450 (closed unmerged); vLLM issue #29915 →
  PR #33671 (merged); llama.cpp issue #20090 (fixed);
  `docs/server/server_spec.md` (the "initial" Anthropic endpoint scope).
- Build-vs-adopt spike (2026-06-30) — vendoring candidates inspected at pinned
  commits: `lipish/llm-connector`@16a9269 (MIT), `temm1e-labs/temm1e`@7cb5b5c (MIT,
  no LICENSE file), `api7/aisix`@fd80c72 (Apache-2.0), `lightseekorg/smg`@7ff6e03
  (Apache-2.0), `tensorzero/tensorzero`@62eb8f6 (Apache-2.0, archived). Oracle /
  reference survey: LiteLLM (`BerriAI/litellm`, MIT — primary diff oracle;
  `is_chunk_non_empty` / PR #23694), vLLM `entrypoints/anthropic/serving.py`
  (Apache-2.0 — canonical mapping reference), `m0n0x41d/anthropic-proxy-rs` (MIT —
  secondary Rust oracle), `Oaklight/llm-rosetta` (MIT — the IR-vs-pairwise reference
  architecture, arXiv 2604.09360).
