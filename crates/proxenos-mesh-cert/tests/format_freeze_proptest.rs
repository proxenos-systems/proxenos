// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Property tests for the byzantion/1.2 format-freeze guards:
//!
//! 1. **Snapshot tampering** (freeze item ⑤): arbitrary byte mutations of a
//!    [`SignedSnapshot`] never verify into a *different* membership set —
//!    every outcome is a hard `Err` or a semantically identical set.
//! 2. **Provenance closed enum** (freeze item ⑥): every `u32` outside the
//!    known custody classes is rejected under BOTH verifier policies.
//! 3. **External-mint format identity** (byzantion/1.5, H6's byte claim
//!    generalized): over ARBITRARY payload fields, the external(`se`) and
//!    `mint`(`dev_software`) payload bytes differ at exactly the tag-12
//!    provenance varint.
//!
//! Default case count is 1024 per test (set in code so PR runs are
//! deterministic). The `PROPTEST_CASES` environment variable still takes
//! precedence — the planned nightly CI lane runs with `PROPTEST_CASES=10000`.
//! Deterministic table-driven cases for the same paths live in the sibling
//! `format_freeze_table.rs` (the repo's proptest+table convention).

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use proptest::prelude::*;
use prost::Message;
use proxenos_mesh_cert::{
    AuthorizedSet, CertError, CertPayload, DeviceCert, ExternalKeyCustody, FORMAT_VERSION,
    KEY_PROVENANCE_DEV_SOFTWARE, KEY_PROVENANCE_SE, KEY_PROVENANCE_STRONGBOX, MeshRoot,
    SignedSnapshot, TRANSPORT_KEY_ED25519_IROH, VerifierPolicy, external_cert_payload_bytes,
    verify_cert,
};

const CASES: u32 = 1024;
const NOW: u64 = 1_800_000_000;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

// =============================================================================
// Shared fixture: one valid two-member snapshot per process (the properties
// mutate COPIES; a fresh random root per run keeps the properties general —
// a committed regression replays the mutation inputs against a new root).
// =============================================================================

const MEMBER_A: [u8; 32] = [10u8; 32];
const MEMBER_B: [u8; 32] = [11u8; 32];
const EPOCH: u64 = 7;

struct Fixture {
    snapshot: SignedSnapshot,
    root_pub: Vec<u8>,
}

fn fixture() -> &'static Fixture {
    static FIXTURE: std::sync::OnceLock<Fixture> = std::sync::OnceLock::new();
    FIXTURE.get_or_init(|| {
        let root = MeshRoot::generate();
        let certs = vec![
            root.mint(member_payload(MEMBER_A, "device-a")).unwrap(),
            root.mint(member_payload(MEMBER_B, "device-b")).unwrap(),
        ];
        let snapshot = root.sign_snapshot(EPOCH, &certs, &["device-zz"]);
        Fixture {
            snapshot,
            root_pub: root.root_public_sec1(),
        }
    })
}

fn member_payload(id: [u8; 32], device: &str) -> CertPayload {
    CertPayload {
        endpoint_id: id.to_vec(),
        device_uuid: device.to_string(),
        user_id: "user".to_string(),
        role: "member".to_string(),
        chain_depth: 1,
        allowed_routes: vec![],
        not_after_unix: NOW + 3600,
        format_version: 0, // stamped by mint
        capability_pubkey: vec![],
        transport_key_kind: 0, // stamped by mint
        not_before_unix: 0,
        key_provenance: 0,       // stamped by mint
        issuer_key_sec1: vec![], // stamped by mint
    }
}

/// The set is semantically the baseline iff it admits exactly {A, B} at the
/// fixture epoch.
fn is_baseline(set: &AuthorizedSet) -> bool {
    set.len() == 2 && set.contains(&MEMBER_A) && set.contains(&MEMBER_B) && set.epoch() == EPOCH
}

// =============================================================================
// 1. Snapshot tampering never yields a different membership set.
// =============================================================================

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn snapshot_byte_mutation_never_alters_membership(
        idx in any::<usize>(),
        xor in 1u8..=255,
        target_sig in any::<bool>(),
    ) {
        let f = fixture();
        let mut mutated = f.snapshot.clone();
        let buf = if target_sig { &mut mutated.root_sig } else { &mut mutated.payload };
        let i = idx % buf.len();
        buf[i] ^= xor;

        match AuthorizedSet::from_snapshot(
            &mutated,
            &f.root_pub,
            NOW,
            VerifierPolicy::AllowDevSoftware,
        ) {
            Err(_) => {} // hard Err — the consumer keeps its installed set
            Ok(set) => prop_assert!(
                is_baseline(&set),
                "a mutated snapshot verified into a DIFFERENT set \
                 (len={}, epoch={})", set.len(), set.epoch()
            ),
        }
    }

    #[test]
    fn snapshot_truncation_never_alters_membership(
        idx in any::<usize>(),
        target_sig in any::<bool>(),
    ) {
        let f = fixture();
        let mut mutated = f.snapshot.clone();
        let buf = if target_sig { &mut mutated.root_sig } else { &mut mutated.payload };
        let keep = idx % buf.len(); // strictly shorter than the original
        buf.truncate(keep);

        match AuthorizedSet::from_snapshot(
            &mutated,
            &f.root_pub,
            NOW,
            VerifierPolicy::AllowDevSoftware,
        ) {
            Err(_) => {}
            Ok(set) => prop_assert!(
                is_baseline(&set),
                "a truncated snapshot verified into a DIFFERENT set \
                 (len={}, epoch={})", set.len(), set.epoch()
            ),
        }
    }
}

// =============================================================================
// 2. The provenance enum is closed: unknown values fail under BOTH policies.
// =============================================================================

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

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn unknown_provenance_is_rejected_under_both_policies(
        provenance in any::<u32>().prop_filter(
            "outside the known custody classes",
            |p| ![
                KEY_PROVENANCE_SE,
                KEY_PROVENANCE_STRONGBOX,
                KEY_PROVENANCE_DEV_SOFTWARE,
            ]
            .contains(p),
        ),
    ) {
        let root = RawRoot::generate();
        let payload = CertPayload {
            format_version: FORMAT_VERSION,
            transport_key_kind: TRANSPORT_KEY_ED25519_IROH,
            key_provenance: provenance,
            issuer_key_sec1: root.public_sec1(),
            ..member_payload([42u8; 32], "device-p")
        };
        let cert = root.sign_cert(&payload);
        for policy in [VerifierPolicy::Production, VerifierPolicy::AllowDevSoftware] {
            prop_assert_eq!(
                verify_cert(&cert, &root.public_sec1(), NOW, policy),
                Err(CertError::UnknownKeyProvenance),
                "provenance {} must be rejected under {:?}",
                provenance,
                policy
            );
        }
    }
}

// =============================================================================
// 3. External-mint format identity (byzantion/1.5): for arbitrary payload
//    fields, external(se) vs mint(dev_software) is exactly the tag-12 varint.
// =============================================================================

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn external_se_and_mint_diff_is_exactly_the_provenance_byte(
        endpoint in any::<[u8; 32]>(),
        device in "[ -~]{0,24}",
        user in "[ -~]{0,16}",
        role in "[ -~]{0,16}",
        routes in prop::collection::vec("[ -~]{0,20}", 0..3),
        not_before in any::<u64>(),
        not_after in any::<u64>(),
        capability in proptest::option::of(any::<[u8; 32]>()),
    ) {
        let root = MeshRoot::generate();
        // The unified-slot refusal is its own (deterministic) test; keep this
        // property on the accepting path.
        let mut capability = capability.map(|c| c.to_vec()).unwrap_or_default();
        if capability == endpoint.to_vec() {
            capability[0] ^= 0x01;
        }
        let fields = CertPayload {
            endpoint_id: endpoint.to_vec(),
            device_uuid: device,
            user_id: user,
            role,
            chain_depth: 1,
            allowed_routes: routes,
            not_after_unix: not_after,
            format_version: 0,
            capability_pubkey: capability,
            transport_key_kind: 0,
            not_before_unix: not_before,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        };
        let minted = root.mint(fields.clone()).unwrap();
        let external = external_cert_payload_bytes(
            fields,
            ExternalKeyCustody::SecureEnclave,
            &root.root_public_sec1(),
        )
        .unwrap();

        prop_assert_eq!(external.len(), minted.payload.len());
        let diffs: Vec<usize> = minted
            .payload
            .iter()
            .zip(external.iter())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| i)
            .collect();
        prop_assert_eq!(diffs.len(), 1, "expected exactly one differing byte, got {:?}", diffs);
        let i = diffs[0];
        prop_assert_eq!(u32::from(minted.payload[i]), KEY_PROVENANCE_DEV_SOFTWARE);
        prop_assert_eq!(u32::from(external[i]), KEY_PROVENANCE_SE);
        prop_assert_eq!(external[i - 1], 0x60u8); // prost's field-12 varint key
    }
}
