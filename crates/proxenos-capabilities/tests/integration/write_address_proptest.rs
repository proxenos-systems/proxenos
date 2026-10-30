// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `write_address_table.rs` (future/0158): the write-door
//! `localhost` rule is exactly "the last label is `localhost`", for exact
//! hosts and glob apexes, whatever the other labels, case or trailing dot.

use proptest::prelude::*;
use proxenos_capabilities::{AllowedDestination, DnsHostPattern, Protocol};

/// See `attenuation_proptest.rs`; `PROPTEST_CASES` overrides.
const CASES: u32 = 2048;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// Labels that sit near `localhost` lexically: the word itself in either
/// case, the word with a prefix or suffix glued on, and ordinary labels.
fn label() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("localhost".to_owned()),
        Just("LOCALHOST".to_owned()),
        "[a-z]{1,3}".prop_map(|p| format!("{p}localhost")),
        "[a-z]{1,3}".prop_map(|s| format!("localhost{s}")),
        "[a-z][a-z0-9-]{0,5}".prop_map(String::from),
    ]
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn localhost_is_refused_iff_it_is_the_last_label(
        labels in prop::collection::vec(label(), 1..4),
        glob in any::<bool>(),
        dot in any::<bool>(),
    ) {
        let body = labels.join(".");
        let mut text = if glob { format!("*.{body}") } else { body };
        if dot {
            text.push('.');
        }
        let pattern = DnsHostPattern::parse(&text).unwrap();
        let destination =
            AllowedDestination::new(pattern, vec![443], vec![Protocol::Https]).unwrap();
        let last_is_localhost = labels.last().unwrap().eq_ignore_ascii_case("localhost");
        prop_assert_eq!(
            destination.check_write_address().is_err(),
            last_is_localhost,
            "{}",
            text
        );
    }
}
