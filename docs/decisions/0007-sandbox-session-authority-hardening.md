# ADR 0007 — Sandbox-session authority hardening: structural sandbox isolation

> **Status:** Accepted
> **Date:** 2026-06-01
> **Related:** [Amendment 06](../architecture/amendments/06-platform-with-sandboxed-harnesses.md) (sandboxed-harness containment), [Amendment 05](../architecture/amendments/05-capability-framework-as-foundation.md) (Principle 16), [principles.md](../architecture/principles.md) (Principle 7, containment), [architecture/sandboxing.md](../architecture/sandboxing.md), [architecture/capabilities.md](../architecture/capabilities.md). Gates foundation milestone 4.8 (sandbox IPC RPCs) — this ADR lands first.

## Context

While planning the Phase 4.8 IPC surface (sandbox RPCs at oneof tags 40–49), a review of the capability model surfaced a latent privilege-escalation path on the Linux backend, plus the unconstrained-issuance gap that made its blast radius total. Both were verified against the shipped code.

### The escalation chain (Linux, in-threat-model, latent but reachable)

A sandboxed harness's outbound surface is the daemon's Unix socket, bind-mounted into the container at `/run/proxenos/daemon.sock` (Amendment 06: "the daemon socket is the harness's only outbound channel"). Four shipped facts compose into an escalation:

1. **Session authority is UID-only.** `CapabilityEngineImpl::instantiate_session_capabilities` (`proxenos-capabilities/src/engine.rs`) keys solely on the resolved `user.id`'s role bindings. `CheckContext.calling_sandbox` is populated for audit only and gates nothing. No code path reduces a session's authority because the connection originated inside a sandbox.

2. **A Linux sandbox process presents the daemon's own UID.** The OCI user-namespace mapping is `single_id_mapping(0, host_uid, 1)` (`proxenos-sandbox/src/backend/oci_spec.rs`) — container-uid-0 maps to the daemon's host UID. The entrypoint runs as container-uid-0, and `exec`'d children inherit it (no uid drop in `proxenos-agent-entrypoint/src/linux.rs`).

3. **The daemon trusts that UID.** The UDS listener admits any peer where `verify_uid(peer.uid, daemon_uid)` holds (`proxenos-ipc/src/peer.rs`, `proxenos-ipc/src/listener.rs`). A sandbox process presenting the daemon's UID passes, resolves via `get_or_create_local_user` to the **owner**, and `instantiate_session_capabilities` issues the full owner set — including `CapabilityIssue` and `CredentialManage`.

4. **`CapabilityIssue` is an unconstrained mint primitive.** `CapabilityEngineImpl::issue` writes any grant as a fresh root capability (`parent_id = None`) with no subsumption check, and the IPC handler `handle_issue_capability` (`proxenos-kernel/src/dispatch.rs`) only checks that the caller *holds* `CapabilityIssue`, then mints whatever grant the request carries, owned by the caller. (Contrast `CapabilityEngineImpl::attenuate`, which enforces `child ⊑ parent`.) This is the AWS-IAM `PutUserPolicy` shape: holding the issue authority is sufficient to mint *any* authority for yourself. (D2 below **reframes rather than fixes** this: the "mint anything" power is the deliberate mechanism for minting *scoped* per-resource capabilities, and after D1 it is no longer reachable from inside a sandbox.)

Composed: any code inside a Linux sandbox that sends an `OpenSessionRequest` over the bind-mounted socket — instead of the entrypoint's `SandboxControlHello` handshake — obtains a full **owner** session, and from there can mint itself any capability, use any credential, and manage any sandbox. That defeats the Amendment 06 containment commitment ("the harness cannot reach any host service the daemon hasn't explicitly arranged") for daemon-mediated authority, even though the OS-level isolation (seccomp, landlock, namespaces) is intact.

The path is **latent** — no shipped component opens an in-sandbox user session. The legitimate entrypoint sends `SandboxControlHello`, which `handle_connection` routes to the supervisor without opening a session; credentials reach the harness as environment variables pushed post-handshake over the control channel (`CredentialEnv`, `sandbox_control.proto` tag 12), not via harness-initiated RPCs. But it is **reachable**: the socket is `rw` and present in the container, `connect(2)` is on the seccomp allow-list (the entrypoint itself uses it), and a normal session requires no nonce. It is **Linux-specific**: on macOS the sandbox reaches the daemon over a per-VM vsock listener whose peers carry a `uid = 0` placeholder that does not resolve to the owner (`get_or_create_local_user` returns `AutoCreateRefused`).

### A v1.0 sandboxed harness needs zero daemon session capabilities

Confirmed against Amendment 06, ADR 0006, and the v1.0 phase plan: every service the harness obtains from the daemon arrives by a mechanism that is *not* a capability-gated session.

- **Credentials** arrive as environment variables, resolved by the daemon via `Broker::use_handle_from_sandbox` and pushed over the control channel as a `CredentialEnv` frame; the entrypoint applies them with `setenv(2)` so exec'd children inherit them. The harness never calls a credential RPC.
- **Inference** (v1.0 phases 6–7, not yet built) is a daemon-served, unauthenticated OpenAI-compatible HTTP proxy, attributed by origin — not a capability session.
- **Audit** of a harness's operations is emitted by the daemon (the backend already populates `actor_sandbox` on `sandbox.*` events and egress events), not by a harness-initiated append.

So sandbox-originated sessions can be prevented entirely without removing any intended v1.0 capability.

## Decision

A dedicated security-hardening milestone, landing **before** 4.8, makes sandbox containment structural (D1) and reframes the issuance concern (D2).

### D1 — Structural sandbox isolation via per-sandbox control-channel listeners (not detect-and-reject)

Each Linux sandbox gets its **own** daemon socket, and that listener speaks **only the control-channel protocol** — the exact analogue of the macOS per-VM `VZVirtioSocketListener`. The backend creates a per-sandbox UDS at `${state_dir}/sandbox-sockets/<sandbox_id>.sock`, owns its accept loop, and bind-mounts *that* socket (never the shared host socket) into the container at the unchanged in-container path. A first frame that is `SandboxControlHello` proceeds to the supervisor handshake (`accept_control_handshake`, reused as-is, nonce check intact); any other first frame (notably `OpenSession`) is rejected and closed. The shared host listener stays host-client-only and now rejects `SandboxControlHello` (defense-in-depth).

Therefore a sandbox's only daemon byte-path is a control-channel-only listener (per-sandbox UDS on Linux, per-VM vsock on macOS): **owner authority is unreachable from inside a sandbox by construction** — no `/proc`/cgroup inspection, no PID-reuse seam, no policy branch that can be forgotten. This is the maximally-structural realization of the chosen "per-sandbox sockets" direction, and it makes the two backends symmetric.

### D2 — Issuance-bounding deferred; `CapabilityIssue` is an owner-admin primitive

The first cut of this milestone delegation-bounded the IPC `IssueCapability` RPC (issue only a grant `⊑` a capability you already hold). Implementation showed that to be **incompatible with the shipped capability model and unnecessary in v1**, so it was dropped:

- **Incompatible.** `CapabilityIssue` is the deliberate mechanism for minting *scoped, per-resource* capabilities the issuer does **not** itself hold. The credential broker mints a `CredentialUse` capability per handle this way (`CredentialUse` is intentionally never template-seeded — see `docs/architecture/credentials.md`), and 4.8 mints a `SandboxExec` per sandbox the same way. Strict delegation-bounding denies exactly these, breaking credential-handle issuance — a shipped phase-3 flow.
- **Unnecessary in v1.** D1 already closes the only *reachable* escalation: a compromised in-sandbox agent cannot open a session, so it can never reach `IssueCapability`. After D1 the sole holder of `CapabilityIssue` is the **host owner**, which is the trust root of its own single-host daemon (it already has full daemon authority and host root). Host-owner self-issuance is not an escalation — and this is exactly where the AWS-IAM analogy breaks: IAM principals are *not* root, so policy-editing is true escalation; the Proxenos owner *is* root. The IAM shape applies to the sandbox case (closed by D1), not the host-owner case.

So v1 keeps `CapabilityIssue` **unbounded** and documents it as an **owner-only admin primitive** whose safety rests on (a) being seeded owner-only and (b) D1's guarantee that sandboxes cannot open sessions. A real bound matters only once **non-root principals** can hold issue authority — v2 fleet peers, v3+ sub-agents — and that needs a coherent delegation model (delegate-only-what-you-hold **plus** scoped per-resource minting), not a one-line subsumption check. It is deferred to that work and tracked in `docs/future/0006-issuance-authority-bounding.md`.

### D3 — `open_session` is untouched

Because sandboxes never open sessions (D1), there is no sandbox session to tag. The forward-declared `sessions.sandbox_id` column and `Session.sandbox_id` field stay unused, and `IdentityStore::open_session` keeps its signature. A future milestone that allows attenuated sandbox sessions (for an inference-over-control-channel path) would activate the column then.

## Consequences

- **The escalation is closed structurally and symmetrically.** After D1, every daemon byte-path reachable from inside a sandbox is a control-channel-only listener; the verification step for this milestone is to enumerate those paths and confirm the property. macOS needs no functional change (already per-VM + control-only + incidentally UID-safe); the work brings Linux to parity.
- **`CapabilityIssue` stays unbounded and is documented as an owner-admin primitive** (no wire/behavior change). `capabilities.md` and CLAUDE.md record that v1 issuance is intentionally unbounded — safe via owner-only seeding + D1 — and that bounding it is deferred to the v2/v3 delegation model.
- **Phase 4.8 is superseded in part.** The PRD's 4.8 "session attribution" deliverable — integrate `attribute_connection` into the listener, populate `sessions.sandbox_id`, carry `actor_sandbox` on sandbox-opened sessions — assumed sandbox processes open attributed sessions. They no longer can. Sandbox-originated *operations* remain attributed through the backend's existing audit emission. 4.8 reduces to the host-facing RPC surface (create/exec/signal/destroy/get/list at tags 40–45) plus test client and e2e, and its acceptance ("exec a command that opens an IPC connection … `session.opened` with `actor_sandbox`") is revised — that scenario was the very demonstration of this vulnerability.
- **One new CLAUDE.md invariant** is added: a sandbox's only daemon byte-path is a control-channel-only listener (per-sandbox UDS / per-VM vsock); the shared host socket is never bind-mounted into a sandbox. A companion note documents that `CapabilityIssue` issuance is intentionally unbounded in v1 (owner-admin primitive).
- **New per-sandbox listener lifecycle.** A listener + accept task is created at `create()` and torn down at `destroy()` and during `reconcile_at_startup`, mirroring the macOS per-VM listener and the existing orphan-all reconcile. This is more moving parts in the create/destroy hot path than a shared socket — the cost the structural option deliberately accepts.
- **Deferred to v2/v3 (tracked in `docs/future/`):** (1) bounding issue-authority once non-root principals (fleet peers, sub-agents) can hold `CapabilityIssue` — a real delegation model, not a subsumption one-liner (`0006-issuance-authority-bounding.md`); (2) per-recipe/per-task *attenuated* sandbox sessions (hierarchical orchestration; natural consumer is the future inference-over-control-channel path).

## Alternatives considered

- **Peer-cgroup detect-and-reject (single shared socket).** Identify sandbox-origin by reading `/proc/<peer_pid>/cgroup` for `/proxenos/<id>` and reject `OpenSession` from such peers. Robust for all descendants and far less plumbing than per-sandbox listeners, but it is a runtime check with a (narrow, fail-closed) PID-reuse seam and a policy branch that must be remembered at every entry point. Rejected in favor of the structural option because this is a dedicated security milestone and the team chose to pay for structure now; recorded as the lighter fallback.
- **Per-sandbox sockets that still route to `handle_connection`, rejecting `OpenSession` by policy.** Keeps the door open for a future attenuated sandbox session, but reintroduces a policy branch and a live-but-powerless session surface. Rejected: the control-only listener is strictly more structural and the product needs no sandbox session in v1; a future milestone can relax it deliberately.
- **Allow sandbox sessions with zero capabilities.** Tag `sessions.sandbox_id`, owner identity, empty cap set. Closes the escalation but leaves a powerless session abstraction with no v1 consumer and invites "why does this exist." Rejected for v1; folded into the v2 deferral.
- **Delegation-bound the IPC `IssueCapability` now (the original D2).** Allow issuing only a grant `⊑` a capability the caller already holds. Rejected during implementation: it is incompatible with the shipped scoped-capability-minting flow (the credential broker mints a `CredentialUse` the owner does not hold; 4.8 mints a `SandboxExec` the same way), and it is unnecessary in v1 because D1 already closes the only reachable escalation and the sole `CapabilityIssue` holder is the host owner = root. See D2.
- **A targeted denylist (block re-minting `CapabilityIssue`/`CredentialManage`, allow scoped grants).** A middle ground that keeps the credential/sandbox flows working. Rejected for v1: it only has teeth against non-root `CapabilityIssue` holders, which D1 already prevents from existing — so it adds a special-case denylist for a v2/v3-only benefit. The real bound belongs in the v2/v3 delegation model.
- **Leave as-is (owner = trust root, sandbox = OS-contained).** Rejected: the containment is policy (owner-only seeding + the convention that nothing opens an in-sandbox session), not structure, and 4.8 was about to normalize sandbox-originated sessions — turning a latent path into a documented feature.
