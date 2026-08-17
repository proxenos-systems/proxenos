// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Deterministic cases for the codecs: canonical-decode refusals, validation
//! refusals, and round-trip stability.

use prost::Message;
use proxenos_grants::binding::{
    BINDING_MAX_SET_LEN, BINDING_MAX_STRING_BYTES, BINDING_MAX_TOTAL_ROWS, SIGN_KIND_SSHSIG,
    SIGN_KIND_USERAUTH, SshAdmissionBindingV1,
};
use proxenos_grants::{
    Binding, GrantClass, GrantsError, InferenceEgressBindingV1, ProviderScopeV1,
    SshSigningBindingV1, decode_binding, encode_binding,
};
use proxenos_mesh_cert::{
    GRANT_MAX_BINDING_BYTES, SUPPORTED_GRANT_PROFILES, grant_v1_string_has_allowed_scalars,
};

use crate::fixtures::*;

#[test]
fn every_launch_class_round_trips_canonically() {
    for binding in [
        admission_binding(&[PEER]),
        signing_binding_userauth(&["git"], &[HOST_FP]),
        signing_binding_sshsig(&["git"]),
        egress_binding("anthropic", &["claude-x"], &["large"]),
    ] {
        let bytes = encode_binding(&binding).expect("legal binding");
        let decoded = decode_binding(binding.profile(), &bytes).expect("decode");
        assert_eq!(decoded, binding);
        // Encoding is a function of the value, not of how it was built.
        assert_eq!(encode_binding(&decoded).expect("round trip"), bytes);
    }
}

#[test]
fn an_appended_unknown_tag_is_refused() {
    // THE canonical-decode case. prost drops unknown tags silently, so without
    // the re-encode comparison a composer could append a field the signing
    // device never renders and the operator never sees — riding inside a human
    // signature, inert today and live the moment any appended-tag evolution
    // ships.
    let mut bytes = encode_binding(&admission_binding(&[PEER])).expect("legal");
    // Field 1000, wire type 2 (length-delimited): key = (1000 << 3) | 2 = 8002
    // = varint [0xC2, 0x3E], then 3 bytes of payload — far above any tag this
    // message will ever define, and the same tag the record-plane ACCEPTANCE
    // pin appends (`proxenos-mesh-cert`), so the two regimes' tests mirror.
    bytes.extend_from_slice(&[0xC2, 0x3E, 3, b'x', b'y', b'z']);

    // prost itself accepts it — which is exactly the hazard.
    let permissive = SshAdmissionBindingV1::decode(bytes.as_slice()).expect("prost accepts");
    assert_eq!(permissive.dialer_device_uuids, vec![PEER.to_string()]);

    assert_eq!(
        decode_binding(profile(GrantClass::SshAdmission), &bytes).unwrap_err(),
        GrantsError::NonCanonicalBinding
    );
}

#[test]
fn an_unsorted_set_is_refused() {
    // Set order is part of the canonical form: the same authorization must
    // have exactly one byte encoding, or the committed vectors mean nothing
    // and a composer gains a channel the approval screen cannot show.
    let unsorted = SshAdmissionBindingV1 {
        dialer_device_uuids: vec!["zzz".into(), "aaa".into()],
        target_services: vec!["ssh".into()],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshAdmission), &unsorted.encode_to_vec()).unwrap_err(),
        GrantsError::NonCanonicalBinding
    );
}

#[test]
fn a_duplicate_member_is_refused() {
    let dup = SshAdmissionBindingV1 {
        dialer_device_uuids: vec!["aaa".into(), "aaa".into()],
        target_services: vec!["ssh".into()],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshAdmission), &dup.encode_to_vec()).unwrap_err(),
        GrantsError::NonCanonicalBinding
    );
}

#[test]
fn empty_bytes_are_refused_by_every_launch_class() {
    // "Empty = the class's broadest binding" would make the most permissive
    // grant the cheapest one to produce, and an empty field renders as nothing
    // at all on an approval screen.
    for class in [
        GrantClass::SshAdmission,
        GrantClass::SshSigning,
        GrantClass::InferenceEgress,
    ] {
        assert_eq!(
            decode_binding(profile(class), &[]).unwrap_err(),
            GrantsError::EmptyRequiredDimension,
            "{class:?} must refuse an empty binding"
        );
    }
}

#[test]
fn the_designed_only_class_has_no_codec() {
    assert_eq!(
        decode_binding(profile(GrantClass::PrivilegedCommand), &[]).unwrap_err(),
        GrantsError::ClassHasNoCodec
    );
}

#[test]
fn every_supported_record_profile_has_explicit_binding_dispatch() {
    for supported in SUPPORTED_GRANT_PROFILES {
        if decode_binding(*supported, &[]) == Err(GrantsError::UnsupportedProfile) {
            panic!("{supported:?} was added to mesh-cert without binding dispatch");
        }
    }
}

#[test]
fn a_wildcard_bit_and_a_set_cannot_both_be_present() {
    // Ambiguity in the widening direction: the members would read as a limit
    // on the approval screen while the bit authorizes everything.
    let both = SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: true,
        users: vec!["alice".into()],
        any_destination: true,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &both.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding
    );

    // The DESTINATION dimension has its own hand-rolled exclusion, which the
    // users case above does not reach.
    let both_dest = SshSigningBindingV1 {
        any_user: true,
        users: vec![],
        any_destination: true,
        dest_hostkey_fingerprints: vec![HOST_FP.into()],
        ..both
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &both_dest.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding
    );
}

#[test]
fn a_dimension_that_is_neither_any_nor_named_is_refused() {
    let neither = SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: false,
        users: vec![],
        any_destination: true,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &neither.encode_to_vec()).unwrap_err(),
        GrantsError::EmptyRequiredDimension
    );
}

#[test]
fn the_requester_dimension_is_mandatory() {
    // G3: with the agent reachable by any fleet seat, membership alone would
    // otherwise be the requester scope.
    let anyone = SshSigningBindingV1 {
        allow_self_requester: false,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: true,
        users: vec![],
        any_destination: true,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &anyone.encode_to_vec()).unwrap_err(),
        GrantsError::EmptyRequiredDimension
    );
}

#[test]
fn a_malformed_fingerprint_is_refused() {
    // A variant spelling matches no key, so it would ship as a rendered line
    // that authorizes nothing — the puzzle-grant failure.
    for bad in [
        "SHA256:tooshort",
        "MD5:aa:bb:cc",
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
    ] {
        let b = SshSigningBindingV1 {
            allow_self_requester: true,
            requester_device_uuids: vec![],
            key_fingerprints: vec![bad.into()],
            kinds: vec![SIGN_KIND_SSHSIG.into()],
            any_user: false,
            users: vec![],
            any_destination: false,
            dest_hostkey_fingerprints: vec![],
            allow_unbound_destination: false,
            sshsig_namespaces: vec!["git".into()],
        };
        assert_eq!(
            decode_binding(profile(GrantClass::SshSigning), &b.encode_to_vec()).unwrap_err(),
            GrantsError::MalformedFingerprint,
            "{bad} must be refused"
        );
    }
}

#[test]
fn sha256_fingerprint_pad_bits_have_one_canonical_spelling() {
    // A 32-byte digest leaves four data bits in the 43rd Base64 character, so
    // only every fourth alphabet value has zeroes in the two unused low bits.
    // Checking length + alphabet alone accepts three alternate strings for the
    // same bit sequence, none of which OpenSSH emits.
    let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for (value, tail) in alphabet.chars().enumerate() {
        let fingerprint = format!("SHA256:{}{tail}", "A".repeat(42));
        let b = SshSigningBindingV1 {
            allow_self_requester: true,
            requester_device_uuids: vec![],
            key_fingerprints: vec![fingerprint.clone()],
            kinds: vec![SIGN_KIND_SSHSIG.into()],
            any_user: false,
            users: vec![],
            any_destination: false,
            dest_hostkey_fingerprints: vec![],
            allow_unbound_destination: false,
            sshsig_namespaces: vec!["git".into()],
        };
        let result = decode_binding(profile(GrantClass::SshSigning), &b.encode_to_vec());
        if value % 4 == 0 {
            result.unwrap_or_else(|e| panic!("canonical tail {tail} was refused: {e}"));
        } else {
            assert_eq!(
                result.unwrap_err(),
                GrantsError::MalformedFingerprint,
                "non-zero pad bits in tail {tail} must be refused"
            );
        }
    }
}

#[test]
fn kind_scoped_dimensions_must_not_be_set_for_uncovered_kinds() {
    // A userauth dimension on an sshsig-only grant renders as a constraint
    // that constrains nothing.
    let stray = SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_SSHSIG.into()],
        any_user: true,
        users: vec![],
        any_destination: false,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec!["git".into()],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &stray.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding
    );
}

#[test]
fn closed_vocabularies_refuse_unknown_values() {
    let bad_kind = SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec!["telepathy".into()],
        any_user: false,
        users: vec![],
        any_destination: false,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &bad_kind.encode_to_vec()).unwrap_err(),
        GrantsError::UnknownVocabularyValue
    );

    let bad_service = SshAdmissionBindingV1 {
        dialer_device_uuids: vec![PEER.into()],
        target_services: vec!["rdp".into()],
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::SshAdmission),
            &bad_service.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::UnknownVocabularyValue
    );

    let bad_class = InferenceEgressBindingV1 {
        provider_scopes: vec![ProviderScopeV1 {
            provider: "anthropic".into(),
            any_endpoint_host: true,
            endpoint_host: String::new(),
            any_model: true,
            models: vec![],
        }],
        any_request_class: false,
        request_classes: vec!["gigantic".into()],
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::InferenceEgress),
            &bad_class.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::UnknownVocabularyValue
    );
}

#[test]
fn provider_is_open_vocabulary_but_scopes_stay_canonical() {
    // A new backend kind must not need a grant format bump; an unknown
    // provider simply matches nothing.
    let novel = InferenceEgressBindingV1 {
        provider_scopes: vec![ProviderScopeV1 {
            provider: "some-future-backend".into(),
            any_endpoint_host: true,
            endpoint_host: String::new(),
            any_model: true,
            models: vec![],
        }],
        any_request_class: true,
        request_classes: vec![],
    };
    decode_binding(profile(GrantClass::InferenceEgress), &novel.encode_to_vec())
        .expect("open vocabulary");

    let unsorted = InferenceEgressBindingV1 {
        provider_scopes: vec![
            ProviderScopeV1 {
                provider: "zeta".into(),
                any_endpoint_host: true,
                endpoint_host: String::new(),
                any_model: true,
                models: vec![],
            },
            ProviderScopeV1 {
                provider: "alpha".into(),
                any_endpoint_host: true,
                endpoint_host: String::new(),
                any_model: true,
                models: vec![],
            },
        ],
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::InferenceEgress),
            &unsorted.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::NonCanonicalBinding
    );
}

#[test]
fn oversize_sets_and_strings_are_refused() {
    let many: Vec<String> = (0..100).map(|i| format!("dev-{i:04}")).collect();
    let big = SshAdmissionBindingV1 {
        dialer_device_uuids: many,
        target_services: vec!["ssh".into()],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshAdmission), &big.encode_to_vec()).unwrap_err(),
        GrantsError::SetTooLarge
    );

    let long = SshAdmissionBindingV1 {
        dialer_device_uuids: vec!["x".repeat(129)],
        target_services: vec!["ssh".into()],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshAdmission), &long.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding
    );
}

#[test]
fn a_binding_never_decodes_under_the_wrong_profile() {
    // Cross-class confusion is already impossible at the signature layer (the
    // class picks the domain label); this is the codec-layer echo of it.
    let bytes = encode_binding(&admission_binding(&[PEER])).expect("legal");
    assert!(decode_binding(profile(GrantClass::InferenceEgress), &bytes).is_err());
}

#[test]
fn the_endpoint_host_bit_and_the_host_are_mutually_exclusive() {
    // Same rule the set-valued dimensions get, applied to the one scalar
    // wildcard in the family.
    let both = InferenceEgressBindingV1 {
        provider_scopes: vec![ProviderScopeV1 {
            provider: "openai_compatible".into(),
            any_endpoint_host: true,
            endpoint_host: "api.groq.com".into(),
            any_model: true,
            models: vec![],
        }],
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::InferenceEgress), &both.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding
    );

    let neither = InferenceEgressBindingV1 {
        provider_scopes: vec![ProviderScopeV1 {
            provider: "openai_compatible".into(),
            any_endpoint_host: false,
            endpoint_host: String::new(),
            any_model: true,
            models: vec![],
        }],
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::InferenceEgress),
            &neither.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::EmptyRequiredDimension,
        "an absent host must not silently mean ANY host"
    );
}

#[test]
fn a_multi_scope_binding_round_trips_and_pins_its_canonical_order() {
    // The review found the scope comparator unpinned at the moment it freezes:
    // no test accepted a multi-scope binding at all, so mutating the sort key
    // — or refusing every multi-scope binding outright — was invisible.
    let sorted_scopes = InferenceEgressBindingV1 {
        provider_scopes: vec![
            provider_scope("anthropic", None, &["claude-x"]),
            provider_scope("openai_compatible", Some("api.groq.com"), &["gpt-oss"]),
            provider_scope("openai_compatible", Some("api.together.xyz"), &["llama"]),
        ],
        any_request_class: true,
        request_classes: vec![],
    };
    let bytes = sorted_scopes.encode_to_vec();
    let decoded =
        decode_binding(profile(GrantClass::InferenceEgress), &bytes).expect("multi-scope is legal");
    assert_eq!(encode_binding(&decoded).expect("round trip"), bytes);

    // Same provider, hosts out of order.
    let swapped = InferenceEgressBindingV1 {
        provider_scopes: vec![
            provider_scope("openai_compatible", Some("api.together.xyz"), &["llama"]),
            provider_scope("openai_compatible", Some("api.groq.com"), &["gpt-oss"]),
        ],
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::InferenceEgress),
            &swapped.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::NonCanonicalBinding
    );

    // A duplicated scope is ambiguous about which model set governs.
    let dup = InferenceEgressBindingV1 {
        provider_scopes: vec![
            provider_scope("anthropic", None, &["a"]),
            provider_scope("anthropic", None, &["b"]),
        ],
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::InferenceEgress), &dup.encode_to_vec()).unwrap_err(),
        GrantsError::NonCanonicalBinding
    );
}

#[test]
fn encode_binding_never_emits_bytes_decode_binding_would_refuse() {
    // This footgun was not hypothetical: it produced a FALSE-PASSING test
    // during this very change. A binding was built with `vec![SEAT, PEER]` —
    // unsorted, since "odin-dev" > "mac-dev" — signed happily (the mint checks
    // only the 4096-byte ceiling), and was then dropped at verify as
    // non-canonical. The test it backed asserted a denial and got one, for
    // entirely the wrong reason, and a splice of the guard it named stayed
    // green.
    let unsorted = SshAdmissionBindingV1 {
        dialer_device_uuids: vec![OTHER.into(), PEER.into(), PEER.into()],
        target_services: vec!["ssh".into()],
    };
    // Encoding the struct DIRECTLY produces bytes the verifier refuses…
    assert_eq!(
        decode_binding(profile(GrantClass::SshAdmission), &unsorted.encode_to_vec()).unwrap_err(),
        GrantsError::NonCanonicalBinding
    );
    // …while encode_binding canonicalizes, so its output always round-trips.
    let bytes = encode_binding(&Binding::SshAdmissionV1(unsorted)).expect("legal once canonical");
    let decoded = decode_binding(profile(GrantClass::SshAdmission), &bytes).expect("must decode");
    match &decoded {
        Binding::SshAdmissionV1(b) => {
            assert_eq!(b.dialer_device_uuids, vec![PEER, OTHER], "sorted + deduped");
        }
        _ => unreachable!(),
    }

    // An ILLEGAL binding must return an error rather than unusable bytes: the
    // signer should learn at compose time, not the fleet at enforcement time.
    let illegal = Binding::SshAdmissionV1(SshAdmissionBindingV1 {
        dialer_device_uuids: vec![],
        target_services: vec!["ssh".into()],
    });
    assert_eq!(
        encode_binding(&illegal).unwrap_err(),
        GrantsError::EmptyRequiredDimension
    );
}

#[test]
fn the_any_endpoint_bit_is_the_scope_orderings_tie_breaker() {
    // Two scopes sharing a provider and differing ONLY in the bit — the one
    // shape in which `any_endpoint_host` decides the canonical order. Nothing
    // else in the suite reaches it, so without this the bit's role in the key
    // would freeze unpinned: dropping it from the validate() tuple AND the
    // canonicalized() sort key left every test green.
    let pinned = provider_scope("openai_compatible", Some("api.groq.com"), &["gpt-oss"]);
    let anyhost = provider_scope("openai_compatible", None, &["llama"]);

    // false < true, so the host-pinned scope sorts BEFORE the any-host scope.
    let correct = InferenceEgressBindingV1 {
        provider_scopes: vec![pinned.clone(), anyhost.clone()],
        any_request_class: true,
        request_classes: vec![],
    };
    let bytes = correct.encode_to_vec();
    decode_binding(profile(GrantClass::InferenceEgress), &bytes).expect("canonical order");

    let reversed = InferenceEgressBindingV1 {
        provider_scopes: vec![anyhost, pinned],
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::InferenceEgress),
            &reversed.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::NonCanonicalBinding,
        "the bit orders scopes that share a provider"
    );

    // encode_binding's sort must agree with the validator's, or a legal binding
    // becomes unencodable (or an illegal one encodable).
    let encoded = encode_binding(&Binding::InferenceEgressV1(reversed)).expect("canonicalizes");
    assert_eq!(
        encoded, bytes,
        "encode's sort must match the validator's order"
    );
}

#[test]
fn a_default_valued_appended_tag_is_v1_compatible_and_the_docs_must_say_so() {
    // The opposite of what a reader might assume, verified against this
    // workspace's prost. A v2 binding whose appended fields sit at their proto3
    // defaults encodes byte-identically to v1, so a v1 verifier ACCEPTS it —
    // the canonical check catches only non-default appends. Pinned here because
    // the module doc previously claimed the reverse, and an author trusting
    // that claim would ship a v2 binding without a new domain label believing
    // old seats fail closed. They do not.
    let v1 = SshAdmissionBindingV1 {
        dialer_device_uuids: vec![PEER.into()],
        target_services: vec!["ssh".into()],
    };
    let v1_bytes = v1.encode_to_vec();

    // A hand-built v2: v1's fields plus tag 3 (bool) and tag 4 (string), both
    // at their defaults — which prost omits entirely.
    let v2_at_defaults = v1_bytes.clone();
    assert_eq!(v2_at_defaults, v1_bytes);
    decode_binding(profile(GrantClass::SshAdmission), &v2_at_defaults)
        .expect("a default-valued v2 append is INDISTINGUISHABLE from v1 and is accepted");

    // A non-default append does refuse — that half of the claim holds.
    let mut with_value = v1_bytes.clone();
    with_value.extend_from_slice(&[(3 << 3), 1]); // tag 3, varint, value 1
    assert_eq!(
        decode_binding(profile(GrantClass::SshAdmission), &with_value).unwrap_err(),
        GrantsError::NonCanonicalBinding
    );
}

#[test]
fn the_destination_fingerprint_grammar_is_enforced_too() {
    // The existing grammar test only reached `key_fingerprints`; the
    // destination set has its own check and a very tempting wrong value.
    for bad in ["github.com", "SHA256:short", "MD5:aa:bb"] {
        let b = SshSigningBindingV1 {
            allow_self_requester: true,
            requester_device_uuids: vec![],
            key_fingerprints: vec![KEY_FP.into()],
            kinds: vec![SIGN_KIND_USERAUTH.into()],
            any_user: true,
            users: vec![],
            any_destination: false,
            dest_hostkey_fingerprints: vec![bad.into()],
            allow_unbound_destination: false,
            sshsig_namespaces: vec![],
        };
        assert_eq!(
            decode_binding(profile(GrantClass::SshSigning), &b.encode_to_vec()).unwrap_err(),
            GrantsError::MalformedFingerprint,
            "{bad} is not a host-key fingerprint"
        );
    }
}

#[test]
fn device_uuid_dimensions_refuse_a_scalar_legal_name_shaped_member() {
    // "odin-dev" passes the frozen scalar rule and every set-level rule —
    // under the pre-ADR-0030 rules it was a legal member of both device-uuid
    // dimensions (it is literally a retired epoch-17 identifier). Decision
    // 10's per-element UUID grammar refuses it on BOTH paths of BOTH
    // dimensions: at encode, so a signer learns at compose time, and at
    // decode from raw prost bytes that never passed encode — the verifier's
    // own gate. Every other string dimension keeps the scalar rule
    // (decision 11); the sibling record positions are pinned in
    // proxenos-mesh-cert's grant tests.
    let dialer = SshAdmissionBindingV1 {
        dialer_device_uuids: vec!["odin-dev".into()],
        target_services: vec!["ssh".into()],
    };
    assert_eq!(
        encode_binding(&Binding::SshAdmissionV1(dialer.clone())).unwrap_err(),
        GrantsError::MalformedBinding,
        "dialer: refused at encode"
    );
    assert_eq!(
        decode_binding(profile(GrantClass::SshAdmission), &dialer.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding,
        "dialer: refused at decode"
    );

    let requester = SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec!["odin-dev".into()],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: true,
        users: vec![],
        any_destination: false,
        dest_hostkey_fingerprints: vec![HOST_FP.into()],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    };
    assert_eq!(
        encode_binding(&Binding::SshSigningV1(requester.clone())).unwrap_err(),
        GrantsError::MalformedBinding,
        "requester: refused at encode"
    );
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &requester.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding,
        "requester: refused at decode"
    );

    // The canonical spelling of a seat passes both dimensions — the grammar
    // is the only thing that changed.
    let canonical_dialer = SshAdmissionBindingV1 {
        dialer_device_uuids: vec![PEER.into()],
        target_services: vec!["ssh".into()],
    };
    encode_binding(&Binding::SshAdmissionV1(canonical_dialer)).expect("canonical dialer");
    let mut canonical_requester = requester;
    canonical_requester.requester_device_uuids = vec![PEER.into()];
    encode_binding(&Binding::SshSigningV1(canonical_requester)).expect("canonical requester");
}

#[test]
fn unrenderable_codepoints_are_refused() {
    // The approval screen is a security surface, so what can appear on it is
    // part of the format: a right-to-left override or a zero-width joiner lets
    // one member visually impersonate another on the line a human approves.
    for bad in [
        "mac\u{202e}dev",
        "mac\u{200b}dev",
        "mac\u{061c}dev",
        "mac\u{2060}dev",
        "mac\u{206a}dev",
        "mac\u{206b}dev",
        "mac\u{206c}dev",
        "mac\u{206d}dev",
        "mac\u{206e}dev",
        "mac\u{206f}dev",
        // General_Category=Format but not Default_Ignorable_Code_Point.
        "mac\u{0600}dev",
        "mac\u{13430}dev",
        // Default_Ignorable_Code_Point but not General_Category=Format.
        "mac\u{034f}dev",
        "mac\u{fe00}dev",
        "mac\u{e0001}dev",
        "mac\ndev",
        "mac\u{2028}dev",
    ] {
        let b = SshAdmissionBindingV1 {
            dialer_device_uuids: vec![bad.into()],
            target_services: vec!["ssh".into()],
        };
        assert_eq!(
            decode_binding(profile(GrantClass::SshAdmission), &b.encode_to_vec()).unwrap_err(),
            GrantsError::MalformedBinding,
            "{bad:?} must not reach an approval line"
        );
    }
}

/// The binding codec against the owning crate's frozen predicate, over EVERY
/// Unicode scalar. The fixture pin in proxenos-mesh-cert proves the table is
/// right; this end proves the codec consults that table on every scalar — a
/// future local copy that diverges anywhere fails here, where the previous
/// one-sample sentinel only caught a duplicate missing that exact sample.
/// The vehicle is the `models` dimension: genuinely free-form, so the scalar
/// rule is the only per-element grammar on it (the device-uuid dimensions
/// stopped qualifying when ADR 0030 decision 10 put the UUID grammar on them).
#[test]
fn the_binding_codec_agrees_with_the_owning_table_on_every_scalar() {
    let egress = |models: Vec<String>| InferenceEgressBindingV1 {
        provider_scopes: vec![ProviderScopeV1 {
            provider: "prov".into(),
            any_endpoint_host: true,
            endpoint_host: String::new(),
            any_model: false,
            models,
        }],
        any_request_class: true,
        request_classes: vec![],
    };
    let mut accepted = Vec::new();
    for cp in 0u32..=0x10FFFF {
        // Surrogates are not scalars; no string can carry them.
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        let s = c.to_string();
        if grant_v1_string_has_allowed_scalars(&s) {
            accepted.push(s);
        } else {
            assert_eq!(
                decode_binding(
                    profile(GrantClass::InferenceEgress),
                    &egress(vec![s]).encode_to_vec()
                )
                .unwrap_err(),
                GrantsError::MalformedBinding,
                "U+{cp:04X}: the codec must refuse what the owning table refuses"
            );
        }
    }
    // Accepted scalars ride in full sets: consecutive scalars are strictly
    // increasing in UTF-8 byte order, so each chunk is already canonical.
    for chunk in accepted.chunks(BINDING_MAX_SET_LEN) {
        let b = egress(chunk.to_vec());
        if let Err(e) = decode_binding(profile(GrantClass::InferenceEgress), &b.encode_to_vec()) {
            let first = chunk[0].chars().next().expect("non-empty") as u32;
            panic!("chunk starting at U+{first:04X} must be accepted, got {e:?}");
        }
    }
}

#[test]
fn a_binding_that_would_flood_the_approval_screen_is_refused() {
    // Per-set caps still allow the product across scopes; a grant nobody can
    // finish reading is a grant nobody approved.
    let scopes: Vec<_> = (0..60)
        .map(|i| {
            let models: Vec<String> = (0..8).map(|m| format!("model-{i:02}-{m}")).collect();
            let refs: Vec<&str> = models.iter().map(String::as_str).collect();
            provider_scope(&format!("prov-{i:02}"), None, &refs)
        })
        .collect();
    let fat = InferenceEgressBindingV1 {
        provider_scopes: scopes,
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::InferenceEgress), &fat.encode_to_vec()).unwrap_err(),
        GrantsError::SetTooLarge
    );
}

#[test]
fn ssh_signing_total_row_limit_has_an_exact_boundary() {
    fn short_members(count: usize) -> Vec<String> {
        "-0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz"
            .chars()
            .take(count)
            .map(|c| c.to_string())
            .collect()
    }

    fn fingerprints() -> Vec<String> {
        let mut values: Vec<_> = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
            .chars()
            .map(|head| format!("SHA256:{head}{}A", "A".repeat(41)))
            .collect();
        values.sort();
        values
    }

    // 64 canonical UUIDs whose hex tails ascend, so the set is already sorted.
    fn requester_uuids() -> Vec<String> {
        (0..64)
            .map(|i| format!("00000000-0000-4000-8000-0000000000{i:02x}"))
            .collect()
    }

    fn dense_binding(namespace_rows: usize) -> SshSigningBindingV1 {
        SshSigningBindingV1 {
            allow_self_requester: false,
            requester_device_uuids: requester_uuids(),
            key_fingerprints: fingerprints(),
            // Canonical byte order, not the vocabulary declaration order.
            kinds: vec![SIGN_KIND_SSHSIG.into(), SIGN_KIND_USERAUTH.into()],
            any_user: false,
            users: short_members(64),
            any_destination: false,
            dest_hostkey_fingerprints: vec![HOST_FP.into()],
            allow_unbound_destination: false,
            sshsig_namespaces: short_members(namespace_rows),
        }
    }

    // 64 requesters + 64 keys + 2 kinds + 64 users + 1 destination + 61
    // namespaces = 256. Since ADR 0030 made requesters 36-byte UUIDs, a
    // 256-row signing binding no longer fits under the record layer's
    // independent binding-byte ceiling (requesters and fingerprints alone
    // exceed it), so the row cap is pinned here at the binding layer — which
    // is where it lives — rather than through a mintable record.
    let exact = dense_binding(61);
    let exact_bytes = exact.encode_to_vec();
    assert_eq!(
        exact.requester_device_uuids.len()
            + exact.key_fingerprints.len()
            + exact.kinds.len()
            + exact.users.len()
            + exact.dest_hostkey_fingerprints.len()
            + exact.sshsig_namespaces.len(),
        BINDING_MAX_TOTAL_ROWS
    );
    assert!(
        exact_bytes.len() > GRANT_MAX_BINDING_BYTES,
        "if this class's 256-row point fits in a record again, restore the \
         record-layer observability claim this comment describes"
    );
    decode_binding(profile(GrantClass::SshSigning), &exact_bytes).expect("256 rows are legal");

    let over = dense_binding(62);
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &over.encode_to_vec()).unwrap_err(),
        GrantsError::SetTooLarge,
        "257 rows must not reach the approval screen"
    );
}

#[test]
fn a_username_member_may_not_be_empty() {
    // `users` has no vocabulary or format check after `check_set` — unlike
    // every UUID-shaped dimension, which a second grammar check would also
    // refuse regardless of what `check_set` decided. It is therefore the
    // dimension where `check_set`'s own is-empty clause is the only thing
    // that can ever refuse an empty member.
    let empty_user = SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: false,
        users: vec![String::new()],
        any_destination: true,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &empty_user.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding,
        "an empty username member must not validate"
    );
}

#[test]
fn a_username_member_has_an_exact_length_boundary() {
    let at_ceiling = SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: false,
        users: vec!["u".repeat(BINDING_MAX_STRING_BYTES)],
        any_destination: true,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    };
    decode_binding(profile(GrantClass::SshSigning), &at_ceiling.encode_to_vec())
        .expect("exactly BINDING_MAX_STRING_BYTES is legal");

    let over_ceiling = SshSigningBindingV1 {
        users: vec!["u".repeat(BINDING_MAX_STRING_BYTES + 1)],
        ..at_ceiling
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::SshSigning),
            &over_ceiling.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::MalformedBinding
    );
}

#[test]
fn the_destination_dimension_permitting_only_unbound_requests_is_legal() {
    // The one shape that crosses the `!allow_unbound_destination` guard: no
    // identified destination bit, no host set, but unbound requests ARE
    // permitted.
    let unbound_only = SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: true,
        users: vec![],
        any_destination: false,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: true,
        sshsig_namespaces: vec![],
    };
    decode_binding(
        profile(GrantClass::SshSigning),
        &unbound_only.encode_to_vec(),
    )
    .expect("unbound-only must be a legal destination dimension");
}

#[test]
fn a_destination_dimension_permitting_nothing_is_refused() {
    let nothing = SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: true,
        users: vec![],
        any_destination: false,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &nothing.encode_to_vec()).unwrap_err(),
        GrantsError::EmptyRequiredDimension
    );
}

#[test]
fn destination_and_user_dimensions_on_an_sshsig_only_grant_are_each_individually_refused() {
    // Each disjunct in the "a kind-scoped dimension is set on a grant that
    // doesn't cover that kind" refusal is checked separately; setting exactly
    // ONE bit/set at a time (with the rest at their bottom value) isolates
    // each clause instead of only ever exercising them all at once.
    let base = || SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_SSHSIG.into()],
        any_user: false,
        users: vec![],
        any_destination: false,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec!["git".into()],
    };
    decode_binding(profile(GrantClass::SshSigning), &base().encode_to_vec())
        .expect("the bottom-valued base binding must itself be legal");

    let mut any_dest = base();
    any_dest.any_destination = true;
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &any_dest.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding,
        "any_destination is meaningless on an sshsig-only grant"
    );

    let mut dest_fp = base();
    dest_fp.dest_hostkey_fingerprints = vec![HOST_FP.into()];
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &dest_fp.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding,
        "dest_hostkey_fingerprints is meaningless on an sshsig-only grant"
    );

    let mut unbound = base();
    unbound.allow_unbound_destination = true;
    assert_eq!(
        decode_binding(profile(GrantClass::SshSigning), &unbound.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding,
        "allow_unbound_destination is meaningless on an sshsig-only grant"
    );
}

fn minimal_scope(provider: &str) -> ProviderScopeV1 {
    ProviderScopeV1 {
        provider: provider.into(),
        any_endpoint_host: true,
        endpoint_host: String::new(),
        any_model: true,
        models: vec![],
    }
}

fn scope_with_models(provider: &str, model_count: usize) -> ProviderScopeV1 {
    let models: Vec<String> = (0..model_count).map(|i| format!("m{i:03}")).collect();
    ProviderScopeV1 {
        provider: provider.into(),
        any_endpoint_host: true,
        endpoint_host: String::new(),
        any_model: false,
        models,
    }
}

#[test]
fn provider_scope_count_has_an_exact_boundary() {
    let scopes: Vec<ProviderScopeV1> = (0..BINDING_MAX_SET_LEN)
        .map(|i| minimal_scope(&format!("prov-{i:02}")))
        .collect();
    let at_ceiling = InferenceEgressBindingV1 {
        provider_scopes: scopes.clone(),
        any_request_class: true,
        request_classes: vec![],
    };
    decode_binding(
        profile(GrantClass::InferenceEgress),
        &at_ceiling.encode_to_vec(),
    )
    .expect("exactly BINDING_MAX_SET_LEN scopes is legal");

    let mut over = scopes;
    over.push(minimal_scope(&format!("prov-{BINDING_MAX_SET_LEN:02}")));
    let over_binding = InferenceEgressBindingV1 {
        provider_scopes: over,
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::InferenceEgress),
            &over_binding.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::SetTooLarge
    );
}

#[test]
fn provider_string_is_never_empty_and_has_an_exact_length_boundary() {
    let empty = InferenceEgressBindingV1 {
        provider_scopes: vec![ProviderScopeV1 {
            provider: String::new(),
            ..minimal_scope("unused")
        }],
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(profile(GrantClass::InferenceEgress), &empty.encode_to_vec()).unwrap_err(),
        GrantsError::MalformedBinding,
        "an empty provider must not validate"
    );

    let at_ceiling = InferenceEgressBindingV1 {
        provider_scopes: vec![minimal_scope(&"p".repeat(BINDING_MAX_STRING_BYTES))],
        any_request_class: true,
        request_classes: vec![],
    };
    decode_binding(
        profile(GrantClass::InferenceEgress),
        &at_ceiling.encode_to_vec(),
    )
    .expect("exactly BINDING_MAX_STRING_BYTES is legal");

    let over_ceiling = InferenceEgressBindingV1 {
        provider_scopes: vec![minimal_scope(&"p".repeat(BINDING_MAX_STRING_BYTES + 1))],
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::InferenceEgress),
            &over_ceiling.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::MalformedBinding
    );
}

#[test]
fn endpoint_host_string_has_an_exact_length_boundary() {
    let at_ceiling = InferenceEgressBindingV1 {
        provider_scopes: vec![ProviderScopeV1 {
            any_endpoint_host: false,
            endpoint_host: "h".repeat(BINDING_MAX_STRING_BYTES),
            ..minimal_scope("prov")
        }],
        any_request_class: true,
        request_classes: vec![],
    };
    decode_binding(
        profile(GrantClass::InferenceEgress),
        &at_ceiling.encode_to_vec(),
    )
    .expect("exactly BINDING_MAX_STRING_BYTES is legal");

    let over_ceiling = InferenceEgressBindingV1 {
        provider_scopes: vec![ProviderScopeV1 {
            any_endpoint_host: false,
            endpoint_host: "h".repeat(BINDING_MAX_STRING_BYTES + 1),
            ..minimal_scope("prov")
        }],
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::InferenceEgress),
            &over_ceiling.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::MalformedBinding
    );
}

#[test]
fn inference_egress_rows_sum_scopes_and_models_rather_than_multiply() {
    // Three scopes of BINDING_MAX_SET_LEN models each: correct rows =
    // 3 + 3*BINDING_MAX_SET_LEN = 195, under the 256 ceiling. A `+` mutated
    // to `*` computes 3 * 192 = 576, well past it.
    let scopes: Vec<ProviderScopeV1> = ["a", "b", "c"]
        .iter()
        .map(|p| scope_with_models(p, BINDING_MAX_SET_LEN))
        .collect();
    let binding = InferenceEgressBindingV1 {
        provider_scopes: scopes,
        any_request_class: true,
        request_classes: vec![],
    };
    decode_binding(
        profile(GrantClass::InferenceEgress),
        &binding.encode_to_vec(),
    )
    .expect("3 scopes of BINDING_MAX_SET_LEN models sums to 195 rows, under the ceiling");
}

#[test]
fn inference_egress_rows_sum_request_classes_rather_than_subtract() {
    // Four scopes of BINDING_MAX_SET_LEN-1 models each (4 + 252 = 256) plus
    // all four request classes (+4 = 260) exceeds the ceiling. A `+` mutated
    // to `-` computes 256 - 4 = 252, back under it.
    let scopes: Vec<ProviderScopeV1> = ["a", "b", "c", "d"]
        .iter()
        .map(|p| scope_with_models(p, BINDING_MAX_SET_LEN - 1))
        .collect();
    let binding = InferenceEgressBindingV1 {
        provider_scopes: scopes,
        any_request_class: false,
        request_classes: sorted(&["frontier", "large", "mid", "small"]),
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::InferenceEgress),
            &binding.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::SetTooLarge
    );
}

#[test]
fn inference_egress_row_limit_has_an_exact_boundary() {
    let scopes: Vec<ProviderScopeV1> = ["a", "b", "c", "d"]
        .iter()
        .map(|p| scope_with_models(p, BINDING_MAX_SET_LEN - 1))
        .collect(); // 4 scopes + 252 models = 256
    let binding = InferenceEgressBindingV1 {
        provider_scopes: scopes,
        any_request_class: true,
        request_classes: vec![],
    };
    decode_binding(
        profile(GrantClass::InferenceEgress),
        &binding.encode_to_vec(),
    )
    .expect("exactly BINDING_MAX_TOTAL_ROWS rows is legal");

    let mut over = binding.provider_scopes;
    over[0] = scope_with_models("a", BINDING_MAX_SET_LEN); // one more model: 257 rows
    let over_binding = InferenceEgressBindingV1 {
        provider_scopes: over,
        any_request_class: true,
        request_classes: vec![],
    };
    assert_eq!(
        decode_binding(
            profile(GrantClass::InferenceEgress),
            &over_binding.encode_to_vec()
        )
        .unwrap_err(),
        GrantsError::SetTooLarge
    );
}

#[test]
fn encode_binding_sorts_and_dedupes_every_signing_dimension_independently() {
    // Each of SshSigningBindingV1's six set-valued fields is canonicalized by
    // its own explicit `sorted_dedup` call in `Binding::canonicalized`, with
    // `..b.clone()` as the catch-all for the rest of the struct — which means
    // deleting any ONE of the six lines still compiles, silently leaving that
    // field unsorted. All six are unsorted/duplicated here at once, so
    // skipping any single field's sort makes `canonical.validate()` refuse
    // (that field's own order check fails) where the real implementation
    // succeeds.
    let raw = SshSigningBindingV1 {
        allow_self_requester: false,
        requester_device_uuids: vec![OTHER.into(), PEER.into(), PEER.into()],
        key_fingerprints: vec![HOST_FP.into(), KEY_FP.into(), KEY_FP.into()],
        kinds: vec![
            SIGN_KIND_USERAUTH.into(),
            SIGN_KIND_SSHSIG.into(),
            SIGN_KIND_SSHSIG.into(),
        ],
        any_user: false,
        users: vec!["zed".into(), "alice".into(), "alice".into()],
        any_destination: false,
        dest_hostkey_fingerprints: vec![HOST_FP.into(), HOST_FP.into()],
        allow_unbound_destination: false,
        sshsig_namespaces: vec!["zzz".into(), "aaa".into(), "aaa".into()],
    };
    let bytes = encode_binding(&Binding::SshSigningV1(raw)).expect("canonicalizes and encodes");
    let decoded = decode_binding(profile(GrantClass::SshSigning), &bytes).expect("must decode");
    match decoded {
        Binding::SshSigningV1(b) => {
            assert_eq!(b.requester_device_uuids, sorted(&[PEER, OTHER]));
            assert_eq!(b.key_fingerprints, sorted(&[KEY_FP, HOST_FP]));
            assert_eq!(b.kinds, sorted(&[SIGN_KIND_SSHSIG, SIGN_KIND_USERAUTH]));
            assert_eq!(b.users, sorted(&["alice", "zed"]));
            assert_eq!(b.dest_hostkey_fingerprints, vec![HOST_FP.to_string()]);
            assert_eq!(b.sshsig_namespaces, sorted(&["aaa", "zzz"]));
        }
        _ => unreachable!(),
    }
}

#[test]
fn encode_binding_sorts_and_dedupes_egress_models_and_request_classes() {
    // The egress arm's `..b.clone()`/`..s.clone()` catch-alls give the same
    // deletable-mutant shape to `models` (inside `ProviderScopeV1`) and
    // `request_classes` (on the outer struct) as the signing arm's six
    // fields above.
    let raw = InferenceEgressBindingV1 {
        provider_scopes: vec![ProviderScopeV1 {
            any_model: false,
            models: vec!["zeta".into(), "alpha".into(), "alpha".into()],
            ..minimal_scope("anthropic")
        }],
        any_request_class: false,
        request_classes: vec!["mid".into(), "large".into(), "large".into()],
    };
    let bytes =
        encode_binding(&Binding::InferenceEgressV1(raw)).expect("canonicalizes and encodes");
    let decoded = decode_binding(profile(GrantClass::InferenceEgress), &bytes).expect("decode");
    match decoded {
        Binding::InferenceEgressV1(b) => {
            assert_eq!(b.provider_scopes[0].models, sorted(&["alpha", "zeta"]));
            assert_eq!(b.request_classes, sorted(&["large", "mid"]));
        }
        _ => unreachable!(),
    }
}
