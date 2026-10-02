// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The guest-mount-path rules as properties (the `guest_mount_path_table`
//! twin; HIGH-1/HIGH-2 of the #459 `/tmp`-lens review).
//!
//! Whatever [`check_guest_mount_path`] admits is a fixed point of the ONE
//! normalizer, holds none of the banned characters, and survives both
//! separator-delimited strings it rides as exactly ONE item: one entry of the
//! guest's `:`-split Landlock RW list, and one mount token of the
//! whitespace-split kernel command line. The generator is biased toward the
//! characters that matter (`/`, `.`, `:`, `"`, Unicode whitespace, controls,
//! non-ASCII — `à` carries the 0xA0 byte the guest kernel splits on),
//! so the rejection space is explored rather than sampled by luck.

use proptest::prelude::*;
use proxenos_sandbox::backend::cmdline::{GuestChannels, GuestCmdlineShape, guest_kernel_cmdline};
use proxenos_sandbox::backend::{check_guest_mount_path, normalize_guest_path};
use proxenos_sandbox::{
    Mount, NetworkingMode, ResourceLimits, SandboxKindRequest, SandboxSpec, WasiFeatures,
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
    ]
}

/// At or under `/dev`, `/proc` or `/sys`, the kernel's own filesystems.
fn reserved(path: &str) -> bool {
    ["/dev", "/proc", "/sys"]
        .iter()
        .any(|dir| path == *dir || path.starts_with(&format!("{dir}/")))
}

/// Admitted paths by construction: `/` then 1–6 components drawn from a
/// clean alphabet that still includes dots inside names.
fn clean_path() -> impl Strategy<Value = String> {
    prop::collection::vec("[a-zA-Z0-9_.=,+@-]{1,8}", 1..6)
        .prop_map(|parts| format!("/{}", parts.join("/")))
        .prop_filter("a `.`/`..` component is not a name", |path| {
            path.split('/').skip(1).all(|c| c != "." && c != "..")
        })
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
        recipe_content_hash: String::new(),
        name_hint: String::new(),
    }
}

/// The admitted path survives the Firecracker line as exactly one Landlock
/// RW entry (the guest's `:` split, its empty-entry filter included) and as
/// exactly one tmpfs token (the guest's `split_whitespace`).
fn assert_rides_as_one_item(path: &str) -> Result<(), TestCaseError> {
    let line = guest_kernel_cmdline(
        GuestCmdlineShape::Firecracker,
        &spec(vec![Mount::Tmpfs {
            guest: PathBuf::from(path),
            size_bytes: 1 << 20,
        }]),
        GuestChannels::default(),
    )
    .map_err(|error| TestCaseError::fail(format!("{path:?} admitted, line refused: {error}")))?;
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let rw: Vec<&str> = tokens
        .iter()
        .find_map(|t| t.split_once("=PROXENOS_LANDLOCK_RW_PATHS=").map(|(_, v)| v))
        .ok_or_else(|| TestCaseError::fail("no RW list"))?
        .split(':')
        .filter(|entry| !entry.is_empty())
        .collect();
    prop_assert_eq!(rw, vec![path, "/run/proxenos"]);
    let tmpfs: Vec<&&str> = tokens
        .iter()
        .filter(|t| t.starts_with("proxenos.tmpfs."))
        .collect();
    prop_assert_eq!(
        tmpfs.len(),
        2,
        "the spec tmpfs and the run dir: {:?}",
        tmpfs
    );
    let expected_token = format!("proxenos.tmpfs.0={path}:{}", 1u64 << 20);
    prop_assert_eq!(*tmpfs[0], expected_token.as_str());
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// Whatever is admitted is normal, clean, and rides as one item; whatever
    /// is not normal or carries a banned character is refused.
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
                assert_rides_as_one_item(&path)?;
            }
            Err(refusal) => {
                prop_assert!(refusal.starts_with("guest mount path "), "{:?}", refusal);
                prop_assert!(
                    !path.starts_with('/')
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

    /// The rules are not vacuous: every clean path is admitted, and rides.
    #[test]
    fn a_clean_path_is_admitted(path in clean_path()) {
        prop_assert_eq!(check_guest_mount_path(Path::new(&path)), Ok(()));
        assert_rides_as_one_item(&path)?;
    }
}
