// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! One test binary instead of several, so macOS performs its first-exec
//! security assessment on a single freshly-linked artifact (`docs/future/0024`).

mod allow_list_table;
mod driver_proptest;
mod driver_table;
mod fingerprint_table;
#[path = "../../fuzz/fuzz_targets/framing_checks.rs"]
mod framing_fuzz;
mod framing_proptest;
mod framing_table;
mod fuzz_seeds_table;
mod hostkey_rsa_size_table;
mod identities_proptest;
mod identities_table;
mod session_bind_proptest;
mod session_bind_table;
mod tbs_proptest;
mod tbs_table;
mod vectors;
mod verdict_table;
mod wire_table;

/// Pretty Debug splits byte lists across lines; check both renderings.
fn assert_debug_redacts(value: &impl std::fmt::Debug, marker: &[u8]) {
    let decimal = marker
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",");
    for shown in [format!("{value:?}"), format!("{value:#?}")] {
        assert!(!shown.contains(std::str::from_utf8(marker).unwrap()));
        let compact: String = shown.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            !compact.contains(&decimal),
            "Debug exposed the raw byte marker"
        );
    }
}
