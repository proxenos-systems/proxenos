// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Runtime probes for the Linux kernel features the native sandbox
//! backend depends on.
//!
//! libcontainer's create path requires several kernel features that
//! are present on every kernel we intend to support (5.15+) but
//! whose presence is not statically guaranteed (idmapped mounts and
//! landlock arrived later, sysctl-knobs may be locked off).
//!
//! The [`KernelFeatures`] snapshot is *advisory*: a `false` result for
//! `idmapped_mounts` falls back to user-namespace-only mapping (slower
//! but functionally equivalent), and nothing reads that field today.
//! The two hard requirements, `cgroup_v2` and `user_namespaces`, are
//! single-sourced in [`host_posture::probe`](super::host_posture::probe):
//! the backend's `create` refuses through
//! [`host_posture::classify`](super::host_posture::classify) with
//! [`SandboxError::TierUnavailable`](crate::SandboxError) (`unavailable`,
//! ADR 0008 decision 3) when a host lacks one for its mode. This snapshot
//! reads the same probes and is what the live test suites skip on.
//! (Through T7d this paragraph claimed `create` returned
//! `FeatureUnsupported` early; no production code called
//! [`KernelFeatures::probe`].)
//!
//! ## Landlock is NOT one of them
//!
//! [`probe_landlock_support`] is a **separate, non-advisory** probe and
//! deliberately does not live on [`KernelFeatures`]. It answers a
//! security question — may the Firecracker tier serve a writable host
//! `Bind`, whose ONLY filesystem confinement is the 9p serving thread's
//! per-thread Landlock ruleset (`backend::fc_shares`) — so it must
//! observe the LSM itself rather than infer it. A `landlock_v2: bool`
//! field probed by parsing `/proc/sys/kernel/osrelease` used to sit
//! here; it was written for the youki tier (where landlock is
//! defence-in-depth beneath a mount namespace) and later reused as the
//! 9p tier's gate, where a version parse is not a safety property: a
//! ≥ 5.19 kernel with the LSM compiled out, absent from the boot `lsm=`
//! list, or blocked by an outer seccomp filter passed the gate and was
//! then served unconfined.

/// Snapshot of the kernel-feature probes. Cheap to clone (it's just
/// bools). The backend does not hold one: it holds the
/// [`host_posture::HostFacts`](super::host_posture::HostFacts) these
/// fields are read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KernelFeatures {
    /// `/sys/fs/cgroup` is mounted as cgroup v2 (the unified
    /// hierarchy). Hard requirement in both modes; absence refuses
    /// `create` (`host_posture::Refusal::NoCgroupV2`).
    pub cgroup_v2: bool,
    /// Unprivileged user namespaces work — the kernel does not
    /// reject `unshare(CLONE_NEWUSER)` outright. Required for
    /// rootless container creation. Hard requirement.
    ///
    /// On Ubuntu 24.04+ this can be gated by AppArmor's
    /// `kernel.apparmor_restrict_unprivileged_userns` sysctl; the
    /// probe checks both that knob and the older
    /// `kernel.unprivileged_userns_clone` (Debian/Ubuntu legacy), and is
    /// `false` if either restricts. `create` refuses only on the legacy
    /// knob: the AppArmor one is lifted by a profile granting `userns`,
    /// which no sysctl shows, so the posture only WARNs on it.
    pub user_namespaces: bool,
    /// Idmapped mounts (kernel 5.12+). Allows the backend to map
    /// the daemon's UID into the container's UID 0 without chowning
    /// the mount source. Soft: falls back to plain user-namespace
    /// remapping when absent.
    pub idmapped_mounts: bool,
}

impl KernelFeatures {
    /// Run the probes. Cheap (a few file reads + an `unshare()`
    /// availability check); call once at backend construction time
    /// and cache the result.
    ///
    /// On non-Linux targets this module isn't compiled; the
    /// `target_os = "linux"` cfg in `backend/mod.rs` gates it.
    pub fn probe() -> Self {
        let (userns_clone_disabled, apparmor_restricts_userns) =
            super::host_posture::probe::userns_sysctls();
        Self {
            cgroup_v2: super::host_posture::probe::cgroup_v2(),
            user_namespaces: !(userns_clone_disabled || apparmor_restricts_userns),
            idmapped_mounts: probe_idmapped_mounts(),
        }
    }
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

/// Whether this host can actually arm a Landlock ruleset.
///
/// Not a kernel-version reading: the answer is what the LSM itself
/// returns, so "the kernel is new enough" and "Landlock works here"
/// stop being the same claim. See [`probe_landlock_support`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandlockSupport {
    /// `landlock_create_ruleset(2)` accepted a ruleset carrying the
    /// full ABI-v1 filesystem access set. The LSM is present, enabled,
    /// and reachable from this process.
    Enforcing,
    /// Landlock is unreachable here — compiled out (`ENOSYS`), absent
    /// from the boot `lsm=` list (`EOPNOTSUPP`), or blocked by an outer
    /// sandbox's seccomp filter. Anything whose confinement rests on
    /// Landlock must refuse rather than proceed.
    Unavailable,
}

/// Probe Landlock by building a ruleset, not by parsing a version.
///
/// **ABI v1 (kernel 5.13) is the floor**, not v2. The 9p share server's
/// confinement rests entirely on the v1 access bits: `Refer`'s absence
/// is *more* restrictive (a v1 domain denies every cross-directory
/// `rename`/`link` outright), `Truncate` is reachable only through an
/// open the v1 bits already gate, and the server issues no `ioctl`. A
/// v1-only kernel therefore confines a share correctly, and the serving
/// thread's `BestEffort` ruleset reports `PartiallyEnforced` there —
/// enforced, not unenforced.
///
/// Two real syscalls through the same crate wrapper that does the
/// enforcing: the ABI version query, then `landlock_create_ruleset`
/// with the v1 attribute set. `CompatLevel::HardRequirement` is what
/// makes the answer a probe — a downgrade becomes an `Err` instead of a
/// silently narrower ruleset. It deliberately stops at `create()`:
/// `restrict_self()` would require `PR_SET_NO_NEW_PRIVS`, which a probe
/// must never set on a daemon thread (this one is called from
/// `FirecrackerBackend::new`, on the daemon's own runtime).
pub fn probe_landlock_support() -> LandlockSupport {
    use landlock::{ABI, Access, AccessFs, CompatLevel, Compatible, Ruleset, RulesetAttr};

    match Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(ABI::V1))
        .and_then(|r| r.create())
    {
        Ok(_ruleset_fd) => LandlockSupport::Enforcing,
        Err(e) => {
            tracing::debug!(error = %e, "landlock unavailable on this host");
            LandlockSupport::Unavailable
        }
    }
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
        let _ = probe_landlock_support();
    }

    /// The probe is a pure observation: repeated calls agree, and it
    /// leaks no fd (the `RulesetCreated` it builds owns the ruleset fd
    /// and drops it), so the daemon may call it per `create` if it ever
    /// needs to.
    ///
    /// This cannot assert the *interesting* property — that the answer
    /// is the LSM's rather than the version parse's — because every
    /// Linux lane this suite runs on is ≥ 5.19, where both answers
    /// agree. Separating them is what the backend seam is for; see
    /// `create_refuses_writable_bind_when_landlock_is_unenforceable`.
    #[test]
    fn landlock_probe_is_a_repeatable_observation() {
        let first = probe_landlock_support();
        assert_eq!(
            first,
            probe_landlock_support(),
            "the probe must be a pure observation — two calls, one answer"
        );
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
