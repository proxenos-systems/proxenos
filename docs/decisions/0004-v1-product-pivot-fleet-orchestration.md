# ADR 0004 — v1 product pivot: fleet orchestration

> **Status:** Accepted
> **Date:** 2026-05-19
> **Supersedes (in part):** ADR-0003 (inference backend selection — context only; the backend choice stands)
> **Related:** [architecture/amendments/02-inference-backends.md](../architecture/amendments/02-inference-backends.md), [architecture/amendments/03-fleet-product-v1.md](../architecture/amendments/03-fleet-product-v1.md)

## Context

The project was originally framed as an "agent OS" — a daemon that orchestrates AI agents the way an operating system orchestrates processes, with trust labels, taint propagation, checkpoint/rewind, capability-attenuated tool use, and a multi-resource scheduler. Five foundation phases were planned (daemon/IPC/identity/audit; credential broker; context manager with trust; checkpoint/rewind; memory with attestation), with sandboxing and a planner-and-scheduler layer to follow.

Market analysis surfaced a real, validated, near-term opportunity in a different but adjacent category: **multi-machine inference orchestration for prosumer users**. The hardware substrate has matured (Apple Silicon Macs with up to 512GB unified memory, AMD Strix Halo with 128GB, Nvidia RTX-class GPUs widely held). The inference engines underneath have matured (oMLX on Apple Silicon, Lemonade on AMD, vLLM on Nvidia). LM Studio's LM Link validates the audience exists but explicitly does not orchestrate — users with heterogeneous fleets must manually pick which machine handles each request. No commercial product currently delivers intelligent routing across engines and hardware.

The fleet orchestration product is also a **prerequisite layer** to the agent OS. Running agent tasks intelligently across a heterogeneous fleet requires a fleet-aware inference substrate. Shipping that substrate first as a standalone product means we get to market with a smaller surface area, build user adoption and revenue against a validated need, and when agent-OS work resumes it lands on top of a deployed platform with users rather than on a green field.

## Decision

**v1 of the product is multi-machine inference orchestration**, not the agent OS.

Concretely:

- The two foundation phases (daemon/IPC/identity/audit, credential broker) ship as planned, with the credential broker as already revised post-Amendment 01.
- New v1 phases ship the fleet: mesh and discovery, backend adapters (oMLX/Lemonade/vLLM), pool registry, routing engine, unified OpenAI-compatible endpoint, Mac-native control plane, and hosted coordination for account/subscription/billing.
- The agent-OS work (context manager with trust labels, checkpoint/rewind, memory with attestation, sandboxing, planner, full scheduler) is **deferred, not abandoned**. The existing PRDs for these phases move to `prds/agent-os/` and remain authoritative for v2+ work.
- Phase 4 (checkpoint/rewind), nearly complete at the time of this decision, is completed as agent-OS work and held in place against v2 resumption. Its intellectual capital is preserved.

## Consequences

**Preserved.** Foundation phases 1 and 2 ship as already planned. The architecture principles 1–10 (security-critical core) carry forward essentially unchanged. The Worker Tiering and Provider Boundary amendment (Amendment 01) is more central to v1 than it was to the original plan — pool descriptors become the core data model. The decision on inference backends (ADR-0003) is reaffirmed.

**Re-scoped.** The principles that referenced agents and tasks (4 trust labels, 5 memory taint, 6 checkpoint/rewind, 7 agent-code containment) become v2+ concerns. They do not apply to v1 because v1 does not execute agent tasks — it routes inference requests on behalf of external agent tools (Claude Code, Cursor, etc.) that run elsewhere on the user's machines. The principles still apply when v2 ships; they just aren't in scope for v1.

**Promoted.** Two concepts that were forward-looking in the original plan become first-class in v1: **requestor attribution** (formerly an implementation detail of the audit log; now a structural commitment recorded everywhere) and **cross-machine identity** (formerly out of scope for the single-machine v1; now central to the mesh's authorization model). Both land via Amendment 03.

**Added.** The hosted control plane is a new component class with no precedent in the original PRDs. It manages accounts, fleet membership, subscription, and billing. Its architectural commitment is that it never sees user content — only metadata. This is captured in Amendment 03.

**Deferred PRDs preserved.** The five-phase original plan, the Phase 3 orchestration addendum, and the in-progress Phase 4 PRD all migrate to `prds/agent-os/` with their original content. They will be revised when v2 work resumes, in light of whatever the v1 implementation has taught us.

## Rationale summary

1. **The opportunity is time-sensitive.** LM Studio is moving faster on multi-machine features than initially estimated. The window before they could plausibly ship basic orchestration is months, not years.
2. **The fleet platform is a prerequisite to the agent OS, not a competitor to it.** Building it first is not a detour; it's the right ordering.
3. **Revenue path is real.** Free tier (two machines) + paid tiers ($5–10/mo individual, $15–50/mo household/team) is a viable indie-software business with a $10–50M ARR ceiling under realistic growth, and a higher ceiling under bull-case local-AI adoption.
4. **Foundation work is preserved.** No throwaway. The two ship-able phases of foundation work continue to ship.
5. **Differentiation is structurally durable.** Multi-backend (oMLX + Lemonade + vLLM) is a position the most obvious competitor (LM Studio, single-backend) cannot easily occupy, because it would require integrating with competitors.

## Alternatives considered

- **Continue with the agent OS as planned, ship fleet as a follow-on.** Rejected: ships agent OS into a market without a validated buyer, while the fleet opportunity has a competitor (LM Studio) actively moving. The agent OS would land on top of someone else's substrate.
- **Build fleet as a sub-feature of the agent OS, not a separate product.** Rejected: couples release of the fleet (high market value, lower complexity) to release of agent OS (much higher complexity, less validated). Slows both.
- **Drop the agent OS work entirely.** Rejected: the long-term vision still matters, and the work already done (especially trust labels and checkpoint/rewind) is durable intellectual capital that the fleet platform will eventually want.
