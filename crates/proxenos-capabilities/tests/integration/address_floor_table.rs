// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table twin of `address_floor_proptest.rs` (future/0158): the resolved-
//! address floor's classes, one row per range edge and per embedded form,
//! so a mutant that drops a range or a canonicalization reds a named row.
//! Lines naming a refused range carry the private-address lint's fixture
//! marker: this is the code under test that classifies them.

use std::net::IpAddr;

use proxenos_capabilities::address::{AddressClass, classify};

fn check(rows: &[(&str, AddressClass)]) {
    for (text, want) in rows {
        let addr: IpAddr = text.parse().expect("the table's addresses all parse");
        assert_eq!(classify(addr), *want, "{text}");
    }
}

#[test]
fn the_always_deny_set_is_forbidden_in_every_spelling() {
    use AddressClass::Forbidden as F;
    check(&[
        ("127.0.0.1", F),
        ("127.255.255.254", F),
        ("0.0.0.0", F),
        ("0.1.2.3", F),
        ("0.255.255.255", F),
        ("169.254.169.254", F), // private-address: fixture
        ("169.254.0.1", F),     // private-address: fixture
        ("255.255.255.255", F),
        ("224.0.0.1", F),
        ("239.255.255.250", F),
        ("::1", F),
        ("::", F),
        ("fe80::1", F),      // private-address: fixture
        ("febf:ffff::1", F), // private-address: fixture
        ("ff02::1", F),
        ("::ffff:127.0.0.1", F),
        ("::ffff:169.254.169.254", F), // private-address: fixture
        ("::ffff:0.0.0.0", F),
        ("::127.0.0.1", F),
        ("64:ff9b::7f00:1", F),
        ("64:ff9b::a9fe:a9fe", F),
        ("64:ff9b::ffff:ffff", F),
    ]);
}

#[test]
fn the_private_ranges_are_private_in_every_spelling() {
    use AddressClass::Private as P;
    check(&[
        ("10.0.0.1", P),           // private-address: fixture
        ("10.255.255.255", P),     // private-address: fixture
        ("172.16.0.1", P),         // private-address: fixture
        ("172.31.255.255", P),     // private-address: fixture
        ("192.168.1.1", P),        // private-address: fixture
        ("100.64.0.1", P),         // private-address: fixture
        ("100.127.255.255", P),    // private-address: fixture
        ("fc00::1", P),            // private-address: fixture
        ("fdff:ffff::1", P),       // private-address: fixture
        ("::ffff:10.0.0.1", P),    // private-address: fixture
        ("::ffff:192.168.1.1", P), // private-address: fixture
        ("64:ff9b::a00:1", P),
        ("64:ff9b::c0a8:101", P),
    ]);
}

#[test]
fn the_edges_and_the_stated_residuals_are_public() {
    use AddressClass::Public as U;
    check(&[
        ("1.1.1.1", U),
        ("8.8.8.8", U),
        ("1.0.0.0", U),
        ("126.255.255.255", U),
        ("128.0.0.0", U),
        ("172.15.255.255", U),
        ("172.32.0.0", U),
        ("100.63.255.255", U),
        ("100.128.0.0", U),
        ("169.253.255.255", U),
        ("169.255.0.0", U),
        ("223.255.255.255", U),
        ("192.0.2.1", U),
        ("2001:db8::1", U),
        ("fbff:ffff::1", U),
        ("fec0::1", U),
        ("::ffff:1.1.1.1", U),
        ("64:ff9b::101:101", U),
        // Stated residuals: each reaches a relay, not this host.
        ("64:ff9b:1::7f00:1", U),
        ("2002:7f00:1::", U),
        ("240.0.0.1", U),
    ]);
}
