<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Copyright 2026 Proxenos Systems PBC -->

# Environment report — HCS Linux-UVM spike (Step 0)

Recorded 2026-06-26. Read-only host probes; nothing here changed system state.
This is the host capability matrix the spike ran against, and the conclusion of
which track it makes feasible.

## Host

| Property | Value |
|---|---|
| Machine | Microsoft Surface Pro 9 |
| Arch | x86_64 (`CsSystemType: x64-based PC`) |
| OS | Windows 11 **Home**, build **26200.8737** (`WindowsEditionId: Core`) |
| User | `SAGA\Dustin` — member of `BUILTIN\Administrators`, **UAC-filtered** (default token `IsAdmin: False`, "deny only" admin SID until elevation) |
| Hypervisor | `HypervisorPresent: True` — the root hypervisor is already loaded (WSL2 + Docker Desktop drive it) |

## Virtualization stack present

| Component | State | Notes |
|---|---|---|
| HCS service (`vmcompute`) | **Running** — "Hyper-V Host Compute Service" | the exact service the spike drives |
| `computecore.dll` | present | the HCS API surface (`Hcs*`) |
| `computestorage.dll` | present | VHD/layer storage API |
| `vmwp.exe` | present | the per-VM worker process |
| `winhvr.sys` | present | hypervisor interface driver |
| `hcsdiag.exe` | present | compute-system diagnostics CLI |
| `hns` (Host Network Service) | running | — |
| **`vmms.exe`** (full Hyper-V VMMS role) | **ABSENT** | Home edition has no full Hyper-V role / Hyper-V Manager / isolated Windows containers |
| WSL2 | live — v2.6.1.0, kernel `6.6.87.2-microsoft-standard-WSL2`, distros: `Ubuntu` 24.04, `docker-desktop` | also the on-box Linux toolchain |

## Toolchain

| Tool | State |
|---|---|
| Rust | cargo/rustc **1.93.0**, host `x86_64-pc-windows-msvc`, target installed |
| MSVC | Visual Studio 2022 Community present (`vcvars64.bat` used to put `link.exe` on PATH); Windows SDK Lib present |
| WSL build env | gcc/make/ld/bc present; `flex`/`bison`/`libssl-dev`/`libelf-dev` installed during the spike (one sudo step); 12 cores; 944 GB free on `/` |
| WSL2 kernel `hv_sock` | `CONFIG_HYPERV=y`, `CONFIG_VSOCKETS=y`, **`CONFIG_HYPERV_VSOCKETS=y`** (built in — no module load needed) |

## Conclusion — which track is feasible

The Home edition's missing piece is the **full Hyper-V role** (`vmms.exe`), which
the sketch's **Phase 2** (native-Windows server silos / Hyper-V-isolated Windows
containers) would need — that tier is **not** exercisable on this host. But the
spike's **crux is Phase 1**: HCS booting a custom Linux UVM. HCS (`vmcompute`) is
present and already exercised on this Home host by WSL2 itself, so the Phase-1
"AVF twin" experiment is fully feasible here, and the spike ran it end-to-end (see
`findings-memo.md`).

The one operational constraint is **elevation**: HCS `HcsCreateComputeSystem`
requires an elevated token, so the boot ran via a UAC prompt (`Start-Process -Verb
RunAs`). The non-elevated alternative — adding the account to **Hyper-V
Administrators** (`S-1-5-32-578`) — was deliberately not used: raw-HCS custom-VM
creation typically still wants elevation, its coverage by that group on Home is
unverified, and elevation mirrors how `proxd` will actually run in production (an
elevated service / elevation-requesting app), leaving no standing privilege change.
