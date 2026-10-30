// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The verdict's deterministic table (the twin of `root_screen_proptest`).

use crate::unsigned_token;

/// R4b (`docs/future/0215`): the verdict is byte equality over the decoded
/// payload's root — and only a decodable token names any root.
#[test]
fn the_cached_voucher_verdict_is_byte_equality_over_the_decoded_payload() {
    let root = proxenos_mesh_cert::MeshRoot::generate().root_public_sec1();
    let other = proxenos_mesh_cert::MeshRoot::generate().root_public_sec1();
    let minted = proxenos_mesh_cert::encode_token(
        &proxenos_mesh_cert::mint_voucher(
            &proxenos_mesh_cert::VoucherIssuerKey::generate(),
            proxenos_mesh_cert::RelayVoucherPayload {
                format_version: 0, // stamped by mint
                root_pub_sec1: root.clone(),
                tier: proxenos_mesh_cert::VOUCHER_TIER_PREMIUM,
                issued_at_unix: 1_000,
                expires_at_unix: 2_000,
                issuer_key_id: vec![], // stamped by mint
            },
        )
        .unwrap(),
    );
    // The same key in SEC1 COMPRESSED form: one point, other bytes — and
    // another slot key, since agora hashes the bytes.
    let mut compressed = vec![0x02 | (root[64] & 1)];
    compressed.extend_from_slice(&root[1..33]);
    let garbage_payload = proxenos_mesh_cert::encode_token(&proxenos_mesh_cert::RelayVoucher {
        payload: vec![0xff; 4],
        signature: vec![],
    });
    let unsigned_root = unsigned_token(&root);
    let unsigned_compressed = unsigned_token(&compressed);
    let unsigned_none = unsigned_token(&[]);
    use proxenos_mesh::CachedVoucher::{self, Absent, Kept, OtherRoot, Undecodable};
    let cases: &[(Option<&str>, &[u8], CachedVoucher, &str)] = &[
        (
            Some(&minted),
            &root,
            Kept,
            "a minted voucher for the pinned root",
        ),
        (
            Some(&minted),
            &other,
            OtherRoot,
            "another root: the root-switch cache",
        ),
        (
            Some(&minted),
            &root[..64],
            OtherRoot,
            "a truncated pinned root",
        ),
        (Some(&minted), &[], OtherRoot, "an empty pinned root"),
        (
            Some(&unsigned_root),
            &root,
            Kept,
            "decode-only: an unsigned claim matches, and admits nothing",
        ),
        (
            Some(&unsigned_compressed),
            &root,
            OtherRoot,
            "the compressed encoding",
        ),
        (
            Some(&unsigned_none),
            &root,
            OtherRoot,
            "a payload naming no root",
        ),
        (None, &root, Absent, "no cache"),
        (Some(""), &root, Absent, "an empty token is none"),
        (
            Some(" \n\t "),
            &root,
            Absent,
            "a whitespace-only token is none",
        ),
        (Some("not a voucher!"), &root, Undecodable, "not base64url"),
        (
            Some("AAAA"),
            &root,
            Undecodable,
            "base64url, but no voucher container",
        ),
        (
            Some(&garbage_payload),
            &root,
            Undecodable,
            "a container whose payload does not decode",
        ),
    ];
    for (token, pinned, verdict, what) in cases {
        assert_eq!(CachedVoucher::of(*token, pinned), *verdict, "{what}");
    }
}
