// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The BASIC relay registration (release-readiness T8.5, ADR 0028 rules 4, 6
//! and 10): its numbers, and the per-network limits in front of its routes.
//!
//! **Nothing on these routes writes a log line, at any level.** A line would
//! tie a time to a mesh or an address, which is what the registration row is
//! built not to hold. So this module uses the silent forms of the shared
//! helpers ([`NonceStore::issue_silently`] among them), and new code here logs
//! nothing either.
//!
//! [`NonceStore::issue_silently`]: crate::subscribe::NonceStore::issue_silently

use std::net::{IpAddr, Ipv6Addr};

use crate::routes::{Admission, RateLimitConfig, RateLimiter};

/// How long an issued nonce stays usable: one approval on the phone.
pub const NONCE_TTL_SECS: u64 = 120;

/// The window of every limit below.
pub const RATE_WINDOW_SECS: u64 = 3600;

/// A registration, renewal or delete is two requests: its nonce, then itself.
pub const REQUESTS_PER_ACTION: u32 = 2;

/// Registrations, renewals and deletes together, per window, from one IPv4
/// address or one IPv6 /64.
pub const ACTIONS_PER_SOURCE: u32 = 10;

/// The same three together, per window, from one IPv6 /48. A /48 holds 65,536
/// /64s, so without this one customer line could fill the table in minutes.
pub const ACTIONS_PER_NETWORK: u32 = 30;

/// Voucher fetches per window from one IPv4 address or one IPv6 /64. Counted
/// apart from the actions, so many seats behind one address cannot spend the
/// allowance a registration needs.
pub const VOUCHER_FETCHES_PER_SOURCE: u32 = 60;

/// The address with everything past its first `prefix` bits cleared.
fn network(ip: Ipv6Addr, prefix: u32) -> IpAddr {
    IpAddr::V6(Ipv6Addr::from(
        u128::from(ip) & (u128::MAX << (128 - prefix)),
    ))
}

/// What counts as one source: an IPv4 address or an IPv6 /64.
///
/// An IPv4 client of a dual-stack listener arrives as `::ffff:a.b.c.d`, and
/// all of those share one /64, so the mapped form is undone first.
fn source_of(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => network(v6, 64),
        v4 => v4,
    }
}

/// The IPv6 /48 a source sits in; IPv4 has no wider count.
fn network_of(ip: IpAddr) -> Option<IpAddr> {
    match ip.to_canonical() {
        IpAddr::V6(v6) => Some(network(v6, 48)),
        IpAddr::V4(_) => None,
    }
}

/// The per-network limits in front of the BASIC routes.
pub struct BasicLimiter {
    actions_by_source: RateLimiter,
    actions_by_network: RateLimiter,
    vouchers_by_source: RateLimiter,
}

impl BasicLimiter {
    /// The limits above.
    pub fn new() -> Self {
        let per_window = |max_per_window| {
            RateLimiter::new(RateLimitConfig {
                max_per_window,
                window_secs: RATE_WINDOW_SECS,
            })
        };
        Self {
            actions_by_source: per_window(ACTIONS_PER_SOURCE * REQUESTS_PER_ACTION),
            actions_by_network: per_window(ACTIONS_PER_NETWORK * REQUESTS_PER_ACTION),
            vouchers_by_source: per_window(VOUCHER_FETCHES_PER_SOURCE),
        }
    }

    /// Admit and count one request of an action: its nonce, or itself.
    ///
    /// The /48 is asked before its /64 is counted, so an exhausted /48 cannot
    /// go on filling the source map with fresh /64s. It is counted only after
    /// its /64 is admitted, so one /64 over its own limit cannot spend the
    /// allowance of its neighbours.
    pub fn admit_action(&self, ip: IpAddr, now_unix: u64) -> bool {
        let network = network_of(ip);
        if let Some(network) = network
            && !self.actions_by_network.has_room(network, now_unix)
        {
            return false;
        }
        if self.actions_by_source.try_admit(source_of(ip), now_unix) != Admission::Admitted {
            return false;
        }
        // Decides again: two requests may both have seen the last free place.
        network.is_none_or(|network| {
            self.actions_by_network.try_admit(network, now_unix) == Admission::Admitted
        })
    }

    /// Admit and count one voucher fetch.
    pub fn admit_voucher(&self, ip: IpAddr, now_unix: u64) -> bool {
        self.vouchers_by_source.try_admit(source_of(ip), now_unix) == Admission::Admitted
    }

    /// Seconds a refused caller should wait: the rest of the window, at most
    /// `RETRY_AFTER_MAX_SECS`, so a later try may be refused again. All three
    /// limits turn over together, so one answer serves them all.
    pub fn retry_after_secs(&self, now_unix: u64) -> u64 {
        self.actions_by_source.retry_after_secs(now_unix)
    }
}

impl Default for BasicLimiter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::RATE_MAP_MAX_SOURCES;

    const PER_SOURCE: u32 = ACTIONS_PER_SOURCE * REQUESTS_PER_ACTION;
    const PER_NETWORK: u32 = ACTIONS_PER_NETWORK * REQUESTS_PER_ACTION;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    /// Host 1 of the `n`th /64 of the documentation prefix's `site`th /48.
    fn host(site: u16, n: u16) -> IpAddr {
        IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, site, n, 0, 0, 0, 1))
    }

    fn admitted(limiter: &BasicLimiter, ip: IpAddr, tries: u32) -> u32 {
        (0..tries).filter(|_| limiter.admit_action(ip, 0)).count() as u32
    }

    #[test]
    fn sources_are_an_ipv4_address_or_an_ipv6_64() {
        for (address, source, network) in [
            ("192.0.2.7", "192.0.2.7", None),
            ("::ffff:192.0.2.7", "192.0.2.7", None),
            (
                "2001:db8:1:2:3:4:5:6",
                "2001:db8:1:2::",
                Some("2001:db8:1::"),
            ),
            (
                "2001:db8:1:ffff:ffff:ffff:ffff:ffff",
                "2001:db8:1:ffff::",
                Some("2001:db8:1::"),
            ),
        ] {
            assert_eq!(source_of(ip(address)), ip(source), "{address}");
            assert_eq!(network_of(ip(address)), network.map(ip), "{address}");
        }
    }

    #[test]
    fn a_64_is_one_source_however_many_addresses_it_uses() {
        let limiter = BasicLimiter::new();
        let passed = (0..PER_SOURCE + 5)
            .filter(|n| {
                let address = Ipv6Addr::from(
                    u128::from("2001:db8:1:2::".parse::<Ipv6Addr>().unwrap()) + u128::from(*n),
                );
                limiter.admit_action(IpAddr::V6(address), 0)
            })
            .count() as u32;
        assert_eq!(passed, PER_SOURCE);
    }

    /// Two IPv4 clients of a dual-stack listener do not share a count.
    #[test]
    fn mapped_ipv4_clients_are_counted_apart() {
        let limiter = BasicLimiter::new();
        assert_eq!(
            admitted(&limiter, ip("::ffff:192.0.2.1"), PER_SOURCE + 1),
            PER_SOURCE
        );
        assert!(limiter.admit_action(ip("::ffff:192.0.2.2"), 0));
        assert!(!limiter.admit_action(ip("192.0.2.1"), 0), "the same client");
    }

    #[test]
    fn a_48_is_limited_across_its_64s_and_alone() {
        let limiter = BasicLimiter::new();
        // One action, so two requests, from each of 30 different /64s.
        for n in 0..ACTIONS_PER_NETWORK as u16 {
            assert_eq!(admitted(&limiter, host(1, n), 2), 2, "/64 number {n}");
        }
        assert!(!limiter.admit_action(host(1, 999), 0), "the /48 is spent");
        assert!(limiter.admit_action(host(2, 0), 0), "another /48 is not");
        assert!(limiter.admit_action(ip("192.0.2.1"), 0), "nor is IPv4");
        assert!(
            limiter.admit_action(host(1, 999), RATE_WINDOW_SECS),
            "and the next window is fresh"
        );
    }

    /// A noisy /64 costs its /48 its own allowance, never more.
    #[test]
    fn a_64_over_its_limit_does_not_spend_its_neighbours_allowance() {
        let limiter = BasicLimiter::new();
        assert_eq!(admitted(&limiter, host(1, 0), PER_NETWORK * 2), PER_SOURCE);
        assert_eq!(admitted(&limiter, host(1, 1), PER_SOURCE), PER_SOURCE);
    }

    /// Without this order one /48 could fill the source map and shut every new
    /// source out for the rest of the window.
    #[test]
    fn a_spent_48_adds_no_further_sources() {
        let limiter = BasicLimiter::new();
        for n in 0..=u16::MAX {
            limiter.admit_action(host(1, n), 0);
        }
        assert_eq!(
            limiter.actions_by_source.tracked_sources(),
            PER_NETWORK as usize
        );
    }

    #[test]
    fn voucher_fetches_and_actions_do_not_share_a_count() {
        let limiter = BasicLimiter::new();
        let source = ip("192.0.2.1");
        let fetched = (0..VOUCHER_FETCHES_PER_SOURCE + 5)
            .filter(|_| limiter.admit_voucher(source, 0))
            .count() as u32;
        assert_eq!(fetched, VOUCHER_FETCHES_PER_SOURCE);
        assert_eq!(admitted(&limiter, source, PER_SOURCE + 1), PER_SOURCE);
    }

    /// A full source map refuses, as on the paid routes.
    #[test]
    fn a_full_source_map_refuses_new_sources() {
        let limiter = BasicLimiter::new();
        for n in 0..RATE_MAP_MAX_SOURCES as u32 {
            assert!(limiter.admit_voucher(IpAddr::V4(n.into()), 0));
        }
        assert!(!limiter.admit_voucher(ip("192.0.2.1"), 0));
    }
}
