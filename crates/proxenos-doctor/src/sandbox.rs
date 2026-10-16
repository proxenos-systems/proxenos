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
mod host_posture;

use host_posture::Posture;

/// Which mode to classify for.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub(crate) enum ModeArg {
    /// A daemon started as root (a system unit).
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

/// The subcommand body.
pub(crate) fn sandbox(mode: Option<ModeArg>) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let (root, source) = match mode {
            Some(ModeArg::Root) => (true, "as asked with --mode"),
            Some(ModeArg::Rootless) => (false, "as asked with --mode"),
            // procfs's /proc/self is owned by this process's euid.
            None => match std::fs::metadata("/proc/self").map(|m| m.uid()) {
                Ok(uid) => (uid == 0, "this shell's user"),
                Err(e) => anyhow::bail!("cannot read /proc/self: {e}"),
            },
        };
        let (report, refused) = render(
            &host_posture::classify(&host_posture::probe::host_facts(root)),
            source,
        );
        print!("{report}");
        println!(
            "  note: the session bus and `busctl` are probed from THIS shell's environment; \
             a systemd unit's environment can differ (proxd logs its own view at startup)."
        );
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
            session_bus: true,
            busctl: true,
            max_user_namespaces_zero: false,
            systemd_booted: true,
            root_in_user_namespace: false,
        }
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
        let (ok, refused) = render(&classify(&capable(false)), "this shell's user");
        assert!(!refused);
        assert!(
            ok.contains("  mode: rootless (this shell's user)\n"),
            "{ok}"
        );
        assert!(ok.contains("NOT against metadata writes"), "{ok}");
        // The shared-rootfs metadata gap (future/0277) is in the guarantee
        // line, not a WARN: a capable host reads a clean OK.
        assert!(!ok.contains("WARN"), "{ok}");
        assert!(
            ok.ends_with(
                "OK: this host meets the container tier's prerequisites in this mode (a check of host facts, not a sandbox run).\n"
            ),
            "{ok}"
        );

        let (warn, refused) = render(
            &classify(&HostFacts {
                landlock: LandlockLevel::NoTruncate,
                ..capable(false)
            }),
            "x",
        );
        assert!(!refused);
        assert!(warn.contains("  WARN: Landlock on this kernel"), "{warn}");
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
