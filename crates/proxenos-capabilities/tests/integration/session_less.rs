// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/4.6 review F-71: "ONE check site runs with no calling session"
//! (invariants.md §Capabilities; `.claude/rules/mesh.md`) had no guard. The
//! type cannot say it — `CheckContext.calling_session` is an `Option` because
//! that one site exists — so this scrapes every production `CheckContext`
//! literal in the workspace and requires exactly one whose `calling_session`
//! is not a `Some(<binding>)`: the host agent door's, in the daemon's
//! `agent.rs`. Review round 2 widened both readers: `Self { .. }` inside an
//! `impl` for `CheckContext` is a literal too, and a `Some(..)` around a
//! constructor or literal is a fabricated session, not a caller's.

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

/// The text between the `{` that ends at `open` and its matching `}`.
fn braced(text: &str, open: usize) -> Option<&str> {
    let mut depth = 1;
    for (offset, ch) in text[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(&text[open..open + offset]);
        }
    }
    None
}

/// The body of every struct literal named by `needle` (`CheckContext {` or
/// `Self {`) in `text`, brace-matched — never a `struct` declaration, an
/// `impl` header, or a `-> CheckContext {` / `-> Self {` fn signature.
fn literals_named<'a>(text: &'a str, needle: &str) -> Vec<&'a str> {
    let mut bodies = Vec::new();
    for (at, _) in text.match_indices(needle) {
        let before = text[..at].trim_end();
        if ["struct", "->", "impl", "for"]
            .iter()
            .any(|word| before.ends_with(word))
        {
            continue;
        }
        bodies.extend(braced(text, at + needle.len()));
    }
    bodies
}

/// Every `CheckContext` literal in `text`: `CheckContext { .. }` anywhere,
/// plus `Self { .. }` inside an `impl` block for `CheckContext` (review
/// round 2: a helper constructor is the natural first place a session-less
/// context would hide).
fn check_context_literals(text: &str) -> Vec<&str> {
    let mut bodies = literals_named(text, "CheckContext {");
    for (at, _) in text.match_indices("impl") {
        let after = &text[at..];
        let Some(open) = after.find('{') else {
            continue;
        };
        let header = &after[..open];
        let is_impl_header = after[4..].starts_with([' ', '<'])
            && !header.contains(';')
            && header.split_whitespace().any(|w| w == "CheckContext");
        if !is_impl_header {
            continue;
        }
        if let Some(block) = braced(after, open + 1) {
            bodies.extend(literals_named(block, "Self {"));
        }
    }
    bodies
}

/// Whether `value` (the text after `calling_session:`) is `Some(<a binding
/// path>)` — `session_id`, `scope.session`, `handle.granted_by_session`. A
/// constructor, a literal or a call inside the `Some(..)` (`SessionId::nil()`,
/// `SessionId(Uuid::nil())`) is a FABRICATED session: no caller's session,
/// the session-less case under another spelling (review round 2).
fn is_some_of_a_binding(value: &str) -> bool {
    let Some(inner) = value.strip_prefix("Some(") else {
        return false;
    };
    let Some(close) = inner.find(')') else {
        return false;
    };
    let path = inner[..close].trim();
    !path.is_empty()
        && path.split('.').all(|segment| {
            segment
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
                && segment
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        })
}

/// The readers themselves, on the spellings review round 2 found evading the
/// first version.
#[test]
fn the_session_less_scrape_reads_every_spelling() {
    for (value, binding) in [
        ("Some(session_id),", true),
        ("Some(scope.session),", true),
        ("Some(handle.granted_by_session),", true),
        ("None,", false),
        ("Some(SessionId::nil()),", false),
        ("Some(SessionId(Uuid::nil())),", false),
        ("Some(proxenos_types::SessionId(uuid::Uuid::nil())),", false),
        ("Some(Default::default()),", false),
        ("match ask {", false),
    ] {
        assert_eq!(is_some_of_a_binding(value), binding, "{value}");
    }
    let helper = "impl CheckContext {\n    pub fn host() -> Self {\n        Self {\n            \
                  calling_task: None,\n            calling_session: None,\n        }\n    }\n}\n";
    let bodies = check_context_literals(helper);
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    assert!(bodies[0].contains("calling_session: None"), "{bodies:?}");
    // A signature is not a literal; another type's `Self {` is not one either.
    assert!(check_context_literals("fn f() -> CheckContext {\n    make()\n}\n").is_empty());
    assert!(check_context_literals("impl From<X> for CheckContext {\n}\n").is_empty());
    assert!(
        check_context_literals("impl Other {\n fn f() -> Self { Self { a: 1 } } }\n").is_empty()
    );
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
            if !is_some_of_a_binding(value) {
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
