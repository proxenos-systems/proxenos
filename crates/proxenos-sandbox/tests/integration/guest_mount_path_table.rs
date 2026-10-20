// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The guest-mount-path rules, table-driven (HIGH-1/HIGH-2 of the #459
//! `/tmp`-lens review, 2026-10-01).
//!
//! A guest mount path reaches two separator-delimited strings verbatim: the
//! guest's `:`-joined Landlock path lists and the VM tiers' whitespace-split
//! kernel command line. [`check_guest_mount_path`] is the ONE rule set; these
//! rows pin each rule and its refusal text. Each VM serialization shape can
//! be driven on any host through `guest_kernel_cmdline`, which applies the
//! same path rule without running the backend's full preflight. The actual
//! backend doors are pinned beside their backends
//! (`registry::create_refuses_a_guest_path_that_would_inject_before_any_backend_runs`,
//! `firecracker::create_refuses_a_guest_path_that_would_inject`, and the AVF
//! `avf_create_refuses_a_guest_path_before_allocating_identity`); the recipe doors in
//! `proxenos-recipes/tests/registry.rs`.

use proxenos_sandbox::backend::cmdline::{GuestChannels, GuestCmdlineShape, guest_kernel_cmdline};
use proxenos_sandbox::backend::{
    MAX_GUEST_MOUNT_PATH_BYTES, check_guest_mount_path, normalize_guest_path,
};
use proxenos_sandbox::{
    Mount, NetworkingMode, ResourceLimits, SandboxError, SandboxKindRequest, SandboxSpec,
    WasiFeatures,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A path of exactly `len` bytes, in normal form: `/` then 200-byte
/// components (well under the guest's 255-byte `NAME_MAX`).
fn long_path(len: usize) -> String {
    let mut path = String::new();
    while path.len() < len {
        path.push('/');
        let room = (len - path.len()).min(200);
        path.push_str(&"a".repeat(room.max(1)));
    }
    assert_eq!(path.len(), len);
    path
}

/// Accepted: the paths every seeded recipe uses, names that merely contain
/// dots or other punctuation, and the longest admitted path.
#[test]
fn guest_mount_path_accepts_plain_absolute_normal_paths() {
    for guest in [
        "/workspace".to_string(),
        "/harness".to_string(),
        "/harness/.npm-global".to_string(),
        "/harness/.pi/agent/models.json".to_string(),
        "/run/proxenos-data".to_string(),
        // Neighbours of the reserved kernel filesystems are not reserved.
        "/device".to_string(),
        "/devices/a".to_string(),
        "/process".to_string(),
        "/system/proc".to_string(),
        "/srv/dev".to_string(),
        "/tmp".to_string(),
        "/a.b/c..d/...".to_string(),
        "/a=b,c;d'e".to_string(),
        long_path(MAX_GUEST_MOUNT_PATH_BYTES),
    ] {
        assert_eq!(
            check_guest_mount_path(Path::new(&guest)),
            Ok(()),
            "{guest:?} must be admitted"
        );
        assert_eq!(normalize_guest_path(&guest), guest, "{guest:?} is normal");
    }
}

/// Refused: one row per rule, plus the review's own edges. Each refusal is
/// the whole sentence: `guest mount path <escaped path> <rule>`.
#[test]
fn guest_mount_path_refuses_each_rule_naming_the_path_and_the_rule() {
    let rows: Vec<(String, &str)> = vec![
        // Not absolute.
        (String::new(), "is not absolute"),
        ("workspace".into(), "is not absolute"),
        ("./workspace".into(), "is not absolute"),
        // The guest root, however it is spelled.
        ("/".into(), "names the guest root"),
        ("//".into(), "names the guest root"),
        ("/.".into(), "names the guest root"),
        ("/..".into(), "names the guest root"),
        ("/a/..".into(), "names the guest root"),
        // Not in normal form: refused, never rewritten. A spelling is
        // suggested only where no `..` makes the lexical fold a guess.
        (
            "/tmp/".into(),
            "is not in normal form: write it as \"/tmp\"",
        ),
        (
            "//tmp".into(),
            "is not in normal form: write it as \"/tmp\"",
        ),
        (
            "/a//b".into(),
            "is not in normal form: write it as \"/a/b\"",
        ),
        (
            "/a/./b".into(),
            "is not in normal form: write it as \"/a/b\"",
        ),
        ("/a/../b".into(), "is not in normal form (no empty"),
        // #459's case: a `/tmp` reached through `..`.
        ("/etc/../tmp".into(), "is not in normal form (no empty"),
        ("/var/run/..".into(), "is not in normal form (no empty"),
        // HIGH-1: the Landlock list separator.
        (
            "/x:/".into(),
            "contains ':' (U+003A), the separator of the guest's Landlock",
        ),
        ("/mnt/c:data".into(), "contains ':' (U+003A)"),
        // HIGH-2: every whitespace the guest's `split_whitespace` splits on.
        ("/a b".into(), "contains whitespace U+0020"),
        ("/a\tb".into(), "contains whitespace U+0009"),
        ("/a\nb".into(), "contains whitespace U+000A"),
        ("/a\u{85}b".into(), "contains whitespace U+0085"),
        ("/a\u{a0}b".into(), "contains whitespace U+00A0"),
        ("/a\u{2028}b".into(), "contains whitespace U+2028"),
        ("/a\u{3000}b".into(), "contains whitespace U+3000"),
        // The guest kernel's own quoting character.
        ("/a\"b".into(), "contains '\"' (U+0022)"),
        // Not ASCII: the guest kernel splits its command line by byte, and
        // 0xA0 is a space to it (`à` is `C3 A0`); the rule is all of
        // non-ASCII, not that one byte (one rule, portable across tiers).
        (
            "/a\u{e0}lsm=capability".into(),
            "contains U+00E0, which is not ASCII",
        ),
        ("/données".into(), "contains U+00E9, which is not ASCII"),
        ("/日本".into(), "contains U+65E5, which is not ASCII"),
        // Control characters that are not whitespace.
        ("/a\0b".into(), "contains control character U+0000"),
        ("/a\u{7f}b".into(), "contains control character U+007F"),
        ("/a\u{9b}b".into(), "contains control character U+009B"),
        // The kernel's own filesystems, AT or UNDER, on every tier.
        ("/dev".into(), "overlaps the reserved guest directory /dev;"),
        (
            "/dev/shm".into(),
            "overlaps the reserved guest directory /dev;",
        ),
        (
            "/proc".into(),
            "overlaps the reserved guest directory /proc;",
        ),
        (
            "/proc/sys/kernel".into(),
            "overlaps the reserved guest directory /proc;",
        ),
        ("/sys".into(), "overlaps the reserved guest directory /sys;"),
        (
            "/sys/fs/cgroup".into(),
            "overlaps the reserved guest directory /sys;",
        ),
    ];
    for (guest, rule) in rows {
        let refusal = check_guest_mount_path(Path::new(&guest))
            .expect_err(&format!("{guest:?} must be refused"));
        assert_eq!(
            refusal,
            format!("guest mount path {guest:?} {}", rest_of(&refusal, &guest)),
            "{guest:?}: the refusal leads with the escaped path"
        );
        assert!(
            refusal.contains(rule),
            "{guest:?}: expected {rule:?} in {refusal:?}"
        );
        if !rule.starts_with("is not in normal form: write it as") {
            assert!(!refusal.contains("write it as"), "{refusal:?}");
        }
    }

    // Too long: the length is named, and only the head of the path echoed.
    let too_long = long_path(MAX_GUEST_MOUNT_PATH_BYTES + 1);
    let refusal = check_guest_mount_path(Path::new(&too_long)).unwrap_err();
    assert!(
        refusal.contains("is 4096 bytes, over the 4095-byte limit"),
        "{refusal:?}"
    );
    assert!(refusal.len() < 300, "the path is not echoed whole");
}

/// The text after `guest mount path <escaped path> `, or a marker that makes
/// the equality above fail with the whole refusal in view.
fn rest_of<'a>(refusal: &'a str, guest: &str) -> &'a str {
    refusal
        .strip_prefix(&format!("guest mount path {guest:?} "))
        .unwrap_or("<the refusal does not lead with the escaped path>")
}

/// A path that is not UTF-8 cannot be checked character by character, nor
/// echoed faithfully by `display()`: refused, escaped by `Debug`.
#[cfg(unix)]
#[test]
fn guest_mount_path_refuses_non_utf8() {
    use std::os::unix::ffi::OsStrExt;
    let guest = Path::new(std::ffi::OsStr::from_bytes(b"/a\xffb"));
    let refusal = check_guest_mount_path(guest).unwrap_err();
    assert_eq!(refusal, r#"guest mount path "/a\xFFb" is not valid UTF-8"#);
}

/// The UTF-8 prefix counts characters; the reported path length counts bytes.
#[test]
fn guest_mount_path_bounds_utf8_refusal_by_characters_not_bytes() {
    let guest = format!("/{}", "é".repeat(4096));
    let head = format!("/{}", "é".repeat(63));
    let refusal = check_guest_mount_path(Path::new(&guest)).unwrap_err();
    assert!(refusal.starts_with(&format!("guest mount path {head:?}… is 8193 bytes,")));
    assert!(refusal.len() < 512);
}

/// Non-Unicode paths use 64 encoded bytes, escaped without lossy conversion.
/// The prefix may contain invalid bytes, controls, or a partial UTF-8 scalar.
#[cfg(unix)]
#[test]
fn guest_mount_path_bounds_non_utf8_refusals_without_lossy_conversion() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let ascii_head = format!("/{}", "a".repeat(63));
    let split_scalar = format!("/{}", "é".repeat(32)).into_bytes()[..64].to_vec();
    let cases = [
        (ascii_head.as_bytes().to_vec(), ascii_head),
        (
            [vec![b'/'], vec![0xff; 63]].concat(),
            format!("/{}", "\\xff".repeat(63)),
        ),
        (
            [vec![b'/', b'"', b'\\', b'\n', 0], vec![b'a'; 59]].concat(),
            format!(r#"/\"\\\n\x00{}"#, "a".repeat(59)),
        ),
        (split_scalar, format!("/{}\\xc3", "\\xc3\\xa9".repeat(31))),
    ];
    for (head, escaped) in cases {
        assert_eq!(head.len(), 64);
        for len in [4096, 65536] {
            let mut bytes = vec![b'a'; len];
            bytes[..64].copy_from_slice(&head);
            // Also exercise an invalid byte beyond the displayed prefix.
            bytes[len - 1] = 0xff;
            let guest = Path::new(OsStr::from_bytes(&bytes));
            let refusal = check_guest_mount_path(guest).unwrap_err();
            let expected = format!(
                "guest mount path \"{escaped}\"… is {len} bytes, over the 4095-byte limit \
                 (first 64 encoded bytes shown; path is not valid UTF-8)"
            );
            assert!(
                refusal == expected,
                "expected a bounded escaped prefix for {len} bytes, got {} diagnostic bytes",
                refusal.len()
            );
            assert!(refusal.len() < 512);
            for shape in [
                GuestCmdlineShape::Firecracker,
                GuestCmdlineShape::MacOsVm,
                GuestCmdlineShape::WindowsVm,
            ] {
                let result = guest_kernel_cmdline(
                    shape,
                    &spec(vec![Mount::Tmpfs {
                        guest: guest.to_path_buf(),
                        size_bytes: 1 << 20,
                    }]),
                    GuestChannels::default(),
                );
                assert!(
                    matches!(result, Err(SandboxError::InvalidSpec(message)) if message == refusal)
                );
            }
        }
    }
}

fn spec(mounts: Vec<Mount>) -> SandboxSpec {
    SandboxSpec {
        kind_requested: SandboxKindRequest::NativeVm,
        limits: ResourceLimits {
            memory_bytes: 1 << 30,
            cpu_millicores: 1000,
            pids_max: Some(64),
            wall_time: Duration::from_secs(60),
            wasm_fuel: None,
            wasm_epoch_deadline_ms: None,
        },
        mounts,
        env: Vec::new(),
        networking: NetworkingMode::None,
        wasm_module: None,
        wasi_features: WasiFeatures {
            preopened_dirs: Vec::new(),
            env_vars: Vec::new(),
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
        label: String::new(),
        recipe_id: String::new(),
        recipe_content_hash: String::new(),
        name_hint: String::new(),
    }
}

/// Every VM shape's create door answers each rule with the validator's own
/// text, for a tmpfs and for a Bind in either mode — the read-only Bind
/// included, so the path is judged before Firecracker's own refusal of
/// read-only shares could answer instead. A clean path still builds a line.
#[test]
fn every_vm_shape_refuses_each_rule_with_the_validators_text() {
    let bad = [
        "/x:/",
        "/a proxenos.seccomp=off",
        "/a\u{a0}b",
        "/a\0b",
        "/a\"b",
        "/",
        "/etc/../tmp",
        "/tmp/",
        "relative",
        "/proc/sys",
    ];
    for shape in [
        GuestCmdlineShape::Firecracker,
        GuestCmdlineShape::MacOsVm,
        GuestCmdlineShape::WindowsVm,
    ] {
        for guest in bad {
            let expected = check_guest_mount_path(Path::new(guest)).unwrap_err();
            for mount in [
                Mount::Tmpfs {
                    guest: PathBuf::from(guest),
                    size_bytes: 1 << 20,
                },
                Mount::Bind {
                    host: PathBuf::from("/srv/ws"),
                    guest: PathBuf::from(guest),
                    readonly: false,
                },
                Mount::Bind {
                    host: PathBuf::from("/srv/ws"),
                    guest: PathBuf::from(guest),
                    readonly: true,
                },
            ] {
                // A clean mount first: the bad one is judged wherever it sits.
                let mounts = vec![
                    Mount::Tmpfs {
                        guest: PathBuf::from("/scratch"),
                        size_bytes: 1 << 20,
                    },
                    mount.clone(),
                ];
                match guest_kernel_cmdline(shape, &spec(mounts), GuestChannels::default()) {
                    Err(SandboxError::InvalidSpec(message)) => {
                        assert_eq!(message, expected, "{shape:?} {mount:?}")
                    }
                    other => panic!("{shape:?} {mount:?}: expected {expected:?}, got {other:?}"),
                }
            }
        }
        let clean = spec(vec![Mount::Tmpfs {
            guest: PathBuf::from("/scratch"),
            size_bytes: 1 << 20,
        }]);
        guest_kernel_cmdline(shape, &clean, GuestChannels::default())
            .unwrap_or_else(|error| panic!("{shape:?}: a clean path builds: {error}"));
    }
}
