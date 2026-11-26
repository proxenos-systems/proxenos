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
    let state_dir = new_state_dir(tmp.path());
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

/// A state directory in custody, so the preparation `identity` runs under its
/// exclusion accepts a directory that already holds a file.
fn new_state_dir(tmp: &std::path::Path) -> std::path::PathBuf {
    let state_dir = tmp.join("state");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir(&state_dir).unwrap();
        std::fs::set_permissions(&state_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    #[cfg(windows)]
    {
        let account = proxenos_ipc::current_process_user_sid().unwrap();
        proxenos_ipc::create_owner_only_dir(&state_dir, &account).unwrap();
    }
    state_dir
}

/// `proxd identity` proposes the name the daemon's first start will pin
/// (finding 5): `--node-name` or `PROXENOS_NODE_NAME` when nothing is pinned,
/// the pin when one is; a pin and a differing override are refused with the
/// daemon's own sentence, before any key or identity file is made.
#[test]
fn identity_proposes_the_node_name_the_daemon_will_pin() {
    let run = |pin: Option<&str>, flag: Option<&str>, env: Option<&str>| {
        let tmp = tempfile::TempDir::new().unwrap();
        let scratch = tempfile::TempDir::new().unwrap();
        let state_dir = new_state_dir(tmp.path());
        if let Some(pin) = pin {
            std::fs::write(state_dir.join("node-name"), format!("{pin}\n")).unwrap();
        }
        let mut cmd = isolated_proxd(&state_dir, scratch.path());
        if let Some(name) = flag {
            cmd.arg("--node-name").arg(name);
        }
        if let Some(name) = env {
            cmd.env("PROXENOS_NODE_NAME", name);
        }
        cmd.arg("identity");
        let out = cmd.output().expect("run proxd identity");
        let saved = std::fs::read_to_string(state_dir.join("mesh").join("identity.proxid")).ok();
        let keys = state_dir.join("mesh").join("transport.key").exists();
        (out, saved, keys, tmp)
    };
    let proposed = |saved: &Option<String>| {
        let entry: serde_json::Value =
            serde_json::from_str(saved.as_ref().unwrap().trim()).unwrap();
        entry["proposed_petname"].as_str().unwrap().to_string()
    };
    for (pin, flag, env, want) in [
        (None, Some("override-a"), None, "override-a"),
        (None, None, Some("env-b"), "env-b"),
        (Some("pinned-c"), Some("pinned-c"), None, "pinned-c"),
    ] {
        let (out, saved, _, _tmp) = run(pin, flag, env);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(proposed(&saved), want);
    }
    let (out, saved, keys, _tmp) = run(Some("pinned-c"), Some("other-d"), None);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "a differing override was accepted");
    assert!(
        stderr.contains("node identity is pinned as `pinned-c`, but `other-d` was supplied"),
        "{stderr}"
    );
    assert!(
        saved.is_none() && !keys,
        "the refusal made a key or the identity file"
    );
}
