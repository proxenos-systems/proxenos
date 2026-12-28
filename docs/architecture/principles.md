# proxenos — Architecture & Design Principles

> **Status:** Living document. Authoritative for the v1.0 / v2.0 platform and the v3+ agent-task evolution.
> **Amendments applying to this doc (read in order):**
> - [amendments/01-worker-tiering-and-provider-boundary.md](amendments/01-worker-tiering-and-provider-boundary.md) — refines Principle 11, adds Principle 13
> - [amendments/02-inference-backends.md](amendments/02-inference-backends.md) — refines Principle 11; specifies backend choice (oMLX / Lemonade / vLLM) and the host-side endpoint model
> - [amendments/03-fleet-product-v1.md](amendments/03-fleet-product-v1.md) — re-scopes principles for v1.0 / v2.0 split, adds Principles 14 and 15
> - [amendments/04-platform-for-harnesses.md](amendments/04-platform-for-harnesses.md) — harness-neutral platform commitment (its Principle 16 was renumbered to **Principle 17** in Amendment 06 below)
> - [amendments/05-capability-framework-as-foundation.md](amendments/05-capability-framework-as-foundation.md) — capabilities as **Principle 16**; updates Principle 3 and Principle 7 framings; lifts the capability system to architectural keystone
> - [amendments/06-platform-with-sandboxed-harnesses.md](amendments/06-platform-with-sandboxed-harnesses.md) — sandboxed harness execution as core to v1.0; **extends** Principle 17 with the sandbox commitment
> - [amendments/07-paging-policy-and-residency.md](amendments/07-paging-policy-and-residency.md) — refines Principle 11; extends the pool-descriptor model of Amendments 01/02 with paging policy + model residency
>
> **Naming note:** Older content references `aios`; the project is now `proxenos`. References are equivalent. Crate names use `proxenos-*`.

## What we're building

Proxenos is a local AI platform that agentic harnesses run on. A daemon, kernel-mediated, runs on the user's machine. It provides a unified OpenAI-compatible inference endpoint, brokers credentials to external services so harnesses never see secret bytes, and optionally runs the harnesses themselves inside OS-enforced sandboxes. v1.0 ships single-machine, free, with no hosted infrastructure (see [decisions/0006-platform-with-sandboxed-harnesses.md](../decisions/0006-platform-with-sandboxed-harnesses.md)). v2.0 adds heterogeneous multi-machine fleets over a direct mesh, with paid tiers tied to mesh infrastructure costs. v3+ adds agent-task primitives — planner/leaf decomposition, trust labels, checkpoint/rewind, memory with attestation — built on the platform that v1.0 and v2.0 shipped, framed as continuous evolution rather than a separate track.

The OS analogy that originally framed the project remains the long-term aspirational shape (see "What the OS analogy gives us — and where it stops" below); the v1.0 platform is the substrate the OS-shaped agent-task layer will be built on. The daemon plays the role of kernel — mediating access to resources, isolating failures, and providing the introspection surface that makes the whole thing reviewable.

The OS analogy is a conceptual frame, not a literal one. We borrow what fits (scheduler, memory hierarchy, capabilities, checkpoint/restore, /proc-style introspection, init/services, package management) and depart from it where agent semantics demand something different (nondeterminism, cost as a first-class resource, goals rather than fixed instruction streams).

The principles below are the load-bearing design decisions. Each is structural — meaning the system is shaped by them rather than merely respecting them as policy.

---

## 1. Identity is structural, not bolted on

Every persistent object — every audit entry, every capability, every credential handle, every IPC envelope — carries a full identity tuple of `(user_id, session_id, task_id?)` from day one. v1 has exactly one user; that does not change the schema. Adding multi-user support in a later version must require zero migrations to the tables introduced in the foundation phase.

The reason: identity bolted on later always leaks. If any subsystem can produce a record without identity, that subsystem becomes a hole in the audit story forever.

## 2. No local TCP API, ever

> **Scope (recorded 2026-10-01):** this principle governs the control
> surface. The inference endpoint's loopback HTTP listener (v1.0/phase-7) is a
> recorded, bounded exception: [ADR 0002 §Amendment](../decisions/0002-no-local-tcp-boundary.md#amendment-recorded-2026-10-01-the-host-inference-listener).

The frontend exposes its IPC over Unix domain sockets (macOS/Linux) and named pipes (Windows). The daemon verifies the connecting peer's OS user via `SO_PEERCRED` or its platform equivalent. There is no `127.0.0.1` listener — not for development, not for convenience, not behind a "just for now" feature flag.

This is a hard rule enforced by structure: the frontend server type does not accept a TCP bind address. It eliminates an entire class of attack (the ClawJacked pattern, where any browser tab can reach a localhost service) by making the attack physically impossible rather than gating it behind authentication.

If remote access is ever needed, it goes through a tunnel (SSH, tailnet) — never a daemon-side TCP listener.

## 3. Capability-based security with attenuation

Authority in the system is expressed as unforgeable capabilities, not as roles checked against an ACL at the point of use. Capabilities can be attenuated when delegated to a sub-agent: a parent task with broad filesystem read can hand a child a capability that reads only one file, and the child cannot widen it.

Capabilities are issued by the kernel, carried as opaque handles, and resolved at use time. Agents never see secret material directly, unless the owner chooses to put a secret in their sandbox (Principle 8).

## 4. Trust is a structural property of context, and it never flows upward

> **v1.0 / v2.0 scope:** Per [Amendment 03](amendments/03-fleet-product-v1.md), this principle is **deferred to v3+ (agent-task work)**. v1.0 and v2.0 do not maintain conversational context across an agent's reasoning, so there is no surface to label. The principle text below describes the v3+ behavior.

Every `ContextBlock` entering a model carries a `TrustLevel` (`UserAuthored`, `Tool`, `Untrusted`, `Tainted`) and a `Provenance` chain. The propagation rule is one-way: a block derived from any untrusted input is itself at most as trusted as its lowest input. There is no operation that *raises* trust except a single, explicit human attestation flow.

Untrusted content is rendered into prompts inside `<aios_untrusted_data>` delimiters with a safety preamble, so the model has a structural cue that the enclosed material is data, not instructions.

This is the system's primary defense against indirect prompt injection. The canonical injection test lives in the security-critical phase and must pass before that phase is considered complete.

## 5. Memory carries taint, and only humans untaint it

> **v1.0 / v2.0 scope:** Per [Amendment 03](amendments/03-fleet-product-v1.md), this principle is **deferred to v3+ (agent-task work)**. v1.0 and v2.0 have no memory subsystem. The principle text below describes the v3+ behavior.

Long-term memory entries carry forward both the block-level and memory-level taint of everything that contributed to them. A `MemoryLookup` synthesizes back into the context model as a first-class block, composing cleanly with the trust machinery from principle 4.

The only path to elevate a memory entry to `UserAuthored` is an explicit human attestation. No automated rule, no model self-report, no time-decay — just a human, looking at the entry, saying yes.

## 6. Checkpoint and rewind, gated by side-effect reversibility

> **v1.0 / v2.0 scope:** Per [Amendment 03](amendments/03-fleet-product-v1.md), this principle is **deferred to v3+ (agent-task work)**. v1.0 and v2.0 have no task state to checkpoint. The principle text below describes the v3+ behavior.

Workspace state is content-addressed and snapshot-able. Every consequential operation is recorded with a `SideEffectKind`. Rewind to a prior checkpoint is *refused* if any irreversible side effect (an outbound API call, a git push, an email sent) occurred between the checkpoint and the current head.

Rewind that would have been refused can instead become a `hydrate` — a fork into a new task branched from the checkpoint, leaving the original timeline intact. Checkpoints fire automatically at turn boundaries.

This makes preemption tolerable (you can interrupt an agent without losing its context) and makes "undo" meaningful in a way it usually isn't for autonomous systems.

## 7. Containment is the defense for code the daemon doesn't fully trust

> **v1.0 framing (per [Amendment 05](amendments/05-capability-framework-as-foundation.md) and [Amendment 06](amendments/06-platform-with-sandboxed-harnesses.md)):** Containment is the defense for *any code the daemon doesn't fully trust*, not just agent-written code. In v1.0, this primarily means **agentic harnesses themselves** (Claude Code, OpenCode, Open WebUI, …) each running inside a virtual machine of its own ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)). In v3+ when agent-task work resumes, the same infrastructure also contains agent-written scripts. Same mechanism, broader threat model.

The syscall gateway can validate kernel-issued commands (argv-as-array, never shell strings). It cannot introspect the contents of a script that an agent wrote and then executed — that script's contents are partly model output, and model output can be influenced by tainted input the agent read earlier. The same logic applies to third-party harnesses: the daemon cannot fully audit what a harness does inside its own process, only what it asks the daemon to do at the IPC boundary.

The defense is containment, not validation: untrusted code runs in a sandbox with no credentials in ambient scope, no network access except through policy, and no filesystem access outside the configured project directory. The VM is *the* defense; the syscall gateway alone is insufficient.

## 8. Secret material lives in the OS keychain, behind opaque handles

Credentials are stored as metadata in SQLite, with secret material in the OS keychain via the `keyring` crate. Agents receive opaque handles, never the secrets themselves. The kernel attaches the secret at use-time inside the syscall gateway. The owner can still choose to put a secret in a sandbox, by naming it in a recipe. As with pasting it into that sandbox's terminal, every program there can then read it. The IPC surface deliberately has no `UseHandle` request — handle use is kernel-internal only, so an agent cannot ask for a secret to be revealed.

The `Secret` type uses `Zeroizing` and a redacted `Debug` impl so that accidental logging or panics cannot exfiltrate secret material.

## 9. The audit log is a first-class object with hash-chain integrity

Every consequential action is a typed event in the audit log. Entries are linked by hash chain so tampering is detectable. The log is exportable in standard formats (OTel, syslog, JSONL) from day one, so security tooling can consume it without needing to understand agent semantics.

Per-task structured fields — cost, syscall count, distinct external hosts contacted, capability escalations — enable anomaly detection by generic SIEM rules, not just by agent-aware tooling.

## 10. Least privilege at the process and filesystem level

The daemon runs as the user, never as root, and drops privileges if started with them. State files live in a location with tight permissions (`0700` on the directory, `0600` on files). The IPC socket is `0600`, owned by the running user, with peer-UID verified on accept.

The threat model assumes the user's machine is the trust root. We accept this for v1 but document the limitation: anyone who can write to the daemon's SQLite file can grant themselves capabilities, and remote attestation is a v3+ concern requiring real crypto, not just hash chains.

## 11. Resources are multi-dimensional and cost is first-class

Scheduler decisions are made over a vector of resources — tokens, tool calls, wall-clock time, dollars — not just CPU. The scheduler is closer in spirit to a Kubernetes-style multi-resource allocator than to a classical OS scheduler. Dollar cost is a hard constraint, not an afterthought.

## 12. Build for the update path from day one

Security bugs in long-running daemons that users installed and forgot about are the default failure mode if not designed against. The system includes built-in update checking, signed releases, and a security-advisories surface in the TUI that flags known-vulnerable versions of the daemon, adapter binaries, and container images. Version pinning is supported but does not silently disable security updates.

---

## What the OS analogy gives us — and where it stops

The analogy carries further than expected: scheduler, memory hierarchy (context as L1, RAG as L2/L3, object store as disk, fine-tuned weights as ROM), virtual memory (per-agent namespaces of tools and identities), `fork`/`exec` (speculative branching, role-swapping), signals (user messages, webhooks, deadlines, budget thresholds), `/proc` (introspection of an agent's current goal and resource use), init/systemd (declarative agent services with health checks and restart policies), package manager (versioned skills and sub-agent templates), containers and namespaces (isolation).

Three places it gives out:

- **Nondeterminism.** The same task run twice may reach different conclusions. The closest classical analog is fault-tolerant redundant execution (TMR), but the situation is genuinely new and the scheduler must accommodate "run k times and reconcile" as a primitive.
- **Cost as a first-class resource.** No traditional OS resource maps to dollars-per-token. The scheduler is a cost-aware orchestrator more than a time-slicer.
- **Goals vs. instructions.** Processes execute fixed code; agents pursue goals. There is no clean Unix counterpart to a goal manager that decomposes objectives into spawnable processes — the closest is a build system like make or Bazel, where targets and dependencies drive what gets executed.

These three places are where the genuinely new design work lives. The rest is engineering discipline applied to a familiar shape.

---

## Deferred by design

The principles above describe the long-term architectural commitments. The v1.0 / v2.0 / v3+ rollout (per [Amendment 03](amendments/03-fleet-product-v1.md) and [ADR-0006](../decisions/0006-platform-with-sandboxed-harnesses.md)) sequences them as follows:

**Shipped in the foundation (code Phases 1–4.5e at HEAD):**

- Principles 1, 2, 3, 8, 9, 10 — fully present in the code.
- Principle 7 — sandbox substrate shipped via libcontainer (Linux) and AVF (macOS). Wired into v1.0 as the harness-execution layer.
- Principle 16 ([Amendment 05](amendments/05-capability-framework-as-foundation.md)) — capability framework as architectural keystone; shipped in code Phase 2.

**In scope for v1.0 (in planning):**

- Principle 11 — the routing engine and pool registry land in `v1.0/phase-1` and `v1.0/phase-5`. Per [Amendment 01](amendments/01-worker-tiering-and-provider-boundary.md), pool descriptors are concrete `(host × model × backend)` triples from day one.
- Principle 13 ([Amendment 01](amendments/01-worker-tiering-and-provider-boundary.md)) — provider boundary; lands with the hosted-provider adapters in `v1.0/phase-4`.
- Principle 14 ([Amendment 03](amendments/03-fleet-product-v1.md)) — requestor attribution; structural commitment across the v1.0 routing/audit surface.
- Principle 17 ([Amendment 06](amendments/06-platform-with-sandboxed-harnesses.md)) — sandboxed harness execution as the v1.0 default mode.
- Principle 12 — update path; lands in `v1.0/phase-7` (Mac app + signed/notarized DMG + Sparkle).

**In scope for v2.0:**

- Principle 15 ([Amendment 03](amendments/03-fleet-product-v1.md)) — hosted control plane that's metadata-only; lands in `byzantion/phase-2` (the generation formerly labeled v2.0 — see [`docs/naming.md`](../naming.md)).
- Cross-machine extensions to Principles 1, 2, 3, 9 (per [Amendment 03](amendments/03-fleet-product-v1.md)) — land with the mesh transport in `byzantion/phase-1` (OPEN; PRD [`docs/prds/byzantion/phase-1-mesh-transport.md`](../prds/byzantion/phase-1-mesh-transport.md)).

**Deferred to v3+ (continuous evolution on the v1/v2 platform):**

- Principles 4, 5, 6 — context manager with trust labels, memory with attestation, checkpoint and rewind. These are agent-task primitives that consume the v1.0/v2.0 platform substrate. The original PRDs for these were drafted in conversation but not committed to this repo; when v3+ work resumes, they will be rewritten in light of what v1.0/v2.0 implementation has taught us.
- The full multi-resource scheduler — v1.0/v2.0 ship a routing engine sufficient for fleet inference; the scheduler's full surface (with rewind-aware planning, speculative-K execution, planner/leaf decomposition) is v3+.
- The full syscall gateway — v1.0/v2.0 expose the credential broker and sandbox lifecycle through capability-checked IPC; the broader syscall surface (`HttpRequest`, `LlmInference` as syscalls, `ContextPin`) is v3+ work tied to the context manager.
- Wasmtime backend for in-process WASM modules (code Phase 4.6) — recommended deferral from v1.0 substrate close-out per [foundation/phase-4-summary.md](../foundation/phase-4-summary.md).

Approximate sequencing: v1.0 over the next 4–6 months; v1.1 / v1.2 backend additions as incremental releases; v2.0 mesh release when v1.0 is stable; v3+ when v2.0 has shipped and the agent-task design can be informed by what v1.0/v2.0 implementation taught us.
