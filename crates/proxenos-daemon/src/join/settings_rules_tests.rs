// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

use prost::Message as _;
use proxenos_mesh_cert::{RelayEntry, SignedSnapshot, VerifierPolicy};

use super::super::rig::{Member, Rig, relay};
use super::*;
use crate::join::config_lines;

const PROD: &str = "https://eu1.relay.proxenos.systems/";
const BETA: &str = "https://usw1-1.relay.beta.proxenos.systems/";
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

/// The two built-in rings' pairs, spelled out here on purpose.
fn production_ring() -> Entitlement {
    Entitlement {
        url: "https://entitlement.proxenos.systems".into(),
        managed_suffixes: vec!["relay.proxenos.systems".into()],
    }
}

fn beta_ring() -> Entitlement {
    Entitlement {
        url: "https://entitlement.beta.proxenos.systems".into(),
        managed_suffixes: vec!["relay.beta.proxenos.systems".into()],
    }
}

fn other() -> String {
    proxenos_types::hex(&Member::other(1).endpoint_id)
}

/// The daemon's settings with `pair` in force.
fn in_force(pair: &Entitlement) -> crate::entitlement::Settings {
    crate::entitlement::Settings {
        url: pair.url.clone(),
        managed_suffixes: pair.managed_suffixes.clone(),
        ..crate::entitlement::Settings::resolve(None)
    }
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
    let beta = || relay("usw1-1", BETA);
    let own = || relay("own", OWN);
    let own_pair = || given_pair(OWN_URL, OWN_SUFFIX).unwrap();
    let ring = production_ring;
    let at = |url: &str| Some(hint(&other(), url));
    let me = proxenos_types::hex(&rig.me.endpoint_id);
    let stranger = proxenos_types::hex(&Member::other(7).endpoint_id);
    const BOTH_RINGS: &str = "uses managed beta relays and managed production relays";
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
        ("the beta ring", vec![beta()], None, at(BETA), None, Ok(wrote(BETA, Some(beta_ring())))),
        ("the beta ring's pair, given too", vec![beta()], None, at(BETA), Some(beta_ring()), Ok(wrote(BETA, Some(beta_ring())))),
        ("production's pair on the beta ring", vec![beta()], None, at(BETA), Some(ring()), Err("not those of the coordinator's relay")),
        ("the beta ring's pair on production", vec![prod()], None, at(PROD), Some(beta_ring()), Err("not those of the coordinator's relay")),
        ("an own relay beside the beta ring's", vec![beta(), own()], None, at(BETA), None, Ok(wrote(BETA, Some(beta_ring())))),
        ("an own coordinator beside the beta ring's", vec![beta(), own()], None, at(OWN), None, Err("another selected relay is")),
        ("both rings, the coordinator on production", vec![prod(), beta()], None, at(PROD), None, Err(BOTH_RINGS)),
        ("both rings, the coordinator on beta", vec![prod(), beta()], None, at(BETA), None, Err(BOTH_RINGS)),
        ("both rings in the other order", vec![beta(), prod()], None, at(PROD), None, Err(BOTH_RINGS)),
        ("both rings and their coordinator's pair", vec![prod(), beta()], None, at(BETA), Some(beta_ring()), Err(BOTH_RINGS)),
        ("both rings, an own coordinator", vec![prod(), beta(), own()], None, at(OWN), None, Err(BOTH_RINGS)),
        ("both rings, no coordinator", vec![prod(), beta()], None, None, None, Err(BOTH_RINGS)),
        ("both rings, an id that is none", vec![prod(), beta()], None, Some(hint(&other()[1..], PROD)), None, Err(BOTH_RINGS)),
        ("both rings, no member", vec![prod(), beta()], None, Some(hint(&stranger, PROD)), None, Err(BOTH_RINGS)),
        ("both rings, an unsigned relay", vec![prod(), beta()], None, at(OWN), None, Err(BOTH_RINGS)),
        ("both rings, this machine", vec![prod(), beta()], None, Some(hint(&me, PROD)), None, Err("is this machine")),
        ("both rings, production alone selected", vec![prod(), beta()], Some("eu1"), at(PROD), None, Ok(wrote(PROD, Some(ring())))),
        ("both rings, beta alone selected", vec![prod(), beta()], Some("usw1-1"), at(BETA), None, Ok(wrote(BETA, Some(beta_ring())))),
        ("an own relay and its pair", vec![own()], None, at(OWN), Some(own_pair()), Ok(wrote(OWN, Some(own_pair())))),
        ("an own relay, no pair", vec![own()], None, at(OWN), None, Ok(wrote(OWN, None))),
        ("a pair for another suffix", vec![own()], None, at(OWN), Some(ring()), Err("not under the suffix given")),
        ("no relay at all", vec![], None, None, None, Ok(Settings::default())),
        ("no relay, a coordinator", vec![], None, at(OWN), None, Err("the snapshot signs no relay")),
        ("no relay, a pair", vec![], None, None, Some(own_pair()), Err("uses no relay")),
        ("none selected, a pair", vec![prod()], Some("none"), None, Some(own_pair()), Err("relay_selection names none")),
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

/// No pair is right for both rings, and a daemon with no settings asks for production's
/// vouchers alone.
#[test]
fn neither_built_in_suffix_covers_a_relay_of_the_other_ring() {
    let [production, beta] = crate::entitlement::built_in_pairs();
    assert_eq!(production, production_ring());
    assert_eq!(beta, beta_ring());
    for (url, ring, other) in [(PROD, &production, &beta), (BETA, &beta, &production)] {
        assert!(covers(ring, url), "{url}");
        assert!(!covers(other, url), "{url}");
    }
    let default = crate::entitlement::Settings::resolve(None);
    assert_eq!(default.url, production.url);
    assert_eq!(default.managed_suffixes, production.managed_suffixes);
}

/// Every reason for writing no settings, each as [`resolve`] gives it, against what the
/// join then says of the pair given. That hangs on the pair and on the relays in use: a
/// pair that cannot be right for them is never shown as one to set by hand.
#[test]
fn an_unsaved_pair_is_judged_by_the_relays_in_use_whatever_the_reason() {
    use UnsavedPair::{
        CoversNone, MayBeNeeded, NoRelay, NotCoordinators, NotNeeded, NotSelected, OnlyOne, Printed,
    };
    const TWO: &str = "https://two.relay.example.net/";
    let rig = Rig::new();
    let prod = || relay("eu1", PROD);
    let own = || relay("own", OWN);
    let own_pair = || given_pair(OWN_URL, OWN_SUFFIX).unwrap();
    let mistyped = || given_pair(OWN_URL, "realy.example.org").unwrap();
    let beta = || relay("usw1-1", BETA);
    let ring = production_ring;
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
        ("uses no relay", vec![], None, None, own_pair(), NoRelay),
        ("uses no relay", vec![own()], Some("none"), None, own_pair(), NotSelected),
        ("uses no relay", vec![own()], Some("none"), None, mistyped(), NoRelay),
        ("the snapshot signs no relay", vec![], None, at(OWN), own_pair(), NoRelay),
        ("the snapshot signs no relay", vec![], None, at(PROD), ring(), NoRelay),
        (NO_COORDINATOR, vec![own()], None, None, own_pair(), MayBeNeeded),
        (NO_COORDINATOR, vec![own()], None, None, mistyped(), CoversNone),
        (NO_COORDINATOR, vec![prod()], None, None, own_pair(), CoversNone),
        (NO_COORDINATOR, vec![prod()], None, None, ring(), NotNeeded),
        (NO_COORDINATOR, vec![prod(), own()], None, None, own_pair(), OnlyOne),
        (NO_COORDINATOR, vec![prod(), own()], None, None, ring(), NotNeeded),
        (NO_COORDINATOR, vec![prod(), own()], Some("own"), None, own_pair(), MayBeNeeded),
        (NO_COORDINATOR, vec![prod(), own()], Some("own"), None, ring(), NotSelected),
        (NO_COORDINATOR, vec![prod(), own()], Some("eu1"), None, own_pair(), NotSelected),
        (NO_COORDINATOR, vec![prod(), own()], Some("eu1"), None, mistyped(), CoversNone),
        // Without settings the daemon uses production's pair, so the beta one has to be set.
        (NO_COORDINATOR, vec![beta()], None, None, beta_ring(), Printed),
        (NO_COORDINATOR, vec![beta(), own()], None, None, beta_ring(), Printed),
        (NO_COORDINATOR, vec![beta()], None, None, own_pair(), CoversNone),
        (NO_COORDINATOR, vec![beta()], None, None, ring(), CoversNone),
        (NO_COORDINATOR, vec![beta(), own()], None, None, own_pair(), OnlyOne),
        (BOTH_RINGS, vec![prod(), beta()], None, None, beta_ring(), OnlyOne),
        (BOTH_RINGS, vec![prod(), beta()], None, None, ring(), OnlyOne),
        (THIS_MACHINE, vec![beta()], None, me(BETA), beta_ring(), Printed),
        ("not 64 hex", vec![own()], None, Some(hint("7", OWN)), own_pair(), MayBeNeeded),
        ("not 64 hex", vec![own()], None, Some(hint("7", OWN)), mistyped(), CoversNone),
        (THIS_MACHINE, vec![own()], None, me(OWN), own_pair(), MayBeNeeded),
        (THIS_MACHINE, vec![own()], None, me(OWN), mistyped(), CoversNone),
        (THIS_MACHINE, vec![prod()], None, me(PROD), own_pair(), CoversNone),
        (THIS_MACHINE, vec![prod()], None, me(PROD), ring(), NotNeeded),
        (THIS_MACHINE, vec![prod(), own()], None, me(OWN), own_pair(), OnlyOne),
        (THIS_MACHINE, vec![prod(), own()], Some("own"), me(OWN), own_pair(), MayBeNeeded),
        // No pair is saved there, so the relay that the block names is not the cause.
        (THIS_MACHINE, vec![own(), relay("two", TWO)], None, me(TWO), own_pair(), MayBeNeeded),
        (THIS_MACHINE, vec![prod(), own()], Some("own"), me(OWN), ring(), NotSelected),
        ("not a member", vec![own()], None, Some(hint(&stranger, OWN)), own_pair(), MayBeNeeded),
        ("not a member", vec![prod()], None, Some(hint(&stranger, PROD)), ring(), NotNeeded),
        ("not one the snapshot signs", vec![own()], None, at(PROD), own_pair(), MayBeNeeded),
        ("not one the snapshot signs", vec![prod()], None, at(OWN), own_pair(), CoversNone),
        ("not selected", vec![prod(), own()], Some("own"), at(PROD), own_pair(), MayBeNeeded),
        ("not selected", vec![prod(), own()], Some("own"), at(PROD), ring(), NotSelected),
        ("not those of the coordinator's relay", vec![prod()], None, at(PROD), own_pair(), CoversNone),
        ("not those of the coordinator's relay", vec![prod(), own()], None, at(PROD), own_pair(), OnlyOne),
        ("another selected relay is", vec![prod(), own()], None, at(OWN), own_pair(), OnlyOne),
        ("another selected relay is", vec![prod(), own()], None, at(OWN), ring(), NotNeeded),
        ("another selected relay is", vec![prod(), own()], None, at(OWN), mistyped(), CoversNone),
        ("not under the suffix given", vec![own()], None, at(OWN), mistyped(), CoversNone),
        ("not under the suffix given", vec![own()], None, at(OWN), ring(), CoversNone),
        ("not under the suffix given", vec![prod(), own()], Some("own"), at(OWN), ring(), NotSelected),
        // The pair is right for the other relay in use; a machine has only one pair.
        ("not under the suffix given", vec![own(), relay("two", TWO)], None, at(TWO), own_pair(), NotCoordinators),
        ("not a member", vec![own(), relay("two", TWO)], None, Some(hint(&stranger, TWO)), own_pair(), NotCoordinators),
        (NO_COORDINATOR, vec![own(), relay("two", TWO)], None, None, own_pair(), MayBeNeeded),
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
        let got = unsaved_pair(
            &set,
            selection,
            hint.as_ref(),
            &given,
            &in_force(&ring()),
            me,
        );
        if got != want {
            wrong.push(format!("{row}: {got:?}, not {want:?}"));
        }
        for text in [
            config_lines::refused(
                &reason,
                config,
                config_lines::Typed::Table,
                both_rings_in_use(&set, selection),
                Some(got),
                config_lines::TypedPair::NoTable,
            ),
            config_lines::refused_beside(
                &reason,
                config,
                config,
                Some(got),
                config_lines::TypedPair::NoTable,
            ),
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

/// One rule for both rings. A pair of Proxenos's own needs no setting while the daemon
/// uses it already. The join prints the pair of the one ring in use, if the pair in
/// force covers no relay in use: it never asks a person to replace a pair that works.
#[test]
fn a_rings_pair_is_printed_only_where_the_pair_in_force_covers_no_relay_in_use() {
    use UnsavedPair::{NotNeeded, OnlyOne, Printed};
    let rig = Rig::new();
    let own_pair = given_pair(OWN_URL, OWN_SUFFIX).unwrap();
    let (production, beta) = (production_ring(), beta_ring());
    let at = |url: &str, ring: &Entitlement| Entitlement {
        url: url.into(),
        ..ring.clone()
    };
    // A suffix that was typed alone has the default address, an address the default suffix.
    let beta_alone = at(&production.url, &beta);
    let own_alone = at(OWN_URL, &production);
    let with_slash = at("https://entitlement.beta.proxenos.systems/", &beta);
    // The host name of one relay as the suffix: one pair serves the ring's other relay too.
    const PROD_2: &str = "https://eu2.relay.proxenos.systems/";
    const BETA_2: &str = "https://usw1-2.relay.beta.proxenos.systems/";
    let of_one = |host: &str, ring: &Entitlement| Entitlement {
        managed_suffixes: vec![host.into()],
        ..ring.clone()
    };
    let eu1 = of_one("eu1.relay.proxenos.systems", &production);
    let eu2 = of_one("eu2.relay.proxenos.systems", &production);
    let usw1_1 = of_one("usw1-1.relay.beta.proxenos.systems", &beta);
    let config = std::path::Path::new("/state/config.toml");
    // The relays in use, the pair given, the pair in force, the answer, the pair printed.
    type Row<'a> = (
        &'a [&'a str],
        &'a Entitlement,
        &'a Entitlement,
        UnsavedPair,
        Option<&'a Entitlement>,
    );
    #[rustfmt::skip]
    let rows: [Row; 21] = [
        (&[PROD], &production, &production, NotNeeded, None),
        (&[PROD], &production, &own_pair, Printed, Some(&production)),
        (&[PROD], &production, &beta, Printed, Some(&production)),
        (&[BETA], &beta, &beta, NotNeeded, None),
        (&[BETA], &beta, &own_pair, Printed, Some(&beta)),
        (&[BETA], &beta, &production, Printed, Some(&beta)),
        // A ring's suffix with another service's address gets no voucher that its relay takes.
        (&[BETA], &beta, &beta_alone, Printed, Some(&beta)),
        (&[PROD], &production, &own_alone, Printed, Some(&production)),
        (&[PROD, BETA], &beta, &beta_alone, OnlyOne, None),
        (&[BETA], &beta, &with_slash, NotNeeded, None),
        // The own relay has its vouchers, and they stay.
        (&[BETA, OWN], &beta, &own_pair, OnlyOne, None),
        (&[PROD, OWN], &production, &own_pair, OnlyOne, None),
        // No one pair is right for both rings.
        (&[PROD, BETA], &beta, &own_pair, OnlyOne, None),
        (&[PROD, BETA], &production, &beta, OnlyOne, None),
        (&[PROD, PROD_2], &eu1, &production, NotNeeded, None),
        (&[PROD, PROD_2], &eu1, &eu2, NotNeeded, None),
        (&[PROD, PROD_2, OWN], &eu1, &production, NotNeeded, None),
        (&[PROD, PROD_2, OWN], &eu1, &own_pair, OnlyOne, None),
        (&[BETA, BETA_2], &usw1_1, &production, Printed, Some(&beta)),
        (&[BETA, BETA_2, OWN], &usw1_1, &production, Printed, Some(&beta)),
        (&[PROD, PROD_2, BETA], &eu1, &production, OnlyOne, None),
    ];
    for (urls, given, used, want, want_printed) in rows {
        let row = format!("{urls:?}, {} given, {} in force", given.url, used.url);
        let named = urls.iter().enumerate();
        let relays: Vec<RelayEntry> = named.map(|(i, url)| relay(&format!("r{i}"), url)).collect();
        let set = set(&rig, &relays);
        let used = in_force(used);
        let got = unsaved_pair(&set, None, None, given, &used, &rig.me.endpoint_id);
        assert_eq!(got, want, "{row}");
        let printed = ring_pair_to_set(&set, None, &used);
        assert_eq!(printed.as_ref(), want_printed, "{row}");
        let words = match want {
            NotNeeded => "need no entitlement address",
            Printed => "are not saved.\n",
            _ => "only one entitlement address at a time",
        };
        let text = config_lines::pair_not_saved("", got, config, config_lines::TypedPair::NoTable);
        assert!(text.contains(words), "{row}: {text}");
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
