// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `private_opt_in_table.rs` (future/0158): attenuation
//! never widens private-address reach. For any child policy the lattice
//! admits under a parent, every concrete `(host, port, protocol)` the child
//! dials private addresses for, the parent dials them for too; and the
//! codec round-trips the opt-in on every generated row.

use proptest::collection::vec;
use proptest::prelude::*;
use proxenos_capabilities::{
    AllowedDestination, Attenuable, CapabilityGrant, DnsHostPattern, NetworkPolicy, Protocol,
    network_policy_to_proto, proto_to_network_policy,
};

/// See `attenuation_proptest.rs`; `PROPTEST_CASES` overrides.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

const HOSTS: [&str; 4] = [
    "a.lan.example",
    "b.lan.example",
    "lan.example",
    "x.other.example",
];
const PATTERNS: [&str; 5] = [
    "a.lan.example",
    "b.lan.example",
    "*.lan.example",
    "lan.example",
    "*.other.example",
];
const PORTS: [u16; 3] = [22, 443, 2222];
const PROTOCOLS: [Protocol; 3] = [Protocol::Ssh, Protocol::Https, Protocol::Tcp];

fn destination() -> impl Strategy<Value = AllowedDestination> {
    (
        prop::sample::select(PATTERNS.to_vec()),
        vec(prop::sample::select(PORTS.to_vec()), 0..3),
        vec(prop::sample::select(PROTOCOLS.to_vec()), 1..3),
        any::<bool>(),
    )
        .prop_map(|(host, ports, protocols, private)| {
            AllowedDestination::new(DnsHostPattern::parse(host).unwrap(), ports, protocols)
                .unwrap()
                .with_private_addresses(private)
        })
}

fn policy() -> impl Strategy<Value = NetworkPolicy> {
    vec(destination(), 1..4).prop_map(|d| NetworkPolicy::new(d, false, false, None).unwrap())
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn an_admitted_child_never_widens_private_reach(child in policy(), parent in policy()) {
        let c = CapabilityGrant::NetworkPolicy(child.clone());
        let p = CapabilityGrant::NetworkPolicy(parent.clone());
        if c.is_at_most_as_permissive_as(&p) {
            for host in HOSTS {
                for port in PORTS {
                    for protocol in PROTOCOLS {
                        if child.admits_private(host, port, protocol) {
                            prop_assert!(
                                parent.admits_private(host, port, protocol),
                                "{host}:{port} {protocol:?}: child {child:?} parent {parent:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_codec_round_trips_the_opt_in(p in policy()) {
        prop_assert_eq!(proto_to_network_policy(network_policy_to_proto(&p)).unwrap(), p);
    }
}
