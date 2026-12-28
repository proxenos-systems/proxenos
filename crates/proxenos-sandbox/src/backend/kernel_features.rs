// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The Landlock probe the Firecracker tier's 9p share plane gates on.
//!
//! The container tier's host facts (cgroup v2, the userns sysctls, Landlock's
//! level, systemd, the session bus) live in
//! [`host_posture`](super::host_posture), the ONE source both `create`'s
//! typed refusals and the live test suites' skip predicates read. A
//! `KernelFeatures` snapshot used to sit here, with a `user_namespaces` field
//! that folded the AppArmor knob in and an `idmapped_mounts` field nothing
//! read. Its module doc claimed `create` refused on it, but no production code
//! called it. It was removed in release-readiness T7d.
//!
//! ## Why Landlock is probed, not version-parsed
//!
//! [`probe_landlock_support`] answers a security question: may the
//! Firecracker tier serve a writable host `Bind`, whose opens, creates,
//! removes, renames and links only the 9p serving thread's per-thread Landlock
//! ruleset confines (`backend::fc_shares`)? So it must observe the LSM itself
//! rather than infer it. A `landlock_v2: bool` field, probed by parsing
//! `/proc/sys/kernel/osrelease`, used to sit here. It was written for the youki
//! tier (where landlock is defence-in-depth beneath a mount namespace) and later
//! reused as the 9p tier's gate, where a version parse is not a safety
//! property: a ≥ 5.19 kernel with the LSM compiled out, absent from the boot
//! `lsm=` list, or blocked by an outer seccomp filter passed the gate and was
//! then served unconfined.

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
/// **ABI v1 (kernel 5.13) is the floor**, not v2. For what Landlock confines
/// of the 9p share server (`backend::fc_shares`), the v1 access bits are
/// enough: `Refer`'s absence is *more* restrictive (a v1 domain denies every cross-directory
/// `rename`/`link` outright), `Truncate` is reachable only through an
/// open the v1 bits already gate (the server refuses the access mode that
/// asks for neither read nor write, and on a read-only share an open that
/// empties the file), and the server issues no `ioctl`. A
/// v1-only kernel therefore confines a share correctly, and the serving
/// thread's `BestEffort` ruleset reports `PartiallyEnforced` there —
/// enforced, not unenforced.
///
/// The build itself is [`host_posture::probe::landlock_v1_armed`](super::host_posture::probe::landlock_v1_armed),
/// shared with the container tier's posture and the doctor: two real syscalls
/// through the same crate wrapper that does the enforcing, the ABI version
/// query and then `landlock_create_ruleset` with the v1 attribute set. `CompatLevel::HardRequirement` is what
/// makes the answer a probe — a downgrade becomes an `Err` instead of a
/// silently narrower ruleset. It deliberately stops at `create()`:
/// `restrict_self()` would require `PR_SET_NO_NEW_PRIVS`, which a probe
/// must never set on a daemon thread (this one is called from
/// `FirecrackerBackend::new`, on the daemon's own runtime).
pub fn probe_landlock_support() -> LandlockSupport {
    if super::host_posture::probe::landlock_v1_armed() {
        LandlockSupport::Enforcing
    } else {
        LandlockSupport::Unavailable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
