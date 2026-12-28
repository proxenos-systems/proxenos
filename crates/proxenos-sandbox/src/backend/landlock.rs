// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Compute the landlock-allow-list paths for a sandbox.
//!
//! Landlock has no OCI-runtime-spec field; the kernel API is a
//! per-process LSM applied via `landlock_create_ruleset(2)` +
//! `landlock_restrict_self(2)`. Proxenos layers landlock on top of
//! seccomp + masked/readonly paths by having the
//! `proxenos-agent-entrypoint` binary (PID 1 inside the sandbox)
//! parse two env vars and apply the ruleset before mode dispatch:
//!
//! - `PROXENOS_LANDLOCK_RO_PATHS` — colon-separated path list;
//!   each path is granted `ReadFile | ReadDir | Execute` recursively.
//!   Always includes `/` (the rootfs) plus any `Mount::Bind { readonly: true }`
//!   guest paths from the spec.
//! - `PROXENOS_LANDLOCK_RW_PATHS` — colon-separated; each path is
//!   granted every right of `AccessFs::from_all(ABI::V5)` (writable +
//!   traversal; the entrypoint requests ABI 5 best-effort) except
//!   `MakeChar` and `MakeBlock`. Includes `Mount::Bind { readonly: false }`
//!   and `Mount::Tmpfs` guest paths, and `/tmp`, the tmpfs the OCI spec
//!   always mounts (`oci_spec::build_mounts`), unless a spec mount is at
//!   or under `/tmp`.
//!
//! [`compute_paths`] is pure: it walks the [`SandboxSpec`] mount
//! list and returns `(ro, rw)` `Vec<PathBuf>` tuples. The caller in
//! `oci_spec::build_spec` colon-joins each list and pushes the env
//! var. The entrypoint side of the boundary lives in
//! `proxenos-agent-entrypoint::main`.
//!
//! Enforcement is **fail-closed** at the entrypoint (v1.0/8r doc fix —
//! the prior narration here described a fail-open behavior the code does
//! not have). `restrict_self()` is applied before mode dispatch; on a
//! kernel without Landlock the best-effort ruleset reports `NotEnforced`,
//! and the entrypoint then **refuses to proceed** (`Err` →
//! `std::process::exit(64)`) *unless* `/` is mounted read-only. The
//! read-only rootfs mount is an independent filesystem-confinement
//! backstop, and since docs/future/0277 the container rootfs has it in
//! both modes (rootless by `oci_spec::rootfs_ro_mount`). A non-enforced
//! ruleset is still refused rootless: the daemon sets
//! `PROXENOS_LANDLOCK_REQUIRED=1` there, because the writable mounts
//! (`/dev`) rest on Landlock. A rootless host with no Landlock is refused at
//! create first (`host_posture::Refusal::NoLandlock`). The apply + the
//! `rootfs_is_read_only()` backstop live in `proxenos-agent-entrypoint`
//! (`linux.rs`, `apply_landlock_from_env`).
//!
//! This tier reads NO host-side landlock probe. The daemon's one
//! landlock probe
//! ([`probe_landlock_support`](super::kernel_features::probe_landlock_support))
//! belongs to the Firecracker 9p share plane, where the daemon's own
//! thread does the restricting; here the restricting happens in the
//! guest, so the guest is what has to answer for it.

use crate::spec::{Mount as SbMount, SandboxSpec};
use std::path::PathBuf;

/// Computed landlock allow-list paths.
///
/// Returns `(ro_paths, rw_paths)`. Both lists use container-side
/// (guest) paths, since the entrypoint applies them inside the
/// sandbox's mount namespace.
pub fn compute_paths(spec: &SandboxSpec) -> (Vec<PathBuf>, Vec<PathBuf>) {
    // The rootfs is always readable+executable; the entrypoint binary
    // lives there (`/usr/local/bin/proxenos-agent-entrypoint`) and
    // any program it execs needs `/` traversal.
    let mut ro: Vec<PathBuf> = vec![PathBuf::from("/")];
    let mut rw: Vec<PathBuf> = Vec::new();

    for m in &spec.mounts {
        match m {
            SbMount::Bind {
                guest, readonly, ..
            } => {
                if *readonly {
                    ro.push(guest.clone());
                } else {
                    rw.push(guest.clone());
                }
            }
            SbMount::Tmpfs { guest, .. } => {
                rw.push(guest.clone());
            }
            SbMount::DaemonSocket => {
                // The 4.4c daemon-socket bind-mount lives at
                // `/run/proxenos/daemon.sock`. Until 4.4c lands the
                // real bind-mount, the placeholder is a tmpfs at
                // `/run/proxenos` (per `oci_spec::translate_mount`).
                // Mark the directory as RW so the entrypoint can
                // open the socket once 4.4c hooks it up.
                rw.push(PathBuf::from("/run/proxenos"));
            }
            SbMount::AgentSocket { .. } => {
                // Carried inside the existing read-only control directory bind.
            }
            SbMount::HarnessImage { guest, .. } => {
                // The container tier never carries one (the registry's
                // platform door refuses it); writable like every VM tier's.
                rw.push(guest.clone());
            }
            SbMount::InferenceSocket => {
                // The inference UDS surfaces inside the same
                // `/run/proxenos` directory the DaemonSocket bind
                // carries in (v1.0/phase-7); connecting to it needs the
                // same RW grant. Harmless duplicate when DaemonSocket is
                // also present (the normal case — resolve_launch injects
                // both).
                rw.push(PathBuf::from("/run/proxenos"));
            }
        }
    }

    // The OCI spec mounts a `/tmp` tmpfs (nosuid, nodev, 1777) on every
    // container, plainly meant to be written; under the RO `/` rule it was
    // write-denied all the same, so nothing in a sandbox could create a
    // file or socket there (`sandbox attach --tmux` puts its server socket
    // there). The Firecracker guest's `/tmp` tmpfs gets the same grant
    // (`cmdline::landlock_env_tokens`).
    //
    // Not when a spec mount is at or under `/tmp`: landlock rules are a
    // union down the hierarchy, so a `/tmp` RW rule would make a read-only
    // Bind beneath it writable to landlock, leaving only the mount's RO
    // flag, which exempts special files (a FIFO in the host directory)
    // and does not stop a rename through the tmpfs parent. Each spec
    // mount carries its own entry instead. The check is lexical: it relies
    // on the create doors' guest-path validation refusing a path not in
    // normal form (`/etc/../tmp`).
    if !super::cmdline::mounts_at_or_under_guest_tmp(&spec.mounts) {
        rw.push(PathBuf::from(super::cmdline::GUEST_TMP_DIR));
    }

    (ro, rw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{
        Mount, NetworkingMode, ResourceLimits, SandboxKindRequest, SandboxSpec, WasiFeatures,
    };
    use std::time::Duration;

    fn fixture_spec(mounts: Vec<Mount>) -> SandboxSpec {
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
            label: "test".into(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
            name_hint: "fixture".into(),
        }
    }

    #[test]
    fn rootfs_always_in_ro_paths() {
        let (ro, _rw) = compute_paths(&fixture_spec(vec![]));
        assert!(ro.contains(&PathBuf::from("/")));
    }

    #[test]
    fn bind_readonly_mount_goes_to_ro() {
        let (ro, rw) = compute_paths(&fixture_spec(vec![Mount::Bind {
            host: PathBuf::from("/host/data"),
            guest: PathBuf::from("/data"),
            readonly: true,
        }]));
        assert!(ro.contains(&PathBuf::from("/data")));
        assert!(!rw.iter().any(|p| p == &PathBuf::from("/data")));
    }

    #[test]
    fn bind_writable_mount_goes_to_rw() {
        let (ro, rw) = compute_paths(&fixture_spec(vec![Mount::Bind {
            host: PathBuf::from("/host/scratch"),
            guest: PathBuf::from("/scratch"),
            readonly: false,
        }]));
        assert!(rw.contains(&PathBuf::from("/scratch")));
        assert!(!ro.iter().any(|p| p == &PathBuf::from("/scratch")));
    }

    #[test]
    fn tmpfs_mount_goes_to_rw() {
        let (_ro, rw) = compute_paths(&fixture_spec(vec![Mount::Tmpfs {
            guest: PathBuf::from("/scratch"),
            size_bytes: 1024 * 1024,
        }]));
        assert!(rw.contains(&PathBuf::from("/scratch")));
    }

    /// The OCI spec's own `/tmp` tmpfs is writable: `/tmp` is in the RW set
    /// with no mounts at all, exactly once, and a spec with a mount at or
    /// under `/tmp` (writable or not) is left to its own entries.
    #[test]
    fn the_oci_tmp_tmpfs_is_writable_unless_the_spec_mounts_tmp() {
        let tmp = PathBuf::from("/tmp");
        let (ro, rw) = compute_paths(&fixture_spec(vec![]));
        assert_eq!(rw, vec![tmp.clone()]);
        assert!(!ro.contains(&tmp));
        let (_ro, rw) = compute_paths(&fixture_spec(vec![Mount::Tmpfs {
            guest: tmp.clone(),
            size_bytes: 1 << 20,
        }]));
        assert_eq!(rw, vec![tmp.clone()], "the spec's tmpfs entry, once");
        let (ro, rw) = compute_paths(&fixture_spec(vec![Mount::Bind {
            host: PathBuf::from("/host/t"),
            guest: PathBuf::from("/tmp/"),
            readonly: true,
        }]));
        assert!(ro.contains(&PathBuf::from("/tmp/")));
        assert!(
            rw.is_empty(),
            "a read-only bind at /tmp stays read-only: {rw:?}"
        );
        // Below /tmp: a read-only Bind keeps only its RO entry (a /tmp RW
        // rule would cover it), and a writable mount there names itself.
        let (ro, rw) = compute_paths(&fixture_spec(vec![Mount::Bind {
            host: PathBuf::from("/host/ro"),
            guest: PathBuf::from("/tmp/ro"),
            readonly: true,
        }]));
        assert!(ro.contains(&PathBuf::from("/tmp/ro")));
        assert!(rw.is_empty(), "no /tmp RW rule over a RO bind: {rw:?}");
        let (_ro, rw) = compute_paths(&fixture_spec(vec![Mount::Tmpfs {
            guest: PathBuf::from("/tmp/scratch"),
            size_bytes: 1 << 20,
        }]));
        assert_eq!(rw, vec![PathBuf::from("/tmp/scratch")]);
        // A sibling that merely shares the prefix is not under /tmp.
        let (_ro, rw) = compute_paths(&fixture_spec(vec![Mount::Tmpfs {
            guest: PathBuf::from("/tmpdata"),
            size_bytes: 1 << 20,
        }]));
        assert_eq!(rw, vec![PathBuf::from("/tmpdata"), tmp]);
    }
}
