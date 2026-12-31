// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`FirecrackerBackend`] — the Linux micro-VM sandbox backend
//! (byzantion/8.1, ADR 0023): one Firecracker micro-VM per sandbox,
//! the structural twin of `native_macos_vm` (AVF) and
//! `native_windows_vm` (HCS).
//!
//! The VMM is an **external process** driven over its Unix-socket JSON
//! API — process spawn + UDS + serde_json, all safe Rust (ADR 0023
//! decision 1) but for ONE `pre_exec` that keeps the harness image's lock
//! descriptor open across the VMM's exec (the operator's D13 ruling,
//! 2026-10-20). The control channel is
//! Firecracker's hybrid vsock: the guest entrypoint dials `AF_VSOCK`
//! CID 2 port 52000 exactly as under AVF/HCS (`proxenos.transport=vsock`,
//! the unchanged in-guest ABI), and the connection surfaces host-side
//! on the per-VM mux socket `<uds>_52000`, which this backend binds
//! **before** `InstanceStart` (the HCS bind-before-start posture — no
//! post-start accept race). Attribution reuses the frozen vsock path:
//! `Attribution::register_vsock(cid, id)` at create,
//! `PeerAttribution::peer_kind() == "cid"` — `lookup_vsock` returns a
//! sandbox on Linux for the first time.
//!
//! Structural deltas from the VM twins, each deliberate:
//!
//! - **Reconcile is kill-based** (PRD ledger 8): a `firecracker` child
//!   can outlive proxd, unlike AVF's in-process VMs (the VM of an idle
//!   guest ends itself about a second after proxd, one whose guest is
//!   stuck does not: owed/release-readiness/t11/16). So
//!   `reconcile_at_startup` identity-checks each surviving row's
//!   `fc_<pid>_<starttime>` handle (the PID-reuse guard) and
//!   `killpg`s matching groups before the shared orphan body runs.
//!   A VMM whose create never reached its row is found by the record
//!   of that handle in its folder.
//!   Its kills are group-scoped, never a raw `kill(pid)`; `destroy`
//!   signals the VMM through the pidfd it took at spawn.
//! - **The supervisor owns the child** and gets a REAL exit signal
//!   (`wait()`), racing the wall-clock — see
//!   `super::fc_supervisor_task`.
//! - **Host `Bind` mounts ride a 9p share** (byzantion/9.3, ADR
//!   0026): Firecracker has no virtio-fs, so each `Bind` is
//!   served in-daemon as a 9P2000.L share over the guest mux (one extra
//!   listener per share, `v.sock_5200{3+i}`; see the `fc_shares`
//!   module). For a read-only one the server's side refuses every
//!   change, whatever the guest does. `Tmpfs` rides the
//!   existing `proxenos.tmpfs.<i>` tokens; `DaemonSocket`/`InferenceSocket`
//!   are vsock, never mounts (the AVF arm).
//!
//! The egress (52001) and inference (52002) mux listeners are bound
//! with control (guest-ABI stability). As of byzantion/8.4 their
//! accepted connections feed the EXISTING per-sandbox CONNECT proxy
//! and endpoint dispatch (PRD ledger 13 — the AVF wiring on muxes;
//! the proxy and dispatch code are shared across backends and
//! unmodified). An unwired dep, or a sandbox outside the gate (no
//! `DnsAllowList` policy / no `Mount::InferenceSocket`), keeps the
//! 8.2 accept-and-drop posture — fail-closed (the guest is NIC-less;
//! the muxes are its only conceivable path off-box).

use crate::attach::{AttachCommand, AttachSession};
use crate::attribution::Attribution;
use crate::backend::CreateActor;
use crate::backend::control_host::{
    ControlHost, ControlListener, PeerAttribution, PendingClientFiles, PendingCredentials,
    ReconcileReport, orphan_active_rows, serve_control_listener,
};
use crate::backend::fc_api::FcApiClient;
use crate::backend::gate::{DESTROY_KILL_BOUND, DestroyRecord, ExitGate};
use crate::backend::host_posture::{self, VMM_PIDFD_REQUIREMENT};
use crate::backend::kernel_features::{LandlockSupport, probe_landlock_support};
use crate::backend::proc_stat::read_proc_stat;
use crate::egress::EgressProxy;
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecStop, ExecutionReport, Signal};
use crate::inference::{InferenceChannelHandle, InferenceConnectionSink};
use crate::pieces::DataPorts;
use crate::record::SandboxRecord;
use crate::sandbox::{Sandbox, SandboxKind, TerminationReason};
use crate::spec::{Mount, NetworkingMode, SandboxKindRequest, SandboxSpec};
use crate::store::SandboxStore;
use crate::supervisor::{SandboxControlHello, SandboxSupervisor};
use async_trait::async_trait;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_capabilities::CapabilityCheckPass;
use proxenos_credentials::Broker;
use proxenos_ipc::{Connection, PeerInfo};
use proxenos_proto::audit::{SandboxCreateFailedPayload, SandboxCreatedPayload};
use proxenos_types::{SandboxId, SessionId, TaskId, UserId};
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use time::OffsetDateTime;
use tokio::net::UnixListener;
use tokio::sync::RwLock;
use uuid::Uuid;

// The pinned line, its floor and the pure check live in `firecracker_version`,
// which `proxenos-doctor` compiles in via `#[path]`: one rule, two binaries.
pub use super::firecracker_version::{
    FIRECRACKER_MIN_PATCH, FIRECRACKER_PINNED_VERSION_LINE, version_line_matches_pin,
};

/// The remedy for a missing or wrong `firecracker` binary. A LOCKSTEP COPY
/// lives in `proxenos-doctor`'s Linux `virtualization` arm (that binary is
/// backend-crate-free); its test reads this file and fails if they drift.
pub const FIRECRACKER_BINARY_REMEDY: &str = "a Linux proxd bundle ships the pinned VMM beside \
     proxd, so unset a PROXENOS_FIRECRACKER_BINARY or config.toml `firecracker_binary` \
     override that points elsewhere; a source checkout fetches the pinned VMM with \
     assets/firecracker-vmm/fetch.sh and points that override at it";

/// Why the tier is absent on a host without `/dev/kvm`. A LOCKSTEP COPY
/// lives in `proxenos-doctor` beside [`FIRECRACKER_BINARY_REMEDY`]'s.
pub const KVM_MISSING_REASON: &str = "/dev/kvm does not exist on this host (the kernel \
     exposes no hardware virtualization: the kvm module is not loaded, virtualization is \
     off in firmware, or this is a VM without nested virtualization); on Linux every \
     sandbox needs it. proxd itself starts and runs without it";

/// Why there is no tier on a processor that is not x86-64, whatever else the
/// host has. A LOCKSTEP COPY lives in `proxenos-doctor` beside the others.
pub const ARCH_REASON: &str = "Proxenos has no sandbox for Linux on ARM yet: its virtual machine \
     is built for x86-64.";

/// Why the tier is absent when the embedded guest image is empty. A bundle
/// always embeds the guest, so only a source-built proxd lacks one.
pub const EMPTY_GUEST_IMAGE_REASON: &str = "embedded Firecracker guest image is empty: this \
     proxd was built without it (a Linux proxd bundle embeds it; a source build needs \
     PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE=<path to proxenos-firecracker-guest.tar.zst>, \
     see assets/firecracker-guest/build.sh)";

/// A host-probe failure — one reason the micro-VM tier is absent on this
/// daemon. The `Display` text is what the daemon logs, what the registry's
/// `TierUnavailable` refusal carries (ledger 4: the typed refusal names the
/// missing prerequisite and the remedy) and what a ping's answer gives the app
/// to show.
#[derive(Debug, thiserror::Error)]
pub enum FirecrackerProbeError {
    /// `/dev/kvm` does not exist: the host exposes no hardware
    /// virtualization to this kernel. Most such hosts never wanted the
    /// tier, so the text says what is missing rather than a group fix.
    #[error("{KVM_MISSING_REASON}")]
    KvmMissing,
    /// `/dev/kvm` exists but could not be opened read-write.
    #[error("/dev/kvm not usable: {detail} (on 0660-KVM distros, add the user to the `kvm` group)")]
    Kvm {
        /// The underlying open error.
        detail: String,
    },
    /// The pinned binary is missing or not executable.
    #[error("firecracker binary not runnable at `{path}`: {detail} ({FIRECRACKER_BINARY_REMEDY})")]
    Binary {
        /// The path (or PATH-resolved name) that failed to run.
        path: PathBuf,
        /// The underlying spawn error.
        detail: String,
    },
    /// The host cannot open, wait on or signal through a pidfd, which
    /// `destroy` signals and observes the VMM through
    /// (owed/release-readiness/t11/01).
    #[error("pidfd unavailable: {detail} ({VMM_PIDFD_REQUIREMENT})")]
    Pidfd {
        /// The failing call and its error.
        detail: String,
    },
    /// The state directory is too long for a sandbox's sockets
    /// (owed/release-readiness/t7/07).
    #[error("{refusal}")]
    SocketPath {
        /// [`host_posture::socket_path_refusal`]'s text.
        refusal: String,
    },
    /// The binary runs but reports a version outside the pinned line, or
    /// below its floor.
    #[error(
        "firecracker version refused: `{path}` reports {found:?}; the micro-VM tier \
         requires {FIRECRACKER_PINNED_VERSION_LINE}{FIRECRACKER_MIN_PATCH} or a later \
         {FIRECRACKER_PINNED_VERSION_LINE}x, the one release line that this proxd supports \
         ({FIRECRACKER_BINARY_REMEDY})"
    )]
    Version {
        /// The binary that answered `--version`.
        path: PathBuf,
        /// Its first output line, verbatim.
        found: String,
    },
}

/// Whether the daemon offers the micro-VM tier, and if not, why.
#[derive(Debug, PartialEq, Eq)]
pub enum TierDecision {
    /// Every prerequisite holds.
    Offered,
    /// At least one prerequisite is missing; the reason names EVERY one, so
    /// fixing the first does not restart into a second (`future/0185`).
    Absent(String),
}

/// The reason that takes the place of one whose path would show a key of the
/// local model port: the reasons go into the log, into a refusal and into the
/// answer to a ping, which the app shows on the screen.
const KEY_IN_A_PATH_REASON: &str = "the path of firecracker or of the state directory holds what \
    looks like a key, and is not shown: take the key out of firecracker_binary in config.toml, \
    PROXENOS_FIRECRACKER_BINARY or --state-dir";

/// The tier decision over the five startup checks. Pure, so every
/// combination is table-tested without `/dev/kvm`. The tier is OFFERED iff
/// `/dev/kvm` opens read-write AND the pinned binary answers AND the host
/// supports pidfds AND the state directory leaves room for a sandbox's
/// sockets AND the embedded guest unpacked. On a processor that is not
/// `x86_64` none of these can help, so that is the only reason given.
pub fn tier_decision(
    x86_64: bool,
    kvm: Result<(), FirecrackerProbeError>,
    binary: Result<(), FirecrackerProbeError>,
    pidfd: Result<(), FirecrackerProbeError>,
    socket_path: Result<(), FirecrackerProbeError>,
    image_ready: bool,
) -> TierDecision {
    if !x86_64 {
        return TierDecision::Absent(ARCH_REASON.into());
    }
    let mut reasons: Vec<String> = [kvm.err(), binary.err(), pidfd.err(), socket_path.err()]
        .into_iter()
        .flatten()
        .map(|e| e.to_string())
        .map(|reason| match proxenos_ipc::shows_a_key(&reason) {
            true => KEY_IN_A_PATH_REASON.to_string(),
            false => reason,
        })
        .collect();
    if !image_ready {
        reasons.push(EMPTY_GUEST_IMAGE_REASON.to_string());
    }
    // Each reason may hold "; " itself, so more than one is numbered and
    // joined by " | ", which no reason text holds.
    match reasons.len() {
        0 => TierDecision::Offered,
        1 => TierDecision::Absent(reasons.remove(0)),
        n => TierDecision::Absent(format!(
            "{n} prerequisites missing: {}",
            reasons
                .iter()
                .enumerate()
                .map(|(i, r)| format!("({}) {r}", i + 1))
                .collect::<Vec<_>>()
                .join(" | ")
        )),
    }
}

/// `/dev/kvm` opens read-write.
pub fn probe_kvm() -> Result<(), FirecrackerProbeError> {
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/kvm")
    {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(FirecrackerProbeError::KvmMissing)
        }
        Err(e) => Err(FirecrackerProbeError::Kvm {
            detail: e.to_string(),
        }),
    }
}

/// The host allows the pidfd calls `destroy` stops a VMM with: open one
/// (non-blocking, the flag spawn opens the VMM's with), wait on it without
/// reaping, and signal through it. `destroy` reaches the VMM only that way,
/// so a host without them gets no tier. Readability is not probed
/// ([`host_posture::probe::vmm_pidfd`] says why).
pub fn probe_pidfd() -> Result<(), FirecrackerProbeError> {
    host_posture::probe::vmm_pidfd().map_err(|detail| FirecrackerProbeError::Pidfd { detail })
}

/// Every socket a sandbox under `state_dir` binds fits Linux's limit. The nil
/// id stands in for a sandbox's.
pub fn probe_socket_path(state_dir: &Path) -> Result<(), FirecrackerProbeError> {
    match host_posture::micro_vm_socket_refusal(state_dir, &Uuid::nil().to_string()) {
        None => Ok(()),
        Some(refusal) => Err(FirecrackerProbeError::SocketPath { refusal }),
    }
}

/// The socket path the state-directory check measures is the longest one: the
/// mux socket of the highest port this backend binds. Every mux port is 5
/// digits, so the other muxes' names are as long.
const _: () = assert!(FirecrackerBackend::MAX_MUX_PORT == host_posture::MICRO_VM_MAX_MUX_PORT);

/// The pinned `firecracker` binary runs and reports a version the floor
/// accepts ([`version_line_matches_pin`]).
pub fn probe_binary_version(binary: &Path) -> Result<(), FirecrackerProbeError> {
    let output = std::process::Command::new(binary)
        .arg("--version")
        .output()
        .map_err(|e| FirecrackerProbeError::Binary {
            path: binary.to_path_buf(),
            detail: e.to_string(),
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    match version_line_matches_pin(&stdout) {
        Ok(()) => Ok(()),
        Err(found) => Err(FirecrackerProbeError::Version {
            path: binary.to_path_buf(),
            found,
        }),
    }
}

/// The persisted `backend_handle` for a Firecracker sandbox:
/// `fc_<pid>_<starttime>`, where `starttime` is `/proc/<pid>/stat`
/// field 22 (clock ticks since boot at process start) — the PID-reuse
/// guard reconcile identity-checks before any kill (ledger 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FcHandle {
    /// The VMM's PID — also its process-group id (`process_group(0)`).
    pub pid: i32,
    /// `/proc/<pid>/stat` field 22 at spawn (the PID-reuse guard).
    pub starttime: u64,
}

impl FcHandle {
    /// The persisted `backend_handle` string, `fc_<pid>_<starttime>`.
    pub fn format(&self) -> String {
        format!("fc_{}_{}", self.pid, self.starttime)
    }

    /// Reverse of [`Self::format`]. `None` for strings no shipped
    /// milestone has recorded.
    pub fn parse(s: &str) -> Option<Self> {
        let rest = s.strip_prefix("fc_")?;
        let (pid, starttime) = rest.split_once('_')?;
        Some(Self {
            pid: pid.parse().ok()?,
            starttime: starttime.parse().ok()?,
        })
    }

    /// Whether `/proc/<pid>` names a live process whose start time
    /// matches — i.e. the handle still refers to the process it was
    /// minted for, not a recycled PID.
    pub fn identity_matches(&self) -> bool {
        self.identity_matches_checked().unwrap_or(false)
    }

    fn identity_matches_checked(&self) -> std::io::Result<bool> {
        Ok(read_proc_stat(self.pid)?.is_some_and(|stat| stat.starttime == self.starttime))
    }

    /// [`Self::identity_matches_checked`], and the process has not ended. A
    /// zombie only waits to be reaped, but the state is the main thread's alone:
    /// while another thread is stuck, the process keeps its memory and its locks.
    fn still_runs(&self) -> std::io::Result<bool> {
        let Some(stat) = read_proc_stat(self.pid)? else {
            return Ok(false);
        };
        if stat.starttime != self.starttime {
            return Ok(false);
        }
        if !matches!(stat.state, b'Z' | b'X') {
            return Ok(true);
        }
        match std::fs::read_dir(format!("/proc/{}/task", self.pid)) {
            Ok(threads) => Ok(threads.count() > 1),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }
}

/// `starttime` (field 22) from `/proc/<pid>/stat`, or `None` when the
/// process is gone or the file is unreadable. Parsed after the LAST
/// `)` — `comm` (field 2) may itself contain spaces and parentheses.
pub fn read_proc_starttime(pid: i32) -> Option<u64> {
    read_proc_stat(pid)
        .ok()
        .flatten()
        .map(|stat| stat.starttime)
}

/// Send SIGKILL to a whole process group, preserving the syscall result. The
/// kill primitive of every site that owns the un-`wait()`ed child (the
/// wall-clock arm, the create rollbacks before the sandbox is registered) and
/// of reconcile — never a raw
/// `kill(pid)` (ledger 8).
/// `destroy` signals through the VMM's pidfd instead (R16). Safe rustix
/// wrapper, no `unsafe`.
pub(super) fn killpg_sigkill(pgid: i32) -> rustix::io::Result<()> {
    let pid = rustix::process::Pid::from_raw(pgid).ok_or(rustix::io::Errno::INVAL)?;
    rustix::process::kill_process_group(pid, rustix::process::Signal::KILL)
}

/// How long `create` waits for Firecracker's API as a whole, from its socket to
/// the answer to `InstanceStart`. A whole live test on a nested machine, a start
/// included, takes seconds; the bound only ends a create that would never end.
const CONFIGURE_DEADLINE: Duration = Duration::from_secs(60);

/// Reap the VMM that a create rollback has just killed, and say whether its end
/// was seen. Bounded, so that a VMM which does not end cannot hold the create;
/// tokio reaps it later then.
async fn reap_killed_vmm(child: &mut tokio::process::Child, sandbox_id: SandboxId) -> bool {
    let ended = tokio::time::timeout(DESTROY_KILL_BOUND, child.wait())
        .await
        .is_ok_and(|status| status.is_ok());
    if !ended {
        tracing::warn!(
            sandbox_id = %sandbox_id,
            pid = ?child.id(),
            "create: the killed VMM was not seen to end within {}s; until it does, it keeps \
             its memory and the lock on its harness image. Its folder stays: the next start \
             of proxd finds it by the record there, if that could be written",
            DESTROY_KILL_BOUND.as_secs()
        );
    }
    ended
}

/// The file in a sandbox's folder that names its VMM, from the spawn on. The
/// `sandboxes` row is written only after `InstanceStart`, so without it a proxd
/// that ends in the middle of a create would leave a VMM that no later start
/// finds (owed/release-readiness/t11/17).
const VMM_RECORD: &str = "vmm";

/// Longer than any handle: `fc_`, two numbers and a separator.
const VMM_RECORD_MAX: u64 = 64;

fn write_vmm_record(dir: &Path, handle: FcHandle) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dir.join(VMM_RECORD))?
        .write_all(handle.format().as_bytes())
}

/// The handle in `dir`'s record. Only a regular file is read, no link is
/// followed, and anything that is not one whole handle is an error.
fn read_vmm_record(dir: &Path) -> std::io::Result<FcHandle> {
    use std::io::Read as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let invalid = |why| std::io::Error::new(std::io::ErrorKind::InvalidData, why);
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(dir.join(VMM_RECORD))?;
    if !file.metadata()?.is_file() {
        return Err(invalid("not a regular file"));
    }
    let mut text = String::new();
    file.take(VMM_RECORD_MAX + 1).read_to_string(&mut text)?;
    if text.len() as u64 > VMM_RECORD_MAX {
        return Err(invalid("too long"));
    }
    FcHandle::parse(&text).ok_or_else(|| invalid("not a VMM handle"))
}

/// Make sure that `dir` holds a record of a VMM that the startup pass did not
/// see end, and that `dir` is there at all. Its row is closed all the same, and
/// a proxd from before these records wrote none.
fn keep_vmm_record(dir: &Path, handle: FcHandle, sandbox_id: SandboxId) {
    if read_vmm_record(dir).is_ok() {
        return;
    }
    let written = std::fs::create_dir_all(dir).and_then(|()| write_vmm_record(dir, handle));
    if let Err(error) = written {
        tracing::warn!(
            sandbox_id = %sandbox_id,
            pid = handle.pid,
            %error,
            "firecracker reconcile: could not record the VMM; no later start looks for it"
        );
    }
}

/// Remove a sandbox's folder once its VMM is known to have ended.
fn remove_sandbox_dir(dir: &Path, sandbox_id: SandboxId) {
    if let Err(error) = std::fs::remove_dir_all(dir)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(
            sandbox_id = %sandbox_id,
            dir = %dir.display(),
            %error,
            "firecracker: could not remove the sandbox's folder; the next start of proxd \
             tries again if the record of the VMM is still in it"
        );
    }
}

/// [`killpg_sigkill`] gated on the handle still naming the process it
/// was minted for (R16). `Ok(false)`: that process has ended, and nothing was
/// signalled. `Ok(true)`: it was there, and its group got the signal, or a WARN
/// says why not; the caller watches [`FcHandle::still_runs`] for the end.
/// `Err`: `/proc` could not be read, so nothing is known and nothing signalled.
///
/// Being process-GROUP-scoped is not on its own a PID-reuse guard: a
/// recycled PID that has since become a group leader (a shell, a
/// daemon, another VMM spawn) is signalled along with its whole group.
/// Reconcile, which has no child and no pidfd for a daemon-restart
/// survivor, therefore checks `/proc/<pid>/stat` field 22 against the
/// value recorded at spawn first. The check and the signal are two
/// calls, so a PID reused between them is still signalled
/// (`owed/release-readiness/t11/02`). `destroy` holds a pidfd instead
/// and never comes here; the wall-clock arm and the create rollbacks
/// own the un-`wait()`ed child, whose PID cannot be reused.
pub(super) fn killpg_if_identity_matches(
    handle: FcHandle,
    sandbox_id: SandboxId,
) -> std::io::Result<bool> {
    if !handle.still_runs()? {
        return Ok(false);
    }
    if let Err(error) = killpg_sigkill(handle.pid) {
        tracing::warn!(
            sandbox_id = %sandbox_id,
            pid = handle.pid,
            %error,
            "firecracker: group kill failed"
        );
    }
    Ok(true)
}

/// Per-sandbox runtime state after a successful `create()` — the
/// `native_macos_vm::ActiveVm` twin, with the VMM handle replaced by
/// the process-group id + persisted-handle pair (the child itself is
/// owned by the supervisor task, which must `wait()` it — see
/// `super::fc_supervisor_task`).
pub(super) struct ActiveVm {
    /// The VMM's PID (== its process group; spawned `process_group(0)`),
    /// for log lines only: `destroy` never signals or observes by it.
    /// Reconcile's identity check reads the row's persisted
    /// `backend_handle`, never this entry.
    pid: i32,
    /// A pidfd for the VMM, opened at spawn while proxd still owned the
    /// un-`wait()`ed child. `destroy` signals and observes death through
    /// it, never the bare pid: the supervisor owns the `Child` and reaps
    /// it ungated, so by the time `destroy` runs the PID may already
    /// have been reaped and reused (R16), while a pidfd names that one
    /// process for its whole life. An `Arc` so `destroy` can use it after
    /// releasing the map lock; the descriptor closes with the last clone.
    pidfd: Arc<OwnedFd>,
    /// Allocated guest CID.
    cid: u32,
    /// Coordinates the wall-clock supervisor vs. `destroy()`.
    gate: Arc<ExitGate>,
    /// Supervisor task handle. `destroy()` deliberately does NOT abort
    /// it — the supervisor must survive to reap the killed VMM.
    #[allow(dead_code)] // held for ownership; the supervisor self-terminates
    supervisor: tokio::task::JoinHandle<()>,
    /// The accept loops of this VM's muxes: control (`<uds>_52000`), egress
    /// (`_52001`) and inference (`_52002`), each the drop loop when its channel
    /// is not wired, the SSH agent (`_52007`, only when the spec asked for it:
    /// an unrequested channel has no listener at all) and one per
    /// `Bind` (`_5200{3+i}`, byzantion/9.3; its serving threads exit when the
    /// VMM's death closes their peers). The listeners outlive the VMM: a
    /// close ends the loops, and dropping the entry aborts them.
    pub(super) accept: super::AcceptTasks,
    /// Daemon-wide descriptor permits for this VM's share listeners. Dropping
    /// the active entry releases the whole create-time reservation atomically.
    _p9_fd_reservation: Option<tokio::sync::OwnedSemaphorePermit>,
    /// The per-sandbox socket dir, removed on teardown.
    sandbox_dir: PathBuf,
    /// Whether the VM has the recipe's harness image attached, so every
    /// stop flushes it before the kill (R1).
    harness_image: bool,
}

/// Constructor inputs for [`FirecrackerBackend::new`] — the
/// `NativeMacOsVmBackendDeps` twin.
pub struct FirecrackerBackendDeps {
    /// `${state_dir}` — per-sandbox socket dirs live under
    /// `${state_dir}/fc/<sandbox_id>`.
    pub state_dir: PathBuf,
    /// Persistence layer for the `sandboxes` table.
    pub store: Arc<SandboxStore>,
    /// Hash-chained audit log; the backend appends `sandbox.*`
    /// events through it.
    pub audit: Arc<dyn AuditLog>,
    /// The SAME map the daemon's other attribution consumers read;
    /// `create()` populates the vsock side — on Linux for the first
    /// time (the sketch's prediction, no trait change).
    pub attribution: Arc<Attribution>,
    /// Credential broker; pending `EnvValue::Credential` entries
    /// resolve post-handshake via the `CredentialEnv` frame (H.3).
    pub broker: Arc<dyn Broker>,
    /// The pinned VMM binary. The daemon wiring probes it after this backend
    /// is constructed, and offers the backend for creates only if it passes.
    pub firecracker_binary: PathBuf,
    /// The ELF `vmlinux` (Firecracker's x86_64 boot format).
    pub guest_kernel: PathBuf,
    /// The read-only ext4 rootdisk attached as `/dev/vda`.
    pub guest_rootdisk: PathBuf,
    /// Daemon-side egress proxy (byzantion/8.4): the `_52001` mux
    /// feeds it for `DnsAllowList` sandboxes, which also get the proxy
    /// env injected. `None` keeps the fail-closed drop loop and
    /// suppresses the injection (the AVF shape).
    pub egress: Option<Arc<EgressProxy>>,
    /// Daemon-side inference sink (byzantion/8.4): the `_52002` mux
    /// pushes into it iff the spec carries `Mount::InferenceSocket`.
    /// `None` keeps the drop loop.
    pub inference: Option<Arc<dyn InferenceConnectionSink>>,
    /// Brokered SSH-agent service (gortyn/3.3): the `_52007` mux
    /// ([`FirecrackerBackend::AGENT_PORT`]) pushes into it iff the spec
    /// carries a RESOLVED `Mount::AgentSocket`, attributed by the
    /// listener. `None`, or a sink whose upstream is unset, refuses a
    /// requested channel `unavailable` at create — never a silent
    /// sandbox without its socket (the AVF shape).
    pub agent: Option<Arc<dyn crate::agent::AgentConnectionSink>>,
    /// The operator's SSH trust stores a `DnsAllowList` sandbox's
    /// `known_hosts` is derived from (gortyn/3.3 P3-30c, ADR 0037 D3); the
    /// derived files ride the `SshClientFiles` control frame.
    pub operator_known_hosts: Vec<PathBuf>,
    /// The host's pin store, read per declared fleet seat at create
    /// (gortyn/5.2 P5-3b): the guest's ONLY positive `known_hosts` source for
    /// a `.mesh` destination, kept apart from `operator_known_hosts`. `None`
    /// (tests) reads as a pin-store fault for every declared seat.
    pub seat_pins: Option<crate::SeatPinLookup>,
}

impl std::fmt::Debug for FirecrackerBackendDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FirecrackerBackendDeps")
            .field("state_dir", &self.state_dir)
            .field("firecracker_binary", &self.firecracker_binary)
            .finish_non_exhaustive()
    }
}

/// Native-Linux micro-VM sandbox backend (Firecracker). Construct via
/// [`Self::new`]; `Send + Sync`, shared as `Arc<FirecrackerBackend>`.
pub struct FirecrackerBackend {
    state_dir: PathBuf,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    firecracker_binary: PathBuf,
    guest_kernel: PathBuf,
    guest_rootdisk: PathBuf,
    egress: Option<Arc<EgressProxy>>,
    inference: Option<Arc<dyn InferenceConnectionSink>>,
    /// Brokered SSH-agent service (gortyn/3.3); see
    /// [`FirecrackerBackendDeps::agent`].
    agent: Option<Arc<dyn crate::agent::AgentConnectionSink>>,
    /// See [`FirecrackerBackendDeps::operator_known_hosts`].
    operator_known_hosts: Vec<PathBuf>,
    /// See the deps field of the same name.
    seat_pins: Option<crate::SeatPinLookup>,
    active_vms: Arc<RwLock<HashMap<SandboxId, ActiveVm>>>,
    /// Monotonically-increasing CID allocator. Starts at 3 (CIDs 0,
    /// 1, 2 are reserved: any, loopback, host). Process-local; daemon
    /// restart resets to 3 — reconcile kills+orphans all surviving
    /// rows first, so cross-restart CID collisions don't matter. The
    /// monotonicity is the recorded invariant that keeps the
    /// egress/inference muxes handshake-free (ADR 0023 decision 2).
    next_cid: Arc<AtomicU32>,
    control: ControlHost,
    /// Whether this host can arm a Landlock ruleset — the create-time
    /// gate for a host `Bind` (whose only filesystem
    /// confinement is the 9p serving thread's per-thread ruleset; see
    /// [`super::fc_shares`]). Probed ONCE, at construction, through
    /// [`probe_landlock_support`]; injectable via
    /// [`Self::new_with_landlock`] so the refusal is testable on a host
    /// where Landlock does work.
    landlock: LandlockSupport,
    /// See [`Self::tell_the_guest_every_share_is_writable`].
    guest_told_writable: bool,
    /// Admission slots derived from the actual post-raise soft NOFILE limit.
    p9_share_admission: Arc<tokio::sync::Semaphore>,
}

impl std::fmt::Debug for FirecrackerBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FirecrackerBackend")
            .field("state_dir", &self.state_dir)
            .finish_non_exhaustive()
    }
}

impl FirecrackerBackend {
    /// Construct a new backend rooted at the deps' `state_dir`.
    /// Probes Landlock once, here — see [`Self::new_with_landlock`].
    pub fn new(deps: FirecrackerBackendDeps) -> Self {
        Self::new_with_landlock(deps, probe_landlock_support())
    }

    /// [`Self::new`] with the Landlock answer supplied rather than
    /// probed — the seam that makes the create-time refusal for a
    /// `Bind` testable.
    ///
    /// It exists because the property under test is "what happens when
    /// Landlock is unavailable", and a host where it *is* available
    /// cannot be asked that question any other way: the probe reports
    /// the running kernel, and the acceptance test lives in a separate
    /// crate (so `#[cfg(test)]` is not reachable from it).
    ///
    /// **Deliberately not an environment variable.** An env override on
    /// a security gate is a production-reachable bypass of the very
    /// boundary the gate exists to hold; a `#[doc(hidden)]` constructor
    /// is reachable only by code that was compiled against it.
    #[doc(hidden)]
    pub fn new_with_landlock(deps: FirecrackerBackendDeps, landlock: LandlockSupport) -> Self {
        super::warn_once_if_no_cgroup_swap_accounting();
        let soft = rustix::process::getrlimit(rustix::process::Resource::Nofile).current;
        let p9_share_capacity = super::fc_shares::p9_share_capacity(soft);
        Self {
            state_dir: deps.state_dir,
            store: deps.store,
            audit: deps.audit.clone(),
            attribution: deps.attribution,
            firecracker_binary: deps.firecracker_binary,
            guest_kernel: deps.guest_kernel,
            guest_rootdisk: deps.guest_rootdisk,
            egress: deps.egress,
            inference: deps.inference,
            agent: deps.agent,
            operator_known_hosts: deps.operator_known_hosts,
            seat_pins: deps.seat_pins,
            active_vms: Arc::new(RwLock::new(HashMap::new())),
            next_cid: Arc::new(AtomicU32::new(3)),
            control: ControlHost::new("native_linux_vm", deps.audit, deps.broker),
            landlock,
            guest_told_writable: false,
            p9_share_admission: Arc::new(tokio::sync::Semaphore::new(p9_share_capacity)),
        }
    }

    /// From now on a guest mounts its read-only shares writable, and its own
    /// landlock lets it write there: a guest whose own protection is gone.
    /// proxd's side of a share does not change.
    ///
    /// For a live test, which can then see that it is proxd that refuses. A
    /// program in this tier's guest may not remount, so the test cannot take
    /// the guest's protection off from inside.
    #[doc(hidden)]
    pub fn tell_the_guest_every_share_is_writable(&mut self) {
        self.guest_told_writable = true;
    }

    /// The control mux port — byte-identical to the AVF/HCS split
    /// (52000 control · 52001 egress · 52002 inference). On hybrid
    /// vsock the ports are suffixes of the per-VM `uds_path`
    /// (`v.sock_52000` …).
    pub const CONTROL_PORT: u32 = 52000;
    /// The egress mux port (see [`Self::CONTROL_PORT`]).
    pub const EGRESS_PORT: u32 = 52001;
    /// The inference mux port (see [`Self::CONTROL_PORT`]).
    pub const INFERENCE_PORT: u32 = crate::inference::INFERENCE_PORT;
    /// The SSH-agent mux port (gortyn/3.3 P3-30b; see
    /// [`Self::CONTROL_PORT`]) — `v.sock_52007`, bound iff the spec
    /// carries a resolved `Mount::AgentSocket`, the second justified
    /// addition after the 9p share plane (52003–52006). The same number
    /// as the AVF listener ([`crate::agent::AGENT_PORT`], whose doc
    /// carries the port's justification): one constant on both VM tiers,
    /// mirrored by the guest relay's `AGENT_VSOCK_PORT`. Like the other
    /// data-plane muxes it is handshake-free — the per-VM listener is the
    /// attribution (ADR 0023 decision 2; the monotonic CID allocator keeps
    /// it sound).
    pub const AGENT_PORT: u32 = crate::agent::AGENT_PORT;
    /// The highest mux port this backend ever binds — what bounds the
    /// per-sandbox `sun_path` check in `create()`. Computed, not
    /// asserted: 52007 (the agent mux) is above the 9p share plane's
    /// ceiling (`P9_SHARE_PORT_BASE + MAX_P9_SHARES - 1` = 52006), and a
    /// future port must move this with it (pinned by
    /// `max_mux_port_is_the_true_maximum`).
    pub const MAX_MUX_PORT: u32 = {
        let p9_ceiling = super::fc_shares::P9_SHARE_PORT_BASE + super::fc_shares::MAX_P9_SHARES - 1;
        if Self::AGENT_PORT > p9_ceiling {
            Self::AGENT_PORT
        } else {
            p9_ceiling
        }
    };

    /// Whether the entrypoint inside the VM has completed the
    /// `SandboxControlHello` handshake (test/observability surface,
    /// the AVF twin).
    pub async fn has_live_control_channel(&self, sandbox_id: SandboxId) -> bool {
        self.control.has_live_control_channel(sandbox_id).await
    }

    /// Fresh per-sandbox 256-bit nonce, hex + raw (the AVF twin).
    fn fresh_nonce_pair() -> Result<(String, [u8; 32]), SandboxError> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)
            .map_err(|e| SandboxError::Backend(format!("getrandom: {e}")))?;
        Ok((proxenos_types::hex(&bytes), bytes))
    }

    /// Round millicores up to whole vCPUs, clamped to at least 1 —
    /// the AVF rounding, replicated (Firecracker's `vcpu_count` is an
    /// integer too). Returns `(vcpu_count, effective_millicores)`.
    fn cpu_count_and_effective(cpu_millicores: u32) -> (u64, u32) {
        let count =
            (cpu_millicores / 1000 + u32::from(!cpu_millicores.is_multiple_of(1000))).max(1) as u64;
        (count, count as u32 * 1000)
    }

    /// Memory bytes → Firecracker's `mem_size_mib`, rounded up,
    /// clamped to at least 1 MiB.
    fn mem_size_mib(memory_bytes: u64) -> u64 {
        memory_bytes.div_ceil(1024 * 1024).max(1)
    }

    fn sandbox_dir(&self, sandbox_id: SandboxId) -> PathBuf {
        host_posture::micro_vm_socket_dir(&self.state_dir, &sandbox_id.to_string())
    }

    /// Create a Firecracker micro-VM sandbox. Byte-for-byte the VM
    /// twins' signature so the registry dispatch is mechanical.
    pub async fn create(
        self: &Arc<Self>,
        pass: CapabilityCheckPass,
        spec: SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
        egress_caps: crate::EgressCapabilities,
    ) -> Result<Sandbox, SandboxError> {
        self.create_with_placement(
            pass,
            spec,
            owner,
            owning_task,
            by_session,
            egress_caps,
            super::fc_cgroup::place_vmm,
            CONFIGURE_DEADLINE,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_with_placement<F>(
        self: &Arc<Self>,
        pass: CapabilityCheckPass,
        spec: SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
        egress_caps: crate::EgressCapabilities,
        place: F,
        configure_deadline: Duration,
    ) -> Result<Sandbox, SandboxError>
    where
        F: FnOnce(
                SandboxId,
                i32,
                u64,
            )
                -> Result<super::fc_cgroup::VmmCgroup, super::fc_cgroup::PlacementError>
            + Send
            + 'static,
    {
        if matches!(spec.kind_requested, SandboxKindRequest::Wasm) {
            return Err(SandboxError::KindMismatch {
                operation: "create",
                expected: SandboxKind::NativeLinuxVm,
                actual: SandboxKind::WasmInstance,
            });
        }

        // Every guest path rides the kernel command line and the guest's
        // `:`-joined Landlock RW list; validated before the run-dir guard
        // folds it, and before the sandbox id exists.
        super::validate_guest_mount_paths(&spec.mounts)?;
        super::validate_guest_run_dir_mounts(&spec.mounts)?;

        // Mount translation (byzantion/9.3, ADR 0026 — the ledger-11
        // "no host mounts" posture relaxed for shares): a `Bind` of
        // either mode is served as a 9p share (`proxenos.mount9p.<i>`
        // token + a per-share mux listener bound below); `Tmpfs` rides the
        // existing `proxenos.tmpfs.<i>` tokens; `DaemonSocket`/
        // `InferenceSocket` are vsock, never mounts (ADR-0007 D1, the AVF
        // arm). NO `proxenos.mount.<i>` token is ever emitted by this backend
        // (those are virtiofs-specific).
        //
        // Fail-closed on a landlock-less host: the p9 crate is designed to
        // run inside a minijail (ADR 0026 as-built), so the daemon's
        // per-thread landlock is what confines every open a share makes
        // (`fc_shares`'s module doc has the rest). A host that
        // cannot arm a Landlock ruleset cannot serve a share
        // safely, so it is refused at create rather than served
        // unconfined. The answer is the LSM's own — `self.landlock` was
        // built by `landlock_create_ruleset(2)` at construction, NOT by
        // parsing a kernel version (which passed this gate on a >= 5.19
        // kernel with the LSM off and then served unconfined).
        let landlock_for_shares = self.landlock == LandlockSupport::Enforcing;

        // gortyn/3.3 (P3-30b): the SSH-agent gate, the AVF arm's — the one
        // `crate::agent::plan_agent_channel` every Unix tier runs: a
        // requested channel needs a wired sink with an upstream
        // (`available()`) and a RESOLVED presence capability; both refuse
        // `unavailable`, typed, before the sandbox id is allocated (no VMM,
        // no row). No `DaemonSocket` precondition: the guest's
        // `/run/proxenos` is this backend's own tmpfs.
        let agent = crate::agent::plan_agent_channel(&spec, self.agent.as_deref())?;

        // Each Bind is a share, bound + served after the socket dir exists,
        // below; the guest mountpoint is consumed into the cmdline token.
        // The guest run dir's tmpfs token follows the spec's (gortyn/3.3):
        // every VM sandbox gets `/run/proxenos` as its own tmpfs, mounted by the prelude before landlock arms (its RW grant
        // is in the landlock env). The agent socket is bound there and the
        // client files land there. Then `/tmp` (where `attach --tmux` keeps its
        // socket), unless a spec mount is at or under `/tmp`.
        // release-readiness harness image: open (or create), check and lock
        // the recipe's image before anything else exists, so a held or a
        // planted image refuses with nothing to roll back. The format
        // decision rides the guest's `proxenos.disk` token. proxd's copy of
        // the locked descriptor is closed right after the VMM is spawned:
        // the VMM inherits it and is then the image lock's ONLY holder, so
        // the lock lives exactly as long as the writer (R6), through a
        // daemon crash and an unconfirmed destroy alike.
        let mut opened_image = match spec.mounts.iter().find_map(|m| match m {
            Mount::HarnessImage { image, .. } => Some(image),
            _ => None,
        }) {
            // Blocking file calls (open, fstat, flock, ftruncate), off the
            // async workers as the HCS twin's open is.
            Some(path) => {
                let path = path.clone();
                Some(
                    tokio::task::spawn_blocking(move || super::harness_image::open_and_lock(&path))
                        .await
                        .map_err(|e| SandboxError::Backend(format!("harness image task: {e}")))??,
                )
            }
            None => None,
        };
        let mount_tokens = |mounts: &[Mount]| {
            super::cmdline::firecracker_mount_tokens(
                mounts,
                spec.limits.memory_bytes,
                landlock_for_shares,
                opened_image.as_ref().map(|o| o.format.as_ref()),
            )
        };
        let (mut tokens, p9_shares) = mount_tokens(&spec.mounts)?;
        // What the guest is told of its mounts: the spec's own, but in a live test
        // (`tell_the_guest_every_share_is_writable`).
        let mut told = std::borrow::Cow::Borrowed(&spec);
        if self.guest_told_writable {
            for mount in &mut told.to_mut().mounts {
                if let Mount::Bind { readonly, .. } = mount {
                    *readonly = false;
                }
            }
            tokens = mount_tokens(&told.mounts)?.0;
        }
        // Each shared folder is opened once, here; from now on the share is that
        // handle.
        let mut p9_roots = Vec::with_capacity(p9_shares.len());
        for (index, host, readonly) in p9_shares {
            let limit = proxenos_ipc::SHARED_PATH_LIMIT;
            let root = super::fc_shares::open_share_root_within(host, limit).await?;
            p9_roots.push((index, root, readonly));
        }

        let p9_fd_reservation = if p9_roots.is_empty() {
            None
        } else {
            let requested = p9_roots.len();
            Some(
                Arc::clone(&self.p9_share_admission)
                    .try_acquire_many_owned(requested as u32)
                    .map_err(|_| {
                        SandboxError::ResourceUnavailable(format!(
                            "9p share descriptor budget exhausted: requested {requested} share(s), \
                             {} permit(s) currently available",
                            self.p9_share_admission.available_permits()
                        ))
                    })?,
            )
        };

        let actor = CreateActor {
            user: owner,
            session: by_session,
            task: owning_task,
        };
        let sandbox_id = SandboxId(Uuid::new_v4());
        let (nonce_hex, nonce_bytes) = Self::fresh_nonce_pair()?;
        let cid = self.next_cid.fetch_add(1, Ordering::Relaxed);

        // gortyn/3.3 (P3-30c): the per-sandbox SSH client plumbing — the
        // stanza + the derived known_hosts
        // (`plan_plumbing`; `DnsAllowList` only;
        // `IdentityAgent` iff the agent channel), bounded by the control
        // frame cap HERE (typed, before the VMM exists), and queued for the
        // post-handshake `SshClientFiles` frame at the registration below.
        let client_files = PendingClientFiles::plan(
            sandbox_id,
            &spec.networking,
            agent.is_some(),
            &self.operator_known_hosts,
            self.seat_pins.as_ref(),
        )?;

        // `egress_wired` also gates the policy registration + the `_52001`
        // serving loop below (one flag, three consumers — env, registration,
        // loop — so the guest relay, the proxy policy, and the mux feed arm
        // together); `inference_wired` likewise gates `_52002`.
        let egress_wired =
            self.egress.is_some() && matches!(spec.networking, NetworkingMode::DnsAllowList(_));
        let inference_wired =
            self.inference.is_some() && spec.mounts.contains(&Mount::InferenceSocket);
        // Literal entries ride the cmdline as namespaced `proxenos.env.<i>`
        // tokens, then the channel env and the landlock paths; credentials
        // NEVER touch the cmdline — deferred to the post-handshake
        // `CredentialEnv` frame (H.3), verbatim from the AVF twin.
        let (literal_env, pending_creds) = super::cmdline::guest_env_literals(
            super::cmdline::GuestCmdlineShape::Firecracker,
            &told,
            super::cmdline::GuestChannels {
                egress: egress_wired,
                inference: inference_wired,
                agent: agent.is_some(),
            },
        )?;

        // The kernel cmdline, bounded before the VM exists (R24,
        // `future/0144`).
        let cmdline = super::cmdline::assemble_guest_cmdline(
            super::cmdline::GuestCmdlineShape::Firecracker,
            sandbox_id,
            &nonce_hex,
            spec.limits.pids_max,
            &literal_env,
            &tokens,
            opened_image.is_some(),
        )?;

        // The per-sandbox socket dir + the mux trio, bound BEFORE the
        // VMM exists (plain UDS paths need no VM — even simpler than
        // HCS's create-then-bind). The startup probe already leaves the
        // tier absent on a state dir too long for them; this is its backstop.
        let dir = self.sandbox_dir(sandbox_id);
        let api_sock = dir.join("api.sock");
        let vsock_uds = dir.join("v.sock");
        if let Some(reason) =
            host_posture::micro_vm_socket_refusal(&self.state_dir, &sandbox_id.to_string())
        {
            return Err(SandboxError::TierUnavailable(reason));
        }
        std::fs::create_dir_all(&dir)
            .map_err(|e| SandboxError::Backend(format!("create sandbox dir: {e}")))?;
        let bind_mux = |port: u32| -> Result<UnixListener, SandboxError> {
            let path = dir.join(format!("v.sock_{port}"));
            let _ = std::fs::remove_file(&path);
            let listener = UnixListener::bind(&path)
                .map_err(|e| SandboxError::Backend(format!("bind mux {}: {e}", path.display())))?;
            // The owner's only: a second guard under
            // the state folder, which proxd sets to 0700 at every start.
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).map_err(
                |e| SandboxError::Backend(format!("restrict mux {}: {e}", path.display())),
            )?;
            Ok(listener)
        };
        let (control_listener, egress_listener, inference_listener) = match (
            bind_mux(Self::CONTROL_PORT),
            bind_mux(Self::EGRESS_PORT),
            bind_mux(Self::INFERENCE_PORT),
        ) {
            (Ok(c), Ok(e), Ok(i)) => (c, e, i),
            (c, e, i) => {
                let err = [c.err(), e.err(), i.err()]
                    .into_iter()
                    .flatten()
                    .next()
                    .expect("at least one bind failed in this arm");
                let _ = std::fs::remove_dir_all(&dir);
                self.audit_create_failed(actor, &spec, "fc_listener_bind", &err.to_string(), pass)
                    .await;
                return Err(err);
            }
        };

        // gortyn/3.3 (P3-30b): the agent mux, `v.sock_52007`, bound BEFORE
        // InstanceStart like the trio — iff the directive passed the gate
        // (no listener at all otherwise: an unrequested channel is not a
        // drop loop, it is absent). The loop that serves it is spawned
        // after the `sandboxes` row exists, below.
        let agent_listener = if agent.is_some() {
            match bind_mux(Self::AGENT_PORT) {
                Ok(listener) => Some(listener),
                Err(err) => {
                    let _ = std::fs::remove_dir_all(&dir);
                    self.audit_create_failed(
                        actor,
                        &spec,
                        "fc_listener_bind",
                        &err.to_string(),
                        pass,
                    )
                    .await;
                    return Err(err);
                }
            }
        } else {
            None
        };

        // byzantion/9.3: one more mux listener per Bind (the 9p
        // share plane, `v.sock_5200{3+i}`), bound BEFORE InstanceStart like
        // the trio. Carries `(listener, share root, read-only, share index)` for
        // the accept loops spawned after the VMM configures.
        let mut p9_listeners: Vec<(UnixListener, std::fs::File, bool, usize)> =
            Vec::with_capacity(p9_roots.len());
        for (index, share_root, readonly) in p9_roots {
            let port = super::fc_shares::P9_SHARE_PORT_BASE + index as u32;
            match bind_mux(port) {
                Ok(listener) => p9_listeners.push((listener, share_root, readonly, index)),
                Err(err) => {
                    let _ = std::fs::remove_dir_all(&dir);
                    self.audit_create_failed(
                        actor,
                        &spec,
                        "fc_listener_bind",
                        &err.to_string(),
                        pass,
                    )
                    .await;
                    return Err(err);
                }
            }
        }

        // Pre-start registration: nonce + CID + pending credentials,
        // so a fast-booting guest can't race the inserts.
        self.attribution.register_vsock(cid, sandbox_id).await;
        self.control
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce_bytes);
        if !pending_creds.is_empty() {
            self.control.pending_credentials.write().await.insert(
                sandbox_id,
                PendingCredentials {
                    owning_task,
                    entries: pending_creds,
                },
            );
        }
        if let Some(files) = client_files {
            self.control
                .pending_client_files
                .write()
                .await
                .insert(sandbox_id, files);
        }
        // gortyn/6.2 (P6-10): an agent door gets a refusal-notice slot,
        // registered before the start like the tables above, so a notice set
        // before the guest dials in is still delivered at the handshake. The
        // door holds the other end (`open_on` below); a forwarding mount's
        // door writes no notice and drops it, which retires the slot.
        let notice = if agent.is_some() {
            let (notice, slot) = crate::agent::RefusalNotice::slot();
            self.control
                .pending_notices
                .write()
                .await
                .insert(sandbox_id, slot);
            Some(notice)
        } else {
            None
        };
        // future/0214: a DnsAllowList sandbox whose egress is wired gets an
        // egress refusal-notice slot, registered before the start like the
        // tables above (and gated on egress, never on the agent door), so a
        // refusal before the guest dials in is still delivered at the
        // handshake. The policy registration below holds the other end.
        let egress_notice = if egress_wired {
            let (notice, slot) = crate::egress::EgressNotice::slot();
            self.control
                .pending_egress_notices
                .write()
                .await
                .insert(sandbox_id, slot);
            Some(notice)
        } else {
            None
        };

        // Spawn the VMM into its OWN process group (`process_group(0)`
        // — the safe std/tokio API; pgid == pid), stdout/stderr piped
        // to tracing drainers (the spike's free boot-diagnostics
        // channel). `kill_on_drop(false)`: a dropped handle never kills
        // the VMM; destroy, the supervisor and the startup reconcile do.
        let mut command = tokio::process::Command::new(&self.firecracker_binary);
        command
            .arg("--api-sock")
            .arg(&api_sock)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .process_group(0)
            .kill_on_drop(false);
        if let Some(opened) = &opened_image {
            use std::os::fd::AsRawFd;
            let fd = opened.fd.as_raw_fd();
            // SAFETY: the closure runs in the forked child before `execve`,
            // where only async-signal-safe calls are allowed; it makes two
            // `fcntl(2)` calls (async-signal-safe) on `fd`, a descriptor the
            // parent keeps open across the spawn, clearing FD_CLOEXEC on it
            // in the CHILD only so the VMM inherits the image's flock (R6;
            // the operator's D13 ruling, 2026-10-20). The parent's
            // descriptor flags are untouched.
            unsafe {
                command.pre_exec(move || {
                    let flags = libc::fcntl(fd, libc::F_GETFD);
                    if flags < 0 || libc::fcntl(fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        let mut child = match command.spawn() {
            Ok(c) => c,
            Err(e) => {
                let err = SandboxError::Backend(format!(
                    "spawn firecracker at {}: {e}",
                    self.firecracker_binary.display()
                ));
                self.roll_back_create(cid, sandbox_id, None).await;
                self.audit_create_failed(actor, &spec, "fc_spawn", &err.to_string(), pass)
                    .await;
                return Err(err);
            }
        };
        // R6: the VMM now holds the image's lock through the descriptor it
        // inherited under the same number; proxd closes its own copy.
        let image_fd = opened_image.take().map(|opened| {
            use std::os::fd::AsRawFd;
            opened.fd.as_raw_fd()
        });
        let pid = child.id().unwrap_or_default() as i32;
        let pgid = pid; // process_group(0): the child leads its own group
        // On disk before anything else is asked of the VMM: until its row
        // exists, this record is all that a later start could find it by.
        let recorded = read_proc_stat(pid)
            .and_then(|stat| stat.ok_or_else(|| std::io::ErrorKind::NotFound.into()))
            .and_then(|stat| {
                let handle = FcHandle {
                    pid,
                    starttime: stat.starttime,
                };
                write_vmm_record(&dir, handle).map(|()| handle)
            });
        let handle = match recorded {
            Ok(handle) => handle,
            Err(error) => {
                self.roll_back_create(cid, sandbox_id, Some((pgid, &mut child)))
                    .await;
                let err = SandboxError::Backend(format!("record the firecracker VMM: {error}"));
                self.audit_create_failed(actor, &spec, "fc_spawn", &err.to_string(), pass)
                    .await;
                return Err(err);
            }
        };
        spawn_console_drainers(&mut child, sandbox_id);
        // Open the pidfd now, while the child is ours and not yet
        // `wait()`ed: its PID cannot have been reaped, so the pidfd names
        // this VMM and no other process (R16). Without one `destroy` could
        // not signal safely, so create fails rather than run unkillable.
        let pidfd = match rustix::process::Pid::from_raw(pid)
            .ok_or(rustix::io::Errno::SRCH)
            .and_then(|pid| rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::NONBLOCK))
        {
            Ok(fd) => Arc::new(fd),
            Err(error) => {
                self.roll_back_create(cid, sandbox_id, Some((pgid, &mut child)))
                    .await;
                let err =
                    SandboxError::Backend(format!("pidfd_open for the firecracker VMM: {error}"));
                self.audit_create_failed(actor, &spec, "fc_spawn", &err.to_string(), pass)
                    .await;
                return Err(err);
            }
        };

        // byzantion/8.4 (PRD ledgers 9 + 14): place the VMM in its
        // per-sandbox cgroup BEFORE InstanceStart, so every guest
        // memory fault from first boot is charged to the scope.
        // Before systemd is asked, unavailable host support still
        // degrades: cgroup-less 8.1–8.3 hosts and hermetic CI keep working.
        // After that boundary an error may own a unit without a ceiling;
        // kill/reap and remove it before returning a failed create.
        use super::fc_cgroup::PlacementError;
        let memory_bytes = spec.limits.memory_bytes;
        let placement =
            tokio::task::spawn_blocking(move || place(sandbox_id, pid, memory_bytes)).await;
        let vmm_cgroup = match placement {
            Ok(Ok(cg)) => Some(cg),
            Ok(Err(PlacementError::Unavailable(error))) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    %error,
                    "vmm cgroup placement unavailable; VM-OOM classification degraded \
                     (guest RAM still capped by mem_size_mib)"
                );
                None
            }
            failed => {
                self.roll_back_create(cid, sandbox_id, Some((pgid, &mut child)))
                    .await;
                // A placement that panicked may already have created units too.
                let _ = tokio::task::spawn_blocking(move || {
                    super::fc_cgroup::remove_units_best_effort(sandbox_id)
                })
                .await;
                let detail = match failed {
                    Ok(Err(PlacementError::Partial(detail))) => detail,
                    Err(join_err) => format!("placement task failed: {join_err}"),
                    _ => unreachable!("successful and pre-placement outcomes handled above"),
                };
                let err =
                    SandboxError::Backend(format!("firecracker cgroup placement failed: {detail}"));
                self.audit_create_failed(actor, &spec, "fc_spawn", &err.to_string(), pass)
                    .await;
                return Err(err);
            }
        };

        // Configure + start over the API socket: the spike-validated
        // five-PUT sequence, with the mux trio already bound above
        // (bind-before-start — the HCS posture).
        let api = FcApiClient::new(api_sock.clone());
        let (vcpu_count, effective_cpu_millicores) =
            Self::cpu_count_and_effective(spec.limits.cpu_millicores);
        let mut puts: Vec<(&str, serde_json::Value)> = vec![
            (
                "/machine-config",
                serde_json::json!({
                    "vcpu_count": vcpu_count,
                    "mem_size_mib": Self::mem_size_mib(spec.limits.memory_bytes),
                }),
            ),
            (
                "/boot-source",
                serde_json::json!({
                    "kernel_image_path": self.guest_kernel,
                    "boot_args": cmdline,
                }),
            ),
            (
                "/drives/rootfs",
                serde_json::json!({
                    "drive_id": "rootfs",
                    "path_on_host": self.guest_rootdisk,
                    "is_root_device": true,
                    "is_read_only": true,
                }),
            ),
            (
                "/vsock",
                serde_json::json!({ "guest_cid": cid, "uds_path": vsock_uds }),
            ),
            (
                "/actions",
                serde_json::json!({ "action_type": "InstanceStart" }),
            ),
        ];
        // The harness image, read-write, never root, attached THROUGH the
        // VMM's own inherited, locked descriptor so the attach and the lock
        // name one inode (M2). As a drive (the guest's `/dev/vdb`),
        // `Writeback` advertises flush to the guest, so its `syncfs` reaches
        // the host (R3); as a virtio-pmem device (`/dev/pmem0`, mounted DAX)
        // the guest's writes land in the host's mapping of the file.
        if let Some(fd) = image_fd {
            let path_on_host = format!("/proc/self/fd/{fd}");
            let attach = match super::harness_image::FIRECRACKER_ATTACH {
                super::harness_image::FirecrackerAttach::Block => (
                    "/drives/harness",
                    serde_json::json!({
                        "drive_id": "harness",
                        "path_on_host": path_on_host,
                        "is_root_device": false,
                        "is_read_only": false,
                        "cache_type": "Writeback",
                    }),
                ),
                super::harness_image::FirecrackerAttach::Pmem => (
                    "/pmem/harness",
                    serde_json::json!({
                        "id": "harness",
                        "path_on_host": path_on_host,
                        "root_device": false,
                        "read_only": false,
                    }),
                ),
            };
            puts.insert(3, attach);
        }
        let configure = async {
            api.wait_ready(Duration::from_secs(5)).await?;
            for (path, body) in &puts {
                api.put(path, body).await?;
            }
            Ok::<(), crate::backend::fc_api::FcApiError>(())
        };
        // Bounded as a whole: a VMM that takes a request and never answers
        // would hold this create, its memory and the harness image's lock for
        // good (owed/release-readiness/t11/17).
        let configured = match tokio::time::timeout(configure_deadline, configure).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err(format!(
                "the VMM did not answer within {configure_deadline:?}"
            )),
        };
        if let Err(e) = configured {
            let err = SandboxError::Backend(format!("firecracker configure: {e}"));
            self.roll_back_create(cid, sandbox_id, Some((pgid, &mut child)))
                .await;
            if let Some(cg) = vmm_cgroup {
                // The scope is empty once the VMM is reaped; the stop also
                // takes one that has not ended yet.
                let _ = tokio::task::spawn_blocking(move || cg.remove_best_effort()).await;
            }
            self.audit_create_failed(actor, &spec, "fc_api", &err.to_string(), pass)
                .await;
            return Err(err);
        }
        // proxd never uses the API socket after `InstanceStart`, and a live
        // one lets any holder of its path re-point a running VM's drives
        // (`PATCH /drives/{id}`, measured: F4; owed t7/09, closed by the
        // operator's D8 ruling, 2026-10-20). Unlinked, a later `connect`
        // fails; the VMM keeps serving the VM. Best effort: a failure only
        // leaves today's exposure, so it WARNs.
        if let Err(error) = std::fs::remove_file(&api_sock) {
            tracing::warn!(
                sandbox_id = %sandbox_id,
                %error,
                "could not unlink the firecracker API socket after InstanceStart"
            );
        }

        let now = OffsetDateTime::now_utc();
        let sandbox = Sandbox {
            recipe_content_hash: spec.recipe_content_hash.clone(),
            id: sandbox_id,
            kind: SandboxKind::NativeLinuxVm,
            name: format!("{}-{}", spec.name_hint, &sandbox_id.to_string()[..8]),
            owner_user: owner,
            owning_task,
            created_by_session: by_session,
            authorizing_capability: pass.capability_id(),
            created_at: now,
            terminated_at: None,
            termination_reason: None,
            limits: spec.limits,
        };
        let record = SandboxRecord {
            sandbox: sandbox.clone(),
            spec_payload: crate::codec::encode_spec(&spec),
            limits_payload: crate::codec::encode_limits(&spec.limits),
            wasm_module_id: None,
            backend_handle: Some(handle.format()),
            effective_cpu_millicores,
            label: spec.label.clone(),
            network_policy_capability_id: egress_caps.network_policy,
            network_policy_blob: crate::codec::encode_network_policy_blob(&spec.networking),
        };
        if let Err(insert_err) = self.store.insert_sandbox(&record).await {
            self.roll_back_create(cid, sandbox_id, Some((pgid, &mut child)))
                .await;
            if let Some(cg) = vmm_cgroup {
                let _ = tokio::task::spawn_blocking(move || cg.remove_best_effort()).await;
            }
            return Err(insert_err);
        }

        // The exit gate is held from before the supervisor's start until the
        // entry is in the map. The supervisor takes it before it removes the
        // entry, so a VMM that ends in between leaves nothing behind. The
        // supervisor starts first all the same: the VMM is
        // `kill_on_drop(false)`, and a `create` cancelled at an await below
        // must not leave one that nobody observes. It gives the gate back then.
        let gate = Arc::new(ExitGate::default());
        let creating = Arc::clone(&gate);
        let until_inserted = creating.cleanup_in_progress.lock().await;
        let supervisor = super::fc_supervisor_task::spawn(super::fc_supervisor_task::Context {
            sandbox_id,
            child,
            pgid,
            wall_time: spec.limits.wall_time,
            gate: gate.clone(),
            store: self.store.clone(),
            audit: self.audit.clone(),
            attribution: self.attribution.clone(),
            actor_user: owner,
            cid,
            live_control_channels: self.control.live_control_channels.clone(),
            pending_nonces: self.control.pending_nonces.clone(),
            pending_credentials: self.control.pending_credentials.clone(),
            pending_client_files: self.control.pending_client_files.clone(),
            pending_notices: self.control.pending_notices.clone(),
            pending_egress_notices: self.control.pending_egress_notices.clone(),
            egress: self.egress.clone(),
            active_vms: self.active_vms.clone(),
            sandbox_dir: dir.clone(),
            vmm_cgroup,
            harness_image_flush_ids: image_fd
                .is_some()
                .then(|| self.control.next_flush_id.clone()),
        });
        // A `create` cancelled from here on drops these, which ends them
        // (`AcceptTasks`).
        let mut accept = super::AcceptTasks::new();
        accept.spawn(run_control_accept_loop(
            control_listener,
            Arc::clone(self),
            sandbox_id,
            cid,
        ));

        // v1.0/3.5, arriving here at byzantion/8.4: register the egress
        // policy BEFORE spawning the egress accept loop, so a connection
        // that arrives the instant the guest relay dials 52001 finds a
        // registered policy. The authorizing capability is the
        // `NetworkPolicy` capability the create-time gate validated
        // against this spec's requested policy (v1.0/3.7) — the gate
        // guarantees `Some` whenever `networking` is `DnsAllowList`
        // (the AVF wiring, verbatim).
        if let (Some(egress), NetworkingMode::DnsAllowList(policy), Some(notice)) =
            (&self.egress, &spec.networking, egress_notice)
        {
            egress
                .register_sandbox_policy(
                    sandbox_id,
                    policy.clone(),
                    egress_caps,
                    owner,
                    by_session,
                    None,
                    notice,
                )
                .await;
        }

        // byzantion/8.4 (PRD ledger 13 — the AVF wiring on muxes): the
        // egress mux feeds the EXISTING per-sandbox CONNECT proxy and
        // the inference mux the daemon's endpoint dispatch. An unwired
        // dep, or a sandbox outside the gate, keeps the 8.2 drop loop —
        // fail-closed, never a silent bypass.
        // What the guest's relays send on these three ports comes in pieces.
        let data_ports = DataPorts::new(sandbox_id);
        match (egress_wired, self.egress.clone()) {
            (true, Some(egress)) => accept.spawn(run_egress_accept_loop(
                egress_listener,
                egress,
                sandbox_id,
                Arc::clone(&data_ports),
            )),
            _ => accept.spawn(run_drop_loop(egress_listener, sandbox_id, "egress")),
        }
        match &self.inference {
            Some(sink) if inference_wired => {
                let handle = sink.open(sandbox_id);
                accept.spawn(run_inference_accept_loop(
                    inference_listener,
                    handle,
                    sandbox_id,
                    Arc::clone(&data_ports),
                ));
            }
            _ => accept.spawn(run_drop_loop(inference_listener, sandbox_id, "inference")),
        }
        // gortyn/3.3 (P3-30b): open the per-sandbox agent channel and serve
        // the `_52007` mux with the accept loop in `agent.rs` (queue full ⇒ the
        // guest reads EOF, WARN once then debug).
        // The `sandboxes` row exists (inserted above), so every request's
        // audit row can carry its FK; the `AgentScope` is fixed HERE, by
        // this listener — the one production constructor on this tier,
        // never reachable from a guest byte.
        if let (Some(listener), Some(sink), Some(channel), Some(notice)) =
            (agent_listener, self.agent.as_ref(), agent, notice)
        {
            let handle = channel.open_on(
                sink.as_ref(),
                crate::agent::AgentScope {
                    sandbox: sandbox_id,
                    session: by_session,
                    capability: channel.capability,
                },
                notice,
            );
            accept.spawn(crate::agent::run_uds_agent_listener_loop(
                listener,
                handle,
                sandbox_id,
                move |stream| Box::new(data_ports.wrap(stream)),
            ));
        }

        // byzantion/9.3: one 9p-share accept loop per Bind. Each
        // takes one connection, the guest's mount.
        for (listener, share_root, readonly, index) in p9_listeners {
            accept.spawn(super::fc_shares::run_p9_share_accept_loop(
                listener, share_root, readonly, sandbox_id, index,
            ));
        }

        self.active_vms.write().await.insert(
            sandbox_id,
            ActiveVm {
                pid,
                pidfd,
                cid,
                gate,
                supervisor,
                accept,
                _p9_fd_reservation: p9_fd_reservation,
                sandbox_dir: dir,
                harness_image: image_fd.is_some(),
            },
        );
        // Before the append below, whose rollback takes the gate.
        drop(until_inserted);

        // Mount records are backend truth (byzantion/9.1). byzantion/9.3
        // flipped the Bind arm: a Bind is served as a 9p share, so
        // its record now flows with the "9p" realization (tmpfs records
        // share the vehicle). No new audit kind — the count stays 51.
        let payload = SandboxCreatedPayload {
            recipe_content_hash: spec.recipe_content_hash.clone(),
            sandbox_id: sandbox_id.to_string(),
            kind: crate::codec::kind_str(SandboxKind::NativeLinuxVm).to_string(),
            owner_user: owner.to_string(),
            owning_task: owning_task.map(|t| t.to_string()).unwrap_or_default(),
            authorizing_capability: pass.capability_id().to_string(),
            effective_cpu_millicores,
            label: spec.label.clone(),
            mounts: crate::codec::mount_records(&spec.mounts, "9p"),
        };
        let event =
            proxenos_audit::build_event(payload, Some(owner), Some(by_session), owning_task, None);
        if let Err(e) = self.audit.append(event).await {
            return Err(self.roll_back_failed_append(sandbox_id, e).await);
        }

        Ok(sandbox)
    }

    /// future/0155: `create`'s rollback when its `sandbox.created` append
    /// fails, after the row, the active entry, the supervisor and the egress
    /// policy exist. The caller never learns this id. First, before any stop:
    /// unregister the egress entry (a sandbox nobody holds must not keep its
    /// network) and forfeit the pending handshake, so a hello from here on,
    /// in `close_vm`'s observation window included, cannot complete and is
    /// sent nothing (owed/release-readiness/t11/09, the #773 shape). A hello
    /// that took the nonce first keeps its channel (t11/10). Then
    /// `destroy()`'s own gated close: an Unconfirmed stop claims nothing and
    /// leaves the sandbox ACTIVE with its entry for its supervisor and wall
    /// clock. No terminal event is appended: the store just refused one, and
    /// there is no `sandbox.created` for it to close. The supervisor still
    /// owns the reap, as on every destroy. Returns the error `create` returns:
    /// the audit error, naming the sandbox as possibly still running while its
    /// entry survives the close (the other two tiers' words).
    async fn roll_back_failed_append(
        &self,
        sandbox_id: SandboxId,
        audit_err: impl std::fmt::Display,
    ) -> SandboxError {
        // Released here, ahead of the close, on purpose: the close and the
        // supervisor release both again on their exits, and both are
        // idempotent.
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }
        self.forfeit_pending_handshake(sandbox_id).await;
        let Err(close) = self.close_vm(sandbox_id, None, vmm_ended).await else {
            return SandboxError::Backend(format!("audit append: {audit_err}"));
        };
        // An Unconfirmed stop (nothing claimed: the supervisor and the wall
        // clock still own it) or a row write that failed after the VMM was
        // observed dead (stopped; the row stays ACTIVE until reconcile).
        tracing::warn!(
            sandbox_id = %sandbox_id,
            error = %close,
            "create: the sandbox.created append failed and the rollback did not close \
             the row; egress is unregistered (future/0155)"
        );
        // The caller never learns this id; say what may be left. An
        // Unconfirmed stop keeps the entry; a confirmed stop whose row write
        // failed released it. The other two tiers' words.
        if self.active_vms.read().await.contains_key(&sandbox_id) {
            return SandboxError::Backend(format!(
                "audit append: {audit_err}; sandbox {sandbox_id} may still be running; its row \
                 stays active for its supervisor and wall clock"
            ));
        }
        SandboxError::Backend(format!("audit append: {audit_err}"))
    }

    /// Roll back a create that has no row yet: end the VMM, if one was spawned
    /// (its group and its child), and undo every pre-start registration. A
    /// `firecracker` child does not die with proxd's own references to it.
    ///
    /// The folder goes last, and only once the VMM was seen to end: the record
    /// in it is what the next start finds a VMM by that outlived its kill.
    async fn roll_back_create(
        &self,
        cid: u32,
        sandbox_id: SandboxId,
        vmm: Option<(i32, &mut tokio::process::Child)>,
    ) {
        if let Some((pgid, _)) = &vmm {
            let _ = killpg_sigkill(*pgid);
        }
        self.attribution.unregister_vsock(cid).await;
        self.forfeit_pending_handshake(sandbox_id).await;
        let ended = match vmm {
            Some((_, child)) => reap_killed_vmm(child, sandbox_id).await,
            None => true,
        };
        if ended {
            remove_sandbox_dir(&self.sandbox_dir(sandbox_id), sandbox_id);
        }
    }

    /// Drop a sandbox's pending handshake: the nonce, so no hello from then
    /// on completes, and the four post-hello deliveries (credentials, client
    /// files, the agent and egress refusal notices), so none is sent. One
    /// list for this backend's own removers: the create rollback,
    /// `close_vm`'s claimed path and the pre-start rollback. The same five
    /// maps are also listed in `NativeMacOsVmBackend::forfeit_pending_handshake`
    /// and in the fc_supervisor_task and vm_supervisor_task walk-backs, so a
    /// new pending map is added to each.
    async fn forfeit_pending_handshake(&self, sandbox_id: SandboxId) {
        self.control
            .pending_nonces
            .write()
            .await
            .remove(&sandbox_id);
        self.control
            .pending_credentials
            .write()
            .await
            .remove(&sandbox_id);
        self.control
            .pending_client_files
            .write()
            .await
            .remove(&sandbox_id);
        self.control
            .pending_notices
            .write()
            .await
            .remove(&sandbox_id);
        self.control
            .pending_egress_notices
            .write()
            .await
            .remove(&sandbox_id);
    }

    async fn audit_create_failed(
        &self,
        actor: CreateActor,
        spec: &SandboxSpec,
        reason: &str,
        detail: &str,
        pass: CapabilityCheckPass,
    ) {
        let spec_kind = crate::codec::kind_request_str(spec.kind_requested);
        let payload = SandboxCreateFailedPayload {
            spec_kind: spec_kind.to_string(),
            reason: reason.to_string(),
            detail: detail.to_string(),
            authorizing_capability: pass.capability_id().to_string(),
        };
        let event = proxenos_audit::build_event(
            payload,
            Some(actor.user),
            Some(actor.session),
            actor.task,
            None,
        );
        self.audit.append_or_log(event).await;
    }

    /// Delegates to `ControlHost::exec_in` (byzantion/7.1).
    pub async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError> {
        self.exec_in_until(pass, sandbox_id, command, ExecStop::new())
            .await
    }

    /// [`Self::exec_in`] that also ends the exec when `stop` fires
    /// (`owed/release-readiness/t13/03`; `ControlHost::exec_in` has the rules).
    pub async fn exec_in_until(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
        stop: ExecStop,
    ) -> Result<ExecutionReport, SandboxError> {
        self.control.exec_in(pass, sandbox_id, command, stop).await
    }

    /// Delegates to `ControlHost::attach_in`.
    pub async fn attach_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: AttachCommand,
    ) -> Result<AttachSession, SandboxError> {
        self.control.attach_in(pass, sandbox_id, command).await
    }

    /// Delegates to `ControlHost::signal`.
    pub async fn signal(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        signal: Signal,
    ) -> Result<(), SandboxError> {
        self.control.signal(pass, sandbox_id, signal).await
    }

    /// Destroy a Firecracker sandbox: the AVF sequence, with two
    /// deliberate differences — the kill is a SIGKILL through the VMM's
    /// pidfd (an external process, not an in-process VM handle), and the
    /// supervisor task is NOT aborted (it must survive to `wait()`
    /// the corpse so no zombie outlives the sequence).
    ///
    /// The row is closed only on an observation (future/0088), under
    /// the gate with the entry still present:
    ///
    /// - a non-reaping `waitid` peek on the pidfd reports the VMM already
    ///   exited (a zombie not yet reaped) or `ECHILD` (already reaped) ⇒
    ///   `Ok` WITHOUT signalling or claiming: the supervisor classifies
    ///   the real exit (the same loser shape as the `ESRCH` arm below).
    ///   A retry after an unconfirmed destroy whose SIGKILL later kills the
    ///   VMM finds it exited (or reaped) and returns without claiming. The
    ///   supervisor then audits the exit by the gate's rule
    ///   (`super::supervisor_terminal_event`): as the destroy whose kill was
    ///   delivered first, when the hint decides the reason
    ///   (`owed/release-readiness/t11/06`).
    /// - the pidfd refuses the signal with `ESRCH` ⇒ the VMM is
    ///   already reaped and the supervisor is heading for this gate
    ///   with the real `ExitStatus` ⇒ `Ok` WITHOUT claiming (the
    ///   future/0087 loser shape: the supervisor writes the row from
    ///   `classify_exit` and emits `super::supervisor_terminal_event`'s
    ///   event, an earlier destroy's own where the gate's rule names it).
    ///   Destroy returns while the supervisor may still be in its
    ///   ungated reap, so a `get_sandbox` can read an ACTIVE row for a
    ///   sub-100 ms window, or up to 5 s longer when an accept loop does
    ///   not end; it converges without operator action.
    /// - otherwise ⇒ `destroy_signalled` if the signal was sent, then
    ///   the pidfd's readability within `DESTROY_KILL_BOUND` (it fires
    ///   on exit, so a zombie made by this signal counts: the supervisor
    ///   reaps): dead ⇒ claim + `Killed { 9 }`; alive at the bound, or no
    ///   observation ⇒ `Err`, no claim, entry intact — the retry is the ordinary
    ///   call, and if the VMM dies later the supervisor audits the exit by
    ///   that same rule. A retry that observes the death itself claims, and
    ///   audits its own.
    /// - dead, claimed and released, but the terminal-row write fails ⇒
    ///   `Err` that says so; the row stays ACTIVE with no entry, a retried
    ///   destroy returns `Ok(())` without closing it, and the next start's
    ///   reconcile orphans it (future/0238).
    pub async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        self.destroy_observing(pass, sandbox_id, reason, vmm_ended)
            .await
    }

    /// [`Self::destroy`] over an injected look for the VMM's end: a test cannot
    /// make a process that outlives a delivered SIGKILL.
    async fn destroy_observing<F>(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
        ended: impl FnOnce(Arc<OwnedFd>) -> F,
    ) -> Result<(), SandboxError>
    where
        F: Future<Output = std::io::Result<bool>>,
    {
        let record = DestroyRecord::new(&pass, reason);
        if !self
            .close_vm(sandbox_id, Some(record.clone()), ended)
            .await?
        {
            return Ok(());
        }

        let owner = self
            .store
            .get_sandbox(sandbox_id)
            .await?
            .map(|r| r.sandbox.owner_user)
            .ok_or(SandboxError::NotFound)?;
        let payload =
            super::destroyed_payload(sandbox_id, &record.reason, &record.authorizing_capability);
        let event = proxenos_audit::build_event(payload, Some(owner), None, None, None);
        self.audit
            .append(event)
            .await
            .map_err(|e| SandboxError::Backend(format!("audit append: {e}")))?;

        Ok(())
    }

    /// The gated close [`Self::destroy`] runs before its audit, shared with
    /// `create`'s rollback (future/0155). `Ok(true)` = this call observed the
    /// VMM dead and closed the row; `Ok(false)` = no entry, or the VMM had
    /// already exited (reaped or not) and the supervisor records the exit.
    /// `Err` is one of two shapes:
    /// - **Unconfirmed** — nothing claimed or released, the entry and the
    ///   supervisor intact; a retry is the ordinary call;
    /// - **claimed, released, row write failed** — the row stays ACTIVE with
    ///   NO entry, so a retry reads "no entry" and cannot close it; the next
    ///   start's reconcile does (future/0238).
    ///
    /// `record` is left on the gate when the signal is delivered, for a
    /// supervisor that outlives this call's bound; the rollback has none.
    ///
    /// `ended` looks for the VMM's end after the signal ([`vmm_ended`]).
    async fn close_vm<F>(
        &self,
        sandbox_id: SandboxId,
        record: Option<DestroyRecord>,
        ended: impl FnOnce(Arc<OwnedFd>) -> F,
    ) -> Result<bool, SandboxError>
    where
        F: Future<Output = std::io::Result<bool>>,
    {
        let (gate, harness_image) = match self
            .active_vms
            .read()
            .await
            .get(&sandbox_id)
            .map(|active| (Arc::clone(&active.gate), active.harness_image))
        {
            Some(found) => found,
            None => {
                // Already gone: the supervisor's walk-back unregisters
                // the policy too, so this is the idempotent belt. It
                // lives here, not ahead of the lookup — an unconfirmed
                // destroy must not strip a live sandbox's policy.
                if let Some(egress) = &self.egress {
                    egress.unregister_sandbox_policy(sandbox_id).await;
                }
                return Ok(false);
            }
        };
        // R1: flush the harness image before the kill, OUTSIDE the gate, so
        // the bound never holds a concurrent destroy or the supervisor. A VM
        // that exits meanwhile ends the flush at once (its channel closes).
        if harness_image {
            self.control.flush_harness_image(sandbox_id).await;
        }
        let _cleanup_guard = gate.cleanup_in_progress.lock().await;
        let (pid, pidfd) = {
            let active_vms = self.active_vms.read().await;
            let Some(current) = active_vms.get(&sandbox_id) else {
                return Ok(false);
            };
            if !Arc::ptr_eq(&current.gate, &gate) {
                return Ok(false);
            }
            (current.pid, Arc::clone(&current.pidfd))
        };

        // Signal and observe through the pidfd, never the bare pid (R16):
        // the supervisor reaps ungated, and once it has, the PID may name
        // another process, while the pidfd still names only this VMM. It
        // signals the process, not its group; the group is the VMM alone
        // (no jailer, a single-process VMM; the live
        // `live_boot_handshake_exec_and_mac_stack` counts it on a real VMM).
        //
        // A VMM that already exited on its own (a crash, a cgroup OOM kill)
        // and is a zombie the supervisor has not reaped yet would still take
        // the signal and read as dead, and destroy would record its own kill
        // over the real exit. So first peek, without reaping: an exited or
        // already-reaped VMM is the supervisor's to classify from its real
        // status and OOM evidence. The peek only ever short-circuits on
        // evidence of an exit; any other answer leaves the path below as is.
        // An exit between the peek and the signal is still recorded as the
        // kill (a residual of microseconds).
        let peek = rustix::process::waitid(
            rustix::process::WaitId::PidFd(std::os::fd::AsFd::as_fd(&*pidfd)),
            rustix::process::WaitIdOptions::EXITED
                | rustix::process::WaitIdOptions::NOHANG
                | rustix::process::WaitIdOptions::NOWAIT,
        );
        if matches!(peek, Ok(Some(_)) | Err(rustix::io::Errno::CHILD)) {
            tracing::info!(
                sandbox_id = %sandbox_id,
                pid,
                "destroy: VMM already exited on its own; the supervisor records the exit"
            );
            return Ok(false);
        }
        let kill = rustix::process::pidfd_send_signal(&pidfd, rustix::process::Signal::KILL);
        match kill {
            Ok(()) => gate.mark_destroy_signalled(record),
            Err(rustix::io::Errno::SRCH) => {
                // A pidfd refuses a signal only once its process is
                // reaped: here, reaped between the peek and the signal.
                tracing::info!(
                    sandbox_id = %sandbox_id,
                    pid,
                    "destroy: VMM already reaped (its pidfd refuses the signal); \
                     the supervisor records the exit"
                );
                return Ok(false);
            }
            Err(_) => {}
        }
        // OBSERVE before claiming anything: a pidfd turns readable when its
        // process exits, zombie or reaped. No observation is never death.
        let observed = ended(pidfd).await;
        if !observed.map_err(|error| {
            SandboxError::Backend(format!(
                "destroy unconfirmed for sandbox {sandbox_id}: could not observe VMM death: {error}"
            ))
        })? {
            let signal_detail = match kill {
                Ok(()) => "SIGKILL issued".to_string(),
                Err(error) => format!("SIGKILL failed ({error})"),
            };
            tracing::warn!(
                sandbox_id = %sandbox_id,
                pid,
                %signal_detail,
                "destroy: unconfirmed; the VMM is still alive at the bound — \
                 the sandbox stays ACTIVE with its entry intact; retry destroy"
            );
            return Err(SandboxError::Backend(format!(
                "destroy unconfirmed for sandbox {sandbox_id}: {signal_detail}; VMM {} still \
                 alive after {}s",
                pid,
                DESTROY_KILL_BOUND.as_secs()
            )));
        }

        let mut active = {
            let mut active_vms = self.active_vms.write().await;
            gate.destroy_owns_cleanup.store(true, Ordering::Release);
            active_vms
                .remove(&sandbox_id)
                .expect("active entry was rechecked while holding its cleanup gate")
        };
        // The policy goes first: a connection that a loop accepted lives on in
        // a task of its own, and the wait for the loops can take its bound.
        if let Some(egress) = &self.egress {
            egress.unregister_sandbox_policy(sandbox_id).await;
        }
        active.accept.end(sandbox_id).await;

        self.attribution.unregister_vsock(active.cid).await;
        self.forfeit_pending_handshake(sandbox_id).await;
        self.control
            .live_control_channels
            .write()
            .await
            .remove(&sandbox_id);
        let _ = std::fs::remove_dir_all(&active.sandbox_dir);

        let when = OffsetDateTime::now_utc();
        // Observed, released, and a retry finds no
        // entry (future/0238); reconcile closes the row at next start.
        self.store
            .mark_sandbox_terminated(sandbox_id, when, TerminationReason::Killed { signal: 9 })
            .await
            .map_err(|e| super::row_write_failed(sandbox_id, "stopped", e))?;
        Ok(true)
    }

    /// Reconcile Firecracker sandboxes at daemon startup — the ONE
    /// rule that diverges from the VM twins' pure orphaning (ledger
    /// 8): a `firecracker` child can outlive proxd, so each surviving
    /// row's handle is identity-checked (PID alive
    /// AND `/proc` start-time matches — the PID-reuse guard) and a
    /// matching group is `killpg(SIGKILL)`ed before the shared orphan
    /// body marks the rows `Orphaned`/`daemon_restart`.
    /// Identity-mismatch or already-dead goes straight to orphan —
    /// never a kill at a recycled PID. The same goes for
    /// a VMM that only the record in its folder names; it has no row to
    /// close. A folder stays until its VMM was seen to end.
    pub async fn reconcile_at_startup(&self) -> Result<ReconcileReport, SandboxError> {
        self.reconcile_with(|surviving| super::fc_cgroup::stop_left_slices(&surviving))
            .await
    }

    /// The VMMs named by the record in a sandbox's folder and by no row of
    /// `active`: a create that never finished, or an earlier pass that did not
    /// see the VMM end. A folder without a readable record is left alone.
    fn vmms_without_a_row(&self, active: &[SandboxRecord]) -> Vec<(SandboxId, FcHandle)> {
        let root = host_posture::micro_vm_socket_dir(&self.state_dir, "");
        let entries = match std::fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => {
                tracing::warn!(
                    dir = %root.display(),
                    %error,
                    "firecracker reconcile: could not list the sandboxes' folders"
                );
                return Vec::new();
            }
        };
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|name| {
                    Uuid::parse_str(name)
                        .ok()
                        .filter(|id| id.to_string() == name)
                })
                .map(SandboxId)
            else {
                continue;
            };
            if !entry.file_type().is_ok_and(|kind| kind.is_dir())
                || active.iter().any(|record| record.sandbox.id == id)
            {
                continue;
            }
            match read_vmm_record(&entry.path()) {
                Ok(handle) => found.push((id, handle)),
                Err(error) => tracing::warn!(
                    sandbox_id = %id,
                    dir = %entry.path().display(),
                    %error,
                    "firecracker reconcile: a sandbox's folder without a row and without a \
                     readable record of its VMM; left alone. It can be deleted once no \
                     firecracker process runs"
                ),
            }
        }
        found
    }

    // Inject the stops of the slices, the one step that waits for another
    // program: what a silent systemd must not touch stays real.
    async fn reconcile_with(
        &self,
        stop_left_slices: impl FnOnce(Vec<SandboxId>) -> usize + Send + 'static,
    ) -> Result<ReconcileReport, SandboxError> {
        let active = self.store.list_active_native_linux_vm().await?;
        // Every VMM that an earlier run may have left: those that a row names,
        // then those that only the record in their folder names.
        let mut left = Vec::new();
        for record in &active {
            match record.backend_handle.as_deref().and_then(FcHandle::parse) {
                Some(handle) => left.push((record.sandbox.id, handle)),
                None => tracing::warn!(
                    sandbox_id = %record.sandbox.id,
                    handle = ?record.backend_handle,
                    "firecracker reconcile: unparseable backend handle; orphaning without kill"
                ),
            }
        }
        let mut surviving: Vec<SandboxId> = left.iter().map(|(id, _)| *id).collect();
        let with_a_row = left.len();
        left.extend(self.vmms_without_a_row(&active));

        let mut ended = Vec::new();
        let mut signalled = Vec::new();
        for (index, (sandbox_id, handle)) in left.into_iter().enumerate() {
            match killpg_if_identity_matches(handle, sandbox_id) {
                Ok(false) => ended.push(sandbox_id),
                Ok(true) => {
                    signalled.push((sandbox_id, handle));
                    if index < with_a_row {
                        tracing::info!(
                            sandbox_id = %sandbox_id,
                            pgid = handle.pid,
                            "firecracker reconcile: ending a surviving VMM process group"
                        );
                    } else {
                        surviving.push(sandbox_id);
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            pgid = handle.pid,
                            "firecracker reconcile: ending a VMM that no active row names"
                        );
                    }
                }
                Err(error) => {
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        pid = handle.pid,
                        %error,
                        "firecracker reconcile: could not read whether the VMM still runs; its \
                         folder stays for the next start"
                    );
                    keep_vmm_record(&self.sandbox_dir(sandbox_id), handle, sandbox_id);
                }
            }
        }
        // A folder goes only once its VMM was seen to end. One bound for all.
        let deadline = tokio::time::Instant::now() + DESTROY_KILL_BOUND;
        for (sandbox_id, handle) in signalled {
            loop {
                if matches!(handle.still_runs(), Ok(false)) {
                    ended.push(sandbox_id);
                    break;
                }
                if tokio::time::Instant::now() >= deadline {
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        pid = handle.pid,
                        "firecracker reconcile: the VMM was not seen to end within {}s; its \
                         folder stays for the next start",
                        DESTROY_KILL_BOUND.as_secs()
                    );
                    keep_vmm_record(&self.sandbox_dir(sandbox_id), handle, sandbox_id);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        for sandbox_id in ended {
            remove_sandbox_dir(&self.sandbox_dir(sandbox_id), sandbox_id);
        }
        // future/0085: the per-VM SLICE outlives its scope by design, and the
        // supervisor task that would have stopped it died with the daemon —
        // stop them here. After every kill: this is the one step that waits for
        // systemd, and it may end early.
        let _ = tokio::task::spawn_blocking(move || stop_left_slices(surviving)).await;
        Ok(orphan_active_rows(&self.store, &self.audit, active).await)
    }
}

impl super::NativeSandboxBackend for FirecrackerBackend {
    fn name(&self) -> &'static str {
        "native_linux_vm"
    }

    async fn teardown_snapshot(&self, sandbox_id: SandboxId) -> super::TeardownSnapshot {
        super::TeardownSnapshot {
            active_entry: self.active_vms.read().await.contains_key(&sandbox_id),
            live_control_channel: self.control.has_live_control_channel(sandbox_id).await,
            pending_nonce: self
                .control
                .pending_nonces
                .read()
                .await
                .contains_key(&sandbox_id),
            pending_credentials: self
                .control
                .pending_credentials
                .read()
                .await
                .contains_key(&sandbox_id),
            pending_client_files: self
                .control
                .pending_client_files
                .read()
                .await
                .contains_key(&sandbox_id),
            pending_notices: self
                .control
                .pending_notices
                .read()
                .await
                .contains_key(&sandbox_id),
            pending_egress_notices: self
                .control
                .pending_egress_notices
                .read()
                .await
                .contains_key(&sandbox_id),
            egress_policy: match &self.egress {
                Some(egress) => Some(egress.is_registered(sandbox_id).await),
                None => None,
            },
        }
    }
}

#[async_trait]
impl SandboxSupervisor for FirecrackerBackend {
    async fn accept_control_handshake(
        &self,
        conn: Connection,
        hello: SandboxControlHello,
    ) -> Result<(), SandboxError> {
        self.control
            .accept_control_handshake(self, conn, hello)
            .await
    }
}

/// The hybrid-vsock peer hook — the AVF impl verbatim: the CID the
/// accept loop stamped (implied by WHICH per-VM mux the connection
/// arrived on) against the shared `Attribution` map `create()`
/// populated. `lookup_vsock` returning `Some` here is a Linux first.
#[async_trait]
impl PeerAttribution for FirecrackerBackend {
    fn peer_kind(&self) -> &'static str {
        "cid"
    }

    async fn attribute(&self, peer: &PeerInfo) -> Option<SandboxId> {
        match peer.cid {
            Some(cid) => self.attribution.lookup_vsock(cid).await,
            None => None,
        }
    }
}

/// Whether the VMM behind `pidfd` was seen to end within `DESTROY_KILL_BOUND`:
/// a pidfd turns readable when its process exits.
async fn vmm_ended(pidfd: Arc<OwnedFd>) -> std::io::Result<bool> {
    // tokio 1.53.3 deprecates `with_interest` for the unsafe
    // `register_with_interest` (RUSTSEC-2026-0386), but this backend's
    // only `unsafe` is the one `pre_exec` (.claude/rules/vm-backends.md),
    // so it keeps the safe constructor. The register contract still
    // holds: the AsyncFd owns an `Arc` clone of the pidfd's `OwnedFd`,
    // so the fd stays open and names the same file description for the
    // AsyncFd's whole life. The allow covers this one constructor call
    // only, so no other deprecation in the observation is silenced.
    #[allow(deprecated)]
    let registered = tokio::io::unix::AsyncFd::with_interest(pidfd, tokio::io::Interest::READABLE);
    match registered {
        Ok(watch) => match tokio::time::timeout(DESTROY_KILL_BOUND, watch.readable()).await {
            Ok(Ok(_exited)) => Ok(true),
            Ok(Err(error)) => Err(error),
            Err(_elapsed) => Ok(false),
        },
        Err(error) => Err(error),
    }
}

/// Per-VM control-mux accept loop (`<uds>_52000`): the shared
/// [`serve_control_listener`] over this VM's mux socket.
async fn run_control_accept_loop(
    listener: UnixListener,
    backend: Arc<FirecrackerBackend>,
    sandbox_id: SandboxId,
    cid: u32,
) {
    let nonces = backend.control.pending_nonces.clone();
    let mux = ControlMux {
        listener,
        accepting: proxenos_ipc::UnixAcceptSupport::new(),
        sandbox_id,
        cid,
    };
    serve_control_listener(mux, backend, nonces, sandbox_id).await;
}

/// The control mux: each accepted `UnixStream` is a guest dial of `AF_VSOCK`
/// CID2:52000 that Firecracker surfaced on this VM's mux. The CID is implied by
/// the socket, so every connection is stamped with the one of this VM.
struct ControlMux {
    listener: UnixListener,
    /// future/0089: the shared IPC accept support — a spare descriptor,
    /// transient-fault classification, exhaustion backoff — so a host-wide
    /// EMFILE or a guest connection reset between readiness and accept
    /// does not end this VM's control plane while the VM keeps running.
    accepting: proxenos_ipc::UnixAcceptSupport,
    sandbox_id: SandboxId,
    cid: u32,
}

impl ControlListener for ControlMux {
    const LABEL: &'static str = "this listener's VM";

    async fn accept(&mut self) -> Option<Result<Connection, SandboxError>> {
        match self.accepting.accept(&self.listener).await {
            Ok((stream, _)) => Some(Ok(Connection::from_uds_with_cid(stream, self.cid))),
            Err(e) => {
                // Only a fault retrying cannot repair returns, and that exit is
                // WARN: the daemon's default level is `info`.
                tracing::warn!(
                    sandbox_id = %self.sandbox_id,
                    error = %e,
                    "firecracker control mux accept loop closed on a fatal accept fault"
                );
                None
            }
        }
    }
}

/// Per-VM egress-mux accept loop (`v.sock_52001`, byzantion/8.4). Each
/// accepted `UnixStream` is a guest dial of `AF_VSOCK` CID2:52001 that
/// Firecracker surfaced on this VM's mux — one `CONNECT` tunnel the
/// in-guest egress relay opened. The stream is handed to the shared
/// [`EgressProxy`], which parses the `CONNECT`, matches the policy,
/// re-checks the capability, audits, and (on allow) splices the tunnel
/// — the proxy code is shared with the UDS/AVF/HCS paths and
/// unmodified (the egress-diff-is-empty rule, v1.0/phase-7). [`DataPorts::wrap`]
/// takes the guest's framing off before that.
///
/// The originating sandbox is this listener's own `sandbox_id` — the
/// listener is per-VM, so no per-connection attribution lookup and no
/// handshake (the data-plane posture, ADR 0023 decision 2; the
/// monotonic CID allocator is what keeps it sound).
async fn run_egress_accept_loop(
    listener: UnixListener,
    egress: Arc<EgressProxy>,
    sandbox_id: SandboxId,
    data_ports: Arc<DataPorts>,
) {
    let accepting = proxenos_ipc::UnixAcceptSupport::new();
    loop {
        let stream = match accepting.accept(&listener).await {
            Ok((s, _)) => s,
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "firecracker egress mux accept loop closed on a fatal accept fault"
                );
                break;
            }
        };
        let Some(permit) = egress.try_acquire_connection() else {
            drop(stream);
            continue;
        };
        let egress = Arc::clone(&egress);
        let data_ports = Arc::clone(&data_ports);
        tokio::spawn(async move {
            egress
                .serve_vsock_connection(sandbox_id, data_ports.wrap(stream), permit)
                .await;
        });
    }
}

/// Per-VM inference-mux accept loop (`v.sock_52002`, byzantion/8.4).
/// Each accepted `UnixStream` is one HTTP connection the in-guest
/// inference pump opened on behalf of a harness; it is pushed through
/// the sandbox's [`InferenceChannelHandle`] — the daemon's endpoint
/// serves it with structural `sandbox:<id>` attribution. Like egress,
/// no per-connection attribution lookup and **no handshake**: the
/// per-VM listener is the identity.
///
/// The loop owns the handle; when it ends (the supervisor walk-back or
/// `destroy()` aborts the task) the handle drops and the daemon-side
/// server for this sandbox drains. Push failures mean the daemon side
/// is gone (shutdown) — the stream is dropped and the guest sees a
/// closed connection.
async fn run_inference_accept_loop(
    listener: UnixListener,
    handle: InferenceChannelHandle,
    sandbox_id: SandboxId,
    data_ports: Arc<DataPorts>,
) {
    let accepting = proxenos_ipc::UnixAcceptSupport::new();
    loop {
        let stream = match accepting.accept(&listener).await {
            Ok((s, _)) => s,
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "firecracker inference mux accept loop closed on a fatal accept fault"
                );
                break;
            }
        };
        if !handle.push(Box::new(data_ports.wrap(stream))) {
            tracing::debug!(
                sandbox_id = %sandbox_id,
                "inference channel server gone; dropping connection"
            );
        }
    }
}

/// Accept-and-drop loop for an UNWIRED egress/inference mux — a `None`
/// backend dep, or a sandbox outside the data-plane gate (no
/// `DnsAllowList` policy / no `Mount::InferenceSocket`). Dropping the
/// stream closes the guest's connection immediately — fail-closed; the
/// wired paths are [`run_egress_accept_loop`] /
/// [`run_inference_accept_loop`] (byzantion/8.4).
async fn run_drop_loop(listener: UnixListener, sandbox_id: SandboxId, label: &'static str) {
    let accepting = proxenos_ipc::UnixAcceptSupport::new();
    loop {
        match accepting.accept(&listener).await {
            Ok(_) => {
                tracing::debug!(
                    sandbox_id = %sandbox_id,
                    mux = label,
                    "dropping mux connection (data plane lands at byzantion/8.4)"
                );
            }
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    mux = label,
                    error = %e,
                    "firecracker mux accept loop closed on a fatal accept fault"
                );
                break;
            }
        }
    }
}

/// Drain the VMM's stdout/stderr into tracing, tagged with the
/// sandbox id — the guest serial console rides stdout (the spike's
/// free boot-diagnostics channel; ADR 0023 consequences).
fn spawn_console_drainers(child: &mut tokio::process::Child, sandbox_id: SandboxId) {
    if let Some(stdout) = child.stdout.take() {
        tokio::spawn(drain_console(stdout, move |line| {
            tracing::info!(sandbox_id = %sandbox_id, "guest console: {line}");
        }));
    }
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(drain_console(stderr, move |line| {
            tracing::warn!(sandbox_id = %sandbox_id, "firecracker stderr: {line}");
        }));
    }
}

/// Hand each line of one of the VMM's streams to `log` until it ends or fails.
async fn drain_console(mut output: impl tokio::io::AsyncRead + Unpin, mut log: impl FnMut(&str)) {
    use tokio::io::AsyncReadExt;
    let mut lines = super::console::ConsoleLines::new();
    let mut piece = [0u8; super::console::PIECE_BYTES];
    while let Ok(n @ 1..) = output.read(&mut piece).await {
        lines.feed(&piece[..n], false, &mut log);
    }
    lines.feed(&[], true, log);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::UnixStream;

    /// owed/release-readiness/t9/172 and t9/174: a guest's start line, on the VMM's
    /// stdout or its stderr, reaches proxd's log without the nonce and the env
    /// values, and neither a bad byte nor a long line ends the reading.
    #[tokio::test]
    async fn the_vmm_output_is_logged_without_the_start_values() {
        use super::super::cmdline::console_rig::{self, Log, START_LINE};
        let dir = tempfile::TempDir::new().unwrap();
        let output = dir.path().join("output");
        // It ends in the middle of a line.
        let console = [console_rig::console(), START_LINE.into()].concat();
        std::fs::write(&output, console).unwrap();
        let (log, _guard) = Log::of_this_thread();
        let mut child = tokio::process::Command::new("sh")
            .args(["-c", "cat \"$1\"; cat \"$1\" >&2", "sh"])
            .arg(&output)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        spawn_console_drainers(&mut child, SandboxId(uuid::Uuid::new_v4()));
        assert!(child.wait().await.unwrap().success());
        let from = ["guest console: ", "firecracker stderr: "];
        for _ in 0..400 {
            let text = log.text();
            if from.iter().all(|from| text.matches(from).count() == 5) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        log.assert_holds(4, 2);
        let text = log.text();
        for from in from {
            assert_eq!(text.matches(from).count(), 5, "{from:?} in\n{text}");
        }
    }

    /// `future/0185`: the decision names EVERY missing prerequisite, in
    /// check order, over all eight (kvm × binary × image) combinations, and
    /// the pidfd and socket-path checks alone and with every other. The
    /// old `probe_kvm()?` short-circuit and the image arm reached only on a
    /// passing probe each drop a reason from the multi-failure rows.
    #[test]
    fn tier_decision_names_every_missing_prerequisite() {
        let kvm_err = || FirecrackerProbeError::KvmMissing;
        let bin_err = || FirecrackerProbeError::Binary {
            path: PathBuf::from("/nonexistent/firecracker"),
            detail: "No such file or directory (os error 2)".into(),
        };
        let pidfd_err = || FirecrackerProbeError::Pidfd {
            detail: "pidfd_open: Function not implemented (os error 38)".into(),
        };
        let kvm = kvm_err().to_string();
        let bin = bin_err().to_string();
        let pidfd = pidfd_err().to_string();
        let sock_err = || FirecrackerProbeError::SocketPath {
            refusal: "the state directory's path is too long".into(),
        };
        let sock = sock_err().to_string();
        let img = EMPTY_GUEST_IMAGE_REASON;
        let absent = |s: String| TierDecision::Absent(s);
        // Literal expectations, row by row: the format is pinned here, not
        // re-derived from production code.
        let rows: [(bool, bool, bool, bool, bool, TierDecision); 11] = [
            (true, true, true, true, true, TierDecision::Offered),
            (true, true, true, true, false, absent(img.to_string())),
            (true, false, true, true, true, absent(bin.clone())),
            (
                true,
                false,
                true,
                true,
                false,
                absent(format!("2 prerequisites missing: (1) {bin} | (2) {img}")),
            ),
            (false, true, true, true, true, absent(kvm.clone())),
            (
                false,
                true,
                true,
                true,
                false,
                absent(format!("2 prerequisites missing: (1) {kvm} | (2) {img}")),
            ),
            (
                false,
                false,
                true,
                true,
                true,
                absent(format!("2 prerequisites missing: (1) {kvm} | (2) {bin}")),
            ),
            (
                false,
                false,
                true,
                true,
                false,
                absent(format!(
                    "3 prerequisites missing: (1) {kvm} | (2) {bin} | (3) {img}"
                )),
            ),
            (true, true, false, true, true, absent(pidfd.clone())),
            (true, true, true, false, true, absent(sock.clone())),
            (
                false,
                false,
                false,
                false,
                false,
                absent(format!(
                    "5 prerequisites missing: (1) {kvm} | (2) {bin} | (3) {pidfd} | (4) {sock} \
                     | (5) {img}"
                )),
            ),
        ];
        for (kvm_ok, bin_ok, pidfd_ok, sock_ok, image_ready, expected) in rows {
            let kvm_r = if kvm_ok { Ok(()) } else { Err(kvm_err()) };
            let bin_r = if bin_ok { Ok(()) } else { Err(bin_err()) };
            let pidfd_r = if pidfd_ok { Ok(()) } else { Err(pidfd_err()) };
            let sock_r = if sock_ok { Ok(()) } else { Err(sock_err()) };
            assert_eq!(
                tier_decision(true, kvm_r, bin_r, pidfd_r, sock_r, image_ready),
                expected,
                "kvm_ok={kvm_ok} bin_ok={bin_ok} pidfd_ok={pidfd_ok} sock_ok={sock_ok} \
                 image_ready={image_ready}"
            );
        }
        // A key of the local model port in a path goes with its own reason, and
        // the others stay.
        let with_a_key = Err(FirecrackerProbeError::Binary {
            path: "pxk_0a0a".into(),
            detail: "No such file or directory (os error 2)".into(),
        });
        assert_eq!(
            tier_decision(true, Err(kvm_err()), with_a_key, Ok(()), Ok(()), true),
            absent(format!(
                "2 prerequisites missing: (1) {kvm} | (2) {KEY_IN_A_PATH_REASON}"
            ))
        );
        assert!(!KEY_IN_A_PATH_REASON.contains("pxk_"));
        // Another processor: the one reason, whatever the host has or lacks.
        for kvm_r in [Ok(()), Err(kvm_err())] {
            assert_eq!(
                tier_decision(false, kvm_r, Ok(()), Ok(()), Ok(()), true),
                absent(ARCH_REASON.to_string())
            );
        }
    }

    /// owed/release-readiness/t7/07: a state directory of 54 bytes leaves room
    /// for the longest mux socket, and one of 55 does not.
    #[test]
    fn a_state_dir_too_long_for_a_mux_socket_fails_the_startup_probe() {
        let state_dir = |bytes: usize| PathBuf::from(format!("/{}", "s".repeat(bytes - 1)));
        assert!(probe_socket_path(&state_dir(54)).is_ok());
        let refused = probe_socket_path(&state_dir(55)).unwrap_err().to_string();
        assert!(
            refused.contains("/v.sock_52007 is 108 bytes")
                && refused.ends_with("Fix: start proxd with a shorter --state-dir."),
            "{refused}"
        );
    }

    /// The backstop behind that probe: a create over the limit refuses
    /// `TierUnavailable` with the same text, before its directory exists.
    #[tokio::test]
    async fn a_create_over_the_socket_path_limit_is_tier_unavailable() {
        let BackendRig {
            mut backend,
            tmp,
            pass,
            user,
            session,
        } = backend_rig().await;
        let state_dir = tmp.path().join("s".repeat(60));
        Arc::get_mut(&mut backend).expect("sole owner").state_dir = state_dir.clone();
        let spec = SandboxSpec {
            kind_requested: SandboxKindRequest::NativeVm,
            limits: crate::spec::ResourceLimits {
                memory_bytes: 128 * 1024 * 1024,
                cpu_millicores: 100,
                pids_max: Some(32),
                wall_time: std::time::Duration::from_secs(5),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mounts: vec![],
            env: vec![],
            networking: NetworkingMode::None,
            wasm_module: None,
            wasi_features: crate::spec::WasiFeatures {
                preopened_dirs: vec![],
                env_vars: vec![],
                allow_wasi_threads: false,
                allow_network: false,
                daemon_host_functions: false,
            },
            label: "t7-07".into(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
            name_hint: "t7-07".into(),
        };
        let err = backend
            .create(
                pass,
                spec,
                user,
                None,
                session,
                crate::EgressCapabilities::default(),
            )
            .await
            .expect_err("the path is over the limit");
        assert!(
            matches!(&err, SandboxError::TierUnavailable(m)
                if m.contains("Linux accepts at most 107. Fix: ")),
            "{err:?}"
        );
        assert!(!state_dir.exists(), "nothing allocated");
    }

    /// Each reason names a remedy an operator can act on from a bundle
    /// install, and the `/dev/kvm` reason says whether the device exists
    /// (operator ruling 2026-10-15: always WARN, the text tells the cases apart).
    #[test]
    fn tier_absent_reasons_name_their_remedy() {
        let missing = FirecrackerProbeError::KvmMissing.to_string();
        assert!(missing.contains("does not exist"), "{missing}");
        assert!(!missing.contains("kvm` group"), "{missing}");
        let unusable = FirecrackerProbeError::Kvm {
            detail: "Permission denied (os error 13)".into(),
        }
        .to_string();
        assert!(unusable.contains("kvm` group"), "{unusable}");
        for e in [
            FirecrackerProbeError::Binary {
                path: PathBuf::from("firecracker"),
                detail: "not found".into(),
            },
            FirecrackerProbeError::Version {
                path: PathBuf::from("firecracker"),
                found: "Firecracker v1.15.0".into(),
            },
        ] {
            let text = e.to_string();
            assert!(text.contains(FIRECRACKER_BINARY_REMEDY), "{text}");
            assert!(
                !text.contains("get-firecracker.sh"),
                "stale spike remedy: {text}"
            );
        }
        assert!(EMPTY_GUEST_IMAGE_REASON.contains("Linux proxd bundle embeds it"));
        let refused = FirecrackerProbeError::Version {
            path: PathBuf::from("firecracker"),
            found: "Firecracker v1.18.0".into(),
        }
        .to_string();
        assert!(
            refused.contains("requires v1.19.0 or a later v1.19.x, the one release line that"),
            "{refused}"
        );
        // v1.17 and v1.18 do not carry the fault that the old floor named.
        assert!(!refused.contains("CVE"), "{refused}");
    }

    struct DestroyFixture {
        backend: Arc<FirecrackerBackend>,
        _tmp: tempfile::TempDir,
        pass: Option<CapabilityCheckPass>,
        user: UserId,
        session: SessionId,
        id: SandboxId,
        pid: i32,
        gate: Arc<ExitGate>,
        dir: PathBuf,
        /// The entry's descriptor, held weakly: dead once every clone has
        /// dropped, i.e. the descriptor is closed.
        pidfd: std::sync::Weak<OwnedFd>,
    }

    impl DestroyFixture {
        /// Swap the entry's pidfd for `fd` (a reaped process's pidfd, or a
        /// descriptor that is no pidfd at all).
        async fn replace_pidfd(&mut self, fd: OwnedFd) {
            let fd = Arc::new(fd);
            self.pidfd = Arc::downgrade(&fd);
            self.backend
                .active_vms
                .write()
                .await
                .get_mut(&self.id)
                .unwrap()
                .pidfd = fd;
        }

        fn pidfd_closed(&self) -> bool {
            self.pidfd.strong_count() == 0
        }

        async fn reason(&self) -> Option<TerminationReason> {
            self.backend
                .store
                .get_sandbox(self.id)
                .await
                .unwrap()
                .unwrap()
                .sandbox
                .termination_reason
        }

        async fn terminal_events(&self) -> Vec<String> {
            self.backend
                .audit
                .query(proxenos_audit::AuditQuery {
                    since_sequence: None,
                    limit: None,
                    event_kind: None,
                    actor_user: None,
                    actor_session: None,
                    actor_task: None,
                    actor_sandbox: None,
                })
                .await
                .unwrap()
                .into_iter()
                .filter(|e| {
                    e.event_kind == "sandbox.destroyed"
                        || e.event_kind == "sandbox.unexpected_termination"
                })
                .map(|e| e.event_kind)
                .collect()
        }

        async fn assert_active(&self) {
            assert_eq!(self.reason().await, None);
            assert!(self.terminal_events().await.is_empty());
            assert!(!self.gate.destroy_owns_cleanup.load(Ordering::Acquire));
            assert!(
                !self.gate.destroy_signalled.load(Ordering::Acquire),
                "a failed kill is not a reason hint"
            );
            let mut active = self.backend.active_vms.write().await;
            let entry = active.get_mut(&self.id).expect("entry retained");
            assert!(!entry.supervisor.is_finished());
            assert!(entry.accept.are_running());
            assert!(self.dir.exists());
        }

        /// Give the sandbox an egress policy and a control channel, so that a
        /// test can read whether a close released them.
        async fn wire(&self) {
            let capability = self.pass.as_ref().unwrap().capability_id();
            let egress = self.backend.egress.as_ref().expect("a rig with egress");
            egress
                .register_sandbox_policy(
                    self.id,
                    ssh_to_github(),
                    crate::EgressCapabilities {
                        network_policy: Some(capability),
                        ssh_dial: None,
                    },
                    self.user,
                    self.session,
                    None,
                    crate::egress::EgressNotice::slot().0,
                )
                .await;
            let _ = crate::test_support::LoopEnd::watch(&self.backend.control, None, self.id).await;
            assert_eq!(self.wired().await, (true, true));
        }

        /// Whether the sandbox still has its policy and its control channel.
        async fn wired(&self) -> (bool, bool) {
            let policy = self
                .backend
                .egress
                .as_ref()
                .expect("a rig with egress")
                .is_registered(self.id)
                .await;
            let channels = self.backend.control.live_control_channels.read().await;
            (policy, channels.contains_key(&self.id))
        }

        /// A pass for a second destroy under the capability of the first.
        async fn retry_pass(
            &self,
            capability: proxenos_types::CapabilityId,
        ) -> CapabilityCheckPass {
            use proxenos_capabilities::{
                CapabilityEngine as _, CapabilityEngineImpl, CapabilityGrant, CheckContext,
            };
            let pool = self.backend.store.pool_for_test().clone();
            CapabilityEngineImpl::new(pool, self.backend.audit.clone())
                .check(
                    capability,
                    &CapabilityGrant::sandbox_lifecycle_all(),
                    CheckContext {
                        calling_task: None,
                        calling_session: Some(self.session),
                        calling_sandbox: None,
                        operation_summary: "test.destroy-retry".into(),
                    },
                )
                .await
                .unwrap()
        }

        /// Wait until the supervisor has collected this fixture's child.
        async fn await_the_reap(&self) {
            tokio::time::timeout(Duration::from_secs(5), async {
                while read_proc_stat(self.pid).unwrap().is_some() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("the supervisor collects its child");
        }

        /// Signal only this fixture's child, independently of destroy.
        fn sigkill(&self) {
            rustix::process::kill_process(
                rustix::process::Pid::from_raw(self.pid).unwrap(),
                rustix::process::Signal::KILL,
            )
            .unwrap();
        }

        /// [`Self::sigkill`], then wait for the real supervisor's terminal event.
        async fn sigkill_and_await_the_supervisor(&self) {
            self.sigkill();
            tokio::time::timeout(Duration::from_secs(5), async {
                while self.terminal_events().await.is_empty() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("supervisor records the independent exit");
        }

        async fn finish_with_external_sigkill(&self) {
            // The supervisor must classify this exit without a destroy hint.
            self.sigkill_and_await_the_supervisor().await;
            assert!(matches!(
                self.reason().await,
                Some(TerminationReason::BackendError(_))
            ));
            assert_eq!(
                self.terminal_events().await,
                vec!["sandbox.unexpected_termination"]
            );
            assert!(!self.backend.active_vms.read().await.contains_key(&self.id));
            assert!(!self.dir.exists());
            assert!(
                self.pidfd_closed(),
                "the supervisor's walk-back closes the pidfd"
            );
        }
    }

    struct BackendRig {
        backend: Arc<FirecrackerBackend>,
        tmp: tempfile::TempDir,
        pass: CapabilityCheckPass,
        user: UserId,
        session: SessionId,
    }

    async fn backend_rig() -> BackendRig {
        backend_rig_with(false, None, |audit| audit).await
    }

    /// `egress`: wire a real [`EgressProxy`] over the rig's own engine,
    /// audit log, attribution map and store, so a test can register a policy
    /// and read whether teardown released it. `vmm`: the VMM binary in place
    /// of the `sleep` stub (with kernel and rootdisk files for it to be
    /// configured with). `wrap_audit`: the backend's audit log, built over
    /// the rig's real one.
    async fn backend_rig_with(
        egress: bool,
        vmm: Option<PathBuf>,
        wrap_audit: impl FnOnce(Arc<dyn AuditLog>) -> Arc<dyn AuditLog>,
    ) -> BackendRig {
        use proxenos_audit::SqliteAuditLog;
        use proxenos_capabilities::{
            CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
            CheckContext,
        };
        use proxenos_credentials::{Broker, BrokerImpl, backend::MemoryBackend};
        use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
        use proxenos_store::Store;

        let tmp = tempfile::TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let pool = store.pool().clone();
        let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
        let identity: Arc<dyn IdentityStore> =
            Arc::new(SqliteIdentityStore::new(pool.clone(), audit.clone()));
        let user = identity
            .get_or_create_local_user(OsUserInfo {
                uid_or_sid: "1000".into(),
                username: "fc-destroy-test".into(),
                display_name: "U".into(),
            })
            .await
            .unwrap();
        let session = identity
            .open_session(
                &user,
                ClientInfo {
                    name: "fc-destroy-test".into(),
                    version: "0".into(),
                    host: "h".into(),
                },
            )
            .await
            .unwrap();
        let capabilities: Arc<dyn CapabilityEngine> =
            Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
        let broker: Arc<dyn Broker> = Arc::new(BrokerImpl::new(
            pool.clone(),
            Box::new(MemoryBackend::new()),
            capabilities.clone(),
            audit.clone(),
        ));
        let grant = CapabilityGrant::sandbox_lifecycle_all();
        let cap = capabilities
            .issue(
                grant.clone(),
                CapabilityBinding::Session(session.id),
                user.id,
                session.id,
                None,
                "test.sandbox_lifecycle".into(),
            )
            .await
            .unwrap();
        let pass = capabilities
            .check(
                cap.id,
                &grant,
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session.id),
                    calling_sandbox: None,
                    operation_summary: "test.destroy".into(),
                },
            )
            .await
            .unwrap();

        let (binary, guest_kernel, guest_rootdisk) = match vmm {
            Some(vmm) => {
                let kernel = tmp.path().join("vmlinux");
                let rootdisk = tmp.path().join("rootdisk.ext4");
                std::fs::write(&kernel, b"fake").unwrap();
                std::fs::write(&rootdisk, b"fake").unwrap();
                (vmm, kernel, rootdisk)
            }
            None => {
                let binary = tmp.path().join("vmm-stub");
                std::fs::write(&binary, "#!/bin/sh\nexec sleep 30\n").unwrap();
                std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
                (binary, PathBuf::from("unused"), PathBuf::from("unused"))
            }
        };
        let store = Arc::new(SandboxStore::new(pool));
        let attribution = Arc::new(Attribution::new());
        let egress = egress.then(|| {
            Arc::new(EgressProxy::new(
                capabilities.clone(),
                audit.clone(),
                store.clone(),
            ))
        });
        let backend = Arc::new(FirecrackerBackend::new(FirecrackerBackendDeps {
            state_dir: tmp.path().to_path_buf(),
            store,
            audit: wrap_audit(audit),
            attribution,
            broker,
            firecracker_binary: binary,
            guest_kernel,
            guest_rootdisk,
            egress,
            inference: None,
            agent: None,
            operator_known_hosts: Vec::new(),
            seat_pins: None,
        }));
        BackendRig {
            backend,
            tmp,
            pass,
            user: user.id,
            session: session.id,
        }
    }

    /// A real child (its own group leader, like the VMM) and real exit
    /// supervisor, with persisted lifecycle rows and the child's pidfd.
    async fn destroy_fixture() -> DestroyFixture {
        destroy_fixture_with(false).await
    }

    /// `egress`: the rig's backend and the supervisor share a real
    /// [`EgressProxy`] (see [`backend_rig_with`]).
    async fn destroy_fixture_with(egress: bool) -> DestroyFixture {
        destroy_fixture_in(egress, None, Duration::from_secs(60), None).await
    }

    /// `vmm_cgroup`: the cgroup that the supervisor reads when the child ends.
    /// `wall_time`: when the supervisor stops the child. `killed`: the process
    /// group that this stop hits in place of the child's, so that the child
    /// lives on after it.
    async fn destroy_fixture_in(
        egress: bool,
        vmm_cgroup: Option<super::super::fc_cgroup::VmmCgroup>,
        wall_time: Duration,
        killed: Option<i32>,
    ) -> DestroyFixture {
        let BackendRig {
            backend,
            tmp,
            pass,
            user,
            session,
        } = backend_rig_with(egress, None, |audit| audit).await;
        let mut command = tokio::process::Command::new("sleep");
        command.arg("30").kill_on_drop(true).process_group(0);
        let child = command.spawn().unwrap();
        let pid = child.id().unwrap() as i32;
        let handle = FcHandle {
            pid,
            starttime: read_proc_starttime(pid).unwrap(),
        };
        let pidfd = Arc::new(
            rustix::process::pidfd_open(
                rustix::process::Pid::from_raw(pid).unwrap(),
                rustix::process::PidfdFlags::NONBLOCK,
            )
            .unwrap(),
        );
        let weak_pidfd = Arc::downgrade(&pidfd);
        let sandbox_id = SandboxId(Uuid::new_v4());
        insert_active_row(&backend, sandbox_id, handle, user, session, &pass).await;

        let dir = tmp.path().join("vm");
        std::fs::create_dir(&dir).unwrap();
        let gate = Arc::new(ExitGate::default());
        let supervisor = super::super::fc_supervisor_task::spawn_with(
            super::super::fc_supervisor_task::Context {
                sandbox_id,
                child,
                pgid: killed.unwrap_or(pid),
                wall_time,
                gate: gate.clone(),
                store: backend.store.clone(),
                audit: backend.audit.clone(),
                attribution: backend.attribution.clone(),
                actor_user: user,
                cid: 42,
                live_control_channels: backend.control.live_control_channels.clone(),
                pending_nonces: backend.control.pending_nonces.clone(),
                pending_credentials: backend.control.pending_credentials.clone(),
                pending_client_files: backend.control.pending_client_files.clone(),
                pending_notices: backend.control.pending_notices.clone(),
                pending_egress_notices: backend.control.pending_egress_notices.clone(),
                egress: backend.egress.clone(),
                active_vms: backend.active_vms.clone(),
                sandbox_dir: dir.clone(),
                vmm_cgroup,
                harness_image_flush_ids: None,
            },
            crate::test_support::row_retry,
            removal_in_its_folder,
        );
        let mut accept = super::super::AcceptTasks::new();
        accept.spawn(std::future::pending());
        backend.active_vms.write().await.insert(
            sandbox_id,
            ActiveVm {
                pid,
                pidfd,
                cid: 42,
                gate: gate.clone(),
                supervisor,
                accept,
                _p9_fd_reservation: None,
                sandbox_dir: dir.clone(),
                harness_image: false,
            },
        );
        DestroyFixture {
            backend,
            _tmp: tmp,
            pass: Some(pass),
            user,
            session,
            id: sandbox_id,
            pid,
            gate,
            dir,
            pidfd: weak_pidfd,
        }
    }

    /// Stands in for the removal of a VMM's cgroup, which asks the user's
    /// systemd: waits while the folder of the count holds a file `hold`, then
    /// adds a line to `removed` there. When a test ends early, its folder goes,
    /// and `hold` with it, so nothing waits on.
    fn removal_in_its_folder(cgroup: super::super::fc_cgroup::VmmCgroup) {
        use std::io::Write as _;
        let folder = cgroup.evidence_path;
        while folder.join("hold").exists() {
            std::thread::sleep(Duration::from_millis(10));
        }
        let removed = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(folder.join("removed"));
        if let Ok(mut removed) = removed {
            let _ = writeln!(removed, "removed");
        }
    }

    /// Wait until [`removal_in_its_folder`] has run, and say how often it has.
    async fn removals_in(folder: &Path) -> usize {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match std::fs::read_to_string(folder.join("removed")) {
                    Ok(text) if text.ends_with('\n') => break text.lines().count(),
                    _ => tokio::time::sleep(Duration::from_millis(10)).await,
                }
            }
        })
        .await
        .expect("the supervisor removes the cgroup")
    }

    /// A removal of the VMM's cgroup that hangs, as with a systemd that does not
    /// answer, holds up nothing of the close: the policy goes, and with it the
    /// sandbox's connections, and so do the entry and the row. The removal still
    /// runs, once.
    ///
    /// Discrimination: with the removal before the close, the supervisor's
    /// terminal event does not come while the removal hangs, and the wait for
    /// it runs out.
    #[tokio::test]
    async fn a_cgroup_removal_that_hangs_does_not_hold_up_the_close() {
        let slice = tempfile::TempDir::new().unwrap();
        std::fs::write(slice.path().join("memory.events"), "oom_kill 0\n").unwrap();
        std::fs::write(slice.path().join("hold"), "").unwrap();
        let cgroup = super::super::fc_cgroup::tests::placed_at(slice.path().to_path_buf());
        let fixture = destroy_fixture_in(true, Some(cgroup), Duration::from_secs(60), None).await;
        fixture.wire().await;

        fixture.sigkill_and_await_the_supervisor().await;
        assert_eq!(fixture.wired().await, (false, false), "both released");
        assert!(fixture.backend.active_vms.read().await.is_empty());
        assert!(fixture.reason().await.is_some(), "the row is closed");

        std::fs::remove_file(slice.path().join("hold")).unwrap();
        assert_eq!(removals_in(slice.path()).await, 1);
    }

    /// The supervisor removes the VMM's cgroup also when a destroy has closed
    /// the sandbox: nobody else does.
    ///
    /// Discrimination: with the removal at the end of the supervisor's own
    /// close, a destroyed VM's cgroup stays.
    #[tokio::test]
    async fn a_destroyed_vms_cgroup_is_removed_by_the_supervisor() {
        let slice = tempfile::TempDir::new().unwrap();
        std::fs::write(slice.path().join("memory.events"), "oom_kill 0\n").unwrap();
        let cgroup = super::super::fc_cgroup::tests::placed_at(slice.path().to_path_buf());
        let mut fixture =
            destroy_fixture_in(false, Some(cgroup), Duration::from_secs(60), None).await;
        let pass = fixture.pass.take().unwrap();
        fixture
            .backend
            .destroy(pass, fixture.id, "test".into())
            .await
            .unwrap();
        assert!(fixture.gate.destroy_owns_cleanup.load(Ordering::Acquire));
        assert_eq!(removals_in(slice.path()).await, 1);
    }

    /// The supervisor reads the count of out-of-memory kills before it waits for
    /// the exit gate, which a destroy can hold for as long as its own work
    /// takes. The count is a pipe here: writing to it returns only once the
    /// supervisor has opened it, so the test sees the read while it holds the
    /// gate, with no guess at the time.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_oom_count_is_read_before_the_exit_gate() {
        let slice = tempfile::TempDir::new().unwrap();
        let events = slice.path().join("memory.events");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &events,
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
            0,
        )
        .unwrap();
        let cgroup = super::super::fc_cgroup::tests::placed_at(slice.path().to_path_buf());
        let fixture = destroy_fixture_in(false, Some(cgroup), Duration::from_secs(60), None).await;

        let held = fixture.gate.cleanup_in_progress.lock().await;
        // A thread of its own: a write that nobody reads must not hold up the
        // end of the test.
        let (written, read) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || written.send(std::fs::write(events, "oom_kill 1\n")));
        rustix::process::kill_process(
            rustix::process::Pid::from_raw(fixture.pid).unwrap(),
            rustix::process::Signal::KILL,
        )
        .unwrap();
        let read = tokio::time::timeout(Duration::from_secs(5), read).await;
        drop(held);

        read.expect("the count is read while a destroy holds the gate")
            .unwrap()
            .unwrap();
        tokio::time::timeout(Duration::from_secs(30), async {
            while fixture.terminal_events().await.is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the supervisor records the exit once the gate is free");
        assert_eq!(
            fixture.reason().await,
            Some(TerminationReason::MemoryLimitExceeded)
        );
    }

    async fn insert_active_row(
        backend: &FirecrackerBackend,
        sandbox_id: SandboxId,
        handle: FcHandle,
        user: UserId,
        session: SessionId,
        pass: &CapabilityCheckPass,
    ) {
        use crate::spec::ResourceLimits;

        backend
            .store
            .insert_sandbox(&SandboxRecord {
                sandbox: Sandbox {
                    recipe_content_hash: String::new(),
                    id: sandbox_id,
                    kind: SandboxKind::NativeLinuxVm,
                    name: "teardown-test".into(),
                    owner_user: user,
                    owning_task: None,
                    created_by_session: session,
                    authorizing_capability: pass.capability_id(),
                    created_at: OffsetDateTime::now_utc(),
                    terminated_at: None,
                    termination_reason: None,
                    limits: ResourceLimits {
                        memory_bytes: 64 * 1024 * 1024,
                        cpu_millicores: 500,
                        pids_max: Some(64),
                        wall_time: std::time::Duration::from_secs(60),
                        wasm_fuel: None,
                        wasm_epoch_deadline_ms: None,
                    },
                },
                spec_payload: vec![],
                limits_payload: vec![],
                wasm_module_id: None,
                backend_handle: Some(handle.format()),
                effective_cpu_millicores: 500,
                label: "teardown".into(),
                network_policy_capability_id: None,
                network_policy_blob: None,
            })
            .await
            .unwrap();
    }

    async fn check_placement_failure(partial: bool) {
        use super::super::fc_cgroup::{self, PlacementError};
        use super::super::systemd_scope::{Bus, StartError};
        use crate::spec::{ResourceLimits, WasiFeatures};
        use prost::Message;

        if partial && fc_cgroup::tests::rootless_gate_skips() {
            return;
        }
        let BackendRig {
            backend,
            tmp: _tmp,
            pass,
            user,
            session,
        } = backend_rig().await;
        let spec = SandboxSpec {
            kind_requested: SandboxKindRequest::NativeVm,
            limits: ResourceLimits {
                memory_bytes: 64 * 1024 * 1024,
                cpu_millicores: 500,
                pids_max: Some(64),
                wall_time: Duration::from_secs(60),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mounts: vec![],
            env: vec![],
            networking: NetworkingMode::None,
            wasm_module: None,
            wasi_features: WasiFeatures {
                preopened_dirs: vec![],
                env_vars: vec![],
                allow_wasi_threads: false,
                allow_network: false,
                daemon_host_functions: false,
            },
            label: "placement-test".into(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
            name_hint: "placement-test".into(),
        };
        let observed = Arc::new(std::sync::Mutex::new(None));
        let capture = observed.clone();
        let cid = backend.next_cid.load(Ordering::Relaxed);
        let result = backend
            .create_with_placement(
                pass,
                spec,
                user,
                None,
                session,
                crate::EgressCapabilities::default(),
                move |id, pid, memory| {
                    *capture.lock().unwrap() = Some((id, pid, None));
                    if !partial {
                        return Err(PlacementError::Unavailable(
                            "injected before placement".into(),
                        ));
                    }
                    fc_cgroup::place_vmm_with(id, pid, memory, Bus::open, |bus, scope| {
                        // The error AND the side effect coexist: this is a real
                        // StartTransientUnit, not a refusal before touching systemd.
                        bus.start_scope(scope)?;
                        let deadline = std::time::Instant::now() + Duration::from_secs(5);
                        let path = loop {
                            let path = super::super::cgroup_fs_path_for_pid(pid).unwrap();
                            if path.ends_with(&scope.unit) {
                                break path;
                            }
                            assert!(std::time::Instant::now() < deadline, "never moved");
                            std::thread::sleep(Duration::from_millis(20));
                        };
                        assert_eq!(
                            path.parent().unwrap().file_name().unwrap(),
                            fc_cgroup::slice_unit_name(id).as_str()
                        );
                        assert!(path.join("cgroup.procs").exists());
                        *capture.lock().unwrap() = Some((id, pid, Some(path)));
                        Err(StartError::Asked(
                            "injected after transient unit created".into(),
                        ))
                    })
                },
                CONFIGURE_DEADLINE,
            )
            .await;
        let (id, pid, path) = observed.lock().unwrap().clone().unwrap();
        assert!(
            !std::path::Path::new(&format!("/proc/{pid}")).exists(),
            "VMM must be reaped"
        );
        assert!(backend.store.get_sandbox(id).await.unwrap().is_none());
        assert!(backend.active_vms.read().await.is_empty());
        assert!(!backend.sandbox_dir(id).exists());
        assert!(backend.attribution.lookup_vsock(cid).await.is_none());
        assert!(backend.control.pending_nonces.read().await.is_empty());
        assert!(backend.control.pending_credentials.read().await.is_empty());
        assert!(backend.control.pending_client_files.read().await.is_empty());
        if partial {
            let scope = path.expect("injection must have created the real scope");
            let slice = scope.parent().unwrap();
            let stopped = tokio::time::timeout(Duration::from_secs(5), async {
                while slice.exists() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .is_ok();
            // Clean up even when a hand-spliced missing removal fails below.
            if !stopped {
                fc_cgroup::remove_units_best_effort(id);
            }
            assert!(stopped, "partial placement must remove its scope and slice");
            assert!(
                matches!(result, Err(SandboxError::Backend(ref e))
                if e.contains("cgroup placement failed: injected after transient unit created")),
                "partial placement must fail before configuring the VMM: {result:?}"
            );
        } else {
            // The stub has no API socket: reaching this failure proves that a
            // pre-placement error still proceeds to configure the spawned VMM.
            assert!(
                matches!(result, Err(SandboxError::Backend(ref e))
                if e.starts_with("firecracker configure:")),
                "{result:?}"
            );
        }
        let events = backend
            .audit
            .query(proxenos_audit::AuditQuery {
                since_sequence: None,
                event_kind: Some("sandbox.create_failed".into()),
                actor_user: None,
                actor_session: None,
                actor_task: None,
                actor_sandbox: None,
                limit: Some(100),
            })
            .await
            .unwrap();
        assert_eq!(events.len(), 1);
        let payload = SandboxCreateFailedPayload::decode(events[0].payload.as_slice()).unwrap();
        assert_eq!(payload.reason, if partial { "fc_spawn" } else { "fc_api" });
    }

    /// A systemd that does not answer ends the stops of the slices, and nothing
    /// else: every surviving VMM is killed, its folder goes, and its row and the
    /// audit log say that it is orphaned. The stops begin only after the kills.
    #[tokio::test]
    async fn reconcile_ends_every_surviving_vm_whatever_systemd_answers() {
        use super::super::fc_cgroup::tests::Answer;
        use super::super::fc_cgroup::{slice_unit_name, stop_left_slices_with};
        use std::os::unix::process::ExitStatusExt;

        // Folders that were still there when the stops began, over all answers.
        let too_early = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        // What the bus answers (None: it does not), and the slices asked for.
        for (answer, asked) in [
            (Some(Answer::Stops), 3),
            (Some(Answer::Silent), 1),
            (None, 0),
        ] {
            let BackendRig {
                backend,
                tmp,
                pass,
                user,
                session,
            } = backend_rig().await;
            let slices = tmp.path().join("slices");
            let mut vms = Vec::new();
            for _ in 0..3 {
                let mut command = tokio::process::Command::new("sleep");
                command.arg("30").kill_on_drop(true).process_group(0);
                let child = command.spawn().unwrap();
                let pid = child.id().unwrap() as i32;
                let handle = FcHandle {
                    pid,
                    starttime: read_proc_starttime(pid).unwrap(),
                };
                let id = SandboxId(Uuid::new_v4());
                insert_active_row(&backend, id, handle, user, session, &pass).await;
                std::fs::create_dir_all(backend.sandbox_dir(id)).unwrap();
                std::fs::create_dir_all(slices.join(slice_unit_name(id))).unwrap();
                vms.push((id, child));
            }

            let stops = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let counted = stops.clone();
            let folders: Vec<_> = vms.iter().map(|(id, _)| backend.sandbox_dir(*id)).collect();
            let still_there = too_early.clone();
            let report = backend
                .reconcile_with(move |surviving| {
                    let there = folders.iter().filter(|folder| folder.exists()).count();
                    still_there.fetch_add(there, Ordering::SeqCst);
                    stop_left_slices_with(
                        &surviving,
                        &slices,
                        || {
                            let answer = answer.ok_or("a silent bus")?;
                            Ok(move |_: &str| {
                                counted.fetch_add(1, Ordering::SeqCst);
                                answer.result()
                            })
                        },
                        tempfile::tempfile,
                    )
                })
                .await
                .unwrap();

            assert_eq!(stops.load(Ordering::SeqCst), asked, "{answer:?}");
            assert_eq!((report.probed, report.orphaned_terminated), (3, 3));
            let audited = backend
                .audit
                .query(proxenos_audit::AuditQuery {
                    since_sequence: None,
                    limit: None,
                    event_kind: Some("sandbox.orphan_reconciled".into()),
                    actor_user: None,
                    actor_session: None,
                    actor_task: None,
                    actor_sandbox: None,
                })
                .await
                .unwrap();
            assert_eq!(audited.len(), 3, "{answer:?}");
            for (id, mut child) in vms {
                let status = tokio::time::timeout(Duration::from_secs(5), child.wait())
                    .await
                    .unwrap_or_else(|_| panic!("{answer:?}: a surviving VMM was not killed"))
                    .unwrap();
                assert_eq!(status.signal(), Some(9), "{answer:?}");
                assert!(!backend.sandbox_dir(id).exists(), "{answer:?}");
                let row = backend.store.get_sandbox(id).await.unwrap().unwrap();
                assert_eq!(
                    row.sandbox.termination_reason,
                    Some(TerminationReason::Orphaned),
                    "{answer:?}"
                );
            }
        }
        assert_eq!(
            too_early.load(Ordering::SeqCst),
            0,
            "the stops began before every VM was ended"
        );
    }

    /// A micro-VM request with `mounts` and nothing else.
    fn vm_spec(mounts: Vec<Mount>) -> SandboxSpec {
        use crate::spec::{ResourceLimits, WasiFeatures};
        SandboxSpec {
            kind_requested: SandboxKindRequest::NativeVm,
            limits: ResourceLimits {
                memory_bytes: 64 * 1024 * 1024,
                cpu_millicores: 500,
                pids_max: Some(64),
                wall_time: Duration::from_secs(60),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mounts,
            env: vec![],
            networking: NetworkingMode::None,
            wasm_module: None,
            wasi_features: WasiFeatures {
                preopened_dirs: vec![],
                env_vars: vec![],
                allow_wasi_threads: false,
                allow_network: false,
                daemon_host_functions: false,
            },
            label: "create-test".into(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
            name_hint: "create-test".into(),
        }
    }

    /// A process that stands in for a VMM: the leader of its own group, or not.
    fn stand_in_vmm(leads_its_group: bool) -> (tokio::process::Child, FcHandle) {
        let mut command = tokio::process::Command::new("sleep");
        command.arg("60").kill_on_drop(true);
        if leads_its_group {
            command.process_group(0);
        }
        let child = command.spawn().unwrap();
        let pid = child.id().unwrap() as i32;
        let starttime = read_proc_starttime(pid).unwrap();
        (child, FcHandle { pid, starttime })
    }

    /// While its VMM is configured, a create has no row; the record in its
    /// folder names the VMM (owed/release-readiness/t11/17), for proxd's account
    /// only. A rollback that saw the VMM end takes the folder with it.
    #[tokio::test]
    async fn a_create_without_a_row_yet_has_a_record_of_its_vmm() {
        use super::super::fc_cgroup::PlacementError;

        let BackendRig {
            backend,
            tmp,
            pass,
            user,
            session,
        } = backend_rig().await;
        let seen = Arc::new(std::sync::Mutex::new(None));
        let capture = seen.clone();
        let state_dir = tmp.path().to_path_buf();
        backend
            .create_with_placement(
                pass,
                vm_spec(vec![]),
                user,
                None,
                session,
                crate::EgressCapabilities::default(),
                move |id, pid, _| {
                    let dir = host_posture::micro_vm_socket_dir(&state_dir, &id.to_string());
                    let handle = FcHandle {
                        pid,
                        starttime: read_proc_starttime(pid).unwrap(),
                    };
                    let mode = std::fs::metadata(dir.join(VMM_RECORD))
                        .map(|meta| meta.permissions().mode() & 0o777);
                    *capture.lock().unwrap() =
                        Some((id, handle, read_vmm_record(&dir).ok(), mode.ok()));
                    Err(PlacementError::Unavailable(
                        "not placed in this test".into(),
                    ))
                },
                Duration::from_millis(100),
            )
            .await
            .expect_err("the stub has no API");
        let (id, handle, recorded, mode) = seen.lock().unwrap().take().unwrap();
        assert_eq!(
            recorded.map(|found| found.format()),
            Some(handle.format()),
            "the record names the VMM"
        );
        assert_eq!(mode, Some(0o600));
        assert!(
            !backend.sandbox_dir(id).exists(),
            "the rollback saw the end"
        );
    }

    /// A rollback that does not see the VMM end keeps the folder with the record,
    /// the only trace of that VMM. The first kill goes to no group at all, which
    /// leaves the process as alive as one that cannot be killed.
    #[tokio::test]
    async fn a_rollback_that_does_not_see_the_vmm_end_keeps_its_record() {
        let rig = backend_rig().await;
        let id = SandboxId(Uuid::new_v4());
        let dir = rig.backend.sandbox_dir(id);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut child, handle) = stand_in_vmm(true);
        write_vmm_record(&dir, handle).unwrap();

        rig.backend
            .roll_back_create(3, id, Some((0, &mut child)))
            .await;
        assert!(handle.still_runs().unwrap(), "premise: it was not killed");
        assert_eq!(read_vmm_record(&dir).unwrap().format(), handle.format());

        rig.backend
            .roll_back_create(3, id, Some((handle.pid, &mut child)))
            .await;
        assert!(!handle.still_runs().unwrap());
        assert!(!dir.exists(), "its end was seen, so the folder goes");
    }

    /// The startup pass finds a VMM that no row names by the record in its
    /// folder, under the same identity check as a row's: it ends that VMM and
    /// removes the folder. It never signals another process, and it leaves alone
    /// what it cannot read.
    #[tokio::test]
    async fn reconcile_ends_a_vmm_that_only_its_record_names() {
        #[derive(Debug, Clone, Copy, PartialEq)]
        enum Record {
            Names,
            OtherStart,
            Missing,
            Linked,
            TooLong,
        }
        // What the folder holds, whether the process is ended, whether the
        // folder goes.
        for (record, ends, goes) in [
            (Record::Names, true, true),
            (Record::OtherStart, false, true),
            (Record::Missing, false, false),
            (Record::Linked, false, false),
            (Record::TooLong, false, false),
        ] {
            let rig = backend_rig().await;
            let id = SandboxId(Uuid::new_v4());
            let dir = rig.backend.sandbox_dir(id);
            std::fs::create_dir_all(&dir).unwrap();
            let (_child, handle) = stand_in_vmm(true);
            let FcHandle { pid, starttime } = handle;
            match record {
                Record::Names => write_vmm_record(&dir, handle).unwrap(),
                Record::OtherStart => {
                    let starttime = starttime + 1;
                    write_vmm_record(&dir, FcHandle { pid, starttime }).unwrap();
                }
                Record::Missing => {}
                Record::Linked => {
                    let target = rig.tmp.path().join("elsewhere");
                    std::fs::write(&target, handle.format()).unwrap();
                    std::os::unix::fs::symlink(&target, dir.join(VMM_RECORD)).unwrap();
                }
                // Still a handle that parses, and one that names the process.
                Record::TooLong => {
                    let text = format!("fc_{pid}_{starttime:0>64}");
                    assert_eq!(FcHandle::parse(&text).unwrap().format(), handle.format());
                    std::fs::write(dir.join(VMM_RECORD), text).unwrap();
                }
            }
            let stops = Arc::new(std::sync::Mutex::new(Vec::new()));
            let asked = stops.clone();
            let report = rig
                .backend
                .reconcile_with(move |ids| {
                    *asked.lock().unwrap() = ids;
                    0
                })
                .await
                .unwrap();
            assert_eq!(report.probed, 0, "{record:?}: the report counts rows");
            assert_eq!(!handle.still_runs().unwrap(), ends, "{record:?}");
            assert_eq!(!dir.exists(), goes, "{record:?}");
            let want = if ends { vec![id] } else { vec![] };
            assert_eq!(*stops.lock().unwrap(), want, "{record:?}: its slice");
        }
    }

    /// A VMM that the startup pass does not see end keeps its folder, also when
    /// a row named it: the row is closed, so the next start has only the record
    /// to find it by, and does. The pass writes that record if the proxd that
    /// started the VMM was from before these records, also when the folder itself
    /// is gone. The process here leads no group, so the kill of its group misses
    /// it the first time.
    #[tokio::test]
    async fn a_vmm_that_outlives_the_startup_pass_is_found_by_the_next() {
        for (folder, recorded_at_create) in [(true, true), (true, false), (false, false)] {
            let BackendRig {
                backend,
                tmp: _tmp,
                pass,
                user,
                session,
            } = backend_rig().await;
            let id = SandboxId(Uuid::new_v4());
            let dir = backend.sandbox_dir(id);
            if folder {
                std::fs::create_dir_all(&dir).unwrap();
            }
            let (mut child, handle) = stand_in_vmm(false);
            if recorded_at_create {
                write_vmm_record(&dir, handle).unwrap();
            }
            insert_active_row(&backend, id, handle, user, session, &pass).await;

            let report = backend.reconcile_with(|_| 0).await.unwrap();
            assert_eq!((report.probed, report.orphaned_terminated), (1, 1));
            assert!(handle.still_runs().unwrap(), "premise: the kill missed it");
            assert_eq!(
                read_vmm_record(&dir).ok().map(|found| found.format()),
                Some(handle.format()),
                "folder: {folder}, recorded at create: {recorded_at_create}"
            );

            child.kill().await.unwrap();
            let report = backend.reconcile_with(|_| 0).await.unwrap();
            assert_eq!(report.probed, 0, "its row is closed");
            assert!(!dir.exists(), "the next start finds it by its record");
        }
    }

    /// A VMM that takes a request and never answers fails the create at the
    /// deadline (owed/release-readiness/t11/17), and the rollback leaves nothing:
    /// the process is gone, the harness image can be locked again, there is no
    /// row, no entry and no folder, and one `sandbox.create_failed`, which names
    /// who asked (owed/release-readiness/t11/18). The test itself listens on the
    /// API socket: a connect and a write succeed there, and no answer ever comes.
    #[tokio::test]
    async fn a_vmm_that_never_answers_fails_the_create_at_the_deadline() {
        use super::super::fc_cgroup::PlacementError;
        use prost::Message;

        let BackendRig {
            backend,
            tmp,
            pass,
            user,
            session,
        } = backend_rig().await;
        let image = tmp.path().join("harness_image");
        let spec = vm_spec(vec![Mount::HarnessImage {
            image: image.clone(),
            guest: "/harness".into(),
        }]);
        let task = TaskId(Uuid::new_v4());
        let seen = Arc::new(std::sync::Mutex::new(None));
        let capture = seen.clone();
        let state_dir = tmp.path().to_path_buf();
        let locked_image = image.clone();
        let create = backend.create_with_placement(
            pass,
            spec,
            user,
            Some(task),
            session,
            crate::EgressCapabilities::default(),
            move |id, pid, _| {
                let dir = host_posture::micro_vm_socket_dir(&state_dir, &id.to_string());
                let silent = std::os::unix::net::UnixListener::bind(dir.join("api.sock")).unwrap();
                assert!(
                    super::super::harness_image::open_and_lock(&locked_image).is_err(),
                    "premise: the VMM holds the image's lock"
                );
                *capture.lock().unwrap() = Some((id, pid, silent));
                Err(PlacementError::Unavailable(
                    "not placed in this test".into(),
                ))
            },
            Duration::from_millis(300),
        );
        let result = tokio::time::timeout(Duration::from_secs(15), create)
            .await
            .expect("the create ends at its deadline");
        assert!(
            matches!(result, Err(SandboxError::Backend(ref e))
                if e.starts_with("firecracker configure: the VMM did not answer within")),
            "{result:?}"
        );
        let (id, pid, _silent) = seen.lock().unwrap().take().unwrap();
        assert!(
            !std::path::Path::new(&format!("/proc/{pid}")).exists(),
            "the VMM is killed and reaped"
        );
        super::super::harness_image::open_and_lock(&image).expect("the image's lock is free");
        assert!(backend.store.get_sandbox(id).await.unwrap().is_none());
        assert!(backend.active_vms.read().await.is_empty());
        assert!(!backend.sandbox_dir(id).exists());
        let failed = backend
            .audit
            .query(proxenos_audit::AuditQuery {
                event_kind: Some("sandbox.create_failed".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(failed.len(), 1);
        let payload = SandboxCreateFailedPayload::decode(failed[0].payload.as_slice()).unwrap();
        assert_eq!(payload.reason, "fc_api");
        assert_eq!(
            (
                failed[0].actor_user,
                failed[0].actor_session,
                failed[0].actor_task
            ),
            (Some(user), Some(session), Some(task)),
            "the entry names who asked"
        );
    }

    #[tokio::test]
    async fn placement_error_after_add_task_rolls_back_the_created_unit() {
        check_placement_failure(true).await;
    }

    #[tokio::test]
    async fn placement_unavailable_still_reaches_vm_configuration() {
        check_placement_failure(false).await;
    }

    /// A signal the kernel refuses, with the process alive at the bound: the
    /// unconfirmed path. A pipe's read end stands in for the pidfd:
    /// `pidfd_send_signal` refuses it with `EBADF`, and with its write end
    /// held it never turns readable, so destroy waits out the bound.
    #[tokio::test]
    async fn a_refused_signal_does_not_label_a_later_exit_as_destroyed() {
        let mut fixture = destroy_fixture().await;
        let (read_end, _write_end) = rustix::pipe::pipe().unwrap();
        fixture.replace_pidfd(read_end).await;
        let result = fixture
            .backend
            .destroy(fixture.pass.take().unwrap(), fixture.id, "test".into())
            .await;
        assert!(
            matches!(result, Err(SandboxError::Backend(ref e)) if e.contains("SIGKILL failed")),
            "{result:?}"
        );
        fixture.assert_active().await;
        assert!(
            !fixture.pidfd_closed(),
            "an unconfirmed destroy keeps the descriptor for its retry"
        );
        fixture.finish_with_external_sigkill().await;
    }

    #[tokio::test]
    async fn a_delivered_signal_sets_the_hint_and_records_one_destroy() {
        let mut fixture = destroy_fixture().await;
        let pass = fixture.pass.take().unwrap();
        let record = DestroyRecord::new(&pass, "test".into());
        fixture
            .backend
            .destroy(pass, fixture.id, "test".into())
            .await
            .unwrap();
        assert!(fixture.gate.destroy_signalled.load(Ordering::Acquire));
        assert_eq!(
            fixture.gate.destroy_record(),
            Some(&record),
            "the delivered signal leaves its destroy's record for a late exit"
        );
        assert!(fixture.gate.destroy_owns_cleanup.load(Ordering::Acquire));
        assert_eq!(
            fixture.reason().await,
            Some(TerminationReason::Killed { signal: 9 })
        );
        assert_eq!(fixture.terminal_events().await, vec!["sandbox.destroyed"]);
        assert!(
            !fixture
                .backend
                .active_vms
                .read()
                .await
                .contains_key(&fixture.id)
        );
        assert!(
            fixture.pidfd_closed(),
            "a confirmed destroy closes the pidfd"
        );
    }

    /// A process of its own group, killed when dropped, and its pidfd.
    fn decoy() -> (tokio::process::Child, i32, OwnedFd) {
        let mut command = tokio::process::Command::new("sleep");
        let child = command
            .arg("30")
            .kill_on_drop(true)
            .process_group(0)
            .spawn()
            .unwrap();
        let pid = child.id().unwrap() as i32;
        (child, pid, pidfd_of(pid))
    }

    fn pidfd_of(pid: i32) -> OwnedFd {
        rustix::process::pidfd_open(
            rustix::process::Pid::from_raw(pid).unwrap(),
            rustix::process::PidfdFlags::NONBLOCK,
        )
        .unwrap()
    }

    /// future/0088: a destroy whose signal was delivered, and which did not see
    /// the VMM end, is an error that keeps the row, the entry, the egress policy
    /// and the control channel. Its retry sees the end, closes the row, and is
    /// audited with its own record, not the first one's. The first signal goes
    /// to a decoy, so the VMM stand-in outlives it.
    ///
    /// Discrimination: with "not seen" taken as an end, the first destroy
    /// returns `Ok`.
    #[tokio::test]
    async fn an_unconfirmed_destroy_keeps_the_sandbox_and_its_retry_closes_it() {
        let mut fixture = destroy_fixture_with(true).await;
        fixture.wire().await;
        let first = fixture.pass.take().unwrap();
        let capability = first.capability_id();
        let (_decoy, _, decoy_pidfd) = decoy();
        fixture.replace_pidfd(decoy_pidfd).await;
        let result = fixture
            .backend
            .destroy_observing(first, fixture.id, "first".into(), |_| {
                std::future::ready(Ok(false))
            })
            .await;
        assert!(
            matches!(&result, Err(SandboxError::Backend(e)) if e.contains("SIGKILL issued")),
            "{result:?}"
        );
        assert_eq!(fixture.reason().await, None, "row ACTIVE");
        assert!(fixture.terminal_events().await.is_empty());
        assert!(fixture.gate.destroy_signalled.load(Ordering::Acquire));
        assert!(!fixture.gate.destroy_owns_cleanup.load(Ordering::Acquire));
        assert!(
            fixture
                .backend
                .active_vms
                .read()
                .await
                .contains_key(&fixture.id)
        );
        assert!(fixture.dir.exists());
        assert_eq!(fixture.wired().await, (true, true), "nothing released");

        fixture.replace_pidfd(pidfd_of(fixture.pid)).await;
        let retry = fixture.retry_pass(capability).await;
        let record = DestroyRecord::new(&retry, "retry".into());
        fixture
            .backend
            .destroy(retry, fixture.id, "retry".into())
            .await
            .expect("the retry sees the VMM end");
        assert_eq!(
            fixture.reason().await,
            Some(TerminationReason::Killed { signal: 9 })
        );
        assert_eq!(fixture.wired().await, (false, false), "both released");
        assert_eq!(fixture.terminal_events().await, vec!["sandbox.destroyed"]);
        assert_eq!(
            super::super::destroyed_records(&fixture.backend.audit).await,
            vec![record]
        );
    }

    /// The end of the VMM is what closes a row, not the answer to the signal: a
    /// refused signal (the pipe of
    /// `a_refused_signal_does_not_label_a_later_exit_as_destroyed`) with the end
    /// seen is a confirmed destroy.
    #[tokio::test]
    async fn a_refused_signal_with_the_end_seen_closes_the_row() {
        let mut fixture = destroy_fixture().await;
        let (read_end, _write_end) = rustix::pipe::pipe().unwrap();
        fixture.replace_pidfd(read_end).await;
        let pass = fixture.pass.take().unwrap();
        fixture
            .backend
            .destroy_observing(pass, fixture.id, "test".into(), |_| {
                std::future::ready(Ok(true))
            })
            .await
            .unwrap();
        assert!(!fixture.gate.destroy_signalled.load(Ordering::Acquire));
        assert_eq!(
            fixture.reason().await,
            Some(TerminationReason::Killed { signal: 9 })
        );
        fixture.sigkill();
        fixture.await_the_reap().await;
        // The supervisor would append a second event only after the reap.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(fixture.terminal_events().await, vec!["sandbox.destroyed"]);
    }

    /// future/0118: the wall clock has killed and saw no end (its signal goes to
    /// a decoy). The row, the policy and the channel stay, and a destroy that
    /// sees the end closes the row as its own, with the one event.
    ///
    /// Discrimination: with the row closed at the wall clock's signal, it reads
    /// `WallClockExceeded` before the destroy.
    #[tokio::test]
    async fn a_destroy_after_a_wall_clock_stop_without_an_end_owns_the_row() {
        let (mut decoy, decoy_pid, _pidfd) = decoy();
        let mut fixture =
            destroy_fixture_in(true, None, Duration::from_secs(2), Some(decoy_pid)).await;
        fixture.wire().await;
        tokio::time::timeout(Duration::from_secs(10), decoy.wait())
            .await
            .expect("the wall clock signals its group")
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        fixture.assert_active().await;
        assert_eq!(fixture.wired().await, (true, true), "nothing released");

        let pass = fixture.pass.take().unwrap();
        let record = DestroyRecord::new(&pass, "after the wall clock".into());
        fixture
            .backend
            .destroy(pass, fixture.id, "after the wall clock".into())
            .await
            .unwrap();
        assert_eq!(
            fixture.reason().await,
            Some(TerminationReason::Killed { signal: 9 })
        );
        assert_eq!(fixture.wired().await, (false, false));
        fixture.await_the_reap().await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(fixture.terminal_events().await, vec!["sandbox.destroyed"]);
        assert_eq!(
            super::super::destroyed_records(&fixture.backend.audit).await,
            vec![record]
        );
    }

    /// The lines of the supervisor about `id`, by level.
    fn supervisor_lines(
        events: &crate::test_support::SandboxEvents,
        level: tracing::Level,
        id: SandboxId,
    ) -> Vec<String> {
        let fields = events.fields_for(level, &id.to_string());
        fields.iter().map(|f| f["message"].clone()).collect()
    }

    /// A VMM that does not end after the stop at its time limit (its signal goes
    /// to a decoy) gets one WARN after the kill's bound, and one INFO when it has
    /// ended; the row stays active until then.
    #[tokio::test]
    async fn a_vmm_that_outlives_its_time_limits_stop_is_logged_once() {
        use tracing::Level;
        let events = Arc::new(crate::test_support::SandboxEvents::for_target(
            "proxenos_sandbox::backend::fc_supervisor_task",
        ));
        let _subscriber = tracing::subscriber::set_default(events.clone());
        let (mut decoy, decoy_pid, _pidfd) = decoy();
        let fixture =
            destroy_fixture_in(false, None, Duration::from_millis(100), Some(decoy_pid)).await;
        let lines = |level| supervisor_lines(&events, level, fixture.id);
        tokio::time::timeout(Duration::from_secs(10), decoy.wait())
            .await
            .expect("the wall clock signals its group")
            .unwrap();

        // The clock stands still only while the supervisor waits: no database
        // work is under way that a jump could time out.
        tokio::time::pause();
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(events.snapshot(), vec![], "no line within the bound");
        tokio::time::sleep(Duration::from_secs(4)).await;
        let warned = lines(Level::WARN);
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(warned[0].contains("has not ended"), "{warned:?}");
        tokio::time::sleep(Duration::from_secs(60)).await;
        tokio::time::resume();
        assert_eq!(events.snapshot().len(), 1, "no second line");
        fixture.assert_active().await;

        fixture.sigkill();
        fixture.await_the_reap().await;
        tokio::time::timeout(Duration::from_secs(10), async {
            while fixture.terminal_events().await.is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the end closes the row");
        assert_eq!(
            fixture.reason().await,
            Some(TerminationReason::WallClockExceeded)
        );
        let ended = lines(Level::INFO);
        assert_eq!(ended.len(), 1, "{ended:?}");
        assert!(ended[0].contains("has ended after all"), "{ended:?}");
    }

    /// The stop at the time limit fails (0 names no process group, so nothing is
    /// signalled): a WARN says so at once. A destroy that owns the cleanup leaves
    /// this task no stop, and no line however long the VMM stays.
    #[tokio::test]
    async fn a_failed_stop_at_the_time_limit_is_logged_and_a_destroys_is_not() {
        use tracing::Level;
        // The destroy's first: its supervisor stays silent beside the next one.
        for destroy_owns in [true, false] {
            let events = Arc::new(crate::test_support::SandboxEvents::for_target(
                "proxenos_sandbox::backend::fc_supervisor_task",
            ));
            let _subscriber = tracing::subscriber::set_default(events.clone());
            let fixture =
                destroy_fixture_in(false, None, Duration::from_millis(100), Some(0)).await;
            fixture
                .gate
                .destroy_owns_cleanup
                .store(destroy_owns, Ordering::Release);
            tokio::time::pause();
            tokio::time::sleep(Duration::from_secs(1)).await;
            if destroy_owns {
                tokio::time::sleep(Duration::from_secs(60)).await;
                assert_eq!(events.snapshot(), vec![], "the destroy's to say");
            } else {
                let warned = supervisor_lines(&events, Level::WARN, fixture.id);
                assert_eq!(warned.len(), 1, "{warned:?}");
                assert!(warned[0].contains("could not be killed"), "{warned:?}");
            }
            tokio::time::resume();
        }
    }

    /// future/0118, the other order: a destroy that neither signalled nor saw an
    /// end leaves everything to the wall clock, which then closes the row.
    ///
    /// Discrimination: with that destroy claiming the row, the supervisor ends
    /// silently and no terminal event comes.
    #[tokio::test]
    async fn a_vmm_wall_clock_stop_after_an_unconfirmed_destroy_owns_the_row() {
        let mut fixture = destroy_fixture_in(true, None, Duration::from_secs(2), None).await;
        fixture.wire().await;
        let (read_end, _write_end) = rustix::pipe::pipe().unwrap();
        fixture.replace_pidfd(read_end).await;
        let pass = fixture.pass.take().unwrap();
        let result = fixture
            .backend
            .destroy_observing(pass, fixture.id, "test".into(), |_| {
                std::future::ready(Ok(false))
            })
            .await;
        assert!(
            matches!(&result, Err(SandboxError::Backend(e)) if e.contains("SIGKILL failed")),
            "{result:?}"
        );
        fixture.assert_active().await;
        assert_eq!(fixture.wired().await, (true, true), "nothing released");

        tokio::time::timeout(Duration::from_secs(10), async {
            while fixture.terminal_events().await.is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the wall clock closes the row");
        assert_eq!(
            fixture.reason().await,
            Some(TerminationReason::WallClockExceeded)
        );
        assert_eq!(fixture.wired().await, (false, false));
        assert_eq!(
            fixture.terminal_events().await,
            vec!["sandbox.unexpected_termination"]
        );
    }

    /// future/0088: a destroy and an exit that both wait at the gate close the
    /// row once, with one event, whichever of them takes the gate first. The
    /// exit is the supervisor's to record in both orders: the destroy finds the
    /// VMM collected.
    #[tokio::test]
    async fn a_destroy_and_an_exit_at_the_gate_write_one_end() {
        for destroy_first in [true, false] {
            let mut fixture = destroy_fixture().await;
            let gate = Arc::clone(&fixture.gate);
            let held = gate.cleanup_in_progress.lock().await;
            if !destroy_first {
                fixture.sigkill();
                fixture.await_the_reap().await;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let backend = Arc::clone(&fixture.backend);
            let (pass, id) = (fixture.pass.take().unwrap(), fixture.id);
            let destroy =
                tokio::spawn(async move { backend.destroy(pass, id, "race".into()).await });
            tokio::time::sleep(Duration::from_millis(50)).await;
            if destroy_first {
                fixture.sigkill();
                fixture.await_the_reap().await;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            assert!(!destroy.is_finished(), "destroy_first: {destroy_first}");
            assert_eq!(fixture.reason().await, None, "no end without the gate");
            assert!(fixture.terminal_events().await.is_empty());

            drop(held);
            destroy.await.unwrap().unwrap();
            tokio::time::timeout(Duration::from_secs(5), async {
                while fixture.reason().await.is_none() || fixture.terminal_events().await.is_empty()
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("the end is recorded");
            assert_eq!(
                fixture.terminal_events().await,
                vec!["sandbox.unexpected_termination"],
                "destroy_first: {destroy_first}"
            );
        }
    }

    /// future/0155: a create's rollback says only what failed, when it closed
    /// the row itself and when the supervisor had closed it before; there it
    /// adds no event of its own.
    #[tokio::test]
    async fn a_create_rollback_says_only_what_failed_and_adds_no_event() {
        for supervisor_first in [false, true] {
            let fixture = destroy_fixture().await;
            let mut events = Vec::new();
            if supervisor_first {
                fixture.sigkill_and_await_the_supervisor().await;
                events.push("sandbox.unexpected_termination".to_string());
            }
            let error = fixture
                .backend
                .roll_back_failed_append(fixture.id, "injected")
                .await;
            assert!(
                matches!(&error, SandboxError::Backend(e) if e == "audit append: injected"),
                "supervisor_first {supervisor_first}: {error:?}"
            );
            let reason = fixture.reason().await;
            if supervisor_first {
                assert!(
                    matches!(reason, Some(TerminationReason::BackendError(_))),
                    "{reason:?}"
                );
            } else {
                assert_eq!(reason, Some(TerminationReason::Killed { signal: 9 }));
            }
            fixture.await_the_reap().await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(fixture.terminal_events().await, events);
        }
    }

    /// owed/release-readiness/t11/06: a kill that lands after its destroy gave
    /// up is audited as that destroy, by the real supervisor: one
    /// `sandbox.destroyed` with its capability and reason. The retry finds no
    /// entry and adds nothing. No process here outlives a SIGKILL for the
    /// bound, so the gate is left as an unconfirmed destroy leaves it, which
    /// `a_delivered_signal_sets_the_hint_and_records_one_destroy` pins.
    ///
    /// Discrimination: with the supervisor building
    /// `sandbox.unexpected_termination` unconditionally, no destroy is audited.
    #[tokio::test]
    async fn a_kill_that_lands_after_destroy_gave_up_is_audited_as_that_destroy() {
        let mut fixture = destroy_fixture().await;
        let retry = fixture.pass.take().unwrap();
        let record = DestroyRecord::new(&retry, "gave up waiting".into());
        {
            let _guard = fixture.gate.cleanup_in_progress.lock().await;
            fixture.gate.mark_destroy_signalled(Some(record.clone()));
        }
        fixture.sigkill_and_await_the_supervisor().await;
        assert_eq!(
            fixture.reason().await,
            Some(TerminationReason::Killed { signal: 9 })
        );
        assert!(
            !fixture.gate.destroy_owns_cleanup.load(Ordering::Acquire),
            "the supervisor owned the row"
        );
        fixture
            .backend
            .destroy(retry, fixture.id, "retry".into())
            .await
            .expect("no entry: idempotent Ok");
        assert_eq!(fixture.terminal_events().await, vec!["sandbox.destroyed"]);
        assert_eq!(
            super::super::destroyed_records(&fixture.backend.audit).await,
            vec![record]
        );
    }

    /// owed/release-readiness/t11/01: destroy signals and observes death
    /// through the pidfd, never the entry's pid. The entry's pid names a
    /// live decoy group leader — the shape a PID reused after the old
    /// identity check and before its `killpg` had — while the pidfd names
    /// the fixture's VMM stand-in.
    ///
    /// Discrimination: signalling `killpg(handle.pid)` kills the decoy and
    /// leaves the stand-in alive (unconfirmed at the bound); observing
    /// `wait_for_death(handle.pid)` sees the decoy alive (unconfirmed).
    #[tokio::test]
    async fn destroy_signals_and_observes_the_pidfd_not_a_recycled_pid() {
        let mut fixture = destroy_fixture().await;
        let mut decoy = std::process::Command::new("sleep");
        std::os::unix::process::CommandExt::process_group(decoy.arg("30"), 0);
        let mut decoy = decoy.spawn().unwrap();
        let decoy_pid = decoy.id() as i32;
        fixture
            .backend
            .active_vms
            .write()
            .await
            .get_mut(&fixture.id)
            .unwrap()
            .pid = decoy_pid;

        let result = fixture
            .backend
            .destroy(fixture.pass.take().unwrap(), fixture.id, "test".into())
            .await;
        let decoy_alive = super::super::proc_stat::pid_alive(decoy_pid).unwrap();
        let _ = decoy.kill();
        let _ = decoy.wait();
        result.expect("the pidfd's process is killed and observed dead");
        assert!(decoy_alive, "the process at the handle's pid was signalled");
        assert_eq!(
            fixture.reason().await,
            Some(TerminationReason::Killed { signal: 9 })
        );
        assert_eq!(fixture.terminal_events().await, vec!["sandbox.destroyed"]);
        assert!(fixture.pidfd_closed());
    }

    /// The kernel behaviour destroy's `ESRCH` arm rests on: a pidfd takes a
    /// signal while its process is a zombie and refuses it with `ESRCH`
    /// once the process is reaped — it never reaches a process that reused
    /// the PID.
    #[test]
    fn a_reaped_pidfd_refuses_the_signal_and_a_zombie_takes_it() {
        use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id() as i32;
        let pidfd = pidfd_open(Pid::from_raw(pid).unwrap(), PidfdFlags::NONBLOCK).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while read_proc_stat(pid)
            .unwrap()
            .is_some_and(|stat| stat.state != b'Z')
        {
            assert!(std::time::Instant::now() < deadline, "child never exited");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(pidfd_send_signal(&pidfd, Signal::KILL), Ok(()));
        child.wait().unwrap();
        assert_eq!(
            pidfd_send_signal(&pidfd, Signal::KILL),
            Err(rustix::io::Errno::SRCH)
        );
    }

    /// The probe passes on every host the Linux lanes run on (each kernel
    /// is past 5.10), so a failing probe here means the probe is wrong, not
    /// the host.
    #[test]
    fn probe_pidfd_passes_on_this_host() {
        if let Err(e) = probe_pidfd() {
            panic!("pidfd probe failed on a supported host: {e}");
        }
    }

    /// Run `f` on its own thread, under a seccomp filter that answers
    /// `ENOSYS` to the `blocked` call, as a kernel without it does. The
    /// filter binds that thread alone and ends with it.
    fn with_blocked_call<T: Send + 'static>(
        blocked: Option<i64>,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        use seccompiler::{BpfProgram, SeccompAction, SeccompFilter};
        std::thread::spawn(move || {
            if let Some(call) = blocked {
                let program: BpfProgram = SeccompFilter::new(
                    [(call, vec![])].into(),
                    SeccompAction::Allow,
                    SeccompAction::Errno(libc::ENOSYS as u32),
                    std::env::consts::ARCH.try_into().expect("a known arch"),
                )
                .and_then(TryInto::try_into)
                .expect("the filter assembles");
                seccompiler::apply_filter(&program).expect("the filter arms");
            }
            f()
        })
        .join()
        .expect("the probe thread")
    }

    /// owed/release-readiness/t11/03: a create that cannot open the VMM's pidfd
    /// fails, because a VMM without one could not be stopped safely. It leaves
    /// no process, row, entry, folder or pending credential, and one
    /// `sandbox.create_failed`.
    ///
    /// Discrimination: without the rollback in that arm, the VMM still runs.
    #[test]
    fn a_create_without_the_vmms_pidfd_leaves_nothing_behind() {
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping: the look for a child needs nextest process isolation");
            return;
        }
        with_blocked_call(Some(libc::SYS_pidfd_open), || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async {
                let rig = backend_rig().await;
                let backend = &rig.backend;
                let mut spec = vm_spec(vec![]);
                spec.env.push(crate::spec::EnvEntry {
                    name: "API_TOKEN".into(),
                    value: crate::spec::EnvValue::Credential {
                        handle_id: proxenos_types::HandleId(Uuid::new_v4()),
                        operation: proxenos_capabilities::CredentialOperation::EnvInject(
                            "API_TOKEN".into(),
                        ),
                    },
                });
                let cid = backend.next_cid.load(Ordering::Relaxed);
                let result = backend
                    .create(
                        rig.pass,
                        spec,
                        rig.user,
                        None,
                        rig.session,
                        crate::EgressCapabilities::default(),
                    )
                    .await;
                assert!(
                    matches!(&result, Err(SandboxError::Backend(e))
                        if e.contains("pidfd_open for the firecracker VMM")),
                    "{result:?}"
                );
                // A running child reads `Ok(None)` here, none at all `ECHILD`.
                let child = rustix::process::waitid(
                    rustix::process::WaitId::All,
                    rustix::process::WaitIdOptions::EXITED | rustix::process::WaitIdOptions::NOHANG,
                );
                assert!(
                    matches!(child, Err(rustix::io::Errno::CHILD)),
                    "the VMM was left: {child:?}"
                );
                assert!(backend.active_vms.read().await.is_empty());
                assert!(backend.attribution.lookup_vsock(cid).await.is_none());
                assert!(backend.control.pending_nonces.read().await.is_empty());
                assert!(backend.control.pending_credentials.read().await.is_empty());
                let rows = backend.store.list_sandboxes(rig.user, true).await.unwrap();
                assert!(rows.is_empty(), "{rows:?}");
                let folders = std::fs::read_dir(rig.tmp.path().join("fc")).unwrap();
                assert_eq!(folders.count(), 0);
                let events = backend
                    .audit
                    .query(proxenos_audit::AuditQuery::default())
                    .await
                    .unwrap();
                let failed = events
                    .iter()
                    .filter(|e| e.event_kind == "sandbox.create_failed");
                assert_eq!(failed.count(), 1);
            });
        });
    }

    /// owed/release-readiness/t11/03 and t11/04: each pidfd call a tier
    /// depends on fails its probe when the host blocks it, and the error
    /// names that call.
    #[test]
    fn the_pidfd_probes_name_the_blocked_call() {
        // (the blocked call, opening a pidfd fails, the VMM probe fails)
        let rows = [
            ("none", None, false, false),
            ("pidfd_open", Some(libc::SYS_pidfd_open), true, true),
            ("waitid", Some(libc::SYS_waitid), false, true),
            (
                "pidfd_send_signal",
                Some(libc::SYS_pidfd_send_signal),
                false,
                true,
            ),
        ];
        for (name, blocked, own_fails, vmm_fails) in rows {
            let (own, vmm) = with_blocked_call(blocked, || {
                (
                    host_posture::probe::own_pidfd().map(drop),
                    host_posture::probe::vmm_pidfd(),
                )
            });
            for (probe, got, fails) in [("own", own, own_fails), ("vmm", vmm, vmm_fails)] {
                match got {
                    Ok(()) => assert!(!fails, "{name} blocked: the {probe} probe passed"),
                    Err(e) => assert!(
                        fails && e.starts_with(name),
                        "{name} blocked: the {probe} probe said {e:?}"
                    ),
                }
            }
        }
    }

    /// owed/release-readiness/t11/01, #762 review: a VMM that exited on its
    /// own and is still a zombie the supervisor has not reaped would take
    /// the SIGKILL and read as dead. destroy must leave it to the
    /// supervisor's real classification — no hint, no claim. The entry's
    /// pidfd names a child the test holds exited but unreaped.
    ///
    /// Discrimination: without the non-reaping `waitid` peek, destroy
    /// signals the zombie, sets the hint and claims the row as `Killed`.
    #[tokio::test]
    async fn destroy_of_an_exited_unreaped_vmm_leaves_the_row_to_the_supervisor() {
        let mut fixture = destroy_fixture().await;
        let mut exited = std::process::Command::new("true").spawn().unwrap();
        let exited_pid = exited.id() as i32;
        let exited_pidfd = rustix::process::pidfd_open(
            rustix::process::Pid::from_raw(exited_pid).unwrap(),
            rustix::process::PidfdFlags::NONBLOCK,
        )
        .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while read_proc_stat(exited_pid)
            .unwrap()
            .is_some_and(|stat| stat.state != b'Z')
        {
            assert!(std::time::Instant::now() < deadline, "child never exited");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        fixture.replace_pidfd(exited_pidfd).await;
        let result = fixture
            .backend
            .destroy(fixture.pass.take().unwrap(), fixture.id, "test".into())
            .await;
        exited.wait().unwrap();
        result.expect("an exited VMM is the supervisor's to record");
        fixture.assert_active().await;
        fixture.finish_with_external_sigkill().await;
    }

    /// A VMM the supervisor already reaped: destroy returns `Ok` WITHOUT
    /// claiming (the future/0087 loser shape) and signals nothing. The peek
    /// catches it first (`ECHILD`); the pidfd's `ESRCH` is the backstop for a
    /// reap between the peek and the signal, which no test drives on its own.
    /// The entry's pidfd is a really reaped process's; the fixture's
    /// stand-in, never signalled, then exits and the supervisor records it.
    ///
    /// Discrimination: with both reaped arms (the peek's `ECHILD` and
    /// `ESRCH`) taken as a failed signal, destroy observes the reaped pidfd
    /// readable and claims the row as `Killed`. Either arm alone is covered by
    /// the other.
    #[tokio::test]
    async fn destroy_of_a_reaped_vmm_leaves_the_row_to_the_supervisor() {
        let mut fixture = destroy_fixture().await;
        let mut reaped = std::process::Command::new("true").spawn().unwrap();
        let reaped_pidfd = rustix::process::pidfd_open(
            rustix::process::Pid::from_raw(reaped.id() as i32).unwrap(),
            rustix::process::PidfdFlags::NONBLOCK,
        )
        .unwrap();
        reaped.wait().unwrap();
        fixture.replace_pidfd(reaped_pidfd).await;
        fixture
            .backend
            .destroy(fixture.pass.take().unwrap(), fixture.id, "test".into())
            .await
            .expect("an already-reaped VMM is the supervisor's to record");
        fixture.assert_active().await;
        assert!(super::super::proc_stat::pid_alive(fixture.pid).unwrap());
        fixture.finish_with_external_sigkill().await;
    }

    /// #607 delta D2 / future/0238, Firecracker: a terminal-row write that
    /// fails after the VMM was observed dead and the row claimed returns the
    /// distinct error and one ERROR (the shared `row_write_failed`), and
    /// leaves the row ACTIVE with no entry; the retry's close reads "no entry"
    /// (`Ok(false)`, which `destroy()` returns as `Ok(())`) and closes nothing.
    ///
    /// Discrimination: with the mapping replaced by the bare `?`, the error is
    /// the store's own text and no ERROR is logged.
    #[tokio::test]
    async fn a_failed_row_write_after_an_observed_vmm_death_says_so() {
        use tracing::instrument::WithSubscriber as _;
        let mut fixture = destroy_fixture().await;
        crate::test_support::refuse_sandbox_row_updates(fixture.backend.store.pool_for_test())
            .await;
        let events = Arc::new(crate::test_support::SandboxEvents::for_target(
            "proxenos_sandbox::backend",
        ));
        let err = fixture
            .backend
            .destroy(fixture.pass.take().unwrap(), fixture.id, "test".into())
            .with_subscriber(events.clone())
            .await
            .expect_err("the row write was refused");
        assert!(
            err.to_string()
                .contains("is stopped but its terminal row could not be written"),
            "{err}"
        );
        let errors: Vec<String> = events
            .fields_for(tracing::Level::ERROR, &fixture.id.to_string())
            .into_iter()
            .filter_map(|f| f.get("message").cloned())
            .collect();
        assert_eq!(
            errors
                .iter()
                .filter(|m| m.contains("terminal row write failed"))
                .count(),
            1,
            "one ERROR: {errors:?}"
        );
        assert_eq!(fixture.reason().await, None, "row ACTIVE");
        assert!(
            !fixture
                .backend
                .active_vms
                .read()
                .await
                .contains_key(&fixture.id)
        );
        assert!(
            !fixture
                .backend
                .close_vm(fixture.id, None, vmm_ended)
                .await
                .unwrap(),
            "future/0238 residual: the retry's close reads no entry"
        );
        assert_eq!(fixture.reason().await, None);
        assert!(fixture.terminal_events().await.is_empty());
    }

    /// future/0238, the supervisor's side: a sandbox that ends by itself while
    /// the store refuses the terminal row leaves the row ACTIVE, and one ERROR
    /// says so. The terminal event is appended all the same.
    ///
    /// Discrimination: with the write's error dropped, no ERROR is logged.
    #[tokio::test]
    async fn a_supervisors_failed_row_write_says_so() {
        let fixture = destroy_fixture().await;
        crate::test_support::refuse_sandbox_row_updates(fixture.backend.store.pool_for_test())
            .await;
        let events = Arc::new(crate::test_support::SandboxEvents::for_target(
            "proxenos_sandbox::backend",
        ));
        let _subscriber = tracing::subscriber::set_default(events.clone());
        fixture.sigkill_and_await_the_supervisor().await;
        events.await_the_last_row_write(fixture.id).await;
        assert_eq!(fixture.reason().await, None, "row ACTIVE");
        assert_eq!(
            fixture.terminal_events().await,
            vec!["sandbox.unexpected_termination"]
        );
    }

    /// Both closes, the supervisor's and destroy's, take the egress policy away,
    /// then wait for the accept loops, and only then clear the sandbox's channel,
    /// which the control loop stores.
    #[tokio::test]
    async fn a_close_waits_for_its_loops_before_it_clears_the_channel() {
        for by_destroy in [false, true] {
            let mut fixture = destroy_fixture_with(true).await;
            let backend = Arc::clone(&fixture.backend);
            let egress = backend.egress.clone().unwrap();
            let capability = fixture.pass.as_ref().unwrap().capability_id();
            egress
                .register_sandbox_policy(
                    fixture.id,
                    ssh_to_github(),
                    crate::EgressCapabilities {
                        network_policy: Some(capability),
                        ssh_dial: None,
                    },
                    fixture.user,
                    fixture.session,
                    None,
                    crate::egress::EgressNotice::slot().0,
                )
                .await;
            let (end, told) =
                crate::test_support::LoopEnd::watch(&backend.control, Some(egress), fixture.id)
                    .await;
            let mut active = backend.active_vms.write().await;
            active.get_mut(&fixture.id).unwrap().accept.spawn(end.run());
            drop(active);
            if by_destroy {
                let pass = fixture.pass.take().unwrap();
                backend
                    .destroy(pass, fixture.id, "test".into())
                    .await
                    .unwrap();
            } else {
                fixture.sigkill_and_await_the_supervisor().await;
            }
            let (channel, policy) = (true, false);
            let at_the_end = crate::test_support::AtLoopEnd { channel, policy };
            assert_eq!(told.try_recv(), Ok(at_the_end), "by_destroy: {by_destroy}");
            let channels = backend.control.live_control_channels.read().await;
            assert!(channels.is_empty(), "by_destroy: {by_destroy}");
        }
    }

    /// A row that a new try writes has its terminal event in the audit log: the
    /// event that the log did not take goes first.
    #[tokio::test]
    async fn a_supervisors_late_row_waits_for_its_event() {
        for event_too in [true, false] {
            let fixture = destroy_fixture().await;
            crate::test_support::a_row_waits_for_its_event(
                &fixture.backend.store,
                &*fixture.backend.audit,
                fixture.id,
                event_too,
                async { fixture.sigkill() },
            )
            .await;
        }
    }

    /// future/0238, the supervisor's side: a terminal row that the store
    /// refuses once is written by a new try.
    #[tokio::test]
    async fn a_supervisor_writes_a_refused_row_later() {
        let fixture = destroy_fixture().await;
        let store = &fixture.backend.store;
        crate::test_support::refuse_sandbox_row_updates(store.pool_for_test()).await;
        fixture.sigkill_and_await_the_supervisor().await;
        let audit = &*fixture.backend.audit;
        let reason =
            crate::test_support::a_row_is_written_late(store, audit, &fixture.gate, fixture.id)
                .await;
        assert!(
            matches!(reason, TerminationReason::BackendError(_)),
            "{reason:?}"
        );
    }

    /// No observation is never death: a pidfd the reactor cannot watch
    /// keeps the entry and the observer, and claims nothing. A regular file
    /// stands in — epoll refuses it (`EPERM`), and `pidfd_send_signal`
    /// refuses it too, so no hint is set.
    ///
    /// Discrimination: with the watch error taken as an exit, destroy claims
    /// the row as `Killed`.
    #[tokio::test]
    async fn destroy_unwatchable_pidfd_keeps_the_entry_and_observer() {
        let mut fixture = destroy_fixture().await;
        let file = std::fs::File::create(fixture.dir.join("not-a-pidfd")).unwrap();
        fixture.replace_pidfd(file.into()).await;
        let result = fixture
            .backend
            .destroy(fixture.pass.take().unwrap(), fixture.id, "test".into())
            .await;
        assert!(
            matches!(result, Err(SandboxError::Backend(ref e)) if e.contains("could not observe VMM death")),
            "{result:?}"
        );
        fixture.assert_active().await;
        assert!(!fixture.pidfd_closed());
        fixture.finish_with_external_sigkill().await;
    }

    /// owed/release-readiness/t11/09: create's future/0155 rollback forfeits
    /// all five pending maps BEFORE its close, so a hello in the close's
    /// observation window, or after an Unconfirmed close, is refused and sent
    /// nothing; the Unconfirmed close then keeps the sandbox for its
    /// supervisor and wall clock. The test holds the close's own gate, so the
    /// close cannot pass it while the maps and the hello are checked: the
    /// order is by construction, and the bounded wait only sets how long a red
    /// takes. The unwatchable pidfd (as in
    /// `destroy_unwatchable_pidfd_keeps_the_entry_and_observer`) makes the
    /// close Unconfirmed once released. The sandbox's egress policy is
    /// registered too, and must be gone while the close is held (the
    /// future/0155 order: egress and the forfeit, both before the close).
    ///
    /// Discrimination: with the forfeit after the close, the nonce stays while
    /// the close is held; with a forfeit of fewer maps, one entry stays; with
    /// the egress unregister after the close, the policy stays; with the
    /// suffix's entry check inverted, the caller's error lacks it.
    #[tokio::test]
    async fn an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_close() {
        use super::super::NativeSandboxBackend as _;
        use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
        let mut fixture = destroy_fixture_with(true).await;
        let file = std::fs::File::create(fixture.dir.join("not-a-pidfd")).unwrap();
        fixture.replace_pidfd(file.into()).await;
        let id = fixture.id;
        let control = &fixture.backend.control;
        let nonce = [9u8; 32];
        control.pending_nonces.write().await.insert(id, nonce);
        control.pending_credentials.write().await.insert(
            id,
            PendingCredentials {
                owning_task: None,
                entries: Vec::new(),
            },
        );
        control.pending_client_files.write().await.insert(
            id,
            PendingClientFiles::bounded(crate::ssh_plumbing::Plumbing {
                ssh_config: "Host *\n".into(),
                known_hosts: "github.com ssh-ed25519 AAAA\n".into(),
                ordinary: 1,
                pins: 0,
                skipped: vec![],
            })
            .unwrap(),
        );
        let (_agent_notice, agent_slot) = crate::agent::RefusalNotice::slot();
        control.pending_notices.write().await.insert(id, agent_slot);
        let (egress_notice, egress_slot) = crate::egress::EgressNotice::slot();
        control
            .pending_egress_notices
            .write()
            .await
            .insert(id, egress_slot);
        let policy = NetworkPolicy::new(
            vec![
                AllowedDestination::new(
                    DnsHostPattern::parse("github.com").unwrap(),
                    vec![],
                    vec![Protocol::Ssh],
                )
                .unwrap(),
            ],
            false,
            false,
            None,
        )
        .unwrap();
        fixture
            .backend
            .egress
            .as_ref()
            .unwrap()
            .register_sandbox_policy(
                id,
                policy,
                crate::EgressCapabilities {
                    network_policy: Some(fixture.pass.as_ref().unwrap().capability_id()),
                    ssh_dial: None,
                },
                fixture.user,
                fixture.session,
                None,
                egress_notice,
            )
            .await;
        fixture.backend.attribution.register_vsock(42, id).await;
        let armed = fixture.backend.teardown_snapshot(id).await;
        assert!(
            armed.pending_nonce
                && armed.pending_egress_notices
                && armed.egress_policy == Some(true),
            "armed before the rollback: {armed:?}"
        );

        let held = fixture.gate.cleanup_in_progress.lock().await;
        let backend = Arc::clone(&fixture.backend);
        let rollback =
            tokio::spawn(async move { backend.roll_back_failed_append(id, "refused").await });
        let forfeited = tokio::time::timeout(Duration::from_secs(5), async {
            while control.pending_nonces.read().await.contains_key(&id) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(
            forfeited.is_ok(),
            "the nonce must be forfeited while the close is held at its gate"
        );
        let no_pending = |snap: super::super::TeardownSnapshot| {
            !snap.pending_nonce
                && !snap.pending_credentials
                && !snap.pending_client_files
                && !snap.pending_notices
                && !snap.pending_egress_notices
                && snap.egress_policy == Some(false)
        };
        let held_snap = fixture.backend.teardown_snapshot(id).await;
        assert!(
            no_pending(held_snap),
            "while the close is held: {held_snap:?}"
        );
        assert!(!rollback.is_finished(), "the close is held at its gate");

        // Ordering (i): a hello that lands while the close is held is refused.
        let (daemon_end, _guest_end) = tokio::net::UnixStream::pair().unwrap();
        let hello = fixture
            .backend
            .accept_control_handshake(
                Connection::from_uds_with_cid(daemon_end, 42),
                SandboxControlHello {
                    sandbox_id: id,
                    nonce,
                    request_id: 1,
                },
            )
            .await;
        assert!(
            matches!(hello, Err(SandboxError::Backend(ref e)) if e == "nonce_mismatch"),
            "{hello:?}"
        );
        assert!(!control.has_live_control_channel(id).await);

        drop(held);
        let err = rollback.await.unwrap();
        let expected = format!(
            "audit append: refused; sandbox {id} may still be running; its row stays active for \
             its supervisor and wall clock"
        );
        assert!(
            matches!(err, SandboxError::Backend(ref e) if *e == expected),
            "{err:?}"
        );
        fixture.assert_active().await;
        let after = fixture.backend.teardown_snapshot(id).await;
        assert!(no_pending(after), "after the close: {after:?}");
        fixture.finish_with_external_sigkill().await;
    }

    /// The backend's audit log for the test below: it refuses exactly the
    /// `sandbox.created` append, and first swaps the one live entry's pidfd
    /// for a regular file, so the rollback's close cannot observe the VMM
    /// (Unconfirmed, as in `destroy_unwatchable_pidfd_keeps_the_entry_and_observer`).
    /// It records the VMM's pid first, for the test's [`KillGroupOnDrop`],
    /// then asserts the sandbox's nonce is still pending, so the test cannot
    /// pass because the nonce was never armed. Everything else goes to the
    /// real log.
    struct SwapsPidfdThenRefusesCreated {
        inner: Arc<dyn AuditLog>,
        vms: Arc<std::sync::OnceLock<ActiveVms>>,
        nonces: Arc<std::sync::OnceLock<PendingNonces>>,
        vmm_pid: Arc<std::sync::OnceLock<i32>>,
        not_a_pidfd: PathBuf,
    }

    type ActiveVms = Arc<RwLock<HashMap<SandboxId, ActiveVm>>>;
    type PendingNonces = Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>;

    #[async_trait::async_trait]
    impl AuditLog for SwapsPidfdThenRefusesCreated {
        async fn append(
            &self,
            event: proxenos_audit::AuditEvent,
        ) -> Result<proxenos_audit::AuditEntry, proxenos_audit::AuditError> {
            if event.kind != "sandbox.created" {
                return self.inner.append(event).await;
            }
            let vms = self.vms.get().expect("the test sets the entry map first");
            let mut vms = vms.write().await;
            let mut entries = vms.iter_mut();
            let (id, vm) = entries.next().expect("create inserted its entry first");
            let _ = self.vmm_pid.set(vm.pid);
            assert!(entries.next().is_none(), "one sandbox in this backend");
            let nonces = self
                .nonces
                .get()
                .expect("the test sets the nonce map first");
            assert!(
                nonces.read().await.contains_key(id),
                "the nonce is pending at the refused sandbox.created append"
            );
            let file = std::fs::File::create(&self.not_a_pidfd).unwrap();
            vm.pidfd = Arc::new(file.into());
            Err(proxenos_audit::AuditError::ChainBroken(0))
        }

        async fn query(
            &self,
            filter: proxenos_audit::AuditQuery,
        ) -> Result<Vec<proxenos_audit::AuditEntry>, proxenos_audit::AuditError> {
            self.inner.query(filter).await
        }

        async fn verify_chain(
            &self,
            fast: bool,
        ) -> Result<proxenos_audit::ChainVerification, proxenos_audit::AuditError> {
            self.inner.verify_chain(fast).await
        }
    }

    /// Kills a VMM's process group when dropped, once its pid is recorded
    /// (at the refused append, or from the entry on an unexpected `Ok`), so a
    /// red assert or a panic after that does not leave the fake VMM running:
    /// it is spawned `kill_on_drop(false)` and never exits on its own. A
    /// panic between the spawn and the append records nothing and leaves it.
    struct KillGroupOnDrop(Arc<std::sync::OnceLock<i32>>);

    impl Drop for KillGroupOnDrop {
        fn drop(&mut self) {
            if let Some(pid) = self
                .0
                .get()
                .copied()
                .and_then(rustix::process::Pid::from_raw)
            {
                let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            }
        }
    }

    /// The crate's fake VMM, beside this test binary (Cargo sets
    /// `CARGO_BIN_EXE_*` for integration tests only).
    fn fake_vmm() -> PathBuf {
        let vmm = std::env::current_exe()
            .unwrap()
            .parent()
            .and_then(|deps| deps.parent())
            .unwrap()
            .join("fc-fake-vmm");
        assert!(
            vmm.is_file(),
            "the fake VMM is not built at {}: run the crate's tests through a workspace \
             nextest build, which builds it for the integration tests",
            vmm.display()
        );
        vmm
    }

    fn fake_vmm_spec(name: &str, networking: NetworkingMode) -> SandboxSpec {
        use crate::spec::{ResourceLimits, WasiFeatures};
        SandboxSpec {
            kind_requested: SandboxKindRequest::NativeVm,
            limits: ResourceLimits {
                memory_bytes: 64 * 1024 * 1024,
                cpu_millicores: 500,
                pids_max: Some(64),
                wall_time: Duration::from_secs(60),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mounts: vec![],
            env: vec![],
            networking,
            wasm_module: None,
            wasi_features: WasiFeatures {
                preopened_dirs: vec![],
                env_vars: vec![],
                allow_wasi_threads: false,
                allow_network: false,
                daemon_host_functions: false,
            },
            label: name.into(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
            name_hint: name.into(),
        }
    }

    fn ssh_to_github() -> proxenos_capabilities::NetworkPolicy {
        use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
        let host = DnsHostPattern::parse("github.com").unwrap();
        let destination = AllowedDestination::new(host, vec![], vec![Protocol::Ssh]).unwrap();
        NetworkPolicy::new(vec![destination], false, false, None).unwrap()
    }

    /// A `create` over the fake VMM that waits for a lock the test holds: its row
    /// is written, its supervisor runs, and its entry is not in the map yet.
    struct WaitingCreate {
        create: tokio::task::JoinHandle<Result<Sandbox, SandboxError>>,
        id: SandboxId,
        vmm: KillGroupOnDrop,
        /// The places for shares before this `create` took one.
        shares_free: usize,
    }

    impl WaitingCreate {
        /// Call it while the test holds the rig's egress registry, or the map.
        async fn start(rig: &BackendRig) -> Self {
            use super::super::fc_cgroup::PlacementError;
            let policy = ssh_to_github();
            let mut spec = fake_vmm_spec("waiting-create", NetworkingMode::DnsAllowList(policy));
            let share = rig.tmp.path().join("share");
            std::fs::create_dir_all(&share).unwrap();
            spec.mounts.push(Mount::Bind {
                host: share,
                guest: PathBuf::from("/work"),
                readonly: false,
            });
            // The descriptor limit of a test process may leave room for none.
            let shares = &rig.backend.p9_share_admission;
            shares.add_permits(1);
            let shares_free = shares.available_permits();
            let (backend, pass) = (rig.backend.clone(), rig.pass.clone());
            let (user, session) = (rig.user, rig.session);
            let egress = crate::EgressCapabilities {
                network_policy: Some(pass.capability_id()),
                ssh_dial: None,
            };
            let idle = Arc::strong_count(&backend.active_vms);
            let create = tokio::spawn(async move {
                backend
                    .create_with_placement(
                        pass,
                        spec,
                        user,
                        None,
                        session,
                        egress,
                        |_, _, _| {
                            Err(PlacementError::Unavailable(
                                "not placed in this test".into(),
                            ))
                        },
                        CONFIGURE_DEADLINE,
                    )
                    .await
            });
            // The supervisor's context holds a clone of the map.
            let backend = &rig.backend;
            let supervised = tokio::time::timeout(Duration::from_secs(10), async {
                while Arc::strong_count(&backend.active_vms) == idle {
                    assert!(!create.is_finished(), "create waits for the registry");
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            });
            supervised.await.expect("create starts the supervisor");
            let rows = backend.store.list_active_native_linux_vm().await.unwrap();
            let [row] = rows.as_slice() else {
                panic!("one row, got {}", rows.len());
            };
            let handle = FcHandle::parse(row.backend_handle.as_deref().unwrap()).unwrap();
            assert_eq!(shares.available_permits(), shares_free - 1);
            Self {
                shares_free,
                create,
                id: row.sandbox.id,
                vmm: KillGroupOnDrop(Arc::new(std::sync::OnceLock::from(handle.pid))),
            }
        }
    }

    /// Wait for `id`'s row to close and return its reason.
    async fn closed_row(backend: &FirecrackerBackend, id: SandboxId) -> TerminationReason {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let row = backend.store.get_sandbox(id).await.unwrap().unwrap();
                if let Some(reason) = row.sandbox.termination_reason {
                    return reason;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the supervisor closes the row")
    }

    /// A VMM that ends while `create` has written its row and not yet its
    /// entry: the supervisor waits for the entry and removes it, with its
    /// accept loops and its egress policy.
    #[tokio::test]
    async fn a_vmm_that_ends_before_its_entry_leaves_nothing_behind() {
        let rig = backend_rig_with(true, Some(fake_vmm()), |audit| audit).await;
        let egress = rig.backend.egress.clone().unwrap();
        // The map and not the registry: a walk-back starts at the registry, and
        // would queue there behind the `create`, whether or not it waited.
        let map = rig.backend.active_vms.write().await;
        let WaitingCreate {
            create,
            id,
            vmm,
            shares_free,
        } = WaitingCreate::start(&rig).await;
        assert!(map.is_empty(), "no entry");
        let registered = tokio::time::timeout(Duration::from_secs(5), async {
            while !egress.is_registered(id).await {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        registered.await.expect("create registers the policy");
        // The control loop serves this silent dial until it ends itself.
        let control = rig.backend.sandbox_dir(id).join("v.sock_52000");
        let mut dial = UnixStream::connect(&control).await.unwrap();
        drop(vmm);
        // Time for a supervisor that does not wait to walk back: it takes the
        // policy out first. One that waits leaves it, and this runs its bound.
        let walked_back = tokio::time::timeout(Duration::from_secs(1), async {
            while egress.is_registered(id).await {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        assert!(
            walked_back.await.is_err(),
            "the supervisor waits for the entry"
        );
        drop(map);
        create.await.unwrap().expect("the create itself succeeds");
        let released = tokio::time::timeout(Duration::from_secs(5), async {
            while rig.backend.active_vms.read().await.contains_key(&id) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        released.await.expect("the supervisor removes the entry");
        assert!(matches!(
            closed_row(&rig.backend, id).await,
            TerminationReason::BackendError(_)
        ));
        assert!(!egress.is_registered(id).await, "egress released");
        let shares = &rig.backend.p9_share_admission;
        assert_eq!(shares.available_permits(), shares_free);
        // The sockets' files are gone with the folder, so a new dial shows nothing.
        let mut byte = [0u8; 1];
        let end = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::io::AsyncReadExt::read(&mut dial, &mut byte),
        );
        let end = end.await.expect("the accept loops have ended");
        assert_eq!(end.unwrap(), 0);
    }

    /// Wait until none of `id`'s muxes takes a dial: its accept loops, which own
    /// the listeners, have ended.
    async fn assert_muxes_close(backend: &FirecrackerBackend, id: SandboxId) {
        let dir = backend.sandbox_dir(id);
        for port in [52000, 52001, 52002] {
            let mux = dir.join(format!("v.sock_{port}"));
            let closed = tokio::time::timeout(Duration::from_secs(5), async {
                while UnixStream::connect(&mux).await.is_ok() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            });
            closed.await.unwrap_or_else(|_| panic!("{port} closes"));
        }
    }

    /// A `create` cancelled between its supervisor's start and its entry, at the
    /// egress registration and at the insert: its accept loops end, the VMM
    /// keeps its supervisor, and that closes the row and takes the egress policy
    /// out at the VMM's end.
    #[tokio::test]
    async fn a_create_cancelled_before_its_entry_keeps_its_supervisor() {
        for at_the_insert in [false, true] {
            let rig = backend_rig_with(true, Some(fake_vmm()), |audit| audit).await;
            let egress = rig.backend.egress.clone().unwrap();
            let (mut registry, mut map) = (None, None);
            if at_the_insert {
                map = Some(rig.backend.active_vms.write().await);
            } else {
                registry = Some(egress.registry_for_test().hold().await);
            }
            let waiting = WaitingCreate::start(&rig).await;
            let id = waiting.id;
            if at_the_insert {
                let registered = tokio::time::timeout(Duration::from_secs(5), async {
                    while !egress.is_registered(id).await {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                });
                registered.await.expect("create registers the policy");
            }
            waiting.create.abort();
            assert!(waiting.create.await.unwrap_err().is_cancelled());
            drop((registry, map));
            let backend = &rig.backend;
            assert!(backend.active_vms.read().await.is_empty());
            assert!(backend.sandbox_dir(id).join("v.sock_52000").exists());
            assert_muxes_close(backend, id).await;
            let shares = &backend.p9_share_admission;
            assert_eq!(shares.available_permits(), waiting.shares_free);
            let row = backend.store.get_sandbox(id).await.unwrap().unwrap();
            assert!(row.sandbox.terminated_at.is_none(), "the VMM still runs");
            assert_eq!(egress.is_registered(id).await, at_the_insert);
            drop(waiting.vmm);
            assert!(matches!(
                closed_row(backend, id).await,
                TerminationReason::BackendError(_)
            ));
            assert!(!egress.is_registered(id).await, "egress released");
        }
    }

    /// owed/release-readiness/t11/09 through `create` itself: the test above
    /// calls the rollback directly, so this one pins that `create`'s refused
    /// `sandbox.created` append reaches it. The crate's fake VMM answers the
    /// API and never binds the guest vsock, so the sandbox's nonce stays
    /// pending until the rollback forfeits it; the audit log above makes the
    /// close Unconfirmed. Once `create` returns, the nonce is gone (the one map
    /// this spec arms; the other four are checked absent), the caller's error
    /// carries the suffix, and the row, the entry and the VMM are kept for the
    /// supervisor and the wall clock.
    ///
    /// The fake VMM is found beside this test binary (Cargo sets
    /// `CARGO_BIN_EXE_*` for integration tests only); a workspace nextest
    /// build puts it there, and its absence fails the test.
    ///
    /// Discrimination: with `create`'s arm restored to an inline rollback
    /// that does not forfeit, the nonce is still pending when `create`
    /// returns. With `create`'s nonce insert removed, the audit log's
    /// premise assert fails at the refused `sandbox.created` append.
    #[tokio::test]
    async fn an_unconfirmed_created_append_forfeits_the_handshake_through_create() {
        use super::super::NativeSandboxBackend as _;
        use super::super::fc_cgroup::PlacementError;

        let vmm = fake_vmm();
        let scratch = tempfile::TempDir::new().unwrap();
        let vms = Arc::new(std::sync::OnceLock::new());
        let wrapper_vms = vms.clone();
        let nonces = Arc::new(std::sync::OnceLock::new());
        let wrapper_nonces = nonces.clone();
        let vmm_pid = Arc::new(std::sync::OnceLock::new());
        let wrapper_vmm_pid = vmm_pid.clone();
        let not_a_pidfd = scratch.path().join("not-a-pidfd");
        let BackendRig {
            backend,
            tmp: _tmp,
            pass,
            user,
            session,
        } = backend_rig_with(false, Some(vmm), move |inner| {
            Arc::new(SwapsPidfdThenRefusesCreated {
                inner,
                vms: wrapper_vms,
                nonces: wrapper_nonces,
                vmm_pid: wrapper_vmm_pid,
                not_a_pidfd,
            })
        })
        .await;
        if vms.set(backend.active_vms.clone()).is_err() {
            unreachable!("set once");
        }
        if nonces.set(backend.control.pending_nonces.clone()).is_err() {
            unreachable!("set once");
        }
        let spec = fake_vmm_spec("t11-09-through-create", NetworkingMode::None);

        // Armed before the spawn: the pid is recorded at the refused append.
        let vmm_group = KillGroupOnDrop(vmm_pid.clone());
        let err = backend
            .create_with_placement(
                pass,
                spec,
                user,
                None,
                session,
                crate::EgressCapabilities::default(),
                |_, _, _| {
                    Err(PlacementError::Unavailable(
                        "not placed in this test".into(),
                    ))
                },
                CONFIGURE_DEADLINE,
            )
            .await;
        let err = match err {
            Err(err) => err,
            Ok(_) => {
                // The wrapper never saw the append, so the guard holds no pid
                // yet: record the live VMM's before the red, or it is left
                // running.
                if let Some(vm) = backend.active_vms.read().await.values().next() {
                    let _ = vmm_pid.set(vm.pid);
                }
                panic!("create succeeded: the sandbox.created append was not refused");
            }
        };
        let (id, pid) = {
            let vms = backend.active_vms.read().await;
            let (id, vm) = vms
                .iter()
                .next()
                .expect("the Unconfirmed close keeps the entry");
            (*id, vm.pid)
        };
        assert_eq!(vmm_pid.get(), Some(&pid), "the guard holds this VMM's pid");

        let snap = backend.teardown_snapshot(id).await;
        assert!(
            snap.active_entry
                && !snap.pending_nonce
                && !snap.pending_credentials
                && !snap.pending_client_files
                && !snap.pending_notices
                && !snap.pending_egress_notices,
            "once create returns: {snap:?}"
        );
        let suffix = format!(
            "; sandbox {id} may still be running; its row stays active for its supervisor and \
             wall clock"
        );
        assert!(
            matches!(err, SandboxError::Backend(ref e)
                if e.starts_with("audit append: ") && e.ends_with(&suffix)),
            "{err:?}"
        );
        let row = backend.store.get_sandbox(id).await.unwrap().unwrap();
        assert!(
            row.sandbox.termination_reason.is_none(),
            "the row stays ACTIVE"
        );
        assert!(
            std::path::Path::new(&format!("/proc/{pid}")).exists(),
            "the VMM is kept for its supervisor"
        );

        drop(vmm_group);
        let released = tokio::time::timeout(Duration::from_secs(5), async {
            while backend.active_vms.read().await.contains_key(&id) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(
            released.is_ok(),
            "the supervisor releases the entry once the VMM dies"
        );
    }

    #[test]
    fn unavailable_vmm_identity_is_not_a_reaped_process() {
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping descriptor exhaustion: needs nextest process isolation");
            return;
        }
        let pid = std::process::id() as i32;
        let handle = FcHandle {
            pid,
            starttime: read_proc_starttime(pid).unwrap(),
        };
        assert!(handle.identity_matches_checked().unwrap());
        let (hogs, restore) = crate::test_support::exhaust_descriptors();
        let identity = handle.identity_matches_checked();
        drop(hogs);
        drop(restore);
        assert!(
            identity.is_err(),
            "an unavailable identity must not take the already-reaped Ok path"
        );
        assert!(handle.identity_matches_checked().unwrap());
    }

    /// future/0089 (T1): the per-VM inference mux loop survives descriptor
    /// exhaustion — the spare
    /// descriptor admits the first queued peer, the second waits through the
    /// backoff instead of being lost with the listener, one freed descriptor
    /// recovers it, and a fresh peer is served afterwards. Pre-fix the loop
    /// ended on the first EMFILE and dropped the handle, so `recv()` yielded
    /// `None`. Proved to discriminate by reverting the accept call.
    #[tokio::test]
    async fn inference_mux_recovers_descriptor_exhaustion_without_losing_queued_peers() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use tokio::time::timeout;
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!(
                "skipping inference mux descriptor exhaustion: needs nextest process isolation"
            );
            return;
        }
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let path = temp.path().join("v.sock_52002");
        let listener = UnixListener::bind(&path).unwrap();
        let (sender, mut receiver) = tokio::sync::mpsc::channel(8);
        let handle = InferenceChannelHandle::new(sender);
        let task = tokio::spawn(run_inference_accept_loop(
            listener,
            handle,
            SandboxId(uuid::Uuid::new_v4()),
            DataPorts::new(SandboxId(uuid::Uuid::new_v4())),
        ));
        tokio::task::yield_now().await;

        let _first_queued = std::os::unix::net::UnixStream::connect(&path).unwrap();
        let _second_queued = std::os::unix::net::UnixStream::connect(&path).unwrap();
        let (mut hogs, restore) = crate::test_support::exhaust_descriptors();

        let first = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("the reserve admits the first queued peer at exhaustion")
            .expect("transient accept failure must not close the channel");
        assert!(
            std::fs::File::open("/dev/null").is_err(),
            "the reserve is now spent"
        );
        assert!(
            timeout(Duration::from_millis(250), receiver.recv())
                .await
                .is_err(),
            "the second peer waits while no descriptor is free"
        );
        assert!(
            !task.is_finished(),
            "exhaustion must not terminate the inference mux accept loop"
        );
        drop(hogs.pop().expect("at least one descriptor was consumed"));
        let second = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("one free descriptor recovers the queued peer")
            .expect("the same listener remains open");
        drop(hogs);
        drop(restore);
        let mut fresh = tokio::net::UnixStream::connect(&path).await.unwrap();
        let mut fresh_server = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .unwrap()
            .expect("fresh connection accepted after recovery");
        fresh
            .write_all(b"\0\x11proxenos-pieces/1\0\x01f")
            .await
            .unwrap();
        let mut byte = [0u8; 1];
        timeout(Duration::from_secs(5), fresh_server.read_exact(&mut byte))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&byte, b"f");
        drop((first, second));
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
    }

    /// future/0089 (T2): the accept-and-drop loop for an unwired mux
    /// survives descriptor exhaustion: the reserve admits and drops the
    /// first queued peer (EOF), the second waits, one freed descriptor
    /// admits it, and a fresh peer is dropped after recovery. Pre-fix the
    /// loop ended on the first EMFILE (`task.is_finished()`).
    #[tokio::test]
    async fn drop_loop_survives_descriptor_exhaustion() {
        use tokio::time::timeout;
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping drop loop descriptor exhaustion: needs nextest process isolation");
            return;
        }
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let path = temp.path().join("v.sock_52001");
        let listener = UnixListener::bind(&path).unwrap();
        let task = tokio::spawn(run_drop_loop(
            listener,
            SandboxId(uuid::Uuid::new_v4()),
            "egress",
        ));
        tokio::task::yield_now().await;

        let mut first_queued = std::os::unix::net::UnixStream::connect(&path).unwrap();
        let mut second_queued = std::os::unix::net::UnixStream::connect(&path).unwrap();
        let (mut hogs, restore) = crate::test_support::exhaust_descriptors();

        let read_eof = |stream: &mut std::os::unix::net::UnixStream, what: &str| {
            use std::io::Read as _;
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut byte = [0u8; 1];
            assert_eq!(
                stream.read(&mut byte).expect(what),
                0,
                "{what}: expected EOF"
            );
        };
        // The reserve admits (and the loop drops) the first queued peer.
        tokio::task::spawn_blocking(move || {
            read_eof(
                &mut first_queued,
                "the reserve admits the first queued peer at exhaustion",
            );
        })
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert!(!task.is_finished(), "EMFILE must not end the drop loop");
        drop(hogs.pop().expect("at least one descriptor was consumed"));
        tokio::task::spawn_blocking(move || {
            read_eof(
                &mut second_queued,
                "one free descriptor admits the queued peer",
            );
        })
        .await
        .unwrap();
        drop(hogs);
        drop(restore);
        let mut fresh = tokio::net::UnixStream::connect(&path).await.unwrap();
        let mut byte = [0u8; 1];
        let n = timeout(
            Duration::from_secs(5),
            tokio::io::AsyncReadExt::read(&mut fresh, &mut byte),
        )
        .await
        .expect("a fresh peer is dropped promptly after recovery")
        .unwrap();
        assert_eq!(n, 0, "the drop loop closes a fresh peer after recovery");
        assert!(!task.is_finished());
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
    }

    /// The control mux serves one connection at a time, and with the nonce
    /// spent it drops a dial unread. The shared loop's own tests are in
    /// `control_host`; this one drives the mux.
    #[tokio::test]
    async fn the_control_mux_serves_one_dial_and_drops_the_later_ones() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let rig = backend_rig().await;
        let nonces = &rig.backend.control.pending_nonces;
        let id = SandboxId(uuid::Uuid::new_v4());
        nonces.write().await.insert(id, [7; 32]);
        let path = rig.tmp.path().join("v.sock_52000");
        let listener = UnixListener::bind(&path).unwrap();
        let task = tokio::spawn(run_control_accept_loop(
            listener,
            rig.backend.clone(),
            id,
            42,
        ));

        let silent = UnixStream::connect(&path).await.unwrap();
        let mut second = UnixStream::connect(&path).await.unwrap();
        // An empty frame: no hello, which is answered with an error.
        second.write_all(&0u32.to_be_bytes()).await.unwrap();
        let mut byte = [0u8; 1];
        let early = tokio::time::timeout(Duration::from_millis(300), second.read(&mut byte)).await;
        assert!(early.is_err(), "answered beside the first dial: {early:?}");
        drop(silent);
        let answered = tokio::time::timeout(Duration::from_secs(5), second.read(&mut byte));
        assert_eq!(answered.await.unwrap().unwrap(), 1, "its turn after it");

        nonces.write().await.remove(&id);
        let mut late = UnixStream::connect(&path).await.unwrap();
        let end = tokio::time::timeout(Duration::from_secs(5), late.read(&mut byte));
        let end = end.await.expect("dropped at once, with nothing sent");
        assert_eq!(end.unwrap(), 0);
        assert!(!task.is_finished(), "the mux stays open");
        task.abort();
    }

    /// future/0089 (T4): a FATAL accept fault ends the mux loop — and the
    /// exit is logged at WARN, above the daemon's `info` default. Pre-fix
    /// the exit was `debug!`, invisible in a default daemon run (the STOP
    /// condition "no accept-loop exit becomes silent"). The fault is
    /// injected with a connected socket pair posing as the listener
    /// (`accept(2)` ⇒ `EINVAL`); see `test_support::fatal_listener`.
    #[tokio::test]
    async fn inference_mux_ends_on_a_fatal_accept_fault_with_a_warn() {
        use std::io::Write as _;
        use tracing::instrument::WithSubscriber as _;
        let events = Arc::new(crate::test_support::SandboxEvents::for_tests_module(
            module_path!(),
        ));
        let (listener, mut peer) = crate::test_support::fatal_listener();
        let (sender, _receiver) = tokio::sync::mpsc::channel(8);
        let handle = InferenceChannelHandle::new(sender);
        let sandbox_id = SandboxId(uuid::Uuid::new_v4());
        let task = tokio::spawn(
            run_inference_accept_loop(listener, handle, sandbox_id, DataPorts::new(sandbox_id))
                .with_subscriber(events.clone()),
        );
        peer.write_all(b"x").unwrap();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("a fatal accept fault must end the loop")
            .unwrap();
        assert_eq!(
            events.snapshot(),
            [(tracing::Level::WARN, sandbox_id.to_string())],
            "the fatal exit must be logged at WARN, not below the daemon's default level"
        );
    }

    /// The control mux survives a shortage of descriptors before the guest's
    /// hello. The descriptors are gone BEFORE the loop starts, so it has no
    /// spare and its first accept meets `EMFILE`; a loop that ended there would
    /// leave the VM without its only door. One freed descriptor admits the peer
    /// that was queued, whose oversized length prefix is refused, and on the
    /// same listener a good hello then completes the handshake.
    #[tokio::test]
    async fn control_mux_recovers_descriptor_exhaustion_before_the_entrypoint_hello() {
        use std::io::Write as _;
        use tokio::io::AsyncReadExt as _;
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!(
                "skipping control mux descriptor exhaustion: needs nextest process isolation"
            );
            return;
        }
        let rig = backend_rig().await;
        let id = SandboxId(Uuid::new_v4());
        let nonce = [0x5au8; 32];
        let control = &rig.backend.control;
        control.pending_nonces.write().await.insert(id, nonce);
        rig.backend.attribution.register_vsock(42, id).await;
        let path = rig.tmp.path().join("v.sock_52000");
        let listener = UnixListener::bind(&path).unwrap();

        // Queued before the shortage: a synchronous connect does not yield.
        let mut queued = std::os::unix::net::UnixStream::connect(&path).unwrap();
        queued.write_all(&u32::MAX.to_be_bytes()).unwrap();
        queued.set_nonblocking(true).unwrap();
        let mut queued = UnixStream::from_std(queued).unwrap();

        let (mut hogs, restore) = crate::test_support::exhaust_descriptors();
        let task = tokio::spawn(run_control_accept_loop(
            listener,
            rig.backend.clone(),
            id,
            42,
        ));
        // Two backoffs' worth of `EMFILE` on the first accept.
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert!(
            !task.is_finished(),
            "EMFILE on the first accept must not end the control mux"
        );

        drop(hogs.pop().expect("at least one descriptor was consumed"));
        let mut byte = [0u8; 1];
        let read = tokio::time::timeout(Duration::from_secs(5), queued.read(&mut byte))
            .await
            .expect("the recovered mux reaches the queued peer");
        assert_eq!(read.unwrap(), 0, "the refused peer reads the end");
        assert!(control.pending_nonces.read().await.contains_key(&id));
        assert!(control.live_control_channels.read().await.is_empty());

        drop(hogs);
        drop(restore);
        let mut conn = Connection::connect(&path).await.unwrap();
        conn.send(&proxenos_proto::ipc::ClientFrame {
            request_id: 1,
            body: Some(
                proxenos_proto::ipc::client_frame::Body::SandboxControlHello(
                    proxenos_proto::ipc::SandboxControlHello {
                        sandbox_id_bytes: id.0.as_bytes().to_vec(),
                        nonce: nonce.to_vec(),
                    },
                ),
            ),
        })
        .await
        .unwrap();
        let answer: proxenos_proto::ipc::ServerFrame =
            tokio::time::timeout(Duration::from_secs(5), conn.recv())
                .await
                .expect("the recovered mux answers the hello")
                .unwrap()
                .unwrap();
        assert!(
            matches!(
                answer.body,
                Some(proxenos_proto::ipc::server_frame::Body::SandboxControlReady(_))
            ),
            "{:?}",
            answer.body
        );
        tokio::time::timeout(Duration::from_secs(5), async {
            while !control.live_control_channels.read().await.contains_key(&id) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the handshake installs the control channel");
        task.abort();
    }

    /// The per-VM egress mux survives a shortage of descriptors: the spare
    /// admits the first queued peer, the second waits, one freed descriptor
    /// admits it, and a fresh peer is served afterwards. Every admitted peer
    /// gets the proxy's own answer, so none was dropped with the listener.
    #[tokio::test]
    async fn egress_mux_recovers_descriptor_exhaustion_and_serves_the_queued_peer() {
        use std::io::Write as _;
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping egress mux descriptor exhaustion: needs nextest process isolation");
            return;
        }
        let rig = backend_rig_with(true, None, |audit| audit).await;
        let egress = rig.backend.egress.clone().unwrap();
        let id = SandboxId(Uuid::new_v4());
        egress
            .register_sandbox_policy(
                id,
                ssh_to_github(),
                crate::EgressCapabilities {
                    network_policy: Some(rig.pass.capability_id()),
                    ssh_dial: None,
                },
                rig.user,
                rig.session,
                None,
                crate::egress::EgressNotice::slot().0,
            )
            .await;
        let path = rig.tmp.path().join("v.sock_52001");
        let listener = UnixListener::bind(&path).unwrap();
        let task = tokio::spawn(run_egress_accept_loop(
            listener,
            egress,
            id,
            DataPorts::new(id),
        ));
        tokio::task::yield_now().await;

        // The relay's greeting, then one CONNECT to a host outside the policy.
        let request = "CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n";
        let mut dial = b"\0\x11proxenos-pieces/1".to_vec();
        dial.extend((request.len() as u16).to_be_bytes());
        dial.extend(request.as_bytes());
        let connect = || {
            let mut peer = std::os::unix::net::UnixStream::connect(&path).unwrap();
            peer.write_all(&dial).unwrap();
            peer.set_nonblocking(true).unwrap();
            UnixStream::from_std(peer).unwrap()
        };
        async fn refused_by_the_proxy(mut peer: UnixStream, what: &str) {
            use tokio::io::AsyncReadExt as _;
            let mut answer = [0u8; 12];
            tokio::time::timeout(Duration::from_secs(5), peer.read_exact(&mut answer))
                .await
                .expect(what)
                .expect(what);
            assert_eq!(&answer, b"HTTP/1.1 403", "{what}");
        }

        let first = connect();
        let mut second = connect();
        let (mut hogs, restore) = crate::test_support::exhaust_descriptors();
        refused_by_the_proxy(first, "the spare admits the first queued peer").await;
        let mut byte = [0u8; 1];
        let early = tokio::time::timeout(
            Duration::from_millis(250),
            tokio::io::AsyncReadExt::read(&mut second, &mut byte),
        )
        .await;
        drop(hogs.pop().expect("at least one descriptor was consumed"));
        assert!(!task.is_finished(), "EMFILE must not end the egress mux");
        // The first peer's end may have freed the descriptor for the second one.
        match early {
            Err(_) => {
                refused_by_the_proxy(second, "a free descriptor admits the second peer").await;
            }
            Ok(read) => assert_eq!((read.unwrap(), byte), (1, *b"H"), "answered, not dropped"),
        }
        drop(hogs);
        drop(restore);
        refused_by_the_proxy(connect(), "a fresh peer is served after recovery").await;
        assert!(!task.is_finished());
        task.abort();
    }

    /// A FATAL accept fault ends the per-VM egress mux, and the exit is a WARN
    /// (`test_support::fatal_listener`).
    #[tokio::test]
    async fn egress_mux_ends_on_a_fatal_accept_fault_with_a_warn() {
        use std::io::Write as _;
        use tracing::instrument::WithSubscriber as _;
        let rig = backend_rig_with(true, None, |audit| audit).await;
        let events = Arc::new(crate::test_support::SandboxEvents::for_tests_module(
            module_path!(),
        ));
        let (listener, mut peer) = crate::test_support::fatal_listener();
        let id = SandboxId(Uuid::new_v4());
        let task = tokio::spawn(
            run_egress_accept_loop(
                listener,
                rig.backend.egress.clone().unwrap(),
                id,
                DataPorts::new(id),
            )
            .with_subscriber(events.clone()),
        );
        peer.write_all(b"x").unwrap();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("a fatal accept fault must end the loop")
            .unwrap();
        assert_eq!(
            events.snapshot(),
            [(tracing::Level::WARN, id.to_string())],
            "the fatal exit must be logged at WARN, not below the daemon's default level"
        );
    }

    #[test]
    fn handle_format_parse_round_trip() {
        let h = FcHandle {
            pid: 12345,
            starttime: 987654321,
        };
        assert_eq!(h.format(), "fc_12345_987654321");
        assert_eq!(FcHandle::parse(&h.format()), Some(h));
    }

    #[test]
    fn handle_parse_rejects_foreign_shapes() {
        for bad in ["", "fc_", "fc_12", "fc_x_1", "fc_1_y", "vm_3", "uvm_abc"] {
            assert_eq!(FcHandle::parse(bad), None, "{bad:?} must not parse");
        }
    }

    #[test]
    fn read_proc_starttime_of_self_is_stable_and_nonzero() {
        let pid = std::process::id() as i32;
        let a = read_proc_starttime(pid).expect("own /proc stat readable");
        let b = read_proc_starttime(pid).expect("own /proc stat readable");
        assert_eq!(a, b, "starttime is fixed for a process's lifetime");
        assert!(a > 0);
    }

    #[test]
    fn read_proc_starttime_of_dead_pid_is_none() {
        // PID 0 is the kernel's; /proc/0/stat does not exist.
        assert_eq!(read_proc_starttime(0), None);
    }

    /// R16 (repo-correctness hardening): reconcile signals a surviving
    /// VMM's process group through `killpg_if_identity_matches`, which
    /// refuses a handle whose `/proc` start-time no longer matches: by
    /// then the PID may have been reaped and reused by an unrelated
    /// process-group leader. (`destroy` used it too until
    /// owed/release-readiness/t11/01 moved it to a pidfd.)
    ///
    /// Both arms are driven against a real child in its OWN process
    /// group, so the stale arm proves no signal was delivered (the
    /// child is still alive) and the fresh arm proves the primitive
    /// still works. Deliberately not the test process itself — a
    /// pre-fix splice would SIGKILL the runner.
    #[test]
    fn destroy_kill_refuses_a_stale_handle_and_still_kills_a_live_one() {
        use std::os::unix::process::CommandExt;

        let spawn_group_leader = || {
            let mut cmd = std::process::Command::new("sleep");
            cmd.arg("30");
            cmd.process_group(0);
            cmd.spawn().expect("spawn sleep")
        };

        // Stale handle: right pid, wrong start-time (the recycled-PID
        // shape). Nothing may be signalled.
        let mut stale_child = spawn_group_leader();
        let stale_pid = stale_child.id() as i32;
        let real = read_proc_starttime(stale_pid).expect("child /proc stat readable");
        let stale = FcHandle {
            pid: stale_pid,
            starttime: real.wrapping_add(1),
        };
        assert!(
            !killpg_if_identity_matches(stale, SandboxId(Uuid::new_v4())).unwrap(),
            "a stale handle must not be signalled"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(
            PathBuf::from(format!("/proc/{stale_pid}")).exists(),
            "the process behind a stale handle must survive destroy"
        );
        let _ = stale_child.kill();
        let _ = stale_child.wait();

        // Fresh handle: the guard must not have disarmed the kill.
        let mut live_child = spawn_group_leader();
        let live_pid = live_child.id() as i32;
        let fresh = FcHandle {
            pid: live_pid,
            starttime: read_proc_starttime(live_pid).expect("child /proc stat readable"),
        };
        assert!(
            killpg_if_identity_matches(fresh, SandboxId(Uuid::new_v4())).unwrap(),
            "a matching handle must still be signalled"
        );
        let status = live_child.wait().expect("reap");
        assert!(!status.success(), "the live child was SIGKILLed");
    }

    #[test]
    fn identity_mismatch_never_matches_recycled_pid() {
        let pid = std::process::id() as i32;
        let real = read_proc_starttime(pid).unwrap();
        let stale = FcHandle {
            pid,
            starttime: real.wrapping_add(1),
        };
        assert!(!stale.identity_matches());
    }

    #[test]
    fn cpu_rounding_matches_the_avf_convention() {
        assert_eq!(FirecrackerBackend::cpu_count_and_effective(1), (1, 1000));
        assert_eq!(FirecrackerBackend::cpu_count_and_effective(1000), (1, 1000));
        assert_eq!(FirecrackerBackend::cpu_count_and_effective(1500), (2, 2000));
        assert_eq!(FirecrackerBackend::cpu_count_and_effective(0), (1, 1000));
    }

    #[test]
    fn mem_size_rounds_up_to_mib() {
        assert_eq!(FirecrackerBackend::mem_size_mib(1), 1);
        assert_eq!(FirecrackerBackend::mem_size_mib(128 * 1024 * 1024), 128);
        assert_eq!(FirecrackerBackend::mem_size_mib(128 * 1024 * 1024 + 1), 129);
    }

    /// gortyn/3.3 P3-30b: the in-guest landlock RW set names every path
    /// PID 1 writes — each tmpfs, each writable Bind's mountpoint, and
    /// (unconditionally, the tmpfs every VM sandbox gets) `/run/proxenos`
    /// where the agent socket is bound and the client files land; then
    /// `/tmp`, this tier's own tmpfs, unless the spec mounted `/tmp`
    /// itself; RO is always exactly `/`. A vsock-channel directive
    /// contributes no path.
    #[test]
    fn landlock_env_tokens_table() {
        let spec = |mounts: Vec<Mount>| SandboxSpec {
            kind_requested: SandboxKindRequest::NativeVm,
            limits: crate::spec::ResourceLimits {
                memory_bytes: 128 * 1024 * 1024,
                cpu_millicores: 1000,
                pids_max: None,
                wall_time: std::time::Duration::from_secs(60),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mounts,
            env: Vec::new(),
            networking: NetworkingMode::None,
            wasm_module: None,
            wasi_features: crate::spec::WasiFeatures {
                preopened_dirs: Vec::new(),
                env_vars: Vec::new(),
                allow_wasi_threads: false,
                allow_network: false,
                daemon_host_functions: false,
            },
            label: "landlock-table".into(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
            name_hint: "landlock-table".into(),
        };
        let rw_of = |tokens: [String; 2]| -> Vec<String> {
            assert_eq!(tokens[0], "PROXENOS_LANDLOCK_RO_PATHS=/");
            tokens[1]
                .strip_prefix("PROXENOS_LANDLOCK_RW_PATHS=")
                .unwrap()
                .split(':')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        };
        let rows: Vec<(&str, Vec<Mount>, Vec<&str>)> = vec![
            (
                "no mounts: the run dir and /tmp",
                vec![],
                vec!["/run/proxenos", "/tmp"],
            ),
            (
                "the three channel directives add nothing",
                vec![
                    Mount::DaemonSocket,
                    Mount::InferenceSocket,
                    Mount::AgentSocket {
                        capability_id: Some(proxenos_types::CapabilityId(uuid::Uuid::nil())),
                        forward_target_device_uuid: None,
                        forward_capability_id: None,
                    },
                ],
                vec!["/run/proxenos", "/tmp"],
            ),
            (
                "a tmpfs and a writable Bind, in mount order, then the run dir",
                vec![
                    Mount::Tmpfs {
                        guest: PathBuf::from("/scratch"),
                        size_bytes: 1 << 20,
                    },
                    Mount::Bind {
                        host: PathBuf::from("/tmp/ws"),
                        guest: PathBuf::from("/workspace"),
                        readonly: false,
                    },
                ],
                vec!["/scratch", "/workspace", "/run/proxenos", "/tmp"],
            ),
            (
                "a spec tmpfs at /tmp names it once, in mount order",
                vec![Mount::Tmpfs {
                    guest: PathBuf::from("/tmp"),
                    size_bytes: 1 << 20,
                }],
                vec!["/tmp", "/run/proxenos"],
            ),
            (
                "a read-only Bind adds nothing: it stays under the RO /",
                vec![Mount::Bind {
                    host: PathBuf::from("/srv/w"),
                    guest: PathBuf::from("/workspace"),
                    readonly: true,
                }],
                vec!["/run/proxenos", "/tmp"],
            ),
            (
                "a mount under /tmp names only itself: no /tmp rule over it",
                vec![Mount::Bind {
                    host: PathBuf::from("/srv/w"),
                    guest: PathBuf::from("/tmp/w"),
                    readonly: false,
                }],
                vec!["/tmp/w", "/run/proxenos"],
            ),
        ];
        for (label, mounts, expected) in rows {
            assert_eq!(
                rw_of(super::super::cmdline::landlock_env_tokens(&spec(mounts))),
                expected,
                "{label}"
            );
        }
    }

    /// gortyn/3.3 P3-30b: `MAX_MUX_PORT` is what bounds the per-sandbox
    /// `sun_path` check, so it must be the TRUE maximum of every port this
    /// backend binds — today the agent mux (52007), above the 9p plane's
    /// ceiling (52006). A new port above it must move the constant.
    #[test]
    fn max_mux_port_is_the_true_maximum() {
        let bound = [
            FirecrackerBackend::CONTROL_PORT,
            FirecrackerBackend::EGRESS_PORT,
            FirecrackerBackend::INFERENCE_PORT,
            FirecrackerBackend::AGENT_PORT,
            super::super::fc_shares::P9_SHARE_PORT_BASE + super::super::fc_shares::MAX_P9_SHARES
                - 1,
        ];
        assert_eq!(
            FirecrackerBackend::MAX_MUX_PORT,
            bound.into_iter().max().unwrap()
        );
        assert_eq!(FirecrackerBackend::MAX_MUX_PORT, 52007);
        assert_eq!(FirecrackerBackend::AGENT_PORT, crate::agent::AGENT_PORT);
    }

    /// The floor's table, which `proxenos-doctor` also runs over the same
    /// `#[path]`-compiled rule.
    #[test]
    fn version_pin_accepts_the_line_and_refuses_others() {
        let table = include_str!("../../../../assets/firecracker-vmm/version-floor-cases.txt");
        let (mut accepted, mut refused) = (0, 0);
        for row in table
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let (verdict, line) = row.split_once('\t').expect("`verdict<TAB>line`");
            match verdict {
                "accept" => {
                    accepted += 1;
                    assert_eq!(version_line_matches_pin(line), Ok(()), "{line:?}");
                }
                "refuse" => {
                    refused += 1;
                    assert_eq!(
                        version_line_matches_pin(line),
                        Err(line.to_string()),
                        "{line:?}"
                    );
                }
                other => panic!("unknown verdict {other:?} in {row:?}"),
            }
        }
        assert!(accepted > 0 && refused > 0, "{accepted} / {refused}");
        assert_eq!(version_line_matches_pin(""), Err(String::new()));
        // Only the first line counts (upstream prints more after it).
        assert!(version_line_matches_pin("Firecracker v1.19.0\n\nmore").is_ok());
        assert_eq!(
            version_line_matches_pin("Firecracker v1.18.0\nFirecracker v1.19.0"),
            Err("Firecracker v1.18.0".to_string())
        );
    }
}
