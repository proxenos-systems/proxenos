// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `address_floor_table.rs` (future/0158): no spelling of
//! an IPv4 address changes its class. The IPv4-mapped, IPv4-compatible and
//! NAT64 well-known forms of every IPv4 address classify exactly as the
//! address itself, and every address inside a forbidden block is forbidden
//! whatever its host bits.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use proptest::prelude::*;
use proxenos_sandbox::egress::{AddressClass, classify};

/// See the capabilities crate's `attenuation_proptest.rs`;
/// `PROPTEST_CASES` overrides.
const CASES: u32 = 4096;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

fn nat64(v4: Ipv4Addr) -> Ipv6Addr {
    let bits = u32::from(v4);
    Ipv6Addr::new(0x64, 0xff9b, 0, 0, 0, 0, (bits >> 16) as u16, bits as u16)
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn every_embedded_spelling_classifies_as_its_ipv4(bits in any::<u32>()) {
        let v4 = Ipv4Addr::from(bits);
        let want = classify(IpAddr::V4(v4));
        prop_assert_eq!(classify(IpAddr::V6(v4.to_ipv6_mapped())), want, "mapped {}", v4);
        prop_assert_eq!(classify(IpAddr::V6(v4.to_ipv6_compatible())), want, "compatible {}", v4);
        prop_assert_eq!(classify(IpAddr::V6(nat64(v4))), want, "nat64 {}", v4);
    }

    #[test]
    fn every_host_in_a_forbidden_block_is_forbidden(
        block in prop_oneof![Just((0u32, 8u32)), Just((127 << 24, 8)), Just((0xa9fe << 16, 16)), Just((0xe0 << 24, 4))],
        host in any::<u32>(),
    ) {
        let (base, prefix) = block;
        let addr = Ipv4Addr::from(base | (host >> prefix));
        prop_assert_eq!(classify(IpAddr::V4(addr)), AddressClass::Forbidden, "{}", addr);
    }
}
