// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The client's daemon-free surface from OUTSIDE: clap usage, `--help`,
//! and the token-parse paths that answer before any connect. This file
//! also exists for a structural reason: cargo builds a package's plain
//! binary under `cargo test` ONLY when the package has an integration
//! test, and the daemon's two-`proxd` ssh e2e locates
//! `target/<profile>/proxenos-ssh` beside `proxd` (the test-client's
//! `tests/cli_help.rs` precedent) — without this file that e2e would
//! self-skip under the workspace gate.

use std::path::Path;
use std::process::Command;

fn run(args: &[&str]) -> (i32, String, String) {
    output(Command::new(env!("CARGO_BIN_EXE_proxenos-ssh")).args(args))
}

fn output(command: &mut Command) -> (i32, String, String) {
    let out = command.output().expect("spawn proxenos-ssh");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn run_with_home(home: &Path, args: &[&str]) -> (i32, String, String) {
    output(
        Command::new(env!("CARGO_BIN_EXE_proxenos-ssh"))
            .args(args)
            // Both variables are set because ssh_dir deliberately supports
            // Unix HOME and the Windows USERPROFILE fallback.
            .env("HOME", home)
            .env("USERPROFILE", home),
    )
}

#[test]
fn help_names_the_three_hooks() {
    let (code, stdout, _) = run(&["--help"]);
    assert_eq!(code, 0);
    for sub in ["dial", "known-hosts", "enable"] {
        assert!(stdout.contains(sub), "--help lacks {sub}: {stdout}");
    }
}

#[test]
fn usage_errors_exit_2() {
    assert_eq!(run(&[]).0, 2, "no subcommand");
    assert_eq!(run(&["dial"]).0, 2, "dial without a host");
    assert_eq!(
        run(&["--socket", "/x", "--state-dir", "/y", "dial", "h"]).0,
        2,
        "--socket conflicts with --state-dir"
    );
}

#[test]
fn a_non_uuid_token_answers_before_any_connect() {
    // No daemon anywhere near `/nonexistent`: these must not try to reach one.
    let (code, stdout, stderr) = run(&["--state-dir", "/nonexistent", "dial", "mac-dev.mesh"]);
    assert_eq!(code, 255);
    assert!(stdout.is_empty());
    assert!(stderr.starts_with("proxenos-ssh: "), "{stderr}");
    assert!(
        stderr.contains("put `HostName <uuid>.mesh` in your alias"),
        "{stderr}"
    );
    assert_eq!(stderr.lines().count(), 1, "ONE line: {stderr}");

    let (code, stdout, stderr) =
        run(&["--state-dir", "/nonexistent", "known-hosts", "mac-dev.mesh"]);
    assert_eq!(
        code, 0,
        "not ours is an honest empty answer, never a failure"
    );
    assert!(stdout.is_empty());
    assert!(stderr.contains("no pins from proxenos"), "{stderr}");
}

#[test]
fn an_unreachable_daemon_is_loud_on_both_doors() {
    let uuid = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
    #[cfg(unix)]
    let (flag, endpoint, needle) = (
        "--state-dir",
        "/nonexistent".to_owned(),
        "/nonexistent/socket-path".to_owned(),
    );
    #[cfg(windows)]
    let (flag, endpoint, needle) = {
        let pipe = format!(r"\\.\pipe\proxenos-nonexistent-{}", std::process::id());
        ("--pipe", pipe.clone(), pipe)
    };
    let host = format!("{uuid}.mesh");
    for sub in ["dial", "known-hosts"] {
        let (code, stdout, stderr) = run(&[flag, &endpoint, sub, &host]);
        assert_eq!(code, 255, "{sub}");
        assert!(stdout.is_empty(), "{sub}");
        assert!(stderr.starts_with("proxenos-ssh: "), "{sub}: {stderr}");
        assert!(stderr.contains(&needle), "{sub}: {stderr}");
    }
}

#[test]
fn force_names_a_daemon_flag_change_on_the_cli_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("selfhost-state");
    let state = state.to_str().unwrap();

    let (code, _, stderr) = run_with_home(dir.path(), &["--state-dir", state, "enable"]);
    assert_eq!(code, 0, "initial enable: {stderr}");
    assert!(stderr.is_empty(), "initial enable: {stderr}");

    // A forced rewrite that keeps the SAME flags is silent. A byte-identical
    // include short-circuits before the comparison, so the include is made
    // to differ (a moved binary is the real case: a bundle update) while
    // its flags stay; the warning names a flag change and must not cry wolf
    // (the `before == after` guard; a mutant that drops it survived the sweep).
    let include = dir.path().join(".ssh/config.d/proxenos");
    let mut hand_edited = std::fs::read_to_string(&include).unwrap();
    hand_edited.push_str("# a local note the operator added\n");
    std::fs::write(&include, hand_edited).unwrap();
    let (code, _, stderr) = run_with_home(dir.path(), &["--state-dir", state, "enable", "--force"]);
    assert_eq!(code, 0, "forced enable, same flags: {stderr}");
    assert!(stderr.is_empty(), "forced enable, same flags: {stderr}");

    let (code, _, stderr) = run_with_home(dir.path(), &["enable", "--force"]);
    assert_eq!(code, 0, "forced enable: {stderr}");
    assert!(
        stderr.contains("regenerated with DIFFERENT daemon flags"),
        "{stderr}"
    );
    assert!(stderr.contains("--state-dir"), "{stderr}");
    // The warning renders both flag strings with `{:?}`, which escapes a
    // Windows path's backslashes; match the rendering, not the raw path.
    let rendered = format!("{state:?}");
    assert!(stderr.contains(rendered.trim_matches('"')), "{stderr}");

    // The second classification: an include this build cannot read (a
    // foreign file at that path) is replaced under a warning that says so,
    // never treated as "no flags" and dropped in silence.
    std::fs::write(dir.path().join(".ssh/config.d/proxenos"), "Host foreign\n").unwrap();
    let (code, _, stderr) = run_with_home(dir.path(), &["enable", "--force"]);
    assert_eq!(code, 0, "forced enable over a foreign include: {stderr}");
    assert!(
        stderr.contains("could not be read for the daemon flags"),
        "{stderr}"
    );
}
