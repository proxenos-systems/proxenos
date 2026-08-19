// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The external-signer seam, round-tripped end to end — the exact path the
//! phone drives (gortyn/1.1 Chunk E): build the signing bytes crate-side, sign
//! them with a raw P-256 key standing in for the Secure Enclave, reattach via
//! the assemblers, and read the result back through the production verifier.
//!
//! The property: any valid record/set a composer can express survives the seam
//! field-faithfully — every field the approver saw is the field the verifier
//! reads back, with nothing dropped and nothing rewritten. The scope parameter
//! is pinned to `None` because the phone's v5 ABI deliberately cannot express
//! one (one set per fleet, ratified at the Chunk D spike close).

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use proptest::prelude::*;
use proxenos_grants::binding::{SIGN_KIND_SSHSIG, SIGN_KIND_USERAUTH};
use proxenos_grants::{
    Binding, GrantClass, InferenceEgressBindingV1, ProviderScopeV1, SshAdmissionBindingV1,
    SshSigningBindingV1, decode_binding, encode_binding,
};
use proxenos_mesh_cert::{
    GRANT_MAX_VALIDITY_SECS, GRANT_SET_MAX_SEQ, GRANT_SET_PROFILE_V1, GrantRecordPayload,
    assemble_grant_record, assemble_grant_set, grant_record_signing_bytes, grant_set_signing_bytes,
    verify_grant_set,
};

use crate::fixtures::{HOST_FP, KEY_FP, SEAT, profile, sorted};

/// The sibling proptests' case count (`order_proptest`); a case is a handful
/// of P-256 operations, which the workspace's dev-profile override keeps
/// cheap. Override via `PROPTEST_CASES=N`.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// Everything the composer chooses about one record; the test derives the
/// rest (class discriminant, format version, canonical binding bytes).
#[derive(Debug, Clone)]
struct RecordSpec {
    binding: Binding,
    id: String,
    subject: String,
    seat: String,
    not_before: u64,
    window: u64,
    use_count: Option<u32>,
    human_in_loop: bool,
}

fn class_of(binding: &Binding) -> GrantClass {
    match binding {
        Binding::SshAdmissionV1(_) => GrantClass::SshAdmission,
        Binding::SshSigningV1(_) => GrantClass::SshSigning,
        Binding::InferenceEgressV1(_) => GrantClass::InferenceEgress,
    }
}

/// The canonical device-UUID grammar (36 bytes, lowercase hex, hyphens at
/// 8/13/18/23) over an arbitrary 128-bit value.
fn uuid() -> impl Strategy<Value = String> {
    any::<u128>().prop_map(|v| {
        let hex = format!("{v:032x}");
        format!(
            "{}-{}-{}-{}-{}",
            &hex[0..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..32]
        )
    })
}

fn admission() -> impl Strategy<Value = Binding> {
    proptest::collection::btree_set(uuid(), 1..=3).prop_map(|dialers| {
        Binding::SshAdmissionV1(SshAdmissionBindingV1 {
            dialer_device_uuids: dialers.into_iter().collect(),
            target_services: vec!["ssh".into()],
        })
    })
}

fn signing() -> impl Strategy<Value = Binding> {
    (
        proptest::collection::btree_set("[a-z]{1,8}", 0..=3),
        0..3usize,
        proptest::collection::btree_set("[a-z]{1,6}", 1..=3),
        0..3usize,
    )
        .prop_map(|(users, dest, namespaces, kinds_pick)| {
            let userauth = kinds_pick != 1;
            let sshsig = kinds_pick != 0;
            Binding::SshSigningV1(SshSigningBindingV1 {
                allow_self_requester: true,
                requester_device_uuids: vec![],
                key_fingerprints: vec![KEY_FP.into()],
                kinds: match (userauth, sshsig) {
                    (true, true) => sorted(&[SIGN_KIND_SSHSIG, SIGN_KIND_USERAUTH]),
                    (true, false) => vec![SIGN_KIND_USERAUTH.into()],
                    _ => vec![SIGN_KIND_SSHSIG.into()],
                },
                any_user: userauth && users.is_empty(),
                users: if userauth {
                    users.into_iter().collect()
                } else {
                    vec![]
                },
                any_destination: userauth && dest == 0,
                dest_hostkey_fingerprints: if userauth && dest == 1 {
                    vec![HOST_FP.into()]
                } else {
                    vec![]
                },
                allow_unbound_destination: userauth && dest == 2,
                sshsig_namespaces: if sshsig {
                    namespaces.into_iter().collect()
                } else {
                    vec![]
                },
            })
        })
}

fn egress() -> impl Strategy<Value = Binding> {
    (
        prop_oneof![Just("anthropic"), Just("openai_compatible")],
        proptest::option::of("[a-w][a-z0-9.]{0,12}"),
        proptest::collection::btree_set("[a-z0-9.-]{1,8}", 0..=3),
        proptest::collection::btree_set(
            prop_oneof![Just("small"), Just("mid"), Just("large"), Just("frontier")],
            0..=4,
        ),
    )
        .prop_map(|(provider, host, models, classes)| {
            Binding::InferenceEgressV1(InferenceEgressBindingV1 {
                provider_scopes: vec![ProviderScopeV1 {
                    provider: provider.into(),
                    any_endpoint_host: host.is_none(),
                    endpoint_host: host.unwrap_or_default(),
                    any_model: models.is_empty(),
                    models: models.into_iter().collect(),
                }],
                any_request_class: classes.is_empty(),
                request_classes: classes.into_iter().map(str::to_owned).collect(),
            })
        })
}

fn record() -> impl Strategy<Value = RecordSpec> {
    (
        prop_oneof![admission(), signing(), egress()],
        "[a-z0-9]{1,6}(-[a-z0-9]{1,6}){0,2}",
        uuid(),
        uuid(),
        0u64..=4_000_000_000,
        1u64..=GRANT_MAX_VALIDITY_SECS,
        proptest::option::of(1u32..),
        any::<bool>(),
    )
        .prop_map(
            |(binding, id, subject, seat, not_before, window, use_count, human_in_loop)| {
                RecordSpec {
                    binding,
                    id,
                    subject,
                    seat,
                    not_before,
                    window,
                    use_count,
                    human_in_loop,
                }
            },
        )
}

/// A stand-in Secure Enclave: any small nonzero scalar is a valid P-256 key,
/// and key variety is not the property under test.
fn signer_from(seed: u64) -> SigningKey {
    let mut scalar = [0u8; 32];
    scalar[24..].copy_from_slice(&((seed >> 1) + 1).to_be_bytes());
    SigningKey::from_slice(&scalar).expect("a small nonzero scalar is always in range")
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn the_phone_seam_round_trips_any_valid_set(
        specs in proptest::collection::vec(record(), 1..=4),
        seq in prop_oneof![
            3 => 1u64..=GRANT_SET_MAX_SEQ,
            1 => Just(1u64),
            1 => Just(GRANT_SET_MAX_SEQ),
        ],
        issued_at in any::<u64>(),
        refresh in proptest::option::of(1u64..),
        seed in any::<u64>(),
    ) {
        let signer = signer_from(seed);
        let root_pub = signer.verifying_key().to_sec1_bytes().to_vec();

        let mut records = Vec::with_capacity(specs.len());
        for (i, spec) in specs.iter().enumerate() {
            let class = class_of(&spec.binding);
            let record_profile = profile(class);
            let payload = GrantRecordPayload {
                format_version: record_profile.format_version(),
                grant_id: format!("{}-{i}", spec.id),
                subject_user: spec.subject.clone(),
                seat_device_uuid: spec.seat.clone(),
                class: class.discriminant(),
                binding: encode_binding(&spec.binding).expect("generated bindings are legal"),
                not_before_unix: spec.not_before,
                expires_at_unix: spec.not_before + spec.window,
                use_count: spec.use_count,
                human_in_loop: spec.human_in_loop,
            };
            let bytes =
                grant_record_signing_bytes(record_profile, payload).expect("record signing bytes");
            let sig: Signature = signer.sign(&bytes);
            records.push(
                assemble_grant_record(record_profile, bytes, sig.to_bytes().to_vec())
                    .expect("assemble record"),
            );
        }

        let set_bytes = grant_set_signing_bytes(
            GRANT_SET_PROFILE_V1,
            seq,
            issued_at,
            None,
            refresh,
            records,
            &root_pub,
        )
        .expect("set signing bytes");
        let sig: Signature = signer.sign(&set_bytes);
        let set = assemble_grant_set(GRANT_SET_PROFILE_V1, set_bytes, sig.to_bytes().to_vec())
            .expect("assemble set");

        let verified =
            verify_grant_set(&set, &root_pub, SEAT).expect("the round trip must verify");
        prop_assert_eq!(verified.seq(), seq);
        prop_assert_eq!(verified.issued_at_unix(), issued_at);
        prop_assert_eq!(verified.refresh_interval_secs(), refresh);
        prop_assert!(verified.scope_device_uuid().is_none());
        prop_assert_eq!(verified.records().len(), specs.len(), "no record may drop");
        for (i, (rec, spec)) in verified.records().iter().zip(&specs).enumerate() {
            let expected_id = format!("{}-{i}", spec.id);
            prop_assert_eq!(rec.grant_id(), expected_id.as_str());
            prop_assert_eq!(rec.subject_user(), spec.subject.as_str());
            prop_assert_eq!(rec.seat_device_uuid(), spec.seat.as_str());
            prop_assert_eq!(rec.class(), class_of(&spec.binding).discriminant());
            prop_assert_eq!(rec.use_count(), spec.use_count);
            prop_assert_eq!(rec.human_in_loop(), spec.human_in_loop);
            prop_assert_eq!(rec.not_before_unix(), spec.not_before);
            prop_assert_eq!(rec.expires_at_unix(), spec.not_before + spec.window);
            // `not_before` is inside the window by construction, so `valid_at`
            // must yield the only type that exposes the binding bytes.
            let current = rec
                .valid_at(spec.not_before)
                .expect("the record is live at its own not_before");
            let decoded = decode_binding(current.profile(), current.binding())
                .expect("a verified record's binding must decode");
            prop_assert_eq!(
                &decoded,
                &spec.binding,
                "the binding the approver saw is the binding read back"
            );
        }
    }
}
