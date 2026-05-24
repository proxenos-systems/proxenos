# ADR 0006 — Platform-with-sandboxed-harnesses positioning; agent-OS as continuous evolution

> **Status:** Accepted
> **Date:** 2026-05-20
> **Supersedes (in part):** [ADR-0004](./0004-v1-product-pivot-fleet-orchestration.md) and [ADR-0005](./0005-defer-mesh-to-v2.md) — the v1.0 / v2.0 split stands; the v1.0 *surface* is broader than ADR-0005 described.
> **Related:** [architecture/principles.md](../architecture/principles.md). (Product brief — covering market opportunity, positioning, and pricing — lands at `docs/prds/v1.0/product-brief.md` as part of v1.0/phase-8 documentation. Until then, refer to `prds/fleet/product-brief.md` in the project-proxenos docs workspace.)

## Context

A code review of the actual codebase (60 commits, ~30k LOC, 14 crates, Phases 1–4.5e shipped) revealed three things the prior docs workspace had misframed:

1. **The capability system is foundational, not absent.** `proxenos-capabilities` is 4,675 LOC implementing an unforgeable, attenuable capability lattice with structural defense (`CapabilityCheckPass`), role-bound templates, append-only proto encoding, proptest-verified attenuation, and 5 distinct test suites. Every credential broker method takes a `CapabilityCheckPass` parameter. The system is the architectural keystone the prior docs didn't represent.

2. **The credential broker is capability-gated, not budget-gated.** The broker shipped in Phase 3 has no `allowed_models`, no `allowed_caller_class`, no budget enforcement. Instead: every handle carries an `authorizing_capability: CapabilityId` re-validated on every `use_handle` via `engine.check()`. This catches post-issuance capability revocation. The prior docs workspace's rewrite of the credential broker invented v2 work that the code doesn't have and the v1.0 product doesn't need.

3. **The sandbox substrate is substantially complete.** Phase 4.1–4.5e is shipped: cgroup v2, allow-list seccomp (~250 syscalls), landlock RO/RW partitioning, pidfd supervision with OOM detection, libcontainer pinned at 0.6.0, macOS AVF backend with `arcbox-vz`, embedded guest image build pipeline, vsock control channel. Only Wasmtime (4.6) and integration glue (4.7–4.10) remain. The prior docs framed this as "paused-at-4.5e and deferred"; the more accurate framing is "substantially complete and ready to be the v1.0 product's defining differentiation."

Separately, the v1.0 product positioning crystallized further during planning discussion: the v1.0 product is *a platform agentic harnesses run on*, not a competitor to them. Three coherent value props meet in one product — inference routing, credential brokerage, and sandboxed harness execution — and the platform commitment is structural rather than incidental.

## Decision

**v1.0 ships as a capability-gated platform for agentic harnesses, with sandboxed-harness execution as the core experience.**

Concretely:

1. **The credential broker, capability engine, identity, audit, and sandbox substrate are the foundation of v1.0.** They ship as the platform layer that the v1.0 routing/UX/distribution layer is built on. No fork; no rewrite; the existing code is the platform.

2. **Sandboxed harness execution is core to v1.0, not opt-in.** Users running supported harnesses (Claude Code, OpenCode, Open WebUI) get the harness running inside a sandbox by default. Linux: libcontainer with the existing seccomp/landlock/cgroup-v2 profile. macOS: Apple Virtualization Framework VM. The Mac app generates harness launcher configurations that invoke the daemon's sandbox-create path.

3. **Credential brokerage extends to all credentials, not just LLM providers.** The existing `Credential` taxonomy (`api_key`, `oauth_token`, `ssh_private_key`, `username_password`, `generic`) and provider strings (`github`, `gitlab`, `npm`, `aws`, `ssh`, `generic`) are correct for v1.0. The addition for v1.0 is LLM-provider strings (`anthropic`, `openai`, etc.) used as additional valid values — no schema change required.

4. **Inference routing is a new layer built on top of the foundation.** New v1.0 PRDs cover: pool registry (concrete `(host × model × backend)` descriptors), oMLX backend adapter, hosted-provider adapters, routing engine and policy, unified OpenAI-compatible endpoint, Mac control plane app and distribution. Each consumes credentials via the broker, runs under capability gating, audits through the existing audit log.

5. **macOS guest image extended for harness hosting.** The current AVF guest image is minimal Debian. v1.0 extends it to include Node.js (and other harness-required toolchain components) so Claude Code, OpenCode, and Open WebUI can run inside the macOS sandbox. The existing multi-stage Containerfile + build pipeline supports this naturally.

6. **Agent-task work (planner/leaf decomposition, context manager with trust labels, checkpoint/rewind, memory with attestation, Wasmtime backend) is post-v2, framed as continuous evolution on the v1/v2 platform.** Not a separate parallel track. The v3+ agent-OS work *runs on top of* the platform v1.0/v2.0 shipped, using the same capability engine, credential broker, audit log, and sandbox substrate. The original agent-OS PRDs are preserved but the framing shifts from "deferred parallel track" to "future evolution of the platform."

## Consequences

**v1.0 scope is larger than ADR-0005 described.** ADR-0005 framed v1.0 as a thin daemon plus Mac app with inference routing. The corrected v1.0 includes the full credential brokerage surface for service credentials (not just LLM keys), sandboxed harness execution, and the integration work to make those play together transparently. This is a 4–6 month additional engineering investment beyond what ADR-0005 contemplated. Acceptable because the founder explicitly has time and the differentiation is structurally durable.

**The capability framework is documented as foundational.** [Architecture Amendment 05](../architecture/amendments/05-capability-framework-as-foundation.md) lifts capabilities to a Principle 16 commitment and documents how every consequential operation in v1.0 and beyond is capability-gated. The prior docs's mention of "Principle 3 — capability-based security" was correct but insufficient; capabilities aren't a property of the system, they're the mediation layer the system is built on.

**The agent-OS PRDs in `prds/agent-os/` become `prds/agent-tasks/` and reflect continuous evolution.** The original Phase 3 (context manager), Phase 4 (checkpoint/rewind), Phase 5 (memory), and the Wasmtime backend (the deferred 4.6+) get re-homed as agent-task primitives that extend the platform when post-v2 work begins. They remain authoritative for that future work and will be revised in light of what v1.0 and v2.0 implementation teaches.

**The previous "agent-OS deferred to v3+" framing is superseded.** It was useful when the v1.0 product was framed as a thin inference proxy; with the v1.0 product as a sandbox-hosting capability-gated platform, the agent-task work is a natural extension rather than a parallel project being deferred. The framing change clarifies how the pieces fit.

**Specific docs to write or rewrite (this ADR is followed immediately by the rebuild):**
- `architecture/amendments/05-capability-framework-as-foundation.md` (new)
- `architecture/amendments/06-platform-with-sandboxed-harnesses.md` (new)
- `architecture/principles.md` — add Principle 16, update Principle 7 (containment) framing
- `prds/foundation/` — rebuilt to mirror the code's Phase 1–4.5e
- `prds/fleet/` — rebuilt v1.0 phase plan covering inference routing + harness sandbox integration + Mac app + distribution
- `prds/agent-tasks/` — replaces `prds/agent-os/`; original PRDs preserved as the v3+ extension plan
- Top-level `README.md` and `PROJECT-STRUCTURE.md` — updated to reflect the new structure

## Alternatives considered

- **Keep the prior framing (v1.0 = inference proxy, agent-OS deferred).** Rejected: misframes the architecture (capabilities aren't acknowledged as foundational), under-uses the sandbox investment (10k LOC of shipped infrastructure with no v1.0 consumer), and weakens the v1.0 differentiation (multi-machine alone is a smaller story than platform-with-sandboxes-and-credentials).
- **Ship v1.0 with sandboxing as opt-in rough-edges.** Rejected because the founder explicitly stated comfort with the timeline and the macOS guest image extensions are straightforward. Sandboxing as core is the stronger story; opt-in is the fallback if timeline pressure emerges later.
- **Keep agent-OS as a separate `prds/agent-os/` track.** Rejected: implies parallel development, which isn't true (the agent-task work explicitly waits for the platform to ship). The continuous-evolution framing makes the dependency relationship explicit.
- **Renumber to match the code's "Phase 1/2/3/4" numbering exclusively.** Partial accept: the foundation PRDs adopt the code's numbering (Phase 1 = identity, Phase 2 = capabilities, Phase 3 = credentials, Phase 4 = sandbox). The v1.0 product work introduces new phases on top (v1.0/phase-N) that don't have code-side phase numbers because they're not yet built. The agent-task work keeps content-based names (`phase-context-manager`, `phase-memory`, etc.) since those PRDs predate the renumbering.
