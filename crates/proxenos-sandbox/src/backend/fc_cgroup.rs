// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-VMM cgroup placement for the Firecracker backend
//! (byzantion/8.4, PRD ledgers 9 + 14): the daemon cgroup-bounds the
//! VMM process so the supervisor can classify a host memory-ceiling
//! kill as `MemoryLimitExceeded` from `memory.events` — rootless via
//! a systemd user-manager transient scope (the youki precedent), root
//! via a v2 cgroupfs directory, both behind libcgroups' one
//! `create_cgroup_manager` surface.
//!
//! The cgroup is NOT the primary memory bound — Firecracker's
//! `mem_size_mib` caps guest RAM structurally — so failures BEFORE
//! placement is attempted DEGRADE (a WARN + no VM-OOM classification):
//! the hermetic CI lane has no session bus, and a host that ran
//! 8.1–8.3 sandboxes must keep running them. Once `add_task` is attempted,
//! failure is fatal: create kills/reaps the VMM and removes any units
//! that the failed operation may already have created. The kill
//! primitive stays `killpg` (ledger 8 rejected cgroup-scoped kills);
//! `remove` here only reaps the emptied scope/directory (and, rootless,
//! stops the slice).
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
//! the slice of every surviving row ([`stop_slice_best_effort`]) and
//! every EMPTY per-VM slice of this uid ([`sweep_empty_slices`]) — the
//! ones whose supervisor never reached its stop (a daemon shutdown or
//! crash between the VMM's exit and the stop; a test runtime dropped
//! under a live supervisor).
//!
//! The slice is named with the sandbox UUID's 32-hex SIMPLE form:
//! libcgroups nests slices on hyphens (`a-b-c.slice` ⇒
//! `/a.slice/a-b.slice/a-b-c.slice`), so a hyphenated UUID would fan
//! out into five levels of throwaway parents.

use libcgroups::common::{AnyCgroupManager, CgroupConfig, CgroupManager, ControllerOpt};
use proxenos_types::SandboxId;
use std::path::PathBuf;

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

/// The per-VM slice unit name — `proxenos-vm-<32 hex>.slice`, which
/// systemd realizes as `proxenos.slice/proxenos-vm.slice/<this>`.
pub(super) fn slice_unit_name(sandbox_id: SandboxId) -> String {
    format!("proxenos-vm-{}.slice", sandbox_id.0.simple())
}

/// The libcgroups placement spec for the VMM's own cgroup. Rootless:
/// `<slice>:<prefix>:<name>` routes to the systemd driver — the
/// transient scope `proxenos-vm-<hex>.scope` under the per-VM slice,
/// under the USER manager (the youki `user.slice:proxenos:<id>` idiom,
/// VM-tier namespaced, with the slice swapped in — module doc). Root:
/// an absolute path routes to the v2 cgroupfs driver —
/// `/sys/fs/cgroup/proxenos-vm/<id>`, the youki root-mode
/// `/proxenos/<id>` convention, VM-tier directory (no GC there, so
/// the scope itself is the evidence and no slice is needed).
pub(super) fn cgroup_spec(sandbox_id: SandboxId, rootless: bool) -> CgroupConfig {
    let cgroup_path = if rootless {
        let hex = sandbox_id.0.simple();
        PathBuf::from(format!("proxenos-vm-{hex}.slice:proxenos-vm:{hex}"))
    } else {
        PathBuf::from(format!("/proxenos-vm/{sandbox_id}"))
    };
    CgroupConfig {
        cgroup_path,
        systemd_cgroup: rootless,
        container_name: sandbox_id.to_string(),
    }
}

/// A libcgroups manager for the per-VM SLICE unit itself, built only
/// to `remove()` it: libcgroups keeps its D-Bus client private, but a
/// `<slice>:<prefix>:<name>.slice` spec names the slice as the unit
/// (`get_unit_name` returns a `.slice` name verbatim), and the
/// manager's `remove()` is `StopUnit` on that name. Never `add_task`ed
/// — the scope's `Slice=` property creates the slice implicitly.
/// Blocking (opens a session-bus connection).
fn slice_manager(sandbox_id: SandboxId) -> Result<AnyCgroupManager, String> {
    let unit = slice_unit_name(sandbox_id);
    libcgroups::common::create_cgroup_manager(CgroupConfig {
        cgroup_path: PathBuf::from(format!("proxenos-vm.slice:proxenos-vm:{unit}")),
        systemd_cgroup: true,
        container_name: sandbox_id.to_string(),
    })
    .map_err(|e| format!("create slice manager for {unit}: {e}"))
}

/// A placed per-VMM cgroup: the managers (kept for removal) + the
/// cgroup-v2 filesystem paths the supervisor reads from.
pub(super) struct VmmCgroup {
    removal: CgroupRemoval,
    /// The VMM's own cgroup, `/sys/fs/cgroup/…` — derived from
    /// `/proc/<pid>/cgroup` at placement time, while the pid is alive
    /// (tokio's `wait()` reaps on exit, and a reaped pid has no `/proc`
    /// entry to derive from).
    pub(super) fs_path: PathBuf,
    /// Where `memory.events` is sampled at exit: rootless, the slice
    /// directory (the parent of `fs_path`), which outlives the scope's
    /// GC; root, `fs_path` itself.
    pub(super) evidence_path: PathBuf,
}

impl std::fmt::Debug for VmmCgroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VmmCgroup")
            .field("fs_path", &self.fs_path)
            .field("evidence_path", &self.evidence_path)
            .finish_non_exhaustive()
    }
}

impl VmmCgroup {
    /// Remove the emptied scope/directory, then (rootless) stop the
    /// per-VM slice — best-effort. Rootless transient scopes are ALSO
    /// garbage-collected by systemd once the VMM exits (a stop on an
    /// already-gone unit is skipped inside libcgroups); the slice is
    /// NOT, so a failed stop here is a leak until the next startup
    /// sweep and is WARNed; the root-mode cgroupfs directory has no GC
    /// and would leak without this. Blocking — call via
    /// `spawn_blocking`, and only AFTER the evidence read.
    pub(super) fn remove_best_effort(self) {
        self.removal.remove_best_effort();
    }
}

/// Retained even when add_task errors after creating a unit. The caller kills
/// and reaps the VMM before removal, including on the root cgroupfs path.
pub(super) struct CgroupRemoval {
    sandbox_id: SandboxId,
    manager: AnyCgroupManager,
    slice: Option<AnyCgroupManager>,
}

impl std::fmt::Debug for CgroupRemoval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CgroupRemoval")
            .field("sandbox_id", &self.sandbox_id)
            .finish_non_exhaustive()
    }
}

impl CgroupRemoval {
    pub(super) fn remove_best_effort(self) {
        if let Err(error) = self.manager.remove() {
            tracing::debug!(sandbox_id = %self.sandbox_id, %error,
                "vmm cgroup removal failed (best-effort)");
        }
        if let Some(slice) = self.slice
            && let Err(error) = slice.remove()
        {
            tracing::warn!(sandbox_id = %self.sandbox_id, %error,
                "vmm slice stop failed; the slice leaks until the next daemon start");
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum PlacementError {
    #[error("{0}")]
    Unavailable(String),
    #[error("{detail}")]
    Partial {
        detail: String,
        cleanup: Box<CgroupRemoval>,
    },
}

/// Stop the per-VM slice of a sandbox this daemon is no longer
/// supervising — the startup sweep for rows that survived a daemon
/// crash (the supervisor task that would have stopped it died with
/// the daemon). Row-scoped on purpose: every rootless daemon of one
/// uid shares `proxenos-vm.slice`, so listing and stopping every slice
/// there would stop the live VMs of a concurrently running daemon
/// (the integration suites run many). One WARN names each slice that
/// was actually there. Blocking — call via `spawn_blocking`.
pub(super) fn stop_slice_best_effort(sandbox_id: SandboxId) {
    if rustix::process::geteuid().is_root() || !libcgroups::systemd::booted() {
        return;
    }
    let unit = slice_unit_name(sandbox_id);
    if !user_vm_slice_root().join(&unit).exists() {
        return;
    }
    tracing::warn!(
        sandbox_id = %sandbox_id,
        slice = %unit,
        "firecracker reconcile: stopping the stale per-VM slice of a surviving row"
    );
    match slice_manager(sandbox_id) {
        Ok(slice) => {
            if let Err(e) = slice.remove() {
                tracing::warn!(slice = %unit, error = %e, "stale vmm slice stop failed");
            }
        }
        Err(e) => tracing::warn!(slice = %unit, error = %e, "stale vmm slice stop failed"),
    }
}

/// Stop every EMPTY per-VM slice under this uid's `proxenos-vm.slice`:
/// the startup sweep for slices whose supervisor never reached
/// [`VmmCgroup::remove_best_effort`] and whose row is no longer active
/// (so [`stop_slice_best_effort`] does not see it) — a daemon shutdown
/// or crash in the window between the VMM's exit and the stop, or a
/// test runtime dropped under a live supervisor. "Empty" is "holds no
/// `*.scope` directory", checked while holding the same per-uid flock as
/// placement. The slice-before-scope interval cannot overlap this scan/stop.
/// A placement after unlock uses a fresh UUID, so a queued StopUnit cannot
/// target its slice; waiting for stop-job completion is unnecessary.
/// The remaining cross-daemon effect
/// (every rootless daemon of one uid shares `proxenos-vm.slice`): a
/// daemon whose VMM exited in the instant before this sweep reads its
/// evidence as `Unavailable` — legible, never a wrong reason. One WARN
/// per slice stopped; returns how many. Blocking — call via
/// `spawn_blocking`.
pub(super) fn sweep_empty_slices() -> usize {
    if rustix::process::geteuid().is_root() || !libcgroups::systemd::booted() {
        return 0;
    }
    let _sweep_lock = match lock_slice_lifecycle() {
        Ok(lock) => lock,
        Err(error) => {
            tracing::warn!(%error, "vmm slice sweep skipped: cannot lock placement");
            return 0;
        }
    };
    let Ok(entries) = std::fs::read_dir(user_vm_slice_root()) else {
        return 0;
    };
    let mut stopped = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(sandbox_id) = sandbox_id_of_slice(&name.to_string_lossy()) else {
            continue;
        };
        let holds_scope = std::fs::read_dir(entry.path())
            .map(|children| {
                children
                    .flatten()
                    .any(|c| c.file_name().to_string_lossy().ends_with(".scope"))
            })
            .unwrap_or(true);
        if holds_scope {
            continue;
        }
        tracing::warn!(
            sandbox_id = %sandbox_id,
            slice = %name.to_string_lossy(),
            "firecracker reconcile: stopping an empty per-VM slice left behind"
        );
        match slice_manager(sandbox_id).and_then(|m| m.remove().map_err(|e| e.to_string())) {
            Ok(()) => stopped += 1,
            Err(e) => {
                tracing::warn!(slice = %name.to_string_lossy(), error = %e, "empty vmm slice stop failed")
            }
        }
    }
    stopped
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
/// user@<uid>.service`, libcgroups' `control_cgroup_root` on a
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

/// Place the spawned VMM `pid` in a fresh per-sandbox cgroup with
/// `memory.max = memory_bytes + VMM_MEMORY_OVERHEAD_BYTES` — ledger
/// 9's bound, ledger 14's observation point. Blocking (dbus I/O, a
/// `busctl` subprocess, a bounded migration poll inside libcgroups) —
/// call via `spawn_blocking`.
pub(super) fn place_vmm(
    sandbox_id: SandboxId,
    vmm_pid: i32,
    memory_bytes: u64,
) -> Result<VmmCgroup, PlacementError> {
    place_vmm_with_add_task(sandbox_id, vmm_pid, memory_bytes, |manager, pid| {
        manager.add_task(pid).map_err(|e| e.to_string())
    })
}

// Inject the operation, not the placement verdict: a failed add_task can have
// already created a transient unit. Both the boundary and cleanup stay real.
pub(super) fn place_vmm_with_add_task(
    sandbox_id: SandboxId,
    vmm_pid: i32,
    memory_bytes: u64,
    add_task: impl FnOnce(&AnyCgroupManager, nix::unistd::Pid) -> Result<(), String>,
) -> Result<VmmCgroup, PlacementError> {
    let rootless = !rustix::process::geteuid().is_root();
    if rootless && !libcgroups::systemd::booted() {
        // `create_cgroup_manager` refuses the systemd path of an un-booted
        // host (0.6.0 panicked) — say why, and degrade, before calling it.
        return Err(PlacementError::Unavailable(
            "systemd is not booted; no user manager for the VMM scope".into(),
        ));
    }
    // The slice manager FIRST: it has no side effects, and a scope
    // placed without a remover for its slice would leak the slice.
    let slice = if rootless {
        Some(slice_manager(sandbox_id).map_err(PlacementError::Unavailable)?)
    } else {
        None
    };
    let manager = libcgroups::common::create_cgroup_manager(cgroup_spec(sandbox_id, rootless))
        .map_err(|e| PlacementError::Unavailable(format!("create cgroup manager: {e}")))?;
    // `add_task` BEFORE `apply`: the systemd driver creates the
    // transient scope around the pid (`StartTransientUnit` with
    // `PIDs=[pid]` — adoption is the one shape scopes support) and
    // its `Slice=` creates the per-VM slice implicitly; `apply`'s
    // SetUnitProperties needs the unit to exist (the v2 driver's
    // `add_task` creates the directory the same way).
    // Lock failure is pre-placement degradation: return BEFORE add_task,
    // never proceed unlocked and reopen the sweep race under an I/O fault.
    let placement_lock =
        if rootless {
            Some(lock_slice_lifecycle().map_err(|e| {
                PlacementError::Unavailable(format!("lock vmm slice placement: {e}"))
            })?)
        } else {
            None
        };
    let placed = (|| -> Result<(PathBuf, PathBuf), String> {
        add_task(&manager, nix::unistd::Pid::from_raw(vmm_pid))
            .map_err(|e| format!("add vmm pid to cgroup: {e}"))?;
        drop(placement_lock);
        let ceiling = i64::try_from(memory_bytes.saturating_add(VMM_MEMORY_OVERHEAD_BYTES))
            .unwrap_or(i64::MAX);
        // No swap: otherwise host pressure can write the guest's RAM out to
        // host swap (the sandbox's memory on host storage; defense in depth
        // says it writes nothing outside itself), and a VMM over its ceiling
        // is swapped rather than killed, so the slice's `oom_kill` evidence
        // never fires (the live OOM arm turns swap off for exactly this). One
        // byte over the ceiling, as on the container tier
        // (`oci_spec::build_resources`, future/0181): libcgroups 0.7.0's
        // cgroupfs driver ignores `swap == limit` (0.6.0's systemd driver did
        // too), and the kernel rounds the one byte to zero pages.
        // Only where the host accounts swap per cgroup (see
        // `host_has_cgroup_swap_accounting`): elsewhere the write would fail
        // placement and roll the VMM back, and the ceiling caps RAM only.
        let mut memory = oci_spec::runtime::LinuxMemoryBuilder::default().limit(ceiling);
        let swap_written = super::host_has_cgroup_swap_accounting();
        if swap_written {
            memory = memory.swap(ceiling.saturating_add(1));
        }
        let memory = memory.build().map_err(|e| format!("memory limit: {e}"))?;
        let resources = oci_spec::runtime::LinuxResourcesBuilder::default()
            .memory(memory)
            .build()
            .map_err(|e| format!("resources: {e}"))?;
        manager
            .apply(&ControllerOpt {
                resources: &resources,
                disable_oom_killer: false,
                oom_score_adj: None,
                freezer_state: None,
            })
            .map_err(|e| {
                let note = super::presumed_swap_note(
                    swap_written,
                    super::host_has_cgroup_swap_accounting(),
                );
                format!("apply memory ceiling: {e}{note}")
            })?;
        // Derive the fs path NOW: `add_task` returned, so the pid is
        // visibly migrated (the systemd driver polls `cgroup.procs`; the
        // v2 driver writes synchronously) and still alive.
        let fs_path = super::cgroup_fs_path_for_pid(vmm_pid)
            .ok_or_else(|| "derive cgroup fs path from /proc/<pid>/cgroup".to_string())?;
        let evidence_path = if rootless {
            // The scope MUST sit directly in its slice, or the sample at
            // exit reads some other unit's counters: check the parent's
            // name rather than trust the request.
            let expected = slice_unit_name(sandbox_id);
            match fs_path.parent() {
                Some(parent) if parent.file_name().is_some_and(|n| n == expected.as_str()) => {
                    parent.to_path_buf()
                }
                _ => {
                    return Err(format!(
                        "vmm scope {} is not inside its slice {expected}",
                        fs_path.display()
                    ));
                }
            }
        } else {
            fs_path.clone()
        };
        Ok((fs_path, evidence_path))
    })();
    let removal = CgroupRemoval {
        sandbox_id,
        manager,
        slice,
    };
    match placed {
        Ok((fs_path, evidence_path)) => Ok(VmmCgroup {
            removal,
            fs_path,
            evidence_path,
        }),
        Err(detail) => Err(PlacementError::Partial {
            detail,
            cleanup: Box::new(removal),
        }),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::backend::supervisor_task::read_oom_kill_count;
    use std::time::{Duration, Instant};

    fn id() -> SandboxId {
        SandboxId(uuid::Uuid::new_v4())
    }

    /// T7 (future/0085): the rootless spec puts the scope in a per-VM
    /// slice named with the UUID's hyphen-free form; root mode is
    /// unchanged.
    #[test]
    fn vmm_cgroup_spec_places_rootless_vmm_in_a_per_vm_slice() {
        let sandbox_id = id();
        let hex = sandbox_id.0.simple().to_string();
        assert_eq!(hex.len(), 32);
        assert!(!hex.contains('-'));

        let rootless = cgroup_spec(sandbox_id, true);
        assert!(rootless.systemd_cgroup);
        assert_eq!(
            rootless.cgroup_path,
            PathBuf::from(format!("proxenos-vm-{hex}.slice:proxenos-vm:{hex}")),
            "the slice must be the hyphen-free form: libcgroups nests slices on hyphens"
        );
        assert_eq!(
            slice_unit_name(sandbox_id),
            format!("proxenos-vm-{hex}.slice")
        );

        let root = cgroup_spec(sandbox_id, false);
        assert!(!root.systemd_cgroup);
        assert_eq!(
            root.cgroup_path,
            PathBuf::from(format!("/proxenos-vm/{sandbox_id}"))
        );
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
        if rustix::process::geteuid().is_root() || !libcgroups::systemd::booted() {
            eprintln!("skipped: needs a rootless, systemd-booted host");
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
            sweep_empty_slices()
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
        stop_slice_best_effort(sandbox_id);
        assert!(!slice_dir.exists());
    }

    /// T12 (future/0085): the startup sweep stops a per-VM slice that
    /// lost its supervisor (empty: its scope is gone) and leaves a live
    /// VM's slice — and the VM — alone. Same gates as T9.
    ///
    /// Discriminates: with the `holds_scope` check removed, the live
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

        let stopped = sweep_empty_slices();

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
