// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The approval-render fixture's INPUT validation (gortyn/1.1 Chunk E,
//! D6.4 — named honestly): no Rust approval-renderer exists, so the
//! renderer under judgment is the phone's (`GrantCard` in
//! ios/ProxenosRoot; consumer
//! `RenderFixtureConformance/theRenderFixtureRowsMatchTheViewModel`).
//! This side pins the other half of the contract: every card's binding
//! INPUT is a legal, canonical value under the production codecs — the
//! fixture can never drift into pinning row strings for a binding this
//! crate would refuse to sign.

use proxenos_grants::{
    Binding, InferenceEgressBindingV1, ProviderScopeV1, SshAdmissionBindingV1, SshSigningBindingV1,
    encode_binding,
};

fn fixture() -> serde_json::Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/vectors/grant-approval-render-v1.json");
    serde_json::from_slice(&std::fs::read(&path).expect("the render fixture must be committed"))
        .expect("the render fixture must be valid JSON")
}

fn strings(value: &serde_json::Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(|v| v.as_array())
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry.as_str().expect("string entry").to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn flag(value: &serde_json::Value, key: &str) -> bool {
    value.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

fn binding_from(class: &str, input: &serde_json::Value) -> Binding {
    match class {
        "ssh-admission" => Binding::SshAdmissionV1(SshAdmissionBindingV1 {
            dialer_device_uuids: strings(input, "dialer_device_uuids"),
            target_services: strings(input, "target_services"),
        }),
        "ssh-signing" => Binding::SshSigningV1(SshSigningBindingV1 {
            allow_self_requester: flag(input, "allow_self_requester"),
            requester_device_uuids: strings(input, "requester_device_uuids"),
            key_fingerprints: strings(input, "key_fingerprints"),
            kinds: strings(input, "kinds"),
            any_user: flag(input, "any_user"),
            users: strings(input, "users"),
            any_destination: flag(input, "any_destination"),
            dest_hostkey_fingerprints: strings(input, "dest_hostkey_fingerprints"),
            allow_unbound_destination: flag(input, "allow_unbound_destination"),
            sshsig_namespaces: strings(input, "sshsig_namespaces"),
        }),
        "inference-egress" => Binding::InferenceEgressV1(InferenceEgressBindingV1 {
            provider_scopes: input
                .get("provider_scopes")
                .and_then(|v| v.as_array())
                .expect("provider_scopes")
                .iter()
                .map(|scope| ProviderScopeV1 {
                    provider: scope["provider"].as_str().expect("provider").to_owned(),
                    any_endpoint_host: flag(scope, "any_endpoint_host"),
                    endpoint_host: scope["endpoint_host"]
                        .as_str()
                        .expect("endpoint_host")
                        .to_owned(),
                    any_model: flag(scope, "any_model"),
                    models: strings(scope, "models"),
                })
                .collect(),
            any_request_class: flag(input, "any_request_class"),
            request_classes: strings(input, "request_classes"),
        }),
        other => panic!("unknown fixture class {other}"),
    }
}

/// Every card's binding input encodes under the production codec — legal
/// and canonical, exactly what `encode_binding` enforces at mint — and the
/// fixture keeps the structural coverage the phone consumer relies on
/// (five cards; both cadence forms), so an emptied or trimmed fixture
/// cannot pass silently.
#[test]
fn the_render_fixture_inputs_are_legal_canonical_bindings() {
    let fixture = fixture();

    let cards = fixture["cards"].as_array().expect("cards");
    assert_eq!(cards.len(), 5, "the committed coverage: five cards");
    for card in cards {
        let name = card["name"].as_str().expect("card name");
        let record = &card["record"];
        let class = record["class"].as_str().expect("class");
        let binding = binding_from(class, &record["binding"]);
        encode_binding(&binding)
            .unwrap_or_else(|e| panic!("card {name}: binding must be legal, got {e:?}"));

        let not_before = record["not_before_unix"].as_u64().expect("not_before");
        let expires_at = record["expires_at_unix"].as_u64().expect("expires_at");
        assert!(expires_at > not_before, "card {name}: ordered window");
        if let Some(count) = record.get("use_count").and_then(|v| v.as_u64()) {
            assert!(count >= 1, "card {name}: a present budget is nonzero");
        }
    }

    assert!(
        fixture["set_rows"]["cadence_declared"]["refresh_interval_secs"]
            .as_u64()
            .is_some_and(|secs| secs > 0),
        "the declared-cadence case carries a nonzero interval"
    );
    assert!(
        fixture["set_rows"]["cadence_absent"].is_string(),
        "the absent-cadence case is present"
    );
}
