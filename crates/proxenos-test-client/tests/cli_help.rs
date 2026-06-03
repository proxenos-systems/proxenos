// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Smoke test: the binary actually links and `--help` lists each subcommand.

#[test]
fn binary_runs_help() {
    let bin = env!("CARGO_BIN_EXE_proxenos-test-client");
    let out = std::process::Command::new(bin)
        .arg("--help")
        .output()
        .expect("failed to spawn proxenos-test-client");
    assert!(
        out.status.success(),
        "--help exited with {:?}, stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    for cmd in ["open-session", "get-identity", "query-audit"] {
        assert!(
            stdout.contains(cmd),
            "--help output missing {cmd}; full output:\n{stdout}"
        );
    }
}
