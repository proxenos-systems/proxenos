// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table twin of `write_address_proptest.rs` (future/0158,
//! rr-egress-hardening-8/-11): the write-door address rule, one row per
//! spelling. The `localhost` test is LABEL-anchored, never a lexical
//! suffix test, so `mylocalhost` and `xlocalhost.io` pass (the operator's
//! two named negatives). Lines naming a refused range carry the
//! private-address lint's fixture marker.

use proxenos_capabilities::{
    AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol, network_policy_to_proto,
    proto_to_network_policy,
};

fn dest(host: &str) -> AllowedDestination {
    AllowedDestination::new(
        DnsHostPattern::parse(host).unwrap(),
        vec![443],
        vec![Protocol::Https],
    )
    .unwrap()
}

#[test]
fn localhost_and_forbidden_literals_are_refused_at_write() {
    for host in [
        "localhost",
        "LocalHost.",
        "app.localhost",
        "a.b.localhost",
        "*.localhost",
        "*.dev.localhost",
        "127.0.0.1",
        "127.1.2.3",
        "0.0.0.0",
        "0.1.2.3",
        "169.254.169.254", // private-address: fixture
        "224.0.0.1",
        "255.255.255.255",
    ] {
        assert!(dest(host).check_write_address().is_err(), "{host:?}");
    }
}

#[test]
fn the_label_anchor_and_the_dialable_literals_pass() {
    for host in [
        "mylocalhost",
        "xlocalhost.io",
        "localhost.example",
        "localhostx",
        "*.mylocalhost",
        "api.github.com",
        "8.8.8.8",
        "10.0.0.1", // private-address: fixture
        "192.0.2.1",
        // The stated limit: a numeric spelling the resolver also reads is
        // not a strict dotted quad, so it passes here and the floor refuses
        // it at dial.
        "2130706433",
    ] {
        assert!(dest(host).check_write_address().is_ok(), "{host:?}");
    }
}

/// The rule runs at the write doors, never at decode: a stored policy
/// naming `localhost` still decodes (and so lists and revokes), and the
/// policy-level check names it.
#[test]
fn a_stored_localhost_row_still_decodes() {
    let policy = NetworkPolicy::new(
        vec![dest("api.github.com"), dest("localhost")],
        false,
        false,
        None,
    )
    .unwrap();
    let back = proto_to_network_policy(network_policy_to_proto(&policy)).unwrap();
    assert_eq!(back, policy);
    assert!(back.check_write_addresses().is_err());
    let clean = NetworkPolicy::new(vec![dest("api.github.com")], false, false, None).unwrap();
    assert!(clean.check_write_addresses().is_ok());
}
