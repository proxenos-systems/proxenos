# ADR 0005 — Defer mesh to v2.0; ship single-machine v1.0 first

> **Status:** Accepted
> **Date:** 2026-05-19
> **Supersedes (in part):** [ADR-0004](./0004-v1-product-pivot-fleet-orchestration.md) (the v1 scope; the broader pivot decision stands)
> **Related:** [architecture/amendments/03-fleet-product-v1.md](../architecture/amendments/03-fleet-product-v1.md), [architecture/amendments/04-platform-for-harnesses.md](../architecture/amendments/04-platform-for-harnesses.md)

## Context

ADR-0004 established the v1 pivot to fleet orchestration as a single integrated product. Subsequent discussion surfaced three reasons to split v1 into two product releases:

1. **Mesh technology choice.** Tailscale's existing partnership with LM Studio (the most direct competitor in the prosumer category) makes it a structural disadvantage to depend on Tailscale as the mesh substrate. The alternative — direct WireGuard or Noise Protocol with in-house NAT traversal, key management, and fleet membership — is technically sound but adds meaningful work that doesn't need to block a useful v1.0 release.
2. **Pricing alignment.** The founder's stated principle is that paid tiers should correspond to genuine infrastructure costs. Single-machine has no per-user infrastructure cost; mesh (especially TURN-relayed traffic for users behind CG-NAT) does. Shipping single-machine as fully free and mesh as the paid v2 product cleanly aligns price with cost.
3. **Validation surface.** A single-machine product is itself a coherent and useful product (unified OpenAI-compatible endpoint, credential management with hosted-provider routing, audit visibility, polished Mac UX). Shipping it first validates the architecture, the UX, the harness integration story, and the operational story before adding the cross-machine complexity that mesh introduces.

## Decision

**v1.0 ships single-machine, with zero hosted infrastructure.** Mesh (multi-machine fleet) moves to v2.0.

Specifically v1.0 includes:
- The daemon running on a single machine, exposing the unified OpenAI-compatible endpoint locally.
- Backend integration for oMLX (Apple Silicon) as the first local backend. Lemonade (AMD) and vLLM (Nvidia) follow as v1.1 and v1.2 incremental releases.
- Hosted-provider routing via the credential broker (Anthropic, OpenAI, etc., with user-supplied API keys stored in the OS keychain).
- The credential broker with full attenuated-scope and budget enforcement (foundation/phase-2 as spec'd).
- A polished Mac control plane app: credential management, routing policy configuration, audit visibility, model and backend status, agent-harness configuration recipes.
- First-class integration with Claude Code, OpenCode, and Open WebUI as the launch harness set; documented recipes for additional harnesses.
- Distribution as signed/notarized DMG (direct download) plus Homebrew Cask. Update mechanism: Sparkle.
- No accounts. No telemetry. No hosted services of any kind.

Specifically deferred to v2.0:
- Mesh transport (WireGuard or Noise; decision deferred to the mesh phase PRD).
- NAT traversal and TURN relay infrastructure.
- Hosted coordination layer (account management, fleet membership, subscription).
- Cross-machine identity, audit attribution across nodes, fleet-wide routing.
- The Mac UI's fleet management surface (single-machine UI doesn't have it).
- Paid tiers.

## Consequences

**Preserved.** All of ADR-0004 and the foundation work (Phase 1 shipped, Phase 2 spec'd) is unchanged. Amendment 01 (worker tiering, provider boundary) still applies; pool descriptors are still the routing data model, just with only local pools at v1.0. Amendment 02 (inference backends, OpenAI-compatible endpoint) still applies in full; the abstraction is correct for both single-machine and multi-machine deployments.

**Simplified for v1.0.** No mesh transport, no fleet membership, no cross-machine identity, no hosted infrastructure, no accounts, no billing, no TURN relays. The v1.0 product is a daemon plus a Mac app plus a small set of backend adapters, distributable as a single signed DMG.

**Pricing model becomes binary at v1.0.** v1.0 is free. There is no paid tier. The paid product is v2.0 (mesh). This is honest pricing per the founder's stated principle: we don't charge for v1.0 because v1.0 costs nothing to operate.

**Platform-for-harnesses positioning becomes more central.** Without mesh as the differentiator, v1.0's value proposition rests on being the best local-AI control plane: unified endpoint, credential management with hosted-provider routing, audit visibility, polished Mac UX, and being a reliable platform for agentic harnesses. The platform commitment is formalized in [Amendment 04](../architecture/amendments/04-platform-for-harnesses.md).

**Public messaging shifts to "heterogeneous local AI fleet" but v1.0 ships quietly.** Friends-and-family or soft-public-availability for v1.0 to validate harness integration and operational quality. Public marketing pitch waits for v2.0 mesh, which is where the "heterogeneous fleet" positioning has real teeth. Soft public availability of v1.0 is the target, gated on a quality bar to be defined at v1.0 feature-completion.

**Phase 4 (agent-OS checkpoint/rewind) pauses at 4.5e.** Per the related pivot, the remaining Phase 4 work (Wasmtime backend 4.6, integration milestones 4.7-4.10) is deferred until v3+ agent-OS resumption. A hand-off note documents what shipped, what's deferred, and what 4.5 verification revealed.

**Mesh PRD becomes substantial.** What was previously sketched as "fleet phase 1" (one phase covering mesh and discovery) becomes two phases in the v2 plan: one for wire-level peer transport (WireGuard or Noise, NAT traversal, key management) and one for higher-level fleet membership and discovery on top. Detailed PRDs land when v2 work begins.

**Hosted infrastructure design simplifies.** Without a v1.0 hosted layer, the v2 hosted control plane can be designed from a clean sheet, informed by what v1.0 deployment teaches. The "self-hostable container image" commitment from Amendment 03 applies to v2's hosted layer.

## Rationale summary

1. **Tailscale dependency is a structural disadvantage.** Building on direct WireGuard or Noise removes it but adds work that shouldn't block a useful product.
2. **Single-machine is itself useful.** Unified endpoint, credential management with hosted-provider routing, audit visibility, Mac UX. A real product.
3. **Pricing aligns with infrastructure cost.** Free v1.0 because free to operate; paid v2.0 because mesh has real per-user infrastructure cost.
4. **v1.0 validates v2.0.** Architecture, UX, harness integration, operational story all proven before adding cross-machine complexity.
5. **Platform-for-harnesses positioning has more teeth as a focused commitment** than as a side effect of a multi-machine product.

## Alternatives considered

- **Ship single-machine and mesh together as one v1.** Rejected: bundles a longer timeline with a shorter one, delays the validation surface that single-machine provides, and forces simultaneous resolution of the mesh-technology decision.
- **Keep Tailscale, ship original v1 plan.** Rejected: the LM Studio partnership dynamic is real and the WireGuard/Noise path is genuinely better for long-term control. Better to take the cost now than to be locked in.
- **Ship single-machine as paid product to establish revenue earlier.** Rejected: would violate the principle that pricing should correspond to infrastructure costs. Single-machine costs the user nothing on our end; charging would be rent-extraction, not value capture. Free single-machine is also the strongest customer-acquisition lever for paid v2.0.
- **Ship single-machine with minimal hosted layer (just updates and opt-in telemetry).** Rejected for v1.0 in favor of fully-local — Sparkle's static-appcast update model is sufficient, no telemetry is a marketing virtue, and not standing up any hosted infrastructure removes a class of failure modes. Hosted layer first appears in v2.0 when there's a real reason for it (fleet coordination).
