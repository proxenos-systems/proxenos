// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The egress proxy's test seams stay test seams (future/0158): no
//! production source USES `with_loopback_upstream_for_tests` (which lets a
//! loopback address past the resolved-address floor) or
//! `with_resolver_for_tests` — a method call, a path call or a function value
//! alike; only test code does. Comment-only lines and the seam's own `fn`
//! definition line are the one exception; a trailing comment on a code line
//! counts. A production caller would be the floor's bypass.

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

/// Test code: an integration-test tree or a `*_tests.rs` unit-test file.
/// The egress module's production files are NOT exempt — they are where a
/// regression would most likely land; [`uses_seam`] lets their definitions
/// and doc links pass.
fn is_exempt(relative: &str) -> bool {
    relative.contains("/tests/") || relative.ends_with("_tests.rs")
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
            if uses_seam(&text, seam) {
                offenders.push(format!("{relative}: {seam}"));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "production code names a test seam: {offenders:?}"
    );
}

/// `true` iff `text` names `seam` on any line that is not a comment line
/// (its code starts with `//`: `//`, `///`, `//!`) or the seam's own `fn`
/// definition (a line that STARTS `fn <seam>` or `pub fn <seam>`). Inline comments are deliberately NOT stripped: a `//` inside a
/// string literal (a URL) would hide the rest of the line, so a trailing
/// comment naming a seam is an offence too, which costs nothing.
fn uses_seam(text: &str, seam: &str) -> bool {
    text.lines().any(|line| {
        let code = line.trim_start();
        let definition = code
            .strip_prefix("pub ")
            .unwrap_or(code)
            .starts_with(&format!("fn {seam}"));
        !code.starts_with("//") && code.contains(seam) && !definition
    })
}

#[test]
fn the_seam_guard_sees_every_use_and_passes_definitions_and_docs() {
    let seam = SEAMS[0];
    for used in [
        format!("let p = p.{seam}();"),
        format!("EgressProxy::{seam}(p)"),
        format!("    .map(EgressProxy::{seam})"),
        format!("let base = \"http://x\"; let p = p.{seam}();"),
        format!("let x = 1; // calls {seam} in a test"),
        format!("let p = p.{seam}(r); // see fn {seam}"),
    ] {
        assert!(uses_seam(&used, seam), "{used}");
    }
    for passed in [
        format!("    pub fn {seam}(mut self) -> Self {{"),
        format!("/// [`{seam}`](Self::{seam})"),
        format!("    // a plain comment naming {seam}"),
    ] {
        assert!(!uses_seam(&passed, seam), "{passed}");
    }
}
