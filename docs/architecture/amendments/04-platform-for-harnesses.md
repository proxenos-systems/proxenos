# Architecture Amendment 04 — Platform for agentic harnesses

> **Status:** Accepted
> **Date:** 2026-05-19 (original); renumbered 2026-05-20 (its Principle 16 became Principle 17 when [Amendment 05](./05-capability-framework-as-foundation.md) lifted capabilities to Principle 16, and [Amendment 06](./06-platform-with-sandboxed-harnesses.md) extends this amendment).
> **Amends:** [architecture/principles.md](../principles.md); related to [amendments/03-fleet-product-v1.md](./03-fleet-product-v1.md) Principles 14 and 15.
> **Adds:** Principle 17 (renumbered from Principle 16; see date note above).
> **Related:** [decisions/0005-defer-mesh-to-v2.md](../../decisions/0005-defer-mesh-to-v2.md), [amendments/06-platform-with-sandboxed-harnesses.md](./06-platform-with-sandboxed-harnesses.md)

This amendment formalizes a position that has been implicit since the v1 pivot: Proxenos is, structurally and intentionally, **a platform that agentic harnesses run on**, not an agentic harness itself.

## Principle 17 — Harness-neutral platform

Proxenos does not implement an agent loop, does not maintain conversational context for end-users, does not render chat UI, does not orchestrate tool use, does not present prompts to users. Those are the responsibilities of agentic harnesses (Claude Code, OpenCode, Open WebUI, Pi, Cursor, Aider, Continue, and others). Proxenos provides the substrate they consume: a unified OpenAI-compatible endpoint, credential management with per-provider attenuated scopes, audit attribution, routing policy, model availability, and (in v2) cross-machine inference distribution.

The structural commitment: **no code path in the daemon assumes a specific harness is the caller.** The daemon serves any caller that speaks the OpenAI-compatible protocol correctly. Harness-specific behavior — if any is ever needed — lives in optional adapter shims, not in the request-handling path.

## Consequences

### What this means for the codebase

- The daemon's request-handling code is harness-agnostic. It receives requests over the OpenAI-compatible endpoint, attributes them to the configured requestor (per Principle 14), routes them through the policy table (per Principle 11 and Amendment 01), and forwards to the selected backend. The same code path serves Claude Code, OpenCode, Open WebUI, curl, and any future harness.
- Harness-specific integration work, where it exists, takes the form of *configuration recipes* and *quirk shims*, not request-path branches. A "recipe" is documentation plus optional config (where to point the harness, what API key value to use, what model names the harness expects). A "quirk shim" is a thin middleware that adapts the harness's specific use of the OpenAI protocol to a form the daemon handles — only when a harness deviates from the protocol in ways that can't be addressed through configuration.
- Quirk shims live in their own crate (`proxenos-harness-shims` or similar), are opt-in per harness, and never modify request semantics — only translate format.

### What this means for the product

- v1.0 ships first-class integration recipes for three harnesses: **Claude Code** (the anchor; existing agent-os Phase 3 spec work informs the integration), **OpenCode** (the second harness, chosen for learning velocity over reach), and **Open WebUI** (the chat-interface representative). "First-class" means: explicitly tested in CI against pinned harness versions, documented setup recipes, bugs in the integration treated as P0.
- Additional harnesses are supported best-effort via the standard OpenAI-compatible protocol. Documentation includes a "harnesses known to work" list maintained as a community contribution surface.
- The harness selection is revisitable. If OpenCode's trajectory diverges from where the prosumer audience is going, Pi or another tool replaces it as the second first-class harness. The platform commitment doesn't pick winners; it makes any winner easy to support well.

### What this means for positioning

- v1.0 messaging: "the local AI control plane your agentic tools deserve" or similar — frames the product as the substrate, not as competing with the harnesses themselves.
- v2.0 messaging: "heterogeneous local AI fleet across your machines" — adds the multi-machine layer to the platform story.
- v3+: if and when Proxenos ships its own agentic harness (built on the platform, as the original agent-OS vision contemplated), that harness is *one of many* harnesses the platform supports. The platform commitment does not change.

### What this rules out

- **Embedding a chat UI in the Mac app.** The Mac app is a control plane — fleet management, credentials, routing, audit, harness configuration. It is not a place where users chat with models. (Open WebUI exists; it's better at that than we would be.) Users who want a chat interface install Open WebUI and configure it to point at Proxenos.
- **Implementing tool-use protocols in the daemon.** Tool use is a harness-level concern. The daemon forwards tool-use requests through the OpenAI-compatible protocol as the harness specifies them; it does not interpret, validate, or execute tool calls.
- **Maintaining conversational state.** The daemon is stateless across requests (excepting the audit log, the credential broker's budget windows, and routing-policy state). Conversation history lives in the harness.
- **Building harness-equivalent features that compete with what harnesses do well.** The platform's value is in being the best substrate, not in being a mediocre version of what every harness already does.

### What this leaves room for

- The eventual agent-OS work (preserved in `prds/agent-os/`) becomes "Proxenos's own first-party harness, built on the Proxenos platform." It is not in conflict with the platform commitment because it is one harness among many, opt-in, and uses the same substrate interfaces other harnesses use.
- iOS/iPadOS companion apps (flagged in earlier discussion as a v2+ differentiation move) are control-plane companions, not harnesses. They show fleet status, manage credentials, configure routing — they don't host an agent loop.
- API-level integrations (programmatic access to routing policy, credential management, audit) are useful and in scope as the platform matures. They're a natural extension of the platform commitment.

## Why this matters

Agentic harness fragmentation is real and accelerating: every team building agents seems to be building their own harness, every IDE is shipping its own variant, and the long tail of harnesses keeps growing. Proxenos sitting underneath all of them, as the inference substrate they configure as their model provider, is a structurally durable position. Each harness adopted is a distribution channel. Each new harness that emerges is a potential adoption surface, not a competitive threat.

The alternative — building our own harness and competing on UX — pits a small team against well-funded competitors (Anthropic, OpenAI, Google, every IDE vendor, every developer tooling startup). The platform position avoids that fight entirely by being a complement to every harness rather than a competitor to any.

## Open questions deferred

- **When to add a fourth or fifth first-class harness.** Probably after v1.0 ships and we see which harnesses our actual users adopt. Pi is the likely fourth; Continue or Aider for IDE/coding workflows; Cursor if its model-provider configuration becomes flexible enough.
- **Quirk shim mechanism.** If we discover harnesses that need genuine middleware adaptation (not just configuration), the exact mechanism (proxy layer, request rewriter, response normalizer) is implementation detail. Defer to when a real need surfaces.
- **API surface beyond OpenAI-compatible.** If a harness wants to use Anthropic's native protocol or another vendor's, we could expose multiple endpoints from the same backend. Defer until demand surfaces.
- **Telemetry and analytics for harness adoption.** Useful product data (which harnesses are actually being used, what models, what request shapes) but requires hosted infrastructure that doesn't exist in v1.0. Revisit with v2 hosted layer design.
