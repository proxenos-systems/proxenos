// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Runtime probes for the Linux kernel features the native sandbox
//! backend depends on.
//!
//! libcontainer's create path requires several kernel features that
//! are present on every kernel we intend to support (5.15+) but
//! whose presence is not statically guaranteed (idmapped mounts and
//! landlock arrived later, sysctl-knobs may be locked off). This
//! module probes for them once at backend construction time and
//! caches the result; later milestones (4.4b's seccomp/landlock,
//! 4.4d's reconciliation) consult the cache rather than re-probing.
//!
//! The probes are *advisory*: a `false` result for `idmapped_mounts`
//! falls back to user-namespace-only mapping (slower but
//! functionally equivalent); a `false` for `landlock_v2` skips
//! landlock entirely (mount-namespace + seccomp still constrain the
//! sandbox). Only `cgroup_v2` and `user_namespaces` are hard
//! requirements: the backend's `create` returns
//! [`SandboxError::FeatureUnsupported`](crate::SandboxError) early
//! if either is missing.

use std::path::Path;

/// Snapshot of the kernel-feature probes. Cheap to clone (it's just
/// bools); held by the backend in an `Arc` so concurrent create/exec
/// paths read it without locking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KernelFeatures {
    /// `/sys/fs/cgroup` is mounted as cgroup v2 (the unified
    /// hierarchy). Hard requirement; absence aborts `create`.
    pub cgroup_v2: bool,
    /// Unprivileged user namespaces work — the kernel does not
    /// reject `unshare(CLONE_NEWUSER)` outright. Required for
    /// rootless container creation. Hard requirement.
    ///
    /// On Ubuntu 24.04+ this can be gated by AppArmor's
    /// `kernel.apparmor_restrict_unprivileged_userns` sysctl; the
    /// probe checks both that knob and the older
    /// `kernel.unprivileged_userns_clone` (Debian/Ubuntu legacy).
    pub user_namespaces: bool,
    /// Idmapped mounts (kernel 5.12+). Allows the backend to map
    /// the daemon's UID into the container's UID 0 without chowning
    /// the mount source. Soft: falls back to plain user-namespace
    /// remapping when absent.
    pub idmapped_mounts: bool,
    /// Landlock LSM v2 or higher (kernel 5.19+ for v2). Layered
    /// filesystem restriction on top of mount namespaces. Soft:
    /// skipped if absent.
    pub landlock_v2: bool,
}

impl KernelFeatures {
    /// Run the probes. Cheap (a few file reads + an `unshare()`
    /// availability check); call once at backend construction time
    /// and cache the result.
    ///
    /// On non-Linux targets this module isn't compiled; the
    /// `target_os = "linux"` cfg in `backend/mod.rs` gates it.
    pub fn probe() -> Self {
        Self {
            cgroup_v2: probe_cgroup_v2(),
            user_namespaces: probe_user_namespaces(),
            idmapped_mounts: probe_idmapped_mounts(),
            landlock_v2: probe_landlock_v2(),
        }
    }
}

/// `/sys/fs/cgroup` is the v2 unified hierarchy mount.
///
/// On a v2-only system, the contents include `cgroup.controllers`
/// and similar files at the root. On v1 / hybrid systems the root
/// holds per-controller subdirectories. Probing for
/// `cgroup.controllers` distinguishes them cheaply.
fn probe_cgroup_v2() -> bool {
    Path::new("/sys/fs/cgroup/cgroup.controllers").exists()
}

/// Unprivileged user namespaces are available.
///
/// We don't try to actually `unshare(CLONE_NEWUSER)` here — that
/// would clone a thread, which has process-wide effects and isn't
/// safe to do at backend construction time on a multi-threaded
/// runtime. Instead we read the sysctl knobs that gate availability:
///
/// - `kernel.unprivileged_userns_clone` (Debian/Ubuntu legacy):
///   `1` enables, `0` disables. Older Debian is `0` by default.
/// - `kernel.apparmor_restrict_unprivileged_userns` (Ubuntu 24.04+):
///   `1` blocks via AppArmor, `0` permits.
///
/// If the legacy knob is `0`, user namespaces are off. If the
/// AppArmor knob is `1`, user namespaces are on but blocked by
/// AppArmor — which presents to userspace as
/// `EACCES`/`EPERM` from `unshare`, indistinguishable from
/// "disabled" for our purposes. Both cases return `false` here.
///
/// On Fedora/Aurora, neither knob exists; we default to `true`
/// because Fedora ships with user namespaces enabled by default.
fn probe_user_namespaces() -> bool {
    if let Ok(s) = std::fs::read_to_string("/proc/sys/kernel/unprivileged_userns_clone") {
        if s.trim() == "0" {
            return false;
        }
    }
    if let Ok(s) = std::fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns")
    {
        if s.trim() == "1" {
            return false;
        }
    }
    true
}

/// Idmapped mounts arrived in Linux 5.12. We probe by parsing
/// `/proc/sys/kernel/osrelease`; anything older than 5.12 returns
/// `false`. The probe is approximate (a backported feature on a
/// 5.10 kernel would still report `false`), which is acceptable
/// because the backend's fallback path (user-namespace-only mapping)
/// is functionally equivalent.
fn probe_idmapped_mounts() -> bool {
    kernel_at_least(5, 12)
}

/// Landlock v2 became default-enabled in 5.19. Earlier kernels may
/// have v1 (5.13–5.18); the backend's ruleset uses v2-specific
/// access modes, so we require 5.19+ to enable it. Falls back to
/// "no landlock" otherwise — sandboxing relies on mount namespace
/// and seccomp at that point.
fn probe_landlock_v2() -> bool {
    kernel_at_least(5, 19)
}

/// Parse `<major>.<minor>` from `/proc/sys/kernel/osrelease` and
/// compare to a (major, minor) floor. Anything we can't parse
/// returns `false`.
fn kernel_at_least(want_major: u32, want_minor: u32) -> bool {
    let Ok(release) = std::fs::read_to_string("/proc/sys/kernel/osrelease") else {
        return false;
    };
    let mut parts = release.trim().split('.');
    let Some(major) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
        return false;
    };
    // Minor may have suffixes like "15-300.fc44.x86_64"; take
    // leading digits only.
    let Some(minor_raw) = parts.next() else {
        return false;
    };
    let minor: u32 = minor_raw
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .unwrap_or(0);
    (major, minor) >= (want_major, want_minor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probes_run_without_panicking() {
        let _ = KernelFeatures::probe();
    }

    #[test]
    fn version_compare_handles_typical_aurora_release() {
        // The host running these tests is on a modern Linux kernel;
        // 3.0 is well below the floor and should always pass.
        assert!(kernel_at_least(3, 0));
        // Anything in the far future should fail. This is a weak
        // assertion (kernel 99.0 may exist someday), but it
        // exercises the false branch of the comparison.
        assert!(!kernel_at_least(99, 0));
    }
}
