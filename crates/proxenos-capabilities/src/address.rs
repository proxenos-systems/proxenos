// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The resolved-address floor (future/0158): what the egress proxy does
//! with an address an admitted name resolved to. One deny set, read by the
//! proxy at dial time and by the write doors
//! ([`crate::NetworkPolicy::check_write_addresses`] at an insert or an issue,
//! [`crate::NetworkPolicy::check_write_addresses_beside`] at a recipe update
//! or an attenuation).
//!
//! The allow-list is judged on the NAME; this module judges the ADDRESS the
//! name produced, so an admitted name cannot carry a sandbox to the host's
//! own loopback, the link-local cloud-metadata address, or the LAN. Three
//! classes:
//!
//! - [`AddressClass::Forbidden`]: never dialed, with no override — loopback,
//!   "this network" (all of `0/8`), link-local, broadcast and multicast, and
//!   their IPv6 counterparts (`::1`, `::`, fe80/10 link-local, ff00/8 multicast).
//! - [`AddressClass::Private`]: dialed only when an admitting destination
//!   carries `allow_private_addresses` — RFC 1918, CGNAT `100.64/10` and
//!   IPv6 unique-local fc00/7.
//! - [`AddressClass::Public`]: everything else.
//!
//! An IPv6 address that embeds an IPv4 one — IPv4-mapped (`::ffff:a.b.c.d`),
//! IPv4-compatible (`::a.b.c.d`) or NAT64 well-known (`64:ff9b::/96`) — is
//! judged as its embedded address, so no spelling of a forbidden IPv4
//! address escapes. Not judged as embedded (stated residuals, each reaching
//! a relay rather than this host): 6to4 `2002::/16`, Teredo, the local-use
//! NAT64 prefix `64:ff9b:1::/48`, and SIIT's `::ffff:0:0:0/96`. Deprecated
//! IPv6 site-local fec0/10 (RFC 3879) is Public too, a stated residual: no
//! current network should route it.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// What the egress proxy does with one resolved address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressClass {
    /// Never dialed, whatever the policy says.
    Forbidden,
    /// Dialed only under an admitting destination's opt-in.
    Private,
    /// Dialed.
    Public,
}

/// The class of `addr` (see the module doc).
pub fn classify(addr: IpAddr) -> AddressClass {
    match addr {
        IpAddr::V4(v4) => classify_v4(v4),
        IpAddr::V6(v6) => classify_v6(v6),
    }
}

fn classify_v4(addr: Ipv4Addr) -> AddressClass {
    let [first, second, ..] = addr.octets();
    // `0/8` whole: Linux connects `0.0.0.0` to the local host, and the rest
    // of the block is source-only (RFC 1122 §3.2.1.3), never a destination.
    let this_network = first == 0;
    if this_network
        || addr.is_loopback()
        || addr.is_link_local()
        || addr.is_broadcast()
        || addr.is_multicast()
    {
        return AddressClass::Forbidden;
    }
    // CGNAT `100.64/10` has no stable std predicate (`Ipv4Addr::is_shared`
    // is unstable).
    let shared = first == 100 && second & 0b1100_0000 == 0b0100_0000;
    if addr.is_private() || shared {
        return AddressClass::Private;
    }
    AddressClass::Public
}

fn classify_v6(addr: Ipv6Addr) -> AddressClass {
    // Before the embedded forms: `::` and `::1` are themselves IPv4-compatible
    // spellings, and they are judged as IPv6.
    if addr.is_loopback()
        || addr.is_unspecified()
        || addr.is_unicast_link_local()
        || addr.is_multicast()
    {
        return AddressClass::Forbidden;
    }
    if let Some(v4) = embedded_v4(addr) {
        return classify_v4(v4);
    }
    if addr.is_unique_local() {
        return AddressClass::Private;
    }
    AddressClass::Public
}

/// The IPv4 address an IPv4-mapped, IPv4-compatible or NAT64 well-known
/// address carries in its low 32 bits.
fn embedded_v4(addr: Ipv6Addr) -> Option<Ipv4Addr> {
    let segments = addr.segments();
    let [.., high, low] = segments;
    let v4 = Ipv4Addr::from((u32::from(high) << 16) | u32::from(low));
    match segments {
        [0, 0, 0, 0, 0, 0xffff, _, _]
        | [0, 0, 0, 0, 0, 0, _, _]
        | [0x64, 0xff9b, 0, 0, 0, 0, _, _] => Some(v4),
        _ => None,
    }
}
