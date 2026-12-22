// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The Apple JWS predicate (byzantion/10.4, PRD hardening item H6).
//!
//! Every Apple-signed artifact this service trusts — a StoreKit 2
//! `jwsRepresentation`, a Server Notification V2 body, an App Store Server API
//! response — arrives as a JWS whose header carries its own certificate chain.
//! "It chains to an Apple root" is NOT a sufficient predicate, and H6 exists
//! because each of the following is independently exploitable:
//!
//! 1. **`alg` is never read as a choice.** The header's `alg` is attacker-
//!    supplied. This module hard-codes ES256 for the body and ECDSA-P384-SHA384
//!    for certificate signatures, and *asserts* the declared algorithm matches
//!    rather than dispatching on it — so the classic `alg: none` and
//!    algorithm-confusion families are structurally unreachable, not merely
//!    unhandled.
//! 2. **`jwk` / `jku` / `x5u` are refused outright.** Each is a header-supplied
//!    way to name the verifying key; honouring any of them lets the presenter
//!    choose their own key. Apple never sends them.
//! 3. **Root AND intermediate are byte-pinned** ([`super::anchors`]). Apple runs
//!    many CAs; chaining to a shared root would admit certificates from
//!    unrelated Apple product lines.
//! 4. **The leaf must carry the App-Store-server signing OID**
//!    ([`APP_STORE_SERVER_OID`]) — the marker distinguishing a receipt-signing
//!    leaf from any other certificate the same CA issued.
//! 5. **Validity is checked against the transaction's own `signedDate`**, not
//!    against wall-clock now: these artifacts are archived and replayed
//!    legitimately (a notification retried days later, a fixture in CI), so
//!    "valid now" is both too strict and beside the point.
//!
//! **Ordering is load-bearing.** `signedDate` lives inside the payload, so it
//! is not trustworthy until the signature verifies. The sequence is therefore
//! header guard → chain pin + chain signatures → OID → body signature → *then*
//! read `signedDate` → cert validity. Reading `signedDate` before verifying
//! would let a forger pick the validity window their expired chain needs.
//!
//! Curve note: the chain is **P-384** (both pinned CAs are `secp384r1` signing
//! `ecdsa-with-SHA384`) while the body signature is **P-256/ES256**. Assuming
//! one curve throughout rejects every real Apple artifact.
//!
//! This module is pure: anchors come in as a value and nothing here touches the
//! clock, the store, or the network — which is what makes the negative matrix
//! in `tests/` able to drive it with a locally-generated chain.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use x509_cert::Certificate;
use x509_cert::der::{Decode as _, Encode as _};

use super::anchors::TrustAnchors;

/// The App Store server signing OID Apple stamps on the leaf
/// (`1.2.840.113635.100.6.11.1`). Its presence is what says "this certificate
/// is authorized to sign receipts", as opposed to merely being Apple-issued.
pub const APP_STORE_SERVER_OID: &str = "1.2.840.113635.100.6.11.1";

/// `ecdsa-with-SHA384` — the ONLY certificate signature algorithm this chain
/// may declare. Asserted, never dispatched on.
const ECDSA_WITH_SHA384_OID: &str = "1.2.840.10045.4.3.3";

/// The one JWS algorithm accepted, as a literal. Compared, never interpreted.
const REQUIRED_ALG: &str = "ES256";

/// A raw ES256 signature is `r || s`, two 32-byte scalars — never DER here
/// (certificate signatures, by contrast, ARE DER).
const ES256_SIG_LEN: usize = 64;

/// Header names that let the presenter nominate a verifying key. Any of them
/// present is a refusal, not a field to ignore.
const FORBIDDEN_HEADER_KEYS: [&str; 3] = ["jwk", "jku", "x5u"];

/// Why an Apple JWS was refused. Every arm is a hard refusal — there is no
/// "suspicious but accepted" state.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JwsError {
    /// Not three base64url segments, or a segment does not decode.
    #[error("malformed JWS compact serialization")]
    Malformed,
    /// The header is not a JSON object, or lacks `alg`/`x5c`.
    #[error("malformed JWS header")]
    MalformedHeader,
    /// The header carries `jwk`, `jku`, or `x5u`.
    #[error("JWS header carries a key-nominating field ({0})")]
    ForbiddenHeaderField(&'static str),
    /// `alg` is not exactly `ES256` (covers `none` and every confusion probe).
    #[error("unsupported JWS alg (only {REQUIRED_ALG} is accepted)")]
    UnsupportedAlg,
    /// `x5c` is not exactly leaf/intermediate/root, or an entry is not base64.
    #[error("JWS x5c is not a three-certificate chain")]
    BadChainShape,
    /// A certificate in the chain does not parse as DER X.509.
    #[error("JWS x5c carries an unparseable certificate")]
    BadCertificateEncoding,
    /// The chain's root does not byte-equal the pinned root.
    #[error("JWS chain does not terminate in the pinned Apple root")]
    UnpinnedRoot,
    /// The chain's intermediate does not byte-equal the pinned intermediate.
    #[error("JWS chain does not carry the pinned Apple intermediate")]
    UnpinnedIntermediate,
    /// A certificate declares a signature algorithm other than
    /// `ecdsa-with-SHA384`.
    #[error("JWS chain declares an unsupported certificate signature algorithm")]
    UnsupportedCertAlgorithm,
    /// A certificate's issuer name does not match its issuer's subject name.
    #[error("JWS chain is not name-linked")]
    ChainNameMismatch,
    /// A certificate's signature does not verify under its issuer's key.
    #[error("JWS chain signature does not verify")]
    BadChainSignature,
    /// The leaf lacks the App Store server signing OID.
    #[error("JWS leaf is not an App Store server signing certificate")]
    MissingAppStoreOid,
    /// The leaf's public key is not a usable P-256 point.
    #[error("JWS leaf carries an unusable signing key")]
    BadLeafKey,
    /// The signature is not a 64-byte `r||s`.
    #[error("JWS signature encoding is not raw ES256 r||s")]
    BadSignatureEncoding,
    /// The signature does not verify under the leaf's key.
    #[error("JWS signature does not verify")]
    BadSignature,
    /// The verified payload is not JSON, or has no numeric `signedDate`.
    #[error("JWS payload carries no signedDate")]
    MissingSignedDate,
    /// A certificate was not valid at the transaction's `signedDate`.
    #[error("JWS chain was not valid at the transaction's signedDate")]
    ChainNotValidAtSignedDate,
}

impl JwsError {
    /// The append-only refusal vocabulary (the [`proxenos_mesh_cert::VoucherError`]
    /// discipline): stable strings for logs and typed HTTP refusals. A new
    /// failure mode is a NEW variant + string, never a rename.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::MalformedHeader => "malformed_header",
            Self::ForbiddenHeaderField(_) => "forbidden_header_field",
            Self::UnsupportedAlg => "unsupported_alg",
            Self::BadChainShape => "bad_chain_shape",
            Self::BadCertificateEncoding => "bad_certificate_encoding",
            Self::UnpinnedRoot => "unpinned_root",
            Self::UnpinnedIntermediate => "unpinned_intermediate",
            Self::UnsupportedCertAlgorithm => "unsupported_cert_algorithm",
            Self::ChainNameMismatch => "chain_name_mismatch",
            Self::BadChainSignature => "bad_chain_signature",
            Self::MissingAppStoreOid => "missing_app_store_oid",
            Self::BadLeafKey => "bad_leaf_key",
            Self::BadSignatureEncoding => "bad_signature_encoding",
            Self::BadSignature => "bad_signature",
            Self::MissingSignedDate => "missing_signed_date",
            Self::ChainNotValidAtSignedDate => "chain_not_valid_at_signed_date",
        }
    }
}

/// A JWS that passed the whole H6 predicate. **No public constructor** — only
/// [`verify_apple_jws`] builds one, so holding a `VerifiedJws` IS the evidence
/// that the chain pinned, the OID was present, the signature verified, and the
/// chain was valid at the artifact's own `signedDate` (the
/// [`proxenos_mesh_cert::VerifiedVoucher`] discipline).
#[derive(Debug)]
pub struct VerifiedJws {
    payload: Vec<u8>,
    signed_date_ms: i64,
}

impl VerifiedJws {
    /// The verified payload as raw JSON bytes — deserialize into whichever
    /// decoded-payload shape the caller expects.
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    /// Apple's `signedDate`, in MILLISECONDS as Apple sends it. Kept in Apple's
    /// unit deliberately: [`crate::appstore::order`] compares these values for
    /// two words on one purchase, and a seconds conversion would collapse the
    /// ordering of words Apple signs within the same second.
    pub fn signed_date_ms(&self) -> i64 {
        self.signed_date_ms
    }

    /// Deserialize the verified payload.
    pub fn decode<T: serde::de::DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_slice(&self.payload)
    }
}

/// Run the complete H6 predicate over a compact JWS.
///
/// See the module docs for why the step order is what it is. `anchors` is a
/// parameter rather than a global so tests can drive a locally-generated chain;
/// what a deployed binary accepts is fixed by
/// [`super::anchors::configured`]'s compile gate.
pub fn verify_apple_jws(compact: &str, anchors: &TrustAnchors) -> Result<VerifiedJws, JwsError> {
    // --- 1. Split and decode the compact serialization -----------------------
    let mut parts = compact.split('.');
    let (header_b64, payload_b64, sig_b64) =
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(h), Some(p), Some(s), None) => (h, p, s),
            _ => return Err(JwsError::Malformed),
        };
    let header_bytes = URL_SAFE_NO_PAD
        .decode(header_b64)
        .map_err(|_| JwsError::Malformed)?;
    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| JwsError::Malformed)?;
    let signature = URL_SAFE_NO_PAD
        .decode(sig_b64)
        .map_err(|_| JwsError::Malformed)?;

    // --- 2. Guard the header ------------------------------------------------
    // Parsed as a free-form object rather than a typed struct: Apple may add
    // fields, so unknown keys must be tolerated, while the three key-nominating
    // ones must be refused BY NAME.
    let header: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(&header_bytes).map_err(|_| JwsError::MalformedHeader)?;
    for key in FORBIDDEN_HEADER_KEYS {
        if header.contains_key(key) {
            return Err(JwsError::ForbiddenHeaderField(key));
        }
    }
    // Compared to a literal; the value never selects a code path.
    if header.get("alg").and_then(serde_json::Value::as_str) != Some(REQUIRED_ALG) {
        return Err(JwsError::UnsupportedAlg);
    }

    // --- 3. Pin the chain ---------------------------------------------------
    // x5c entries are STANDARD base64 (RFC 7515), not the base64url used for
    // the segments — a real difference within one artifact.
    let x5c = header
        .get("x5c")
        .and_then(serde_json::Value::as_array)
        .ok_or(JwsError::MalformedHeader)?;
    if x5c.len() != 3 {
        return Err(JwsError::BadChainShape);
    }
    let mut chain_der = Vec::with_capacity(3);
    for entry in x5c {
        let text = entry.as_str().ok_or(JwsError::BadChainShape)?;
        chain_der.push(STANDARD.decode(text).map_err(|_| JwsError::BadChainShape)?);
    }
    let (leaf_der, intermediate_der, root_der) = (&chain_der[0], &chain_der[1], &chain_der[2]);

    // Byte-equality against BOTH anchors — H6 clause 1. Constant-time is not
    // required: these are public certificates, and the comparison leaks only
    // whether the presented chain is the pinned one, which the refusal states
    // anyway.
    if root_der != &anchors.root_der {
        return Err(JwsError::UnpinnedRoot);
    }
    if intermediate_der != &anchors.intermediate_der {
        return Err(JwsError::UnpinnedIntermediate);
    }

    let leaf = parse_cert(leaf_der)?;
    let intermediate = parse_cert(intermediate_der)?;
    let root = parse_cert(root_der)?;

    // --- 4. Verify both chain edges ----------------------------------------
    // Root→intermediate is redundant given the byte pin, but H6 says every
    // signature, and a redundant check is the one that survives a future
    // relaxation of the pin.
    verify_cert_signature(&intermediate, &root)?;
    verify_cert_signature(&leaf, &intermediate)?;

    // --- 5. The App Store server signing OID -------------------------------
    if !has_extension(&leaf, APP_STORE_SERVER_OID) {
        return Err(JwsError::MissingAppStoreOid);
    }

    // --- 6. The body signature, under the leaf's P-256 key ------------------
    {
        use p256::ecdsa::signature::Verifier as _;
        use p256::ecdsa::{Signature, VerifyingKey};

        let leaf_spki = spki_bytes(&leaf)?;
        let key = VerifyingKey::from_sec1_bytes(leaf_spki).map_err(|_| JwsError::BadLeafKey)?;
        if signature.len() != ES256_SIG_LEN {
            return Err(JwsError::BadSignatureEncoding);
        }
        let sig = Signature::from_slice(&signature).map_err(|_| JwsError::BadSignatureEncoding)?;
        // The signed message is the ASCII `header.payload` as transmitted —
        // the received bytes, never a re-encoding of the decoded values.
        let signed_input = format!("{header_b64}.{payload_b64}");
        key.verify(signed_input.as_bytes(), &sig)
            .map_err(|_| JwsError::BadSignature)?;
    }

    // --- 7. NOW the payload's signedDate is trustworthy ---------------------
    let signed_date_ms = serde_json::from_slice::<serde_json::Value>(&payload_bytes)
        .ok()
        .and_then(|v| v.get("signedDate").and_then(serde_json::Value::as_i64))
        .ok_or(JwsError::MissingSignedDate)?;
    let signed_date_secs = signed_date_ms.div_euclid(1000);

    // --- 8. Every certificate valid at that instant -------------------------
    for cert in [&leaf, &intermediate, &root] {
        let validity = cert.tbs_certificate().validity();
        let not_before = validity.not_before.to_unix_duration().as_secs() as i64;
        let not_after = validity.not_after.to_unix_duration().as_secs() as i64;
        if signed_date_secs < not_before || signed_date_secs > not_after {
            return Err(JwsError::ChainNotValidAtSignedDate);
        }
    }

    Ok(VerifiedJws {
        payload: payload_bytes,
        signed_date_ms,
    })
}

fn parse_cert(der: &[u8]) -> Result<Certificate, JwsError> {
    Certificate::from_der(der).map_err(|_| JwsError::BadCertificateEncoding)
}

/// The SEC1 point out of a certificate's SubjectPublicKeyInfo.
fn spki_bytes(cert: &Certificate) -> Result<&[u8], JwsError> {
    cert.tbs_certificate()
        .subject_public_key_info()
        .subject_public_key
        .as_bytes()
        .ok_or(JwsError::BadLeafKey)
}

/// Verify `cert`'s signature under `issuer`'s key: name-link, declared-algorithm
/// assertion, then ECDSA-P384-SHA384 over the re-encoded TBS.
fn verify_cert_signature(cert: &Certificate, issuer: &Certificate) -> Result<(), JwsError> {
    use p384::ecdsa::signature::Verifier as _;
    use p384::ecdsa::{Signature, VerifyingKey};

    if cert.tbs_certificate().issuer() != issuer.tbs_certificate().subject() {
        return Err(JwsError::ChainNameMismatch);
    }
    // Asserted, not dispatched on — the certificate-level twin of the `alg`
    // guard. We verify with P-384/SHA-384 regardless; a chain declaring
    // anything else is refused rather than verified under our assumption.
    if cert.signature_algorithm().oid.to_string() != ECDSA_WITH_SHA384_OID {
        return Err(JwsError::UnsupportedCertAlgorithm);
    }

    let issuer_key = VerifyingKey::from_sec1_bytes(spki_bytes(issuer)?)
        .map_err(|_| JwsError::BadChainSignature)?;
    let tbs = cert
        .tbs_certificate()
        .to_der()
        .map_err(|_| JwsError::BadCertificateEncoding)?;
    let sig_bytes = cert
        .signature()
        .as_bytes()
        .ok_or(JwsError::BadChainSignature)?;
    // Certificate signatures are DER-encoded ECDSA (unlike the raw r||s the
    // JWS body carries) — the two encodings inside one artifact.
    let sig = Signature::from_der(sig_bytes).map_err(|_| JwsError::BadChainSignature)?;
    issuer_key
        .verify(&tbs, &sig)
        .map_err(|_| JwsError::BadChainSignature)
}

/// Whether `cert` carries an extension with the given dotted OID.
fn has_extension(cert: &Certificate, oid: &str) -> bool {
    cert.tbs_certificate()
        .extensions()
        .is_some_and(|exts| exts.iter().any(|ext| ext.extn_id.to_string() == oid))
}
