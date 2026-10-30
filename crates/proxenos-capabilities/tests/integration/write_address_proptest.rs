// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `write_address_table.rs` (future/0158): the write-door
//! `localhost` rule is exactly "the last label is `localhost`", for exact
//! hosts and glob apexes, whatever the other labels, case or trailing dot;
//! and a strict dotted-quad literal passes iff the floor does not forbid it
//! (a private literal passes either way and is judged at dial).

use proptest::prelude::*;
use proxenos_capabilities::address::{AddressClass, classify};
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

    #[test]
    fn a_literal_passes_iff_the_floor_does_not_forbid_it(
        octets in any::<[u8; 4]>(),
        opt_in in any::<bool>(),
    ) {
        let addr = std::net::Ipv4Addr::from(octets);
        let destination = AllowedDestination::new(
            DnsHostPattern::parse(&addr.to_string()).unwrap(),
            vec![443],
            vec![Protocol::Https],
        )
        .unwrap()
        .with_private_addresses(opt_in);
        let not_forbidden = classify(addr.into()) != AddressClass::Forbidden;
        prop_assert_eq!(
            destination.check_write_address().is_ok(),
            not_forbidden,
            "{} opt-in {}",
            addr,
            opt_in
        );
    }

    /// The update rule (rr-egress-hardening-16 F2): the update door refuses
    /// exactly when some destination it adds or changes (absent, identical,
    /// from the stored row) fails the write rule.
    #[test]
    fn an_update_is_refused_iff_a_row_it_adds_or_changes_fails(
        stored in prop::collection::vec(row(), 1..4),
        next in prop::collection::vec(row(), 1..4),
    ) {
        let policy = |d: Vec<AllowedDestination>| {
            proxenos_capabilities::NetworkPolicy::new(d, false, false, None).unwrap()
        };
        let (stored, next) = (policy(stored), policy(next));
        let want = next
            .allowed_destinations
            .iter()
            .filter(|d| !stored.allowed_destinations.contains(d))
            .all(|d| d.check_write_address().is_ok());
        prop_assert_eq!(next.check_write_addresses_beside(&stored).is_ok(), want);
    }
}

/// A destination over a small host set mixing refused and admitted names,
/// with a random opt-in, so stored and next rows often coincide.
fn row() -> impl Strategy<Value = AllowedDestination> {
    (
        prop::sample::select(vec![
            "localhost",
            "app.localhost",
            "127.0.0.1",
            "api.github.com",
            "nas.lan.example",
            "mylocalhost",
        ]),
        any::<bool>(),
    )
        .prop_map(|(host, opt_in)| {
            AllowedDestination::new(
                DnsHostPattern::parse(host).unwrap(),
                vec![443],
                vec![Protocol::Https],
            )
            .unwrap()
            .with_private_addresses(opt_in)
        })
}
