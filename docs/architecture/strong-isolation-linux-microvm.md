# Proposal — a separate-kernel isolation tier for Linux (micro-VM)

> **Status:** Proposal (pre-ADR sketch). **Not normative — superseded by
> [ADR 0023](../decisions/0023-linux-microvm-firecracker-backend.md)
> (Proposed 2026-07-16; ratifies Accepted at byzantion/8.0).** The
> production phase is **byzantion/phase-8** (PRD:
> `docs/prds/byzantion/phase-8-firecracker-microvm.md`). This sketch is
> retained as the seed; ADR 0023 + the phase-8 PRD are authoritative.
> **Date:** 2026-06-03
> **Graduated to:** ADR 0023 + the byzantion/phase-8 milestone track. (The
> original "Graduates to: ADR 0008" line predated 0008's assignment to
> rootless-by-default.)
> **Spike outcome (2026-07-16):** **GO on all five gating arms**
> ([`0023-evidence/`](../decisions/0023-evidence/), Odin, fully
> unprivileged): 0.68 s boot-to-init on a from-source virtio-delta kernel +
> RO ext4 rootdisk; the guest-dialed CID2:52000 control-frame echo over the
> hybrid-vsock UDS mux; `EROFS` on the rootdisk; the VMM-orphan-survival /
> scoped-kill pair. The five "Open decisions" below are resolved: (1) VMM =
> Firecracker (ADR 0023 D1; gVisor recorded as `future/0050`); (2) tier
> selection = capability-scoped (ADR 0023 D4 + PRD ledger 1); (3)
> default-vs-opt-in = the seeded harness recipes request the VM tier, no
> global default flip (PRD ledger 12); (4) target release = byzantion/phase-8
> (`0.20.0`); (5) guest-kernel ownership = in-repo pinned build, the
> `future/0007` config carrier (PRD ledger 6).
> **Related:** [landscape.md](landscape.md) (the gap this closes),
> [sandboxing.md](sandboxing.md), ADR
> [0007](../decisions/0007-sandbox-session-authority-hardening.md),
> [Amendment 06](amendments/06-platform-with-sandboxed-harnesses.md),
> [`docs/future/0007-landlock-abi-ratchet.md`](../future/0007-landlock-abi-ratchet.md).

## Motivation

[landscape.md](landscape.md) concludes that on Linux, Proxenos owns the
strongest *default-tier* hardening (allow-list seccomp + Landlock +
cgroups + user namespaces + a capability-gated egress proxy), but is
**container-only** — there is no separate-kernel tier. Both comparable
systems (MXC's micro-VM/Hyperlight, OpenShell's MicroVM backend) can dial
up to a KVM micro-VM for high-risk workloads. That micro-VM is the Linux
mirror of what Apple Virtualization Framework already gives us on macOS:
it removes the host kernel from the guest's reachable attack surface,
which a shared-kernel container — however well hardened — cannot.

This proposal sketches the cheapest correct way to add that tier.

## Reuse thesis: three of the four hard parts already exist

A Linux micro-VM tier is closer to an **assembly job than a from-scratch
build**, because the AVF (macOS) and native-Linux backends already supply
most of what it needs:

1. **Control plane — reuse verbatim.** The per-sandbox
   control-channel-only listener, the `SandboxControlHello` + nonce
   handshake, and `LiveControlChannel` are backend-agnostic
   (`backend/control_channel.rs`, `supervisor.rs`) and **already run over
   vsock** for AVF (`backend/native_macos_vm.rs::accept_control_handshake`,
   CID attribution via `Attribution::lookup_vsock`). Firecracker exposes a
   vsock device; the entire control half drops in unchanged.
   `SandboxRegistry::attribute_connection_vsock(cid)` is already on the
   trait (Linux returns `None` today) — it simply starts returning a
   sandbox on Linux.
2. **Guest image — reuse the pipeline.** The SHA-256-validated guest-image
   build (`base_image.rs`, `macos_guest_image.rs`; Debian-trixie base) is
   the model. A micro-VM needs a minimal rootfs (reuses the pipeline) plus
   a micro-VM-tuned **guest kernel** (the one genuinely new artifact),
   pinned by digest and validated at unpack — the same discipline as the
   macOS guest image (invariant: "embedded guest image is SHA-256-validated
   at unpack").
3. **In-guest hardening — reuse verbatim, as defense-in-depth.** The
   seccomp allow-list (`backend/seccomp.rs`), Landlock
   (`backend/landlock.rs`), cgroups, and `proxenos-agent-entrypoint` all
   run *inside* the guest exactly as they do in the container today. A
   micro-VM is **VM boundary + the existing in-guest MAC stack**, not a
   replacement for it.

**The one new part: the VMM lifecycle** — boot a guest (kernel + rootfs),
supervise it, stop it, and wire its vsock to the existing control channel.

## VMM options

| Option | Boundary | Integration cost | In-tree `unsafe`? | Notes |
| --- | --- | --- | --- | --- |
| **A. Firecracker (external process)** | separate kernel (KVM) | medium | **none** | Minimal device model, fast boot, vsock built in, controlled over a Unix API socket. **Recommended.** |
| B. Cloud Hypervisor (external process) | separate kernel (KVM) | medium | none | Richer device model, heavier; same process-orchestration shape as A. |
| C. gVisor / `runsc` | user-space kernel (not separate) | **low** | none | OCI-compatible runtime — swap youki→runsc for the strong tier. Shrinks (does not remove) host-kernel surface. Go dependency + syscall-compat caveats. A *middle* tier, not true parity. |
| D. In-tree `rust-vmm` VMM | separate kernel (KVM) | high | **yes** | Reinvents Firecracker and forces `unsafe` into a new crate, against the unsafe-only-in-three-crates rule. **Rejected.** |

**Recommendation: A (Firecracker), as an external process.** It is the
true mirror of AVF (separate kernel), and running it as a process — not a
linked library — keeps all VMM `unsafe` *external*, exactly as the macOS
backend keeps arcbox-vz's `unsafe` external/vendored. Keep **C (gVisor)**
documented as a lighter optional middle tier if a full micro-VM proves
operationally too heavy for some deployments.

## Composition & tier selection

The tier stays **behind `SandboxRegistry`**, so the wire surface does not
move: **no new IPC `oneof` tags** (sandbox RPCs 40–45 unchanged; the WASM
reservation at 46–49 untouched), and it **reuses `SandboxControlFrame`
tags 1–7** (no new frame needed initially; 8–11 stay reserved for the
Phase 5 syscall dispatcher).

What *is* new is a **within-Linux choice**: hardened container (default,
fast) vs micro-VM (escalation, strong). How a caller selects it is the
key design decision:

- **Option 1 — a `SandboxSpec` field / new `SandboxKindRequest` variant**
  (e.g. `NativeMicroVm`). Simple, explicit, but selection is then just a
  request parameter.
- **Option 2 (recommended) — capability-scoped tier.** The
  `SandboxLifecycle` capability carries an *allowed isolation tier*
  constraint, attenuable like every other capability bound. *Who may
  request a micro-VM* becomes a property of the capability lattice, not
  flat policy. This makes the isolation spectrum the thing MXC sells —
  but tied to the keystone (Principle 16), which is a differentiator, not
  a copy. The hardened container stays the default; the micro-VM is an
  attenuable escalation.

### Both tiers stay — the in-guest hardening is additive

The micro-VM does **not** replace the container tier; it is added beside
it, and the existing hardening carries over in two senses:

- **Vertically (inside the micro-VM).** seccomp, Landlock, cgroups, and
  the entrypoint run *inside* the guest exactly as they do in the
  container today — the VM wraps that stack in a separate kernel rather
  than substituting for it. A hypervisor escape then lands in a
  seccomp-allow-list + Landlock-confined + cgroup-bounded process, not a
  root shell. This is already how the macOS AVF backend runs (the same
  in-guest stack inside the hypervisor guest), and it matches the breed
  (Kata, Firecracker's jailer harden the VMM *and* the guest).
- **Horizontally (as a rung).** The container stays a first-class tier,
  not legacy debt — it is not made redundant by the micro-VM:
  1. **KVM availability.** A micro-VM needs `/dev/kvm`; that is absent on
     many CI runners, nested-container deployments, and locked-down hosts
     (cf. [`docs/future/0005-rootless-linux-cgroups.md`](../future/0005-rootless-linux-cgroups.md)).
     There the hardened container is the only tier that runs — retiring it
     is a hard portability regression.
  2. **Proportionality.** The container is milliseconds-to-start and cheap
     on memory; the micro-VM carries a second kernel + guest RAM. Forcing
     a VM on every sandbox is the macOS VM-tax — which Linux can avoid
     precisely because it has the cheaper rung.

The "a weaker tier is a footgun" concern is handled by **capability-scoped
selection** (Option 2), not by removing the rung: a workload that must be
VM-isolated carries a capability whose floor is the micro-VM, so
under-isolation is prevented by the keystone while the cheap rung stays
available to workloads whose capability permits it. Collapsing to
micro-VM-only would only suit a deployment that is exclusively KVM-capable,
treats every workload as maximally hostile, and is indifferent to density —
which is not Proxenos's target.

Two mechanisms *shift role* (rather than transfer identically) inside the
micro-VM; the eventual ADR should note them:

- The host-UID user-namespace mapping ("root inside, daemon-UID outside")
  protected the *host* kernel's UID space; under a hypervisor the host is
  already separated, so it becomes in-guest hygiene.
- OOM detection gains an outer bound: the cgroup `memory.events` read is
  joined by a VMM-enforced memory ceiling (as on AVF), so
  `TerminationReason` must also classify VM-level OOM.

## Why not a symmetric micro-VM ↔ container split on macOS?

A natural question once Linux has two tiers: should macOS gain a
lightweight container beneath AVF, mirroring Linux's container + micro-VM?
**No** — the platforms are not mirror images, because the OS primitives are
not.

- **macOS has no native container primitive** — no namespaces, cgroups,
  seccomp, or Landlock — and the payload is a *Linux* workload (the musl
  entrypoint + Debian-trixie guest). A Linux process cannot run on the XNU
  kernel, so the only way to run it at all is inside a Linux VM. On macOS
  the VM is therefore the *floor*, not the ceiling; there is no room
  beneath it, because the Linux-process-sharing-the-host-kernel a container
  would isolate cannot exist on a Mac.
- **AVF is already the micro-VM's twin.** Both are `[seccomp + Landlock +
  cgroups]` inside a separate-kernel guest, and the *same* entrypoint and
  in-guest hardening run inside both. So adding the Linux micro-VM does not
  *create* an asymmetry to balance — it *removes* one, bringing Linux up to
  macOS's existing separate-kernel model.
- **A "macOS container" would be strictly worse.** It could only be
  (a) a Seatbelt sandbox confining a *macOS-native* process under the
  shared XNU kernel — a different payload, a different hardening stack
  (SBPL), a parallel product surface, for a weaker boundary on a deprecated
  API; or (b) a VM-less Linux-syscall-emulation layer on XNU, which macOS
  does not have and which would be weaker than the VM anyway. Even Apple's
  own `container` tool runs each container in its own VM.

The real motivation behind the question — the macOS VM *tax* (every sandbox
pays full-VM cost) — is addressed by making AVF *lighter* (micro-VM-tuned
guest kernel, minimal rootfs, fast boot, VM pooling / pre-warm /
snapshot-restore), not by adding a tier; that guest-tuning work is largely
shared with the Linux micro-VM guest.

The tier model stays coherent without a macOS container if selection is
expressed as a **minimum isolation strength** ("cheapest tier meeting the
floor"): each platform maps a request to its best available primitive.
Linux has two rungs; macOS has one (AVF satisfies any request, since
VM ≥ container). If a future use case wants to sandbox *macOS-native*
workloads (a Darwin binary, not a Linux harness), Seatbelt earns its place
then — a different feature, not the counterpart to the Linux micro-VM.

## Invariant & dependency impact (for the eventual ADR)

- **Wire:** no new `oneof` tags; reuse control frames 1–7 and vsock
  attribution. Append-only discipline intact.
- **Guest kernel:** new artifact, pinned by digest, SHA-256-validated at
  unpack (same rule as the macOS guest image); built via the existing
  base-image pipeline where possible.
- **New dependency:** the Firecracker binary + a guest kernel build. A
  security review, like the `libcontainer`/`arcbox-vz` pins — flagged
  before adding, per the dependency rule.
- **In-guest stack:** seccomp/landlock/cgroups/entrypoint reused
  unchanged; the micro-VM is additive isolation.

## Near-term Landlock hardening (the smaller, independent half)

Landlock is **already integrated** (ABI V2, `backend/landlock.rs`). The
only improvement is to **ratchet the ABI** best-effort (v3 truncate, v4
TCP-network, v5 ioctl-dev, v6 scoping) so newer kernels auto-gain those
controls with graceful degradation preserved. This is small, independent,
and shippable without any of the micro-VM work — tracked in
[`docs/future/0007-landlock-abi-ratchet.md`](../future/0007-landlock-abi-ratchet.md).

## Sequencing

- **Do not interleave with in-flight phase-4 work** (4.9 create→exec→
  destroy demo, 4.10 phase close). The micro-VM tier is post-phase-4.
- It must **preserve the network model** finalized by the v1.0 egress /
  inference phases (6–7): the micro-VM's vsock egress has to carry the
  same capability-gated `CONNECT` / inference-proxy semantics the
  container tier does. So this lands **after** those phases define that
  model, not before.
- The **Landlock ABI ratchet** (future/0007) is independent and can land
  near-term, ideally bundled with the next guest-image/kernel bump.

## Open decisions (for ratification)

1. **VMM:** Firecracker (parity, recommended) vs gVisor middle tier vs
   both (micro-VM as the strong tier, gVisor as a lighter option).
2. **Tier selection:** capability-scoped (recommended) vs spec-field.
3. **Default vs opt-in:** is the micro-VM ever the *default* for a risk
   class, or always an explicit escalation?
4. **Target release:** a v1.x hardening milestone vs v2.
5. **Guest-kernel ownership:** who builds/maintains/pins the micro-VM
   guest kernel, and how it rides the base-image reproducibility story.
