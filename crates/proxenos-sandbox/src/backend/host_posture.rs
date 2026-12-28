// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What the micro-VM tier needs of a Linux host: a state directory short
//! enough for its sockets, pidfds and Landlock, which proxd and
//! `proxenos-doctor` ask the same way, and the unified cgroup hierarchy, which
//! only proxd asks.
//!
//! **One source, two binaries.** `proxenos-doctor` compiles THIS file via
//! `#[path]` (it is backend-crate-free by design), so the doctor's report
//! and the daemon's startup line cannot drift. Keep the file free of
//! `crate::`/`super::` paths and of dependencies beyond `std`, `landlock` and
//! `rustix` (both Linux) and `tracing`.

use std::path::{Path, PathBuf};

/// The longest path, in bytes, Linux binds a Unix socket at: `sun_path` holds
/// 108, the terminating NUL included.
pub const MAX_SOCKET_PATH_BYTES: usize = 107;

/// Why a sandbox whose longest socket is at `longest` cannot be created, with
/// the fix; `None` when the path fits.
pub fn socket_path_refusal(longest: &Path) -> Option<String> {
    let bytes = longest.as_os_str().len();
    (bytes > MAX_SOCKET_PATH_BYTES).then(|| {
        format!(
            "the state directory's path is too long for this sandbox's control socket: {} is \
             {bytes} bytes and Linux accepts at most {MAX_SOCKET_PATH_BYTES}. Fix: start proxd \
             with a shorter --state-dir.",
            longest.display()
        )
    })
}

/// The highest mux port a micro-VM sandbox binds; it names that sandbox's
/// longest socket. `firecracker.rs` asserts at compile time that this is its
/// `MAX_MUX_PORT`.
pub const MICRO_VM_MAX_MUX_PORT: u32 = 52007;

/// A micro-VM sandbox's socket directory: `<state_dir>/fc/<sandbox_id>`.
pub fn micro_vm_socket_dir(state_dir: &Path, sandbox_id: &str) -> PathBuf {
    state_dir.join("fc").join(sandbox_id)
}

/// [`socket_path_refusal`] for the longest socket the micro-VM sandbox
/// `sandbox_id` binds under `state_dir`. Every id is as long as the nil one,
/// which proxd's startup probe and `proxenos-doctor virtualization` ask with.
pub fn micro_vm_socket_refusal(state_dir: &Path, sandbox_id: &str) -> Option<String> {
    socket_path_refusal(
        &micro_vm_socket_dir(state_dir, sandbox_id).join(format!("v.sock_{MICRO_VM_MAX_MUX_PORT}")),
    )
}

/// What the micro-VM tier's pidfd check (`probe::vmm_pidfd`) requires of
/// the host, shared verbatim by proxd's startup line and `proxenos-doctor
/// virtualization`.
pub const VMM_PIDFD_REQUIREMENT: &str = "the micro-VM tier needs Linux 5.10 or later and a \
     seccomp profile that allows pidfd_open, waitid and pidfd_send_signal";

/// The Linux probes.
#[cfg(target_os = "linux")]
pub mod probe {
    use std::path::Path;

    /// Every pidfd call the micro-VM tier's stop path makes on its VMM, made
    /// harmlessly on this process: open one ([`own_pidfd`]), wait on it
    /// without reaping (`waitid(P_PIDFD)`, Linux 5.4), and signal through it.
    /// The error names the call that failed.
    ///
    /// The stop path also waits for the pidfd to turn readable. That is not
    /// probed: the call is `epoll_ctl`, which tokio itself needs, so a host
    /// that blocks it cannot run proxd at all.
    pub fn vmm_pidfd() -> Result<(), String> {
        use rustix::process::{Signal, WaitId, WaitIdOptions, pidfd_send_signal, waitid};
        let pidfd = own_pidfd()?;
        // A process is never its own child, so a kernel that knows `P_PIDFD`
        // answers `ECHILD`; one that does not answers `EINVAL`.
        match waitid(
            WaitId::PidFd(std::os::fd::AsFd::as_fd(&pidfd)),
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
        ) {
            Ok(_) | Err(rustix::io::Errno::CHILD) => {}
            Err(e) => return Err(format!("waitid(P_PIDFD): {e}")),
        }
        // SIGURG is ignored by default, and nothing in proxd or the doctor
        // handles it. (rustix takes no signal 0, the usual existence check.)
        pidfd_send_signal(&pidfd, Signal::URG).map_err(|e| format!("pidfd_send_signal: {e}"))
    }

    /// A non-blocking pidfd on this process: `pidfd_open` with
    /// `PIDFD_NONBLOCK` (Linux 5.10), the call and flag that the micro-VM tier
    /// opens a VMM's pidfd with. The error names the call.
    pub fn own_pidfd() -> Result<std::os::fd::OwnedFd, String> {
        use rustix::process::{PidfdFlags, getpid, pidfd_open};
        pidfd_open(getpid(), PidfdFlags::NONBLOCK).map_err(|e| format!("pidfd_open: {e}"))
    }

    /// `/sys/fs/cgroup` is the v2 unified mount: only v2 has
    /// `cgroup.controllers` at the root (v1/hybrid hold per-controller dirs).
    pub fn cgroup_v2() -> bool {
        Path::new("/sys/fs/cgroup/cgroup.controllers").exists()
    }

    /// Landlock can arm a ruleset with the full ABI-v1 access set: the ONE
    /// "is Landlock here" probe (the Firecracker tier's
    /// `kernel_features::probe_landlock_support` and the doctor both call it).
    /// Stops at `create()`: `restrict_self()` needs `PR_SET_NO_NEW_PRIVS`,
    /// which a probe must never set on the calling thread.
    pub fn landlock_v1_armed() -> bool {
        use landlock::{ABI, Access, AccessFs, CompatLevel, Compatible, Ruleset, RulesetAttr};
        match Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(AccessFs::from_all(ABI::V1))
            .and_then(|r| r.create())
        {
            Ok(_ruleset_fd) => true,
            Err(e) => {
                tracing::debug!(error = %e, "a landlock ruleset cannot be armed");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// owed/release-readiness/t7/07: the last path that fits and the first
    /// that does not, with the operator's text. The limit is bytes, not
    /// characters.
    #[test]
    fn a_socket_path_over_the_limit_is_refused_with_the_fix() {
        let fits = format!("/{}", "a".repeat(106));
        let over = format!("/{}", "a".repeat(107));
        let two_byte = format!("/{}", "é".repeat(54));
        assert_eq!((fits.len(), over.len(), two_byte.len()), (107, 108, 109));
        assert_eq!(socket_path_refusal(Path::new(&fits)), None);
        for (path, bytes) in [(&over, 108), (&two_byte, 109)] {
            assert_eq!(
                socket_path_refusal(Path::new(path)),
                Some(format!(
                    "the state directory's path is too long for this sandbox's control socket: \
                     {path} is {bytes} bytes and Linux accepts at most 107. Fix: start proxd \
                     with a shorter --state-dir."
                ))
            );
        }
    }
}
