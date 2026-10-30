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

    /// The update rule (rr-egress-hardening-16 F2), with an oracle that never
    /// asks the rule's own question: `next` is built from explicit partitions
    /// of `stored` — rows kept as they are, rows changed (the opt-in flipped)
    /// and rows added — and the update must be refused exactly when some
    /// changed or added row names a host the write rule refuses. Hosts are
    /// distinct, so no changed or added row can coincide with a stored one.
    #[test]
    fn an_update_is_refused_iff_a_row_it_adds_or_changes_fails(
        plan in prop::collection::vec((0usize..6, any::<bool>(), 0u8..3), 1..6),
    ) {
        let mut stored = Vec::new();
        let mut next = Vec::new();
        let mut judged_hosts = Vec::new();
        let mut used = std::collections::BTreeSet::new();
        for (host, opt_in, fate) in plan {
            if !used.insert(host) {
                continue;
            }
            let base = host_row(HOSTS[host], opt_in);
            match fate {
                // Kept: in both, identical, never judged.
                0 => {
                    stored.push(base.clone());
                    next.push(base);
                }
                // Changed: the stored row with its opt-in flipped.
                1 => {
                    stored.push(base.clone());
                    next.push(base.with_private_addresses(!opt_in));
                    judged_hosts.push(HOSTS[host]);
                }
                // Added: in `next` only.
                _ => {
                    next.push(base);
                    judged_hosts.push(HOSTS[host]);
                }
            }
        }
        prop_assume!(!stored.is_empty() && !next.is_empty());
        let policy = |d: Vec<AllowedDestination>| {
            proxenos_capabilities::NetworkPolicy::new(d, false, false, None).unwrap()
        };
        let want = judged_hosts.iter().all(|h| !REFUSED.contains(h));
        prop_assert_eq!(
            policy(next).check_write_addresses_beside(&policy(stored)).is_ok(),
            want
        );
    }
}

/// A small host set, and the ones the write rule refuses, named here
/// independently of the rule.
const HOSTS: [&str; 6] = [
    "localhost",
    "app.localhost",
    "127.0.0.1",
    "api.github.com",
    "nas.lan.example",
    "mylocalhost",
];
const REFUSED: [&str; 3] = ["localhost", "app.localhost", "127.0.0.1"];

fn host_row(host: &str, opt_in: bool) -> AllowedDestination {
    AllowedDestination::new(
        DnsHostPattern::parse(host).unwrap(),
        vec![443],
        vec![Protocol::Https],
    )
    .unwrap()
    .with_private_addresses(opt_in)
}
