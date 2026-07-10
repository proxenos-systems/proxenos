// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Tests for the bundled base-image unpack flow.
//!
//! Linux-only (the unpack path no-ops on other targets). Each test
//! creates a fresh `tempfile::TempDir` so they can run in parallel.

#![cfg(target_os = "linux")]

use proxenos_sandbox::{UnpackOutcome, embedded_hash, rootfs_path, unpack_if_needed};
use std::os::unix::fs::PermissionsExt;
use tempfile::TempDir;

#[test]
fn first_call_unpacks_and_writes_hash() {
    let tmp = TempDir::new().unwrap();
    let outcome = unpack_if_needed(tmp.path()).unwrap();

    let hash = match outcome {
        UnpackOutcome::Unpacked { hash } => hash,
        other => panic!("expected Unpacked, got {other:?}"),
    };
    // Hash returned matches the embedded archive's hash.
    let computed = embedded_hash();
    let expected = hex_lower(&computed);
    assert_eq!(hash, expected);

    // .hash file present + matches.
    let hash_path = rootfs_path(tmp.path()).join(".hash");
    let on_disk = std::fs::read_to_string(&hash_path).unwrap();
    assert_eq!(on_disk.trim(), expected);

    // The unpacked tree exists and contains the entrypoint we shipped.
    let entrypoint = rootfs_path(tmp.path()).join("usr/local/bin/proxenos-agent-entrypoint");
    let metadata = std::fs::metadata(&entrypoint)
        .unwrap_or_else(|e| panic!("expected entrypoint at {}: {e}", entrypoint.display()));
    assert!(metadata.is_file());
    // Executable bit preserved from the tar.
    let mode = metadata.permissions().mode();
    assert_eq!(
        mode & 0o111,
        0o111,
        "entrypoint must be executable, got {mode:o}"
    );
}

#[test]
fn second_call_reports_already_current() {
    let tmp = TempDir::new().unwrap();
    let _ = unpack_if_needed(tmp.path()).unwrap();
    let again = unpack_if_needed(tmp.path()).unwrap();
    assert_eq!(again, UnpackOutcome::AlreadyCurrent);
}

#[test]
fn corrupt_hash_triggers_re_unpack() {
    let tmp = TempDir::new().unwrap();
    let _ = unpack_if_needed(tmp.path()).unwrap();

    let hash_path = rootfs_path(tmp.path()).join(".hash");
    std::fs::write(&hash_path, "deadbeef").unwrap();

    let outcome = unpack_if_needed(tmp.path()).unwrap();
    assert!(
        matches!(outcome, UnpackOutcome::Unpacked { .. }),
        "expected re-unpack after hash corruption, got {outcome:?}"
    );

    // Hash sentinel restored to embedded value.
    let on_disk = std::fs::read_to_string(&hash_path).unwrap();
    assert_eq!(on_disk.trim(), hex_lower(&embedded_hash()));
}

#[test]
fn missing_hash_triggers_re_unpack() {
    let tmp = TempDir::new().unwrap();
    let _ = unpack_if_needed(tmp.path()).unwrap();

    let hash_path = rootfs_path(tmp.path()).join(".hash");
    std::fs::remove_file(&hash_path).unwrap();

    let outcome = unpack_if_needed(tmp.path()).unwrap();
    assert!(
        matches!(outcome, UnpackOutcome::Unpacked { .. }),
        "expected re-unpack when .hash is missing, got {outcome:?}"
    );
}

#[test]
fn perms_normalized_on_unpacked_tree() {
    let tmp = TempDir::new().unwrap();
    let _ = unpack_if_needed(tmp.path()).unwrap();
    let dir = rootfs_path(tmp.path());

    // Top-level base-image directory: 0o700.
    let m = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o7777;
    assert_eq!(m, 0o700, "base-image dir mode = {m:o}, want 700");

    // .hash file: 0o600.
    let m = std::fs::metadata(dir.join(".hash"))
        .unwrap()
        .permissions()
        .mode()
        & 0o7777;
    assert_eq!(m, 0o600, ".hash file mode = {m:o}, want 600");

    // A directory inside the rootfs (any one — pick /usr): 0o755.
    let m = std::fs::metadata(dir.join("usr"))
        .unwrap()
        .permissions()
        .mode()
        & 0o7777;
    assert_eq!(m, 0o755, "/usr dir mode = {m:o}, want 755");

    // The entrypoint binary: 0o755 (executable bit kept).
    let m = std::fs::metadata(dir.join("usr/local/bin/proxenos-agent-entrypoint"))
        .unwrap()
        .permissions()
        .mode()
        & 0o7777;
    assert_eq!(m, 0o755, "entrypoint mode = {m:o}, want 755");

    // A non-executable file (/etc/os-release ships in debian-slim
    // and is a regular file): 0o644.
    if let Ok(meta) = std::fs::metadata(dir.join("etc/os-release")) {
        let m = meta.permissions().mode() & 0o7777;
        assert_eq!(m, 0o644, "/etc/os-release mode = {m:o}, want 644");
    }
}

#[test]
fn entrypoint_runs_inside_unpacked_tree() {
    // The static-pie binary must execute from any path. We invoke
    // it from the unpacked tree on the host (we don't try a chroot
    // here -- that needs root in this kernel). A successful exit
    // when given an argv command confirms the binary is intact.
    let tmp = TempDir::new().unwrap();
    let _ = unpack_if_needed(tmp.path()).unwrap();
    let entrypoint = rootfs_path(tmp.path()).join("usr/local/bin/proxenos-agent-entrypoint");

    let out = std::process::Command::new(&entrypoint)
        .arg("/bin/echo")
        .arg("hello-from-rootfs")
        .output()
        .unwrap_or_else(|e| panic!("failed to spawn {}: {e}", entrypoint.display()));
    assert!(out.status.success(), "entrypoint exited non-zero: {out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "hello-from-rootfs"
    );
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        std::fmt::Write::write_fmt(&mut s, format_args!("{b:02x}")).unwrap();
    }
    s
}
