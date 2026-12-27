# proxenos-sandbox

Sandboxing substrate for Phase 4: native sandboxes — Linux/WSL
containers via `libcontainer`/`youki`, macOS VMs via Apple
Virtualization Framework — sharing one registry + supervisor surface.
Agents and tools run inside sandboxes; the registry composes the
host-OS backend that fits the request kind. A WASM (Wasmtime) backend
is forward-declared but deferred (milestone 4.6).

> Defining property: **every sandbox is created against a
> `SandboxLifecycle` capability, attributed to a session, scoped to
> a user, and tracked in a forensic record from create to terminate
> (`Sandbox::termination_reason`)**.

Phase 4 is shipped (modulo the deferred WASM backend): the
native-Linux backend (4.4, rootless-by-default per ADR 0008), the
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
  (`NativeLinux` / `NativeMacOsVm` / `WasmInstance`), `TerminationReason`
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
  per-target type alias (the two backends are `cfg`-mutually-exclusive, so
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
  `destroy` and `reconcile_at_startup` stay inherent methods on the four
  concrete backends.
- `backend/native_linux.rs` (+ `oci_spec.rs`, `seccomp.rs`, `landlock.rs`,
  `supervisor_task.rs`, `kernel_features.rs`, `host_posture.rs`) — the
  `libcontainer`/`youki` container backend (4.4): rootless via the systemd
  user cgroup manager (ADR 0008), root mode unsupported for this release; the
  host posture (mode, guarantee, typed `unavailable` refusals) in
  `host_posture.rs`; an allow-list seccomp profile + landlock RO/RW path
  partitioning.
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
- `backend/oom_evidence.rs`, `backend/proc_stat.rs` — what both Linux tiers
  read when a sandbox ends: its cgroup's count of out-of-memory kills, and
  its process's `/proc/<pid>/stat`.

Supporting infrastructure:

- `agent.rs` — the create-owned agent scope, bounded daemon handoff, the
  shared `AGENT_PORT` (52007, both VM tiers) and the Unix accept loop. The
  container backend starts the loop on `agent.sock`, the Firecracker backend
  on its `v.sock_52007` mux; AVF runs its vsock twin. Unix tests exercise its
  real descriptor-exhaustion recovery through shared IPC accept support and
  its once-per-listener refusal WARN. Listener teardown drops the handle and
  cancels the sandbox's held agent clients.
- `attribution.rs` — the peer-credential (Linux UDS) / vsock-CID (macOS) →
  sandbox maps the per-sandbox listener uses to authorize a connecting
  guest before installing its control channel.
- `store.rs` / `record.rs` / `codec.rs` — the `SandboxStore` over the
  shared pool, the persisted `SandboxRecord`, and the prost wire codecs.
- `egress/` — the daemon-side egress proxy for `DnsAllowList` sandboxes
  (v1.0/phase-3 network policy; lives in this phase-4 crate). `EgressProxy`
  (`mod.rs`) mediates every outbound connection: `connect_parser` reads the
  `CONNECT host:port`, `policy_registry` holds the per-sandbox `NetworkPolicy`
  + authorizing capability, and `proxy` matches the policy, re-checks the
  capability per connection, audits the decision, and splices a
  CONNECT-passthrough tunnel (Linux UDS / macOS vsock 52001). Deep-dive:
  `docs/architecture/network-policy.md`.
- `base_image.rs` / `macos_guest_image.rs` — the embedded Linux rootfs +
  macOS guest image; `build.rs` builds them from
  `assets/{base-image,macos-guest}/`, and proxd unpacks one again when its
  SHA-256 changes. What an unpack did is `unpack.rs`'s `UnpackOutcome`.
- `wasm.rs` — the `WasmRuntime` surface (deferred; the Wasmtime impl + its
  docs land in 4.6).
- `src/bin/tmpfs_socket_smoke.rs` — the milestone-4.1 kernel-feature probe
  (see "Smoke test").

## Smoke test

`cargo run -p proxenos-sandbox --bin tmpfs-socket-smoke`

Validates that the running Linux kernel can bind-mount a Unix
domain socket from a tmpfs (`$XDG_RUNTIME_DIR`) into a private mount
namespace, and that a process inside that namespace can `connect()`
to the bind-mounted path. The outcome decides where Phase 4 puts
the daemon's IPC socket:

- **OK**: keep the daemon socket at
  `$XDG_RUNTIME_DIR/proxenos-${uid}.sock` (tmpfs); the
  native-Linux backend bind-mounts it at
  `/run/proxenos/daemon.sock` inside the container (PRD § "Native
  sandbox backend (Linux / WSL)" line 350).
- **FALLBACK**: move the daemon socket to
  `${state_dir}/sockets/daemon.sock` on a regular filesystem; the
  container bind-mounts that path instead.

The probe re-executes itself with `PROXENOS_SMOKE_LISTENER=1` set —
that child does the listener bind in the parent mount namespace.
The probe process stays single-threaded (the listener is in a
*separate* process, not a thread) because `CLONE_NEWUSER` rejects
multi-threaded callers with `EINVAL`. After the listener prints
`READY`, the probe `unshare`s `NEWUSER | NEWNS`, writes the userns
id-maps (`setgroups=deny`, identity-map UID/GID 0 → real),
`mount_change`s `/` to `MS_PRIVATE | MS_REC`, bind-mounts the host
UDS onto a regular-file target in `/tmp`, and `connect()`s.

The probe is **not** added to CI in milestone 4.1 — a non-zero exit
on a host that lacks unprivileged-userns support would block CI
without informing anything.

### Verified outcomes

| Host | Kernel | Result |
| --- | --- | --- |
| Aurora (Fedora 44 atomic, dev/test) | `6.19.14-300.fc44.x86_64` | **OK** — daemon socket stays at `$XDG_RUNTIME_DIR/proxenos-${uid}.sock` |
| WSL2 / Ubuntu 24.04 | (5.15 floor) | _deferred — re-run alongside milestone 4.4_ |

The PRD asks for confirmation on kernel 5.15 (the lowest
WSL2-stable kernel we intend to support). The dev-host kernel
(6.19) clears that floor with margin; WSL2 verification on the
5.15-class kernel is a natural part of milestone 4.4 once
`youki`-based container creation lands and WSL2 testing matters in
its own right.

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
   four backends already implemented it inherently and had
   DRIFTED apart doing so (R17, R19, R20, R22); and it is the
   only shape in which a fifth backend fails to COMPILE until it
   declares its teardown postconditions. A forcing function, not
   a convenience.
4. **`unsafe` justified per block.** Per the workspace README, this
   crate is on the unsafe-allow list (alongside `proxenos-ipc` and
   `proxenos-agent-entrypoint`) for OCI-spec construction, vsock, and
   the AVF bindings. Every `unsafe` block must carry a `// SAFETY:`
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
