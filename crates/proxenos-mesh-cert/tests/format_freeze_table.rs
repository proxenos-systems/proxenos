// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Deterministic table-driven cases for the byzantion/1.2 format-freeze
//! guards — the sibling of `format_freeze_proptest.rs` (the repo's
//! proptest+table convention): the provenance × policy matrix (freeze item ⑥)
//! and a snapshot-tamper table (freeze item ⑤). Since byzantion/1.5 also the
//! external-signer mint API's format-identity/admission cases and the
//! committed golden vectors (`tests/vectors/` — the cross-language
//! conformance contract, byte-checked in the default gate).

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use prost::Message;
use proxenos_mesh_cert::{
    AuthorizedSet, CapabilityEnvelope, CapabilityEnvelopePayload, CapabilityKey, CertError,
    CertPayload, DeviceCert, ENVELOPE_DEFAULT_TTL_SECS, ENVELOPE_DOMAIN_LABEL,
    ENVELOPE_FORMAT_VERSION, ENVELOPE_FORWARD_SKEW_SECS, ENVELOPE_MAX_VALIDITY_SECS, EnvelopeError,
    ExternalKeyCustody, FLEET_VIEW_ENVELOPE_TTL_SECS, FORMAT_VERSION, INFERENCE_ENVELOPE_TTL_SECS,
    KEY_PROVENANCE_DEV_SOFTWARE, KEY_PROVENANCE_SE, KEY_PROVENANCE_STRONGBOX, MeshRoot,
    SignedSnapshot, TRANSPORT_KEY_ED25519_IROH, VerifierPolicy, assemble_cert, assemble_snapshot,
    external_cert_payload_bytes, external_snapshot_payload_bytes, mint_envelope, verify_cert,
    verify_envelope,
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

// =============================================================================
// The external-signer mint API (byzantion/1.5).
// =============================================================================

/// H6's byte claim, hermetically: over identical fields and the same issuer
/// key, the external(`se`/`strongbox`) payload and the `mint`(`dev_software`)
/// payload differ at EXACTLY the tag-12 provenance varint — one byte, the
/// value of prost's field-12 varint (key byte `(12 << 3) | 0 = 0x60`).
#[test]
fn external_and_mint_payloads_differ_at_exactly_the_provenance_varint() {
    let root = MeshRoot::generate();
    let issuer = root.root_public_sec1();
    let mut fields = member_payload([42u8; 32], "device-p");
    fields.capability_pubkey = [43u8; 32].to_vec();
    let minted = root.mint(fields.clone()).unwrap();

    for (custody, token) in [
        (ExternalKeyCustody::SecureEnclave, KEY_PROVENANCE_SE),
        (ExternalKeyCustody::StrongBox, KEY_PROVENANCE_STRONGBOX),
    ] {
        let external = external_cert_payload_bytes(fields.clone(), custody, &issuer).unwrap();
        assert_eq!(external.len(), minted.payload.len());
        let diffs: Vec<usize> = minted
            .payload
            .iter()
            .zip(external.iter())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            diffs.len(),
            1,
            "{custody:?}: expected exactly one differing byte, got {diffs:?}"
        );
        let i = diffs[0];
        assert_eq!(u32::from(minted.payload[i]), KEY_PROVENANCE_DEV_SOFTWARE);
        assert_eq!(u32::from(external[i]), token);
        assert_eq!(
            external[i - 1],
            0x60,
            "the differing byte must be the value of the tag-12 varint"
        );
    }
}

/// An entirely externally-assembled chain (certs AND snapshot built via the
/// payload builders, signed directly on p256, reattached with the
/// assemblers) admits under `Production` — the wire path the phone root
/// produces, end to end.
#[test]
fn externally_assembled_se_chain_admits_under_production() {
    let signing = SigningKey::random(&mut rand_core::OsRng);
    let issuer = signing.verifying_key().to_sec1_bytes().to_vec();
    let a = [1u8; 32];
    let b = [2u8; 32];
    let mut certs = Vec::new();
    for (id, dev) in [(a, "device-a"), (b, "device-b")] {
        let bytes = external_cert_payload_bytes(
            member_payload(id, dev),
            ExternalKeyCustody::SecureEnclave,
            &issuer,
        )
        .unwrap();
        let sig: Signature = signing.sign(&bytes);
        certs.push(assemble_cert(bytes, sig.to_bytes().to_vec()));
    }
    let payload_bytes = external_snapshot_payload_bytes(1, &certs, None, &issuer).unwrap();
    let sig: Signature = signing.sign(&payload_bytes);
    let snapshot = assemble_snapshot(payload_bytes, sig.to_bytes().to_vec());

    let set =
        AuthorizedSet::from_snapshot(&snapshot, &issuer, NOW, VerifierPolicy::Production).unwrap();
    assert_eq!((set.len(), set.epoch()), (2, 1));
    assert!(set.contains(&a) && set.contains(&b));
}

// =============================================================================
// Golden vectors (byzantion/1.5) — the repo's first committed cross-language
// conformance contract: fixed-key, se-stamped, externally assembled, RFC 6979
// deterministic. The byte-compares pin the frozen encoding (including against
// future prost upgrades); the admission check proves the committed artifacts
// stay Production-valid. The Swift suite consumes the same files (payload
// bytes verified via CryptoKit against root-pub.sec1).
//
// The committed bytes are the CONTRACT — regenerate only on a deliberate
// vector change:
//   cargo test -p proxenos-mesh-cert --test format_freeze_table \
//     regenerate_golden_vectors -- --ignored
// =============================================================================

/// The fixed vector signing scalar — test-only, deliberately public. RFC 6979
/// makes every signature below a pure function of (this key, the message).
const VECTOR_SIGNING_SCALAR: [u8; 32] = [
    0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10,
    0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x20,
];

/// Vector validity window: fixed bounds bracketing the tests' fixed `NOW`, so
/// the committed artifacts verify forever under the fixed clock.
const VECTOR_NOT_BEFORE: u64 = 1_700_000_000;
const VECTOR_NOT_AFTER: u64 = 4_000_000_000;

fn vector_signer() -> SigningKey {
    SigningKey::from_slice(&VECTOR_SIGNING_SCALAR).unwrap()
}

fn vector_fields(id: [u8; 32], device: &str, capability: Vec<u8>) -> CertPayload {
    CertPayload {
        endpoint_id: id.to_vec(),
        device_uuid: device.to_string(),
        user_id: "operator".to_string(),
        role: "member".to_string(),
        chain_depth: 1,
        allowed_routes: vec![],
        not_after_unix: VECTOR_NOT_AFTER,
        format_version: 0,
        capability_pubkey: capability,
        transport_key_kind: 0,
        not_before_unix: VECTOR_NOT_BEFORE,
        key_provenance: 0,
        issuer_key_sec1: vec![],
    }
}

/// Deterministically rebuild every vector artifact from the in-code inputs.
/// The epoch-2 snapshot (byzantion/2.3) is the ceremony re-mint shape: the
/// signer advances the epoch and re-issues membership — cert A retained,
/// cert B omitted — pinning both the epoch varint and the membership-change
/// encoding an external signer produces.
fn build_vector_artifacts() -> (Vec<u8>, DeviceCert, SignedSnapshot, SignedSnapshot) {
    let signer = vector_signer();
    let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
    let members = [
        ([0xA1u8; 32], "vector-device-a", [0xC1u8; 32].to_vec()),
        ([0xB2u8; 32], "vector-device-b", vec![]),
    ];
    let certs: Vec<DeviceCert> = members
        .iter()
        .map(|(id, dev, cap)| {
            let bytes = external_cert_payload_bytes(
                vector_fields(*id, dev, cap.clone()),
                ExternalKeyCustody::SecureEnclave,
                &issuer,
            )
            .unwrap();
            let sig: Signature = signer.sign(&bytes);
            assemble_cert(bytes, sig.to_bytes().to_vec())
        })
        .collect();
    let payload_bytes = external_snapshot_payload_bytes(1, &certs, None, &issuer).unwrap();
    let sig: Signature = signer.sign(&payload_bytes);
    let snapshot = assemble_snapshot(payload_bytes, sig.to_bytes().to_vec());

    let payload2 = external_snapshot_payload_bytes(2, &certs[..1], None, &issuer).unwrap();
    let sig2: Signature = signer.sign(&payload2);
    let snapshot2 = assemble_snapshot(payload2, sig2.to_bytes().to_vec());

    (
        issuer,
        certs.into_iter().next().unwrap(),
        snapshot,
        snapshot2,
    )
}

#[test]
fn golden_vectors_pin_the_frozen_encoding() {
    let (issuer, cert_a, snapshot, snapshot2) = build_vector_artifacts();

    // Byte-identity against the committed contract.
    assert_eq!(
        issuer.as_slice(),
        &include_bytes!("vectors/root-pub.sec1")[..]
    );
    assert_eq!(
        cert_a.payload.as_slice(),
        &include_bytes!("vectors/cert-payload.bin")[..]
    );
    assert_eq!(
        cert_a.root_sig.as_slice(),
        &include_bytes!("vectors/cert-sig.bin")[..]
    );
    assert_eq!(
        cert_a.encode_to_vec().as_slice(),
        &include_bytes!("vectors/cert.bin")[..]
    );
    assert_eq!(
        snapshot.encode_to_vec().as_slice(),
        &include_bytes!("vectors/snapshot-1.bin")[..]
    );
    assert_eq!(
        snapshot2.encode_to_vec().as_slice(),
        &include_bytes!("vectors/snapshot-2.bin")[..]
    );

    // The committed artifacts themselves verify and admit under Production —
    // decoded from the files, not from the rebuild.
    let committed_cert = DeviceCert::decode(&include_bytes!("vectors/cert.bin")[..]).unwrap();
    let payload = verify_cert(&committed_cert, &issuer, NOW, VerifierPolicy::Production).unwrap();
    assert_eq!(payload.key_provenance, KEY_PROVENANCE_SE);
    let committed_snapshot =
        SignedSnapshot::decode(&include_bytes!("vectors/snapshot-1.bin")[..]).unwrap();
    let set = AuthorizedSet::from_snapshot(
        &committed_snapshot,
        &issuer,
        NOW,
        VerifierPolicy::Production,
    )
    .unwrap();
    assert_eq!((set.len(), set.epoch()), (2, 1));
    assert!(set.contains(&[0xA1u8; 32]) && set.contains(&[0xB2u8; 32]));

    // The epoch-2 re-mint admits under Production and carries the omission:
    // member A retained, member B gone.
    let committed_snapshot2 =
        SignedSnapshot::decode(&include_bytes!("vectors/snapshot-2.bin")[..]).unwrap();
    let set2 = AuthorizedSet::from_snapshot(
        &committed_snapshot2,
        &issuer,
        NOW,
        VerifierPolicy::Production,
    )
    .unwrap();
    assert_eq!((set2.len(), set2.epoch()), (1, 2));
    assert!(set2.contains(&[0xA1u8; 32]) && !set2.contains(&[0xB2u8; 32]));
}

/// Vector layer 2 (byzantion/1.5): the SWIFT-PRODUCED fixture — payload
/// bytes built on-simulator through the mesh-cert-ffi shim and signed with
/// a CryptoKit software P-256 key (the `se` builder driven by a software
/// key: the RawRoot pattern; custody is a self-attested claim and the
/// fixture is a conformance artifact, never a trust artifact). Platform
/// drift detection with no Swift in CI: the payload is byte-compared
/// against a Rust rebuild over the same inputs (mirrored from
/// `SwiftFixture` in ios/ProxenosRoot/ProxenosRootTests), and the
/// signature is checked by VERIFY — CryptoKit software signing is
/// randomized, so signatures are never byte-comparable.
#[test]
fn swift_fixture_is_byte_identical_and_production_valid() {
    let swift_pub = &include_bytes!("vectors/swift-root-pub.sec1")[..];
    let swift_payload = &include_bytes!("vectors/swift-cert-payload.bin")[..];
    let swift_sig = &include_bytes!("vectors/swift-cert-sig.bin")[..];

    // The Swift fixture inputs, mirrored byte-for-byte.
    let rebuilt = external_cert_payload_bytes(
        CertPayload {
            endpoint_id: [0xE7u8; 32].to_vec(),
            device_uuid: "swift-fixture-device".to_string(),
            user_id: "operator".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: VECTOR_NOT_AFTER,
            format_version: 0,
            capability_pubkey: vec![],
            transport_key_kind: 0,
            not_before_unix: VECTOR_NOT_BEFORE,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        },
        ExternalKeyCustody::SecureEnclave,
        swift_pub,
    )
    .unwrap();
    assert_eq!(rebuilt.as_slice(), swift_payload);

    // The Swift-signed cert verifies with the production verifier under
    // Production policy — the consuming-side check that matters.
    let cert = assemble_cert(swift_payload.to_vec(), swift_sig.to_vec());
    let payload = verify_cert(&cert, swift_pub, NOW, VerifierPolicy::Production).unwrap();
    assert_eq!(payload.key_provenance, KEY_PROVENANCE_SE);
    assert_eq!(payload.device_uuid, "swift-fixture-device");

    // The epoch-2 snapshot fixture (byzantion/2.3) — the ceremony's
    // epoch>1 bytes, produced through the shim on-simulator. The payload
    // is rebuilt from the COMMITTED cert bytes (a pure function of
    // committed files — the randomized cert signature lives inside them)
    // and byte-compared; the outer signature is checked by verify; the
    // whole artifact admits under Production at epoch 2.
    let committed_snapshot2 =
        SignedSnapshot::decode(&include_bytes!("vectors/swift-snapshot-2.bin")[..]).unwrap();
    let rebuilt_payload =
        external_snapshot_payload_bytes(2, std::slice::from_ref(&cert), None, swift_pub).unwrap();
    assert_eq!(
        rebuilt_payload.as_slice(),
        committed_snapshot2.payload.as_slice()
    );
    let set = AuthorizedSet::from_snapshot(
        &committed_snapshot2,
        swift_pub,
        NOW,
        VerifierPolicy::Production,
    )
    .unwrap();
    assert_eq!((set.len(), set.epoch()), (1, 2));
    assert!(set.contains(&[0xE7u8; 32]));
}

/// The capability-key-bearing Swift fixture (byzantion/3.3): the epoch-4
/// re-key's cert shape produced on-simulator through the shim with a
/// populated tag-9 slot — same discipline as the base fixture (payload
/// byte-compared against a Rust rebuild over the mirrored inputs; signature
/// checked by VERIFY), plus the slot assertion that is the point: the
/// capability key crosses the FFI and the external-assembly path intact.
#[test]
fn swift_capability_fixture_is_byte_identical_and_production_valid() {
    let swift_pub = &include_bytes!("vectors/swift-root-pub.sec1")[..];
    let swift_payload = &include_bytes!("vectors/swift-cert-cap-payload.bin")[..];
    let swift_sig = &include_bytes!("vectors/swift-cert-cap-sig.bin")[..];

    // The Swift fixture inputs, mirrored byte-for-byte.
    let rebuilt = external_cert_payload_bytes(
        CertPayload {
            endpoint_id: [0xE8u8; 32].to_vec(),
            device_uuid: "swift-fixture-device-cap".to_string(),
            user_id: "operator".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: VECTOR_NOT_AFTER,
            format_version: 0,
            capability_pubkey: [0xD3u8; 32].to_vec(),
            transport_key_kind: 0,
            not_before_unix: VECTOR_NOT_BEFORE,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        },
        ExternalKeyCustody::SecureEnclave,
        swift_pub,
    )
    .unwrap();
    assert_eq!(rebuilt.as_slice(), swift_payload);

    let cert = assemble_cert(swift_payload.to_vec(), swift_sig.to_vec());
    let payload = verify_cert(&cert, swift_pub, NOW, VerifierPolicy::Production).unwrap();
    assert_eq!(payload.device_uuid, "swift-fixture-device-cap");
    assert_eq!(payload.capability_pubkey, [0xD3u8; 32].to_vec());
}

// =============================================================================
// Capability-envelope golden vectors (byzantion/3.1) — the envelope format is
// frozen the way the cert format was: from its first commit. Ed25519 (RFC
// 8032) signing is deterministic, so the committed signature is a pure
// function of (the fixture seed, the domain-separated message) — the sig pin
// is therefore also the strongest domain-separation pin: changing the label
// or dropping it would break the committed bytes.
//
// The envelope-vector world is built IN-MEMORY (deterministically, via the
// external-signer machinery under the fixed P-256 vector scalar): the issuer
// cert must carry the REAL fixture capability key, and the committed
// cert-vector files — frozen with a dummy capability slot — are deliberately
// untouched.
// =============================================================================

/// The fixed capability-key seed — test-only, deliberately public; continues
/// the [`VECTOR_SIGNING_SCALAR`] byte pattern (0x21..=0x40).
const VECTOR_CAPABILITY_SEED: [u8; 32] = [
    0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x2f, 0x30,
    0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40,
];

const ENVELOPE_VECTOR_ISSUER: &str = "envelope-vector-issuer";
const ENVELOPE_VECTOR_AUDIENCE: &str = "envelope-vector-audience";
const ENVELOPE_VECTOR_AUDIENCE_ENDPOINT: [u8; 32] = [0xD2u8; 32];
/// Fixed timestamps bracketing the tests' fixed `NOW` inside a default-TTL
/// window, so the committed envelope verifies forever under the fixed clock.
const ENVELOPE_VECTOR_ISSUED_AT: u64 = NOW - 3600;

/// Deterministically rebuild the envelope vector artifacts: the fixture
/// capability key, the two-member world it verifies against (issuer carrying
/// the fixture key; the audience's empty slot proves verification needs only
/// the ISSUER's), and the minted envelope.
fn build_envelope_vector_artifacts() -> (CapabilityKey, AuthorizedSet, CapabilityEnvelope) {
    let signer = vector_signer();
    let authority = signer.verifying_key().to_sec1_bytes().to_vec();
    let capability = CapabilityKey::from_seed(&VECTOR_CAPABILITY_SEED);

    let members = [
        (
            [0xD1u8; 32],
            ENVELOPE_VECTOR_ISSUER,
            capability.public_bytes().to_vec(),
        ),
        (
            ENVELOPE_VECTOR_AUDIENCE_ENDPOINT,
            ENVELOPE_VECTOR_AUDIENCE,
            vec![],
        ),
    ];
    let certs: Vec<DeviceCert> = members
        .iter()
        .map(|(id, dev, cap)| {
            let bytes = external_cert_payload_bytes(
                vector_fields(*id, dev, cap.clone()),
                ExternalKeyCustody::SecureEnclave,
                &authority,
            )
            .unwrap();
            let sig: Signature = signer.sign(&bytes);
            assemble_cert(bytes, sig.to_bytes().to_vec())
        })
        .collect();
    let payload_bytes = external_snapshot_payload_bytes(1, &certs, None, &authority).unwrap();
    let sig: Signature = signer.sign(&payload_bytes);
    let snapshot = assemble_snapshot(payload_bytes, sig.to_bytes().to_vec());
    let set = AuthorizedSet::from_snapshot(&snapshot, &authority, NOW, VerifierPolicy::Production)
        .unwrap();

    let envelope = mint_envelope(
        &capability,
        CapabilityEnvelopePayload {
            format_version: 0, // stamped by mint
            grant_payload: b"vector-grant-opaque".to_vec(),
            issuer_device_uuid: ENVELOPE_VECTOR_ISSUER.to_string(),
            audience_device_uuid: ENVELOPE_VECTOR_AUDIENCE.to_string(),
            issued_at_unix: ENVELOPE_VECTOR_ISSUED_AT,
            expires_at_unix: ENVELOPE_VECTOR_ISSUED_AT + ENVELOPE_DEFAULT_TTL_SECS,
            on_behalf_of_session: "00000000-1111-2222-3333-444444444444".to_string(),
        },
    )
    .unwrap();

    (capability, set, envelope)
}

#[test]
fn envelope_domain_label_and_constants_are_pinned() {
    // The exact label bytes are normative (the PRD pins them); the trailing
    // zero byte is part of the label. The window/skew constants are the
    // frozen verifier contract — moving any of these is a format event.
    assert_eq!(ENVELOPE_DOMAIN_LABEL, b"proxenos-capability-envelope-v1\0");
    assert_eq!(ENVELOPE_FORMAT_VERSION, 1);
    assert_eq!(ENVELOPE_MAX_VALIDITY_SECS, 604_800);
    assert_eq!(ENVELOPE_DEFAULT_TTL_SECS, 86_400);
    assert_eq!(ENVELOPE_FORWARD_SKEW_SECS, 120);
    // The phase-4 per-op TTL table (byzantion/4.2 + 4.3): the fleet-view
    // pull's short window and the inference dial's stream-start window are
    // part of the frozen verifier-facing contract too.
    assert_eq!(FLEET_VIEW_ENVELOPE_TTL_SECS, 120);
    assert_eq!(INFERENCE_ENVELOPE_TTL_SECS, 300);
}

#[test]
fn envelope_golden_vectors_pin_the_frozen_encoding() {
    let (capability, set, envelope) = build_envelope_vector_artifacts();

    // Byte-identity against the committed contract.
    assert_eq!(
        capability.public_bytes().as_slice(),
        &include_bytes!("vectors/capability-pub.bin")[..]
    );
    assert_eq!(
        envelope.payload.as_slice(),
        &include_bytes!("vectors/envelope-payload.bin")[..]
    );
    assert_eq!(
        envelope.sig.as_slice(),
        &include_bytes!("vectors/envelope-sig.bin")[..]
    );
    assert_eq!(
        envelope.encode_to_vec().as_slice(),
        &include_bytes!("vectors/envelope.bin")[..]
    );

    // The committed artifact itself verifies — decoded from the file, not
    // from the rebuild — presented by the audience's endpoint against the
    // Production-validated set.
    let committed =
        CapabilityEnvelope::decode(&include_bytes!("vectors/envelope.bin")[..]).unwrap();
    let verified = verify_envelope(&committed, &ENVELOPE_VECTOR_AUDIENCE_ENDPOINT, &set, NOW)
        .expect("the committed envelope must verify under the fixed clock");
    assert_eq!(verified.grant_payload(), b"vector-grant-opaque");
    assert_eq!(verified.issuer_device_uuid(), ENVELOPE_VECTOR_ISSUER);
    assert_eq!(
        verified.on_behalf_of_session(),
        "00000000-1111-2222-3333-444444444444"
    );
}

// =============================================================================
// The epoch-4 re-key snapshot vector (byzantion/3.3) — the ceremony shape the
// REAL epoch-4 re-mint produces: the SAME membership re-issued with EVERY
// cert's tag-9 capability slot populated. Format-neutral by construction —
// tag 9 is an already-fielded slot; the frozen cert/snapshot encodings and
// every previously committed vector file are untouched (this family only
// APPENDS `snapshot-4.bin`).
// =============================================================================

/// Member B's re-key capability seed — test-only, deliberately public;
/// continues the fixture byte pattern after [`VECTOR_CAPABILITY_SEED`]
/// (0x41..=0x60).
const REKEY_CAPABILITY_SEED: [u8; 32] = [
    0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x4b, 0x4c, 0x4d, 0x4e, 0x4f, 0x50,
    0x51, 0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x5b, 0x5c, 0x5d, 0x5e, 0x5f, 0x60,
];

/// Deterministically rebuild the epoch-4 re-key artifacts: cert A re-mints
/// byte-identical to the committed epoch-1 cert (its slot was populated from
/// birth; the fixed validity windows make the re-mint a byte-level no-op),
/// while cert B — committed with an EMPTY slot — gains the fixture
/// capability key. The epoch varint is 4 (the phone baseline 3 + 1).
fn build_epoch4_rekey_artifacts() -> (Vec<u8>, CapabilityKey, SignedSnapshot) {
    let signer = vector_signer();
    let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
    let capability_b = CapabilityKey::from_seed(&REKEY_CAPABILITY_SEED);
    let members = [
        ([0xA1u8; 32], "vector-device-a", [0xC1u8; 32].to_vec()),
        (
            [0xB2u8; 32],
            "vector-device-b",
            capability_b.public_bytes().to_vec(),
        ),
    ];
    let certs: Vec<DeviceCert> = members
        .iter()
        .map(|(id, dev, cap)| {
            let bytes = external_cert_payload_bytes(
                vector_fields(*id, dev, cap.clone()),
                ExternalKeyCustody::SecureEnclave,
                &issuer,
            )
            .unwrap();
            let sig: Signature = signer.sign(&bytes);
            assemble_cert(bytes, sig.to_bytes().to_vec())
        })
        .collect();
    let payload = external_snapshot_payload_bytes(4, &certs, None, &issuer).unwrap();
    let sig: Signature = signer.sign(&payload);
    let snapshot4 = assemble_snapshot(payload, sig.to_bytes().to_vec());
    (issuer, capability_b, snapshot4)
}

#[test]
fn epoch4_rekey_snapshot_vector_pins_the_ceremony_shape() {
    let (issuer, capability_b, snapshot4) = build_epoch4_rekey_artifacts();

    // Byte-identity against the committed contract; the retained member's
    // cert is byte-identical to the committed epoch-1 cert (the re-mint
    // changed exactly one thing fleet-wide: the capability slots).
    assert_eq!(
        snapshot4.encode_to_vec().as_slice(),
        &include_bytes!("vectors/snapshot-4.bin")[..]
    );
    let cert_a = &include_bytes!("vectors/cert.bin")[..];
    assert!(
        snapshot4
            .encode_to_vec()
            .windows(cert_a.len())
            .any(|w| w == cert_a)
    );

    // The committed artifact admits under Production at epoch 4 with the
    // SAME membership as epoch 1 — zero members changed, keys added.
    let committed = SignedSnapshot::decode(&include_bytes!("vectors/snapshot-4.bin")[..]).unwrap();
    let set4 =
        AuthorizedSet::from_snapshot(&committed, &issuer, NOW, VerifierPolicy::Production).unwrap();
    assert_eq!((set4.len(), set4.epoch()), (2, 4));
    assert!(set4.contains(&[0xA1u8; 32]) && set4.contains(&[0xB2u8; 32]));

    // The functional half — the byzantion/3.4 positive arm's hermetic twin:
    // an envelope minted under B's NEW capability key verifies against the
    // epoch-4 set (audience A; the verifier passes its OWN endpoint).
    let envelope = mint_envelope(
        &capability_b,
        CapabilityEnvelopePayload {
            format_version: 0, // stamped by mint
            grant_payload: b"epoch4-grant-opaque".to_vec(),
            issuer_device_uuid: "vector-device-b".to_string(),
            audience_device_uuid: "vector-device-a".to_string(),
            issued_at_unix: ENVELOPE_VECTOR_ISSUED_AT,
            expires_at_unix: ENVELOPE_VECTOR_ISSUED_AT + ENVELOPE_DEFAULT_TTL_SECS,
            on_behalf_of_session: "00000000-1111-2222-3333-444444444444".to_string(),
        },
    )
    .unwrap();
    let verified = verify_envelope(&envelope, &[0xA1u8; 32], &set4, NOW)
        .expect("the re-keyed issuer's envelope must verify against the epoch-4 set");
    assert_eq!(verified.issuer_device_uuid(), "vector-device-b");

    // The honest-by-construction sequencing (the byzantion/3 riders): the
    // SAME envelope against the epoch-1 set — where B's committed cert
    // carries an empty slot — refuses closed.
    let snapshot1 = SignedSnapshot::decode(&include_bytes!("vectors/snapshot-1.bin")[..]).unwrap();
    let set1 =
        AuthorizedSet::from_snapshot(&snapshot1, &issuer, NOW, VerifierPolicy::Production).unwrap();
    assert!(matches!(
        verify_envelope(&envelope, &[0xA1u8; 32], &set1, NOW),
        Err(EnvelopeError::IssuerHasNoCapabilityKey)
    ));
}

#[test]
#[ignore = "regenerates tests/vectors/ — the committed bytes are the contract; run only on a deliberate vector change"]
fn regenerate_golden_vectors() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    std::fs::create_dir_all(&dir).unwrap();
    let (issuer, cert_a, snapshot, snapshot2) = build_vector_artifacts();
    std::fs::write(dir.join("root-pub.sec1"), &issuer).unwrap();
    std::fs::write(dir.join("cert-payload.bin"), &cert_a.payload).unwrap();
    std::fs::write(dir.join("cert-sig.bin"), &cert_a.root_sig).unwrap();
    std::fs::write(dir.join("cert.bin"), cert_a.encode_to_vec()).unwrap();
    std::fs::write(dir.join("snapshot-1.bin"), snapshot.encode_to_vec()).unwrap();
    std::fs::write(dir.join("snapshot-2.bin"), snapshot2.encode_to_vec()).unwrap();

    // The capability-envelope family (byzantion/3.1).
    let (capability, _set, envelope) = build_envelope_vector_artifacts();
    std::fs::write(dir.join("capability-pub.bin"), capability.public_bytes()).unwrap();
    std::fs::write(dir.join("envelope-payload.bin"), &envelope.payload).unwrap();
    std::fs::write(dir.join("envelope-sig.bin"), &envelope.sig).unwrap();
    std::fs::write(dir.join("envelope.bin"), envelope.encode_to_vec()).unwrap();

    // The epoch-4 re-key family (byzantion/3.3).
    let (_, _, snapshot4) = build_epoch4_rekey_artifacts();
    std::fs::write(dir.join("snapshot-4.bin"), snapshot4.encode_to_vec()).unwrap();
}
