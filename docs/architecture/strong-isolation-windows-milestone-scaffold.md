# Windows-native sandbox — milestone scaffold plan

> **Status:** Design artifact. **Feeds [ADR 0013](../decisions/0013-windows-native-hcs-uvm-backend.md)
> (Accepted, ratified 2026-06-29)** — the ADR graduates decision 1 of the sketch
> and resolves its ⚠ warnings. The production milestone is **Phase 12** (PRD:
> `docs/prds/v1.0/phase-12-windows-native-sandbox-prd.md`); the PRD is the
> authoritative plan and this scaffold is its bounded new-code enumeration. This
> file *designs* the new code Phase 12 needs and bounds it against the real macOS
> twin and the existing seams. Several items flagged here for owner ratification
> are now **resolved** (recorded inline below): ADR 0013 is Accepted; the phase
> number is **12**; `proxenos-hcs` is recorded as the 4th allowed-`unsafe` crate
> (M0); the **service model** is per-user daemon + narrow privileged helper (§5);
> and the **service-GUID default** mirrors the macOS split (confirm-before-build).
> **Date:** 2026-06-26
> **Grounded in:** the HCS-UVM spike (GO on both stages, 2026-06-26 — the
> arbitrary-custom-Linux-guest crux did not materialize; harness + recorded
> evidence in the separate scratch repo `hcs-uvm-spike`:
> `findings-memo.md`, `environment-report.md`, `stageA/B-result.json`).
> **Related:** the sketch
> [`strong-isolation-windows.md`](strong-isolation-windows.md) (Proposal), ADR
> [`0007`](../decisions/0007-sandbox-session-authority-hardening.md) (D1
> per-sandbox control-channel-only listener; D2 unbounded `CapabilityIssue` —
> both mirrored on Windows), and the Phase-2 deferrals
> [`docs/future/0032-windows-native-phase2-deferrals.md`](../future/0032-windows-native-phase2-deferrals.md).

## The binding-swap thesis (confirmed)

The spike confirmed against real HCS behaviour what the sketch asserted: a
Windows backend is **the VMM binding and nothing else**. The control-frame
protocol (`SandboxControlFrame`, the `SandboxControlHello` nonce handshake), the
in-guest hardening (`proxenos-agent-entrypoint` as PID 1, the seccomp
allow-list, Landlock, cgroups), the guest-image pipeline, and the **frozen**
[`SandboxRegistry`](../../crates/proxenos-sandbox/src/registry.rs) trait all
carry over unchanged. The new code is an HCS lifecycle binding plus an HvSocket
accept/attribution path — the structural twin of the macOS AVF backend
(`NativeMacOsVmBackend` over the vendored `arcbox-vz`).

The validated mechanics: an HCS compute-system document at `SchemaVersion`
2.1 boots a custom Linux guest by direct kernel load —
`VirtualMachine.Chipset.LinuxKernelDirect{KernelFilePath, InitRdPath,
KernelCmdLine}`, `VirtualMachine.ComputeTopology.Memory{SizeInMB,
AllowOvercommit}` + `Processor{Count}`,
`VirtualMachine.Devices.HvSocket.HvSocketConfig.ServiceTable["<service-GUID>"]`,
`VirtualMachine.Devices.ComPorts["0"]{NamedPipe}` — and a single-file gzip-cpio
initramfs whose `/init` is the agent is sufficient for a control-only guest (no
rootfs disk needed; HCS loads `InitRdPath` into guest memory). HvSocket
addressing is the headline ⚠ resolved: host side is
`socket(AF_HYPERV=34, SOCK_STREAM, HV_PROTOCOL_RAW=1)` bound to a
`SOCKADDR_HV{Family, Reserved, VmId:GUID, ServiceId:GUID}`, where **`VmId` is the
compute-system GUID** we pass to `HcsCreateComputeSystem` (empirically confirmed)
and `ServiceId` is the Hyper-V VSOCK template `"<port>-facb-11e6-bd58-64006a7986d3"`
(`Data1 = port`; port 52000 ⇒ `0000cb20-facb-11e6-bd58-64006a7986d3`); guest side
is an ordinary Linux `AF_VSOCK` bind to `VMADDR_CID_ANY:<port>`, bridged by the
`hv_sock` transport. The HvSocket transport requires no nonce for *delivery* — it routes by
`(VmId, ServiceId)`, and the hypervisor stamps the unforgeable source `VmId` —
but the control *protocol* keeps the `SandboxControlHello` nonce handshake
unchanged (ADR-0007 D1; as stated above, it carries over).
Attribute-purely-by-listener applies to the egress/inference data-plane ports
(the macOS `52001`/`52002` analogue), not the control channel.

The one refinement to the thesis the spike forced: the frozen trait method
`attribute_connection_vsock(cid: u32)` **cannot carry a 128-bit VM GUID**. The
Windows backend therefore keeps a **backend-local `Guid → SandboxId`
attribution map** and the trait's vsock method returns `None` on Windows — just
as it already does on Linux (only the macOS AVF path ever populates it). **No
trait change**; the frozen surface holds.

---

## 1 — `NativeWindowsVmBackend` skeleton — the AVF/Linux backend twin

**File:** `crates/proxenos-sandbox/src/backend/native_windows_vm.rs`
(cfg `target_os = "windows"`), declared in
[`backend/mod.rs`](../../crates/proxenos-sandbox/src/backend/mod.rs) beside the
existing `#[cfg(target_os = "macos")] pub mod native_macos_vm;` /
`#[cfg(target_os = "linux")] pub mod native_linux;` lines. This is the **lone
`[SPIKE]` unit**: the struct, fields, `new()`, and the `NativeSandboxBackend`
marker's `name()` land as cfg-gated inert code; every operation body is `todo!()`;
it is **not** referenced from `registry_impl.rs` or the daemon, so it is
structurally inert.

The struct mirrors `NativeMacOsVmBackend` field-for-field, swapping the
vsock-CID identity for HvSocket GUID identity and adding the backend-local
attribution map the refinement above requires:

```rust
pub struct NativeWindowsVmBackend {
    state_dir: PathBuf,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,      // shared map; vsock side stays empty on Windows
    broker: Arc<dyn Broker>,
    guest_kernel: PathBuf,              // ${state_dir}/windows-guest/bzImage
    guest_initrd: PathBuf,             // ${state_dir}/windows-guest/initrd.img
    egress: Option<Arc<EgressProxy>>,
    inference: Option<Arc<dyn InferenceConnectionSink>>,
    active_vms: Arc<RwLock<HashMap<SandboxId, ActiveUvm>>>,
    /// Backend-local GUID→SandboxId map. The 128-bit compute-system GUID the
    /// HvSocket peer presents cannot ride the frozen `attribute_connection_vsock`
    /// (`u32`); this is its replacement. Populated in `create()`, consulted in
    /// `accept_control_handshake`, cleared in `destroy()`.
    vm_attribution: Arc<RwLock<HashMap<Guid, SandboxId>>>,
    pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    pending_credentials: Arc<RwLock<HashMap<SandboxId, PendingCredentials>>>,
    live_control_channels: Arc<RwLock<HashMap<SandboxId, LiveControlChannel>>>,
    next_exec_id: Arc<AtomicI64>,
}
```

`ActiveUvm` mirrors `native_macos_vm::ActiveVm` (the `arcbox_vz::VirtualMachine`
handle becomes a `proxenos_hcs::ComputeSystem` handle; the per-VM
`VZVirtioSocketListener` accept-loop join handles become per-service HvSocket
accept-loop handles). The data-plane ports become per-UVM HvSocket **service
GUIDs** derived from the vsock-template scheme: `CONTROL_SERVICE` (port 52000),
`EGRESS_SERVICE` (52001), `INFERENCE_SERVICE` (52002). The ratified **default**
is to mirror the macOS 52000/52001/52002 split as three separate per-UVM service
GUIDs; it remains a **confirm-before-build** item (the one wire-shaped door left
open at M0) — the control GUID is settled and used from M12.1/M12.3, but the
egress/inference GUIDs are confirmed before M12.4/M12.5 build those data-planes.

The method signatures are **byte-for-byte the twin's** so the registry swap in
§3/`registry_impl.rs` is mechanical:

```rust
impl NativeWindowsVmBackend {
    pub fn new(deps: NativeWindowsVmBackendDeps) -> Self { /* real */ }

    pub async fn create(self: &Arc<Self>, pass: CapabilityCheckPass, spec: SandboxSpec,
        owner: UserId, owning_task: Option<TaskId>, by_session: SessionId,
        network_policy_cap: Option<CapabilityId>) -> Result<Sandbox, SandboxError> { todo!() }
    pub async fn exec_in(&self, pass: CapabilityCheckPass, sandbox_id: SandboxId,
        command: ExecCommand) -> Result<ExecutionReport, SandboxError> { todo!() }
    pub async fn attach_in(&self, pass: CapabilityCheckPass, sandbox_id: SandboxId,
        command: AttachCommand) -> Result<AttachSession, SandboxError> { todo!() }
    pub async fn signal(&self, pass: CapabilityCheckPass, sandbox_id: SandboxId,
        signal: Signal) -> Result<(), SandboxError> { todo!() }
    pub async fn destroy(&self, pass: CapabilityCheckPass, sandbox_id: SandboxId,
        reason: String) -> Result<(), SandboxError> { todo!() }
    pub async fn reconcile_at_startup(&self) -> Result<ReconcileReport, SandboxError> { todo!() }
}

impl super::NativeSandboxBackend for NativeWindowsVmBackend {
    fn name(&self) -> &'static str { "native_windows_vm" }   // the new backend_kind discriminant
}
```

`reconcile_at_startup` is identical in shape to the AVF twin's: HCS compute
systems do not survive daemon-process exit, so any `terminated_at IS NULL` row
with `kind = 'native_windows_vm'` at boot is an orphan, marked `Orphaned` with
the existing append-only `"daemon_restart"` reason — no new reason string.

> **Errata (repo-correctness hardening, R15).** The premise in that paragraph
> has been FALSE since M12.5b: the daemon no longer holds the `ComputeSystem`
> handle — the AutoStart LocalSystem `proxenos-hcs-helper` service does, across
> connections, with no daemon-disconnect hook and no heartbeat. A UVM therefore
> survives a proxd restart. As built, reconcile asks the helper to shut every
> surviving UVM down FIRST and only then runs the shared orphan body; a
> shutdown pass that keeps failing leaves the rows active and starts the daemon
> degraded rather than writing `Orphaned` about a possibly-live UVM. The
> normative text is `architecture/invariants.md` §"Windows reconcile".

**Honest compile boundary.** The fully-designed skeleton above references
`LiveControlChannel` and (in its eventual `accept_control_handshake`) a
`proxenos_ipc::Connection`, both of which are unix-only today (friction 2). The
genuinely-inert-today `[SPIKE]` subset is therefore the struct, its non-channel
fields, `new()`, and `name()` with `todo!()` lifecycle signatures that name only
cross-platform types; the `live_control_channels` field, the
`SandboxSupervisor::accept_control_handshake` impl, and the per-service
accept-loops are added **once the §3 IPC seam compiles on Windows** (they are
post-ADR). The skeleton is shaped now so that addition is a fill-in, not a
redesign.

---

## 2 — `proxenos-hcs` — the VMM binding crate (all `unsafe` confined here)

**Crate:** `crates/proxenos-hcs/` (cfg `target_os = "windows"`; the arcbox-vz
analog — the binding the §1 backend wraps, exactly as `NativeMacOsVmBackend`
wraps `arcbox-vz`). It is the **only** place HCS / WinSock FFI lives, over the
`windows-sys` crate's `Win32::System::HostComputeSystem` surface plus the
`Win32::Networking::WinSock` AF_HYPERV path. The spike's Rust harness is a
working prototype of this crate.

It wraps exactly five HCS entry points plus the HvSocket accept path, presenting
a safe Rust surface to §1:

```rust
// Lifecycle (HCS) — each call is unsafe FFI internally, safe at the boundary:
//   HcsCreateOperation / HcsCreateComputeSystem / HcsStartComputeSystem /
//   HcsShutDownComputeSystem / HcsCloseComputeSystem
pub struct ComputeSystem { /* opaque HCS_SYSTEM + operation handles */ }
impl ComputeSystem {
    /// `id` becomes the HvSocket `VmId` (empirically confirmed). `document` is the
    /// SchemaVersion-2.1 JSON (LinuxKernelDirect + ComputeTopology + HvSocketConfig
    /// ServiceTable + ComPorts).
    pub fn create(id: Guid, document: &str) -> Result<Self, HcsError>;
    pub fn start(&self) -> Result<(), HcsError>;
    pub fn shutdown(&self) -> Result<(), HcsError>;
    pub fn close(self);
}

// HvSocket host accept — socket(AF_HYPERV=34, SOCK_STREAM, HV_PROTOCOL_RAW=1)
// bound to SOCKADDR_HV{ VmId, ServiceId }.
pub struct HvSocketListener { /* owned SOCKET */ }
impl HvSocketListener {
    pub fn bind(vm_id: Guid, service_id: Guid) -> Result<Self, HcsError>;
    pub async fn accept(&self) -> Result<OwnedHvSocket, HcsError>;  // yields the owned SOCKET handle
}
```

A small typed builder produces the compute-system document so the field names
above cannot drift; `ServiceId` is computed from the port via the VSOCK template
helper (`service_guid_for_port(52000) == 0000cb20-facb-11e6-bd58-64006a7986d3`).
The same builder scopes each service GUID's
`BindSecurityDescriptor`/`ConnectSecurityDescriptor` to `LocalSystem` + the
per-VM worker virtual account (`S-1-5-83-0`) + the proxd service account —
**not** the spike harness's `D:P(A;;FA;;;WD)` (World) — the socket-side
complement of the kernel/initrd file-ACL discipline and the access-control half
of ADR-0007 D1 (see the bounded scaffold list).

**Allowed-`unsafe` amendment (RECORDED at M0):** `proxenos-hcs` is the **fourth
`unsafe`-allowed crate** alongside `proxenos-ipc`, `proxenos-sandbox`, and
`proxenos-agent-entrypoint`. The amendment is recorded in `invariants.md`
("Build, image & versioning"), `README.md` ("Building from source"), and the
`CLAUDE.md` "Code conventions" checklist (all four-crate as of Phase 12 M0). Each
block carries a `// SAFETY:` comment, matching the existing rule. (Unlike arcbox-vz,
`proxenos-hcs` is first-party, so there is no `[patch.crates-io]`/`third_party/`
vendoring; `windows-sys` is the only new dependency and is itself
unsafe-but-reviewed FFI bindings.)

---

## 3 — `proxenos-ipc` cfg(windows) seam — `Connection`/`Listener` on Windows

**File(s):** [`crates/proxenos-ipc/src/lib.rs`](../../crates/proxenos-ipc/src/lib.rs)
and new per-target internals. Today the crate gates `connection`, `listener`,
`peer`, and `vsock` behind `#[cfg(unix)]`, so
[`backend/control_channel.rs`](../../crates/proxenos-sandbox/src/backend/control_channel.rs)
— transport-agnostic at the frame-routing layer but built on
`proxenos_ipc::Connection` — **does not compile on Windows** (friction 2). The
handshake cannot port until this seam exists; it is the prerequisite that
unblocks §1's channel members.

The seam flips the module gates from `#[cfg(unix)]` to unconditional, with
per-target internals — the pattern `peer.rs` already uses for its
`cfg(target_os = ...)` `read_peer_info` split. Three concrete additions:

1. **A named-pipe host `Listener`** — the Windows analog of the UDS
   `Listener::bind` / `accept` (`listener.rs`). The control-plane app and CLI
   clients reach the daemon over a named pipe instead of a UDS; peer attribution
   uses `GetNamedPipeClientProcessId` where Unix uses `SO_PEERCRED`, feeding the
   same `PeerInfo.pid`. (UID verification has no NT analog; the named pipe's ACL
   is the access boundary — a design note for the seam, not decided here.)
2. **`Connection::from_owned_hvsocket(handle, vm_id)`** — the Windows analog of
   the existing
   `unsafe fn from_owned_vsock_fd(fd: RawFd, peer_cid: u32) -> Result<Self, IpcError>`
   (`connection.rs`). It adopts the owned `SOCKET` an `HvSocketListener::accept`
   yields and records the peer in `PeerInfo`. `Connection` is already
   transport-agnostic (`Box<dyn AsyncReadWriteUnpin>` since 4.5b), so only the
   constructor and the inner stream type are new.
3. **A `PeerInfo.vm_id: Option<Guid>` field** — appended to the existing
   `PeerInfo { uid, pid: Option<i32>, cid: Option<u32> }`. `Some` for an
   HvSocket peer; `None` on Unix. This is what the §1 backend's
   `accept_control_handshake` consults against its backend-local
   `vm_attribution` map — the GUID counterpart of the macOS CID check
   `conn.peer().cid` → `Attribution::lookup_vsock`.

The **frozen-trait wrinkle** lands here in effect, not in the trait:
`accept_control_handshake` on Windows matches `conn.peer().vm_id` against
`vm_attribution` (backend-local), while `SandboxRegistry::attribute_connection_vsock(cid: u32)`
stays exactly as written and returns `None` on Windows — no signature touched.

---

## 4 — `windows_guest_image.rs` — embedded guest, hash-validated unpack

**File:** `crates/proxenos-sandbox/src/windows_guest_image.rs`
(cfg `target_os = "windows"`), mirroring
[`macos_guest_image.rs`](../../crates/proxenos-sandbox/src/macos_guest_image.rs)
exactly: an embedded `.tar.zst` (`WINDOWS_GUEST_IMAGE_TARBALL`, empty placeholder
off-target), `embedded_hash()`, `unpack_if_needed(state_dir)` with the
**identical SHA-256 `.hash`-sentinel wipe-and-recreate discipline**, and
`guest_image_paths(state_dir) -> WindowsGuestPaths`. For the spike-validated
**control-only** guest the triple collapses to a pair —
`WindowsGuestPaths { kernel, initrd }` under `${state_dir}/windows-guest/`
(`bzImage` + `initrd.img`), no `rootdisk` member, because HCS loads the
single-file initramfs whose `/init` is the agent into guest memory with no rootfs
disk. (A VHDX rootdisk is the additive path if a richer guest is later needed —
the same `LinuxKernelDirect` document gains a storage device; out of scope for
the first cut.)

The guest **kernel-config delta** is owned by the guest build pipeline
(`assets/windows-guest/`), not this module, but the module's hash discipline
pins the result. The delta versus the macOS/Linux guests is the `hv_sock`
transport family: `CONFIG_HYPERV=y`, `HYPERVISOR_GUEST=y`, `PARAVIRT=y`,
`VSOCKETS=y`, **`HYPERV_VSOCKETS=y`** (distinct from the AVF/Linux guests'
`CONFIG_VIRTIO_VSOCKETS`), plus `SERIAL_8250(_CONSOLE)=y` for COM0,
`BLK_DEV_INITRD` + `RD_GZIP`, and `DEVTMPFS(_MOUNT)`. Stage B proved an
agent-controlled kernel built from source boots clean
(`bzImage sha256 45a099d6a79f36049e1b6040fff67ef10cf64bd69b1bea726684526c2d1d449f`);
the WSL2 Microsoft kernel already ships `CONFIG_HYPERV_VSOCKETS=y`, which is why
Stage A needed no custom kernel.

---

## 5 — proxd Windows service, store stubs, doctor probe

**proxd as a Windows service.** The macOS launchd login-item / Linux systemd
user-service lifecycle gains a Windows SCM service (`ServiceMain` + the SCM
control-handler), reading launch config from `<state_dir>/config.toml` under the
existing sanctioned precedence (flag ▸ env ▸ file ▸ default — the v1.0/phase-8
decision-6 addition; no new authority). **Resolved service model (PRD):** the
**main daemon runs per-user** (a per-user service / user session) with
user-scoped DPAPI / Credential-Manager custody — the **whole daemon does NOT run
as SYSTEM**; a **narrow privileged helper** performs only HCS VM-lifecycle
(create/start/stop UVMs), since `HcsCreateComputeSystem` requires an elevated
token (UAC during the spike). The helper↔daemon IPC reuses the named-pipe +
attribution machinery (a new trust boundary; the helper acts only on
VM-lifecycle requests from the authenticated per-user broker). The **helper's
privilege floor — Hyper-V Administrators (`S-1-5-32-578`) vs full SYSTEM — is
resolved empirically in M12.5**, defaulting to the narrowest that works.
The per-UVM worker virtual account (**`NT VIRTUAL MACHINE\Virtual Machines`,
`S-1-5-83-0`**) needs read+execute on the kernel + initrd and a traversable path
— a packaging/ACL requirement, recorded here for the milestone.

> **Update (2026-12-25, PR #1092):** the helper also adds a VM's shared folders,
> with the connecting user's own rights, without admin rights.

**Fill the two `proxenos-store` Windows stubs**
([`crates/proxenos-store/src/lib.rs`](../../crates/proxenos-store/src/lib.rs),
both currently `unimplemented!()`):

- `StateLock::acquire` — the `#[cfg(windows)]` arm wires **`LockFileEx`** against
  the already-opened `<state_dir>/daemon.lock` handle (the Win32 analog of the
  Unix `flock(2)` non-blocking exclusive lock), mapping the lock-held error to
  `StoreError::AlreadyLocked`.
- `default_state_dir` — the `#[cfg(windows)]` arm resolves
  **`%LOCALAPPDATA%\proxenos`** (the analog of `$XDG_DATA_HOME/proxenos` /
  `~/Library/Application Support/proxenos`).

**`proxenos-doctor` host-virtualization probe.** Add a probe subcommand to the
existing `Probe` / `CleanTest` CLI
([`crates/proxenos-doctor/src/main.rs`](../../crates/proxenos-doctor/src/main.rs))
that reports the spike's `environment-report.md` checks: `HypervisorPresent`,
the `vmcompute` ("Hyper-V Host Compute Service") service state, the
`computecore.dll`/`computestorage.dll`/`vmwp.exe`/`winhvr.sys` presence, and the
elevation / Hyper-V-Administrators-membership posture — a by-hand pre-flight
before standing up the daemon, the keyring-probe pattern applied to HCS.

**RESOLVED (PRD) — per-user daemon, not session-0.** A Windows service
conventionally runs in **session 0** (LocalSystem or a service account), but the
Proxenos daemon stays **per-user** to match the macOS/Linux shape and the
capability-least-authority model: user-scoped DPAPI custody (SYSTEM custody would
force machine-scope secrets or impersonation), per-user mesh identity, and the
broker's large partly-network-facing surface kept off the OS's most-privileged
account. Only the **narrow privileged helper** (above) crosses into the elevated
HCS-create path. This is what makes HvSocket worker attribution, named-pipe
client attribution, and the seat boundary behave as on the other backends.

> **As-built (M12.5b closed 2026-06-30).** This §5 service model is implemented +
> Mjolnir-verified: the `proxenos-hcs-helper` SCM `ServiceMain` (via
> `windows-service`; **LocalSystem** the proven floor) + `install-service` + the
> per-user-daemon `schtasks` logon task; the helper↔daemon scoped pipe
> (`Listener::bind_pipe_scoped`); the backend delegating create/start/shutdown to
> `HelperClient`; `control_service_principals` finalized to the daemon's own user
> SID (retiring the `BA` seam); and `proxenos-doctor virtualization`. The
> `proxenos-store` stubs were already implemented (M12.3 — 5b verified, didn't
> rebuild). Detail + the recorded proof: the PRD M12.5b as-built; rules in
> `invariants.md`. DPAPI custody is the named deferral
> (`docs/future/0036-windows-dpapi-credential-custody.md`).

---

## Bounded scaffold list

Each row is one unit of new code, the file it lands in, and its tag. **Exactly
one row is `[SPIKE]`** (the lone cfg-gated inert skeleton); the rest are
post-ADR milestone work.

| Component | New code (unit) | File | Tag |
| --- | --- | --- | --- |
| Backend skeleton | `NativeWindowsVmBackend` struct + fields + `new()` + `NativeSandboxBackend::name()`; `todo!()` lifecycle signatures; **not** wired into `registry_impl`/daemon | `crates/proxenos-sandbox/src/backend/native_windows_vm.rs` | **[SPIKE]** |
| Backend skeleton | `#[cfg(target_os="windows")] pub mod native_windows_vm;` declaration | `crates/proxenos-sandbox/src/backend/mod.rs` | [SPIKE] (same unit) |
| Backend ops | real `create`/`exec_in`/`attach_in`/`signal`/`destroy`/`reconcile_at_startup` + `accept_control_handshake` + per-service accept-loops + `vm_attribution` map | `crates/proxenos-sandbox/src/backend/native_windows_vm.rs` | [POST-ADR] |
| Registry compose | third per-target arm: `#[cfg(target_os="windows")] use … NativeWindowsVmBackend as NativeBackend;` + `HOST_NATIVE_KIND` + `SandboxKind::NativeWindowsVm` in `ensure_native` | `crates/proxenos-sandbox/src/registry_impl.rs` | [POST-ADR] |
| Sandbox kind | additive `SandboxKind::NativeWindowsVm` variant (the type is already `#[non_exhaustive]`, doc already anticipates "a Windows-specific container variant") + codec `kind_str` arm | `crates/proxenos-sandbox/src/sandbox.rs` | [POST-ADR] |
| VMM binding | `proxenos-hcs` crate: `ComputeSystem` (5 HCS calls) + `HvSocketListener`/`OwnedHvSocket` + the SchemaVersion-2.1 document builder; all `unsafe` confined | `crates/proxenos-hcs/` (new) | [POST-ADR] |
| HvSocket service ACLs | **Scope the HvSocket service security descriptors** — in the `proxenos-hcs` compute-system-document builder, the per-UVM service GUID's `BindSecurityDescriptor`/`ConnectSecurityDescriptor` are scoped to `LocalSystem` + the per-VM worker virtual account (`S-1-5-83-0`) + the proxd service account, **not** the spike harness's `D:P(A;;FA;;;WD)` (World). This is the socket-side complement of the kernel/initrd file-ACL item and the access-control half of ADR-0007 D1; the retained control-channel nonce is the defense-in-depth behind it. | `crates/proxenos-hcs/` (document builder) | [POST-ADR] |
| IPC seam | unconditional module gates; named-pipe `Listener` (`GetNamedPipeClientProcessId` attribution); `Connection::from_owned_hvsocket`; `PeerInfo.vm_id: Option<Guid>` | `crates/proxenos-ipc/src/lib.rs` (+ new per-target internals) | [POST-ADR] |
| Guest image | `windows_guest_image.rs` mirroring the macOS module (embedded `.tar.zst`, `embedded_hash`, `unpack_if_needed`, `guest_image_paths → WindowsGuestPaths{kernel,initrd}`), same SHA-256 `.hash` discipline | `crates/proxenos-sandbox/src/windows_guest_image.rs` | [POST-ADR] |
| Guest pipeline | `hv_sock` kernel-config delta + Hyper-V-bootable initramfs build | `assets/windows-guest/` (new) | [POST-ADR] |
| Store stubs | `StateLock::acquire` `LockFileEx` arm; `default_state_dir` `%LOCALAPPDATA%\proxenos` arm | `crates/proxenos-store/src/lib.rs` | [POST-ADR] |
| Service + doctor | proxd SCM `ServiceMain` lifecycle; `proxenos-doctor` host-virtualization probe subcommand | proxd bin + `crates/proxenos-doctor/src/main.rs` | [POST-ADR] |

**Invariants held.** No new IPC `oneof` body tags (sandbox RPCs 40–45 unchanged;
46–49 stay RESERVED for the WASM component host). Audit kinds stay **43** (no new
`sandbox.*` kind; `reconcile_at_startup` reuses the `"daemon_restart"` reason).
**ADR 0007 D1 mirrored:** one per-UVM HvSocket control service GUID, a
control-channel-only listener that rejects any non-`SandboxControlHello` first
frame; the host named pipe is never reachable from inside a UVM. ADR 0007 D2
mirrored: `CapabilityIssue` stays unbounded (owner-admin primitive). The
`SandboxRegistry` trait surface is untouched (the GUID refinement lives in the
backend-local map; `attribute_connection_vsock` returns `None` on Windows).
`SandboxKind` is `#[non_exhaustive]`, so `NativeWindowsVm` is additive. Every
change is additive and `cfg(target_os = "windows")`-gated; macOS and Linux builds
skip the new module/crate entirely.

## Stop-and-ask / owner-ratification items

Most of the spike's open items are now **resolved at ratification / Phase 12 M0**
(recorded inline above): **(a)** ADR 0013 is **Accepted** (ratified 2026-06-29);
**(c)** the control-frame-over-HvSocket contract is adopted (ADR 0013 §3);
**(d)** `proxenos-hcs` is recorded as the fourth `unsafe`-allowed crate
(invariants.md / README / CLAUDE.md); **(e)** the production milestone is
**Phase 12**; **(f)** the daemon is **per-user** with a narrow privileged helper
(§5). The **one item still open by design** is **(b)** the HvSocket
service-GUID allocation for the egress/inference data-planes — the default mirrors
the macOS 52000/52001/52002 split, **confirmed before M12.4/M12.5 build those
ports** (the control GUID is settled and used from M12.1/M12.3). Phase-2
native-Windows silos (server silos, job objects, restricted tokens, AppContainer,
WFP) are out of scope here and deferred to
[`docs/future/0032-windows-native-phase2-deferrals.md`](../future/0032-windows-native-phase2-deferrals.md);
the spike host (Home edition, `vmms.exe` absent) cannot exercise them anyway —
Phase 1 is unaffected.
