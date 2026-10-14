// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The approval request and its verify (gortyn/phase-6, P6-2), and the factor
//! vocabularies (P6-4), as tables.
//!
//! The load-bearing property is one-way: a factor signature over request R
//! must never verify for any R′ ≠ R. Every field the approval authorizes gets
//! its own row here (and its own proptest arm in `approval_proptest`), because
//! a field the builder forgot to bind is a field a hostile sandbox can change
//! between the sheet and the forward.

use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use proxenos_grants::approval::{
    APPROVAL_DOMAIN_LABEL, ApprovalRequest, EnrolledFactor, FACTOR_FAILURES, FACTOR_KINDS,
    FACTOR_POLICIES, FactorFailure, FactorKeyError, FactorKind, FactorPolicy, FactorPublicKey,
    FactorRegistration, OperationKind, SshSignApproval,
};
use sha2::{Digest as _, Sha256};

pub(crate) const NONCE: [u8; 32] = {
    let mut n = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        n[i] = i as u8;
        i += 1;
    }
    n
};

/// An `ssh-ed25519` key blob: `string "ssh-ed25519" ‖ string pk[32]`.
pub(crate) fn ed25519_blob() -> Vec<u8> {
    let mut blob = Vec::new();
    blob.extend_from_slice(&11u32.to_be_bytes());
    blob.extend_from_slice(b"ssh-ed25519");
    blob.extend_from_slice(&32u32.to_be_bytes());
    blob.extend_from_slice(&[0x5a; 32]);
    blob
}

/// An `ssh-rsa` key blob: the name, then a small `e` and `n` — enough for the
/// flags rows, which care only that the algorithm is RSA.
fn rsa_blob() -> Vec<u8> {
    let mut blob = Vec::new();
    blob.extend_from_slice(&7u32.to_be_bytes());
    blob.extend_from_slice(b"ssh-rsa");
    blob.extend_from_slice(&3u32.to_be_bytes());
    blob.extend_from_slice(&[0x01, 0x00, 0x01]);
    blob.extend_from_slice(&5u32.to_be_bytes());
    blob.extend_from_slice(&[0x00, 0xc3, 0x5e, 0x11, 0x27]);
    blob
}

pub(crate) const DATA: &[u8] = b"SSHSIG\0\0\0\x03git\0\0\0\0\0\0\0\x06sha512\0\0\0\x40fixture";
pub(crate) const GRANT: &str = "github-push-mac-dev";
pub(crate) const SANDBOX: &str = "0f5d6c1e-8a3b-4d2f-9e71-6b8c2a4d9f10";

pub(crate) fn signing_key(seed: u8) -> SigningKey {
    let mut scalar = [0u8; 32];
    scalar[31] = seed.max(1);
    scalar[0] = 0x11;
    SigningKey::from_slice(&scalar).expect("a small scalar is in range")
}

pub(crate) fn public_key(key: &SigningKey) -> FactorPublicKey {
    let point = key.verifying_key().to_encoded_point(false);
    FactorPublicKey::from_sec1(point.as_bytes()).expect("an uncompressed point parses")
}

pub(crate) fn sign(key: &SigningKey, bytes: &[u8]) -> Vec<u8> {
    let sig: Signature = key.sign(bytes);
    sig.to_bytes().to_vec()
}

fn fixture<'a>(blob: &'a [u8]) -> SshSignApproval<'a> {
    SshSignApproval {
        key_blob: blob,
        data: DATA,
        flags: 0,
        grant_id: GRANT,
        sandbox_id: SANDBOX,
    }
}

/// The request built by hand from the layout the module documents, so the
/// table can build a request with ONE outer field changed — a label or a kind
/// no constructor emits.
fn by_hand(label: &[u8], kind: &str, nonce: &[u8; 32], sign: &SshSignApproval<'_>) -> Vec<u8> {
    fn field(h: &mut Sha256, f: &[u8]) {
        h.update((f.len() as u64).to_be_bytes());
        h.update(f);
    }
    let mut h = Sha256::new();
    field(&mut h, sign.key_blob);
    field(&mut h, sign.data);
    h.update(sign.flags.to_be_bytes());
    field(&mut h, sign.grant_id.as_bytes());
    field(&mut h, sign.sandbox_id.as_bytes());
    let mut out = label.to_vec();
    out.extend_from_slice(&(kind.len() as u64).to_be_bytes());
    out.extend_from_slice(kind.as_bytes());
    out.extend_from_slice(nonce);
    out.extend_from_slice(&h.finalize());
    out
}

#[test]
fn the_request_is_the_documented_layout() {
    let blob = ed25519_blob();
    let request = ApprovalRequest::ssh_sign(&NONCE, &fixture(&blob));
    assert_eq!(
        request.as_bytes(),
        by_hand(APPROVAL_DOMAIN_LABEL, "ssh-sign", &NONCE, &fixture(&blob)).as_slice()
    );
    assert_eq!(APPROVAL_DOMAIN_LABEL, b"proxenos-approval-v1\0");
    assert_eq!(OperationKind::SshSign.as_str(), "ssh-sign");
    // label 21 + kind length 8 + kind 8 + nonce 32 + digest 32.
    assert_eq!(request.as_bytes().len(), 101);
}

#[test]
fn a_signature_verifies_only_for_its_own_request() {
    let key = signing_key(7);
    let enrolled = public_key(&key);
    let blob = ed25519_blob();
    let other_blob = {
        let mut b = ed25519_blob();
        *b.last_mut().unwrap() ^= 1;
        b
    };
    let base = fixture(&blob);
    let request = ApprovalRequest::ssh_sign(&NONCE, &base);
    let signature = sign(&key, request.as_bytes());
    assert!(enrolled.verify(&request, &signature), "the control row");

    let mut other_nonce = NONCE;
    other_nonce[31] ^= 1;
    let changed: Vec<(&str, ApprovalRequest)> = vec![
        ("nonce", ApprovalRequest::ssh_sign(&other_nonce, &base)),
        (
            "key blob",
            ApprovalRequest::ssh_sign(
                &NONCE,
                &SshSignApproval {
                    key_blob: &other_blob,
                    ..base
                },
            ),
        ),
        (
            "data",
            ApprovalRequest::ssh_sign(
                &NONCE,
                &SshSignApproval {
                    data: b"SSHSIG other",
                    ..base
                },
            ),
        ),
        (
            "flags",
            ApprovalRequest::ssh_sign(&NONCE, &SshSignApproval { flags: 2, ..base }),
        ),
        (
            "grant",
            ApprovalRequest::ssh_sign(
                &NONCE,
                &SshSignApproval {
                    grant_id: "github-push-mac-dev-2",
                    ..base
                },
            ),
        ),
        (
            "sandbox",
            ApprovalRequest::ssh_sign(
                &NONCE,
                &SshSignApproval {
                    sandbox_id: "0f5d6c1e-8a3b-4d2f-9e71-6b8c2a4d9f11",
                    ..base
                },
            ),
        ),
    ];
    for (field, request) in &changed {
        assert!(
            !enrolled.verify(request, &signature),
            "a signature must not survive a changed {field}"
        );
    }

    // The label and the kind are outer fields no constructor varies: sign a
    // request that differs ONLY there and prove it does not verify for the
    // real one — which fails only if the builder signs them.
    for (field, bytes) in [
        (
            "domain label",
            by_hand(b"proxenos-approval-v0\0", "ssh-sign", &NONCE, &base),
        ),
        (
            "operation kind",
            by_hand(APPROVAL_DOMAIN_LABEL, "ssh-sig", &NONCE, &base),
        ),
    ] {
        assert_ne!(bytes.as_slice(), request.as_bytes());
        assert!(
            !enrolled.verify(&request, &sign(&key, &bytes)),
            "a signature over another {field} must not verify"
        );
    }

    let other_key = public_key(&signing_key(8));
    assert!(
        !other_key.verify(&request, &signature),
        "another factor's key must not verify it"
    );
}

/// RSA flags 2 and 4 are BOTH admitted and forwarded verbatim
/// (`ssh-agent-broker/src/tbs.rs`), so an approval of a SHA-256 signature must
/// not authorize the SHA-512 one over the same data — the Codex round 1 row.
#[test]
fn an_rsa_sshsig_pair_differing_only_in_the_flags_are_different_requests() {
    let key = signing_key(9);
    let enrolled = public_key(&key);
    let blob = rsa_blob();
    let sha256 = ApprovalRequest::ssh_sign(
        &NONCE,
        &SshSignApproval {
            flags: 2,
            ..fixture(&blob)
        },
    );
    let sha512 = ApprovalRequest::ssh_sign(
        &NONCE,
        &SshSignApproval {
            flags: 4,
            ..fixture(&blob)
        },
    );
    assert_ne!(sha256, sha512);
    let signature = sign(&key, sha256.as_bytes());
    assert!(enrolled.verify(&sha256, &signature));
    assert!(!enrolled.verify(&sha512, &signature));
}

/// A field boundary is inside the hash: moving a byte from one field to the
/// next is a different request, although the concatenation is unchanged.
#[test]
fn moving_bytes_between_fields_changes_the_request() {
    let a = ApprovalRequest::ssh_sign(
        &NONCE,
        &SshSignApproval {
            key_blob: b"ab",
            data: b"c",
            flags: 0,
            grant_id: "g",
            sandbox_id: "s",
        },
    );
    let b = ApprovalRequest::ssh_sign(
        &NONCE,
        &SshSignApproval {
            key_blob: b"a",
            data: b"bc",
            flags: 0,
            grant_id: "g",
            sandbox_id: "s",
        },
    );
    let c = ApprovalRequest::ssh_sign(
        &NONCE,
        &SshSignApproval {
            key_blob: b"a",
            data: b"bc",
            flags: 0,
            grant_id: "gs",
            sandbox_id: "",
        },
    );
    assert_ne!(a, b);
    assert_ne!(b, c);
}

#[test]
fn a_malformed_signature_never_verifies() {
    let key = signing_key(3);
    let enrolled = public_key(&key);
    let blob = ed25519_blob();
    let request = ApprovalRequest::ssh_sign(&NONCE, &fixture(&blob));
    let good = sign(&key, request.as_bytes());
    assert!(enrolled.verify(&request, &good));
    let der = Signature::from_slice(&good).unwrap().to_der();
    for (what, sig) in [
        ("empty", Vec::new()),
        ("63 bytes", good[..63].to_vec()),
        ("65 bytes", [good.as_slice(), &[0]].concat()),
        ("all zero", vec![0u8; 64]),
        ("DER", der.as_bytes().to_vec()),
    ] {
        assert!(!enrolled.verify(&request, &sig), "{what}");
    }
}

#[test]
fn only_an_uncompressed_on_curve_point_is_a_factor_key() {
    let key = signing_key(5);
    let uncompressed = key.verifying_key().to_encoded_point(false);
    let compressed = key.verifying_key().to_encoded_point(true);
    assert!(FactorPublicKey::from_sec1(uncompressed.as_bytes()).is_ok());
    assert_eq!(
        FactorPublicKey::from_sec1(compressed.as_bytes()),
        Err(FactorKeyError::NotUncompressed)
    );
    assert_eq!(
        FactorPublicKey::from_sec1(&uncompressed.as_bytes()[..64]),
        Err(FactorKeyError::NotUncompressed)
    );
    let mut off_curve = uncompressed.as_bytes().to_vec();
    off_curve[64] ^= 1;
    assert_eq!(
        FactorPublicKey::from_sec1(&off_curve),
        Err(FactorKeyError::NotOnCurve)
    );
    let mut wrong_tag = uncompressed.as_bytes().to_vec();
    wrong_tag[0] = 0x06;
    assert_eq!(
        FactorPublicKey::from_sec1(&wrong_tag),
        Err(FactorKeyError::NotUncompressed)
    );
}

#[test]
fn the_factor_fingerprint_is_the_hex_sha256_of_the_point() {
    let key = public_key(&signing_key(5));
    let expected: String = Sha256::digest(key.sec1_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(key.fingerprint(), format!("sha256:{expected}"));
    assert!(format!("{key:?}").contains(&key.fingerprint()));
}

/// P6-4: the factor-kind set is append-only. This pins the registered prefix
/// in order; a new kind APPENDS here (and to `GrantDiff.swift`'s
/// `FACTOR-COPY-REVIEWED` markers, which the tripwire checks against
/// `FACTOR_KINDS`). Editing or reordering an existing row is the failure.
/// gortyn/7.1 (P7-1) appended `yubikey_piv`, `pin_touch` and the six token
/// failures after `signature_invalid`.
#[test]
fn the_factor_vocabularies_are_append_only() {
    let kinds: Vec<&str> = FACTOR_KINDS.iter().map(|k| k.as_str()).collect();
    assert_eq!(kinds, ["macos_secure_enclave", "yubikey_piv"]);
    let policies: Vec<&str> = FACTOR_POLICIES.iter().map(|p| p.as_str()).collect();
    assert_eq!(policies, ["biometry_current_set", "pin_touch"]);
    let failures: Vec<&str> = FACTOR_FAILURES.iter().map(|f| f.as_str()).collect();
    assert_eq!(
        failures,
        [
            "session_locked",
            "biometry_unavailable",
            "biometry_not_enrolled",
            "biometry_locked_out",
            "key_invalidated",
            "not_matched",
            "helper_unavailable",
            "signature_invalid",
            "token_absent",
            "token_busy",
            "smartcard_unavailable",
            "pin_required",
            "pin_wrong",
            "pin_blocked",
        ]
    );
    assert_eq!(FactorKind::YubikeyPiv.policy(), FactorPolicy::PinTouch);
    assert_eq!(FactorRegistration::SeatEnrolled.as_str(), "seat_enrolled");
}

/// Each string maps back to exactly its value, and nothing else parses.
#[test]
fn every_vocabulary_string_round_trips_and_nothing_else_parses() {
    for kind in FACTOR_KINDS {
        assert_eq!(FactorKind::from_str_exact(kind.as_str()), Some(*kind));
        assert!(FACTOR_POLICIES.contains(&kind.policy()));
    }
    for policy in FACTOR_POLICIES {
        assert_eq!(FactorPolicy::from_str_exact(policy.as_str()), Some(*policy));
    }
    // gortyn/7.1 (P7-1): the inverted pin FLIPPED — `yubikey_piv` and
    // `pin_touch` parse now; a near-miss still does not.
    assert_eq!(
        FactorKind::from_str_exact("yubikey_piv"),
        Some(FactorKind::YubikeyPiv)
    );
    assert_eq!(
        FactorPolicy::from_str_exact("pin_touch"),
        Some(FactorPolicy::PinTouch)
    );
    for bad in [
        "",
        "Macos_Secure_Enclave",
        "macos_secure_enclave ",
        "yubikey_fido2",
        "yubikey-piv",
    ] {
        assert_eq!(FactorKind::from_str_exact(bad), None, "{bad:?}");
    }
    assert_eq!(FactorPolicy::from_str_exact("biometry_any"), None);
    assert_eq!(FactorPolicy::from_str_exact("pin_touch_cached"), None);
}

/// The helper may name every failure but the daemon's own verdict on its
/// answer; an unknown or daemon-only token is `None`, which the runner reads
/// as a malformed answer — never as a new value.
#[test]
fn the_helper_may_report_every_failure_but_signature_invalid() {
    for failure in FACTOR_FAILURES {
        let parsed = FactorFailure::from_helper(failure.as_str());
        if *failure == FactorFailure::SignatureInvalid {
            assert_eq!(parsed, None);
        } else {
            assert_eq!(parsed, Some(*failure));
        }
    }
    // P7-1: the runner maps a real `failed <token kind>` to its own value,
    // never to `helper_unavailable` — by the exact strings a helper writes.
    for (token, want) in [
        ("token_absent", FactorFailure::TokenAbsent),
        ("token_busy", FactorFailure::TokenBusy),
        ("smartcard_unavailable", FactorFailure::SmartcardUnavailable),
        ("pin_required", FactorFailure::PinRequired),
        ("pin_wrong", FactorFailure::PinWrong),
        ("pin_blocked", FactorFailure::PinBlocked),
    ] {
        assert_eq!(FactorFailure::from_helper(token), Some(want), "{token}");
    }
    for bad in [
        "",
        "declined",
        "NOT_MATCHED",
        "not_matched ",
        "biometry_lockout",
        "other_CryptoTokenKit_-3",
    ] {
        assert_eq!(FactorFailure::from_helper(bad), None, "{bad:?}");
    }
}

#[test]
fn an_enrolled_factor_carries_its_vocabulary() {
    let factor = EnrolledFactor {
        kind: FactorKind::MacosSecureEnclave,
        policy: FactorKind::MacosSecureEnclave.policy(),
        registration: FactorRegistration::SeatEnrolled,
        public_key: public_key(&signing_key(4)),
    };
    assert_eq!(factor.policy, FactorPolicy::BiometryCurrentSet);
    assert_eq!(factor.clone(), factor);
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("vector hex"))
        .collect()
}

/// The cross-implementation pin: `approval-cryptokit-v1.json` holds the
/// fixture's request built INDEPENDENTLY in Swift from the documented layout,
/// and a CryptoKit P-256 signature over it — the API the helper's Secure
/// Enclave key shares. The Rust builder must produce the same bytes, and `p256`
/// must accept CryptoKit's `rawRepresentation` over them. A layout drift on
/// either side, or a verify that expects DER or another prehash, fails here
/// rather than at the first live touch.
#[test]
fn a_cryptokit_signature_over_the_swift_built_request_verifies() {
    let text = include_str!("../vectors/approval-cryptokit-v1.json");
    let vector: serde_json::Value = serde_json::from_str(text).expect("vector json");
    let field = |k: &str| unhex(vector[k].as_str().expect("vector field"));

    let blob = ed25519_blob();
    let request = ApprovalRequest::ssh_sign(&NONCE, &fixture(&blob));
    assert_eq!(request.as_bytes(), field("request_hex").as_slice());

    let key = FactorPublicKey::from_sec1(&field("public_key_hex")).expect("CryptoKit x963 key");
    let signature = field("signature_hex");
    assert!(key.verify(&request, &signature));

    let mut other_nonce = NONCE;
    other_nonce[0] ^= 1;
    let other = ApprovalRequest::ssh_sign(&other_nonce, &fixture(&blob));
    assert!(!key.verify(&other, &signature));
}

/// gortyn/7.0's G1, pinned (gortyn/7.1): a YubiKey's slot-9c key signs the
/// SAME request bytes through PIV — the helper hands the token SHA-256 of the
/// request, and `FactorPublicKey::verify` (which hashes inside) accepts the
/// raw r‖s, so the factor needs no wire change (decision 1). The token emits
/// high-S in about half its signatures (G8: 21/37 on mac-dev, 24/50 on odin)
/// and today's verify ACCEPTS the n − s twin; both arms are pinned, so a
/// verify that starts refusing high-S fails here, and the helper's low-S
/// normalization is what keeps the answer canonical either way.
#[test]
fn a_yubikey_piv_signature_over_the_request_verifies_in_both_s_forms() {
    let text = include_str!("../vectors/approval-yubikey-piv-v1.json");
    let vector: serde_json::Value = serde_json::from_str(text).expect("vector json");
    let field = |k: &str| unhex(vector[k].as_str().expect("vector field"));
    let str_field = |k: &str| vector[k].as_str().expect("vector field").to_owned();

    let nonce: [u8; 32] = field("nonce_hex").try_into().expect("a 32-byte nonce");
    let (blob, data) = (field("key_blob_hex"), field("data_hex"));
    let (grant, sandbox) = (str_field("grant_id"), str_field("sandbox_id"));
    let approval = SshSignApproval {
        key_blob: &blob,
        data: &data,
        flags: u32::try_from(vector["flags"].as_u64().expect("flags")).expect("u32"),
        grant_id: &grant,
        sandbox_id: &sandbox,
    };
    let request = ApprovalRequest::ssh_sign(&nonce, &approval);
    assert_eq!(request.as_bytes(), field("request_hex").as_slice());
    assert_eq!(
        Sha256::digest(request.as_bytes()).as_slice(),
        field("request_sha256_hex").as_slice(),
        "the digest the token signed"
    );

    let low = field("signature_hex");
    let high = field("signature_high_s_hex");
    // The token's DER, converted to raw r‖s, is the low-S form here; the twin
    // normalizes back to it.
    let der = Signature::from_der(&field("signature_der_hex")).expect("the token's DER");
    assert_eq!(der.to_bytes().as_slice(), low.as_slice());
    let high_sig = Signature::from_slice(&high).expect("a raw r‖s");
    assert_eq!(
        high_sig.normalize_s().map(|s| s.to_bytes().to_vec()),
        Some(low.clone())
    );
    assert!(
        der.normalize_s().is_none(),
        "the recorded form is already low-S"
    );

    let key = FactorPublicKey::from_sec1(&field("public_key_hex")).expect("GET METADATA's key");
    assert!(key.verify(&request, &low), "low-S");
    assert!(key.verify(&request, &high), "high-S (G8: accepted today)");

    let mut other_nonce = nonce;
    other_nonce[0] ^= 1;
    let other = ApprovalRequest::ssh_sign(&other_nonce, &approval);
    assert!(!key.verify(&other, &low));
    assert!(!key.verify(&other, &high));
}
