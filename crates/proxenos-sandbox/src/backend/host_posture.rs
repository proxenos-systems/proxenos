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
//! `crate::`/`super::` paths and of dependencies beyond `std`, `landlock` and
//! `rustix` (both Linux) and `tracing`.

use std::path::{Path, PathBuf};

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
    /// `truncate()` too (metadata writes stay outside Landlock's reach).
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
    /// The probing process's own AppArmor label: proxd's in the daemon,
    /// whether the profile Proxenos ships (future/0278) is the one the kernel
    /// attached at exec. The doctor reads its own, which is never that one.
    pub apparmor_label: AppArmorLabel,
    /// The user session bus resolves the way libcgroups 0.7.0 resolves it
    /// ([`session_bus_reachable`]).
    pub session_bus: bool,
    /// `busctl` is on PATH: libcgroups' session connection runs
    /// `busctl --user status` to learn the bus owner's uid.
    pub busctl: bool,
    /// `user.max_user_namespaces=0` (the Fedora/RHEL knob; any distro): no
    /// process may create a user namespace, root included, and every
    /// container this backend builds has one (`oci_spec::build_linux`).
    pub max_user_namespaces_zero: bool,
    /// systemd is the init: `/run/systemd/system` is a directory, the test
    /// libcgroups' `systemd::booted()` makes. Without it a rootless create
    /// fails in libcgroups' systemd manager (0.6.0 panicked there).
    pub systemd_booted: bool,
    /// uid 0 inside a user namespace that does not map the whole uid range
    /// (a toolbox or rootless-podman shell). proxd picks root mode from uid
    /// 0, but libcgroups and libcontainer treat it as rootless.
    pub root_in_user_namespace: bool,
    /// A non-blocking pidfd opens (`probe::own_pidfd`). proxd watches every
    /// container through one, opened only after the container has started.
    pub pidfd: bool,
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
    /// The read-only mount, with Landlock beneath it (either mode; a
    /// rootless daemon's mount is `oci_spec::rootfs_ro_mount`).
    MountAndLandlock,
    /// Root on a host that cannot arm Landlock: the mount alone.
    MountOnly,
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
            Guarantee::None => "none: container sandboxes are refused on this host",
        }
    }
}

/// A caveat the mode carries on this host; sandboxes still run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Residual {
    /// Root on a host that cannot arm Landlock.
    NoLandlockLayer,
    /// Rootless under the AppArmor sysctl: presumed restricted.
    UsernsPresumedRestricted,
    /// Root mode, but uid 0 inside a non-initial user namespace.
    RootInUserNamespace,
    /// Root mode itself: not a host fact but the project's own ruling. Root is
    /// UNSUPPORTED for this release (operator, 2026-10-15): a root proxd
    /// serves root clients only, and a root create failed on odin
    /// (future/0248). A root posture never reads as a clean bill of health;
    /// the way back is future/0248 + future/0276.
    RootModeUnsupported,
}

impl Residual {
    /// What the caveat means and how to remove it.
    pub fn describe(self) -> &'static str {
        match self {
            Residual::NoLandlockLayer => {
                "Landlock cannot be armed on this host. The read-only rootfs mount still \
                 holds; the Landlock layer beneath it is absent. Fix: a kernel with \
                 Landlock enabled (`landlock` in the lsm= boot list)."
            }
            Residual::UsernsPresumedRestricted => {
                "kernel.apparmor_restrict_unprivileged_userns=1 blocks unprivileged user \
                 namespaces unless an AppArmor profile for proxd grants `userns`; if none \
                 does, sandbox creates fail. Fix: load the profile the Proxenos app writes \
                 for proxd (`sudo install -m 0644 <state_dir>/apparmor/proxd \
                 /etc/apparmor.d/proxd && sudo apparmor_parser -r /etc/apparmor.d/proxd`, \
                 then restart proxd), which lifts the restriction for proxd and the \
                 programs it starts (and for anything running as you that replaces that \
                 binary); or sysctl kernel.apparmor_restrict_unprivileged_userns=0, which \
                 lifts it for every user's processes."
            }
            Residual::RootInUserNamespace => {
                "proxd runs as uid 0 inside a user namespace (a toolbox or rootless \
                 podman shell): it picks root mode, but its cgroup and container \
                 libraries treat the process as rootless, so creates are likely to \
                 fail. Fix: run proxd as a normal user, outside the container."
            }
            Residual::RootModeUnsupported => {
                "root mode is unsupported in this release: a root proxd serves only root \
                 clients, so the app, the CLI and every harness would run as root, and a \
                 root container create has failed at youki's exec stage on a measured host \
                 (future/0248). Fix: run proxd rootless (the shipped systemd --user unit)."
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
    /// Rootless: Landlock cannot be armed. The rootfs is still a read-only
    /// mount, but the rootless posture requires the Landlock layer beneath it
    /// (`/dev` and the other writable mounts rely on it).
    NoLandlock,
    /// Rootless: no user session bus for the systemd cgroup driver.
    NoSessionBus,
    /// Rootless: no `busctl` for the systemd cgroup driver.
    NoBusctl,
    /// Either mode: `user.max_user_namespaces=0`.
    UsernsMaxZero,
    /// Rootless: systemd is not the init (libcgroups would refuse).
    NoSystemd,
    /// Either mode: no non-blocking pidfd (owed/release-readiness/t11/03).
    NoPidfd,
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
                 Fix: sysctl kernel.unprivileged_userns_clone=1."
            }
            Refusal::NoLandlock => {
                "Landlock cannot be armed on this host, and a rootless daemon requires it \
                 beneath the read-only sandbox rootfs. Fix: a kernel with Landlock \
                 enabled (`landlock` in the lsm= boot list)."
            }
            Refusal::NoSessionBus => {
                "no user session bus is reachable (DBUS_SESSION_BUS_ADDRESS, or \
                 $XDG_RUNTIME_DIR/bus), and a rootless daemon creates sandbox cgroups \
                 through systemd --user. Fix: run proxd as a systemd --user unit with \
                 lingering enabled (loginctl enable-linger)."
            }
            Refusal::NoBusctl => {
                "`busctl` is not on proxd's PATH, and the rootless cgroup driver runs \
                 `busctl --user status` to find the bus owner. Fix: install systemd's \
                 busctl, or add its directory to the unit's PATH."
            }
            Refusal::UsernsMaxZero => {
                "user.max_user_namespaces=0 forbids every user namespace, and each \
                 container sandbox runs in one. Fix: sysctl user.max_user_namespaces to a \
                 positive value (the kernel default is in the thousands)."
            }
            Refusal::NoSystemd => {
                "systemd is not this host's init (/run/systemd/system is absent), and a \
                 rootless daemon creates sandbox cgroups through systemd --user. Fix: run \
                 proxd on a systemd host, as a systemd --user unit."
            }
            Refusal::NoPidfd => {
                "proxd cannot open a pidfd on this host (pidfd_open with PIDFD_NONBLOCK), and \
                 it watches every container sandbox through one. Fix: Linux 5.10 or later, \
                 and a seccomp profile for proxd that allows pidfd_open."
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

    /// Which startup line this posture earns (release-readiness T7f). With
    /// the container tier off, its host caveats are not this start's news —
    /// the doctor reports them — except root mode, which WARNs at every start
    /// whatever the tier (the project's ruling, not a host fact).
    pub fn startup_line(&self, container_allowed: bool) -> StartupLine {
        if !container_allowed {
            return StartupLine::Off {
                root_unsupported: self.residuals.contains(&Residual::RootModeUnsupported),
            };
        }
        if self.residuals.is_empty() && self.refusals.is_empty() {
            StartupLine::Clean
        } else {
            StartupLine::Degraded
        }
    }

    /// Log the posture once: INFO when the mode carries no caveat, WARN
    /// otherwise (the swap-probe shape: one line per start). With the
    /// container tier off, one line saying so, naming the opt-in.
    pub fn log(&self, container_allowed: bool) {
        let residuals: Vec<&str> = self.residuals.iter().map(|r| r.describe()).collect();
        let refusals: Vec<&str> = self.refusals.iter().map(|r| r.describe()).collect();
        let line = self.startup_line(container_allowed);
        // `tracing` fixes an event's level at compile time, so the tabled
        // [`StartupLine::level`] picks between two events.
        macro_rules! at_its_level {
            ($($event:tt)*) => {
                if line.level() == tracing::Level::WARN {
                    tracing::warn!($($event)*)
                } else {
                    tracing::info!($($event)*)
                }
            };
        }
        match line {
            StartupLine::Off {
                root_unsupported: false,
            } => at_its_level!(
                container_tier = "off (opt-in)",
                "native-Linux container tier: {CONTAINER_OPT_IN_RULE}; `proxenos-doctor \
                 sandbox` reports this host's container prerequisites"
            ),
            StartupLine::Off {
                root_unsupported: true,
            } => at_its_level!(
                container_tier = "off (opt-in)",
                mode = self.mode.as_str(),
                residual = Residual::RootModeUnsupported.describe(),
                "native-Linux container tier: {CONTAINER_OPT_IN_RULE}; this daemon runs as root"
            ),
            StartupLine::Clean => at_its_level!(
                container_tier = "on",
                mode = self.mode.as_str(),
                guarantee = self.guarantee.describe(),
                "native-Linux sandbox posture"
            ),
            StartupLine::Degraded => at_its_level!(
                container_tier = "on",
                mode = self.mode.as_str(),
                guarantee = self.guarantee.describe(),
                residuals = residuals.join(" | "),
                refusals = refusals.join(" | "),
                "native-Linux sandbox posture is degraded on this host"
            ),
        }
    }
}

/// The container-tier opt-in rule (release-readiness T7f, ADR 0038), shared
/// verbatim by proxd's startup line and `proxenos-doctor sandbox`, which
/// prints it without reading the file.
pub const CONTAINER_OPT_IN_RULE: &str = "off unless enabled — the container tier is opt-in: \
     set `allow_container = true` under `[sandbox]` in the daemon's \
     `<state_dir>/config.toml` and restart proxd";

/// The longest path, in bytes, Linux binds a Unix socket at: `sun_path` holds
/// 108, the terminating NUL included.
pub const MAX_SOCKET_PATH_BYTES: usize = 107;

/// Why a sandbox whose longest socket is at `longest` cannot be created, with
/// the fix; `None` when the path fits. Both Linux tiers refuse with it.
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

/// The startup line's shape (release-readiness T7f).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupLine {
    /// Container tier on, no caveat: INFO.
    Clean,
    /// Container tier on, with caveats or refusals: WARN.
    Degraded,
    /// Container tier off: INFO naming the opt-in, or WARN when the daemon
    /// runs as root (root mode is unsupported whatever the tier).
    Off {
        /// The root-mode residual is present.
        root_unsupported: bool,
    },
}

impl StartupLine {
    /// The level [`Posture::log`] writes this line at.
    pub fn level(self) -> tracing::Level {
        match self {
            StartupLine::Clean
            | StartupLine::Off {
                root_unsupported: false,
            } => tracing::Level::INFO,
            StartupLine::Degraded
            | StartupLine::Off {
                root_unsupported: true,
            } => tracing::Level::WARN,
        }
    }
}

/// The `unavailable` text for a rootless create that failed inside
/// libcontainer on a host under the AppArmor userns restriction (row R6a;
/// operator ruling of 2026-10-15, option B). Hedged on purpose: the sysctl
/// makes AppArmor the likely cause, not a proven one, and the failure's own
/// detail goes to proxd's log. `profile` is the profile the app wrote for this
/// proxd (`<state_dir>/apparmor/proxd`, future/0278) when it exists. The
/// decisive probe is future/0279.
pub fn apparmor_likely_cause(detail_logged: bool, profile: Option<&Path>) -> String {
    let load = match profile {
        Some(p) => format!(
            "load the profile written for this proxd (`sudo install -m 0644 '{}' \
             /etc/apparmor.d/proxd && sudo apparmor_parser -r /etc/apparmor.d/proxd`), then \
             restart proxd; it lifts the restriction for proxd and the programs it starts \
             (and for anything running as you that replaces that binary)",
            p.display()
        ),
        None => "an AppArmor profile for proxd allowing `userns` (Proxenos ships one: \
                 `usr/share/proxenos/apparmor/proxd` inside the AppImage, or \
                 `assets/apparmor/proxd` in its source; add your proxd's path to its \
                 `@{proxd_paths}` first), then restart proxd"
            .to_string(),
    };
    format!(
        "the container create failed inside libcontainer; likely cause: AppArmor's \
         unprivileged-userns restriction is active on this host \
         (kernel.apparmor_restrict_unprivileged_userns=1) and proxd's AppArmor label does not \
         show the profile Proxenos ships. Fix: {load}; or, if you run your own `proxd` \
         profile, add `userns` to it; or sysctl kernel.apparmor_restrict_unprivileged_userns=0, \
         which lifts it for every user's processes.{}",
        if detail_logged {
            " The failure's detail is in proxd's log."
        } else {
            ""
        }
    )
}

/// Whether a rootless create's libcontainer failure is relabelled with
/// [`apparmor_likely_cause`] (row R6a, option B): rootless, under the AppArmor
/// userns restriction, and proxd's label not exactly the shipped profile's
/// (future/0278; operator ruling, 2026-10-21: only that exact label is known
/// to grant `userns`, so any other profile, or an unreadable label, keeps the
/// hint). The caller appends the swap-accounting note when that presumption
/// fired too, so the client sees every likely cause.
pub fn relabel_as_apparmor(f: &HostFacts) -> bool {
    !f.root && userns_presumed_restricted(f)
}

/// The AppArmor sysctl is set and proxd's label is not exactly the shipped
/// profile's, the one label known to grant `userns`: the ONE rule both the
/// rootless caveat ([`classify`]) and the create relabel
/// ([`relabel_as_apparmor`]) read, so the two cannot drift apart.
fn userns_presumed_restricted(f: &HostFacts) -> bool {
    f.apparmor_restricts_userns && f.apparmor_label != AppArmorLabel::Shipped
}

/// The scenario table (ADR 0008 decision 3), as a pure function.
pub fn classify(f: &HostFacts) -> Posture {
    let mut residuals = Vec::new();
    let mut refusals = Vec::new();
    if !f.cgroup_v2 {
        refusals.push(Refusal::NoCgroupV2);
    }
    if f.max_user_namespaces_zero {
        refusals.push(Refusal::UsernsMaxZero);
    }
    if !f.pidfd {
        refusals.push(Refusal::NoPidfd);
    }
    let mode = if f.root { Mode::Root } else { Mode::Rootless };
    let guarantee = match mode {
        Mode::Root => {
            residuals.push(Residual::RootModeUnsupported);
            if f.root_in_user_namespace {
                residuals.push(Residual::RootInUserNamespace);
            }
            if f.landlock == LandlockLevel::Unavailable {
                residuals.push(Residual::NoLandlockLayer);
                Guarantee::MountOnly
            } else {
                Guarantee::MountAndLandlock
            }
        }
        Mode::Rootless => {
            if !f.systemd_booted {
                refusals.push(Refusal::NoSystemd);
            }
            if f.userns_clone_disabled {
                refusals.push(Refusal::UsernsDisabled);
            } else if userns_presumed_restricted(f) {
                // Only the exact shipped label is known to grant `userns`
                // (operator ruling, 2026-10-21): any other profile keeps
                // the caveat.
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
                // At ABI 1-2 Landlock cannot deny truncate(), but the
                // read-only mount above it does (future/0277).
                LandlockLevel::NoTruncate | LandlockLevel::Full => Guarantee::MountAndLandlock,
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

/// Whether libcgroups 0.7.0 would find a session bus, mirroring its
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

/// Whether a `/proc/<pid>/uid_map` body is the initial namespace's identity
/// map of the whole range (`0 0 4294967295`, whitespace-insensitive).
pub fn uid_map_is_initial(body: &str) -> bool {
    let lines: Vec<Vec<&str>> = body
        .lines()
        .map(|l| l.split_whitespace().collect())
        .filter(|v: &Vec<&str>| !v.is_empty())
        .collect();
    lines == [vec!["0", "0", "4294967295"]]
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

/// The label of the profile Proxenos ships for proxd (`assets/apparmor/proxd`,
/// future/0278) as the kernel reports it: the profile's name and its mode.
pub const SHIPPED_APPARMOR_LABEL: &str = "proxd (unconfined)";

/// proxd's own AppArmor label, as the kernel attached it at exec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppArmorLabel {
    /// No profile: the label reads `unconfined`.
    Unconfined,
    /// Exactly [`SHIPPED_APPARMOR_LABEL`].
    Shipped,
    /// Any other profile, mode or stack, including a profile named `proxd`
    /// in another mode: none of them is known to grant `userns`.
    Other,
    /// No AppArmor attr file could be read.
    Unreadable,
}

/// Classify an AppArmor attr body (`/proc/self/attr/apparmor/current`). The
/// kernel ends it with a newline; anything but the two exact labels is
/// [`AppArmorLabel::Other`].
pub fn apparmor_label(body: Option<&str>) -> AppArmorLabel {
    match body.map(|b| b.trim_end_matches(['\n', '\0'])) {
        None => AppArmorLabel::Unreadable,
        Some("unconfined") => AppArmorLabel::Unconfined,
        Some(SHIPPED_APPARMOR_LABEL) => AppArmorLabel::Shipped,
        Some(_) => AppArmorLabel::Other,
    }
}

/// The Linux probes that fill [`HostFacts`].
#[cfg(target_os = "linux")]
pub mod probe {
    use super::{
        AppArmorLabel, HostFacts, LandlockLevel, apparmor_label, on_path, session_bus_reachable,
        sysctl_flag,
    };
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
            apparmor_label: own_apparmor_label(),
            session_bus: session_bus(),
            busctl: busctl(),
            max_user_namespaces_zero: max_user_namespaces_zero(),
            systemd_booted: systemd_booted(),
            root_in_user_namespace: root && in_non_initial_user_namespace(),
            pidfd: own_pidfd()
                .inspect_err(|e| tracing::debug!(error = %e, "no pidfd on this host"))
                .is_ok(),
        }
    }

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
    /// `PIDFD_NONBLOCK` (Linux 5.10), the call and flag both Linux tiers open
    /// a sandbox's pidfd with. The error names the call.
    pub fn own_pidfd() -> Result<std::os::fd::OwnedFd, String> {
        use rustix::process::{PidfdFlags, getpid, pidfd_open};
        pidfd_open(getpid(), PidfdFlags::NONBLOCK).map_err(|e| format!("pidfd_open: {e}"))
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

    /// This process's AppArmor label. A stacking kernel (5.1+) keeps it in
    /// the LSM's own directory; an older one only in the shared
    /// `/proc/self/attr/current`, which another major LSM (SELinux) owns
    /// when AppArmor is absent; that reading is [`AppArmorLabel::Other`]
    /// and harmless, since only the AppArmor sysctl makes the label matter.
    pub fn own_apparmor_label() -> AppArmorLabel {
        let read = |p: &str| std::fs::read_to_string(p).ok();
        let body = if Path::new("/proc/self/attr/apparmor").is_dir() {
            read("/proc/self/attr/apparmor/current")
        } else {
            read("/proc/self/attr/current")
        };
        apparmor_label(body.as_deref())
    }

    /// `user.max_user_namespaces` reads exactly 0. Unreadable or absent
    /// forbids nothing.
    pub fn max_user_namespaces_zero() -> bool {
        std::fs::read_to_string("/proc/sys/user/max_user_namespaces").is_ok_and(|s| s.trim() == "0")
    }

    /// libcgroups' `systemd::booted()`, byte for byte: `/run/systemd/system`
    /// is a directory (`symlink_metadata`, no follow).
    pub fn systemd_booted() -> bool {
        std::fs::symlink_metadata("/run/systemd/system").is_ok_and(|m| m.is_dir())
    }

    /// This process is in a non-initial user namespace: its uid_map is not
    /// the initial `0 0 4294967295`. libcgroups' `is_true_root` and
    /// libcontainer's rootless test read the same file.
    pub fn in_non_initial_user_namespace() -> bool {
        std::fs::read_to_string("/proc/self/uid_map").is_ok_and(|s| !super::uid_map_is_initial(&s))
    }

    /// The LSM's own answer, in two `HardRequirement` ruleset builds: ABI v1
    /// (armed at all) then ABI v3 (`Truncate` handled). Stops at `create()`:
    /// `restrict_self()` needs `PR_SET_NO_NEW_PRIVS`, which a probe must
    /// never set on the calling thread.
    pub fn landlock_level() -> LandlockLevel {
        if !landlock_v1_armed() {
            LandlockLevel::Unavailable
        } else if landlock_armed(landlock::ABI::V3) {
            LandlockLevel::Full
        } else {
            LandlockLevel::NoTruncate
        }
    }

    /// Landlock can arm a ruleset with the full ABI-v1 access set: the ONE
    /// "is Landlock here" probe (the container posture, the Firecracker
    /// tier's `kernel_features::probe_landlock_support`, and the doctor all
    /// call it).
    pub fn landlock_v1_armed() -> bool {
        landlock_armed(landlock::ABI::V1)
    }

    fn landlock_armed(abi: landlock::ABI) -> bool {
        use landlock::{Access, AccessFs, CompatLevel, Compatible, Ruleset, RulesetAttr};
        match Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(AccessFs::from_all(abi))
            .and_then(|r| r.create())
        {
            Ok(_ruleset_fd) => true,
            Err(e) => {
                tracing::debug!(error = %e, ?abi, "landlock ruleset at this ABI cannot be armed");
                false
            }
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
            apparmor_label: AppArmorLabel::Unconfined,
            session_bus: true,
            busctl: true,
            max_user_namespaces_zero: false,
            systemd_booted: true,
            root_in_user_namespace: false,
            pidfd: true,
        }
    }

    /// release-readiness T7f: the startup line follows the opt-in. Off, a
    /// degraded host's caveats leave the line (the doctor has them) but root
    /// mode still WARNs; on, the pre-T7f INFO/WARN split is unchanged.
    #[test]
    fn the_startup_line_follows_the_opt_in() {
        let clean = classify(&capable_rootless());
        let degraded = classify(&HostFacts {
            apparmor_restricts_userns: true,
            ..capable_rootless()
        });
        let root = classify(&HostFacts {
            root: true,
            ..capable_rootless()
        });
        assert!(
            !degraded.residuals.is_empty(),
            "instrument: a degraded host"
        );
        let off = |root_unsupported| StartupLine::Off { root_unsupported };
        for (label, posture, allowed, want) in [
            ("clean, off", &clean, false, off(false)),
            ("degraded, off", &degraded, false, off(false)),
            ("root, off", &root, false, off(true)),
            ("clean, on", &clean, true, StartupLine::Clean),
            ("degraded, on", &degraded, true, StartupLine::Degraded),
            ("root, on", &root, true, StartupLine::Degraded),
        ] {
            assert_eq!(posture.startup_line(allowed), want, "{label}");
        }
    }

    /// owed/release-readiness/t7/10: a line that carries a caveat WARNs, and
    /// no other does.
    #[test]
    fn the_startup_level_follows_the_line() {
        use tracing::Level;
        let off = |root_unsupported| StartupLine::Off { root_unsupported };
        for (line, want) in [
            (StartupLine::Clean, Level::INFO),
            (StartupLine::Degraded, Level::WARN),
            (off(false), Level::INFO),
            (off(true), Level::WARN),
        ] {
            assert_eq!(line.level(), want, "{line:?}");
        }
    }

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

    /// The scenario table, one row per (mode × host condition). Each row
    /// names the facts it flips from R2 and the full expected posture.
    #[test]
    fn scenario_table() {
        use Guarantee as G;
        use Refusal as F;
        use Residual as R;
        let r2 = capable_rootless();
        let root = HostFacts { root: true, ..r2 };
        let unsup = R::RootModeUnsupported;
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
                vec![unsup],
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
                vec![unsup, R::NoLandlockLayer],
                vec![],
            ),
            (
                // Root needs neither the session bus, busctl, systemd, nor an
                // unprivileged userns: those facts are ignored.
                "R1 root, no bus/busctl/systemd, userns sysctls set",
                HostFacts {
                    session_bus: false,
                    busctl: false,
                    systemd_booted: false,
                    userns_clone_disabled: true,
                    apparmor_restricts_userns: true,
                    ..root
                },
                Mode::Root,
                G::MountAndLandlock,
                vec![unsup],
                vec![],
            ),
            (
                "R1 root, uid 0 inside a user namespace",
                HostFacts {
                    root_in_user_namespace: true,
                    ..root
                },
                Mode::Root,
                G::MountAndLandlock,
                vec![unsup, R::RootInUserNamespace],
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
                vec![unsup],
                vec![F::NoCgroupV2],
            ),
            (
                "R1 root, max_user_namespaces=0",
                HostFacts {
                    max_user_namespaces_zero: true,
                    ..root
                },
                Mode::Root,
                G::None,
                vec![unsup],
                vec![F::UsernsMaxZero],
            ),
            (
                "R1 root, no pidfd",
                HostFacts {
                    pidfd: false,
                    ..root
                },
                Mode::Root,
                G::None,
                vec![unsup],
                vec![F::NoPidfd],
            ),
            (
                "R2 rootless capable",
                r2,
                Mode::Rootless,
                G::MountAndLandlock,
                vec![],
                vec![],
            ),
            (
                // A rootless uid is never "root in a userns"; the fact is
                // only probed for uid 0.
                "R2 rootless, root_in_user_namespace ignored",
                HostFacts {
                    root_in_user_namespace: true,
                    ..r2
                },
                Mode::Rootless,
                G::MountAndLandlock,
                vec![],
                vec![],
            ),
            (
                // The read-only mount denies truncate() where Landlock
                // cannot: no residual.
                "R3 rootless, Landlock ABI 1-2",
                HostFacts {
                    landlock: LandlockLevel::NoTruncate,
                    ..r2
                },
                Mode::Rootless,
                G::MountAndLandlock,
                vec![],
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
                "R5 rootless, systemd not booted",
                HostFacts {
                    systemd_booted: false,
                    ..r2
                },
                Mode::Rootless,
                G::None,
                vec![],
                vec![F::NoSystemd],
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
                "R6 rootless, max_user_namespaces=0",
                HostFacts {
                    max_user_namespaces_zero: true,
                    ..r2
                },
                Mode::Rootless,
                G::None,
                vec![],
                vec![F::UsernsMaxZero],
            ),
            (
                "rootless, no pidfd",
                HostFacts { pidfd: false, ..r2 },
                Mode::Rootless,
                G::None,
                vec![],
                vec![F::NoPidfd],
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
                G::MountAndLandlock,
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
                // Residuals still report beside a refusal: the operator
                // learns the AppArmor presumption before fixing the bus.
                "rootless, AppArmor userns restriction and no bus",
                HostFacts {
                    apparmor_restricts_userns: true,
                    session_bus: false,
                    ..r2
                },
                Mode::Rootless,
                G::None,
                vec![R::UsernsPresumedRestricted],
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
                    apparmor_label: AppArmorLabel::Unreadable,
                    session_bus: false,
                    busctl: false,
                    max_user_namespaces_zero: true,
                    systemd_booted: false,
                    root_in_user_namespace: false,
                    pidfd: false,
                },
                Mode::Rootless,
                G::None,
                vec![],
                vec![
                    F::NoCgroupV2,
                    F::UsernsMaxZero,
                    F::NoPidfd,
                    F::NoSystemd,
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
            let got = classify(&facts);
            assert_eq!(got, want, "{name}");
            let msg = got.refusal_message();
            assert_eq!(msg.is_some(), !got.refusals.is_empty(), "{name}");
            for r in &got.refusals {
                assert!(
                    msg.as_deref().is_some_and(|m| m.contains(r.describe())),
                    "{name}: the create message names {r:?}"
                );
            }
        }
    }

    /// Root is unsupported in this release (operator, 2026-10-15): no remedy
    /// may point an operator at it. The root-mode residual itself names root
    /// only to say it is unsupported.
    #[test]
    fn no_remedy_points_at_the_unsupported_root_mode() {
        let texts: Vec<&str> = ALL_RESIDUALS
            .iter()
            .filter(|r| **r != Residual::RootModeUnsupported)
            .map(|r| r.describe())
            .chain(ALL_REFUSALS.iter().map(|r| r.describe()))
            .collect();
        for t in texts.into_iter().chain([
            apparmor_likely_cause(true, None).leak() as &str,
            apparmor_likely_cause(true, Some(Path::new("/s/apparmor/proxd"))).leak(),
        ]) {
            assert!(!t.contains("proxd as root"), "{t}");
            assert!(!t.contains("root unit"), "{t}");
        }
    }

    const ALL_RESIDUALS: [Residual; 4] = [
        Residual::NoLandlockLayer,
        Residual::UsernsPresumedRestricted,
        Residual::RootInUserNamespace,
        Residual::RootModeUnsupported,
    ];
    const ALL_REFUSALS: [Refusal; 8] = [
        Refusal::NoCgroupV2,
        Refusal::UsernsDisabled,
        Refusal::NoLandlock,
        Refusal::NoSessionBus,
        Refusal::NoBusctl,
        Refusal::UsernsMaxZero,
        Refusal::NoSystemd,
        Refusal::NoPidfd,
    ];

    /// R6a's relabel rule: rootless, the AppArmor sysctl set, and proxd's
    /// label anything but exactly the shipped profile's (future/0278).
    #[test]
    fn the_apparmor_relabel_is_rootless_under_the_restriction_only() {
        let r6a = HostFacts {
            apparmor_restricts_userns: true,
            ..capable_rootless()
        };
        let label = |apparmor_label| HostFacts {
            apparmor_label,
            ..r6a
        };
        let rows: [(&str, HostFacts, bool); 7] = [
            ("R6a", r6a, true),
            ("R2, no restriction", capable_rootless(), false),
            (
                "root under the sysctl",
                HostFacts { root: true, ..r6a },
                false,
            ),
            ("the shipped profile", label(AppArmorLabel::Shipped), false),
            ("another profile", label(AppArmorLabel::Other), true),
            (
                "an unreadable label",
                label(AppArmorLabel::Unreadable),
                true,
            ),
            (
                "the shipped profile, no restriction",
                HostFacts {
                    apparmor_label: AppArmorLabel::Shipped,
                    ..capable_rootless()
                },
                false,
            ),
        ];
        for (name, facts, want) in rows {
            assert_eq!(relabel_as_apparmor(&facts), want, "{name}");
        }
    }

    #[test]
    fn the_apparmor_likely_cause_is_hedged_and_names_both_fixes() {
        let m = apparmor_likely_cause(true, None);
        assert!(m.contains("likely cause"), "{m}");
        assert!(
            m.contains("kernel.apparmor_restrict_unprivileged_userns=1"),
            "{m}"
        );
        assert!(m.contains("allowing `userns`"), "{m}");
        assert!(m.contains("assets/apparmor/proxd"), "{m}");
        assert!(
            m.contains("`usr/share/proxenos/apparmor/proxd` inside the AppImage"),
            "{m}"
        );
        assert!(
            m.contains("userns=0, which lifts it for every user's processes"),
            "{m}"
        );
        assert!(
            m.ends_with("The failure's detail is in proxd's log."),
            "{m}"
        );
        assert!(!apparmor_likely_cause(false, None).contains("proxd's log"));

        // With the profile the app wrote, the hint names its exact install lines.
        let m = apparmor_likely_cause(true, Some(Path::new("/s/apparmor/proxd")));
        assert!(
            m.contains(
                "`sudo install -m 0644 '/s/apparmor/proxd' /etc/apparmor.d/proxd && sudo \
                 apparmor_parser -r /etc/apparmor.d/proxd`"
            ),
            "{m}"
        );
        assert!(m.contains("restart proxd"), "{m}");
        assert!(m.contains("userns=0"), "{m}");
    }

    /// The startup and doctor caveat follows the same exact label: the
    /// shipped profile drops it, any other label keeps it (operator ruling,
    /// 2026-10-21).
    #[test]
    fn the_userns_caveat_drops_only_under_the_shipped_profile() {
        for (label, want) in [
            (AppArmorLabel::Unconfined, true),
            (AppArmorLabel::Shipped, false),
            (AppArmorLabel::Other, true),
            (AppArmorLabel::Unreadable, true),
        ] {
            let p = classify(&HostFacts {
                apparmor_restricts_userns: true,
                apparmor_label: label,
                ..capable_rootless()
            });
            assert_eq!(
                p.residuals.contains(&Residual::UsernsPresumedRestricted),
                want,
                "{label:?}"
            );
        }
    }

    #[test]
    fn uid_map_is_initial_only_for_the_full_identity_map() {
        assert!(uid_map_is_initial("         0          0 4294967295\n"));
        assert!(!uid_map_is_initial("         0       1000          1\n"));
        assert!(!uid_map_is_initial("0 0 4294967295\n1 1 1\n"));
        assert!(!uid_map_is_initial(""));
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
        for r in ALL_RESIDUALS {
            assert!(r.describe().contains("Fix: "), "{r:?}");
        }
        for r in ALL_REFUSALS {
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
    fn the_apparmor_label_is_shipped_only_on_the_exact_label() {
        let rows: [(&str, Option<&str>, AppArmorLabel); 9] = [
            (
                "shipped",
                Some("proxd (unconfined)\n"),
                AppArmorLabel::Shipped,
            ),
            (
                "shipped, no newline",
                Some("proxd (unconfined)"),
                AppArmorLabel::Shipped,
            ),
            (
                "shipped, NUL",
                Some("proxd (unconfined)\0"),
                AppArmorLabel::Shipped,
            ),
            (
                "unconfined",
                Some("unconfined\n"),
                AppArmorLabel::Unconfined,
            ),
            (
                "a proxd profile enforcing",
                Some("proxd (enforce)\n"),
                AppArmorLabel::Other,
            ),
            (
                "a proxd profile complaining",
                Some("proxd (complain)\n"),
                AppArmorLabel::Other,
            ),
            (
                "stacked",
                Some("proxd//&other (unconfined)\n"),
                AppArmorLabel::Other,
            ),
            (
                "an SELinux context",
                Some("unconfined_u:unconfined_r:unconfined_t:s0"),
                AppArmorLabel::Other,
            ),
            ("unreadable", None, AppArmorLabel::Unreadable),
        ];
        for (name, body, want) in rows {
            assert_eq!(apparmor_label(body), want, "{name}");
        }
    }

    #[test]
    fn sysctl_flag_parses_only_zero_and_one() {
        assert_eq!(sysctl_flag(Some("1\n")), Some(true));
        assert_eq!(sysctl_flag(Some("0\n")), Some(false));
        assert_eq!(sysctl_flag(Some("2")), None);
        assert_eq!(sysctl_flag(None), None);
    }
}
