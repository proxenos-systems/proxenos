// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-doctor sandbox`: the native-Linux container tier's mode and
//! guarantee on this host (ADR 0008 decision 3), the report the daemon
//! logs once at startup.
//!
//! The classifier is the daemon's own source, compiled here via `#[path]`
//! (this binary stays backend-crate-free), so the two reports cannot
//! drift: same facts, same table, same wording.

use anyhow::Result;

#[path = "../../proxenos-sandbox/src/backend/host_posture.rs"]
#[allow(dead_code)] // the daemon-side `Posture::log` is unused here
pub(crate) mod host_posture;

use host_posture::Posture;

/// Which mode to classify for.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub(crate) enum ModeArg {
    /// A daemon started as root: UNSUPPORTED in this release, kept for
    /// diagnosis.
    Root,
    /// A daemon started as a non-root user (the shipped user unit).
    Rootless,
}

/// Render the report and whether a create would refuse. Pure, so the
/// wording is testable.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn render(posture: &Posture, mode_source: &str) -> (String, bool) {
    let mut out = String::new();
    out.push_str("Linux container sandbox tier (ADR 0008):\n");
    // release-readiness T7f: the rule, not this seat's setting — the doctor
    // does not read config.toml; proxd's startup line says which applies.
    out.push_str(&format!(
        "  enabled: {}. This report does not read config.toml; proxd's startup line says \
         whether the tier is on. The default state dir is $XDG_DATA_HOME/proxenos, else \
         ~/.local/share/proxenos.\n",
        host_posture::CONTAINER_OPT_IN_RULE
    ));
    out.push_str(&format!(
        "  mode: {} ({mode_source})\n",
        posture.mode.as_str()
    ));
    out.push_str(&format!("  guarantee: {}\n", posture.guarantee.describe()));
    for r in &posture.residuals {
        out.push_str(&format!("  WARN: {}\n", r.describe()));
    }
    for r in &posture.refusals {
        out.push_str(&format!("  REFUSED: {}\n", r.describe()));
    }
    let refused = !posture.refusals.is_empty();
    out.push_str(if refused {
        "FAIL: proxd in this mode refuses container sandbox creates on this host (`unavailable`).\n"
    } else if posture.residuals.is_empty() {
        "OK: this host meets the container tier's prerequisites in this mode (a check of host facts, not a sandbox run).\n"
    } else {
        "OK (with warnings): this host meets the container tier's prerequisites in this mode, with the caveats above (a check of host facts, not a sandbox run).\n"
    });
    (out, refused)
}

/// The real uid from a `/proc/<pid>/status` body: the first field of its
/// `Uid:` line (real, effective, saved, filesystem).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn real_uid_from_status(status: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|uid| uid.parse().ok())
}

/// The subcommand body.
pub(crate) fn sandbox(mode: Option<ModeArg>) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        let (root, source) = match mode {
            Some(ModeArg::Root) => (true, "as asked with --mode"),
            Some(ModeArg::Rootless) => (false, "as asked with --mode"),
            // The REAL uid, the one proxd selects its mode from
            // (`getuid()` in proxenos-daemon's main.rs).
            None => match std::fs::read_to_string("/proc/self/status")
                .ok()
                .as_deref()
                .and_then(real_uid_from_status)
            {
                Some(uid) => (uid == 0, "this shell's real uid"),
                None => anyhow::bail!("cannot read the real uid from /proc/self/status"),
            },
        };
        let posture = host_posture::classify(&host_posture::probe::host_facts(root));
        let (report, refused) = render(&posture, source);
        print!("{report}");
        println!(
            "  note: the session bus and `busctl` are probed from THIS shell's environment; \
             a systemd unit's environment can differ (proxd logs its own view at startup)."
        );
        if posture
            .residuals
            .contains(&host_posture::Residual::UsernsPresumedRestricted)
        {
            println!(
                "  note: proxd judges its own AppArmor label at startup and at each create; this \
                 report cannot read it, so its AppArmor WARN stays after you load the profile."
            );
        }
        if refused {
            anyhow::bail!("container sandbox tier unavailable in this mode");
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = mode;
        println!("Linux container sandbox tier: not applicable on this platform.");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::host_posture::{HostFacts, LandlockLevel, classify};
    use super::*;

    fn capable(root: bool) -> HostFacts {
        HostFacts {
            root,
            landlock: LandlockLevel::Full,
            cgroup_v2: true,
            userns_clone_disabled: false,
            apparmor_restricts_userns: false,
            apparmor_label: host_posture::AppArmorLabel::Unconfined,
            session_bus: true,
            busctl: true,
            max_user_namespaces_zero: false,
            systemd_booted: true,
            root_in_user_namespace: false,
            pidfd: true,
        }
    }

    #[test]
    fn the_mode_comes_from_the_real_uid_not_the_effective_one() {
        let setuid_like =
            "Name:\tproxenos-doctor\nUid:\t1000\t0\t0\t0\nGid:\t1000\t1000\t1000\t1000\n";
        assert_eq!(real_uid_from_status(setuid_like), Some(1000));
        assert_eq!(real_uid_from_status("Uid:\t0\t0\t0\t0\n"), Some(0));
        assert_eq!(real_uid_from_status("Name:\tx\n"), None);
        assert_eq!(real_uid_from_status("Uid:\tnope\n"), None);
    }

    #[test]
    fn sandbox_subcommand_parses() {
        use crate::{Args, Command};
        use clap::Parser;
        let parsed = Args::try_parse_from(["proxenos-doctor", "sandbox"]).unwrap();
        assert!(matches!(parsed.command, Command::Sandbox { mode: None }));
        let parsed =
            Args::try_parse_from(["proxenos-doctor", "sandbox", "--mode", "root"]).unwrap();
        assert!(matches!(
            parsed.command,
            Command::Sandbox {
                mode: Some(ModeArg::Root)
            }
        ));
        assert!(Args::try_parse_from(["proxenos-doctor", "sandbox", "--mode", "admin"]).is_err());
    }

    #[test]
    fn report_per_outcome() {
        let (ok, refused) = render(&classify(&capable(false)), "this shell's real uid");
        assert!(!refused);
        assert!(
            ok.contains("  mode: rootless (this shell's real uid)\n"),
            "{ok}"
        );
        // Rootless now holds the rootfs by a read-only mount too
        // (future/0277): a capable host reads a clean OK.
        assert!(
            ok.contains("sandbox rootfs read-only by mount, with Landlock as defence in depth"),
            "{ok}"
        );
        assert!(!ok.contains("WARN"), "{ok}");
        // Landlock ABI 1-2 is no longer a caveat: the mount denies truncate().
        let (abi2, _) = render(
            &classify(&HostFacts {
                landlock: LandlockLevel::NoTruncate,
                ..capable(false)
            }),
            "x",
        );
        assert!(!abi2.contains("WARN"), "{abi2}");
        assert!(
            ok.ends_with(
                "OK: this host meets the container tier's prerequisites in this mode (a check of host facts, not a sandbox run).\n"
            ),
            "{ok}"
        );

        // release-readiness T7f: every report prints the opt-in rule, in the
        // daemon's own words (one const), and says it did not read the file.
        for report in [&ok, &abi2] {
            assert!(
                report.contains(&format!(
                    "  enabled: {}. This report does not read config.toml",
                    super::host_posture::CONTAINER_OPT_IN_RULE
                )),
                "{report}"
            );
        }
        assert!(
            super::host_posture::CONTAINER_OPT_IN_RULE
                .contains("`allow_container = true` under `[sandbox]`")
                && super::host_posture::CONTAINER_OPT_IN_RULE.contains("<state_dir>/config.toml"),
            "the rule names the key and the file"
        );

        let (warn, refused) = render(
            &classify(&HostFacts {
                apparmor_restricts_userns: true,
                ..capable(false)
            }),
            "x",
        );
        assert!(!refused);
        assert!(
            warn.contains("  WARN: kernel.apparmor_restrict_unprivileged_userns=1"),
            "{warn}"
        );
        assert!(warn.ends_with(
            "OK (with warnings): this host meets the container tier's prerequisites in this mode, with the caveats above (a check of host facts, not a sandbox run).\n"
        ));

        let (fail, refused) = render(
            &classify(&HostFacts {
                session_bus: false,
                ..capable(false)
            }),
            "x",
        );
        assert!(refused);
        assert!(fail.contains("  REFUSED: no user session bus"), "{fail}");
        assert!(fail.contains("guarantee: none"), "{fail}");
        assert!(fail.ends_with("(`unavailable`).\n"), "{fail}");

        let (root, refused) = render(&classify(&capable(true)), "as asked with --mode");
        assert!(!refused);
        assert!(
            root.contains("  mode: root (as asked with --mode)\n"),
            "{root}"
        );
        assert!(
            root.contains("  WARN: root mode is unsupported in this release"),
            "{root}"
        );
        assert!(
            root.contains("OK (with warnings)"),
            "root never reads as a clean OK: {root}"
        );
    }
}
