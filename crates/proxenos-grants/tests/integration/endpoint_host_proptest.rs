// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `endpoint_host_table`: whatever the input, a derived host
//! carries the triple's shape and is a fixpoint; and no decoration — scheme,
//! userinfo, port, path, casing — ever changes which host is derived.

use proptest::prelude::*;
use proxenos_grants::canonical_endpoint_host;

/// The sibling proptests' case count (`order_proptest`); parsing is cheap.
/// Override via `PROPTEST_CASES=N`.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// A DNS-shaped host the parser passes through verbatim: lowercase ASCII
/// labels, each starting with a letter (never an IPv4 shape), first letter
/// capped at `w` so `xn--` labels (which the parser would try to
/// punycode-decode) are inexpressible.
fn host() -> impl Strategy<Value = String> {
    proptest::collection::vec("[a-w][a-z0-9]{0,10}", 1..=3).prop_map(|labels| labels.join("."))
}

fn decorated(
    host: &str,
    scheme: &str,
    userinfo: &str,
    port: Option<u16>,
    path: &str,
    caps: &[bool],
) -> String {
    let cased: String = host
        .chars()
        .enumerate()
        .map(|(i, c)| {
            if caps.get(i).copied().unwrap_or(false) {
                c.to_ascii_uppercase()
            } else {
                c
            }
        })
        .collect();
    let port = port.map(|p| format!(":{p}")).unwrap_or_default();
    format!("{scheme}{userinfo}{cased}{port}{path}")
}

proptest! {
    #![proptest_config(cfg())]

    /// The shape half of the contract: anything this function suggests is
    /// portless-looking, bracketless, lowercase, and — load-bearing for the
    /// composer's refuse-with-suggestion loop — its own canonical form.
    #[test]
    fn any_derived_host_is_a_shaped_fixpoint(input in ".*") {
        if let Some(h) = canonical_endpoint_host(&input) {
            prop_assert!(!h.contains(['[', ']']), "brackets in {h:?}");
            prop_assert!(
                !h.bytes().any(|b| b.is_ascii_uppercase()),
                "uppercase in {h:?}"
            );
            let again = canonical_endpoint_host(&h);
            prop_assert_eq!(
                again.as_deref(),
                Some(h.as_str()),
                "a suggestion must be its own canonical form"
            );
        }
    }

    /// The equality half: every decoration the triple discards really is
    /// discarded, whatever combination it arrives in.
    #[test]
    fn decorations_never_change_the_derived_host(
        host in host(),
        scheme in prop_oneof![
            Just(""),
            Just("http://"),
            Just("https://"),
            Just("HTTPS://"),
            Just("omlx://"),
        ],
        userinfo in prop_oneof![Just(""), Just("user@"), Just("u:pw@")],
        port in proptest::option::of(1u16..),
        path in prop_oneof![Just(""), Just("/"), Just("/v1"), Just("/openai/v1?x=1#f")],
        caps in proptest::collection::vec(any::<bool>(), 0..40),
    ) {
        let input = decorated(&host, scheme, userinfo, port, path, &caps);
        let derived = canonical_endpoint_host(&input);
        prop_assert_eq!(
            derived.as_deref(),
            Some(host.as_str()),
            "input {:?}",
            input
        );
    }
}
