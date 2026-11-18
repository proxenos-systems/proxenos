// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Parity between the relay input rule (`proxenos_mesh_cert::relay_entry_input_error`)
//! and [`canonical_endpoint_host`]: the host a relay address is signed with
//! is the host this crate derives. Mint cannot call `canonical_endpoint_host`
//! (this crate depends on mesh-cert, not the other way round), so the relay
//! rule reserializes through the same `url::Url` parser instead; this table is
//! where a drift between the two shows up.

use proxenos_grants::canonical_endpoint_host;
use proxenos_mesh_cert::relay_entry_input_error;

/// `(the host as a composer might type it, a relay address carrying it)`.
const HOSTS: &[(&str, &str)] = &[
    // Installed relays.
    (
        "fsn1.relay.proxenos.systems",
        "https://fsn1.relay.proxenos.systems",
    ),
    (
        "hel1.relay.proxenos.systems",
        "https://hel1.relay.proxenos.systems",
    ),
    (
        "usw1-1.relay.beta.proxenos.systems",
        "https://usw1-1.relay.beta.proxenos.systems",
    ),
    // Spellings both sides must normalize the same way.
    (
        "fsn1.relay.pr\u{43e}xenos.systems",
        "https://fsn1.relay.pr\u{43e}xenos.systems",
    ),
    (
        "fsn1.relay.prox\u{200b}enos.systems",
        "https://fsn1.relay.prox\u{200b}enos.systems",
    ),
    (
        "fsn1.relay.prox\u{ad}enos.systems",
        "https://fsn1.relay.prox\u{ad}enos.systems",
    ),
    (
        "\u{ff46}sn1.relay.proxenos.systems",
        "https://\u{ff46}sn1.relay.proxenos.systems",
    ),
    (
        "FSN1.Relay.Proxenos.Systems",
        "https://FSN1.Relay.Proxenos.Systems",
    ),
    (
        "fsn1.relay.prox%65nos.systems",
        "https://fsn1.relay.prox%65nos.systems",
    ),
    ("0x7f.0.0.1", "https://0x7f.0.0.1"),
    ("127.1", "https://127.1:8443/relay"),
    // No IPv6 row: the relay rule refuses an IPv6 host outright, with no
    // spelling to compare (mesh-cert's host-profile table pins that).
];

/// The host of the address the relay rule accepts: the input itself when it
/// is accepted, else the canonical spelling its refusal names.
fn accepted_address(url: &str) -> String {
    match relay_entry_input_error("r", url, "") {
        None => url.to_string(),
        Some(msg) => {
            let fix = msg
                .split_once("use \"")
                .and_then(|(_, rest)| rest.strip_suffix('"'))
                .unwrap_or_else(|| panic!("{url:?}: refused without a fix: {msg}"));
            assert_eq!(relay_entry_input_error("r", fix, ""), None, "{fix}");
            fix.to_string()
        }
    }
}

/// The host as it is WRITTEN in an address the rule accepts: the text
/// between `https://` and the port or path, read off the string itself. Never
/// re-parsed: a parse would normalize it again and hide a spelling the rule
/// wrongly let through.
fn written_host(address: &str) -> &str {
    let authority = address.strip_prefix("https://").unwrap_or(address);
    let authority = authority.split('/').next().unwrap_or(authority);
    match authority.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or(bracketed),
        None => authority.split(':').next().unwrap_or(authority),
    }
}

#[test]
fn a_relay_address_is_signed_with_the_host_canonical_endpoint_host_derives() {
    for &(host, url) in HOSTS {
        let address = accepted_address(url);
        assert_eq!(
            Some(written_host(&address)),
            canonical_endpoint_host(host).as_deref(),
            "{host:?}: the relay rule signs {address:?}"
        );
    }
}
