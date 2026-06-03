# Proposal — primitives for a Windows-native Proxenos (phased)

> **Status:** Proposal (pre-ADR sketch). **Not normative.** Seeds the
> Windows port. Windows-primitive calls flagged **⚠** are the platform
> author's to confirm/correct.
> **Date:** 2026-06-03
> **Graduates to:** an ADR + a Windows milestone, when greenlit. Post-v1.0.
> **Related:** [landscape.md](landscape.md),
> [strong-isolation-linux-microvm.md](strong-isolation-linux-microvm.md),
> [sandboxing.md](sandboxing.md), ADR
> [0007](../decisions/0007-sandbox-session-authority-hardening.md).

## Decision: reuse the Linux guest first, go native second

A Windows port forks on one question — **what is the payload?**

- **Reuse path** — run the *existing Linux guest* (musl entrypoint +
  Debian-trixie rootfs + in-guest seccomp/landlock/cgroups) inside a
  Hyper-V Linux VM, with proxd as a native Windows service.
- **Native path** — sandbox *Windows-native* workloads in Windows
  containers / Hyper-V-isolated containers, which needs a new payload and
  a new in-"container" hardening stack.

**Chosen: phase it — reuse first, native as a demand-driven follow-on.**
The reuse path is not merely cheaper; it is *more secure on the syscall
axis*, because the payload stays Linux and therefore **keeps the allow-list
seccomp profile**. The native path is the one that loses seccomp (Windows
has no equivalent — see Phase 2), so phasing also orders the security
tradeoff correctly: ship the strong-confinement path first, take on the
weaker native-syscall story only when a Windows-native payload forces it.

## Phase 1 — the Hyper-V Linux-UVM backend (the AVF twin)

proxd runs as a **native Windows service** and manages a **Hyper-V Linux
utility VM per sandbox**, booting the existing guest over an **HvSocket
(`AF_HYPERV`) control channel**. Architecturally this is the macOS AVF
backend with Hyper-V swapped in for Virtualization.framework — the two
backends are near-twins, differing mainly in the VMM binding.

### What's reused (most of it)

| Component | Reuse |
| --- | --- |
| Guest image (Debian-trixie rootfs) | same artifact; repackaged for Hyper-V boot (VHDX vs the AVF format), SHA-256-validated as ever |
| `proxenos-agent-entrypoint` (PID 1) | unchanged |
| In-guest hardening (seccomp allow-list, Landlock, cgroups) | unchanged — **this is why Phase 1 keeps seccomp** |
| Control-frame protocol (`SandboxControlFrame`, handshake, nonce) | unchanged |
| Guest `AF_VSOCK` path | carries over — Linux vsock has a Hyper-V `hv_sock` transport ⚠ (guest kernel needs `CONFIG_HYPERV`/`hv_sock`; host-side addressing is HvSocket service GUIDs, not vsock CIDs) |
| `SandboxRegistry` + `attribute_connection_vsock(cid)` | the trait method already exists (macOS-only today); Windows populates it from the per-UVM identifier |
| Credential broker, hash-chained audit, capability engine | unchanged |

### The bounded new code

1. A **Windows backend** behind `SandboxRegistry` that boots / supervises /
   stops a Hyper-V Linux UVM via **HCS (Host Compute Service)** — *chosen*.
   HCS is the managed-VM-machinery altitude (lifecycle, device + HvSocket
   plumbing handled for you), the Windows counterpart to Apple's
   Virtualization.framework; WHP sits a rung lower at the raw-hypervisor
   altitude (Hypervisor.framework's counterpart), which Proxenos deliberately
   did *not* build on for macOS. So HCS is the choice that preserves the AVF
   mirror and spares hand-writing a VMM. The HCS C API is reached over
   `unsafe` FFI in the backend/binding crate, exactly as arcbox-vz's `unsafe`
   is kept external/vendored on macOS. **One thing to validate ⚠:** that HCS
   cleanly boots an *arbitrary custom* Linux guest (our Debian image + custom
   `hv_sock` channel) rather than only its LCOW-shaped guest contract — if its
   guest assumptions add friction, WHP is the fallback.
2. An **HvSocket host listener** = the per-sandbox control-channel-only
   listener. ADR 0007's "a sandbox's only daemon byte-path is a per-sandbox
   control-channel-only listener, never a host-wide one" maps **identically**
   to a per-UVM HvSocket service ID — the macOS per-VM vsock listener with a
   different transport.
3. proxd packaged as a **Windows service** (lifecycle, state dir, startup).
4. A guest-kernel build-config delta (`hv_sock`) + a Hyper-V-bootable image
   packaging step in the base-image pipeline.

### Topology: one UVM per sandbox

Per-sandbox UVMs (not one shared UVM with multiple containers inside) keep
the 1:1 with AVF and make ADR 0007 fall out for free — one HvSocket service
per sandbox, no multiplexed in-VM control surface, no guest kernel shared
across sandboxes. A cheaper shared-UVM light tier can be revisited if
density demands; for the clean first cut, per-sandbox.

### Wire / invariant impact

Behind `SandboxRegistry`, so **no new IPC `oneof` tags** (sandbox RPCs
40–45 unchanged; the WASM reservation 46–49 untouched); control frames
reused; guest image SHA-256-validated. Vsock attribution reuses the
existing trait surface.

### Bonus

Done as per-sandbox UVMs, Windows can ship the **separate-kernel
Linux-guest tier before native-Linux Firecracker
([strong-isolation-linux-microvm.md](strong-isolation-linux-microvm.md))
lands** — Hyper-V is the hypervisor and the guest is the shared artifact.
Reuse flows both ways.

## Phase 2 — native Windows spectrum (demand-driven)

Native isolation earns its keep **only if** Proxenos must sandbox
*Windows-native* workloads — Windows-only tooling that cannot run in a Linux
guest. Today's harnesses (Claude Code, Codex, …) have Linux builds and are
fully served by Phase 1, so Phase 2's trigger is a product question, not a
platform one.

### The native tier spectrum

| Linux tier | Windows-native analog | Boundary | Role on Windows |
| --- | --- | --- | --- |
| hardened container | server silo (HCS) | shared NT kernel | opt-in *light* tier — weaker here (no seccomp analog) |
| micro-VM (Firecracker) | Hyper-V-isolated Windows container | separate kernel | **default** tier |
| WASM (deferred 4.6) | Hyperlight | partition micro-VM, no guest OS | function / WASM tier |

(Windows Sandbox is a desktop UX over the same primitives, not a
programmatic per-sandbox substrate — set aside.)

### The load-bearing call: no seccomp analog → VM-default sooner

Windows has no seccomp: the NT syscall surface is not filterable the way
seccomp-bpf filters Linux syscalls. The closest is the **process-mitigation
set** — `ProcessSystemCallDisablePolicy` (win32k lockdown),
disable-child-process, CIG/ACG — real and what browser sandboxes lean on,
but a *fixed mitigation set*, not a deny-by-default allow-list. ⚠ (How much
that set actually buys inside a silo is the author's to weigh.)

Consequence: on Linux the allow-list seccomp makes the *shared-kernel*
container a strong default. On Windows, lacking it, the process-isolated
silo is a weaker shared-kernel boundary *in kind*, so **Hyper-V isolation
should be the default rung on Windows sooner than on Linux** — the
separate-kernel boundary carries the weight seccomp carries for us on Linux.
The silo becomes the explicit "cheap, lower-assurance" opt-in, not the
default.

### The native in-"container" hardening stack (the seccomp/landlock/cgroups analogs)

| Linux primitive | Windows analog | Notes |
| --- | --- | --- |
| cgroups | **job objects** (nested) | clean |
| `no_new_privs` / cap-drop | **restricted/lowbox token + low integrity level** | clean |
| Landlock (path-MAC) | **AppContainer capability SIDs + object ACLs** | capability-shaped (closer to our model than Landlock), coarser on paths |
| seccomp (syscall allow-list) | **process-mitigation policies** (win32k lockdown, …) | **no true analog** — the gap above |
| nftables / egress proxy | **WFP (Windows Filtering Platform)** fronting the capability-gated `CONNECT` proxy | clean |

### Windows-native upgrades

- **Identity (a genuine win).** This is where Windows-native beats
  Linux/macOS. The OS-identity binding [landscape.md](landscape.md) called
  MXC's structural edge becomes available: make the sandbox principal a
  restricted **Windows token / logon SID**, attribute audit to it,
  optionally federate to **Entra**. Use the token as the principal, not just
  Proxenos's own session abstraction.
- **Credential custody.** The broker (no raw secret in the sandbox; inject
  over the control frame) ports unchanged. Tempting upgrade: hold broker
  secrets in a **VBS/VSM (VTL1) trustlet** — custody behind the hypervisor,
  unreachable from a compromised host kernel (the Credential-Guard/LSAIso
  shape). **Deferred:** the broker already gives "no raw secret in the
  sandbox," trustlet custody only adds host-kernel-compromise resistance
  (above the current threat model), and ⚠ third-party trustlets are close to
  a Microsoft-signed-only club — feasibility is the author's to judge.

### Control channel

HvSocket for the Hyper-V-isolated tier (as Phase 1). For the shared-kernel
silo, ⚠ lean is a **per-silo named pipe projected into the silo's
virtualized object namespace** — the analog of bind-mounting the per-sandbox
UDS into a Linux container, preserving "only *this* silo's endpoint is
reachable, never a host-wide one." ALPC is the alternative; author's call.

## Build native vs ride MXC

[landscape.md](landscape.md) concluded "on Windows, ride MXC." That holds
*absent* deep Windows-platform expertise. With it, the stronger play is
**native** (program HCS/Hyper-V directly; Hyperlight for the WASM tier):
MXC is essentially a thin **declarative-policy** orchestration over exactly
these primitives, so riding it re-imports the declarative seam Proxenos
deliberately rejected for the capability keystone, plus a preview
dependency. MXC as reference, not substrate. (landscape.md's bullet is
updated to point here.)

## Open decisions (for ratification)

1. **Phase-1 VMM — resolved: HCS-UVM** (the Virtualization.framework-altitude
   managed API; preserves the AVF mirror; avoids hand-writing a VMM).
   Residual: validate HCS boots our arbitrary custom Linux guest; WHP is the
   fallback if not.
2. **Phase-2 trigger:** what concrete Windows-native workload, if any,
   justifies the native spectrum?
3. **Silo control channel** (Phase 2): named pipe into the silo namespace
   vs ALPC.
4. **Credential custody** (Phase 2): plain broker vs VBS/VSM trustlet
   (feasibility-gated).
5. **Identity** (Phase 2): bind to a Windows token / Entra, or keep
   Proxenos sessions only.

## Where the author's Hyper-V expertise governs (the ⚠ list)

- `hv_sock` transport details + HvSocket GUID addressing on the host side.
- Whether HCS cleanly boots an arbitrary custom Linux guest (our Debian
  image + `hv_sock`), or whether its LCOW-shaped assumptions push us to WHP.
- How much `ProcessSystemCallDisablePolicy` + the mitigation stack actually
  buys inside a silo (calibrates the VM-default call).
- Silo↔host channel: named pipe vs ALPC.
- VBS/VSM third-party-trustlet feasibility.
