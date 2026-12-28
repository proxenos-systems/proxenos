// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Backend marker traits and the native-Linux concrete backend.
//!
//! Both [`NativeSandboxBackend`] and [`WasmSandboxBackend`] were
//! deliberately *empty* in milestone 4.1 — the surfaces that
//! implementers (Linux/youki in 4.4, macOS/AVF in 4.5, Wasmtime in
//! 4.6) actually needed were not yet decided. Placing the names here
//! let the [`SandboxRegistry`](crate::SandboxRegistry) composition
//! that landed in 4.7 reference them without committing to method
//! shapes the implementer hadn't yet discovered.
//!
//! This is the only "trait before a second implementer" exception
//! in the crate, and it is justified by the PRD listing the trait
//! names as a 4.1 deliverable. Method bodies arrive with their
//! implementers; reviewers should reject any speculative method
//! added here ahead of a concrete need.
//!
//! ONE method has since been added beyond `name()`, and the bar it
//! cleared is the bar a second addition must clear (repo-correctness
//! hardening, M6): [`NativeSandboxBackend::teardown_snapshot`] is an
//! OBSERVATION, not an operation; all four backends already
//! implemented it inherently and had drifted apart doing so; and it
//! is the only shape in which a fifth backend fails to COMPILE until
//! it declares what its teardown leaves behind. `create` / `destroy` /
//! `reconcile_at_startup` deliberately did NOT move here — ADR 0023
//! and the phase-8 ledger reject a `dyn` object trait for backend
//! operations, and this trait is never used as a trait object.
//!
//! Milestone 4.4 lands the concrete native-Linux backend in
//! `native_linux::NativeLinuxBackend` — a struct with inherent
//! async methods, *not* a trait expansion. Future-shape concerns
//! (registry composition, capability checks, audit emission) are
//! handled by 4.7's `SandboxRegistry` impl wrapping the concrete
//! backend. The `native_linux` module is `cfg(target_os = "linux")`,
//! so this reference is plain text rather than an intra-doc link
//! to keep `cargo doc` green on darwin hosts.

// 4.5b: control_channel becomes cross-platform. Both
// `NativeLinuxBackend` and `NativeMacOsVmBackend` install a
// `LiveControlChannel` per active sandbox after the
// SandboxControlHello handshake; the module's contents
// (`proxenos_proto::sandbox_control::*`, `proxenos_ipc::Connection`,
// tokio mpsc) are transport-agnostic.
pub mod control_channel;
// byzantion/7.1: the transport-agnostic control-channel host shared by
// the three platform backends (`docs/future/0047` remedy 1). Always
// compiled, like `control_channel`/`gate`.
pub mod control_host;
// future/0144: the guest kernel command line every VM backend boots with,
// assembled in ONE cfg-free place so any host can measure any backend's line.
pub mod cmdline;
// The one splitter behind every reader of a VM guest's console; compiled on
// every host, so that each runs its tests.
mod console;
// byzantion/8.1: the Firecracker machine-API client (five JSON PUTs
// over the VMM's UDS) — used only by the sibling `firecracker` module.
#[cfg(target_os = "linux")]
mod fc_api;
// byzantion/8.4: per-VMM cgroup placement (PRD ledgers 9 + 14) — used
// only by the sibling `firecracker` module + its supervisor.
#[cfg(target_os = "linux")]
mod fc_cgroup;
// The requests to the user's systemd that `fc_cgroup` places VMMs with.
#[cfg(target_os = "linux")]
mod systemd_scope;
// byzantion/9.3 (ADR 0026): the in-daemon 9P2000.L file-share server for
// writable host `Bind`s on the Firecracker tier — the `p9` crate + a
// per-thread landlock restriction. Used only by the sibling `firecracker`
// module.
#[cfg(target_os = "linux")]
mod fc_shares;
// byzantion/8.1: the per-Firecracker-VM supervisor (owns the VMM
// child; a real `wait()` exit signal racing the wall-clock).
#[cfg(target_os = "linux")]
pub mod fc_supervisor_task;
// byzantion/8.1 (ADR 0023): the Linux micro-VM backend — the fourth
// twin. Coexists with `native_linux` in one binary (the first runtime
// two-backend target); the registry dispatches by kind.
#[cfg(target_os = "linux")]
pub mod firecracker;
// The VMM version rule, shared with `proxenos-doctor` via `#[path]`.
#[cfg(target_os = "linux")]
mod firecracker_version;
pub mod gate;
// The recipe's harness image, host side (release-readiness harness image):
// the shared format/token half and the Unix open/check/lock.
pub(crate) mod harness_image;
// The bounded buffer behind every captured exec (all tiers).
pub mod kept_output;
// T7d (ADR 0008 decision 3): the container tier's mode/guarantee classifier.
// Platform-neutral so every lane pins its table; `proxenos-doctor` compiles
// the same file via `#[path]`.
pub mod host_posture;
#[cfg(target_os = "linux")]
pub mod kernel_features;
#[cfg(target_os = "linux")]
pub mod landlock;
#[cfg(target_os = "linux")]
pub mod native_linux;
// What the Virtualization framework gets for a shared folder.
#[cfg(target_os = "macos")]
mod avf_shares;
#[cfg(target_os = "macos")]
pub mod native_macos_vm;
#[cfg(target_os = "windows")]
pub mod native_windows_vm;
#[cfg(target_os = "linux")]
pub mod oci_spec;
// What both Linux tiers read when a sandbox ends: its cgroup's count of
// out-of-memory kills, and its process's `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
mod oom_evidence;
#[cfg(target_os = "linux")]
mod proc_stat;
#[cfg(target_os = "linux")]
pub mod seccomp;
#[cfg(target_os = "linux")]
pub mod supervisor_task;
#[cfg(target_os = "macos")]
pub mod vm_supervisor_task;
#[cfg(target_os = "windows")]
pub mod windows_uvm_supervisor_task;

// One shared `ReconcileReport` (byzantion/7.1) — the three per-file
// twins collapsed into `control_host`; the re-export path consumers
// use (`crate::backend::ReconcileReport`) is unchanged.
pub use control_host::ReconcileReport;
#[cfg(target_os = "linux")]
pub use fc_shares::raise_nofile_soft_limit;
#[cfg(target_os = "linux")]
pub use firecracker::FirecrackerBackend;
#[cfg(target_os = "linux")]
pub use native_linux::NativeLinuxBackend;
#[cfg(target_os = "macos")]
pub use native_macos_vm::NativeMacOsVmBackend;
#[cfg(target_os = "windows")]
pub use native_windows_vm::NativeWindowsVmBackend;

use crate::error::SandboxError;
use crate::exec::Signal;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use crate::sandbox::TerminationReason;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use proxenos_proto::audit::SandboxUnexpectedTerminationPayload;
use proxenos_proto::audit::{
    SandboxDestroyedPayload, SandboxExecFailedPayload, SandboxExecStartedPayload,
};
use proxenos_types::SandboxId;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use proxenos_types::UserId;

/// What a backend still holds for a sandbox — the OBSERVATION every
/// teardown path must leave empty.
///
/// Every field is "is this still there?", so a fully torn-down sandbox is
/// `TeardownSnapshot::default()`. `egress_policy` is `None` when the backend
/// has no egress proxy wired, which is a different statement from `Some(false)`
/// and must not be conflated with it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TeardownSnapshot {
    /// The backend's per-sandbox runtime entry (`active` / `active_vms`),
    /// which owns the accept-loop task handles.
    pub active_entry: bool,
    /// A `LiveControlChannel` is still installed, so `exec_in` would reach a
    /// dead channel instead of `not_found`.
    pub live_control_channel: bool,
    /// A pre-handshake nonce is still retained.
    pub pending_nonce: bool,
    /// Pre-handshake credential resolutions are still retained.
    pub pending_credentials: bool,
    /// Pre-handshake SSH client files are still retained.
    pub pending_client_files: bool,
    /// A pre-handshake refusal-notice slot is still retained (gortyn/6.2;
    /// the VM tiers' agent doors register one).
    pub pending_notices: bool,
    /// A pre-handshake EGRESS refusal-notice slot is still retained
    /// (`future/0214`; every VM tier registers one for a `DnsAllowList`
    /// sandbox whose egress is wired).
    pub pending_egress_notices: bool,
    /// An egress policy is still registered with the proxy. `None` = this
    /// backend has no egress proxy wired.
    pub egress_policy: Option<bool>,
}

/// Marker trait for a native (kernel container or VM) sandbox
/// backend. Method surface finalized in milestone 4.4 (Linux native
/// via `youki`) and milestone 4.5 (macOS native via Apple
/// Virtualization Framework).
///
/// Beyond `name`, it carries exactly ONE method, and it is an OBSERVATION,
/// not an operation: [`teardown_snapshot`](Self::teardown_snapshot). The trait
/// deliberately does not grow `create`/`destroy`/`reconcile` — those stay
/// inherent methods on the four concrete backends, per ADR 0023's rejection of
/// a `dyn` object trait for operations, and this trait is never used as a
/// trait object (adding an `async fn` would preclude that anyway).
///
/// Why it is here rather than in a test helper: it is the only shape in which
/// a FIFTH backend fails to COMPILE until it declares what its teardown
/// leaves behind. The repo-correctness-hardening effort found the four
/// backends' teardown paths drifted apart four separate ways (R17, R19, R20,
/// R22); a forcing function is the deliverable, not another test.
pub trait NativeSandboxBackend: Send + Sync + std::fmt::Debug {
    /// Stable identifier for the backend, surfaced in the audit
    /// trail's `backend_kind` column. Examples: `"native_linux"`,
    /// `"native_macos_vm"`.
    fn name(&self) -> &'static str;

    /// What this backend still holds for `sandbox_id`.
    ///
    /// Observation only — it must take no locks a caller could not take, mutate
    /// nothing, and be safe to call for a sandbox that never existed (which
    /// reads as [`TeardownSnapshot::default`]).
    fn teardown_snapshot(
        &self,
        sandbox_id: SandboxId,
    ) -> impl std::future::Future<Output = TeardownSnapshot> + Send;
}

/// Marker trait for a WASM sandbox backend that wraps a
/// [`WasmRuntime`](crate::WasmRuntime). Method surface finalized in
/// milestone 4.6 (Wasmtime).
pub trait WasmSandboxBackend: Send + Sync + std::fmt::Debug {
    /// Stable identifier for the backend. Example: `"wasmtime"`.
    fn name(&self) -> &'static str;
}

/// Resolve a live process's cgroup-v2 filesystem path from
/// `/proc/<pid>/cgroup` (the `0::<path>` unified-hierarchy line) as
/// `/sys/fs/cgroup<path>`. `None` when the pid is gone or the file has
/// no v2 line. Shared (byzantion/8.4) by the youki supervisor's OOM
/// read — which layers its own root-mode fallback on top — and the
/// Firecracker VMM cgroup placement.
#[cfg(target_os = "linux")]
pub(crate) fn cgroup_fs_path_for_pid(pid: i32) -> Option<std::path::PathBuf> {
    let contents = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    for line in contents.lines() {
        if let Some(rel) = line.strip_prefix("0::") {
            return Some(std::path::PathBuf::from(format!(
                "/sys/fs/cgroup{}",
                rel.trim()
            )));
        }
    }
    None
}

/// Whether this host's cgroup v2 accounts swap per cgroup. The sandbox
/// cgroups' swap ceiling (future/0181) is written only when it does: on a
/// kernel booted with `swapaccount=0` or `cgroup.memory=noswap`, or built
/// without swap, no cgroup has `memory.swap.max`: libcgroups' write of it fails
/// the whole container create (it opens the file without creating it), and a
/// VMM never counts as placed (`fc_cgroup`). There a memory limit caps RAM
/// only, which [`warn_once_if_no_cgroup_swap_accounting`] says at startup.
///
/// A cgroup answer is cached for the process life. Without one (no
/// memory-enabled first-level cgroup yet, e.g. a non-systemd root host before
/// its first sandbox), the kernel's own signals decide and the answer is NOT
/// cached, so the next call re-probes and the first sandbox's cgroup becomes
/// the evidence. A failed create leaves that evidence: libcgroups 0.7.0
/// removes only the leaf cgroup, never the memory-enabled `/proxenos`
/// above it, so a wrong presumption fails only the first
/// create per boot (and any racing it), whose error says so
/// (`presumed_swap_note`).
#[doc(hidden)]
#[cfg(target_os = "linux")]
pub fn host_has_cgroup_swap_accounting() -> bool {
    static PROBE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    cached_swap_accounting(&PROBE, &NO_SWAP_ACCOUNTING_WARNED, || {
        let cmdline = std::fs::read_to_string("/proc/cmdline").unwrap_or_default();
        let swap_built_in = std::path::Path::new("/proc/swaps").exists();
        swap_accounting(
            std::path::Path::new("/sys/fs/cgroup"),
            &cmdline,
            swap_built_in,
        )
    })
}

/// One no-swap-accounting WARN per process, whether the startup check or
/// later evidence finds it.
#[cfg(target_os = "linux")]
static NO_SWAP_ACCOUNTING_WARNED: std::sync::Once = std::sync::Once::new();

/// [`host_has_cgroup_swap_accounting`] over its cache: evidence is cached,
/// and evidence of NO accounting WARNs when it lands. The startup WARN cannot
/// cover a host whose answer was presumed at construction and only later
/// proved false.
#[cfg(target_os = "linux")]
fn cached_swap_accounting(
    cache: &std::sync::OnceLock<bool>,
    warned: &std::sync::Once,
    probe: impl FnOnce() -> SwapAccounting,
) -> bool {
    if let Some(answer) = cache.get() {
        return *answer;
    }
    match probe() {
        SwapAccounting::Evidence(answer) => {
            let answer = *cache.get_or_init(|| answer);
            if !answer {
                warned.call_once(warn_no_cgroup_swap_accounting);
            }
            answer
        }
        SwapAccounting::Presumed(answer) => answer,
    }
}

/// The context a failed create adds when it wrote a swap ceiling on a
/// presumed answer and the host now has evidence of no swap accounting: the
/// failure is most likely that write, and a retry uses the evidence. Empty
/// otherwise.
#[cfg(target_os = "linux")]
pub(crate) fn presumed_swap_note(swap_written: bool, accounting_now: bool) -> &'static str {
    if swap_written && !accounting_now {
        " (this host's per-cgroup swap accounting was presumed, and the failed create shows \
         it has none: a retry runs without the swap ceiling, future/0181)"
    } else {
        ""
    }
}

/// The probe's answer and whether a cgroup proved it.
#[cfg(target_os = "linux")]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SwapAccounting {
    /// A memory-enabled first-level cgroup showed it: cacheable.
    Evidence(bool),
    /// No such cgroup: decided from the kernel's command line and whether it
    /// has swap at all; probe again next time.
    Presumed(bool),
}

/// The probe over a cgroup v2 root: a first-level cgroup with the memory
/// controller enabled has `memory.max`, and `memory.swap.max` beside it iff
/// the kernel accounts swap per cgroup. With no such cgroup, swap accounting
/// is presumed on unless the kernel was booted with `swapaccount=0` or
/// `cgroup.memory=noswap` (in its comma list) or has no swap built in
/// (`/proc/swaps` absent).
#[cfg(target_os = "linux")]
pub(crate) fn swap_accounting(
    root: &std::path::Path,
    cmdline: &str,
    swap_built_in: bool,
) -> SwapAccounting {
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let dir = entry.path();
            if dir.join("memory.max").exists() {
                return SwapAccounting::Evidence(dir.join("memory.swap.max").exists());
            }
        }
    }
    SwapAccounting::Presumed(swap_built_in && !kernel_cmdline_disables_swap_accounting(cmdline))
}

/// Whether the kernel's command line turns per-cgroup swap accounting off,
/// read as the kernel reads it: only the parameters before `--` (the rest is
/// init's), the LAST `swapaccount=` as a kernel boolean (`0`, `n`, `f`,
/// `off`, any case, mean off), and `noswap` among any `cgroup.memory=`
/// options, quotes stripped.
#[cfg(target_os = "linux")]
fn kernel_cmdline_disables_swap_accounting(cmdline: &str) -> bool {
    let mut swapaccount = None;
    let mut noswap = false;
    for tok in cmdline.split_whitespace().take_while(|t| *t != "--") {
        if let Some(v) = tok.strip_prefix("swapaccount=") {
            swapaccount = kernel_bool(v).or(swapaccount);
        } else if let Some(opts) = tok.strip_prefix("cgroup.memory=") {
            noswap |= opts.trim_matches('"').split(',').any(|o| o == "noswap");
        }
    }
    swapaccount == Some(false) || noswap
}

/// The kernel's `kstrtobool`: `y`/`t`/`1`/`on` true, `n`/`f`/`0`/`off`
/// false (first letters, any case), anything else unparsed.
#[cfg(target_os = "linux")]
fn kernel_bool(v: &str) -> Option<bool> {
    let v = v.trim_matches('"').to_ascii_lowercase();
    match v.as_bytes() {
        [b'y' | b't' | b'1', ..] => Some(true),
        [b'n' | b'f' | b'0', ..] => Some(false),
        [b'o', b'n', ..] => Some(true),
        [b'o', b'f', ..] => Some(false),
        _ => None,
    }
}

#[cfg(all(test, target_os = "linux"))]
mod swap_cmdline_tests {
    use super::kernel_cmdline_disables_swap_accounting as off;

    #[test]
    fn the_kernel_cmdline_is_read_as_the_kernel_reads_it() {
        assert!(!off("root=/dev/vda ro"));
        assert!(off("root=/dev/vda swapaccount=0"));
        assert!(off("swapaccount=off"));
        assert!(off("swapaccount=N"));
        assert!(
            !off("swapaccount=0 swapaccount=1"),
            "the last occurrence wins"
        );
        assert!(off("swapaccount=1 swapaccount=false"));
        assert!(
            !off("root=/dev/vda -- swapaccount=0"),
            "after -- is init's argv"
        );
        assert!(off("cgroup.memory=nosocket,noswap"));
        assert!(off("cgroup.memory=\"nosocket,noswap\""), "quotes stripped");
        assert!(!off("cgroup.memory=nosocket"));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod swap_accounting_tests {
    /// The probe over fake cgroup trees: a memory-enabled cgroup is evidence
    /// (present or absent); without one the kernel's signals presume the
    /// answer, uncached; and the no-evidence to evidence transition (the
    /// first sandbox's cgroup appearing) changes a presumed answer.
    #[test]
    fn the_swap_accounting_probe_reads_a_memory_enabled_cgroup() {
        use super::{SwapAccounting::*, swap_accounting};
        let tree = |files: &[&str]| {
            let root = tempfile::TempDir::new().unwrap();
            std::fs::create_dir(root.path().join("init.scope")).unwrap();
            let slice = root.path().join("user.slice");
            std::fs::create_dir(&slice).unwrap();
            for f in files {
                std::fs::write(slice.join(f), "max\n").unwrap();
            }
            root
        };
        let boot = "BOOT_IMAGE=/vmlinuz root=/dev/vda ro";
        let present = tree(&["memory.max", "memory.swap.max"]);
        assert_eq!(swap_accounting(present.path(), boot, true), Evidence(true));
        let absent = tree(&["memory.max"]);
        assert_eq!(swap_accounting(absent.path(), boot, true), Evidence(false));
        // No evidence: the kernel's signals decide, presumed.
        let none = tree(&["pids.max"]);
        assert_eq!(swap_accounting(none.path(), boot, true), Presumed(true));
        assert_eq!(
            swap_accounting(none.path(), "root=/dev/vda swapaccount=0", true),
            Presumed(false)
        );
        assert_eq!(
            swap_accounting(none.path(), "cgroup.memory=nosocket,noswap ro", true),
            Presumed(false)
        );
        assert_eq!(swap_accounting(none.path(), boot, false), Presumed(false));
        assert_eq!(
            swap_accounting(std::path::Path::new("/nonexistent/cgroup"), boot, true),
            Presumed(true)
        );
        // The first sandbox's cgroup appears (root mode: /proxenos with the
        // memory controller): evidence replaces the presumption.
        let proxenos = none.path().join("proxenos");
        std::fs::create_dir(&proxenos).unwrap();
        std::fs::write(proxenos.join("memory.max"), "max\n").unwrap();
        assert_eq!(swap_accounting(none.path(), boot, true), Evidence(false));
    }

    /// A host presumed to account swap that later shows it does not (the
    /// wrong-presumption host: the startup WARN saw a presumed `true`) WARNs
    /// when that evidence is cached; a presumed answer neither caches nor
    /// WARNs, and evidence of accounting does not WARN.
    #[test]
    fn evidence_of_no_swap_accounting_warns_when_it_lands() {
        use super::{cached_swap_accounting, swap_accounting};
        use std::sync::{Once, OnceLock};
        let boot = "root=/dev/vda ro";
        let root = tempfile::TempDir::new().unwrap();
        let (cache, warned) = (OnceLock::new(), Once::new());
        let probe = || swap_accounting(root.path(), boot, true);
        assert!(cached_swap_accounting(&cache, &warned, probe));
        assert!(!warned.is_completed(), "a presumption does not warn");
        assert_eq!(cache.get(), None, "a presumption is not cached");
        // The failed first create leaves its memory-enabled parent behind.
        let proxenos = root.path().join("proxenos");
        std::fs::create_dir(&proxenos).unwrap();
        std::fs::write(proxenos.join("memory.max"), "max\n").unwrap();
        assert!(!cached_swap_accounting(&cache, &warned, probe));
        assert!(warned.is_completed(), "evidence of no accounting warns");
        assert_eq!(cache.get(), Some(&false));
        assert!(!cached_swap_accounting(&cache, &warned, || {
            unreachable!("a cached answer does not probe")
        }));

        std::fs::write(proxenos.join("memory.swap.max"), "max\n").unwrap();
        let (cache, warned) = (OnceLock::new(), Once::new());
        assert!(cached_swap_accounting(&cache, &warned, probe));
        assert!(
            !warned.is_completed(),
            "evidence of accounting does not warn"
        );
    }

    /// The create-failure note appears only when a swap ceiling was written
    /// and the host now shows no swap accounting.
    #[test]
    fn the_presumed_swap_note_names_only_a_written_swap_ceiling_proved_unaccounted() {
        use super::presumed_swap_note as note;
        assert!(note(true, false).contains("presumed"));
        assert!(note(true, false).contains("retry"));
        assert_eq!(note(true, true), "");
        assert_eq!(note(false, false), "");
        assert_eq!(note(false, true), "");
    }
}

/// The startup WARN when this host has no per-cgroup swap accounting (both
/// Linux backends call it at construction); it shares its once-per-process
/// guard with the WARN later evidence fires.
#[cfg(target_os = "linux")]
pub(crate) fn warn_once_if_no_cgroup_swap_accounting() {
    if !host_has_cgroup_swap_accounting() {
        NO_SWAP_ACCOUNTING_WARNED.call_once(warn_no_cgroup_swap_accounting);
    }
}

#[cfg(target_os = "linux")]
fn warn_no_cgroup_swap_accounting() {
    tracing::warn!(
        "this host has no per-cgroup swap accounting (memory.swap.max is absent: \
         swapaccount=0, cgroup.memory=noswap or a kernel without swap); sandbox memory \
         limits cap RAM only, and a sandbox can use host swap past its limit \
         (future/0181)"
    );
}

/// Daemon-side budget on a guest kernel command line, in bytes — the R24
/// bound on attacker-influenced GROWTH, set when a line could carry
/// unvalidated literals.
///
/// There are two numbers, and this is the looser. The binding one is
/// [`KERNEL_COMMAND_LINE_BYTES`], what the guest kernel actually keeps; this
/// budget stays as the growth bound `docs/prds/repo-correctness-hardening.md`
/// records, and the assertion below keeps it at or above the kernel's so the
/// kernel ceiling is always the refusal that fires.
pub(crate) const MAX_KERNEL_CMDLINE_BYTES: usize = 4096;

/// The most bytes of command line the guest kernel keeps: its
/// `COMMAND_LINE_SIZE` buffer (2048 on x86_64 and arm64, which covers the
/// AVF, Firecracker and HCS guests) less the terminating NUL — x86's boot
/// protocol advertises `cmdline_size = COMMAND_LINE_SIZE - 1`, and arm64's
/// device-tree path copies with `strscpy(…, COMMAND_LINE_SIZE)`.
///
/// Measured 2026-09-24 on mac-dev (AVF, arm64): a 2,047-byte line reached
/// the guest's `/proc/cmdline` whole; a 2,048-byte line arrived as 2,047,
/// its last byte gone without an error. A longer line loses more of its
/// TRAILING tokens, which on every backend are the mount tokens, so the
/// sandbox boots without its workspace or harness (`future/0144`). Hence a
/// line longer than this is refused at create.
///
/// A backend whose VMM appends tokens of its own refuses earlier, by that
/// many bytes (`cmdline::GuestCmdlineShape::cmdline_ceiling`; Firecracker
/// appends 95, and 35 more for a harness image's drive).
pub(crate) const KERNEL_COMMAND_LINE_BYTES: usize = 2048 - 1;

const _: () = assert!(KERNEL_COMMAND_LINE_BYTES <= MAX_KERNEL_CMDLINE_BYTES);

/// The VM guest's run directory (gortyn/3.3): where the in-guest relay
/// binds the SSH-agent socket (`agent.sock`) and the delivered SSH client
/// files (`ssh_config`, `known_hosts`) land — the same path the container
/// tier's control-directory bind appears at, so the stanza's paths and
/// `SSH_AUTH_SOCK` are byte-identical on every tier. Every VM sandbox
/// (brokered or not — the plumbing files need it too) gets it as its OWN
/// tmpfs, [`guest_run_dir_tmpfs_token`], mounted by the entrypoint's
/// pre-MAC prelude over the image's empty mountpoint (`mount` is not in
/// the guest seccomp allow-list, so nothing later could).
pub(crate) const GUEST_RUN_DIR: &str = "/run/proxenos";

/// The size of the guest run dir's tmpfs (`size=` — a ceiling, allocated
/// lazily), decided so that the control channel's frame cap is the ONE
/// limit an operator ever meets: the daemon refuses at create a client
/// files frame over `MAX_FRAME_BYTES` (`PendingClientFiles::bounded`),
/// and everything it does send must then fit in the guest — both
/// `known_hosts` and `ssh_config`, each rounded up to a page (the
/// temp+rename writes one file at a time, so the transient never doubles
/// a file) — and, beside them, the refusal notice (gortyn/6.2, tag 18) and the
/// egress refusal notice (`future/0214`, tag 21), each at its largest, rounded
/// up to pages, twice: every later notice stages a sibling before its rename
/// frees the old one. `agent-refusal` holds at most a line for every reason
/// and each of the keys with lines of their own, and one more per reason for
/// all others ([`AGENT_NOTICE_MAX_BYTES`]); `egress-refusal` a line for every
/// group-or-`unlisted` × reason key ([`EGRESS_NOTICE_MAX_BYTES`]). Both bounds
/// are derived from the grammar, the registries and the gloss bound, never a
/// literal. The socket inodes hold no data blocks. So: the frame cap plus two
/// pages plus twice each notice's pages (the guests' pages
/// are 4 KiB: Firecracker's x86_64 and AVF's arm64 kernels). Sized for tag 17
/// alone (plus two pages) until the code-complete security review's S8: near
/// the frame cap a second notice failed `ENOSPC` and the first stayed for the
/// sandbox's life. Pinned at exactly this size, with the entrypoint's own
/// writer, by `control_host`'s
/// `the_guest_run_dir_holds_the_largest_client_files_and_a_notice_rewrite`
/// (Linux).
///
/// [`AGENT_NOTICE_MAX_BYTES`]: crate::agent::AGENT_NOTICE_MAX_BYTES
/// [`EGRESS_NOTICE_MAX_BYTES`]: crate::egress::notice::EGRESS_NOTICE_MAX_BYTES
///
/// Measured 2026-09-09 (release build, `derive_known_hosts` over honest
/// `host,ip <key>` lines against a wildcard `*.corp.example` destination
/// with the 64M matching budget; the stanza with `IdentityAgent` is 450
/// bytes):
///
/// | shape | budget cliff (lines) | derived bytes at the cliff |
/// |---|---|---|
/// | two-port wildcard (22 + 2222), ed25519 keys | 22,304 | 2.20 MiB |
/// | two-port wildcard, ecdsa-256 keys | 22,304 | 3.9 MiB |
/// | two-port wildcard, rsa-4096 keys | 22,304 | 15.90 MiB |
/// | one-port wildcard (22), rsa-4096 keys | 52,675 | 37.57 MiB |
/// | 200 exact hosts × two ports, 25k-line store | — | 20 KB |
///
/// So the matching budget is NOT always the binding limit: the one-port
/// rsa-4096 shape crosses the 16 MiB frame cap well before the budget
/// clears, and the two-port shape lands within 100 KiB of it — the
/// create-time refusal is reachable, and the tmpfs must never be the
/// third limit below either. Realistic stores (ed25519, exact hosts)
/// sit two to three orders of magnitude under the ceiling; a tmpfs
/// `size=` costs nothing until written.
pub(crate) const GUEST_RUN_DIR_TMPFS_BYTES: u64 = proxenos_ipc::MAX_FRAME_BYTES as u64
    + 2 * 4096
    + 2 * AGENT_NOTICE_PAGE_BYTES as u64
    + 2 * EGRESS_NOTICE_PAGE_BYTES as u64;

/// The SSH refusal notice's largest file, rounded up to the guests' 4 KiB
/// pages: one copy of `agent-refusal` in the guest run dir.
pub(crate) const AGENT_NOTICE_PAGE_BYTES: usize =
    crate::agent::AGENT_NOTICE_MAX_BYTES.div_ceil(4096) * 4096;

/// The egress refusal notice's largest file, rounded up to the guests' 4 KiB
/// pages: one copy of `egress-refusal` in the guest run dir.
pub(crate) const EGRESS_NOTICE_PAGE_BYTES: usize =
    crate::egress::notice::EGRESS_NOTICE_MAX_BYTES.div_ceil(4096) * 4096;

/// The `proxenos.tmpfs.<index>` prelude token that mounts the guest run
/// dir — platform plumbing the VM backends synthesize after the spec's
/// own tmpfs tokens (never recipe content, never in `mount_records`).
pub(crate) fn guest_run_dir_tmpfs_token(index: usize) -> String {
    format!("proxenos.tmpfs.{index}={GUEST_RUN_DIR}:{GUEST_RUN_DIR_TMPFS_BYTES}")
}

/// Reserve the VM run directory against declared guest mounts. A Bind there
/// would be hidden by the backend's tmpfs; a tmpfs on its parent would hide
/// the mountpoint before the guest could mount it. Refuse both, and descendants,
/// before starting a VM, rather than silently changing a recipe's storage.
///
/// This is a declared POSIX-path policy: fold `.`/`..` and the shipped images'
/// `/var/run -> /run` alias while walking components. It does not resolve host
/// paths or arbitrary symlinks introduced by guest shares. In particular, the
/// alias must be folded BEFORE a following `..` (`/var/run/..` names `/`).
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn validate_guest_run_dir_mounts(mounts: &[crate::Mount]) -> Result<(), SandboxError> {
    use std::os::unix::ffi::OsStrExt;

    let reserved: [&[u8]; 2] = [b"run", b"proxenos"];
    for mount in mounts {
        let guest = match mount {
            crate::Mount::Bind { guest, .. } | crate::Mount::Tmpfs { guest, .. } => guest,
            _ => continue,
        };
        let components = fold_guest_components(guest.as_os_str().as_bytes(), true);
        if components.starts_with(&reserved) || reserved.starts_with(&components) {
            return Err(SandboxError::InvalidSpec(format!(
                "VM mount destination {} overlaps the reserved guest run directory \
                 {GUEST_RUN_DIR}; choose a non-overlapping destination",
                guest.display()
            )));
        }
    }
    Ok(())
}

/// POSIX lexical folding of a guest path's components: empty and `.`
/// components vanish, `..` pops (never above the root). With `fold_var_run`,
/// the shipped images' `/var/run -> /run` alias folds as soon as it is
/// visited, BEFORE a following `..` (`/var/run/..` names `/`). The ONE
/// normalizer: the run-dir guard folds with the alias, and
/// [`normalize_guest_path`] without it.
fn fold_guest_components(path: &[u8], fold_var_run: bool) -> Vec<&[u8]> {
    let mut components: Vec<&[u8]> = Vec::new();
    for component in path.split(|byte| *byte == b'/') {
        match component {
            b"" | b"." => {}
            b".." => {
                components.pop();
            }
            _ => components.push(component),
        }
        if fold_var_run && components.as_slice() == [b"var".as_slice(), b"run".as_slice()] {
            components.clear();
            components.push(b"run");
        }
    }
    components
}

/// The lexical normal form of a guest path: `/` followed by its folded
/// components joined with `/` (no alias folding — a guest symlink is the
/// guest's business). A path [`check_guest_mount_path`] admits is its own
/// normal form. Public for the property tests; not an API.
#[doc(hidden)]
pub fn normalize_guest_path(path: &str) -> String {
    let mut normal = String::with_capacity(path.len());
    for component in fold_guest_components(path.as_bytes(), false) {
        normal.push('/');
        // Splitting valid UTF-8 on the ASCII `/` keeps every piece valid, so
        // the lossy conversion never substitutes anything.
        normal.push_str(&String::from_utf8_lossy(component));
    }
    if normal.is_empty() {
        normal.push('/');
    }
    normal
}

/// The longest guest mount path a spec may declare, in bytes: Linux's
/// `PATH_MAX` (4096 in `include/uapi/linux/limits.h`, which counts the NUL)
/// less the NUL. Every guest is a Linux kernel, so a longer path can only
/// fail at its `mount(2)` with `ENAMETOOLONG` — after the sandbox id exists,
/// and on the container tier after the bundle does. Refusing at the door is
/// the same answer, typed and early. The VM tiers' kernel command line
/// (2,047 bytes) is the tighter bound there, and stays its own check.
pub const MAX_GUEST_MOUNT_PATH_BYTES: usize = 4095;

/// The guest directories no spec mount may land at or under, on any tier:
/// the kernel's own filesystems. The OCI runtime mounts them on the container
/// tier and the guest prelude on the VM tiers, and the sandbox's own plumbing
/// reads them — the entrypoint reads `/proc/cmdline`, PTY attach opens
/// `/dev/ptmx` — so a spec mount there would silently swap a kernel interface
/// for recipe storage. The `/run/proxenos` reservation's reasoning, on every
/// tier (#459's Linux review, lens 2).
pub const RESERVED_GUEST_MOUNT_DIRS: [&str; 3] = ["/dev", "/proc", "/sys"];

/// Refuse a guest mount path that could be read as anything other than the
/// one path its spec spelled — the ONE rule set every create door and the
/// recipe writer and launch doors apply (`Bind` and `Tmpfs` destinations).
///
/// The path reaches two separator-delimited strings verbatim: the guest's
/// Landlock path lists (`PROXENOS_LANDLOCK_{RO,RW}_PATHS`, joined and split on
/// `:` — on the container tier and in the Firecracker guest), and the VM
/// tiers' kernel command line (the `proxenos.tmpfs.<i>` / `proxenos.mount*`
/// tokens and the Firecracker Landlock env literal, split by the guest with
/// `split_whitespace`). Neither has an escape. So a `:` split one mount into
/// extra Landlock entries — a tmpfs at `/x:/` granted landlock RW on `/`, the
/// rootless container tier's only RO barrier over the shared base image —
/// and whitespace forged command-line tokens (`proxenos.seccomp=off`), the
/// R24 class `validate_cmdline_env_literal` closed for env literals only.
///
/// Rules, in the order they answer:
/// - at most [`MAX_GUEST_MOUNT_PATH_BYTES`] bytes, and valid UTF-8;
/// - POSIX-absolute: starts with `/` (never host `Path::is_absolute`, which
///   is false for `/workspace` on a Windows host);
/// - no `:`; no whitespace (`char::is_whitespace`, the UNICODE set the guest
///   entrypoint splits on); no `"`, the guest kernel's own quoting character,
///   which could join the tokens after it (the VMM-appended ones on
///   Firecracker); no control character (`char::is_control`, NUL included);
/// - ASCII only. The guest KERNEL tokenizes its command line by byte, and its
///   ctype table counts 0xA0 (Latin-1's no-break space) as a space — a byte
///   inside many characters' UTF-8 (`à` is `C3 A0`), so a path the entrypoint
///   reads as one token is two to the kernel, the second a kernel parameter
///   of the author's choosing (`lsm=…`). One rule keeps a recipe portable
///   across tiers;
/// - not the guest root: a mount at `/` would hide the image the sandbox
///   boots from, and `/` is exactly the RW entry the `:` forgery minted;
/// - already in normal form ([`normalize_guest_path`]): no empty, `.` or `..`
///   component and no trailing `/`. Refused, never rewritten, so the spec's
///   spelling is the path every backend and every later lexical check sees;
/// - not at or under a [`RESERVED_GUEST_MOUNT_DIRS`] entry. The comparison is
///   by component on the normal form, so `/devices` is not `/dev`.
///
/// The `Err` is the whole refusal sentence: the path, `{:?}`-escaped, then
/// the rule, naming an offending character by code point. Overlong paths
/// show only a prefix and their byte length: 64 characters for UTF-8, or
/// 64 encoded bytes escaped as ASCII for a non-UTF-8 path.
pub fn check_guest_mount_path(guest: &std::path::Path) -> Result<(), String> {
    let Some(path) = guest.to_str() else {
        let bytes = guest.as_os_str().as_encoded_bytes();
        if bytes.len() > MAX_GUEST_MOUNT_PATH_BYTES {
            return Err(format!(
                "guest mount path \"{}\"… is {} bytes, over the {MAX_GUEST_MOUNT_PATH_BYTES}-byte limit \
                 (first 64 encoded bytes shown; path is not valid UTF-8)",
                bytes[..64].escape_ascii(),
                bytes.len()
            ));
        }
        return Err(format!("guest mount path {guest:?} is not valid UTF-8"));
    };
    if path.len() > MAX_GUEST_MOUNT_PATH_BYTES {
        let head: String = path.chars().take(64).collect();
        return Err(format!(
            "guest mount path {head:?}… is {} bytes, over the {MAX_GUEST_MOUNT_PATH_BYTES}-byte \
             limit (the guest kernel's PATH_MAX, less its NUL)",
            path.len()
        ));
    }
    let refuse = |rule: String| Err(format!("guest mount path {path:?} {rule}"));
    if !path.starts_with('/') {
        return refuse("is not absolute: it must start with '/'".into());
    }
    if let Some(c) = path
        .chars()
        .find(|c| *c == ':' || *c == '"' || !c.is_ascii() || c.is_whitespace() || c.is_control())
    {
        let code = format!("U+{:04X}", u32::from(c));
        return refuse(match c {
            ':' => format!(
                "contains ':' ({code}), the separator of the guest's Landlock path lists, so the \
                 one path would split into several Landlock entries"
            ),
            '"' => format!(
                "contains '\"' ({code}), the guest kernel command line's quoting character, \
                 which would join the tokens after it"
            ),
            c if c.is_whitespace() => format!(
                "contains whitespace {code}, which separates the guest kernel command line's \
                 tokens, so the path would forge extra tokens"
            ),
            c if c.is_control() => format!("contains control character {code}"),
            _ => format!(
                "contains {code}, which is not ASCII: the guest kernel splits its command \
                 line by byte, and byte 0xA0, inside many characters' UTF-8, is a space to it"
            ),
        });
    }
    let normal = normalize_guest_path(path);
    if normal == "/" {
        return refuse(
            "names the guest root: a mount there would hide the image the sandbox boots from"
                .into(),
        );
    }
    if normal != path {
        // No spelling is suggested across a `..`: the guest kernel resolves
        // a symlink BEFORE the `..` that follows it (the image's `/var/run`
        // alias makes `/var/run/..` the root, not `/var`), so the lexical fold
        // is only a guess at what the author meant there.
        let hint = if path.split('/').any(|component| component == "..") {
            String::new()
        } else {
            format!(": write it as {normal:?}")
        };
        return refuse(format!(
            "is not in normal form{hint} (no empty, '.' or '..' component, no trailing '/')"
        ));
    }
    if let Some(dir) = RESERVED_GUEST_MOUNT_DIRS.iter().find(|dir| {
        path.strip_prefix(**dir)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }) {
        return refuse(format!(
            "overlaps the reserved guest directory {dir}; choose a non-overlapping destination"
        ));
    }
    Ok(())
}

/// [`check_guest_mount_path`] over every `Bind` and `Tmpfs` destination of a
/// spec, as `bad_request` through `InvalidSpec` (the 8 IPC codes are
/// append-only). The registry's create door runs it before
/// dispatch, and each backend's `create` runs it again before its sandbox id
/// exists, so a backend driven directly is covered too. A refusal writes no
/// audit row: like the run-dir guard and R24, it answers a malformed spec
/// before any sandbox exists, so there is no `sandbox.create_failed` to file.
pub(crate) fn validate_guest_mount_paths(mounts: &[crate::Mount]) -> Result<(), SandboxError> {
    for mount in mounts {
        if let crate::Mount::Bind { guest, .. }
        | crate::Mount::Tmpfs { guest, .. }
        | crate::Mount::HarnessImage { guest, .. } = mount
        {
            check_guest_mount_path(guest).map_err(SandboxError::InvalidSpec)?;
        }
    }
    Ok(())
}

/// Refuse a spec `EnvValue::Literal` that cannot ride a guest kernel command
/// line safely (R24).
///
/// The three VM backends inject literal env as `proxenos.env.<i>=<NAME>=<value>`
/// tokens on a LINUX KERNEL COMMAND LINE, which the guest entrypoint parses with
/// `split_whitespace` — so ONE space inside a value forges arbitrary additional
/// cmdline tokens. Appended after the legitimate ones, and with the guest's
/// historical last-write-wins parse, the forgery won:
///
/// - `init=/bin/sh` replaces PID 1 — no identity handshake, no landlock, no
///   seccomp, before the entrypoint exists to defend itself.
/// - `proxenos.seccomp=<anything but allowlist>` disables the guest's entire
///   in-guest MAC stack (ADR 0023 decision 5).
/// - `proxenos.mount9p.<i>` / `proxenos.tmpfs.<i>` mount at arbitrary guest
///   paths; `proxenos.env.<i>` collides with `PROXENOS_LANDLOCK_RW_PATHS`.
///
/// Refuse-at-create is the ONLY correct behaviour: a kernel command line has no
/// escape or quoting mechanism `split_whitespace` would honour, so escaping is
/// not an option. The guest's own doc already asserted this precondition —
/// "values must be whitespace-free, which the backend's cmdline carry already
/// requires" — and no backend enforced it.
///
/// The same line has a SECOND reader: the guest kernel's own `next_arg`, which
/// splits by BYTE on its Latin-1 `isspace` (0x09–0x0D, 0x20 and 0xA0 — `_S` at
/// 160 in `lib/ctype.c`) and honours `"` as a quote. 0xA0 sits inside many
/// characters' UTF-8 (`à` is C3 A0), so `X=aàlsm=capability` is one token to
/// the entrypoint and a clean `lsm=capability` to the kernel (Landlock left
/// out of the guest's LSM list); a `"` joins every token after it, so the VM
/// does not boot (#459's Linux review, lens 2).
///
/// Rules:
/// - `name` matches the POSIX environment-variable grammar
///   `[A-Za-z_][A-Za-z0-9_]*`, which excludes `=` and every separator.
/// - `value` contains no whitespace and no control character. Whitespace is
///   `char::is_whitespace`, i.e. the UNICODE set the guest's
///   `split_whitespace` actually splits on — not just ASCII.
/// - `value` contains no `"`, and no character whose UTF-8 holds a byte the
///   kernel's `isspace` accepts ([`holds_a_kernel_space_byte`]). This is the
///   byte rule, not ASCII-only: a literal is user text (`GIT_AUTHOR_NAME=José`
///   is legitimate), and the byte set is exactly the kernel's tokenizer, so it
///   closes the forgery without refusing text the kernel reads whole.
///
/// The container tier is unaffected: `split_env` puts literals in the OCI
/// process env, which is a length-prefixed vector, not a whitespace-split
/// string.
pub(crate) fn validate_cmdline_env_literal(name: &str, value: &str) -> Result<(), SandboxError> {
    fn refuse(what: &str, name: &str) -> SandboxError {
        // Typed refusal -> `bad_request` on the wire. The value is never
        // echoed: it is caller-controlled and may carry a secret.
        SandboxError::InvalidSpec(format!(
            "env entry {name:?} cannot ride a kernel command line: {what}"
        ))
    }

    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return Err(refuse("name must match [A-Za-z_][A-Za-z0-9_]*", name)),
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(refuse("name must match [A-Za-z_][A-Za-z0-9_]*", name));
    }
    if let Some(c) = value.chars().find(|c| c.is_whitespace() || c.is_control()) {
        return Err(refuse(
            &format!("value contains {c:?}, which would forge a separate cmdline token"),
            name,
        ));
    }
    if value.contains('"') {
        return Err(refuse(
            "value contains '\"', the guest kernel's quoting character, which would join \
             every token after it (the VM would not boot)",
            name,
        ));
    }
    if let Some(c) = value.chars().find(|c| holds_a_kernel_space_byte(*c)) {
        return Err(refuse(
            &format!(
                "value contains U+{:04X}, whose UTF-8 holds byte 0xA0, a space to the guest \
                 kernel's command-line parser, so it would forge a separate token",
                u32::from(c)
            ),
            name,
        ));
    }
    Ok(())
}

/// Whether `c`'s UTF-8 holds a byte the guest kernel's command-line parser
/// splits on: its `isspace` over the Latin-1 ctype table, 0x09–0x0D, 0x20 and
/// 0xA0. The ASCII ones are already whitespace to Rust; 0xA0 is also a UTF-8
/// continuation byte (`à` C3 A0, `Ġ` C4 A0, …).
fn holds_a_kernel_space_byte(c: char) -> bool {
    let mut utf8 = [0u8; 4];
    c.encode_utf8(&mut utf8)
        .bytes()
        .any(|byte| matches!(byte, 0x09..=0x0d | 0x20 | 0xa0))
}

/// Refuse a guest kernel command line longer than `ceiling` — the bytes the
/// guest kernel keeps ([`KERNEL_COMMAND_LINE_BYTES`]) less whatever the
/// backend's VMM appends (`future/0144`; the R24 growth budget is the looser
/// bound). Called once per backend, on the assembled string, before the VM
/// is created. Typed `InvalidSpec` → `bad_request`.
pub(crate) fn check_kernel_cmdline_budget(
    cmdline: &str,
    ceiling: usize,
) -> Result<(), SandboxError> {
    if cmdline.len() > ceiling {
        return Err(SandboxError::InvalidSpec(format!(
            "guest kernel command line is {} bytes, over this backend's {ceiling}-byte \
             ceiling; the kernel would drop its trailing mount tokens, so the sandbox would \
             boot without its mounts. Every recipe `extra_env` entry rides this line: shorten \
             or remove entries",
            cmdline.len()
        )));
    }
    Ok(())
}

/// Map a [`Signal`] to its POSIX number. Shared by all three native backends —
/// the in-guest entrypoint interprets the integer the same way regardless of host.
/// Append-only: a new variant must be added here AND in [`signal_str`].
fn signal_to_int(s: Signal) -> i32 {
    match s {
        Signal::Term => 15,
        Signal::Kill => 9,
        Signal::Int => 2,
        Signal::Hup => 1,
        Signal::Usr1 => 10,
        Signal::Usr2 => 12,
    }
}

/// Discriminant string for the `sandbox.signal_sent` audit payload. Shared by
/// all native backends. Append-only; matches the documented set in
/// `proto/audit_events.proto:202`.
fn signal_str(s: Signal) -> &'static str {
    match s {
        Signal::Term => "term",
        Signal::Kill => "kill",
        Signal::Int => "int",
        Signal::Hup => "hup",
        Signal::Usr1 => "usr1",
        Signal::Usr2 => "usr2",
    }
}

/// Build the `sandbox.exec_started` audit payload. Shared by the two native
/// backends (`tty = false`) and the PTY-attach path in
/// [`control_channel`](crate::backend::control_channel) (`tty = true`), so the
/// payload shape cannot drift between them.
fn exec_started_payload(
    sandbox_id: SandboxId,
    argv_hash: &str,
    authorizing_capability: &str,
    wall_time_ms: u64,
    tty: bool,
) -> SandboxExecStartedPayload {
    SandboxExecStartedPayload {
        sandbox_id: sandbox_id.to_string(),
        argv_hash: argv_hash.to_string(),
        authorizing_capability: authorizing_capability.to_string(),
        wall_time_ms,
        tty,
    }
}

/// Build the `sandbox.exec_failed` audit payload. Shared by all native backends.
fn exec_failed_payload(
    sandbox_id: SandboxId,
    argv_hash: &str,
    reason: &str,
    detail: &str,
) -> SandboxExecFailedPayload {
    SandboxExecFailedPayload {
        sandbox_id: sandbox_id.to_string(),
        argv_hash: argv_hash.to_string(),
        reason: reason.to_string(),
        detail: detail.to_string(),
    }
}

/// The error a gated close returns when its terminal-row write fails AFTER it
/// claimed the row and released the host-side state (future/0238): one ERROR,
/// and a text that says what the row was claimed on (`state`: "stopped", or
/// the native Unaddressable "orphaned …") and that a retry will not close it —
/// never "unconfirmed". ONE copy for the four backends, so the normative
/// wording cannot drift between them.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn row_write_failed(sandbox_id: SandboxId, state: &str, err: SandboxError) -> SandboxError {
    tracing::error!(
        sandbox_id = %sandbox_id,
        state,
        error = %err,
        "sandbox released, but its terminal row write failed; the row stays ACTIVE until the \
         next daemon start's reconcile orphans it — a retried destroy will not close it \
         (future/0238)"
    );
    SandboxError::Backend(format!(
        "sandbox {sandbox_id} is {state} but its terminal row could not be written ({err}); the \
         next daemon start's reconcile closes it"
    ))
}

/// The accept loops of one VM on any of the three VM tiers, owned as ONE construction:
/// the loops end only when aborted (a 9p share's also with its one connection), and
/// dropping this aborts them all. Built
/// BEFORE the first loop is spawned and moved into the `ActiveVm`, so a
/// `create` that fails or is cancelled between its spawns and the insert ends
/// them too. A loop owns its listener. On macOS that listener holds a strong
/// reference to its VM and never errors (ruling rr-avf-port-s1-6), so a loop
/// left running would keep the VM, its console and the drainer thread for the
/// daemon's life (`future/0323` by another route); on Firecracker and Windows it
/// would keep the listeners, which outlive the VM. A `JoinSet` aborts its tasks on
/// drop; this type names that decision, and the pin
/// `dropping_the_accept_tasks_aborts_every_loop` drives it.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
struct AcceptTasks(tokio::task::JoinSet<()>);

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
impl AcceptTasks {
    fn new() -> Self {
        Self(tokio::task::JoinSet::new())
    }

    /// Spawn one accept loop under this owner.
    fn spawn(&mut self, accept_loop: impl Future<Output = ()> + Send + 'static) {
        self.0.spawn(accept_loop);
    }

    /// Abort the loops and wait until they are gone. A loop that is at work on
    /// another thread goes on until its next pause: the control loop can still
    /// store the sandbox's channel then, so a close clears that map after this.
    /// A listener's drop is part of a loop's end, and on macOS it waits for the
    /// VM's queue, so this waits at most [`LOOPS_END_BOUND`]; the loops stay
    /// aborted. The bound covers this wait only: on macOS the release of the
    /// VM itself, later in the close, waits for the same queue without one.
    async fn end(&mut self, sandbox_id: SandboxId) {
        self.end_within(LOOPS_END_BOUND, sandbox_id).await;
    }

    /// [`Self::end`] over its bound, so a test need not wait for it.
    async fn end_within(&mut self, bound: std::time::Duration, sandbox_id: SandboxId) {
        if tokio::time::timeout(bound, self.0.shutdown())
            .await
            .is_err()
        {
            tracing::warn!(
                sandbox_id = %sandbox_id,
                bound_secs = bound.as_secs(),
                "the sandbox's accept loops were aborted but have not ended in time; closing \
                 the sandbox goes on without them"
            );
        }
    }

    /// Whether there are loops and none has ended.
    #[cfg(all(test, target_os = "linux"))]
    fn are_running(&mut self) -> bool {
        !self.0.is_empty() && self.0.try_join_next().is_none()
    }
}

/// How long a close waits for its aborted accept loops ([`AcceptTasks::end`]).
/// Chosen, not measured: an aborted loop ends at its next pause.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
const LOOPS_END_BOUND: std::time::Duration = std::time::Duration::from_secs(5);

/// How many new tries a supervisor makes for a terminal row whose first write
/// failed. With `gate::wall_clock_retry_backoff` they come after 10, 20, 40, 80
/// and 160 s, about five minutes in all. Chosen, not measured: longer than a
/// passing lock or a disk that is cleared again, and it ends.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
const ROW_WRITE_RETRIES: u32 = 5;

/// The terminal row of an exit that a supervisor owns and could not write yet
/// (future/0238). ONE copy for the four backends.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[must_use = "the row stays ACTIVE unless `retry` runs"]
struct UnwrittenRow {
    sandbox_id: SandboxId,
    /// The time of the first write, after the walk-back; a later try writes it
    /// too.
    when: time::OffsetDateTime,
    reason: TerminationReason,
    /// The terminal event, if the audit log did not take it either.
    event: Option<proxenos_audit::AuditEvent>,
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
impl UnwrittenRow {
    /// The first write, under the exit gate. `None`: the row is closed. The
    /// caller hands the terminal event to [`Self::append`] either way, so a
    /// proxd that stops before a later try has recorded the exit if it could.
    async fn write(
        store: &crate::store::SandboxStore,
        sandbox_id: SandboxId,
        reason: &TerminationReason,
    ) -> Option<Self> {
        let when = time::OffsetDateTime::now_utc();
        let error = store
            .mark_sandbox_terminated(sandbox_id, when, reason.clone())
            .await
            .err()?;
        tracing::warn!(
            sandbox_id = %sandbox_id,
            reason = crate::codec::termination_reason_str(reason),
            %error,
            tries = ROW_WRITE_RETRIES,
            "supervisor released the sandbox, but could not write its terminal row; trying again"
        );
        Some(Self {
            sandbox_id,
            when,
            reason: reason.clone(),
            event: None,
        })
    }

    /// Append the exit's terminal event, under the exit gate, after
    /// [`Self::write`] gave `unwritten`. An event that the log does not take
    /// stays with an unwritten row, for its new tries; without one the loss is
    /// logged.
    async fn append(
        unwritten: Option<Self>,
        audit: &dyn proxenos_audit::AuditLog,
        event: proxenos_audit::AuditEvent,
    ) -> Option<Self> {
        use proxenos_audit::AuditLogExt as _;
        let Some(mut row) = unwritten else {
            audit.append_or_log(event).await;
            return None;
        };
        if let Err(error) = audit.append(event.clone()).await {
            tracing::warn!(
                sandbox_id = %row.sandbox_id,
                kind = %event.kind,
                %error,
                "supervisor could not append the sandbox's terminal event; trying again before \
                 its terminal row"
            );
            row.event = Some(event);
        }
        Some(row)
    }

    /// One new try. The event goes first: a closed row is not looked at by the
    /// next start's reconcile, which records the end of an ACTIVE one. A late
    /// entry carries the time of its append; the row holds the time of the end.
    /// If an append's commit reports an error although it landed, the next try
    /// appends the event a second time.
    async fn try_again(
        &mut self,
        store: &crate::store::SandboxStore,
        audit: &dyn proxenos_audit::AuditLog,
    ) -> Result<(), SandboxError> {
        if let Some(event) = &self.event {
            let appended = audit.append(event.clone()).await;
            appended.map_err(|e| SandboxError::Backend(format!("audit append: {e}")))?;
            self.event = None;
        }
        store
            .mark_sandbox_terminated(self.sandbox_id, self.when, self.reason.clone())
            .await
    }

    /// The new tries. Call it with the exit gate given back: the active entry
    /// is gone, so no other path can claim this row, and a `destroy()` that
    /// waits on the gate must not wait for these. One ERROR when all fail; the
    /// row then stays ACTIVE until the next start's reconcile.
    async fn retry(
        mut self,
        store: &crate::store::SandboxStore,
        audit: &dyn proxenos_audit::AuditLog,
        backoff: fn(u32) -> std::time::Duration,
    ) {
        let mut attempt = 1;
        loop {
            tokio::time::sleep(backoff(attempt)).await;
            match self.try_again(store, audit).await {
                Ok(()) => {
                    tracing::info!(
                        sandbox_id = %self.sandbox_id,
                        attempt,
                        "supervisor: the sandbox's terminal row is written"
                    );
                    return;
                }
                Err(_) if attempt < ROW_WRITE_RETRIES => attempt += 1,
                Err(error) => {
                    tracing::error!(
                        sandbox_id = %self.sandbox_id,
                        reason = crate::codec::termination_reason_str(&self.reason),
                        %error,
                        attempt,
                        event_recorded = self.event.is_none(),
                        "supervisor released the sandbox, but its terminal row write failed; the \
                         row stays ACTIVE until the next daemon start's reconcile orphans it — a \
                         destroy will not close it (future/0238)"
                    );
                    return;
                }
            }
        }
    }
}

/// Build the `sandbox.destroyed` audit payload. Shared by all native backends.
fn destroyed_payload(
    sandbox_id: SandboxId,
    reason: &str,
    authorizing_capability: &str,
) -> SandboxDestroyedPayload {
    SandboxDestroyedPayload {
        sandbox_id: sandbox_id.to_string(),
        reason: reason.to_string(),
        authorizing_capability: authorizing_capability.to_string(),
    }
}

/// The one terminal event a supervisor appends for the exit it recorded as
/// `reason`. `Killed { signal: 9 }` reaches a supervisor only through the
/// destroy hint, so with a record on the gate the exit is that destroy's,
/// landed after it gave up, and is audited as `destroy()` itself would have
/// (`owed/release-readiness/t11/06`). Every other exit, a create rollback's
/// late kill included, is `sandbox.unexpected_termination`: a reason that
/// outranks the hint is carried by that event alone.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn supervisor_terminal_event(
    gate: &gate::ExitGate,
    sandbox_id: SandboxId,
    reason: &TerminationReason,
    exit_code: i32,
    owner: UserId,
    actor_sandbox: Option<SandboxId>,
) -> proxenos_audit::AuditEvent {
    if *reason == (TerminationReason::Killed { signal: 9 })
        && let Some(record) = gate.destroy_record()
    {
        let payload = destroyed_payload(sandbox_id, &record.reason, &record.authorizing_capability);
        return proxenos_audit::build_event(payload, Some(owner), None, None, None);
    }
    let payload = SandboxUnexpectedTerminationPayload {
        sandbox_id: sandbox_id.to_string(),
        termination_reason: crate::codec::termination_reason_str(reason).to_string(),
        exit_code,
    };
    proxenos_audit::build_event(payload, Some(owner), None, None, actor_sandbox)
}

/// Every `sandbox.destroyed` in `audit`, as the record it carries.
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
async fn destroyed_records(
    audit: &std::sync::Arc<dyn proxenos_audit::AuditLog>,
) -> Vec<gate::DestroyRecord> {
    use prost::Message as _;
    audit
        .query(proxenos_audit::AuditQuery {
            event_kind: Some("sandbox.destroyed".into()),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_iter()
        .map(|e| {
            let payload = SandboxDestroyedPayload::decode(e.payload.as_slice()).unwrap();
            gate::DestroyRecord {
                authorizing_capability: payload.authorizing_capability,
                reason: payload.reason,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`AcceptTasks::end`] returns only when a loop that is still at work has
    /// ended, and for one that does not end it stops waiting at its bound.
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn ending_the_accept_tasks_waits_for_them_up_to_a_bound() {
        use std::sync::mpsc;
        use std::time::Duration;

        for (bound, ends_in_time) in [
            (Duration::from_secs(20), true),
            (Duration::from_millis(50), false),
        ] {
            let (working_tx, working) = mpsc::channel();
            let (go_on, wait) = mpsc::channel::<()>();
            let (ended_tx, ended) = mpsc::channel();
            let mut accept = AcceptTasks::new();
            accept.spawn(async move {
                working_tx.send(()).unwrap();
                let _ = wait.recv();
                std::thread::sleep(Duration::from_millis(100));
                // In the second case nobody listens any more by then.
                let _ = ended_tx.send(());
            });
            working.recv().unwrap();
            let go_on = (!ends_in_time).then_some(go_on);
            accept
                .end_within(bound, SandboxId(uuid::Uuid::new_v4()))
                .await;
            assert_eq!(ended.try_recv().is_ok(), ends_in_time);
            drop(go_on);
        }
    }

    /// owed/release-readiness/t11/06: the supervisor's event is the destroy's
    /// own only when the reason is the hint's AND a destroy left its record.
    ///
    /// Discrimination: without the reason test the outranking rows read
    /// `sandbox.destroyed`; without the record arm the first row reads
    /// `sandbox.unexpected_termination`.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn supervisor_terminal_event_table() {
        use prost::Message as _;
        let killed = || TerminationReason::Killed { signal: 9 };
        let record = gate::DestroyRecord {
            authorizing_capability: "cap-1".into(),
            reason: "operator".into(),
        };
        let id = SandboxId(uuid::Uuid::new_v4());
        let owner = UserId(uuid::Uuid::new_v4());
        for (what, reason, record, destroyed) in [
            ("a destroy's late kill", killed(), Some(&record), true),
            ("a create rollback's late kill", killed(), None, false),
            (
                "the guest's own exit",
                TerminationReason::Graceful,
                None,
                false,
            ),
            (
                "OOM evidence outranks the hint",
                TerminationReason::MemoryLimitExceeded,
                Some(&record),
                false,
            ),
            (
                "the wall clock outranks the hint",
                TerminationReason::WallClockExceeded,
                Some(&record),
                false,
            ),
            (
                "a backend error outranks the hint",
                TerminationReason::BackendError("vm entered paused state unexpectedly".into()),
                Some(&record),
                false,
            ),
        ] {
            let gate = gate::ExitGate::default();
            gate.mark_destroy_signalled(record.cloned());
            let event = supervisor_terminal_event(&gate, id, &reason, -1, owner, Some(id));
            assert_eq!(event.actor_user, Some(owner), "{what}");
            if destroyed {
                assert_eq!(event.kind, "sandbox.destroyed", "{what}");
                assert_eq!(
                    SandboxDestroyedPayload::decode(event.payload.as_slice()).unwrap(),
                    destroyed_payload(id, "operator", "cap-1"),
                    "{what}"
                );
                assert_eq!(event.actor_sandbox, None, "{what}: as destroy() builds it");
            } else {
                assert_eq!(event.kind, "sandbox.unexpected_termination", "{what}");
                assert_eq!(
                    SandboxUnexpectedTerminationPayload::decode(event.payload.as_slice()).unwrap(),
                    SandboxUnexpectedTerminationPayload {
                        sandbox_id: id.to_string(),
                        termination_reason: crate::codec::termination_reason_str(&reason)
                            .to_string(),
                        exit_code: -1,
                    },
                    "{what}"
                );
                assert_eq!(event.actor_sandbox, Some(id), "{what}");
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn guest_run_dir_mount_reservation_table() {
        let mounts_at = |guest: &str| {
            [
                crate::Mount::Bind {
                    host: "/host/workspace".into(),
                    guest: guest.into(),
                    readonly: false,
                },
                crate::Mount::Bind {
                    host: "/host/reference".into(),
                    guest: guest.into(),
                    readonly: true,
                },
                crate::Mount::Tmpfs {
                    guest: guest.into(),
                    size_bytes: 1 << 20,
                },
            ]
        };
        for guest in [
            "/",
            "/run",
            "/run/proxenos",
            "/run/proxenos/workspace",
            "/run//./proxenos/",
            "/scratch/../run/proxenos",
            "/../../run/proxenos",
            "/run/proxenos/workspace/..",
            "/var/run",
            "/var/run/proxenos",
            "/var//./run/proxenos/workspace",
            "/var/run/..",
            "/var/run/../run/proxenos",
        ] {
            for mount in mounts_at(guest) {
                let error = validate_guest_run_dir_mounts(&[mount]).unwrap_err();
                assert!(
                    matches!(&error, SandboxError::InvalidSpec(message)
                        if message.contains(guest) && message.contains("reserved guest run directory /run/proxenos")),
                    "{guest}: expected the typed mount refusal, got {error:?}"
                );
            }
        }
        for guest in [
            "/workspace",
            "/scratch",
            "/run/proxenos-data",
            "/run/proxenos2/workspace",
            "/var/run/proxenos-data",
            "/var/run/../workspace",
            "/run/proxenos/../../workspace",
        ] {
            for mount in mounts_at(guest) {
                validate_guest_run_dir_mounts(&[mount])
                    .unwrap_or_else(|error| panic!("{guest}: {error}"));
            }
        }
        validate_guest_run_dir_mounts(&[
            crate::Mount::DaemonSocket,
            crate::Mount::InferenceSocket,
            crate::Mount::AgentSocket {
                capability_id: None,
                forward_target_device_uuid: None,
                forward_capability_id: None,
            },
        ])
        .expect("the platform's own channel directives do not claim recipe storage");
    }

    /// R24 (repo-correctness hardening): a spec env literal that could forge a
    /// separate kernel-cmdline token is refused at create.
    ///
    /// The injected literal lands on a LINUX KERNEL COMMAND LINE, which the
    /// guest parses with `split_whitespace`, so one space in a value forges
    /// arbitrary additional tokens — `init=/bin/sh` replaces PID 1 before the
    /// entrypoint exists to defend itself. There is no escape mechanism the
    /// parse would honour, so refusal is the only correct behaviour.
    #[test]
    fn a_value_that_could_forge_a_cmdline_token_is_refused() {
        // The finding's own payloads.
        for hostile in [
            "x init=/bin/sh",
            "x proxenos.seccomp=off",
            "x proxenos.mount9p.0=tag:/:rw",
            // Not ASCII space: the guest's `split_whitespace` is UNICODE.
            "x\u{00a0}init=/bin/sh",
            "x\tinit=/bin/sh",
            "x\ninit=/bin/sh",
            "x\u{000b}y",
            "x\u{2028}y",
            // Control characters can terminate or corrupt the line.
            "x\0y",
            // The guest KERNEL's byte-wise `isspace`: 0xA0 inside UTF-8, as
            // the second byte (`à` C3 A0, `Ġ` C4 A0) or the third (U+08A0,
            // E0 A2 A0).
            "x\u{e0}lsm=capability",
            "x\u{120}y",
            "x\u{8a0}y",
            // The kernel's quoting character.
            "a\"b",
            "\"",
        ] {
            assert!(
                validate_cmdline_env_literal("SAFE_NAME", hostile).is_err(),
                "must refuse value {hostile:?}"
            );
        }

        // Names are POSIX-grammar; anything else could carry a separator or an
        // extra `=`.
        for bad_name in [
            "",
            "1LEADING_DIGIT",
            "has space",
            "has=equals",
            "has-dash",
            "próxenos",
        ] {
            assert!(
                validate_cmdline_env_literal(bad_name, "safe").is_err(),
                "must refuse name {bad_name:?}"
            );
        }

        // And the shapes real recipes use must still pass.
        for (name, value) in [
            ("PATH", "/usr/local/bin:/usr/bin:/bin"),
            ("HTTPS_PROXY", "http://10.0.2.100:3128"), // private-address: fixture
            ("NO_PROXY", "localhost,127.0.0.1,::1"),
            ("PROXENOS_LANDLOCK_RW_PATHS", "/tmp:/workspace:/home/agent"),
            ("_LEADING_UNDERSCORE", ""),
            ("ANTHROPIC_BASE_URL", "http://proxenos.broker:8645/v1"),
            // Non-ASCII text whose UTF-8 holds no 0xA0 byte: the kernel reads
            // it whole, so it stays admitted (the byte rule, not ASCII-only).
            ("GIT_AUTHOR_NAME", "José"),
            ("GREETING", "naïve-日本語"),
            ("SINGLE_QUOTED", "it's"),
        ] {
            assert!(
                validate_cmdline_env_literal(name, value).is_ok(),
                "must admit {name}={value}"
            );
        }
    }

    /// The refusal is typed (`InvalidSpec` -> `bad_request` on the wire) and
    /// never echoes the value, which is caller-controlled and may hold a secret.
    #[test]
    fn the_refusal_is_typed_and_does_not_echo_the_value() {
        let err = validate_cmdline_env_literal("TOKEN", "secret-bytes init=/bin/sh")
            .expect_err("must refuse");
        assert!(matches!(err, SandboxError::InvalidSpec(_)));
        let rendered = err.to_string();
        assert!(rendered.contains("TOKEN"), "the NAME identifies the entry");
        assert!(
            !rendered.contains("secret-bytes"),
            "the VALUE must never be echoed: {rendered}"
        );
    }

    /// The refusal boundary is the kernel's: a line it keeps whole passes,
    /// one byte more is refused, and the refusal names the byte count and
    /// the thing to trim. A realistic line sits well inside.
    #[test]
    fn the_cmdline_ceiling_is_what_the_kernel_keeps() {
        let realistic = format!(
            "proxenos.sandbox_id={id} proxenos.nonce={nonce} proxenos.transport=vsock \
             proxenos.seccomp=allowlist console=ttyS0 reboot=k panic=1 pci=off root=/dev/vda \
             ro init=/sbin/proxenos-init proxenos.env.0=PATH=/usr/bin:/bin \
             proxenos.env.1=PROXENOS_LANDLOCK_RW_PATHS=/tmp:/workspace",
            id = "00000000-0000-0000-0000-000000000000",
            nonce = "00".repeat(32),
        );
        assert!(check_kernel_cmdline_budget(&realistic, KERNEL_COMMAND_LINE_BYTES).is_ok());
        assert!(realistic.len() < KERNEL_COMMAND_LINE_BYTES / 2);

        assert_eq!(KERNEL_COMMAND_LINE_BYTES, 2047);
        assert!(check_kernel_cmdline_budget(&"a".repeat(2047), KERNEL_COMMAND_LINE_BYTES).is_ok());
        let err = check_kernel_cmdline_budget(&"a".repeat(2048), KERNEL_COMMAND_LINE_BYTES)
            .expect_err("2048 is truncated");
        assert!(matches!(err, SandboxError::InvalidSpec(_)));
        let rendered = err.to_string();
        assert!(rendered.contains("2048 bytes"), "{rendered}");
        assert!(rendered.contains("extra_env"), "{rendered}");
    }
}
