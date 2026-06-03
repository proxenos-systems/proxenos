# Phase 4 — Sandboxing substrate (substantially shipped)

> **Status:** 4.1–4.5e + 4.7 + 4.8 + 4.9 (Linux + macOS-AVF halves) shipped at HEAD, plus an AVF virtio-fs + writable-scratch intermediate milestone. 4.6 (Wasmtime backend, deferred) and 4.10 (close-out doc pass) remain. (This header is kept current; the body sections below predate 4.8/4.9 and get their full pass at 4.10 — see the "4.9" entry under "What remains" for the live-e2e detail.)
> **Source of truth:** `docs/foundation/phase-4-sandboxing-substrate.md` in the code repo (58k).
> **Crates introduced:** `proxenos-sandbox` (10,279 LOC, 26 source files, 7 test suites), `proxenos-agent-entrypoint` (866 LOC, Linux-only).

## What ships at HEAD

### 4.1–4.4: Native Linux backend (`fce954b` → `3414f28`)

libcontainer/youki-based Linux container backend. Pinned to `=0.6.0` with deliberate security-sensitive review process documented per CLAUDE.md.

- **`NativeLinuxBackend`** with `create`, `destroy`, `exec_in`, `signal`, `accept_control_handshake`, `reconcile_at_startup` methods.
- **OCI spec construction** (`oci_spec::build_spec`): rootfs (read-only), process (argv/env/no-new-privileges/empty capabilities), six namespaces (pid/mount/uts/ipc/cgroup/user — plus network unless `NetworkingMode::Host`), UID/GID single-id mappings (container 0 → daemon UID), standard mount set (/proc, /sys, /dev, /tmp), resource limits (memory/cpu quota in microseconds/pids), masked + readonly paths, rprivate rootfs propagation, daemon-socket bind-mount at `/run/proxenos/daemon.sock`.
- **Proxenos-tightened seccomp profile** (`backend::seccomp`): default action `SCMP_ACT_ERRNO(EPERM)`, allow-list of ~250 syscalls Proxenos considers safe, denied categories documented (kernel keyring via `keyctl`/`add_key`/`request_key`, eBPF, namespace manipulation, `ptrace`, kexec/init_module/swap/reboot, mount-namespace manipulation, io_uring). Architectures: x86_64 + aarch64. The list is intentionally flat (one allow rule with many `names` entries) for fast load.
- **Landlock RO+RW partitioning** applied from the entrypoint via `PROXENOS_LANDLOCK_RO_PATHS` and `PROXENOS_LANDLOCK_RW_PATHS` env vars (colon-separated). Verifies `PR_GET_NO_NEW_PRIVS` is set before applying. ABI v2.
- **Pidfd-based supervisor task** with `tokio::io::unix::AsyncFd`. Reads `/sys/fs/cgroup/proxenos/<id>/memory.events` to detect OOM-kill; `wall_time` enforced via `tokio::time::sleep` racing against pidfd readability. `TerminationReason` inference is observation-based (NOT exit-code-based — `libcontainer::with_detach(true)` reparents the init, so `waitid(P_PIDFD)` returns `ECHILD`).
- **Cgroup path:** `/proxenos/<sandbox_id>` (distinct from libcontainer's `:youki:<id>` default).
- **Sandbox control channel** (`backend::control_channel`): post-handshake length-prefixed prost protocol on the bind-mounted daemon socket. Owner-task drives `tokio::select!` between outbound mpsc and inbound `recv`. `exec_in` / `signal` push frames to the owner-task; `ExecOutput`/`ExitFrame` route to per-exec channels.
- **`proxenos-agent-entrypoint`** — static-pie musl binary (873 KB), runs as PID 1 inside the sandbox. Supports both transports via `discover_identity()`: env vars + UDS (Linux container path), `/proc/cmdline` tokens + AF_VSOCK (macOS AVF path). Cross-compiled via `cargo build --target aarch64-unknown-linux-musl` for the macOS guest.
- **Credential injection** — at Phase 4 close, resolution happened at create-time, and the resolved bytes flowed through `Broker::use_handle_from_sandbox` → `Zeroizing<String>` → non-Zeroizing `Vec<String>` → libcontainer's `oci_spec::Spec.process.env` → `config.json` on tmpfs (the documented v1 zeroization gap; `config.json` removed post-start to shrink the on-tmpfs window from sandbox-lifetime to microseconds). v1-prelim-housekeeping H.3 (2026-05-21) closed this gap by deferring resolution out of `create()` and onto a post-handshake `CredentialEnv` control-channel frame (tag 12 of `proto/sandbox_control.proto::SandboxControlFrame.body`); credentials no longer flow through the OCI spec or AVF kernel cmdline. See [`docs/future/0001-oci-spec-env-zeroization.md`](../future/0001-oci-spec-env-zeroization.md) for the closure write-up.
- **9 audit kinds:** `sandbox.{created, create_failed, exec_started, exec_completed, exec_failed, signal_sent, destroyed, unexpected_termination, orphan_reconciled}`. All reason strings append-only.
- **PID-based orphan reconciliation** at daemon startup. Walks `sandboxes` rows where `terminated_at IS NULL AND kind = 'native_linux'`, parses `backend_handle` as PID, checks `/proc/<pid>` existence; absent → marks `Orphaned` + cleans cgroup/bundle/container_root + emits `sandbox.orphan_reconciled` with reason `pid_dead`. Alive-but-stale reconciliation is deferred to 4.7.

### 4.5a–4.5e + HEAD fix: macOS AVF backend (`482a589` → `9b94706`)

Apple Virtualization Framework backend via `arcbox-vz = "=0.1.6"`. Apple Silicon only.

- **`NativeMacOsVmBackend`** with the same trait surface as `NativeLinuxBackend` (`create`, `destroy`, `exec_in`, `signal`, `accept_control_handshake`, `reconcile_at_startup`).
- **AVF VM lifecycle:** `VirtualMachineConfiguration` with `LinuxBootLoader` (kernel cmdline carries `proxenos.sandbox_id=`, `proxenos.nonce=`, `proxenos.transport=vsock`, `init=/sbin/proxenos-init` trampoline, env entries), `StorageDeviceConfiguration::disk_image` (read-only rootdisk), `SocketDeviceConfiguration` (virtio socket), `EntropyDeviceConfiguration`, `SerialPortConfiguration::virtio_console` (load-bearing for debugging — the vsock issue documented in the HEAD commit was discovered via this).
- **Per-VM `VZVirtioSocketListener`** installed on each running VM's socket device (architectural deviation from the original brief — see commit `f0cbfaa`'s body for the full rationale: codesigning the daemon does NOT enable a generic POSIX `bind()` on AF_VSOCK on macOS, which returns ENODEV). Vsock is per-VM on macOS, mediated by AVF; the host-side endpoint exists only as a `VZVirtioSocketListener`. Security note: per-VM listeners structurally guarantee cross-sandbox connection isolation at the AVF transport layer.
- **Embedded macOS guest image** (`proxenos-macos-guest.tar.zst`, ~64MB compressed; contains `vmlinuz` + `initrd.img` + `rootdisk.raw`). `include_bytes!` at build time; SHA-256 sentinel at `${state_dir}/macos-guest/.hash` triggers re-unpack on mismatch.
- **Multi-stage Containerfile** at `assets/macos-guest/Containerfile`: stage `rootfs` (production: trixie-slim + `linux-image-cloud-arm64` + `kmod` + the static-pie aarch64-musl entrypoint), stage `builder` (rootfs + e2fsprogs for `mkfs.ext4 -d`; never reaches the packaged image). Pinned to the same Debian snapshot digest as `assets/base-image/Containerfile` ("same userland in both backends" per PRD).
- **vsock kernel module trampoline** (`/sbin/proxenos-init`): `modprobe -q vsock` + `modprobe -q vmw_vsock_virtio_transport` before `exec`ing the entrypoint. Required because Debian's `linux-image-cloud-arm64` doesn't auto-load vsock modules.
- **VirtIO console** captures guest kernel boot + entrypoint stderr/stdout for observability. Each line emitted as `tracing::info!` tagged with `sandbox_id`. Load-bearing for diagnostics.
- **Vsock port 52000** is the sole daemon↔sandbox byte path on macOS. New host-mediated operations extend `proto/sandbox_control.proto::SandboxControlFrame.body` with new oneof tags rather than opening additional ports.
- **`backend_handle = vm_<cid>`** is the canonical AVF format (distinct from Linux's `backend_handle = "<pid>"`).
- Acceptance criterion met: vsock handshake completes ~440ms after `vm.start()` returns, comfortably under the PRD-mandated 3-second deadline.

## Normative invariants that landed

- **The Proxenos seccomp profile is allow-list, not deny-list.** Adding a syscall is security-sensitive; reviewers must verify the addition does not enable documented denied categories.
- **Proxenos's cgroup path is `/proxenos/<sandbox_id>`.** Distinct from libcontainer's default. Supervisor reads `/sys/fs/cgroup/proxenos/<id>/memory.events` to detect OOM.
- **`TerminationReason` inference is observation-based, NOT exit-code-based.** Init pid is reparented away from the daemon; `waitid(P_PIDFD)` returns `ECHILD`. `SandboxUnexpectedTerminationPayload.exit_code` is the documented sentinel `-1`.
- **`SandboxControlHello.nonce` is never persisted to disk.** In-memory `pending_nonces` table only; daemon restart forfeits pending nonces, reconciliation cleans up on next boot.
- **`reconcile_at_startup` orphans ALL Linux daemon-restart survivors (4.7 "orphan-all").** Dead PID → `pid_dead`; alive + `Container::load` ok → cgroup-scoped SIGKILL + `delete` → `daemon_restart`; alive + state unreadable → best-effort `cgroup.kill` → `backend_unreachable`. Always cgroup-scoped (never a raw `kill(pid)`). Symmetric with the macOS backend; deliberate deviation from the PRD's "keep healthy" (no v1 control-channel re-attach). `metadata_inconsistent` stays reserved.
- **The 9 `sandbox.*` audit kinds + their reason strings are append-only.**
- **Daemon runtime requires `libseccomp.so.2`.** Static link to `libseccomp` crate; CI installs `libseccomp-dev`; production hosts need the runtime package.
- **`libcontainer` and `libcgroups` pinned to exactly `=0.6.0`.** Bumping requires deliberate review of `libseccomp` feature spelling, `with_systemd` behavior, `with_detach` reparenting, container API, cgroup-path handling.
- **Vsock port 52000 is the sole daemon↔sandbox byte path on macOS.** Tags 8–11 reserved for the Phase 5 syscall dispatcher.
- **`vm_<cid>` is the canonical macOS `backend_handle` format.**
- **`proxenos.transport=vsock` is the canonical macOS-path cmdline token.** New transports extend the token's enum domain rather than introducing implicit-fallback inference.
- **macOS AVF backend requires Apple Silicon (`aarch64-apple-darwin`).** Intel macs operate with the AVF backend disabled.
- **`arcbox-vz` pinned to exactly `=0.1.6`.** Treat each bump as a security-sensitive review.
- **Embedded macOS guest image is hash-validated at unpack.** Mismatch → wipe + re-unpack. Empty archive → daemon starts with macOS AVF backend disabled and clear warn.

## What remains (Wasmtime + integration)

The Phase 4 PRD enumerates 10 milestones; 4.1–4.5e and 4.7 are shipped. Outstanding:

- **4.6 — Wasmtime WASM backend.** `wasm32-wasip1` / `wasm32-wasip2` modules in a Wasmtime engine with fuel metering, epoch interruption, memory limits, and curated WASI imports. The original v1 vision included this; the v1.0 platform-with-sandboxed-harnesses framing makes it less urgent because harnesses run in native containers/VMs, not WASM. **Decision pending:** ship 4.6 as part of v1.0 substrate completeness, or defer to v1.x / v3+ when WASM tool execution becomes a use case (likely v3+ agent-task work).
- **4.7 — Registry composition. ✅ SHIPPED.** `SandboxRegistryImpl` composes the host-OS native backend behind the `SandboxRegistry` trait (kind dispatch — `Wasm`/`invoke_wasm` → `FeatureUnsupported`; `KindMismatch`/`NotFound` exec/signal pre-check; `get`/`list`; peer attribution), threaded onto the kernel as `Kernel::sandbox_registry` ahead of its 4.8 IPC consumer. No `dyn` operations trait — the two backends are `cfg`-mutually-exclusive, so the registry holds the host backend behind a per-target type alias. Startup reconciliation became orphan-all (`daemon_restart` / `backend_unreachable`); the keep-healthy classifier and its `metadata_inconsistent` reason were not adopted (reason stays reserved).
- **4.8 — IPC RPCs. ✅ SHIPPED.** Host-facing sandbox-management RPCs `SandboxCreate` / `SandboxExec` / `SandboxDestroy` / `SandboxGet` / `SandboxList` at IPC tags 40–45 (WASM 46–49 reserved for 4.6), each capability-checked at dispatch. Per the ADR-0007 hardening, a sandbox's only daemon byte-path is a per-sandbox control-channel-only listener (no in-sandbox daemon session).
- **4.9 — Linux end-to-end + flagship security. ✅ SHIPPED (Linux half).** Two things landed. **(a) A live backend bring-up:** the native-Linux backend, previously "compiled + skipped" on unprivileged hosts, now RUNS rootless via the systemd user cgroup manager (ADR-0008 — rootless-by-default, root as auto-detected fallback; resolved `docs/future/0005`), so the full `native_linux.rs` backend suite (13 tests) exercises real containers. **(b) A daemon-tier live e2e** in `crates/proxenos-daemon/tests/sandbox_live_e2e.rs`, the only suite that drives the WHOLE stack — host IPC → dispatch → capability/credential wire → real container — across a real `proxd` process:
  - **happy path** (`create → exec → destroy`) reading a RO workspace mount and an injected credential by exact value (sha256 compare, never echoed) + `handle.used`/`calling_sandbox` audit + cleanup asserts;
  - **flagship security** — landlock-escape (`EACCES`, incl. the kernel-≥6.2 `truncate` proof), seccomp-deny (`EPERM`, `keyctl`), cgroup-OOM (64 MiB + `memhog`), wall-clock (`wall_clock_exceeded`), all exact-errno via the static-musl probe;
  - **multi-user isolation** against a real container (ownership opacity);
  - **daemon-restart orphan reconciliation** (SIGKILL `proxd` → restart → `reconcile_at_startup` reaps the survivor; row Orphaned, control dir wiped, init reaped, `sandbox.orphan_reconciled` audited);
  - **credential heap-scrub** (backend-tier, `native_linux.rs`): a deterministic proof that `create()` never invokes the broker (`use_count == 0`), so no plaintext is produced at create time;
  - **clone3 watch-item — closed:** a deliberate glibc-fork probe (`sh -c 'ls / | wc -l'`) confirms the Debian-trixie glibc/kernel tolerates the seccomp `clone3`→`EPERM` denial (`clone` is allowed); kept as a regression guard.

  Two production fixes fell out of the live e2e: the rootless youki-0.6.0 bring-up (7 fixes + landlock hardening) and a **credential-injection ordering fix** (`accept_control_handshake` now enqueues the `CredentialEnv` frame BEFORE exposing the control channel to `exec`, so an exec can't run with the env var unset). Deviations / follow-ups recorded in `docs/future/`: 0010 (youki cannot bind-mount the egress *socket* — `DnsAllowList` egress non-functional on 0.6.0), 0008 (destroy of a still-booting credential sandbox can wedge under high parallelism), 0009 (rootless systemd-user wedges under concurrent scope creation — live suites serialize container creation to mitigate). **Update:** the macOS-AVF live e2e shipped (`fdf489d` — `sandbox_live_e2e_macos.rs`, runtime-proving the credential-ordering fix on AVF), followed by an AVF virtio-fs mounts + writable-scratch intermediate milestone (`Bind`→virtio-fs share, `Tmpfs`→guest tmpfs, `DaemonSocket` skipped; RO enforced via `EROFS`, landlock deliberately not applied in-guest — see `docs/future/0011`). **Remaining for 4.10:** a degraded-host warn/ack + root-mode coverage pass (pre-release; `docs/release-engineering-followups.md`).
- **4.10 — Documentation pass + Phase 4 close-out.** Per-crate README, `docs/architecture/sandbox.md`, normative invariants update in CLAUDE.md, and a full refresh of the (pre-4.8) body sections of this summary.

## Substantial recommendation re: 4.6

Given the v1.0 platform-with-sandboxed-harnesses framing (ADR-0006), 4.6 is not on the critical path. The v1.0 product's sandbox value prop is satisfied by the native backends. **Recommendation:** sequence 4.7–4.10 (registry composition + IPC + e2e + docs) ahead of 4.6 (Wasmtime). 4.6 becomes v1.x or v3+ work. This preserves the substrate completeness story for v1.0 without doing 6–7 weeks of Wasmtime work that has no v1.0 consumer.

If you want to keep 4.6 in the v1.0 close-out, the case for it is: it completes the Phase 4 substrate cleanly, gives a useful escape hatch for harness extensions that don't want a full container, and reduces "this remains" tail in the docs. The case against: it doesn't unblock anything in v1.0 and is meaningful work.

## Testing

- 7 integration test files in `proxenos-sandbox/tests/` (2,416 lines):
  - `native_linux.rs` (1,036 lines): `create_destroy_round_trip`, `exec_in_echo_hello`, `signal_sent_audited`, `reconcile_recovers_orphaned_sandbox`, `credential_injection_writes_env`, `seccomp_blocks_keyctl`, `landlock_blocks_etc_write`, `memory_limit_terminates`, `wall_clock_terminates`.
  - `native_macos_vm.rs` (299 lines): AVF lifecycle including vsock handshake under 3s deadline.
  - `attribution.rs`, `base_image.rs`, `codec.rs`, `store.rs`.
- Standalone `seccomp-probe` test fixture for runtime security-boundary tests.
- Integration tests gated on a runtime probe (`should_skip`) checking kernel features (user namespaces, cgroup v2, usable rootfs) — clear "skipping" reason on failure, never silent skip.

## What this enables for v1.0

- **Sandboxed harness execution as the core v1.0 experience.** Per ADR-0006: harnesses run inside libcontainer (Linux) or AVF VMs (macOS). The daemon socket is bind-mounted in; credential brokerage and inference routing reach the sandbox through that socket.
- **macOS guest image extension for harnesses.** v1.0 extends `assets/macos-guest/Containerfile` to include Node.js so Claude Code, OpenCode, and Open WebUI run inside. Image size grows but stays under the PRD's 200MB ceiling.
- **Per-harness recipe sandbox specs.** The v1.0 harness recipes (`v1.0/phase-3-harness-recipes.md`) declare each harness's resource limits, network policy, mount set, and credential handles. The Mac app generates the right launcher invocation; the daemon's existing sandbox-create path executes it.

## What's *not* in Phase 4

- **WASM backend** (4.6, deferred per recommendation above).
- **Sandbox-IPC RPCs at tags 40–49** (4.8) — the 4.7 `SandboxRegistry` is composed and threaded onto the kernel, but nothing dispatches to it yet; the IPC surface for external sandbox management lands at 4.8.
- **The full close-out doc pass** (4.10).
