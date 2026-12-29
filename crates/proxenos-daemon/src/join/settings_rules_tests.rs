// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

use prost::Message as _;
use proxenos_mesh_cert::{RelayEntry, SignedSnapshot, VerifierPolicy};

use super::super::rig::{Member, Rig, relay};
use super::*;
use crate::join::config_lines;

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

/// Every reason for writing no settings, each as [`resolve`] gives it, against what the
/// join then says of the pair given. That hangs on the pair and on the relays in use: a
/// pair that cannot be right for them is never shown as one to set by hand.
#[test]
fn an_unsaved_pair_is_judged_by_the_relays_in_use_whatever_the_reason() {
    use UnsavedPair::{CoversNone, MayBeNeeded, NotNeeded, OnlyOne};
    const TWO: &str = "https://two.relay.example.net/";
    let rig = Rig::new();
    let prod = || relay("eu1", PROD);
    let own = || relay("own", OWN);
    let own_pair = || given_pair(OWN_URL, OWN_SUFFIX).unwrap();
    let mistyped = || given_pair(OWN_URL, "realy.example.org").unwrap();
    let ring = crate::entitlement::built_in_pair;
    let at = |url: &str| Some(hint(&other(), url));
    let me = |url: &str| Some(hint(&proxenos_types::hex(&rig.me.endpoint_id), url));
    let stranger = proxenos_types::hex(&Member::other(7).endpoint_id);
    type Row = (
        &'static str,
        Vec<RelayEntry>,
        Option<&'static str>,
        Option<CoordinatorHint>,
        Entitlement,
        UnsavedPair,
    );
    #[rustfmt::skip]
    let rows: Vec<Row> = vec![
        ("uses no relay", vec![], None, None, own_pair(), CoversNone),
        ("uses no relay", vec![own()], Some("none"), None, own_pair(), CoversNone),
        ("the snapshot signs no relay", vec![], None, at(OWN), own_pair(), CoversNone),
        ("the snapshot signs no relay", vec![], None, at(PROD), ring(), CoversNone),
        (NO_COORDINATOR, vec![own()], None, None, own_pair(), MayBeNeeded),
        (NO_COORDINATOR, vec![own()], None, None, mistyped(), CoversNone),
        (NO_COORDINATOR, vec![prod()], None, None, own_pair(), CoversNone),
        (NO_COORDINATOR, vec![prod()], None, None, ring(), NotNeeded),
        (NO_COORDINATOR, vec![prod(), own()], None, None, own_pair(), OnlyOne),
        (NO_COORDINATOR, vec![prod(), own()], None, None, ring(), NotNeeded),
        (NO_COORDINATOR, vec![prod(), own()], Some("own"), None, own_pair(), MayBeNeeded),
        (NO_COORDINATOR, vec![prod(), own()], Some("own"), None, ring(), CoversNone),
        (NO_COORDINATOR, vec![prod(), own()], Some("eu1"), None, own_pair(), CoversNone),
        ("not 64 hex", vec![own()], None, Some(hint("7", OWN)), own_pair(), MayBeNeeded),
        ("not 64 hex", vec![own()], None, Some(hint("7", OWN)), mistyped(), CoversNone),
        (THIS_MACHINE, vec![own()], None, me(OWN), own_pair(), MayBeNeeded),
        (THIS_MACHINE, vec![own()], None, me(OWN), mistyped(), CoversNone),
        (THIS_MACHINE, vec![prod()], None, me(PROD), own_pair(), CoversNone),
        (THIS_MACHINE, vec![prod()], None, me(PROD), ring(), NotNeeded),
        (THIS_MACHINE, vec![prod(), own()], None, me(OWN), own_pair(), OnlyOne),
        (THIS_MACHINE, vec![prod(), own()], Some("own"), me(OWN), own_pair(), MayBeNeeded),
        (THIS_MACHINE, vec![prod(), own()], Some("own"), me(OWN), ring(), CoversNone),
        ("not a member", vec![own()], None, Some(hint(&stranger, OWN)), own_pair(), MayBeNeeded),
        ("not a member", vec![prod()], None, Some(hint(&stranger, PROD)), ring(), NotNeeded),
        ("not one the snapshot signs", vec![own()], None, at(PROD), own_pair(), MayBeNeeded),
        ("not one the snapshot signs", vec![prod()], None, at(OWN), own_pair(), CoversNone),
        ("not selected", vec![prod(), own()], Some("own"), at(PROD), own_pair(), MayBeNeeded),
        ("not selected", vec![prod(), own()], Some("own"), at(PROD), ring(), CoversNone),
        ("not those of the coordinator's relay", vec![prod()], None, at(PROD), own_pair(), CoversNone),
        ("not those of the coordinator's relay", vec![prod(), own()], None, at(PROD), own_pair(), OnlyOne),
        ("another selected relay is", vec![prod(), own()], None, at(OWN), own_pair(), OnlyOne),
        ("another selected relay is", vec![prod(), own()], None, at(OWN), ring(), NotNeeded),
        ("another selected relay is", vec![prod(), own()], None, at(OWN), mistyped(), CoversNone),
        ("not under the suffix given", vec![own()], None, at(OWN), mistyped(), CoversNone),
        ("not under the suffix given", vec![own()], None, at(OWN), ring(), CoversNone),
        ("not under the suffix given", vec![prod(), own()], Some("own"), at(OWN), ring(), CoversNone),
        // The pair is right for the other relay in use; a machine has only one pair.
        ("not under the suffix given", vec![own(), relay("two", TWO)], None, at(TWO), own_pair(), MayBeNeeded),
    ];
    let config = std::path::Path::new("/state/config.toml");
    let mut wrong = Vec::new();
    for (words, relays, selection, hint, given, want) in rows {
        let set = set(&rig, &relays);
        let selection = selection.map(|name| vec![name.to_string()]);
        let selection = selection.as_deref();
        let me = &rig.me.endpoint_id;
        let reason = resolve(&set, hint.as_ref(), selection, Some(&given), me)
            .expect_err("settings for a row without any");
        assert!(reason.contains(words), "{words}: {reason}");
        let row = format!("{words}, {} relays, {selection:?}, {given:?}", relays.len());
        let got = unsaved_pair(&set, selection, &given);
        if got != want {
            wrong.push(format!("{row}: {got:?}, not {want:?}"));
        }
        for text in [
            config_lines::refused(&reason, config, true, Some(got)),
            config_lines::refused_beside(&reason, config, config, Some(got)),
        ] {
            assert!(text.contains("given are not saved"), "{row}: {text}");
            assert_eq!(
                text.contains("set them under [mesh.entitlement]"),
                got == MayBeNeeded,
                "{row}: {text}"
            );
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
