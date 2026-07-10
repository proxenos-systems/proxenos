<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Copyright 2026 Proxenos Systems PBC -->

# Findings / decision memo — HCS Linux-UVM viability (the AVF twin)

Recorded 2026-06-26 on the host in `environment-report.md`. This is the artifact
that feeds ADR-0013. It states the go/no-go on the spike's recorded evidence, the
validated mechanics, the confirmation of the binding-swap thesis, and the friction.

## Decision: **GO**

> HCS boots an **arbitrary custom Linux guest** — a kernel *and* initramfs we
> control, with `hv_sock` enabled — driven by our own hand-authored
> compute-system document, and the host round-trips a control frame to that guest
> over an HvSocket (`AF_HYPERV`) service GUID.

HCS is therefore a viable Phase-1 VMM: the Windows backend is a VMM-binding swap
behind the existing `SandboxRegistry`, the structural mirror of the macOS AVF
backend, with HvSocket replacing vsock. The LCOW-shaped-guest risk — the headline
⚠ in `strong-isolation-windows.md` — **did not materialize.**

## Evidence (recorded; raw JSON in `stageA-result.json` / `stageB-result.json`)

Two staged boots, separating "HCS-boot mechanics" from "HCS boots an *arbitrary*
kernel":

| | Stage A | Stage B (the crux) |
|---|---|---|
| Kernel | WSL2 Microsoft kernel (`...\WSL\tools\kernel`, 6.6.87) | **kernel we compiled** — `linux-6.6` defconfig + `hv_sock` + 8250, `bzImage` sha256 `45a099d6a79f36049e1b6040fff67ef10cf64bd69b1bea726684526c2d1d449f` |
| Initramfs | our single-file initramfs (`/init` = static AF_VSOCK echo) | same |
| Schema | our hand-authored HCS doc (not WSL's, not hcsshim's LCOW) | same |
| `HcsCreateComputeSystem` | `0x00000000` (S_OK) | `0x00000000` |
| `HcsStartComputeSystem` | `0x00000000` → `boot_ok` | `0x00000000` → `boot_ok` |
| HvSocket connect | connected (attempt 2; attempt 1 = WSA 10060 while booting) | connected (attempt 2) |
| Round-trip | `received: "ECHO:PROXENOS-HCS-SPIKE-PING\n"` ✓ | `received: "ECHO:PROXENOS-HCS-SPIKE-PING\n"` ✓ |
| Verdict | GO | GO |

Stage A proved the schema + HvSocket addressing with a known-good kernel; Stage B
swapped in a kernel we built from source and reproduced the full result — the
arbitrariness proof. A successful `"ECHO:…PING"` requires the guest to have booted,
run our `/init`, bound `AF_VSOCK`, *received* our ping, and echoed it — i.e.
end-to-end boot + userspace + bidirectional transport.

## Validated mechanics (the concrete contract for the milestone)

**HCS compute-system document — SchemaVersion 2.1, direct kernel boot:**
```
VirtualMachine.Chipset.LinuxKernelDirect = { KernelFilePath, InitRdPath, KernelCmdLine }
VirtualMachine.ComputeTopology.Memory = { SizeInMB, AllowOvercommit }
VirtualMachine.ComputeTopology.Processor = { Count }
VirtualMachine.Devices.HvSocket.HvSocketConfig.ServiceTable["<vsock-GUID>"] =
    { AllowWildcardBinds, BindSecurityDescriptor, ConnectSecurityDescriptor }
VirtualMachine.Devices.ComPorts["0"] = { NamedPipe }   // serial console (see limitation)
```
No rootfs disk is needed for a control-only guest: a single-file initramfs whose
`/init` is the agent is sufficient (HCS loads `InitRdPath` into guest memory; the
kernel uses it as initramfs; gzip cpio accepted).

**HvSocket addressing (the headline ⚠ — resolved):**
- Host side: `socket(AF_HYPERV=34, SOCK_STREAM, HV_PROTOCOL_RAW=1)`, then connect
  with `SOCKADDR_HV { Family, Reserved, VmId: GUID, ServiceId: GUID }`.
- **`VmId` = the compute-system GUID we passed as the `id` to
  `HcsCreateComputeSystem`** (empirically confirmed — using the system id GUID as
  the HvSocket VmId connected). This is the Windows analogue of the macOS vsock
  CID for `attribute_connection_vsock`.
- **`ServiceId` = the Hyper-V VSOCK template GUID** = `<port>-facb-11e6-bd58-64006a7986d3`
  (`Data1` = the vsock port). Port 52000 → `0000cb20-facb-11e6-bd58-64006a7986d3`.
- Guest side: ordinary Linux `AF_VSOCK` bind to `VMADDR_CID_ANY:<port>`; the
  `hv_sock` transport bridges it to the host service GUID. **No nonce handshake on
  the wire is required by the transport** — the guest asserts no identity on it;
  the host attributes by `(VmId, ServiceId)`, exactly as the macOS per-VM vsock
  listener attributes by CID (mirrors the invariants' data-plane-port discipline).

  > **[Annotation — superseded by the ADR.]** This over-generalized: the *addressing*
  > finding stands, but the macOS **control** channel uses CID **plus** a
  > `SandboxControlHello` nonce — only the egress/inference data-plane ports are
  > nonce-free. Per owner decision, the control-channel nonce is **retained** on
  > Windows; see the graduation ADR's Consequences. (Recorded text left intact.)

**Guest-kernel config delta (reproducible set, vs the WSL2 reference):**
`CONFIG_HYPERV=y`, `CONFIG_HYPERVISOR_GUEST=y`, `CONFIG_PARAVIRT=y`,
`CONFIG_VSOCKETS=y`, **`CONFIG_HYPERV_VSOCKETS=y`** (the `hv_sock` transport —
distinct from the macOS/Linux guests' `CONFIG_VIRTIO_VSOCKETS`), plus
`CONFIG_SERIAL_8250(_CONSOLE)=y` for COM0, `CONFIG_BLK_DEV_INITRD` + `CONFIG_RD_GZIP`,
`CONFIG_DEVTMPFS(_MOUNT)`. The WSL2 kernel already ships `CONFIG_HYPERV_VSOCKETS=y`,
which is why Stage A needed no custom kernel.

**Host-side operational requirements (for the milestone, and for `proxd`):**
- Elevation: `HcsCreateComputeSystem` requires an elevated token (ran via UAC).
- File ACLs: the per-VM worker virtual account (`NT VIRTUAL MACHINE\Virtual
  Machines`, `S-1-5-83-0`) needs read+execute on the kernel + initrd, and the path
  must be traversable by it (we staged under `C:\Users\Public\…` and `icacls`-granted
  `S-1-5-83-0:(RX)`).

## Binding-swap thesis — confirmed

The spike confirms the sketch's central bet, now against real HCS behaviour rather
than assumption: the new code for a Windows backend is the VMM binding (HCS
lifecycle + HvSocket accept/attribution); the control-frame protocol, in-guest
hardening, guest-image pipeline, and the frozen `SandboxRegistry` carry over. The
Rust harness (`harness/src/main.rs`) is a working prototype of the eventual
`proxenos-hcs` binding crate (all `unsafe` HCS/WinSock FFI confined there, via
`windows-sys`).

One refinement to the thesis: the trait's `attribute_connection_vsock(cid: u32)`
**cannot carry a 128-bit VM GUID**. The Windows backend keeps a backend-local
`GUID → SandboxId` attribution map and the trait's vsock method returns `None` on
Windows (as it already does on Linux) — **no trait change**, the frozen surface
holds.

## Friction / limitations (characterized, not blocking)

1. **Serial console capture was empty.** The COM0 named-pipe reader produced no
   bytes on either stage (Stage A: the WSL2 kernel lacks the 8250 driver; Stage B:
   the custom kernel *has* 8250 + null-DACL pipe, yet still no capture — likely a
   pipe connect-ordering/permission nuance with `vmwp.exe`). The vsock round-trip
   is the boot proof, so this stayed a nice-to-have; the milestone harness should
   nail console capture for diagnosability.
2. **`proxenos-ipc` is `#[cfg(unix)]`-only.** `backend/control_channel.rs` routes
   frames transport-agnostically, but over `proxenos_ipc::Connection`, which does
   not compile on Windows. The "transport-agnostic control channel" is real at the
   frame layer but requires a `cfg(windows)` `Connection`/`Listener` seam
   (named pipe host listener + `from_owned_hvsocket` + a `PeerInfo.vm_id`) before
   the handshake ports — a designed milestone seam, not a today-compile.
3. **Home edition** has no full Hyper-V role (`vmms.exe`), so Phase-2 native-Windows
   silos are not exercisable here; the Phase-1 HCS-UVM path is unaffected.

## Stop-and-ask items for owner ratification (drafts produced, nothing decided)

- ADR-0013 status (drafted; owner accepts).
- The HvSocket **service-GUID allocation scheme** (vsock-template for v1; whether to
  mirror the macOS 52000/52001/52002 split as separate per-UVM service GUIDs for
  control/egress/inference data-planes — a normative wire-shaped choice).
- The control-frame-over-HvSocket contract (mirror the macOS handshake; no new tags).
- Adding **`proxenos-hcs`** as a 4th allowed-`unsafe` crate (an invariants/README
  amendment).
- The production milestone's phase number (not assigned by the spike).

## Fallback assessment

Not needed — the primary track succeeded. QEMU+WHPX remains the named fallback if a
future host/edition rejects custom-guest HCS; it was not built (the crux passed).
Raw WHP / OpenVMM remain recorded research escalations only.
