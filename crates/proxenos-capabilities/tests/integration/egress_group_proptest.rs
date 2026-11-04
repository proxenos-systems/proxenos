// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `egress_group_table.rs` (release-readiness F3): group
//! membership is exact over any spelling, and presence counts exactly the
//! chosen hosts.

use proptest::prelude::*;
use proxenos_capabilities::{
    AllowedDestination, DnsHostPattern, EgressGroup, NetworkPolicy, Protocol, group_presence,
};

/// See `attenuation_proptest.rs`; `PROPTEST_CASES` overrides.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

fn all_hosts() -> Vec<&'static str> {
    EgressGroup::ALL
        .iter()
        .flat_map(|g| g.hosts().iter().copied())
        .collect()
}

/// Group hosts and their near misses: case changes, an FQDN dot, a label
/// added in front or behind, a character dropped, or an arbitrary name.
fn host_strategy() -> impl Strategy<Value = String> {
    let hosts = all_hosts();
    let n = hosts.len();
    prop_oneof![
        (0..n).prop_map({
            let h = hosts.clone();
            move |i| h[i].to_string()
        }),
        (0..n, any::<bool>(), any::<bool>()).prop_map({
            let h = hosts.clone();
            move |(i, upper, dot)| {
                let mut s = if upper {
                    h[i].to_ascii_uppercase()
                } else {
                    h[i].to_string()
                };
                if dot {
                    s.push('.');
                }
                s
            }
        }),
        (0..n, "[a-z]{1,6}").prop_map({
            let h = hosts.clone();
            move |(i, l)| format!("{l}.{}", h[i])
        }),
        (0..n, "[a-z]{1,6}").prop_map({
            let h = hosts.clone();
            move |(i, l)| format!("{}.{l}", h[i])
        }),
        (0..n, any::<prop::sample::Index>()).prop_map({
            let h = hosts.clone();
            move |(i, at)| {
                let mut s = h[i].to_string();
                s.remove(at.index(s.len()));
                s
            }
        }),
        "[a-zA-Z0-9.-]{0,30}",
    ]
}

proptest! {
    #![proptest_config(cfg())]

    /// A row for a generated name counts toward a group iff that name,
    /// normalized by the one host parser, IS one of the group's hosts —
    /// never a name under it, beside it or near it.
    #[test]
    fn presence_is_exact_membership(host in host_strategy()) {
        let Ok(pattern) = DnsHostPattern::parse(&host) else {
            return Ok(());
        };
        let DnsHostPattern::Exact(norm) = &pattern else {
            return Ok(());
        };
        let owner = EgressGroup::ALL
            .into_iter()
            .find(|g| g.hosts().contains(&norm.as_str()));
        let row = AllowedDestination::new(pattern.clone(), vec![443], vec![Protocol::Https])
            .unwrap();
        let policy = NetworkPolicy::new(vec![row], false, false, None).unwrap();
        for p in group_presence(&policy) {
            let want = usize::from(Some(p.group) == owner);
            prop_assert_eq!(p.included, want, "{} for {:?}", p.group.as_str(), host);
        }
    }

    /// `for_target` names a group iff the name, normalized by the one host
    /// parser, IS one of that group's hosts and the port is 443 — the same
    /// membership `group_presence` counts, so the egress notice's key and
    /// the recipe editor's reading of a policy never disagree.
    #[test]
    fn for_target_is_exact_membership_on_443(host in host_strategy(), port in prop_oneof![Just(443u16), any::<u16>()]) {
        let owner = match DnsHostPattern::parse(&host) {
            Ok(DnsHostPattern::Exact(norm)) => EgressGroup::ALL
                .into_iter()
                .find(|g| g.hosts().contains(&norm.as_str())),
            _ => None,
        };
        let want = if port == 443 { owner } else { None };
        prop_assert_eq!(EgressGroup::for_target(&host, port), want, "{:?}:{}", host, port);
    }

    /// A policy holding any subset of the group hosts (exact, HTTPS:443)
    /// reads as exactly that subset, group by group.
    #[test]
    fn presence_counts_exactly_the_chosen_hosts(
        chosen in prop::sample::subsequence(all_hosts(), 1..=all_hosts().len()),
    ) {
        let dests = chosen
            .iter()
            .map(|h| {
                AllowedDestination::new(
                    DnsHostPattern::parse(h).unwrap(),
                    vec![443],
                    vec![Protocol::Https],
                )
                .unwrap()
            })
            .collect();
        let policy = NetworkPolicy::new(dests, false, false, None).unwrap();
        for p in group_presence(&policy) {
            let want = p.group.hosts().iter().filter(|h| chosen.contains(h)).count();
            prop_assert_eq!(p.included, want, "{}", p.group.as_str());
            prop_assert_eq!(p.total, p.group.hosts().len());
        }
    }
}
