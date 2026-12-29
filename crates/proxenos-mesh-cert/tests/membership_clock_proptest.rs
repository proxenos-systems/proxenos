// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property test for membership at an instant (`future/0120`): for every
//! instant, `AuthorizedSet::contains_at` is `contains` AND the instant is
//! not past the end of the member's cert (`not_after_unix`, inclusive). No
//! start bound is asserted, since `contains_at` checks none: the install gate
//! already refused a cert that was not yet valid. The deterministic table twin,
//! `contains_at_ends_a_member_at_its_own_expiry`, lives beside the code in
//! `src/lib.rs`'s tests (it shares the crate's private fixtures).
//!
//! Case count is set in code (64); `PROPTEST_CASES` overrides it.

use proptest::prelude::*;
use proxenos_mesh_cert::{AuthorizedSet, CertPayload, MeshRoot, VerifierPolicy};

/// The build instant: the set is verified while the cert is in window.
const NOW: u64 = 1_800_000_000;
const VALID_FROM: u64 = NOW - 3600;
const VALID_UNTIL: u64 = NOW + 3600;
const POLICY: VerifierPolicy = VerifierPolicy::AllowDevSoftware;

fn member_payload(id: [u8; 32], device: &str) -> CertPayload {
    CertPayload {
        endpoint_id: id.to_vec(),
        device_uuid: device.to_string(),
        user_id: "user".to_string(),
        role: "member".to_string(),
        chain_depth: 1,
        allowed_routes: vec![],
        not_after_unix: VALID_UNTIL,
        format_version: 0, // stamped by mint
        capability_pubkey: vec![],
        transport_key_kind: 0, // stamped by mint
        not_before_unix: VALID_FROM,
        key_provenance: 0,       // stamped by mint
        issuer_key_sec1: vec![], // stamped by mint
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    /// The twin of the table in `src/lib.rs`: for every instant,
    /// `contains_at` is `contains` AND the instant is within the cert.
    #[test]
    // Half the cases land within a few seconds of the expiry: a uniform
    // draw over all of u64 almost never comes near it.
    fn contains_at_is_contains_within_the_cert(
        now in prop_oneof![0u64..=u64::MAX, (VALID_UNTIL - 4)..=(VALID_UNTIL + 4)],
    ) {
        let root = MeshRoot::generate();
        let member = [3u8; 32];
        let cert = root
            .mint(member_payload(member, "00000000-0000-4000-8000-0000000000e1"))
            .unwrap();
        let set = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &[cert], &[]).expect("sign snapshot"),
            &root.root_public_sec1(),
            NOW,
            POLICY,
        )
        .unwrap();
        prop_assert_eq!(set.contains_at(&member, now), now <= VALID_UNTIL);
        prop_assert!(!set.contains_at(&[5u8; 32], now));
    }

    /// Over a list of several members with ends of their own, `contains_at`
    /// answers what a walk over the certificates would: the member that
    /// `device_uuid_of` finds, judged by its own `not_after_of`.
    #[test]
    fn contains_at_answers_each_member_by_its_own_end(
        ends in proptest::collection::vec(1u64..=8, 1..6),
        after in 0u64..=9,
    ) {
        let root = MeshRoot::generate();
        let certs: Vec<_> = ends
            .iter()
            .enumerate()
            .map(|(i, end)| {
                let mut p = member_payload([i as u8 + 1; 32], &format!("00000000-0000-4000-8000-{i:012}"));
                p.not_after_unix = NOW + end;
                root.mint(p).unwrap()
            })
            .collect();
        let list = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let set =
            AuthorizedSet::from_snapshot(&list, &root.root_public_sec1(), NOW, POLICY).unwrap();
        let now = NOW + after;
        for i in 0..=ends.len() {
            let id = [i as u8 + 1; 32];
            let walked = set
                .device_uuid_of(&id)
                .and_then(|name| set.not_after_of(name))
                .is_some_and(|end| now <= end);
            prop_assert_eq!(set.contains_at(&id, now), walked);
            prop_assert_eq!(walked, ends.get(i).is_some_and(|end| after <= *end));
        }
    }
}
