// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The request shapes a caller fills in to ask
//! [`SandboxRegistry::create`](crate::registry::SandboxRegistry::create)
//! for a new sandbox.
//!
//! All shapes are normative per
//! `docs/foundation/phase-4-sandboxing-substrate.md`. Field semantics map
//! directly to backend primitives (cgroup v2 limits, OCI mount
//! entries, WASI preopens) and the engine attenuation rules that
//! Phase 2 introduced.

use proxenos_capabilities::{CredentialOperation, NetworkPolicy};
use proxenos_types::{HandleId, WasmModuleId};
use std::path::PathBuf;
use std::time::Duration;

/// What the caller asks for at create-time, before the registry
/// resolves it to a concrete [`SandboxKind`](crate::SandboxKind).
///
/// `#[non_exhaustive]`: future request kinds (e.g., a hypothetical
/// `NativeLinux`-only request that bypasses the registry's
/// auto-selection) may land additively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SandboxKindRequest {
    /// Let the registry pick `NativeLinux` on Linux/WSL or
    /// `NativeMacOsVm` on macOS, based on host OS and available
    /// features.
    Native,
    /// Reserved for the WASM component host (`docs/future/0017`) — a sibling
    /// execution primitive sharing the management plane, not a process-trait
    /// backend; fails today without a Wasmtime build.
    Wasm,
    /// The separate-kernel isolation **floor** (byzantion/8.1, ADR
    /// 0023): "at least a separate kernel", not a specific VMM. Linux
    /// requires the Firecracker micro-VM tier (a typed refusal when
    /// the tier is absent — never a silent container downgrade);
    /// macOS/Windows resolve it identically to [`Native`] (the VM is
    /// already the only primitive there, so the floor is met).
    ///
    /// [`Native`]: SandboxKindRequest::Native
    NativeVm,
}

/// Hard caps the supervisor enforces over the sandbox's lifetime.
/// Per-field semantics map to cgroup v2 (Linux), the hypervisor's
/// resource ballooner (macOS VM), or Wasmtime engine config (WASM).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceLimits {
    /// Hard memory cap in bytes. cgroup `memory.max` /
    /// `vz_resource.memory` / `wasmtime::ResourceLimiter`.
    pub memory_bytes: u64,
    /// Millicores: 1000 = one full core. cgroup `cpu.max` /
    /// `vz_resource.cpu` (rounded up to integer cores).
    pub cpu_millicores: u32,
    /// Maximum number of tasks (kernel `pids.max`, which counts threads).
    /// The container tier applies it to the sandbox's cgroup; the
    /// Firecracker and macOS VM guests apply it to a cgroup around every
    /// exec (future/0195; advisory on macOS, where an exec is guest root
    /// with every capability, future/0011), and the Windows guest does not
    /// yet. `None` means
    /// no limit of our own (the parent cgroup's, or none in a VM guest).
    pub pids_max: Option<u32>,
    /// Wall-clock kill time. After this elapses since create, the
    /// supervisor sends SIGKILL (native) or stops the VM (macOS) or
    /// trips the Wasmtime epoch (WASM).
    pub wall_time: Duration,
    /// Wasmtime fuel budget. Inert for native kinds; the metering surface for
    /// the `docs/future/0017` component host. `None` disables fuel metering;
    /// non-`None` only valid when the request resolves to
    /// [`SandboxKind::WasmInstance`](crate::SandboxKind::WasmInstance).
    pub wasm_fuel: Option<u64>,
    /// Wasmtime epoch-deadline cooperative-interruption cadence in
    /// milliseconds. Inert for native kinds; the `docs/future/0017` component
    /// host's epoch-budget surface. WASM-only.
    pub wasm_epoch_deadline_ms: Option<u64>,
}

/// A single mount entry the supervisor injects into a native
/// sandbox at create-time. Native-only — WASM uses
/// [`WasiFeatures::preopened_dirs`] instead.
///
/// `#[non_exhaustive]`: a future `Volume { name: ... }` for managed
/// persistent volumes is anticipated.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mount {
    /// Bind-mount a host path into the sandbox. `readonly = true` is the
    /// recommended default. Each backend realizes `Bind` with its
    /// platform's share primitive (youki: OCI bind; AVF: virtio-fs; the
    /// FC/HCS 9p vehicles land across byzantion/phase-9) or refuses
    /// typed at create — never a silent drop (ADR 0026).
    Bind {
        /// Path in the host filesystem (must exist and be
        /// accessible to the daemon).
        host: PathBuf,
        /// Path inside the sandbox.
        guest: PathBuf,
        /// `true` mounts read-only (enforcement is per-backend: OCI
        /// `ro` + landlock, host-side share flags, or a typed refusal
        /// where the platform cannot enforce it — the ADR 0026 matrix).
        /// `false` is capability-gated (byzantion/9.11): the create
        /// core's required `SandboxLifecycle` grant claims
        /// `allow_writable_binds` iff the spec carries a writable
        /// `Bind`, so a cap attenuated to `false` refuses the create
        /// `permission_denied`.
        readonly: bool,
    },
    /// A tmpfs scoped to the container.
    Tmpfs {
        /// Mount point inside the container.
        guest: PathBuf,
        /// Maximum size in bytes the kernel allows the tmpfs to
        /// grow to.
        size_bytes: u64,
    },
    /// The daemon's IPC socket. Always read-write; the path inside
    /// the container is standardized at `/run/proxenos/daemon.sock`
    /// per the milestone-4.1 smoke-test outcome.
    DaemonSocket,
    /// The per-sandbox inference channel (v1.0/phase-7). The variant is
    /// the spec-level *directive* — "this sandbox gets a brokered
    /// inference channel" — not a literal mount: on native-Linux the
    /// daemon binds `inference.sock` inside the per-sandbox control dir
    /// (which the [`Mount::DaemonSocket`] directory bind already carries
    /// into the guest, the `egress.sock` precedent), so it surfaces at
    /// the standardized `/run/proxenos/inference.sock`; on AVF it gates
    /// the third per-VM vsock listener instead. Injected by
    /// `resolve_launch` iff the recipe targets `proxenos://broker` —
    /// platform plumbing, never recipe content.
    InferenceSocket,
    /// Per-sandbox brokered SSH-agent channel. The launch resolver supplies
    /// the directive; recipe_launch supplies a checked presence capability.
    /// A missing id is an unresolved launch, refused by sandbox creation.
    AgentSocket {
        /// Presence authority; rechecked on each agent request.
        capability_id: Option<proxenos_types::CapabilityId>,
        /// gortyn/4.3: the key-holding seat this door forwards to, a canonical
        /// device uuid. `None` = the local upstream (every pre-4.3 spec).
        /// Present together with `forward_capability_id` or the create refuses.
        forward_target_device_uuid: Option<String>,
        /// The tag-29 `AgentForward` capability authorizing that target;
        /// rechecked on each forwarded request, exactly as the presence one.
        forward_capability_id: Option<proxenos_types::CapabilityId>,
    },
    /// The recipe's harness image (release-readiness harness image): one
    /// file per recipe, attached as the guest's second writable block device
    /// and mounted ext4 by the guest entrypoint at `guest`. The backend
    /// creates or adopts, checks, locks and attaches the file; nothing on the
    /// host mounts or interprets its filesystem. Launch-established: only
    /// `resolve_launch` produces it and the spec decoder refuses it, so the
    /// raw create door cannot name one. It opens no host path the host reads,
    /// so it does not claim `allow_writable_binds`.
    HarnessImage {
        /// The image file: `<collection>/<recipe id>/harness_image`
        /// (`.vhdx` on HCS).
        image: PathBuf,
        /// Mount point inside the guest.
        guest: PathBuf,
    },
}

/// The logical size of a harness image: 8 GiB, sparse (allocated on write),
/// with no growth in the first build (`owed/release-readiness/t4/06`).
pub const HARNESS_IMAGE_BYTES: u64 = 8 << 30;

/// Whether macOS AVF realizes the harness role as the recipe's harness image
/// (release-readiness harness image, the AVF build). OFF: the operator's D3
/// ruling (2026-10-20) keeps AVF on its virtio-fs harness folder until a
/// dedicated security review, because no `arcbox-vz` version names the
/// image's format at attach (`VZDiskImageStorageDeviceAttachment` decides it
/// itself). The AVF backend's attach, lock pre-check and flushes are built
/// and live-tested against the backend directly; this switch is the ONE
/// place the product path turns them on — `launch_realization`'s macOS row
/// and the create core's platform door both read it.
pub const AVF_HARNESS_IMAGE: bool = false;

/// One environment variable injected into a native sandbox or a
/// WASI module's environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvEntry {
    /// Variable name as it appears to the sandboxed process.
    pub name: String,
    /// Where the value comes from.
    pub value: EnvValue,
}

/// Source of a single environment-variable value.
///
/// `#[non_exhaustive]`: future variants (e.g., a daemon-derived
/// expression) may land additively.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnvValue {
    /// Literal string. The audit trail records the verbatim value.
    Literal(String),
    /// Credential-derived. The supervisor calls
    /// `Broker::use_handle_from_sandbox` at spawn time to resolve
    /// the handle into a [`Secret`](proxenos_credentials::Secret),
    /// writes the value into the pre-exec env, and lets the secret
    /// drop (zeroize) before exec. The audit trail records only the
    /// `handle_id`, never the resolved bytes.
    Credential {
        /// The handle the supervisor resolves at spawn-time.
        handle_id: HandleId,
        /// Operation discriminant the broker re-validates against
        /// the handle's allowed operations.
        operation: CredentialOperation,
    },
}

/// Networking exposure for a native sandbox.
///
/// `#[non_exhaustive]`: future modes (e.g. v2 mesh-bound) may
/// extend. Reviewers should reject any new variant that widens
/// defaults silently.
///
/// `Copy` was dropped in v1.0/3.1 because [`DnsAllowList`]
/// carries a `Vec`. Callers that previously passed `NetworkingMode`
/// by value now pass by reference (matches the `Mount` / `EnvEntry`
/// precedent in `proxenos-sandbox`).
///
/// [`DnsAllowList`]: NetworkingMode::DnsAllowList
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NetworkingMode {
    /// No network access from inside the sandbox.
    None,
    /// Only the daemon's IPC socket. The default for agent
    /// sandboxes; the daemon mediates any outbound need via syscall
    /// dispatch instead of host network access.
    DaemonOnly,
    /// Full host networking. Requires the `SandboxLifecycle`
    /// capability to have been issued with the corresponding
    /// attenuation. Strongly discouraged.
    Host,
    /// Mediated egress to declared destinations via the daemon-side
    /// egress proxy (Linux UDS, macOS vsock). The carried
    /// [`NetworkPolicy`] is the authoritative allow list; the proxy
    /// re-checks the policy AND the authorizing
    /// [`proxenos_capabilities::CapabilityGrant::NetworkPolicy`] on
    /// every new connection. v1.0/phase-3.
    DnsAllowList(NetworkPolicy),
}

/// WASI feature opt-ins for a [`SandboxKind::WasmInstance`](crate::SandboxKind::WasmInstance).
/// All defaults are off; the caller must opt in explicitly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasiFeatures {
    /// Host-to-guest preopened directories (WASI `preopen`).
    /// `(host, guest)` pairs.
    pub preopened_dirs: Vec<(PathBuf, PathBuf)>,
    /// WASI environment variables, name/value pairs.
    pub env_vars: Vec<(String, String)>,
    /// Allow `wasi-threads`. Off by default.
    pub allow_wasi_threads: bool,
    /// Allow outbound sockets via the WASI sockets proposal. Off
    /// by default.
    pub allow_network: bool,
    /// Expose the sandbox-to-daemon host functions
    /// (`proxenos_syscall`, `proxenos_get_handle`, etc.). Off by
    /// default; required for any module that needs to call back
    /// into the daemon for credential resolution or audit
    /// emission.
    pub daemon_host_functions: bool,
}

/// A populated sandbox-creation request. Together with the
/// authorizing capability and the calling session it is the input
/// to [`SandboxRegistry::create`](crate::registry::SandboxRegistry::create).
#[derive(Debug, Clone)]
pub struct SandboxSpec {
    /// What kind of sandbox the caller wants. Resolved to a
    /// concrete [`SandboxKind`](crate::SandboxKind) by the
    /// registry.
    pub kind_requested: SandboxKindRequest,
    /// Hard caps to enforce over the sandbox's lifetime.
    pub limits: ResourceLimits,
    /// Native-only. Empty for WASM requests (the registry refuses every
    /// WASM create `FeatureUnsupported` today, mounts or not).
    pub mounts: Vec<Mount>,
    /// Native-only. Empty for WASM requests; WASI env goes through
    /// `wasi_features.env_vars` instead.
    pub env: Vec<EnvEntry>,
    /// Native-only.
    pub networking: NetworkingMode,
    /// WASM-only. The module that the spawned instance runs;
    /// matches a row in the `wasm_modules` table from milestone
    /// 4.2.
    pub wasm_module: Option<WasmModuleId>,
    /// WASM-only. Empty/default for native requests.
    pub wasi_features: WasiFeatures,
    /// Human-readable label for logs and audit. Not unique.
    pub label: String,
    /// Used to derive [`Sandbox::name`](crate::Sandbox::name)
    /// (typically suffixed with a generation counter).
    pub name_hint: String,
    /// SHA-256 of the canonical recipe descriptor at launch. Empty for legacy
    /// or direct creates. Only recipe_launch establishes this provenance.
    pub recipe_content_hash: String,
    /// The launching recipe's stable id (release-readiness T13, `future/0268`
    /// R-5): what the approval sheet looks the recipe up by. Empty for legacy
    /// or direct creates; only recipe_launch sets it, and the raw create door
    /// clears it with the hash.
    pub recipe_id: String,
}
