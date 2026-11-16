// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The join ceremony's base contract (choice E1, form "P",
//! rr-join-j2-plan-1), at daemon startup: a REAL `proxd` started while the
//! state directory's early lock is held refuses busy BEFORE it reads
//! `config.toml` and before it creates, chmods or (Windows) adopts anything —
//! on a first start included. Each test carries its own control: the same
//! directory with the lock released, where the daemon gets past the lock (it
//! reads the config; on a first start it creates the directory at the store
//! open), so a busy run's untouched state is the lock's doing and not an
//! instrument that never looked. Past the lock the order is as before
//! (rr-join-j2-startorder-1): the config layer, then the state directory's
//! preparation inside the store open.
//!
//! None of these runs reaches the mesh or a listener: every `proxd` here
//! exits at the lock, at the config parse, or at the node-name pin just after
//! the store opens.

use std::path::Path;
use std::process::{Command, Output};

use proxenos_store::EarlyLock;

/// Run `proxd --state-dir <dir>` to its exit. It never gets far enough to
/// need a home, a runtime dir or a backend, but the environment is cleared
/// anyway so nothing of the developer's leaks in.
fn run_proxd(state_dir: &Path, scratch: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_proxd"));
    cmd.arg("--state-dir")
        .arg(state_dir)
        .arg("--backend")
        .arg("memory")
        .env_clear()
        .env("HOME", scratch)
        .env("TMPDIR", scratch)
        .env("XDG_RUNTIME_DIR", scratch);
    #[cfg(windows)]
    for key in ["SystemRoot", "LOCALAPPDATA", "USERPROFILE"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.output().expect("run proxd")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

const BUSY: &str = "could not take the state directory's lock";
const LOCKED: &str = "state directory is already locked by another process";
const PARSE: &str = "parse daemon config";

/// Lock before the config read, and before any preparation of an EXISTING
/// directory: a malformed `config.toml` would refuse with a parse error if it
/// were read; held, the daemon must refuse BUSY instead, leave the directory
/// holding exactly that one file (no `daemon.lock`, no `state.db`) and, on
/// Unix, leave its mode alone.
#[test]
fn a_busy_start_refuses_before_reading_the_config_or_preparing_the_dir() {
    let tmp = tempfile::TempDir::new().unwrap();
    let scratch = tempfile::TempDir::new().unwrap();
    let state_dir = tmp.path().join("state");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir(&state_dir).unwrap();
        std::fs::set_permissions(&state_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    // In custody already, so the `config.toml` written in it inherits an
    // owner-only DACL and the control's custody-checked read reaches the
    // parse.
    #[cfg(windows)]
    {
        let account = proxenos_ipc::current_process_user_sid().unwrap();
        proxenos_ipc::create_owner_only_dir(&state_dir, &account).unwrap();
    }
    std::fs::write(state_dir.join("config.toml"), b"this is = = not toml\n").unwrap();

    let held = EarlyLock::acquire(&state_dir).unwrap();
    let busy = run_proxd(&state_dir, scratch.path());
    assert!(!busy.status.success(), "a busy start must fail");
    let text = stderr(&busy);
    assert!(text.contains(BUSY) && text.contains(LOCKED), "busy: {text}");
    assert!(
        !text.contains(PARSE),
        "the config was read under a held lock: {text}"
    );
    assert_eq!(entries(&state_dir), ["config.toml"], "nothing created");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let mode = std::fs::metadata(&state_dir).unwrap().mode() & 0o777;
        assert_eq!(mode, 0o755, "a busy start changes no mode");
    }
    drop(held);

    // CONTROL: released, the same daemon reads the config, which refuses;
    // the refusal still comes before the state directory's preparation (the
    // order past the lock is unchanged): nothing created, mode as set.
    let free = run_proxd(&state_dir, scratch.path());
    assert!(!free.status.success());
    let text = stderr(&free);
    assert!(
        text.contains(PARSE),
        "the control must reach the config: {text}"
    );
    assert!(!text.contains(BUSY), "{text}");
    assert_eq!(
        entries(&state_dir),
        ["config.toml"],
        "a config refusal creates nothing"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let mode = std::fs::metadata(&state_dir).unwrap().mode() & 0o777;
        assert_eq!(mode, 0o755, "the preparation comes after the config read");
    }
}

/// A FIRST start: the state directory does not exist yet. Held, the daemon
/// refuses busy and the directory is still absent (the lock sits beside it).
/// Both runs carry a node name that refuses startup at the node-name pin, the
/// first step after the store opens, so the CONTROL — released — stops just
/// after the store open has created the directory and its store.
#[test]
fn a_busy_first_start_creates_no_state_dir() {
    let tmp = tempfile::TempDir::new().unwrap();
    let scratch = tempfile::TempDir::new().unwrap();
    let state_dir = tmp.path().join("state");
    let run = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_proxd"));
        cmd.arg("--state-dir")
            .arg(&state_dir)
            .arg("--backend")
            .arg("memory")
            .env_clear()
            .env("HOME", scratch.path())
            .env("TMPDIR", scratch.path())
            .env("XDG_RUNTIME_DIR", scratch.path())
            .env("PROXENOS_NODE_NAME", "-not-a-node-name-");
        #[cfg(windows)]
        for key in ["SystemRoot", "LOCALAPPDATA", "USERPROFILE"] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd.output().expect("run proxd")
    };

    let held = EarlyLock::acquire(&state_dir).unwrap();
    let busy = run();
    assert!(!busy.status.success());
    let text = stderr(&busy);
    assert!(text.contains(BUSY) && text.contains(LOCKED), "busy: {text}");
    assert!(!text.contains("node name"), "{text}");
    assert!(
        !state_dir.exists(),
        "a busy first start creates no state dir"
    );
    assert_eq!(
        entries(tmp.path()),
        [".state.proxd-lock"],
        "beside it, only the holder's lock file"
    );
    drop(held);

    // CONTROL: released, the same first start opens the store (creating the
    // directory and `state.db`), then stops at the node name.
    let free = run();
    assert!(!free.status.success());
    let text = stderr(&free);
    assert!(
        text.contains("node name"),
        "the control must pass the store open: {text}"
    );
    assert!(
        state_dir.join("state.db").is_file(),
        "the control's store open creates the state dir and its store"
    );
}

/// The one new way a start can fail (rr-join-j2-plan-1): a state directory
/// whose parent the account cannot write. The start refuses, naming the lock
/// file it could not create, and creates nothing. Unix only: the parent is
/// made read-only by its mode (a root runner, which ignores modes, cannot
/// observe this and the test says so instead of passing).
#[cfg(unix)]
#[test]
fn a_start_beside_an_unwritable_parent_refuses_naming_the_lock_path() {
    use std::os::unix::fs::PermissionsExt;
    if rustix::process::geteuid().is_root() {
        eprintln!("SKIP: root ignores the parent's mode; this pin needs a non-root runner");
        return;
    }
    let tmp = tempfile::TempDir::new().unwrap();
    let scratch = tempfile::TempDir::new().unwrap();
    let parent = tmp.path().join("ro");
    std::fs::create_dir(&parent).unwrap();
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555)).unwrap();
    let state_dir = parent.join("state");

    let out = run_proxd(&state_dir, scratch.path());
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        !out.status.success(),
        "an unwritable parent must refuse the start"
    );
    let text = stderr(&out);
    let lock = proxenos_store::early_lock_path(&state_dir).unwrap();
    assert!(text.contains(BUSY), "{text}");
    assert!(
        text.contains(&lock.display().to_string()),
        "the refusal names the lock file: {text}"
    );
    assert!(
        entries(&parent).is_empty(),
        "nothing created beside or as the state dir"
    );
}

/// Windows: an EMPTY directory the account just made is adoptable, and a
/// busy start must not adopt it (no ACL change, nothing created). Released,
/// the same preparation adopts it — the control that it was adoptable.
#[cfg(windows)]
#[test]
fn a_busy_start_never_adopts_an_empty_state_dir() {
    let account = proxenos_ipc::current_process_user_sid().unwrap();
    let tmp = tempfile::TempDir::new().unwrap();
    let scratch = tempfile::TempDir::new().unwrap();
    let state_dir = tmp.path().join("state");
    std::fs::create_dir(&state_dir).unwrap();
    let in_custody = |dir: &Path| {
        let read = proxenos_ipc::read_object_security(dir).unwrap();
        proxenos_ipc::state_custody(
            read.security(),
            &account,
            proxenos_ipc::StateObject::Directory,
        )
        .is_ok()
    };
    {
        let read = proxenos_ipc::read_object_security(&state_dir).unwrap();
        assert!(
            proxenos_ipc::state_dir_adoptable(read.security(), &account, true),
            "INSTRUMENT: a fresh mkdir under the profile is adoptable"
        );
    }
    assert!(!in_custody(&state_dir), "INSTRUMENT: not in custody before");

    let held = EarlyLock::acquire(&state_dir).unwrap();
    let busy = run_proxd(&state_dir, scratch.path());
    assert!(!busy.status.success());
    let text = stderr(&busy);
    assert!(text.contains(BUSY) && text.contains(LOCKED), "busy: {text}");
    assert!(entries(&state_dir).is_empty(), "nothing created");
    assert!(!in_custody(&state_dir), "a busy start adopts nothing");
    drop(held);

    // CONTROL: the preparation, under the released lock, adopts it.
    let held = EarlyLock::acquire(&state_dir).unwrap();
    proxenos_store::prepare_state_dir(&held)
        .unwrap()
        .log(&state_dir);
    assert!(
        in_custody(&state_dir),
        "the control adopts the empty directory"
    );
}
