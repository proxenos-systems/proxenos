// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property tests for the request decode.
//!
//! The app's composer (`app/src-tauri/src/ceremony.rs`) emits only
//! ceiling-only requests with grants `none`; its property test lives beside
//! it (`app/src-tauri/src/ceremony_proptest.rs`). Grants `replace` requests
//! are emitted only by the spike's composer, outside the workspace, so this
//! file generates valid ones itself and serializes them with serde_json: a
//! stand-in for that composer, not the composer.

use proptest::prelude::*;
use proxenos_grants::{
    Binding, InferenceEgressBindingV1, ProviderScopeV1, SshAdmissionBindingV1, SshSigningBindingV1,
};
use proxenos_root_ceremony::{
    CeremonyRequest, ExistingMember, GrantClass, GrantRecord, Grants, GrantsReplace, NewMember,
    canonical_digest, decode_request,
};
use serde_json::{Value, json};

const JSON_SAFE_MAX: u64 = (1 << 53) - 1;

fn uuid(tag: u8, tail: u32) -> String {
    format!("00000000-0000-4000-8000-{tag:04x}{tail:08x}")
}

fn sorted_unique(mut items: Vec<String>) -> Vec<String> {
    items.sort();
    items.dedup();
    items
}

fn names(prefix: &'static str, max: usize) -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(0u16..500, 1..=max).prop_map(move |ids| {
        sorted_unique(ids.into_iter().map(|id| format!("{prefix}{id}")).collect())
    })
}

/// `SHA256:` and 43 base64 characters whose last sextet's low bits are 0.
fn fingerprint() -> impl Strategy<Value = String> {
    let body = "[A-Za-z0-9+/]{42}";
    (body, prop::sample::select(b"AEIMQUYcgkosw048".to_vec()))
        .prop_map(|(body, last)| format!("SHA256:{body}{}", last as char))
}

fn admission() -> impl Strategy<Value = Binding> {
    prop::collection::vec(any::<u32>(), 1..=3).prop_map(|tails| {
        Binding::SshAdmissionV1(SshAdmissionBindingV1 {
            dialer_device_uuids: sorted_unique(tails.into_iter().map(|t| uuid(1, t)).collect()),
            target_services: vec!["ssh".to_owned()],
        })
    })
}

fn signing() -> impl Strategy<Value = Binding> {
    (
        any::<bool>(),
        prop::collection::vec(any::<u32>(), 0..=2),
        prop::collection::vec(fingerprint(), 1..=2),
        prop::sample::select(vec![(true, false), (false, true), (true, true)]),
        any::<bool>(),
        names("user", 2),
        0u8..3,
        prop::collection::vec(fingerprint(), 1..=2),
        names("ns", 2),
    )
        .prop_map(
            |(self_req, requesters, keys, (userauth, sshsig), any_user, users, dest, dests, ns)| {
                let requester_device_uuids =
                    sorted_unique(requesters.into_iter().map(|t| uuid(2, t)).collect());
                let allow_self_requester = self_req || requester_device_uuids.is_empty();
                let mut kinds = Vec::new();
                if sshsig {
                    kinds.push("sshsig".to_owned());
                }
                if userauth {
                    kinds.push("userauth".to_owned());
                }
                let (any_destination, dest_hostkey_fingerprints, allow_unbound_destination) =
                    match (userauth, dest) {
                        (false, _) => (false, Vec::new(), false),
                        (true, 0) => (true, Vec::new(), false),
                        (true, 1) => (false, sorted_unique(dests), false),
                        (true, _) => (false, Vec::new(), true),
                    };
                Binding::SshSigningV1(SshSigningBindingV1 {
                    allow_self_requester,
                    requester_device_uuids,
                    key_fingerprints: sorted_unique(keys),
                    kinds,
                    any_user: userauth && any_user,
                    users: if userauth && !any_user {
                        users
                    } else {
                        Vec::new()
                    },
                    any_destination,
                    dest_hostkey_fingerprints,
                    allow_unbound_destination,
                    sshsig_namespaces: if sshsig { ns } else { Vec::new() },
                })
            },
        )
}

fn scope() -> impl Strategy<Value = (bool, String, bool, Vec<String>)> {
    (
        any::<bool>(),
        "[a-z0-9]{1,12}(\\.[a-z0-9]{1,12}){0,2}",
        any::<bool>(),
        names("model-", 4),
    )
}

fn egress() -> impl Strategy<Value = Binding> {
    (
        prop::collection::vec(scope(), 1..=3),
        any::<bool>(),
        prop::sample::subsequence(vec!["frontier", "large", "mid", "small"], 1..=4),
    )
        .prop_map(|(scopes, any_class, classes)| {
            let provider_scopes = scopes
                .into_iter()
                .enumerate()
                .map(
                    |(index, (any_host, host, any_model, models))| ProviderScopeV1 {
                        provider: format!("provider{index}"),
                        any_endpoint_host: any_host,
                        endpoint_host: if any_host { String::new() } else { host },
                        any_model,
                        models: if any_model { Vec::new() } else { models },
                    },
                )
                .collect();
            Binding::InferenceEgressV1(InferenceEgressBindingV1 {
                provider_scopes,
                any_request_class: any_class,
                request_classes: if any_class {
                    Vec::new()
                } else {
                    classes.into_iter().map(str::to_owned).collect()
                },
            })
        })
}

fn record(index: usize) -> impl Strategy<Value = GrantRecord> {
    (
        prop_oneof![admission(), signing(), egress()],
        any::<u32>(),
        any::<u32>(),
        0u64..(1 << 40),
        1u64..=90 * 24 * 3600,
        prop::option::of(1u32..),
        any::<bool>(),
    )
        .prop_map(
            move |(binding, subject, seat, not_before, window, use_count, human)| {
                let grant_class = match binding {
                    Binding::SshAdmissionV1(_) => GrantClass::SshAdmission,
                    Binding::SshSigningV1(_) => GrantClass::SshSigning,
                    Binding::InferenceEgressV1(_) => GrantClass::InferenceEgress,
                };
                GrantRecord {
                    grant_id: format!("g-{index}"),
                    subject_user: uuid(3, subject),
                    seat_device_uuid: uuid(4, seat),
                    grant_class,
                    binding,
                    not_before_unix: not_before,
                    expires_at_unix: not_before + window,
                    use_count,
                    human_in_loop: human,
                }
            },
        )
}

fn binding_json(binding: &Binding) -> Value {
    match binding {
        Binding::SshAdmissionV1(b) => json!({
            "dialer_device_uuids": b.dialer_device_uuids,
            "target_services": b.target_services,
        }),
        Binding::SshSigningV1(b) => json!({
            "allow_self_requester": b.allow_self_requester,
            "requester_device_uuids": b.requester_device_uuids,
            "key_fingerprints": b.key_fingerprints,
            "kinds": b.kinds,
            "any_user": b.any_user,
            "users": b.users,
            "any_destination": b.any_destination,
            "dest_hostkey_fingerprints": b.dest_hostkey_fingerprints,
            "allow_unbound_destination": b.allow_unbound_destination,
            "sshsig_namespaces": b.sshsig_namespaces,
        }),
        Binding::InferenceEgressV1(b) => json!({
            "provider_scopes": b.provider_scopes.iter().map(|s| json!({
                "provider": s.provider,
                "any_endpoint_host": s.any_endpoint_host,
                "endpoint_host": s.endpoint_host,
                "any_model": s.any_model,
                "models": s.models,
            })).collect::<Vec<_>>(),
            "any_request_class": b.any_request_class,
            "request_classes": b.request_classes,
        }),
    }
}

fn record_json(record: &GrantRecord) -> Value {
    let mut value = json!({
        "grant_id": record.grant_id,
        "subject_user": record.subject_user,
        "seat_device_uuid": record.seat_device_uuid,
        "class": record.grant_class.as_str(),
        "binding": binding_json(&record.binding),
        "not_before_unix": record.not_before_unix,
        "expires_at_unix": record.expires_at_unix,
        "human_in_loop": record.human_in_loop,
    });
    if let Some(uses) = record.use_count {
        value["use_count"] = json!(uses);
    }
    value
}

fn hex32(tag: u8, index: usize, fill: u8) -> String {
    let mut bytes = [fill; 32];
    bytes[0] = tag;
    bytes[1] = index as u8;
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn request() -> impl Strategy<Value = CeremonyRequest> {
    (
        "[a-z0-9-]{1,36}",
        any::<u64>(),
        prop::collection::vec((any::<u32>(), any::<u8>(), any::<bool>()), 0..=4),
        prop::collection::vec(
            (any::<u8>(), any::<bool>(), prop::option::of("[a-z]{1,10}")),
            0..=4,
        ),
        0u64..=JSON_SAFE_MAX,
        prop::option::of(1u64..=JSON_SAFE_MAX),
        prop::collection::vec(any::<u8>(), 0..=4),
    )
        .prop_filter("at least one member", |(_, _, existing, new, ..)| {
            !(existing.is_empty() && new.is_empty())
        })
        .prop_flat_map(|(id, epoch, existing, new, seq, refresh, record_count)| {
            let records: Vec<_> = (0..record_count.len()).map(record).collect();
            (
                Just((id, epoch, existing, new, seq, refresh)),
                records,
                any::<bool>(),
            )
        })
        .prop_map(
            |((id, epoch, existing, new, seq, refresh), records, replace)| {
                let existing = existing
                    .into_iter()
                    .enumerate()
                    .map(|(i, (tail, fill, keyed))| {
                        let key = hex32(0xc0, i, fill);
                        ExistingMember::new(
                            &uuid(i as u8, tail),
                            &hex32(0xe0, i, fill),
                            keyed.then_some(key.as_str()),
                        )
                    })
                    .collect();
                let new = new
                    .into_iter()
                    .enumerate()
                    .map(|(i, (fill, keyed, petname))| {
                        let key = hex32(0xd0, i, fill);
                        NewMember::new(
                            &hex32(0xf0, i, fill),
                            keyed.then_some(key.as_str()),
                            petname.as_deref(),
                        )
                    })
                    .collect();
                CeremonyRequest {
                    version: 5,
                    ceremony_id: id,
                    installed_epoch: epoch,
                    existing,
                    new,
                    relays: Vec::new(),
                    grants: if replace {
                        Grants::Replace(GrantsReplace {
                            installed_seq: seq,
                            refresh_interval_secs: refresh,
                            records,
                        })
                    } else {
                        Grants::None
                    },
                }
            },
        )
}

fn request_json(request: &CeremonyRequest) -> Value {
    let grants = match &request.grants {
        Grants::None => json!({"op": "none"}),
        Grants::Replace(replace) => {
            let mut grants = json!({
                "op": "replace",
                "installed_seq": replace.installed_seq,
                "records": replace.records.iter().map(record_json).collect::<Vec<_>>(),
            });
            if let Some(refresh) = replace.refresh_interval_secs {
                grants["refresh_interval_secs"] = json!(refresh);
            }
            grants
        }
    };
    json!({
        "version": request.version,
        "ceremony_id": request.ceremony_id,
        "installed_epoch": request.installed_epoch,
        "existing": request.existing.iter().map(|m| {
            let mut v = json!({"uuid": m.uuid, "endpoint_id": m.endpoint_id_hex});
            if let Some(key) = &m.capability_pubkey_hex {
                v["capability_pubkey"] = json!(key);
            }
            v
        }).collect::<Vec<_>>(),
        "new": request.new.iter().map(|m| {
            let mut v = json!({"endpoint_id": m.endpoint_id_hex});
            if let Some(key) = &m.capability_pubkey_hex {
                v["capability_pubkey"] = json!(key);
            }
            if let Some(name) = &m.proposed_petname {
                v["proposed_petname"] = json!(name);
            }
            v
        }).collect::<Vec<_>>(),
        "relays": [],
        "grants": grants,
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// Every valid request decodes to exactly the fields it was built from.
    #[test]
    fn a_valid_request_decodes_to_its_fields(request in request()) {
        let bytes = serde_json::to_vec_pretty(&request_json(&request)).unwrap();
        match decode_request(&bytes) {
            Ok(decoded) => prop_assert_eq!(decoded, request),
            Err(error) => prop_assert!(false, "refused: {error}"),
        }
    }

    /// Member and record order is not part of the ceremony.
    #[test]
    fn the_digest_ignores_order(request in request()) {
        let mut reversed = request.clone();
        reversed.existing.reverse();
        reversed.new.reverse();
        if let Grants::Replace(replace) = &mut reversed.grants {
            replace.records.reverse();
        }
        prop_assert_eq!(canonical_digest(&request), canonical_digest(&reversed));
    }
}
