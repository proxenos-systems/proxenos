// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The helpers' failure tables tripwire (gortyn/7 secreview S21): each
//! approval helper names the `failed <kind>` tokens it may write in its own
//! hand-copied table — the Linux `proxenos-factor`'s `Failure::as_str`
//! (`crates/proxenos-factor/src/protocol.rs`) and the Mac
//! `proxenos-approval`'s `Kind` (`macos/proxenos-approval/Kind.swift`). Neither
//! can link this crate (the Linux helper links no grant plane, Q17; the Mac
//! one is Swift), so the copies are read here as text and every token must be
//! one [`FactorFailure::from_helper`] accepts: a registered string the helper
//! may report. A drifted token is fail-closed at the runner
//! (`helper_unavailable`) but misnames the failure on the row; this names it
//! at the gate instead.

use proxenos_grants::approval::FactorFailure;

fn read(relative: &str) -> (std::path::PathBuf, String) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("the helper's failure table must be readable at {path:?}: {e}"));
    // A Windows checkout may carry `\r\n`; the scrapes split on `\n`.
    (path, text.replace("\r\n", "\n"))
}

/// The quoted string of a line shaped `<prefix>"<token>"<suffix>`, else `None`.
fn quoted<'a>(line: &'a str, prefix: &str, suffix: &str) -> Option<&'a str> {
    line.trim()
        .strip_prefix(prefix)?
        .strip_suffix(suffix)?
        .strip_prefix('"')?
        .strip_suffix('"')
}

/// The Rust table: the arms of `Failure::as_str`, each `Self::<Name> =>
/// "<token>",`. Every line of the function's body that names `Self::` must
/// scrape, so a reshaped arm fails here instead of dropping out unseen.
fn linux_tokens(rust: &str) -> Vec<&str> {
    let body = rust
        .split_once("fn as_str(self) -> &'static str {")
        .expect("protocol.rs keeps `Failure::as_str`")
        .1
        .split_once("\n    }\n")
        .expect("the function ends")
        .0;
    body.lines()
        .filter(|line| line.contains("Self::"))
        .map(|line| {
            let arm = line.trim().split_once(" => ").map_or("", |(_, rhs)| rhs);
            quoted(arm, "", ",")
                .unwrap_or_else(|| panic!("an arm the scrape cannot read: {line:?}"))
        })
        .collect()
}

/// The Swift table: `Kind`'s cases, each `case <name> = "<token>"`. Every
/// `case` line of the enum must scrape.
fn mac_tokens(swift: &str) -> Vec<&str> {
    let body = swift
        .split_once("enum Kind: String, Error {")
        .expect("Kind.swift keeps `enum Kind`")
        .1
        .split_once("\n}")
        .expect("the enum ends")
        .0;
    body.lines()
        .filter(|line| line.trim().starts_with("case "))
        .map(|line| {
            let value = line.split_once(" = ").map_or("", |(_, rhs)| rhs);
            quoted(value, "", "")
                .unwrap_or_else(|| panic!("a case the scrape cannot read: {line:?}"))
        })
        .collect()
}

fn assert_registered(table: &str, path: &std::path::Path, tokens: &[&str]) {
    assert!(
        !tokens.is_empty(),
        "{table}: no token scraped from {path:?}"
    );
    let strays: Vec<&str> = tokens
        .iter()
        .copied()
        .filter(|token| FactorFailure::from_helper(token).is_none())
        .collect();
    assert!(
        strays.is_empty(),
        "{table} ({path:?}) names {strays:?}, which no helper may report: each token must be a \
         registered `factor_failure` string other than `signature_invalid` (FACTOR_FAILURES)"
    );
}

#[test]
fn every_helper_failure_token_is_a_registered_helper_failure() {
    let (path, rust) = read("../proxenos-factor/src/protocol.rs");
    assert_registered("the Linux helper's Failure", &path, &linux_tokens(&rust));
    let (path, swift) = read("../../macos/proxenos-approval/Kind.swift");
    assert_registered("the Mac helper's Kind", &path, &mac_tokens(&swift));
}

/// The scrapes themselves: each reads every arm or case of its table, with a
/// checkout's `\r`, and refuses one it cannot read rather than skipping it.
#[test]
fn the_failure_table_scrapes_read_every_entry() {
    let rust = "impl Failure {\n    pub(crate) fn as_str(self) -> &'static str {\n        \
                match self {\n            Self::A => \"token_absent\",\r\n            \
                Self::B => \"pin_wrong\",\n        }\n    }\n}\nSelf::C => \"not_in_as_str\",\n";
    assert_eq!(linux_tokens(rust), ["token_absent", "pin_wrong"]);
    let swift = "// case comment = \"no\"\nenum Kind: String, Error {\n    case a = \"session_locked\"\r\n    \
                 // a comment\n    case b = \"pin_blocked\"\n}\ncase c = \"outside\"\n";
    assert_eq!(mac_tokens(swift), ["session_locked", "pin_blocked"]);
    for (bad, scrape) in [
        (
            "fn as_str(self) -> &'static str {\n        Self::A => SOME_CONST,\n    }\n",
            linux_tokens as fn(&str) -> Vec<&str>,
        ),
        (
            "enum Kind: String, Error {\n    case a\n}\n",
            mac_tokens as fn(&str) -> Vec<&str>,
        ),
    ] {
        assert!(
            std::panic::catch_unwind(|| scrape(bad)).is_err(),
            "an unreadable entry must fail the scrape: {bad:?}"
        );
    }
}
