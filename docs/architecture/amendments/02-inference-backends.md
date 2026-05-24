# Architecture Amendment 02 — Inference backend selection and the host-side endpoint model

> **Status:** Accepted
> **Date:** 2026-05-19
> **Amends:** [architecture/principles.md](../principles.md) Principle 11; [architecture/amendments/01-worker-tiering-and-provider-boundary.md](./01-worker-tiering-and-provider-boundary.md)
> **Related:** [decisions/0004-v1-product-pivot-fleet-orchestration.md](../../decisions/0004-v1-product-pivot-fleet-orchestration.md). (ADR-0003 — the original inference-backend selection decision — has not been backfilled into the workspace yet; see [decisions/README.md](../../decisions/README.md).)

This amendment makes three commitments concrete: which local inference engines the system supports, how the daemon talks to them, and what that means for the pool-descriptor model that Amendment 01 introduced.

## Decisions

**The supported local inference engines are three, one per hardware class.** On Apple Silicon, [oMLX](https://github.com/jundot/omlx) is the backend: it delivers polished MLX-backed inference with the right operational characteristics for Mac. On AMD systems (notably Strix Halo), [Lemonade](https://github.com/lemonade-sdk/lemonade) is the backend: Lemonade is itself an orchestration layer that fronts ROCm, Vulkan, and FastFlowLM (NPU) across Linux and Windows, which means a single integration point handles iGPU, dGPU, and NPU paths. On Nvidia, [vLLM](https://github.com/vllm-project/vllm) is the backend: the production standard for high-throughput inference on CUDA-class GPUs. Hosted providers (Anthropic, OpenAI, Google, Cerebras, Groq, Together, OpenRouter) remain the per-provider direct adapters described in Amendment 01.

**All three local backends speak OpenAI-compatible HTTP**, and this is the only interface the daemon uses to drive them. The daemon does not load model weights, does not manage GPU memory, does not select kernels, does not configure speculative decoding. Those responsibilities live in the backend (vLLM, Lemonade, oMLX) which is the right home for them — each backend already does this work well, and each has hardware-specific tuning the daemon should not try to replicate.

**Local inference backends are external dependencies in v1, not managed services.** The user is responsible for starting and stopping vLLM, Lemonade, or oMLX on each machine. The daemon discovers a running backend by probing the well-known OpenAI-compatible endpoint URL configured for that node (default `http://127.0.0.1:8080/v1` on the machine running the backend), refuses to admit work to a node whose backend is unreachable, and surfaces the backend status in the audit log. v2+ may introduce a managed-service mode in which the daemon owns the backend lifecycle, but only after the v1 product has proven the integration shape is right.

## Consequences

### The adapter layer shrinks

Amendment 01 anticipated per-provider direct adapters for each LLM provider, listing seven of them. With local backends unified behind OpenAI-compatible HTTP, the count collapses. The v1 adapter layer is:

- Three hosted-frontier adapters: `proxenos-adapter-anthropic`, `proxenos-adapter-openai`, `proxenos-adapter-google` — each speaking its provider's native API because tool-use semantics, reasoning-token billing, and prompt-cache behavior differ meaningfully across them and matter most at the planner.
- One OpenAI-compatible adapter: `proxenos-adapter-openai-compatible` — the same code fronts oMLX, Lemonade, vLLM, and any hosted provider that exposes an OpenAI-compatible endpoint (Cerebras, Groq, Together, OpenRouter, and similar). Backend identity becomes a pool descriptor field, not an adapter-layer concern.

The OpenAI-compatible adapter is the workhorse for both local inference and most hosted fast-inference providers. The three native adapters exist only because their providers' native protocols carry semantics that the OpenAI-compatible wire format cannot represent.

### Pool descriptors gain new fields

Amendment 01 defined pool descriptors as `(host × model × backend)` triples with attributes for cost vector, sovereignty class, batch behavior, concurrency profile, effective throughput, and acceleration features. This amendment adds:

- `endpoint_url: Url` — where the daemon reaches the backend. For local backends, this is `http://127.0.0.1:8080/v1` on the node hosting the backend, reached over the mesh from other nodes (the unified endpoint forwards through the daemon, not directly). For hosted providers, the canonical URL.
- `endpoint_concurrency_limit: u32` — how many concurrent requests the backend tolerates before performance degrades. Local backends typically serialize at memory-bandwidth saturation; vLLM has internal request queuing with bounded batch size; oMLX is more like one-at-a-time. This bounds the scheduler's dispatch decisions.
- `concurrency_profile`, the existing field from Amendment 01, becomes finer-grained: `concurrent-ok`, `serializes-with-queue(depth)`, `serializes-strict`. A single Lemonade server is `serializes-with-queue(small-depth)`; oMLX is closer to `serializes-strict`; Cerebras is `concurrent-ok`.
- `trust_class_isolation: shared | partitioned` — see below.
- `backend_management: external | managed` — `external` in v1, reserved for v2+ managed-service mode.

### Performance isolation vs security isolation

A single inference backend per machine, serving many requests across all the agent tools using the fleet, has consequences. The amendment makes the distinction explicit because it's easy to confuse:

**Security isolation between requests is preserved.** The LLM server is a black box that takes prompts and returns text. Prompt content is not executed as code by the server — there is no path for one request's prompt to compromise another request's response in a way that breaks the daemon's trust model. LLM responses are already classified as `Untrusted` (per Principle 4, which v1 partially carries forward via the requestor and audit machinery). The daemon mediates every call. Audit attribution is intact. Credential isolation is intact.

**Performance isolation between requests is not preserved.** Requests share GPU compute, share unified memory bandwidth, and may share prefix cache. vLLM in particular shares prefix cache across requests by design (the feature is core to its throughput); this is normally a benefit but represents a side-channel for sovereignty-required workloads. One request can also starve another for resources, since the backend's scheduler is not aware of fleet-level priorities.

**Mitigation: `trust_class_isolation: partitioned` on the pool descriptor.** When set, the routing engine refuses to mix sovereignty-required tasks with routine tasks on the same pool. The user can either run a separate model instance for the partitioned pool (cost: 2× memory), or accept that the partitioning is enforced by routing only and acknowledge the prefix-cache caveat in the audit record. v1 default is `shared`; the partitioning option exists but is set explicitly by users with the requirement.

### Cross-machine reachability

Local backends bind to `127.0.0.1` by design. Cross-machine inference traffic does not bypass the daemon — it flows from the requesting node's daemon, over the Tailscale mesh, to the serving node's daemon, which forwards to the backend on localhost. Two reasons:

1. The daemon owns audit attribution. If a node's backend were reachable directly across the mesh, the serving daemon would not see the call and could not record requestor, cost, or capability use. Forwarding through the daemon preserves the audit invariant.
2. The mesh is the trust boundary. Tailscale authenticates nodes to each other, but the inference endpoint is not the place to enforce per-request authorization. The daemon is.

The performance cost of the daemon hop is small relative to inference time and acceptable for v1. v2+ may consider a direct path for high-throughput workloads, but only after the audit story for that path is designed.

### Health checks and reconciliation

On daemon startup, each node probes its configured backend:

1. `GET /v1/models` to enumerate loaded models.
2. A short calibration prompt against each model to measure effective throughput (50–100 tokens, recorded as the `effective_throughput_tok_per_s` field on the pool descriptor).
3. Memory-usage estimation via the backend's `/v1/system` or equivalent if available; otherwise from the model size.
4. Pool descriptor populated and published to the local registry.

If the backend is unreachable at startup, the daemon logs a warning, marks all pools served by that backend as `unhealthy`, and refuses to admit work to them. Subsequent probes happen at a configurable interval (default 30s) to recover when the backend comes back. Pool health changes are audited.

## Open questions deferred to implementation

- **Backend version detection and feature matrix.** vLLM and Lemonade evolve fast; the pool descriptor should record the backend version and gate features (MTP support, draft-mode speculative decoding) on capability rather than version. Mechanism: a probe at startup that queries known feature endpoints. Defer to the backend-adapter phase.
- **Calibration prompt selection.** A single calibration prompt across all model classes will give noisy effective-throughput numbers. Probably need per-model-class prompts. Defer.
- **Prefix-cache disabling for partitioned pools.** vLLM exposes a flag; Lemonade may or may not expose the same; oMLX semantics unclear. Implementation question.
- **Backend lifecycle in v2+ managed mode.** Not in scope for v1. Designing it requires knowing what failures look like in practice, which the v1 deployment will reveal.
