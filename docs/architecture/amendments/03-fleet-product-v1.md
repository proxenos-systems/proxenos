# Architecture Amendment 03 — v1/v2 product scope: principle-level re-orientation

> **Status:** Accepted (revised 2026-05-19)
> **Date:** 2026-05-19 (revised same day to reflect ADR-0005 single-machine-first / mesh-deferred decisions)
> **Amends:** [architecture/principles.md](../principles.md) Principles 1, 2, 4, 5, 6, 7, 11; adds Principles 14 and 15.
> **Related:** [decisions/0004-v1-product-pivot-fleet-orchestration.md](../../decisions/0004-v1-product-pivot-fleet-orchestration.md), [decisions/0005-defer-mesh-to-v2.md](../../decisions/0005-defer-mesh-to-v2.md), [amendments/01-worker-tiering-and-provider-boundary.md](./01-worker-tiering-and-provider-boundary.md), [amendments/02-inference-backends.md](./02-inference-backends.md), [amendments/04-platform-for-harnesses.md](./04-platform-for-harnesses.md)
>
> **Note (2026-07-01):** the v2.0 mesh-transport deferral below ("WireGuard or Noise,
> decided at the mesh phase PRD") is resolved by
> [ADR 0015](../../decisions/0015-mesh-transport-iroh.md): iroh (QUIC/TLS 1.3,
> dial-by-`EndpointId`). WireGuard/Noise mentions in this amendment read as the
> historical deferral.

ADR-0004 records the pivot from "agent OS" as v1 to fleet orchestration as v1. ADR-0005 further splits that pivot into a v1.0 single-machine release (free, no hosted infrastructure) and a v2.0 mesh release (paid, with hosted infrastructure for fleet coordination and TURN relays). This amendment lifts both decisions to the principle level: it restates which principles apply unchanged in v1.0, which evolve at v2.0 when mesh ships, which are deferred to v3+ (agent OS), and which are new.

## Product scope at each version

**v1.0 — Single-machine local AI control plane.** A daemon runs on one user machine, exposing a unified OpenAI-compatible endpoint. Backend integration for oMLX first (Lemonade and vLLM follow in v1.1 and v1.2). Hosted-provider routing via the credential broker (Anthropic, OpenAI, etc., with user-supplied API keys in the OS keychain). Polished Mac control plane app for credentials, routing policy, audit visibility, model status, and harness configuration. First-class integration with Claude Code, OpenCode, and Open WebUI. Free. No accounts. No telemetry. No hosted infrastructure.

**v2.0 — Mesh and fleet.** Adds cross-machine inference distribution over a direct WireGuard or Noise-based mesh (decision deferred to the mesh phase PRD). Hosted coordination layer for fleet membership, account management, and software updates. NAT traversal in-house, with TURN relays for users behind CG-NAT. Paid tiers tied to mesh infrastructure costs: LAN-only or direct-peer cheap or free, hosted-relayed more expensive or metered.

**v3+ — Agent OS resumption.** The original agent-OS vision (context manager with trust labels, checkpoint/rewind, memory with attestation, sandboxing, planner). Becomes "Proxenos's own first-party harness, built on the Proxenos platform" — one harness among many, per Amendment 04.

## What v1.0 is not

The v1.0 product does not execute agent tasks, does not maintain conversational context, does not propagate trust labels across an agent's reasoning, does not checkpoint or rewind agent state, does not maintain memory with attestation, does not sandbox agent-written code. All of that work belongs to v3+ and the existing PRDs (in `prds/agent-os/`) remain authoritative for when that work resumes.

v1.0 also does not perform cross-machine routing, does not require accounts, does not run any hosted infrastructure, does not have paid tiers. Those are v2.0 concerns.

The bounded threat model: in v1.0, no untrusted code runs inside the daemon's processes, the daemon does not write text that gets re-read as instructions by an agent, there is no agent whose mind state the system is trying to protect from prompt injection, and there is no mesh whose trust boundary needs to be enforced. The security surface is the local IPC and the credential broker. Per Principle 8, the credential broker is already designed to the appropriate bar.

## Principle re-scope

### Carries forward unchanged at v1.0

**Principle 1 (Identity is structural).** The single-machine identity tuple `(user_id, session_id, task_id?)` is correct for v1.0. v1.0 has exactly one user per machine (the local OS user); the schema is designed for multi-user expansion (v2+) without migration. The `node_id` extension to identity arrives with v2.0 mesh.

**Principle 2 (No local TCP, ever).** The daemon's local IPC is UDS / named-pipe; no TCP listener on `127.0.0.1`. Peer credential verification (via `SO_PEERCRED` or platform equivalent) authenticates connecting clients to the local OS user. The mesh extension (mesh listener bound to the WireGuard/Noise interface only, never loopback or external) arrives with v2.0.

**Principle 3 (Capability-based security with attenuation).** Capabilities express authority within the daemon. The fleet-scope extension (capabilities revoked when a node is removed from the fleet) arrives with v2.0.

**Principle 8 (Secret material in OS keychain, opaque handles).** Central to v1.0. Hosted-provider API keys (Anthropic, OpenAI, etc.) are the primary credential class managed by the broker. The provider-direct adapter machinery from Amendment 01 makes per-provider attenuated handles work. Budget enforcement via `charge_handle` is exercised from v1.0.

**Principle 9 (Hash-chained audit log).** Per-machine in v1.0. Each daemon maintains its own audit log. Cross-machine aggregation is a v2.0 concern, handled by the hosted control plane on opt-in basis.

> **v2.0 audit-aggregation forward-compat (recorded v1.0/8r).** The fork is already chosen above — per-node chains aggregated at the hosted control plane, the *extends-fine* option, **not** a global tamper-evident ledger. The mechanism, recorded now so it is decided-on-paper rather than re-derived under mesh pressure:
> 1. Each node keeps its genesis-anchored single-writer chain **unchanged** — the v1.0 design (`HashInput` / `compute_entry_hash`, the permanent byte layout) is preserved verbatim per node.
> 2. Origin attribution is added at **aggregation time** — a `node_id` envelope or an append-only `node_id` column — and is **never stamped into the hash**: stamping `node_id` into `HashInput` would be a hash-format change requiring `audit_entries_v2` per the permanent-layout invariant, whereas an append-only column leaves every per-node `entry_hash` byte (and `GENESIS_HASH`) intact.
> 3. The control plane aggregates **metadata only** and re-verifies each node's chain **independently** — no global causal order, consistent with the content-blind hosted-layer posture (Principle 15 below).
> 4. Cross-node ordering is best-effort by timestamp, explicitly **not** a tamper-evident global sequence.
>
> Specify this together with the `Requestor::FleetPeer { node_id }` audit-attribution column (the v2 actor-origin field), so the attribution column and the aggregation design land as one v2 spec. This refutes the "we may have accidentally signed up for a distributed ledger" worry: we have not — the harder fork is not required.

**Principle 10 (Least privilege at process and filesystem level).** Daemon runs as the user, drops privileges if started with them, tight permissions on state files.

**Principle 12 (Build for the update path from day one).** Critical in v1.0 even without a hosted update server. Sparkle for the Mac app, with the daemon bundled inside the Mac app and updated via the same path. Signed releases via the Apple Developer signing identity, notarized. Static signed appcast hosted on a CDN. v2.0 adds advisory surface in the hosted control plane.

### Evolves at v2.0

**Principle 1 (Identity is structural) becomes cross-machine at v2.0.** The identity tuple expands to include `node_id`. A user's identity is stable across their fleet: every node recognizes the same `user_id`. The expansion mechanism is the v2.0 hosted control plane, which is the source of truth for user identity and fleet membership; nodes verify identity by checking membership against the control plane on join, then operate offline against cached membership for a configurable TTL.

**Principle 2 (No local TCP) gains its mesh extension at v2.0.** Cross-machine traffic uses TCP over the direct WireGuard or Noise mesh. The mesh is the authentication boundary — peers are mutually authenticated via the mesh protocol, and only nodes the user has registered to their fleet can reach each other. The daemon's mesh listener binds to the mesh interface only, never to loopback or external interfaces.

**Principle 11 (Multi-dimensional scheduler with concrete worker pools) lands in v1.0 with single-machine scope and expands at v2.0 to fleet scope.** Amendment 01 specified this principle in detail; v1.0 implements it for single-machine routing (local pools plus hosted providers). Pool descriptors land as concrete data structures in v1.0; the routing engine operates over them. The cross-machine dimension (mesh-aware routing, locality preferences, remote pool descriptors replicated from peers) arrives with v2.0.

**Principle 13 (Provider boundary) is central from v1.0.** Per-provider direct adapters, attenuated credential capabilities, no aggregating proxies in the trust core. Amendment 02's collapse to four adapters (three hosted-frontier native plus one OpenAI-compatible) is the implementation; the principle is unchanged.

### Deferred (apply when v3+ agent-OS resumes)

**Principle 4 (Trust labels never flow upward) defers to v3+.** v1.0 and v2.0 do not maintain conversational context across an agent's reasoning, so there is no surface to label. LLM responses are recorded in the audit log with the requestor that produced them; their content is not re-injected into the system.

**Principle 5 (Memory carries taint, only humans untaint) defers to v3+.** No memory subsystem in v1 or v2.

**Principle 6 (Checkpoint and rewind, gated by side-effect reversibility) defers to v3+.** No task state to checkpoint in v1 or v2. The original Phase 4 checkpoint/rewind PRD is preserved as future material for the agent-task track (drafted in conversation; not committed to this repo — see the docs workspace for the original drafts). Note that the code's *Phase 4* is the sandbox substrate (already shipped, see `docs/foundation/phase-4-summary.md`), not the original agent-OS Phase 4 (checkpoint/rewind); the numbering collision is historical and resolved by the per-track scoping documented in CLAUDE.md.

**Principle 7 (Containment for agent-generated code) defers to v3+.** No agent-written code executes in v1 or v2.

## New principles, in scope from v1.0

### Principle 14 — Requestor attribution

Every consequential call carries an attributable **requestor**, distinct from the identity tuple. Where identity says "this user is doing X," requestor says "this specific entity, acting on the user's behalf, is making this call right now."

```rust
pub enum Requestor {
    Session(SessionId),                                       // direct from a connected client
    Task(TaskId),                                             // a task making a call (v3+)
    Sandbox { sandbox_id: SandboxId, task_id: TaskId },       // sandboxed code (v3+)
    Kernel { reason: String },                                // kernel-initiated
    FleetPeer { node_id: NodeId, on_behalf_of: SessionId },   // cross-machine call (v2+)
}
```

The `Session` and `Kernel` variants are in scope from v1.0. The `FleetPeer` variant lands at v2.0 with mesh. The `Task` and `Sandbox` variants land at v3+ with agent-OS work. The enum is `#[non_exhaustive]` from the start so additions are non-breaking.

Requestor is recorded on every audit event (`requestor_kind` and `requestor_id` columns), every credential handle use, every routing decision, and every request forwarded by the unified OpenAI-compatible endpoint. The structural commitment: no code path produces a consequential audit event without a requestor, enforced by making `Requestor` a non-optional parameter on the relevant kernel APIs.

### Principle 15 — Hosted infrastructure is metadata-only (when it exists)

When hosted infrastructure exists (v2+ onwards), it never sees user content. It does not see prompts, does not see completions, does not see file contents, does not see credentials. The inference traffic is peer-to-peer over the user's own mesh; the daemon-to-daemon mesh traffic is not routed through the hosted infrastructure. The hosted layer manages: accounts, fleet membership, subscription state, software-update distribution, and opt-in aggregated telemetry (no user content).

v1.0 has no hosted infrastructure at all. Software updates use Sparkle's static signed appcast model hosted on a CDN — no per-user infrastructure, no accounts, no telemetry. This is the strongest possible expression of the principle: when no hosted layer is needed, none exists.

When the v2.0 hosted layer ships, the principle becomes a hard architectural constraint. It is also a marketing position. The free tier's economic viability at v2.0 depends on per-user infrastructure cost being negligible, which is achievable precisely because no user content flows through the hosted layer.

The hosted layer is designed as a self-hostable container image: organizations who want to run their own coordination layer for security or compliance reasons should be able to. Our operated version is the convenience offering, not the only way to run it.

## What this amendment doesn't do

- It does not introduce new threat models beyond the principles. v1.0's threat surface is a subset of the original; v2.0 adds the mesh boundary, handled by the mesh protocol.
- It does not specify the v1.0 phases. Those live in `prds/fleet/` (which despite the name covers single-machine v1.0 phases as well as v2.0 mesh phases).
- It does not specify the v2.0 mesh design (WireGuard vs Noise, NAT traversal strategy, TURN relay deployment). Those are decisions for the v2.0 mesh phase PRD.
- It does not change codebase organization or crate naming (`proxenos-*`).
