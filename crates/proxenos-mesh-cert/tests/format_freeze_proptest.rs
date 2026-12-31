// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property tests for the format-freeze guards (byzantion/1.2, continued at
//! v2 by byzantion/5.1 — ADR 0019 — and at v3 by gortyn/1.1 — ADR 0030):
//!
//! 1. **Snapshot tampering** (freeze item ⑤): arbitrary byte mutations of a
//!    [`SignedSnapshot`] never verify into a *different* membership set —
//!    every outcome is a hard `Err` or a semantically identical set.
//! 2. **Provenance closed enum** (freeze item ⑥): every `u32` outside the
//!    known custody classes is rejected under BOTH verifier policies.
//! 3. **External-mint format identity** (byzantion/1.5, H6's byte claim
//!    generalized): over ARBITRARY payload fields, the external(`se`) and
//!    `mint`(`dev_software`) payload bytes differ at exactly the tag-12
//!    provenance varint (compared after stripping the domain label the
//!    signing bytes carry).
//! 4. **The v2 additions** (byzantion/5.1): arbitrary relay sets roundtrip
//!    in order under the tag-6 encoding with the role bit force-stamped, and
//!    every non-current version is refused BY NAME under both artifact types
//!    (v2 itself entered that refused space at gortyn/1.1).
//! 5. **The v3 grammar** (gortyn/1.1, ADR 0030): every non-canonical
//!    `device_uuid` string refuses at mint, at the external mint, and at
//!    verify over raw root-signed bytes; every canonical one mints and
//!    verifies.
//!
//! 6. **The signature-only check** (join-ceremony R2b): no tampered snapshot
//!    passes the root's signature alone, and the full verification refuses
//!    with exactly that check's error whenever it fails.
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
use proxenos_mesh_cert::relay_entry_input_error;
use proxenos_mesh_cert::{
    AuthorizedSet, CERT_DOMAIN_LABEL_V3, CONNECT_TOKEN_MAX_LEN, CapabilityEnvelope,
    CapabilityEnvelopePayload, CapabilityKey, CertError, CertPayload, ConnectTokenError,
    DeviceCert, ENVELOPE_FORWARD_SKEW_SECS, ENVELOPE_MAX_VALIDITY_SECS, ExternalKeyCustody,
    FORMAT_VERSION, KEY_PROVENANCE_DEV_SOFTWARE, KEY_PROVENANCE_SE, KEY_PROVENANCE_STRONGBOX,
    MEMBER_CERT_CLOCK_SKEW_SECS, MEMBER_CERT_MAX_REMAINING_LIFE_SECS, MeshRoot,
    RELAY_REGISTRATION_NONCE_LEN, RELAY_ROLE_RELAY, RelayEntry, RelayRegistrationAction,
    RelayVoucher, RelayVoucherPayload, SNAPSHOT_DOMAIN_LABEL_V3, SNAPSHOT_FORMAT_VERSION,
    SignedSnapshot, SnapshotPayload, TRANSPORT_KEY_ED25519_IROH, VOUCHER_DOMAIN_LABEL,
    VOUCHER_FORMAT_VERSION, VOUCHER_FORWARD_SKEW_SECS, VOUCHER_MAX_VALIDITY_SECS,
    VOUCHER_TIER_BASIC, VOUCHER_TIER_PREMIUM, VOUCHER_TOKEN_MAX_LEN, VerifierPolicy, VoucherError,
    VoucherIssuerKey, decode_connect_token, decode_token, encode_connect_token,
    external_cert_signing_bytes, is_canonical_device_uuid, issuer_key_id_of, mint_envelope,
    mint_voucher, relay_registration_signing_bytes, verify_basic_voucher, verify_cert,
    verify_envelope, verify_snapshot_root_signature, verify_voucher,
};

/// A canonical device-UUID strategy (the v3 grammar of ADR 0030).
const CANONICAL_DEVICE_UUID: &str = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";

/// The exact signed message — `label || payload` (the crate's private
/// helper, mirrored for the raw signers external tests must build).
fn labeled(label: &[u8], payload_bytes: &[u8]) -> Vec<u8> {
    let mut msg = label.to_vec();
    msg.extend_from_slice(payload_bytes);
    msg
}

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
            root.mint(member_payload(
                MEMBER_A,
                "00000000-0000-4000-8000-0000000000aa",
            ))
            .unwrap(),
            root.mint(member_payload(
                MEMBER_B,
                "00000000-0000-4000-8000-0000000000ab",
            ))
            .unwrap(),
        ];
        let snapshot = root
            .sign_snapshot(EPOCH, &certs, &["00000000-0000-4000-8000-0000000000f2"])
            .expect("sign snapshot");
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

    fn sign_snapshot_payload(&self, payload: &SnapshotPayload) -> SignedSnapshot {
        let bytes = payload.encode_to_vec();
        let sig: Signature = self
            .signing
            .sign(&labeled(SNAPSHOT_DOMAIN_LABEL_V3, &bytes));
        SignedSnapshot {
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
            ..member_payload([42u8; 32], "00000000-0000-4000-8000-0000000000f0")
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
        device in CANONICAL_DEVICE_UUID,
        user in "[ -~]{0,16}",
        role in "[ -~]{0,16}",
        routes in prop::collection::vec("[ -~]{0,20}", 0..3),
        not_before in any::<u64>(),
        not_after in any::<u64>(),
        capability_seed in proptest::option::of(any::<[u8; 32]>()),
    ) {
        let root = MeshRoot::generate();
        // The slot-shape refusals (unified, weak) are their own deterministic
        // tests; keep this property on the accepting path. That means DERIVING
        // a key from the generated seed rather than using the raw bytes as one:
        // an arbitrary 32-byte value is almost never a prime-order point, and
        // perturbing a real key's bytes destroys exactly the property that makes
        // it a key.
        let capability = capability_seed
            .map(|s| CapabilityKey::from_seed(&s).public_bytes().to_vec())
            .unwrap_or_default();
        // A derived public key colliding with the generated endpoint is a
        // 2^-256 event, so this never actually rejects a case.
        prop_assume!(capability != endpoint.to_vec());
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
        let signing_bytes = external_cert_signing_bytes(
            fields,
            ExternalKeyCustody::SecureEnclave,
            &root.root_public_sec1(),
        )
        .unwrap();
        // The signing bytes are LABEL || payload (byzantion/5.1); the format
        // identity is a property of the payload underneath.
        let external = signing_bytes.strip_prefix(CERT_DOMAIN_LABEL_V3).unwrap();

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

// =============================================================================
// 4. The v2 additions (byzantion/5.1, ADR 0019), carried at v3: the tag-6
//    relay encoding and the strict version gate.
// =============================================================================

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn relay_sets_roundtrip_in_order_under_the_v3_encoding(
        // Names, addresses and regions inside the relay input rule (the
        // grant-id grammar; the canonical spelling), which mint enforces.
        entries in prop::collection::vec(
            ("[a-z0-9]{1,8}", "([a-z0-9]{1,6}(-[a-z0-9]{1,6}){0,2})?"),
            0..5,
        ),
    ) {
        let root = MeshRoot::generate();
        let relays: Vec<RelayEntry> = entries
            .iter()
            .enumerate()
            .map(|(i, (suffix, region))| RelayEntry {
                name: format!("r{i}-{suffix}"),
                url: format!("https://r{i}-{suffix}.relay.example.com"),
                roles: 0, // force-stamped by the builder
                region: region.clone(),
            })
            .collect();
        let snapshot = root
            .sign_snapshot_with_relays(EPOCH, &[], &[], &relays)
            .unwrap();

        // The tag-6 byte pin: the decoded payload preserves input order and
        // re-encoding reproduces the signed bytes exactly (tags 1–5, then
        // repeated tag 6 in order — prost's deterministic tag-order layout).
        let payload = SnapshotPayload::decode(snapshot.payload.as_slice()).unwrap();
        prop_assert_eq!(payload.encode_to_vec(), snapshot.payload.clone());
        let decoded_names: Vec<&str> = payload.relays.iter().map(|r| r.name.as_str()).collect();
        let input_names: Vec<&str> = relays.iter().map(|r| r.name.as_str()).collect();
        prop_assert_eq!(decoded_names, input_names);

        // The verified ceiling preserves order/fields, with the role bit
        // granted by the builder, never the caller.
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        prop_assert_eq!(set.relays().len(), relays.len());
        for (got, want) in set.relays().iter().zip(&relays) {
            prop_assert_eq!(&got.name, &want.name);
            prop_assert_eq!(&got.url, &want.url);
            prop_assert_eq!(&got.region, &want.region);
            prop_assert_eq!(got.roles, RELAY_ROLE_RELAY);
        }
    }

    /// Verify keeps the meaning an entry was signed with, whatever the input
    /// rule: entries signed before it (names and regions from all of
    /// printable ASCII; addresses that pass only the form rules, with case,
    /// a port and a path) roundtrip in order, byte for byte.
    #[test]
    fn already_signed_relay_sets_verify_in_order_outside_the_input_rule(
        entries in prop::collection::vec(
            (
                "[ -~]{0,8}",
                "[a-zA-Z0-9]{1,8}",
                prop::sample::select(vec!["", ":443", ":8443"]),
                prop::sample::select(vec!["", "/", "/a"]),
                "[ -~]{0,12}",
            ),
            0..5,
        ),
    ) {
        let root = RawRoot::generate();
        let relays: Vec<RelayEntry> = entries
            .iter()
            .enumerate()
            .map(|(i, (name, host, port, path, region))| RelayEntry {
                name: format!("r{i}-{name}"),
                url: format!("https://R{i}-{host}.relay.example.com{port}{path}"),
                roles: RELAY_ROLE_RELAY,
                region: region.clone(),
            })
            .collect();
        let snapshot = root.sign_snapshot_payload(&SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch: EPOCH,
            authority_key_sec1: root.public_sec1(),
            certs: vec![],
            revocation: None,
            relays: relays.clone(),
        });

        let payload = SnapshotPayload::decode(snapshot.payload.as_slice()).unwrap();
        prop_assert_eq!(payload.encode_to_vec(), snapshot.payload.clone());
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        prop_assert_eq!(set.relays(), relays.as_slice());
    }

    #[test]
    fn non_v3_versions_are_refused_by_name(
        version in any::<u32>().prop_filter(
            "not a supported version",
            |v| *v != FORMAT_VERSION && *v != SNAPSHOT_FORMAT_VERSION,
        ),
    ) {
        // Strict v3-only, refused BY NAME (never BadSignature): the version
        // gate runs before the signature check on both artifact types. v1 and
        // v2 are just two points of this space; the committed v1 and v2
        // golden vectors are its executable twins in the sibling table file.
        let root = RawRoot::generate();
        let payload = CertPayload {
            format_version: version,
            transport_key_kind: TRANSPORT_KEY_ED25519_IROH,
            key_provenance: KEY_PROVENANCE_SE,
            issuer_key_sec1: root.public_sec1(),
            ..member_payload([42u8; 32], "00000000-0000-4000-8000-0000000000f1")
        };
        let cert = root.sign_cert(&payload);
        prop_assert_eq!(
            verify_cert(&cert, &root.public_sec1(), NOW, VerifierPolicy::Production),
            Err(CertError::UnsupportedFormatVersion)
        );

        let snap_payload = SnapshotPayload {
            format_version: version,
            epoch: 1,
            authority_key_sec1: root.public_sec1(),
            certs: vec![],
            revocation: None,
            relays: vec![],
        };
        let snap = root.sign_snapshot_payload(&snap_payload);
        prop_assert_eq!(
            AuthorizedSet::from_snapshot(
                &snap,
                &root.public_sec1(),
                NOW,
                VerifierPolicy::Production
            )
            .err(),
            Some(CertError::UnsupportedSnapshotFormatVersion)
        );
    }
}

// =============================================================================
// 5. The v3 canonical device-UUID grammar (gortyn/1.1, ADR 0030): shape-only,
//    byte-exact, enforced at every mint site AND independently at verify.
// =============================================================================

/// Non-canonical device strings: arbitrary junk, plus near-canonical
/// mutations of a valid UUID (one byte replaced with `g` — legal nowhere in
/// the grammar — at an arbitrary position), so the boundary is exercised,
/// not just the far field.
fn non_canonical_device() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>().prop_filter("must not be canonical", |s| !is_canonical_device_uuid(s)),
        (CANONICAL_DEVICE_UUID, 0usize..36).prop_map(|(uuid, i)| {
            let mut bytes = uuid.into_bytes();
            bytes[i] = b'g';
            String::from_utf8(bytes).unwrap()
        }),
    ]
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn canonical_device_uuids_mint_and_verify(device in CANONICAL_DEVICE_UUID) {
        let root = MeshRoot::generate();
        let cert = root.mint(member_payload([42u8; 32], &device)).unwrap();
        let payload = verify_cert(
            &cert,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        prop_assert_eq!(payload.device_uuid, device);
    }

    #[test]
    fn non_canonical_device_uuids_refuse_at_both_mints_and_at_verify(
        device in non_canonical_device(),
    ) {
        let root = MeshRoot::generate();
        prop_assert_eq!(
            root.mint(member_payload([42u8; 32], &device)).err(),
            Some(CertError::NonCanonicalDeviceUuid)
        );
        prop_assert_eq!(
            external_cert_signing_bytes(
                member_payload([42u8; 32], &device),
                ExternalKeyCustody::SecureEnclave,
                &root.root_public_sec1(),
            )
            .err(),
            Some(CertError::NonCanonicalDeviceUuid)
        );
        // Verify holds independently of mint: raw root-signed bytes that
        // never passed a mint guard still refuse.
        let raw = RawRoot::generate();
        let payload = CertPayload {
            format_version: FORMAT_VERSION,
            transport_key_kind: TRANSPORT_KEY_ED25519_IROH,
            key_provenance: KEY_PROVENANCE_SE,
            issuer_key_sec1: raw.public_sec1(),
            ..member_payload([42u8; 32], &device)
        };
        let cert = raw.sign_cert(&payload);
        prop_assert_eq!(
            verify_cert(&cert, &raw.public_sec1(), NOW, VerifierPolicy::Production),
            Err(CertError::NonCanonicalDeviceUuid)
        );
    }
}

// =============================================================================
// 5. The capability envelope (byzantion/3.1): arbitrary byte perturbations of
//    a valid envelope never verify, and arbitrary well-shaped mints always
//    verify and round-trip — the envelope-format halves of the freeze
//    property. Deterministic clause-by-clause refusals live in the
//    `envelope` module's unit tests; the golden-vector byte pins in the
//    sibling table file.
// =============================================================================

struct EnvelopeFixture {
    set: AuthorizedSet,
    issuer_key: CapabilityKey,
    envelope: CapabilityEnvelope,
}

const ENV_ISSUER_ENDPOINT: [u8; 32] = [21u8; 32];
const ENV_AUDIENCE_ENDPOINT: [u8; 32] = [22u8; 32];

fn envelope_fixture() -> &'static EnvelopeFixture {
    static FIXTURE: std::sync::OnceLock<EnvelopeFixture> = std::sync::OnceLock::new();
    FIXTURE.get_or_init(|| {
        let root = MeshRoot::generate();
        let issuer_key = CapabilityKey::generate();
        let mut issuer_cert =
            member_payload(ENV_ISSUER_ENDPOINT, "00000000-0000-4000-8000-0000000000e1");
        issuer_cert.capability_pubkey = issuer_key.public_bytes().to_vec();
        let certs = vec![
            root.mint(issuer_cert).unwrap(),
            root.mint(member_payload(
                ENV_AUDIENCE_ENDPOINT,
                "00000000-0000-4000-8000-0000000000e2",
            ))
            .unwrap(),
        ];
        let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let envelope = mint_envelope(
            &issuer_key,
            CapabilityEnvelopePayload {
                format_version: 0, // stamped by mint
                grant_payload: b"fixture-grant-opaque".to_vec(),
                issuer_device_uuid: "00000000-0000-4000-8000-0000000000e1".to_string(),
                audience_device_uuid: "00000000-0000-4000-8000-0000000000e2".to_string(),
                issued_at_unix: NOW - 60,
                expires_at_unix: NOW - 60 + 3600,
                on_behalf_of_session: "fixture-session".to_string(),
            },
        )
        .unwrap();
        EnvelopeFixture {
            set,
            issuer_key,
            envelope,
        }
    })
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn envelope_byte_mutation_never_verifies(
        idx in any::<usize>(),
        xor in 1u8..=255,
        target_sig in any::<bool>(),
    ) {
        let f = envelope_fixture();
        // The untampered fixture verifies (the property's precondition).
        prop_assert!(
            verify_envelope(&f.envelope, &ENV_AUDIENCE_ENDPOINT, &f.set, NOW).is_ok()
        );
        let mut mutated = f.envelope.clone();
        let buf = if target_sig { &mut mutated.sig } else { &mut mutated.payload };
        let i = idx % buf.len();
        buf[i] ^= xor;
        prop_assert!(
            verify_envelope(&mutated, &ENV_AUDIENCE_ENDPOINT, &f.set, NOW).is_err(),
            "a perturbed envelope must never verify (idx {}, xor {:#x}, sig {})",
            i, xor, target_sig
        );
    }

    #[test]
    fn arbitrary_valid_mints_verify_and_round_trip(
        grant in prop::collection::vec(any::<u8>(), 1..64),
        session in "[ -~]{1,40}",
        // issued_at ∈ [NOW − 1000, NOW + skew]: never past the forward-skew
        // bound; window > 1000 keeps expires_at strictly beyond NOW.
        issued_backdate in 0u64..=1000 + ENVELOPE_FORWARD_SKEW_SECS,
        window in 1001u64..=ENVELOPE_MAX_VALIDITY_SECS,
    ) {
        let f = envelope_fixture();
        let issued = NOW + ENVELOPE_FORWARD_SKEW_SECS - issued_backdate;
        let envelope = mint_envelope(
            &f.issuer_key,
            CapabilityEnvelopePayload {
                format_version: 0, // stamped by mint
                grant_payload: grant.clone(),
                issuer_device_uuid: "00000000-0000-4000-8000-0000000000e1".to_string(),
                audience_device_uuid: "00000000-0000-4000-8000-0000000000e2".to_string(),
                issued_at_unix: issued,
                expires_at_unix: issued + window,
                on_behalf_of_session: session.clone(),
            },
        )
        .unwrap();
        let verified = verify_envelope(&envelope, &ENV_AUDIENCE_ENDPOINT, &f.set, NOW)
            .expect("a well-shaped mint inside the window must verify");
        prop_assert_eq!(verified.grant_payload(), grant.as_slice());
        prop_assert_eq!(verified.issuer_device_uuid(), "00000000-0000-4000-8000-0000000000e1");
        prop_assert_eq!(verified.on_behalf_of_session(), session.as_str());
    }
}

// =============================================================================
// 6. The relay-entitlement voucher (byzantion/10.1, ADR 0028): arbitrary byte
//    perturbations of a valid voucher never verify (the §10.1 "flip any byte ⇒
//    refuse" property — the voucher has no semantically-identical escape hatch
//    the snapshot has), and arbitrary well-shaped mints inside the window
//    always verify. Deterministic refusal-by-name and boundary cases live in
//    the `voucher` module's unit tests; the golden-vector byte pin in the
//    sibling table file.
// =============================================================================

struct VoucherFixture {
    issuer: VoucherIssuerKey,
    issuer_pub: Vec<u8>,
    voucher: RelayVoucher,
}

fn voucher_fixture() -> &'static VoucherFixture {
    static FIXTURE: std::sync::OnceLock<VoucherFixture> = std::sync::OnceLock::new();
    FIXTURE.get_or_init(|| {
        let issuer = VoucherIssuerKey::generate();
        let issuer_pub = issuer.public_sec1();
        let root_pub_sec1 = SigningKey::from_slice(&[0x5Au8; 32])
            .unwrap()
            .verifying_key()
            .to_sec1_bytes()
            .to_vec();
        let voucher = mint_voucher(
            &issuer,
            RelayVoucherPayload {
                format_version: 0, // stamped by mint
                root_pub_sec1,
                tier: VOUCHER_TIER_PREMIUM,
                issued_at_unix: NOW - 3600,
                expires_at_unix: NOW - 3600 + 7 * 24 * 3600,
                issuer_key_id: vec![], // stamped by mint
            },
        )
        .unwrap();
        VoucherFixture {
            issuer,
            issuer_pub,
            voucher,
        }
    })
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn voucher_byte_mutation_never_verifies(
        idx in any::<usize>(),
        xor in 1u8..=255,
        target_sig in any::<bool>(),
    ) {
        let f = voucher_fixture();
        // The untampered fixture verifies (the property's precondition).
        prop_assert!(
            verify_voucher(&f.voucher, &[f.issuer_pub.as_slice()], NOW).is_ok()
        );
        let mut mutated = f.voucher.clone();
        let buf = if target_sig { &mut mutated.signature } else { &mut mutated.payload };
        let i = idx % buf.len();
        buf[i] ^= xor;
        prop_assert!(
            verify_voucher(&mutated, &[f.issuer_pub.as_slice()], NOW).is_err(),
            "a perturbed voucher must never verify (idx {}, xor {:#x}, sig {})",
            i, xor, target_sig
        );
    }

    #[test]
    fn arbitrary_valid_voucher_mints_verify(
        // issued ∈ [NOW − 1000, NOW + skew]: never past the forward-skew bound;
        // window > 1000 keeps expires_at strictly beyond NOW.
        issued_backdate in 0u64..=1000 + VOUCHER_FORWARD_SKEW_SECS,
        window in 1001u64..=VOUCHER_MAX_VALIDITY_SECS,
        root_seed in any::<[u8; 32]>()
            .prop_filter("valid P-256 scalar", |s| SigningKey::from_slice(s).is_ok()),
    ) {
        let f = voucher_fixture();
        let issued = NOW + VOUCHER_FORWARD_SKEW_SECS - issued_backdate;
        let root_pub_sec1 = SigningKey::from_slice(&root_seed)
            .unwrap()
            .verifying_key()
            .to_sec1_bytes()
            .to_vec();
        let voucher = mint_voucher(
            &f.issuer,
            RelayVoucherPayload {
                format_version: 0, // stamped by mint
                root_pub_sec1: root_pub_sec1.clone(),
                tier: VOUCHER_TIER_PREMIUM,
                issued_at_unix: issued,
                expires_at_unix: issued + window,
                issuer_key_id: vec![], // stamped by mint
            },
        )
        .unwrap();
        let verified = verify_voucher(&voucher, &[f.issuer_pub.as_slice()], NOW)
            .expect("a well-shaped mint inside the window must verify");
        prop_assert_eq!(verified.root_pub_sec1(), root_pub_sec1.as_slice());
        prop_assert_eq!(verified.tier(), VOUCHER_TIER_PREMIUM);
    }
}

// =============================================================================
// 6b. The voucher tiers never cross (release-readiness T8.4; ADR 0028 binding
//     rules 13 and 14): over two issuer keys, every pinned set built from them,
//     either signer and an arbitrary `tier`, a voucher passes `verify_voucher`
//     only if its tier is PREMIUM and passes `verify_basic_voucher` only if it
//     is BASIC — never both, under any key pairing (the same key pinned on both
//     tiers included, where the tier is the only layer left). The positive half
//     keeps the property honest: an in-window voucher whose signer is pinned
//     passes exactly its own tier's verifier. Vouchers are signed raw, bypassing
//     the mint's tier check, so a tier no issuer should emit is under test too.
//     The table twin is `voucher_tiers_never_cross_table` in the sibling file.
// =============================================================================

fn voucher_tier() -> impl Strategy<Value = u32> {
    prop_oneof![
        Just(0u32),
        Just(VOUCHER_TIER_PREMIUM),
        Just(VOUCHER_TIER_BASIC),
        Just(3u32),
        Just(u32::MAX),
        any::<u32>(),
    ]
}

fn issuer_seed() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("valid P-256 scalar", |s| SigningKey::from_slice(s).is_ok())
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn voucher_tiers_never_cross(
        seed_a in issuer_seed(),
        seed_b in issuer_seed(),
        same_key in any::<bool>(),
        signer_is_b in any::<bool>(),
        // bit 0 pins key a, bit 1 pins key b
        pinned_mask in 0u8..4,
        tier in voucher_tier(),
    ) {
        let seed_b = if same_key { seed_a } else { seed_b };
        let key = |seed: &[u8; 32]| SigningKey::from_slice(seed).unwrap();
        let pub_of = |seed: &[u8; 32]| VoucherIssuerKey::from_seed(seed).unwrap().public_sec1();
        let (signer, signer_pub) = if signer_is_b {
            (key(&seed_b), pub_of(&seed_b))
        } else {
            (key(&seed_a), pub_of(&seed_a))
        };
        let mut pins = Vec::new();
        if pinned_mask & 1 != 0 {
            pins.push(pub_of(&seed_a));
        }
        if pinned_mask & 2 != 0 {
            pins.push(pub_of(&seed_b));
        }
        let pinned: Vec<&[u8]> = pins.iter().map(Vec::as_slice).collect();

        let payload = RelayVoucherPayload {
            format_version: VOUCHER_FORMAT_VERSION,
            root_pub_sec1: SigningKey::from_slice(&[0x5Au8; 32])
                .unwrap()
                .verifying_key()
                .to_sec1_bytes()
                .to_vec(),
            tier,
            issued_at_unix: NOW - 3600,
            expires_at_unix: NOW - 3600 + 7 * 24 * 3600,
            issuer_key_id: issuer_key_id_of(&signer_pub).to_vec(),
        }
        .encode_to_vec();
        let sig: Signature = signer.sign(&labeled(VOUCHER_DOMAIN_LABEL, &payload));
        let voucher = RelayVoucher { payload, signature: sig.to_bytes().to_vec() };

        let premium = verify_voucher(&voucher, &pinned, NOW).is_ok();
        let basic = verify_basic_voucher(&voucher, &pinned, NOW).is_ok();
        prop_assert!(!(premium && basic), "one voucher passed both tiers (tier {})", tier);
        prop_assert!(!premium || tier == VOUCHER_TIER_PREMIUM, "verify_voucher passed tier {}", tier);
        prop_assert!(!basic || tier == VOUCHER_TIER_BASIC, "verify_basic_voucher passed tier {}", tier);

        let signer_pinned = pins.contains(&signer_pub);
        prop_assert_eq!(premium, signer_pinned && tier == VOUCHER_TIER_PREMIUM);
        prop_assert_eq!(basic, signer_pinned && tier == VOUCHER_TIER_BASIC);
    }
}

// =============================================================================
// 6c. Relay-registration proofs never cross actions (release-readiness T8.4;
//     ADR 0028's approval surface): over an arbitrary root, nonce and pair of
//     DISTINCT actions, a root's signature for one action never verifies over
//     another action's signing bytes. The table twin is
//     `relay_registration_signatures_never_cross_actions_or_families`.
// =============================================================================

fn registration_action() -> impl Strategy<Value = RelayRegistrationAction> {
    prop_oneof![
        Just(RelayRegistrationAction::Register),
        Just(RelayRegistrationAction::Renew),
        Just(RelayRegistrationAction::Delete),
    ]
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn relay_registration_proofs_never_cross_actions(
        root_seed in issuer_seed(),
        nonce in any::<[u8; RELAY_REGISTRATION_NONCE_LEN]>(),
        (signed, other) in (registration_action(), registration_action())
            .prop_filter("distinct actions", |(a, b)| a != b),
    ) {
        use p256::ecdsa::signature::Verifier as _;
        let root = SigningKey::from_slice(&root_seed).unwrap();
        let root_pub = root.verifying_key().to_sec1_bytes().to_vec();
        let signed_bytes = relay_registration_signing_bytes(signed, &nonce, &root_pub).unwrap();
        let other_bytes = relay_registration_signing_bytes(other, &nonce, &root_pub).unwrap();
        let sig: Signature = root.sign(&signed_bytes);
        prop_assert!(root.verifying_key().verify(&signed_bytes, &sig).is_ok());
        prop_assert!(
            root.verifying_key().verify(&other_bytes, &sig).is_err(),
            "a {:?} proof verified as {:?}", signed, other
        );
    }
}

// =============================================================================
// 6d. The connect token (release-readiness T8.4): over arbitrary voucher and
//     cert contents, a token round-trips both artifacts byte-for-byte, a paid
//     relay's `decode_token` never reads it as a voucher, and any token over
//     the cap is refused for length before decode. The table twins are the
//     `connect_token` module's tests and the freeze table's composite vector.
// =============================================================================

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn connect_token_round_trips_and_never_reads_as_a_voucher(
        v_payload in proptest::collection::vec(any::<u8>(), 1..256),
        v_sig in proptest::collection::vec(any::<u8>(), 1..80),
        c_payload in proptest::collection::vec(any::<u8>(), 1..1024),
        c_sig in proptest::collection::vec(any::<u8>(), 1..80),
    ) {
        let voucher = RelayVoucher { payload: v_payload, signature: v_sig };
        let cert = DeviceCert { payload: c_payload, root_sig: c_sig };
        let token = encode_connect_token(&voucher, &cert).unwrap();
        prop_assert!(token.len() <= CONNECT_TOKEN_MAX_LEN);
        prop_assert_eq!(decode_connect_token(&token).unwrap(), (voucher, cert));
        prop_assert!(decode_token(&token).is_err(), "a connect token read as a voucher");
    }

    /// The paid relay's twin (`owed/release-readiness/t8/06`): a token that
    /// decodes at any length (a voucher padded with an unknown field, which
    /// prost skips) decodes iff it is within `VOUCHER_TOKEN_MAX_LEN`. Lengths
    /// run from well under the cap to well over it; the table twin is
    /// `format_freeze_table.rs`'s
    /// `a_voucher_token_at_the_cap_decodes_and_one_past_it_is_refused`.
    #[test]
    fn a_voucher_token_decodes_iff_it_is_within_the_cap(bytes in 100usize..6000) {
        let token = padded_voucher_token(bytes);
        if token.len() <= VOUCHER_TOKEN_MAX_LEN {
            prop_assert!(decode_token(&token).is_ok(), "{} characters", token.len());
        } else {
            prop_assert_eq!(decode_token(&token), Err(VoucherError::Malformed));
        }
    }

    #[test]
    fn an_over_cap_token_is_refused_for_length(extra in 1usize..4096, fill in any::<u8>()) {
        let c = char::from(b'A' + fill % 26);
        let token: String = std::iter::repeat_n(c, CONNECT_TOKEN_MAX_LEN + extra).collect();
        prop_assert_eq!(decode_connect_token(&token).unwrap_err(), ConnectTokenError::TooLong);
    }
}

/// A voucher token whose encoding is `bytes` long: a small voucher plus one
/// unknown length-delimited field (tag 15), so it decodes whatever its length
/// unless something refuses it first.
fn padded_voucher_token(bytes: usize) -> String {
    use base64::Engine as _;
    // A filler whose length crosses a varint boundary (127 to 128) can leave
    // the encoding one byte short; a payload one byte longer then lands it.
    for payload_len in [8, 9] {
        let mut buf = RelayVoucher {
            payload: vec![0x01; payload_len],
            signature: vec![0x02; 64],
        }
        .encode_to_vec();
        buf.push((15 << 3) | 2);
        let fixed = buf.len();
        let mut filler = bytes - fixed;
        while fixed + prost::encoding::encoded_len_varint(filler as u64) + filler > bytes {
            filler -= 1;
        }
        if fixed + prost::encoding::encoded_len_varint(filler as u64) + filler != bytes {
            continue;
        }
        prost::encoding::encode_varint(filler as u64, &mut buf);
        buf.resize(buf.len() + filler, 0x00);
        assert_eq!(buf.len(), bytes);
        return base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf);
    }
    unreachable!("no payload length gives an encoding of {bytes} bytes")
}

// =============================================================================
// The member-cert remaining-life ceiling (release-readiness T8.3) — the
// property twin of the freeze table's boundary rows. Over arbitrary
// `(now, not_after)`, biased toward the boundary and the u64 edges:
// `verify_cert` admits ⇔ `now ≤ not_after` and `not_after ≤ now + N1 + S`
// (the sum saturating to "no bound"); a refusal for the ceiling names it and
// carries its inputs; and a snapshot's heal predicate is true exactly when the
// dropped cert would pass the ceiling at that clock and has not expired.
// =============================================================================

const CEILING: u64 = MEMBER_CERT_MAX_REMAINING_LIFE_SECS + MEMBER_CERT_CLOCK_SKEW_SECS;

fn ceiling_clock() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0u64),
        Just(u64::MAX),
        (u64::MAX - 2 * CEILING)..=u64::MAX,
        (NOW - 2 * CEILING)..(NOW + 2 * CEILING),
        any::<u64>(),
    ]
}

/// `not_after` near `now + CEILING` (either side), near `now`, or arbitrary.
fn ceiling_case() -> impl Strategy<Value = (u64, u64)> {
    (ceiling_clock(), -3i64..=3i64, 0u8..3u8, any::<u64>()).prop_map(|(now, delta, shape, raw)| {
        let not_after = match shape {
            0 => now.saturating_add(CEILING).saturating_add_signed(delta),
            1 => now.saturating_add_signed(delta),
            _ => raw,
        };
        (now, not_after)
    })
}

fn ceiling_root() -> &'static MeshRoot {
    static ROOT: std::sync::OnceLock<MeshRoot> = std::sync::OnceLock::new();
    ROOT.get_or_init(MeshRoot::generate)
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn ceiling_admits_exactly_the_ruled_range((now, not_after) in ceiling_case()) {
        let root = ceiling_root();
        let mut p = member_payload(MEMBER_A, "00000000-0000-4000-8000-0000000000c9");
        p.not_after_unix = not_after;
        let cert = root.mint(p).unwrap();
        let got = verify_cert(&cert, &root.root_public_sec1(), now, VerifierPolicy::AllowDevSoftware)
            .map(|_| ());
        let within = now.checked_add(CEILING).is_none_or(|c| not_after <= c);
        let want = if not_after < now {
            Err(CertError::Expired)
        } else if !within {
            Err(CertError::RemainingLifeExceedsCeiling { not_after_unix: not_after, now_unix: now })
        } else {
            Ok(())
        };
        prop_assert_eq!(got, want);
    }

    #[test]
    fn heal_due_is_the_ceiling_at_that_clock(
        (now, not_after) in ceiling_case(),
        later in ceiling_clock(),
    ) {
        let root = ceiling_root();
        let mut p = member_payload(MEMBER_A, "00000000-0000-4000-8000-0000000000ca");
        p.not_after_unix = not_after;
        let cert = root.mint(p).unwrap();
        let snapshot = root.sign_snapshot(1, &[cert], &[]).unwrap();
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            now,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let ceiling_dropped =
            not_after >= now && now.checked_add(CEILING).is_some_and(|c| not_after > c);
        let passes_later =
            later <= not_after && later.checked_add(CEILING).is_none_or(|c| not_after <= c);
        prop_assert_eq!(set.ceiling_heal_due(later), ceiling_dropped && passes_later);
        prop_assert_eq!(set.contains(&MEMBER_A), not_after >= now && !ceiling_dropped);
    }
}

// =============================================================================
// 6. The signature-only check: nothing tampered passes it, and the full
//    verification agrees with it.
// =============================================================================

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn a_tampered_snapshot_never_passes_the_root_signature_alone(
        idx in any::<usize>(),
        xor in 1u8..=255,
        target_sig in any::<bool>(),
    ) {
        let f = fixture();
        prop_assert_eq!(
            verify_snapshot_root_signature(&f.snapshot, &f.root_pub).map(|p| p.epoch),
            Ok(EPOCH)
        );
        let mut mutated = f.snapshot.clone();
        let buf = if target_sig { &mut mutated.root_sig } else { &mut mutated.payload };
        let i = idx % buf.len();
        buf[i] ^= xor;
        let alone = verify_snapshot_root_signature(&mutated, &f.root_pub);
        prop_assert!(alone.is_err(), "a mutated snapshot passed the root's signature");
        let full = AuthorizedSet::from_snapshot(
            &mutated,
            &f.root_pub,
            NOW,
            VerifierPolicy::AllowDevSoftware,
        );
        prop_assert_eq!(full.err(), alone.err());
    }
}

fn raw_root() -> &'static RawRoot {
    static ROOT: std::sync::OnceLock<RawRoot> = std::sync::OnceLock::new();
    ROOT.get_or_init(RawRoot::generate)
}

/// One field of a snapshot's payload, on its own on the wire.
fn payload_field(pinned: Vec<u8>) -> impl Strategy<Value = Vec<u8>> {
    let empty = SnapshotPayload::default;
    prop_oneof![
        prop_oneof![Just(SNAPSHOT_FORMAT_VERSION), any::<u32>()].prop_map(move |format_version| {
            SnapshotPayload {
                format_version,
                ..empty()
            }
        }),
        any::<u64>().prop_map(move |epoch| SnapshotPayload { epoch, ..empty() }),
        prop_oneof![Just(pinned), prop::collection::vec(any::<u8>(), 0..70)].prop_map(
            move |authority_key_sec1| SnapshotPayload {
                authority_key_sec1,
                ..empty()
            }
        ),
        prop::collection::vec(any::<u8>(), 0..8).prop_map(move |payload| SnapshotPayload {
            certs: vec![DeviceCert {
                payload,
                root_sig: vec![]
            }],
            ..empty()
        }),
        "[a-z]{0,8}".prop_map(move |name| SnapshotPayload {
            relays: vec![RelayEntry {
                name,
                ..RelayEntry::default()
            }],
            ..empty()
        }),
    ]
    .prop_map(|field| field.encode_to_vec())
}

proptest! {
    #![proptest_config(cfg())]

    /// The version and the authority that are read ahead of the signature are those
    /// of the whole payload, in whatever order the fields come and also if one comes
    /// twice.
    #[test]
    fn a_snapshots_version_and_authority_are_those_of_its_whole_payload(
        fields in prop::collection::vec(payload_field(raw_root().public_sec1()), 0..8),
    ) {
        let raw = raw_root();
        let payload = fields.concat();
        let whole = SnapshotPayload::decode(payload.as_slice()).unwrap();
        let sig: Signature = raw.signing.sign(&labeled(SNAPSHOT_DOMAIN_LABEL_V3, &payload));
        let snapshot = SignedSnapshot { payload, root_sig: sig.to_bytes().to_vec() };
        let want = if whole.format_version != SNAPSHOT_FORMAT_VERSION {
            Err(CertError::UnsupportedSnapshotFormatVersion)
        } else if whole.authority_key_sec1 != raw.public_sec1() {
            Err(CertError::SnapshotAuthorityMismatch)
        } else {
            Ok(whole)
        };
        prop_assert_eq!(verify_snapshot_root_signature(&snapshot, &raw.public_sec1()), want);
    }
}

// =============================================================================
// The relay-entry input rule (release-readiness rr-relay-host-profile-2,
// rr-relay-host-length-2, rr-relay-host-hyphen-2, rr-relay-suggestion-2,
// rr-relay-inputs-names-1 and rr-relay-inputs-norm-1). Addresses are drawn
// from a mixed alphabet of what a composer could send: ASCII host characters,
// the look-alike and invisible scalars measured to pass mint before the rule,
// percent escapes, fullwidth letters, case, ports and paths.
// =============================================================================

fn relay_url_strategy() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "a",
        "b",
        "z",
        "0",
        "9",
        "-",
        ".",
        "A",
        "Z",
        "x",
        "\u{43e}",
        "\u{200b}",
        "\u{ad}",
        "%41",
        "%2e",
        "\u{ff46}",
        "\t",
        " ",
        "xn--prxenos-bjg",
        "xn--",
        "\u{455}",
        "_",
        "\"",
        "!",
        "[::1]",
        // 32 bytes: a few in a row cross DNS's 63-byte label and 253-byte
        // name limits.
        "abcdefghijklmnopqrstuvwxyz012345",
        ".abcdefghijklmnopqrstuvwxyz01234",
    ]);
    let host = prop::collection::vec(piece, 1..16).prop_map(|parts| parts.concat());
    let scheme = prop::sample::select(vec!["https://", "HTTPS://", "https:\\\\", " https://"]);
    let port = prop::sample::select(vec!["", ":443", ":8443", ":0443"]);
    let path = prop::sample::select(vec![
        "",
        "/",
        "/a",
        "/\u{200b}",
        "/%E2%80%8B",
        "/\u{43e}",
        "//",
    ]);
    (scheme, host, port, path)
        .prop_map(|(scheme, host, port, path)| format!("{scheme}{host}{port}{path}"))
}

proptest! {
    #![proptest_config(cfg())]

    /// An accepted address is ASCII, its host a DNS name (within DNS's
    /// lengths, no label starting or ending with a hyphen) or an IPv4 address,
    /// and it is the parser's own spelling (less a bare trailing `/`); a
    /// refusal is printable ASCII, so it shows no invisible or non-ASCII
    /// character of the input, and a fix it names is accepted (one
    /// correction ends the loop).
    #[test]
    fn a_relay_address_passes_only_in_its_canonical_spelling(url in relay_url_strategy()) {
        match relay_entry_input_error("r", &url, "") {
            None => {
                prop_assert!(url.is_ascii());
                let parsed = url::Url::parse(&url).unwrap();
                let serialized = parsed.as_str();
                let dns_or_ipv4 = match parsed.host() {
                    Some(url::Host::Ipv4(_)) => true,
                    Some(url::Host::Domain(d)) => d.len() <= 253 && d.split('.').all(|l| {
                        !l.is_empty()
                            && l.len() <= 63
                            && !l.starts_with('-')
                            && !l.ends_with('-')
                            && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    }),
                    _ => false,
                };
                prop_assert!(dns_or_ipv4, "accepted host of {url:?}");
                prop_assert!(
                    serialized == url || (parsed.path() == "/" && serialized == format!("{url}/")),
                    "accepted {url:?}, serialized {serialized:?}"
                );
            }
            Some(msg) => {
                prop_assert!(msg.bytes().all(|b| (0x20..=0x7e).contains(&b)), "{msg:?}");
                if let Some(fix) = msg
                    .split_once("use \"")
                    .and_then(|(_, rest)| rest.strip_suffix('"'))
                {
                    prop_assert_eq!(relay_entry_input_error("r", fix, ""), None, "fix {} for {:?}", fix, url);
                }
            }
        }
    }

    /// A name or region the rule accepts is in the grant-id grammar: lowercase
    /// ASCII alphanumerics in single-hyphen groups, at most 128 bytes.
    #[test]
    fn a_relay_name_or_region_passes_only_in_the_grant_id_grammar(
        value in "[a-zA-Z0-9\\- _.\u{43e}\u{455}\u{200b}\u{2011}]{0,140}",
    ) {
        let in_grammar = !value.is_empty()
            && value.len() <= 128
            && value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !value.starts_with('-')
            && !value.ends_with('-')
            && !value.contains("--");
        let url = "https://r.example.com";
        prop_assert_eq!(relay_entry_input_error(&value, url, "").is_none(), in_grammar);
        // An empty region is "unspecified" and accepted; otherwise the same rule.
        prop_assert_eq!(
            relay_entry_input_error("r", url, &value).is_none(),
            value.is_empty() || in_grammar
        );
    }
}
