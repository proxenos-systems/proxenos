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

**Last reviewed:** 2026-06-03 (sources captured same day).

## The systems

Two relevant systems launched at Microsoft Build 2026 (2026-06-02). They
are **cooperating layers, not competitors**, and together they span the
same stack Proxenos occupies as one vertically-integrated system.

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

**Where Proxenos sits:** it is *both layers fused* — its own substrate
(`libcontainer`/youki on Linux, Apple Virtualization Framework on macOS,
seccomp + landlock + cgroups) **and** its own warden (`proxd`, the
capability engine, the credential broker, the hash-chained audit log, the
per-sandbox control-channel listener). It is "MXC's substrate role +
OpenShell's runtime role, minus the OS-vendor kernel/IdP advantages, plus
object-capabilities and a tamper-evident audit chain."

## Convergence ledger — bets the industry independently matched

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

The convergence is the proof of direction. It does **not** close the
ecosystem/distribution gap (Microsoft + NVIDIA + OpenAI + Windows
distribution + RTX/DGX hardware vs. a 0.0.x project) — "more rigorous
architecture" and "will win the market" are different claims; hold them
separately.

## Divergences & open bets

- **Object-capabilities vs declarative policy — our one contrarian,
  un-validated bet.** MXC and OpenShell both chose declarative allow/deny
  policy (JSON/YAML; host/method/path/binary; hot-reload), *not*
  capabilities. Principle 16 is theory-stronger (POLA by construction,
  attenuation, delegation) but adoption-riskier; the market voted the
  other way. The gap is narrower in practice than in theory (OpenShell's
  "binary identity matching" is a crude caller-attribution capabilities
  generalize). The strongest reconciliation is likely a **declarative
  policy *surface* compiled onto the capability *core*** — operator
  ergonomics over a rigorous substrate, a strict superset of theirs.
- **Inference privacy / context-redaction — the clearest gap.** OpenShell's
  **Privacy Router** (force model traffic through `inference.local`, keep
  provider keys broker-side, disguise PII before cloud calls) is a
  first-class component; Proxenos has the right substrate (daemon = sole
  egress; broker custody) but frames the problem as *credential custody*,
  not *inference governance*. The v1.0 inference proxy (phases 6–7) is the
  natural place to elevate this. Validated as a top-tier concern.
- **OS-vendor advantages we structurally cannot match.** MXC's
  kernel-enforced session isolation, Entra IdP binding, and cloud-PC
  containment exist because Microsoft owns the kernel and the identity
  plane. Riding MXC is the right Windows play *absent* deep Windows-platform
  expertise; with it, a **native HCS/Hyper-V backend** that preserves the
  capability keystone is stronger — see
  [strong-isolation-windows.md](strong-isolation-windows.md). The Entra
  identity binding, however, is a genuine OS-vendor edge a native port
  should *adopt*, not reimplement.

## Sandbox-hardening primitives, per platform (corrected 2026-06-03)

A primitives-level read of who has the stronger isolation boundary. (An
earlier informal pass understated Proxenos's Linux posture; this section
is checked against the shipped backend code.)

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

**Linux — best-in-class *default tier*, one real gap.** All three are
shared-host-kernel containers by default; the ceiling is identical
("the host kernel has no bug reachable from the allowed syscall set").
Proxenos's default tier is, if anything, ahead:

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
  via `landlock_create_ruleset` / `restrict_self`, gated by
  `KernelFeatures::landlock_v2` with graceful degradation on <5.19. Not a
  gap. Hardening opportunity: ratchet the ABI (v3 truncate, v4 net, v5
  ioctl-dev, v6 scoping) — tracked in `docs/future/0007-landlock-abi-ratchet.md`.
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
egress); the only thing both rivals can reach and Proxenos can't is a
separate-kernel micro-VM escalation tier.

## Sources

- MXC — <https://github.com/microsoft/mxc>
- OpenShell — <https://github.com/NVIDIA/OpenShell>, docs
  <https://docs.nvidia.com/openshell/home> (and `llms-full.txt`)
- Build 2026 — <https://blogs.windows.com/windowsdeveloper/2026/06/02/build-2026-furthering-windows-as-the-trusted-platform-for-development/>
- NVIDIA × Microsoft — <https://nvidianews.nvidia.com/news/nvidia-microsoft-windows-pcs-agents-rtx-spark>
- Coverage — VentureBeat (MXC launch), abhs.in (MXC technical)

## See also

- [`strong-isolation-linux-microvm.md`](strong-isolation-linux-microvm.md)
  — design sketch for the Linux micro-VM tier (the one real Linux gap).
- [`sandboxing.md`](sandboxing.md) — the shipped sandbox architecture.
- ADR [0007](../decisions/0007-sandbox-session-authority-hardening.md) —
  the no-in-sandbox-session hardening the ledger's top row refers to.
