# future/0018 — Async status for long-running RPCs

> **Status:** Resolved
> **Kind:** deferred-refinement
> **Resolved:** v1.0/8.2 (2026-06-12) — the async-job registry (IPC tags 92–95), exactly the
> recorded shape.
> **Blocking:** Not blocking v1.0; `recipe_launch` (4.7) and `calibrate_pool`
> (6.4) hold a dispatch connection for operator-scale durations — correct for a
> single-operator CLI. Generic submit/status (or status-stream) pattern, solved
> once; trigger = the first UI-facing consumer (phase-8 app expected; phase-7
> endpoint streaming a possible early arrival). Resolved at v1.0/8.2 (the
> async-job registry).
> **Note:** RESOLVED at v1.0/8.2 (phase-8 — the expected trigger). The shape
> shipped exactly as recorded: generic submit → job id → status poll (IPC tags
> 92–95), an in-memory session-scoped `JobRegistry` on the kernel, BOTH long
> RPCs migrated onto connection-free `*_operation` internals with the sync
> tags (84, 86) kept as thin doors over the same fns (no per-RPC bespoke async
> paths), and no new audit kinds. The phase-7 question resolved itself: the
> inference stream and this status channel share NO frame type — inference
> rides its own data-plane channel (vsock 52002 / inference.sock), and the job
> status poll is plain request/response on the host socket; they never needed
> a common transport. Jobs do not survive daemon restart and drop at session
> close — recorded limitations (phase-8 PRD §8.2 / design-notes decision 4).
> Original record, kept verbatim — Status (original): Deferred (pattern
> recorded; no code in v1.0). Severity (original): Deferred refinement. Not
> blocking — v1.0's two long RPCs are correct for a single-operator, CLI-driven
> daemon (tokio never blocks the daemon; the test-client simply waits). The
> cost is recorded so the v1 synchronous choice stays a conscious one and the
> pattern gets solved once, not per-RPC.
> **First flagged:** 2026-06-11, during v1.0/phase-6 (routing) milestone 6.4 — `calibrate_pool` became the second long synchronous RPC.
> **Owner:** founder
> **Related:** [`crates/proxenos-kernel/src/recipe_launch.rs`](../../crates/proxenos-kernel/src/recipe_launch.rs) (the 4.7 ready-wait), the v1.0/6.4 `calibrate_pool` handler ([`crates/proxenos-kernel/src/dispatch.rs`](../../crates/proxenos-kernel/src/dispatch.rs) `handle_calibrate_pool`), [`prds/v1.0/README.md`](../prds/v1.0/README.md) (the phase-7 endpoint + phase-8 app sketches).

Two IPC RPCs now hold a dispatch connection synchronously for operator-scale durations, and the pattern compounds as UI-facing callers arrive. v1 answers both the same way — block the connection, let the caller wait — which is right for one operator at a CLI but reads as a frozen surface the moment a GUI or a long-lived endpoint sits in front of it. This records the generic fix so it is solved once.

## The gap

- **`recipe_launch`** (v1.0/4.7) holds the connection through a bounded ~30s ready-wait *plus* the recipe's `setup_command`, which on a first launch of the seeded Claude Code recipe is a real `npm install -g` — tens of seconds of cold start.
- **`calibrate_pool`** (v1.0/6.4) holds it through a model fault-in + the full oMLX bench run (trigger → poll `/results` to completion) — **minutes**, not seconds, on a cold large model.

Both are correct v1 behavior: the daemon runs on tokio so a blocked connection task starves nothing, the operator is single, and the test-client is a synchronous CLI that is content to wait. But the duration is unbounded-by-nature (an `npm install` over a slow link; a 120B model load), and each future surface adds a caller for whom a minutes-long blocking request is a hung UI: **phase-7's brokered endpoint** and **phase-8's Mac app** both put a user (or a programmatic client expecting timely frames) in front of these calls.

## The shape (if built)

Solve it **generically**, not per-RPC: a submit → job-id → poll-status (or a status-stream control frame, whichever the control protocol grows first) pattern that any long operation opts into, with the existing synchronous forms kept as **thin wrappers** for CLI ergonomics (the test-client keeps `pool calibrate <id>` blocking; it just waits on the job under the hood). Explicitly **not** bespoke async plumbing bolted onto each RPC — that is the outcome this doc exists to prevent.

A note on scope boundaries: **inference streaming is not this pattern.** A token stream is the *response* (the bytes the caller asked for arrive incrementally), whereas this is a *status channel* for an operation whose result is small (a `Sandbox` handle, a `ThroughputSample`) but whose completion is far away. They are different shapes — but the streaming machinery phase-7 builds for inference may be adjacent enough to share transport (a server-streaming frame type), so they are worth designing within sight of each other.

## Trigger

The **first UI-facing consumer of either RPC**:

- **Expected:** phase-8's Mac app — the first surface where a human watches a `recipe_launch` or `calibrate_pool` spinner and a multi-minute freeze is a defect.
- **Possible early arrival:** phase-7's endpoint. If it grows server-streaming for inference anyway, the status-channel machinery may be cheap to add in the same pass — fold it in then rather than waiting for phase-8.

## What "addressed" looks like

- A generic submit/status (or status-stream) control-protocol shape, with job ids.
- `recipe_launch` and `calibrate_pool` migrated onto it, with their current synchronous signatures preserved as thin CLI-facing wrappers.
- No per-RPC bespoke async paths.
- A decision on whether the phase-7 inference-stream transport and this status channel share a frame type.
