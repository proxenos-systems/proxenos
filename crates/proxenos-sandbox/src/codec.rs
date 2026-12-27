// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `prost` encode/decode for `SandboxSpec`, `ResourceLimits`, and
//! `WasiFeatures`, plus discriminant-string helpers for the
//! `sandboxes.kind` and `sandboxes.termination_reason` TEXT
//! columns.
//!
//! Tag numbers in `proto/sandbox.proto` are **append-only forever**
//! (per CLAUDE.md normative-invariant). The discriminant strings
//! emitted by `kind_str` / `termination_reason_str` are also
//! append-only — they appear in row data and audit payloads.
//!
//! Reuses [`proxenos_capabilities::cred_op_to_proto`] /
//! [`proto_to_cred_op`](proxenos_capabilities::proto_to_cred_op) so
//! the operation discriminants stay in lockstep across both crates.

use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecutionReport};
use crate::sandbox::{SandboxKind, TerminationReason};
use crate::spec::{
    EnvEntry, EnvValue, Mount, NetworkingMode, ResourceLimits, SandboxKindRequest, SandboxSpec,
    WasiFeatures,
};
use prost::Message;
use proxenos_proto::sandbox as proto;
use proxenos_types::{HandleId, WasmModuleId};
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

// =============================================================================
// Public encode/decode entry points
// =============================================================================

/// Encode a [`SandboxSpec`] to its prost wire form. A new row's
/// `sandboxes.spec_payload` gets this form without the literal environment
/// variables; an older row can still hold them.
pub fn encode_spec(spec: &SandboxSpec) -> Vec<u8> {
    spec_to_proto(spec).encode_to_vec()
}

/// Decode a [`SandboxSpec`] from its prost wire form.
pub fn decode_spec(bytes: &[u8]) -> Result<SandboxSpec, SandboxError> {
    let p = proto::SandboxSpecProto::decode(bytes)
        .map_err(|e| SandboxError::Backend(format!("decode SandboxSpec: {e}")))?;
    proto_to_spec(p)
}

/// Encode a [`ResourceLimits`] separately into `sandboxes.limits_payload`.
/// (Also embedded inside `spec_payload`; the schema duplicates for
/// cheap query-by-limit access without decoding the full spec.)
pub fn encode_limits(limits: &ResourceLimits) -> Vec<u8> {
    limits_to_proto(limits).encode_to_vec()
}

/// The prost bytes for the `sandboxes.network_policy_blob` column
/// (migration 0003): `Some` iff `networking` is `DnsAllowList`, `None`
/// otherwise. The egress proxy registers the policy in memory at create
/// time; this column is the durable copy for forensics and future
/// restart re-registration (v1.0/3.7).
pub fn encode_network_policy_blob(networking: &NetworkingMode) -> Option<Vec<u8>> {
    match networking {
        NetworkingMode::DnsAllowList(policy) => {
            Some(proxenos_capabilities::network_policy_to_proto(policy).encode_to_vec())
        }
        NetworkingMode::None | NetworkingMode::DaemonOnly | NetworkingMode::Host => None,
    }
}

/// Decode a [`ResourceLimits`] from `sandboxes.limits_payload`.
pub fn decode_limits(bytes: &[u8]) -> Result<ResourceLimits, SandboxError> {
    let p = proto::ResourceLimitsProto::decode(bytes)
        .map_err(|e| SandboxError::Backend(format!("decode ResourceLimits: {e}")))?;
    Ok(proto_to_limits(&p))
}

/// Encode an [`ExecCommand`] to the prost wire form carried by the
/// `SandboxExec` IPC RPC's `command_payload` (4.8).
pub fn encode_exec_command(command: &ExecCommand) -> Vec<u8> {
    exec_command_to_proto(command).encode_to_vec()
}

/// Decode an [`ExecCommand`] from a `SandboxExec` `command_payload`.
pub fn decode_exec_command(bytes: &[u8]) -> Result<ExecCommand, SandboxError> {
    let p = proto::ExecCommandProto::decode(bytes)
        .map_err(|e| SandboxError::Backend(format!("decode ExecCommand: {e}")))?;
    proto_to_exec_command(p)
}

/// Encode an [`ExecutionReport`] to the prost wire form carried by the
/// `SandboxExec` IPC RPC's `report_payload` (4.8).
pub fn encode_execution_report(report: &ExecutionReport) -> Vec<u8> {
    execution_report_to_proto(report).encode_to_vec()
}

/// Decode an [`ExecutionReport`] from a `SandboxExec` `report_payload`.
pub fn decode_execution_report(bytes: &[u8]) -> Result<ExecutionReport, SandboxError> {
    let p = proto::ExecutionReportProto::decode(bytes)
        .map_err(|e| SandboxError::Backend(format!("decode ExecutionReport: {e}")))?;
    proto_to_execution_report(p)
}

/// Encode a [`WasiFeatures`] to the prost wire form persisted in
/// `wasm_modules.features_payload`.
pub fn encode_features(features: &WasiFeatures) -> Vec<u8> {
    features_to_proto(features).encode_to_vec()
}

/// Decode a [`WasiFeatures`] from `wasm_modules.features_payload`.
pub fn decode_features(bytes: &[u8]) -> Result<WasiFeatures, SandboxError> {
    let p = proto::WasiFeaturesProto::decode(bytes)
        .map_err(|e| SandboxError::Backend(format!("decode WasiFeatures: {e}")))?;
    Ok(proto_to_features(p))
}

// =============================================================================
// Discriminant strings (TEXT columns)
// =============================================================================

/// Stable string representation of a [`SandboxKind`] for the
/// `sandboxes.kind` TEXT column. **Append-only**; the strings
/// appear in stored data and audit payloads.
pub fn kind_str(kind: SandboxKind) -> &'static str {
    // Inside the producing crate the compiler treats this match as
    // exhaustive even though `SandboxKind` is `#[non_exhaustive]`.
    // That's intentional: adding a new kind in a later milestone
    // must touch this match (and its `kind_from_str` partner) so
    // the discriminant strings stay append-only.
    match kind {
        SandboxKind::NativeLinux => "native_linux",
        SandboxKind::NativeLinuxVm => "native_linux_vm",
        SandboxKind::NativeMacOsVm => "native_macos_vm",
        SandboxKind::NativeWindowsVm => "native_windows_vm",
        SandboxKind::WasmInstance => "wasm_instance",
    }
}

/// Reverse of [`kind_str`]. Returns `None` for strings that no
/// shipped milestone has recorded.
pub fn kind_from_str(s: &str) -> Option<SandboxKind> {
    match s {
        "native_linux" => Some(SandboxKind::NativeLinux),
        "native_linux_vm" => Some(SandboxKind::NativeLinuxVm),
        "native_macos_vm" => Some(SandboxKind::NativeMacOsVm),
        "native_windows_vm" => Some(SandboxKind::NativeWindowsVm),
        "wasm_instance" => Some(SandboxKind::WasmInstance),
        _ => None,
    }
}

/// Stable string discriminant of a [`SandboxKindRequest`] for the
/// `spec_kind` field of `sandbox.create_failed` audit payloads.
/// **Append-only**, like [`kind_str`] — the strings appear in audit
/// BLOBs. Exhaustive within the producing crate on purpose: a new
/// request variant must touch this match.
pub fn kind_request_str(k: SandboxKindRequest) -> &'static str {
    match k {
        SandboxKindRequest::Native => "native",
        SandboxKindRequest::Wasm => "wasm",
        SandboxKindRequest::NativeVm => "native_vm",
    }
}

/// Encode a [`TerminationReason`] to its TEXT-column form for
/// `sandboxes.termination_reason`. The variants without payload
/// produce a bare discriminant; `Killed { signal }` and
/// `BackendError(String)` produce `"killed:<n>"` and
/// `"backend_error:<msg>"` respectively. **Append-only**.
pub fn termination_reason_str(reason: &TerminationReason) -> String {
    // Exhaustive within the producing crate (see `kind_str`); adding
    // a new variant must extend this match and its string-decode
    // partner in lockstep.
    match reason {
        TerminationReason::Graceful => "graceful".into(),
        TerminationReason::Killed { signal } => format!("killed:{signal}"),
        TerminationReason::MemoryLimitExceeded => "memory_limit_exceeded".into(),
        TerminationReason::CpuLimitExceeded => "cpu_limit_exceeded".into(),
        TerminationReason::WallClockExceeded => "wall_clock_exceeded".into(),
        TerminationReason::FuelExhausted => "fuel_exhausted".into(),
        TerminationReason::Epoch => "epoch".into(),
        TerminationReason::BackendError(msg) => format!("backend_error:{msg}"),
        TerminationReason::DaemonShutdown => "daemon_shutdown".into(),
        TerminationReason::Orphaned => "orphaned".into(),
    }
}

/// Reverse of [`termination_reason_str`].
pub fn termination_reason_from_str(s: &str) -> Option<TerminationReason> {
    match s {
        "graceful" => Some(TerminationReason::Graceful),
        "memory_limit_exceeded" => Some(TerminationReason::MemoryLimitExceeded),
        "cpu_limit_exceeded" => Some(TerminationReason::CpuLimitExceeded),
        "wall_clock_exceeded" => Some(TerminationReason::WallClockExceeded),
        "fuel_exhausted" => Some(TerminationReason::FuelExhausted),
        "epoch" => Some(TerminationReason::Epoch),
        "daemon_shutdown" => Some(TerminationReason::DaemonShutdown),
        "orphaned" => Some(TerminationReason::Orphaned),
        other => other
            .strip_prefix("killed:")
            .and_then(|rest| rest.parse::<i32>().ok())
            .map(|signal| TerminationReason::Killed { signal })
            .or_else(|| {
                other
                    .strip_prefix("backend_error:")
                    .map(|msg| TerminationReason::BackendError(msg.to_string()))
            }),
    }
}

// =============================================================================
// Internal proto <-> Rust converters
// =============================================================================

fn spec_to_proto(spec: &SandboxSpec) -> proto::SandboxSpecProto {
    let (networking_tag, policy) = networking_to_proto(&spec.networking);
    proto::SandboxSpecProto {
        kind_requested: kind_request_to_proto(spec.kind_requested) as i32,
        limits: Some(limits_to_proto(&spec.limits)),
        mounts: spec.mounts.iter().map(mount_to_proto).collect(),
        env: spec.env.iter().map(env_entry_to_proto).collect(),
        networking: networking_tag as i32,
        wasm_module_id: spec
            .wasm_module
            .map(|id| id.0.to_string())
            .unwrap_or_default(),
        wasi_features: Some(features_to_proto(&spec.wasi_features)),
        label: spec.label.clone(),
        recipe_content_hash: spec.recipe_content_hash.clone(),
        recipe_id: spec.recipe_id.clone(),
        name_hint: spec.name_hint.clone(),
        policy,
    }
}

fn proto_to_spec(p: proto::SandboxSpecProto) -> Result<SandboxSpec, SandboxError> {
    let kind_requested = proto_to_kind_request(p.kind_requested);
    let limits = match p.limits {
        Some(l) => proto_to_limits(&l),
        None => return Err(SandboxError::Backend("SandboxSpec.limits missing".into())),
    };
    let mounts = p
        .mounts
        .into_iter()
        .map(proto_to_mount)
        .collect::<Result<Vec<_>, _>>()?;
    let env = p
        .env
        .into_iter()
        .map(proto_to_env_entry)
        .collect::<Result<Vec<_>, _>>()?;
    let networking = proto_to_networking(p.networking, p.policy)?;
    let wasm_module = if p.wasm_module_id.is_empty() {
        None
    } else {
        Some(WasmModuleId(parse_uuid(
            &p.wasm_module_id,
            "wasm_module_id",
        )?))
    };
    let wasi_features = match p.wasi_features {
        Some(f) => proto_to_features(f),
        None => WasiFeatures {
            preopened_dirs: Vec::new(),
            env_vars: Vec::new(),
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
    };
    Ok(SandboxSpec {
        kind_requested,
        limits,
        mounts,
        env,
        networking,
        wasm_module,
        wasi_features,
        label: p.label,
        recipe_content_hash: p.recipe_content_hash,
        recipe_id: p.recipe_id,
        name_hint: p.name_hint,
    })
}

/// Convert a [`ResourceLimits`] to its wire message. `pub` since
/// v1.0/phase-4: the `proxenos-recipes` codec embeds the SAME
/// `ResourceLimitsProto` inside `HarnessRecipeProto` (so recipe limits and
/// sandbox-spec limits can never drift) — the
/// [`proxenos_capabilities::network_policy_to_proto`] cross-crate-reuse
/// precedent.
pub fn limits_to_proto(l: &ResourceLimits) -> proto::ResourceLimitsProto {
    proto::ResourceLimitsProto {
        memory_bytes: l.memory_bytes,
        cpu_millicores: l.cpu_millicores,
        pids_max: l.pids_max.unwrap_or(0),
        wall_time_ms: u64::try_from(l.wall_time.as_millis()).unwrap_or(u64::MAX),
        wasm_fuel: l.wasm_fuel.unwrap_or(0),
        wasm_epoch_deadline_ms: l.wasm_epoch_deadline_ms.unwrap_or(0),
    }
}

/// Reverse of [`limits_to_proto`] (`0 = unset` maps back to `None`).
/// `pub` since v1.0/phase-4 — see [`limits_to_proto`].
pub fn proto_to_limits(p: &proto::ResourceLimitsProto) -> ResourceLimits {
    ResourceLimits {
        memory_bytes: p.memory_bytes,
        cpu_millicores: p.cpu_millicores,
        pids_max: if p.pids_max == 0 {
            None
        } else {
            Some(p.pids_max)
        },
        wall_time: Duration::from_millis(p.wall_time_ms),
        wasm_fuel: if p.wasm_fuel == 0 {
            None
        } else {
            Some(p.wasm_fuel)
        },
        wasm_epoch_deadline_ms: if p.wasm_epoch_deadline_ms == 0 {
            None
        } else {
            Some(p.wasm_epoch_deadline_ms)
        },
    }
}

/// Convert a [`SandboxKindRequest`] to its wire enum. `pub` since
/// v1.0/phase-4 (the `proxenos-recipes` codec reuses the enum) — keeping
/// the conversion here means a future kind variant updates encode/decode
/// in its owning crate, where the match is exhaustive.
pub fn kind_request_to_proto(k: SandboxKindRequest) -> proto::SandboxKindRequestProto {
    use proto::SandboxKindRequestProto as P;
    match k {
        SandboxKindRequest::Native => P::SandboxKindRequestNative,
        SandboxKindRequest::Wasm => P::SandboxKindRequestWasm,
        SandboxKindRequest::NativeVm => P::SandboxKindRequestNativeVm,
    }
}

/// Reverse of [`kind_request_to_proto`] — the one decode rule for this enum
/// everywhere it appears (sandbox specs and recipes alike). UNSPECIFIED is
/// the platform's own sandbox, per the sandbox.proto comment: `Native` on
/// Linux, `NativeVm` on macOS and Windows. `pub` since v1.0/phase-4 — see
/// [`kind_request_to_proto`].
pub fn proto_to_kind_request(i: i32) -> SandboxKindRequest {
    kind_request_on(i, cfg!(target_os = "linux"))
}

/// [`proto_to_kind_request`] with the platform as an argument, so both
/// platforms' rows run on every lane.
fn kind_request_on(i: i32, linux: bool) -> SandboxKindRequest {
    use proto::SandboxKindRequestProto as P;
    match P::try_from(i) {
        Ok(P::SandboxKindRequestWasm) => SandboxKindRequest::Wasm,
        Ok(P::SandboxKindRequestNativeVm) => SandboxKindRequest::NativeVm,
        Ok(P::SandboxKindRequestUnspecified) if !linux => SandboxKindRequest::NativeVm,
        // NATIVE, and a value this build does not know: never read as the VM
        // the caller did not name, so off Linux it is refused at create.
        _ => SandboxKindRequest::Native,
    }
}

/// Encode the networking mode and (for `DnsAllowList`) the sidecar
/// policy. The two pieces travel together on the wire — the enum
/// tag lives in `SandboxSpecProto.networking` and the policy in
/// `SandboxSpecProto.policy` (tag 10, added in v1.0/3.1).
fn networking_to_proto(
    n: &NetworkingMode,
) -> (
    proto::NetworkingModeProto,
    Option<proxenos_proto::capabilities::NetworkPolicyProto>,
) {
    use proto::NetworkingModeProto as P;
    match n {
        NetworkingMode::None => (P::NetworkingModeNone, None),
        NetworkingMode::DaemonOnly => (P::NetworkingModeDaemonOnly, None),
        NetworkingMode::Host => (P::NetworkingModeHost, None),
        NetworkingMode::DnsAllowList(policy) => (
            P::NetworkingModeDnsAllowList,
            Some(proxenos_capabilities::network_policy_to_proto(policy)),
        ),
    }
}

/// Decode the (mode, policy) pair. Rejects mismatches:
/// - `DnsAllowList` without a sidecar policy.
/// - Non-`DnsAllowList` with a sidecar policy present.
///
/// UNSPECIFIED + NONE both map to `NetworkingMode::None`, preserving
/// the existing decode behavior for older callers.
fn proto_to_networking(
    i: i32,
    policy: Option<proxenos_proto::capabilities::NetworkPolicyProto>,
) -> Result<NetworkingMode, SandboxError> {
    use proto::NetworkingModeProto as P;
    let mode = P::try_from(i).unwrap_or(P::NetworkingModeUnspecified);
    match mode {
        P::NetworkingModeDnsAllowList => {
            let policy = policy.ok_or_else(|| {
                SandboxError::Backend(
                    "NETWORKING_MODE_DNS_ALLOW_LIST decoded without sidecar policy".into(),
                )
            })?;
            let policy = proxenos_capabilities::proto_to_network_policy(policy)
                .map_err(|e| SandboxError::Backend(format!("decode NetworkPolicy: {e}")))?;
            Ok(NetworkingMode::DnsAllowList(policy))
        }
        other if policy.is_some() => Err(SandboxError::Backend(format!(
            "{other:?} decoded with unexpected sidecar policy"
        ))),
        P::NetworkingModeDaemonOnly => Ok(NetworkingMode::DaemonOnly),
        P::NetworkingModeHost => Ok(NetworkingMode::Host),
        // UNSPECIFIED and NONE both decode to NetworkingMode::None.
        P::NetworkingModeUnspecified | P::NetworkingModeNone => Ok(NetworkingMode::None),
    }
}

fn mount_to_proto(m: &Mount) -> proto::MountProto {
    use proto::mount_proto::Mount as M;
    let inner = match m {
        Mount::Bind {
            host,
            guest,
            readonly,
        } => M::Bind(proto::BindMountProto {
            host: host.to_string_lossy().into_owned(),
            guest: guest.to_string_lossy().into_owned(),
            readonly: *readonly,
        }),
        Mount::Tmpfs { guest, size_bytes } => M::Tmpfs(proto::TmpfsMountProto {
            guest: guest.to_string_lossy().into_owned(),
            size_bytes: *size_bytes,
        }),
        Mount::DaemonSocket => M::DaemonSocket(proto::DaemonSocketMountProto {}),
        Mount::InferenceSocket => M::InferenceSocket(proto::InferenceSocketMountProto {}),
        Mount::AgentSocket {
            capability_id,
            forward_target_device_uuid,
            forward_capability_id,
        } => M::AgentSocket(proto::AgentSocketMountProto {
            capability_id: capability_id.map(|id| id.0.to_string()).unwrap_or_default(),
            forward_target_device_uuid: forward_target_device_uuid.clone().unwrap_or_default(),
            forward_capability_id: forward_capability_id
                .map(|id| id.0.to_string())
                .unwrap_or_default(),
        }),
        Mount::HarnessImage { image, guest } => M::HarnessImage(proto::HarnessImageMountProto {
            image: image.to_string_lossy().into_owned(),
            guest: guest.to_string_lossy().into_owned(),
        }),
    };
    proto::MountProto { mount: Some(inner) }
}

/// Map a spec's mounts to the audit mount records carried by
/// `sandbox.created` (byzantion/9.1, ADR 0026 decision 7).
///
/// `bind_realization` names the calling backend's `Bind` vehicle
/// (`"bind"` | `"virtiofs"` | `"9p"` — the realization strings are
/// append-only); `Tmpfs` always records `"tmpfs"`, `HarnessImage` always
/// `"image"` (release-readiness harness image; `host_path` the image file).
/// `DaemonSocket`/`InferenceSocket`/`AgentSocket` are channels, not
/// filesystem mounts — skipped (so are the gortyn/3.2 ssh_config and
/// known_hosts files, which are config riding the control-directory
/// bind, not workspace). `role` stays empty here: roles exist only at
/// the recipe layer, so `recipe.launched` fills them.
pub fn mount_records(
    mounts: &[Mount],
    bind_realization: &str,
) -> Vec<proxenos_proto::audit::MountRecordProto> {
    mounts
        .iter()
        .filter_map(|m| match m {
            Mount::Bind {
                host,
                guest,
                readonly,
            } => Some(proxenos_proto::audit::MountRecordProto {
                guest_path: guest.to_string_lossy().into_owned(),
                host_path: host.to_string_lossy().into_owned(),
                read_write: !readonly,
                realization: bind_realization.to_string(),
                role: String::new(),
            }),
            Mount::Tmpfs { guest, .. } => Some(proxenos_proto::audit::MountRecordProto {
                guest_path: guest.to_string_lossy().into_owned(),
                host_path: String::new(),
                read_write: true,
                realization: "tmpfs".to_string(),
                role: String::new(),
            }),
            Mount::HarnessImage { image, guest } => Some(proxenos_proto::audit::MountRecordProto {
                guest_path: guest.to_string_lossy().into_owned(),
                host_path: image.to_string_lossy().into_owned(),
                read_write: true,
                realization: "image".to_string(),
                role: String::new(),
            }),
            Mount::DaemonSocket | Mount::InferenceSocket | Mount::AgentSocket { .. } => None,
        })
        .collect()
}

/// The maximum number of host `Bind` shares a native-Windows HCS sandbox serves
/// (parity with the Firecracker tier's `MAX_P9_SHARES`; the phase-9 "no more than
/// 4 shares per sandbox" invariant). (byzantion/9.7)
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const MAX_PLAN9_SHARES: usize = 4;

/// One resolved native-Windows Plan9 share: what the backend sends to the helper with
/// the start. `aname` is the generated 9p `aname` (== the share's `AccessName` == the
/// token's aname); `host` is the shared directory. (byzantion/9.7)
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) struct Plan9SharePlan {
    pub aname: String,
    pub host: PathBuf,
    pub readonly: bool,
}

/// The word that makes the guest mount only after proxd's answer to its hello (owed
/// release-readiness/t6/03): Windows adds the shares once the UVM runs, so a guest that
/// mounts at boot can come before them. The entrypoint's `mounts_after_ready` reads it.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const MOUNTS_AFTER_READY_TOKEN: &str = "proxenos.mounts=after-ready";

/// Translate a native-Windows sandbox's mounts into (a) the kernel cmdline tokens
/// the guest entrypoint parses and (b) the Plan9 shares that the helper adds to the
/// running compute system. `Tmpfs` -> a `proxenos.tmpfs.<n>` token; a writable/ro
/// `Bind` -> a `proxenos.mount9p.<i>=<port>:<aname>:<guest>:<ro|rw>` token (all
/// shares mux on `plan9_port`, distinguished by the generated `proxenos_mount_<i>`
/// aname) plus a [`Plan9SharePlan`], and with any share [`MOUNTS_AFTER_READY_TOKEN`]
/// once, first; the daemon-socket / inference channels are not filesystem mounts and
/// emit nothing.
///
/// More than [`MAX_PLAN9_SHARES`] `Bind`s is a typed refusal, returned before the
/// caller touches HCS (so no compute system is created). The guest mountpoint may
/// contain `:` (a Windows drive letter on the shared arm) — the entrypoint peels
/// the mode off the right, so the token stays unambiguous.
///
/// Pure + platform-neutral (string grammar + a count), so its unit tests run on
/// every CI lane; the sole caller is the `cfg(windows)` backend, which passes
/// `proxenos_hcs::PLAN9_PORT` (the single authority for 564). (byzantion/9.7)
/// The one text both Windows doors answer a `Mount::AgentSocket` with — the
/// registry pre-gate (`registry_impl::agent_socket_refused_by_platform`)
/// and [`translate_windows_mounts`]. Pinned verbatim by the codec and
/// registry tables (gortyn/3.3 P3-30d/e).
pub(crate) const WINDOWS_AGENT_SOCKET_REFUSAL: &str =
    "SSH-agent brokering is not available on the Windows backend";

/// The guest node of the HCS harness image: the backend attaches it at SCSI
/// controller 0 LUN 1, behind the LUN-0 rootdisk (`/dev/sda`), so the guest
/// enumerates it second (release-readiness harness image, measured on
/// mjolnir 2026-10-20).
pub(crate) const HCS_HARNESS_IMAGE_DEVICE: &str = "/dev/sdb";

/// A `HarnessImage` becomes `proxenos.disk.0=/dev/sdb:<guest>:<old|new:…>`
/// from `image`, the format decision the backend made while it created or
/// adopted and locked the file: `Some(None)` = adopt, `Some(Some(f))` =
/// format with `f`. A spec image with no `image` (nothing opened), or a
/// second image, is refused typed.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn translate_windows_mounts(
    mounts: &[Mount],
    plan9_port: u32,
    image: Option<Option<&crate::backend::harness_image::ImageFormat>>,
) -> Result<(Vec<String>, Vec<Plan9SharePlan>), SandboxError> {
    let mut tokens = Vec::new();
    let mut shares = Vec::new();
    let mut tmpfs_n = 0usize;
    let mut images = 0usize;
    for m in mounts {
        match m {
            Mount::Bind {
                host,
                guest,
                readonly,
            } => {
                let i = shares.len();
                if i >= MAX_PLAN9_SHARES {
                    return Err(SandboxError::FeatureUnsupported(format!(
                        "the native-Windows HCS tier serves at most {MAX_PLAN9_SHARES} \
                         host Bind shares per sandbox (byzantion/9.7); the spec has more"
                    )));
                }
                let aname = format!("proxenos_mount_{i}");
                let mode = if *readonly { "ro" } else { "rw" };
                tokens.push(format!(
                    "proxenos.mount9p.{i}={plan9_port}:{aname}:{}:{mode}",
                    guest.display()
                ));
                shares.push(Plan9SharePlan {
                    aname,
                    host: host.clone(),
                    readonly: *readonly,
                });
            }
            Mount::Tmpfs { guest, size_bytes } => {
                tokens.push(format!(
                    "proxenos.tmpfs.{tmpfs_n}={}:{size_bytes}",
                    guest.display()
                ));
                tmpfs_n += 1;
            }
            // gortyn/3.3: HCS keeps its refusal (the registry pre-gate is the
            // earlier door with the same text; this one stands as the
            // translator's own answer). The guest half would be free — the
            // same entrypoint, and hv_sock presents the AF_VSOCK ABI — but the
            // host half needs an HvSocket service GUID + SDDL in the helper's
            // creation document, an accept loop, AND the daemon's upstream
            // client on a Windows named pipe: a phase of its own.
            Mount::AgentSocket { .. } => {
                return Err(SandboxError::FeatureUnsupported(
                    WINDOWS_AGENT_SOCKET_REFUSAL.into(),
                ));
            }
            Mount::HarnessImage { guest, .. } => {
                // ONE image per sandbox: the backend opens, locks and attaches
                // exactly one LUN-1 disk.
                let (Some(format), 0) = (image, images) else {
                    return Err(SandboxError::InvalidSpec(
                        "an HCS sandbox attaches exactly one harness image, opened and \
                         locked before its token"
                            .into(),
                    ));
                };
                tokens.push(crate::backend::harness_image::disk_token(
                    0,
                    HCS_HARNESS_IMAGE_DEVICE,
                    guest,
                    format,
                ));
                images += 1;
            }
            Mount::DaemonSocket | Mount::InferenceSocket => {}
        }
    }
    if !shares.is_empty() {
        tokens.insert(0, MOUNTS_AFTER_READY_TOKEN.to_owned());
    }
    Ok((tokens, shares))
}

fn proto_to_mount(p: proto::MountProto) -> Result<Mount, SandboxError> {
    use proto::mount_proto::Mount as M;
    match p.mount {
        Some(M::Bind(b)) => Ok(Mount::Bind {
            host: PathBuf::from(b.host),
            guest: PathBuf::from(b.guest),
            readonly: b.readonly,
        }),
        Some(M::Tmpfs(t)) => Ok(Mount::Tmpfs {
            guest: PathBuf::from(t.guest),
            size_bytes: t.size_bytes,
        }),
        Some(M::DaemonSocket(_)) => Ok(Mount::DaemonSocket),
        Some(M::InferenceSocket(_)) => Ok(Mount::InferenceSocket),
        Some(M::AgentSocket(agent)) => Ok(Mount::AgentSocket {
            capability_id: if agent.capability_id.is_empty() {
                None
            } else {
                Some(proxenos_types::CapabilityId(
                    uuid::Uuid::parse_str(&agent.capability_id).map_err(|_| {
                        SandboxError::Backend("agent capability id is not a UUID".into())
                    })?,
                ))
            },
            forward_target_device_uuid: if agent.forward_target_device_uuid.is_empty() {
                None
            } else {
                // Validated, never rewritten (P4-33b, `sandbox.proto`'s "a
                // canonical device uuid"): any spelling other than the
                // canonical hyphenated lower-case one is REFUSED. The create
                // gate compares the tag-29 capability's canonical target
                // against exactly this string, so a rewrite here would admit
                // an upper-case, braced, urn or simple spelling that recipe
                // `validate` refuses. Nothing persisted re-enters this
                // decoder: the store reads `spec_payload` at the proto level.
                match uuid::Uuid::parse_str(&agent.forward_target_device_uuid) {
                    Ok(u) if u.to_string() == agent.forward_target_device_uuid => {
                        Some(agent.forward_target_device_uuid)
                    }
                    Ok(_) => {
                        return Err(SandboxError::Backend(
                            "agent forward target is not a canonical UUID".into(),
                        ));
                    }
                    Err(_) => {
                        return Err(SandboxError::Backend(
                            "agent forward target is not a UUID".into(),
                        ));
                    }
                }
            },
            forward_capability_id: if agent.forward_capability_id.is_empty() {
                None
            } else {
                Some(proxenos_types::CapabilityId(
                    uuid::Uuid::parse_str(&agent.forward_capability_id).map_err(|_| {
                        SandboxError::Backend("agent forward capability id is not a UUID".into())
                    })?,
                ))
            },
        }),
        // Launch-established (the proto's tag-6 comment): a decoded spec is
        // a raw caller's, and a raw caller cannot attach a host FILE as a
        // writable block device. Refusing here, not at one door, means no
        // future decode path can admit one.
        Some(M::HarnessImage(_)) => Err(SandboxError::Backend(
            "a harness image is launch-established: only a recipe launch attaches one".into(),
        )),
        None => Err(SandboxError::Backend("MountProto.mount missing".into())),
    }
}

fn env_entry_to_proto(e: &EnvEntry) -> proto::EnvEntryProto {
    proto::EnvEntryProto {
        name: e.name.clone(),
        value: Some(env_value_to_proto(&e.value)),
    }
}

fn proto_to_env_entry(p: proto::EnvEntryProto) -> Result<EnvEntry, SandboxError> {
    let value = match p.value {
        Some(v) => proto_to_env_value(v)?,
        None => return Err(SandboxError::Backend("EnvEntry.value missing".into())),
    };
    Ok(EnvEntry {
        name: p.name,
        value,
    })
}

fn env_value_to_proto(v: &EnvValue) -> proto::EnvValueProto {
    use proto::env_value_proto::Value as V;
    let inner = match v {
        EnvValue::Literal(s) => V::Literal(s.clone()),
        EnvValue::Credential {
            handle_id,
            operation,
        } => V::Credential(proto::EnvCredentialProto {
            handle_id: handle_id.0.to_string(),
            operation: Some(proxenos_capabilities::cred_op_to_proto(operation)),
        }),
    };
    proto::EnvValueProto { value: Some(inner) }
}

fn proto_to_env_value(p: proto::EnvValueProto) -> Result<EnvValue, SandboxError> {
    use proto::env_value_proto::Value as V;
    match p.value {
        Some(V::Literal(s)) => Ok(EnvValue::Literal(s)),
        Some(V::Credential(c)) => {
            let handle_id = HandleId(parse_uuid(&c.handle_id, "EnvCredential.handle_id")?);
            let operation = match c.operation {
                Some(op) => proxenos_capabilities::proto_to_cred_op(op).map_err(|e| {
                    SandboxError::Backend(format!("decode EnvCredential.operation: {e}"))
                })?,
                None => {
                    return Err(SandboxError::Backend(
                        "EnvCredential.operation missing".into(),
                    ));
                }
            };
            Ok(EnvValue::Credential {
                handle_id,
                operation,
            })
        }
        None => Err(SandboxError::Backend("EnvValue.value missing".into())),
    }
}

fn exec_command_to_proto(c: &ExecCommand) -> proto::ExecCommandProto {
    proto::ExecCommandProto {
        argv: c.argv.clone(),
        env: c.env.iter().map(env_entry_to_proto).collect(),
        cwd: c
            .cwd
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        stdin: c.stdin.clone().unwrap_or_default(),
        has_stdin: c.stdin.is_some(),
        capture_stdout: c.capture_stdout,
        capture_stderr: c.capture_stderr,
        wall_time_ms: u64::try_from(c.wall_time.as_millis()).unwrap_or(u64::MAX),
    }
}

fn proto_to_exec_command(p: proto::ExecCommandProto) -> Result<ExecCommand, SandboxError> {
    let env = p
        .env
        .into_iter()
        .map(proto_to_env_entry)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ExecCommand {
        argv: p.argv,
        env,
        cwd: if p.cwd.is_empty() {
            None
        } else {
            Some(PathBuf::from(p.cwd))
        },
        stdin: if p.has_stdin { Some(p.stdin) } else { None },
        capture_stdout: p.capture_stdout,
        capture_stderr: p.capture_stderr,
        wall_time: Duration::from_millis(p.wall_time_ms),
    })
}

fn execution_report_to_proto(r: &ExecutionReport) -> proto::ExecutionReportProto {
    proto::ExecutionReportProto {
        exit_code: r.exit_code.unwrap_or(0),
        has_exit_code: r.exit_code.is_some(),
        termination_reason: r
            .termination
            .as_ref()
            .map(termination_reason_str)
            .unwrap_or_default(),
        stdout: r.stdout.clone().unwrap_or_default(),
        has_stdout: r.stdout.is_some(),
        stderr: r.stderr.clone().unwrap_or_default(),
        has_stderr: r.stderr.is_some(),
        wall_time_elapsed_ms: u64::try_from(r.wall_time_elapsed.as_millis()).unwrap_or(u64::MAX),
        peak_memory_bytes: r.peak_memory_bytes,
        stdout_left_out_bytes: r.stdout_left_out,
        stderr_left_out_bytes: r.stderr_left_out,
    }
}

fn proto_to_execution_report(
    p: proto::ExecutionReportProto,
) -> Result<ExecutionReport, SandboxError> {
    let termination = if p.termination_reason.is_empty() {
        None
    } else {
        Some(
            termination_reason_from_str(&p.termination_reason).ok_or_else(|| {
                SandboxError::Backend(format!(
                    "unknown termination_reason: {}",
                    p.termination_reason
                ))
            })?,
        )
    };
    Ok(ExecutionReport {
        exit_code: if p.has_exit_code {
            Some(p.exit_code)
        } else {
            None
        },
        termination,
        stdout: if p.has_stdout { Some(p.stdout) } else { None },
        stdout_left_out: p.stdout_left_out_bytes,
        stderr: if p.has_stderr { Some(p.stderr) } else { None },
        stderr_left_out: p.stderr_left_out_bytes,
        wall_time_elapsed: Duration::from_millis(p.wall_time_elapsed_ms),
        peak_memory_bytes: p.peak_memory_bytes,
    })
}

fn features_to_proto(f: &WasiFeatures) -> proto::WasiFeaturesProto {
    proto::WasiFeaturesProto {
        preopened_dirs: f
            .preopened_dirs
            .iter()
            .map(|(host, guest)| proto::PreopenedDirProto {
                host: host.to_string_lossy().into_owned(),
                guest: guest.to_string_lossy().into_owned(),
            })
            .collect(),
        env_vars: f
            .env_vars
            .iter()
            .map(|(k, v)| proto::EnvVarProto {
                key: k.clone(),
                value: v.clone(),
            })
            .collect(),
        allow_wasi_threads: f.allow_wasi_threads,
        allow_network: f.allow_network,
        daemon_host_functions: f.daemon_host_functions,
    }
}

fn proto_to_features(p: proto::WasiFeaturesProto) -> WasiFeatures {
    WasiFeatures {
        preopened_dirs: p
            .preopened_dirs
            .into_iter()
            .map(|d| (PathBuf::from(d.host), PathBuf::from(d.guest)))
            .collect(),
        env_vars: p
            .env_vars
            .into_iter()
            .map(|kv| (kv.key, kv.value))
            .collect(),
        allow_wasi_threads: p.allow_wasi_threads,
        allow_network: p.allow_network,
        daemon_host_functions: p.daemon_host_functions,
    }
}

fn parse_uuid(s: &str, ctx: &'static str) -> Result<Uuid, SandboxError> {
    Uuid::parse_str(s).map_err(|_| SandboxError::Backend(format!("malformed UUID in {ctx}: {s}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// owed/release-readiness/t7/13: a request that names no kind is the
    /// platform's own sandbox; NATIVE and an unknown value stay `Native` on
    /// both, which off Linux is a refusal.
    #[test]
    fn a_kind_left_out_decodes_to_the_platforms_own_sandbox() {
        use SandboxKindRequest::{Native, NativeVm, Wasm};
        for (wire, on_linux, elsewhere) in [
            (0, Native, NativeVm),
            (1, Native, Native),
            (2, Wasm, Wasm),
            (3, NativeVm, NativeVm),
            (99, Native, Native),
        ] {
            assert_eq!(kind_request_on(wire, true), on_linux, "{wire} on Linux");
            assert_eq!(kind_request_on(wire, false), elsewhere, "{wire} elsewhere");
        }
    }
    use crate::spec::EnvValue;

    #[test]
    fn mount_records_maps_binds_and_tmpfs_and_skips_channels() {
        let mounts = vec![
            Mount::Bind {
                host: PathBuf::from("/home/op/project"),
                guest: PathBuf::from("/workspace"),
                readonly: false,
            },
            Mount::Bind {
                host: PathBuf::from("/home/op/ref"),
                guest: PathBuf::from("/ref"),
                readonly: true,
            },
            Mount::Tmpfs {
                guest: PathBuf::from("/scratch"),
                size_bytes: 1 << 30,
            },
            Mount::DaemonSocket,
            Mount::InferenceSocket,
            Mount::AgentSocket {
                capability_id: Some(proxenos_types::CapabilityId(uuid::Uuid::new_v4())),
                forward_target_device_uuid: None,
                forward_capability_id: None,
            },
        ];
        let records = mount_records(&mounts, "virtiofs");
        assert_eq!(records.len(), 3, "channels are never recorded as mounts");
        assert_eq!(records[0].guest_path, "/workspace");
        assert_eq!(records[0].host_path, "/home/op/project");
        assert!(records[0].read_write);
        assert_eq!(records[0].realization, "virtiofs");
        assert!(records[0].role.is_empty());
        assert!(!records[1].read_write);
        assert_eq!(records[2].guest_path, "/scratch");
        assert_eq!(records[2].host_path, "");
        assert!(records[2].read_write);
        assert_eq!(records[2].realization, "tmpfs");
    }

    /// release-readiness harness image: the image records realization
    /// `image`, its host path the image file, read-write.
    #[test]
    fn mount_records_maps_the_harness_image() {
        let records = mount_records(
            &[Mount::HarnessImage {
                image: PathBuf::from("/c/rid/harness_image"),
                guest: PathBuf::from("/harness"),
            }],
            "9p",
        );
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].guest_path, "/harness");
        assert_eq!(records[0].host_path, "/c/rid/harness_image");
        assert!(records[0].read_write);
        assert_eq!(records[0].realization, "image");
    }

    /// The persisted spec carries the image (tag 6), and the decoder — the
    /// raw create door's only way in — refuses it: a raw caller can never
    /// attach a host file as a writable block device.
    #[test]
    fn a_harness_image_encodes_for_persistence_but_never_decodes() {
        let mount = Mount::HarnessImage {
            image: PathBuf::from("/c/rid/harness_image"),
            guest: PathBuf::from("/harness"),
        };
        let wire = mount_to_proto(&mount);
        assert!(matches!(
            &wire.mount,
            Some(proto::mount_proto::Mount::HarnessImage(p))
                if p.image == "/c/rid/harness_image" && p.guest == "/harness"
        ));
        let err = proto_to_mount(wire).unwrap_err();
        assert!(
            matches!(&err, SandboxError::Backend(m) if m.contains("launch-established")),
            "got {err:?}"
        );
    }

    #[test]
    fn translate_windows_mounts_emits_tokens_and_share_plans() {
        let mounts = vec![
            Mount::Bind {
                host: PathBuf::from(r"C:\host\ws"),
                guest: PathBuf::from("/workspace"),
                readonly: false,
            },
            Mount::Bind {
                host: PathBuf::from(r"C:\host\ref"),
                guest: PathBuf::from("/ref"),
                readonly: true,
            },
            Mount::Tmpfs {
                guest: PathBuf::from("/scratch"),
                size_bytes: 67_108_864,
            },
            Mount::DaemonSocket,
            Mount::InferenceSocket,
        ];
        let (tokens, shares) = translate_windows_mounts(&mounts, 564, None).unwrap();

        // The 9p shares self-index; tmpfs has its own counter; channels emit nothing.
        assert_eq!(
            tokens,
            vec![
                "proxenos.mounts=after-ready".to_string(),
                "proxenos.mount9p.0=564:proxenos_mount_0:/workspace:rw".to_string(),
                "proxenos.mount9p.1=564:proxenos_mount_1:/ref:ro".to_string(),
                "proxenos.tmpfs.0=/scratch:67108864".to_string(),
            ]
        );
        assert_eq!(shares.len(), 2);
        assert_eq!(shares[0].aname, "proxenos_mount_0");
        assert_eq!(shares[0].host, PathBuf::from(r"C:\host\ws"));
        assert!(!shares[0].readonly);
        assert_eq!(shares[1].aname, "proxenos_mount_1");
        assert_eq!(shares[1].host, PathBuf::from(r"C:\host\ref"));
        assert!(shares[1].readonly);
    }

    #[test]
    fn translate_windows_mounts_same_host_dir_twice_gets_distinct_anames() {
        // The 9.8 A3 matrix binds ONE host dir at two guest paths (the second
        // attach — the pre-baked /harness — is the metadata round-trip
        // oracle); each Bind must stay its own share with its own aname — a
        // dedup by host path would collapse the second attach onto the first.
        let mounts = vec![
            Mount::Bind {
                host: PathBuf::from(r"C:\host\ws"),
                guest: PathBuf::from("/workspace"),
                readonly: false,
            },
            Mount::Bind {
                host: PathBuf::from(r"C:\host\ws"),
                guest: PathBuf::from("/harness"),
                readonly: false,
            },
        ];
        let (tokens, shares) = translate_windows_mounts(&mounts, 564, None).unwrap();
        assert_eq!(
            tokens,
            vec![
                "proxenos.mounts=after-ready".to_string(),
                "proxenos.mount9p.0=564:proxenos_mount_0:/workspace:rw".to_string(),
                "proxenos.mount9p.1=564:proxenos_mount_1:/harness:rw".to_string(),
            ]
        );
        assert_eq!(shares.len(), 2);
        assert_eq!(shares[0].aname, "proxenos_mount_0");
        assert_eq!(shares[1].aname, "proxenos_mount_1");
        assert_eq!(shares[0].host, shares[1].host);
    }

    #[test]
    fn translate_windows_mounts_keeps_a_colon_in_the_guest_path() {
        // The translator's grammar tolerates a ':' in the guest path: the
        // entrypoint peels the mode off the right (`rsplit_once`), so the token
        // stays parseable. The create door refuses such a path before it gets
        // here (`check_guest_mount_path`: ':' splits the Landlock lists), so
        // this pins the token grammar alone, as defence in depth.
        let mounts = vec![Mount::Bind {
            host: PathBuf::from(r"C:\host\ws"),
            guest: PathBuf::from("/mnt/c:data"),
            readonly: false,
        }];
        let (tokens, _shares) = translate_windows_mounts(&mounts, 564, None).unwrap();
        assert_eq!(
            tokens,
            vec![
                "proxenos.mounts=after-ready".to_string(),
                "proxenos.mount9p.0=564:proxenos_mount_0:/mnt/c:data:rw".to_string(),
            ]
        );
    }

    /// gortyn/3.3 P3-30d: the Windows translator's `AgentSocket` refusal,
    /// pinned to its exact text (unpinned before this; the registry
    /// pre-gate answers with the same constant). Every lane — the
    /// translator is platform-neutral.
    #[test]
    fn translate_windows_mounts_refuses_the_agent_socket_directive_verbatim() {
        assert_eq!(
            WINDOWS_AGENT_SOCKET_REFUSAL,
            "SSH-agent brokering is not available on the Windows backend"
        );
        let mounts = vec![
            Mount::DaemonSocket,
            Mount::AgentSocket {
                capability_id: Some(proxenos_types::CapabilityId(uuid::Uuid::nil())),
                forward_target_device_uuid: None,
                forward_capability_id: None,
            },
        ];
        match translate_windows_mounts(&mounts, 564, None) {
            Err(SandboxError::FeatureUnsupported(text)) => {
                assert_eq!(text, WINDOWS_AGENT_SOCKET_REFUSAL);
            }
            Err(other) => panic!("expected the typed refusal, got {other:?}"),
            Ok(_) => panic!("expected the typed refusal, got an admission"),
        }
        // An unresolved directive is refused the same way — the platform
        // answers before the capability is looked at.
        let unresolved = vec![Mount::AgentSocket {
            capability_id: None,
            forward_target_device_uuid: None,
            forward_capability_id: None,
        }];
        assert!(matches!(
            translate_windows_mounts(&unresolved, 564, None),
            Err(SandboxError::FeatureUnsupported(text)) if text == WINDOWS_AGENT_SOCKET_REFUSAL
        ));
        // gortyn/4.3 (decision 13): a FORWARDING directive is refused the same
        // way and under the same text. The HCS sandbox tier has no per-sandbox
        // agent door, and a forwarding mount needs one, so forwarding buys no
        // way past this refusal (the seat itself dials and serves the tenant
        // since gortyn/8.1-8.3).
        let forwarding = vec![Mount::AgentSocket {
            capability_id: Some(proxenos_types::CapabilityId(uuid::Uuid::nil())),
            forward_target_device_uuid: Some("6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b".into()),
            forward_capability_id: Some(proxenos_types::CapabilityId(uuid::Uuid::nil())),
        }];
        assert!(matches!(
            translate_windows_mounts(&forwarding, 564, None),
            Err(SandboxError::FeatureUnsupported(text)) if text == WINDOWS_AGENT_SOCKET_REFUSAL
        ));
    }

    /// Release-readiness harness image: the image's token names `/dev/sdb`
    /// (LUN 1) with the backend's format decision, beside the workspace
    /// share; a second image, or an image the backend did not open, is
    /// refused typed. Every lane — the translator is platform-neutral.
    #[test]
    fn translate_windows_mounts_emits_the_harness_image_token() {
        let image = Mount::HarnessImage {
            image: PathBuf::from(r"C:\c\id\harness_image.vhdx"),
            guest: PathBuf::from("/harness"),
        };
        let mounts = vec![
            Mount::Bind {
                host: PathBuf::from(r"C:\host\ws"),
                guest: PathBuf::from("/workspace"),
                readonly: false,
            },
            image.clone(),
        ];
        let (tokens, shares) = translate_windows_mounts(&mounts, 564, Some(None)).unwrap();
        assert_eq!(
            tokens,
            vec![
                "proxenos.mounts=after-ready".to_string(),
                "proxenos.mount9p.0=564:proxenos_mount_0:/workspace:rw".to_string(),
                "proxenos.disk.0=/dev/sdb:/harness:old".to_string(),
            ]
        );
        assert_eq!(shares.len(), 1, "the image is a disk, never a Plan9 share");

        let format = crate::backend::harness_image::ImageFormat {
            fs_uuid: uuid::Uuid::from_u128(1),
            hash_seed: uuid::Uuid::from_u128(2),
        };
        let (tokens, _) =
            translate_windows_mounts(std::slice::from_ref(&image), 564, Some(Some(&format)))
                .unwrap();
        assert_eq!(
            tokens,
            vec![
                "proxenos.disk.0=/dev/sdb:/harness:new:00000000-0000-0000-0000-000000000001:\
                 00000000-0000-0000-0000-000000000002"
                    .to_string()
            ]
        );

        for (mounts, opened) in [
            (vec![image.clone()], None),
            (vec![image.clone(), image.clone()], Some(None)),
        ] {
            assert!(
                matches!(
                    translate_windows_mounts(&mounts, 564, opened),
                    Err(SandboxError::InvalidSpec(m)) if m.contains("exactly one harness image")
                ),
                "{mounts:?}"
            );
        }
    }

    #[test]
    fn translate_windows_mounts_refuses_more_than_max_shares() {
        // MAX_PLAN9_SHARES + 1 writable Binds -> typed refusal, before any HCS call.
        let mounts: Vec<Mount> = (0..=MAX_PLAN9_SHARES)
            .map(|n| Mount::Bind {
                host: PathBuf::from(format!(r"C:\host\{n}")),
                guest: PathBuf::from(format!("/ws{n}")),
                readonly: false,
            })
            .collect();
        assert!(matches!(
            translate_windows_mounts(&mounts, 564, None),
            Err(SandboxError::FeatureUnsupported(_))
        ));
    }

    #[test]
    fn exec_command_round_trips_with_all_fields() {
        let cmd = ExecCommand {
            argv: vec!["/bin/echo".into(), "hello".into()],
            env: vec![EnvEntry {
                name: "FOO".into(),
                value: EnvValue::Literal("bar".into()),
            }],
            cwd: Some(PathBuf::from("/harness")),
            stdin: Some(b"input".to_vec()),
            capture_stdout: true,
            capture_stderr: false,
            wall_time: Duration::from_millis(12_345),
        };
        let decoded = decode_exec_command(&encode_exec_command(&cmd)).expect("decode");
        assert_eq!(decoded.argv, cmd.argv);
        assert_eq!(decoded.env.len(), 1);
        assert_eq!(decoded.env[0].name, "FOO");
        assert_eq!(decoded.cwd, cmd.cwd);
        assert_eq!(decoded.stdin, cmd.stdin);
        assert!(decoded.capture_stdout);
        assert!(!decoded.capture_stderr);
        assert_eq!(decoded.wall_time, Duration::from_millis(12_345));
    }

    #[test]
    fn exec_command_distinguishes_empty_stdin_from_absent() {
        let absent = ExecCommand {
            argv: vec!["x".into()],
            env: vec![],
            cwd: None,
            stdin: None,
            capture_stdout: false,
            capture_stderr: false,
            wall_time: Duration::ZERO,
        };
        let empty = ExecCommand {
            stdin: Some(Vec::new()),
            ..absent.clone()
        };
        assert_eq!(
            decode_exec_command(&encode_exec_command(&absent))
                .unwrap()
                .stdin,
            None
        );
        assert_eq!(
            decode_exec_command(&encode_exec_command(&empty))
                .unwrap()
                .stdin,
            Some(Vec::new())
        );
    }

    #[test]
    fn execution_report_round_trips_exited_normally() {
        let report = ExecutionReport {
            exit_code: Some(0),
            termination: None,
            stdout: Some(b"out".to_vec()),
            stdout_left_out: Some(5),
            stderr: Some(Vec::new()),
            stderr_left_out: Some(0),
            wall_time_elapsed: Duration::from_millis(7),
            peak_memory_bytes: 4096,
        };
        let decoded = decode_execution_report(&encode_execution_report(&report)).expect("decode");
        assert_eq!(decoded.exit_code, Some(0));
        assert_eq!(decoded.termination, None);
        assert_eq!(decoded.stdout, Some(b"out".to_vec()));
        assert_eq!(decoded.stderr, Some(Vec::new()));
        // Whole (0) and "cannot say" (absent, below) stay two answers.
        assert_eq!(decoded.stdout_left_out, Some(5));
        assert_eq!(decoded.stderr_left_out, Some(0));
        assert_eq!(decoded.wall_time_elapsed, Duration::from_millis(7));
        assert_eq!(decoded.peak_memory_bytes, 4096);
    }

    #[test]
    fn execution_report_round_trips_killed_by_wall_clock() {
        let report = ExecutionReport {
            exit_code: None,
            termination: Some(TerminationReason::WallClockExceeded),
            stdout: None,
            stdout_left_out: None,
            stderr: None,
            stderr_left_out: None,
            wall_time_elapsed: Duration::from_secs(30),
            peak_memory_bytes: 0,
        };
        let decoded = decode_execution_report(&encode_execution_report(&report)).expect("decode");
        assert_eq!(decoded.exit_code, None);
        assert_eq!(
            decoded.termination,
            Some(TerminationReason::WallClockExceeded)
        );
        assert_eq!(decoded.stdout, None);
        assert_eq!(decoded.stderr, None);
        assert_eq!(decoded.stdout_left_out, None);
        assert_eq!(decoded.stderr_left_out, None);
    }

    /// A proxd from before the two counts sends a report without them: it
    /// decodes, and the counts read "cannot say", never "whole".
    #[test]
    fn a_report_without_the_left_out_counts_decodes_as_unknown() {
        let older = proto::ExecutionReportProto {
            has_exit_code: true,
            has_stdout: true,
            stdout: b"out".to_vec(),
            ..Default::default()
        };
        let decoded = decode_execution_report(&older.encode_to_vec()).expect("decode");
        assert_eq!(decoded.stdout, Some(b"out".to_vec()));
        assert_eq!(decoded.stdout_left_out, None);
        assert_eq!(decoded.stderr_left_out, None);
    }
}
