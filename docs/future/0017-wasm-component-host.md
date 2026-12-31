# future/0017 — WASM component host: invocation plugins + the `strategos` resident orchestrator

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking v1.0; the component-host primitive + `strategos`
> resident orchestrator are the v2/v3 era. Tags 46–49 reserved untouched.
> **Note:** Design recorded; no code in v1.0; the in-tree reservations from
> foundation 4.6 are this doc's surface. Deferred capability — the v2/v3 era.
> Nothing in v1.0 blocks on it; the near-term path for orchestrator runtimes
> is a plain recipe (§"The near-term path").
> **First flagged:** 2026-06-10, post-phase-4 architecture review (the "does 4.6 make sense?" question), extended by the resident-orchestrator scenario.
> **Owner:** founder
> **Related:** `docs/foundation/phase-4-summary.md` (the 4.6 deferral), `crates/proxenos-sandbox/src/spec.rs` (`SandboxKindRequest::Wasm`, `wasm_fuel`, `wasm_epoch_deadline_ms`), `proto/ipc.proto` (tags 46–49 reserved), [`0014`](./0014-pool-observability-and-orchestrated-multiplexing.md) §2, [`0015`](./0015-recipe-base-image-layering.md) §2, [`0016`](./0016-in-sandbox-plain-http-inference.md), [`0033`](./0033-federation-routing-capability-performance.md) (the federation-aware `RouteScorer` policy installs at this seam), the future `strategos` repo.

Foundation 4.6 sketched Wasmtime as a third sandbox backend and was deferred ("no v1.0 consumer" — still true). The post-phase-4 review concluded the *positioning* was half-right, and the resident-orchestrator scenario then named the consumer that makes the corrected positioning matter. This doc records both, plus the boundary that keeps phase-6 unaffected.

## Not backend #3

A wasmtime instance is not a place where a process-tree lives: no fork/exec, no signals (epoch interruption instead), no PTY, no in-guest agent — the host *is* the supervisor. Forcing it behind the process-shaped `SandboxBackend` trait would stub half the surface. The tree already half-knows this: the registry's Wasm-kind dispatch is a *distinct* seam (→ `FeatureUnsupported` today), the reserved limit fields (`wasm_fuel`, `wasm_epoch_deadline_ms`) are meaningless to youki/AVF exactly as cgroup limits are meaningless to wasmtime, and 4.6's deferred doc was named `wasm-tool-authors.md` — invocation-shaped from the start.

**When built: share the management plane, not the process trait.** A component execution context is still a registered, owner-scoped, capability-gated, audited object (registry row, `SandboxLifecycle`-family caps, `sandbox.*`-family audit kinds, the reserved IPC tags 46–49). Its execution surface is its own: **instantiate + invoke over curated host imports, metered by fuel and epoch budgets.**

**Before it ships,** a recipe must be able to name the kinds of sandbox it allows, so that an edit cannot quietly move one from a virtual machine to a component ([`0268`](./0268-key-per-sandbox-names-by-a-stable-recipe-id.md), §Scope added 2026-10-18).

## Two consumer shapes, one core

1. **Invocation-shaped plugins** (4.6's original vision): routing scorers, recipe hooks, inference-path request/response filters, context redaction/transforms. Per-call fuel budgets, microsecond instantiation, deny-by-default imports. The reason container-per-call can never substitute: proxd needs per-invocation visibility and the latency floor of a container (~100 ms) or an AVF VM (~5–7 s handshake, measured at 4.7) is wrong by orders of magnitude.
2. **Resident components — the `strategos` orchestrator**: long-lived agent brains. This *inverts* the phase-4 containment model: a native harness is a black box inside walls (it can do anything; we constrain the walls), while a component brain is a white box fed capabilities (it can do *nothing* except through host imports the daemon implements). Zero ambient authority; every effect is brokered by construction.

Both shapes run on the same core primitive; the resident shape adds long-lived lifecycle (which the management plane already models) and a persistent-state import.

## `strategos` (the named first resident consumer)

A separate repo, `strategos` (στρατηγός — the general the broker hosts), compiled Rust → `wasm32-wasip2` component, run by proxenos's component host. It owns the **agent loop, scheduling, delegation, channel routing, and agent-level policy**. It is deliberately *not* a port of an existing TS orchestrator: JS-in-WASM is maturing (StarlingMonkey/ComponentizeJS lineage) but long-running components are its newest edge, native Node modules don't come along, and maintaining a divergent fork of a fast-moving upstream is a treadmill. The Claw-style ecosystem is the *reference for what the import surface must cover*, not the codebase to maintain.

**The contract rule:** the host-import surface (the WIT world) lives in **proxenos**, versioned with the same append-only discipline as `proto/` — strategos targets it and never owns it. Import sketch: recipe/sandbox operations (launch limbs, exec, destroy), inference (terminates at the daemon), credential handles (plaintext never enters component linear memory), pool/registry reads, audit emission, timers/scheduling, persistent state.

**Brain/limbs decomposition:** anything needing real OS userland — channel bridges (headless-Chromium messaging bridges are the canonical case), browser automation, native tools — runs as **native sandboxed sidecars launched via recipes**, coordinated by the brain through the daemon. This is stronger than the monolith it replaces: the highest-prompt-injection-risk surface (a browser touching untrusted content) gets its own isolation cell instead of cohabiting with the orchestrator.

## The boundary that stays in proxd (phase-6 unaffected)

**Pool-selection mechanism + a conservative default policy ship in proxd at phase-6.** The phase-7 endpoint must route standalone — v1.0 ships 6→7 before strategos exists, and inference routing must survive an orchestrator redeploy. What strategos gets is the **routing-policy seam**: a scorer that overrides/informs selection above the daemon's default (an invocation-shaped plugin in v2; the resident brain in v3). Mechanism/policy is the house split (the registry is capability-unaware while dispatch gates; same shape here). The agent loop, scheduling, and delegation are wholly strategos and never migrate into proxd.

## What this dissolves vs. what stays

- For **component-hosted orchestrators**, [`0016`](./0016-in-sandbox-plain-http-inference.md) dissolves: inference is a host import terminating at the daemon — no proxy-awareness, no loopback bypass, no CONNECT-form question. 0016 **remains live** for native-sandboxed harnesses (Claude Code et al.); phase-7's brokered endpoint stays their resolution. (0016 gains a cross-link, not a closure.)
- [`0014`](./0014-pool-observability-and-orchestrated-multiplexing.md) §2's orchestrated multiplexing gains its driver: the entity that would conduct pinned-backend multiplexing is the strategos brain.

## The near-term path (the cheap option, on the record)

A Claw-style runtime **as-is is just a recipe today**: Node 24 is in the guest image, the egress allow-list covers its known endpoints, phase-5 brings credential handles, `lifetime: Session`. Black-box containment, zero port effort, available the moment phase-5 lands. The component path is the v2/v3 *posture*, not a v1.x prerequisite — nothing in the v1.0 plan waits on it.

## Costs recorded

The component host is real work: a wasmtime embedding with curated WASI imports (sockets/HTTP via the host, not ambient), fuel/epoch wiring into `ResourceLimits`, component-lifecycle registry/audit treatment, and the WIT-world contract discipline. Resident components add state-persistence and upgrade/redeploy semantics. The ecosystem risks (wasi 0.2/0.3 maturity for long-running guests) are re-evaluated at adoption time, not now.

## Trigger and what "addressed" looks like

**Trigger:** the first real consumer of either shape — an invocation-shaped plugin (a routing scorer is the likeliest) **or** the strategos brain. The 4.6-era reservations stay untouched until then; the tags are never reused.

**Addressed looks like:**
- The component host in proxenos: instantiate/invoke, fuel + epoch wired to the reserved limit fields, curated imports, tags 46–49 implemented (shapes finalized then), registry rows + audit kinds for component lifecycle.
- The WIT world published from proxenos, append-only.
- The `strategos` repo bootstrapped against it (Rust → `wasm32-wasip2`); limbs launched via recipes.
- The phase-6 scorer seam consumed by the first policy plugin.
- 0016's cross-link updated; 0014 §2's driver named.
