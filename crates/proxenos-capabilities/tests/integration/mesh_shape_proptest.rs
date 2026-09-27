// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `mesh_shape_table.rs` (gortyn/5.1 P5-1a): relational
//! properties of the fleet-seat shape rule over generated destinations.
//!
//! The load-bearing one is *what an admitted row can reach*: a destination
//! the rule admits admits exactly one (seat, 22, ssh) triple through
//! [`AllowedDestination::admits`] — the function that decides a live
//! connection — so no admitted row can widen to another seat, port or
//! protocol, whatever the generator produced.

use proptest::collection::vec;
use proptest::prelude::*;
use proxenos_capabilities::{
    AllowedDestination, DnsHostPattern, Protocol, is_mesh_host, mesh_seat_of_host,
};
use uuid::Uuid;

/// See `attenuation_proptest.rs`; `PROPTEST_CASES` overrides.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

fn uuid_strategy() -> impl Strategy<Value = Uuid> {
    prop::array::uniform16(any::<u8>()).prop_map(Uuid::from_bytes)
}

/// Hosts mixing every spelling the rule must tell apart: canonical,
/// uppercase, 32-hex and nested seat labels, the bare apex, lookalikes and
/// ordinary names, each optionally as a glob and/or with the FQDN dot.
fn host_strategy() -> impl Strategy<Value = String> {
    let body = prop_oneof![
        uuid_strategy().prop_map(|u| format!("{u}.mesh")),
        uuid_strategy().prop_map(|u| format!("{}.MESH", u.to_string().to_ascii_uppercase())),
        uuid_strategy().prop_map(|u| format!("{}.mesh", u.simple())),
        (uuid_strategy(), "[a-z]{1,4}").prop_map(|(u, l)| format!("{l}.{u}.mesh")),
        "[a-z0-9-]{1,10}".prop_map(|l| format!("{l}.mesh")),
        Just("mesh".to_string()),
        "[a-z]{1,6}".prop_map(|l| format!("{l}mesh")),
        "[a-z]{1,6}".prop_map(|l| format!("mesh.{l}")),
        "[a-z]{1,6}\\.[a-z]{2,3}",
    ];
    (body, any::<bool>(), any::<bool>()).prop_map(|(b, glob, dot)| {
        let mut h = if glob { format!("*.{b}") } else { b };
        if dot {
            h.push('.');
        }
        h
    })
}

fn protocol_strategy() -> impl Strategy<Value = Protocol> {
    prop_oneof![
        Just(Protocol::Https),
        Just(Protocol::Http),
        Just(Protocol::Ssh),
        Just(Protocol::Tcp),
    ]
}

fn destination_strategy() -> impl Strategy<Value = AllowedDestination> {
    (
        host_strategy(),
        vec(
            prop_oneof![Just(22u16), Just(443), Just(2222), 1u16..],
            0..3,
        ),
        vec(protocol_strategy(), 1..3),
    )
        .prop_filter_map("hosts that parse", |(host, ports, protocols)| {
            let pattern = DnsHostPattern::parse(&host).ok()?;
            AllowedDestination::new(pattern, ports, protocols).ok()
        })
}

/// A seat row one clause away from well-formed — or well-formed — plus a
/// probe aimed at its own seat's spellings, a sibling seat, or a lookalike.
/// A uniform generator lands an admitted row about once in 200 cases; this
/// one makes the admitted case common, so the property below is never
/// vacuous, and each perturbation is the clause a loosened rule would miss.
fn seat_row_and_probe() -> impl Strategy<Value = (AllowedDestination, String)> {
    (
        uuid_strategy(),
        uuid_strategy(),
        prop_oneof![
            Just(vec![]),
            Just(vec![22u16]),
            Just(vec![2222]),
            Just(vec![22, 2222])
        ],
        prop_oneof![
            3 => Just(vec![Protocol::Ssh]),
            1 => Just(vec![Protocol::Https]),
            1 => Just(vec![Protocol::Ssh, Protocol::Https]),
            1 => Just(vec![Protocol::Tcp]),
        ],
        0u8..4,
        0u8..6,
    )
        .prop_filter_map(
            "rows that construct",
            |(seat, sibling, ports, protocols, row_form, probe_form)| {
                let host = match row_form {
                    0 => format!("{seat}.mesh"),
                    1 => format!("{}.MESH.", seat.to_string().to_ascii_uppercase()),
                    2 => format!("{}.mesh", seat.simple()),
                    _ => format!("*.{seat}.mesh"),
                };
                let probe = match probe_form {
                    0 => format!("{seat}.mesh"),
                    1 => format!("{seat}.mesh."),
                    2 => format!("{}.MESH", seat.to_string().to_ascii_uppercase()),
                    3 => format!("{sibling}.mesh"),
                    4 => format!("x.{seat}.mesh"),
                    _ => format!("{}.mesh", seat.simple()),
                };
                let pattern = DnsHostPattern::parse(&host).ok()?;
                Some((
                    AllowedDestination::new(pattern, ports, protocols).ok()?,
                    probe,
                ))
            },
        )
}

proptest! {
    #![proptest_config(cfg())]

    /// An admitted seat row reaches exactly its seat, on 22, over ssh — and
    /// nothing the generator can aim at it besides.
    #[test]
    fn an_admitted_row_admits_only_its_seat_on_22_over_ssh(
        (row, probe_host) in prop_oneof![
            3 => seat_row_and_probe(),
            1 => (destination_strategy(), host_strategy()),
        ],
        probe_port in prop_oneof![Just(22u16), Just(443), Just(2222), 1u16..],
        probe_protocol in protocol_strategy(),
    ) {
        if let Ok(Some(seat)) = row.check_mesh_shape() {
            let own = format!("{seat}.mesh");
            prop_assert!(row.admits(&own, 22, Protocol::Ssh));
            if row.admits(&probe_host, probe_port, probe_protocol) {
                prop_assert_eq!(probe_port, 22);
                prop_assert_eq!(probe_protocol, Protocol::Ssh);
                prop_assert_eq!(mesh_seat_of_host(&probe_host), Some(seat));
            }
        }
    }

    /// The rule's scope is exactly the suffix: outside it the verdict is
    /// always "not this rule's business", inside it never is.
    #[test]
    fn the_verdict_is_none_iff_the_pattern_is_outside_the_suffix(
        row in destination_strategy(),
    ) {
        let outside = !row.host_pattern.is_mesh();
        prop_assert_eq!(matches!(row.check_mesh_shape(), Ok(None)), outside);
    }

    /// A glob in the suffix is never admitted, whatever it globs over.
    #[test]
    fn a_glob_in_the_suffix_is_always_refused(row in destination_strategy()) {
        if row.host_pattern.is_mesh()
            && matches!(row.host_pattern, DnsHostPattern::SubdomainGlob(_))
        {
            prop_assert!(row.check_mesh_shape().is_err());
        }
    }

    /// Case never decides: the verdict on an uppercased spelling of the
    /// same host is the verdict on the original.
    #[test]
    fn case_never_changes_the_verdict(
        host in host_strategy(),
        ports in vec(prop_oneof![Just(22u16), Just(2222)], 0..2),
        protocols in vec(protocol_strategy(), 1..3),
    ) {
        let build = |h: &str| {
            DnsHostPattern::parse(h)
                .ok()
                .and_then(|p| AllowedDestination::new(p, ports.clone(), protocols.clone()).ok())
                .map(|d| d.check_mesh_shape().ok())
        };
        prop_assert_eq!(build(&host), build(&host.to_ascii_uppercase()));
        prop_assert_eq!(is_mesh_host(&host), is_mesh_host(&host.to_ascii_uppercase()));
    }

    /// Every seat the host helper names is a canonical hyphenated uuid, and
    /// naming one implies the proxy claims the host.
    #[test]
    fn a_named_seat_is_canonical_and_claimed(host in host_strategy()) {
        if let Some(seat) = mesh_seat_of_host(&host) {
            let parsed = Uuid::parse_str(&seat).expect("a named seat parses");
            prop_assert_eq!(parsed.hyphenated().to_string(), seat);
            prop_assert!(is_mesh_host(&host));
        }
    }
}
