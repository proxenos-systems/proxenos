# Architecture Amendment 06 — Platform for sandboxed agentic harnesses

> **Status:** Accepted
> **Date:** 2026-05-20
> **Amends:** [architecture/principles.md](../principles.md) — extends Principle 17 (introduced by [Amendment 04](./04-platform-for-harnesses.md)) with the sandboxed-execution commitment.
> **Related:** [decisions/0006-platform-with-sandboxed-harnesses.md](../../decisions/0006-platform-with-sandboxed-harnesses.md), [amendments/04-platform-for-harnesses.md](./04-platform-for-harnesses.md), [amendments/05-capability-framework-as-foundation.md](./05-capability-framework-as-foundation.md)

Amendment 04 introduced the harness-neutral platform commitment as Principle 17 (renumbered from its original Principle 16 to give Amendment 05 the structural-foundation slot at 16). This amendment **extends Principle 17** with a second commitment that flows from it: **agentic harnesses run inside sandboxes managed by the daemon, with the daemon socket bind-mounted in as their only outbound surface.** Credential brokerage, inference routing, and host-mediated external operations all reach the harness through that single channel.

## Principle 17 (extended) — Harness-neutral platform with sandboxed execution

Proxenos does not implement an agent loop, does not maintain conversational context for end users, does not render chat UI, does not orchestrate tool use, does not present prompts to users. Those are the responsibilities of agentic harnesses (Claude Code, OpenCode, Open WebUI, Pi, Cursor, Aider, Continue, and others). Proxenos provides:

1. **A unified OpenAI-compatible inference endpoint** the harness configures as its model provider.
2. **Brokered credentials** the harness requests via opaque handles, never possessing the secret bytes.
3. **Sandboxed execution** of the harness itself: a libcontainer-managed Linux container on Linux/WSL or a Firecracker micro-VM on native Linux (the capability-scoped separate-kernel tier, ADR 0023), an Apple Virtualization Framework VM on macOS, an HCS Linux UVM on Windows (ADR 0013), with the daemon socket bind-mounted in as the only path back to the host.

The structural commitments:

**No code path in the daemon assumes a specific harness is the caller.** The daemon serves any caller that speaks the OpenAI-compatible protocol correctly. Harness-specific behavior — if any is ever needed — lives in optional configuration recipes and quirk shims, not in the request-handling path.

**Harnesses do not have ambient access to the host.** The sandbox provides: no ambient network access (egress flows through the daemon or is explicitly allowed per the user's policy), no ambient filesystem access outside the user's project directory (mounted in per the user's configuration), no ambient environment-variable leakage from the user's shell, no ambient access to other processes on the host, no ambient access to the OS keychain.

**The daemon socket is the harness's only outbound channel by default.** Bind-mounted on Linux/WSL, virtio-vsock on macOS. The harness reaches the inference endpoint through this socket. It reaches credentials through this socket. It reaches the audit emission path through this socket. It cannot reach any host service the daemon hasn't explicitly arranged.

**Sandbox lifetime is configurable per harness recipe.** Some harnesses (CLI tools invoked once per task) want short-lived sandboxes; others (long-running chat interfaces) want session-lifetime sandboxes. The platform supports both via the existing `SandboxSpec.limits.wall_time` field and per-recipe defaults shipped with the v1.0 harness integration recipes.

**Network policy is configurable per harness recipe.** v1.0's `NetworkingMode::DaemonOnly` is the strictest default. Some harnesses legitimately need direct network access for operations the daemon doesn't broker (`git push` to a remote, package registry fetches, etc.). The recipe declares the harness's network requirements; the user approves or restricts them. Future PRDs may add `NetworkingMode::DnsAllowList(Vec<String>)` for finer control.

## Consequences

**The credential broker is the harness's path to all external service credentials.** GitHub, GitLab, npm, AWS, SSH keys — every credential the harness needs to do work — lives in the OS keychain, is requested via the broker, and is attached to the outbound operation by the daemon. The harness never sees the secret bytes. This is the same `Broker::use_handle_from_sandbox` machinery the existing code already implements; v1.0 just exercises it against real harness traffic at meaningful volume.

**The inference endpoint is reachable from inside the sandbox.** When the harness inside a sandbox configures its model provider as `http://daemon.local/v1` (or whatever the canonical name is), the request flows through the bind-mounted daemon socket to the routing engine. The routing engine sees the request as originating from the sandbox; audit attribution carries the sandbox ID. The harness experiences a normal OpenAI-compatible endpoint; the daemon experiences a capability-checked, audited, attributable request.

**The base image needs to host harnesses, not just agent-written shell scripts.** The existing Debian-slim base image (~150MB compressed) is the right shape but needs the harness toolchain. v1.0 ships with Node.js (Claude Code, OpenCode, Open WebUI are all Node-based) and the supporting userland. Image size grows but stays well under the PRD's 200MB ceiling. Future harness additions extend the base image or ship harness-specific images via the existing multi-stage Containerfile pattern.

**macOS guest image is similarly extended.** Same Debian-arm64 base, same Node addition, same build pipeline. The existing `assets/macos-guest/build.sh` already handles multi-stage builds and arm64 cross-compilation; adding Node is straightforward.

**Harness configuration recipes are first-class platform artifacts.** v1.0 ships recipes for Claude Code, OpenCode, and Open WebUI. A recipe defines: the harness binary or invocation, the network policy, the mount set, the credential handles to issue, the sandbox lifetime hint, the OpenAI-compatible endpoint configuration the harness needs. The Mac app generates the right launcher invocation from the recipe; the user clicks "Run Claude Code in sandbox" and it works.

## What this amendment does not change

- Principle 11 (multi-dimensional scheduler, pool descriptors) — unchanged.
- Amendment 02 (inference backend selection: oMLX/Lemonade/vLLM with OpenAI-compatible endpoints) — unchanged.
- Amendment 03 (v1.0 single-machine, v2.0 mesh, no hosted infrastructure in v1.0) — unchanged.
- Amendment 04 (harness-neutral platform; supersedes its Principle 16 numbering, which becomes Principle 17 here).
- Amendment 05 (capabilities at Principle 16) — unchanged.

## What it adds beyond the prior framing

- Sandboxed harness execution as *core* to v1.0, not an optional security tier.
- The base image expansion (Node etc.) as a v1.0 commitment.
- The macOS guest image extension to host harnesses, not just minimal shell binaries.
- Harness configuration recipes as first-class artifacts the Mac app generates and the daemon consumes.
- Network-policy declaration per recipe, with `DaemonOnly` as the strictest default and more permissive modes available where the harness legitimately needs them.

## Cross-references

- `proxenos-sandbox` crate (~10,100 LOC, native Linux + macOS AVF backends shipped)
- `crates/proxenos-sandbox/src/spec.rs` — `SandboxSpec`, `NetworkingMode`, `Mount`, `EnvValue`
- `crates/proxenos-sandbox/src/backend/native_linux.rs` — libcontainer-driven Linux backend
- `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` — Apple Virtualization Framework backend
- `crates/proxenos-credentials/src/broker.rs::use_handle_from_sandbox` — credential-injection path from sandbox
- `assets/base-image/Containerfile` — Linux base image
- `assets/macos-guest/Containerfile` — macOS AVF guest image
- v1.0/phase-3-harness-recipes (forthcoming PRD)
