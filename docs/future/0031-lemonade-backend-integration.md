# 0031 — Lemonade backend integration (Strix Halo) and the reasoning-preservation fork

**Severity:** Deferred feature.

**Status:** **Deferred pending upstream.** `BackendKind::Lemonade` is reserved
(`proxenos-pools` codec `BackendKindLemonade`; `types.rs` — "Lemonade on AMD,
fronts ROCm / Vulkan / FastFlowLM"); no adapter exists. The integration forks
into two very differently-sized paths depending on how Lemonade upstream resolves
its Anthropic-endpoint reasoning handling (issue #1370 / PR #1423). This stub
records the decision, the locked findings from the deployment + integration
deep-dive, and the trigger — so a future session does not re-derive them, or
commit to the expensive path while the cheap one is about to become available.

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

Building Path B now risks investing in an invariant-overturning subsystem that
upstream is about to make unnecessary. The correct move is to wait for #1423 (or
its successor) to resolve, pin and validate that Lemonade version, and *then*
choose Path A (cheap, invariant-preserving) or Path B (expensive,
invariant-breaking) based on whether the pinned build preserves thinking on the
Anthropic endpoint. Until then, if a Lemonade backend is wanted at all, the honest
stopgap is the **thinking-dropping Anthropic-endpoint pass-through** (Path A's
mechanics without the reasoning), explicitly labeled as the accommodation it is.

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

Revisit when **PR #1423 (or the Anthropic-endpoint rework that supersedes it)
merges** and a pinned Lemonade release can be validated for one question: *does the
Anthropic endpoint preserve reasoning as `thinking` content blocks?* Yes → Path A
(the phase-9 drop-in). No → reassess Path B against its full cost (the `0026`
invariant + the routing-model change + the streaming translation), including
whether a second OpenAI-only backend has arrived to share the translation
investment. Either way, `BackendKind::Lemonade` + the auth boundary + the
NPU-fallback routing + the version pin are common groundwork.

## References

- `future/0026` (thinking-models-on-the-endpoint) — the general structured-vs-inline
  reasoning concern and the **verbatim-forwarding invariant** Path B would overturn.
- v1.0/phase-9 (`BackendKind::LmStudio`) — the dual-flavor drop-in template (Path A).
- v1.0/phase-7 — the deferred cross-flavor translation (Path B finally builds it).
- Deep-dive: "Running Lemonade server on Bazzite for Strix Halo" — deployment eval
  + the proxd integration decisions distilled above.
- Upstream: `lemonade-sdk/lemonade` issues #1370, #1511; PR #1423;
  `docs/server/server_spec.md` (the "initial" Anthropic endpoint scope).
