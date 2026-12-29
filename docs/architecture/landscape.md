# External landscape & architectural validation

A tracking document for external systems that occupy Proxenos's design
space — sandbox/agent-isolation runtimes from other vendors — and what
their independent choices **validate** about Proxenos's bets or
**challenge** them. This is reference context, not a normative spec; it
exists so that "are we directionally right?" can be answered against
shipped evidence rather than intuition, and so a future session inherits
the comparison instead of re-deriving it.

> **How to maintain this file.** Add an entry when a comparable system
> ships or materially changes. Keep each system's description to *what it
> is + which of our bets it touches*; the durable signal is the
> convergence/divergence ledger, not feature dumps. Stamp the review date
> and cite sources (these systems move fast and claims decay). When a
> "divergence" gets resolved — by us adopting it or by it failing — move
> it to the ledger with a note rather than deleting it.

**Last reviewed:** 2026-09-28 (OpenShell refreshed and NVIDIA PAIR added in
the 2026-09 landscape review; the nono entry from the Proxenos × nono
assessment, 2026-08-18; the vLLM server-class confirmation folded into
the dual-flavor-consolidation entry at the byzantion-arc 0.19.1 patch item;
the LM Studio entry + the consolidation note from v1.0/9, 2026-06-20; oMLX
Integrations-pane entry from v1.0/8.6; IronClaw entry from 2026-06-10;
MXC/OpenShell from 2026-06-03).

## The systems

Six systems are tracked. The first two are **substrate-layer**
(they occupy the same stack position as proxd); the third is
**runtime-layer** (it occupies the position `strategos` will occupy in
the v2/v3 era, and is therefore validation for a *deferred* bet rather
than competition for a current one); the fourth (**oMLX**) is an
**inference engine — Proxenos's own supplier** — whose desktop app has
grown an overlapping *launcher* surface, so it is tracked for **territory**
(the control-plane layer, v1.0/phase-8), not isolation primitives; the
fifth (**nono**) is **substrate-layer and the closest comparable that
exists** — a single-purpose agent sandbox occupying the narrowest
overlap with proxd's own job, from a vendor with no platform of its own
to defend. The sixth (**PAIR**) is an **inference router**. Like oMLX it
is tracked for territory, not isolation primitives: it overlaps the fleet
inference-routing plane (byzantion) for the same multi-machine,
local-model user.

Two relevant substrate systems launched at Microsoft Build 2026
(2026-06-02). They are **cooperating layers, not competitors**, and
together they span the same stack Proxenos occupies as one
vertically-integrated system.

- **MXC — Microsoft eXecution Containers.** An OS-level, kernel-enforced
  agent-sandbox *substrate*. Exposes a composable isolation spectrum —
  process isolation → session isolation → micro-VM (Nanvix / Hyperlight)
  → "Windows 365 for Agents" cloud-PC — behind **one JSON policy schema +
  one TypeScript SDK**. Rust core (~71%). Windows-first; on Linux it is
  Bubblewrap (default) / LXC, on macOS it is Seatbelt. Binds agent
  activity to a local or Entra-backed identity. Early preview.
- **OpenShell (NVIDIA).** An agent *runtime / control plane*. Since 0.1.0
  (2026-09-25) it describes itself as a runtime "for fleets of autonomous AI
  agents".
  - **Components.** A **gateway** holds control-plane state, credential
    custody and policy authority, and offers workspaces with roles, OIDC,
    and active-active HA on PostgreSQL. A **supervisor** has run *outside*
    the workload boundary since RFC 0012, and reaches a capability-free
    runtime inside the workload over one mTLS connection.
  - **Compute drivers.** Docker, Podman, Kubernetes (Helm), and an opt-in
    libkrun micro-VM with VFIO GPU passthrough. A native-Windows MXC driver
    is in the tree, documented as coming soon.
  - **Policy.** Declarative YAML policy evaluated in Rego, a Z3 **policy
    prover**, and a **policy advisor** through which an agent proposes new
    access for a human to approve.
  - **Extension and export.** OCSF and OpenTelemetry export. Extension
    points for drivers, middleware and interceptors. SDKs in Python,
    TypeScript, Go and Rust.
  - **Removed.** The **Privacy Router** recorded here on 2026-06-03 was
    removed in 0.1.0.
  - **Project.** Rust (~85%), Apache-2.0 + DCO, 13 maintainers across NVIDIA
    and Red Hat. 0.1.0 is framed as leaving alpha.
- **IronClaw (NEAR AI).** A personal AI **agent runtime** — the agent
  itself, not the substrate. A Rust reimplementation of OpenClaw
  (launched 2026-02, v0.29.x as of this review, MIT/Apache): agent loop
  with intent routing, parallel-job scheduler, routines engine
  (cron/event/webhook), heartbeat for proactive background execution,
  persistent memory with hybrid FTS+vector search over
  PostgreSQL/pgvector, and multi-channel access (REPL, web gateway,
  Telegram/Slack/WeChat as WASM channel components). Security model:
  untrusted tools run in WASM sandboxes with capability-based
  permissions and endpoint allowlists; credentials are injected at the
  host boundary with request/response **leak scanning**; prompt-injection
  defense is pattern detection + sanitization with severity policies;
  heavy work runs in Docker under an orchestrator/worker pattern. The
  agent loop itself runs as a trusted native process. Monetization is
  hosted: one-click deployment into a TEE on NEAR AI Cloud, free
  single-agent Starter tier, paid tiers for additional instances;
  inference defaults to NEAR AI's serving infrastructure. A parallel
  ground-up rewrite ("Reborn," separate binary and state root) is in
  flight on a branch, suggesting the legacy architecture is mid-restructure.
- **oMLX (engine + its desktop app).** The local inference engine
  Proxenos consumes as a backend (the oMLX adapter, v1.0/phase-2) — its
  *supplier*: every engine improvement accrues to Proxenos pools. Its own
  app has grown an **Integrations pane**: host-level, env-wired
  convenience launchers (`omlx launch claude|codex|opencode|openclaw|
  hermes|pi|copilot`), a two-state Cloud/Local toggle, per-integration
  default models, a shared MCP config. What it is *not*: no sandboxing, no
  network policy, no audit, no credential brokering, no multi-backend. The
  engine's cockpit grew a launcher hub. This touches the **control-plane**
  bet (v1.0/phase-8): it's the nearest neighbour to the Proxenos app's
  "launch a harness" surface.
- **nono (Nolabs).** A single-purpose **agent sandbox**: OS-enforced
  least-privilege confinement for agent harnesses and for the tools they
  delegate to. Rust (4 crates, ~207 K LOC). **Landlock + hand-rolled
  seccomp-BPF** on Linux, **Seatbelt** on macOS, **WSL2-only** on
  Windows — explicitly "no daemon, no container, no VM." A composable
  JSON profile system with 9 built-in profiles and 42 policy groups;
  agent-specific profiles were deliberately **moved out to a signed
  registry** (`registry.nono.sh`) whose packs are Sigstore-verified and
  signer-pinned at install. A 30 K-LOC filtering/credential proxy with
  **L7 method+path endpoint policy** and opt-in, per-route TLS
  interception. Hash-chained **and Merkle-rooted** audit with optional
  Sigstore session attestation. Apache-2.0, DCO, 107 releases in six
  months, self-described **alpha** ("use in production is not
  recommended"), OSTIF audit scheduled. Built by the Sigstore team; bus
  factor effectively 1 (1,410 of 1,640 commits from one author).
- **PAIR — NVIDIA Personal AI Router.** A **LAN inference router**, not an
  agent runtime.
  - **How it works.** Machines on one subnet discover each other over mDNS
    and pair through an out-of-band PIN exchange (an in-tree RFC 9140
    EAP-NOOB implementation). Paired nodes talk over pinned mutual TLS.
    Each independent request goes to one node running Ollama or LM Studio,
    chosen by model availability and GPU load, with retry before the first
    byte.
  - **Endpoints.** It exposes Ollama-compatible and OpenAI-compatible
    endpoints on loopback, plus an Anthropic-compatible one on its
    development branch.
  - **Stack.** Go services, an Electron desktop app for Windows, macOS and
    Linux, and a TUI.
  - **Project.** Apache-2.0 + DCO. Beta. The timeline, in order:
    - 2026-08-26: first release, v0.1.0.
    - 2026-08-28: v0.1.1, still the latest release.
    - 2026-09-03: announced on NVIDIA's developer blog.
    - Until 2026-09-21: the GitHub repository mirrored internal
      development.
    - From 2026-09-21: development happens on GitHub, on the `develop`
      branch.
  - **Scope limits.** It runs no agents, so it has no sandboxing, and it has
    no WAN or NAT path (Tailscale is on its roadmap).
  - **Relationship to OpenShell.** None is shipped or stated in either
    project's code, docs, or launch coverage.
  - **What it touches.** The fleet inference-routing plane (pools,
    `decide()`, mesh dispatch), for the same multi-machine local-model user.
    Its desktop app's plain-language state and error handling is a useful
    reference for operator UX.

**Where Proxenos sits relative to the substrate systems:** it is *both
layers fused* — its own substrate (`libcontainer`/youki on Linux, Apple
Virtualization Framework on macOS, seccomp + landlock + cgroups) **and**
its own warden (`proxd`, the capability engine, the credential broker,
the hash-chained audit log, the per-sandbox control-channel listener).
It is "MXC's substrate role + OpenShell's runtime role, minus the
OS-vendor kernel/IdP advantages, plus object-capabilities and a
tamper-evident audit chain."

**Where Proxenos sits relative to IronClaw:** *underneath it.* IronClaw
is the tenant shape, not the landlord shape — it is what
[`future/0017`](../future/0017-wasm-component-host.md) calls a
Claw-style runtime, and its nearest-term relationship to Proxenos is as
a **candidate harness recipe** (single Rust binary, enumerable
endpoints, black-box containment under youki/AVF, credential handles at
phase 5). Product collision begins only when the `strategos` agent loop
exists; until then IronClaw is the reference for what the strategos
import surface must cover, not a competitor. Its lineage is also the
origin of ADR
[0002](../decisions/0002-no-local-tcp-boundary.md)'s motivating
incident: the *ClawJacked* localhost-hijack class was demonstrated
against OpenClaw, the system IronClaw reimplements.

**Where Proxenos sits relative to oMLX:** *downstream and adjacent, not in
competition.* The cores don't collide — oMLX is the **engine** (and
Proxenos's supplier); Proxenos is the **containment/brokering/fleet
plane**. The one real overlap is two "run Claude Code locally" buttons,
and the division is stated, not hidden: oMLX's Integrations pane is the
quick, trusted, **unsandboxed, single-engine** launch; the Proxenos app's
recipe surface is the **contained, policy-bounded, audited, any-backend**
launch (design-notes decision 1, the four tenets the app implements). The
**foil to the [`future/0017`](../future/0017-wasm-component-host.md)
containment thesis** is exactly this: OpenClaw/Hermes/Pi launched
host-level-trusted from a launcher hub is the un-contained shape 0017
argues against — orchestrators consolidating at host-level launchers is
the trend to watch. **Revisit rule:** if oMLX grows sandboxing or
multi-backend brokering, the territorial calculus reopens; until then the
differentiation (containment + fleet + audit + multi-backend) holds, and
oMLX remains the supplier whose improvements accrue to Proxenos pools.

**Where Proxenos sits relative to nono:** *the same layer, one tier up,
and one job wider.* This is the first tracked system whose core job is
exactly ours, and the comparison is close enough to be useful rather
than directional. nono's boundary is a **process** under
Landlock/Seatbelt; Proxenos's weakest boundary is a container (the
Linux default tier) and every platform can reach a hardware VM —
Firecracker on Linux, AVF on macOS, HCS on Windows — a different class
of boundary, and the one place the gap is categorical rather than
incremental. Going the
other way, nono is ahead where Proxenos has spent no budget: shipped
packages on seven channels, a public signed registry with third-party
publishing, per-tool child sandboxes with independent credentials, and
a consumable library. What it is *not*: no fleet or mesh, no
cross-machine identity, no inference routing or model brokering, no VM
tier, no formal verification of its authorization model. **Revisit
rule:** re-read when nono tags 1.0, when it unbundles Sigstore behind a
feature flag, or when the OSTIF audit publishes — the first two change
the adoption arithmetic, the third changes the assurance comparison.

**LM Studio (engine) + the local-engine field consolidating (v1.0/9).** LM
Studio is the second local engine Proxenos consumes (`LmStudioAdapter`,
v1.0/phase-9) — and the first that runs on **Linux**, where oMLX (Apple-Silicon-
only) cannot, which is the concrete unblock for the mesh-era "UI + backends e2e
on Linux" goal. The broader observation worth tracking: the local-inference field
is **consolidating on dual-flavor servers** that speak *both* the OpenAI
(`/v1/chat/completions`) and a native **Anthropic-compatible** (`/v1/messages`)
surface — oMLX and LM Studio both do, **and vLLM confirmed the trend from the
server class** (core ships `/v1/messages` on the default server since v0.11.1,
with an official Claude Code integration page; consumed as the third local
engine, `VllmAdapter`, the byzantion-arc 0.19.1 patch item — the first
CUDA-class GPU server backend). Ollama / llama.cpp are the obvious next ones.
That convergence is exactly what lets Proxenos broker any of them to Claude
Code **uniformly, with no translation** (the phase-7 cross-flavor-translation
deferral stays deferred). Proxenos's per-engine surface is the four adapter
specifics (probe / residency / flavor / calibration); everything downstream is
backend-generic, so each new dual-flavor engine is an adapter, not a re-plumb —
vLLM's landed as exactly that, with the *degenerate* residency mapping
(`Pinned`, always-`Resident`) evidencing the seam is right-sized. The same
adjacency tenets apply per-engine: Proxenos never manages the engine (no model
download/load/quantize UI) — `lms`, the LM Studio app, and `vllm serve` own
that.

## Convergence ledger — bets the industry independently matched

### Substrate layer (MXC / OpenShell)

Arrived at separately, these are the same load-bearing decisions:

| Bet | Proxenos | MXC / OpenShell |
| --- | --- | --- |
| Agent has **no direct control-plane authority**; a broker mediates all of it | ADR 0007 D1: per-sandbox control-channel-only listener; the shared host socket is never bind-mounted in | OpenShell: *"the agent process itself has no direct authority to call the gateway… all gateway communication flows through the supervisor"*; since RFC 0012 the supervisor runs outside the workload boundary |
| **No raw secret in the sandbox**; the broker holds custody | Control-frame resolution post-handshake (`CredentialEnv`, tag 12), zeroized; `use_handle_from_sandbox` | OpenShell: placeholder env + proxy-time header substitution; provider keys stay at the gateway |
| **Default-deny / sole brokered egress** | `NetworkingMode::None`, or a capability-gated `CONNECT` proxy with per-connection capability re-check | OpenShell: all outbound denied by default at L4, mediated by seccomp user-notification; L7 rules default to allow-and-log (`audit`) unless set to `enforce` |
| **Multi-backend behind one abstraction** | `SandboxRegistry` composing youki + AVF | MXC: composable spectrum behind one SDK/schema |
| **Rust** for the security substrate | whole workspace | MXC ~71%, OpenShell ~85% (2026-09) |
| **Harness-neutral via transparent interception**, not a mandated agent protocol | Principle 17; OCI env + control frames | OpenShell runs agents as ordinary child processes; Claude Code/Codex "out of the box"; notably **no MCP coupling** |
| **Sandbox-by-default** for harnesses | Amendment 06 | MXC frames *unsandboxed* agents as the threat |
| **Every action attributed to a principal** | `Requestor` on every consequential audit event | MXC: local/Entra identity attribution |

### Substrate layer (nono)

| Bet | Proxenos | nono |
| --- | --- | --- |
| **Sandbox-by-default**, not opt-in | Amendment 06; harnesses ship in sandboxes from first launch | Least-privilege enforced out of the box; `workdir.access` defaults to `none` — the agent gets *nothing* unless granted |
| **No raw secret in the sandbox**; the broker holds custody | `Secret` with compile-fail-enforced no-`Display`/`Serialize`; the post-handshake `CredentialEnv` frame keeps bytes out of the OCI env and cmdline | Proxy injection with **phantom tokens**: the child env holds a fake token the proxy swaps for the real credential — *"the agent never sees the API key"* |
| **Egress is allow-listed at a broker-owned proxy**, not left ambient | The per-sandbox CONNECT proxy is the sole off-box byte-stream path; DNS closed by construction | Child restricted to `NetworkMode::ProxyOnly`; hostname allow-list + a **non-overridable** metadata/link-local deny floor that survives enterprise proxy chaining |
| **Audit must be tamper-evident**, not a log file | Hash-chained SQLite, permanent hash function, genesis check at startup | `hash_chain()` **plus** a domain-separated Merkle tree over event leaves with inclusion proofs (`audit.rs:676/690/820`), an append-only flock'd ledger, optional Sigstore session signing |
| **Confinement must be irreversible from inside** | The sandbox holds no daemon session; the control listener accepts only `SandboxControlHello` | *"Once sandbox is applied … there is no API to expand permissions"*; elevation only via a supervisor **outside** the sandbox |
| **The delegated tool is the real attack surface** | Recipes pre-issue exactly the declared grants; no unbounded factory | Per-tool **child sandboxes** with separate policy, filesystem grants, and credentials, launched by a broker outside the agent's control |

Six bets, arrived at independently by a team whose background is
software-supply-chain security rather than sandboxing — the strongest
convergence signal in this file to date. The audit row is the sharpest,
because tamper-evident hash chaining is the bet that most often reads
as over-engineering until someone else builds it too.

### Runtime layer (IronClaw)

IronClaw's convergences land on the **0017 surface** — they validate the
deferred WASM-component-host design, not the v1.0 inference product:

| Bet | Proxenos (0017, deferred) | IronClaw (shipped) |
| --- | --- | --- |
| **WASM for invocation-shaped extension**, with capability-gated, deny-by-default imports | Component host: curated host imports, per-call fuel + epoch budgets, deny-by-default HTTP | WASM tool sandbox: explicit capability opt-in (HTTP, secrets, tool invocation), endpoint allowlists, per-tool rate/resource limits |
| **WASM is not a process sandbox**; process trees go in OS containers | "Not backend #3" — youki/AVF for process-shaped workloads | Docker orchestrator/worker for heavy jobs; WASM reserved for tools and channels |
| **Channels/extensions as drop-in WASM components** | strategos limbs + invocation plugins over a versioned WIT world | Telegram/Slack/WeChat shipped as WASM channels; "dynamic tool building" compiles agent-described tools to WASM without restart |
| **Secrets never appear in extension code** | Credential handles; plaintext never enters component linear memory | Credentials injected at host boundary, never exposed to WASM code |
| **Rust** for the runtime | strategos: Rust → `wasm32-wasip2` | Whole runtime Rust (~90%), explicitly contrasted against the TypeScript original |

Two systems with different goals partitioning the substrate identically
— WASM for invocation-shaped extension, OS containers for process trees
— is shipped-evidence validation of 0017's central claim, independent of
the MXC/OpenShell convergence already recorded.

The convergence is the proof of direction. It does **not** close the
ecosystem/distribution gap (Microsoft + NVIDIA + OpenAI + Windows
distribution + RTX/DGX hardware on the substrate side; NEAR's ecosystem
treasury, token-incentivized builder funding, and an installed
OpenClaw-heritage community on the runtime side — vs. a 0.0.x project).
"More rigorous architecture" and "will win the market" are different
claims; hold them separately. The funding signal cuts both ways: that a
well-resourced player built a security-first agent runtime validates the
market's appetite for the security posture; that it monetizes via
**cloud TEE hosting and inference serving** means the position Proxenos
occupies — local-first substrate, heterogeneous-fleet inference
brokering, coordination as the paid layer — remains unoccupied by it.

## Divergences & open bets

- **Object-capabilities vs declarative policy — our one contrarian,
  un-validated bet.** MXC and OpenShell both chose declarative allow/deny
  policy (JSON/YAML; host/method/path/binary; hot-reload), *not*
  capabilities. IronClaw's WASM permissions are likewise a declarative
  manifest (capability *opt-ins* + allowlists), not object-capabilities —
  a third independent vote for the declarative surface. Principle 16 is
  theory-stronger (POLA by construction, attenuation, delegation) but
  adoption-riskier; the market voted the other way, now 4–0 with nono
  (next bullet) as the fourth vote. The gap is narrower in practice than
  in theory (OpenShell's "binary identity matching" is a crude
  caller-attribution capabilities generalize). The strongest
  reconciliation is likely a **declarative policy *surface*
  compiled onto the capability *core*** — operator ergonomics over a
  rigorous substrate, a strict superset of theirs.
- **nono is the first tracked system to ship the reconciliation this
  file predicted.** Its library is a policy-free capability primitive
  (`CapabilitySet`, monotonic, irreversible once applied) and its CLI is
  a composable JSON profile system that compiles down onto it — *"a
  declarative policy **surface** compiled onto the capability **core**"*,
  near-verbatim, built by someone else first. The honest caveat: nono's
  capabilities are a permission *bundle*, not object-capabilities —
  there is no attenuation partial order, no unforgeable reference, no
  delegation. So it validates the **layering**, not the core. That is
  still the most actionable external signal we have: the ergonomic layer
  we keep deferring is the layer everyone else leads with, and building
  it does not require giving up the substrate.
- **Trusted-native orchestrator vs contained orchestrator.** IronClaw's
  agent loop, memory, and routing run as a trusted host process; only
  tools are contained. 0017's resident-component model inverts this:
  strategos is a white box with zero ambient authority, every effect
  brokered through host imports by construction. Theirs is the pragmatic
  posture (shipping today); ours is the structurally stronger one
  (deferred). Same shape as the capabilities split above — and the same
  caveat: at v1.0 we ship neither, because v1.0 does not execute agents.
- **Detective vs preventive credential controls.** IronClaw injects
  secrets at the host boundary and then **scans** outbound traffic for
  leaks — a detective control, marketed as such ("exfiltration gets
  caught before it leaves"). Proxenos's broker custody is preventive:
  plaintext structurally never enters the sandbox (or, per 0017,
  component linear memory), so there is nothing to scan for. Scanning is
  bypassable by encoding; custody is not. This is the clearest
  architectural divergence at the runtime layer and the one to hold the
  line on.
- **Heuristic vs structural injection defense.** IronClaw ships
  pattern-based injection detection + sanitization now; Proxenos's
  answer (trust labels, taint propagation) is structural but deferred to
  agent-OS resumption. They have a shipping heuristic; we have an
  unshipped invariant. Honest scoreboard: at present, neither system has
  a structural defense in users' hands.
- **Loopback-TCP control surfaces persist in the wild.** IronClaw
  Reborn's WebUI is a TCP listener on `127.0.0.1:3000` with an
  env-bearer token and origin allowlists — a *careful* instance of the
  exact surface class whose careless instance produced ClawJacked, in
  the same product lineage. Configuration discipline vs structural
  elimination (ADR 0002's UDS-only boundary). Validation that the
  boundary decision still differentiates.
- **Inference privacy / context redaction: an open problem on both
  sides.**
  - **When first recorded (2026-06-03)**, OpenShell's **Privacy Router**
    made this the clearest substrate gap. It forced model traffic through
    `inference.local`, held provider keys broker-side, and disguised PII
    before cloud calls.
  - **OpenShell removed the Privacy Router** and its managed inference
    routes in 0.1.0 (its upgrade guide; PR #3195). Inference is now ordinary
    provider-profile egress, model selection is a client concern, and
    content handling moved to optional supervisor middleware.
  - **Proxenos** keeps a *routed* inference plane, with a structural hosted
    gate, daemon-side key attachment, and envelope-gated mesh dispatch. Like
    every tracked system, it implements no content governance.
  - **IronClaw's TEE pitch** still addresses the same concern from the
    hosted side.
  - **Net:** this is a shared open problem, not a gap against a shipped
    comparator.
- **OS-vendor advantages we structurally cannot match.** MXC's
  kernel-enforced session isolation, Entra IdP binding, and cloud-PC
  containment exist because Microsoft owns the kernel and the identity
  plane. Riding MXC is the right Windows play *absent* deep Windows-platform
  expertise; with it, a **native HCS/Hyper-V backend** that preserves the
  capability keystone is stronger — see
  [strong-isolation-windows.md](strong-isolation-windows.md). The Entra
  identity binding, however, is a genuine OS-vendor edge a native port
  should *adopt*, not reimplement.
- **Opt-in interception vs structural refusal.** Both default to a
  CONNECT tunnel with hostname allow-listing; neither intercepts by
  default. The fork is what happens when finer policy is wanted. nono
  makes TLS interception an opt-in, per-route, **fail-closed**
  capability (ephemeral session CA via `rcgen`, trust bundle handed to
  the child through `SSL_CERT_FILE`) and buys **method+path** authority
  with it — a brokered `gh` token bounded to `GET /repos/…/issues/**`.
  Proxenos refuses `mitm_enabled` at sandbox-create, before the
  backend-availability guard, and accepts the hostname as its ceiling.
  nono buys per-endpoint authority at the cost of standing inside the
  session; we keep the session opaque at the cost of coarser policy.
  This is the first shipped, credible instance of the other side of
  `future/0013`, and the clearest thing we could adopt without adopting
  anything — see `future/0099`.
  OpenShell (2026-09) takes a third position. It terminates TLS **by
  default** with a per-sandbox ephemeral CA, and `tls: skip` opts out. That
  is how it offers method/path rules and credential substitution inside
  request bodies. One axis now has three shipped positions: refuse
  (Proxenos), opt-in per route (nono), and on by default (OpenShell).
- **Runtime approval: three shipped flows that approve different things.**
  - **OpenShell's policy advisor approves a policy change.** Its approval
    loop has shipped since 2026-05, and digest-bound review since 2026-08.
    - A denied connection becomes a proposed rule, which the agent can
      refine with a rationale.
    - A workspace admin approves it in the CLI or TUI; an opt-in auto-approval
      is gated by the prover's risk delta (below).
    - The approval is bound to a digest of the reviewed inputs, so drift
      forces a re-review. An approved rule persists until it is undone.
    - It can unblock access no policy anticipated, at the cost of a durable
      widening.
  - **nono** ships a second instance: the `openat` user-notification prompt
    below.
  - **Proxenos approves one use of an allowance the phone signed in
    advance** (ADR 0034, ratified 2026-10-07 on the gortyn/phase-6 flagship,
    `0.29.0`).
    - A Touch ID touch at the seat spends it, through the Mac's Secure
      Enclave key, biometry-only. Nothing durable is minted. Every ask
      spends, so the allowance bounds the prompts a person can be shown as
      well as the acts.
    - With no answer, the request fails closed in bounded time, with one of
      four typed reasons (`approval_timeout`, `approval_declined`,
      `approval_failed`, `approval_withdrawn`). They are never relayed to
      another seat, and they reach the sandbox through the
      `/run/proxenos/agent-refusal` notice.
    - The existing `grant.allowed` / `grant.denied` rows record the factor
      kind, its key fingerprint, the allowance spent and whether a use was
      counted. No audit kind was added.
    - Runtime approval consumes and never creates, so a compromised daemon
      has nothing to widen; creating authority stays with the phone.
    - The trade-off mirrors OpenShell's: it never unblocks an act no grant
      anticipated.
    - The shipped scope is SSH-agent signing (`userauth` and `sshsig`) for
      a Mac seat's own sandboxes. The approval is daemon-side, so any harness
      gets it unmodified. The phase's demo takes (non-evidence, listed by
      sha256 in `docs/prds/gortyn/results/M6.5-real-fleet.md`) ran Claude
      Code, Hermes and Pi.
    - An agent learns why it was refused only when its repository points
      it at the notice: `future/0214`.
- **Machine-checked policy: the same tool, aimed at different objects.**
  OpenShell shipped a Z3 policy prover first, in 2026-04. Proxenos's prover
  crate (2026-05-29) was prompted by reviewing it, and aims the solver
  elsewhere.
  - **OpenShell's prover** checks an operator's *policy change* at runtime:
    boundary containment, plus a per-proposal risk delta that gates
    auto-approval.
  - **Proxenos's prover** checks the capability lattice itself, at test time.
    It runs a differential check of the attenuation order against a second,
    SMT-encoded implementation. It also runs a bounded query over delegation
    chains: can two legal chains recombine a filesystem read with an egress
    path to an attacker host?
- **Deny-by-default vs block-the-known-bad.** On Linux, Proxenos's Firecracker
  guest runs a seccomp **allow-list** — `SCMP_ACT_ERRNO(EPERM)` as the default
  action, with 287 named syscalls allowed (plus `clone` without a
  namespace flag), so a syscall added by a future
  kernel is denied unless someone names it. nono has **no allow-list
  profile at all**: its four installers (`install_seccomp_block_network`,
  `install_seccomp_proxy_filter`, `install_seccomp_af_unix_filter`,
  `install_seccomp_notify`) each default to `SECCOMP_RET_ALLOW` and
  carve out named exceptions with `ERRNO` or `USER_NOTIF`. That is
  targeted deny-listing, and it means the kernel's full syscall surface
  stays reachable from a nono sandbox by design. Recorded here rather
  than in the ledger because it is the one substrate primitive where an
  otherwise-converging project went the other way — and it is the
  single largest contributor to the isolation gap, more than the
  container-vs-process framing suggests on its own.
- **A signed public registry vs seeded local recipes.** nono moved its
  agent-specific profiles *out* of the binary into `registry.nono.sh`,
  where packs are Sigstore-verified, namespace-matched to the signer's
  repo org, and signer-pinned in a lockfile at install. Proxenos seeds
  its recipes silently and locally; there is no sharing, publishing, or
  third-party authoring path. Their model makes a policy a
  **distributable, attestable artifact** and turns recipe coverage into
  a community surface rather than a maintainer cost — which is precisely
  why they cover more harnesses than we do with a fraction of the
  substrate. The supply-chain question their design answers (who signed
  this policy, and may they?) is one we have not had to ask because we
  have no distribution. We would inherit it the moment we did.
- **A process boundary that runs everywhere vs a kernel boundary that
  does not.** nono's floor is Landlock/Seatbelt with a zero-second start
  and no disk cost; ours is a container, with a hardware VM available
  and seeded as the brokered default. Ours is the categorically stronger
  boundary and we should not trade it. But nono's floor serves a
  constituency ours does not — KVM-less hosts, CI runners, nested virt,
  locked-down laptops — the same constituency `future/0050` names for a
  gVisor middle rung. The honest read is that our tier ladder has no
  bottom rung, deliberately, and that this costs us reach rather than
  correctness. Note also nono's own asymmetry, which cuts against its
  reach claim: Landlock cannot express deny-within-allow, so the
  sensitive-path `deny` protections its docs present as a defence are
  **macOS-only guarantees**.

## IronClaw as input to strategos (forward reference)

When strategos work begins, IronClaw is the live checklist for the
brain/limbs decomposition (0017 §"Brain/limbs"):

- **Channel set to cover:** Telegram, Slack, WeChat — including the SILK
  voice path, which requires a standalone native decoder
  (libclang/bindgen-bound) shipped *beside* the main binary. That an
  all-Rust, WASM-forward project was forced to a native sidecar for a
  codec is direct evidence for the native-sandboxed-limbs split over
  porting everything into the component.
- **Capability checklist:** routines (cron/event/webhook), heartbeat
  (proactive background execution), parallel jobs with self-repair,
  hybrid memory search, identity files. Each maps to a host import or a
  limb recipe; none requires moving the agent loop into proxd.
- **Stack contrast to preserve:** PostgreSQL + pgvector (server-grade,
  install-heavy) vs SQLite (+ Litestream) — their choice reflects
  cloud-deployment intent; ours reflects local-first. Not a gap to close.

## Sandbox-hardening primitives, per platform (corrected 2026-06-03; updated 2026-09-28)

A primitives-level read of who has the stronger isolation boundary
*at the substrate layer* (IronClaw is excluded: its host process is
trusted by design, so it does not compete on this axis — its WASM tool
sandbox is an extension mechanism, not a harness boundary). (An earlier
informal pass understated Proxenos's Linux posture; this section is
checked against the shipped backend code.)

**macOS — Proxenos's AVF VM is the categorically stronger primitive.** The
only options a non-OS-vendor has are Seatbelt (TrustedBSD MAC, *shared*
XNU kernel, full host syscall surface reachable, custom-profile path
deprecated) and a hardware VM. MXC uses **Seatbelt**; Proxenos uses
**AVF** (separate guest kernel behind the Apple-Silicon hypervisor;
guest→host surface collapses to the VMM's virtio/vsock devices). For
untrusted code that is a different *class* of boundary. OpenShell (2026-09)
runs its gateway natively on macOS. Its sandboxes default to the Docker
Desktop Linux VM, and an opt-in libkrun micro-VM on Hypervisor.framework
offers the same class of boundary as AVF, as an option rather than the
default. The VM tax (weight, Apple-Silicon-only) is the correct price
because macOS offers a third party nothing better in-kernel.

nono is a second data point for the same verdict: like MXC it uses
Seatbelt, reached by direct FFI to `sandbox_init` rather than shelling
out to `sandbox-exec` — the better of the two available approaches to a
primitive Apple has deprecated in headers, with a documented
~17,770-rule ceiling. Two independent third parties choosing Seatbelt
reinforces the reading that macOS offers a non-OS-vendor nothing better
in-kernel.

> **Note, 2026-12-27 (ADR 0039):** Proxenos has no container tier any more; every
> Linux sandbox is a micro-VM. What follows compares the container tier of the
> review date, and the two files and the test it names are gone. The seccomp list
> and Landlock are now in the micro-VM's guest.

**Linux — best-in-class *default tier*, and the micro-VM gap has
closed.** MXC, OpenShell
and Proxenos are all shared-host-kernel containers by default (nono, the
fourth substrate system, is not — see below); among the three the
ceiling is identical ("the host kernel has no bug reachable from the
allowed syscall set"). Proxenos's default tier is, if anything, ahead:

- **seccomp allow-list** (`default_action = ERRNO(EPERM)`,
  `backend/seccomp.rs`) — deny-by-default, so future kernel syscalls are
  denied unless named. Explicitly denies `io_uring_*`, `clone3`,
  `unshare`, `setns`, `keyctl`/`add_key`/`request_key`, `bpf`, `ptrace`,
  `mount`/`pivot_root`, and kexec/module ops, guarded by a negative test
  (`default_profile_does_not_allow_keyctl`). `clone` is allowed only without a
  `CLONE_NEW*` flag (one argument rule on both Linux tiers, `future/0159`, resolved
  2026-11-03), so it cannot reach the namespace surface the `unshare` denial
  closes. This is the single
  highest-leverage primitive and the strongest posture of the three
  (MXC-via-bwrap reads as a denylist, which is fragile against kernel
  evolution; *medium confidence*, inferred from its docs. OpenShell's own
  workload filters are default-allow with targeted blocks, read in code at
  `b77f5ddf`, 2026-09. Under its Docker and Kubernetes drivers, the
  runtime's default allow-list profile still applies beneath them, so the
  deny-list stands alone only inside its micro-VM guest.)
- **Landlock** (`backend/landlock.rs`) — already integrated at ABI V5:
  RO/RW path partitioning applied by `proxenos-agent-entrypoint` (PID 1)
  via `landlock_create_ruleset` / `restrict_self`, fail-closed at the
  entrypoint (a non-enforced ruleset exits 64 unless `/` is mounted RO).
  The Firecracker 9p share plane has its own, separate gate —
  `probe_landlock_support` refuses a `Bind` at create on a host
  that cannot arm a ruleset. Not a gap. Hardening opportunity: ratchet the
  ABI (v4 net, v6 scoping) — tracked in
  `docs/future/0007-landlock-abi-ratchet.md`.
- **cgroups v2** (`/proxenos/<id>`, `memory.events` OOM detection),
  **user namespaces** (uid-0-inside → daemon-uid-outside), and a
  **capability-gated `CONNECT` egress proxy** with per-connection
  capability re-check + audit round it out.
- **nono breaks the container consensus.** The first tracked system
  whose Linux default is *not* a container: Landlock plus a hand-rolled
  seccomp-BPF filter set, no namespaces, no rootfs — directly comparable
  to our container tier's own primitives. It carries one capability we
  do not have: **seccomp user-notification on `openat`/`openat2` with fd
  injection via `SECCOMP_IOCTL_NOTIF_ADDFD`**, which turns a denial into
  a human approval prompt instead of an `EPERM`. A genuinely different
  answer to the day-two denial problem, worth recording whether or not
  we ever want it.
- **The virtualized tier — a gap when first written, closed since.**
  MXC (micro-VM / Hyperlight) and OpenShell (a libkrun micro-VM driver,
  opt-in rather than auto-detected) can dial
  up to a KVM micro-VM — the Linux mirror of what AVF gives us on macOS.
  Proxenos was container-only on Linux when this section was first
  corrected; the **Firecracker micro-VM backend** (ADR 0023, 0.20.0)
  closed that — one external micro-VM per sandbox behind the frozen
  registry. The design sketch that led there is
  [`strong-isolation-linux-microvm.md`](strong-isolation-linux-microvm.md).

**Windows — the HCS Hyper-V backend remains the strongest posture among
tracked systems that are not Microsoft.** nono has no native Windows
story at all (WSL2 only; `Sandbox::support_info()` reports Windows as
unsupported off Linux/macOS), so the gap widens rather than narrows.

**Net:** macOS → Proxenos's AVF choice is the stronger primitive, full
stop. Linux → Proxenos owns the strongest *default-tier* hardening
(allow-list seccomp + Landlock + cgroups + userns + capability-gated
egress) and, since ADR 0023, the same virtualized (micro-VM)
escalation tier the substrate rivals reach.

## Sources

- MXC — <https://github.com/microsoft/mxc>
- OpenShell — <https://github.com/NVIDIA/OpenShell>, docs
  <https://docs.nvidia.com/openshell/home> (and `llms-full.txt`); re-read at
  `b77f5ddf` (v0.1.2+11, 2026-09-28): the 0.1.0 upgrade guide, the support
  matrix, RFCs 0011–0014, `crates/` and `proto/`
- PAIR — <https://github.com/NVIDIA/Personal-AI-Router> (the `develop`
  branch at `bdd010c`, 2026-09-28). Releases: v0.1.0 on 2026-08-26 and
  v0.1.1 on 2026-08-28. The move from an internal mirror to open
  development is recorded in its PR #100 and Discussion #101, both
  2026-09-21. Docs <https://docs.nvidia.com/personal-ai-router>; NVIDIA
  developer blog announcement, 2026-09-03.
- Build 2026 — <https://blogs.windows.com/windowsdeveloper/2026/06/02/build-2026-furthering-windows-as-the-trusted-platform-for-development/>
- NVIDIA × Microsoft — <https://nvidianews.nvidia.com/news/nvidia-microsoft-windows-pcs-agents-rtx-spark>
- Coverage — VentureBeat (MXC launch), abhs.in (MXC technical)
- nono — <https://github.com/nolabs-ai/nono> (README, AGENTS.md,
  NOGENT.md, GOVERNANCE.md, SECURITY.md, `crates/` read at `11fc2446`,
  captured 2026-08-18, v0.73.0), docs <https://docs.nono.sh>, registry
  <https://registry.nono.sh>
- IronClaw — <https://github.com/nearai/ironclaw> (README, captured
  2026-06-10, v0.29.1), docs <https://docs.ironclaw.com/>, product
  <https://www.ironclaw.com/> (TEE hosting + tier structure), launch
  coverage 2026-02 (aithority.com), NEAR governance forum (builder-funding
  proposals, gov.near.org)

## See also

- [`strong-isolation-linux-microvm.md`](strong-isolation-linux-microvm.md)
  — design sketch for the Linux micro-VM tier (the one real Linux gap).
- [`sandboxing.md`](sandboxing.md) — the shipped sandbox architecture.
- [`harness-recipes.md`](harness-recipes.md) — the mechanism by which
  IronClaw-class runtimes are hosted today, ahead of strategos.
- [`app.md`](app.md) — the control-plane app (v1.0/phase-8), where the
  four oMLX tenets are implemented and the launcher-hub division lives.
- [`linux-packaging.md`](linux-packaging.md) — the Linux bring-up of the app
  (v1.0/phase-10): the AppImage vehicle (Flatpak a structural non-goal), the
  systemd-user-service lifecycle, and the installed-then-bundled `proxd` seam.
- ADR [0002](../decisions/0002-no-local-tcp-boundary.md) — the UDS-only
  boundary; ClawJacked originates in IronClaw's product lineage.
- ADR [0007](../decisions/0007-sandbox-session-authority-hardening.md) —
  the no-in-sandbox-session hardening the substrate ledger's top row
  refers to.
- [`../future/0017-wasm-component-host.md`](../future/0017-wasm-component-host.md)
  — the deferred component host IronClaw's WASM architecture
  independently validates; strategos brain/limbs.
- [`../future/0099-nono-backend.md`](../future/0099-nono-backend.md) — the
  nono adoption verdict: decline the library and the backend, keep the
  standalone-proxy sidecar open on a demand trigger.
