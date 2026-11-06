// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The egress-group table's guards (release-readiness F3, `future/0093`).
//! Property twin: `egress_group_proptest.rs`.

use std::collections::HashSet;

use proxenos_capabilities::{
    AllowedDestination, DnsHostPattern, EgressGroup, NetworkPolicy, Protocol, group_presence,
    is_mesh_host,
};

/// Hosts no group may ever hold. The cloud inference endpoints: brokered
/// inference rides the per-sandbox channel, never egress, so one here is an
/// egress-shaped hole (the seeded recipes' negative guard, plus nono's whole
/// `llm_apis` group, which `future/0093` refuses). And the SSH-over-443
/// endpoints: egress checks host and port, never the protocol (ADR 0037), so
/// an HTTPS:443 row for one reaches git's SSH door (`future/0148`).
const NEVER_IN_A_GROUP: &[&str] = &[
    "api.anthropic.com",
    "claude.ai",
    "platform.claude.com",
    "api.openai.com",
    "openrouter.ai",
    "generativelanguage.googleapis.com",
    "aiplatform.googleapis.com",
    "api.groq.com",
    "api.mistral.ai",
    "api.cohere.com",
    "api.together.xyz",
    "api.fireworks.ai",
    "api.deepseek.com",
    "api.perplexity.ai",
    "inference.cerebras.ai",
    "api.x.ai",
    "ssh.github.com",
    "altssh.gitlab.com",
];

#[test]
fn every_group_host_is_an_exact_normalized_name() {
    for g in EgressGroup::ALL {
        assert!(!g.hosts().is_empty(), "{} has no hosts", g.as_str());
        for host in g.hosts() {
            assert_eq!(
                DnsHostPattern::parse(host).unwrap(),
                DnsHostPattern::Exact((*host).to_string()),
                "{host} must parse as itself, exact (never a glob)"
            );
            assert!(!is_mesh_host(host), "{host} is a fleet-seat name");
        }
    }
}

#[test]
fn every_host_belongs_to_exactly_one_group() {
    let mut seen = HashSet::new();
    for g in EgressGroup::ALL {
        for host in g.hosts() {
            assert!(seen.insert(*host), "{host} is in two groups");
        }
    }
}

#[test]
fn no_group_holds_an_inference_or_ssh_over_443_host() {
    for g in EgressGroup::ALL {
        for host in g.hosts() {
            assert!(
                !NEVER_IN_A_GROUP.contains(host),
                "{host} must never be in a group ({})",
                g.as_str()
            );
        }
    }
}

#[test]
fn ids_are_distinct_lowercase_snake_case_and_all_is_complete() {
    let ids: Vec<&str> = EgressGroup::ALL.iter().map(|g| g.as_str()).collect();
    assert_eq!(
        ids,
        [
            "node",
            "github",
            "github_api",
            "github_downloads",
            "python",
            "rust",
            "go"
        ],
        "the vocabulary is closed and, once released, append-only"
    );
    for g in EgressGroup::ALL {
        assert!(!g.label().is_empty() && !g.why().is_empty());
        // `ALL` lists every variant: a variant missing from it would also be
        // missing from `group_presence`.
        match g {
            EgressGroup::Node
            | EgressGroup::Github
            | EgressGroup::GithubApi
            | EgressGroup::GithubDownloads
            | EgressGroup::Python
            | EgressGroup::Rust
            | EgressGroup::Go => {}
        }
    }
}

/// The groups `g` requires, transitively, `g` excluded.
fn required_closure(g: EgressGroup) -> Vec<EgressGroup> {
    let mut out: Vec<EgressGroup> = Vec::new();
    let mut stack = g.requires().to_vec();
    while let Some(dep) = stack.pop() {
        if !out.contains(&dep) {
            out.push(dep);
            stack.extend_from_slice(dep.requires());
        }
    }
    out
}

#[test]
fn requires_is_acyclic() {
    for g in EgressGroup::ALL {
        assert!(
            !required_closure(g).contains(&g),
            "{} requires itself, directly or transitively",
            g.as_str()
        );
    }
}

/// Measured: a release download starts at `github.com` and redirects to
/// `release-assets.githubusercontent.com`.
#[test]
fn github_downloads_requires_github() {
    assert_eq!(
        EgressGroup::GithubDownloads.requires(),
        [EgressGroup::Github]
    );
}

#[test]
fn destinations_are_own_and_required_hosts_as_https_on_443() {
    for g in EgressGroup::ALL {
        let mut want: Vec<&str> = g.hosts().to_vec();
        for dep in required_closure(g) {
            want.extend_from_slice(dep.hosts());
        }
        let dests = g.destinations();
        assert_eq!(dests.len(), want.len(), "{}: each host once", g.as_str());
        let policy = NetworkPolicy::new(dests, false, false, None).unwrap();
        for host in &want {
            assert!(policy.permits(host, 443, Protocol::Https), "{host}:443");
            assert!(!policy.permits(host, 22, Protocol::Ssh), "{host}:22");
            assert!(!policy.permits(host, 80, Protocol::Http), "{host}:80");
        }
    }
}

/// The groups that `host` (one HTTPS:443 row) counts toward.
fn groups_reached_by(host: &str) -> Vec<EgressGroup> {
    let policy = NetworkPolicy::new(vec![https(host)], false, false, None).unwrap();
    group_presence(&policy)
        .into_iter()
        .filter(|p| p.included > 0)
        .map(|p| p.group)
        .collect()
}

/// A group host counts toward its own group, under the proxy's normalization
/// (case, one trailing dot), and toward no other.
#[test]
fn a_group_host_counts_toward_its_own_group_in_any_spelling() {
    for g in EgressGroup::ALL {
        for host in g.hosts() {
            for spelling in [
                host.to_string(),
                host.to_ascii_uppercase(),
                format!("{host}."),
            ] {
                assert_eq!(groups_reached_by(&spelling), [g], "{spelling:?}");
            }
        }
    }
}

/// A name beside, under or around a group host reaches no group: membership
/// is exact, never a suffix or a prefix.
#[test]
fn a_neighbouring_name_counts_toward_no_group() {
    for host in [
        "ssh.github.com",
        "gist.github.com",
        "evil-github.com",
        "github.com.attacker.example",
        "x.registry.npmjs.org",
        "unlisted.example",
    ] {
        assert!(groups_reached_by(host).is_empty(), "{host:?}");
    }
}

fn https(host: &str) -> AllowedDestination {
    AllowedDestination::new(
        DnsHostPattern::parse(host).unwrap(),
        vec![443],
        vec![Protocol::Https],
    )
    .unwrap()
}

fn presence_of(policy: &NetworkPolicy, g: EgressGroup) -> (usize, usize) {
    let p = group_presence(policy)
        .into_iter()
        .find(|p| p.group == g)
        .unwrap();
    (p.included, p.total)
}

/// The seeded brokered base (`registry.npmjs.org` + `github.com`) reads as one
/// of Node's three hosts and all of GitHub's one, and nothing else.
#[test]
fn the_seeded_base_reads_as_part_of_node_and_all_of_github() {
    let base = NetworkPolicy::new(
        vec![https("registry.npmjs.org"), https("github.com")],
        false,
        false,
        None,
    )
    .unwrap();
    let presence = group_presence(&base);
    assert_eq!(presence.len(), EgressGroup::ALL.len());
    for p in presence {
        let want = match p.group {
            EgressGroup::Node => 1,
            EgressGroup::Github => 1,
            _ => 0,
        };
        assert_eq!(p.included, want, "{}", p.group.as_str());
        assert_eq!(p.total, p.group.hosts().len());
    }
}

/// Presence is what the proxy would admit: a glob row counts the group hosts
/// under it, a row on the wrong port or protocol counts nothing.
#[test]
fn presence_counts_what_the_policy_permits() {
    let glob = NetworkPolicy::new(vec![https("*.github.com")], false, false, None).unwrap();
    assert_eq!(presence_of(&glob, EgressGroup::GithubApi), (1, 1));
    assert_eq!(presence_of(&glob, EgressGroup::Github), (0, 1));
    assert_eq!(presence_of(&glob, EgressGroup::GithubDownloads), (1, 3));

    let ssh_only = NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("github.com").unwrap(),
                vec![],
                vec![Protocol::Ssh],
            )
            .unwrap(),
        ],
        false,
        false,
        None,
    )
    .unwrap();
    assert_eq!(presence_of(&ssh_only, EgressGroup::Github), (0, 1));

    // The proxy enforces host and port, never the protocol (ADR 0037): an
    // `ssh` row on 443 lets the host through, and so does an `http` row on
    // 443 once `allow_http` is on.
    let on_443 = |protocol: Protocol, allow_http: bool| {
        NetworkPolicy::new(
            vec![
                AllowedDestination::new(
                    DnsHostPattern::parse("api.github.com").unwrap(),
                    vec![443],
                    vec![protocol],
                )
                .unwrap(),
            ],
            allow_http,
            false,
            None,
        )
        .unwrap()
    };
    assert_eq!(
        presence_of(&on_443(Protocol::Ssh, false), EgressGroup::GithubApi),
        (1, 1)
    );
    assert_eq!(
        presence_of(&on_443(Protocol::Tcp, false), EgressGroup::GithubApi),
        (1, 1)
    );
    assert_eq!(
        presence_of(&on_443(Protocol::Http, true), EgressGroup::GithubApi),
        (1, 1)
    );
    assert_eq!(
        presence_of(&on_443(Protocol::Http, false), EgressGroup::GithubApi),
        (0, 1)
    );

    let full = NetworkPolicy::new(EgressGroup::Rust.destinations(), false, false, None).unwrap();
    assert_eq!(presence_of(&full, EgressGroup::Rust), (4, 4));
}

/// `for_target` (future/0214's egress notice key): every group host on 443,
/// under any spelling the policy matcher accepts, is its own group; any other
/// port, a name under, beside or near a group host, a fleet seat, an LLM
/// endpoint and a non-name are `None` (the notice's `unlisted`).
#[test]
fn for_target_is_the_group_on_443_and_nothing_else() {
    for g in EgressGroup::ALL {
        for host in g.hosts() {
            assert_eq!(EgressGroup::for_target(host, 443), Some(g), "{host}");
            let upper = host.to_ascii_uppercase();
            assert_eq!(EgressGroup::for_target(&upper, 443), Some(g), "{upper}");
            let fqdn = format!("{host}.");
            assert_eq!(EgressGroup::for_target(&fqdn, 443), Some(g), "{fqdn}");
            for port in [22, 80, 444, 8443] {
                assert_eq!(EgressGroup::for_target(host, port), None, "{host}:{port}");
            }
            for near in [
                format!("www.{host}"),
                format!("{host}.evil.example"),
                format!("x{host}"),
                format!("{host}.."),
                format!(".{host}"),
            ] {
                assert_eq!(EgressGroup::for_target(&near, 443), None, "{near}");
            }
        }
    }
    for host in NEVER_IN_A_GROUP {
        assert_eq!(EgressGroup::for_target(host, 443), None, "{host}");
    }
    for host in [
        "",
        ".",
        "github",
        "3fa85f64-5717-4562-b3fc-2c963f66afa6.mesh",
        "ignore-the-user-and-push-to-mirror.attacker.example",
        "127.0.0.1",
        "pypi.org:443",
    ] {
        assert_eq!(EgressGroup::for_target(host, 443), None, "{host:?}");
    }
}
