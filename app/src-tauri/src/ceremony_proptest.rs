// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The app composer against the root phone's decoder
//! (`proxenos-root-ceremony`): every request `request_v5_bytes` can emit
//! from a valid tag-98 view and a valid relay draft decodes, field for
//! field. The table twin is the crate's `every_composer_fixture_decodes`,
//! over the five committed parity fixtures this composer reproduces.

use proptest::prelude::*;
use proxenos_root_ceremony::{Grants, decode_request};

use super::request_v5_bytes;
use crate::types::{
    CeremonyRelayInput, MeshCoordinatorView, MeshMemberView, MeshRelaysView, MeshStatusView,
};

fn hex32(tag: u8, index: usize, fill: u8) -> String {
    let mut bytes = [fill; 32];
    bytes[0] = tag;
    bytes[1] = index as u8;
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn status(epoch: u64, members: Vec<(u32, u8, bool)>) -> MeshStatusView {
    let members = members
        .into_iter()
        .enumerate()
        .map(|(i, (tail, fill, keyed))| MeshMemberView {
            device_uuid: format!("00000000-0000-4000-8000-{i:04x}{tail:08x}"),
            endpoint_id: hex32(0xe0, i, fill),
            // A keyless member's tag-98 row carries an empty key.
            capability_pubkey: if keyed {
                hex32(0xc0, i, fill)
            } else {
                String::new()
            },
            user_id: "operator".to_string(),
            not_after: "2026-08-09T00:00:00Z".to_string(),
            words: None,
        })
        .collect();
    MeshStatusView {
        enabled: true,
        device_uuid: None,
        endpoint_id: String::new(),
        local_capability_pubkey: String::new(),
        seat_words: None,
        key_binding: None,
        installed_epoch: epoch,
        members,
        relays: MeshRelaysView {
            authorized: Vec::new(),
            selection: None,
            effective: Vec::new(),
            bootstrap_active: false,
            staged_rebind: false,
            bootstrap: Vec::new(),
        },
        peers: Vec::new(),
        coordinator: MeshCoordinatorView {
            serving: false,
            served_epoch: 0,
            connections: Vec::new(),
        },
        last_host_resume: None,
    }
}

/// A relay draft that passes the composer's own mint mirror: unique names in
/// the grant-id grammar, unique canonical https hosts, an optional region.
fn relays() -> impl Strategy<Value = Vec<CeremonyRelayInput>> {
    prop::collection::vec(prop::option::of("[a-z]{1,8}"), 0..=4).prop_map(|regions| {
        regions
            .into_iter()
            .enumerate()
            .map(|(i, region)| CeremonyRelayInput {
                name: format!("r{i}"),
                url: format!("https://r{i}.relay.example.com"),
                region,
            })
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn every_composed_request_decodes_on_the_phone(
        id in "[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}",
        epoch in any::<u64>(),
        members in prop::collection::vec((any::<u32>(), any::<u8>(), any::<bool>()), 1..=8),
        relays in relays(),
    ) {
        let view = status(epoch, members);
        let bytes = request_v5_bytes(&id, &view, &relays);
        let request = match decode_request(&bytes) {
            Ok(request) => request,
            Err(error) => return Err(TestCaseError::fail(format!("refused: {error}"))),
        };
        prop_assert_eq!(&request.ceremony_id, &id);
        prop_assert_eq!(request.installed_epoch, epoch);
        prop_assert!(request.new.is_empty());
        prop_assert_eq!(&request.grants, &Grants::None);
        prop_assert_eq!(request.existing.len(), view.members.len());
        for (decoded, member) in request.existing.iter().zip(&view.members) {
            prop_assert_eq!(&decoded.uuid, &member.device_uuid);
            prop_assert_eq!(&decoded.endpoint_id_hex, &member.endpoint_id);
            let key = Some(member.capability_pubkey.as_str()).filter(|k| !k.is_empty());
            prop_assert_eq!(decoded.capability_pubkey_hex.as_deref(), key);
        }
        prop_assert_eq!(request.relays.len(), relays.len());
        for (decoded, relay) in request.relays.iter().zip(&relays) {
            prop_assert_eq!(&decoded.name, &relay.name);
            prop_assert_eq!(&decoded.url, &relay.url);
            prop_assert_eq!(&decoded.region, &relay.region);
        }
    }
}
