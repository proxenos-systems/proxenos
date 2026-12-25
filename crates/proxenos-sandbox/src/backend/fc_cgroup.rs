// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-VMM cgroup placement for the Firecracker backend
//! (byzantion/8.4, PRD ledgers 9 + 14): the daemon cgroup-bounds the
//! VMM process so the supervisor can classify a host memory-ceiling
//! kill as `MemoryLimitExceeded` from `memory.events` — via a transient
//! scope of the user's systemd ([`super::systemd_scope`]). For the VMM proxd
//! only reads cgroup files and writes none. As root, which is unsupported
//! (ADR 0008), it places nothing.
//!
//! The cgroup is NOT the primary memory bound — Firecracker's
//! `mem_size_mib` caps guest RAM structurally — so failures BEFORE
//! placement is attempted DEGRADE (a WARN + no VM-OOM classification):
//! the hermetic CI lane has no session bus, and a host that ran
//! 8.1–8.3 sandboxes must keep running them. Once systemd has been asked for
//! the scope, failure is fatal: create kills/reaps the VMM and removes any
//! units that the failed operation may already have created. The kill
//! primitive stays `killpg` (ledger 8 rejected cgroup-scoped kills);
//! the removal here only stops the emptied scope and the slice.
//!
//! # The evidence lives in a per-VM SLICE, not the scope (future/0085)
//!
//! systemd garbage-collects an emptied transient scope within ~10 ms
//! of its last process exiting, and the kernel drops the `oom_kill`
//! notification that follows the `max` event inside its per-file
//! 10 ms notify throttle (`cgroup_file_notify`), so neither a sample
//! after `wait()` nor a watcher on the scope's `memory.events` can
//! reliably see the kill — measured on odin 2026-09-17 (kernel 7.1.12;
//! the probe record is in the gortyn-era kickoff for future/0085). What
//! does work: place the scope in its OWN transient slice
//! (`Slice=proxenos-vm-<id>.slice`, created implicitly by systemd).
//! cgroup v2 `memory.events` is hierarchical, so the slice's `oom_kill`
//! records the child scope's ceiling kill, and the slice is NOT
//! garbage-collected — it lives until the daemon stops it. The
//! supervisor therefore samples the SLICE ([`VmmCgroup::evidence_path`])
//! and the daemon stops the slice on every exit path
//! ([`VmmCgroup::remove_best_effort`]); at startup, reconcile stops
//! the slice of every surviving sandbox and every EMPTY per-VM slice of
//! this uid ([`stop_left_slices`]) — the ones whose supervisor never
//! reached its stop (a daemon shutdown or crash between the VMM's exit
//! and the stop; a test runtime dropped under a live supervisor).
//!
//! The slice is named with the sandbox UUID's 32-hex SIMPLE form:
//! systemd nests slices on hyphens (`a-b-c.slice` ⇒
//! `/a.slice/a-b.slice/a-b-c.slice`), so a hyphenated UUID would fan
//! out into five levels of throwaway parents.

use super::systemd_scope::{self, Bus, Scope, StartError, StopError};
use proxenos_types::SandboxId;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Placement creates the slice before its scope. Serialize that interval with
/// the uid-global sweep, including other daemons and test backends of this uid.
/// Keep the lock file: unlinking it would let two inodes protect the same tree.
fn lock_slice_lifecycle() -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;

    let uid = rustix::process::geteuid().as_raw();
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{uid}")));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(runtime.join(format!("proxenos-vm-{uid}.lock")))?;
    rustix::fs::flock(&file, rustix::fs::FlockOperation::LockExclusive)?;
    Ok(file)
}

/// Host-ceiling headroom above the guest RAM size (`mem_size_mib`):
/// covers the VMM's own footprint — Firecracker's ≲5 MiB VMM
/// overhead target, virtio/vsock queues + malloc slack, and the
/// memcg-charged guest page tables (~0.2% of mapped RAM ≈ 2 MiB/GiB;
/// 32 MiB covers guests to ~12 GiB with margin — revisit past that).
/// WITHOUT headroom a healthy IO-heavy guest would be host-killed at
/// exactly `memory_bytes`: the balloonless VMM's RSS is effectively
/// monotone and guest page cache (npm installs…) faults ~all guest
/// RAM. Host page cache for the RO rootdisk is clean/reclaimable
/// under `memory.max` pressure and needs no headroom.
pub(super) const VMM_MEMORY_OVERHEAD_BYTES: u64 = 32 * 1024 * 1024;

/// The VMM's scope unit name — `proxenos-vm-<32 hex>.scope`.
fn scope_unit_name(sandbox_id: SandboxId) -> String {
    format!("proxenos-vm-{}.scope", sandbox_id.0.simple())
}

/// The per-VM slice unit name — `proxenos-vm-<32 hex>.slice`, which
/// systemd realizes as `proxenos.slice/proxenos-vm.slice/<this>`.
pub(super) fn slice_unit_name(sandbox_id: SandboxId) -> String {
    format!("proxenos-vm-{}.slice", sandbox_id.0.simple())
}

/// The scope for the VMM `pid`: `proxenos-vm-<hex>.scope` under the per-VM
/// slice, with the VMM's ceiling and no swap.
fn vmm_scope(sandbox_id: SandboxId, pid: u32, memory_bytes: u64) -> Scope {
    Scope {
        unit: scope_unit_name(sandbox_id),
        slice: slice_unit_name(sandbox_id),
        description: format!("Proxenos micro-VM {sandbox_id}"),
        pid,
        memory_max: memory_bytes.saturating_add(VMM_MEMORY_OVERHEAD_BYTES),
        // No swap: otherwise host pressure can write the guest's RAM out to
        // host swap (the sandbox's memory on host storage; defense in depth
        // says it writes nothing outside itself), and a VMM over its ceiling
        // is swapped rather than killed, so the slice's `oom_kill` evidence
        // never fires (the live OOM arm turns swap off for exactly this).
        // Only where the host accounts swap per cgroup (see
        // `host_has_cgroup_swap_accounting`): elsewhere there is no file to
        // hold the limit, and the ceiling caps RAM only.
        no_swap: super::host_has_cgroup_swap_accounting(),
    }
}

/// Why this proxd places no VMM at all, if it does not.
fn no_placement(root: bool, booted: bool, cgroup_v2: bool) -> Option<&'static str> {
    if root {
        Some("proxd runs as root, which is unsupported: the VMM gets no memory ceiling")
    } else if !booted {
        Some("systemd is not booted; no user manager for the VMM scope")
    } else if !cgroup_v2 {
        // systemd would take the request, and its scope would have none of the
        // files that say whether the limits hold.
        Some(
            "the host does not run the unified cgroup v2 hierarchy: the VMM gets no memory ceiling",
        )
    } else {
        None
    }
}

fn no_placement_here() -> Option<&'static str> {
    no_placement(
        rustix::process::geteuid().is_root(),
        systemd_scope::booted(),
        super::host_posture::probe::cgroup_v2(),
    )
}

/// A placed per-VMM cgroup: whose it is (for the removal) + the
/// cgroup-v2 filesystem paths the supervisor reads from.
#[derive(Debug)]
pub(super) struct VmmCgroup {
    sandbox_id: SandboxId,
    /// The VMM's own cgroup, `/sys/fs/cgroup/…` — derived from
    /// `/proc/<pid>/cgroup` at placement time, while the pid is alive
    /// (tokio's `wait()` reaps on exit, and a reaped pid has no `/proc`
    /// entry to derive from).
    #[cfg_attr(not(test), expect(dead_code, reason = "only the tests read it"))]
    pub(super) fs_path: PathBuf,
    /// Where `memory.events` is sampled at exit: the slice directory (the
    /// parent of `fs_path`), which outlives the scope's GC.
    pub(super) evidence_path: PathBuf,
}

impl VmmCgroup {
    /// Stop the VM's units — see [`remove_units_best_effort`]. Blocking — call
    /// via `spawn_blocking`, and only AFTER the evidence read.
    pub(super) fn remove_best_effort(self) {
        remove_units_best_effort(self.sandbox_id);
    }
}

/// Stop the VM's scope, then its slice — best-effort. After a placement that
/// failed or panicked, both may exist: the caller kills and reaps the VMM
/// first. systemd garbage-collects the emptied scope itself; the slice it does
/// NOT, so a failed stop here is a leak until the next startup sweep and is
/// WARNed. Blocking — call via `spawn_blocking`.
pub(super) fn remove_units_best_effort(sandbox_id: SandboxId) {
    if let Err(error) = remove_units_with(sandbox_id, stops_over_a_new_bus) {
        tracing::warn!(%sandbox_id, %error,
            "vmm slice stop failed; the slice leaks until the next daemon start");
    }
}

/// A new connection, as the function that stops a unit over it.
fn stops_over_a_new_bus() -> Result<impl Fn(&str) -> Result<(), StopError>, String> {
    Bus::open().map(|bus| move |unit: &str| bus.stop_unit(unit))
}

/// The result is the slice's: the scope mostly is gone already.
fn remove_units_with<S: Fn(&str) -> Result<(), StopError>>(
    sandbox_id: SandboxId,
    open_bus: impl Fn() -> Result<S, String>,
) -> Result<(), StopError> {
    let slice = slice_unit_name(sandbox_id);
    let stop = open_bus().map_err(StopError::NoAnswer)?;
    if let Err(error) = stop(&scope_unit_name(sandbox_id)) {
        tracing::debug!(%sandbox_id, %error, "vmm scope stop failed (best-effort)");
        // The slice is the one that leaks: a connection that failed the scope
        // must not decide over it too.
        if matches!(error, StopError::NoAnswer(_)) {
            drop(stop);
            return open_bus().map_err(StopError::NoAnswer)?(&slice);
        }
    }
    stop(&slice)
}

#[derive(Debug, thiserror::Error)]
pub(super) enum PlacementError {
    /// Nothing was created: the VM runs on without the cgroup.
    #[error("{0}")]
    Unavailable(String),
    /// systemd was asked, so units may exist: the create fails, and the caller
    /// removes them ([`remove_units_best_effort`]).
    #[error("{0}")]
    Partial(String),
}

/// Stop the per-VM slices that an earlier daemon left behind: at startup, once
/// every surviving VMM was killed. Two kinds:
///
/// - the slice of each `surviving` sandbox, whose supervisor died with the
///   daemon: one that a row names, or one that only the record in its folder
///   names. Scoped to these on purpose: every rootless daemon of one uid shares
///   `proxenos-vm.slice`, so stopping every slice there would stop the live VMs
///   of a concurrently running daemon (the integration suites run many);
/// - every EMPTY slice under this uid's `proxenos-vm.slice`, whose row is no
///   longer active and whose supervisor never reached
///   [`VmmCgroup::remove_best_effort`] — a daemon shutdown or crash in the
///   window between the VMM's exit and the stop, or a test runtime dropped
///   under a live supervisor. "Empty" is "holds no `*.scope` directory",
///   checked while holding the same per-uid flock as placement. The
///   slice-before-scope interval cannot overlap this scan/stop. A placement
///   after unlock uses a fresh UUID, so a queued StopUnit cannot target its
///   slice; waiting for stop-job completion is unnecessary. The remaining
///   cross-daemon effect: a daemon whose VMM exited in the instant before this
///   sweep reads its evidence as `Unavailable` — legible, never a wrong reason.
///
/// The daemon's start waits for this, so a bus or a systemd that does not
/// answer is waited for once: there is one connection, and the first unanswered
/// stop is the last. What is left then stays for the next start.
///
/// One WARN per slice; returns how many were stopped. Blocking — call via
/// `spawn_blocking`.
pub(super) fn stop_left_slices(surviving: &[SandboxId]) -> usize {
    if no_placement_here().is_some() {
        return 0;
    }
    stop_left_slices_with(
        surviving,
        &user_vm_slice_root(),
        stops_over_a_new_bus,
        lock_slice_lifecycle,
    )
}

pub(super) fn stop_left_slices_with<S: Fn(&str) -> Result<(), StopError>>(
    surviving: &[SandboxId],
    root: &Path,
    open_bus: impl FnOnce() -> Result<S, String>,
    lock: impl FnOnce() -> std::io::Result<std::fs::File>,
) -> usize {
    if !root.exists() {
        return 0;
    }
    // Before the lock: a silent bus must not hold up every placement.
    let stop = match open_bus() {
        Ok(stop) => stop,
        Err(error) => {
            tracing::warn!(%error,
                "firecracker reconcile: per-VM slices left behind stay for the next start");
            return 0;
        }
    };
    let mut stopped = 0;
    // False once systemd did not answer.
    let mut stop_each = |slices: Vec<SandboxId>| {
        for (done, sandbox_id) in slices.iter().enumerate() {
            let slice = slice_unit_name(*sandbox_id);
            tracing::warn!(%sandbox_id, %slice,
                "firecracker reconcile: stopping a per-VM slice left behind");
            match stop(&slice) {
                Ok(()) => stopped += 1,
                Err(StopError::Refused(error)) => {
                    tracing::warn!(%slice, %error, "left vmm slice stop failed");
                }
                Err(StopError::NoAnswer(error)) => {
                    tracing::warn!(%error, left = slices.len() - done,
                        "firecracker reconcile: systemd does not answer; \
                         these per-VM slices, and any not yet looked at, stay for the next start");
                    return false;
                }
            }
        }
        true
    };
    let of_rows = surviving
        .iter()
        .copied()
        .filter(|id| root.join(slice_unit_name(*id)).exists())
        .collect();
    if stop_each(of_rows) {
        match lock() {
            Ok(_sweep_lock) => {
                // A row's slice may still be there: its stop is only accepted.
                let mut empty = empty_slices(root);
                empty.retain(|id| !surviving.contains(id));
                stop_each(empty);
            }
            Err(error) => {
                tracing::warn!(%error, "vmm slice sweep skipped: cannot lock placement");
            }
        }
    }
    stopped
}

/// The per-VM slices under `root` that hold no scope.
fn empty_slices(root: &Path) -> Vec<SandboxId> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            std::fs::read_dir(entry.path()).is_ok_and(|children| {
                !children
                    .flatten()
                    .any(|c| c.file_name().to_string_lossy().ends_with(".scope"))
            })
        })
        .filter_map(|entry| sandbox_id_of_slice(&entry.file_name().to_string_lossy()))
        .collect()
}

/// Inverse of [`slice_unit_name`]: the sandbox id a per-VM slice
/// directory name encodes, or `None` for anything else in the tree.
fn sandbox_id_of_slice(name: &str) -> Option<SandboxId> {
    let hex = name.strip_prefix("proxenos-vm-")?.strip_suffix(".slice")?;
    if hex.len() != 32 {
        return None;
    }
    uuid::Uuid::parse_str(hex).ok().map(SandboxId)
}

/// The cgroupfs directory of this uid's `proxenos-vm.slice` under the
/// user manager's delegated root (`user.slice/user-<uid>.slice/
/// user@<uid>.service`, the manager's own `ControlGroup` on a
/// standard host). Derived from the uid, not from the daemon's own
/// `/proc/self/cgroup`: a daemon launched from an SSH session sits in
/// `session-N.scope`, OUTSIDE the user manager's subtree.
fn user_vm_slice_root() -> PathBuf {
    let uid = rustix::process::geteuid().as_raw();
    let root = format!("/sys/fs/cgroup/user.slice/user-{uid}.slice/user@{uid}.service");
    PathBuf::from(root)
        .join("proxenos.slice")
        .join("proxenos-vm.slice")
}

/// How long systemd may take to have the VMM in its scope, limits included.
const PLACED_TIMEOUT: Duration = Duration::from_secs(5);
const PLACED_POLL: Duration = Duration::from_millis(20);

/// Place the spawned VMM `pid` in a fresh per-sandbox cgroup with
/// `memory.max = memory_bytes + VMM_MEMORY_OVERHEAD_BYTES` — ledger
/// 9's bound, ledger 14's observation point. Blocking (a request to systemd,
/// then a bounded poll) — call via `spawn_blocking`.
pub(super) fn place_vmm(
    sandbox_id: SandboxId,
    vmm_pid: i32,
    memory_bytes: u64,
) -> Result<VmmCgroup, PlacementError> {
    place_vmm_with(
        sandbox_id,
        vmm_pid,
        memory_bytes,
        Bus::open,
        Bus::start_scope,
    )
}

// Inject the connection and the request, not the placement verdict: a failed
// request can have already created a transient unit. Both the boundary and
// cleanup stay real.
pub(super) fn place_vmm_with(
    sandbox_id: SandboxId,
    vmm_pid: i32,
    memory_bytes: u64,
    open_bus: impl FnOnce() -> Result<Bus, String>,
    start_scope: impl FnOnce(Bus, &Scope) -> Result<(), StartError>,
) -> Result<VmmCgroup, PlacementError> {
    if let Some(why) = no_placement_here() {
        return Err(PlacementError::Unavailable(why.into()));
    }
    let pid = u32::try_from(vmm_pid)
        .map_err(|_| PlacementError::Unavailable(format!("vmm pid {vmm_pid} is not a pid")))?;
    let scope = vmm_scope(sandbox_id, pid, memory_bytes);
    // Before the lock: a silent bus must not hold up this user's other
    // placements.
    let bus = open_bus().map_err(PlacementError::Unavailable)?;
    // Held until the scope is there. Lock failure is pre-placement
    // degradation: return BEFORE systemd is asked, never proceed unlocked and
    // reopen the sweep race under an I/O fault.
    let _placement_lock = lock_slice_lifecycle()
        .map_err(|e| PlacementError::Unavailable(format!("lock vmm slice placement: {e}")))?;
    start_scope(bus, &scope).map_err(|error| match error {
        StartError::NotAsked(detail) => PlacementError::Unavailable(detail),
        StartError::Asked(detail) => PlacementError::Partial(detail),
    })?;
    let fs_path = wait_until_placed(&scope, vmm_pid).map_err(|detail| {
        let note =
            super::presumed_swap_note(scope.no_swap, super::host_has_cgroup_swap_accounting());
        PlacementError::Partial(format!("{detail}{note}"))
    })?;
    // The scope MUST sit directly in its slice, or the sample at exit reads
    // some other unit's counters: check the parent's name rather than trust
    // the request.
    let evidence_path = match fs_path.parent() {
        Some(slice) if slice.file_name().is_some_and(|n| n == scope.slice.as_str()) => {
            slice.to_path_buf()
        }
        _ => {
            return Err(PlacementError::Partial(format!(
                "vmm scope {} is not inside its slice {}",
                fs_path.display(),
                scope.slice
            )));
        }
    };
    Ok(VmmCgroup {
        sandbox_id,
        fs_path,
        evidence_path,
    })
}

/// Wait until the VMM is in `scope` and the scope's limits hold, and return
/// the scope's directory. systemd only accepts the request; it moves the process
/// later, and it leaves a limit out without an error when the controller is
/// missing. A VMM without its ceiling must not run on as if it had one.
fn wait_until_placed(scope: &Scope, vmm_pid: i32) -> Result<PathBuf, String> {
    let deadline = Instant::now() + PLACED_TIMEOUT;
    loop {
        // A VMM that is gone will not be placed: do not wait it out, the lock is
        // held. Until it is reaped a dead one still has its `/proc` entry.
        let cgroup = match super::cgroup_fs_path_for_pid(vmm_pid) {
            Some(cgroup) if !has_exited(vmm_pid) => cgroup,
            _ => return Err("the VMM is gone".into()),
        };
        let Some(missing) =
            missing_from_placement(scope, &cgroup, |path| std::fs::read_to_string(path).ok())
        else {
            return Ok(cgroup);
        };
        if Instant::now() >= deadline {
            return Err(format!(
                "the VMM was not placed within {} s: {missing}",
                PLACED_TIMEOUT.as_secs()
            ));
        }
        std::thread::sleep(PLACED_POLL);
    }
}

/// True once our child `pid` has ended. It stays unreaped.
fn has_exited(pid: i32) -> bool {
    use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    Pid::from_raw(pid).is_none_or(|pid| !matches!(waitid(WaitId::Pid(pid), options), Ok(None)))
}

/// What is still missing before the VMM counts as placed; `None` when nothing
/// is. The two limits are compared as whole texts: systemd rounds the number to
/// pages, so only "no limit" is told from a limit.
fn missing_from_placement(
    scope: &Scope,
    cgroup: &Path,
    read: impl Fn(&Path) -> Option<String>,
) -> Option<String> {
    if cgroup.file_name().is_none_or(|n| n != scope.unit.as_str()) {
        return Some(format!("it is still in {}", cgroup.display()));
    }
    let limit = |file: &str| read(&cgroup.join(file)).map(|text| text.trim().to_owned());
    match limit("memory.max").as_deref() {
        None => return Some("its scope has no memory.max".into()),
        Some("max") => return Some("its scope has no memory ceiling".into()),
        Some(_) => {}
    }
    if scope.no_swap && limit("memory.swap.max").as_deref() != Some("0") {
        return Some("its scope may swap".into());
    }
    None
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::backend::oom_evidence::read_oom_kill_count;

    fn id() -> SandboxId {
        SandboxId(uuid::Uuid::new_v4())
    }

    /// A placed cgroup whose count is read under `evidence_path`. Its units do
    /// not exist, so stopping them does nothing.
    pub(in crate::backend) fn placed_at(evidence_path: PathBuf) -> VmmCgroup {
        VmmCgroup {
            sandbox_id: id(),
            fs_path: evidence_path.join("no.scope"),
            evidence_path,
        }
    }

    /// T7 (future/0085): the request puts the scope in a per-VM slice
    /// named with the UUID's hyphen-free form.
    #[test]
    fn vmm_cgroup_spec_places_rootless_vmm_in_a_per_vm_slice() {
        let sandbox_id = id();
        let hex = sandbox_id.0.simple().to_string();
        assert_eq!(hex.len(), 32);
        assert!(!hex.contains('-'));

        let scope = vmm_scope(sandbox_id, 7, 64 * 1024 * 1024);
        assert_eq!(scope.unit, format!("proxenos-vm-{hex}.scope"));
        assert_eq!(
            scope.slice,
            format!("proxenos-vm-{hex}.slice"),
            "the slice must be the hyphen-free form: systemd nests slices on hyphens"
        );
        assert_eq!(scope.slice, slice_unit_name(sandbox_id));
        assert_eq!(scope.pid, 7);
        assert_eq!(scope.memory_max, 96 * 1024 * 1024);
    }

    #[test]
    fn a_proxd_that_cannot_place_a_vmm_says_why() {
        for (root, booted, cgroup_v2, why) in [
            (false, true, true, None),
            (
                false,
                true,
                false,
                Some("the host does not run the unified"),
            ),
            (false, false, true, Some("systemd is not booted")),
            (true, true, true, Some("proxd runs as root")),
            (true, false, false, Some("proxd runs as root")),
        ] {
            let got = no_placement(root, booted, cgroup_v2);
            assert_eq!(got.is_some(), why.is_some(), "{root} {booted} {cgroup_v2}");
            assert!(got.unwrap_or("").starts_with(why.unwrap_or("")), "{got:?}");
        }
    }

    /// The VMM counts as placed only in its own scope and under its limits.
    #[test]
    fn a_vmm_is_placed_only_once_its_limits_hold() {
        let sandbox_id = id();
        let unit = scope_unit_name(sandbox_id);
        let own = PathBuf::from("/sys/fs/cgroup/a.slice").join(&unit);
        let other = PathBuf::from("/sys/fs/cgroup/session-3.scope");
        let bounded = Some("100663296\n");
        let cases = [
            // no_swap, cgroup, memory.max, memory.swap.max, what is missing
            (true, &own, bounded, Some("0\n"), None),
            (false, &own, bounded, None, None),
            (false, &own, bounded, Some("max\n"), None),
            (true, &other, bounded, Some("0\n"), Some("session-3.scope")),
            (true, &own, None, Some("0\n"), Some("memory.max")),
            (true, &own, Some("max\n"), Some("0\n"), Some("ceiling")),
            (true, &own, bounded, Some("max\n"), Some("swap")),
            (true, &own, bounded, None, Some("swap")),
        ];
        for (no_swap, cgroup, memory_max, swap_max, missing) in cases {
            let scope = Scope {
                no_swap,
                ..vmm_scope(sandbox_id, 7, 64 * 1024 * 1024)
            };
            let got = missing_from_placement(&scope, cgroup, |path| {
                match path.file_name().and_then(|n| n.to_str()) {
                    Some("memory.max") => memory_max.map(str::to_owned),
                    Some("memory.swap.max") => swap_max.map(str::to_owned),
                    other => panic!("read {other:?}"),
                }
            });
            match missing {
                None => assert_eq!(got, None, "{no_swap} {memory_max:?} {swap_max:?}"),
                Some(part) => assert!(
                    got.as_deref().is_some_and(|g| g.contains(part)),
                    "{part}: {got:?}"
                ),
            }
        }
    }

    fn wait_until(what: &str, budget: Duration, mut done: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + budget;
        while Instant::now() < deadline {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        eprintln!("timed out waiting for {what}");
        done()
    }

    /// T9 (future/0085): the mechanism, end to end, against the real
    /// user manager and no KVM — a placed child is ceiling-killed, its
    /// scope is garbage-collected, and the SLICE still reports the
    /// `oom_kill`; `remove_best_effort` then stops the slice.
    ///
    /// Discriminates: with `evidence_path = fs_path` (the pre-fix
    /// sample point) the read after GC fails; with the slice stop
    /// removed, the slice directory survives `remove_best_effort`.
    ///
    /// Self-skips (loudly) where it cannot run: root, an un-booted
    /// systemd, or no session bus (the hermetic CI lane) — the odin
    /// run is the recorded proof (commit body).
    /// True (and says why) where the user-manager tests cannot run:
    /// root, an un-booted systemd, or no session bus (the hermetic CI
    /// lane). The odin runs are the recorded proof (commit body).
    pub(in crate::backend) fn rootless_gate_skips() -> bool {
        if no_placement_here().is_some() {
            eprintln!("skipped: needs a rootless, systemd-booted host with cgroup v2");
            return true;
        }
        let has_bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
            || std::env::var_os("XDG_RUNTIME_DIR")
                .map(|d| PathBuf::from(d).join("bus").exists())
                .unwrap_or(false);
        if !has_bus {
            eprintln!("skipped: no session bus for the user manager");
            return true;
        }
        false
    }

    /// Two separately opened flock descriptors contend even in one process,
    /// exactly as separate daemons do. Exercise both production call sites:
    /// placement must wait before creating a slice, and sweep before scanning it.
    #[test]
    fn slice_lifecycle_lock_serializes_placement_and_sweep() {
        if rootless_gate_skips() {
            return;
        }
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        let sandbox_id = id();
        let lock = lock_slice_lifecycle().unwrap();
        let (started, ready) = std::sync::mpsc::channel();
        let placement = std::thread::spawn(move || {
            started.send(()).unwrap();
            place_vmm(sandbox_id, pid, 64 * 1024 * 1024)
        });
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let placement_blocked = !placement.is_finished();
        let slice_not_created = !user_vm_slice_root()
            .join(slice_unit_name(sandbox_id))
            .exists();
        drop(lock);
        let placed = placement.join().unwrap();
        // Always reap before an assertion, including the spliced failure runs.
        let _ = child.kill();
        child.wait().unwrap();
        let cg = placed.expect("placement completes after unlock");
        assert!(wait_until("scope GC", Duration::from_secs(5), || !cg
            .fs_path
            .exists()));
        let slice = cg.evidence_path.clone();
        drop(cg); // Leave an empty slice for the production sweep.

        let lock = lock_slice_lifecycle().unwrap();
        let (started, ready) = std::sync::mpsc::channel();
        let sweep = std::thread::spawn(move || {
            started.send(()).unwrap();
            stop_left_slices(&[])
        });
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let sweep_blocked = !sweep.is_finished();
        let slice_retained = slice.exists();
        drop(lock);
        let stopped = sweep.join().unwrap();
        assert!(wait_until("slice stop", Duration::from_secs(5), || !slice.exists()));
        assert!(
            placement_blocked && slice_not_created,
            "placement must hold the uid lock before add_task"
        );
        assert!(
            sweep_blocked && slice_retained,
            "sweep must hold the uid lock through scan and StopUnit"
        );
        assert!(stopped >= 1);
    }

    /// The other half of the lock's rule: while one placement waits for the bus,
    /// nobody else of this uid waits for it.
    #[test]
    fn the_bus_is_opened_before_the_placement_lock_is_taken() {
        if rootless_gate_skips() {
            return;
        }
        let lock = lock_slice_lifecycle().unwrap();
        let (opened, opening) = std::sync::mpsc::channel();
        let placement = std::thread::spawn(move || {
            let silent = || {
                opened.send(()).unwrap();
                Err("a silent bus".to_owned())
            };
            place_vmm_with(id(), 1, 64 * 1024 * 1024, silent, |_, _| {
                panic!("systemd was asked without a bus")
            })
        });
        let opening = opening.recv_timeout(Duration::from_secs(5));
        drop(lock);
        let placed = placement.join().unwrap();
        assert!(opening.is_ok(), "the bus was opened under the lock");
        assert!(
            matches!(&placed, Err(PlacementError::Unavailable(detail)) if detail == "a silent bus"),
            "{placed:?}"
        );
    }

    #[test]
    fn rootless_slice_keeps_oom_evidence_after_scope_gc_and_stops_on_remove() {
        if rootless_gate_skips() {
            return;
        }

        // A child that allocates 64 MiB after a beat (long enough for
        // placement + the ceiling to land): `dd` fills a 64 MiB block
        // buffer, so its RSS crosses the ~32 MiB ceiling.
        let mut child = std::process::Command::new("sh")
            .args([
                "-c",
                "sleep 1; exec dd if=/dev/zero of=/dev/null bs=64M count=1 status=none",
            ])
            .spawn()
            .expect("spawn the allocator");
        let pid = child.id() as i32;
        let sandbox_id = id();

        let cg = match place_vmm(sandbox_id, pid, 1) {
            Ok(cg) => cg,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("place_vmm: {e}");
            }
        };
        assert_eq!(
            cg.evidence_path,
            cg.fs_path.parent().unwrap(),
            "rootless evidence is the slice, the scope's parent"
        );
        assert_eq!(
            cg.evidence_path.file_name().unwrap(),
            slice_unit_name(sandbox_id).as_str()
        );
        // As the live tier does: no swap, or the allocation is absorbed
        // instead of killed. The scope is user-owned (Delegate).
        std::fs::write(cg.fs_path.join("memory.swap.max"), "0").expect("memory.swap.max");

        let status = child.wait().expect("wait the allocator");
        assert!(
            !status.success(),
            "the allocator must be ceiling-killed, got {status}"
        );
        // The scope is garbage-collected once empty — the race the
        // slice exists to win. Wait for it so the read below is
        // provably from the slice.
        let scope_gone = wait_until("scope GC", Duration::from_secs(5), || !cg.fs_path.exists());
        assert!(scope_gone, "systemd did not GC the emptied scope");

        let count = read_oom_kill_count(&cg.evidence_path)
            .expect("the slice's memory.events is readable after the scope's GC");
        assert!(count >= 1, "the slice must record the scope's oom_kill");

        let slice_dir = cg.evidence_path.clone();
        cg.remove_best_effort();
        let slice_gone = wait_until("slice stop", Duration::from_secs(5), || !slice_dir.exists());
        assert!(slice_gone, "remove_best_effort must stop the slice");

        // The startup sweep on an already-stopped slice is a no-op.
        stop_left_slices(&[sandbox_id]);
        assert!(!slice_dir.exists());
    }

    /// T12 (future/0085): the startup sweep stops a per-VM slice that
    /// lost its supervisor (empty: its scope is gone) and leaves a live
    /// VM's slice — and the VM — alone. Same gates as T9.
    ///
    /// Discriminates: with the check for a scope removed, the live
    /// child's slice is stopped and the child dies; with the stop
    /// removed, the leaked slice survives the sweep.
    #[test]
    fn startup_sweep_stops_only_empty_per_vm_slices() {
        if rootless_gate_skips() {
            return;
        }
        // The live VM: a child that stays.
        let mut live = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("spawn the live stand-in");
        let live_id = id();
        let live_cg = match place_vmm(live_id, live.id() as i32, 64 * 1024 * 1024) {
            Ok(cg) => cg,
            Err(e) => {
                let _ = live.kill();
                let _ = live.wait();
                panic!("place_vmm(live): {e}");
            }
        };
        // The leaked slice: a child that exits, whose `VmmCgroup` is
        // dropped without `remove_best_effort` (no `Drop` stops
        // anything — exactly the dropped-supervisor shape).
        let mut gone = std::process::Command::new("sh")
            .args(["-c", "sleep 0.5"])
            .spawn()
            .expect("spawn the exiting stand-in");
        let gone_id = id();
        let gone_cg = match place_vmm(gone_id, gone.id() as i32, 64 * 1024 * 1024) {
            Ok(cg) => cg,
            Err(e) => {
                let _ = live.kill();
                let _ = live.wait();
                let _ = gone.wait();
                live_cg.remove_best_effort();
                panic!("place_vmm(gone): {e}");
            }
        };
        let gone_slice = gone_cg.evidence_path.clone();
        let gone_scope = gone_cg.fs_path.clone();
        drop(gone_cg);
        gone.wait().expect("wait the exiting stand-in");
        assert!(
            wait_until("scope GC", Duration::from_secs(5), || !gone_scope.exists()),
            "systemd did not GC the emptied scope"
        );
        assert!(
            gone_slice.exists(),
            "the leaked slice must outlive its scope"
        );

        let stopped = stop_left_slices(&[]);

        assert!(stopped >= 1, "the sweep must count the leaked slice");
        assert!(
            wait_until("leaked slice stop", Duration::from_secs(5), || !gone_slice
                .exists()),
            "the sweep must stop the leaked (empty) slice"
        );
        // A stop is a systemd JOB that lands after `StopUnit` returns:
        // give a wrongly queued stop of the live slice time to land
        // before asserting that it did not (a `sleep` dies on the
        // scope's SIGTERM within milliseconds).
        std::thread::sleep(Duration::from_secs(1));
        assert!(
            live_cg.evidence_path.exists(),
            "the sweep must not stop a live VM's slice"
        );
        assert!(
            live.try_wait().expect("try_wait").is_none(),
            "the sweep must not kill a live VM"
        );

        let _ = live.kill();
        let _ = live.wait();
        let live_slice = live_cg.evidence_path.clone();
        live_cg.remove_best_effort();
        assert!(wait_until(
            "live slice stop",
            Duration::from_secs(5),
            || { !live_slice.exists() }
        ));
    }

    /// How a stand-in for systemd takes one stop.
    #[derive(Clone, Copy, Debug)]
    pub(in crate::backend) enum Answer {
        Stops,
        Refuses,
        Silent,
    }

    impl Answer {
        pub(in crate::backend) fn result(self) -> Result<(), StopError> {
            match self {
                Self::Stops => Ok(()),
                Self::Refuses => Err(StopError::Refused("no".into())),
                Self::Silent => Err(StopError::NoAnswer("no answer in time".into())),
            }
        }
    }

    /// The daemon's start waits for the stops. A systemd that refuses one is
    /// asked for the next; after a bus or a systemd that does not answer, nothing
    /// is asked again, and the placement lock is not even taken.
    #[test]
    fn a_systemd_that_does_not_answer_ends_the_stops_at_startup() {
        use Answer::{Refuses, Silent, Stops};
        let dir = tempfile::tempdir().unwrap();
        let slice = |id| dir.path().join(slice_unit_name(id));
        let (rows, empty, live, gone) = ([id(), id()], [id(), id()], id(), id());
        for id in rows.iter().chain(&empty) {
            std::fs::create_dir(slice(*id)).unwrap();
        }
        // A row's own slice is stopped also while its scope is still there, and
        // the other row's, empty already, is stopped once.
        for id in [rows[0], live] {
            std::fs::create_dir_all(slice(id).join(scope_unit_name(id))).unwrap();
        }
        std::fs::create_dir(dir.path().join("proxenos-vm-other.slice")).unwrap();
        let surviving = [rows[0], gone, rows[1]];

        // What the bus answers, None: it does not; then the units asked for, how
        // many were stopped, and whether the lock was taken.
        let cases: [(Option<[Answer; 4]>, usize, usize, bool); 7] = [
            (Some([Stops, Stops, Stops, Stops]), 4, 4, true),
            (Some([Refuses, Stops, Refuses, Stops]), 4, 2, true),
            (Some([Silent, Stops, Stops, Stops]), 1, 0, false),
            (Some([Stops, Silent, Stops, Stops]), 2, 1, false),
            (Some([Stops, Stops, Silent, Stops]), 3, 2, true),
            (Some([Refuses, Stops, Stops, Silent]), 4, 2, true),
            (None, 0, 0, false),
        ];
        for (answers, asked, stopped, locked) in cases {
            let units = std::cell::RefCell::new(Vec::new());
            let lock_taken = std::cell::Cell::new(false);
            let got = stop_left_slices_with(
                &surviving,
                dir.path(),
                || {
                    let answers = answers.ok_or("a silent bus")?;
                    let units = &units;
                    Ok(move |unit: &str| {
                        units.borrow_mut().push(unit.to_owned());
                        let answer = answers.get(units.borrow().len() - 1);
                        answer.copied().unwrap_or(Stops).result()
                    })
                },
                || {
                    lock_taken.set(true);
                    tempfile::tempfile()
                },
            );
            let units = units.into_inner();
            assert_eq!(units.len(), asked, "{answers:?}: {units:?}");
            assert_eq!(got, stopped, "{answers:?}");
            assert_eq!(lock_taken.get(), locked, "{answers:?}");
            for (at, unit) in units.iter().enumerate() {
                match rows.get(at) {
                    Some(row) => assert_eq!(*unit, slice_unit_name(*row), "{answers:?}"),
                    None => assert!(
                        empty.iter().any(|id| *unit == slice_unit_name(*id))
                            && !units[..at].contains(unit),
                        "{answers:?}: {units:?}"
                    ),
                }
            }
        }
    }

    /// The slice leaks if it is not stopped, the scope does not: what the scope's
    /// stop did to a connection does not decide over the slice's.
    #[test]
    fn a_slice_gets_a_new_connection_after_an_unanswered_scope_stop() {
        use Answer::{Refuses, Silent, Stops};
        for (scope, connections) in [(Stops, 1), (Refuses, 1), (Silent, 2)] {
            let opened = std::cell::Cell::new(0);
            let asked = std::cell::RefCell::new(Vec::new());
            let sandbox_id = id();
            let removed = remove_units_with(sandbox_id, || {
                opened.set(opened.get() + 1);
                let (on, asked) = (opened.get(), &asked);
                Ok(move |unit: &str| {
                    asked.borrow_mut().push((on, unit.to_owned()));
                    let answer = if unit.ends_with(".scope") {
                        scope
                    } else {
                        Stops
                    };
                    answer.result()
                })
            });
            assert_eq!(removed, Ok(()), "{scope:?}");
            assert_eq!(
                asked.into_inner(),
                [
                    (1, scope_unit_name(sandbox_id)),
                    (connections, slice_unit_name(sandbox_id)),
                ],
                "{scope:?}"
            );
            assert_eq!(opened.get(), connections, "{scope:?}");
        }
        let without_a_bus = remove_units_with(id(), || {
            Err::<fn(&str) -> Result<(), StopError>, _>("a silent bus".to_owned())
        });
        assert_eq!(
            without_a_bus,
            Err(StopError::NoAnswer("a silent bus".into()))
        );
    }

    /// Right after the placement, before the caller does anything more, the
    /// stand-in is under its ceiling and cannot swap; and proxd holds no more
    /// sockets than before, also after the removal.
    #[test]
    fn a_placed_vmm_is_bounded_at_once_and_leaves_no_socket_open() {
        if rootless_gate_skips() {
            return;
        }
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping the socket count: needs nextest process isolation");
            return;
        }
        let sockets = || {
            std::fs::read_dir("/proc/self/fd")
                .unwrap()
                .flatten()
                .filter_map(|fd| std::fs::read_link(fd.path()).ok())
                .filter(|target| target.to_string_lossy().starts_with("socket:"))
                .count()
        };
        let before = sockets();
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let sandbox_id = id();
        let placed = place_vmm(sandbox_id, child.id() as i32, 64 * 1024 * 1024);
        let limit = |file: &str| {
            placed.as_ref().ok().map(|cg| {
                std::fs::read_to_string(cg.fs_path.join(file))
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            })
        };
        let (memory_max, swap_max) = (limit("memory.max"), limit("memory.swap.max"));
        let while_placed = sockets();
        // Always reap and remove before an assertion, including the spliced
        // failure runs.
        let _ = child.kill();
        child.wait().unwrap();
        remove_units_best_effort(sandbox_id);
        placed.expect("place_vmm");

        assert_eq!(memory_max.as_deref(), Some("100663296"));
        if crate::backend::host_has_cgroup_swap_accounting() {
            assert_eq!(swap_max.as_deref(), Some("0"));
        }
        assert_eq!(while_placed, before, "the placement left a socket open");
        assert_eq!(sockets(), before, "the removal left a socket open");
    }

    /// The caller has not reaped its VMM yet, so a dead one still has a
    /// `/proc` entry. The wait ends for it, and does not run out.
    #[test]
    fn a_vmm_that_died_ends_the_wait() {
        if rootless_gate_skips() {
            return;
        }
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id() as i32;
        assert!(wait_until("exit", Duration::from_secs(5), || has_exited(
            pid
        )));
        // systemd is not asked: only the wait is under test.
        let placed = place_vmm_with(id(), pid, 64 * 1024 * 1024, Bus::open, |_, _| Ok(()));
        let proc_entry = Path::new(&format!("/proc/{pid}")).exists();
        child.wait().unwrap();
        assert!(proc_entry, "the stand-in must still be unreaped");
        assert!(
            matches!(&placed, Err(PlacementError::Partial(detail)) if detail == "the VMM is gone"),
            "{placed:?}"
        );
    }

    #[test]
    fn slice_name_round_trips_the_sandbox_id() {
        let sandbox_id = id();
        assert_eq!(
            sandbox_id_of_slice(&slice_unit_name(sandbox_id)),
            Some(sandbox_id)
        );
        assert_eq!(sandbox_id_of_slice("proxenos-vm.slice"), None);
        assert_eq!(sandbox_id_of_slice("proxenos-vm-nothex.slice"), None);
        assert_eq!(sandbox_id_of_slice("cgroup.procs"), None);
    }
}
