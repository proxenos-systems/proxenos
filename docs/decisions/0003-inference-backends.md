# ADR 0003 — Inference backend selection: oMLX, Lemonade, vLLM

> **Status:** Accepted (backfilled 2026-05-21 from conversation history; original decision: ~May 2026)
> **Date of decision:** ~May 2026
> **Primary specification:** [architecture/amendments/02-inference-backends.md](../architecture/amendments/02-inference-backends.md)
> **Related:** [decisions/0001-language-rust.md](./0001-language-rust.md), [architecture/amendments/01-worker-tiering-and-provider-boundary.md](../architecture/amendments/01-worker-tiering-and-provider-boundary.md)
> **Owner:** founder

## Context

The v1.0 product orchestrates inference across heterogeneous local hardware (Apple Silicon, AMD with Strix Halo, Nvidia GPUs) plus hosted providers (Anthropic, OpenAI, others). The orchestrator does not implement inference itself; it routes requests to backend engines that do. The decision was which backends to support and how to talk to them.

The natural pull was toward maximum flexibility — support every reasonable inference engine on every platform, abstract over them with a custom adapter API, give users the broadest choice. The hard pull in the opposite direction was that every backend integration carries real engineering cost: discovery, health-checking, capability probing, throughput calibration, version-feature matrices, and ongoing maintenance against upstream API changes.

The ecosystem at the time of decision:

**Apple Silicon:** MLX is the production-quality framework; raw MLX is a Python ecosystem, but `oMLX` (a Mac-native MLX server with the right operational characteristics — backgrounding, model lifecycle, OpenAI-compatible HTTP) provides the operational substrate the orchestrator needs. `llama.cpp` with Metal works but is meaningfully slower on Apple Silicon than MLX-backed inference. `mlx_lm.server` is an option but operationally rougher than oMLX.

**AMD (notably Strix Halo with unified LPDDR5x):** Multiple options, all with sharp edges. `vLLM-ROCm` for high-throughput. `llama.cpp-ROCm` for compatibility. `llama.cpp-Vulkan` for hardware vLLM-ROCm doesn't support well. FastFlowLM for NPU acceleration. The complexity is *which engine for which model on which hardware variant*. **Lemonade** emerged as a meta-orchestrator that fronts all of these under one HTTP endpoint; the operator picks the engine per model via Lemonade configuration, and Lemonade handles the dispatch. This collapses 3-4 separate integrations into one.

**Nvidia (RTX-class consumer GPUs through datacenter GPUs):** vLLM is the production standard. `llama.cpp-CUDA` exists but is meaningfully slower for batch inference. Lemonade does *not* currently support vLLM-CUDA (as of the decision date), so vLLM-CUDA needs its own integration if Nvidia performance users matter.

**Hosted providers:** Anthropic, OpenAI, Google, Cerebras, Groq, Together, OpenRouter, and others. Most expose OpenAI-compatible HTTP either as primary or secondary protocol. Some (Anthropic specifically) have native protocols that carry semantics the OpenAI-compatible format can't fully represent — tool-use loops, reasoning tokens, prompt caching.

## Decision

**Three local inference engines, one per hardware class:**

1. **oMLX** on Apple Silicon.
2. **Lemonade** on AMD (covers ROCm, Vulkan, FastFlowLM, and Linux+Windows; meta-orchestrates engine selection per model). Also available on Nvidia as an easier-setup option, though vLLM-CUDA is preferred for performance users.
3. **vLLM** on Nvidia for performance users.

**All three speak OpenAI-compatible HTTP, and that is the only interface the daemon uses to drive them.** The daemon does not load model weights, manage GPU memory, select kernels, or configure speculative decoding. Those responsibilities live in the backend — each backend already does this work well, each has hardware-specific tuning the daemon should not try to replicate.

**Local inference backends are external dependencies in v1.0, not managed services.** The user is responsible for starting and stopping vLLM, Lemonade, or oMLX on each machine. The daemon discovers a running backend by probing the configured OpenAI-compatible endpoint URL, refuses to admit work to a node whose backend is unreachable, and surfaces the backend status in the audit log. v2+ may introduce a managed-service mode in which the daemon owns the backend lifecycle, but only after v1.0 has proven the integration shape is right.

**Hosted providers are addressed via per-provider direct adapters** (per [Amendment 01](../architecture/amendments/01-worker-tiering-and-provider-boundary.md) Principle 13) for those whose native protocols carry semantics the OpenAI-compatible format can't represent (Anthropic, OpenAI, Google). Other hosted providers (Cerebras, Groq, Together, OpenRouter, etc.) are reached via the same OpenAI-compatible adapter that fronts local backends — they expose OpenAI-compatible endpoints natively.

## Rationale

**Multi-backend, not single-backend.** The most obvious near-term competitor (LM Studio) is single-backend by design; orchestrating across heterogeneous backends is the position they cannot easily occupy because it would require integrating with their competitors. Multi-backend is the structural differentiator [Amendment 03](../architecture/amendments/03-fleet-product-v1.md) identifies as durable.

**Lemonade does meta-orchestration for AMD; we don't duplicate that.** Lemonade taking responsibility for which engine runs which model on AMD hardware is exactly the kind of complexity the orchestrator should *not* take on. The orchestrator's job is cross-machine and cross-backend routing; per-machine engine selection within a single hardware class is Lemonade's job. The platform stays simple; the per-hardware complexity is in the backend.

**oMLX over `mlx_lm.server` or raw MLX.** oMLX delivers the operational characteristics the orchestrator needs — backgrounding, lifecycle management, OpenAI-compatible HTTP — without the operational rough edges of raw `mlx_lm.server`. The Mac story is the v1.0 launch story; oMLX is the right substrate for it.

**vLLM separately on Nvidia.** Lemonade doesn't currently support vLLM-CUDA, and vLLM-CUDA is the right choice for Nvidia performance users. If Lemonade adds vLLM-CUDA support later, the orchestrator's adapter layer absorbs that change additively — the routing engine picks a pool based on its descriptor, and a "Lemonade-CUDA-fronting-vLLM" pool descriptor looks like any other Lemonade pool. v1.0 ships with both adapter paths.

**OpenAI-compatible HTTP as the unifying protocol.** Every backend in scope speaks it. Building a custom adapter API would mean per-backend implementation work without recovering any capability the OpenAI-compatible API doesn't already provide. The native-protocol adapters for Anthropic, OpenAI, and Google exist not because the OpenAI-compatible format is insufficient *in general* but because *those specific providers* expose semantics (Anthropic's extended thinking, OpenAI's o-series reasoning tokens, Google's grounding) that don't fit cleanly in the OpenAI-compatible request/response shape.

**External dependencies, not managed services, in v1.0.** Two reasons. First, backend lifecycle management is non-trivial — process supervision, health monitoring, log collection, version updates, model preloading. Owning all of that as part of v1.0 would expand scope materially. Second, the user already has opinions about how their inference backends should run — Lemonade users typically have a specific Lemonade configuration tuned for their hardware, vLLM users have GPU memory allocation preferences. Forcing the daemon to own the lifecycle would conflict with those preferences. v2+ may add a managed-service mode for unattended deployments, but only after the v1.0 deployment has revealed what failures actually look like in practice.

## Consequences

**Three local backend adapter crates eventually.** v1.0 ships oMLX (`v1.0/phase-2`); v1.1 adds Lemonade (`v1.1/phase-1`); v1.2 adds vLLM-CUDA (`v1.2/phase-1`). Each is a thin wrapper around the OpenAI-compatible-adapter pattern that handles discovery, health-checking, and pool-descriptor population specific to that backend.

**The OpenAI-compatible adapter is the workhorse.** Per [Amendment 02](../architecture/amendments/02-inference-backends.md), it fronts all three local backends and most hosted fast-inference providers. The three native adapters (Anthropic, OpenAI, Google) exist as separate code paths only because those providers' native protocols carry semantics that matter at the routing layer.

**Backend version detection is needed.** vLLM and Lemonade evolve rapidly; pool descriptors should record the backend version and gate features (MTP support, draft-mode speculative decoding) on capability rather than nominal version. Mechanism: a probe at startup that queries known feature endpoints. Deferred to the backend-adapter phases.

**Calibration prompts for effective-throughput measurement.** Per [Amendment 01](../architecture/amendments/01-worker-tiering-and-provider-boundary.md), pool descriptors record measured effective throughput, not nominal model throughput. Each backend adapter runs a calibration prompt at startup against each loaded model. Per-model-class prompts may be needed since a single calibration prompt across all model classes will give noisy numbers — deferred.

**Cross-machine inference traffic flows through the daemon, not directly to backends.** Local backends bind to `127.0.0.1`. v2.0 mesh inference traffic goes from the requesting node's daemon, over the mesh, to the serving node's daemon, which forwards to the backend on localhost. Preserves audit attribution (the daemon owns it) and preserves the no-TCP rule ([ADR-0002](./0002-no-local-tcp-boundary.md)) for backends.

**Security isolation between requests is preserved; performance isolation is not.** A single backend per machine serves all requests sharing the GPU, unified memory, and prefix cache. LLM responses are classified as `Untrusted` regardless of source ([Principle 4](../architecture/principles.md), deferred to v3+); audit attribution is intact. But prefix-cache sharing in vLLM specifically is a side-channel concern for sovereignty-required workloads. Mitigation: `trust_class_isolation: partitioned` on pool descriptors. Default `shared`; users with sovereignty requirements set explicitly.

## What this rules out

- **Custom non-HTTP wire protocols to backends.** Backends speak OpenAI-compatible HTTP. If a backend supports a more efficient wire protocol, the adapter does not use it; the simplicity of "one protocol, many backends" wins.
- **In-process inference in v1.0.** The daemon does not embed `candle`, `tch-rs`, MLX bindings, or any other Rust-native inference framework. Backends are external processes.
- **Aggregator-as-trust-core integrations.** Per [Amendment 01](../architecture/amendments/01-worker-tiering-and-provider-boundary.md) Principle 13: no LiteLLM-style unified-SDK abstractions in the trust core. OpenRouter is acceptable as one provider among many (operated by a known party with a real business model), but the long tail of resold-key and aggregator routers is categorically excluded.

## Open questions deferred to implementation

- **Calibration prompt selection.** Per-model-class prompts are probably needed for accurate effective-throughput measurement. Defer to the backend-adapter phases.
- **Prefix-cache disabling for partitioned pools.** vLLM exposes a flag; Lemonade may or may not; oMLX semantics unclear. Implementation question, surfaces during phase-1 (pool registry) or phase-2 (oMLX adapter).
- **Backend lifecycle in v2+ managed mode.** Not in scope for v1.0. Designing it requires knowing what failures look like in practice, which the v1.0 deployment will reveal.
- **Lemonade-vLLM-CUDA collapse.** If Lemonade adds vLLM-CUDA support during v1.x or v2.0, consider deprecating the direct vLLM-CUDA adapter in favor of Lemonade-everywhere on non-Apple platforms. Watch-list item, not a planned change.

## Alternatives considered

| Alternative | Why rejected |
|---|---|
| **Single backend (vLLM-everywhere or llama.cpp-everywhere)** | vLLM doesn't run on Apple Silicon well; llama.cpp is slower on every platform than the platform-native option. Single-backend is what LM Studio does; multi-backend is our differentiator. |
| **In-process inference via `candle` or `tch-rs`** | Sidesteps the integration question but creates a much bigger one: the orchestrator becomes responsible for model lifecycle, GPU memory, kernel selection. Not where we want our complexity. |
| **Custom adapter API per backend** | Every backend already speaks OpenAI-compatible HTTP. Building a custom API is purely additive complexity with no recovered capability. |
| **Direct vLLM-ROCm integration (skip Lemonade)** | Misses the FastFlowLM, Vulkan, and llama.cpp-ROCm options that some AMD hardware needs. Lemonade absorbs that complexity at zero cost to us. |
| **Managed-service mode in v1.0 (daemon owns backend lifecycle)** | Significant additional scope; conflicts with user backend-tuning preferences; designing it correctly requires knowing what failures look like, which only deployment reveals. Defer to v2+. |
