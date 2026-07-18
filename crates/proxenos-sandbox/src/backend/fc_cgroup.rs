// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-VMM cgroup placement for the Firecracker backend
//! (byzantion/8.4, PRD ledgers 9 + 14): the daemon cgroup-bounds the
//! VMM process so the supervisor can classify a host memory-ceiling
//! kill as `MemoryLimitExceeded` from the scope's `memory.events` —
//! rootless via a systemd user-manager transient scope (the youki
//! precedent), root via a v2 cgroupfs directory, both behind
//! libcgroups' one `create_cgroup_manager` surface.
//!
//! The cgroup is NOT the primary memory bound — Firecracker's
//! `mem_size_mib` caps guest RAM structurally — so placement failure
//! DEGRADES (a WARN at create + no VM-OOM classification), never
//! fails the create: the hermetic CI lane has no session bus, and a
//! host that ran 8.1–8.3 sandboxes must keep running them. The kill
//! primitive stays `killpg` (ledger 8 rejected cgroup-scoped kills);
//! `remove` here only reaps the emptied scope/directory.

use libcgroups::common::{AnyCgroupManager, CgroupConfig, CgroupManager, ControllerOpt};
use proxenos_types::SandboxId;
use std::path::PathBuf;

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

/// A placed per-VMM cgroup: the manager (kept for removal) + the
/// cgroup-v2 filesystem path the supervisor reads `memory.events`
/// from.
pub(super) struct VmmCgroup {
    manager: AnyCgroupManager,
    /// `/sys/fs/cgroup/…` — derived from `/proc/<pid>/cgroup` at
    /// placement time, while the pid is alive (tokio's `wait()` reaps
    /// on exit, and a reaped pid has no `/proc` entry to derive from).
    pub(super) fs_path: PathBuf,
}

impl std::fmt::Debug for VmmCgroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VmmCgroup")
            .field("fs_path", &self.fs_path)
            .finish_non_exhaustive()
    }
}

impl VmmCgroup {
    /// Remove the emptied scope/directory, best-effort. Rootless
    /// transient scopes are ALSO garbage-collected by systemd once
    /// the VMM exits (a stop on an already-gone unit errors — we
    /// swallow it); the root-mode cgroupfs directory has no GC and
    /// would leak without this. Blocking — call via `spawn_blocking`.
    pub(super) fn remove_best_effort(self) {
        if let Err(e) = self.manager.remove() {
            tracing::debug!(
                path = %self.fs_path.display(),
                error = %e,
                "vmm cgroup removal failed (best-effort)"
            );
        }
    }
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
) -> Result<VmmCgroup, String> {
    let rootless = !rustix::process::geteuid().is_root();
    if rootless && !libcgroups::systemd::booted() {
        // `create_cgroup_manager` PANICS (not Errs) on the systemd
        // path of an un-booted host — pre-check and degrade instead.
        return Err("systemd is not booted; no user manager for the VMM scope".into());
    }
    let config = if rootless {
        // `<slice>:<prefix>:<name>` (relative + systemd) routes to the
        // systemd driver: the transient scope `proxenos-vm-<id>.scope`
        // under the USER manager — the youki `user.slice:proxenos:<id>`
        // idiom, VM-tier namespaced. `add_task` on a not-yet-existing
        // unit issues StartTransientUnit with `PIDs=[pid]` — the scope
        // is created AROUND the already-spawned VMM (adoption is the
        // one shape scopes support).
        CgroupConfig {
            cgroup_path: PathBuf::from(format!("user.slice:proxenos-vm:{sandbox_id}")),
            systemd_cgroup: true,
            container_name: sandbox_id.to_string(),
        }
    } else {
        // Absolute routes to the v2 cgroupfs driver:
        // `/sys/fs/cgroup/proxenos-vm/<id>` — the youki root-mode
        // `/proxenos/<id>` convention, VM-tier directory.
        CgroupConfig {
            cgroup_path: PathBuf::from(format!("/proxenos-vm/{sandbox_id}")),
            systemd_cgroup: false,
            container_name: sandbox_id.to_string(),
        }
    };
    let manager = libcgroups::common::create_cgroup_manager(config)
        .map_err(|e| format!("create cgroup manager: {e}"))?;
    // `add_task` BEFORE `apply`: the systemd driver creates the
    // transient scope around the pid, and `apply`'s SetUnitProperties
    // needs the unit to exist (the v2 driver's `add_task` creates the
    // directory the same way).
    manager
        .add_task(nix::unistd::Pid::from_raw(vmm_pid))
        .map_err(|e| format!("add vmm pid to cgroup: {e}"))?;
    let ceiling = memory_bytes.saturating_add(VMM_MEMORY_OVERHEAD_BYTES);
    let memory = oci_spec::runtime::LinuxMemoryBuilder::default()
        .limit(i64::try_from(ceiling).unwrap_or(i64::MAX))
        .build()
        .map_err(|e| format!("memory limit: {e}"))?;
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
        .map_err(|e| format!("apply memory ceiling: {e}"))?;
    // Derive the fs path NOW: `add_task` returned, so the pid is
    // visibly migrated (the systemd driver polls `cgroup.procs`; the
    // v2 driver writes synchronously) and still alive.
    let fs_path = super::cgroup_fs_path_for_pid(vmm_pid)
        .ok_or_else(|| "derive cgroup fs path from /proc/<pid>/cgroup".to_string())?;
    Ok(VmmCgroup { manager, fs_path })
}
