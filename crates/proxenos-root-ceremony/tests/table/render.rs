// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The render fixture, judged by this crate: its 5 set-level rows and 6
//! grant cards reproduce exactly, in order (`GrantVectorTests`'
//! `theRenderFixtureRowsMatchTheViewModel` is the iOS judge of the same
//! file). As there, each card's record is built directly as the baseline
//! holds it: the fixture writes an absent budget as `"use_count": null`,
//! which a request may not.

use std::collections::BTreeMap;

use proxenos_root_ceremony::{
    GrantBaselineRecord, GrantCard, SCOPE_ROW, StoredBinding, StoredProviderScope, UNTOUCHED_ROW,
    cadence_row, seq_row,
};
use serde_json::Value;

const FIXTURE: &[u8] =
    include_bytes!("../../../proxenos-grants/tests/vectors/grant-approval-render-v1.json");

fn fixture() -> Value {
    serde_json::from_slice(FIXTURE).expect("the fixture is JSON")
}

fn strings(value: &Value) -> Vec<String> {
    serde_json::from_value(value.clone()).expect("a string list")
}

fn flag(value: &Value) -> bool {
    value.as_bool().expect("a bool")
}

/// The fixture's record (wire key names) as the baseline holds it.
pub(crate) fn baseline_record(record: &Value) -> GrantBaselineRecord {
    let b = &record["binding"];
    let class = record["class"].as_str().unwrap();
    let binding = match class {
        "ssh-admission" => StoredBinding::SshAdmission {
            dialer_device_uuids: strings(&b["dialer_device_uuids"]),
            target_services: strings(&b["target_services"]),
        },
        "ssh-signing" => StoredBinding::SshSigning {
            allow_self_requester: flag(&b["allow_self_requester"]),
            requester_device_uuids: strings(&b["requester_device_uuids"]),
            key_fingerprints: strings(&b["key_fingerprints"]),
            kinds: strings(&b["kinds"]),
            any_user: flag(&b["any_user"]),
            users: strings(&b["users"]),
            any_destination: flag(&b["any_destination"]),
            dest_hostkey_fingerprints: strings(&b["dest_hostkey_fingerprints"]),
            allow_unbound_destination: flag(&b["allow_unbound_destination"]),
            sshsig_namespaces: strings(&b["sshsig_namespaces"]),
        },
        "inference-egress" => StoredBinding::InferenceEgress {
            provider_scopes: b["provider_scopes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| StoredProviderScope {
                    provider: s["provider"].as_str().unwrap().to_owned(),
                    any_endpoint_host: flag(&s["any_endpoint_host"]),
                    endpoint_host: s["endpoint_host"].as_str().unwrap().to_owned(),
                    any_model: flag(&s["any_model"]),
                    models: strings(&s["models"]),
                })
                .collect(),
            any_request_class: flag(&b["any_request_class"]),
            request_classes: strings(&b["request_classes"]),
        },
        other => panic!("unknown class {other}"),
    };
    GrantBaselineRecord {
        grant_id: record["grant_id"].as_str().unwrap().to_owned(),
        subject_user: record["subject_user"].as_str().unwrap().to_owned(),
        seat_device_uuid: record["seat_device_uuid"].as_str().unwrap().to_owned(),
        grant_class: class.to_owned(),
        binding,
        not_before_unix: record["not_before_unix"].as_u64().unwrap(),
        expires_at_unix: record["expires_at_unix"].as_u64().unwrap(),
        use_count: record["use_count"]
            .as_u64()
            .map(|n| u32::try_from(n).unwrap()),
        human_in_loop: flag(&record["human_in_loop"]),
    }
}

#[test]
fn the_set_level_rows_reproduce() {
    let set = &fixture()["set_rows"];
    assert_eq!(
        cadence_row(set["cadence_declared"]["refresh_interval_secs"].as_u64()),
        set["cadence_declared"]["row"]
    );
    assert_eq!(cadence_row(None), set["cadence_absent"]);
    assert_eq!(SCOPE_ROW, set["scope_row"]);
    assert_eq!(UNTOUCHED_ROW, set["untouched_row"]);
    assert_eq!(
        seq_row(
            set["seq_row"]["old_seq"].as_u64().unwrap(),
            set["seq_row"]["new_seq"].as_u64().unwrap()
        ),
        set["seq_row"]["row"]
    );
}

#[test]
fn every_card_reproduces_in_order() {
    let fixture = fixture();
    let cards = fixture["cards"].as_array().unwrap();
    assert_eq!(cards.len(), 6);
    for card in cards {
        let name = card["name"].as_str().unwrap();
        let petnames: BTreeMap<String, String> =
            serde_json::from_value(card["petnames"].clone()).unwrap();
        let computed = GrantCard::new(
            &baseline_record(&card["record"]),
            &petnames,
            card["is_new_user"].as_bool().unwrap(),
            card["previously_revoked_at_seq"].as_u64(),
        );
        let rendered = serde_json::to_value(&computed.rows).unwrap();
        assert_eq!(rendered, card["rows"], "card {name}");
    }
}
