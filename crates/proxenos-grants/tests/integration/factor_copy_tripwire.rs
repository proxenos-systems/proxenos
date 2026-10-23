// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The factor-copy tripwire (gortyn/phase-6 decision 8, P6-11): the phone's
//! human-in-loop copy was REVIEWED for every factor kind the verifier accepts.
//! Each kind in [`FACTOR_KINDS`] carries a `// FACTOR-COPY-REVIEWED: <kind>`
//! line in `GrantDiff.swift`, written when that copy was reviewed for the
//! kind; a kind appended without one fails here.
//!
//! The copy names no factor (gortyn/7.1, the operator's ruling of
//! 2026-10-13: "each use needs a user-verified human approval at this seat"):
//! the verifier accepts any enrolled kind, so a named list would turn false
//! for records already signed the day a new kind ships. The review a new kind
//! gets is whether it IS a user-verified human approval at the seat.

use proxenos_grants::approval::FACTOR_KINDS;

const MARKER: &str = "// FACTOR-COPY-REVIEWED: ";

/// The kinds the file's markers name. A marker counts only as a line of its
/// own (a line comment, leading whitespace allowed), never inside code or a
/// string; `trim` also takes a checkout's `\r`.
fn reviewed_kinds(swift: &str) -> Vec<&str> {
    swift
        .lines()
        .filter_map(|line| line.trim().strip_prefix(MARKER))
        .map(str::trim)
        .collect()
}

#[test]
fn every_factor_kind_has_a_reviewed_phone_copy_marker() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../ios/ProxenosRoot/ProxenosRoot/GrantDiff.swift");
    let swift = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("the phone's GrantDiff.swift must be readable at {path:?}: {e}")
    });
    let reviewed = reviewed_kinds(&swift);
    let missing: Vec<&str> = FACTOR_KINDS
        .iter()
        .map(|kind| kind.as_str())
        .filter(|kind| !reviewed.contains(kind))
        .collect();
    assert!(
        missing.is_empty(),
        "factor kind(s) {missing:?} have no `{MARKER}<kind>` line in {path:?}: the phone's \
         human-in-loop row names the human approval that satisfies an allowance, so review that \
         copy for the new kind, then add the marker (reviewed: {reviewed:?})"
    );
}

/// The scrape itself: a marker on its own line counts, with any indentation
/// and a trailing `\r`; one after code on the same line, or spelled without
/// the space after `//`, does not.
#[test]
fn the_marker_scrape_reads_only_whole_line_markers() {
    let swift = "    // FACTOR-COPY-REVIEWED: macos_secure_enclave\r\n\
                 let x = 1 // FACTOR-COPY-REVIEWED: inline_kind\n\
                 //FACTOR-COPY-REVIEWED: no_space\n\
                 // FACTOR-COPY-REVIEWED: yubikey_piv\n";
    assert_eq!(
        reviewed_kinds(swift),
        ["macos_secure_enclave", "yubikey_piv"]
    );
}
