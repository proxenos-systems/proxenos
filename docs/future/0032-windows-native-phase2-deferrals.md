# future/0032 — Windows-native Phase 2 (silos) and the named-pipe attribution build

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking; the Phase-1 HCS Linux-UVM backend is
> spike-validated (GO), graduated via ADR 0013 (Accepted, 2026-06-29), and in
> build as Phase 12. Tracks the deferred Phase-2 native-Windows spectrum
> (server silos / Hyper-V-isolated containers / Hyperlight; no-seccomp-analog →
> VM-default-sooner) and the shared-kernel-silo control channel (named-pipe
> attribution vs ALPC), plus the Windows-token/Entra identity + VBS/VSM
> trustlet upgrades. Trigger = a concrete Windows-native (non-Linux) workload.
> **Note:** **Deferred — demand-driven.** The spike (recorded 2026-06-26)
> returned GO on Phase 1, the Hyper-V Linux-UVM backend; that decision
> graduates via ADR 0013 and is *not* covered here. What this stub tracks is
> everything the spike deliberately left on the table: the Phase-2
> native-Windows isolation spectrum, the shared-kernel-silo control channel and
> its named-pipe peer-attribution build, and the two Windows-native upgrades
> (token/Entra identity, VBS/VSM credential custody). None of it blocks Phase
> 1, and none of it has a consumer yet.

## What is NOT deferred (the boundary)

Phase 1 — proxd as a native Windows service managing one Hyper-V Linux utility
VM per sandbox over an `HvSocket` (`AF_HYPERV`) control channel, booting *our*
guest — is a GO and is the AVF twin the sketch predicted. The empirical crux
held: Stage B booted a kernel we compiled from source (linux-6.6 +
`CONFIG_HYPERV_VSOCKETS=y`) under a hand-authored HCS compute-system document and
completed an `AF_VSOCK` round-trip, so the LCOW-shaped-guest risk — the sketch's
headline open question — did not materialize. The binding-swap thesis is
confirmed: the new code is the VMM binding (`proxenos-hcs`: HCS lifecycle +
`HvSocket` accept/attribution), while the control-frame protocol, the in-guest
hardening, the guest-image pipeline, and the frozen `SandboxRegistry` trait carry
over. All of that lives in ADR 0013 and the milestone scaffold; this stub starts
where Phase 1 stops.

## The Phase-2 native-Windows spectrum

Native isolation earns its keep only if Proxenos must sandbox *Windows-native*
workloads — Windows-only tooling that cannot run in a Linux guest. Today's
harnesses all have Linux builds and are fully served by Phase 1, so the trigger
is a product question, not a platform one. The spectrum from the sketch:
**server silos** (HCS, shared NT kernel) as an opt-in *light* tier;
**Hyper-V-isolated Windows containers** (separate kernel) as the **default**
tier; **Hyperlight** (partition micro-VM, no guest OS) as the function/WASM tier.
The load-bearing call is the no-seccomp consequence: Windows has no
deny-by-default syscall allow-list (`ProcessSystemCallDisablePolicy` + the
process-mitigation set is a *fixed* mitigation, not an allow-list), so the
shared-kernel silo is a weaker boundary *in kind* than a Linux container, and
Hyper-V isolation should be the default rung on Windows sooner than on Linux —
the separate-kernel boundary carrying the weight seccomp carries for us on Linux.
The in-"container" hardening stack maps the Linux primitives onto Windows analogs:
nested **job objects** for cgroups, a **restricted/lowbox token + low integrity
level** for `no_new_privs`/cap-drop, **AppContainer capability SIDs + object
ACLs** for Landlock (capability-shaped, coarser on paths), the
**process-mitigation policies** as the partial seccomp stand-in (the gap above),
and **WFP** (Windows Filtering Platform) fronting the capability-gated `CONNECT`
proxy for the nftables/egress role.

## The named-pipe peer-attribution build (silo control channel)

`HvSocket` carries the Hyper-V-isolated tier as in Phase 1. The shared-kernel
silo instead wants a per-silo **named pipe projected into the silo's virtualized
object namespace** — the analog of bind-mounting the per-sandbox UDS into a Linux
container, preserving "only *this* silo's endpoint is reachable, never a
host-wide one" (ADR 0007 D1). The spike validated only the API-*shape* intent:
`GetNamedPipeClientProcessId` (PID-based peer attribution) and
`ImpersonateNamedPipeClient` (token-based) are the correct primitives, and the
related `cfg(windows)` `Connection`/`Listener` seam (a `PeerInfo` carrying the
peer PID/`vm_id`) is the same one the Phase-1 milestone already needs for the
host named-pipe listener. The silo build itself — projecting the pipe into the
silo namespace, wiring attribution to a `SandboxId` — is deferred, and **ALPC**
remains the open alternative to a named pipe (sketch open decision 3). No trait
change is implied: as on Linux today, the frozen `attribute_connection_vsock`
returns `None` on a non-vsock transport, and the backend keeps a backend-local
attribution map.

## Deferred Windows-native upgrades

Two upgrades the sketch flags become available only in the native tier and are
deferred with it. **Identity** — the genuine Windows win: make the sandbox
principal a restricted **Windows token / logon SID**, attribute audit to it, and
optionally federate to **Entra**, using the OS token as the principal rather than
only Proxenos's session abstraction (the OS-identity edge `landscape.md` credited
to MXC). This threads into the multi-seat `Requestor` story rather than replacing
it. **Credential custody** — holding broker secrets in a **VBS/VSM (VTL1)
trustlet** (the Credential-Guard/LSAIso shape), custody behind the hypervisor and
unreachable from a compromised host kernel. This is feasibility-gated: the broker
already guarantees no raw secret in the sandbox, a trustlet only adds
host-kernel-compromise resistance (above the current threat model), and
third-party trustlets are close to a Microsoft-signed-only club.

## Home-edition constraint

The spike host (Surface Pro 9, Windows 11 Home) has the HCS service (`vmcompute`)
running — which is all Phase 1 needs, and is already exercised by WSL2 — but
**lacks the full Hyper-V role (`vmms.exe` is absent)**. Phase-2 server silos and
Hyper-V-isolated Windows containers depend on that role, so any Phase-2 work needs
a host with the full Hyper-V role enabled (Pro/Enterprise or equivalent). Phase 1
is unaffected.

## Trigger / revisit condition

Revisit when a concrete **Windows-native (non-Linux) workload** that cannot run in
the Phase-1 Linux guest appears — that is the sketch's Phase-2 trigger (open
decision 2). Then choose the rung (silo light-tier vs Hyper-V-isolated default),
build the silo control channel (named pipe vs ALPC) and the job-object /
lowbox-token / AppContainer / WFP hardening analogs, and weigh the token/Entra
identity binding and the VBS/VSM trustlet custody against their feasibility. Until
then the spectrum stays a sketch and Phase 1 carries every supported harness.

## References

- ADR 0013 — the Hyper-V Linux-UVM (HCS) backend decision; graduates this stub's
  Phase-1 boundary and resolves the LCOW-guest open question (status: **Accepted**,
  ratified 2026-06-29).
- `docs/architecture/strong-isolation-windows.md` — the pre-ADR sketch; Phase 2
  here is its decisions 2–5 (trigger, silo channel, credential custody, identity)
  and its native-tier spectrum.
- `docs/decisions/0007-sandbox-session-authority-hardening.md` — D1 (per-sandbox
  control-channel-only listener), mirrored by the per-silo named pipe.
- `docs/architecture/strong-isolation-windows-milestone-scaffold.md` — the
  production-milestone scaffold the Phase-1 build follows.
