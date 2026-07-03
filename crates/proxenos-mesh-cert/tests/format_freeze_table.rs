// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Deterministic table-driven cases for the byzantion/1.2 format-freeze
//! guards — the sibling of `format_freeze_proptest.rs` (the repo's
//! proptest+table convention): the provenance × policy matrix (freeze item ⑥)
//! and a snapshot-tamper table (freeze item ⑤).

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use prost::Message;
use proxenos_mesh_cert::{
    AuthorizedSet, CertError, CertPayload, DeviceCert, FORMAT_VERSION, KEY_PROVENANCE_DEV_SOFTWARE,
    KEY_PROVENANCE_SE, KEY_PROVENANCE_STRONGBOX, MeshRoot, TRANSPORT_KEY_ED25519_IROH,
    VerifierPolicy, verify_cert,
};

const NOW: u64 = 1_800_000_000;

fn member_payload(id: [u8; 32], device: &str) -> CertPayload {
    CertPayload {
        endpoint_id: id.to_vec(),
        device_uuid: device.to_string(),
        user_id: "user".to_string(),
        role: "member".to_string(),
        chain_depth: 1,
        allowed_routes: vec![],
        not_after_unix: NOW + 3600,
        format_version: 0,
        capability_pubkey: vec![],
        transport_key_kind: 0,
        not_before_unix: 0,
        key_provenance: 0,
        issuer_key_sec1: vec![],
    }
}

/// A raw P-256 signer built directly on `p256` — external tests cannot reach
/// the crate's `#[cfg(test)]` raw-sign helper, and `MeshRoot::mint` would
/// (correctly) overwrite the provenance under test.
struct RawRoot {
    signing: SigningKey,
}

impl RawRoot {
    fn generate() -> Self {
        Self {
            signing: SigningKey::random(&mut rand_core::OsRng),
        }
    }

    fn public_sec1(&self) -> Vec<u8> {
        self.signing.verifying_key().to_sec1_bytes().to_vec()
    }

    fn sign_cert(&self, payload: &CertPayload) -> DeviceCert {
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&bytes);
        DeviceCert {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        }
    }
}

// =============================================================================
// The provenance × policy matrix (freeze item ⑥): se/strongbox pass both
// policies, dev_software passes only AllowDevSoftware, everything else fails
// both. The PRD M1.2 test-matrix table, verbatim.
// =============================================================================

#[test]
fn provenance_policy_matrix() {
    use VerifierPolicy::{AllowDevSoftware, Production};

    // (provenance, policy, expected)
    let table: &[(u32, VerifierPolicy, Result<(), CertError>)] = &[
        (KEY_PROVENANCE_SE, Production, Ok(())),
        (KEY_PROVENANCE_SE, AllowDevSoftware, Ok(())),
        (KEY_PROVENANCE_STRONGBOX, Production, Ok(())),
        (KEY_PROVENANCE_STRONGBOX, AllowDevSoftware, Ok(())),
        (
            KEY_PROVENANCE_DEV_SOFTWARE,
            Production,
            Err(CertError::DevSoftwareRejected),
        ),
        (KEY_PROVENANCE_DEV_SOFTWARE, AllowDevSoftware, Ok(())),
        // Outside the closed enum: the legacy zero, the next unassigned
        // value (a future tpm2-class token an old verifier must reject
        // surgically), and the far end of the range.
        (0, Production, Err(CertError::UnknownKeyProvenance)),
        (0, AllowDevSoftware, Err(CertError::UnknownKeyProvenance)),
        (4, Production, Err(CertError::UnknownKeyProvenance)),
        (4, AllowDevSoftware, Err(CertError::UnknownKeyProvenance)),
        (u32::MAX, Production, Err(CertError::UnknownKeyProvenance)),
        (
            u32::MAX,
            AllowDevSoftware,
            Err(CertError::UnknownKeyProvenance),
        ),
    ];

    let root = RawRoot::generate();
    for (provenance, policy, expected) in table {
        let payload = CertPayload {
            format_version: FORMAT_VERSION,
            transport_key_kind: TRANSPORT_KEY_ED25519_IROH,
            key_provenance: *provenance,
            issuer_key_sec1: root.public_sec1(),
            ..member_payload([42u8; 32], "device-p")
        };
        let cert = root.sign_cert(&payload);
        let got = verify_cert(&cert, &root.public_sec1(), NOW, *policy).map(|_| ());
        assert_eq!(
            &got, expected,
            "provenance {provenance} under {policy:?}: expected {expected:?}, got {got:?}"
        );
    }
}

// =============================================================================
// The snapshot-tamper table (freeze item ⑤): every deterministic tamper shape
// is a hard Err — never a silently-empty (or otherwise different) set.
// =============================================================================

#[test]
fn snapshot_tamper_table_is_hard_err() {
    let root = MeshRoot::generate();
    let a = [10u8; 32];
    let b = [11u8; 32];
    let certs = vec![
        root.mint(member_payload(a, "device-a")).unwrap(),
        root.mint(member_payload(b, "device-b")).unwrap(),
    ];
    let snapshot = root.sign_snapshot(3, &certs, &["device-b"]);
    let pk = root.root_public_sec1();

    // Baseline sanity: the untampered snapshot admits exactly A at epoch 3.
    let baseline =
        AuthorizedSet::from_snapshot(&snapshot, &pk, NOW, VerifierPolicy::AllowDevSoftware)
            .unwrap();
    assert_eq!((baseline.len(), baseline.epoch()), (1, 3));
    assert!(baseline.contains(&a) && !baseline.contains(&b));

    type Tamper = fn(&mut proxenos_mesh_cert::SignedSnapshot);
    let tampers: &[(&str, Tamper)] = &[
        ("payload first byte", |s| s.payload[0] ^= 0xff),
        ("payload middle byte", |s| {
            let i = s.payload.len() / 2;
            s.payload[i] ^= 0x01;
        }),
        ("payload last byte", |s| {
            let i = s.payload.len() - 1;
            s.payload[i] ^= 0x80;
        }),
        ("payload truncated", |s| {
            let keep = s.payload.len() - 1;
            s.payload.truncate(keep);
        }),
        ("payload extended", |s| s.payload.push(0x00)),
        ("payload emptied", |s| s.payload.clear()),
        ("signature first byte", |s| s.root_sig[0] ^= 0xff),
        ("signature truncated", |s| {
            let keep = s.root_sig.len() - 1;
            s.root_sig.truncate(keep);
        }),
        ("signature emptied", |s| s.root_sig.clear()),
    ];

    for (name, tamper) in tampers {
        let mut mutated = snapshot.clone();
        tamper(&mut mutated);
        let got =
            AuthorizedSet::from_snapshot(&mutated, &pk, NOW, VerifierPolicy::AllowDevSoftware);
        assert!(
            got.is_err(),
            "tamper {name:?} must be a hard Err, got {:?} (len={:?})",
            got.as_ref().map(|s| s.epoch()),
            got.as_ref().map(|s| s.len()),
        );
    }

    // And the pinned-key side: a different (valid) key is an authority
    // mismatch; garbage pinned bytes are BadRootKey. Both hard Errs.
    let other = MeshRoot::generate();
    assert_eq!(
        AuthorizedSet::from_snapshot(
            &snapshot,
            &other.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware
        )
        .err(),
        Some(CertError::SnapshotAuthorityMismatch)
    );
    assert_eq!(
        AuthorizedSet::from_snapshot(
            &snapshot,
            b"not-a-sec1-key",
            NOW,
            VerifierPolicy::AllowDevSoftware
        )
        .err(),
        Some(CertError::BadRootKey)
    );
}
