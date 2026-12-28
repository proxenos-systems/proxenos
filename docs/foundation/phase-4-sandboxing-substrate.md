# Phase 4 — Sandboxing Substrate

> **Status**: Specification, ready for implementation
> **Depends on**: Phase 1 (identity, audit, IPC, SandboxId forward-declared), Phase 2 (capabilities — sandbox lifecycle requires `SandboxLifecycle`, WASM execution requires `WasmModuleExec`), Phase 3 (credential broker — sandboxes receive credentials via `use_handle_from_sandbox`)
> **Required by**: Phase 5 (context manager spawns agents inside sandboxes), Phase 6 (MCP stdio servers run inside sandboxes), Phase 7 (A2A peer handlers run inside sandboxes), Phase 8 (checkpoint integrates with sandbox lifecycle)
> **Estimated effort**: 4–6 weeks for one experienced Rust developer

## Overview

Phase 4 builds the sandboxing substrate: the subsystem responsible for running untrusted or partially-trusted code in isolation from the daemon. Two sandbox kinds are implemented, with a shared supervisor abstracting over them:

1. **Native-process sandboxes** — long-lived or short-lived OS processes running inside OS-enforced isolation. On Linux, this is namespaces + cgroups v2 + seccomp + landlock, orchestrated via `youki` as a library. On macOS, it is a lightweight VM managed through Apple Virtualization Framework. On Windows, it is any of the above running inside WSL (which is itself a VM), so the Linux implementation applies and no Windows-native code path exists.
2. **WASM instance sandboxes** — `wasm32-wasip1` / `wasm32-wasip2` modules executed inside a Wasmtime engine with fuel metering, epoch interruption, memory limits, and a curated subset of WASI imports enabled per-module via capability-authorized feature flags.

The two sandbox kinds share a single `Sandbox` type in the data model, a single supervisor (`SandboxRegistry`), a single lifecycle API (`create` / `exec_in` / `signal` / `destroy`), and a single audit event namespace (`sandbox.*`). They differ internally in the backend trait implementations (`NativeSandboxBackend` vs `WasmSandboxBackend`) and in the details of resource accounting. Callers from later phases — Phase 5's adapter dispatcher, Phase 6's MCP stdio launcher — work against the common API and do not care which backend is serving them.

The defining properties:

1. **Capability-gated at every step.** Creating a sandbox requires `SandboxLifecycle`. Executing a command inside someone else's sandbox requires `SandboxExec { sandbox_patterns }`. Loading a WASM module requires `WasmModuleManage`. Invoking a WASM function requires `WasmModuleExec { module_patterns }`. Every check produces an audit entry.
2. **Resource-bounded.** Every sandbox carries per-kind limits that the kernel enforces structurally: cgroup memory + pids + CPU quota for native; fuel + wall-clock + memory for WASM. Exceeding a limit terminates the sandbox and emits a typed audit event.
3. **Credential-injection clean.** Native sandboxes that need secrets (e.g., Phase 6's MCP stdio servers) receive them through `Broker::use_handle_from_sandbox` at spawn time — the secret passes through the supervisor's memory once, is written into the container's pre-exec environment, and is zeroized before exec. WASM instances cannot carry secrets across calls by design; if a WASM tool needs a credential it is fetched per-call and passed as an input.
4. **Session-attributable from the daemon's perspective.** When a process inside a sandbox connects back to the daemon's IPC socket (which is bind-mounted into the native sandbox or provided as a host function to the WASM instance), the resulting session is tagged with `sandbox_id`. This is the column Phase 1 forward-declared in `sessions`. Audit events produced by operations from that session carry the sandbox attribution.
5. **Cleanly terminable under the daemon's control.** Graceful shutdown sends signals to native sandboxes and waits; hard shutdown kills processes or destroys WASM stores. A crashed or unresponsive daemon on restart enumerates and reconciles any orphaned native sandboxes (WASM instances die with the daemon).
6. **Platform-abstracted but not lowest-common-denominator.** The Linux backend exposes features (landlock path restrictions, seccomp-BPF filters, idmapped mounts) that the macOS backend cannot replicate; the API surfaces the features uniformly, and requesting a feature unavailable on the current platform returns `FeatureUnsupported` at creation time rather than silently reducing the isolation guarantee.

## Goals

1. Define the `Sandbox`, `SandboxSpec`, `ResourceLimits`, `ExecutionReport` types and persist sandbox lifecycle events in SQLite.
2. Implement `SandboxRegistry` with a backend-trait architecture: `NativeSandboxBackend` (Linux/WSL via `youki`, macOS via Apple Virtualization Framework) and `WasmSandboxBackend` (Wasmtime).
3. Implement resource accounting for both backends: cgroup v2 for native Linux, `vz` resource limits for macOS VMs, fuel + epoch + memory for WASM.
4. Implement credential injection at native sandbox spawn via `Broker::use_handle_from_sandbox`, with strict zeroization discipline in the supervisor.
5. Implement daemon-IPC reachability from inside a sandbox: bind-mount the UDS on Linux/WSL, virtio-vsock on macOS, a dedicated host-function shim in WASM.
6. Implement the `sandbox_id` session-attribution path: when a sandbox-originating connection opens a session, the daemon tags the session with the originating sandbox.
7. Add `SandboxCreate`, `SandboxExec`, `SandboxDestroy`, `WasmModuleLoad`, `WasmModuleUnload`, `WasmModuleInvoke` to the IPC and syscall surface.
8. Integrate with the audit log: every lifecycle event, every exec, every limit hit, every unexpected termination is audited with capability attribution.
9. Implement startup reconciliation for orphaned native sandboxes.

## Non-goals

- Native Windows container support. Windows is WSL-only; the Linux backend runs inside WSL.
- Nested sandboxes (a sandbox spawning its own sandboxes through the daemon). Agents inside sandboxes can call back to the daemon over IPC, but the daemon decides whether to issue `SandboxLifecycle` attenuations for that purpose. v1 policy: no attenuated `SandboxLifecycle`. Hierarchical orchestration in v2 may relax.
- GPU or device passthrough. Phase 4's macOS AVF backend does not pass through GPUs; WASM has no concept of device access. Future work.
- Distroless or custom-built rootfs images. Phase 4 ships with a single bundled base image (a minimal Debian userland plus a statically-linked `proxenos-agent-entrypoint` binary) that all native sandboxes use. Users can configure alternate base images in v2.
- Live migration of running sandboxes. A sandbox is a local, ephemeral resource.
- Support for running untrusted OCI images from public registries. v1 sandboxes run either the bundled base image or user-supplied content mounted into it; no arbitrary-image execution.
- Support for Wasmer or other WASM runtimes. Wasmtime is the v1 engine; the `WasmSandboxBackend` trait is narrow enough that a Wasmer backend can be added later without changing the rest of the system.

## Architecture

### The sandbox record

```rust
use proxenos_types::{SandboxId, UserId, SessionId, TaskId, WasmModuleId, CapabilityId};
use time::OffsetDateTime;

#[derive(Debug, Clone)]
pub struct Sandbox {
    pub id: SandboxId,
    pub kind: SandboxKind,
    pub name: String,                           // human-readable, e.g., "task-abc123-agent-0"
    pub owner_user: UserId,
    pub owning_task: Option<TaskId>,            // set for task-lifetime sandboxes
    pub created_by_session: SessionId,
    pub authorizing_capability: CapabilityId,   // the SandboxLifecycle capability used at create
    pub created_at: OffsetDateTime,
    pub terminated_at: Option<OffsetDateTime>,
    pub termination_reason: Option<TerminationReason>,
    pub limits: ResourceLimits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SandboxKind {
    NativeLinux,            // youki-managed container on Linux or WSL
    NativeMacOsVm,          // Apple Virtualization Framework VM
    WasmInstance,           // Wasmtime store hosting a module instance
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TerminationReason {
    Graceful,
    Killed { signal: i32 },
    MemoryLimitExceeded,
    CpuLimitExceeded,
    WallClockExceeded,
    FuelExhausted,              // WASM only
    Epoch,                      // WASM only, cooperative interruption
    BackendError(String),
    DaemonShutdown,
    Orphaned,                   // discovered at startup after unclean shutdown
}
```

### The spec

```rust
#[derive(Debug, Clone)]
pub struct SandboxSpec {
    pub kind_requested: SandboxKindRequest,
    pub limits: ResourceLimits,
    pub mounts: Vec<Mount>,                     // native-only
    pub env: Vec<EnvEntry>,                     // native-only
    pub networking: NetworkingMode,             // native-only
    pub wasm_module: Option<WasmModuleId>,      // wasm-only
    pub wasi_features: WasiFeatures,            // wasm-only
    pub label: String,                          // human-readable for debugging
    pub name_hint: String,                      // used to derive the sandbox name
}

#[derive(Debug, Clone)]
pub enum SandboxKindRequest {
    /// Let the registry choose based on host OS and available features.
    Native,
    /// Explicit WASM, fails on platforms without Wasmtime.
    Wasm,
}

#[derive(Debug, Clone)]
pub struct ResourceLimits {
    pub memory_bytes: u64,              // hard cap
    pub cpu_millicores: u32,            // 1000 = 1 core; enforced via cgroup or vz
    pub pids_max: Option<u32>,          // native only
    pub wall_time: std::time::Duration,
    pub wasm_fuel: Option<u64>,         // wasm only
    pub wasm_epoch_deadline_ms: Option<u64>, // wasm only, cooperative interruption
}

#[derive(Debug, Clone)]
pub enum Mount {
    /// Bind-mount a host path into the container. `readonly = true` is the default
    /// and strongly recommended; writable mounts require `SandboxLifecycle` issued
    /// with a narrower capability template flagging writability.
    Bind { host: PathBuf, guest: PathBuf, readonly: bool },
    /// Tmpfs within the container.
    Tmpfs { guest: PathBuf, size_bytes: u64 },
    /// The daemon's IPC socket. Always read-write; path inside container is standardized.
    DaemonSocket,
}

#[derive(Debug, Clone)]
pub struct EnvEntry {
    pub name: String,
    pub value: EnvValue,
}

#[derive(Debug, Clone)]
pub enum EnvValue {
    /// Literal string. Visible in audit as its content.
    Literal(String),
    /// Credential-derived. Injected at spawn time via use_handle_from_sandbox.
    /// The audit entry records the handle_id, never the value.
    Credential { handle_id: HandleId, operation: CredentialOperation },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NetworkingMode {
    /// No network access from inside the sandbox.
    None,
    /// Only the daemon's IPC socket. Default for agent sandboxes.
    DaemonOnly,
    /// Full host networking. Only available when the SandboxLifecycle capability's
    /// grant includes the relevant attenuation (e.g., a user-level "allow networking
    /// for this task family" policy). Strongly discouraged; dedicated MCP servers
    /// that need outbound network should have their networking mediated by the
    /// daemon's syscall dispatcher, not by host-network access.
    Host,
}

#[derive(Debug, Clone, Default)]
pub struct WasiFeatures {
    pub preopened_dirs: Vec<(PathBuf, PathBuf)>,   // host -> guest
    pub env_vars: Vec<(String, String)>,
    pub allow_wasi_threads: bool,
    pub allow_network: bool,                        // off by default
    pub daemon_host_functions: bool,                // exposes the sandbox->daemon bridge host functions
}
```

> **Implementation note, 2026-12-24 (#1071).** A create that asks for `NetworkingMode::Host` is
> refused on every platform and tier, whatever the grant says. The value stays in the enum and in the
> wire format (ruling rr-operator-host-network-1).

### The registry

```rust
use proxenos_capabilities::CapabilityCheckPass;

#[async_trait::async_trait]
pub trait SandboxRegistry: Send + Sync {
    async fn create(
        &self,
        pass: CapabilityCheckPass,
        spec: SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
    ) -> Result<Sandbox, SandboxError>;

    /// Execute a one-shot command inside an existing native sandbox. Requires
    /// SandboxExec { sandbox_patterns } covering the sandbox. Not valid for
    /// WASM sandboxes (use invoke_wasm instead).
    async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError>;

    // 2026-10-20 (owed/release-readiness/t13/03, on the operator's ruling):
    // a SIBLING was added beside exec_in, whose signature above is unchanged:
    //   async fn exec_in_until(&self, pass: CapabilityCheckPass,
    //       sandbox_id: SandboxId, command: ExecCommand, stop: ExecStop)
    //       -> Result<ExecutionReport, SandboxError>;
    // A fired `stop` (the caller's client disconnected, sent a request
    // mid-exec, or the daemon is shutting down) stops that exec and names
    // the cause in its sandbox.exec_failed row; exec_in is exec_in_until
    // with a stop that never fires.

    /// Invoke a function in a WASM sandbox. Requires WasmModuleExec { module_patterns }.
    async fn invoke_wasm(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        function: &str,
        input: &[u8],
    ) -> Result<Vec<u8>, SandboxError>;

    /// Send a signal to a native sandbox. Requires SandboxLifecycle.
    async fn signal(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        signal: Signal,
    ) -> Result<(), SandboxError>;

    /// Destroy a sandbox. Requires SandboxLifecycle.
    async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError>;

    async fn get(&self, id: SandboxId) -> Result<Option<Sandbox>, SandboxError>;

    async fn list(&self, owner: UserId, include_terminated: bool) -> Result<Vec<Sandbox>, SandboxError>;

    /// Attribute a peer connection to a sandbox. Called by the IPC listener
    /// after peer credential verification; looks up the PID in the active
    /// sandbox map and tags the resulting session.
    async fn attribute_connection(&self, pid: i32) -> Option<SandboxId>;
}

#[derive(Debug, Clone)]
pub struct ExecCommand {
    pub argv: Vec<String>,
    pub env: Vec<EnvEntry>,                     // additional env, added to sandbox's
    pub cwd: Option<PathBuf>,
    pub stdin: Option<Vec<u8>>,
    pub capture_stdout: bool,
    pub capture_stderr: bool,
    pub wall_time: std::time::Duration,
}

#[derive(Debug, Clone)]
pub struct ExecutionReport {
    pub exit_code: Option<i32>,
    pub termination: Option<TerminationReason>,
    pub stdout: Option<Vec<u8>>,
    pub stdout_left_out: Option<u64>,       // bytes left out before stdout; None: not captured or not known
    pub stderr: Option<Vec<u8>>,
    pub stderr_left_out: Option<u64>,
    pub wall_time_elapsed: std::time::Duration,
    pub peak_memory_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Term,
    Kill,
    Int,
    Hup,
    Usr1,
    Usr2,
}

#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    #[error("sandbox not found")]
    NotFound,
    #[error("capability denied")]
    CapabilityDenied(#[from] proxenos_capabilities::CapabilityError),
    #[error("feature not supported on this platform: {0}")]
    FeatureUnsupported(String),
    #[error("resource limit configuration invalid: {0}")]
    InvalidLimits(String),
    #[error("backend error: {0}")]
    Backend(String),
    #[error("sandbox already terminated")]
    AlreadyTerminated,
    #[error("kind mismatch: operation {operation} requires {expected:?}, sandbox is {actual:?}")]
    KindMismatch { operation: &'static str, expected: SandboxKind, actual: SandboxKind },
    #[error("credential injection failed: {0}")]
    CredentialInjection(#[from] proxenos_credentials::CredentialError),
    #[error("storage error: {0}")]
    Storage(#[from] sqlx::Error),
}
```

> **Implementation note, 2026-12-27 ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)).**
> `SandboxRegistry` no longer has `attribute_connection`. It looked up a container by its process id,
> and the Linux container is gone. A micro-VM is looked up by its vsock number,
> `attribute_connection_vsock` (ruling rr-container-tier-removed-3).

### Native sandbox backend (Linux / WSL)

The Linux backend uses the `libcontainer` crate from the `youki` project as a library, not as a CLI. `libcontainer` is OCI-spec-compliant, covers namespaces + cgroups + seccomp + capabilities + landlock, and is actively maintained. It gives Proxenos the benefit of OCI correctness without carrying a runc/crun binary dependency.

Sandbox lifecycle:

```
supervisor.create(spec)
  │
  ├── build OCI runtime spec (config.json):
  │     ◦ rootfs: the bundled base image mounted read-only at a unique path
  │     ◦ process.args = [spec.argv_initial] (for long-lived sandboxes, a supervisor
  │       process that awaits exec_in requests; for one-shot, the actual command)
  │     ◦ namespaces: pid, mount, uts, ipc, cgroup, network (network empty for
  │       NetworkingMode::None or ::DaemonOnly)
  │     ◦ mounts: the base image, /proc, /sys, /tmp (tmpfs), spec.mounts, and
  │       the daemon IPC socket (bind-mount)
  │     ◦ linux.resources.memory.limit = spec.limits.memory_bytes
  │     ◦ linux.resources.cpu.quota = spec.limits.cpu_millicores * period / 1000
  │     ◦ linux.resources.pids.limit = spec.limits.pids_max
  │     ◦ linux.seccomp = Proxenos's default seccomp profile (allowlist)
  │     ◦ process.apparmorProfile / linux.selinuxLabel as applicable
  │     ◦ linux.maskedPaths for /proc/kcore, /proc/latency_stats, etc.
  │     ◦ linux.readonlyPaths for / (the rootfs)
  │     ◦ linux.rootfsPropagation = "rprivate"
  │     ◦ landlock ruleset restricting filesystem to the spec's mounts
  │
  ├── if spec.env contains any EnvValue::Credential:
  │     ◦ call Broker::use_handle_from_sandbox for each, building an env map
  │     ◦ the resulting Secrets are held only in the supervisor's memory
  │     ◦ write the env into the container's environment inside the OCI spec
  │       using libcontainer's process env (which is applied after namespaces
  │       but before exec)
  │     ◦ zeroize the Secret values after libcontainer has consumed them
  │
  ├── libcontainer::create_container(id, bundle, container_factory)
  ├── libcontainer::start()
  ├── record PID, return Sandbox
  │
  └── spawn a supervisor task in tokio that:
        ◦ waits for the container's init PID via pidfd (Linux) or kqueue (macOS)
        ◦ on unexpected exit, updates the sandbox row with termination_reason
        ◦ emits sandbox.unexpected_termination
```

Key Linux implementation choices:

- **cgroups v2 required.** v1 declines to support cgroup v1 mode. The daemon's `doctor` command verifies cgroup v2 is mounted at startup. On WSL2, cgroup v2 is available in recent kernels; require kernel 5.15+ (documented in Phase 1's risks and carried forward here).
- **User namespaces on by default.** The container's init PID runs as UID 0 inside the namespace, mapped to the daemon's UID outside. This is the "rootless" pattern. Avoids requiring the daemon to run as root or have `CAP_SYS_ADMIN` on the host.
- **Idmapped mounts where available.** If kernel 5.12+ is detected, idmapped mounts are used to project the daemon's UID as UID 0 inside the container without chowning the mount source. Falls back to standard bind mounts with the user namespace doing the remapping.
- **Landlock for filesystem.** On kernel 5.13+ with landlock enabled. Layer on top of the mount namespace: even if a mount is bind-mounted, landlock can restrict the operations allowed against it. Redundant with mount-namespace restrictions but cheap defense-in-depth.
- **seccomp-BPF default profile.** A conservative allowlist derived from Docker's default, minus features that don't make sense for Proxenos's workloads (block keyctl, add_key, request_key; block most namespace-manipulation syscalls so a compromised agent can't break out; block bpf; block ptrace).
- **No new privileges flag.** `prctl(PR_SET_NO_NEW_PRIVS, 1)` is set on every container init. Required for seccomp and for defense against setuid binaries.
- **Network namespace is empty by default.** `NetworkingMode::DaemonOnly` gets only a lo interface and the daemon socket bind-mount; no veth to the host. `NetworkingMode::Host` shares the host's namespace and should be reserved for edge cases. *As-built note, 2026-12-24 (#1071): a create that asks for `Host` is refused (ruling rr-operator-host-network-1).*
- **Daemon socket mount.** The daemon's UDS at `$XDG_RUNTIME_DIR/proxenos-${uid}.sock` is bind-mounted into the container at `/run/proxenos/daemon.sock` (fixed path). Agents inside connect to this path. Phase 1's forward-compat note on bind-mounting from tmpfs becomes relevant here: smoke-test on the lowest supported kernel at Milestone 4.1.
- **The bundled base image.** A minimal Debian slim rootfs with a statically-linked `proxenos-agent-entrypoint` binary that:
  - Reads a spec from stdin describing the actual command to run.
  - Connects back to the daemon socket to confirm sandbox identity.
  - Exec's the requested command.
  - Exists to provide a consistent entry path and a well-known place for the daemon to inject per-sandbox data.
  The base image ships as a `.tar.zst` embedded in the daemon binary and is unpacked to `${state_dir}/base-image/` on first startup (or re-unpacked if a checksum mismatch is detected).

Exec-in semantics for long-lived native sandboxes:

- The sandbox's init process is `proxenos-agent-entrypoint --daemon` which runs indefinitely, awaiting exec requests via the daemon socket.
- `exec_in` connects to the entrypoint inside the sandbox, sends an `ExecRequest`, streams stdin, collects stdout/stderr. The command runs as a child of the entrypoint, inheriting the sandbox's namespaces and resource limits.
- The entrypoint enforces that only the daemon can issue exec requests (peer credential check on the daemon socket).

For one-shot native sandboxes, `spec.argv_initial` is the actual command and the sandbox terminates when it exits. No exec-in is supported on these.

### Native sandbox backend (macOS)

The macOS backend uses Apple Virtualization Framework (`VZVirtualMachine`) via the `vz` crate's Rust bindings (or the lower-level `objc2` bindings directly, with an internal wrapper). The isolation properties are stronger than any macOS process-level sandbox: a real VM with its own kernel, own memory, own everything.

The tradeoff is latency: a VM boot is on the order of 1–2 seconds even with a minimal guest image. For comparison, a Linux container start via `libcontainer` is ~50ms. Proxenos's workloads — agent adapter subprocesses that typically run for minutes at a time, MCP servers that run for hours — tolerate this latency well; Proxenos is not a serverless-function runtime.

Guest image:

- A pre-built Linux guest image (Debian-based, same userland as the bundled native-Linux rootfs, so the same `proxenos-agent-entrypoint` runs in both).
- Distributed as a macOS-native `.dmg` or `.tar.zst` embedded in the daemon binary, extracted on first startup.
- One image shared across all macOS sandboxes; each sandbox gets its own ephemeral VM with the image as read-only root and a tmpfs overlay for writes.

Daemon IPC reachability:

- Apple Virtualization Framework supports virtio-vsock. The daemon runs a vsock server alongside the UDS listener; inside the guest, `proxenos-agent-entrypoint` connects to the host's well-known vsock CID+port.
- Alternatively, for simplicity in v1, a virtio-net tap with a restricted subnet could be used, but vsock avoids the entire "assign an IP, route traffic, firewall everything else off" complexity for the trivial amount of traffic the daemon connection needs. Recommend vsock.

Resource limits:

- `VZVirtualMachineConfiguration` directly accepts memory size and CPU count.
- No native equivalent of cgroup CPU quota — a VM gets whole CPU cores. For `spec.limits.cpu_millicores < 1000`, the implementation rounds up to 1 CPU and notes the rounding in the sandbox record (`effective_cpu_millicores = 1000`). Documented limitation.
- Wall-clock timeouts are enforced by the supervisor watchdog task (same as Linux); nothing VM-specific.

### WASM sandbox backend (Wasmtime)

The WASM backend uses `wasmtime` as a library embedded in the daemon. Each WASM sandbox is a `wasmtime::Store<StoreData>` containing a single instantiated module.

Module lifecycle:

- **Loading**: `WasmModuleLoad` IPC request requires `WasmModuleManage`. The daemon persists the module bytes to `${state_dir}/wasm-modules/<module_id>.wasm` and records a `wasm_modules` row with SHA-256 hash, declared name, imports/exports summary, and capability-authorized `WasiFeatures`.
- **Verification**: at load time, the daemon parses the module, confirms all imports are resolvable against the configured WASI features, rejects modules that import host functions outside the allowed set. The same verification runs at instantiation (cheap; catches on-disk tampering since load).
- **Instantiation**: `SandboxCreate` with `SandboxKindRequest::Wasm` and a `wasm_module` spec field instantiates the module inside a fresh `wasmtime::Store`. The store's `StoreData` holds the fuel meter, epoch deadline, WASI context, and a handle to the daemon's syscall dispatcher (for callbacks via `daemon_host_functions`).
- **Invocation**: `invoke_wasm` calls a named exported function with the given input. Input is passed via a simple `(ptr, len)` convention; the module's exported `alloc` is called to reserve guest memory, the daemon copies in, then the target function runs. Output follows the mirror convention with exported `dealloc` called by the daemon after reading.

Resource enforcement:

```rust
// In proxenos-sandbox::backend::wasm

fn configure_store(store: &mut Store<StoreData>, limits: &ResourceLimits) {
    // Fuel metering: every wasm instruction costs fuel.
    if let Some(fuel) = limits.wasm_fuel {
        store.set_fuel(fuel).expect("set_fuel");
    }

    // Epoch-based interruption: a background task bumps the engine's epoch
    // periodically; the module traps when the epoch exceeds the deadline.
    if let Some(ms) = limits.wasm_epoch_deadline_ms {
        let deadline_epochs = ms / EPOCH_TICK_MS;
        store.set_epoch_deadline(deadline_epochs);
        store.epoch_deadline_trap();
    }

    // Memory limit: Wasmtime's per-store ResourceLimiter.
    store.limiter(move |_data| &mut StoreLimits::new(limits.memory_bytes));
}
```

An epoch-bumping tokio task ticks every `EPOCH_TICK_MS` (default 10ms) and increments the engine's epoch via `engine.increment_epoch()`. Cooperative interruption lets long-running WASM trap within ~10ms of deadline.

WASI features:

- **Preview 2 with `wasmtime-wasi` and `wasmtime-wasi-http`** as the baseline. Preview 1 also supported for modules compiled against older targets.
- **Preopens**: any `preopened_dirs` in the spec are mounted into the WASI filesystem view. These are virtual — the module sees the preopen, but Wasmtime's host-side filesystem access goes through `cap-std`, which enforces the preopen restrictions structurally.
- **Environment variables**: from the spec, plus any credential-derived values fetched at invoke time.
- **Threads**: `allow_wasi_threads` enables the `wasi-threads` proposal. Off by default. Enabling it requires the module to have been compiled for `wasm32-wasip1-threads` and the `SandboxLifecycle` capability's grant to include the attenuation permitting threads.
- **Network**: `allow_network` enables WASI sockets. Off by default; Proxenos's default pattern is that network-needing WASM tools call back to the daemon's syscall dispatcher for mediated network, not direct.
- **Daemon host functions**: `daemon_host_functions = true` exposes a set of host functions (`proxenos_syscall`, `proxenos_audit`, `proxenos_get_handle`) that the WASM module can call to route requests back through the daemon's normal dispatcher. These calls are capability-checked (using the sandbox's task-bound capabilities).

Credential handling for WASM:

- WASM sandboxes do not carry long-lived secrets. Instead, the module calls `proxenos_get_handle(handle_id, operation_discriminator) -> (ptr, len)` which the daemon implements by calling `Broker::use_handle_from_sandbox` and writing the secret into freshly-allocated guest memory.
- The module is expected to use the secret and then call `proxenos_zero_and_free(ptr, len)` (exported by the module's own code or by `proxenos-wasm-shim`, a small Rust crate we ship for module authors). The daemon does not trust the module to zeroize; the daemon also overwrites the guest memory region via `memory.data_mut()` after the call returns. Defense-in-depth.
- Secrets never persist across WASM calls.

### The `WasmRuntime` trait abstraction

Per the discussion on runtime choice, Phase 4 ships one implementation of this trait (Wasmtime) but structures the code so a second implementation (Wasmer) is a feature-gated addition. The trait lives in `proxenos-sandbox::wasm::runtime`:

```rust
#[async_trait::async_trait]
pub trait WasmRuntime: Send + Sync {
    async fn load_module(
        &self,
        bytes: &[u8],
        module_id: WasmModuleId,
        features: WasiFeatures,
    ) -> Result<(), WasmError>;

    async fn unload_module(&self, module_id: WasmModuleId) -> Result<(), WasmError>;

    async fn instantiate(
        &self,
        module_id: WasmModuleId,
        limits: &ResourceLimits,
        features: &WasiFeatures,
        daemon_bridge: Arc<dyn DaemonBridge>,
    ) -> Result<InstanceHandle, WasmError>;

    async fn invoke(
        &self,
        instance: &InstanceHandle,
        function: &str,
        input: &[u8],
    ) -> Result<Vec<u8>, WasmError>;

    async fn destroy_instance(&self, instance: InstanceHandle) -> Result<(), WasmError>;

    fn name(&self) -> &'static str;
    fn capabilities(&self) -> RuntimeCapabilities;
}

#[derive(Debug, Clone, Copy)]
pub struct RuntimeCapabilities {
    pub supports_wasi_p1: bool,
    pub supports_wasi_p2: bool,
    pub supports_wasi_threads: bool,
    pub supports_fuel_metering: bool,
    pub supports_epoch_interruption: bool,
    pub supports_memory_limits: bool,
}

#[derive(Debug, Clone)]
pub struct InstanceHandle {
    pub module_id: WasmModuleId,
    pub instance_id: Uuid,
    // backend-specific internals behind an Arc<dyn Any>
}
```

Loading `WasmtimeRuntime` is the default; a user wanting Wasmer opts in at build time via `--features wasmer-runtime` and the registry selects a backend per-module based on declared WASI requirements. v1 always uses Wasmtime; the structure is present for future flexibility.

### Daemon bridge from WASM

When a WASM module wants to use daemon functionality (issue a syscall, fetch a credential, emit audit), it calls through a set of host functions defined in `proxenos-sandbox::wasm::bridge`:

```rust
// Host functions registered with Wasmtime's Linker:

// Syscall dispatch from inside WASM. The syscall_payload is a protobuf-encoded
// Syscall message; the result is a protobuf-encoded SyscallOutcome.
fn proxenos_syscall(caller: Caller<'_, StoreData>,
                    payload_ptr: i32, payload_len: i32,
                    result_ptr_ptr: i32, result_len_ptr: i32) -> i32;

// Fetch a credential handle's secret. Writes (ptr, len) to guest memory;
// the guest must immediately use and free.
fn proxenos_get_handle(caller: Caller<'_, StoreData>,
                       handle_id_ptr: i32, handle_id_len: i32,
                       operation_discriminator: i32,
                       out_ptr_ptr: i32, out_len_ptr: i32) -> i32;

// Zero and free memory previously returned by proxenos_get_handle.
// The daemon additionally scrubs this memory region server-side after the call.
fn proxenos_zero_and_free(caller: Caller<'_, StoreData>,
                          ptr: i32, len: i32) -> i32;

// Append an audit entry. Used by sophisticated WASM tools that want to record
// internal events; the daemon attributes these to the calling sandbox.
fn proxenos_audit(caller: Caller<'_, StoreData>,
                  event_kind_ptr: i32, event_kind_len: i32,
                  payload_ptr: i32, payload_len: i32) -> i32;
```

Each of these checks the sandbox's attached task's capabilities (via the `DaemonBridge` trait held in `StoreData`) before serving the request. The bridge is implemented in the kernel and passes through to the real capability engine, broker, and audit log.

### Session attribution path

Phase 1 forward-declared `sessions.sandbox_id`. Phase 4 populates it:

1. Native sandboxes connect to the daemon over the bind-mounted UDS (Linux) or vsock (macOS). The daemon's peer credential check on UDS yields the peer PID.
2. The IPC listener calls `SandboxRegistry::attribute_connection(pid)` which consults an in-memory `HashMap<HostPid, SandboxId>` maintained by the supervisor as sandboxes start and stop.
3. If the PID matches a tracked sandbox, the resulting `PeerInfo` includes `sandbox_id: Some(...)`.
4. The session handler, when opening the session, passes `sandbox_id` to `IdentityStore::open_session`, which stores it on the session row.
5. All subsequent audit events from that session carry `actor_sandbox` populated.

For macOS vsock, the equivalent is the vsock peer CID, which the supervisor maps to the sandbox ID in a parallel `HashMap<VsockCid, SandboxId>`.

For WASM sandboxes, there is no peer connection — the daemon calls the module, not the other way around. Audit attribution for WASM-originating actions comes from the `DaemonBridge`'s explicit knowledge of which sandbox is calling.

## Data model

### Migration 0005: sandboxes and WASM modules

```sql
CREATE TABLE sandboxes (
    id                       TEXT PRIMARY KEY NOT NULL,     -- UUID v4
    kind                     TEXT NOT NULL,                 -- 'native_linux' | 'native_macos_vm' | 'wasm_instance'
    name                     TEXT NOT NULL,
    owner_user               TEXT NOT NULL REFERENCES users(id),
    owning_task              TEXT,                           -- FK added in Phase 5 if non-null
    created_by_session       TEXT NOT NULL REFERENCES sessions(id),
    authorizing_capability   TEXT NOT NULL REFERENCES capabilities(id),
    spec_payload             BLOB NOT NULL,                  -- protobuf-encoded SandboxSpec (with secrets stripped — only handle_ids, never values)
    limits_payload           BLOB NOT NULL,                  -- protobuf-encoded ResourceLimits
    wasm_module_id           TEXT REFERENCES wasm_modules(id),
    backend_handle           TEXT,                           -- backend-specific (PID for native, instance UUID for WASM)
    effective_cpu_millicores INTEGER NOT NULL,               -- may differ from requested (macOS rounding)
    created_at               TEXT NOT NULL,
    terminated_at            TEXT,
    termination_reason       TEXT,
    label                    TEXT NOT NULL
);

CREATE INDEX idx_sandboxes_owner ON sandboxes(owner_user);
CREATE INDEX idx_sandboxes_task ON sandboxes(owning_task);
CREATE INDEX idx_sandboxes_active ON sandboxes(terminated_at) WHERE terminated_at IS NULL;
CREATE INDEX idx_sandboxes_kind ON sandboxes(kind);

CREATE TABLE wasm_modules (
    id                TEXT PRIMARY KEY NOT NULL,     -- UUID v4
    owner_user        TEXT NOT NULL REFERENCES users(id),
    name              TEXT NOT NULL,
    bytes_hash        BLOB NOT NULL,                  -- SHA-256 of the module bytes
    bytes_size        INTEGER NOT NULL,
    features_payload  BLOB NOT NULL,                  -- protobuf-encoded WasiFeatures
    imports_summary   TEXT NOT NULL,                  -- JSON: list of imports declared by the module
    exports_summary   TEXT NOT NULL,                  -- JSON: list of exports
    loaded_by_session TEXT NOT NULL REFERENCES sessions(id),
    loaded_at         TEXT NOT NULL,
    unloaded_at       TEXT,

    UNIQUE(owner_user, name)
);

CREATE INDEX idx_modules_owner ON wasm_modules(owner_user);
CREATE INDEX idx_modules_active ON wasm_modules(unloaded_at) WHERE unloaded_at IS NULL;

-- Forward-declare the FK from sandboxes.owning_task for Phase 5:
-- we do not add it here because the tasks table doesn't exist yet.
-- Phase 5's migration adds this constraint.

-- Now that the sandboxes table exists, add the FKs we forward-declared:
--   sessions.sandbox_id REFERENCES sandboxes(id)
--   audit_entries.actor_sandbox REFERENCES sandboxes(id)
-- SQLite ALTER limitations mean this is a recreate-and-copy; see the migration
-- implementation for details.

-- Phase 4 capability templates.
INSERT INTO capability_templates (id, role_id, grant_kind, grant_payload, binding_kind, label_prefix, introduced_in_phase, created_at) VALUES
    (..., 'owner',       'SandboxLifecycle',  ?, 'session', 'owner.sandbox_lifecycle.',     4, ...),
    (..., 'owner',       'SandboxLifecycle',  ?, 'task',    'owner.sandbox_lifecycle.task.',4, ...),
    (..., 'owner',       'WasmModuleManage',  ?, 'session', 'owner.wasm_manage.',           4, ...),
    (..., 'owner',       'WasmModuleExec',    ?, 'session', 'owner.wasm_exec.',             4, ...),
    (..., 'operator',    'SandboxLifecycle',  ?, 'task',    'operator.sandbox_lifecycle.',  4, ...),
    (..., 'agent_admin', 'SandboxLifecycle',  ?, 'task',    'agent_admin.sandbox.',         4, ...),
    (..., 'agent_admin', 'WasmModuleExec',    ?, 'task',    'agent_admin.wasm_exec.',       4, ...);

-- SandboxExec is intentionally not seeded as a template. Issuing a SandboxExec
-- capability is an explicit action (you name the sandbox patterns), not something
-- that should happen by default on role binding.
```

## API surface

### IPC additions

```protobuf
message ClientFrame {
  oneof body {
    // ... existing Phases 1–3 ...
    SandboxCreateRequest sandbox_create = 40;
    SandboxDestroyRequest sandbox_destroy = 41;
    SandboxSignalRequest sandbox_signal = 42;
    SandboxListRequest sandbox_list = 43;
    SandboxGetRequest sandbox_get = 44;
    SandboxExecRequest sandbox_exec = 45;
    WasmModuleLoadRequest wasm_module_load = 46;
    WasmModuleUnloadRequest wasm_module_unload = 47;
    WasmModuleListRequest wasm_module_list = 48;
    WasmInvokeRequest wasm_invoke = 49;
  }
}

message SandboxCreateRequest {
  bytes spec_payload = 1;
  string owning_task = 2;            // empty for session-scoped
  string lifecycle_capability_id = 3;
}
message SandboxCreateResponse {
  string sandbox_id = 1;
  string kind = 2;
  uint32 effective_cpu_millicores = 3;
}

message SandboxDestroyRequest {
  string sandbox_id = 1;
  string reason = 2;
  string lifecycle_capability_id = 3;
}
message SandboxDestroyResponse {}

message SandboxExecRequest {
  string sandbox_id = 1;
  bytes command_payload = 2;         // protobuf ExecCommand
  string exec_capability_id = 3;
}
message SandboxExecResponse {
  bytes report_payload = 1;          // protobuf ExecutionReport
}

message WasmModuleLoadRequest {
  string name = 1;
  bytes wasm_bytes = 2;
  bytes features_payload = 3;
  string manage_capability_id = 4;
}
message WasmModuleLoadResponse {
  string module_id = 1;
}

message WasmInvokeRequest {
  string sandbox_id = 1;
  string function = 2;
  bytes input = 3;
  string exec_capability_id = 4;
}
message WasmInvokeResponse {
  bytes output = 1;
}

// Other requests omitted for brevity; follow the same shape.
```

## Audit events (Phase 4)

| Kind | Trigger | Payload |
|------|---------|---------|
| `sandbox.created` | `create` succeeds | sandbox_id, kind, owner, owning_task, authorizing_capability, effective_cpu_millicores |
| `sandbox.create_failed` | `create` fails | spec_kind, reason |
| `sandbox.exec_started` | `exec_in` begins | sandbox_id, argv_hash (not full argv, which may contain sensitive paths) |
| `sandbox.exec_completed` | `exec_in` ends normally | sandbox_id, exit_code, wall_time_elapsed, peak_memory_bytes |
| `sandbox.exec_failed` | `exec_in` hits error or limit | sandbox_id, termination_reason |
| `sandbox.signal_sent` | `signal` | sandbox_id, signal |
| `sandbox.destroyed` | `destroy` | sandbox_id, reason |
| `sandbox.unexpected_termination` | Supervisor observes non-graceful exit | sandbox_id, termination_reason, exit_code |
| `sandbox.orphan_reconciled` | Startup finds and cleans a stale sandbox | sandbox_id, reason |
| `sandbox.connection_attributed` | Peer-cred lookup succeeds | session_id, sandbox_id |
| `wasm.module_loaded` | `wasm_module_load` | module_id, name, bytes_hash, bytes_size |
| `wasm.module_unloaded` | `wasm_module_unload` | module_id |
| `wasm.invoke_started` | `invoke_wasm` begins | sandbox_id, module_id, function, input_size |
| `wasm.invoke_completed` | `invoke_wasm` ends normally | sandbox_id, output_size, fuel_consumed |
| `wasm.invoke_failed` | `invoke_wasm` traps or exceeds limits | sandbox_id, termination_reason |
| `wasm.host_function_called` | A daemon host function is invoked from WASM | sandbox_id, function_name, granted_or_denied |

## Implementation plan

### Milestone 4.1 — Crate skeleton, types, and tmpfs-socket smoke test (2–3 days)

- Create `proxenos-sandbox` crate.
- Define `Sandbox`, `SandboxKind`, `SandboxSpec`, `ResourceLimits`, `Mount`, `EnvEntry`, `EnvValue`, `NetworkingMode`, `WasiFeatures`, `ExecCommand`, `ExecutionReport`, `Signal`, `TerminationReason`, `SandboxError`.
- Define the `SandboxRegistry`, `NativeSandboxBackend`, `WasmSandboxBackend`, `WasmRuntime`, `DaemonBridge` traits.
- Platform-conditional `cfg` gating: `NativeLinuxBackend` and `WasmtimeRuntime` always compile on Linux/macOS; `NativeMacOsVmBackend` on macOS.
- **Smoke test**: write a small standalone binary that creates a UDS on `/run/user/$UID/test.sock`, runs a child with `unshare -m` that bind-mounts that socket into a private mount namespace, verifies the child can `connect()` to the bind-mounted path. Confirm this works on kernel 5.15 (the lowest WSL2-stable kernel we intend to support). If it fails, fall back to `${state_dir}/sockets/daemon.sock` on a regular filesystem.

**Acceptance**: Crate compiles, types exist. Smoke test passes and informs the final daemon-socket path choice documented in Phase 1 and carried into Phase 4.

### Milestone 4.2 — Migration and store (2–3 days)

- Add migration 0005 exactly as specified, including the `ALTER`s to `sessions` and `audit_entries` for the sandbox FKs (via recreate-and-copy).
- Implement `SandboxStore` (internal) with CRUD for `sandboxes` and `wasm_modules`.
- Implement the in-memory `HashMap<HostPid, SandboxId>` and `HashMap<VsockCid, SandboxId>` for connection attribution; expose as `attribute_connection(pid)` and `attribute_connection_vsock(cid)`.

**Acceptance**: Round-trip sandboxes and modules through the store. Attribution maps correctly update on insert/terminate.

### Milestone 4.3 — Base image bundling (2 days)

- Produce `proxenos-base-image.tar.zst` containing a minimal Debian rootfs plus a statically-linked `proxenos-agent-entrypoint` binary.
- Embed the archive in `proxenos-sandbox` as a `const` byte slice via `include_bytes!`.
- At daemon startup: compare archive hash against `${state_dir}/base-image/.hash`; if mismatch, unpack fresh.
- Document the image build in `docs/build/base-image.md` (Dockerfile + `skopeo` export or equivalent; reproducible build required).

**Acceptance**: Daemon starts, unpacks base image, image is present with correct permissions.

### Milestone 4.4 — Native Linux backend (6–8 days)

- Implement `NativeLinuxBackend` using `libcontainer` from `youki`.
- `create`: build OCI runtime spec, handle credential injection via `Broker::use_handle_from_sandbox`, call into libcontainer, register PID in the attribution map.
- `exec_in`: connect to the sandbox's entrypoint over the daemon socket, send ExecRequest, stream I/O, collect report.
- `signal`, `destroy`: libcontainer APIs; ensure resource cleanup and attribution-map cleanup on all exit paths.
- Default seccomp profile: adapted from Docker's default, with Proxenos-specific tightening (deny `keyctl`, `add_key`, `request_key`, `bpf`, most namespace-manipulation syscalls, `ptrace` against other processes).
- Default landlock ruleset: filesystem restricted to the spec's mounts.
- `no-new-privileges` always set.
- User namespace mapping: UID 0 inside → daemon's UID outside. Idmapped mounts if kernel 5.12+.
- Networking: `NetworkingMode::None` and `NetworkingMode::DaemonOnly` implemented. `Host` returns `FeatureUnsupported` in v1 unless an explicit build-time feature flag is passed (not in Phase 4's default acceptance).
- Integration tests: create a sandbox, exec `echo hello`, assert output; create with memory limit, exec a memory-hog, assert termination with `MemoryLimitExceeded`; create with wall-time limit, exec a long sleep, assert termination with `WallClockExceeded`; verify seccomp blocks disallowed syscalls via a synthetic test tool.

**Acceptance**: All integration tests pass on Linux native and WSL2. Orphan reconciliation test passes: kill the daemon mid-sandbox, restart, confirm the sandbox is marked orphaned and its container is cleaned up.

### Milestone 4.5 — Apple Virtualization Framework backend (6–8 days, macOS-only)

- Implement `NativeMacOsVmBackend` using either the `vz` Rust crate or direct `objc2` bindings.
- Guest image: produce a minimal Debian image with the same `proxenos-agent-entrypoint`; embed in the daemon binary.
- vsock server running alongside the daemon's UDS listener; integrate with the attribution map.
- Resource limits: memory and CPU count directly; wall-clock via supervisor task; cpu_millicores rounding documented.
- Boot-time optimization: pre-spawn a pool of warm VMs (configurable, default 0 for v1) to amortize boot latency. Out of scope for Phase 4 acceptance but the architecture doesn't preclude it.
- Integration tests: same shape as Linux's, plus a vsock-specific connectivity test.

**Acceptance**: Integration tests pass on macOS. A new macOS sandbox is reachable from the daemon within 3 seconds of `create` returning. Orphan reconciliation works — kill daemon mid-VM, restart, VM is torn down.

### Milestone 4.6 — Wasmtime runtime and WASM sandbox backend (5–7 days)

- Implement `WasmtimeRuntime` against the `wasmtime` crate. One `wasmtime::Engine` is created at daemon startup; modules are compiled against it; instances live in per-sandbox `Store<StoreData>`.
- `load_module`: parse bytes, enumerate imports, verify against allowed set, persist to disk, insert `wasm_modules` row.
- `unload_module`: mark unloaded, refuse if any active sandbox references it.
- `instantiate`: create Store, configure fuel/epoch/memory limits, build WASI context from features, register host functions via Linker, instantiate module, return InstanceHandle.
- `invoke`: copy input via exported `alloc`, call function, copy output via exported `dealloc`. On fuel exhaustion or epoch trap, mark sandbox terminated with appropriate reason and audit.
- Host functions: `proxenos_syscall`, `proxenos_get_handle`, `proxenos_zero_and_free`, `proxenos_audit`. Each delegates to the `DaemonBridge` trait; capability checks happen in the bridge implementation.
- Epoch-bumping task: a tokio `interval` that ticks every 10ms and calls `engine.increment_epoch()`. Single task; modules opt in to epoch interruption per-Store.
- Integration tests: load a test module that computes SHA-256, invoke it, verify output; load a module that runs forever, invoke with fuel limit, verify `FuelExhausted`; invoke with epoch deadline, verify `Epoch`; invoke a module that calls `proxenos_syscall` for a FilesystemRead, verify the capability check path works; invoke a module that tries to import a function not in the allowed set, verify rejection at load time.

**Acceptance**: All WASM integration tests pass. The test module suite uses `wasm32-wasip1` targets; one test module uses `wasm32-wasip1-threads` to exercise the feature-flag gating.

### Milestone 4.7 — Registry and unified API (3–4 days)

- Implement `SandboxRegistryImpl` composing `SandboxStore`, the backend traits, `CapabilityEngine`, `AuditLog`.
- `create` routes to the appropriate backend based on `kind_requested` + host OS.
- `exec_in` / `invoke_wasm` route to the appropriate backend; `KindMismatch` error if wrong kind.
- Central supervisor task tracks all active sandboxes, handles watchdog timeouts, processes unexpected exits, triggers audit events.
- Startup reconciliation: scan `sandboxes` rows with `terminated_at = NULL`, attempt to connect to each via its backend_handle; clean up and mark terminated any that no longer exist or whose metadata is inconsistent.

**Acceptance**: Registry tests pass. Startup reconciliation handles three cases: sandbox process alive and healthy (keep); sandbox process dead (mark terminated + audit); sandbox process alive but metadata inconsistent (kill + mark terminated + audit).

> **Implementation note (4.7, as shipped — deliberate deviation).** The
> reconcile policy adopted is **orphan-all survivors**, not "keep healthy".
> A daemon restart leaves any surviving Linux container with a dead control
> channel, no supervisor task, and no wall-clock enforcement, and v1 has no
> control-channel re-attach — so a "kept" survivor is a container the daemon
> can never talk to, signal, or bound again. Reconcile therefore tears down
> **every** survivor (symmetric with the macOS AVF backend, which orphans all
> survivors because VMs never outlive the daemon). The three audit reasons
> map as: dead init PID → `pid_dead`; alive + libcontainer state loads →
> cgroup-scoped SIGKILL + `delete` → `daemon_restart`; alive + libcontainer
> state unreadable → best-effort cgroup-scoped `cgroup.kill` →
> `backend_unreachable`. Kills are always cgroup-scoped (never a raw
> `kill(pid)`), so a recycled PID owned by an unrelated process is never
> signalled — which is precisely the safety hole that made the "kill"
> wording above unsafe to take literally and was why 4.4 deferred this. The
> "keep-healthy" cgroup-membership classifier and its `metadata_inconsistent`
> reason were not built; that reason stays reserved for a future re-attach
> milestone.

### Milestone 4.8 — IPC and session attribution (2–3 days)

- Extend `proto/ipc.proto` with Phase 4 messages.
- Wire session handler for all 10 new request types.
- Integrate `SandboxRegistry::attribute_connection(pid)` into Phase 1's IPC listener: on accept, call into the registry, populate `PeerInfo.sandbox_id` on match.
- Integrate with `IdentityStore::open_session` so the resulting session row has `sandbox_id` populated.
- All audit events emitted from sandbox-attributed sessions carry `actor_sandbox`.
- Extend `proxenos-test-client` with `sandbox create`, `sandbox exec`, `sandbox destroy`, `sandbox list`, `wasm load`, `wasm invoke`, `wasm list` subcommands.

**Acceptance**: End-to-end: create a native sandbox, exec a command that opens an IPC connection to the daemon, verify the daemon's audit log shows `session.opened` with `actor_sandbox` populated.

> **Implementation note (revised by [ADR 0007](../decisions/0007-sandbox-session-authority-hardening.md); shipped):**
> The **session-attribution** half of this milestone is **superseded**. ADR
> 0007 D1 gives each sandbox a per-sandbox, control-channel-only listener, so a
> sandbox can no longer open a daemon session at all — there is no
> sandbox-attributed session to populate (`sessions.sandbox_id` /
> `PeerInfo.sandbox_id` / `actor_sandbox` stay `NULL` in v1, reserved for a v2
> reduced-authority sandbox-session design). Sandbox-originated *operations* are
> still attributed: the backend emits the `sandbox.*` audit events directly.
> So the original acceptance (an in-sandbox session with `actor_sandbox`
> populated) is intentionally not met; it is not a regression.
>
> What **shipped** in 4.8: the six host-facing RPCs at tags **40–45** (not all
> 10 — the four WASM RPCs at 46–49 are reserved, deferred to 4.6);
> `ExecCommandProto`/`ExecutionReportProto` + codec; `map_sandbox_error_to_wire`
> (no new wire codes); `SandboxLifecycle` seeded to owner (0.0.3, `SandboxExec`
> minted per-sandbox via `IssueCapability`); capability gating + ownership
> opacity in dispatch; `proxenos-test-client sandbox {create,exec,signal,
> destroy,list,get}`; a **hermetic** `tests/sandbox_e2e.rs` (the
> capability/error/ownership layer). The **full** `create → exec → destroy`
> lifecycle against a live container — including a command that opens an IPC
> connection — is deferred to 4.9 / the privileged x86_64 devbox (`create`
> needs cgroups, `exec` a completed control handshake).

### Milestone 4.9 — End-to-end test and flagship scenarios (3–4 days)

- Write `tests/sandbox_e2e.rs`:
  1. Create a native Linux sandbox with a bind-mounted read-only workspace and a credential-env-var.
  2. Exec a command inside that reads the workspace and the credential.
  3. Verify the command succeeds, the audit log shows `handle.used` with `calling_sandbox` populated.
  4. Try to escape: exec `touch /etc/passwd` — expect EACCES from landlock.
  5. Try to exceed memory: exec `python -c 'x = [0]*10**9'` — expect OOM and `MemoryLimitExceeded`.
  6. Destroy, verify cleanup.
- Write `tests/wasm_e2e.rs`:
  1. Load a test module (precompiled, shipped as a test fixture) that implements a hash-of-input function.
  2. Instantiate a WASM sandbox, invoke the function, verify output.
  3. Load a module that tries to infinite-loop; invoke with fuel limit; verify `FuelExhausted`.
  4. Load a module that calls `proxenos_get_handle` for a credential it doesn't have a capability to use; verify the daemon-side capability check denies and the module sees an error code.
- **Cross-platform test matrix**: both e2e files run on Linux native, Linux WSL2, macOS.

**Acceptance**: All e2e tests pass on the intended platforms. The landlock-escape test specifically fails gracefully with a clear audit trail.

### Milestone 4.10 — Documentation pass (2 days)

- `crates/proxenos-sandbox/README.md`: high-level overview.
- `docs/architecture/sandboxing.md`: the threat model, backend details, capability-attenuation patterns, hierarchical-orchestration implications.
- `docs/architecture/wasm.md`: module structure, host functions, WASI feature flags, Wasmtime-specific configuration.
- `docs/user/wasm-tool-authors.md`: how to write a WASM tool, the `proxenos-wasm-shim` crate, required exports, host function usage.
- Doc comments on every public item.

## Testing strategy

- **Unit tests** on all trait implementations, specifically the OCI spec generation for native, resource limit math, VM configuration.
- **Integration tests** per backend (see Milestones 4.4, 4.5, 4.6).
- **The flagship landlock-escape test** is mandatory: an unprivileged command inside a sandbox cannot write outside its allowed paths.
- **The flagship seccomp-deny test**: a command trying to use `keyctl` or `bpf` is blocked.
- **The WASM fuel and epoch tests** are mandatory acceptance gates for Milestone 4.6.
- **Credential-injection zeroization test**: inject a credential into a native sandbox, inspect daemon memory via a debug hook (test-only) before and after the spawn, confirm the secret is zeroed after spawn.
- **Multi-user schema test**: two users, each with sandboxes, confirm isolation.
- **Orphan reconciliation test** for each backend.
- **Cross-platform matrix** — every test runs on Linux-native, Linux-WSL2, macOS tiers. Tests that require kernel features not available on WSL2 are skipped with a clear message.

## Acceptance criteria for Phase 4

1. Phases 1–3 acceptance criteria still pass.
2. `cargo test --workspace` passes including all Phase 4 e2e tests on Linux-native, Linux-WSL2, and macOS.
3. `sandbox create` works for `SandboxKind::NativeLinux` on Linux and WSL2, for `SandboxKind::NativeMacOsVm` on macOS, and for `SandboxKind::WasmInstance` on all three.
4. `sandbox exec` works for native sandboxes; `wasm invoke` works for WASM sandboxes.
5. Resource limits enforce structurally: a memory-hog terminates with `MemoryLimitExceeded`; a sleep-longer-than-wall-time terminates with `WallClockExceeded`; an infinite-loop WASM terminates with `FuelExhausted` or `Epoch` per configuration.
6. The landlock and seccomp defaults block filesystem and syscall escapes in the native Linux backend.
7. Credential injection via `Broker::use_handle_from_sandbox` works; the secret zeroization test confirms hygiene.
8. Session attribution via peer credentials populates `sessions.sandbox_id` correctly; audit events from sandbox-originating sessions carry `actor_sandbox`.
9. Orphan reconciliation on startup handles both alive-but-stale and dead-but-recorded sandboxes.
10. The `WasmRuntime` trait is in place with `WasmtimeRuntime` as the v1 implementation; adding a Wasmer backend is a matter of writing a second `impl WasmRuntime` and a feature-flag gate.
11. `cargo clippy --workspace --all-targets -- -D warnings` is clean.

## Risks and open questions

- **`libcontainer` API stability.** `youki` is actively developed; its library API has not hit 1.0 as of writing. Pin to a specific commit hash (not a version range) and document the pin. Revisit on each `youki` minor release. If API churn becomes a maintenance burden, consider either contributing upstream stability or writing a thin in-house wrapper with only the surface we need (~a few thousand lines) — both are tractable fallbacks.
- **cgroup v2 availability.** On older WSL2 kernels, cgroup v2 is not the default and may not be mounted at the unified mount point libcontainer expects. `proxenos doctor` flags this on startup; remediation is a user-facing step to update WSL2 or their config. Document in the WSL setup guide.
- **Idmapped mount support.** Required for efficient uid mapping on kernel 5.12+. Falls back to user-namespace-only mapping on older kernels, which works but is slightly slower for mount setup. Document the preference.
- **macOS VM boot latency.** 1–2 seconds per sandbox start is visible in user-facing workflows. v1 accepts this. v2 considers a warm-VM pool (configurable size, N pre-booted VMs ready for use) to amortize. Architecture does not preclude.
- **VM image size.** The embedded macOS guest image adds to the daemon binary. A minimal Debian image is ~200MB uncompressed, ~80MB compressed with zstd. Acceptable for v1. A more aggressive minification (Alpine-based, stripped userland) could get this to <50MB; worth a follow-up.
- **Wasmtime fuel-metering overhead.** Fuel metering adds instrumentation to every WASM instruction, costing roughly 2x execution overhead. For security-critical WASM tools this is the right trade; for performance-critical ones, consider epoch-only (cheaper, coarser-grained) or unmetered (no protection, use only for internally-authored modules). Exposed as a per-module configuration flag.
- **WASI Preview 2 vs Preview 1 module compatibility.** v1 supports both, but the Preview 2 toolchain is less mature. Most user-authored WASM tools in 2026 are still Preview 1 plus extensions. Document and prefer P1 in templates.
- **The `proxenos-wasm-shim` crate** for WASM tool authors is a small but load-bearing ergonomic piece. If skipped or shipped late, third-party WASM tools are much harder to write. Schedule during Phase 4 even if it feels peripheral.
- **`proxenos-agent-entrypoint` bugs are sandbox-wide.** Any bug in the entrypoint binary affects every native sandbox. Treat as security-critical; review every change; no dynamic linking, no network-reachable code paths.
- **Networking for MCP servers (Phase 6 forward concern).** Some MCP servers run over HTTP; if `NetworkingMode::Host` is disallowed by default, how do they work? Answer: the daemon-side HTTP request syscall (Phase 5) handles outbound HTTP on behalf of the MCP server. The MCP server connects to the daemon over the IPC socket, uses the syscall API. This is a more constrained but more auditable path than host networking. Document in Phase 6's PRD.
- **Hierarchical orchestration v2 intersection.** A planner agent inside sandbox A delegating to an executor sandbox B requires the planner to have `SandboxLifecycle`, which v1 does not grant to task-bound sessions by default (the template exists but the planner's capabilities depend on how it was launched). Future policy work will define the hierarchical-orchestration capability attenuation pattern explicitly. Not blocking Phase 4.
- **WASM module verification bypass via bytecode mutation in storage.** The `wasm_modules` table records a hash of the module at load time; at instantiate time, the daemon re-reads from disk and re-verifies the hash. An attacker with filesystem access to `${state_dir}/wasm-modules/` could modify a module, but they would need to also modify the hash, which is stored in SQLite with the audit chain referencing it. The forensic trail would show the tampering. v1 accepts this; v2 could sign modules with an Ed25519 daemon key for harder tamper-evidence.

## What Phase 5 expects from Phase 4

- `SandboxRegistry` trait, fully functional.
- `SandboxKind::NativeLinux` or `::NativeMacOsVm` sandboxes can host an agent adapter subprocess (Claude Code as a child of `proxenos-agent-entrypoint`).
- The daemon socket is reachable from inside the sandbox at the standardized path.
- Credential injection works; adapters can receive API tokens without them ever entering adapter process memory outside of the specific exec.
- Resource limits and audit events flow through correctly.
- `sessions.sandbox_id` population is live; Phase 5's `current_trust` calculations have correct audit attribution.
- Task-bound capabilities work such that a task creating a sandbox for its agent adapter inherits the task's capabilities through the session the adapter opens.
