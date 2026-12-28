# proxenos-sandbox

Sandboxing substrate for Phase 4: every sandbox is a VM — Firecracker
on Linux, Apple's Virtualization Framework on macOS, the Host Compute
System on Windows — behind one registry + supervisor surface.
Agents and tools run inside sandboxes; the registry composes the
host-OS backend that fits the request kind. A WASM (Wasmtime) backend
is forward-declared but deferred (milestone 4.6).

> Defining property: **every sandbox is created against a
> `SandboxLifecycle` capability, attributed to a session, scoped to
> a user, and tracked in a forensic record from create to terminate
> (`Sandbox::termination_reason`)**.

Phase 4 is shipped (modulo the deferred WASM backend): the
Linux backend (4.4 was a container; since ADR 0039 Firecracker alone), the
macOS AVF backend (4.5) with virtio-fs mounts + writable scratch, the
registry composition (4.7), and the host-facing sandbox IPC RPCs (4.8,
IPC tags 40–45). The guest-side PID-1 program is the sibling
[`proxenos-agent-entrypoint`](../proxenos-agent-entrypoint/) crate. The
architecture deep-dive is
[`docs/architecture/sandboxing.md`](../../docs/architecture/sandboxing.md);
the normative PRD is
[`docs/foundation/phase-4-sandboxing-substrate.md`](../../docs/foundation/phase-4-sandboxing-substrate.md).

## What lives here

Core types (consumed by `SandboxRegistry::create`):

- `error.rs` — `SandboxError` (`#[non_exhaustive]`). The single error
  type every trait surface returns; wraps `CapabilityError`,
  `CredentialError`, `sqlx::Error` via `#[from]`.
  `map_sandbox_error_to_wire` in `proxenos-kernel::dispatch` (4.8) folds
  every variant onto the eight existing wire codes — no new codes.
- `sandbox.rs` — `Sandbox` (the persisted forensic record), `SandboxKind`
  (`NativeLinux`, in stored rows only, / `NativeLinuxVm` / `NativeMacOsVm` /
  `NativeWindowsVm` / `WasmInstance`), `TerminationReason`
  (observation-based; `exit_code = -1` sentinel).
- `spec.rs` — `SandboxSpec`, `SandboxKindRequest`, `ResourceLimits`,
  `Mount` (`Bind{readonly}` / `Tmpfs` / `DaemonSocket` / `InferenceSocket` /
  `AgentSocket{capability_id}` — the last two are channels, never
  filesystem mounts), `EnvEntry`,
  `EnvValue` (`Literal` or `Credential{HandleId}`), `NetworkingMode`,
  `WasiFeatures`. `EnvValue::Credential` carries a `HandleId` resolved
  post-handshake, never at create time (the credential-ordering invariant).
- `exec.rs` — `ExecCommand` / `ExecutionReport` / `Signal` for `exec_in`
  and `signal`; their prost forms travel as the `SandboxExec` RPC payloads
  (`codec.rs`).

Registry + supervisor:

- `registry.rs` / `registry_impl.rs` — `SandboxRegistry` (the
  `#[async_trait]` surface every dispatch caller reaches through) and
  `SandboxRegistryImpl` (4.7): composes the host-OS native backend behind a
  per-target type alias (each target has exactly one backend, so
  no `dyn`), the `SandboxStore`, and `Attribution`. `Wasm` / `invoke_wasm`
  → `FeatureUnsupported` until 4.6. Threaded onto the kernel as
  `Kernel::sandbox_registry` and consumed by the 4.8 IPC RPCs.
- `supervisor.rs` — the `SandboxSupervisor` surface + control-handshake
  types (`SandboxControlHello`) the backends implement.

Backends (`backend/`, `cfg`-mutually-exclusive — Linux builds skip the
macOS modules and vice-versa):

- `backend/mod.rs` — the `NativeSandboxBackend` / `WasmSandboxBackend`
  traits + per-target module gating. `NativeSandboxBackend` carries `name()`
  plus ONE observation, `teardown_snapshot` (repo-correctness hardening, M6):
  what a backend still holds for a sandbox. No operations — `create`,
  `destroy` and `reconcile_at_startup` stay inherent methods on the three
  concrete backends.
- `backend/firecracker.rs` (+ `fc_cgroup.rs`, `fc_shares.rs`,
  `fc_supervisor_task.rs`, `cmdline.rs`) — the Firecracker backend (ADR 0023),
  reached over a per-VM mux socket; the in-guest Landlock and seccomp are armed
  by the entrypoint.
- `backend/native_macos_vm.rs` (+ `vm_supervisor_task.rs`) — the AVF VM
  backend (4.5): boots a Debian-trixie guest reached over vsock (port
  52000). `Bind` mounts become virtio-fs shares, `Tmpfs` a guest tmpfs, and
  `DaemonSocket` / `InferenceSocket` / `AgentSocket` ride vsock (52000 /
  52002 / 52007 — vsock is the only daemon byte-path; the agent listener
  since gortyn/3.3, installed from the create plan iff the directive, the
  guest half the entrypoint's relay arm on the `/run/proxenos` tmpfs, the
  SSH client files delivered by the `SshClientFiles` frame); read-only
  is enforced by EROFS (RO rootdisk + RO virtio-fs share), not in-guest
  landlock.
- `backend/control_channel.rs`, `backend/gate.rs` — the per-sandbox
  control-channel listener (the sandbox's only daemon reach) and the exit
  gate the supervisor + `destroy` race on.
- `backend/oom_evidence.rs`, `backend/proc_stat.rs` — what the Firecracker
  backend reads when a VM ends: its cgroup's count of out-of-memory kills, and
  its process's `/proc/<pid>/stat`.

Supporting infrastructure:

- `agent.rs` — the create-owned agent scope, bounded daemon handoff, the
  shared `AGENT_PORT` (52007, both VM tiers) and the Unix accept loop. The
  Firecracker backend starts the loop on its `v.sock_52007` mux; AVF runs its vsock twin. Unix tests exercise its
  real descriptor-exhaustion recovery through shared IPC accept support and
  its once-per-listener refusal WARN. Listener teardown drops the handle and
  cancels the sandbox's held agent clients.
- `attribution.rs` — the vsock-CID → sandbox map (AVF, Firecracker) the
  per-sandbox listener uses to authorize a connecting guest before installing
  its control channel. The Windows backend maps HvSocket VM ids itself.
- `store.rs` / `record.rs` / `codec.rs` — the `SandboxStore` over the
  shared pool, the persisted `SandboxRecord`, and the prost wire codecs.
- `egress/` — the daemon-side egress proxy for `DnsAllowList` sandboxes
  (v1.0/phase-3 network policy; lives in this phase-4 crate). `EgressProxy`
  (`mod.rs`) mediates every outbound connection: `connect_parser` reads the
  `CONNECT host:port`, `policy_registry` holds the per-sandbox `NetworkPolicy`
  + authorizing capability, and `proxy` matches the policy, re-checks the
  capability per connection, audits the decision, and splices a
  CONNECT-passthrough tunnel (vsock port 52001). Deep-dive:
  `docs/architecture/network-policy.md`.
- `macos_guest_image.rs` / `firecracker_guest_image.rs` /
  `windows_guest_image.rs` — the guest image that proxd embeds, one per system;
  `build.rs` builds the macOS one from `assets/macos-guest/` and takes the other
  two prebuilt. proxd unpacks its image again when the SHA-256 changes. What an unpack did is `unpack.rs`'s `UnpackOutcome`.
- `wasm.rs` — the `WasmRuntime` surface (deferred; the Wasmtime impl + its
  docs land in 4.6).

## Reviewer rules

1. **PRD-normative type shapes.** Field names, enum variants, and
   trait method signatures match `docs/foundation/phase-4-sandboxing-substrate.md`
   verbatim. PRs renaming or reshaping a public type must cite a
   PRD amendment.
2. **`#[non_exhaustive]` discipline.** Every public enum that may
   reasonably grow (`SandboxKind`, `SandboxKindRequest`, `Mount`,
   `EnvValue`, `NetworkingMode`, `Signal`, `TerminationReason`,
   `SandboxError`, `WasmError`) is `#[non_exhaustive]`. External
   matches must include a `_ =>` arm.
3. **No traits before a second implementer — except where the PRD
   names them.** `NativeSandboxBackend` and `WasmSandboxBackend`
   are the only "trait before implementer" exception in this
   crate. Reviewers should reject speculative methods added to
   either trait ahead of a concrete need — with ONE standing
   exception, `NativeSandboxBackend::teardown_snapshot`
   (repo-correctness hardening, M6). It earns its place on three
   grounds and a new method must clear all three to follow it:
   it is an OBSERVATION, never an operation (so ADR 0023's
   rejection of a `dyn` backend trait for operations does not
   apply — and this trait is never used as a trait object); all
   four backends of that time already implemented it inherently and
   had DRIFTED apart doing so (R17, R19, R20, R22); and it is the
   only shape in which a new backend fails to COMPILE until it
   declares its teardown postconditions. A forcing function, not
   a convenience.
4. **`unsafe` justified per block.** Per the workspace README, this
   crate is on the unsafe-allow list (alongside `proxenos-ipc` and
   `proxenos-agent-entrypoint`) for vsock, handed-over descriptors, and
   macOS system calls. Every `unsafe` block must carry a `// SAFETY:`
   comment that names the invariant being upheld; reviewers reject
   blocks without one.
5. **No new wire error codes.** Dispatch wiring (4.8) maps every
   `SandboxError` variant onto one of the eight existing codes
   (`unauthenticated`, `bad_request`, `session_expired`, `not_found`,
   `unavailable`, `internal`, `permission_denied`, `revoked`). Phase 4
   added zero codes; keep it that way.

## Forward-declared identifiers

`SandboxId` and `WasmModuleId` were forward-declared in
`proxenos-types` from Phase 1; this crate uses them directly. The
`sessions.sandbox_id` column (Phase 1) and the
`actor_sandbox` / `calling_sandbox` audit-payload fields (Phases 2
and 3) stay `NULL` in v1: **ADR 0007 superseded the 4.8
session-attribution deliverable.** A sandbox can no longer open a
daemon session (its only byte-path is a control-channel-only
listener), so there is no sandbox session to attribute — the fields
stay reserved for a v2 reduced-authority sandbox-session design.
Sandbox-originated *operations* are still attributed: the backend
emits the `sandbox.*` audit events directly.
