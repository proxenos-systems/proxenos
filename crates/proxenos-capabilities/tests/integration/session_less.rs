// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/4.6 review F-71: "ONE check site runs with no calling session"
//! (invariants.md §Capabilities; `.claude/rules/mesh.md`) had no guard. The
//! type cannot say it — `CheckContext.calling_session` is an `Option` because
//! that one site exists — so this scrapes every production `CheckContext`
//! literal in the workspace and requires exactly one whose `calling_session`
//! is not a `Some(..)`: the host agent door's, in the daemon's `agent.rs`.

use std::path::{Path, PathBuf};

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "tests" && name != "target" {
                rust_sources(&path, out);
            }
        } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") {
            out.push(path);
        }
    }
}

/// `text` with every inline test module — `#[cfg(test)]` or
/// `#[cfg(all(test, ..))]` on a `mod name { .. }` — blanked out: test rigs may
/// build a session-less context without being a production check site. (A
/// test module is often NOT the file's tail.)
fn production_part(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("#[cfg(") {
        let attr_end = rest[at..].find(']').map_or(rest.len(), |i| at + i + 1);
        let attr = &rest[at..attr_end];
        let after = rest[attr_end..].trim_start();
        let is_test_mod = attr.contains("test")
            && !attr.contains("not(test")
            && after.starts_with("mod ")
            && after
                .find(['{', ';'])
                .is_some_and(|i| after.as_bytes()[i] == b'{');
        if !is_test_mod {
            out.push_str(&rest[..attr_end]);
            rest = &rest[attr_end..];
            continue;
        }
        out.push_str(&rest[..at]);
        let open = rest.len() - after.len() + after.find('{').unwrap() + 1;
        let mut depth = 1;
        let mut end = rest.len();
        for (offset, ch) in rest[open..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                end = open + offset + 1;
                break;
            }
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The body of every `CheckContext { .. }` literal in `text` (brace-matched).
fn check_context_literals(text: &str) -> Vec<&str> {
    let mut bodies = Vec::new();
    for (at, needle) in text.match_indices("CheckContext {") {
        if text[..at].trim_end().ends_with("struct") {
            continue;
        }
        let open = at + needle.len();
        let mut depth = 1;
        for (offset, ch) in text[open..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                bodies.push(&text[open..open + offset]);
                break;
            }
        }
    }
    bodies
}

#[test]
fn exactly_one_production_check_site_has_no_calling_session() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for crate_dir in std::fs::read_dir(root.join("crates")).unwrap() {
        rust_sources(&crate_dir.unwrap().path().join("src"), &mut files);
    }
    rust_sources(&root.join("app/src-tauri/src"), &mut files);

    let mut literals = 0;
    let mut session_less = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for body in check_context_literals(&production_part(&text)) {
            literals += 1;
            let value = body
                .split_once("calling_session:")
                .unwrap_or_else(|| {
                    panic!(
                        "{}: a CheckContext literal without `calling_session:` (a `..` \
                         update hides the session from this scrape): {body}",
                        file.display()
                    )
                })
                .1
                .trim_start();
            if !value.starts_with("Some(") {
                session_less.push(
                    file.strip_prefix(&root)
                        .unwrap_or(file)
                        .display()
                        .to_string(),
                );
            }
        }
    }
    assert!(
        literals >= 7,
        "the scrape found only {literals} CheckContext literals (7 at gortyn/4.6) — did it lose the tree?"
    );
    assert_eq!(
        session_less,
        ["crates/proxenos-daemon/src/agent.rs"],
        "exactly ONE production check site may run without a calling session — the host \
         agent door's (invariants.md §Capabilities, gortyn/4.4); a second one is a new \
         session-less authority and must be decided, not added"
    );
}
