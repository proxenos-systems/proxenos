# PRD — Phase 12: the native-Windows sandbox backend (HCS Linux-UVM, the AVF twin)

> **Status:** Draft, ready for the executor to turn into a step plan. This is a
> fresh-context PRD: it is self-contained, so an agent on a new branch needs only
> this, the docs it points to, and the tree.
> **Read first (and verify against the tree — don't trust this PRD's summaries):**
> ADR `docs/decisions/0013-windows-native-hcs-uvm-backend.md` (the backend
> decision — currently **`Proposed`**; M0 ratifies it; **locate it by title, the
> numbering shifted in a recent merge**), the milestone scaffold
> `docs/architecture/strong-isolation-windows-milestone-scaffold.md` (the bounded
> new-code enumeration this PRD plans around), the sketch
> `docs/architecture/strong-isolation-windows.md`, `docs/architecture/invariants.md`
> (the normative record — protect it), ADR `0007` (the per-sandbox
> control-channel-only listener + nonce the Windows channel mirrors), ADR `0003`
> (inference backend selection), and `tools/fleet/README.md` (the Mjolnir/win-pwsh
> remote-Windows mechanism the test loop runs on).
> **Spike basis:** a recorded spike (`docs/decisions/0013-evidence/`) proved
> **GO** — HCS `SchemaVersion 2.1 LinuxKernelDirect` boots an arbitrary custom
> Linux guest and round-trips a frame over an HvSocket service GUID, on a real
> Windows host (Home edition, even). The backend is therefore a VMM-binding swap
> behind the frozen `SandboxRegistry`, not a research bet.
> **Model/effort:** Opus 4.8, xhigh. The core is de-risked; the residual unknowns
> are the production guest-image build, the helper/service model, and the
> fleet-driven Windows test loop. Serialize the trunk and the one-way doors
> (M12.1, and the service-GUID/service-model decisions); parallelize leaves
> (guest image, doctor, store stubs) at 2–4 sessions. Genuine unknown-unknowns
> escalate via stop-and-ask, not a model bump.
> **Version:** phase 12, milestones rev `0.12.x`, closing per the established
> scheme (confirm the exact bumps against `CLAUDE.md`). Lands on a
> `windows-native` branch; **does not merge to main until the flagship (M12.6) is
> recorded.**

## Phase summary

Bring up a first-class **native-Windows** sandbox tier: `proxd` as a native
Windows service drives **one Hyper-V Linux micro-VM per sandbox** via the Host
Compute Service (HCS), reusing the existing Debian-trixie guest and its in-guest
seccomp/Landlock/cgroups unchanged, behind the existing `SandboxRegistry` trait —
the structural twin of the macOS AVF backend. The brokered flagship (Claude Code
in an HCS UVM → daemon → a local backend → `route.decided` with sandbox
attribution) runs on the Windows fleet box (Mjolnir), recorded. Local-inference
backends on Windows (**LM Studio**, then **Lemonade**) are the phase's later
milestone; the flagship reaches green on the **existing** LM Studio adapter, so it
does not block on the Lemonade work.

This is additive and branch-isolated. **Native HCS is the Windows sandbox tier
from the start — there is no WSL2 path.** The daemon drives Hyper-V Linux UVMs
directly, mirroring the macOS AVF backend.

## Goals

1. `proxd` runs as a native `x86_64-pc-windows-msvc` Windows service and creates,
   attributes, signals, and destroys per-sandbox HCS Linux UVMs through the frozen
   `SandboxRegistry` surface, byte-for-byte equivalent in behavior to the macOS
   AVF backend (same control-frame protocol, same lifecycle semantics).
2. A recorded **brokered flagship on Mjolnir**: Claude Code in an HCS UVM, brokered
   through the daemon to a local LM Studio backend, emitting `route.decided` with
   the sandbox attribution asserted — the phase-9/10 acceptance discipline, run on
   real Windows + Hyper-V via `tools/fleet/win-pwsh`.
3. Least-privilege service model: a **narrow privileged helper** does only HCS
   VM-lifecycle; the **main daemon runs per-user** with user-scoped DPAPI
   credential custody. The whole daemon does **not** run as SYSTEM.
4. Graceful capability gating: `proxenos-doctor` detects HCS/virtualization
   availability and degrades cleanly where the tier can't run — gating on
   capability, **not** Windows edition.
5. Local-inference backends on Windows (LM Studio validated; **Lemonade**
   integrated) as a later, separable milestone.

## Non-goals

- The Phase-2 native-Windows spectrum (server silos, Hyper-V-isolated *Windows*
  containers, job objects, AppContainer/lowbox, the process-mitigation set, WFP).
  Deferred and demand-driven (`docs/future/` deferral stub); today's harnesses are
  fully served by the HCS-UVM tier.
- The **Tauri Windows app** (WebView2 + a Windows service-lifecycle UI +
  Authenticode/EV signing + MSIX/WiX packaging). A separate sibling milestone; this
  PRD is the daemon backend. (CLI-driven Windows works at the end of this phase;
  the GUI app is its own effort.)
- Mesh / TPM / Windows Hello / VBS node-trust.

## Background

**What the spike settled (and what it didn't).** The recorded spike booted a
kernel compiled from source (sha256 recorded) under an HCS compute-system document
we authored — not WSL's, not hcsshim's LCOW — and round-tripped a control frame
over an HvSocket service GUID, attribution by the hypervisor-stamped `VmId`. The
LCOW-shaped-guest risk did not materialize. It also showed HCS `LinuxKernelDirect`
works on Windows **Home** (`vmcompute` is present and already drives WSL2); only
the Phase-2 silo tier needs the full Hyper-V role — which **widens the addressable
SKU**. What the spike did *not* establish is left to this phase: the production
guest image (it used an echo-initramfs), the service/helper model, serial-console
capture (came back empty — non-blocking, the round-trip is the boot proof, but to
fix early for diagnosability), and the IPC seam.

**What carries over for free (verify in the tree, then exploit).** `SandboxRegistry`
(frozen since 4.1, `crates/proxenos-sandbox/src/registry.rs`) exposes `create()`,
`attribute_connection(pid)` (the Linux `SO_PEERCRED` path), and
`attribute_connection_vsock(cid)` (the macOS path). `backend/control_channel.rs` is
transport-agnostic. `backend/native_macos_vm.rs` is the twin to mirror in shape: a
concrete struct, `cfg(target_os="macos")`-gated, the VMM behind a vendored
external-`unsafe` binding crate; its `accept_control_handshake` verifies the guest
CID **and** bytewise-compares the per-sandbox `SandboxControlHello` **nonce** (the
ADR-0007 hardening) — that nonce **carries over to Windows unchanged**. The
half-staged Windows seams already exist: `proxenos-store` has `#[cfg(windows)]`
`unimplemented!()` stubs (lockfile, `%LOCALAPPDATA%`), `proxenos-identity` models
the SID, `SandboxKind` is `#[non_exhaustive]`.

**The fleet test mechanism.** `tools/fleet/win-pwsh` drives Mjolnir (the Strix Halo
Windows box; native-Windows Claude Code + Windows-Proxenos / Lemonade dev host)
over SSH, base64(UTF-16LE)→`powershell -EncodedCommand`, passing the remote exit
code through. It is the Windows analog of `remote-gate` (which runs the Linux gate
on Bazzite): the HCS/HvSocket tests and the brokered flagship **must** run on a
real Windows + Hyper-V host — they cfg-out and false-pass elsewhere, the exact
lesson `remote-gate` exists for.

**The backend reality.** `proxenos-backends` already ships an `lmstudio.rs` adapter
(phase 9) and the `openai_compatible.rs` workhorse; there is **no `lemonade.rs`**.
Per ADR 0003, all local backends speak OpenAI-compatible HTTP, are **external
dependencies** the user starts (not managed services), and Lemonade is "a thin
wrapper around the OpenAI-compatible-adapter pattern." So LM Studio on Windows
works with the **existing** adapter (loopback OpenAI-compatible HTTP — the daemon
just probes it), and Lemonade is net-new adapter work. Lemonade-on-Linux is
currently **paused pending an upstream Lemonade PR**; Windows support is better, so
Windows may unblock first, but the integration coordinates with that upstream fix.

## Architecture

Behind `SandboxRegistry`, `NativeWindowsVmBackend` (`cfg(target_os="windows")`)
mirrors `NativeMacOsVmBackend`: per-sandbox HCS UVM lifecycle, a per-UVM HvSocket
control channel, the unchanged `SandboxControlHello` nonce handshake. The HCS C-API
`unsafe` FFI is confined to a new `proxenos-hcs` binding crate (via `windows-sys`
`Win32::System::HostComputeSystem`), kept external exactly as the macOS VMM FFI is
vendored — `proxenos-hcs` becomes the **4th** allowed-`unsafe` crate (M0).
Attribution: the backend keeps a backend-local `Guid → SandboxId` map (the 128-bit
`VmId` doesn't fit the `u32` CID slot) and returns `None` from the trait's vsock
method — **no trait change**. Egress containment is structural as on macOS (the
guest's only path out is the per-UVM HvSocket to the broker), so **no WFP driver**
in this phase.

**Service model (resolved).** A narrow **privileged helper** performs only HCS
VM-lifecycle (create/start/stop UVMs), scoped to the **least privilege HCS-create
actually requires** — validate whether a **Hyper-V Administrators (`S-1-5-32-578`)**
service account suffices vs full `LocalSystem` (the spike used UAC elevation;
empirical, confirm in M12.5). The **main daemon runs per-user** (user / per-user
service), holding **user-scoped DPAPI / Credential-Manager** credentials and
per-user mesh identity. The whole daemon does **not** run as SYSTEM: DPAPI is
user-scoped, so SYSTEM custody forces a regression (machine-scope secrets or
impersonation), and running the broker's large, partly network-facing surface as
the OS's most-privileged account inverts the capability-least-authority model. The
**helper↔daemon IPC reuses the named-pipe + attribution machinery** built for the
sandbox control channel (it is a new trust boundary — the helper acts only on
VM-lifecycle requests from the authenticated per-user broker).

**Control/data-plane addressing (decided, one item to confirm).** The control
channel uses the validated VSOCK-template service GUID, hypervisor-stamped `VmId`
attribution, nonce retained. For the egress/inference data-planes, the default is
to **mirror the macOS `52000`/`52001`/`52002` split** (separate per-UVM service
GUIDs per plane); this is wire-shaped, so **confirm it before the data-plane ports
are built** and don't foreclose revisiting. The HvSocket service security
descriptors must be **scoped** (`LocalSystem` + the per-VM worker virtual account
`S-1-5-83-0` + the proxd service account) — **not** the spike harness's
`D:P(A;;FA;;;WD)` (World); the retained nonce is the defense-in-depth behind it,
not a substitute.

## Implementation plan (milestones — the executor refines each into a step plan)

**M0 — Ratify + amend (gate; trunk).** Record the owner's ratification of ADR 0013
(`Proposed` → `Accepted`, dated, `Ratified-by: Dustin Douglas`) on the basis of the
recorded spike. Add `proxenos-hcs` as the 4th allowed-`unsafe` crate
(`invariants.md` + README). Write the resolved service model and the service-GUID
default into the scaffold. **Correct the WSL2-as-Windows-path framing in the
*current* design docs** — the sketch (`strong-isolation-windows.md`), this
scaffold, and any code comment that calls WSL2 the v1 Windows path (e.g. in
`proxenos-ipc`) — so they read: native HCS is the Windows sandbox tier, no WSL2
path. **Leave the history and completed-foundation docs as historical records**
(`docs/history/founding-readme.md`, `docs/foundation/phase-4-sandboxing-substrate.md`):
they record the stance at the time and are superseded by ADR 0013 + this PRD, not
rewritten. Branch `windows-native` off main. (Documentation + branch only; no
backend code.)

**M12.1 — `cfg(windows)` IPC seam (trunk; gates compilation; first).**
`proxenos-ipc` is `cfg(unix)`-only, so `control_channel.rs` (built on
`proxenos_ipc::Connection`) does not compile on Windows. Build the `cfg(windows)`
`Connection`/`Listener`: a named-pipe host listener with peer attribution via
`GetNamedPipeClientProcessId` / `ImpersonateNamedPipeClient`, a `from_owned_hvsocket`
constructor, and a `PeerInfo.vm_id` field. Until this lands, nothing downstream
compiles or runs on Windows.

**M12.2 — `proxenos-hcs` binding crate.** HCS lifecycle + the HvSocket
accept/attribution path; the spike harness is the working prototype. Confine all
`unsafe` HCS/WinSock FFI here. **Scope the service security descriptors** off the
spike's World setting (per Architecture). Async-operation handling
(`HcsCreateOperation`/`HcsWaitForOperationResult`) and the connect-retry loop port
from the harness.

**M12.3 — `NativeWindowsVmBackend`.** Behind the frozen `SandboxRegistry`, mirroring
`native_macos_vm.rs`: per-UVM lifecycle, the control handshake with the
**`SandboxControlHello` nonce unchanged**, the backend-local `Guid → SandboxId`
map, `None` from the trait vsock method, an additive `SandboxKind::NativeWindowsVm`
variant.

**M12.4 — `windows_guest_image` (parallel leaf).** From the spike's echo-initramfs
to the **real Debian-trixie guest** that runs Claude Code: build the production
Windows guest kernel with `hv_sock` built in
(`CONFIG_HYPERV`/`CONFIG_VSOCK`/`CONFIG_HYPERV_VSOCKETS`), produce a **VHDX**, and a
hash-validated unpack pipeline — the macOS/Linux image-pipeline twin. Worktree
mount into the guest via virtiofs/Plan-9 over HvSocket (no Linux bind-mount).

> **As-built (M12.4 closed 2026-06-29):** the live `create -> exec -> destroy` is
> **recorded on Mjolnir** — a real HCS UVM: the entrypoint's new `hvsock` transport
> branch, the Debian-trixie initramfs, the `SandboxControlHello` nonce handshake
> over a real HvSocket, two execs round-tripped, destroy ×2 (1.73s; commit
> `bd0892e`). Reconciling this paragraph's plan with the as-implemented M12.3
> backend (the scaffold §4 / ADR 0013 §3 model wins): the M12.4 guest is a **kernel
> + single-file initramfs, not a VHDX** — the control-only guest needs no rootfs
> disk; the **fat Claude-Code/Node flagship guest (M12.6) grows this same disk-less
> initramfs** (Node 24 + Bun on the gzip-cpio HCS loads into guest memory), NOT a
> VHDX — the flagship forces a *fat guest*, not a VHDX specifically (ADR 0013 §3
> already describes growing the disk-less contract), and an initramfs is a writable
> tmpfs root, so the recipe's harness writes need no separate writable mount. A
> **VHDX rootdisk + host-visible workspace shares** are the additive
> production-hardening follow-up (`docs/future/0037`; trigger: production fleet
> density / a read-only-root posture requirement). The **kernel is reused from the host's WSL2
> install** (hv_sock built-in, smoke-proven); a self-contained pinned kernel is a
> follow-up. The `windows_guest_image.rs` **embed module + build.rs wiring are
> M12.5**; M12.4 stages the artifact on the host + env-points the live test (SHA
> baseline in `docs/build/base-image.md`). Worktree mount-into-guest
> (virtiofs/Plan-9) is **not** wired — M12.4's guest declares no Bind mounts. Two
> empirical findings the spike didn't cover: (1) the initramfs-only `rdinit=` boot
> has no pre-mount stage, so the `/sbin/proxenos-init` trampoline mounts
> `/proc`+`/dev`+`/sys` itself (the AVF trampoline relies on the Debian-initramfs
> pivot); (2) `create()` must bind the HvSocket **after** `ComputeSystem::create`
> (the bind addresses the `VmId`, which must exist — binding earlier fails
> `WSAEADDRNOTAVAIL`/10049) — fixed to `create -> bind -> start`. The scoped-SDDL
> bind principal is now parameterized (`control_service_principals`, default
> `[SY, S-1-5-83-0]`; the elevated-admin live test adds `BA`); M12.5 finalizes it to
> a dedicated service account. Detail: commits `cc7a566`/`bd0892e`.

**M12.5 — Helper, service, store stubs, doctor (parallel leaves).** The privileged
VM-lifecycle **helper** (least-privilege; resolve Hyper-V-Administrators vs SYSTEM
empirically) + the **helper↔daemon named-pipe IPC**; the proxd **Windows service**
(SCM integration; the per-user daemon shape; single-instance lock); the
`proxenos-store` `cfg(windows)` stubs (`LockFileEx`, `%LOCALAPPDATA%`); the
`proxenos-doctor` **capability probe** — gate the tier on `vmcompute`/HCS presence +
firmware virtualization, **not** Windows edition.

> **As-built (M12.5a closed 2026-06-29):** M12.5 split into **M12.5a** (the
> functional-completeness half — registry/daemon wiring + the embedded guest + the
> data-planes) and **M12.5b** (the privilege/service model). **M12.5a is now closed
> with the recorded daemon-mediated proof.** The Windows backend is a real,
> daemon-driven tier: a real elevated `proxd` composes `NativeWindowsVmBackend`
> behind the frozen `SandboxRegistry` (slices A–C, commits `1c4cdc7`/`d62240f`/
> `9b03eb8`), unpacks the **embedded** guest image at startup (`windows_guest_image.rs`
> + the `build.rs` `PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE` hatch; archive
> `167c4387…`, the **control-only** kernel+initramfs — the fat guest is M12.6), and
> the per-UVM **egress(52001) + inference(52002) HvSocket data-planes** are live.
> **Proven on Mjolnir** (slice D, the recorded proof):
> `windows_daemon_e2e::windows_daemon_create_exec_destroy_with_dataplanes` — proxd
> over `\\.\pipe\proxenos` drives a daemon-mediated `create → exec → destroy` of a
> `DnsAllowList`+`InferenceSocket` UVM, then the two narrow data-plane self-tests
> (added to `proxenos-agent-entrypoint`): `--egress-selftest` `CONNECT`s a
> non-allowed host → the daemon proxy answers `403` and records
> `network.connection_denied` (asserted), `--inference-selftest` `GET /v1/models` →
> `200`. The in-process `SandboxRegistryImpl` round-trip
> (`native_windows_vm::vm_registry_create_exec_destroy_round_trip`) is the
> documented fallback rung (the `Kernel` exposes no public in-process sandbox entry
> point — its only drive surface is the dispatch loop over a `Connection` — so the
> registry trait is the deepest no-socket rung; the full Kernel dispatch path is
> proven by the daemon e2e). The `proxenos-test-client` Windows pipe path (slice C)
> is live-proven by a `cap list` round-trip over the pipe; the CLI cannot chain a
> multi-step sandbox lifecycle because each invocation opens a fresh session and the
> owner's `sandbox_lifecycle` cap is session-bound (a pre-existing cross-platform CLI
> trait, not a Windows gap) — so the daemon-mediated lifecycle proof rides the
> single-session Rust e2e test. **Honest descope:** the **store
> `default_state_dir`** (`%LOCALAPPDATA%`) landed; the **brokered `claude -p`
> flagship** stays **M12.6** (it needs the fat Node guest). **Deferred to M12.5b**
> (out of 5a per the owner decision): the SCM service, the narrow privileged helper +
> helper IPC, single-instance lock, `config.toml`, the `proxenos-doctor` probe, the
> finalized SDDL service principal (5a runs proxd as an elevated admin —
> `PROXENOS_WINDOWS_ALLOW_ADMIN_BIND=1` adds Builtin Admins to bind the scoped
> listeners), and the HCS `SystemExited` supervisor arm (the supervisor stays
> wall-clock-only). No new IPC tags; audit kinds stay 43; no proto/migration; no
> version bump (`0.11.0`). Detail: commit `69405a9`.

> **As-built (M12.5b closed 2026-06-30) — the production privilege/service model.**
> proxd no longer runs as an elevated admin doing HCS: a **dedicated narrow
> `proxenos-hcs-helper` binary** owns the full HCS lifecycle bracket per UVM (it
> holds the `Arc<ComputeSystem>` handle — process-bound, last-handle-close
> terminates the UVM — and exposes only `CreateUvm`/`StartUvm`/`ShutdownUvm`), and
> the **per-user daemon** (NOT SYSTEM, NOT elevated) mints the `vm_id`, builds the
> compute-system document, delegates those three calls to the helper, and **binds
> the HvSocket data-planes itself**. Slices:
> - **A** (`7bb3878`) — the front-loaded empirical gate (E1): a throwaway spike on
>   Mjolnir proved HvSocket bind is gated by the per-service **SDDL principal, not
>   process elevation** (an elevated admin is DENIED when its SID is absent; the
>   user SID grants it). `docs/decisions/0013-evidence/m12.5b-e1-spike.md`.
> - **B** (`d09a339`) — the `proxenos-hcs-helper` crate (server/client/sddl + the
>   helper protocol `proxenos.hcs_helper.v1`, a **separate prost family** over a raw
>   `Connection` — NO new `ClientFrame`/`ServerFrame` `oneof` tag) + the scoped
>   named-pipe ACL in `proxenos-ipc` (`bind_pipe_scoped`, the project's first
>   named-pipe trust boundary; CONNECT scoped to the daemon SID +
>   `GetNamedPipeClientProcessId` attribution; the helper acts only on VM-lifecycle).
> - **C** (`0596c67`) — `NativeWindowsVmBackend`/supervisor delegate the four
>   `ComputeSystem` call sites to `HelperClient`; `ActiveUvm` drops the handle.
>   `control_service_principals` is finalized: the backend appends the daemon's OWN
>   user SID (`proxenos_hcs::current_user_sid()`) to the per-service bind SDDL,
>   covering elevated AND per-user (the E1 finding), **retiring the
>   `PROXENOS_WINDOWS_ALLOW_ADMIN_BIND`/`BA` seam**; shipped principals stay scoped
>   to `[SY, S-1-5-83-0]` + the daemon SID, never World.
> - **D** (`03092aa`) — the helper's SCM `ServiceMain` (via the `windows-service`
>   crate, which encapsulates the SCM `unsafe` — NO 5th allowed-`unsafe` crate) +
>   `install-service`/`uninstall-service` (default account **LocalSystem**,
>   `--account`-overridable) + the per-user-daemon **logon scheduled task**
>   (`schtasks`, the LaunchAgent/systemd-user analog).
> - **E** (`894af86`) — `proxenos-doctor virtualization`: gates the tier on
>   `vmcompute`/HCS-component presence + firmware virtualization, **capability not
>   edition**; no `unsafe` (shells `sc query`/`whoami`/`systeminfo`).
> - **F** (`97623b6`) — the daemon e2e re-proven under the split.
>
> **Recorded on Mjolnir (Windows 11 build 26200):** the daemon e2e
> (`windows_daemon_create_exec_destroy_with_dataplanes`) PASSES under the split —
> proxd delegates to a separate helper process (`client_pid` = proxd), create →
> handshake → egress self-test 403 + `network.connection_denied` → inference
> self-test 200 → destroy via the helper; the helper installs + runs as a
> **LocalSystem** SCM service and drives create→start→shutdown (so **LocalSystem
> suffices for `HcsCreateComputeSystem`** — the E3 floor; the Hyper-V-Administrators
> narrowing is a future `--account` refinement); the in-process registry test
> passes under the split; `proxenos-doctor virtualization` reports OK on the
> capable host. **Corrections to the 5a deferred list:** the single-instance lock
> (`StateLock` share-mode, M12.3), `config.toml` precedence (phase-8 `config.rs`),
> and `default_state_dir` already existed cross-platform — 5b verified them.
> **Named deferred follow-up (honest-descope):** user-scoped **DPAPI custody**
> (`keyring` `windows-native`) — the credential half of the per-user thesis — is
> NOT in 5b; the Windows daemon stays on `PROXENOS_SKIP_BACKEND_DOCTOR` until it
> lands (a hard gate for the production posture, recorded in
> `docs/future/0036-windows-dpapi-credential-custody.md`). The phase-close
> `invariants.md` / `CLAUDE.md` windows section lands at **M12.6** (the merge gate).
> No new IPC tags; audit kinds stay 43; no proto/migration; no version bump
> (`0.11.0`).

**M12.6 — Recorded brokered flagship on Mjolnir (phase acceptance).** Claude Code in
an HCS UVM → daemon → **LM Studio backend (existing adapter; run LM Studio on
Mjolnir)** → `route.decided` with the sandbox attribution asserted, recorded with a
transcript, orchestrated via `tools/fleet/win-pwsh`. Front-load **nailing serial-
console capture** (the spike's loose end). This reaches green without any new
backend code.

**M12.7 — Backends on Windows (the later backend milestone).**
(a) **Lemonade**: a Lemonade flavor of the OpenAI-compatible adapter
(discovery/health/pool-descriptor); consume Lemonade's **OpenAI endpoint** (not its
Anthropic endpoint) to preserve `reasoning_content` → `thinking` mapping for the
Claude-Code path; KV-cache slot reuse across agentic turns is load-bearing; gate
features on a backend-version probe (ADR 0003). **Coordinate with the pending
upstream Lemonade PR** that paused the Linux integration — Windows may unblock
first. (ADR 0003 anticipated Lemonade as a thin OpenAI-compatible wrapper at v1.1;
this advances it for the Windows story — record the sequencing.)
(b) **LM Studio**: validate/harden the existing adapter on Windows (largely free —
the flagship already exercises it).

## Normative invariants (what reviewers must protect)

- **No new IPC `oneof body` tags.** Sandbox-management RPCs stay 40–45; **46–49
  RESERVED**; **tag 50 permanently reserved** for the sandbox control handshake. New
  operations extend control frames, never add a port or a tag in a reserved range.
- **Audit kinds stay 43.** The 9 `sandbox.*` and 7 `backend.*`/`pool.*` kinds and
  their reason strings are append-only; this phase adds none.
- **`SandboxControlFrame.body` oneof tags append-only** (1–7 used, 8–11 reserved);
  the control protocol and its **nonce handshake** are unchanged.
- **`SandboxRegistry` is frozen** — Windows attribution uses the existing vsock
  surface + a backend-local map; no trait change. `SandboxKind` grows additively.
- **External `unsafe` FFI stays vendored** in `proxenos-hcs` (the macOS-VMM
  pattern); `proxenos-hcs` is the only new allowed-`unsafe` crate, recorded in
  `invariants.md`.
- **Every canonical change is additive and `cfg(target_os="windows")`-gated.** No
  change to the daemon's cross-platform behavior, routing, endpoint, credential
  broker, or audit surfaces beyond the additive Windows backend.
- **The retained nonce and the scoped (non-World) service security descriptors are
  requirements, not options.**

## Testing strategy

The Windows substrate tests run on **Mjolnir** via `tools/fleet/win-pwsh`, the
analog of `remote-gate` on Bazzite — because the HCS create/boot/HvSocket tests and
the flagship cfg-out and false-pass on any non-Windows host. Mark the
HCS-VM-backend suite **opt-in and serialized**, mirroring the macOS AVF suite
(which was just made opt-in + locally enforced) and the existing
`serial-sandboxes` nextest group. Build is `cargo build --target
x86_64-pc-windows-msvc` on Mjolnir (driven via `win-pwsh`, or run natively on
Mjolnir's Claude Code host); prefer the `win-pwsh --git` reproducible mode (push
the branch to the box) for clean-tree runs. Cross-platform unit tests (the IPC
seam's pure logic, the binding crate's mappers) run in the normal gate. The
flagship (M12.6) is the integration acceptance and must be a **recorded run** —
host description, commands, transcript, the `route.decided` with attribution — not
authored-and-gated-but-unrun.

## Acceptance criteria

1. `cargo build --target x86_64-pc-windows-msvc` is green on Mjolnir, and the
   workspace still builds/gates on macOS and Linux (the `cfg`-gating holds).
2. `NativeWindowsVmBackend` passes the opt-in HCS-VM suite on Mjolnir: create →
   attribute (hypervisor-stamped `VmId` → `SandboxId`) → control handshake with the
   nonce verified → signal → destroy, behaviorally equivalent to the macOS suite.
3. The HvSocket service security descriptors are scoped (not World); the retained
   `SandboxControlHello` nonce is exercised and rejects a mismatch.
4. `proxenos-doctor` correctly reports the tier available/unavailable across a
   capable host and a virtualization-disabled host, gating on capability not edition.
5. **The recorded brokered flagship on Mjolnir** (M12.6) — Claude Code in an HCS UVM
   through the daemon to LM Studio, `route.decided` with sandbox attribution,
   transcript captured.
6. The service model is as resolved: helper does only VM-lifecycle at the confirmed
   least privilege; the daemon runs per-user with DPAPI custody; no whole-daemon-SYSTEM.
7. Invariants intact (audit kinds 43; no new/reserved IPC tags; frozen trait;
   `proxenos-hcs` the sole new allowed-`unsafe`); ADR 0013 `Accepted`.
8. (M12.7, separable) Lemonade reachable on Windows via its OpenAI endpoint with
   `reasoning_content` → `thinking` mapping, coordinated with the upstream PR; LM
   Studio validated on Windows.

## Risks and open questions

- **Production guest-kernel completeness** — the minimal set beyond
  `CONFIG_HYPERV_VSOCKETS` to boot a real Debian-trixie guest under HCS and reach
  the host; the WSL2 kernel config is the reference, not a guarantee. (M12.4)
- **Helper privilege floor** — whether Hyper-V Administrators suffices for
  HCS-create or full SYSTEM is required; resolve empirically, default to the
  narrowest that works. (M12.5)
- **Serial-console capture** — empty in the spike despite an 8250-capable kernel;
  nail it early for diagnosability. (M12.6)
- **Lemonade upstream dependency** — the pending PR that paused the Linux
  integration; Windows may unblock first, but M12.7(a) coordinates with it.
- **Data-plane service-GUID allocation** — the one wire-shaped item to confirm
  before M12.4/M12.5 build the data-plane ports (mirror-macOS is the default).

## What this phase does NOT cover

The Phase-2 native-Windows spectrum (silos, Hyper-V-isolated Windows containers,
WFP, job objects, AppContainer, the mitigation set); the Tauri Windows app and its
signing/packaging (a separate sibling milestone); mesh/TPM/Hello/VBS; any
committed wire/audit/credential/routing/endpoint change. The phase ends at
a recorded native-Windows brokered flagship with LM Studio, plus the Lemonade
backend integrated as its later milestone.
