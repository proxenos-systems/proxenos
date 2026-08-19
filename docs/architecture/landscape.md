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

**Last reviewed:** 2026-07-16 (the vLLM server-class confirmation folded into
the dual-flavor-consolidation entry at the byzantion-arc 0.19.1 patch item;
the LM Studio entry + the consolidation note from v1.0/9, 2026-06-20; oMLX
Integrations-pane entry from v1.0/8.6; IronClaw entry from 2026-06-10;
MXC/OpenShell from 2026-06-03).

## The systems

Four systems are tracked. The first two are **substrate-layer**
(they occupy the same stack position as proxd); the third is
**runtime-layer** (it occupies the position `strategos` will occupy in
the v2/v3 era, and is therefore validation for a *deferred* bet rather
than competition for a current one); the fourth (**oMLX**) is an
**inference engine — Proxenos's own supplier** — whose desktop app has
grown an overlapping *launcher* surface, so it is tracked for **territory**
(the control-plane layer, v1.0/phase-8), not isolation primitives.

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
- **OpenShell (NVIDIA).** An agent *runtime / control plane*: a **Gateway**
  (durable control-plane state, credential custody, policy authority), a
  per-sandbox **Supervisor** (the local enforcement anchor), a **Policy
  Engine**, and a **Privacy Router** (inference routing + context/PII
  control). Rust (~89%). Linux-first; on Windows it *rides on MXC*.
  Alpha, single-player.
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
| Agent has **no direct control-plane authority**; a broker mediates all of it | ADR 0007 D1: per-sandbox control-channel-only listener; the shared host socket is never bind-mounted in | OpenShell: *"the agent process itself has no direct authority to call the gateway… all gateway communication flows through the supervisor"* |
| **No raw secret in the sandbox**; the broker holds custody | Control-frame resolution post-handshake (`CredentialEnv`, tag 12), zeroized; `use_handle_from_sandbox` | OpenShell: placeholder env + proxy-time header substitution; provider keys stay at the gateway |
| **Default-deny / sole brokered egress** | `NetworkingMode::None`, or a capability-gated `CONNECT` proxy with per-connection capability re-check | OpenShell: all outbound denied by default, mandatory L7 proxy |
| **Multi-backend behind one abstraction** | `SandboxRegistry` composing youki + AVF | MXC: composable spectrum behind one SDK/schema |
| **Rust** for the security substrate | whole workspace | MXC ~71%, OpenShell ~89% |
| **Harness-neutral via transparent interception**, not a mandated agent protocol | Principle 17; OCI env + control frames | OpenShell runs agents as ordinary child processes; Claude Code/Codex "out of the box"; notably **no MCP coupling** |
| **Sandbox-by-default** for harnesses | Amendment 06 | MXC frames *unsandboxed* agents as the threat |
| **Every action attributed to a principal** | `Requestor` on every consequential audit event | MXC: local/Entra identity attribution |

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
  adoption-riskier; the market voted the other way, now 3–0. The gap is
  narrower in practice than in theory (OpenShell's "binary identity
  matching" is a crude caller-attribution capabilities generalize). The
  strongest reconciliation is likely a **declarative policy *surface*
  compiled onto the capability *core*** — operator ergonomics over a
  rigorous substrate, a strict superset of theirs.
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
- **Inference privacy / context-redaction — the clearest substrate gap.**
  OpenShell's **Privacy Router** (force model traffic through
  `inference.local`, keep provider keys broker-side, disguise PII before
  cloud calls) is a first-class component; Proxenos has the right
  substrate (daemon = sole egress; broker custody) but frames the
  problem as *credential custody*, not *inference governance*. IronClaw's
  TEE pitch ("not even the cloud provider can see your data") attacks the
  same buyer anxiety from the hosted side. The v1.0 inference proxy
  (phases 6–7) is the natural place to elevate this. Validated as a
  top-tier concern, now from two directions.
- **OS-vendor advantages we structurally cannot match.** MXC's
  kernel-enforced session isolation, Entra IdP binding, and cloud-PC
  containment exist because Microsoft owns the kernel and the identity
  plane. Riding MXC is the right Windows play *absent* deep Windows-platform
  expertise; with it, a **native HCS/Hyper-V backend** that preserves the
  capability keystone is stronger — see
  [strong-isolation-windows.md](strong-isolation-windows.md). The Entra
  identity binding, however, is a genuine OS-vendor edge a native port
  should *adopt*, not reimplement.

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

## Sandbox-hardening primitives, per platform (corrected 2026-06-03)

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
untrusted code that is a different *class* of boundary. OpenShell has no
native macOS hardening (it would run inside a Linux VM via Docker/Podman
Desktop). The VM tax (weight, Apple-Silicon-only) is the correct price
because macOS offers a third party nothing better in-kernel.

**Linux — best-in-class *default tier*, one real gap.** All three
substrate systems are shared-host-kernel containers by default; the
ceiling is identical ("the host kernel has no bug reachable from the
allowed syscall set"). Proxenos's default tier is, if anything, ahead:

- **seccomp allow-list** (`default_action = ERRNO(EPERM)`,
  `backend/seccomp.rs`) — deny-by-default, so future kernel syscalls are
  denied unless named. Explicitly denies `io_uring_*`, `clone3`,
  `unshare`, `setns`, `keyctl`/`add_key`/`request_key`, `bpf`, `ptrace`,
  `mount`/`pivot_root`, and kexec/module ops, guarded by a negative test
  (`default_profile_does_not_allow_keyctl`). This is the single
  highest-leverage primitive and the strongest posture of the three
  (MXC-via-bwrap and OpenShell read as denylists — "block dangerous
  syscalls" — which are fragile against kernel evolution; *medium
  confidence*, inferred from their docs).
- **Landlock** (`backend/landlock.rs`) — already integrated at ABI V2:
  RO/RW path partitioning applied by `proxenos-agent-entrypoint` (PID 1)
  via `landlock_create_ruleset` / `restrict_self`, fail-closed at the
  entrypoint (a non-enforced ruleset exits 64 unless `/` is mounted RO).
  The Firecracker 9p share plane has its own, separate gate —
  `probe_landlock_support` refuses a writable `Bind` at create on a host
  that cannot arm a ruleset. Not a gap. Hardening opportunity: ratchet the
  ABI (v3 truncate, v4 net, v5 ioctl-dev, v6 scoping) — tracked in
  `docs/future/0007-landlock-abi-ratchet.md`.
- **cgroups v2** (`/proxenos/<id>`, `memory.events` OOM detection),
  **user namespaces** (uid-0-inside → daemon-uid-outside), and a
  **capability-gated `CONNECT` egress proxy** with per-connection
  capability re-check + audit round it out.
- **The one real gap: no separate-kernel tier.** MXC (micro-VM /
  Hyperlight) and OpenShell (MicroVM backend) can dial up to a KVM
  micro-VM — the Linux mirror of what AVF gives us on macOS. Proxenos is
  container-only on Linux. For genuinely untrusted code this is the gap to
  close; the design is sketched in
  [`strong-isolation-linux-microvm.md`](strong-isolation-linux-microvm.md).

**Net:** macOS → Proxenos's AVF choice is the stronger primitive, full
stop. Linux → Proxenos owns the strongest *default-tier* hardening
(allow-list seccomp + Landlock + cgroups + userns + capability-gated
egress); the only thing both substrate rivals can reach and Proxenos
can't is a separate-kernel micro-VM escalation tier.

## Sources

- MXC — <https://github.com/microsoft/mxc>
- OpenShell — <https://github.com/NVIDIA/OpenShell>, docs
  <https://docs.nvidia.com/openshell/home> (and `llms-full.txt`)
- Build 2026 — <https://blogs.windows.com/windowsdeveloper/2026/06/02/build-2026-furthering-windows-as-the-trusted-platform-for-development/>
- NVIDIA × Microsoft — <https://nvidianews.nvidia.com/news/nvidia-microsoft-windows-pcs-agents-rtx-spark>
- Coverage — VentureBeat (MXC launch), abhs.in (MXC technical)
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
