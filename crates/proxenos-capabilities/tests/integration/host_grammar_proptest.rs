// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `host_grammar_table.rs` (future/0112): the proxy's
//! admitted language is the policy's own.
//!
//! - Every connection target a pattern matches parses as an EXACT pattern
//!   that the matching pattern subsumes, so the matcher, the parser and the
//!   `Attenuable` order agree on every generated name.
//! - The `.mesh` claim is unchanged: `is_mesh_host` equals a frozen copy of
//!   its definition before future/0112, so no spelling can leave the claim
//!   (and reach the resolver) because the matcher narrowed.

use proptest::prelude::*;
use proxenos_capabilities::{DnsHostPattern, is_mesh_host};

/// See `attenuation_proptest.rs`; `PROPTEST_CASES` overrides.
const CASES: u32 = 2048;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// A pattern apex and a host built from it: an arbitrary prefix over the
/// characters the grammar must tell apart (empty labels, `_`, `*`, case)
/// glued to the apex, with zero to two trailing dots.
fn apex_and_host(apex: impl Strategy<Value = String>) -> impl Strategy<Value = (String, String)> {
    (apex, "[a-zA-Z0-9._*-]{0,12}", 0usize..3).prop_map(|(apex, prefix, dots)| {
        let host = format!("{prefix}{apex}{}", ".".repeat(dots));
        (apex, host)
    })
}

/// `is_mesh_host` as it stood before future/0112, kept verbatim.
fn frozen_is_mesh_host(host: &str) -> bool {
    let mut name = host.to_ascii_lowercase();
    if name.ends_with('.') {
        name.pop();
    }
    name == "mesh"
        || name
            .strip_suffix("mesh")
            .is_some_and(|prefix| !prefix.is_empty() && prefix.ends_with('.'))
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn every_matched_host_is_an_exact_pattern_the_matcher_subsumes(
        (apex, host) in apex_and_host("[a-z]{1,5}\\.[a-z]{2,3}".prop_map(String::from)),
        glob in any::<bool>(),
    ) {
        let text = if glob { format!("*.{apex}") } else { apex };
        let pattern = DnsHostPattern::parse(&text).unwrap();
        if pattern.matches(&host) {
            let parsed = DnsHostPattern::parse(&host);
            prop_assert!(
                matches!(parsed, Ok(DnsHostPattern::Exact(_))),
                "{text} matched {host:?}, which does not parse as an exact pattern: {parsed:?}"
            );
            let exact = parsed.unwrap();
            prop_assert!(exact.is_subset_of(&pattern), "{host:?} ⊄ {text}");
        }
    }

    #[test]
    fn the_mesh_claim_is_unchanged(
        (_apex, host) in apex_and_host(prop_oneof![
            Just("mesh".to_owned()),
            Just("MESH".to_owned()),
            "[a-z]{1,4}mesh".prop_map(String::from),
        ]),
    ) {
        prop_assert_eq!(is_mesh_host(&host), frozen_is_mesh_host(&host), "{:?}", host);
    }
}
