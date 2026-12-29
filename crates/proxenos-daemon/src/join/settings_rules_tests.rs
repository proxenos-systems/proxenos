// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

use prost::Message as _;
use proxenos_mesh_cert::{RelayEntry, SignedSnapshot, VerifierPolicy};

use super::super::rig::{Member, Rig, relay};
use super::*;

const PROD: &str = "https://eu1.relay.proxenos.systems/";
const OWN: &str = "https://one.relay.example.org/";
const OWN_URL: &str = "https://entitlement.example.org";
const OWN_SUFFIX: &str = "relay.example.org";

fn set(rig: &Rig, relays: &[RelayEntry]) -> AuthorizedSet {
    let bytes = rig.snapshot(&[rig.me.clone(), Member::other(1)], relays);
    AuthorizedSet::from_snapshot(
        &SignedSnapshot::decode(bytes.as_slice()).unwrap(),
        &rig.root_pub(),
        crate::join::now_unix(),
        VerifierPolicy::AllowDevSoftware,
    )
    .unwrap()
}

fn other() -> String {
    proxenos_types::hex(&Member::other(1).endpoint_id)
}

fn hint(id: &str, relay_url: &str) -> CoordinatorHint {
    CoordinatorHint {
        endpoint_id: id.into(),
        relay_url: relay_url.into(),
    }
}

fn wrote(relay_url: &str, entitlement: Option<Entitlement>) -> Settings {
    Settings {
        coordinator: Some(Coordinator {
            endpoint_id: other(),
            relay_url: relay_url.into(),
        }),
        entitlement,
    }
}

/// The approved table of cases, and each refusal by its own reason.
#[test]
fn the_settings_follow_the_signed_relays_or_are_refused_whole() {
    let rig = Rig::new();
    let prod = || relay("eu1", PROD);
    let own = || relay("own", OWN);
    let own_pair = || given_pair(OWN_URL, OWN_SUFFIX).unwrap();
    let ring = || Entitlement {
        url: "https://entitlement.proxenos.systems".into(),
        managed_suffixes: vec!["relay.proxenos.systems".into()],
    };
    let at = |url: &str| Some(hint(&other(), url));
    let me = proxenos_types::hex(&rig.me.endpoint_id);
    let stranger = proxenos_types::hex(&Member::other(7).endpoint_id);
    type Row = (
        &'static str,
        Vec<RelayEntry>,
        Option<&'static str>,
        Option<CoordinatorHint>,
        Option<Entitlement>,
        Result<Settings, &'static str>,
    );
    #[rustfmt::skip]
    let rows: Vec<Row> = vec![
        ("a built-in ring", vec![prod()], None, at(PROD), None, Ok(wrote(PROD, Some(ring())))),
        ("the ring's pair, given too", vec![prod()], None, at(PROD), Some(ring()), Ok(wrote(PROD, Some(ring())))),
        ("another pair on a built-in ring", vec![prod()], None, at(PROD), Some(own_pair()), Err("not those of the coordinator's relay")),
        ("an own relay beside the ring's", vec![prod(), own()], None, at(PROD), None, Ok(wrote(PROD, Some(ring())))),
        ("an own coordinator beside the ring's", vec![prod(), own()], None, at(OWN), None, Err("another selected relay is")),
        ("the same, the ring's not selected", vec![prod(), own()], Some("own"), at(OWN), None, Ok(wrote(OWN, None))),
        ("an own relay and its pair", vec![own()], None, at(OWN), Some(own_pair()), Ok(wrote(OWN, Some(own_pair())))),
        ("an own relay, no pair", vec![own()], None, at(OWN), None, Ok(wrote(OWN, None))),
        ("a pair for another suffix", vec![own()], None, at(OWN), Some(ring()), Err("not under the suffix given")),
        ("no relay at all", vec![], None, None, None, Ok(Settings::default())),
        ("no relay, a coordinator", vec![], None, at(OWN), None, Err("the snapshot signs no relay")),
        ("no relay, a pair", vec![], None, None, Some(own_pair()), Err("uses no relay")),
        ("none selected", vec![prod()], Some("none"), None, None, Ok(Settings::default())),
        ("none selected, a coordinator", vec![prod()], Some("none"), at(PROD), None, Err("not selected")),
        ("no coordinator", vec![prod()], None, None, None, Err("no coordinator was given")),
        ("an id that is none", vec![prod()], None, Some(hint(&other()[1..], PROD)), None, Err("not 64 hex")),
        ("this machine", vec![prod()], None, Some(hint(&me, PROD)), None, Err("is this machine")),
        ("no member", vec![prod()], None, Some(hint(&stranger, PROD)), None, Err("not a member")),
        ("an unsigned relay", vec![prod()], None, at(OWN), None, Err("not one the snapshot signs")),
        ("a deselected relay", vec![prod(), own()], Some("own"), at(PROD), None, Err("not selected")),
    ];
    for (what, relays, selection, hint, given, want) in rows {
        let selection = selection.map(|name| vec![name.to_string()]);
        let got = resolve(
            &set(&rig, &relays),
            hint.as_ref(),
            selection.as_deref(),
            given.as_ref(),
            &rig.me.endpoint_id,
        );
        match (want, got) {
            (Ok(want), got) => assert_eq!(got, Ok(want), "{what}"),
            (Err(words), Err(e)) => assert!(e.contains(words), "{what}: {e}"),
            (Err(_), Ok(got)) => panic!("{what} was accepted: {got:?}"),
        }
    }
}

/// The address written is the signed list's own, not the phone's spelling of it.
#[test]
fn the_relay_address_is_the_signed_one() {
    let rig = Rig::new();
    let set = set(&rig, &[relay("eu1", PROD)]);
    let spelled = hint(
        &other().to_uppercase(),
        "https://EU1.relay.proxenos.systems:443",
    );
    let got = resolve(&set, Some(&spelled), None, None, &rig.me.endpoint_id).unwrap();
    assert_eq!(got.coordinator, wrote(PROD, None).coordinator);
}

/// The pair decides where the root's public key goes: an https origin and a host
/// name, nothing else.
#[test]
fn a_given_pair_is_an_https_origin_and_a_host_name() {
    for url in [
        OWN_URL,
        "https://entitlement.example.org/",
        "https://ENTITLEMENT.example.org:443",
    ] {
        assert_eq!(given_pair(url, OWN_SUFFIX).unwrap().url, OWN_URL, "{url}");
    }
    let port = given_pair("https://entitlement.example.org:8443", OWN_SUFFIX).unwrap();
    assert_eq!(port.url, "https://entitlement.example.org:8443");
    for url in [
        "http://entitlement.example.org",
        "https://user@entitlement.example.org",
        "https://:secret@entitlement.example.org",
        "https://entitlement.example.org/path",
        "https://entitlement.example.org/?q",
        "https://entitlement.example.org/#f",
        "entitlement.example.org",
        "",
    ] {
        let e = given_pair(url, OWN_SUFFIX).expect_err(url);
        assert!(!format!("{e:#}").contains("secret"), "{e:#}");
    }
    for suffix in [
        "",
        ".relay.example.org",
        "relay.example.org.",
        "relay..example.org",
        "relay.example.org/x",
        "Relay.example.org",
        "a b",
    ] {
        given_pair(OWN_URL, suffix).expect_err(suffix);
    }
}
