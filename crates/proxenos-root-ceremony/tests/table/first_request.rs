// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The example first request for a mesh on a Proxenos relay
//! (`docs/beta/first-request.example.json`, owed/release-readiness/t13/85).
//! The member list signed from it holds no capability key for the relay's
//! coordinator, so no machine can hold a secret half of one.
//!
//! LLM Root Beta refuses such a file from the build on that can add the managed
//! relay. This test holds that the decoder still reads it.
//!
//! A software root signs here where the phone signs with its own. Both mint
//! through the certificate crate, whose rule for the slot is the same.

use std::time::{SystemTime, UNIX_EPOCH};

use proxenos_mesh_cert::{AuthorizedSet, CertPayload, MeshRoot, RelayEntry, VerifierPolicy};
use proxenos_root_ceremony::decode_request;

const EXAMPLE: &[u8] = include_bytes!("../../../../docs/beta/first-request.example.json");

/// The example's name for the relay's coordinator.
const COORDINATOR: &str = "relay-coordinator";

fn key(hex: &str) -> [u8; 32] {
    let bytes: Vec<u8> = hex
        .as_bytes()
        .chunks(2)
        .map(|pair| {
            let pair = std::str::from_utf8(pair).expect("the key is ASCII hex");
            u8::from_str_radix(pair, 16).expect("the key is hex")
        })
        .collect();
    bytes.try_into().expect("the key is 32 bytes")
}

#[test]
fn the_example_first_request_gives_the_coordinator_no_capability_key() {
    let request = decode_request(EXAMPLE).expect("the example decodes");
    assert_eq!(request.installed_epoch, 0, "a mesh's first request");
    assert!(request.existing.is_empty(), "a mesh's first request");
    assert_eq!(request.relays.len(), 1, "it names the relay");
    let coordinators = request
        .new
        .iter()
        .filter(|member| member.proposed_petname.as_deref() == Some(COORDINATOR))
        .count();
    assert_eq!(coordinators, 1, "it names one coordinator");

    let root = MeshRoot::generate();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is past the epoch")
        .as_secs();
    let certs: Vec<_> = request
        .new
        .iter()
        .enumerate()
        .map(|(index, member)| {
            let capability = member.capability_pubkey_hex.as_deref().map(key);
            root.mint(CertPayload {
                endpoint_id: key(&member.endpoint_id_hex).to_vec(),
                device_uuid: format!("00000000-0000-4000-8000-{:012}", index + 1),
                user_id: "operator".to_owned(),
                role: "member".to_owned(),
                chain_depth: 1,
                not_after_unix: now + 86_400,
                capability_pubkey: capability.map(Vec::from).unwrap_or_default(),
                ..CertPayload::default()
            })
            .expect("the certificate crate mints the member")
        })
        .collect();
    let relays: Vec<RelayEntry> = request
        .relays
        .iter()
        .map(|relay| RelayEntry {
            name: relay.name.clone(),
            url: relay.url.clone(),
            roles: 0,
            region: relay.region.clone().unwrap_or_default(),
        })
        .collect();
    let snapshot = root
        .sign_snapshot_with_relays(1, &certs, &[], &relays)
        .expect("the member list signs");
    let set = AuthorizedSet::from_snapshot(
        &snapshot,
        &root.root_public_sec1(),
        now,
        VerifierPolicy::AllowDevSoftware,
    )
    .expect("the member list verifies");

    for member in &request.new {
        let endpoint = key(&member.endpoint_id_hex);
        assert!(set.contains(&endpoint), "{} is a member", member.label());
        let is_coordinator = member.proposed_petname.as_deref() == Some(COORDINATOR);
        assert_eq!(
            set.is_keyless(&endpoint),
            is_coordinator,
            "{}: the relay's coordinator, and no other member, holds no capability key",
            member.label()
        );
    }
}
