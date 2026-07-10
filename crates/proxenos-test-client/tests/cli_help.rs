// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Smoke test: the binary actually links and `--help` lists each subcommand.

fn run(args: &[&str]) -> String {
    let bin = env!("CARGO_BIN_EXE_proxenos-test-client");
    let out = std::process::Command::new(bin)
        .args(args)
        .output()
        .expect("failed to spawn proxenos-test-client");
    assert!(
        out.status.success(),
        "{args:?} exited with {:?}, stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn binary_runs_help() {
    let stdout = run(&["--help"]);
    for cmd in [
        "open-session",
        "get-identity",
        "query-audit",
        "backend",
        "pool",
    ] {
        assert!(
            stdout.contains(cmd),
            "--help output missing {cmd}; full output:\n{stdout}"
        );
    }
}

#[test]
fn backend_register_help_lists_enum_values() {
    let stdout = run(&["backend", "register", "--help"]);
    // The clap `ValueEnum` flags enumerate their possible values, and the PRD
    // §37 defaults are documented. A few representative checks.
    for token in [
        "--kind",
        "mlx",
        "openai-compatible",
        "--paging-policy",
        "demand-paged",
        "--concurrency-profile",
        "--queue-depth",
    ] {
        assert!(
            stdout.contains(token),
            "backend register --help missing {token}; full output:\n{stdout}"
        );
    }
}

#[test]
fn pool_help_lists_subcommands() {
    let stdout = run(&["pool", "--help"]);
    for sub in ["list", "get", "routable", "enable", "disable", "class"] {
        assert!(
            stdout.contains(sub),
            "pool --help missing {sub}; full output:\n{stdout}"
        );
    }
}
