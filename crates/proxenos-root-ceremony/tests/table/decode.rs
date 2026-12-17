// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The request decode: every refusal the iOS tests name (`CeremonyTests`'
//! `RequestVersionTable` and `RelayInputRule`, `GrantDecodeTests`,
//! `KeylessMemberTests`), the composer fixtures, the replay-digest pins
//! (`KeylessDigestTests`, `GrantDigestContribution`), and the JSON
//! behaviours measured against Swift's `JSONDecoder` (the crate README's
//! decode table).

use proxenos_root_ceremony::{
    CeremonyRequest, ExistingMember, Grants, MalformedKind, NewMember, Relay, RequestError,
    canonical_digest, decode_request, grant_id_error,
};
use serde_json::{Value, json};

/// `fixtureUUID` from the iOS tests: the mnemonic's ASCII hex as the tail.
pub(crate) fn fixture_uuid(mnemonic: &str) -> String {
    let hex: String = mnemonic.bytes().map(|b| format!("{b:02x}")).collect();
    format!("00000000-0000-4000-8000-{hex:0>12}")
}

fn rep(fill: &str) -> String {
    fill.repeat(32)
}

fn decode(text: &str) -> Result<CeremonyRequest, RequestError> {
    decode_request(text.as_bytes())
}

fn refusal(text: &str) -> RequestError {
    match decode(text) {
        Ok(request) => panic!("decoded, expected a refusal: {text}\n{request:?}"),
        Err(error) => error,
    }
}

fn decode_value(value: &Value) -> Result<CeremonyRequest, RequestError> {
    decode_request(&serde_json::to_vec(value).expect("serializes"))
}

fn value_refusal(value: &Value) -> RequestError {
    match decode_value(value) {
        Ok(_) => panic!("decoded, expected a refusal: {value}"),
        Err(error) => error,
    }
}

// --- RequestVersionTable ---------------------------------------------------

fn existing_json(uuid: &str, endpoint: &str, capability: &str) -> String {
    format!(
        r#"{{"uuid": "{uuid}", "endpoint_id": "{}", "capability_pubkey": "{}"}}"#,
        rep(endpoint),
        rep(capability)
    )
}

fn new_json(endpoint: &str, capability: &str, petname: Option<&str>, extra: &str) -> String {
    let petname = petname
        .map(|name| format!(r#", "proposed_petname": "{name}""#))
        .unwrap_or_default();
    format!(
        r#"{{"endpoint_id": "{}", "capability_pubkey": "{}"{petname}{extra}}}"#,
        rep(endpoint),
        rep(capability)
    )
}

fn v5(rest: &str) -> String {
    format!(
        r#"{{"version": 5, "ceremony_id": "c-1", "installed_epoch": 7, "grants": {{"op": "none"}}, {rest}}}"#
    )
}

fn good_existing() -> String {
    existing_json(&fixture_uuid("dev-a"), "11", "c1")
}

fn good_new() -> String {
    new_json("22", "c2", Some("odin"), "")
}

const GOOD_RELAY: &str =
    r#"{"name": "fsn1", "url": "https://fsn1.relay.proxenos.systems", "region": "eu-fsn1"}"#;

fn both_arrays() -> String {
    format!(
        r#""existing": [{}], "new": [{}]"#,
        good_existing(),
        good_new()
    )
}

#[test]
fn version5_parses() {
    let parsed = decode(&v5(&format!(
        r#"{}, "relays": [{GOOD_RELAY}]"#,
        both_arrays()
    )))
    .expect("decodes");
    assert_eq!(parsed.version, 5);
    assert_eq!(parsed.grants, Grants::None);
    assert_eq!(parsed.ceremony_id, "c-1");
    assert_eq!(parsed.installed_epoch, 7);
    assert_eq!(parsed.existing.len(), 1);
    assert_eq!(parsed.existing[0].uuid, fixture_uuid("dev-a"));
    assert_eq!(
        parsed.existing[0].capability_pubkey_hex.as_deref(),
        Some(rep("c1").as_str())
    );
    assert_eq!(parsed.new.len(), 1);
    assert_eq!(parsed.new[0].proposed_petname.as_deref(), Some("odin"));
    assert_eq!(
        parsed.relays,
        vec![Relay {
            name: "fsn1".into(),
            url: "https://fsn1.relay.proxenos.systems".into(),
            region: Some("eu-fsn1".into()),
        }]
    );
}

#[test]
fn empty_arms_and_optional_fields_parse() {
    let ceiling_only = decode(&v5(&format!(
        r#""existing": [{}], "new": [], "relays": []"#,
        good_existing()
    )))
    .expect("decodes");
    assert!(ceiling_only.new.is_empty());

    let transition = decode(&v5(&format!(
        r#""existing": [], "new": [{}], "relays": []"#,
        new_json("22", "c2", None, "")
    )))
    .expect("decodes");
    assert!(transition.existing.is_empty());
    assert_eq!(transition.new[0].proposed_petname, None);

    let regionless = decode(&v5(&format!(
        r#"{}, "relays": [{{"name": "hel1", "url": "https://hel1.example.com"}}]"#,
        both_arrays()
    )))
    .expect("decodes");
    assert_eq!(regionless.relays[0].region, None);
}

#[test]
fn rejection_table() {
    let cid = r#""ceremony_id": "c-1", "#;
    let epoch = r#""installed_epoch": 7, "#;
    let relays = r#", "relays": []"#;
    let both = both_arrays();
    let uuid_a = fixture_uuid("dev-a");
    let existing_case =
        |member: String| v5(&format!(r#""existing": [{member}], "new": []{relays}"#));
    let new_case = |member: String| v5(&format!(r#""existing": [], "new": [{member}]{relays}"#));
    let relay_case = |relay: &str| v5(&format!(r#"{both}, "relays": [{relay}]"#));
    let grammar = "the grant-id grammar: lowercase ASCII letters and digits in hyphen-separated \
                   groups, at most 128 bytes";
    let cases: Vec<(String, RequestError)> = vec![
        (
            format!("{{{cid}{epoch}{both}{relays}}}"),
            RequestError::Unversioned,
        ),
        (
            format!(r#"{{"version": 1, {cid}{epoch}{both}{relays}}}"#),
            RequestError::UnsupportedVersion(1),
        ),
        (
            format!(r#"{{"version": 2, {cid}{epoch}{both}{relays}}}"#),
            RequestError::UnsupportedVersion(2),
        ),
        (
            format!(r#"{{"version": 3, {cid}{epoch}{both}{relays}}}"#),
            RequestError::UnsupportedVersion(3),
        ),
        (
            format!(r#"{{"version": 4, {cid}{epoch}{both}{relays}}}"#),
            RequestError::UnsupportedVersion(4),
        ),
        (
            format!(r#"{{"version": 6, {cid}{epoch}{both}{relays}}}"#),
            RequestError::UnsupportedVersion(6),
        ),
        (
            format!(r#"{{"version": 5, {epoch}{both}{relays}}}"#),
            RequestError::MissingCeremonyId,
        ),
        (
            format!(r#"{{"version": 5, {cid}{both}{relays}}}"#),
            RequestError::MissingInstalledEpoch,
        ),
        (
            v5(&format!(r#""new": []{relays}"#)),
            RequestError::MissingExisting,
        ),
        (
            v5(&format!(r#""existing": []{relays}"#)),
            RequestError::MissingNew,
        ),
        (
            v5(&format!(r#""existing": [], "new": []{relays}"#)),
            RequestError::Empty,
        ),
        (
            existing_case(existing_json(&uuid_a.to_uppercase(), "11", "c1")),
            RequestError::NonCanonicalExistingUuid(uuid_a.to_uppercase()),
        ),
        (
            existing_case(existing_json(&uuid_a.replace('-', ""), "11", "c1")),
            RequestError::NonCanonicalExistingUuid(uuid_a.replace('-', "")),
        ),
        (
            existing_case(existing_json("odin-dev", "11", "c1")),
            RequestError::NonCanonicalExistingUuid("odin-dev".into()),
        ),
        (
            v5(&format!(
                r#""existing": [{}, {}], "new": []{relays}"#,
                good_existing(),
                existing_json(&uuid_a, "33", "c3")
            )),
            RequestError::DuplicateUuid(uuid_a.clone()),
        ),
        (
            new_case(new_json(
                "22",
                "c2",
                Some("odin"),
                &format!(r#", "uuid": "{}""#, fixture_uuid("dev-b")),
            )),
            RequestError::NewCarriesUuid("odin".into()),
        ),
        (
            new_case(new_json("22", "c2", Some("  "), "")),
            RequestError::BadPetname("  ".into(), "empty after trim".into()),
        ),
        // U+200B is in Foundation's trim set, not in Rust's.
        (
            new_case(new_json("22", "c2", Some(" \u{200B} "), "")),
            RequestError::BadPetname(" \u{200B} ".into(), "empty after trim".into()),
        ),
        (
            new_case(new_json("22", "c2", Some(&"x".repeat(65)), "")),
            RequestError::BadPetname("x".repeat(65), "longer than 64 UTF-8 bytes".into()),
        ),
        (
            new_case(new_json("22", "c2", Some("od\u{200B}in"), "")),
            RequestError::BadPetname(
                "od\u{200B}in".into(),
                "carries a scalar the frozen grant-v1 renderability rule refuses".into(),
            ),
        ),
        (
            existing_case(format!(
                r#"{{"uuid": "{uuid_a}", "endpoint_id": "beef", "capability_pubkey": "{}"}}"#,
                rep("c1")
            )),
            RequestError::BadEndpointId(uuid_a.clone()),
        ),
        (
            existing_case(existing_json(&uuid_a, "11", "zz")),
            RequestError::BadCapabilityKey(uuid_a.clone()),
        ),
        (
            existing_case(existing_json(&uuid_a, "11", "11")),
            RequestError::CapabilityEqualsEndpoint(uuid_a.clone()),
        ),
        (
            new_case(new_json("22", "22", Some("x"), "")),
            RequestError::CapabilityEqualsEndpoint("x".into()),
        ),
        (
            v5(&format!(
                r#""existing": [{}], "new": [{}]{relays}"#,
                good_existing(),
                new_json("11", "c9", Some("x"), "")
            )),
            RequestError::DuplicateEndpointId("x".into()),
        ),
        (
            v5(&format!(
                r#""existing": [{}], "new": [{}]{relays}"#,
                good_existing(),
                new_json("99", "c1", Some("x"), "")
            )),
            RequestError::DuplicateCapabilityKey("x".into()),
        ),
        (v5(&both), RequestError::MissingRelays),
        (
            relay_case(r#"{"name": "", "url": "https://r.example.com"}"#),
            RequestError::BadRelayEntry(1, format!("name is not in {grammar}")),
        ),
        (
            relay_case(r#"{"name": "r", "url": "http://r.example.com"}"#),
            RequestError::BadRelayEntry(1, "url: scheme must be https".into()),
        ),
        (
            relay_case(r#"{"name": "r", "url": "not a url"}"#),
            RequestError::BadRelayEntry(1, "url: unparseable URL".into()),
        ),
        (
            relay_case(r#"{"name": "r", "url": "https://r.example.com."}"#),
            RequestError::BadRelayEntry(1, "url: trailing dot in host".into()),
        ),
        (
            // iOS's row has a DNS host; the userinfo check runs before the host's
            // form, so a documentation IPv4 host reaches the same refusal.
            relay_case(r#"{"name": "r", "url": "https://user@192.0.2.1"}"#),
            RequestError::BadRelayEntry(1, "url: userinfo not allowed".into()),
        ),
        (
            relay_case(
                r#"{"name": "r", "url": "https://a.example.com"}, {"name": "r", "url": "https://b.example.com"}"#,
            ),
            RequestError::BadRelayEntry(2, "name repeats relay entry 1".into()),
        ),
        (
            relay_case(
                r#"{"name": "a", "url": "https://r.example.com"}, {"name": "b", "url": "https://r.example.com/"}"#,
            ),
            RequestError::BadRelayEntry(2, "url repeats relay entry 1 after parse".into()),
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(refusal(&text), expected, "case: {text}");
    }
}

#[test]
fn version_refusal_names_the_required_version() {
    let text = RequestError::UnsupportedVersion(3).to_string();
    assert!(text.contains("version 3"));
    assert!(text.contains("understands version 5"));
    assert!(text.contains("versions 1–4 are refused"));
}

// --- RelayInputRule ------------------------------------------------------

fn relay_request(relays: &str) -> String {
    format!(
        r#"{{"version": 5, "ceremony_id": "c-1", "installed_epoch": 7, "grants": {{"op": "none"}}, "existing": [], "new": [{{"endpoint_id": "{}", "capability_pubkey": "{}", "proposed_petname": "odin"}}], "relays": [{relays}]}}"#,
        rep("22"),
        rep("c2")
    )
}

const HEL1: &str = r#"{"name": "hel1", "url": "https://hel1.relay.proxenos.systems"}"#;

#[test]
fn installed_relays_decode() {
    let installed: [(&str, &str, Option<&str>); 5] = [
        (
            "fsn1",
            "https://fsn1.relay.proxenos.systems",
            Some("eu-fsn1"),
        ),
        (
            "fsn1",
            "https://fsn1.relay.proxenos.systems",
            Some("eu-central"),
        ),
        ("fsn1", "https://fsn1.relay.proxenos.systems", None),
        (
            "hel1",
            "https://hel1.relay.proxenos.systems",
            Some("eu-hel1"),
        ),
        (
            "usw1-1",
            "https://usw1-1.relay.beta.proxenos.systems",
            Some("us-west"),
        ),
    ];
    for (name, url, region) in installed {
        let region_json = region
            .map(|r| format!(r#", "region": "{r}""#))
            .unwrap_or_default();
        let parsed = decode(&relay_request(&format!(
            r#"{{"name": "{name}", "url": "{url}"{region_json}}}"#
        )))
        .expect("decodes");
        assert_eq!(
            parsed.relays,
            vec![Relay {
                name: name.into(),
                url: url.into(),
                region: region.map(Into::into),
            }]
        );
    }
}

#[test]
fn relay_refusals_are_mints_by_position() {
    let grammar = "the grant-id grammar: lowercase ASCII letters and digits in hyphen-separated \
                   groups, at most 128 bytes";
    let cases = [
        (
            r#"{"name": "fsn1", "url": "https://fsn1.relay.prоxenos.systems"}"#,
            r#"url is not in its canonical spelling; use "https://fsn1.relay.xn--prxenos-bjg.systems""#.to_owned(),
        ),
        (
            "{\"name\": \"fsn1\", \"url\": \"https://fsn1.relay.prox\u{200B}enos.systems\"}",
            r#"url is not in its canonical spelling; use "https://fsn1.relay.proxenos.systems""#.to_owned(),
        ),
        (
            r#"{"name": "fsn1", "url": "https://FSN1.relay.proxenos.systems"}"#,
            r#"url is not in its canonical spelling; use "https://fsn1.relay.proxenos.systems""#.to_owned(),
        ),
        (
            r#"{"name": "fsn1", "url": "https://fsn1.relay.proxenos.systems:443"}"#,
            r#"url is not in its canonical spelling; use "https://fsn1.relay.proxenos.systems""#.to_owned(),
        ),
        (
            r#"{"name": "fѕn1", "url": "https://fsn1.relay.proxenos.systems"}"#,
            format!("name is not in {grammar}"),
        ),
        (
            "{\"name\": \"fsn1\", \"url\": \"https://fsn1.relay.proxenos.systems\", \"region\": \"eu\u{2011}fsn1\"}",
            format!("region is not in {grammar}"),
        ),
    ];
    for (relay, reason) in cases {
        assert_eq!(
            refusal(&relay_request(&format!("{HEL1}, {relay}"))),
            RequestError::BadRelayEntry(2, reason),
            "case: {relay}"
        );
    }
    let refused = r#"{"name": "fsn1", "url": "https://fsn1.relay.prоxenos.systems"}"#;
    assert_eq!(
        refusal(&relay_request(&format!("{refused}, {HEL1}"))),
        RequestError::BadRelayEntry(
            1,
            r#"url is not in its canonical spelling; use "https://fsn1.relay.xn--prxenos-bjg.systems""#
                .into()
        )
    );
}

#[test]
fn the_relay_set_rule_is_mints() {
    let west = r#"{"name": "west", "url": "https://a.example.com"}"#;
    let cases = [
        (
            format!(r#"{west}, {HEL1}, {{"name": "west", "url": "https://b.example.com"}}"#),
            3,
            "name repeats relay entry 1".to_owned(),
        ),
        (
            format!(r#"{west}, {{"name": "east", "url": "https://a.example.com/"}}, {HEL1}"#),
            2,
            "url repeats relay entry 1 after parse".to_owned(),
        ),
        (
            format!(r#"{{"name": "r", "url": "https://ho\"st.example"}}, {HEL1}"#),
            1,
            "url: host is not a DNS name (lowercase letters, digits and hyphens in dot-separated \
             labels, none starting or ending with a hyphen, at most 63 characters a label and 253 \
             in all) or an IPv4 address"
                .to_owned(),
        ),
    ];
    for (relays, position, reason) in cases {
        assert_eq!(
            refusal(&relay_request(&relays)),
            RequestError::BadRelayEntry(position, reason),
            "case: {relays}"
        );
    }
    let distinct = decode(&relay_request(
        r#"{"name": "one", "url": "https://r.example.com/a"}, {"name": "two", "url": "https://r.example.com/%61"}"#,
    ))
    .expect("decodes");
    let urls: Vec<_> = distinct.relays.iter().map(|r| r.url.as_str()).collect();
    assert_eq!(
        urls,
        ["https://r.example.com/a", "https://r.example.com/%61"]
    );
}

#[test]
fn a_relay_refusal_never_echoes_the_entry() {
    let rows = [
        (
            r#"{"name": "fѕn1", "url": "https://fsn1.relay.proxenos.systems"}"#,
            "f\u{455}n1",
        ),
        (
            r#"{"name": "fsn1", "url": "https://fsn1.relay.prоxenos.systems"}"#,
            "pr\u{43e}xenos",
        ),
        (
            "{\"name\": \"fsn1\", \"url\": \"https://fsn1.relay.proxenos.systems\", \"region\": \"eu\u{2011}fsn1\"}",
            "eu\u{2011}fsn1",
        ),
    ];
    for (relay, refused) in rows {
        let text = refusal(&relay_request(relay)).to_string();
        assert!(text.starts_with("Relay entry 1 is refused: "), "{text}");
        assert!(text.is_ascii(), "case: {relay}");
        assert!(!text.contains(refused), "case: {relay}");
    }
}

// --- Keyless members -----------------------------------------------------

#[test]
fn a_keyless_member_decodes_in_both_spellings() {
    let uuid = fixture_uuid("relay");
    for member in [
        format!(r#"{{"uuid": "{uuid}", "endpoint_id": "{}"}}"#, rep("11")),
        format!(
            r#"{{"uuid": "{uuid}", "endpoint_id": "{}", "capability_pubkey": ""}}"#,
            rep("11")
        ),
        format!(
            r#"{{"uuid": "{uuid}", "endpoint_id": "{}", "capability_pubkey": null}}"#,
            rep("11")
        ),
    ] {
        let parsed = decode(&v5(&format!(
            r#""existing": [{member}], "new": [], "relays": []"#
        )))
        .expect("decodes");
        assert_eq!(parsed.existing[0].capability_pubkey_hex, None, "{member}");
    }
    let parsed = decode(&v5(&format!(
        r#""existing": [], "new": [{{"endpoint_id": "{}", "capability_pubkey": ""}}, {{"endpoint_id": "{}"}}], "relays": []"#,
        rep("22"),
        rep("33")
    )))
    .expect("two keyless members coexist");
    assert!(
        parsed
            .new
            .iter()
            .all(|member| member.capability_pubkey_hex.is_none())
    );
}

// --- The composer fixtures -------------------------------------------------

#[test]
fn every_composer_fixture_decodes() {
    let fixtures: [(&str, &[u8], usize, usize, usize); 5] = [
        (
            "fsn1-only",
            include_bytes!("../../../../app/src-tauri/tests/fixtures/ceremony/fsn1-only.json"),
            5,
            0,
            1,
        ),
        (
            "fsn1-plus-hel1",
            include_bytes!("../../../../app/src-tauri/tests/fixtures/ceremony/fsn1-plus-hel1.json"),
            5,
            0,
            2,
        ),
        (
            "lan-only",
            include_bytes!("../../../../app/src-tauri/tests/fixtures/ceremony/lan-only.json"),
            5,
            0,
            0,
        ),
        (
            "region-retag",
            include_bytes!("../../../../app/src-tauri/tests/fixtures/ceremony/region-retag.json"),
            5,
            0,
            2,
        ),
        (
            "transition",
            include_bytes!("../../../../app/src-tauri/tests/fixtures/ceremony/transition.json"),
            0,
            5,
            1,
        ),
    ];
    for (name, bytes, existing, new, relays) in fixtures {
        let parsed = decode_request(bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
        let expected: Value = serde_json::from_slice(bytes).expect("fixture is JSON");
        assert_eq!(parsed.installed_epoch, 11, "{name}");
        assert_eq!(parsed.grants, Grants::None, "{name}");
        assert_eq!(parsed.ceremony_id, expected["ceremony_id"], "{name}");
        assert_eq!(
            (parsed.existing.len(), parsed.new.len(), parsed.relays.len()),
            (existing, new, relays),
            "{name}"
        );
        for (member, json) in parsed
            .existing
            .iter()
            .zip(expected["existing"].as_array().unwrap())
        {
            assert_eq!(member.uuid, json["uuid"], "{name}");
            assert_eq!(member.endpoint_id_hex, json["endpoint_id"], "{name}");
            assert_eq!(
                member.capability_pubkey_hex.as_deref(),
                json["capability_pubkey"].as_str().filter(|k| !k.is_empty()),
                "{name}"
            );
        }
        for (member, json) in parsed.new.iter().zip(expected["new"].as_array().unwrap()) {
            assert_eq!(member.endpoint_id_hex, json["endpoint_id"], "{name}");
            assert_eq!(
                member.proposed_petname.as_deref(),
                json["proposed_petname"].as_str(),
                "{name}"
            );
        }
        for (relay, json) in parsed
            .relays
            .iter()
            .zip(expected["relays"].as_array().unwrap())
        {
            assert_eq!(relay.name, json["name"], "{name}");
            assert_eq!(relay.url, json["url"], "{name}");
            assert_eq!(relay.region.as_deref(), json["region"].as_str(), "{name}");
        }
    }
}

// --- The replay digest -----------------------------------------------------

fn historical(keyless_existing: Option<bool>, ceremony_id: &str) -> CeremonyRequest {
    let existing_key = match keyless_existing {
        Some(true) => None,
        _ => Some(rep("c1")),
    };
    let new_key = match keyless_existing {
        Some(false) => None,
        _ => Some(rep("C2")),
    };
    CeremonyRequest {
        version: 5,
        ceremony_id: ceremony_id.into(),
        installed_epoch: 7,
        existing: vec![ExistingMember::new(
            &fixture_uuid("dev-a"),
            &rep("11"),
            existing_key.as_deref(),
        )],
        new: vec![NewMember::new(
            &rep("22"),
            new_key.as_deref(),
            Some("relay"),
        )],
        relays: vec![Relay {
            name: "fsn1".into(),
            url: "https://fsn1.example".into(),
            region: Some("eu".into()),
        }],
        grants: Grants::None,
    }
}

/// `KeylessDigestTests`' three pinned values, produced by the Swift app.
#[test]
fn the_digest_matches_the_swift_pins() {
    assert_eq!(
        canonical_digest(&historical(None, "c-historical")),
        "676209c3bfe491d8f55087cbafb0f065ce100d477b9f2b04713b89010acea4bf"
    );
    assert_eq!(
        canonical_digest(&historical(Some(true), "c-framed-existing")),
        "1902015ced5b63f0b4a948b22933488118d8f3165aafd15fcd0c5f19f115a037"
    );
    assert_eq!(
        canonical_digest(&historical(Some(false), "c-framed-new")),
        "8b8ae2d60ce01b74bfe3f025ffdff32628c039bca4a7ecef7055856e3e697301"
    );
}

/// The `replace` arm, against digests the Swift app's own code printed: the
/// unchanged `CeremonyRequest.swift` and `DeviceIdentity.swift` at f69999aa
/// were built alone with Swift 6.4.2 on 2026-12-16 (the relay-rule shim
/// stubbed; no request here has a relay), and each of these requests was
/// decoded and its `canonicalDigest` printed.
#[test]
fn the_replace_digests_match_the_swift_app() {
    // Every ssh-signing list filled and every flag the other way round.
    let mut narrow = signing_record("sign-narrow");
    narrow["binding"] = json!({
        "allow_self_requester": false,
        "requester_device_uuids": [fixture_uuid("seat-y"), seat()],
        "key_fingerprints": [GOOD_FP],
        "kinds": ["sshsig", "userauth"],
        "any_user": false,
        "users": ["alice", "bob"],
        "any_destination": false,
        "dest_hostkey_fingerprints": [GOOD_FP],
        "allow_unbound_destination": true,
        "sshsig_namespaces": ["file", "git"],
    });
    let (egress, wide) = (egress_record("egress-mac"), signing_record("sign-wide"));
    let admission = admission_record("adm-mac");
    let daily = || json!({"refresh_interval_secs": DAY});
    let all = vec![
        wide.clone(),
        egress.clone(),
        admission.clone(),
        narrow.clone(),
    ];
    for (records, extra, expected) in [
        (
            vec![egress],
            json!({}),
            "0eb3429b48dde43c793d6c34a5f9db689ad438570d9b5688f4bfa975336d2fc9",
        ),
        (
            vec![wide],
            json!({}),
            "0cf5cde493f86362628c526902bc5b2c0c528355cab84d8f8ebf32cbcf859458",
        ),
        (
            vec![narrow],
            daily(),
            "6a1535078bc13f441d0346e9ee9ef0b52e3c03711de426e3bd7f317961837206",
        ),
        (
            vec![admission],
            json!({}),
            "a83c36a8fb4d6f94f45b0987e944cfb9a5714070cc48ae410f92c1eef023452a",
        ),
        (
            all,
            daily(),
            "bd2ee4fece94de515e6426ddb1cc0885ca7596283b1d692f8c1e23d1613c1541",
        ),
    ] {
        let request = request_with(Some(replace(records, json!(3), extra)));
        let decoded = decode_value(&request).expect("decodes");
        assert_eq!(canonical_digest(&decoded), expected, "{request}");
    }
}

/// Member order and hex case do not change the ceremony.
#[test]
fn a_reordered_or_recased_request_is_the_same_ceremony() {
    let base = historical(None, "c-order");
    let mut shuffled = base.clone();
    shuffled.existing.push(ExistingMember::new(
        &fixture_uuid("dev-b"),
        &rep("33"),
        Some(&rep("c3")),
    ));
    let mut reversed = shuffled.clone();
    reversed.existing.reverse();
    assert_eq!(canonical_digest(&shuffled), canonical_digest(&reversed));
    let mut recased = base.clone();
    recased.existing[0].endpoint_id_hex = rep("11").to_uppercase();
    assert_eq!(canonical_digest(&base), canonical_digest(&recased));
}

// --- GrantBlockDecodeTable -------------------------------------------------

/// The iOS table's seat and subject are two fixed literals; any two canonical
/// uuids serve, the seat's with hex letters so its uppercase spelling differs.
fn seat() -> String {
    fixture_uuid("seat-z")
}

fn subject() -> String {
    fixture_uuid("user")
}
const GOOD_FP: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const NOW: u64 = 1_800_000_000;
const DAY: u64 = 24 * 3600;

pub(crate) fn egress_record(id: &str) -> Value {
    json!({
        "grant_id": id,
        "subject_user": subject(),
        "seat_device_uuid": seat(),
        "class": "inference-egress",
        "binding": {
            "provider_scopes": [{
                "provider": "openai_compatible",
                "any_endpoint_host": false,
                "endpoint_host": "api.groq.com",
                "any_model": false,
                "models": ["alpha", "zeta"],
            }],
            "any_request_class": false,
            "request_classes": ["small"],
        },
        "not_before_unix": NOW,
        "expires_at_unix": NOW + 30 * DAY,
        "use_count": 500,
        "human_in_loop": false,
    })
}

pub(crate) fn signing_record(id: &str) -> Value {
    json!({
        "grant_id": id,
        "subject_user": subject(),
        "seat_device_uuid": seat(),
        "class": "ssh-signing",
        "binding": {
            "allow_self_requester": true,
            "requester_device_uuids": [],
            "key_fingerprints": [GOOD_FP],
            "kinds": ["userauth"],
            "any_user": true,
            "users": [],
            "any_destination": true,
            "dest_hostkey_fingerprints": [],
            "allow_unbound_destination": false,
            "sshsig_namespaces": [],
        },
        "not_before_unix": NOW,
        "expires_at_unix": NOW + 30 * DAY,
        "human_in_loop": true,
    })
}

pub(crate) fn admission_record(id: &str) -> Value {
    json!({
        "grant_id": id,
        "subject_user": subject(),
        "seat_device_uuid": seat(),
        "class": "ssh-admission",
        "binding": {
            "dialer_device_uuids": [seat()],
            "target_services": ["ssh"],
        },
        "not_before_unix": NOW,
        "expires_at_unix": NOW + 30 * DAY,
        "human_in_loop": false,
    })
}

/// A full request around `grants`; `None` omits the key.
pub(crate) fn request_with(grants: Option<Value>) -> Value {
    let mut request = json!({
        "version": 5,
        "ceremony_id": "c-1",
        "installed_epoch": 7,
        "existing": [{
            "uuid": seat(),
            "endpoint_id": rep("11"),
            "capability_pubkey": rep("c1"),
        }],
        "new": [],
        "relays": [],
    });
    if let Some(grants) = grants {
        request["grants"] = grants;
    }
    request
}

pub(crate) fn replace(records: Vec<Value>, installed_seq: Value, extra: Value) -> Value {
    let mut grants = json!({"op": "replace", "installed_seq": installed_seq, "records": records});
    for (key, value) in extra.as_object().expect("object") {
        grants[key] = value.clone();
    }
    grants
}

fn grant_refusal(grants: Option<Value>) -> RequestError {
    value_refusal(&request_with(grants))
}

fn mutated_egress(mutate: impl FnOnce(&mut Value)) -> Option<Value> {
    let mut record = egress_record("egress-mac");
    mutate(&mut record);
    Some(replace(vec![record], json!(0), json!({})))
}

fn mutated_binding(mutate: impl FnOnce(&mut Value)) -> Option<Value> {
    mutated_egress(|record| mutate(&mut record["binding"]))
}

fn mutated_scope(mutate: impl FnOnce(&mut Value)) -> Option<Value> {
    mutated_binding(|binding| mutate(&mut binding["provider_scopes"][0]))
}

fn remove(value: &mut Value, key: &str) {
    value.as_object_mut().expect("object").remove(key);
}

fn s(text: &str) -> String {
    text.to_owned()
}

#[test]
fn a_valid_replace_block_parses() {
    let parsed = decode_value(&request_with(Some(replace(
        vec![
            admission_record("adm-mac"),
            egress_record("egress-mac"),
            signing_record("sign-mac"),
        ],
        json!(7),
        json!({"refresh_interval_secs": 7 * DAY}),
    ))))
    .expect("decodes");
    let Grants::Replace(block) = parsed.grants else {
        panic!("expected a replace block")
    };
    assert_eq!(block.installed_seq, 7);
    assert_eq!(block.refresh_interval_secs, Some(7 * DAY));
    assert_eq!(block.records.len(), 3);
    let egress = &block.records[1];
    assert_eq!(egress.grant_id, "egress-mac");
    assert_eq!(egress.use_count, Some(500));
    let proxenos_grants::Binding::InferenceEgressV1(binding) = &egress.binding else {
        panic!("expected an egress binding")
    };
    assert_eq!(binding.provider_scopes[0].models, ["alpha", "zeta"]);
    // An IPv6 endpoint host is legal: the colon rule bans ports, not IPv6.
    let v6 = decode_value(&request_with(mutated_scope(|scope| {
        scope["endpoint_host"] = json!("::1");
    })))
    .expect("an IPv6 literal decodes");
    assert_ne!(v6.grants, Grants::None);
}

#[test]
fn block_level_refusals() {
    let cases: Vec<(Option<Value>, RequestError)> = vec![
        (None, RequestError::MissingGrants),
        (Some(json!({})), RequestError::MissingGrantOp),
        (
            Some(json!({"op": "install"})),
            RequestError::UnknownGrantOp(s("install")),
        ),
        (
            Some(json!({"op": "none", "records": []})),
            RequestError::GrantsUnknownField(s("grants"), s("records")),
        ),
        (
            Some(replace(
                vec![egress_record("egress-mac")],
                json!(0),
                json!({"seq": 9}),
            )),
            RequestError::GrantSeqSmuggled(s("grants")),
        ),
        (
            Some(replace(
                vec![egress_record("egress-mac")],
                json!(0),
                json!({"issued_at": NOW}),
            )),
            RequestError::GrantIssuedAtSmuggled(s("grants")),
        ),
        (
            Some(replace(
                vec![egress_record("egress-mac")],
                json!(0),
                json!({"scope_device_uuid": seat()}),
            )),
            RequestError::GrantScopeSmuggled(s("grants")),
        ),
        (
            Some(json!({"op": "replace", "records": [egress_record("egress-mac")]})),
            RequestError::GrantsMissingField(s("grants"), s("installed_seq")),
        ),
        (
            Some(json!({"op": "replace", "installed_seq": 1})),
            RequestError::GrantsMissingField(s("grants"), s("records")),
        ),
        (
            Some(replace(
                vec![egress_record("egress-mac")],
                json!(9_007_199_254_740_992_u64),
                json!({}),
            )),
            RequestError::IntegerNotJsonSafe(s("grants"), s("installed_seq")),
        ),
        (
            Some(replace(
                vec![egress_record("egress-mac")],
                json!(0),
                json!({"refresh_interval_secs": 0}),
            )),
            RequestError::ZeroRefreshInterval,
        ),
        (
            Some(replace(
                vec![egress_record("same-id"), admission_record("same-id")],
                json!(0),
                json!({}),
            )),
            RequestError::DuplicateGrantId(s("same-id")),
        ),
        (
            Some(replace(
                (0..1025)
                    .map(|i| admission_record(&format!("g-{i}")))
                    .collect(),
                json!(0),
                json!({}),
            )),
            RequestError::TooManyGrantRecords(1025),
        ),
    ];
    for (grants, expected) in cases {
        assert_eq!(grant_refusal(grants.clone()), expected, "case: {grants:?}");
    }
}

#[test]
fn record_level_refusals() {
    let cases: Vec<(Option<Value>, RequestError)> = vec![
        (
            mutated_egress(|r| r["grant_id"] = json!("Bad_ID")),
            RequestError::BadGrantId(
                s("Bad_ID"),
                s("only lowercase ASCII alphanumerics and hyphens are allowed"),
            ),
        ),
        (
            mutated_egress(|r| r["issued_at_unix"] = json!(NOW)),
            RequestError::GrantIssuedAtSmuggled(s("grant egress-mac")),
        ),
        (
            mutated_egress(|r| r["scope_device_uuid"] = json!(seat())),
            RequestError::GrantScopeSmuggled(s("grant egress-mac")),
        ),
        (
            mutated_egress(|r| r["note"] = json!("hi")),
            RequestError::GrantsUnknownField(s("grant egress-mac"), s("note")),
        ),
        (
            mutated_egress(|r| r["class"] = json!("privileged-command")),
            RequestError::GrantClassHasNoCodec(s("egress-mac")),
        ),
        (
            mutated_egress(|r| r["class"] = json!("root-shell")),
            RequestError::UnknownGrantClass(s("egress-mac"), s("root-shell")),
        ),
        (
            mutated_egress(|r| r["subject_user"] = json!("operator")),
            RequestError::NonCanonicalGrantSubject(s("egress-mac"), s("operator")),
        ),
        (
            mutated_egress(|r| r["seat_device_uuid"] = json!(seat().to_uppercase())),
            RequestError::NonCanonicalGrantSeat(s("egress-mac"), seat().to_uppercase()),
        ),
        (
            mutated_egress(|r| r["expires_at_unix"] = json!(NOW)),
            RequestError::BadGrantWindow(
                s("egress-mac"),
                format!("expires_at_unix ({NOW}) must be strictly after not_before_unix ({NOW})"),
            ),
        ),
        (
            mutated_egress(|r| r["expires_at_unix"] = json!(NOW + 91 * DAY)),
            RequestError::BadGrantWindow(
                s("egress-mac"),
                format!(
                    "the {}s window exceeds the inference-egress class ceiling of {}s",
                    91 * DAY,
                    90 * DAY
                ),
            ),
        ),
        (
            mutated_egress(|r| r["use_count"] = json!(0)),
            RequestError::ZeroGrantUseCount(s("egress-mac")),
        ),
        (
            mutated_egress(|r| r["use_count"] = json!(5_000_000_000_u64)),
            RequestError::UseCountBeyondBudgetRange(s("egress-mac")),
        ),
        (
            mutated_egress(|r| r["not_before_unix"] = json!(9_007_199_254_740_992_u64)),
            RequestError::IntegerNotJsonSafe(s("grant egress-mac"), s("not_before_unix")),
        ),
        (
            mutated_egress(|r| remove(r, "human_in_loop")),
            RequestError::MissingHumanInLoop(s("egress-mac")),
        ),
    ];
    for (grants, expected) in cases {
        assert_eq!(grant_refusal(grants.clone()), expected, "case: {grants:?}");
    }
}

#[test]
fn binding_level_refusals() {
    let mut cases: Vec<(Option<Value>, RequestError)> = vec![
        (
            mutated_binding(|b| b["modles"] = json!(["typo"])),
            RequestError::GrantsUnknownField(s("grant egress-mac binding"), s("modles")),
        ),
        (
            mutated_scope(|scope| scope["models"] = json!(["zeta", "alpha"])),
            RequestError::UnsortedBindingSet(s("egress-mac"), s("models")),
        ),
        (
            mutated_scope(|scope| scope["models"] = json!(["alpha", "alpha"])),
            RequestError::UnsortedBindingSet(s("egress-mac"), s("models")),
        ),
        (
            mutated_scope(|scope| scope["any_model"] = json!(true)),
            RequestError::AmbiguousWildcard(s("egress-mac"), s("models")),
        ),
        (
            mutated_scope(|scope| scope["models"] = json!([])),
            RequestError::EmptyBindingDimension(s("egress-mac"), s("models")),
        ),
        (
            mutated_scope(|scope| scope["endpoint_host"] = json!("API.Groq.com")),
            RequestError::BadEndpointHost(
                s("egress-mac"),
                s("API.Groq.com carries uppercase — the seat derives lowercase"),
            ),
        ),
        (
            mutated_scope(|scope| scope["endpoint_host"] = json!("api.groq.com:443")),
            RequestError::BadEndpointHost(
                s("egress-mac"),
                s(
                    "api.groq.com:443 carries a colon but is not an IPv6 literal — a port is \
                   never part of the derived host",
                ),
            ),
        ),
        (
            mutated_scope(|scope| scope["endpoint_host"] = json!("")),
            RequestError::EmptyBindingDimension(s("egress-mac"), s("endpoint_host")),
        ),
        (
            mutated_binding(|b| b["request_classes"] = json!(["huge"])),
            RequestError::MalformedBinding(
                s("egress-mac"),
                s(
                    "request_classes value huge is outside the closed vocabulary \
                   [\"small\", \"mid\", \"large\", \"frontier\"]",
                ),
            ),
        ),
    ];
    let admission = |mutate: fn(&mut Value)| {
        let mut record = admission_record("adm-mac");
        mutate(&mut record["binding"]);
        Some(replace(vec![record], json!(0), json!({})))
    };
    let signing = |mutate: fn(&mut Value)| {
        let mut record = signing_record("sign-mac");
        mutate(&mut record["binding"]);
        Some(replace(vec![record], json!(0), json!({})))
    };
    cases.extend([
        (
            admission(|b| b["dialer_device_uuids"] = json!([])),
            RequestError::EmptyBindingDimension(s("adm-mac"), s("dialer_device_uuids")),
        ),
        (
            admission(|b| b["target_services"] = json!(["rdp"])),
            RequestError::MalformedBinding(
                s("adm-mac"),
                s("target_services value rdp is outside the closed vocabulary [\"ssh\"]"),
            ),
        ),
        (
            signing(|b| b["key_fingerprints"] = json!(["SHA256:short"])),
            RequestError::BadFingerprint(s("sign-mac"), s("SHA256:short")),
        ),
        (
            signing(|b| b["allow_self_requester"] = json!(false)),
            RequestError::EmptyBindingDimension(s("sign-mac"), s("requester")),
        ),
        (
            signing(|b| b["dest_hostkey_fingerprints"] = json!([GOOD_FP])),
            RequestError::AmbiguousWildcard(s("sign-mac"), s("destination")),
        ),
        (
            signing(|b| b["sshsig_namespaces"] = json!(["git"])),
            RequestError::MalformedBinding(
                s("sign-mac"),
                s("sshsig_namespaces on a grant whose kinds do not cover sshsig"),
            ),
        ),
        (
            signing(|b| remove(b, "users")),
            RequestError::GrantsMissingField(s("grant sign-mac binding"), s("users")),
        ),
    ]);
    for (grants, expected) in cases {
        assert_eq!(grant_refusal(grants.clone()), expected, "case: {grants:?}");
    }
}

/// A valid, distinct fingerprint per `index` (below 676).
fn fingerprint(index: usize) -> String {
    let letter = |n: usize| char::from(b'A' + u8::try_from(n).unwrap());
    format!(
        "SHA256:{}{}{}",
        letter(index / 26),
        letter(index % 26),
        "A".repeat(41)
    )
}

/// `count` distinct ascending members.
fn members(prefix: &str, count: usize) -> Vec<String> {
    (0..count).map(|i| format!("{prefix}{i:02}")).collect()
}

/// `checkSet`'s ceiling (`maxSetLen`, 64) and the provider scopes' own check
/// of it. No iOS test reaches either.
#[test]
fn a_set_over_64_members_refuses() {
    let models = |count| mutated_scope(|scope| scope["models"] = json!(members("m", count)));
    let scopes = |count| {
        mutated_binding(|b| {
            b["provider_scopes"] = members("p", count)
                .iter()
                .map(|provider| {
                    json!({
                        "provider": provider, "any_endpoint_host": true, "endpoint_host": "",
                        "any_model": true, "models": [],
                    })
                })
                .collect();
        })
    };
    for at_the_ceiling in [models(64), scopes(64)] {
        decode_value(&request_with(at_the_ceiling)).expect("64 members decode");
    }
    assert_eq!(
        grant_refusal(models(65)),
        RequestError::BindingSetTooLarge(s("egress-mac"), s("models"))
    );
    assert_eq!(
        grant_refusal(scopes(65)),
        RequestError::BindingSetTooLarge(s("egress-mac"), s("provider_scopes"))
    );
}

/// The rows one grant may put on the screen (`maxTotalRows`, 256), each set
/// within its own ceiling. No iOS test reaches it.
#[test]
fn a_grant_over_256_rows_refuses() {
    // Four scopes; 252 or 253 models between them.
    let egress = |last: usize| {
        mutated_binding(|b| {
            b["any_request_class"] = json!(true);
            b["request_classes"] = json!([]);
            b["provider_scopes"] = [63, 63, 63, last]
                .iter()
                .enumerate()
                .map(|(i, count)| {
                    json!({
                        "provider": format!("p{i}"), "any_endpoint_host": true,
                        "endpoint_host": "", "any_model": false,
                        "models": members("m", *count),
                    })
                })
                .collect();
        })
    };
    decode_value(&request_with(egress(63))).expect("256 rows decode");
    assert_eq!(
        grant_refusal(egress(64)),
        RequestError::TooManyBindingRows(s("egress-mac"))
    );
    // 64 keys, 2 kinds, 64 users, 64 namespaces; 62 or 63 hosts.
    let signing = |hosts: usize| {
        let mut record = signing_record("sign-mac");
        let b = &mut record["binding"];
        b["key_fingerprints"] = (0..64).map(fingerprint).collect();
        b["kinds"] = json!(["sshsig", "userauth"]);
        b["any_user"] = json!(false);
        b["users"] = json!(members("u", 64));
        b["any_destination"] = json!(false);
        b["dest_hostkey_fingerprints"] = (0..hosts).map(fingerprint).collect();
        b["sshsig_namespaces"] = json!(members("n", 64));
        Some(replace(vec![record], json!(0), json!({})))
    };
    // 256 rows pass this ceiling and meet mint's byte ceiling instead.
    assert_eq!(
        grant_refusal(signing(62)),
        RequestError::MintRefusesGrant(s("sign-mac"), s("malformed grant"))
    );
    assert_eq!(
        grant_refusal(signing(63)),
        RequestError::TooManyBindingRows(s("sign-mac"))
    );
}

/// The refusal reasons no iOS test states, each text copied from
/// `CeremonyRequest.swift` at f69999aa.
#[test]
fn binding_reasons_no_ios_test_states() {
    let set = |models: Value| mutated_scope(|scope| scope["models"] = models);
    let provider = |name: &str| mutated_scope(|scope| scope["provider"] = json!(name));
    let host = |name: &str| mutated_scope(|scope| scope["endpoint_host"] = json!(name));
    let malformed = |reason: &str| RequestError::MalformedBinding(s("egress-mac"), s(reason));
    let cases = [
        (
            set(json!(["", "zeta"])),
            malformed("models member … is empty or over 128 bytes"),
        ),
        (
            set(json!(["a".repeat(129)])),
            malformed("models member aaaaaaaaaaaaaaaaaaaaaaaa… is empty or over 128 bytes"),
        ),
        (
            set(json!(["a\u{200b}b"])),
            malformed("models member carries a scalar the frozen rule refuses"),
        ),
        (
            provider(""),
            malformed("provider  is empty, oversized, or unrenderable"),
        ),
        (
            provider(&"p".repeat(129)),
            malformed("provider pppppppppppppppppppppppp is empty, oversized, or unrenderable"),
        ),
        (
            provider("a\u{200b}b"),
            malformed("provider a\u{200b}b is empty, oversized, or unrenderable"),
        ),
        (
            host(&"h".repeat(129)),
            malformed("endpoint_host is oversized or unrenderable"),
        ),
        (
            host("a\u{200b}b"),
            malformed("endpoint_host is oversized or unrenderable"),
        ),
    ];
    for (grants, expected) in cases {
        assert_eq!(grant_refusal(grants.clone()), expected, "case: {grants:?}");
    }
    for at_the_ceiling in [
        set(json!(["a".repeat(128)])),
        provider(&"p".repeat(128)),
        host(&"h".repeat(128)),
    ] {
        decode_value(&request_with(at_the_ceiling)).expect("128 bytes decode");
    }

    let mut dialer = admission_record("adm-mac");
    dialer["binding"]["dialer_device_uuids"] = json!(["odin"]);
    assert_eq!(
        grant_refusal(Some(replace(vec![dialer], json!(0), json!({})))),
        RequestError::MalformedBinding(
            s("adm-mac"),
            s("dialer_device_uuids member odin is not a canonical device UUID"),
        )
    );
}

/// `checkEndpointHost`'s second refusal, once per character it names.
#[test]
fn a_host_with_more_than_a_host_in_it_refuses() {
    for host in [
        "https://api.groq.com",
        "@api.groq.com",
        "[::1",
        "::1]",
        "api groq.com",
    ] {
        assert_eq!(
            grant_refusal(mutated_scope(|scope| scope["endpoint_host"] = json!(host))),
            RequestError::BadEndpointHost(
                s("egress-mac"),
                format!(
                    "{host} carries a scheme/userinfo/bracket/whitespace byte — the seat derives \
                     the bare host only"
                ),
            ),
            "host: {host}"
        );
    }
}

/// A mark combined onto `/`, `@`, `[`, `]` or `:` makes a different Character
/// in Swift; here the scalar still refuses. A marked space refuses on both.
#[test]
fn a_combining_mark_does_not_hide_a_refused_host_character() {
    for refused in ['/', '@', '[', ']', ':', ' '] {
        let host = format!("api{refused}\u{301}groq.com");
        let error = grant_refusal(mutated_scope(|scope| scope["endpoint_host"] = json!(host)));
        assert!(
            matches!(error, RequestError::BadEndpointHost(..)),
            "{host}: {error:?}"
        );
    }
}

/// iOS's `inet_pton` takes the refused spellings as IPv6 literals; Rust's
/// `Ipv6Addr` does not.
#[test]
fn an_ipv6_host_reads_in_rusts_spellings_only() {
    let host = |host: &str| mutated_scope(|scope| scope["endpoint_host"] = json!(host));
    for literal in ["::1", "::ffff:1.2.3.4", "1:2:3:4:5:6:7:8"] {
        decode_value(&request_with(host(literal))).expect(literal);
    }
    for refused in ["2001:db8::1%en0", "00001::", "::01.2.3.4"] {
        assert_eq!(
            grant_refusal(host(refused)),
            RequestError::BadEndpointHost(
                s("egress-mac"),
                format!(
                    "{refused} carries a colon but is not an IPv6 literal — a port is never part \
                     of the derived host"
                ),
            ),
        );
    }
}

/// Each userauth dimension refuses alone on a grant that signs no userauth.
#[test]
fn userauth_dimensions_need_the_userauth_kind() {
    let sshsig_only = |field: &str, value: Value| {
        let mut record = signing_record("sign-mac");
        let b = &mut record["binding"];
        b["kinds"] = json!(["sshsig"]);
        b["sshsig_namespaces"] = json!(["git"]);
        b["any_user"] = json!(false);
        b["any_destination"] = json!(false);
        b[field] = value;
        Some(replace(vec![record], json!(0), json!({})))
    };
    decode_value(&request_with(sshsig_only("users", json!([])))).expect("none set decodes");
    for (field, value) in [
        ("any_user", json!(true)),
        ("users", json!(["git"])),
        ("any_destination", json!(true)),
        ("dest_hostkey_fingerprints", json!([GOOD_FP])),
        ("allow_unbound_destination", json!(true)),
    ] {
        assert_eq!(
            grant_refusal(sshsig_only(field, value)),
            RequestError::MalformedBinding(
                s("sign-mac"),
                s(
                    "userauth-scoped dimensions on a grant whose kinds do not cover userauth \
                   would render as constraints that constrain nothing",
                ),
            ),
            "field: {field}"
        );
    }
}

#[test]
fn op_none_and_an_empty_replace_differ() {
    let digest = |grants| canonical_digest(&decode_value(&request_with(Some(grants))).unwrap());
    assert_ne!(
        digest(json!({"op": "none"})),
        digest(replace(vec![], json!(0), json!({})))
    );
}

/// Any delta in any grant field, presence included, is a different
/// ceremony.
#[test]
fn a_grant_delta_is_a_different_ceremony() {
    let digest = |grants| canonical_digest(&decode_value(&request_with(Some(grants))).unwrap());
    let base = digest(replace(
        vec![egress_record("egress-mac")],
        json!(3),
        json!({}),
    ));
    let mut deltas = vec![
        replace(vec![egress_record("egress-mac")], json!(4), json!({})),
        replace(
            vec![egress_record("egress-mac")],
            json!(3),
            json!({"refresh_interval_secs": DAY}),
        ),
    ];
    let mut record = egress_record("egress-mac");
    record["expires_at_unix"] = json!(NOW + 30 * DAY + 1);
    deltas.push(replace(vec![record], json!(3), json!({})));
    let mut record = egress_record("egress-mac");
    remove(&mut record, "use_count");
    deltas.push(replace(vec![record], json!(3), json!({})));
    let mut record = egress_record("egress-mac");
    record["human_in_loop"] = json!(true);
    deltas.push(replace(vec![record], json!(3), json!({})));
    let mut record = egress_record("egress-mac");
    record["binding"]["provider_scopes"][0]["models"] = json!(["alpha", "beta", "zeta"]);
    deltas.push(replace(vec![record], json!(3), json!({})));

    let mut seen = std::collections::HashSet::from([base.clone()]);
    for grants in deltas {
        let changed = digest(grants.clone());
        assert_ne!(changed, base, "{grants}");
        assert!(seen.insert(changed), "collides: {grants}");
    }
}

#[test]
fn a_v4_payload_can_never_produce_a_v5_digest() {
    let v5 = historical(None, "c-1");
    let mut v4 = v5.clone();
    v4.version = 4;
    assert_ne!(canonical_digest(&v4), canonical_digest(&v5));
}

// --- The grant-id grammar ------------------------------------------------

/// The reason text is iOS's; the verdict is `proxenos-mesh-cert`'s. A
/// reason exists exactly when the predicate refuses.
#[test]
fn the_grant_id_reason_agrees_with_the_predicate() {
    let rows = [
        ("", Some("empty")),
        ("a", None),
        ("egress-mac", None),
        ("0-9", None),
        (
            "Bad_ID",
            Some("only lowercase ASCII alphanumerics and hyphens are allowed"),
        ),
        (
            "a b",
            Some("only lowercase ASCII alphanumerics and hyphens are allowed"),
        ),
        (
            "é",
            Some("only lowercase ASCII alphanumerics and hyphens are allowed"),
        ),
        ("-a", Some("must start and end with an alphanumeric")),
        ("a-", Some("must start and end with an alphanumeric")),
        ("a--b", Some("no doubled hyphens")),
    ];
    for (id, reason) in rows {
        assert_eq!(grant_id_error(id), reason, "{id:?}");
        assert_eq!(
            proxenos_mesh_cert::is_canonical_grant_id(id),
            reason.is_none(),
            "{id:?}"
        );
    }
    let long = "a".repeat(129);
    assert_eq!(grant_id_error(&long), Some("longer than 128 bytes"));
    assert_eq!(grant_id_error(&"a".repeat(128)), None);
}

// --- JSON behaviour (measured against Swift 6.4.2's JSONDecoder) ---------

fn minimal(version: &str, epoch: &str) -> String {
    format!(
        r#"{{"version": {version}, "ceremony_id": "c-1", "installed_epoch": {epoch}, "grants": {{"op": "none"}}, "existing": [], "new": [{}], "relays": []}}"#,
        new_json("22", "c2", None, "")
    )
}

fn format_error(path: &str) -> RequestError {
    RequestError::Malformed {
        kind: MalformedKind::Format,
        path: path.into(),
    }
}

fn missing_error(path: &str) -> RequestError {
    RequestError::Malformed {
        kind: MalformedKind::Missing,
        path: path.into(),
    }
}

#[test]
fn numbers_that_are_not_integers_refuse() {
    for (epoch, expected) in [
        ("0", 0),
        ("7", 7),
        // 2^53 + 1, which no `f64` holds.
        ("9007199254740993", 9_007_199_254_740_993),
        ("18446744073709551615", u64::MAX),
    ] {
        let parsed =
            decode(&minimal("5", epoch)).unwrap_or_else(|error| panic!("{epoch}: {error}"));
        assert_eq!(parsed.installed_epoch, expected);
    }
    for epoch in [
        "18446744073709551616",
        "5.5",
        "-1",
        "1E400",
        "\"7\"",
        "true",
    ] {
        let error = refusal(&minimal("5", epoch));
        assert!(
            matches!(
                error,
                RequestError::Malformed {
                    kind: MalformedKind::Format,
                    ..
                }
            ),
            "{epoch}: {error:?}"
        );
    }
    assert_eq!(refusal(&minimal("\"5\"", "7")), format_error("version"));
    assert_eq!(
        refusal(&minimal("-5", "7")),
        RequestError::UnsupportedVersion(-5)
    );
}

/// Swift reads the first group as integers and refuses the second, which
/// serde_json rounds to an integer. This decode refuses both (ruling
/// rr-android-s1-float-1).
#[test]
fn a_float_literal_is_never_an_integer() {
    for epoch in ["5.0", "5e0", "1e3", "1.0e2", "-0", "9007199254740991.0"]
        .into_iter()
        .chain(["4503599627370491.5", "4503599627370491.7"])
    {
        assert_eq!(
            refusal(&minimal("5", epoch)),
            format_error("installed_epoch"),
            "{epoch}"
        );
    }
    for version in ["5.0", "5e0", "1e3"] {
        assert_eq!(
            refusal(&minimal(version, "7")),
            format_error("version"),
            "{version}"
        );
    }
    let mut record = egress_record("egress-mac");
    record["not_before_unix"] = json!(1_800_000_000.0);
    assert_eq!(
        grant_refusal(Some(replace(vec![record], json!(0), json!({})))),
        format_error("grants.records[0].not_before_unix")
    );
    // Under a key the decode ignores, a float is ignored with it.
    let ignored = minimal("5", "7").replacen('{', r#"{"extra": 5.5, "#, 1);
    assert!(decode(&ignored).is_ok());
}

#[test]
fn null_reads_as_absent_where_swift_reads_it_so() {
    assert_eq!(refusal(&minimal("null", "7")), RequestError::Unversioned);
    assert_eq!(
        refusal(&minimal("5", "null")),
        RequestError::MissingInstalledEpoch
    );
    let request = v5(&format!(
        r#""existing": [], "new": [{}], "relays": null"#,
        new_json("22", "c2", None, "")
    ));
    assert_eq!(refusal(&request), RequestError::MissingRelays);
    for (field, expected) in [
        (r#""ceremony_id": "c-1""#, RequestError::MissingCeremonyId),
        (r#""existing": []"#, RequestError::MissingExisting),
    ] {
        let (key, _) = field.split_once(": ").expect("a field");
        let request = minimal("5", "7").replacen(field, &format!("{key}: null"), 1);
        assert_eq!(refusal(&request), expected, "{key}");
    }
    let request = v5(&format!(
        r#""existing": [{}], "new": null, "relays": []"#,
        good_existing()
    ));
    assert_eq!(refusal(&request), RequestError::MissingNew);
    let request = v5(&format!(
        r#""existing": [], "new": [{}], "relays": [{{"name": "r", "url": "https://r.example.com", "region": null}}]"#,
        new_json("22", "c2", None, "")
    ));
    assert_eq!(decode(&request).expect("decodes").relays[0].region, None);
    // A required key that is null inside an entry is "missing".
    let request = v5(&format!(
        r#""existing": [{{"uuid": null, "endpoint_id": "{}"}}], "new": [], "relays": []"#,
        rep("11")
    ));
    assert_eq!(refusal(&request), missing_error("existing[0].uuid"));
    // `"grants": null` is present, so not the stale-composer refusal.
    let request = format!(
        r#"{{"version": 5, "ceremony_id": "c-1", "installed_epoch": 7, "grants": null, "existing": [], "new": [{}], "relays": []}}"#,
        new_json("22", "c2", None, "")
    );
    assert_eq!(refusal(&request), missing_error("grants"));
    // A `new` entry's `uuid`, even null, is the structural refusal.
    let request = v5(&format!(
        r#""existing": [], "new": [{}], "relays": []"#,
        new_json("22", "c2", None, r#", "uuid": null"#)
    ));
    assert_eq!(
        refusal(&request),
        RequestError::NewCarriesUuid(s("unnamed"))
    );
}

#[test]
fn types_and_syntax_refuse_as_malformed() {
    let request = v5(r#""existing": [], "new": [{"endpoint_id": 5}], "relays": []"#);
    assert_eq!(refusal(&request), format_error("new[0].endpoint_id"));
    let request = v5(r#""existing": [], "new": [{}], "relays": []"#);
    assert_eq!(refusal(&request), missing_error("new[0].endpoint_id"));
    assert_eq!(refusal("[]"), format_error(""));
    assert_eq!(refusal("null"), missing_error(""));
    for broken in [
        String::new(),
        "{\"version\": 5".to_owned(),
        format!("{} trailing", minimal("5", "7")),
        "{\"version\": \"\\ud800\"}".to_owned(),
    ] {
        assert_eq!(refusal(&broken), format_error(""), "{broken:?}");
    }
    let mut not_utf8 = minimal("5", "7").into_bytes();
    not_utf8.insert(1, 0xFF);
    assert_eq!(decode_request(&not_utf8).unwrap_err(), format_error(""));
}

/// Divergences from iOS, each stricter: a key named twice (the operator's
/// ruling; owed t10/02 asks iOS to refuse too) and a trailing comma.
#[test]
fn stricter_than_swift() {
    let twice = r#"{"version": 5, "version": 6}"#;
    assert_eq!(refusal(twice), RequestError::RepeatedKey(s("version")));
    let nested = v5(&format!(
        r#""existing": [{{"uuid": "{}", "endpoint_id": "{}", "endpoint_id": "{}"}}], "new": [], "relays": []"#,
        fixture_uuid("dev-a"),
        rep("11"),
        rep("33")
    ));
    assert_eq!(
        refusal(&nested),
        RequestError::RepeatedKey(s("endpoint_id"))
    );
    let trailing = minimal("5", "7").replacen("\"relays\": []", "\"relays\": [],", 1);
    assert_eq!(refusal(&trailing), format_error(""));
}

#[test]
fn a_leading_byte_order_mark_is_skipped() {
    let mut bytes = b"\xEF\xBB\xBF".to_vec();
    bytes.extend_from_slice(minimal("5", "7").as_bytes());
    assert!(decode_request(&bytes).is_ok());
}

/// iOS reads UTF-16 in either byte order and refuses UTF-32; this decode
/// reads UTF-8 only.
#[test]
fn only_utf8_is_read() {
    let text = minimal("5", "7");
    let wide = |mark: &str, encode: &dyn Fn(char) -> Vec<u8>| -> Vec<u8> {
        mark.chars().chain(text.chars()).flat_map(encode).collect()
    };
    for mark in ["", "\u{FEFF}"] {
        for (name, bytes) in [
            ("UTF-16LE", wide(mark, &|c| (c as u16).to_le_bytes().into())),
            ("UTF-16BE", wide(mark, &|c| (c as u16).to_be_bytes().into())),
            ("UTF-32LE", wide(mark, &|c| (c as u32).to_le_bytes().into())),
            ("UTF-32BE", wide(mark, &|c| (c as u32).to_be_bytes().into())),
        ] {
            assert_eq!(
                decode_request(&bytes).unwrap_err(),
                format_error(""),
                "{name}, mark {mark:?}"
            );
        }
    }
}

/// serde_json reads the whole file, the value of an ignored key included,
/// so what it cannot read refuses there too. iOS reads all three.
#[test]
fn an_ignored_key_with_an_unreadable_value_refuses() {
    let with =
        |value: &str| minimal("5", "7").replacen('{', &format!(r#"{{"extra": {value}, "#), 1);
    let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    assert!(decode(&with(&nested(126))).is_ok());
    for value in [nested(127), "1E400".to_owned(), "\"a\u{1}b\"".to_owned()] {
        assert_eq!(refusal(&with(&value)), format_error(""), "{value:?}");
    }
}

#[test]
fn unknown_keys_outside_the_grant_block_are_ignored() {
    let request = format!(
        r#"{{"version": 5, "ceremony_id": "c-1", "installed_epoch": 7, "grants": {{"op": "none"}}, "extra": 1, "existing": [{{"uuid": "{}", "endpoint_id": "{}", "note": "x"}}], "new": [], "relays": [{{"name": "r", "url": "https://r.example.com", "roles": 3}}]}}"#,
        fixture_uuid("dev-a"),
        rep("11")
    );
    assert!(decode(&request).is_ok());
}

/// Inside one grant-block object, the first refused key in document order
/// is the one named (iOS walks its dictionary's hash order).
#[test]
fn the_first_refused_key_in_document_order_is_named() {
    let grants = r#"{"op": "none", "zeta": 1, "seq": 2}"#;
    let request = format!(
        r#"{{"version": 5, "ceremony_id": "c-1", "installed_epoch": 7, "grants": {grants}, "existing": [], "new": [{}], "relays": []}}"#,
        new_json("22", "c2", None, "")
    );
    assert_eq!(
        refusal(&request),
        RequestError::GrantsUnknownField(s("grants"), s("zeta"))
    );
}

/// A valid record of each class decodes to one the signing crates encode.
/// `a_binding_over_the_mint_ceiling_refuses_at_import` pins the refusal.
#[test]
fn every_decoded_record_is_signable() {
    let parsed = decode_value(&request_with(Some(replace(
        vec![
            admission_record("adm-mac"),
            egress_record("egress-mac"),
            signing_record("sign-mac"),
        ],
        json!(0),
        json!({}),
    ))))
    .expect("decodes");
    let Grants::Replace(block) = parsed.grants else {
        panic!("replace")
    };
    for record in &block.records {
        assert!(
            proxenos_grants::encode_binding(&record.binding).is_ok(),
            "{}",
            record.grant_id
        );
    }
}

/// A binding iOS's decode accepts but mint refuses: 64 models of 100
/// bytes pass every per-set rule, and the encoded binding is over
/// `GRANT_MAX_BINDING_BYTES` (4096). iOS shows the card and fails at sign;
/// this decode refuses at import.
#[test]
fn a_binding_over_the_mint_ceiling_refuses_at_import() {
    let models: Vec<String> = (0..64)
        .map(|i| format!("{i:02}{}", "m".repeat(98)))
        .collect();
    let grants = mutated_scope(|scope| scope["models"] = json!(models));
    assert_eq!(
        grant_refusal(grants),
        RequestError::MintRefusesGrant(s("egress-mac"), s("malformed grant"))
    );
    // A refusal iOS has, in a later record or over the whole set, is still
    // the one named.
    let mut oversized = egress_record("egress-mac");
    oversized["binding"]["provider_scopes"][0]["models"] = json!(models);
    let mut zero_uses = admission_record("adm-mac");
    zero_uses["use_count"] = json!(0);
    for (second, expected) in [
        (zero_uses, RequestError::ZeroGrantUseCount(s("adm-mac"))),
        (
            admission_record("egress-mac"),
            RequestError::DuplicateGrantId(s("egress-mac")),
        ),
    ] {
        let records = vec![oversized.clone(), second];
        assert_eq!(
            grant_refusal(Some(replace(records, json!(0), json!({})))),
            expected
        );
    }
}
