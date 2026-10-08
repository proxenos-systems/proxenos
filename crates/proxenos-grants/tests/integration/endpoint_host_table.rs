// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `canonical_endpoint_host` normalization table — the deterministic twin
//! of `endpoint_host_proptest`, one section per rule of the arming-runbook §2
//! triple plus the refusals.
//!
//! The opaque-host row is the one that keeps the explicit lowercase arm
//! honest: `url::Url` lowercases a special scheme's host itself, so only a
//! non-special scheme routes a case through the arm this crate owns.

use proxenos_grants::canonical_endpoint_host;

const TABLE: &[(&str, Option<&str>)] = &[
    // The runbook's own two examples, verbatim.
    ("https://API.Example.com:443/v1", Some("api.example.com")),
    ("[::1]:8080", Some("::1")),
    // Rule 1 — the URL's host only: scheme, userinfo, path, query, fragment
    // all discarded.
    (
        "http://user:pw@api.groq.com/openai/v1?x=1#f",
        Some("api.groq.com"),
    ),
    ("api.groq.com/openai/v1", Some("api.groq.com")),
    ("api.anthropic.com", Some("api.anthropic.com")),
    // Rule 2 — lowercased. The first row rides a special scheme (the parser
    // lowercases it itself); the omlx row is an OPAQUE host the parser leaves
    // cased, so it fails if the explicit lowercase arm is removed.
    ("API.Anthropic.com", Some("api.anthropic.com")),
    ("omlx://API.Example.com", Some("api.example.com")),
    // Rule 3 — no port, and no brackets on an IPv6 literal.
    ("api.example.com:8645", Some("api.example.com")),
    ("192.168.1.9:8645", Some("192.168.1.9")),
    ("[::1]", Some("::1")),
    ("::1", Some("::1")),
    // The parser's canonical forms — normalized identically on the seat side
    // by construction, which is the reason this function leans on `url::Url`
    // rather than string surgery.
    ("0:0:0:0:0:0:0:1", Some("::1")),
    ("::ffff:192.0.2.1", Some("::ffff:c000:201")),
    ("0x7F.1", Some("127.0.0.1")),
    ("münchen.example", Some("xn--mnchen-3ya.example")),
    // No derivable host at all.
    ("", None),
    ("http://", None),
    ("a b.example", None),
    ("fe80::1%eth0", None),
    // U+323B0 (CJK Ext J) is new in Unicode 17; the pinned IDNA backend's
    // UTS 46 table is 16.0 and refuses it. A pin of the backend, not a
    // discrimination proof: the composer's lint test in spikes/iroh-mesh
    // asserts the same refusal under its own lock, and both flip together if
    // the workspace's idna_adapter pin ever moves.
    ("xn--031o.example", None),
    ("\u{323B0}.example", None),
];

#[test]
fn canonical_endpoint_host_applies_the_runbook_triple() {
    for (input, expect) in TABLE {
        assert_eq!(
            canonical_endpoint_host(input).as_deref(),
            *expect,
            "input {input:?}"
        );
    }
}

/// Every suggestion the composer can emit is its own canonical form, so a
/// refuse-with-suggestion loop terminates after one correction.
#[test]
fn every_derived_host_is_a_fixpoint() {
    for (input, expect) in TABLE {
        let Some(host) = expect else { continue };
        assert_eq!(
            canonical_endpoint_host(host).as_deref(),
            Some(*host),
            "suggestion for {input:?} is not a fixpoint"
        );
    }
}
