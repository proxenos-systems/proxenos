// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What `proxenos-doctor virtualization` prints on Linux, through the real
//! binary. The rest of its report depends on the host; the state-directory
//! line depends only on the path given.
#![cfg(target_os = "linux")]

use std::process::Command;

/// The state-directory line of the report, whether the report's reasons hold
/// the path refusal, and whether the command succeeded.
fn report(state_dir: Option<&str>) -> (String, bool, bool) {
    let mut doctor = Command::new(env!("CARGO_BIN_EXE_proxenos-doctor"));
    doctor
        .arg("virtualization")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME");
    if let Some(dir) = state_dir {
        doctor.args(["--state-dir", dir]);
    }
    let out = doctor.output().expect("run proxenos-doctor");
    let text = String::from_utf8(out.stdout).expect("utf-8 output");
    let line = text
        .lines()
        .find(|l| l.starts_with("  state directory: "))
        .unwrap_or_else(|| panic!("no state-directory line:\n{text}"));
    let refused = text.lines().any(|l| {
        l.starts_with(
            "  - the state directory's path is too long for this sandbox's control socket: ",
        ) && l.contains("/v.sock_52007 is 108 bytes and Linux accepts at most 107.")
            && l.ends_with("Fix: start proxd with a shorter --state-dir.")
    });
    (line.to_owned(), refused, out.status.success())
}

/// owed/release-readiness/t7/07: a directory of 54 bytes is the longest that
/// proxd's micro-VM tier takes, and the doctor fails one of 55 with proxd's own
/// reason. With no directory known it says so, and that is no failure.
#[test]
fn a_state_dir_too_long_for_a_micro_vm_is_a_failure_here_too() {
    let dir = |bytes: usize| format!("/{}", "s".repeat(bytes - 1));

    let (line, refused, _) = report(Some(&dir(54)));
    assert_eq!(
        (line.as_str(), refused),
        (
            "  state directory: its path is short enough for a micro-VM's sockets (OK)",
            false
        )
    );

    let (line, refused, succeeded) = report(Some(&dir(55)));
    assert_eq!(
        (line.as_str(), refused, succeeded),
        (
            "  state directory: NOT usable (its path is too long for a micro-VM's sockets)",
            true,
            false
        )
    );

    let (line, refused, _) = report(None);
    assert_eq!(
        (line.as_str(), refused),
        (
            "  state directory: not known, so the length of its path is not checked",
            false
        )
    );
}
