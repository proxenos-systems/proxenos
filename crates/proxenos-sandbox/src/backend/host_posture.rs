// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The native-Linux container tier's host posture: which mode the daemon
//! runs in, what that mode guarantees about the sandbox rootfs, and which
//! host facts stop it from running a confined sandbox at all (ADR 0008
//! decision 3: degraded hosts are reported, never silently downgraded).
//!
//! [`classify`] is pure and platform-neutral, so every CI lane pins the
//! scenario table; only the probes that fill [`HostFacts`] are
//! `cfg(target_os = "linux")`.
//!
//! **One source, two binaries.** `proxenos-doctor` compiles THIS file via
//! `#[path]` (it is backend-crate-free by design), so the doctor's report
//! and the daemon's startup line cannot drift. Keep the file free of
//! `crate::`/`super::` paths and of dependencies beyond `std`, `landlock`
//! (Linux) and `tracing`.

use std::path::Path;

/// How far this host's Landlock reaches, as the LSM itself answers (never a
/// kernel-version parse).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandlockLevel {
    /// No ruleset can be armed: compiled out, absent from `lsm=`, or blocked
    /// by an outer seccomp filter.
    Unavailable,
    /// ABI 1 or 2 (kernel 5.13–6.1): armed, but `AccessFs::Truncate` (ABI 3)
    /// is not handled, so `truncate()` is not denied.
    NoTruncate,
    /// ABI 3 or later: the entrypoint's read-only partition covers
    /// `truncate()` too, parity with a read-only mount.
    Full,
}

/// The host facts the posture is derived from. Every field is something a
/// create on this host depends on; none is inferred from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostFacts {
    /// The daemon's uid is 0: the cgroupfs driver and a read-only rootfs
    /// mount (`oci_spec::build_root`). Same predicate the backend's driver
    /// selection uses (`host_uid != 0` ⇒ systemd).
    pub root: bool,
    /// What Landlock can arm here.
    pub landlock: LandlockLevel,
    /// `/sys/fs/cgroup` is the unified v2 hierarchy. This build's
    /// libcgroups carries the `v2` and `systemd` features only (workspace
    /// `Cargo.toml`), so a v1 or hybrid host fails in BOTH modes.
    pub cgroup_v2: bool,
    /// `kernel.unprivileged_userns_clone=0` (Debian/Ubuntu legacy): an
    /// unprivileged `CLONE_NEWUSER` is refused outright.
    pub userns_clone_disabled: bool,
    /// `kernel.apparmor_restrict_unprivileged_userns=1` (Ubuntu 24.04+).
    /// NOT decisive: an AppArmor profile for proxd that grants `userns`
    /// lifts it, and no sysctl shows that.
    pub apparmor_restricts_userns: bool,
    /// The user session bus resolves the way libcgroups 0.6.0 resolves it
    /// ([`session_bus_reachable`]).
    pub session_bus: bool,
    /// `busctl` is on PATH: libcgroups' session connection runs
    /// `busctl --user status` to learn the bus owner's uid.
    pub busctl: bool,
}

/// Which mode the daemon runs the container tier in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// uid 0.
    Root,
    /// Any other uid (ADR 0008: the default posture).
    Rootless,
}

impl Mode {
    /// The log/doctor spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Root => "root",
            Mode::Rootless => "rootless",
        }
    }
}

/// What a sandbox's rootfs is held read-only by, in this mode on this host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guarantee {
    /// Root: the read-only mount, with Landlock beneath it.
    MountAndLandlock,
    /// Root on a host that cannot arm Landlock: the mount alone.
    MountOnly,
    /// Rootless, Landlock ABI ≥ 3: Landlock alone, at mount parity.
    Landlock,
    /// Rootless, Landlock ABI 1–2: Landlock alone, `truncate()` not denied.
    LandlockExceptTruncate,
    /// Container sandboxes are refused on this host.
    None,
}

impl Guarantee {
    /// The log/doctor wording.
    pub fn describe(self) -> &'static str {
        match self {
            Guarantee::MountAndLandlock => {
                "sandbox rootfs read-only by mount, with Landlock as defence in depth"
            }
            Guarantee::MountOnly => "sandbox rootfs read-only by mount (no Landlock layer)",
            Guarantee::Landlock => {
                "sandbox rootfs read-only by Landlock (parity with a read-only mount)"
            }
            Guarantee::LandlockExceptTruncate => {
                "sandbox rootfs read-only by Landlock, except truncate()"
            }
            Guarantee::None => "none: container sandboxes are refused on this host",
        }
    }
}

/// A caveat the mode carries on this host; sandboxes still run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Residual {
    /// Rootless on Landlock ABI 1–2.
    TruncateNotDenied,
    /// Root on a host that cannot arm Landlock.
    NoLandlockLayer,
    /// Rootless under the AppArmor sysctl: presumed restricted.
    UsernsPresumedRestricted,
    /// Root mode itself: not a host fact but the project's own record. No
    /// seat runs root and a root create failed on odin (future/0248), so a
    /// root posture never reads as a clean bill of health until a root run
    /// is measured.
    RootModeUnvalidated,
}

impl Residual {
    /// What the caveat means and how to remove it.
    pub fn describe(self) -> &'static str {
        match self {
            Residual::TruncateNotDenied => {
                "Landlock on this kernel (ABI below 3, kernel before 6.2) cannot deny \
                 truncate(), so a sandbox can truncate a file on its read-only rootfs. \
                 Fix: kernel 6.2 or later, or run proxd as root (the root unit)."
            }
            Residual::NoLandlockLayer => {
                "Landlock cannot be armed on this host. The read-only rootfs mount still \
                 holds; the Landlock layer beneath it is absent. Fix: a kernel with \
                 Landlock enabled (`landlock` in the lsm= boot list)."
            }
            Residual::UsernsPresumedRestricted => {
                "kernel.apparmor_restrict_unprivileged_userns=1 blocks unprivileged user \
                 namespaces unless an AppArmor profile for proxd grants `userns`; if none \
                 does, sandbox creates fail. Fix: an AppArmor profile for proxd allowing \
                 `userns`, or sysctl kernel.apparmor_restrict_unprivileged_userns=0."
            }
            Residual::RootModeUnvalidated => {
                "root mode is unvalidated: no seat runs it, and a root container create \
                 has failed at youki's exec stage on a measured host (future/0248). Fix: \
                 run proxd rootless (the shipped systemd --user unit)."
            }
        }
    }
}

/// A host fact that stops this mode from running a confined container
/// sandbox; a create refuses `unavailable` naming it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Either mode: not the unified cgroup v2 hierarchy.
    NoCgroupV2,
    /// Rootless: `kernel.unprivileged_userns_clone=0`.
    UsernsDisabled,
    /// Rootless: Landlock is the rootfs's only read-only layer, and it
    /// cannot be armed (the entrypoint would exit 64 before any exec).
    NoLandlock,
    /// Rootless: no user session bus for the systemd cgroup driver.
    NoSessionBus,
    /// Rootless: no `busctl` for the systemd cgroup driver.
    NoBusctl,
}

impl Refusal {
    /// What is missing and how to fix it.
    pub fn describe(self) -> &'static str {
        match self {
            Refusal::NoCgroupV2 => {
                "/sys/fs/cgroup is not the unified cgroup v2 hierarchy, and this build's \
                 cgroup driver supports v2 only. Fix: boot with \
                 systemd.unified_cgroup_hierarchy=1."
            }
            Refusal::UsernsDisabled => {
                "kernel.unprivileged_userns_clone=0 disables unprivileged user namespaces. \
                 Fix: sysctl kernel.unprivileged_userns_clone=1, or run proxd as root \
                 (the root unit)."
            }
            Refusal::NoLandlock => {
                "Landlock cannot be armed on this host, and a rootless daemon's read-only \
                 sandbox rootfs rests on Landlock alone. Fix: a kernel with Landlock \
                 enabled (`landlock` in the lsm= boot list), or run proxd as root \
                 (the root unit)."
            }
            Refusal::NoSessionBus => {
                "no user session bus is reachable (DBUS_SESSION_BUS_ADDRESS, or \
                 $XDG_RUNTIME_DIR/bus), and a rootless daemon creates sandbox cgroups \
                 through systemd --user. Fix: run proxd as a systemd --user unit with \
                 lingering enabled (loginctl enable-linger), or run proxd as root \
                 (the root unit)."
            }
            Refusal::NoBusctl => {
                "`busctl` is not on proxd's PATH, and the rootless cgroup driver runs \
                 `busctl --user status` to find the bus owner. Fix: install systemd's \
                 busctl, or add its directory to the unit's PATH."
            }
        }
    }
}

/// The classified posture: mode, guarantee, caveats, and refusals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posture {
    /// The mode.
    pub mode: Mode,
    /// What holds the sandbox rootfs read-only.
    pub guarantee: Guarantee,
    /// Caveats on a host that still runs sandboxes.
    pub residuals: Vec<Residual>,
    /// Every reason a create refuses; empty means creates proceed.
    pub refusals: Vec<Refusal>,
}

impl Posture {
    /// The refusal text a create returns, or `None` when creates proceed.
    pub fn refusal_message(&self) -> Option<String> {
        if self.refusals.is_empty() {
            return None;
        }
        let reasons: Vec<&str> = self.refusals.iter().map(|r| r.describe()).collect();
        Some(format!(
            "this {} daemon cannot run a confined container sandbox: {}",
            self.mode.as_str(),
            reasons.join(" ")
        ))
    }

    /// Log the posture once: INFO when the mode carries no caveat, WARN
    /// otherwise (the swap-probe shape: one line per start).
    pub fn log(&self) {
        let residuals: Vec<&str> = self.residuals.iter().map(|r| r.describe()).collect();
        let refusals: Vec<&str> = self.refusals.iter().map(|r| r.describe()).collect();
        if residuals.is_empty() && refusals.is_empty() {
            tracing::info!(
                mode = self.mode.as_str(),
                guarantee = self.guarantee.describe(),
                "native-Linux sandbox posture"
            );
        } else {
            tracing::warn!(
                mode = self.mode.as_str(),
                guarantee = self.guarantee.describe(),
                residuals = residuals.join(" | "),
                refusals = refusals.join(" | "),
                "native-Linux sandbox posture is degraded on this host"
            );
        }
    }
}

/// The scenario table (ADR 0008 decision 3), as a pure function.
pub fn classify(f: &HostFacts) -> Posture {
    let mut residuals = Vec::new();
    let mut refusals = Vec::new();
    if !f.cgroup_v2 {
        refusals.push(Refusal::NoCgroupV2);
    }
    let mode = if f.root { Mode::Root } else { Mode::Rootless };
    let guarantee = match mode {
        Mode::Root => {
            residuals.push(Residual::RootModeUnvalidated);
            if f.landlock == LandlockLevel::Unavailable {
                residuals.push(Residual::NoLandlockLayer);
                Guarantee::MountOnly
            } else {
                Guarantee::MountAndLandlock
            }
        }
        Mode::Rootless => {
            if f.userns_clone_disabled {
                refusals.push(Refusal::UsernsDisabled);
            } else if f.apparmor_restricts_userns {
                residuals.push(Residual::UsernsPresumedRestricted);
            }
            if !f.session_bus {
                refusals.push(Refusal::NoSessionBus);
            }
            if !f.busctl {
                refusals.push(Refusal::NoBusctl);
            }
            match f.landlock {
                LandlockLevel::Unavailable => {
                    refusals.push(Refusal::NoLandlock);
                    Guarantee::None
                }
                LandlockLevel::NoTruncate => {
                    residuals.push(Residual::TruncateNotDenied);
                    Guarantee::LandlockExceptTruncate
                }
                LandlockLevel::Full => Guarantee::Landlock,
            }
        }
    };
    let guarantee = if refusals.is_empty() {
        guarantee
    } else {
        Guarantee::None
    };
    Posture {
        mode,
        guarantee,
        residuals,
        refusals,
    }
}

/// Whether libcgroups 0.6.0 would find a session bus, mirroring its
/// `get_session_bus_address` exactly (`systemd/dbus_native/dbus.rs`): a SET
/// `DBUS_SESSION_BUS_ADDRESS` decides alone (any `;`-separated
/// `unix:path=` entry that exists, or any `unix:abstract=` entry; there is
/// no fallback when none qualifies); otherwise `$XDG_RUNTIME_DIR/bus` must
/// exist. Pure over its inputs so the table pins it.
pub fn session_bus_reachable(
    dbus_session_bus_address: Option<&str>,
    xdg_runtime_dir: Option<&str>,
    exists: impl Fn(&Path) -> bool,
) -> bool {
    if let Some(list) = dbus_session_bus_address {
        return list.split(';').any(|addr| {
            if let Some(path) = addr.strip_prefix("unix:path=") {
                exists(Path::new(path))
            } else {
                addr.starts_with("unix:abstract=")
            }
        });
    }
    match xdg_runtime_dir {
        Some(dir) => exists(Path::new(&format!("{dir}/bus"))),
        None => false,
    }
}

/// Whether an executable `name` resolves on `path_var` (colon-separated).
/// An unset PATH searches `/usr/bin:/bin`, the libc `_CS_PATH` default a
/// `Command` spawn falls back to (approximate: a systemd unit always sets
/// PATH). Pure over its inputs.
pub fn on_path(name: &str, path_var: Option<&str>, is_executable: impl Fn(&Path) -> bool) -> bool {
    path_var
        .unwrap_or("/usr/bin:/bin")
        .split(':')
        .filter(|dir| !dir.is_empty())
        .any(|dir| is_executable(&Path::new(dir).join(name)))
}

/// Parse a `0`/`1` sysctl body: `Some(true)` for `1`, `Some(false)` for
/// `0`, `None` for anything else (absent knob, unreadable, garbage).
pub fn sysctl_flag(body: Option<&str>) -> Option<bool> {
    match body.map(str::trim) {
        Some("1") => Some(true),
        Some("0") => Some(false),
        _ => None,
    }
}

/// The Linux probes that fill [`HostFacts`].
#[cfg(target_os = "linux")]
pub mod probe {
    use super::{HostFacts, LandlockLevel, on_path, session_bus_reachable, sysctl_flag};
    use std::path::Path;

    /// Probe every fact. `root` is the caller's (the backend's `host_uid`).
    pub fn host_facts(root: bool) -> HostFacts {
        let (userns_clone_disabled, apparmor_restricts_userns) = userns_sysctls();
        HostFacts {
            root,
            landlock: landlock_level(),
            cgroup_v2: cgroup_v2(),
            userns_clone_disabled,
            apparmor_restricts_userns,
            session_bus: session_bus(),
            busctl: busctl(),
        }
    }

    /// `/sys/fs/cgroup` is the v2 unified mount: only v2 has
    /// `cgroup.controllers` at the root (v1/hybrid hold per-controller dirs).
    pub fn cgroup_v2() -> bool {
        Path::new("/sys/fs/cgroup/cgroup.controllers").exists()
    }

    /// `(unprivileged_userns_clone == 0, apparmor_restrict_unprivileged_userns == 1)`.
    /// An absent knob (Fedora has neither) restricts nothing.
    pub fn userns_sysctls() -> (bool, bool) {
        let read = |p: &str| std::fs::read_to_string(p).ok();
        let clone = sysctl_flag(read("/proc/sys/kernel/unprivileged_userns_clone").as_deref());
        let apparmor =
            sysctl_flag(read("/proc/sys/kernel/apparmor_restrict_unprivileged_userns").as_deref());
        (clone == Some(false), apparmor == Some(true))
    }

    /// The LSM's own answer, in two `HardRequirement` ruleset builds: ABI v1
    /// (armed at all) then ABI v3 (`Truncate` handled). Stops at `create()`:
    /// `restrict_self()` needs `PR_SET_NO_NEW_PRIVS`, which a probe must
    /// never set on the calling thread.
    pub fn landlock_level() -> LandlockLevel {
        use landlock::{ABI, Access, AccessFs, CompatLevel, Compatible, Ruleset, RulesetAttr};
        let armed = |abi| {
            Ruleset::default()
                .set_compatibility(CompatLevel::HardRequirement)
                .handle_access(AccessFs::from_all(abi))
                .and_then(|r| r.create())
                .is_ok()
        };
        if !armed(ABI::V1) {
            LandlockLevel::Unavailable
        } else if armed(ABI::V3) {
            LandlockLevel::Full
        } else {
            LandlockLevel::NoTruncate
        }
    }

    /// [`session_bus_reachable`] over this process's environment.
    pub fn session_bus() -> bool {
        session_bus_reachable(
            std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().as_deref(),
            std::env::var("XDG_RUNTIME_DIR").ok().as_deref(),
            |p| p.exists(),
        )
    }

    /// `busctl` resolves on this process's PATH.
    pub fn busctl() -> bool {
        use std::os::unix::fs::PermissionsExt;
        on_path("busctl", std::env::var("PATH").ok().as_deref(), |p| {
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R2: rootless on a fully capable host.
    fn capable_rootless() -> HostFacts {
        HostFacts {
            root: false,
            landlock: LandlockLevel::Full,
            cgroup_v2: true,
            userns_clone_disabled: false,
            apparmor_restricts_userns: false,
            session_bus: true,
            busctl: true,
        }
    }

    /// The scenario table, one row per (mode × host condition). Each row
    /// names the facts it flips from R2 and the full expected posture.
    #[test]
    fn scenario_table() {
        use Guarantee as G;
        use Refusal as F;
        use Residual as R;
        let r2 = capable_rootless();
        let root = HostFacts { root: true, ..r2 };
        type Row = (
            &'static str,
            HostFacts,
            Mode,
            Guarantee,
            Vec<Residual>,
            Vec<Refusal>,
        );
        let rows: Vec<Row> = vec![
            (
                "R1 root",
                root,
                Mode::Root,
                G::MountAndLandlock,
                vec![R::RootModeUnvalidated],
                vec![],
            ),
            (
                "R1 root, no Landlock",
                HostFacts {
                    landlock: LandlockLevel::Unavailable,
                    ..root
                },
                Mode::Root,
                G::MountOnly,
                vec![R::RootModeUnvalidated, R::NoLandlockLayer],
                vec![],
            ),
            (
                // Root needs neither the session bus, busctl, nor an
                // unprivileged userns: the facts are ignored.
                "R1 root, no bus/busctl, userns sysctls set",
                HostFacts {
                    session_bus: false,
                    busctl: false,
                    userns_clone_disabled: true,
                    apparmor_restricts_userns: true,
                    ..root
                },
                Mode::Root,
                G::MountAndLandlock,
                vec![R::RootModeUnvalidated],
                vec![],
            ),
            (
                "R1 root, cgroup v1",
                HostFacts {
                    cgroup_v2: false,
                    ..root
                },
                Mode::Root,
                G::None,
                vec![R::RootModeUnvalidated],
                vec![F::NoCgroupV2],
            ),
            (
                "R2 rootless capable",
                r2,
                Mode::Rootless,
                G::Landlock,
                vec![],
                vec![],
            ),
            (
                "R3 rootless, Landlock ABI 1-2",
                HostFacts {
                    landlock: LandlockLevel::NoTruncate,
                    ..r2
                },
                Mode::Rootless,
                G::LandlockExceptTruncate,
                vec![R::TruncateNotDenied],
                vec![],
            ),
            (
                "R4 rootless, no Landlock",
                HostFacts {
                    landlock: LandlockLevel::Unavailable,
                    ..r2
                },
                Mode::Rootless,
                G::None,
                vec![],
                vec![F::NoLandlock],
            ),
            (
                "R5 rootless, no session bus",
                HostFacts {
                    session_bus: false,
                    ..r2
                },
                Mode::Rootless,
                G::None,
                vec![],
                vec![F::NoSessionBus],
            ),
            (
                "R5 rootless, no busctl",
                HostFacts {
                    busctl: false,
                    ..r2
                },
                Mode::Rootless,
                G::None,
                vec![],
                vec![F::NoBusctl],
            ),
            (
                "R6 rootless, unprivileged_userns_clone=0",
                HostFacts {
                    userns_clone_disabled: true,
                    ..r2
                },
                Mode::Rootless,
                G::None,
                vec![],
                vec![F::UsernsDisabled],
            ),
            (
                // The decisive sysctl wins; the AppArmor presumption adds
                // nothing on top of a refusal.
                "R6 rootless, both userns sysctls",
                HostFacts {
                    userns_clone_disabled: true,
                    apparmor_restricts_userns: true,
                    ..r2
                },
                Mode::Rootless,
                G::None,
                vec![],
                vec![F::UsernsDisabled],
            ),
            (
                "R6a rootless, AppArmor userns restriction",
                HostFacts {
                    apparmor_restricts_userns: true,
                    ..r2
                },
                Mode::Rootless,
                G::Landlock,
                vec![R::UsernsPresumedRestricted],
                vec![],
            ),
            (
                "R7 rootless, cgroup v1",
                HostFacts {
                    cgroup_v2: false,
                    ..r2
                },
                Mode::Rootless,
                G::None,
                vec![],
                vec![F::NoCgroupV2],
            ),
            (
                // A residual still reports beside a refusal: the operator
                // learns the truncate gap before fixing the bus.
                "rootless, Landlock ABI 1-2 and no bus",
                HostFacts {
                    landlock: LandlockLevel::NoTruncate,
                    session_bus: false,
                    ..r2
                },
                Mode::Rootless,
                G::None,
                vec![R::TruncateNotDenied],
                vec![F::NoSessionBus],
            ),
            (
                "rootless, nothing works",
                HostFacts {
                    root: false,
                    landlock: LandlockLevel::Unavailable,
                    cgroup_v2: false,
                    userns_clone_disabled: true,
                    apparmor_restricts_userns: false,
                    session_bus: false,
                    busctl: false,
                },
                Mode::Rootless,
                G::None,
                vec![],
                vec![
                    F::NoCgroupV2,
                    F::UsernsDisabled,
                    F::NoSessionBus,
                    F::NoBusctl,
                    F::NoLandlock,
                ],
            ),
        ];
        for (name, facts, mode, guarantee, residuals, refusals) in rows {
            let want = Posture {
                mode,
                guarantee,
                residuals,
                refusals,
            };
            assert_eq!(classify(&facts), want, "{name}");
            assert_eq!(
                want.refusal_message().is_some(),
                !want.refusals.is_empty(),
                "{name}: a refusal message exists iff a refusal does"
            );
        }
    }

    #[test]
    fn refusal_message_names_mode_and_every_remedy() {
        let p = classify(&HostFacts {
            session_bus: false,
            landlock: LandlockLevel::Unavailable,
            ..capable_rootless()
        });
        let msg = p.refusal_message().expect("refused");
        assert!(msg.starts_with("this rootless daemon cannot run a confined container sandbox: "));
        assert!(msg.contains("loginctl enable-linger"), "{msg}");
        assert!(msg.contains("lsm= boot list"), "{msg}");
        assert_eq!(classify(&capable_rootless()).refusal_message(), None);
    }

    #[test]
    fn every_remedy_names_a_fix() {
        let residuals = [
            Residual::TruncateNotDenied,
            Residual::NoLandlockLayer,
            Residual::UsernsPresumedRestricted,
            Residual::RootModeUnvalidated,
        ];
        for r in residuals {
            assert!(r.describe().contains("Fix: "), "{r:?}");
        }
        let refusals = [
            Refusal::NoCgroupV2,
            Refusal::UsernsDisabled,
            Refusal::NoLandlock,
            Refusal::NoSessionBus,
            Refusal::NoBusctl,
        ];
        for r in refusals {
            assert!(r.describe().contains("Fix: "), "{r:?}");
        }
    }

    #[test]
    fn session_bus_mirrors_libcgroups() {
        let exists = |p: &Path| p == Path::new("/run/user/1000/bus");
        let rows: &[(&str, Option<&str>, Option<&str>, bool)] = &[
            (
                "path exists",
                Some("unix:path=/run/user/1000/bus"),
                None,
                true,
            ),
            ("path missing", Some("unix:path=/nope"), None, false),
            ("abstract", Some("unix:abstract=/tmp/dbus-x"), None, true),
            (
                "second entry",
                Some("unix:path=/nope;unix:path=/run/user/1000/bus"),
                None,
                true,
            ),
            // libcgroups does not split off `,guid=`: the joined string is
            // stat'ed as a path and does not exist.
            (
                "guid suffix",
                Some("unix:path=/run/user/1000/bus,guid=ab"),
                None,
                false,
            ),
            (
                "unix:runtime= unsupported",
                Some("unix:runtime=yes"),
                None,
                false,
            ),
            // A SET address decides alone: no XDG fallback.
            (
                "set but invalid, xdg ok",
                Some("unix:path=/nope"),
                Some("/run/user/1000"),
                false,
            ),
            ("xdg bus exists", None, Some("/run/user/1000"), true),
            ("xdg bus missing", None, Some("/run/user/2000"), false),
            ("neither", None, None, false),
        ];
        for (name, dbus, xdg, want) in rows {
            assert_eq!(session_bus_reachable(*dbus, *xdg, exists), *want, "{name}");
        }
    }

    #[test]
    fn on_path_searches_each_entry() {
        let exe = |p: &Path| p == Path::new("/usr/bin/busctl");
        assert!(on_path("busctl", Some("/usr/local/bin:/usr/bin"), exe));
        assert!(!on_path("busctl", Some("/usr/local/bin:/opt/bin"), exe));
        assert!(!on_path("busctl", Some(""), exe));
        assert!(
            on_path("busctl", None, exe),
            "unset PATH searches /usr/bin:/bin"
        );
    }

    #[test]
    fn sysctl_flag_parses_only_zero_and_one() {
        assert_eq!(sysctl_flag(Some("1\n")), Some(true));
        assert_eq!(sysctl_flag(Some("0\n")), Some(false));
        assert_eq!(sysctl_flag(Some("2")), None);
        assert_eq!(sysctl_flag(None), None);
    }
}
