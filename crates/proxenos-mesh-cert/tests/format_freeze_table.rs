// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Deterministic table-driven cases for the format-freeze guards
//! (byzantion/1.2, continued at v2 by byzantion/5.1 — ADR 0019, and at v3 by
//! gortyn/1.1 — ADR 0030) — the sibling of `format_freeze_proptest.rs` (the
//! repo's proptest+table convention): the provenance × policy matrix (freeze
//! item ⑥) and a snapshot-tamper table (freeze item ⑤). Since byzantion/1.5
//! also the external-signer mint API's format-identity/admission cases and
//! the committed golden vectors (`tests/vectors/` — the cross-language
//! conformance contract, byte-checked in the default gate). Since
//! byzantion/5.1 the committed **v1** vectors are RETAINED as executable
//! REFUSAL fixtures; since gortyn/1.1 the **v2** vectors join them (strict
//! v3-only verifiers), with new v3 vectors — canonical-UUID member names,
//! the relay-ceiling shapes — beside them, plus the confirmation-words
//! fixture (ADR 0030 decision 4).

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use prost::Message;
use proxenos_mesh_cert::grant_v1_string_has_allowed_scalars;
use proxenos_mesh_cert::{
    ALL_DOMAIN_LABELS, ALL_GRANT_PROFILES, ALL_GRANT_SET_PROFILES, AuthorizedSet,
    CERT_DOMAIN_LABEL, CERT_DOMAIN_LABEL_V3, CONFIRMATION_WORDS, CONFIRMATION_WORDS_DOMAIN_LABEL,
    CONNECT_TOKEN_FORMAT_VERSION, CONNECT_TOKEN_MAX_LEN, CapabilityEnvelope,
    CapabilityEnvelopePayload, CapabilityKey, CertError, CertPayload, DeviceCert,
    ENVELOPE_DEFAULT_TTL_SECS, ENVELOPE_DOMAIN_LABEL, ENVELOPE_FORMAT_VERSION,
    ENVELOPE_FORWARD_SKEW_SECS, ENVELOPE_MAX_VALIDITY_SECS, EnvelopeError, ExternalKeyCustody,
    FLEET_VIEW_ENVELOPE_TTL_SECS, FORMAT_VERSION, GRANT_CLASS_INFERENCE_EGRESS,
    GRANT_CLASS_PRIVILEGED_COMMAND, GRANT_CLASS_SSH_ADMISSION, GRANT_CLASS_SSH_SIGNING,
    GRANT_FORMAT_VERSION_V1, GRANT_INFERENCE_EGRESS_DOMAIN_LABEL_V1,
    GRANT_INFERENCE_EGRESS_PROFILE_V1, GRANT_MAX_BINDING_BYTES, GRANT_MAX_ID_BYTES,
    GRANT_MAX_VALIDITY_SECS, GRANT_PRIVILEGED_COMMAND_DOMAIN_LABEL_V1,
    GRANT_PRIVILEGED_COMMAND_PROFILE_V1, GRANT_SET_DOMAIN_LABEL_V1, GRANT_SET_FORMAT_VERSION_V1,
    GRANT_SET_MAX_RECORDS, GRANT_SET_MAX_SEQ, GRANT_SET_PROFILE_V1,
    GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, GRANT_SSH_ADMISSION_PROFILE_V1,
    GRANT_SSH_SIGNING_DOMAIN_LABEL_V1, GRANT_SSH_SIGNING_PROFILE_V1, GrantError, GrantProfile,
    GrantRecord, GrantRecordPayload, GrantSet, GrantSetPayload, GrantSignatureSuite,
    INFERENCE_ENVELOPE_TTL_SECS, KEY_BINDING_CONFIRMATION_WORDS_DOMAIN_LABEL,
    KEY_PROVENANCE_DEV_SOFTWARE, KEY_PROVENANCE_SE, KEY_PROVENANCE_STRONGBOX,
    MEMBER_CERT_CLOCK_SKEW_SECS, MEMBER_CERT_MAX_REMAINING_LIFE_SECS, MINT_CURRENT_GRANT_PROFILES,
    MINT_CURRENT_GRANT_SET_PROFILE, MeshRoot, RELAY_REGISTRATION_DOMAIN_LABEL,
    RELAY_REGISTRATION_NONCE_LEN, RELAY_ROLE_RELAY, REVOCATION_DOMAIN_LABEL,
    REVOCATION_DOMAIN_LABEL_V3, RelayEntry, RelayRegistrationAction, RelayRegistrationError,
    RelayVoucher, RelayVoucherPayload, SNAPSHOT_DOMAIN_LABEL, SNAPSHOT_DOMAIN_LABEL_V3,
    SNAPSHOT_FORMAT_VERSION, SUBSCRIBE_BIND_DOMAIN_LABEL, SUBSCRIBE_BIND_NONCE_LEN,
    SUPPORTED_GRANT_PROFILES, SUPPORTED_GRANT_SET_PROFILES, SignedSnapshot, SubscribeBindError,
    TRANSPORT_KEY_ED25519_IROH, VOUCHER_DOMAIN_LABEL, VOUCHER_FORMAT_VERSION,
    VOUCHER_FORWARD_SKEW_SECS, VOUCHER_MAX_VALIDITY_SECS, VOUCHER_TIER_BASIC, VOUCHER_TIER_PREMIUM,
    VOUCHER_TOKEN_MAX_LEN, VerifierPolicy, VoucherError, VoucherIssuerKey,
    assemble_cert_from_signing_bytes, assemble_grant_record, assemble_grant_set,
    assemble_snapshot_from_signing_bytes, confirmation_words, decode_connect_token,
    encode_connect_token, external_cert_signing_bytes, external_snapshot_signing_bytes,
    grant_record_signing_bytes, grant_set_signing_bytes, issuer_key_id_of,
    key_binding_confirmation_words, mint_envelope, mint_voucher, relay_registration_signing_bytes,
    subscribe_bind_signing_bytes, verify_basic_voucher, verify_cert, verify_envelope,
    verify_grant_record, verify_grant_set, verify_snapshot_root_signature, verify_voucher,
};
use proxenos_mesh_cert::{decode_token, encode_token};
use proxenos_mesh_cert::{relay_entry_input_error, relay_set_input_errors};

const NOW: u64 = 1_800_000_000;

/// The exact signed message — `label || payload` (the crate's private
/// helper, mirrored for the raw signers external tests must build).
fn labeled(label: &[u8], payload_bytes: &[u8]) -> Vec<u8> {
    let mut msg = label.to_vec();
    msg.extend_from_slice(payload_bytes);
    msg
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
            signing: <SigningKey as p256::elliptic_curve::Generate>::generate(),
        }
    }

    fn public_sec1(&self) -> Vec<u8> {
        self.signing.verifying_key().to_sec1_bytes().to_vec()
    }

    fn sign_cert(&self, payload: &CertPayload) -> DeviceCert {
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&labeled(CERT_DOMAIN_LABEL_V3, &bytes));
        DeviceCert {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        }
    }
}

/// Pin the RETAINED v2 label bytes — superseded at gortyn/1.1 (ADR 0030) but
/// never edited (the append-only label rule; the retained v2 refusal
/// fixtures were signed under them). The trailing NUL is part of each label.
#[test]
fn v2_domain_labels_are_pinned() {
    assert_eq!(CERT_DOMAIN_LABEL, b"proxenos-device-cert-v2\0");
    assert_eq!(SNAPSHOT_DOMAIN_LABEL, b"proxenos-membership-snapshot-v2\0");
    assert_eq!(REVOCATION_DOMAIN_LABEL, b"proxenos-revocation-list-v2\0");
}

/// Pin the v3 label bytes and version constants — the normative values from
/// ADR 0030 (the trailing NUL is part of each label; the confirmation-words
/// label is a hash-domain label, same append-only rule). Moving any of these
/// is a format event; a v4 appends NEW constants, never edits these.
#[test]
fn v3_domain_labels_and_version_constants_are_pinned() {
    assert_eq!(CERT_DOMAIN_LABEL_V3, b"proxenos-device-cert-v3\0");
    assert_eq!(
        SNAPSHOT_DOMAIN_LABEL_V3,
        b"proxenos-membership-snapshot-v3\0"
    );
    assert_eq!(REVOCATION_DOMAIN_LABEL_V3, b"proxenos-revocation-list-v3\0");
    assert_eq!(
        CONFIRMATION_WORDS_DOMAIN_LABEL,
        b"proxenos-confirmation-words-uuid-v1\0"
    );
    assert_eq!(
        KEY_BINDING_CONFIRMATION_WORDS_DOMAIN_LABEL,
        b"proxenos-confirmation-words-keybinding-v1\0"
    );
    assert_eq!(FORMAT_VERSION, 3);
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 3);
    assert_eq!(RELAY_ROLE_RELAY, 1);
}

/// Pin the grant family's frozen values — the same discipline the cert,
/// snapshot, envelope and voucher families already get, applied to the family
/// A3 is about to freeze. The labels are the signing preimage's prefix and the
/// class discriminants select which one, so a typo in either is a silent
/// cross-language divergence rather than a failure: a second implementation
/// that spells a label differently produces signatures this crate refuses, and
/// one that numbers a class differently verifies the wrong binding grammar
/// against the right signature.
///
/// The `ALL_DOMAIN_LABELS` distinctness guard cannot substitute for this — it
/// proves the labels differ from each other, not that any of them is the value
/// the ceremony, the phone, and the committed vectors agree on. A v2 appends
/// NEW profile constants keyed on `(class, format_version)`,
/// never edits these.
#[test]
fn grant_domain_labels_and_constants_are_pinned() {
    assert_eq!(
        GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1,
        b"proxenos-grant-ssh-admission-v1\0"
    );
    assert_eq!(
        GRANT_SSH_SIGNING_DOMAIN_LABEL_V1,
        b"proxenos-grant-ssh-signing-v1\0"
    );
    assert_eq!(
        GRANT_INFERENCE_EGRESS_DOMAIN_LABEL_V1,
        b"proxenos-grant-inference-egress-v1\0"
    );
    assert_eq!(
        GRANT_PRIVILEGED_COMMAND_DOMAIN_LABEL_V1,
        b"proxenos-grant-privileged-command-v1\0"
    );
    assert_eq!(GRANT_SET_DOMAIN_LABEL_V1, b"proxenos-grant-set-v1\0");

    assert_eq!(GRANT_FORMAT_VERSION_V1, 1);
    assert_eq!(GRANT_SET_FORMAT_VERSION_V1, 1);

    assert_eq!(GRANT_SSH_ADMISSION_PROFILE_V1.class(), 1);
    assert_eq!(GRANT_SSH_ADMISSION_PROFILE_V1.format_version(), 1);
    assert_eq!(
        GRANT_SSH_ADMISSION_PROFILE_V1.domain_label(),
        GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1
    );
    assert_eq!(GRANT_SSH_SIGNING_PROFILE_V1.class(), 2);
    assert_eq!(GRANT_SSH_SIGNING_PROFILE_V1.format_version(), 1);
    assert_eq!(
        GRANT_SSH_SIGNING_PROFILE_V1.domain_label(),
        GRANT_SSH_SIGNING_DOMAIN_LABEL_V1
    );
    assert_eq!(GRANT_INFERENCE_EGRESS_PROFILE_V1.class(), 3);
    assert_eq!(GRANT_INFERENCE_EGRESS_PROFILE_V1.format_version(), 1);
    assert_eq!(
        GRANT_INFERENCE_EGRESS_PROFILE_V1.domain_label(),
        GRANT_INFERENCE_EGRESS_DOMAIN_LABEL_V1
    );
    assert_eq!(GRANT_PRIVILEGED_COMMAND_PROFILE_V1.class(), 4);
    assert_eq!(GRANT_PRIVILEGED_COMMAND_PROFILE_V1.format_version(), 1);
    assert_eq!(
        GRANT_PRIVILEGED_COMMAND_PROFILE_V1.domain_label(),
        GRANT_PRIVILEGED_COMMAND_DOMAIN_LABEL_V1
    );
    assert_eq!(GRANT_SET_PROFILE_V1.format_version(), 1);
    assert_eq!(
        GRANT_SET_PROFILE_V1.domain_label(),
        GRANT_SET_DOMAIN_LABEL_V1
    );
    for profile in [
        GRANT_SSH_ADMISSION_PROFILE_V1,
        GRANT_SSH_SIGNING_PROFILE_V1,
        GRANT_INFERENCE_EGRESS_PROFILE_V1,
        GRANT_PRIVILEGED_COMMAND_PROFILE_V1,
    ] {
        assert_eq!(
            profile.signature_suite(),
            GrantSignatureSuite::P256EcdsaSha256Fixed64
        );
    }
    assert_eq!(
        GRANT_SET_PROFILE_V1.signature_suite(),
        GrantSignatureSuite::P256EcdsaSha256Fixed64
    );

    assert_eq!(
        ALL_GRANT_PROFILES,
        &[
            GRANT_SSH_ADMISSION_PROFILE_V1,
            GRANT_SSH_SIGNING_PROFILE_V1,
            GRANT_INFERENCE_EGRESS_PROFILE_V1,
            GRANT_PRIVILEGED_COMMAND_PROFILE_V1,
        ]
    );
    assert_eq!(ALL_GRANT_SET_PROFILES, &[GRANT_SET_PROFILE_V1]);
    assert_eq!(
        SUPPORTED_GRANT_PROFILES,
        &[
            GRANT_SSH_ADMISSION_PROFILE_V1,
            GRANT_SSH_SIGNING_PROFILE_V1,
            GRANT_INFERENCE_EGRESS_PROFILE_V1,
            GRANT_PRIVILEGED_COMMAND_PROFILE_V1,
        ]
    );
    assert_eq!(SUPPORTED_GRANT_SET_PROFILES, &[GRANT_SET_PROFILE_V1]);
    assert_eq!(
        MINT_CURRENT_GRANT_PROFILES,
        &[
            GRANT_SSH_ADMISSION_PROFILE_V1,
            GRANT_SSH_SIGNING_PROFILE_V1,
            GRANT_INFERENCE_EGRESS_PROFILE_V1,
            GRANT_PRIVILEGED_COMMAND_PROFILE_V1,
        ]
    );
    assert_eq!(MINT_CURRENT_GRANT_SET_PROFILE, GRANT_SET_PROFILE_V1);

    // The discriminants are inside the signed payload and select the label, so
    // they are format, not enum ergonomics.
    assert_eq!(GRANT_CLASS_SSH_ADMISSION, 1);
    assert_eq!(GRANT_CLASS_SSH_SIGNING, 2);
    assert_eq!(GRANT_CLASS_INFERENCE_EGRESS, 3);
    assert_eq!(GRANT_CLASS_PRIVILEGED_COMMAND, 4);

    // The ceilings a second implementation must refuse at, not merely tolerate.
    assert_eq!(GRANT_MAX_VALIDITY_SECS, 365 * 24 * 3600);
    assert_eq!(GRANT_MAX_BINDING_BYTES, 4096);
    assert_eq!(GRANT_MAX_ID_BYTES, 128);
    assert_eq!(GRANT_SET_MAX_RECORDS, 1024);
    assert_eq!(GRANT_SET_MAX_SEQ, (1 << 53) - 1);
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
            ..member_payload([42u8; 32], "00000000-0000-4000-8000-0000000000f0")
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
        root.mint(member_payload(a, "00000000-0000-4000-8000-0000000000aa"))
            .unwrap(),
        root.mint(member_payload(b, "00000000-0000-4000-8000-0000000000ab"))
            .unwrap(),
    ];
    let snapshot = root
        .sign_snapshot(3, &certs, &["00000000-0000-4000-8000-0000000000ab"])
        .expect("sign snapshot");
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
/// Since byzantion/5.1 the external builder returns the LABELED signing
/// bytes; the format identity is a property of the payload underneath.
#[test]
fn external_and_mint_payloads_differ_at_exactly_the_provenance_varint() {
    let root = MeshRoot::generate();
    let issuer = root.root_public_sec1();
    let mut fields = member_payload([42u8; 32], "00000000-0000-4000-8000-0000000000f0");
    fields.capability_pubkey = fixture_capability_pub(43);
    let minted = root.mint(fields.clone()).unwrap();

    for (custody, token) in [
        (ExternalKeyCustody::SecureEnclave, KEY_PROVENANCE_SE),
        (ExternalKeyCustody::StrongBox, KEY_PROVENANCE_STRONGBOX),
    ] {
        let signing_bytes = external_cert_signing_bytes(fields.clone(), custody, &issuer).unwrap();
        let external = signing_bytes.strip_prefix(CERT_DOMAIN_LABEL_V3).unwrap();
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
/// signing-bytes builders, signed directly on p256, reattached with the
/// label-stripping assemblers) admits under `Production` — the wire path the
/// phone root produces, end to end. The snapshot carries a relay entry, so
/// the ceiling survives the external path too.
#[test]
fn externally_assembled_se_chain_admits_under_production() {
    let signing = <SigningKey as p256::elliptic_curve::Generate>::generate();
    let issuer = signing.verifying_key().to_sec1_bytes().to_vec();
    let a = [1u8; 32];
    let b = [2u8; 32];
    let mut certs = Vec::new();
    for (id, dev) in [
        (a, "00000000-0000-4000-8000-0000000000aa"),
        (b, "00000000-0000-4000-8000-0000000000ab"),
    ] {
        let bytes = external_cert_signing_bytes(
            member_payload(id, dev),
            ExternalKeyCustody::SecureEnclave,
            &issuer,
        )
        .unwrap();
        let sig: Signature = signing.sign(&bytes);
        certs.push(assemble_cert_from_signing_bytes(bytes, sig.to_bytes().to_vec()).unwrap());
    }
    let relays = [RelayEntry {
        name: "fsn1".to_string(),
        url: "https://fsn1.relay.proxenos.systems".to_string(),
        roles: 0, // force-stamped by the builder
        region: "eu-fsn1".to_string(),
    }];
    let signing_bytes = external_snapshot_signing_bytes(1, &certs, None, &relays, &issuer).unwrap();
    let sig: Signature = signing.sign(&signing_bytes);
    let snapshot =
        assemble_snapshot_from_signing_bytes(signing_bytes, sig.to_bytes().to_vec()).unwrap();

    let set =
        AuthorizedSet::from_snapshot(&snapshot, &issuer, NOW, VerifierPolicy::Production).unwrap();
    assert_eq!((set.len(), set.epoch()), (2, 1));
    assert!(set.contains(&a) && set.contains(&b));
    assert_eq!(set.relays().len(), 1);
    assert_eq!(set.relays()[0].roles, RELAY_ROLE_RELAY);
}

// =============================================================================
// Golden vectors (byzantion/1.5; v2 family byzantion/5.1; v3 family
// gortyn/1.1 — ADR 0030) — the repo's first committed cross-language
// conformance contract: fixed-key, se-stamped, externally assembled, RFC 6979
// deterministic. The byte-compares pin the v3 encoding (including against
// future prost upgrades); the admission check proves the committed artifacts
// stay Production-valid. The RETAINED v1 AND v2 files are executable refusal
// fixtures (strict v3-only verifiers — see
// v1_vectors_are_executable_refusal_fixtures /
// v2_vectors_are_executable_refusal_fixtures). The Swift suite consumes the
// v3 files (payload bytes verified via CryptoKit against root-pub.sec1);
// v3 member names are canonical UUIDs, per the format.
//
// The committed bytes are the CONTRACT — regenerate only on a deliberate
// vector change (writes ONLY the v3 + envelope families; the v1 and v2 files
// are frozen history and never rewritten):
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

/// The clock the frozen cert vectors verify at. Their signed expiry is decades
/// past `NOW`, which the member-cert remaining-life ceiling refuses (pinned in
/// `golden_vectors_pin_the_v3_encoding`); the bytes are frozen, so the
/// verifying clock moves into their final N1 instead. Envelope, grant and
/// voucher windows still verify at `NOW`.
const VECTOR_NOW: u64 = VECTOR_NOT_AFTER - MEMBER_CERT_MAX_REMAINING_LIFE_SECS;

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

/// The fsn1-shaped vector relay entry (the standing region's real shape from
/// the PRD runbook) — roles deliberately 0: the builder's force-stamp is
/// part of what the committed bytes pin.
fn vector_relay_entry() -> RelayEntry {
    RelayEntry {
        name: "fsn1".to_string(),
        url: "https://fsn1.relay.proxenos.systems".to_string(),
        roles: 0,
        region: "eu-fsn1".to_string(),
    }
}

/// Deterministically rebuild every v3 vector artifact from the in-code
/// inputs. Three snapshot shapes pin the v3 encoding: epoch 1 with the
/// fsn1-shaped relay entry (the first-ceremony shape), epoch 2 as the
/// ceremony re-mint — cert A retained, cert B omitted, ceiling carried —
/// pinning both the epoch varint and the membership-change encoding, and
/// the empty-relays LAN-only shape. Member names are canonical UUIDs (the
/// v3 grammar; the trailing bytes echo the old `vector-device-a/b`).
fn build_vector_artifacts() -> (
    Vec<u8>,
    DeviceCert,
    SignedSnapshot,
    SignedSnapshot,
    SignedSnapshot,
) {
    let signer = vector_signer();
    let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
    let members = [
        (
            [0xA1u8; 32],
            "00000000-0000-4000-8000-00000000ec0a",
            fixture_capability_pub(0xC1),
        ),
        ([0xB2u8; 32], "00000000-0000-4000-8000-00000000ec0b", vec![]),
    ];
    let certs: Vec<DeviceCert> = members
        .iter()
        .map(|(id, dev, cap)| {
            let bytes = external_cert_signing_bytes(
                vector_fields(*id, dev, cap.clone()),
                ExternalKeyCustody::SecureEnclave,
                &issuer,
            )
            .unwrap();
            let sig: Signature = signer.sign(&bytes);
            assemble_cert_from_signing_bytes(bytes, sig.to_bytes().to_vec()).unwrap()
        })
        .collect();
    let relays = [vector_relay_entry()];
    let sign_snapshot = |epoch: u64, certs: &[DeviceCert], relays: &[RelayEntry]| {
        let bytes = external_snapshot_signing_bytes(epoch, certs, None, relays, &issuer).unwrap();
        let sig: Signature = signer.sign(&bytes);
        assemble_snapshot_from_signing_bytes(bytes, sig.to_bytes().to_vec()).unwrap()
    };
    let snapshot = sign_snapshot(1, &certs, &relays);
    let snapshot2 = sign_snapshot(2, &certs[..1], &relays);
    let snapshot_empty = sign_snapshot(1, &certs, &[]);

    (
        issuer,
        certs.into_iter().next().unwrap(),
        snapshot,
        snapshot2,
        snapshot_empty,
    )
}

#[test]
fn golden_vectors_pin_the_v3_encoding() {
    let (issuer, cert_a, snapshot, snapshot2, snapshot_empty) = build_vector_artifacts();

    // Byte-identity against the committed contract.
    assert_eq!(
        issuer.as_slice(),
        &include_bytes!("vectors/root-pub.sec1")[..]
    );
    assert_eq!(
        cert_a.payload.as_slice(),
        &include_bytes!("vectors/cert-v3-payload.bin")[..]
    );
    assert_eq!(
        cert_a.root_sig.as_slice(),
        &include_bytes!("vectors/cert-v3-sig.bin")[..]
    );
    assert_eq!(
        cert_a.encode_to_vec().as_slice(),
        &include_bytes!("vectors/cert-v3.bin")[..]
    );
    assert_eq!(
        snapshot.encode_to_vec().as_slice(),
        &include_bytes!("vectors/snapshot-v3-1.bin")[..]
    );
    assert_eq!(
        snapshot2.encode_to_vec().as_slice(),
        &include_bytes!("vectors/snapshot-v3-2.bin")[..]
    );
    assert_eq!(
        snapshot_empty.encode_to_vec().as_slice(),
        &include_bytes!("vectors/snapshot-v3-empty-relays.bin")[..]
    );

    // The committed artifacts themselves verify and admit under Production —
    // decoded from the files, not from the rebuild.
    let committed_cert = DeviceCert::decode(&include_bytes!("vectors/cert-v3.bin")[..]).unwrap();
    // At the fixed `NOW` the frozen expiry is beyond the ceiling: refused by
    // name, with the inputs carried.
    assert_eq!(
        verify_cert(&committed_cert, &issuer, NOW, VerifierPolicy::Production),
        Err(CertError::RemainingLifeExceedsCeiling {
            not_after_unix: VECTOR_NOT_AFTER,
            now_unix: NOW,
        })
    );
    let payload = verify_cert(
        &committed_cert,
        &issuer,
        VECTOR_NOW,
        VerifierPolicy::Production,
    )
    .unwrap();
    assert_eq!(payload.key_provenance, KEY_PROVENANCE_SE);
    assert_eq!(payload.format_version, FORMAT_VERSION);
    let committed_snapshot =
        SignedSnapshot::decode(&include_bytes!("vectors/snapshot-v3-1.bin")[..]).unwrap();
    let set = AuthorizedSet::from_snapshot(
        &committed_snapshot,
        &issuer,
        VECTOR_NOW,
        VerifierPolicy::Production,
    )
    .unwrap();
    assert_eq!((set.len(), set.epoch()), (2, 1));
    assert!(set.contains(&[0xA1u8; 32]) && set.contains(&[0xB2u8; 32]));
    // The committed ceiling: one fsn1-shaped entry, the role bit stamped by
    // the builder (the input's roles field was 0).
    let [relay] = set.relays() else {
        panic!("expected exactly one relay entry, got {:?}", set.relays());
    };
    assert_eq!(relay.name, "fsn1");
    assert_eq!(relay.url, "https://fsn1.relay.proxenos.systems");
    assert_eq!(relay.roles, RELAY_ROLE_RELAY);
    assert_eq!(relay.region, "eu-fsn1");

    // The epoch-2 re-mint admits under Production and carries the omission
    // (member A retained, member B gone) with the ceiling carried.
    let committed_snapshot2 =
        SignedSnapshot::decode(&include_bytes!("vectors/snapshot-v3-2.bin")[..]).unwrap();
    let set2 = AuthorizedSet::from_snapshot(
        &committed_snapshot2,
        &issuer,
        VECTOR_NOW,
        VerifierPolicy::Production,
    )
    .unwrap();
    assert_eq!((set2.len(), set2.epoch()), (1, 2));
    assert!(set2.contains(&[0xA1u8; 32]) && !set2.contains(&[0xB2u8; 32]));
    assert_eq!(set2.relays().len(), 1);

    // The empty-relays shape is the signed LAN-only posture — admitted, with
    // an empty ceiling.
    let committed_empty =
        SignedSnapshot::decode(&include_bytes!("vectors/snapshot-v3-empty-relays.bin")[..])
            .unwrap();
    let set_empty = AuthorizedSet::from_snapshot(
        &committed_empty,
        &issuer,
        VECTOR_NOW,
        VerifierPolicy::Production,
    )
    .unwrap();
    assert_eq!((set_empty.len(), set_empty.epoch()), (2, 1));
    assert!(set_empty.relays().is_empty());
}

// =============================================================================
// The v1 golden vectors — RETAINED as executable REFUSAL fixtures
// (byzantion/5.1, ADR 0019; discipline continued at v3 by gortyn/1.1):
// strict v3-only verifiers refuse every committed v1 artifact loudly BY
// NAME, and the refusal is a hard Err (the consumer keeps its installed
// set). cert{,-payload,-sig}.bin + snapshot-{1,2}.bin are the byzantion/1.5
// originals (snapshot-1/2 doubling as their era's install-iff-greater
// rollback pair), snapshot-4.bin the byzantion/3.3 re-key shape, and the
// swift-* files the layer-2 fixtures. The v2 family joins them below
// (v2_vectors_are_executable_refusal_fixtures) — every superseded version
// stays executable.
// =============================================================================

#[test]
fn v1_vectors_are_executable_refusal_fixtures() {
    let issuer = &include_bytes!("vectors/root-pub.sec1")[..];
    let swift_pub = &include_bytes!("vectors/swift-root-pub.sec1")[..];
    let policies = [VerifierPolicy::Production, VerifierPolicy::AllowDevSoftware];

    // Certs: the Rust-built v1 original and the two Swift layer-2 fixtures
    // (payload + signature pairs; there is no full-cert swift file).
    let committed = DeviceCert::decode(&include_bytes!("vectors/cert.bin")[..]).unwrap();
    let swift = DeviceCert {
        payload: include_bytes!("vectors/swift-cert-payload.bin").to_vec(),
        root_sig: include_bytes!("vectors/swift-cert-sig.bin").to_vec(),
    };
    let swift_cap = DeviceCert {
        payload: include_bytes!("vectors/swift-cert-cap-payload.bin").to_vec(),
        root_sig: include_bytes!("vectors/swift-cert-cap-sig.bin").to_vec(),
    };
    for (name, cert, pin) in [
        ("cert.bin", &committed, issuer),
        ("swift-cert", &swift, swift_pub),
        ("swift-cert-cap", &swift_cap, swift_pub),
    ] {
        for policy in policies {
            assert_eq!(
                verify_cert(cert, pin, NOW, policy),
                Err(CertError::UnsupportedFormatVersion),
                "{name} must refuse naming the version under {policy:?}"
            );
        }
    }

    // Snapshots: the epoch-1/2 pair, the epoch-4 re-key shape, and the Swift
    // epoch-2 fixture.
    for (name, bytes, pin) in [
        (
            "snapshot-1.bin",
            &include_bytes!("vectors/snapshot-1.bin")[..],
            issuer,
        ),
        (
            "snapshot-2.bin",
            &include_bytes!("vectors/snapshot-2.bin")[..],
            issuer,
        ),
        (
            "snapshot-4.bin",
            &include_bytes!("vectors/snapshot-4.bin")[..],
            issuer,
        ),
        (
            "swift-snapshot-2.bin",
            &include_bytes!("vectors/swift-snapshot-2.bin")[..],
            swift_pub,
        ),
    ] {
        let snapshot = SignedSnapshot::decode(bytes).unwrap();
        for policy in policies {
            assert_eq!(
                AuthorizedSet::from_snapshot(&snapshot, pin, NOW, policy).err(),
                Some(CertError::UnsupportedSnapshotFormatVersion),
                "{name} must refuse naming the version under {policy:?}"
            );
        }
    }
}

// =============================================================================
// The v2 golden vectors — RETAINED as executable REFUSAL fixtures
// (gortyn/1.1, ADR 0030): the exact v1 precedent, one version later. The
// Rust-built v2 family (cert-v2*.bin, snapshot-v2-*.bin) and the
// Swift-produced swift-v2-* fixtures (byzantion/5.2) all refuse loudly BY
// NAME under strict v3-only verifiers, under both policies. The swift-v2
// cert files carry SIGNING BYTES (v2 LABEL || payload) — the v2 label is
// stripped here with the retained v2 constant; the payload inside carries
// format_version 2, which is what refuses.
// =============================================================================

#[test]
fn v2_vectors_are_executable_refusal_fixtures() {
    let issuer = &include_bytes!("vectors/root-pub.sec1")[..];
    let swift_pub = &include_bytes!("vectors/swift-v2-root-pub.sec1")[..];
    let policies = [VerifierPolicy::Production, VerifierPolicy::AllowDevSoftware];

    // Certs: the Rust-built v2 original plus the two Swift layer-2 signing
    // byte/signature pairs, reassembled under the retained v2 label.
    let committed = DeviceCert::decode(&include_bytes!("vectors/cert-v2.bin")[..]).unwrap();
    let strip_v2 = |signing: &[u8]| -> Vec<u8> {
        signing
            .strip_prefix(CERT_DOMAIN_LABEL)
            .expect("a committed swift-v2 fixture carries the v2 cert label")
            .to_vec()
    };
    let swift = DeviceCert {
        payload: strip_v2(&include_bytes!("vectors/swift-v2-cert-signing-bytes.bin")[..]),
        root_sig: include_bytes!("vectors/swift-v2-cert-sig.bin").to_vec(),
    };
    let swift_cap = DeviceCert {
        payload: strip_v2(&include_bytes!("vectors/swift-v2-cert-cap-signing-bytes.bin")[..]),
        root_sig: include_bytes!("vectors/swift-v2-cert-cap-sig.bin").to_vec(),
    };
    for (name, cert, pin) in [
        ("cert-v2.bin", &committed, issuer),
        ("swift-v2-cert", &swift, swift_pub),
        ("swift-v2-cert-cap", &swift_cap, swift_pub),
    ] {
        for policy in policies {
            assert_eq!(
                verify_cert(cert, pin, NOW, policy),
                Err(CertError::UnsupportedFormatVersion),
                "{name} must refuse naming the version under {policy:?}"
            );
        }
    }

    // Snapshots: the three Rust-built v2 shapes and the Swift epoch-2
    // relay-bearing fixture.
    for (name, bytes, pin) in [
        (
            "snapshot-v2-1.bin",
            &include_bytes!("vectors/snapshot-v2-1.bin")[..],
            issuer,
        ),
        (
            "snapshot-v2-2.bin",
            &include_bytes!("vectors/snapshot-v2-2.bin")[..],
            issuer,
        ),
        (
            "snapshot-v2-empty-relays.bin",
            &include_bytes!("vectors/snapshot-v2-empty-relays.bin")[..],
            issuer,
        ),
        (
            "swift-v2-snapshot-2.bin",
            &include_bytes!("vectors/swift-v2-snapshot-2.bin")[..],
            swift_pub,
        ),
    ] {
        let snapshot = SignedSnapshot::decode(bytes).unwrap();
        for policy in policies {
            assert_eq!(
                AuthorizedSet::from_snapshot(&snapshot, pin, NOW, policy).err(),
                Some(CertError::UnsupportedSnapshotFormatVersion),
                "{name} must refuse naming the version under {policy:?}"
            );
        }
    }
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
// external-signer machinery under the fixed P-256 vector scalar), with the
// issuer cert carrying the fixture capability key. Since the weak-key
// hardening EVERY vector's capability slot is a real prime-order point —
// the cert-vector files no longer carry a dummy slot (see
// [`fixture_capability_pub`]), so this world is no longer the odd one out.
// =============================================================================

/// Derive the fixture capability key whose SEED is `seed_byte` repeated 32
/// times.
///
/// Every capability slot in these vectors used to carry a byte pattern used
/// *directly* as the key — legal while tag 9 was opaque bytes. Since the
/// weak-key hardening a slot must decode to an Ed25519 point of exactly prime
/// order, which a filler pattern essentially never is, so each old pattern is
/// now the SEED and the slot carries the real `[s]B`.
///
/// The Swift fixtures derive from the SAME seeds via CryptoKit
/// (`Curve25519.Signing.PrivateKey(rawRepresentation:)`). RFC 8032 key
/// derivation is fully deterministic, so the two implementations must agree —
/// and the byte-identity arms over the `swift-v3-*` files are what prove it.
fn fixture_capability_pub(seed_byte: u8) -> Vec<u8> {
    CapabilityKey::from_seed(&[seed_byte; 32])
        .public_bytes()
        .to_vec()
}

/// The fixed capability-key seed — test-only, deliberately public; continues
/// the [`VECTOR_SIGNING_SCALAR`] byte pattern (0x21..=0x40).
const VECTOR_CAPABILITY_SEED: [u8; 32] = [
    0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x2f, 0x30,
    0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40,
];

const ENVELOPE_VECTOR_ISSUER: &str = "00000000-0000-4000-8000-00000000e401";
const ENVELOPE_VECTOR_AUDIENCE: &str = "00000000-0000-4000-8000-00000000e402";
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
            let bytes = external_cert_signing_bytes(
                vector_fields(*id, dev, cap.clone()),
                ExternalKeyCustody::SecureEnclave,
                &authority,
            )
            .unwrap();
            let sig: Signature = signer.sign(&bytes);
            assemble_cert_from_signing_bytes(bytes, sig.to_bytes().to_vec()).unwrap()
        })
        .collect();
    let signing_bytes = external_snapshot_signing_bytes(1, &certs, None, &[], &authority).unwrap();
    let sig: Signature = signer.sign(&signing_bytes);
    let snapshot =
        assemble_snapshot_from_signing_bytes(signing_bytes, sig.to_bytes().to_vec()).unwrap();
    let set = AuthorizedSet::from_snapshot(
        &snapshot,
        &authority,
        VECTOR_NOW,
        VerifierPolicy::Production,
    )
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
        (
            [0xA1u8; 32],
            "00000000-0000-4000-8000-00000000ec0a",
            fixture_capability_pub(0xC1),
        ),
        (
            [0xB2u8; 32],
            "00000000-0000-4000-8000-00000000ec0b",
            capability_b.public_bytes().to_vec(),
        ),
    ];
    let certs: Vec<DeviceCert> = members
        .iter()
        .map(|(id, dev, cap)| {
            let bytes = external_cert_signing_bytes(
                vector_fields(*id, dev, cap.clone()),
                ExternalKeyCustody::SecureEnclave,
                &issuer,
            )
            .unwrap();
            let sig: Signature = signer.sign(&bytes);
            assemble_cert_from_signing_bytes(bytes, sig.to_bytes().to_vec()).unwrap()
        })
        .collect();
    let signing_bytes = external_snapshot_signing_bytes(4, &certs, None, &[], &issuer).unwrap();
    let sig: Signature = signer.sign(&signing_bytes);
    let snapshot4 =
        assemble_snapshot_from_signing_bytes(signing_bytes, sig.to_bytes().to_vec()).unwrap();
    (issuer, capability_b, snapshot4)
}

#[test]
fn epoch4_rekey_shape_stays_functional_under_v3() {
    // byzantion/3.3's ceremony property, carried across BOTH format bumps:
    // the SAME membership re-issued with every capability slot populated.
    // The committed v1 snapshot-4.bin stays as a refusal fixture (above);
    // the functional arms run over the in-memory v3 rebuild — the v3
    // ceremony re-mint's BYTE pin is snapshot-v3-2.bin's job.
    let (issuer, capability_b, snapshot4) = build_epoch4_rekey_artifacts();
    let set4 =
        AuthorizedSet::from_snapshot(&snapshot4, &issuer, VECTOR_NOW, VerifierPolicy::Production)
            .unwrap();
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
            issuer_device_uuid: "00000000-0000-4000-8000-00000000ec0b".to_string(),
            audience_device_uuid: "00000000-0000-4000-8000-00000000ec0a".to_string(),
            issued_at_unix: ENVELOPE_VECTOR_ISSUED_AT,
            expires_at_unix: ENVELOPE_VECTOR_ISSUED_AT + ENVELOPE_DEFAULT_TTL_SECS,
            on_behalf_of_session: "00000000-1111-2222-3333-444444444444".to_string(),
        },
    )
    .unwrap();
    let verified = verify_envelope(&envelope, &[0xA1u8; 32], &set4, NOW)
        .expect("the re-keyed issuer's envelope must verify against the epoch-4 set");
    assert_eq!(
        verified.issuer_device_uuid(),
        "00000000-0000-4000-8000-00000000ec0b"
    );

    // The honest-by-construction sequencing (the byzantion/3 riders): the
    // SAME envelope against the epoch-1 set — where B's cert carries an
    // empty slot (the build_vector_artifacts world) — refuses closed.
    let (_, _, snapshot1, _, _) = build_vector_artifacts();
    let set1 =
        AuthorizedSet::from_snapshot(&snapshot1, &issuer, VECTOR_NOW, VerifierPolicy::Production)
            .unwrap();
    assert!(matches!(
        verify_envelope(&envelope, &[0xA1u8; 32], &set1, NOW),
        Err(EnvelopeError::IssuerHasNoCapabilityKey)
    ));
}

// =============================================================================
// Vector layer 2 (byzantion/5.2): the SWIFT-PRODUCED fixtures — signing
// bytes built on-simulator through the mesh-cert-ffi shim and signed with a
// CryptoKit software P-256 key (the `se` builder driven by a software key:
// the RawRoot pattern; custody is a self-attested claim and the fixture is a
// conformance artifact, never a trust artifact). Platform drift detection
// on the Rust side alone (CI's `ios` lane runs the Swift suite, but these
// fixtures are produced by hand): payloads are byte-compared against Rust
// rebuilds over the same inputs (mirrored from `SwiftFixture` in
// ios/ProxenosRoot/ProxenosRootTests), signatures checked by VERIFY —
// CryptoKit software signing is randomized, so signatures are never
// byte-comparable. The committed files carry the SIGNING BYTES verbatim
// (LABEL || payload — the Swift side stays marshaling-dumb).
//
// At gortyn/1.1 the swift-v2 byte-identical/production-valid arms retired
// with their format: those fixtures are refusal rows now
// (v2_vectors_are_executable_refusal_fixtures above). The phone increment
// (B3) cut swift-v3-* via produceSwiftFixture — live parity RESTORED below,
// on-simulator-produced bytes, never faked from Rust; the device values are
// canonical UUIDs (tails spell "swift"/"swiftc" in ASCII hex).
// =============================================================================

#[test]
fn swift_v3_fixture_is_byte_identical_and_production_valid() {
    let swift_pub = &include_bytes!("vectors/swift-v3-root-pub.sec1")[..];
    let swift_signing = &include_bytes!("vectors/swift-v3-cert-signing-bytes.bin")[..];
    let swift_sig = &include_bytes!("vectors/swift-v3-cert-sig.bin")[..];

    // The Swift fixture inputs, mirrored byte-for-byte — the rebuild IS the
    // labeled signing bytes.
    let rebuilt = external_cert_signing_bytes(
        CertPayload {
            endpoint_id: [0xE7u8; 32].to_vec(),
            device_uuid: "00000000-0000-4000-8000-007377696674".to_string(),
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
    assert_eq!(rebuilt.as_slice(), swift_signing);

    // The Swift-signed cert assembles (label validated + stripped) and
    // verifies with the production verifier under Production policy — the
    // consuming-side check that matters.
    let cert = assemble_cert_from_signing_bytes(swift_signing.to_vec(), swift_sig.to_vec())
        .expect("the committed signing bytes must carry the v3 cert label");
    let payload = verify_cert(&cert, swift_pub, VECTOR_NOW, VerifierPolicy::Production).unwrap();
    assert_eq!(payload.key_provenance, KEY_PROVENANCE_SE);
    assert_eq!(payload.device_uuid, "00000000-0000-4000-8000-007377696674");
    assert_eq!(payload.format_version, FORMAT_VERSION);

    // The epoch-2 RELAY-BEARING snapshot fixture — the relay columns crossed
    // the real shim slice on-simulator. The signing bytes are rebuilt from
    // the COMMITTED cert bytes + the fixture relay entry (a pure function of
    // committed files — the randomized cert signature lives inside them),
    // byte-compared via the label strip; the outer signature is checked by
    // verify; the whole artifact admits under Production at epoch 2 with the
    // ceiling intact.
    let committed_snapshot2 =
        SignedSnapshot::decode(&include_bytes!("vectors/swift-v3-snapshot-2.bin")[..]).unwrap();
    let rebuilt_signing = external_snapshot_signing_bytes(
        2,
        std::slice::from_ref(&cert),
        None,
        &[RelayEntry {
            name: "fsn1".to_string(),
            url: "https://fsn1.relay.proxenos.systems".to_string(),
            roles: 0, // force-stamped by the builder
            region: "eu-fsn1".to_string(),
        }],
        swift_pub,
    )
    .unwrap();
    assert_eq!(
        rebuilt_signing
            .strip_prefix(SNAPSHOT_DOMAIN_LABEL_V3)
            .unwrap(),
        committed_snapshot2.payload.as_slice()
    );
    let set = AuthorizedSet::from_snapshot(
        &committed_snapshot2,
        swift_pub,
        VECTOR_NOW,
        VerifierPolicy::Production,
    )
    .unwrap();
    assert_eq!((set.len(), set.epoch()), (1, 2));
    assert!(set.contains(&[0xE7u8; 32]));
    let [relay] = set.relays() else {
        panic!("expected one relay entry, got {:?}", set.relays());
    };
    assert_eq!(relay.name, "fsn1");
    assert_eq!(relay.roles, RELAY_ROLE_RELAY);
}

#[test]
fn swift_v3_capability_fixture_is_byte_identical_and_production_valid() {
    let swift_pub = &include_bytes!("vectors/swift-v3-root-pub.sec1")[..];
    let swift_signing = &include_bytes!("vectors/swift-v3-cert-cap-signing-bytes.bin")[..];
    let swift_sig = &include_bytes!("vectors/swift-v3-cert-cap-sig.bin")[..];

    let rebuilt = external_cert_signing_bytes(
        CertPayload {
            endpoint_id: [0xE8u8; 32].to_vec(),
            device_uuid: "00000000-0000-4000-8000-737769667463".to_string(),
            user_id: "operator".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: VECTOR_NOT_AFTER,
            format_version: 0,
            capability_pubkey: fixture_capability_pub(0xD3),
            transport_key_kind: 0,
            not_before_unix: VECTOR_NOT_BEFORE,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        },
        ExternalKeyCustody::SecureEnclave,
        swift_pub,
    )
    .unwrap();
    assert_eq!(rebuilt.as_slice(), swift_signing);

    let cert = assemble_cert_from_signing_bytes(swift_signing.to_vec(), swift_sig.to_vec())
        .expect("the committed signing bytes must carry the v3 cert label");
    let payload = verify_cert(&cert, swift_pub, VECTOR_NOW, VerifierPolicy::Production).unwrap();
    assert_eq!(payload.device_uuid, "00000000-0000-4000-8000-737769667463");
    assert_eq!(payload.capability_pubkey, fixture_capability_pub(0xD3));
}

/// The Swift-produced GRANT-SET fixture (gortyn/1.1 Chunk E): the phone's
/// grant path — structured fields marshaled through the FFI into this
/// crate's builders, signed by the run's software root, assembled
/// on-simulator — produces a set the PRODUCTION verifier accepts, whose
/// record payloads are byte-identical to the committed A3 acceptance
/// payloads (both sides read committed files, so the echo-only contract is
/// pinned corpus-to-corpus), and whose set-level fields carry the
/// manifest's affirmative values with NO scope — structurally
/// inexpressible on the phone ABI (one set per fleet), which is exactly
/// what the fleet-wide acceptance below demonstrates.
#[test]
fn swift_grant_v1_set_is_byte_identical_and_production_valid() {
    let swift_pub = &include_bytes!("vectors/swift-v3-root-pub.sec1")[..];
    let signing = include_bytes!("vectors/swift-grant-v1-set-signing-bytes.bin").to_vec();
    let sig = include_bytes!("vectors/swift-grant-v1-set-sig.bin").to_vec();
    let committed = &include_bytes!("vectors/swift-grant-v1-set.bin")[..];

    // The committed halves reassemble to the committed artifact
    // byte-for-byte (label validated + stripped by the production
    // assembler).
    let set = assemble_grant_set(GRANT_SET_PROFILE_V1, signing, sig).unwrap();
    assert_eq!(set.encode_to_vec().as_slice(), committed);

    // The production verifier accepts it — for the manifest seat AND the
    // neighbouring one: no scope means fleet-wide, unlike the scoped
    // committed grant-set-v1 (which refuses the neighbour with exactly
    // ScopeMismatch).
    let decoded = GrantSet::decode(committed).unwrap();
    for seat in [GRANT_VECTOR_SEAT, GRANT_VECTOR_WRONG_SEAT] {
        let verified = verify_grant_set(&decoded, swift_pub, seat).unwrap();
        assert_eq!(verified.seq(), GRANT_VECTOR_SET_SEQ);
        assert_eq!(verified.issued_at_unix(), GRANT_VECTOR_SET_ISSUED_AT);
        assert_eq!(
            verified.refresh_interval_secs(),
            Some(GRANT_VECTOR_SET_REFRESH_SECS)
        );
        assert_eq!(verified.scope_device_uuid(), None);
        assert_eq!(verified.dropped_unverifiable(), 0);
        assert!(verified.dropped_duplicate_ids().is_empty());
        assert_eq!(
            verified
                .records()
                .iter()
                .map(|r| r.grant_id())
                .collect::<Vec<_>>(),
            [
                "vector-grant-inference-egress",
                "vector-grant-ssh-admission",
                "vector-grant-ssh-signing"
            ],
            "the phone engine's canonical byte-sort by grant id — not the \
             A3 set's class order"
        );
    }

    // Record-payload parity with the committed acceptance stems: the
    // Swift-marshaled structured fields produced EXACTLY the payload bytes
    // the frozen corpus pins.
    let payload = GrantSetPayload::decode(set.payload.as_slice()).unwrap();
    assert_eq!(payload.authority_key_sec1.as_slice(), swift_pub);
    assert_eq!(payload.records.len(), 3);
    let expected: [&str; 3] = [
        "grant-inference-egress-v1-payload.bin",
        "grant-ssh-admission-v1-payload.bin",
        "grant-ssh-signing-v1-payload.bin",
    ];
    for (record, name) in payload.records.iter().zip(expected) {
        assert_eq!(record.payload, grant_stem_file(name), "{name}");
    }
}
// =============================================================================

// =============================================================================
// The relay-entitlement voucher (byzantion/10.1, ADR 0028) — the fourth
// `LABEL || payload` root-signed family, golden-vectored from birth like the
// cert/snapshot/envelope. P-256/RFC 6979 deterministic, so the committed
// signature is a pure function of (the vector signer, the labeled message).
// The voucher's ISSUER is the shared VECTOR_SIGNING_SCALAR (the same signer as
// every other v2 vector); its SUBJECT is a DISTINCT fixed mesh root — the
// inverted trust direction made concrete in the fixtures.
// =============================================================================

/// The fixed entitled-mesh-root scalar — test-only, deliberately public;
/// continues the fixture byte pattern after `REKEY_CAPABILITY_SEED`
/// (0x61..=0x80). This is the mesh root the voucher ENTITLES (payload data),
/// distinct from the issuer that signs it.
const VECTOR_VOUCHER_ROOT_SCALAR: [u8; 32] = [
    0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d, 0x6e, 0x6f, 0x70,
    0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x7b, 0x7c, 0x7d, 0x7e, 0x7f, 0x80,
];

/// Fixed voucher window bracketing `NOW`, inside the 30-day format ceiling (a
/// 7-day operational window — entitlementd's real stamp), so the committed
/// voucher verifies forever under the fixed clock.
const VECTOR_VOUCHER_ISSUED_AT: u64 = NOW - 3600;
const VECTOR_VOUCHER_VALIDITY_SECS: u64 = 7 * 24 * 3600;

/// Pin the voucher label bytes and version/tier/window constants — the
/// normative values from ADR 0028 (the trailing NUL is part of the label).
/// Moving any of these is a format event; a v2 appends NEW constants.
#[test]
fn voucher_domain_label_and_constants_are_pinned() {
    assert_eq!(VOUCHER_DOMAIN_LABEL, b"proxenos-relay-voucher-v1\0");
    assert_eq!(VOUCHER_FORMAT_VERSION, 1);
    assert_eq!(VOUCHER_TIER_PREMIUM, 1);
    assert_eq!(VOUCHER_TIER_BASIC, 2);
    assert_eq!(VOUCHER_MAX_VALIDITY_SECS, 2_592_000);
    assert_eq!(VOUCHER_FORWARD_SKEW_SECS, 300);
    assert_eq!(VOUCHER_TOKEN_MAX_LEN, 4096);
}

/// Deterministically rebuild a voucher vector of `tier`: minted by the shared
/// vector signer over a distinct fixed mesh root, at the fixed voucher window.
/// The PREMIUM and BASIC vectors share issuer, root and window, so their
/// payloads differ in the tier byte alone — the one layer the cross-tier
/// refusals below rest on when an issuer key is (wrongly) pinned on both tiers.
fn build_voucher_vector_artifacts(tier: u32) -> (Vec<u8>, RelayVoucher) {
    let issuer =
        VoucherIssuerKey::from_seed(&VECTOR_SIGNING_SCALAR).expect("valid P-256 vector scalar");
    let issuer_pub = issuer.public_sec1();
    let root_pub_sec1 = SigningKey::from_slice(&VECTOR_VOUCHER_ROOT_SCALAR)
        .unwrap()
        .verifying_key()
        .to_sec1_bytes()
        .to_vec();
    let voucher = mint_voucher(
        &issuer,
        RelayVoucherPayload {
            format_version: 0, // stamped by mint
            root_pub_sec1,
            tier,
            issued_at_unix: VECTOR_VOUCHER_ISSUED_AT,
            expires_at_unix: VECTOR_VOUCHER_ISSUED_AT + VECTOR_VOUCHER_VALIDITY_SECS,
            issuer_key_id: vec![], // stamped by mint
        },
    )
    .unwrap();
    (issuer_pub, voucher)
}

#[test]
fn voucher_golden_vectors_pin_the_encoding() {
    let (issuer_pub, voucher) = build_voucher_vector_artifacts(VOUCHER_TIER_PREMIUM);

    // Byte-identity against the committed contract.
    assert_eq!(
        issuer_pub.as_slice(),
        &include_bytes!("vectors/voucher-issuer-pub.sec1")[..]
    );
    assert_eq!(
        voucher.payload.as_slice(),
        &include_bytes!("vectors/voucher-payload.bin")[..]
    );
    assert_eq!(
        voucher.signature.as_slice(),
        &include_bytes!("vectors/voucher-sig.bin")[..]
    );
    assert_eq!(
        voucher.encode_to_vec().as_slice(),
        &include_bytes!("vectors/voucher.bin")[..]
    );

    // The committed voucher itself verifies against the committed issuer under
    // the fixed clock — decoded from the file, not the rebuild.
    let committed = RelayVoucher::decode(&include_bytes!("vectors/voucher.bin")[..]).unwrap();
    let verified = verify_voucher(&committed, &[issuer_pub.as_slice()], NOW)
        .expect("the committed voucher must verify under the fixed clock");
    assert_eq!(verified.tier(), VOUCHER_TIER_PREMIUM);
    assert_eq!(
        verified.expires_at_unix(),
        VECTOR_VOUCHER_ISSUED_AT + VECTOR_VOUCHER_VALIDITY_SECS
    );
    assert_eq!(verified.root_pub_sec1().len(), 65);
    // ...and the PREMIUM gate's twin refuses it (ADR 0028 binding rule 14).
    assert_eq!(
        verify_basic_voucher(&committed, &[issuer_pub.as_slice()], NOW).unwrap_err(),
        VoucherError::UnknownTier
    );
}

/// The BASIC voucher set (release-readiness T8.4; ADR 0028 binding rule 14:
/// BASIC = 2 under the existing v1 label). Same issuer, root and window as the
/// PREMIUM set, so the committed payloads differ in the tier byte only.
#[test]
fn basic_voucher_golden_vectors_pin_the_encoding() {
    let (issuer_pub, voucher) = build_voucher_vector_artifacts(VOUCHER_TIER_BASIC);

    assert_eq!(
        issuer_pub.as_slice(),
        &include_bytes!("vectors/voucher-issuer-pub.sec1")[..]
    );
    assert_eq!(
        voucher.payload.as_slice(),
        &include_bytes!("vectors/voucher-basic-payload.bin")[..]
    );
    assert_eq!(
        voucher.signature.as_slice(),
        &include_bytes!("vectors/voucher-basic-sig.bin")[..]
    );
    assert_eq!(
        voucher.encode_to_vec().as_slice(),
        &include_bytes!("vectors/voucher-basic.bin")[..]
    );

    // The payloads differ from the PREMIUM set's in exactly one byte: the tier.
    let premium = &include_bytes!("vectors/voucher-payload.bin")[..];
    let basic = &include_bytes!("vectors/voucher-basic-payload.bin")[..];
    assert_eq!(premium.len(), basic.len());
    let diffs: Vec<usize> = (0..basic.len())
        .filter(|&i| premium[i] != basic[i])
        .collect();
    assert_eq!(diffs.len(), 1, "the BASIC payload differs only in the tier");
    assert_eq!(
        (premium[diffs[0]], basic[diffs[0]]),
        (VOUCHER_TIER_PREMIUM as u8, VOUCHER_TIER_BASIC as u8)
    );

    // The committed BASIC voucher verifies on the BASIC path only.
    let committed = RelayVoucher::decode(&include_bytes!("vectors/voucher-basic.bin")[..]).unwrap();
    let verified = verify_basic_voucher(&committed, &[issuer_pub.as_slice()], NOW)
        .expect("the committed BASIC voucher must verify under the fixed clock");
    assert_eq!(
        verified.expires_at_unix(),
        VECTOR_VOUCHER_ISSUED_AT + VECTOR_VOUCHER_VALIDITY_SECS
    );
    assert_eq!(verified.root_pub_sec1().len(), 65);
    assert_eq!(
        verify_voucher(&committed, &[issuer_pub.as_slice()], NOW).unwrap_err(),
        VoucherError::UnknownTier
    );
}

/// The table twin of the proptest `voucher_tiers_never_cross` (ADR 0028
/// binding rules 13 and 14): every pairing of two fixed issuer keys (one key
/// pinned on both tiers; two distinct keys), every pinned set built from them,
/// either signer, and the tiers 0, PREMIUM, BASIC, 3 and `u32::MAX`, signed
/// raw so the mint's tier check is out of the way. Each row's expected outcome
/// is spelled out: a voucher passes `verify_voucher` iff its signer is pinned
/// and its tier is PREMIUM, `verify_basic_voucher` iff pinned and BASIC, and
/// every cross-tier refusal is `unknown_tier` (the one generic refusal).
#[test]
fn voucher_tiers_never_cross_table() {
    let seed_a = [0xA1u8; 32];
    let seed_b = [0xB2u8; 32];
    let root = SigningKey::from_slice(&VECTOR_VOUCHER_ROOT_SCALAR)
        .unwrap()
        .verifying_key()
        .to_sec1_bytes()
        .to_vec();
    for (pairing, sa, sb) in [("one key", seed_a, seed_a), ("two keys", seed_a, seed_b)] {
        let pub_a = VoucherIssuerKey::from_seed(&sa).unwrap().public_sec1();
        let pub_b = VoucherIssuerKey::from_seed(&sb).unwrap().public_sec1();
        let pin_sets: [Vec<&[u8]>; 4] = [vec![], vec![&pub_a], vec![&pub_b], vec![&pub_a, &pub_b]];
        for (signer_name, seed, signer_pub) in [("a", sa, &pub_a), ("b", sb, &pub_b)] {
            for tier in [0, VOUCHER_TIER_PREMIUM, VOUCHER_TIER_BASIC, 3, u32::MAX] {
                let payload = RelayVoucherPayload {
                    format_version: VOUCHER_FORMAT_VERSION,
                    root_pub_sec1: root.clone(),
                    tier,
                    issued_at_unix: VECTOR_VOUCHER_ISSUED_AT,
                    expires_at_unix: VECTOR_VOUCHER_ISSUED_AT + VECTOR_VOUCHER_VALIDITY_SECS,
                    issuer_key_id: issuer_key_id_of(signer_pub).to_vec(),
                }
                .encode_to_vec();
                let sig: Signature = SigningKey::from_slice(&seed)
                    .unwrap()
                    .sign(&labeled(VOUCHER_DOMAIN_LABEL, &payload));
                let voucher = RelayVoucher {
                    payload,
                    signature: sig.to_bytes().to_vec(),
                };
                for pins in &pin_sets {
                    let row = format!(
                        "{pairing}, signer {signer_name}, tier {tier}, {} pin(s)",
                        pins.len()
                    );
                    let pinned = pins.contains(&signer_pub.as_slice());
                    let premium = verify_voucher(&voucher, pins, NOW);
                    let basic = verify_basic_voucher(&voucher, pins, NOW);
                    assert_eq!(
                        premium.is_ok(),
                        pinned && tier == VOUCHER_TIER_PREMIUM,
                        "{row}: verify_voucher"
                    );
                    assert_eq!(
                        basic.is_ok(),
                        pinned && tier == VOUCHER_TIER_BASIC,
                        "{row}: verify_basic_voucher"
                    );
                    if pinned {
                        if tier != VOUCHER_TIER_PREMIUM {
                            assert_eq!(premium.unwrap_err(), VoucherError::UnknownTier, "{row}");
                        }
                        if tier != VOUCHER_TIER_BASIC {
                            assert_eq!(basic.unwrap_err(), VoucherError::UnknownTier, "{row}");
                        }
                    }
                }
            }
        }
    }
}

// =============================================================================
// The subscribe-bind proof-of-possession (byzantion/10.4, PRD item H5(b)) —
// the FIFTH `LABEL || …` root-signed family. Unlike the other four this one is
// ephemeral (never stored, no validity window — the server nonce is the
// window), so the vector pins the SIGNING BYTES plus one deterministic root
// signature over them: exactly the two halves the phone and `ee/` each own.
// =============================================================================

/// The fixed subscribe-bind nonce — test-only; continues the fixture byte
/// pattern after `VECTOR_VOUCHER_ROOT_SCALAR` (0x61..=0x80).
const VECTOR_SUBSCRIBE_NONCE: [u8; SUBSCRIBE_BIND_NONCE_LEN] = [
    0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x8b, 0x8c, 0x8d, 0x8e, 0x8f, 0x90,
    0x91, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0x9b, 0x9c, 0x9d, 0x9e, 0x9f, 0xa0,
];

/// A fixed compact-JWS-shaped fixture. Its CONTENT is irrelevant (the layout
/// hashes it opaquely); its shape keeps the fixture honest about what the real
/// input looks like.
const VECTOR_SUBSCRIBE_JWS: &str =
    "eyJhbGciOiJFUzI1NiJ9.eyJvcmlnaW5hbFRyYW5zYWN0aW9uSWQiOiIyMDAwMDAwMDAwMDAwMDAwIn0.c2lnbmF0dXJl";

/// Pin the subscribe-bind label bytes and the nonce width — the normative
/// values from the phase-10 PRD (the trailing NUL is part of the label).
/// Moving either is a format event; a v2 appends NEW constants.
#[test]
fn subscribe_bind_domain_label_and_constants_are_pinned() {
    assert_eq!(SUBSCRIBE_BIND_DOMAIN_LABEL, b"proxenos-subscribe-bind-v1\0");
    assert_eq!(SUBSCRIBE_BIND_NONCE_LEN, 32);
}

/// Every signed family's label must be distinct AND non-prefixing: a label that
/// prefixed another would reopen the cross-type confusion the v2 domain
/// separation closed.
///
/// Iterates the crate's exported [`ALL_DOMAIN_LABELS`] registry rather than a
/// list maintained here. This test used to carry its own array and claimed a
/// new family would inherit the guard — which was false, and had already gone
/// wrong: the five grant labels existed for a whole commit without ever being
/// compared against the other families. Reading the registry means a label can
/// only escape this guard by escaping the crate's own export, and the length
/// pin below turns "someone added a family" into a failure here rather than
/// silence.
#[test]
fn every_domain_label_is_distinct_and_non_prefixing() {
    let labels = ALL_DOMAIN_LABELS;
    assert_eq!(
        labels.len(),
        17,
        "a family was added or removed: enlist it in ALL_DOMAIN_LABELS and update this pin"
    );
    for (i, a) in labels.iter().enumerate() {
        assert!(a.ends_with(b"\0"), "label {i} must be NUL-terminated");
        for (j, b) in labels.iter().enumerate() {
            if i != j {
                assert!(!a.starts_with(b), "label {i} must not be prefixed by {j}");
            }
        }
    }
}

/// Every assigned grant profile's label, including retired profiles, is a
/// member of the crate-wide registry. Literal v1 values are pinned separately;
/// deriving this membership half from the append-only profile registries keeps
/// a future profile from escaping collision review by omission.
#[test]
fn the_grant_family_labels_are_in_the_registry() {
    for label in ALL_GRANT_PROFILES
        .iter()
        .map(|profile| profile.domain_label())
        .chain(
            ALL_GRANT_SET_PROFILES
                .iter()
                .map(|profile| profile.domain_label()),
        )
    {
        assert!(
            ALL_DOMAIN_LABELS.contains(&label),
            "{} is not enlisted in ALL_DOMAIN_LABELS",
            String::from_utf8_lossy(label)
        );
    }
}

/// The grant-v1 scalar rule against the committed UCD-derived fixture, over
/// EVERY Unicode scalar. The fixture (`grant-v1-refused-scalars.json`) was
/// derived from the Unicode 17.0 UCD files independently of the Rust table, so
/// the two encodings check each other: interior misclassification and range
/// damage both fail here, where an endpoints-only pin let either survive. The
/// fixture is also the cross-language contract the Swift implementation
/// conforms to.
#[test]
fn the_frozen_scalar_rule_matches_the_committed_ucd_fixture_exactly() {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/vectors/grant-v1-refused-scalars.json"
    ))
    .expect("committed fixture");
    let fixture: serde_json::Value = serde_json::from_str(&raw).expect("fixture parses");
    assert_eq!(
        fixture["unicode_version"].as_str(),
        Some("17.0.0"),
        "the rule is frozen at Unicode 17.0 — a fixture at any other version is a different rule"
    );
    let ranges: Vec<(u32, u32)> = fixture["ranges"]
        .as_array()
        .expect("ranges array")
        .iter()
        .map(|r| {
            let bound = |key: &str| {
                u32::from_str_radix(r[key].as_str().expect("hex string"), 16).expect("hex bound")
            };
            (bound("start"), bound("end"))
        })
        .collect();
    // The fixture itself must be well-formed: non-empty, ordered, disjoint,
    // non-adjacent — so no refusal can hide in an overlap or an empty list.
    assert!(!ranges.is_empty());
    for pair in ranges.windows(2) {
        assert!(
            pair[0].1 + 1 < pair[1].0,
            "ranges must be sorted and disjoint"
        );
    }
    for &(start, end) in &ranges {
        assert!(start <= end, "range bounds must be ordered");
    }

    let refused = |cp: u32| {
        ranges
            .iter()
            .any(|&(start, end)| (start..=end).contains(&cp))
    };
    for cp in 0u32..=0x10FFFF {
        // Surrogates are not scalars; no string can carry them.
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        assert_eq!(
            grant_v1_string_has_allowed_scalars(&format!("mac{c}dev")),
            !refused(cp),
            "U+{cp:04X} disagrees with the committed fixture"
        );
    }
}

// =============================================================================
// Confirmation words (gortyn/1.1, ADR 0030 decision 4 as amended): the
// humanhash construction over a DOMAIN-PREFIXED digest. The committed fixture
// (`confirmation-words-v1.json`) is the cross-language contract — the
// 256-word list plus derivation vectors computed INDEPENDENTLY of the Rust
// implementation (a python derivation from the same spec), so the two check
// each other the way the UCD fixture checks the scalar rule. Swift consumes
// the SAME file.
// =============================================================================

#[test]
fn confirmation_words_match_the_committed_fixture_exactly() {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/vectors/confirmation-words-v1.json"
    ))
    .expect("committed fixture");
    let fixture: serde_json::Value = serde_json::from_str(&raw).expect("fixture parses");

    // The domain label, byte-exact — the JSON string carries the trailing
    // NUL. Deriving words without the label (or under another label) fails
    // the vectors below, so the prefix is pinned twice.
    assert_eq!(
        fixture["domain_label"].as_str().map(str::as_bytes),
        Some(CONFIRMATION_WORDS_DOMAIN_LABEL),
        "the fixture's domain label must be the crate constant, NUL included"
    );

    // The word list, entry by entry against the embedded const — plus the
    // properties a usable list needs: 256 entries, unique, lowercase ASCII
    // alphabetic.
    let words: Vec<&str> = fixture["words"]
        .as_array()
        .expect("words array")
        .iter()
        .map(|w| w.as_str().expect("word string"))
        .collect();
    assert_eq!(words.len(), 256);
    assert_eq!(words.as_slice(), &CONFIRMATION_WORDS[..]);
    let mut sorted = words.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 256, "words must be unique");
    for w in &words {
        assert!(
            !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase()),
            "{w:?} must be lowercase ASCII alphabetic"
        );
    }

    // The derivation vectors: independently computed uuid → words pairs.
    let vectors = fixture["vectors"].as_array().expect("vectors array");
    assert!(!vectors.is_empty());
    for v in vectors {
        let uuid = v["uuid"].as_str().expect("uuid string");
        let expected = v["words"].as_str().expect("words string");
        assert_eq!(
            confirmation_words(uuid).as_deref(),
            Some(expected),
            "{uuid} must render the committed words"
        );
    }
}

/// The key-binding words fixture (gortyn/1.1 session F): the second rendering
/// family — a NEW domain label over `endpoint_id ‖ capability_pubkey` (both
/// raw 32 bytes, endpoint first; fixed width, so no length framing), the
/// first **8** digest bytes indexing the SHARED 256-word list. The list is
/// pinned once, by the uuid fixture above, and deliberately not restated in
/// this one. Vectors computed independently (python, same discipline); the
/// swapped-halves pair is what pins the concatenation order.
#[test]
fn key_binding_words_match_the_committed_fixture_exactly() {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/vectors/confirmation-words-keybinding-v1.json"
    ))
    .expect("committed fixture");
    let fixture: serde_json::Value = serde_json::from_str(&raw).expect("fixture parses");

    assert_eq!(
        fixture["domain_label"].as_str().map(str::as_bytes),
        Some(KEY_BINDING_CONFIRMATION_WORDS_DOMAIN_LABEL),
        "the fixture's domain label must be the crate constant, NUL included"
    );
    assert!(
        ALL_DOMAIN_LABELS.contains(&KEY_BINDING_CONFIRMATION_WORDS_DOMAIN_LABEL),
        "the key-binding label must be enlisted in ALL_DOMAIN_LABELS"
    );

    let unhex32 = |s: &str| -> [u8; 32] {
        assert_eq!(s.len(), 64, "vector halves are 32 raw bytes, hex-encoded");
        let mut out = [0u8; 32];
        for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
            out[i] = u8::from_str_radix(std::str::from_utf8(chunk).expect("ascii"), 16)
                .expect("hex byte");
        }
        out
    };
    let vectors = fixture["vectors"].as_array().expect("vectors array");
    assert!(
        vectors.len() >= 5,
        "the committed set includes the corner and swapped pairs"
    );
    for v in vectors {
        let endpoint = unhex32(v["endpoint_id_hex"].as_str().expect("endpoint hex"));
        let capability = unhex32(v["capability_pubkey_hex"].as_str().expect("capability hex"));
        let expected = v["words"].as_str().expect("words string");
        assert_eq!(
            key_binding_confirmation_words(&endpoint, &capability),
            expected,
            "the committed vector must reproduce"
        );
    }
}

/// Deterministically rebuild the subscribe-bind vector: the signing bytes for
/// the fixed (nonce, jws, root) triple, and the fixed mesh root's RFC 6979
/// signature over them. The root is the SAME fixture scalar the voucher vector
/// entitles — the two families meeting on one mesh identity, as they do live.
fn build_subscribe_bind_vector_artifacts() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let root_key = SigningKey::from_slice(&VECTOR_VOUCHER_ROOT_SCALAR).unwrap();
    let root_pub = root_key.verifying_key().to_sec1_bytes().to_vec();
    let signing_bytes =
        subscribe_bind_signing_bytes(&VECTOR_SUBSCRIBE_NONCE, VECTOR_SUBSCRIBE_JWS, &root_pub)
            .expect("the fixture triple is well-formed");
    let sig: Signature = root_key.sign(&signing_bytes);
    (root_pub, signing_bytes, sig.to_bytes().to_vec())
}

#[test]
fn subscribe_bind_golden_vectors_pin_the_layout() {
    let (root_pub, signing_bytes, sig) = build_subscribe_bind_vector_artifacts();

    assert_eq!(
        root_pub.as_slice(),
        &include_bytes!("vectors/subscribe-bind-root-pub.sec1")[..]
    );
    assert_eq!(
        signing_bytes.as_slice(),
        &include_bytes!("vectors/subscribe-bind-signing-bytes.bin")[..]
    );
    assert_eq!(
        sig.as_slice(),
        &include_bytes!("vectors/subscribe-bind-sig.bin")[..]
    );

    // The committed signature verifies against the committed root over the
    // committed bytes — read from the files, not the rebuild. This is the
    // whole contract `ee/`'s verifier and the Swift signer must both satisfy.
    use p256::ecdsa::VerifyingKey;
    use p256::ecdsa::signature::Verifier as _;
    let committed_bytes = &include_bytes!("vectors/subscribe-bind-signing-bytes.bin")[..];
    let committed_sig =
        Signature::from_slice(&include_bytes!("vectors/subscribe-bind-sig.bin")[..]).unwrap();
    let verifying =
        VerifyingKey::from_sec1_bytes(&include_bytes!("vectors/subscribe-bind-root-pub.sec1")[..])
            .unwrap();
    verifying
        .verify(committed_bytes, &committed_sig)
        .expect("the committed subscribe-bind signature must verify");
}

/// The refusal arms, as a table: both are caught before any signature exists.
#[test]
fn subscribe_bind_refusal_table() {
    let root_pub = SigningKey::from_slice(&VECTOR_VOUCHER_ROOT_SCALAR)
        .unwrap()
        .verifying_key()
        .to_sec1_bytes()
        .to_vec();
    let cases: [(&str, &[u8], &[u8], SubscribeBindError); 5] = [
        (
            "short nonce",
            &[0u8; SUBSCRIBE_BIND_NONCE_LEN - 1],
            &root_pub,
            SubscribeBindError::BadNonceLength,
        ),
        (
            "long nonce",
            &[0u8; SUBSCRIBE_BIND_NONCE_LEN + 1],
            &root_pub,
            SubscribeBindError::BadNonceLength,
        ),
        (
            "empty root key",
            &VECTOR_SUBSCRIBE_NONCE,
            &[],
            SubscribeBindError::BadRootKey,
        ),
        (
            "truncated root key",
            &VECTOR_SUBSCRIBE_NONCE,
            &root_pub[..64],
            SubscribeBindError::BadRootKey,
        ),
        (
            // Every other bad root is SHORTER than 65: the over-length arm
            // is what separates the exact-width gate from a floor check.
            "over-length root key",
            &VECTOR_SUBSCRIBE_NONCE,
            &[0x11u8; 97],
            SubscribeBindError::BadRootKey,
        ),
    ];
    for (name, nonce, root, expected) in cases {
        assert_eq!(
            subscribe_bind_signing_bytes(nonce, VECTOR_SUBSCRIBE_JWS, root),
            Err(expected),
            "{name}"
        );
    }
    // The reason vocabulary is append-only — pin the strings.
    assert_eq!(
        SubscribeBindError::BadNonceLength.reason(),
        "bad_nonce_length"
    );
    assert_eq!(SubscribeBindError::BadRootKey.reason(), "bad_root_key");
}

// =============================================================================
// The relay connect token (release-readiness T8.4; ADR 0028 decision 12) — an
// UNSIGNED container of two signed artifacts, so its composite vector pins the
// container bytes around a COHERENT admission: a BASIC voucher for the v3
// vector root, issued by a distinct fixed issuer, beside the committed v3
// member cert that root signed. The four admission checks pass on the
// committed bytes at the v3 vectors' clock (`VECTOR_NOW`).
// =============================================================================

/// The fixed connect-token voucher issuer scalar — test-only; continues the
/// fixture byte pattern after `VECTOR_RELAY_REGISTRATION_NONCE` (0xa1..=0xc0).
const VECTOR_CONNECT_ISSUER_SCALAR: [u8; 32] = [
    0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xcb, 0xcc, 0xcd, 0xce, 0xcf, 0xd0,
    0xd1, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xdb, 0xdc, 0xdd, 0xde, 0xdf, 0xe0,
];

/// Rebuild the composite: (issuer pub, the BASIC voucher, the member cert, the
/// token string).
fn build_connect_token_vector() -> (Vec<u8>, RelayVoucher, DeviceCert, String) {
    let (root_pub, cert, _, _, _) = build_vector_artifacts();
    let issuer = VoucherIssuerKey::from_seed(&VECTOR_CONNECT_ISSUER_SCALAR).unwrap();
    let voucher = mint_voucher(
        &issuer,
        RelayVoucherPayload {
            format_version: 0, // stamped by mint
            root_pub_sec1: root_pub,
            tier: VOUCHER_TIER_BASIC,
            // At the v3 vectors' own clock, where the frozen member cert
            // passes the remaining-life ceiling.
            issued_at_unix: VECTOR_NOW - 3600,
            expires_at_unix: VECTOR_NOW - 3600 + VECTOR_VOUCHER_VALIDITY_SECS,
            issuer_key_id: vec![], // stamped by mint
        },
    )
    .unwrap();
    let token = encode_connect_token(&voucher, &cert).unwrap();
    (issuer.public_sec1(), voucher, cert, token)
}

#[test]
fn connect_token_constants_are_pinned() {
    assert_eq!(CONNECT_TOKEN_FORMAT_VERSION, 1);
    assert_eq!(CONNECT_TOKEN_MAX_LEN, 4096);
}

#[test]
fn connect_token_composite_vector_pins_the_container() {
    let (issuer_pub, voucher, cert, token) = build_connect_token_vector();
    assert_eq!(
        issuer_pub.as_slice(),
        &include_bytes!("vectors/connect-token-issuer-pub.sec1")[..]
    );
    assert_eq!(
        token.as_bytes(),
        &include_bytes!("vectors/connect-token.txt")[..],
        "the base64url token"
    );
    // The token carries the cert byte-for-byte as the committed v3 vector.
    assert_eq!(
        cert.encode_to_vec().as_slice(),
        &include_bytes!("vectors/cert-v3.bin")[..]
    );

    // Read back from the committed token: both artifacts decode, and the four
    // admission checks pass — the voucher under its issuer on the BASIC path,
    // the cert under the voucher's root (one `verify_cert` call, ADR 0028
    // binding rule 2).
    let committed = std::str::from_utf8(&include_bytes!("vectors/connect-token.txt")[..]).unwrap();
    let (v, c) = decode_connect_token(committed).unwrap();
    assert_eq!(v, voucher);
    let verified = verify_basic_voucher(&v, &[issuer_pub.as_slice()], VECTOR_NOW)
        .expect("the committed token's voucher must verify on the BASIC path");
    verify_cert(
        &c,
        verified.root_pub_sec1(),
        VECTOR_NOW,
        VerifierPolicy::Production,
    )
    .expect("the committed token's cert must verify under the voucher's root");
    // ...and a PREMIUM gate refuses the same voucher.
    assert_eq!(
        verify_voucher(&v, &[issuer_pub.as_slice()], VECTOR_NOW).unwrap_err(),
        VoucherError::UnknownTier
    );
    assert!(committed.len() <= CONNECT_TOKEN_MAX_LEN);

    // A transposed container (the cert at tag 2, the voucher at tag 3) still
    // decodes — `RelayVoucher` and `DeviceCert` share one wire shape, so the
    // container cannot tell them apart — and each verifier refuses its wrong
    // artifact at the payload decode, with no authority either way.
    let swapped_voucher = RelayVoucher {
        payload: c.payload.clone(),
        signature: c.root_sig.clone(),
    };
    assert_eq!(
        verify_basic_voucher(&swapped_voucher, &[issuer_pub.as_slice()], VECTOR_NOW).unwrap_err(),
        VoucherError::Malformed
    );
    let swapped_cert = DeviceCert {
        payload: v.payload.clone(),
        root_sig: v.signature.clone(),
    };
    assert_eq!(
        verify_cert(
            &swapped_cert,
            verified.root_pub_sec1(),
            VECTOR_NOW,
            VerifierPolicy::Production
        )
        .unwrap_err(),
        CertError::BadPayload
    );
    let (sv, sc) =
        decode_connect_token(&encode_connect_token(&swapped_voucher, &swapped_cert).unwrap())
            .unwrap();
    assert_eq!((sv, sc), (swapped_voucher, swapped_cert));
}

/// The fuzz package's seeds (`fuzz/corpus/`) are extracted from the committed
/// vectors, so a vector regeneration without a re-extraction fails here
/// rather than leaving the fuzzer seeded from stale bytes. The extra
/// `voucher_decode/regression-*` seeds are fuzzer finds, kept as they were.
#[test]
fn fuzz_seeds_are_the_committed_vectors() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let seed = |name: &str| {
        std::fs::read(dir.join("fuzz/corpus").join(name))
            .unwrap_or_else(|e| panic!("read seed {name}: {e}"))
    };
    let vector = |name: &str| {
        std::fs::read(dir.join("tests/vectors").join(name))
            .unwrap_or_else(|e| panic!("read vector {name}: {e}"))
    };
    let token = |bin: &[u8]| {
        use base64::Engine as _;
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(bin)
            .into_bytes()
    };
    let raw = |bin: Vec<u8>| [vec![0u8], bin].concat();
    assert_eq!(
        seed("voucher_decode/premium-voucher-token"),
        token(&vector("voucher.bin"))
    );
    assert_eq!(
        seed("voucher_decode/basic-voucher-token"),
        token(&vector("voucher-basic.bin"))
    );
    assert_eq!(
        seed("voucher_decode/connect-token"),
        vector("connect-token.txt")
    );
    assert_eq!(
        seed("verify_voucher/premium-voucher"),
        raw(vector("voucher.bin"))
    );
    assert_eq!(
        seed("verify_basic_voucher/basic-voucher"),
        raw(vector("voucher-basic.bin"))
    );
}

// =============================================================================
// The relay-registration proof-of-possession (release-readiness T8.4; ADR 0028
// decisions 14 and 18) — subscribe-bind's shape with the ACTION bound in the
// signed bytes. Ephemeral like subscribe-bind, so each action's vector pins
// the SIGNING BYTES plus one deterministic root signature over them.
// =============================================================================

/// The fixed relay-registration nonce — test-only; continues the fixture byte
/// pattern after `VECTOR_SUBSCRIBE_NONCE` (0x81..=0xa0).
const VECTOR_RELAY_REGISTRATION_NONCE: [u8; RELAY_REGISTRATION_NONCE_LEN] = [
    0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xac, 0xad, 0xae, 0xaf, 0xb0,
    0xb1, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xbb, 0xbc, 0xbd, 0xbe, 0xbf, 0xc0,
];

/// Every action with its vector file stem, in signed-byte order.
const RELAY_REGISTRATION_ACTIONS: [(RelayRegistrationAction, &str); 3] = [
    (RelayRegistrationAction::Register, "register"),
    (RelayRegistrationAction::Renew, "renew"),
    (RelayRegistrationAction::Delete, "delete"),
];

/// Pin the relay-registration label bytes, the nonce width and the action
/// bytes. Moving any is a format event; a v2 appends NEW constants.
#[test]
fn relay_registration_label_and_constants_are_pinned() {
    assert_eq!(
        RELAY_REGISTRATION_DOMAIN_LABEL,
        b"proxenos-relay-registration-v1\0"
    );
    assert_eq!(RELAY_REGISTRATION_NONCE_LEN, 32);
    assert_eq!(
        RELAY_REGISTRATION_ACTIONS.map(|(a, _)| a.as_byte()),
        [1, 2, 3]
    );
}

/// Rebuild one action's vector: the signing bytes over the fixed nonce and
/// the fixed mesh root, and the root's RFC 6979 signature over them.
fn build_relay_registration_vector(action: RelayRegistrationAction) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let root_key = SigningKey::from_slice(&VECTOR_VOUCHER_ROOT_SCALAR).unwrap();
    let root_pub = root_key.verifying_key().to_sec1_bytes().to_vec();
    let signing_bytes =
        relay_registration_signing_bytes(action, &VECTOR_RELAY_REGISTRATION_NONCE, &root_pub)
            .expect("the fixture is well-formed");
    let sig: Signature = root_key.sign(&signing_bytes);
    (root_pub, signing_bytes, sig.to_bytes().to_vec())
}

fn relay_registration_vector_file(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/vectors")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn relay_registration_golden_vectors_pin_the_layout() {
    use p256::ecdsa::VerifyingKey;
    use p256::ecdsa::signature::Verifier as _;
    let committed_root = relay_registration_vector_file("relay-registration-root-pub.sec1");
    let verifying = VerifyingKey::from_sec1_bytes(&committed_root).unwrap();
    for (action, stem) in RELAY_REGISTRATION_ACTIONS {
        let (root_pub, signing_bytes, sig) = build_relay_registration_vector(action);
        let committed_bytes =
            relay_registration_vector_file(&format!("relay-registration-{stem}-signing-bytes.bin"));
        let committed_sig =
            relay_registration_vector_file(&format!("relay-registration-{stem}-sig.bin"));
        assert_eq!(root_pub, committed_root, "{stem}: root");
        assert_eq!(signing_bytes, committed_bytes, "{stem}: signing bytes");
        assert_eq!(sig, committed_sig, "{stem}: signature");
        // The committed signature verifies over the committed bytes, read from
        // the files: the contract ee/'s verifier and Root's signer must meet.
        verifying
            .verify(
                &committed_bytes,
                &Signature::from_slice(&committed_sig).unwrap(),
            )
            .unwrap_or_else(|_| panic!("{stem}: the committed signature must verify"));
    }
}

/// A root's signature for one action never verifies as another action, nor as
/// a subscribe-bind proof over the same nonce and root (ADR 0028's approval
/// surface: a nonce fetched for a renew can't be spent on a delete). Every
/// ordered pair of the committed vectors, read from the files.
#[test]
fn relay_registration_signatures_never_cross_actions_or_families() {
    use p256::ecdsa::VerifyingKey;
    use p256::ecdsa::signature::Verifier as _;
    let root = relay_registration_vector_file("relay-registration-root-pub.sec1");
    let verifying = VerifyingKey::from_sec1_bytes(&root).unwrap();
    let subscribe = subscribe_bind_signing_bytes(
        &VECTOR_RELAY_REGISTRATION_NONCE,
        VECTOR_SUBSCRIBE_JWS,
        &root,
    )
    .unwrap();
    for (_, signed_stem) in RELAY_REGISTRATION_ACTIONS {
        let sig = Signature::from_slice(&relay_registration_vector_file(&format!(
            "relay-registration-{signed_stem}-sig.bin"
        )))
        .unwrap();
        for (_, other_stem) in RELAY_REGISTRATION_ACTIONS {
            let bytes = relay_registration_vector_file(&format!(
                "relay-registration-{other_stem}-signing-bytes.bin"
            ));
            assert_eq!(
                verifying.verify(&bytes, &sig).is_ok(),
                signed_stem == other_stem,
                "signed {signed_stem}, verified as {other_stem}"
            );
        }
        assert!(
            verifying.verify(&subscribe, &sig).is_err(),
            "a {signed_stem} proof verified as a subscribe-bind proof"
        );
    }
}

/// The refusal arms, as a table: both are caught before any signature exists.
#[test]
fn relay_registration_refusal_table() {
    let root_pub = SigningKey::from_slice(&VECTOR_VOUCHER_ROOT_SCALAR)
        .unwrap()
        .verifying_key()
        .to_sec1_bytes()
        .to_vec();
    let compressed = SigningKey::from_slice(&VECTOR_VOUCHER_ROOT_SCALAR)
        .unwrap()
        .verifying_key()
        .to_sec1_point(true)
        .as_bytes()
        .to_vec();
    let cases: [(&str, &[u8], &[u8], RelayRegistrationError); 5] = [
        (
            "empty nonce",
            &[],
            &root_pub,
            RelayRegistrationError::BadNonceLength,
        ),
        (
            "short nonce",
            &[0xa1; 31],
            &root_pub,
            RelayRegistrationError::BadNonceLength,
        ),
        (
            "long nonce",
            &[0xa1; 33],
            &root_pub,
            RelayRegistrationError::BadNonceLength,
        ),
        (
            "compressed root",
            &VECTOR_RELAY_REGISTRATION_NONCE,
            &compressed,
            RelayRegistrationError::BadRootKey,
        ),
        (
            "not a point",
            &VECTOR_RELAY_REGISTRATION_NONCE,
            &[0xEE; 65],
            RelayRegistrationError::BadRootKey,
        ),
    ];
    for (action, stem) in RELAY_REGISTRATION_ACTIONS {
        for (name, nonce, root, expected) in &cases {
            assert_eq!(
                relay_registration_signing_bytes(action, nonce, root).unwrap_err(),
                *expected,
                "{stem}: {name}"
            );
        }
    }
}

#[test]
#[ignore = "regenerates tests/vectors/ — the committed bytes are the contract; run only on a deliberate vector change"]
fn regenerate_golden_vectors() {
    // Writes ONLY the v3 + envelope + voucher (PREMIUM and BASIC) +
    // subscribe-bind + relay-registration + connect-token families. The
    // v1 files (cert.bin, cert-payload.bin, cert-sig.bin,
    // snapshot-{1,2,4}.bin, swift-*) AND the v2 files (cert-v2*.bin,
    // snapshot-v2-*.bin, swift-v2-*) are frozen history — refusal fixtures —
    // and are NEVER rewritten; the swift-v3-* fixtures are produced by the
    // operator-run Swift suite (produceSwiftFixture, PROXENOS_FIXTURE_OUT_DIR
    // pointed here), never by this test. confirmation-words-v1.json is
    // committed data derived independently (see its README entry), also
    // never written here.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    std::fs::create_dir_all(&dir).unwrap();
    let (issuer, cert_a, snapshot, snapshot2, snapshot_empty) = build_vector_artifacts();
    std::fs::write(dir.join("root-pub.sec1"), &issuer).unwrap();
    std::fs::write(dir.join("cert-v3-payload.bin"), &cert_a.payload).unwrap();
    std::fs::write(dir.join("cert-v3-sig.bin"), &cert_a.root_sig).unwrap();
    std::fs::write(dir.join("cert-v3.bin"), cert_a.encode_to_vec()).unwrap();
    std::fs::write(dir.join("snapshot-v3-1.bin"), snapshot.encode_to_vec()).unwrap();
    std::fs::write(dir.join("snapshot-v3-2.bin"), snapshot2.encode_to_vec()).unwrap();
    std::fs::write(
        dir.join("snapshot-v3-empty-relays.bin"),
        snapshot_empty.encode_to_vec(),
    )
    .unwrap();

    // The capability-envelope family (byzantion/3.1 — the envelope FORMAT
    // stays v1, but its vector world is built over member certs, so the v3
    // cert bump regenerates these bytes: values change shape, format does
    // not — ADR 0030 decision 7's envelope clause).
    let (capability, _set, envelope) = build_envelope_vector_artifacts();
    std::fs::write(dir.join("capability-pub.bin"), capability.public_bytes()).unwrap();
    std::fs::write(dir.join("envelope-payload.bin"), &envelope.payload).unwrap();
    std::fs::write(dir.join("envelope-sig.bin"), &envelope.sig).unwrap();
    std::fs::write(dir.join("envelope.bin"), envelope.encode_to_vec()).unwrap();

    // The relay-entitlement voucher family (byzantion/10.1).
    let (voucher_issuer, voucher) = build_voucher_vector_artifacts(VOUCHER_TIER_PREMIUM);
    std::fs::write(dir.join("voucher-issuer-pub.sec1"), &voucher_issuer).unwrap();
    std::fs::write(dir.join("voucher-payload.bin"), &voucher.payload).unwrap();
    std::fs::write(dir.join("voucher-sig.bin"), &voucher.signature).unwrap();
    std::fs::write(dir.join("voucher.bin"), voucher.encode_to_vec()).unwrap();
    // Its BASIC set (release-readiness T8.4).
    let (_, basic) = build_voucher_vector_artifacts(VOUCHER_TIER_BASIC);
    std::fs::write(dir.join("voucher-basic-payload.bin"), &basic.payload).unwrap();
    std::fs::write(dir.join("voucher-basic-sig.bin"), &basic.signature).unwrap();
    std::fs::write(dir.join("voucher-basic.bin"), basic.encode_to_vec()).unwrap();

    // The subscribe-bind proof-of-possession family (byzantion/10.4).
    let (bind_root, bind_bytes, bind_sig) = build_subscribe_bind_vector_artifacts();
    std::fs::write(dir.join("subscribe-bind-root-pub.sec1"), &bind_root).unwrap();
    std::fs::write(dir.join("subscribe-bind-signing-bytes.bin"), &bind_bytes).unwrap();
    std::fs::write(dir.join("subscribe-bind-sig.bin"), &bind_sig).unwrap();

    // The connect-token composite (release-readiness T8.4).
    let (connect_issuer, _, _, token) = build_connect_token_vector();
    std::fs::write(dir.join("connect-token-issuer-pub.sec1"), &connect_issuer).unwrap();
    std::fs::write(dir.join("connect-token.txt"), token.as_bytes()).unwrap();

    // The relay-registration proof family (release-readiness T8.4).
    for (action, stem) in RELAY_REGISTRATION_ACTIONS {
        let (root, bytes, sig) = build_relay_registration_vector(action);
        std::fs::write(dir.join("relay-registration-root-pub.sec1"), &root).unwrap();
        std::fs::write(
            dir.join(format!("relay-registration-{stem}-signing-bytes.bin")),
            &bytes,
        )
        .unwrap();
        std::fs::write(dir.join(format!("relay-registration-{stem}-sig.bin")), &sig).unwrap();
    }
}

// =============================================================================
// The A3 grant golden vectors (gortyn/1.1) — the PRODUCTION half of the
// two-judge contract (tests/vectors/README.md §"A3 grant-vector manifest").
// The independent half is tests/grant_vector_reference.rs, which re-derives
// every committed byte from the manifest tables with no prost and no project
// code; this half rebuilds the live stems through the production API,
// reconstructs the RFC-6979 signatures, verifies every accepted artifact,
// checks every required refusal/drop result, and byte-compares the contract.
//
// Grant-stem files are read at RUNTIME (`grant_stem_file`), not via the other
// families' `include_bytes!` idiom, so the first cut compiles BEFORE the
// files exist and `regenerate_grant_vectors` can write them at all. The
// default tests read the COMMITTED directory unconditionally — no environment
// variable redirects the default gate (the Sol review's hardening);
// `PROXENOS_GRANT_VECTOR_DIR` is honoured only by the `#[ignore]`d
// `regenerate_grant_vectors` (staging candidates out-of-repo, validated by
// the reference binary's `reconcile_staged_candidates`).
// =============================================================================

/// The manifest's exact grant-vector identities.
const GRANT_VECTOR_SUBJECT: &str = "abcdef01-2345-4678-9abc-def012345678";
const GRANT_VECTOR_SEAT: &str = "00000000-0000-4000-8000-0000000000da";
/// The manifest seat's neighbour — required to refuse with exactly
/// `ScopeMismatch`.
const GRANT_VECTOR_WRONG_SEAT: &str = "00000000-0000-4000-8000-0000000000db";
const GRANT_VECTOR_SET_SEQ: u64 = 23;
const GRANT_VECTOR_SET_ISSUED_AT: u64 = 1_800_000_123;
const GRANT_VECTOR_SET_REFRESH_SECS: u64 = 86_400;
/// Field 1000, wire type 2, three-byte body — appended by both unknown-field
/// stems (the in-code arms' exact bytes, committed to files at A3).
const GRANT_UNKNOWN_PAYLOAD_FIELD: [u8; 6] = [0xC2, 0x3E, 0x03, 0xAA, 0xBB, 0xCC];
/// Tag 10 twice, `false` then `true` — the duplicated-tag mutant's appended
/// bytes (rule 5; first-wins and last-wins parsers disagree).
const GRANT_DUPLICATED_TAG_SUFFIX: [u8; 4] = [0x50, 0x00, 0x50, 0x01];
/// The exact field-1 bytes of both max-version payloads: tag 1 followed by
/// canonical protobuf `u32::MAX`.
const GRANT_VERSION_MAX_FIELD1: [u8; 6] = [0x08, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F];

/// The committed grant-stem directory. Default tests read from here
/// unconditionally — the staging override lives only in
/// `regenerate_grant_vectors`, so a leaked environment variable can never
/// point the default gate at non-repo bytes.
fn grant_stem_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors")
}

fn grant_stem_file(name: &str) -> Vec<u8> {
    let path = grant_stem_dir().join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// A committed `proxenos-grants` binding vector, read as opaque bytes — the
/// manifest's rule: the byte-for-byte content of the named file, never a
/// re-encoding performed inside the generator (and no Cargo edge — mesh-cert
/// must not depend on the crate that owns what a binding means).
fn grant_binding(file: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../proxenos-grants/tests/vectors")
        .join(file);
    std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// A record payload carrying the manifest's shared field values. The version
/// is stamped by the mint seam, never here.
fn grant_vector_record_payload(
    profile: GrantProfile,
    grant_id: &str,
    binding: Vec<u8>,
    use_count: Option<u32>,
    human_in_loop: bool,
) -> GrantRecordPayload {
    GrantRecordPayload {
        format_version: 0,
        grant_id: grant_id.to_string(),
        subject_user: GRANT_VECTOR_SUBJECT.to_string(),
        seat_device_uuid: GRANT_VECTOR_SEAT.to_string(),
        class: profile.class(),
        binding,
        not_before_unix: NOW,
        expires_at_unix: NOW + 3_600,
        use_count,
        human_in_loop,
    }
}

fn mint_grant_vector_record(profile: GrantProfile, payload: GrantRecordPayload) -> GrantRecord {
    let signer = vector_signer();
    let bytes = grant_record_signing_bytes(profile, payload).unwrap();
    let sig: Signature = signer.sign(&bytes);
    assemble_grant_record(profile, bytes, sig.to_bytes().to_vec()).unwrap()
}

/// A set with the manifest's exact non-record fields, over the given records,
/// through the production set seams.
fn sign_grant_vector_set(records: Vec<GrantRecord>) -> GrantSet {
    let signer = vector_signer();
    let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
    let bytes = grant_set_signing_bytes(
        GRANT_SET_PROFILE_V1,
        GRANT_VECTOR_SET_SEQ,
        GRANT_VECTOR_SET_ISSUED_AT,
        Some(GRANT_VECTOR_SEAT),
        Some(GRANT_VECTOR_SET_REFRESH_SECS),
        records,
        &issuer,
    )
    .unwrap();
    let sig: Signature = signer.sign(&bytes);
    assemble_grant_set(GRANT_SET_PROFILE_V1, bytes, sig.to_bytes().to_vec()).unwrap()
}

struct GrantVectorArtifacts {
    admission: GrantRecord,
    signing: GrantRecord,
    egress: GrantRecord,
    set: GrantSet,
    admission_unknown: GrantRecord,
    set_unknown: GrantSet,
}

/// Deterministically rebuild the six LIVE grant stems through the production
/// API. The seven frozen stems are deliberately absent: the max-version trio
/// cannot be minted here (the seams stamp the mint-current profile and refuse
/// overrides at `ProfileNotMintCurrent` — a guard this table must never
/// weaken), and the canonical trio is re-derived by byte splice in its own
/// test below.
fn build_grant_vector_artifacts() -> GrantVectorArtifacts {
    let signer = vector_signer();
    let admission = mint_grant_vector_record(
        GRANT_SSH_ADMISSION_PROFILE_V1,
        grant_vector_record_payload(
            GRANT_SSH_ADMISSION_PROFILE_V1,
            "vector-grant-ssh-admission",
            grant_binding("binding-ssh-admission.bin"),
            None,
            false,
        ),
    );
    let signing = mint_grant_vector_record(
        GRANT_SSH_SIGNING_PROFILE_V1,
        grant_vector_record_payload(
            GRANT_SSH_SIGNING_PROFILE_V1,
            "vector-grant-ssh-signing",
            grant_binding("binding-ssh-signing-wildcards.bin"),
            None,
            true,
        ),
    );
    let egress = mint_grant_vector_record(
        GRANT_INFERENCE_EGRESS_PROFILE_V1,
        grant_vector_record_payload(
            GRANT_INFERENCE_EGRESS_PROFILE_V1,
            "vector-grant-inference-egress",
            grant_binding("binding-inference-egress-any.bin"),
            Some(7),
            false,
        ),
    );
    let set = sign_grant_vector_set(vec![admission.clone(), signing.clone(), egress.clone()]);

    // The unknown-field admission record: the exact live payload plus the
    // suffix INSIDE the signed bytes, re-signed under the same label.
    let mut appended = admission.payload.clone();
    appended.extend_from_slice(&GRANT_UNKNOWN_PAYLOAD_FIELD);
    let sig: Signature = signer.sign(&labeled(GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &appended));
    let admission_unknown = GrantRecord {
        payload: appended,
        root_sig: sig.to_bytes().to_vec(),
    };

    // The unknown-field set: the unknown-field record nested FIRST, then the
    // ordinary signing and inference records; the same suffix appended to the
    // OUTER signed payload; re-signed under the set label.
    let inner = sign_grant_vector_set(vec![
        admission_unknown.clone(),
        signing.clone(),
        egress.clone(),
    ]);
    let mut set_appended = inner.payload.clone();
    set_appended.extend_from_slice(&GRANT_UNKNOWN_PAYLOAD_FIELD);
    let sig: Signature = signer.sign(&labeled(GRANT_SET_DOMAIN_LABEL_V1, &set_appended));
    let set_unknown = GrantSet {
        payload: set_appended,
        root_sig: sig.to_bytes().to_vec(),
    };

    GrantVectorArtifacts {
        admission,
        signing,
        egress,
        set,
        admission_unknown,
        set_unknown,
    }
}

#[test]
fn grant_golden_vectors_pin_the_a3_encoding() {
    let artifacts = build_grant_vector_artifacts();
    let issuer = vector_signer().verifying_key().to_sec1_bytes().to_vec();

    // Byte-identity against the committed contract, all six live stems.
    let live: [(&str, &GrantRecord); 3] = [
        ("grant-ssh-admission-v1", &artifacts.admission),
        ("grant-ssh-signing-v1", &artifacts.signing),
        ("grant-inference-egress-v1", &artifacts.egress),
    ];
    for (stem, record) in live {
        assert_eq!(
            record.payload,
            grant_stem_file(&format!("{stem}-payload.bin")),
            "{stem}-payload.bin"
        );
        assert_eq!(
            record.root_sig,
            grant_stem_file(&format!("{stem}-sig.bin")),
            "{stem}-sig.bin"
        );
        assert_eq!(
            record.encode_to_vec(),
            grant_stem_file(&format!("{stem}.bin")),
            "{stem}.bin"
        );
    }
    let unknown_record = (
        "grant-ssh-admission-v1-unknown-field",
        &artifacts.admission_unknown,
    );
    assert_eq!(
        unknown_record.1.payload,
        grant_stem_file(&format!("{}-payload.bin", unknown_record.0))
    );
    assert_eq!(
        unknown_record.1.root_sig,
        grant_stem_file(&format!("{}-sig.bin", unknown_record.0))
    );
    assert_eq!(
        unknown_record.1.encode_to_vec(),
        grant_stem_file(&format!("{}.bin", unknown_record.0))
    );
    let sets: [(&str, &GrantSet); 2] = [
        ("grant-set-v1", &artifacts.set),
        ("grant-set-v1-unknown-field", &artifacts.set_unknown),
    ];
    for (stem, set) in sets {
        assert_eq!(
            set.payload,
            grant_stem_file(&format!("{stem}-payload.bin")),
            "{stem}-payload.bin"
        );
        assert_eq!(
            set.root_sig,
            grant_stem_file(&format!("{stem}-sig.bin")),
            "{stem}-sig.bin"
        );
        assert_eq!(
            set.encode_to_vec(),
            grant_stem_file(&format!("{stem}.bin")),
            "{stem}.bin"
        );
    }

    // The committed records verify — decoded from the files, not the rebuild
    // — with the manifest's exact field values.
    let admission =
        GrantRecord::decode(grant_stem_file("grant-ssh-admission-v1.bin").as_slice()).unwrap();
    let verified = verify_grant_record(&admission, &issuer).unwrap();
    assert_eq!(verified.profile(), GRANT_SSH_ADMISSION_PROFILE_V1);
    assert_eq!(verified.grant_id(), "vector-grant-ssh-admission");
    assert_eq!(verified.subject_user(), GRANT_VECTOR_SUBJECT);
    assert_eq!(verified.seat_device_uuid(), GRANT_VECTOR_SEAT);
    assert_eq!(verified.class(), GRANT_CLASS_SSH_ADMISSION);
    assert_eq!(verified.use_count(), None);
    assert!(!verified.human_in_loop());
    // The vector window's lower bound IS the fixed test clock, on an
    // inclusive bound — a knife-edge, so it is pinned from BOTH sides here:
    // a drift of either constant fails loudly instead of silently turning
    // the binding assertion into a `None`.
    assert_eq!(verified.not_before_unix(), NOW);
    assert_eq!(verified.expires_at_unix(), NOW + 3_600);
    assert!(verified.valid_at(NOW - 1).is_none());
    assert!(verified.valid_at(verified.expires_at_unix()).is_none());
    let current = verified.valid_at(NOW).unwrap();
    assert_eq!(
        current.binding(),
        grant_binding("binding-ssh-admission.bin").as_slice()
    );

    let signing =
        GrantRecord::decode(grant_stem_file("grant-ssh-signing-v1.bin").as_slice()).unwrap();
    let verified = verify_grant_record(&signing, &issuer).unwrap();
    assert_eq!(verified.grant_id(), "vector-grant-ssh-signing");
    assert_eq!(verified.class(), GRANT_CLASS_SSH_SIGNING);
    assert_eq!(verified.use_count(), None);
    assert!(verified.human_in_loop(), "the manifest's one true mark");
    assert_eq!(
        verified.valid_at(NOW).unwrap().binding(),
        grant_binding("binding-ssh-signing-wildcards.bin").as_slice()
    );

    let egress =
        GrantRecord::decode(grant_stem_file("grant-inference-egress-v1.bin").as_slice()).unwrap();
    let verified = verify_grant_record(&egress, &issuer).unwrap();
    assert_eq!(verified.grant_id(), "vector-grant-inference-egress");
    assert_eq!(verified.class(), GRANT_CLASS_INFERENCE_EGRESS);
    assert_eq!(
        verified.use_count(),
        Some(7),
        "the manifest's counted budget"
    );
    assert!(!verified.human_in_loop());
    assert_eq!(
        verified.valid_at(NOW).unwrap().binding(),
        grant_binding("binding-inference-egress-any.bin").as_slice()
    );

    // The committed set verifies for the manifest seat, field for field, and
    // refuses the neighbouring seat with exactly ScopeMismatch.
    let set = GrantSet::decode(grant_stem_file("grant-set-v1.bin").as_slice()).unwrap();
    let verified = verify_grant_set(&set, &issuer, GRANT_VECTOR_SEAT).unwrap();
    assert_eq!(verified.seq(), GRANT_VECTOR_SET_SEQ);
    assert_eq!(verified.issued_at_unix(), GRANT_VECTOR_SET_ISSUED_AT);
    assert_eq!(
        verified.refresh_interval_secs(),
        Some(GRANT_VECTOR_SET_REFRESH_SECS)
    );
    assert_eq!(verified.scope_device_uuid(), Some(GRANT_VECTOR_SEAT));
    assert_eq!(verified.dropped_unverifiable(), 0);
    assert!(verified.dropped_duplicate_ids().is_empty());
    assert_eq!(
        verified
            .records()
            .iter()
            .map(|r| r.grant_id())
            .collect::<Vec<_>>(),
        [
            "vector-grant-ssh-admission",
            "vector-grant-ssh-signing",
            "vector-grant-inference-egress"
        ],
        "three records, canonical order"
    );
    assert_eq!(
        verify_grant_set(&set, &issuer, GRANT_VECTOR_WRONG_SEAT).unwrap_err(),
        GrantError::ScopeMismatch
    );

    // The unknown-field record stem: accepting it is REQUIRED, and its
    // known-field semantics must equal the clean stem's.
    let unknown =
        GrantRecord::decode(grant_stem_file("grant-ssh-admission-v1-unknown-field.bin").as_slice())
            .unwrap();
    let verified = verify_grant_record(&unknown, &issuer)
        .expect("a signature-covered unknown payload field must verify");
    assert_eq!(verified.grant_id(), "vector-grant-ssh-admission");
    assert_eq!(
        GrantRecordPayload::decode(unknown.payload.as_slice()).unwrap(),
        GrantRecordPayload::decode(admission.payload.as_slice()).unwrap(),
        "known-field semantics equal the clean stem"
    );

    // The unknown-field set stem: all three records retained, zero
    // unverifiable, known-field set semantics equal to grant-set-v1.
    let unknown_set =
        GrantSet::decode(grant_stem_file("grant-set-v1-unknown-field.bin").as_slice()).unwrap();
    let verified = verify_grant_set(&unknown_set, &issuer, GRANT_VECTOR_SEAT)
        .expect("a signature-covered unknown set-payload field must verify");
    assert_eq!(verified.records().len(), 3, "all three records retained");
    assert_eq!(verified.dropped_unverifiable(), 0);
    assert_eq!(verified.seq(), GRANT_VECTOR_SET_SEQ);
    assert_eq!(verified.issued_at_unix(), GRANT_VECTOR_SET_ISSUED_AT);
    assert_eq!(
        verified.refresh_interval_secs(),
        Some(GRANT_VECTOR_SET_REFRESH_SECS)
    );
    assert_eq!(verified.scope_device_uuid(), Some(GRANT_VECTOR_SEAT));
}

/// The three frozen max-version stems, decode + production verify ONLY (the
/// manifest's regime for this family: their payloads were constructed by the
/// independent reference encoder, and the production mint seams must never
/// gain a version override merely to manufacture negative artifacts).
#[test]
fn grant_version_max_stems_are_executable_refusal_fixtures() {
    let issuer = vector_signer().verifying_key().to_sec1_bytes().to_vec();

    let record = GrantRecord::decode(
        grant_stem_file("grant-ssh-admission-version-max-refused.bin").as_slice(),
    )
    .unwrap();
    assert_eq!(
        &record.payload[..6],
        &GRANT_VERSION_MAX_FIELD1[..],
        "field 1 is the exact canonical u32::MAX bytes"
    );
    assert_eq!(
        record.root_sig,
        vec![0u8; 64],
        "the zero signature — refusal must precede signature parsing"
    );
    assert_eq!(
        verify_grant_record(&record, &issuer).unwrap_err(),
        GrantError::UnsupportedVersion
    );

    let set =
        GrantSet::decode(grant_stem_file("grant-set-version-max-refused.bin").as_slice()).unwrap();
    assert_eq!(&set.payload[..6], &GRANT_VERSION_MAX_FIELD1[..]);
    assert_eq!(set.root_sig, vec![0u8; 64]);
    assert_eq!(
        verify_grant_set(&set, &issuer, GRANT_VECTOR_SEAT).unwrap_err(),
        GrantError::UnsupportedVersion
    );

    // The mixed set: a valid v1 outer set carrying one v1 record and the
    // distinctly-identified max-version record — accepted, v1 retained,
    // max-version dropped, exactly one dropped.
    let mixed =
        GrantSet::decode(grant_stem_file("grant-set-v1-with-version-max-record.bin").as_slice())
            .unwrap();
    let verified = verify_grant_set(&mixed, &issuer, GRANT_VECTOR_SEAT).unwrap();
    assert_eq!(
        verified
            .records()
            .iter()
            .map(|r| r.grant_id())
            .collect::<Vec<_>>(),
        ["vector-grant-ssh-admission"]
    );
    assert_eq!(verified.dropped_unverifiable(), 1);
    assert!(verified.dropped_duplicate_ids().is_empty());
}

/// The three frozen canonical-encoding stems, under their own regime: each is
/// RE-DERIVED from the committed acceptance artifacts (a byte splice, or the
/// manifest's mutant construction) and byte-compared BEFORE the exact
/// verifier result is asserted — so a deliberate regeneration of the
/// acceptance vectors fails loudly here, forcing a conscious re-cut. Each
/// refusal/drop is asserted beside its prost-decode-accepts hazard pin: a
/// bare prost decode is exactly the permissive second implementation these
/// files exist to catch.
#[test]
fn grant_canonical_encoding_stems_are_executable() {
    let signer = vector_signer();
    let issuer = signer.verifying_key().to_sec1_bytes().to_vec();

    // Rule 1 — the admission payload's field-1 value varint re-spelled
    // `08 81 00`: a pure one-mutation splice of the committed acceptance
    // payload, re-signed.
    let clean = grant_stem_file("grant-ssh-admission-v1-payload.bin");
    assert_eq!(&clean[..2], &[0x08, 0x01], "the canonical field-1 spelling");
    let mut nonminimal = vec![0x08, 0x81, 0x00];
    nonminimal.extend_from_slice(&clean[2..]);
    assert_eq!(
        nonminimal,
        grant_stem_file("grant-ssh-admission-v1-nonminimal-varint-refused-payload.bin"),
        "the committed refusal payload IS the splice of the committed acceptance payload"
    );
    let sig: Signature = signer.sign(&labeled(GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1, &nonminimal));
    let rebuilt = GrantRecord {
        payload: nonminimal,
        root_sig: sig.to_bytes().to_vec(),
    };
    assert_eq!(
        rebuilt.root_sig,
        grant_stem_file("grant-ssh-admission-v1-nonminimal-varint-refused-sig.bin"),
        "a VALID signature — the refusal must come from the scan, not the signature"
    );
    assert_eq!(
        rebuilt.encode_to_vec(),
        grant_stem_file("grant-ssh-admission-v1-nonminimal-varint-refused.bin")
    );
    // The hazard: prost's reader accepts the overlong varint and decodes
    // semantics EQUAL to the clean record.
    assert_eq!(
        GrantRecordPayload::decode(rebuilt.payload.as_slice()).unwrap(),
        GrantRecordPayload::decode(clean.as_slice()).unwrap(),
        "a bare prost decode accepts the hostile bytes"
    );
    assert_eq!(
        verify_grant_record(&rebuilt, &issuer).unwrap_err(),
        GrantError::NonCanonicalWire
    );

    // Rule 4 — the set payload with the whole tag-3 field emitted before the
    // whole tag-2 field: the deliberate dialect. Splice of the committed
    // acceptance set payload, re-signed; the WHOLE set hard-refuses.
    let clean_set = grant_stem_file("grant-set-v1-payload.bin");
    assert_eq!(&clean_set[..2], &[0x08, 0x01]);
    assert_eq!(clean_set[2], 0x10, "tag-2 key where the splice expects it");
    assert_eq!(clean_set[4], 0x1A, "tag-3 key where the splice expects it");
    assert_eq!(clean_set[5], 0x41, "the 65-byte authority-key length");
    let mut reordered = clean_set[..2].to_vec();
    reordered.extend_from_slice(&clean_set[4..71]);
    reordered.extend_from_slice(&clean_set[2..4]);
    reordered.extend_from_slice(&clean_set[71..]);
    assert_eq!(
        reordered,
        grant_stem_file("grant-set-v1-reordered-fields-refused-payload.bin"),
        "the committed refusal payload IS the splice of the committed acceptance payload"
    );
    let sig: Signature = signer.sign(&labeled(GRANT_SET_DOMAIN_LABEL_V1, &reordered));
    let rebuilt_set = GrantSet {
        payload: reordered,
        root_sig: sig.to_bytes().to_vec(),
    };
    assert_eq!(
        rebuilt_set.root_sig,
        grant_stem_file("grant-set-v1-reordered-fields-refused-sig.bin")
    );
    assert_eq!(
        rebuilt_set.encode_to_vec(),
        grant_stem_file("grant-set-v1-reordered-fields-refused.bin")
    );
    // The hazard: prost decodes the reordered payload to semantics equal to
    // the clean set — protobuf itself does not require ascending order.
    assert_eq!(
        GrantSetPayload::decode(rebuilt_set.payload.as_slice()).unwrap(),
        GrantSetPayload::decode(clean_set.as_slice()).unwrap(),
        "a bare prost decode accepts the reordered bytes"
    );
    assert_eq!(
        verify_grant_set(&rebuilt_set, &issuer, GRANT_VECTOR_SEAT).unwrap_err(),
        GrantError::NonCanonicalWire
    );

    // Rule 5 at drop granularity — a valid v1 set carrying the clean
    // admission record plus a distinct-id mutant whose payload appends tag 10
    // twice. The outer set is deliberately built through the PRODUCTION set
    // seams: the mutant's payload-level fault is invisible to wrapper-level
    // mint checks, which is itself part of the hazard being pinned — and it
    // makes this the one hostile stem both encoders produce end-to-end.
    let admission =
        GrantRecord::decode(grant_stem_file("grant-ssh-admission-v1.bin").as_slice()).unwrap();
    let mut mutant_payload = GrantRecordPayload {
        format_version: GRANT_FORMAT_VERSION_V1,
        grant_id: "vector-grant-ssh-admission-duplicated-tag".to_string(),
        subject_user: GRANT_VECTOR_SUBJECT.to_string(),
        seat_device_uuid: GRANT_VECTOR_SEAT.to_string(),
        class: GRANT_CLASS_SSH_ADMISSION,
        binding: grant_binding("binding-ssh-admission.bin"),
        not_before_unix: NOW,
        expires_at_unix: NOW + 3_600,
        use_count: None,
        human_in_loop: false,
    }
    .encode_to_vec();
    mutant_payload.extend_from_slice(&GRANT_DUPLICATED_TAG_SUFFIX);
    // The hazard: prost reads the duplicate last-wins as human_in_loop=true
    // where a first-wins reader sees false — two readers, two grants.
    assert!(
        GrantRecordPayload::decode(mutant_payload.as_slice())
            .unwrap()
            .human_in_loop,
        "prost's last-wins reading of the duplicated tag"
    );
    let sig: Signature = signer.sign(&labeled(
        GRANT_SSH_ADMISSION_DOMAIN_LABEL_V1,
        &mutant_payload,
    ));
    let mutant = GrantRecord {
        payload: mutant_payload,
        root_sig: sig.to_bytes().to_vec(),
    };
    let mixed = sign_grant_vector_set(vec![admission, mutant]);
    assert_eq!(
        mixed.payload,
        grant_stem_file("grant-set-v1-with-duplicated-tag-record-payload.bin")
    );
    assert_eq!(
        mixed.root_sig,
        grant_stem_file("grant-set-v1-with-duplicated-tag-record-sig.bin")
    );
    assert_eq!(
        mixed.encode_to_vec(),
        grant_stem_file("grant-set-v1-with-duplicated-tag-record.bin")
    );
    let verified = verify_grant_set(&mixed, &issuer, GRANT_VECTOR_SEAT).unwrap();
    assert_eq!(
        verified
            .records()
            .iter()
            .map(|r| r.grant_id())
            .collect::<Vec<_>>(),
        ["vector-grant-ssh-admission"],
        "the clean record survives"
    );
    assert_eq!(verified.dropped_unverifiable(), 1, "the mutant drops");
    assert!(verified.dropped_duplicate_ids().is_empty());
}

/// The frozen decode-granularity stem (the Sol post-cut review's finding 1),
/// under the canonical stems' re-derivation regime: rebuilt from the
/// committed acceptance artifacts — the non-record fields spliced from
/// `grant-set-v1-payload.bin`, the two valid records embedded byte-for-byte,
/// the truncated wrapper body a three-byte literal — byte-compared, then
/// executed against the production verifier. The hazard pin is the eager
/// recursive container decode itself: `GrantSetPayload::decode` fails
/// outright on these validly-signed bytes, which is exactly why
/// `verify_grant_set` reads the container through the wire view.
#[test]
fn grant_undecodable_record_stem_is_executable() {
    let signer = vector_signer();
    let issuer = signer.verifying_key().to_sec1_bytes().to_vec();

    // Hand-rolled tag-4 framing (deliberately prost-free: this row
    // re-derives a frozen stem from committed bytes).
    fn tag4(body: &[u8]) -> Vec<u8> {
        let mut out = vec![0x22];
        let mut len = body.len();
        loop {
            let byte = (len & 0x7F) as u8;
            len >>= 7;
            if len == 0 {
                out.push(byte);
                break;
            }
            out.push(byte | 0x80);
        }
        out.extend_from_slice(body);
        out
    }

    // Non-record fields spliced from the committed acceptance set payload:
    // fields 1–3 are the 71-byte prefix; fields 5–7 are the 48-byte suffix
    // (scope 38, issued-at 6, refresh 4).
    let clean_set = grant_stem_file("grant-set-v1-payload.bin");
    assert_eq!(clean_set[2], 0x10, "tag-2 key where the splice expects it");
    assert_eq!(clean_set[4], 0x1A, "tag-3 key where the splice expects it");
    let suffix = &clean_set[clean_set.len() - 48..];
    assert_eq!(suffix[0], 0x2A, "the scope field heads the suffix");
    let admission = grant_stem_file("grant-ssh-admission-v1.bin");
    let signing = grant_stem_file("grant-ssh-signing-v1.bin");
    let mut rebuilt = clean_set[..71].to_vec();
    rebuilt.extend_from_slice(&tag4(&admission));
    rebuilt.extend_from_slice(&tag4(&[0x0A, 0x05, 0x78]));
    rebuilt.extend_from_slice(&tag4(&signing));
    rebuilt.extend_from_slice(suffix);
    assert_eq!(
        rebuilt,
        grant_stem_file("grant-set-v1-with-undecodable-record-payload.bin"),
        "the committed payload IS the splice of the committed acceptance artifacts"
    );

    // The hazard: prost's eager recursive decode fails the WHOLE container
    // on a truncated wrapper body.
    assert!(
        GrantSetPayload::decode(rebuilt.as_slice()).is_err(),
        "the recursive container decode fails outright"
    );

    let sig: Signature = signer.sign(&labeled(GRANT_SET_DOMAIN_LABEL_V1, &rebuilt));
    let set = GrantSet {
        payload: rebuilt,
        root_sig: sig.to_bytes().to_vec(),
    };
    assert_eq!(
        set.root_sig,
        grant_stem_file("grant-set-v1-with-undecodable-record-sig.bin"),
        "a VALID signature — the drop must come from the decode layer, not the signature"
    );
    assert_eq!(
        set.encode_to_vec(),
        grant_stem_file("grant-set-v1-with-undecodable-record.bin")
    );

    let verified = verify_grant_set(&set, &issuer, GRANT_VECTOR_SEAT).unwrap();
    assert_eq!(
        verified
            .records()
            .iter()
            .map(|r| r.grant_id())
            .collect::<Vec<_>>(),
        ["vector-grant-ssh-admission", "vector-grant-ssh-signing"],
        "BOTH valid siblings retained, in order, across the middle drop"
    );
    assert_eq!(
        verified.dropped_unverifiable(),
        1,
        "the undecodable wrapper drops"
    );
    assert!(
        verified.dropped_duplicate_ids().is_empty(),
        "a malformed wrapper carries no id and poisons nothing"
    );
}

/// Regenerate ONLY the six LIVE grant stems — a SEPARATE runner from
/// `regenerate_golden_vectors`, deliberately: a grant re-cut must not
/// silently rewrite the other four families (and vice versa), and the seven
/// frozen grant stems (three max-version + three canonical-encoding + the
/// decode-granularity stem) have no writer here at all — they are executable
/// frozen history, written once by the reference binary's one-shot writer.
///
/// `PROXENOS_GRANT_VECTOR_DIR` overrides the target directory so the pre-cut
/// reconciliation can stage candidates OUTSIDE the repo and validate them
/// with the independent derivation before any repo byte exists.
#[test]
#[ignore = "regenerates the six LIVE grant stems in tests/vectors/ — the committed bytes are the contract; run only on a deliberate vector change"]
fn regenerate_grant_vectors() {
    // The one place in this binary that honours the staging override.
    let dir = match std::env::var_os("PROXENOS_GRANT_VECTOR_DIR") {
        Some(dir) => std::path::PathBuf::from(dir),
        None => grant_stem_dir(),
    };
    std::fs::create_dir_all(&dir).unwrap();
    let artifacts = build_grant_vector_artifacts();
    let write = |stem: &str, payload: &[u8], sig: &[u8], full: Vec<u8>| {
        std::fs::write(dir.join(format!("{stem}-payload.bin")), payload).unwrap();
        std::fs::write(dir.join(format!("{stem}-sig.bin")), sig).unwrap();
        std::fs::write(dir.join(format!("{stem}.bin")), full).unwrap();
    };
    write(
        "grant-ssh-admission-v1",
        &artifacts.admission.payload,
        &artifacts.admission.root_sig,
        artifacts.admission.encode_to_vec(),
    );
    write(
        "grant-ssh-signing-v1",
        &artifacts.signing.payload,
        &artifacts.signing.root_sig,
        artifacts.signing.encode_to_vec(),
    );
    write(
        "grant-inference-egress-v1",
        &artifacts.egress.payload,
        &artifacts.egress.root_sig,
        artifacts.egress.encode_to_vec(),
    );
    write(
        "grant-set-v1",
        &artifacts.set.payload,
        &artifacts.set.root_sig,
        artifacts.set.encode_to_vec(),
    );
    write(
        "grant-ssh-admission-v1-unknown-field",
        &artifacts.admission_unknown.payload,
        &artifacts.admission_unknown.root_sig,
        artifacts.admission_unknown.encode_to_vec(),
    );
    write(
        "grant-set-v1-unknown-field",
        &artifacts.set_unknown.payload,
        &artifacts.set_unknown.root_sig,
        artifacts.set_unknown.encode_to_vec(),
    );
}

// =============================================================================
// The member-cert remaining-life ceiling (release-readiness T8.3, D8 option A,
// ADR 0028 decision 20). `verify_cert` refuses `not_after > now + N1 + S`.
// Root mints with `not_before = 0` and no signing time, so these pin what the
// check actually guarantees — expiry at most N1 + S ahead of the verifier's
// clock — and its residual, never a deadline measured from removal.
// =============================================================================

const N1: u64 = MEMBER_CERT_MAX_REMAINING_LIFE_SECS;
const S: u64 = MEMBER_CERT_CLOCK_SKEW_SECS;
const DAY: u64 = 86_400;
const CEILING_POLICY: VerifierPolicy = VerifierPolicy::AllowDevSoftware;

/// A cert shaped like a live fleet cert (`not_before = 0`) expiring at
/// `not_after`.
fn ceiling_cert(root: &MeshRoot, not_after: u64) -> DeviceCert {
    let mut p = member_payload([0xC1u8; 32], "00000000-0000-4000-8000-0000000000c1");
    p.not_before_unix = 0;
    p.not_after_unix = not_after;
    root.mint(p).unwrap()
}

fn ceiling_verdict(root: &MeshRoot, not_after: u64, now: u64) -> Result<(), CertError> {
    verify_cert(
        &ceiling_cert(root, not_after),
        &root.root_public_sec1(),
        now,
        CEILING_POLICY,
    )
    .map(|_| ())
}

fn over_ceiling(not_after: u64, now: u64) -> Result<(), CertError> {
    Err(CertError::RemainingLifeExceedsCeiling {
        not_after_unix: not_after,
        now_unix: now,
    })
}

#[test]
fn ceiling_constants_are_the_ruled_values() {
    // N1 = 90 days (decision 20), S = 1 day (N23, ruled 2026-10-18).
    assert_eq!(N1, 7_776_000);
    assert_eq!(S, 86_400);
    // The operator-approved refusal text names both values in words, so it
    // is pinned beside them: a change to either constant fails here.
    let text = CertError::RemainingLifeExceedsCeiling {
        not_after_unix: 0,
        now_unix: 0,
    }
    .to_string();
    assert_eq!(
        text,
        format!(
            "cert expiry is beyond the remaining-life ceiling ({} days plus {} day of clock \
             skew) from this verifier's clock; this clock may be behind the signer's",
            N1 / DAY,
            S / DAY
        )
    );
}

#[test]
fn ceiling_boundary_table() {
    let root = MeshRoot::generate();
    // (case, not_after, now, verdict)
    let cases: Vec<(&str, u64, u64, Result<(), CertError>)> = vec![
        ("at the ceiling", NOW + N1 + S, NOW, Ok(())),
        (
            "one second past the ceiling",
            NOW + N1 + S + 1,
            NOW,
            over_ceiling(NOW + N1 + S + 1, NOW),
        ),
        // A fresh default-lifetime cert minted by a phone at T = NOW.
        ("fresh 90 d, clocks agree", NOW + N1, NOW, Ok(())),
        (
            "fresh 90 d, verifier behind by S",
            NOW + N1,
            NOW - S,
            Ok(()),
        ),
        (
            "fresh 90 d, verifier behind by S + 1",
            NOW + N1,
            NOW - S - 1,
            over_ceiling(NOW + N1, NOW - S - 1),
        ),
        ("fresh 90 d, verifier ahead by S", NOW + N1, NOW + S, Ok(())),
        (
            "fresh 90 d, verifier ahead by 30 d",
            NOW + N1,
            NOW + 30 * DAY,
            Ok(()),
        ),
        // Live fleet shapes: 30-day (the default before 2026-10-11) and R4's 90-day.
        ("live 30 d at mint", NOW + 30 * DAY, NOW, Ok(())),
        (
            "live 30 d near lapse",
            NOW + 30 * DAY,
            NOW + 29 * DAY,
            Ok(()),
        ),
        // Expiry itself is unchanged and inclusive at `not_after`.
        ("at expiry", NOW + N1, NOW + N1, Ok(())),
        (
            "one second past expiry",
            NOW + N1,
            NOW + N1 + 1,
            Err(CertError::Expired),
        ),
        // Overflow-safe: `now + N1 + S` past u64::MAX bounds nothing.
        ("now near u64::MAX", u64::MAX, u64::MAX - 10, Ok(())),
        ("now = u64::MAX", u64::MAX, u64::MAX, Ok(())),
        (
            "now just inside the checked add",
            u64::MAX,
            u64::MAX - N1 - S - 1,
            over_ceiling(u64::MAX, u64::MAX - N1 - S - 1),
        ),
        ("now = 0", N1 + S, 0, Ok(())),
        (
            "now = 0, past the ceiling",
            N1 + S + 1,
            0,
            over_ceiling(N1 + S + 1, 0),
        ),
    ];
    for (case, not_after, now, want) in cases {
        assert_eq!(ceiling_verdict(&root, not_after, now), want, "{case}");
    }
}

#[test]
fn ceiling_ignores_not_before_so_live_certs_pass() {
    // Every live cert has `not_before = 0`: a WINDOW check
    // (`not_after − not_before`) would refuse all of them. A 30-day cert with
    // a decades-wide window passes.
    let root = MeshRoot::generate();
    let cert = ceiling_cert(&root, NOW + 30 * DAY);
    verify_cert(&cert, &root.root_public_sec1(), NOW, CEILING_POLICY)
        .expect("not_before = 0 with 30 days left passes");
}

#[test]
fn overlong_cert_is_admitted_late_the_residual() {
    // D8's residual, pinned (not fixed): an already-signed 180-day cert is
    // refused now, and first admitted once the clock reaches its final N1 + S.
    let root = MeshRoot::generate();
    let not_after = NOW + 180 * DAY;
    let first_admit = not_after - N1 - S;
    assert_eq!(
        ceiling_verdict(&root, not_after, NOW),
        over_ceiling(not_after, NOW)
    );
    assert_eq!(
        ceiling_verdict(&root, not_after, first_admit - 1),
        over_ceiling(not_after, first_admit - 1)
    );
    assert_eq!(ceiling_verdict(&root, not_after, first_admit), Ok(()));
}

#[test]
fn snapshot_drops_an_over_ceiling_cert_and_reports_when_it_heals() {
    let root = MeshRoot::generate();
    let ok = {
        let mut p = member_payload([0xD1u8; 32], "00000000-0000-4000-8000-0000000000d1");
        p.not_after_unix = NOW + 30 * DAY;
        root.mint(p).unwrap()
    };
    let over_not_after = NOW + N1 + S + 3600;
    let over = {
        let mut p = member_payload([0xD2u8; 32], "00000000-0000-4000-8000-0000000000d2");
        p.not_after_unix = over_not_after;
        root.mint(p).unwrap()
    };
    let snapshot = root.sign_snapshot(1, &[ok, over], &[]).unwrap();
    let pk = root.root_public_sec1();
    let set = AuthorizedSet::from_snapshot(&snapshot, &pk, NOW, CEILING_POLICY).unwrap();
    // The over-ceiling cert drops; the rest of the snapshot installs.
    assert_eq!(set.len(), 1);
    assert!(set.contains(&[0xD1u8; 32]) && !set.contains(&[0xD2u8; 32]));
    // Due exactly when the clock reaches the cert's final N1 + S.
    assert!(!set.ceiling_heal_due(NOW));
    assert!(!set.ceiling_heal_due(NOW + 3599));
    assert!(set.ceiling_heal_due(NOW + 3600));
    assert!(set.ceiling_heal_due(over_not_after));
    // Expired by then: the rebuild would admit nothing, so never due.
    assert!(!set.ceiling_heal_due(over_not_after + 1));
    // The same bytes at that clock admit it.
    let healed = AuthorizedSet::from_snapshot(&snapshot, &pk, NOW + 3600, CEILING_POLICY).unwrap();
    assert_eq!(healed.len(), 2);
    assert!(!healed.ceiling_heal_due(NOW + 3600));
}

#[test]
fn a_non_ceiling_drop_is_never_heal_due() {
    let root = MeshRoot::generate();
    let expired = {
        let mut p = member_payload([0xE1u8; 32], "00000000-0000-4000-8000-0000000000e1");
        p.not_after_unix = NOW - 1;
        root.mint(p).unwrap()
    };
    let snapshot = root.sign_snapshot(1, &[expired], &[]).unwrap();
    let set =
        AuthorizedSet::from_snapshot(&snapshot, &root.root_public_sec1(), NOW, CEILING_POLICY)
            .unwrap();
    assert!(set.is_empty());
    for t in [0, NOW - N1, NOW, NOW + N1, u64::MAX] {
        assert!(!set.ceiling_heal_due(t), "expired drop heal-due at {t}");
    }
}

// =============================================================================
// The signature-only check (join-ceremony R2b; ADR 0028's door amendment,
// rule 7): the root's signature and nothing more, so the relay's door can
// compare an epoch only on bytes the root signed, before any certificate.
// =============================================================================

#[test]
fn snapshot_root_signature_alone_table() {
    use proxenos_mesh_cert::SnapshotPayload;
    let root = MeshRoot::generate();
    let other = MeshRoot::generate();
    let a = [10u8; 32];
    let certs = vec![
        root.mint(member_payload(a, "00000000-0000-4000-8000-0000000000aa"))
            .unwrap(),
    ];
    let snapshot = root.sign_snapshot(5, &certs, &[]).expect("sign snapshot");
    let pk = root.root_public_sec1();

    // The root signed it: the payload comes back, its epoch readable.
    let payload = verify_snapshot_root_signature(&snapshot, &pk).expect("root-signed");
    assert_eq!(payload.epoch, 5);

    // No clock and no certificate: at a time every member cert has expired,
    // the full verification drops the member, and the signature-only check
    // still passes the same bytes.
    let late = NOW + 10 * 3600;
    let full = AuthorizedSet::from_snapshot(&snapshot, &pk, late, VerifierPolicy::AllowDevSoftware)
        .expect("a root-signed snapshot with dropped certs still verifies");
    assert_eq!(
        full.len(),
        0,
        "the expired member is dropped by the full pass"
    );
    assert_eq!(
        verify_snapshot_root_signature(&snapshot, &pk).map(|p| p.epoch),
        Ok(5),
        "the signature-only check reads no clock and no certificate"
    );

    type Case = (&'static str, fn(&mut SignedSnapshot), CertError);
    let cases: &[Case] = &[
        (
            "signature byte flipped",
            |s| s.root_sig[10] ^= 0x01,
            CertError::BadSignature,
        ),
        (
            "payload byte flipped",
            |s| {
                let i = s.payload.len() - 1;
                s.payload[i] ^= 0x01;
            },
            CertError::BadSignature,
        ),
        (
            "signature truncated",
            |s| {
                let keep = s.root_sig.len() - 1;
                s.root_sig.truncate(keep);
            },
            CertError::BadSignatureEncoding,
        ),
        (
            "payload undecodable",
            |s| s.payload = vec![0xff; 8],
            CertError::BadPayload,
        ),
        (
            "a non-current version, refused before the signature",
            |s| {
                let mut p = SnapshotPayload::decode(s.payload.as_slice()).unwrap();
                p.format_version = SNAPSHOT_FORMAT_VERSION - 1;
                s.payload = p.encode_to_vec();
            },
            CertError::UnsupportedSnapshotFormatVersion,
        ),
    ];
    for (name, tamper, want) in cases {
        let mut t = snapshot.clone();
        tamper(&mut t);
        assert_eq!(
            verify_snapshot_root_signature(&t, &pk).err().as_ref(),
            Some(want),
            "{name}"
        );
        // The full verification refuses with the same error: it runs exactly
        // this check first.
        assert_eq!(
            AuthorizedSet::from_snapshot(&t, &pk, NOW, VerifierPolicy::AllowDevSoftware)
                .err()
                .as_ref(),
            Some(want),
            "{name}: from_snapshot"
        );
    }

    // Another root's key: the authority claim names this root, not that one.
    assert_eq!(
        verify_snapshot_root_signature(&snapshot, &other.root_public_sec1()).map(|p| p.epoch),
        Err(CertError::SnapshotAuthorityMismatch)
    );
}

/// One more certificate at the end of a snapshot's payload, cut short: its tag 1
/// claims five bytes, and one is there. The payload's own fields can still be told
/// apart, but the payload does not decode.
const CUT_CERT: &[u8] = &[0x22, 0x03, 0x0a, 0x05, 0x78];

/// The order of the check: version, authority, signature, and the whole payload
/// last.
#[test]
fn a_snapshot_is_decoded_whole_after_its_signature_table() {
    use proxenos_mesh_cert::SnapshotPayload;
    let (root, other) = (RawRoot::generate(), RawRoot::generate());
    let pk = root.public_sec1();
    let old = SNAPSHOT_FORMAT_VERSION - 1;
    // Version, whose authority claim, a cut certificate at the end, signed by the root.
    type Case = (u32, bool, bool, bool, Result<u64, CertError>);
    let cases: &[Case] = &[
        (SNAPSHOT_FORMAT_VERSION, true, false, true, Ok(5)),
        (
            SNAPSHOT_FORMAT_VERSION,
            true,
            true,
            true,
            Err(CertError::BadPayload),
        ),
        (
            SNAPSHOT_FORMAT_VERSION,
            true,
            true,
            false,
            Err(CertError::BadSignature),
        ),
        (
            SNAPSHOT_FORMAT_VERSION,
            false,
            true,
            false,
            Err(CertError::SnapshotAuthorityMismatch),
        ),
        (
            old,
            false,
            true,
            false,
            Err(CertError::UnsupportedSnapshotFormatVersion),
        ),
    ];
    for (format_version, own, cut, signed, want) in cases {
        let mut payload = SnapshotPayload {
            format_version: *format_version,
            epoch: 5,
            authority_key_sec1: if *own {
                pk.clone()
            } else {
                other.public_sec1()
            },
            certs: vec![],
            revocation: None,
            relays: vec![],
        }
        .encode_to_vec();
        if *cut {
            payload.extend_from_slice(CUT_CERT);
        }
        let key = if *signed { &root } else { &other };
        let sig: Signature = key
            .signing
            .sign(&labeled(SNAPSHOT_DOMAIN_LABEL_V3, &payload));
        let snapshot = SignedSnapshot {
            payload,
            root_sig: sig.to_bytes().to_vec(),
        };
        let case = format!("version {format_version}, own {own}, cut {cut}, signed {signed}");
        assert_eq!(
            &verify_snapshot_root_signature(&snapshot, &pk).map(|p| p.epoch),
            want,
            "{case}"
        );
        assert_eq!(
            AuthorizedSet::from_snapshot(&snapshot, &pk, NOW, VerifierPolicy::AllowDevSoftware)
                .err()
                .as_ref(),
            want.as_ref().err(),
            "{case}: from_snapshot"
        );
    }
}

// =============================================================================
// The relay-entry input rule (release-readiness rr-relay-host-profile-2,
// rr-relay-host-length-2, rr-relay-host-hyphen-2, rr-relay-suggestion-2,
// rr-relay-inputs-names-1, rr-relay-set-rule-2 and rr-relay-inputs-norm-1):
// one rule for a relay's name, address and region at mint, through both
// builders.
// =============================================================================

/// Every relay entry installed in a snapshot today (the fleet's `fsn1` and the
/// beta test mesh's `usw1-1`, read from the installed bytes; `hel1` and the
/// `eu-central` region from the repo's ceremony records), plus the other
/// spellings the rule must keep accepting.
const ACCEPTED_RELAYS: &[(&str, &str, &str)] = &[
    ("fsn1", "https://fsn1.relay.proxenos.systems", "eu-fsn1"),
    ("fsn1", "https://fsn1.relay.proxenos.systems", "eu-central"),
    ("fsn1", "https://fsn1.relay.proxenos.systems", ""),
    ("hel1", "https://hel1.relay.proxenos.systems", "eu-hel1"),
    ("hel1", "https://hel1.relay.proxenos.systems", ""),
    (
        "usw1-1",
        "https://usw1-1.relay.beta.proxenos.systems",
        "us-west",
    ),
    // The serializer's own spelling of a bare host.
    ("fsn1", "https://fsn1.relay.proxenos.systems/", "eu-fsn1"),
    ("r", "https://r.example.com:8443", ""),
    ("r", "https://r.example.com/relay", ""),
    // A punycode host IS its canonical form; only its Unicode spelling refuses.
    ("r", "https://fsn1.relay.xn--prxenos-bjg.systems", ""),
    ("r", "https://127.0.0.1", ""),
];

const FSN1: &str = "https://fsn1.relay.proxenos.systems";

/// `(case, the field refused, name, url, region, the canonical spelling the
/// refusal must name)`.
type RefusedRelay = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
);

const REFUSED_RELAYS: &[RefusedRelay] = &[
    // Addresses that mint accepted before this rule (measured).
    (
        "cyrillic o in host",
        "url",
        "fsn1",
        "https://fsn1.relay.pr\u{43e}xenos.systems",
        "",
        Some("https://fsn1.relay.xn--prxenos-bjg.systems"),
    ),
    (
        "zwsp in host",
        "url",
        "fsn1",
        "https://fsn1.relay.prox\u{200b}enos.systems",
        "",
        Some(FSN1),
    ),
    (
        "soft hyphen in host",
        "url",
        "fsn1",
        "https://fsn1.relay.prox\u{ad}enos.systems",
        "",
        Some(FSN1),
    ),
    (
        "tab in host",
        "url",
        "fsn1",
        "https://fsn1.relay.prox\tenos.systems",
        "",
        Some(FSN1),
    ),
    (
        "zwsp in path",
        "url",
        "fsn1",
        "https://fsn1.relay.proxenos.systems/a\u{200b}b",
        "",
        Some("https://fsn1.relay.proxenos.systems/a%E2%80%8Bb"),
    ),
    (
        "cyrillic in path",
        "url",
        "fsn1",
        "https://fsn1.relay.proxenos.systems/\u{43e}",
        "",
        Some("https://fsn1.relay.proxenos.systems/%D0%BE"),
    ),
    (
        "fullwidth letter",
        "url",
        "fsn1",
        "https://\u{ff46}sn1.relay.proxenos.systems",
        "",
        Some(FSN1),
    ),
    (
        "percent-encoded host",
        "url",
        "fsn1",
        "https://fsn1.relay.prox%65nos.systems",
        "",
        Some(FSN1),
    ),
    (
        "uppercase host",
        "url",
        "fsn1",
        "https://FSN1.relay.proxenos.systems",
        "",
        Some(FSN1),
    ),
    (
        "uppercase scheme",
        "url",
        "fsn1",
        "HTTPS://fsn1.relay.proxenos.systems",
        "",
        Some(FSN1),
    ),
    (
        "default port",
        "url",
        "fsn1",
        "https://fsn1.relay.proxenos.systems:443",
        "",
        Some(FSN1),
    ),
    (
        "hex ipv4",
        "url",
        "r",
        "https://0x7f.0.0.1",
        "",
        Some("https://127.0.0.1"),
    ),
    (
        "backslashes",
        "url",
        "fsn1",
        "https:\\\\fsn1.relay.proxenos.systems",
        "",
        Some(FSN1),
    ),
    (
        "leading space",
        "url",
        "fsn1",
        " https://fsn1.relay.proxenos.systems",
        "",
        Some(FSN1),
    ),
    // Hosts that are not a DNS name or an IPv4 address: refused before the
    // spelling, so no suggestion (the quote one was the copied fix that named
    // another host).
    ("ipv6 host", "url", "r", "https://[::1]", "", None),
    (
        "quote in host",
        "url",
        "r",
        "https://ho\"st.example",
        "",
        None,
    ),
    (
        "quote in host, uppercase scheme",
        "url",
        "r",
        "HTTPS://ho\"st.example/",
        "",
        None,
    ),
    (
        "underscore in host",
        "url",
        "r",
        "https://r_1.example.com",
        "",
        None,
    ),
    (
        "bang in host",
        "url",
        "r",
        "https://r!1.example.com",
        "",
        None,
    ),
    // Addresses the rider already refused: still refused, no suggestion.
    (
        "rtl override in host",
        "url",
        "fsn1",
        "https://fsn1.relay.\u{202e}smetsys.sonexorp",
        "",
        None,
    ),
    (
        "nbsp in host",
        "url",
        "fsn1",
        "https://fsn1.relay.prox\u{a0}enos.systems",
        "",
        None,
    ),
    (
        "trailing dot",
        "url",
        "fsn1",
        "https://fsn1.relay.proxenos.systems.",
        "",
        None,
    ),
    (
        "http",
        "url",
        "fsn1",
        "http://fsn1.relay.proxenos.systems",
        "",
        None,
    ),
    // Names.
    ("cyrillic s in name", "name", "f\u{455}n1", FSN1, "", None),
    ("zwsp in name", "name", "fsn1\u{200b}", FSN1, "", None),
    ("uppercase name", "name", "FSN1", FSN1, "", None),
    ("space in name", "name", "fsn 1", FSN1, "", None),
    ("empty name", "name", "", FSN1, "", None),
    ("leading hyphen", "name", "-fsn1", FSN1, "", None),
    ("doubled hyphen", "name", "fsn--1", FSN1, "", None),
    // Regions (empty is unspecified and accepted above).
    (
        "non-breaking hyphen in region",
        "region",
        "fsn1",
        FSN1,
        "eu\u{2011}fsn1",
        None,
    ),
    ("uppercase region", "region", "fsn1", FSN1, "Eu-fsn1", None),
    ("whitespace region", "region", "fsn1", FSN1, " ", None),
    ("underscore region", "region", "fsn1", FSN1, "eu_fsn1", None),
];

fn relay(name: &str, url: &str, region: &str) -> RelayEntry {
    RelayEntry {
        name: name.to_string(),
        url: url.to_string(),
        roles: 0,
        region: region.to_string(),
    }
}

/// A refusal reports in printable ASCII, so no look-alike or invisible
/// character reaches the screen that reports it; and for these rows, each of
/// which holds such a character or differs in case or port, it does not repeat
/// the refused field's own text either.
fn assert_refusal_text_is_clean(case: &str, msg: &str, refused: &str) {
    assert!(
        msg.bytes().all(|b| (0x20..=0x7e).contains(&b)),
        "{case}: refusal text is not printable ASCII: {msg:?}"
    );
    if !refused.trim().is_empty() {
        assert!(
            !msg.contains(refused),
            "{case}: refusal echoes the input: {msg:?}"
        );
    }
}

#[test]
fn the_relay_input_rule_accepts_every_installed_relay_through_both_builders() {
    let root = MeshRoot::generate();
    for &(name, url, region) in ACCEPTED_RELAYS {
        assert_eq!(
            relay_entry_input_error(name, url, region),
            None,
            "{name} {url} {region}"
        );
        let relays = [relay(name, url, region)];
        let snapshot = root
            .sign_snapshot_with_relays(1, &[], &[], &relays)
            .unwrap();
        external_snapshot_signing_bytes(1, &[], None, &relays, &root.root_public_sec1()).unwrap();
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::Production,
        )
        .unwrap();
        let [kept] = set.relays() else {
            panic!("{url}: expected the one entry back, got {:?}", set.relays())
        };
        // Signed and returned as the exact string the approver read.
        assert_eq!(
            (kept.name.as_str(), kept.url.as_str(), kept.region.as_str()),
            (name, url, region)
        );
    }
}

#[test]
fn the_relay_input_rule_refuses_at_both_builders_naming_the_fix_without_echoing_the_input() {
    let root = MeshRoot::generate();
    for &(case, field, name, url, region, suggestion) in REFUSED_RELAYS {
        let msg = relay_entry_input_error(name, url, region)
            .unwrap_or_else(|| panic!("{case}: the input rule accepted it"));
        let refused = match field {
            "name" => name,
            "region" => region,
            _ => url,
        };
        assert_refusal_text_is_clean(case, &msg, refused);
        assert!(
            msg.starts_with(field),
            "{case}: refusal names the wrong field: {msg:?}"
        );
        match suggestion {
            Some(fix) => {
                assert!(
                    msg.contains(&format!("{fix:?}")),
                    "{case}: the fix is not named: {msg:?}"
                );
                // One correction ends the loop.
                assert_eq!(
                    relay_entry_input_error(name, fix, region),
                    None,
                    "{case}: {fix}"
                );
            }
            None => assert!(
                !msg.contains("use \""),
                "{case}: unexpected suggestion: {msg:?}"
            ),
        }
        let relays = [relay(name, url, region)];
        for got in [
            root.sign_snapshot_with_relays(1, &[], &[], &relays)
                .map(|_| ()),
            external_snapshot_signing_bytes(1, &[], None, &relays, &root.root_public_sec1())
                .map(|_| ()),
        ] {
            let Err(CertError::InvalidRelayEntry(mint_msg)) = got else {
                panic!("{case}: mint did not refuse with InvalidRelayEntry: {got:?}")
            };
            assert_eq!(mint_msg, format!("relay entry 1: {msg}"), "{case}");
            assert_refusal_text_is_clean(case, &mint_msg, refused);
        }
    }
}

/// Mint names the refused entry by its own position, not the last one: the
/// refused entry comes FIRST, ahead of an installed relay.
#[test]
fn mint_names_a_refused_entry_by_its_own_position() {
    let root = MeshRoot::generate();
    let relays = [
        relay("fsn1", "https://fsn1.relay.pr\u{43e}xenos.systems", ""),
        relay("hel1", "https://hel1.relay.proxenos.systems", "eu-hel1"),
    ];
    let want = "relay entry 1: url is not in its canonical spelling; \
                use \"https://fsn1.relay.xn--prxenos-bjg.systems\"";
    for got in [
        root.sign_snapshot_with_relays(1, &[], &[], &relays)
            .map(|_| ()),
        external_snapshot_signing_bytes(1, &[], None, &relays, &root.root_public_sec1())
            .map(|_| ()),
    ] {
        let Err(CertError::InvalidRelayEntry(msg)) = got else {
            panic!("mint did not refuse with InvalidRelayEntry: {got:?}")
        };
        assert_eq!(msg, want);
    }
}

const NOT_A_DNS_NAME_OR_IPV4: &str = "url: host is not a DNS name (lowercase letters, digits and \
                                      hyphens in dot-separated labels, none starting or ending \
                                      with a hyphen, at most 63 characters a label and 253 in \
                                      all) or an IPv4 address";

/// A host outside the profile is refused with the one host reason, by position,
/// at both builders; a host inside it passes (an `xn--` label, an IPv4 address).
#[test]
fn the_host_profile_admits_only_a_dns_name_or_an_ipv4_address() {
    let root = MeshRoot::generate();
    for url in [
        "https://[::1]",
        "https://ho\"st.example",
        "HTTPS://ho\"st.example/",
        "https://r_1.example.com",
        "https://r!1.example.com",
        "https://r~1.example.com",
    ] {
        assert_eq!(
            relay_entry_input_error("r", url, "").as_deref(),
            Some(NOT_A_DNS_NAME_OR_IPV4),
            "{url}"
        );
        let relays = [
            relay("hel1", "https://hel1.relay.proxenos.systems", ""),
            relay("r", url, ""),
        ];
        for got in [
            root.sign_snapshot_with_relays(1, &[], &[], &relays)
                .map(|_| ()),
            external_snapshot_signing_bytes(1, &[], None, &relays, &root.root_public_sec1())
                .map(|_| ()),
        ] {
            let Err(CertError::InvalidRelayEntry(msg)) = got else {
                panic!("{url}: mint did not refuse with InvalidRelayEntry: {got:?}")
            };
            assert_eq!(
                msg,
                format!("relay entry 2: {NOT_A_DNS_NAME_OR_IPV4}"),
                "{url}"
            );
        }
    }
    for url in [
        "https://xn--prxenos-bjg.systems",
        "https://127.0.0.1",
        "https://r-1.example.com",
    ] {
        assert_eq!(relay_entry_input_error("r", url, ""), None, "{url}");
    }
}

/// DNS's limits and hyphen placement, at their boundaries: a label of 63 bytes
/// and a name of 253 pass, one more byte is refused, and so is a label that
/// starts or ends with a hyphen; refused with the one host reason, by
/// position, at both builders.
#[test]
fn the_host_profile_holds_dns_lengths_and_hyphen_placement() {
    let root = MeshRoot::generate();
    let label = |n: usize| "a".repeat(n);
    // Four labels and three dots: 63 * 3 + 3 + the last label's length.
    let name = |last: usize| format!("{}.{}.{}.{}", label(63), label(63), label(63), label(last));
    assert_eq!(name(61).len(), 253);
    let refused = [
        format!("https://{}.example", label(64)),
        format!("https://{}", name(62)),
        "https://-a.example".to_string(),
        "https://a-.example".to_string(),
        "https://a.-.example".to_string(),
        "https://r.example-".to_string(),
    ];
    for url in &refused {
        assert_eq!(
            relay_entry_input_error("r", url, "").as_deref(),
            Some(NOT_A_DNS_NAME_OR_IPV4),
            "{url}"
        );
        let relays = [
            relay("hel1", "https://hel1.relay.proxenos.systems", ""),
            relay("r", url, ""),
        ];
        for got in [
            root.sign_snapshot_with_relays(1, &[], &[], &relays)
                .map(|_| ()),
            external_snapshot_signing_bytes(1, &[], None, &relays, &root.root_public_sec1())
                .map(|_| ()),
        ] {
            let Err(CertError::InvalidRelayEntry(msg)) = got else {
                panic!("{url}: mint did not refuse with InvalidRelayEntry: {got:?}")
            };
            assert_eq!(
                msg,
                format!("relay entry 2: {NOT_A_DNS_NAME_OR_IPV4}"),
                "{url}"
            );
        }
    }
    for url in [
        format!("https://{}.example", label(63)),
        format!("https://{}", name(61)),
        "https://a-b.example".to_string(),
        "https://a--b.example".to_string(),
    ] {
        assert_eq!(relay_entry_input_error("r", &url, ""), None, "{url}");
        let relays = [relay("r", &url, "")];
        assert!(
            root.sign_snapshot_with_relays(1, &[], &[], &relays).is_ok(),
            "{url}"
        );
    }
}

/// The set rule: a duplicate is refused by its own position and the position
/// it repeats, never its text; uniqueness counts only entries the input rule
/// accepted; every refusal comes back, in entry order.
#[test]
fn the_set_rule_names_a_duplicate_by_its_position_and_the_one_it_repeats() {
    /// `(the set's (name, url) entries, the refusals the rule returns)`.
    type SetCase = (
        &'static [(&'static str, &'static str)],
        &'static [(usize, &'static str)],
    );
    let cases: &[SetCase] = &[
        (
            &[
                ("west", "https://a.example.com"),
                ("east", "https://b.example.com"),
                ("west", "https://c.example.com"),
            ],
            &[(3, "name repeats relay entry 1")],
        ),
        (
            &[
                ("west", "https://a.example.com"),
                ("east", "https://b.example.com"),
                ("north", "https://a.example.com/"),
            ],
            &[(3, "url repeats relay entry 1 after parse")],
        ),
        (
            &[
                ("west", "https://a.example.com"),
                ("west", "https://a.example.com"),
            ],
            &[
                (2, "name repeats relay entry 1"),
                (2, "url repeats relay entry 1 after parse"),
            ],
        ),
        // A refused entry claims no name: the second `west` is the first one
        // the rule accepted.
        (
            &[
                ("west", "https://r_1.example.com"),
                ("west", "https://a.example.com"),
            ],
            &[(1, NOT_A_DNS_NAME_OR_IPV4)],
        ),
        // Distinct after parse, though Foundation's decoded path keyed them
        // equal on the phone before.
        (
            &[
                ("one", "https://r.example.com/a"),
                ("two", "https://r.example.com/%61"),
            ],
            &[],
        ),
    ];
    let root = MeshRoot::generate();
    for (entries, want) in cases {
        let relays: Vec<RelayEntry> = entries.iter().map(|&(n, u)| relay(n, u, "")).collect();
        let got = relay_set_input_errors(&relays);
        let want: Vec<(usize, String)> = want.iter().map(|&(p, r)| (p, r.to_string())).collect();
        assert_eq!(got, want, "{entries:?}");
        let minted = root
            .sign_snapshot_with_relays(1, &[], &[], &relays)
            .map(|_| ());
        match want.first() {
            None => assert!(minted.is_ok(), "{entries:?}: {minted:?}"),
            Some((position, reason)) => assert_eq!(
                minted,
                Err(CertError::InvalidRelayEntry(format!(
                    "relay entry {position}: {reason}"
                ))),
                "{entries:?}"
            ),
        }
    }
}

/// A voucher token whose encoding is exactly `bytes` long: a small voucher
/// plus one unknown length-delimited field (tag 15), which prost skips, so
/// the token decodes at any length unless something refuses it first.
fn voucher_token_of_encoded_len(bytes: usize) -> String {
    let mut buf = RelayVoucher {
        payload: vec![0x01; 8],
        signature: vec![0x02; 64],
    }
    .encode_to_vec();
    buf.push((15 << 3) | 2);
    let fixed = buf.len();
    let mut filler = bytes - fixed;
    while fixed + prost::encoding::encoded_len_varint(filler as u64) + filler > bytes {
        filler -= 1;
    }
    prost::encoding::encode_varint(filler as u64, &mut buf);
    buf.resize(buf.len() + filler, 0x00);
    assert_eq!(buf.len(), bytes, "the padded voucher's encoded length");
    {
        use base64::Engine as _;
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
    }
}

/// The voucher token cap (owed release-readiness/t8/06), the table twin of
/// `format_freeze_proptest.rs`'s `a_voucher_token_decodes_iff_it_is_within_the_cap`.
/// The cap's headroom: the widest voucher a pinned issuer signs (every
/// field at its widest encoding) is 171 bytes, 228 characters.
#[test]
fn voucher_token_cap_derivation() {
    let widest = RelayVoucher {
        payload: RelayVoucherPayload {
            format_version: VOUCHER_FORMAT_VERSION,
            root_pub_sec1: vec![0x04; 65],
            tier: VOUCHER_TIER_BASIC,
            issued_at_unix: u64::MAX - 1,
            expires_at_unix: u64::MAX,
            issuer_key_id: vec![0xAA; 8],
        }
        .encode_to_vec(),
        signature: vec![0xBB; 64],
    };
    assert_eq!(widest.encode_to_vec().len(), 171, "the widest voucher");
    let token = encode_token(&widest);
    assert_eq!(token.len(), 228, "its token, in base64url characters");
    assert_eq!(decode_token(&token), Ok(widest));
    assert!(token.len() <= VOUCHER_TOKEN_MAX_LEN);
}

/// The cap is checked before the decode. 3072 bytes encode to exactly the
/// cap and decode; 3073 bytes encode to 4098 characters (4097 is not a
/// valid unpadded base64 length, so it would be refused with no cap), a
/// token that decodes without the cap and is refused with it.
#[test]
fn a_voucher_token_at_the_cap_decodes_and_one_past_it_is_refused() {
    let at = voucher_token_of_encoded_len(3072);
    assert_eq!(at.len(), VOUCHER_TOKEN_MAX_LEN);
    assert!(decode_token(&at).is_ok(), "a token at the cap decodes");
    let over = voucher_token_of_encoded_len(3073);
    assert_eq!(over.len(), VOUCHER_TOKEN_MAX_LEN + 2);
    assert_eq!(decode_token(&over), Err(VoucherError::Malformed));
}
