// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The baseline, its anchor and the engine's pure part: `CeremonyTests`'
//! `BaselineCompat`, the anchor rows and the recovery rows,
//! `GrantCeremonyTests`' preflight and grant-anchor rows, and
//! `KeylessMemberTests`' preflight rows. Signing's own rows are session S4's.
//!
//! `tests/vectors/*-swift.json` are the iOS app's own `JSONEncoder` output
//! for the values built here, produced on 2026-12-16 by a scratch build of
//! `Baseline.swift` (with `CeremonyRequest.swift` and `DeviceIdentity.swift`,
//! origin/main f69999aa) and committed unedited: unsorted keys, `/` written
//! as `\/`. The same scratch build decoded this crate's output for the same
//! values to equal values (recorded in the commit that adds them).

use std::collections::{BTreeMap, BTreeSet};

use proxenos_root_ceremony::{
    Baseline, BaselineAnchor, CeremonyError, CeremonyRequest, ExistingMember, GrantBaselineRecord,
    GrantPlaneBaseline, Grants, GrantsReplace, Member, NewMember, StoredBinding,
    StoredProviderScope, StoredRelay, Tombstone, anchor_from_json, anchor_to_json,
    baseline_from_json, baseline_to_json, canonical_digest, preflight, recovery_baseline,
};
use serde_json::Value;

use crate::decode::fixture_uuid;

const FULL_SWIFT: &[u8] = include_bytes!("../vectors/baseline-full-swift.json");
const ANCHOR_SWIFT: &[u8] = include_bytes!("../vectors/anchor-swift.json");
const LEGACY_SWIFT: &[u8] = include_bytes!("../vectors/baseline-legacy-swift.json");

fn s(text: &str) -> String {
    text.to_owned()
}

fn record(
    id: &str,
    class: &str,
    binding: StoredBinding,
    uses: Option<u32>,
    human: bool,
) -> GrantBaselineRecord {
    GrantBaselineRecord {
        grant_id: s(id),
        subject_user: s("user-id"),
        seat_device_uuid: s("odin-id"),
        grant_class: s(class),
        binding,
        not_before_unix: 1_800_000_000,
        expires_at_unix: 1_802_592_000,
        use_count: uses,
        human_in_loop: human,
    }
}

/// The values the Swift vectors encode.
fn full() -> Baseline {
    Baseline {
        last_signed_epoch: 12,
        members: vec![
            Member::new("odin-id", &"11".repeat(32), Some(&"c1".repeat(32))),
            Member::new("relay-id", &"22".repeat(32), None),
        ],
        signed_request_digests: BTreeMap::from([(s("abc"), 11), (s("def"), 12)]),
        relays: Some(vec![
            StoredRelay {
                name: s("fsn1"),
                url: s("https://fsn1.relay.proxenos.systems"),
                region: Some(s("eu-fsn1")),
            },
            StoredRelay {
                name: s("hel1"),
                url: s("https://hel1.relay.proxenos.systems"),
                region: None,
            },
        ]),
        petnames: Some(BTreeMap::from([(s("odin-id"), s("odin"))])),
        tombstones: Some(vec![
            Tombstone {
                uuid: s("mac-id"),
                last_petname: Some(s("mac")),
            },
            Tombstone {
                uuid: s("pub-id"),
                last_petname: None,
            },
        ]),
        grants: Some(GrantPlaneBaseline {
            last_signed_seq: 3,
            records: vec![
                record(
                    "adm-1",
                    "ssh-admission",
                    StoredBinding::SshAdmission {
                        dialer_device_uuids: vec![s("odin-id")],
                        target_services: vec![s("ssh")],
                    },
                    None,
                    false,
                ),
                record(
                    "egress-1",
                    "inference-egress",
                    StoredBinding::InferenceEgress {
                        provider_scopes: vec![StoredProviderScope {
                            provider: s("openai_compatible"),
                            any_endpoint_host: false,
                            endpoint_host: s("api.groq.com"),
                            any_model: false,
                            models: vec![s("alpha")],
                        }],
                        any_request_class: true,
                        request_classes: vec![],
                    },
                    Some(500),
                    false,
                ),
                record(
                    "sign-1",
                    "ssh-signing",
                    StoredBinding::SshSigning {
                        allow_self_requester: true,
                        requester_device_uuids: vec![],
                        key_fingerprints: vec![s(
                            "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                        )],
                        kinds: vec![s("userauth")],
                        any_user: true,
                        users: vec![],
                        any_destination: true,
                        dest_hostkey_fingerprints: vec![],
                        allow_unbound_destination: false,
                        sshsig_namespaces: vec![],
                    },
                    None,
                    true,
                ),
            ],
            refresh_interval_secs: Some(604_800),
            last_issued_at_unix: Some(1_800_000_100),
            rebuilt_from_anchor_at_seq: None,
            revoked_ids: Some(BTreeMap::from([(s("gone-1"), 2)])),
        }),
        known_user_ids: Some(BTreeMap::from([(s("user-id"), s("1"))])),
    }
}

fn anchor_value() -> BaselineAnchor {
    BaselineAnchor {
        last_signed_epoch: 12,
        signed_request_digest_keys: BTreeSet::from([s("abc"), s("def")]),
        tombstone_uuids: BTreeSet::from([s("mac-id")]),
        last_signed_grant_seq: Some(3),
    }
}

fn legacy() -> Baseline {
    Baseline {
        last_signed_epoch: 3,
        members: vec![Member::new("mac", &"11".repeat(32), None)],
        signed_request_digests: BTreeMap::from([(s("abc"), 2)]),
        relays: None,
        petnames: None,
        tombstones: None,
        grants: None,
        known_user_ids: None,
    }
}

/// Every key, recursively, of a JSON value: the key sets two encoders must
/// share.
fn key_paths(value: &Value, prefix: &str, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let path = format!("{prefix}/{key}");
                out.insert(path.clone());
                key_paths(child, &path, out);
            }
        }
        Value::Array(items) => {
            for child in items {
                key_paths(child, &format!("{prefix}[]"), out);
            }
        }
        _ => {}
    }
}

#[test]
fn baseline_json_reads_swift_encoder_output() {
    assert_eq!(baseline_from_json(FULL_SWIFT).expect("reads"), full());
    assert_eq!(
        anchor_from_json(ANCHOR_SWIFT).expect("reads"),
        anchor_value()
    );
    assert_eq!(baseline_from_json(LEGACY_SWIFT).expect("reads"), legacy());
    // The vector is Swift's: its `/` is escaped, which this crate never
    // writes.
    assert!(FULL_SWIFT.windows(2).any(|pair| pair == b"\\/"));
}

#[test]
fn baseline_json_round_trips_and_omits_absent_optionals() {
    for (value, swift) in [(full(), FULL_SWIFT), (legacy(), LEGACY_SWIFT)] {
        let ours = baseline_to_json(&value);
        assert_eq!(baseline_from_json(&ours).expect("reads"), value);
        let mut ours_keys = BTreeSet::new();
        key_paths(&serde_json::from_slice(&ours).unwrap(), "", &mut ours_keys);
        let mut swift_keys = BTreeSet::new();
        key_paths(&serde_json::from_slice(swift).unwrap(), "", &mut swift_keys);
        assert_eq!(ours_keys, swift_keys);
        let text = String::from_utf8(ours).unwrap();
        assert!(!text.contains("null"));
        assert!(!text.contains("\\/"));
    }
    let ours = anchor_to_json(&anchor_value());
    assert_eq!(anchor_from_json(&ours).expect("reads"), anchor_value());
    let mut ours_keys = BTreeSet::new();
    key_paths(&serde_json::from_slice(&ours).unwrap(), "", &mut ours_keys);
    let mut swift_keys = BTreeSet::new();
    key_paths(
        &serde_json::from_slice(ANCHOR_SWIFT).unwrap(),
        "",
        &mut swift_keys,
    );
    assert_eq!(ours_keys, swift_keys);
}

/// `BaselineCompat`: an older record reads with each later field `None`,
/// and a recorded-empty optional stays distinct from never-recorded.
#[test]
fn an_older_record_reads_with_later_fields_absent() {
    let legacy = format!(
        r#"{{"lastSignedEpoch": 3, "members": [{{"name": "mac", "endpoint_id": "{}"}}], "signedRequestDigests": {{"abc": 2}}}}"#,
        "11".repeat(32)
    );
    let decoded = baseline_from_json(legacy.as_bytes()).unwrap();
    assert_eq!(decoded.members[0].capability_pubkey_hex, None);
    assert!(decoded.relays.is_none() && decoded.petnames.is_none());
    assert!(decoded.tombstones.is_none() && decoded.grants.is_none());
    assert!(decoded.known_user_ids.is_none());

    let mut emptied = full();
    emptied.petnames = Some(BTreeMap::new());
    emptied.tombstones = Some(Vec::new());
    emptied.relays = Some(Vec::new());
    emptied.grants.as_mut().unwrap().records.clear();
    let decoded = baseline_from_json(&baseline_to_json(&emptied)).unwrap();
    assert_eq!(decoded.petnames, Some(BTreeMap::new()));
    assert_eq!(decoded.tombstones, Some(Vec::new()));
    assert_eq!(decoded.relays, Some(Vec::new()));
    assert_eq!(decoded.grants.unwrap().records, Vec::new());

    // A stored empty key is no key, as Swift's initializer makes it.
    let empty_key = format!(
        r#"{{"lastSignedEpoch": 1, "members": [{{"name": "a", "endpoint_id": "{}", "capability_pubkey": ""}}], "signedRequestDigests": {{}}}}"#,
        "11".repeat(32)
    );
    assert_eq!(
        baseline_from_json(empty_key.as_bytes()).unwrap().members[0].capability_pubkey_hex,
        None
    );
}

// --- The anchor -------------------------------------------------------------

fn baseline(epoch: u64, digests: &[(&str, u64)], tombstones: &[&str]) -> Baseline {
    Baseline {
        last_signed_epoch: epoch,
        members: Vec::new(),
        signed_request_digests: digests.iter().map(|(k, v)| (s(k), *v)).collect(),
        relays: None,
        petnames: None,
        tombstones: (!tombstones.is_empty()).then(|| {
            tombstones
                .iter()
                .map(|uuid| Tombstone {
                    uuid: s(uuid),
                    last_petname: None,
                })
                .collect()
        }),
        grants: None,
        known_user_ids: None,
    }
}

fn anchor(epoch: u64, digests: &[&str], tombstones: &[&str]) -> BaselineAnchor {
    BaselineAnchor {
        last_signed_epoch: epoch,
        signed_request_digest_keys: digests.iter().map(|k| s(k)).collect(),
        tombstone_uuids: tombstones.iter().map(|k| s(k)).collect(),
        last_signed_grant_seq: None,
    }
}

#[test]
fn an_epoch_regression_refuses_on_its_own() {
    let anchor = anchor(5, &[], &[]);
    assert!(
        anchor
            .regression(&baseline(4, &[], &[]))
            .is_some_and(|r| r.contains("epoch"))
    );
    assert_eq!(anchor.regression(&baseline(5, &[], &[])), None);
    assert_eq!(anchor.regression(&baseline(6, &[], &[])), None);
}

#[test]
fn a_ledger_shrink_or_substitution_refuses() {
    let anchor = anchor(0, &["a", "b"], &[]);
    let replay = |b: Baseline| anchor.regression(&b).is_some_and(|r| r.contains("replay"));
    assert!(replay(baseline(0, &[("a", 1)], &[])));
    assert!(replay(baseline(0, &[("a", 1), ("c", 2)], &[])));
    assert_eq!(
        anchor.regression(&baseline(0, &[("a", 1), ("b", 2), ("c", 3)], &[])),
        None
    );
}

#[test]
fn a_tombstone_shrink_refuses() {
    let uuid = fixture_uuid("dev-t");
    let anchor = anchor(0, &[], &[&uuid]);
    assert!(
        anchor
            .regression(&baseline(0, &[], &[]))
            .is_some_and(|r| r.contains("tombstone"))
    );
    assert_eq!(anchor.regression(&baseline(0, &[], &[&uuid])), None);
}

#[test]
fn the_regression_texts_read_as_ios_writes_them() {
    let anchor = BaselineAnchor {
        last_signed_grant_seq: Some(5),
        ..anchor(5, &["a", "b"], &["t"])
    };
    assert_eq!(
        anchor.regression(&baseline(4, &[], &[])).unwrap(),
        "last-signed epoch went backwards (4 < the recorded high-water 5)"
    );
    let mut seq = baseline(5, &[], &[]);
    seq.grants = Some(GrantPlaneBaseline {
        last_signed_seq: 3,
        records: Vec::new(),
        refresh_interval_secs: None,
        last_issued_at_unix: None,
        rebuilt_from_anchor_at_seq: None,
        revoked_ids: None,
    });
    assert_eq!(
        anchor.regression(&seq).unwrap(),
        "the last-signed grant seq went backwards (3 < the recorded high-water 5)"
    );
    // Losing the whole grant record is the same regression, from 0.
    assert_eq!(
        anchor.regression(&baseline(5, &[], &[])).unwrap(),
        "the last-signed grant seq went backwards (0 < the recorded high-water 5)"
    );
    let mut ledger = seq.clone();
    ledger.grants.as_mut().unwrap().last_signed_seq = 5;
    assert_eq!(
        anchor.regression(&ledger).unwrap(),
        "the replay ledger lost 2 recorded entr(ies) — a rolled-back ledger re-arms replay"
    );
    ledger.signed_request_digests = BTreeMap::from([(s("a"), 1), (s("b"), 2)]);
    assert_eq!(
        anchor.regression(&ledger).unwrap(),
        "the tombstone set lost 1 retired identit(ies) — a shrunken tombstone set re-arms \
         identity reuse"
    );
}

#[test]
fn advanced_is_a_monotonic_union() {
    let advanced = anchor(5, &["a"], &["t"]).advanced(&baseline(4, &[("b", 4)], &["u"]));
    assert_eq!(advanced.last_signed_epoch, 5);
    assert_eq!(
        advanced.signed_request_digest_keys,
        BTreeSet::from([s("a"), s("b")])
    );
    assert_eq!(advanced.tombstone_uuids, BTreeSet::from([s("t"), s("u")]));
    assert_eq!(advanced.last_signed_grant_seq, None);
    let mut granted = baseline(4, &[], &[]);
    granted.grants = Some(GrantPlaneBaseline {
        last_signed_seq: 2,
        records: Vec::new(),
        refresh_interval_secs: None,
        last_issued_at_unix: None,
        rebuilt_from_anchor_at_seq: None,
        revoked_ids: None,
    });
    assert_eq!(
        anchor(0, &[], &[]).advanced(&granted).last_signed_grant_seq,
        Some(2)
    );
}

// --- Recovery ---------------------------------------------------------------

#[test]
fn recovery_seeds_from_the_anchor_and_floors_the_confirmation() {
    assert_eq!(recovery_baseline(None, None, None), None);
    let anchor = BaselineAnchor {
        last_signed_grant_seq: Some(4),
        ..anchor(9, &["d1"], &["t2", "t1"])
    };
    // A confirmation below the anchor's high-water never lowers it.
    let rebuilt = recovery_baseline(Some(&anchor), Some(3), Some(1)).unwrap();
    assert_eq!(rebuilt.last_signed_epoch, 9);
    assert!(rebuilt.members.is_empty());
    assert_eq!(
        rebuilt.signed_request_digests,
        BTreeMap::from([(s("d1"), 0)])
    );
    let tombstones: Vec<_> = rebuilt
        .tombstones
        .unwrap()
        .into_iter()
        .map(|t| (t.uuid, t.last_petname))
        .collect();
    assert_eq!(tombstones, [(s("t1"), None), (s("t2"), None)]);
    let grants = rebuilt.grants.unwrap();
    assert_eq!(grants.last_signed_seq, 4);
    assert!(grants.records.is_empty());
    assert_eq!(grants.rebuilt_from_anchor_at_seq, Some(4));
    // Above it, the confirmation wins; bare loss takes both confirmations.
    let raised = recovery_baseline(Some(&anchor), Some(20), Some(6)).unwrap();
    assert_eq!(raised.last_signed_epoch, 20);
    assert_eq!(raised.grants.unwrap().last_signed_seq, 6);
    let bare = recovery_baseline(None, Some(7), Some(0)).unwrap();
    assert_eq!(bare.last_signed_epoch, 7);
    assert_eq!(bare.tombstones, None);
    assert_eq!(bare.grants.unwrap().rebuilt_from_anchor_at_seq, Some(0));
    let epoch_only = recovery_baseline(None, Some(7), None).unwrap();
    assert_eq!(epoch_only.grants, None);
}

// --- Preflight ----------------------------------------------------------------

fn request(
    existing: Vec<ExistingMember>,
    new: Vec<NewMember>,
    id: &str,
    epoch: u64,
) -> CeremonyRequest {
    CeremonyRequest {
        version: 5,
        ceremony_id: s(id),
        installed_epoch: epoch,
        existing,
        new,
        relays: Vec::new(),
        grants: Grants::None,
    }
}

fn existing(mnemonic: &str, fill: &str, key: Option<&str>) -> ExistingMember {
    ExistingMember::new(&fixture_uuid(mnemonic), &fill.repeat(32), key)
}

#[test]
fn preflight_mirrors_the_recovery_semantics() {
    let seed =
        recovery_baseline(Some(&anchor(5, &[], &[&fixture_uuid("dev-t")])), None, None).unwrap();
    let blanket = preflight(
        &request(vec![existing("dev-a", "aa", None)], vec![], "x", 5),
        Some(&seed),
        true,
    );
    assert_eq!(blanket.len(), 1);
    assert!(blanket[0].contains("no baseline"));
    let floor = preflight(
        &request(
            vec![],
            vec![NewMember::new(&"11".repeat(32), None, None)],
            "y",
            6,
        ),
        Some(&seed),
        true,
    );
    assert_eq!(floor.len(), 1);
    assert!(floor[0].contains("given as 6, but this phone would sign epoch 6 next"));
}

#[test]
fn preflight_lists_each_member_refusal_in_signing_order() {
    let mut record = baseline(4, &[], &[&fixture_uuid("dev-t")]);
    record.members = vec![Member::new(&fixture_uuid("dev-a"), &"aa".repeat(32), None)];
    let request = request(
        vec![
            existing("dev-t", "bb", None),
            existing("dev-x", "cc", None),
            existing("dev-a", "aa", None),
        ],
        vec![],
        "z",
        9,
    );
    assert_eq!(
        preflight(&request, Some(&record), false),
        [
            CeremonyError::EpochBehindFleet {
                signing: 5,
                installed: 9
            }
            .to_string(),
            CeremonyError::IdentityTombstoned(fixture_uuid("dev-t")).to_string(),
            CeremonyError::ExistingNotInBaseline(fixture_uuid("dev-x")).to_string(),
        ]
    );
    // No baseline at all: existing members refuse by the loss text.
    assert_eq!(
        preflight(&request, None, false),
        [CeremonyError::ExistingMembersWithoutBaseline.to_string()]
    );
}

#[test]
fn preflight_refuses_a_replayed_request_with_its_epoch() {
    let request = request(vec![existing("dev-a", "aa", None)], vec![], "r", 0);
    let mut record = baseline(4, &[], &[]);
    record.members = vec![Member::new(&fixture_uuid("dev-a"), &"aa".repeat(32), None)];
    record
        .signed_request_digests
        .insert(canonical_digest(&request), 3);
    assert_eq!(
        preflight(&request, Some(&record), false),
        [CeremonyError::AlreadySigned { epoch: 3 }.to_string()]
    );
    record
        .signed_request_digests
        .insert(canonical_digest(&request), 0);
    assert_eq!(
        preflight(&request, Some(&record), false),
        [CeremonyError::AlreadySigned { epoch: 0 }.to_string()]
    );
}

/// `KeylessMemberTests`: a key the record holds, dropped by the request,
/// refuses at import, named by the trimmed local name, else the uuid.
#[test]
fn a_dropped_capability_key_refuses_named_by_its_local_name() {
    let uuid = fixture_uuid("dev-a");
    let keyed = |petname: Option<&str>| {
        let mut record = baseline(3, &[], &[]);
        record.members = vec![Member::new(&uuid, &"aa".repeat(32), Some(&"c1".repeat(32)))];
        record.petnames = petname.map(|name| BTreeMap::from([(uuid.clone(), s(name))]));
        record
    };
    for spelling in [None, Some("")] {
        let dropped = request(vec![existing("dev-a", "aa", spelling)], vec![], "k", 3);
        assert!(
            preflight(&dropped, Some(&keyed(Some("odin"))), false)
                .contains(&CeremonyError::CapabilityKeyRemoved(s("odin")).to_string())
        );
        for petname in [None, Some(""), Some("  ")] {
            assert!(
                preflight(&dropped, Some(&keyed(petname)), false)
                    .contains(&CeremonyError::CapabilityKeyRemoved(uuid.clone()).to_string())
            );
        }
    }
    // Keyless to keyless, and keyed carried with its key: nothing refused.
    let mut keyless = baseline(3, &[], &[]);
    keyless.members = vec![Member::new(&uuid, &"aa".repeat(32), None)];
    let carried = request(vec![existing("dev-a", "bb", None)], vec![], "c", 3);
    assert!(preflight(&carried, Some(&keyless), false).is_empty());
    let kept = request(
        vec![existing("dev-a", "aa", Some(&"c1".repeat(32)))],
        vec![],
        "k2",
        3,
    );
    assert!(preflight(&kept, Some(&keyed(None)), false).is_empty());
}

/// `GrantCeremonyTests`: the grant floor and each seat rule, at import.
#[test]
fn preflight_surfaces_the_grant_refusals() {
    let seat = fixture_uuid("seat-a");
    let mut record = baseline(0, &[], &[&fixture_uuid("dev-t")]);
    record.members = vec![
        Member::new(&seat, &"11".repeat(32), None),
        Member::new(&fixture_uuid("leave"), &"22".repeat(32), None),
    ];
    record.grants = Some(GrantPlaneBaseline {
        last_signed_seq: 1,
        records: Vec::new(),
        refresh_interval_secs: None,
        last_issued_at_unix: None,
        rebuilt_from_anchor_at_seq: None,
        revoked_ids: None,
    });
    let admission = |id: &str, on: &str| {
        let json = serde_json::json!({
            "op": "replace", "installed_seq": 0, "records": [{
                "grant_id": id, "subject_user": fixture_uuid("user"), "seat_device_uuid": on,
                "class": "ssh-admission",
                "binding": {"dialer_device_uuids": [on], "target_services": ["ssh"]},
                "not_before_unix": 1, "expires_at_unix": 2, "human_in_loop": false,
            }]
        });
        json
    };
    let mut records = Vec::new();
    for (id, on) in [
        ("on-seat", seat.clone()),
        ("ghost", fixture_uuid("ghost")),
        ("retired", fixture_uuid("dev-t")),
        ("leaving", fixture_uuid("leave")),
    ] {
        let block = admission(id, &on);
        records.push(block["records"][0].clone());
    }
    // The floor's edge: this phone would sign seq 2, the one installed.
    let full_request = serde_json::json!({
        "version": 5, "ceremony_id": "g", "installed_epoch": 0,
        "existing": [{"uuid": seat, "endpoint_id": "11".repeat(32)}],
        "new": [], "relays": [],
        "grants": {"op": "replace", "installed_seq": 2, "records": records},
    });
    let request =
        proxenos_root_ceremony::decode_request(&serde_json::to_vec(&full_request).unwrap())
            .expect("decodes");
    let refusals = preflight(&request, Some(&record), false);
    assert_eq!(
        refusals,
        [
            CeremonyError::GrantSeqBehindFleet {
                signing: 2,
                installed: 2
            }
            .to_string(),
            CeremonyError::GrantSeatNotInCeremony {
                grant_id: s("ghost"),
                uuid: fixture_uuid("ghost")
            }
            .to_string(),
            CeremonyError::GrantSeatTombstoned {
                grant_id: s("retired"),
                uuid: fixture_uuid("dev-t")
            }
            .to_string(),
            CeremonyError::GrantSeatLeavingFleet {
                grant_id: s("leaving"),
                uuid: fixture_uuid("leave")
            }
            .to_string(),
        ]
    );
    let Grants::Replace(GrantsReplace { records, .. }) = &request.grants else {
        panic!("replace")
    };
    assert_eq!(records.len(), 4);
}
