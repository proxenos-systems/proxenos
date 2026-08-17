// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The partial order's soundness property, plus the two counterexamples that
//! motivated its exact shape.
//!
//! The load-bearing direction is one-way: the order may REFUSE a narrowing
//! (annoying), but it must never ADMIT a widening (an attenuation that grows
//! authority, which is the whole thing the mint gate exists to prevent).

use proptest::prelude::*;
use proxenos_grants::binding::{SIGN_KIND_SSHSIG, SIGN_KIND_USERAUTH, SshAdmissionBindingV1};
use proxenos_grants::{Binding, SshSigningBindingV1};

use crate::fixtures::*;

/// Bumped from proptest's 256 default for better lattice coverage on PR runs.
/// Override via `PROPTEST_CASES=N`.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// A small fixed alphabet — the coverage that matters is the shape of the
/// subset relation, not the variety of the strings.
const DIALERS: &[&str] = &["a", "b", "c"];
const USERS: &[&str] = &["root", "git", "deploy"];

fn subset_of(alphabet: &'static [&'static str]) -> impl Strategy<Value = Vec<String>> {
    proptest::collection::vec(0..alphabet.len(), 0..=alphabet.len()).prop_map(move |idxs| {
        let mut v: Vec<String> = idxs.into_iter().map(|i| alphabet[i].to_owned()).collect();
        v.sort();
        v.dedup();
        v
    })
}

/// Every admission operation the alphabet can express.
fn all_admission_ops() -> Vec<(String, String)> {
    DIALERS
        .iter()
        .map(|d| ((*d).to_owned(), "ssh".to_owned()))
        .collect()
}

fn admission(dialers: Vec<String>) -> Option<Binding> {
    if dialers.is_empty() {
        return None;
    }
    Some(Binding::SshAdmissionV1(SshAdmissionBindingV1 {
        dialer_device_uuids: dialers,
        target_services: vec!["ssh".into()],
    }))
}

fn admission_covers(b: &Binding, dialer: &str, service: &str) -> bool {
    match b {
        Binding::SshAdmissionV1(a) => {
            a.dialer_device_uuids.iter().any(|d| d == dialer)
                && a.target_services.iter().any(|s| s == service)
        }
        _ => false,
    }
}

proptest! {
    #![proptest_config(cfg())]

    /// THE property: `child ≤ parent` must imply that every operation the child
    /// authorizes, the parent authorizes too. A counterexample here is an
    /// attenuation that widened.
    #[test]
    fn admission_order_implies_coverage_containment(
        c in subset_of(DIALERS),
        p in subset_of(DIALERS),
    ) {
        let (Some(child), Some(parent)) = (admission(c), admission(p)) else {
            return Ok(());
        };
        if child.is_at_most_as_permissive_as(&parent) {
            for (dialer, service) in all_admission_ops() {
                if admission_covers(&child, &dialer, &service) {
                    prop_assert!(
                        admission_covers(&parent, &dialer, &service),
                        "child ≤ parent but child covers ({dialer}, {service}) and parent does not"
                    );
                }
            }
        }
    }

    /// Reflexivity — a grant is always a legal narrowing of itself, or the mint
    /// gate would refuse a re-issue of the same authorization.
    #[test]
    fn admission_order_is_reflexive(c in subset_of(DIALERS)) {
        if let Some(b) = admission(c) {
            prop_assert!(b.is_at_most_as_permissive_as(&b));
        }
    }

    /// The same containment property across the signing class's user dimension,
    /// including the wildcard bit.
    #[test]
    fn signing_user_dimension_order_implies_containment(
        c_any in any::<bool>(),
        c_users in subset_of(USERS),
        p_any in any::<bool>(),
        p_users in subset_of(USERS),
    ) {
        // The encoding forbids "neither" and "both"; skip inexpressible pairs.
        if c_any != c_users.is_empty() || p_any != p_users.is_empty() {
            return Ok(());
        }
        let child = signing(c_any, c_users);
        let parent = signing(p_any, p_users);
        if child.is_at_most_as_permissive_as(&parent) {
            for u in USERS {
                if signing_covers_user(&child, u) {
                    prop_assert!(
                        signing_covers_user(&parent, u),
                        "child ≤ parent but child covers user {u} and parent does not"
                    );
                }
            }
        }
    }
}

fn signing(any_user: bool, users: Vec<String>) -> Binding {
    Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user,
        users,
        any_destination: true,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    })
}

fn signing_covers_user(b: &Binding, user: &str) -> bool {
    match b {
        Binding::SshSigningV1(s) => s.any_user || s.users.iter().any(|u| u == user),
        _ => false,
    }
}

#[test]
fn the_requester_dimension_is_plain_subset_not_a_wildcard() {
    // The counterexample that decided this. Bucketing `requester_device_uuids`
    // as an "empty means any" dimension would make BOTH rules pass:
    //   allow_self:  !false || true      => true
    //   requesters:  parent empty        => true (under a wildcard reading)
    // …while the child authorizes a peer the parent never named. That is an
    // attenuation that WIDENS — precisely what the mint gate exists to refuse.
    let child = Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: false,
        requester_device_uuids: vec![PEER.into()],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: true,
        users: vec![],
        any_destination: true,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    });
    let parent = Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: true,
        users: vec![],
        any_destination: true,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    });
    assert!(
        !child.is_at_most_as_permissive_as(&parent),
        "a child naming a peer the parent never named must not be ≤ it"
    );
}

#[test]
fn dropping_a_kind_is_a_legal_narrowing() {
    // The parent carries CONCRETE (non-wildcard) values on every kind-scoped
    // dimension, so a child that drops a kind has forced-empty dimensions
    // sitting under non-empty parent ones. That is the boundary this test
    // exists to cross: under an "empty means any" encoding it reads as a
    // widening and the narrowing would be REFUSED, making the cheapest
    // attenuation illegal and pushing operators toward broad, long-lived
    // grants. Under affirmative wildcard bits, empty is bottom and the
    // narrowing is legal — with no special case in the order.
    let parent = Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: sorted(&[SIGN_KIND_USERAUTH, SIGN_KIND_SSHSIG]),
        any_user: false,
        users: vec!["git".into()],
        any_destination: false,
        dest_hostkey_fingerprints: vec![HOST_FP.into()],
        allow_unbound_destination: false,
        sshsig_namespaces: vec!["git".into()],
    });
    let userauth_only = signing_binding_userauth(&["git"], &[HOST_FP]);
    let sshsig_only = signing_binding_sshsig(&["git"]);

    assert!(
        userauth_only.is_at_most_as_permissive_as(&parent),
        "dropping sshsig must be a legal narrowing"
    );
    assert!(
        sshsig_only.is_at_most_as_permissive_as(&parent),
        "dropping userauth must be a legal narrowing"
    );
    // …and each is genuinely narrower, not equal.
    assert!(!parent.is_at_most_as_permissive_as(&userauth_only));
    assert!(!parent.is_at_most_as_permissive_as(&sshsig_only));
}

#[test]
fn cross_class_bindings_are_never_comparable() {
    let admission = admission_binding(&[PEER]);
    let signing = signing_binding_sshsig(&["git"]);
    assert!(!admission.is_at_most_as_permissive_as(&signing));
    assert!(!signing.is_at_most_as_permissive_as(&admission));
}

#[test]
fn unbound_destination_is_not_implied_by_any_destination() {
    // "any host" and "a host I cannot identify" are different authorizations,
    // so a child permitting unbound requests is NOT under a parent that merely
    // permits any identified host.
    let child = Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: true,
        users: vec![],
        any_destination: true,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: true,
        sshsig_namespaces: vec![],
    });
    let parent = Binding::SshSigningV1(SshSigningBindingV1 {
        allow_unbound_destination: false,
        ..match child.clone() {
            Binding::SshSigningV1(s) => s,
            _ => unreachable!(),
        }
    });
    assert!(!child.is_at_most_as_permissive_as(&parent));
    assert!(parent.is_at_most_as_permissive_as(&child));
}

#[test]
fn an_endpoint_scoped_provider_is_under_an_endpoint_agnostic_one() {
    // This test previously never SET an endpoint host on either side, so it
    // could not observe the property it names: deleting the endpoint clause
    // from both the order and the coverage predicate left it green. It now
    // pins a concrete host on the child, which is the only shape that crosses
    // the boundary.
    let narrow = egress_binding_scoped("openai_compatible", Some("api.groq.com"), &["m"], &["mid"]);
    let broad = egress_binding_scoped("openai_compatible", None, &[], &[]);
    assert!(narrow.is_at_most_as_permissive_as(&broad));
    assert!(!broad.is_at_most_as_permissive_as(&narrow));

    // A DIFFERENT host is not a narrowing — it is a sideways move, and the
    // order must refuse it in both directions.
    let other = egress_binding_scoped(
        "openai_compatible",
        Some("api.together.xyz"),
        &["m"],
        &["mid"],
    );
    assert!(!narrow.is_at_most_as_permissive_as(&other));
    assert!(!other.is_at_most_as_permissive_as(&narrow));
}

#[test]
fn clearing_an_endpoint_host_is_inexpressible_not_a_silent_widening() {
    // The defect a multi-model review caught, pinned where it actually lives.
    //
    // Under the old encoding an empty endpoint_host MEANT "any endpoint", so an
    // untrusted composer could widen a grant from one aggregator to every
    // aggregator by DELETING a field — which renders on an approval diff as a
    // removal, i.e. as narrowing, while the signature covers the widened form.
    //
    // The property is enforced by VALIDATION, not by the partial order: the
    // cleared form no longer decodes at all. An earlier version of this test
    // asserted against the order instead and was inert — reverting the order to
    // the emptiness rule left it green, because with the bit present an empty
    // host still correlates with any_endpoint_host.
    let pinned = egress_binding_scoped("openai_compatible", Some("api.groq.com"), &[], &[]);
    let anyhost = egress_binding_scoped("openai_compatible", None, &[], &[]);
    assert!(
        pinned.is_at_most_as_permissive_as(&anyhost),
        "pinning narrows"
    );
    assert!(
        !anyhost.is_at_most_as_permissive_as(&pinned),
        "widening to any endpoint must never pass the mint gate"
    );

    // The composer's deletion attack, byte-for-byte: take the pinned scope and
    // clear only the host, exactly as clearing a field on the wire would.
    let mut cleared = match pinned.clone() {
        Binding::InferenceEgressV1(b) => b,
        _ => unreachable!(),
    };
    cleared.provider_scopes[0].endpoint_host = String::new();
    let bytes = prost::Message::encode_to_vec(&cleared);
    assert_eq!(
        proxenos_grants::decode_binding(
            profile(proxenos_grants::GrantClass::InferenceEgress),
            &bytes
        )
        .unwrap_err(),
        proxenos_grants::GrantsError::EmptyRequiredDimension,
        "a cleared host must REFUSE, never decode as \"any endpoint\""
    );
}

#[test]
fn a_pinned_host_scope_is_at_most_as_permissive_as_itself() {
    // Reflexivity for a HOST-PINNED scope specifically — every other egress
    // order test compares a pinned scope against an any-host or
    // differently-pinned one, never against an equal pinned scope. That
    // leaves the `!cs.any_endpoint_host` guard in the pinned/pinned match arm
    // unobserved: both operands here have `any_endpoint_host = false`, so
    // only that guard (not the `any_endpoint_host` short-circuit on either
    // side) decides the outcome.
    let pinned = egress_binding_scoped("openai_compatible", Some("api.groq.com"), &["m"], &["mid"]);
    assert!(
        pinned.is_at_most_as_permissive_as(&pinned),
        "reflexivity must hold for a host-pinned scope"
    );
}

#[test]
fn the_target_service_dimension_orders_independently_of_dialers() {
    // The admission proptest pins target_services to ["ssh"] on both sides, so
    // half the admission order was unobservable: deleting the services subset
    // clause survived it.
    let ssh = Binding::SshAdmissionV1(SshAdmissionBindingV1 {
        dialer_device_uuids: vec![PEER.into()],
        target_services: vec!["ssh".into()],
    });
    let sftp = Binding::SshAdmissionV1(SshAdmissionBindingV1 {
        dialer_device_uuids: vec![PEER.into()],
        target_services: vec!["sftp".into()],
    });
    assert!(!ssh.is_at_most_as_permissive_as(&sftp));
    assert!(!sftp.is_at_most_as_permissive_as(&ssh));
}
