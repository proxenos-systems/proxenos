# proxenos-sandbox

Sandboxing substrate for Phase 4: native containers (Linux/WSL via
`youki`, macOS via Apple Virtualization Framework) and a WASM
runtime (Wasmtime) sharing one supervisor surface. Agents and tools
run inside sandboxes; the registry composes the backend that fits
the request kind.

> Defining property: **every sandbox is created against a
> `SandboxLifecycle` capability, attributed to a session, scoped to
> a user, and tracked in a forensic record from create to terminate
> (`Sandbox::termination_reason`)**.

This crate ships milestone 4.1: types and trait surfaces. No backend
implementations — those land in milestone 4.4 (Linux native), 4.5
(macOS VM), 4.6 (Wasmtime), and 4.7 (registry composition). The
architecture deep-dive lands in milestone 4.10 at
`docs/architecture/sandboxing.md`.

The PRD is the normative spec:
[`docs/foundation/phase-4-sandboxing-substrate.md`](../../docs/foundation/phase-4-sandboxing-substrate.md).

## What lives here

- `error.rs` — `SandboxError` (`#[non_exhaustive]`). Single error
  type returned by every trait surface in the crate. Wraps
  `CapabilityError`, `CredentialError`, `sqlx::Error` via `#[from]`.
  Wire-code mapping ships in milestone 4.8 as
  `map_sandbox_error_to_wire` in `proxenos-kernel::dispatch` (folds
  every variant onto the eight existing wire codes; no new codes).
- `sandbox.rs` — `Sandbox` (the persisted record), `SandboxKind`
  (the runtime-resolved discriminant: `NativeLinux`,
  `NativeMacOsVm`, `WasmInstance`), `TerminationReason`.
- `spec.rs` — request shapes consumed by `SandboxRegistry::create`:
  `SandboxSpec`, `SandboxKindRequest`, `ResourceLimits`, `Mount`,
  `EnvEntry`, `EnvValue`, `NetworkingMode`, `WasiFeatures`.
  `EnvValue::Credential` carries a `HandleId` so the supervisor can
  resolve the secret at spawn time via
  `Broker::use_handle_from_sandbox` and zeroize before exec.
- `exec.rs` — `ExecCommand` / `ExecutionReport` for one-shot
  `exec_in` invocations and the `Signal` enum used by `signal()`.
  Their prost wire forms (`ExecCommandProto` / `ExecutionReportProto`)
  and `codec::{encode,decode}_exec_command` /
  `{encode,decode}_execution_report` are added in 4.8 — they travel as
  the `command_payload` / `report_payload` bytes of the `SandboxExec`
  IPC RPC.
- `registry.rs` — `SandboxRegistry`, the `#[async_trait]` supervisor
  surface every kernel/dispatch caller reaches through.
- `registry_impl.rs` — `SandboxRegistryImpl` (milestone 4.7), the
  concrete `SandboxRegistry`. Composes the host-OS native backend
  (held behind a per-target type alias — the two backends are
  `cfg`-mutually-exclusive, so no `dyn` operations trait), the shared
  `SandboxStore`, and the shared `Attribution`. `create` resolves
  `SandboxKindRequest::Native` to the host backend and returns
  `FeatureUnsupported` for `Wasm` (and from `invoke_wasm`) until the
  4.6 WASM backend lands; `exec_in`/`signal` do a `KindMismatch`/
  `NotFound` pre-check before delegating; `get`/`list` project store
  records; `attribute_connection[_vsock]` consult the attribution
  maps. Gated to `any(target_os = "linux", target_os = "macos")`;
  the daemon threads it onto the kernel as `Kernel::sandbox_registry`
  (consumed by the 4.8 IPC RPCs). Startup reconciliation is NOT on
  this surface — the daemon calls the backend's `reconcile_at_startup`
  directly (orphan-all of daemon-restart survivors).
- `backend.rs` — `NativeSandboxBackend` and `WasmSandboxBackend` as
  marker traits. Method surfaces are deliberately empty in 4.1;
  finalized by their concrete implementers in 4.4 / 4.6.
- `wasm.rs` — `WasmRuntime` (full surface from PRD) plus the
  `DaemonBridge` marker and stub support types (`InstanceHandle`,
  `WasmError`, `RuntimeCapabilities`) referenced by the trait
  signature. The Wasmtime impl in 4.6 will widen `InstanceHandle`
  to a Wasmtime-specific shape.
- `src/bin/tmpfs_socket_smoke.rs` — milestone-4.1 kernel-feature
  probe (see "Smoke test" below).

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
   crate; their method surfaces stay empty until milestone 4.4 /
   4.6 introduces concrete implementers. Reviewers should reject
   speculative methods added to either trait ahead of a concrete
   need.
4. **`unsafe` justified per block.** Per the workspace README, this
   crate is on the unsafe-allow list (alongside `proxenos-ipc` and
   `proxenos-credentials`). Every `unsafe` block must carry a
   `// SAFETY:` comment that names the invariant being upheld;
   reviewers reject blocks without one.
5. **No new wire error codes.** When dispatch wiring lands in
   milestone 4.8, `SandboxError` variants must map to one of the
   eight existing codes (`unauthenticated`, `bad_request`,
   `session_expired`, `not_found`, `unavailable`, `internal`,
   `permission_denied`, `revoked`). Phase 4 adds zero codes.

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
