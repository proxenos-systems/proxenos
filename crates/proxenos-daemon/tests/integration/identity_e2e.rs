// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxd identity` (the join ceremony's first machine step), through the
//! real binary: it runs INSTEAD of the daemon. A malformed `config.toml` that
//! would stop a daemon start does not stop it (the step never reaches the
//! config layer), it opens no store, and it prints the identity line it
//! saves. Mesh builds only: a mesh-less build refuses the step.
#![cfg(feature = "mesh")]

use crate::isolated::isolated_proxd;

#[test]
fn identity_runs_instead_of_the_daemon_and_prints_what_it_saves() {
    let tmp = tempfile::TempDir::new().unwrap();
    let scratch = tempfile::TempDir::new().unwrap();
    let state_dir = tmp.path().join("state");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir(&state_dir).unwrap();
        std::fs::set_permissions(&state_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    // In custody, so the preparation `identity` runs under its exclusion
    // accepts a directory that already holds a file.
    #[cfg(windows)]
    {
        let account = proxenos_ipc::current_process_user_sid().unwrap();
        proxenos_ipc::create_owner_only_dir(&state_dir, &account).unwrap();
    }
    std::fs::write(state_dir.join("config.toml"), b"this is = = not toml\n").unwrap();

    let mut cmd = isolated_proxd(&state_dir, scratch.path());
    cmd.arg("identity");
    let out = cmd.output().expect("run proxd identity");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "identity must not read the daemon's config: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !state_dir.join("state.db").exists(),
        "identity opens no store"
    );
    let saved = std::fs::read_to_string(state_dir.join("mesh").join("identity.proxid")).unwrap();
    assert!(
        stdout.contains(saved.trim()),
        "the printed line is the saved file: {stdout}"
    );
    let entry: serde_json::Value = serde_json::from_str(saved.trim()).unwrap();
    assert_eq!(entry.as_object().unwrap().len(), 3, "{entry}");
}
