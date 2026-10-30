// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The egress proxy's test seams stay test seams (future/0158): no
//! production source names `with_loopback_upstream_for_tests` (which lets a
//! loopback address past the resolved-address floor) or
//! `with_resolver_for_tests` outside the egress module that defines them
//! (`crates/proxenos-sandbox/src/egress/`, which builds no proxy) and test
//! code. A production caller would be the floor's bypass.

use std::path::{Path, PathBuf};

const SEAMS: [&str; 2] = [
    "with_loopback_upstream_for_tests",
    "with_resolver_for_tests",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if name != "target" && name != "node_modules" {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Test code (an integration-test tree), or the egress module itself.
fn is_exempt(relative: &str) -> bool {
    relative.contains("/tests/") || relative.starts_with("crates/proxenos-sandbox/src/egress/")
}

#[test]
fn no_production_source_names_an_egress_test_seam() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for top in ["crates", "app/src-tauri", "ios", "macos"] {
        rust_files(&root.join(top), &mut files);
    }
    assert!(
        files.len() > 100,
        "the walk found the workspace: {}",
        files.len()
    );
    let mut offenders = Vec::new();
    for file in &files {
        let relative = file
            .strip_prefix(&root)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        if is_exempt(&relative) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        for seam in SEAMS {
            if text.contains(seam) {
                offenders.push(format!("{relative}: {seam}"));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "production code names a test seam: {offenders:?}"
    );
}
