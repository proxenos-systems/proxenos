// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The guest-mount-path rules as properties (the `guest_mount_path_table`
//! twin; HIGH-1/HIGH-2 of the #459 `/tmp`-lens review).
//!
//! Whatever [`check_guest_mount_path`] admits is a fixed point of the ONE
//! normalizer and holds none of the banned characters. If the assembled line
//! fits its separate byte budget, the path survives as exactly ONE tmpfs
//! token and, on Firecracker, one entry of the `:`-split Landlock RW list.
//! Longer admitted paths must get the typed line-budget refusal. The
//! generators cover both length boundaries and are biased toward the
//! characters that matter (`/`, `.`, `:`, `"`, Unicode whitespace, controls,
//! non-ASCII — `à` carries the 0xA0 byte the guest kernel splits on),
//! so the rejection space is explored rather than sampled by luck.

use proptest::prelude::*;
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

/// One character, weighted toward the separators and the edge classes.
fn path_char() -> impl Strategy<Value = char> {
    prop_oneof![
        6 => Just('/'),
        4 => Just('.'),
        6 => prop::sample::select(vec!['a', 'b', 'z', '0', '-', '_']),
        1 => prop::sample::select(vec!['é', 'à', '日']),
        1 => Just(':'),
        1 => Just('"'),
        1 => Just('='),
        1 => prop::sample::select(vec![' ', '\t', '\n', '\u{85}', '\u{a0}', '\u{2028}', '\u{3000}']),
        1 => prop::sample::select(vec!['\0', '\u{1}', '\u{7f}', '\u{9b}']),
        1 => any::<char>(),
    ]
}

fn candidate() -> impl Strategy<Value = String> {
    let chars = || prop::collection::vec(path_char(), 0..24);
    prop_oneof![
        3 => chars().prop_map(|chars| chars.into_iter().collect()),
        // Under (or at) a reserved kernel filesystem often enough to matter.
        1 => (prop::sample::select(vec!["/dev", "/proc", "/sys"]), chars())
            .prop_map(|(dir, chars)| format!("{dir}{}", chars.into_iter().collect::<String>())),
        2 => prop::sample::select(vec![
            "/dev", "/dev/shm", "/proc", "/proc/sys", "/sys", "/sys/fs",
            "/devices/a", "/process", "/system", "//a", "/a/.", "/a/..",
            "/../../a", "/a/", "/a:/b", "/a\"b", "/a\0b", "/aàb",
        ]).prop_map(str::to_owned),
        2 => prop::sample::select(vec![4094, 4095, 4096, 4097, 8192]).prop_map(long_path),
        1 => (2usize..=8192).prop_map(long_path),
    ]
}

/// Exactly `len` ASCII bytes in normal form, with components at most 201
/// bytes. A one-byte remainder extends the last component, not a trailing `/`.
fn long_path(len: usize) -> String {
    assert!(len >= 2);
    let mut path = String::new();
    while path.len() < len {
        let remaining = len - path.len();
        if remaining == 1 {
            path.push('a');
        } else {
            path.push('/');
            path.push_str(&"a".repeat((remaining - 1).min(200)));
        }
    }
    path
}

/// At or under `/dev`, `/proc` or `/sys`, the kernel's own filesystems.
fn reserved(path: &str) -> bool {
    ["/dev", "/proc", "/sys"]
        .iter()
        .any(|dir| path == *dir || path.starts_with(&format!("{dir}/")))
}

/// Admitted paths by construction: short punctuation-bearing components or
/// long normal ASCII paths, including the validator's exact byte ceiling.
fn clean_path() -> impl Strategy<Value = String> {
    let short = prop::collection::vec("[a-zA-Z0-9_.=,+@-]{1,8}", 1..=6)
        .prop_map(|parts| format!("/{}", parts.join("/")))
        .prop_filter("a `.`/`..` component is not a name", |path| {
            path.split('/').skip(1).all(|c| c != "." && c != "..")
        });
    prop_oneof![
        3 => short,
        1 => (2usize..=MAX_GUEST_MOUNT_PATH_BYTES).prop_map(long_path),
        1 => Just(long_path(MAX_GUEST_MOUNT_PATH_BYTES)),
    ]
    .prop_filter("not under a reserved kernel filesystem", |path| {
        !reserved(path)
    })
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

fn tmpfs_line(shape: GuestCmdlineShape, path: &str) -> Result<String, SandboxError> {
    guest_kernel_cmdline(
        shape,
        &spec(vec![Mount::Tmpfs {
            guest: PathBuf::from(path),
            size_bytes: 1 << 20,
        }]),
        GuestChannels::default(),
    )
}

/// The tmpfs token carries the path once; Firecracker also carries it in
/// the Landlock RW list. Changing `/a` changes no other bytes in this spec.
fn path_copies(shape: GuestCmdlineShape) -> usize {
    if shape == GuestCmdlineShape::Firecracker {
        2
    } else {
        1
    }
}

/// Path admission and line capacity are independent. Within the budget,
/// both readers see exactly one tmpfs token and Firecracker has one RW entry.
///
/// Firecracker's own `/tmp` tmpfs, and its RW entry, are left out when the
/// caller's mount is at or under `/tmp`, so the line is measured against a
/// reference path on the same side of that line.
fn assert_rides_as_one_item(path: &str, shape: GuestCmdlineShape) -> Result<(), TestCaseError> {
    let under_tmp = Path::new(path).starts_with("/tmp");
    let reference = if under_tmp { "/tmp" } else { "/a" };
    let short_len = tmpfs_line(shape, reference).unwrap().len();
    let expected_len = short_len + path_copies(shape) * (path.len() - reference.len());
    let result = tmpfs_line(shape, path);
    if expected_len > shape.cmdline_ceiling(false) {
        let expected = format!(
            "guest kernel command line is {expected_len} bytes, over this backend's {}-byte ceiling",
            shape.cmdline_ceiling(false)
        );
        prop_assert!(
            matches!(&result, Err(SandboxError::InvalidSpec(message)) if message.starts_with(&expected)),
            "expected line-budget refusal: {:?}",
            result
        );
        return Ok(());
    }
    let line = result.map_err(|error| TestCaseError::fail(format!("{path:?}: {error}")))?;
    prop_assert_eq!(line.len(), expected_len);
    let tokens: Vec<&str> = line.split_whitespace().collect();
    // Quotes are refused, so the kernel's token boundaries are just its
    // byte-wise isspace set. Compare them with the entrypoint's Unicode split.
    prop_assert!(!line.contains('"'));
    let kernel_tokens: Vec<&[u8]> = line
        .as_bytes()
        .split(|byte| matches!(byte, 0x09..=0x0d | 0x20 | 0xa0))
        .filter(|token| !token.is_empty())
        .collect();
    prop_assert_eq!(
        kernel_tokens,
        tokens
            .iter()
            .map(|token| token.as_bytes())
            .collect::<Vec<_>>()
    );
    if shape == GuestCmdlineShape::Firecracker {
        let rw: Vec<&str> = tokens
            .iter()
            .find_map(|t| t.split_once("=PROXENOS_LANDLOCK_RW_PATHS=").map(|(_, v)| v))
            .ok_or_else(|| TestCaseError::fail("no RW list"))?
            .split(':')
            .filter(|entry| !entry.is_empty())
            .collect();
        let mut expected_rw = vec![path, "/run/proxenos"];
        if !under_tmp {
            expected_rw.push("/tmp");
        }
        prop_assert_eq!(rw, expected_rw);
    }
    let tmpfs: Vec<&&str> = tokens
        .iter()
        .filter(|t| t.starts_with("proxenos.tmpfs."))
        .collect();
    // Firecracker and AVF append their run-dir tmpfs, and Firecracker its
    // `/tmp` tmpfs unless the caller's mount displaces it; the HCS
    // translator carries only the caller's tmpfs here.
    let expected_tmpfs = match shape {
        GuestCmdlineShape::WindowsVm => 1,
        GuestCmdlineShape::MacOsVm => 2,
        GuestCmdlineShape::Firecracker if under_tmp => 2,
        GuestCmdlineShape::Firecracker => 3,
    };
    prop_assert_eq!(tmpfs.len(), expected_tmpfs, "{:?}", tmpfs);
    let expected_token = format!("proxenos.tmpfs.0={path}:{}", 1u64 << 20);
    prop_assert_eq!(*tmpfs[0], expected_token.as_str());
    Ok(())
}

#[test]
fn long_paths_obey_the_path_limit_and_cmdline_budget_independently() {
    for shape in [
        GuestCmdlineShape::Firecracker,
        GuestCmdlineShape::MacOsVm,
        GuestCmdlineShape::WindowsVm,
    ] {
        let largest_fitting_path = 2
            + (shape.cmdline_ceiling(false) - tmpfs_line(shape, "/a").unwrap().len())
                / path_copies(shape);
        for len in [
            2,
            200,
            201,
            202,
            largest_fitting_path - 1,
            largest_fitting_path,
            largest_fitting_path + 1,
            4094,
            4095,
            4096,
            4097,
            8192,
        ] {
            let path = long_path(len);
            assert_eq!(path.len(), len);
            assert_eq!(normalize_guest_path(&path), path);
            if len <= MAX_GUEST_MOUNT_PATH_BYTES {
                assert_eq!(check_guest_mount_path(Path::new(&path)), Ok(()));
                assert_rides_as_one_item(&path, shape).unwrap();
            } else {
                let refusal = check_guest_mount_path(Path::new(&path)).unwrap_err();
                assert!(refusal.contains(&format!("is {len} bytes, over the 4095-byte limit")));
                assert!(
                    matches!(tmpfs_line(shape, &path), Err(SandboxError::InvalidSpec(message)) if message == refusal)
                );
            }
        }
    }
}

/// The clean-path generator rarely spells `tmp`, so the oracle's under-`/tmp`
/// side is pinned here on every shape.
#[test]
fn a_path_at_or_under_tmp_rides_as_one_item() {
    for shape in [
        GuestCmdlineShape::Firecracker,
        GuestCmdlineShape::MacOsVm,
        GuestCmdlineShape::WindowsVm,
    ] {
        for path in ["/tmp", "/tmp/a", "/tmpdata"] {
            assert_eq!(check_guest_mount_path(Path::new(path)), Ok(()));
            assert_rides_as_one_item(path, shape).unwrap();
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// Every admitted path is normal and clean, and either rides as one item
    /// or exceeds the separate line budget. Every rejection has a path rule.
    #[test]
    fn an_admitted_path_is_normal_clean_and_rides_as_one_item(path in candidate()) {
        let banned =
            |c: char| c == ':' || c == '"' || !c.is_ascii() || c.is_whitespace() || c.is_control();
        match check_guest_mount_path(Path::new(&path)) {
            Ok(()) => {
                prop_assert!(path.starts_with('/') && path != "/");
                prop_assert_eq!(normalize_guest_path(&path), path.clone());
                prop_assert!(!path.chars().any(banned), "{:?}", path);
                prop_assert!(!reserved(&path), "{:?}", path);
                prop_assert!(path.len() <= MAX_GUEST_MOUNT_PATH_BYTES);
                assert_rides_as_one_item(&path, GuestCmdlineShape::Firecracker)?;
            }
            Err(refusal) => {
                prop_assert!(refusal.starts_with("guest mount path "), "{:?}", refusal);
                prop_assert!(
                    path.len() > MAX_GUEST_MOUNT_PATH_BYTES
                        || !path.starts_with('/')
                        || path.chars().any(banned)
                        || normalize_guest_path(&path) != path
                        || normalize_guest_path(&path) == "/"
                        || reserved(&path),
                    "{:?} refused for no rule: {:?}", path, refusal
                );
            }
        }
    }

    /// The normalizer is idempotent: its output is always its own fixed point.
    #[test]
    fn the_normalizer_is_idempotent(path in candidate()) {
        let once = normalize_guest_path(&path);
        prop_assert_eq!(normalize_guest_path(&once), once);
    }

    /// The rules are not vacuous: clean paths through 4,095 bytes are admitted;
    /// the assembled line either preserves their tokens or refuses its budget.
    #[test]
    fn a_clean_path_is_admitted(path in clean_path()) {
        prop_assert_eq!(check_guest_mount_path(Path::new(&path)), Ok(()));
        assert_rides_as_one_item(&path, GuestCmdlineShape::Firecracker)?;
    }
}
