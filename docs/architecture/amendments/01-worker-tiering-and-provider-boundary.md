# Architecture Amendment 01 — Worker Tiering and Provider Boundary

> **Status:** Accepted
> **Date:** 2026-05-04 (original drafting); 2026-05-20 (filed into docs workspace from code repo `docs/phase-2-capability-amendment.md`)
> **Amends:** [architecture/principles.md](../principles.md) — refines Principle 11; adds Principle 13.
> **Related:** [amendments/02-inference-backends.md](./02-inference-backends.md), [amendments/03-fleet-product-v1.md](./03-fleet-product-v1.md)
>
> **Provenance note:** This file is the canonical Worker Tiering / Provider Boundary amendment originally drafted in conversation on 2026-05-04. The same content is also present in the code repo at `docs/phase-2-capability-amendment.md` — that filename is misleading (the doc predates the capability system's Phase 2 implementation) and the in-repo copy will likely be renamed to align with the docs-workspace name. Treat this file as authoritative; if the two diverge, this version wins.

---


This is an amendment to the `project-solenoid` design doc. It refines the orchestration layer in light of three things that were under-specified in the original principles:

- The original tier model (local-small / local-large / hosted-mid / hosted-frontier) collapses two genuinely orthogonal dimensions and routes badly when local hardware enters the picture.
- The provider boundary (OpenAI, Anthropic, Google, Cerebras, Groq, Together, local backends) is a trust and cost surface that deserves a structural commitment, not just an adapter library.
- The planner is the highest-leverage worker in the system and its hosting choice shapes everything downstream. We are taking a position on it.

Nothing in the security-critical core (principles 1–10) changes. This amendment refines principle 11 and adds a new principle covering the provider boundary.

---

## Context the amendment is responding to

The system is intended to run on a small fleet of commodity AI-capable machines (e.g. M5 Max MacBook Pro 128 GB at ~614 GB/s memory bandwidth, Strix Halo systems at ~215 GB/s with 128 GB unified LPDDR5x) plus access to all major hosted inference providers. Local compute is used selectively — when sovereignty, batch economics, or latency wins — not as the default. Hosted providers are used for the planner and for leaves where they win on capability or speed.

A few empirical facts shape the design:

The 3x memory-bandwidth gap between Strix Halo and M5 Max produces ~3x throughput differences on the same model, so identical "local-large" workers on different hardware are not interchangeable. `gpt-oss-120b` (MoE, MXFP4) runs usefully on Strix Halo because active-parameter count rather than total parameter count dominates decode bandwidth. Specialized fast-inference providers (Cerebras, Groq) deliver an order of magnitude more tokens-per-second on open-weight models than GPU-backed providers, which changes the routing calculus for any leaf that wants speculative or fan-out execution. Frontier-API providers (Anthropic, OpenAI, Google) run at 40–130 tok/s but bring the strongest tool-use semantics and the deepest capability, which matters most at the planner.

These are not symmetric tradeoffs. The scheduler needs to see them.

---

## Revised Principle 11 — Multi-dimensional scheduler with concrete worker pools

The earlier statement of principle 11 said: *"Resources are multi-dimensional and cost is first-class. Scheduler decisions are made over a vector of resources — tokens, tool calls, wall-clock time, dollars."* That stays true. The amendment makes it more specific.

**Worker pools are concrete `(host × model × backend)` triples, not abstract tiers.** Examples: `pool:m5max-1:gpt-oss-120b-mxfp4:mlx`, `pool:strix-halo-1:gpt-oss-120b-mxfp4:rocm-wmma`, `pool:anthropic:claude-opus`, `pool:cerebras:llama-3.3-70b`, `pool:openai:gpt-5`. Within a pool, workers are fungible. Between pools, they are not.

**Routing is a policy decision over leaf attributes and pool attributes, not a tier number.** Leaf attributes include capability class (small / mid / large / frontier — minimum required), prefill/decode ratio (document-analysis vs. creative-generation skew), sovereignty class (untainted-ok / sovereignty-required), latency requirement (interactive / batch / background), cost ceiling, and trust profile of inputs. Pool attributes include cost vector (input $/M, output $/M, free-tier quota), sovereignty class (local / hosted-trusted / hosted-aggregator), batch behavior (rewards-batch / penalty-on-batch — Cerebras specifically penalizes batching because its value is per-request latency), prompt-cache locality (resident-model-low-latency-on-reuse / cold-each-call), and concurrency profile (this pool serializes / this pool concurrent-ok). The serialization property matters: a single `gpt-oss-120b` worker on Strix Halo saturates its memory bandwidth and effectively serializes; a hosted Cerebras pool runs 100s of concurrent leaves without contention.

**The resource vector explicitly includes prefill compute and decode bandwidth, not just tokens.** The cost of a leaf is `prompt_tokens × prefill_cost + output_tokens × decode_cost`, with very different ratios per pool. A document-analysis leaf (huge prefill, small output) and a creative-generation leaf (small prefill, huge output) should route differently even on the same logical capability tier.

**Memory is a hard ceiling per local pool.** A 128 GB box running a 90 GB model has ~30 GB headroom for OS, daemon, caches, and workspace state. The scheduler refuses to admit a leaf to a pool if `worker_resident + daemon_resident + leaf_estimated > pool_ceiling`. The daemon should run in a memory cgroup (Linux) or equivalent (macOS resource limits, Windows job objects) to make this enforceable rather than advisory.

**The fungibility property still holds within pools.** A worker dying in `pool:m5max-1:gpt-oss-120b-mxfp4:mlx` is replaced by another worker in the same pool given the durable transcript. Workers do not hold state the kernel doesn't own.

---

## New Principle 13 — Provider boundary

*Each external model provider is a distinct trust and cost domain.* Credentials are per-provider capabilities with attenuable scopes (model class, dollar cap, time window, allowed-callers). Provider responses are content-hashed and recorded in the audit log at the kernel boundary. Aggregating proxies that mediate access to multiple providers (LiteLLM-style unified clients, third-party key-resale routers) are not used in the trust core.

The reasoning. Recent supply-chain incidents demonstrate that the proxy layer is itself an attack surface: the LiteLLM dependency-confusion compromise of March 2026 gave attackers write access to every request and response transiting affected deployments, and investigative reporting has documented malicious-code injection in a meaningful fraction of free aggregator routers (`new-api`, `one-api`, sub2api templates). A unified-SDK abstraction is a single point of compromise across every provider it integrates. For a system whose integrity story rests on structural commitments rather than on policy, the proxy layer cannot be a node of trust.

This means the provider adapter layer is per-provider, talking directly to the upstream API. OpenRouter and similar single-operator services are acceptable as one provider among many (they are operated by a known party with a real business model), but the long tail of resold-key and aggregator routers is categorically excluded.

Credential capabilities follow the existing capability machinery. A capability for "OpenAI key for project X with $50/day cap, models in {gpt-5-mini, gpt-5}, callable only by planner-class tasks" is structurally different from "OpenAI key, full access." The kernel attaches the right key at use time inside the syscall gateway. Per-provider budget enforcement is a first-class scheduler property.

Provider-specific behaviors leak through abstractions and the adapter layer must surface them honestly rather than hide them. Specifically: Anthropic and OpenAI tool-use loops have meaningfully different parallel-call and system-prompt semantics; reasoning-mode models (Anthropic extended thinking, OpenAI o-series, DeepSeek reasoning) charge for and consume thinking tokens that the audit log and budget enforcement must include; prompt caching exists on hosted providers with different semantics and can dramatically change cost per call; local backends have prompt-cache behavior that's different again (resident model can yield very low subsequent-call latency when context is reused). Don't make a leaf-invocation API that perfectly hides these. Do make the scheduler aware of the differences that matter for routing.

---

## Fast-inference providers as a routing dimension

A subset of hosted providers — Cerebras and Groq are the canonical current examples — optimize for single-call latency rather than throughput-per-dollar, delivering an order of magnitude more tokens-per-second on open-weight models than GPU-backed providers (Cerebras at the time of writing reports 1,500–3,000 tok/s on Llama 70B-class and `gpt-oss-120b` workloads). The scheduler doesn't need to treat them as a special tier, but it needs a pool-attribute model rich enough to route to them well, because two routing patterns invert against this class of provider.

**Speculative-K execution becomes economic.** Running K parallel branches of a leaf and reconciling is bottlenecked by latency more than by tokens at frontier-API providers, where K=5 means roughly 5× wall-clock cost. On a fast-inference provider K=5 completes in approximately one-call wall-clock time, which makes speculation a routine pattern rather than a luxury. Leaves marked for speculation should route preferentially to this class of provider when capability matches.

**Batch coalescing inverts.** The scheduler may otherwise coalesce concurrent leaves bound for the same hosted provider into multi-prompt requests when token economics favor it. For fast-inference providers, single-call latency *is* the value, and batching erodes it. The pool attribute `batch_behavior: penalty-on-batch` exists to express this; the scheduler does not coalesce against pools that set it.

The capability surface of fast-inference providers is narrower than the major frontier providers (specific open-weight models only, faster-rotating roster, fewer multimodal options), so they are not a replacement for the frontier-API tier — they are a parallel routing dimension that wins for specific leaf profiles. The capability-class × host-class routing model accommodates this naturally as long as the pool attributes are expressive enough.

---

## Inference-acceleration features as pool attributes

Two distinct mechanisms can make a worker run meaningfully faster than its nominal model-and-hardware profile suggests, and the scheduler needs to model them — but at the right layer. Both live below the leaf-invocation API: they don't change what leaves can be routed to a worker, only how fast that worker completes them.

**Multi-Token Prediction (MTP)** is a model architecture property. Models trained with MTP heads (DeepSeek-V3, Qwen3-Next, and a growing list) emit draft tokens in parallel with their primary prediction as a byproduct of the forward pass. When the inference backend supports the heads (current vLLM, SGLang, recent MLX builds), the worker realizes a 1.5–3× decode speedup with no API surface change. From the scheduler's perspective this is a property of the `(model × backend)` pair: an MTP-capable model on an MTP-aware backend is simply faster than its non-MTP equivalent.

**Draft-mode speculative decoding** is an inference-runtime configuration. A target model is paired with a smaller, vocabulary-compatible draft model that proposes K tokens; the target verifies in one forward pass; accepted tokens commit. Speedup depends on draft quality (typically 2–3× on well-matched pairs). From the scheduler's perspective this is a property of how a worker is *configured* at startup, not a property of leaves dispatched to it. A pool running draft-mode speculative decoding is a different pool from the same model running without it.

Three implications for the design.

*Pool attributes need an effective-throughput field.* The scheduler models `decode_cost` per pool. That value must come from measured effective throughput including any acceleration features active for that worker, not from nominal model throughput. Otherwise completion-time estimates for accelerated pools are systematically wrong by 2–3×, which causes over-routing to those pools and under-utilization of equivalent unaccelerated capacity.

*Acceleration features are a pool descriptor field.* A pool descriptor includes which acceleration mechanisms are active (`mtp: true | false`, `draft_model: <model_id> | none`). The scheduler uses this both for routing (latency-sensitive leaves prefer accelerated pools where capability matches) and for the principle-11 memory ceiling (a draft-mode pool has the draft model resident in addition to the target, so its memory footprint and headroom calculations differ).

*Worker-level speculation interacts with orchestrator-level speculative-K execution.* Running K parallel branches against a fast-inference provider that internally uses speculative decoding stacks cleanly — the two operate at different layers and don't contend. Running K parallel branches against a single local worker that's doing draft-mode speculative decoding is often *worse* than K=1, because the parallel branches contend for the memory bandwidth that worker-level speculation is trying to use efficiently. The existing `concurrency_profile` pool attribute (`serializes` vs `concurrent-ok`) is the right place to capture this: pools running draft-mode speculative decoding should generally be marked as serializing, and the scheduler should not dispatch parallel branches of a speculative-K leaf to the same speculation-running pool. Different pools, including the same model-and-hardware combination running without speculation, are fine.

Discovery and configuration are mostly the worker's responsibility, not the kernel's. When a worker starts up, its launcher reports back its effective configuration (model, backend, MTP active, draft model loaded if any, measured warm-pool throughput on a calibration prompt) and the scheduler populates the pool descriptor from that report. The kernel doesn't need to know how to configure speculative decoding — just to know what's active so it can route accordingly.

---

## `gpt-oss-120b` on Strix Halo — niche, not generic tier

`gpt-oss-120b` (MXFP4 quantization, MoE architecture) on Strix Halo is one of the most useful local-large configurations available, but it is not a generic substitute for a frontier worker. The active-parameter count (~5B during inference) gives it a decode-throughput profile closer to a 30B-class model, while its capability profile sits closer to 70B-class. This is genuinely useful for a specific set of leaves and a poor fit for others.

The scheduler should label this pool with what it's actually good for: sovereignty-required leaves (data cannot leave the box), large-batch leaves (cost-zero matters at scale), background leaves (latency is not user-facing), long-context analysis where the ROCm + WMMA + Flash Attention configuration's memory efficiency wins over hosted equivalents. It should not be the default for interactive user-facing leaves where Cerebras at 3,000 tok/s on the same model class exists, nor for tool-use-heavy leaves where Anthropic's tool-use semantics meaningfully outperform.

The policy table expresses this directly. Routing rules say things like "leaf has trust-tainted input" → local-only pools, or "leaf is part of a 200-leaf batch and is not user-blocking" → prefer cost-zero local pools, rather than "leaf is large-class" → use the largest available worker. Local-large becomes one option among many, picked when its niche matches.

---

## Planner strategy — default hosted-frontier, optional always-local

The planner is the highest-leverage worker in the system. A bad decomposition wastes everything downstream, and the marginal cost of a strong planner (~$0.30–$0.50 per non-trivial planning step) is small relative to the leaf-execution costs it gates.

**Default posture: hosted-frontier planner.** The planner runs on Anthropic Claude Opus or OpenAI's frontier model (configurable). This is the v1 default and the recommended production posture. The planner emits the task DAG, suggests first-tier worker pools per leaf, and returns. It does not execute; the orchestrator dispatches.

**Optional always-local mode.** A configuration flag forces all work, planner included, onto local pools — suitable for sovereignty-required deployments, offline use, or testing the always-local path. In this mode the planner runs on the largest available local model (`gpt-oss-120b` on Strix Halo, 122B-class MoE on M5 Max, etc.). This mode is structurally identical to the default except for the planner's pool routing; it's not a separate code path. Decomposition quality is meaningfully worse in always-local mode, which will surface as more leaf-level escalations downstream — that's expected and the system should handle it gracefully rather than try to compensate at the planner.

**Not in v1: tiered planner with local-vs-frontier escalation.** A meta-policy that routes "easy" tasks to a local planner and "hard" tasks to frontier requires the planner-routing-decision itself to be made by something — a meta-planner, a heuristic, or a learned model — and that recursion is hard to debug. v1 picks a posture and sticks with it. v2 may revisit.

The planner's output includes per-leaf pool *suggestions*, not pool *requirements*. The scheduler treats them as priors that the policy table can override. This composes with the routing model above: a planner running on Opus can suggest `pool:cerebras:gpt-oss-120b` for a fast-iteration leaf, and the scheduler may route to Cerebras, to a local `gpt-oss-120b` pool if Cerebras is rate-limited, or to Anthropic if the leaf's tool-use profile demands it.

---

## Open questions / explicitly deferred

A few items the amendment names but does not resolve:

The transcript-locality question for distributed worker pools (kernel-side single-source-of-truth vs. content-addressed-store-per-host). Defer to v3; v1 is single-machine, v2 extends to a small fleet with kernel-side transcripts.

The speculative-decoding-across-providers pattern (Cerebras drafter, frontier verifier). Documented as a v3+ capability; not in scope for v1 or v2.

The capability format on the wire. The original doc says "opaque handles." For cross-host capability passing in v2+, Biscuit-with-Datalog (per AIP, arXiv:2603.24775) is the leading candidate. Decision deferred to when the v2 distributed extension is scoped.

The behavior on provider failure. Hosted-frontier providers have meaningful tail latency and occasional outages; the policy table should support fallback chains (pool A → pool B → fail-loud), but the question of whether to fall back to a *less capable* worker on capability-sensitive leaves is genuinely hard. The earlier conversation noted that capability-fallback often produces worse outputs rather than safer ones; the v1 default should be fail-loud rather than capability-degrade, with explicit per-leaf opt-in for fallback chains.

---

## Summary of changes vs. original design doc

**Amend Principle 11** to specify concrete `(host × model × backend)` worker pools, the orthogonal capability-class and host-class dimensions, the prefill/decode resource split, the per-pool memory ceiling, the per-pool concurrency profile, and per-pool effective-throughput plus acceleration-features descriptors (MTP, draft-mode speculative decoding).

**Add Principle 13** (Provider boundary): each provider is a distinct trust and cost domain; per-provider attenuable credential capabilities; no aggregating proxies in the trust core; per-provider adapters surface differences honestly rather than hide them.

**Add a "planner strategy" section** to the design doc, separate from the principles list: hosted-frontier default, always-local optional, no tiered planner in v1.

**Add an "inference-acceleration features" section** covering MTP and draft-mode speculative decoding as pool-descriptor fields, the effective-throughput requirement, and the interaction between worker-level speculation and orchestrator-level speculative-K execution.

**No changes** to principles 1–10 (the security-critical core), principle 12 (update path), the OS-analogy section, or the deferred-by-design list.
