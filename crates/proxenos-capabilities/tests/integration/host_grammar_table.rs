// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table twin of `host_grammar_proptest.rs` (future/0112): the connection
//! target a pattern matches is held to the grammar `DnsHostPattern::parse`
//! holds a pattern to, while the `.mesh` claim keeps its looser language.
//! One row per spelling, so a mutant that loosens one clause reds a named
//! row.

use proxenos_capabilities::{DnsHostPattern, is_mesh_host};

const SEAT: &str = "c41d6486-5f89-4b3e-9e51-357baef8e1da";

/// `host`, whether it parses as an EXACT pattern, whether `*.github.com`
/// matches it, whether `github.com` (exact) matches it, and whether the
/// proxy claims it as a `.mesh` host.
struct Row {
    host: String,
    exact: bool,
    under_glob: bool,
    is_apex: bool,
    mesh: bool,
}

fn row(host: &str, exact: bool, under_glob: bool, is_apex: bool, mesh: bool) -> Row {
    Row {
        host: host.to_owned(),
        exact,
        under_glob,
        is_apex,
        mesh,
    }
}

#[test]
fn matched_hosts_obey_the_policy_grammar_and_the_mesh_claim_does_not_narrow() {
    let rows = vec![
        row("api.github.com", true, true, false, false),
        row("API.GitHub.COM.", true, true, false, false),
        row("github.com", true, false, true, false),
        row("github.com.", true, false, true, false),
        // future/0112: matched before, refused now.
        row(".github.com", false, false, false, false),
        row("x..github.com", false, false, false, false),
        row("github.com..", false, false, false, false),
        row("x.github.com..", false, false, false, false),
        row("x_y.github.com", false, false, false, false),
        row("x*.github.com", false, false, false, false),
        // Inside today's grammar (ruled -2 (a): no LDH label rules).
        row("-x.github.com", true, true, false, false),
        // A glob is a pattern, never a connection target.
        row("*.github.com", false, false, false, false),
        row("[::1]", false, false, false, false),
        row("127.0.0.1", true, false, false, false),
        // The `.mesh` claim keeps the loose language: claimed spellings
        // stay claimed even where the grammar refuses them.
        row("x..mesh", false, false, false, true),
        row(".mesh", false, false, false, true),
        row("mesh", true, false, false, true),
        row(&format!("{SEAT}.mesh"), true, false, false, true),
        row(
            &format!("{}.MESH.", SEAT.to_ascii_uppercase()),
            true,
            false,
            false,
            true,
        ),
        // One trailing dot is stripped, so `foo.mesh..` normalizes to
        // `foo.mesh.`: outside the suffix, and no pattern can match it.
        row("foo.mesh..", false, false, false, false),
    ];
    let glob = DnsHostPattern::parse("*.github.com").unwrap();
    let apex = DnsHostPattern::parse("github.com").unwrap();
    for r in &rows {
        let exact = matches!(DnsHostPattern::parse(&r.host), Ok(DnsHostPattern::Exact(_)));
        assert_eq!(exact, r.exact, "{:?}: parses as an exact pattern", r.host);
        assert_eq!(
            glob.matches(&r.host),
            r.under_glob,
            "{:?}: matched by *.github.com",
            r.host
        );
        assert_eq!(
            apex.matches(&r.host),
            r.is_apex,
            "{:?}: matched by github.com",
            r.host
        );
        assert_eq!(
            is_mesh_host(&r.host),
            r.mesh,
            "{:?}: claimed as .mesh",
            r.host
        );
    }
}

#[test]
fn an_exact_pattern_still_matches_its_own_spellings() {
    let p = DnsHostPattern::parse("api.github.com").unwrap();
    for host in ["api.github.com", "API.GITHUB.COM", "api.github.com."] {
        assert!(p.matches(host), "{host:?}");
    }
    for host in ["api.github.com..", ".api.github.com", "api..github.com"] {
        assert!(!p.matches(host), "{host:?}");
    }
}
