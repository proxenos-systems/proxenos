// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table twin of `private_opt_in_proptest.rs`: the private-address opt-in
//! (`allow_private_addresses`, future/0158) on the wire, in the attenuation
//! order, and in the egress proxy's read. One row per rule.

use prost::Message;
use proxenos_capabilities::{
    AllowedDestination, Attenuable, CapabilityGrant, DnsHostPattern, NetworkPolicy, Protocol,
    network_policy_to_proto, proto_to_network_policy,
};

fn dest(host: &str, ports: &[u16], protocols: &[Protocol], private: bool) -> AllowedDestination {
    AllowedDestination::new(
        DnsHostPattern::parse(host).unwrap(),
        ports.to_vec(),
        protocols.to_vec(),
    )
    .unwrap()
    .with_private_addresses(private)
}

fn policy(dests: Vec<AllowedDestination>) -> NetworkPolicy {
    NetworkPolicy::new(dests, false, false, None).unwrap()
}

#[test]
fn a_new_destination_denies_private_addresses() {
    let d = AllowedDestination::new(
        DnsHostPattern::parse("nas.lan.example").unwrap(),
        vec![],
        vec![Protocol::Ssh],
    )
    .unwrap();
    assert!(!d.allow_private_addresses);
}

/// A row without the opt-in encodes exactly as it did before the field
/// existed (the field is absent), so stored bytes and every content hash
/// over them are unchanged; absent and an explicit `false` decode as deny.
#[test]
fn the_opt_in_is_written_only_when_true_and_absent_decodes_as_deny() {
    let deny = policy(vec![dest(
        "nas.lan.example",
        &[22],
        &[Protocol::Ssh],
        false,
    )]);
    let wire = network_policy_to_proto(&deny);
    assert_eq!(wire.allowed_destinations[0].allow_private_addresses, None);
    let mut legacy = wire.clone();
    legacy.allowed_destinations[0].allow_private_addresses = None;
    assert_eq!(wire.encode_to_vec(), legacy.encode_to_vec());

    let allow = policy(vec![dest("nas.lan.example", &[22], &[Protocol::Ssh], true)]);
    let wire = network_policy_to_proto(&allow);
    assert_eq!(
        wire.allowed_destinations[0].allow_private_addresses,
        Some(true)
    );
    assert_eq!(proto_to_network_policy(wire).unwrap(), allow);

    for (on_wire, decoded) in [(None, false), (Some(false), false), (Some(true), true)] {
        let mut wire = network_policy_to_proto(&deny);
        wire.allowed_destinations[0].allow_private_addresses = on_wire;
        let back = proto_to_network_policy(wire).unwrap();
        assert_eq!(
            back.allowed_destinations[0].allow_private_addresses, decoded,
            "{on_wire:?}"
        );
    }
}

/// The opt-in is the wider value: a child may drop it, never add it.
#[test]
fn a_child_may_drop_the_opt_in_but_never_add_it() {
    let rows = [
        (false, false, true),
        (false, true, true),
        (true, true, true),
        (true, false, false),
    ];
    for (child, parent, admitted) in rows {
        let c = CapabilityGrant::NetworkPolicy(policy(vec![dest(
            "nas.lan.example",
            &[22],
            &[Protocol::Ssh],
            child,
        )]));
        let p = CapabilityGrant::NetworkPolicy(policy(vec![dest(
            "nas.lan.example",
            &[22],
            &[Protocol::Ssh],
            parent,
        )]));
        assert_eq!(
            c.is_at_most_as_permissive_as(&p),
            admitted,
            "child {child}, parent {parent}"
        );
    }
    // Through a glob parent too: an opted-in exact child needs an opted-in
    // subsuming row.
    let child = CapabilityGrant::NetworkPolicy(policy(vec![dest(
        "nas.lan.example",
        &[22],
        &[Protocol::Ssh],
        true,
    )]));
    let parent = |private| {
        CapabilityGrant::NetworkPolicy(policy(vec![dest(
            "*.lan.example",
            &[22],
            &[Protocol::Ssh],
            private,
        )]))
    };
    assert!(child.is_at_most_as_permissive_as(&parent(true)));
    assert!(!child.is_at_most_as_permissive_as(&parent(false)));
}

#[test]
fn the_proxy_read_asks_the_destinations_that_admit_under_the_admitting_protocol() {
    // An opted-in glob covers an exact row that does not opt in.
    let p = policy(vec![
        dest("*.lan.example", &[22], &[Protocol::Ssh], true),
        dest("nas.lan.example", &[22], &[Protocol::Ssh], false),
    ]);
    assert!(p.admits_private("nas.lan.example", 22, Protocol::Ssh));
    // Not admitted at all: no opt-in to read.
    assert!(!p.admits_private("nas.lan.example", 2222, Protocol::Ssh));
    assert!(!p.admits_private("nas.other.example", 22, Protocol::Ssh));
    // The strict reading: an opt-in under another protocol on the same
    // port lends nothing to the protocol that admitted the CONNECT.
    let p = policy(vec![
        dest("nas.lan.example", &[22], &[Protocol::Https], true),
        dest("nas.lan.example", &[22], &[Protocol::Ssh], false),
    ]);
    assert_eq!(
        p.admitting_protocol("nas.lan.example", 22),
        Some(Protocol::Ssh)
    );
    assert!(!p.admits_private("nas.lan.example", 22, Protocol::Ssh));
    assert!(p.admits_private("nas.lan.example", 22, Protocol::Https));
    // No opt-in anywhere.
    let p = policy(vec![dest(
        "nas.lan.example",
        &[22],
        &[Protocol::Ssh],
        false,
    )]);
    assert!(!p.admits_private("nas.lan.example", 22, Protocol::Ssh));
}

/// The #786 review's F7: `admits_private` and `permits` share ONE admission
/// rule, gates included. An opted-in `Http` destination lends its opt-in only
/// while the policy allows plain HTTP, exactly when `permits` admits it.
#[test]
fn the_private_read_and_permits_share_the_allow_http_gate() {
    for allow_http in [false, true] {
        let p = NetworkPolicy::new(
            vec![dest("nas.lan.example", &[80], &[Protocol::Http], true)],
            allow_http,
            false,
            None,
        )
        .unwrap();
        assert_eq!(
            p.permits("nas.lan.example", 80, Protocol::Http),
            allow_http,
            "allow_http = {allow_http}"
        );
        assert_eq!(
            p.admits_private("nas.lan.example", 80, Protocol::Http),
            allow_http,
            "allow_http = {allow_http}"
        );
    }
}
