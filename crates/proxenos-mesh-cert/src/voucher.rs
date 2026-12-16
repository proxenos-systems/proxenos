// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The relay-entitlement voucher (byzantion/10.1, ADR 0028 decision 3): a short
//! signed token proving that a given mesh — named by its root public key — is
//! entitled to a relay tier: PREMIUM (the paid relays) or BASIC (the free
//! relays, ADR 0028's 2026-10-15 amendment). The AGPL trust primitive the phase-10 billing
//! rail is built on; the commercial asset is the issuer *private key* + the
//! payment linkage (both `ee/`), never the mint/verify code, which lives here.
//!
//! **The inverted trust direction is the one novelty.** The crate's other
//! root-signed artifacts (cert / snapshot / revocation) are signed by the
//! authority they *name* — the signer IS the trust anchor. A voucher is signed
//! by a **Proxenos issuer key**, and the mesh root it entitles
//! ([`RelayVoucherPayload::root_pub_sec1`]) is **payload data**, not the signer.
//! Verification therefore selects the signer from a *plural* pinned issuer-key
//! set (rotation = pin both, rotate mint, unpin old) rather than byte-comparing
//! a single anchor.
//!
//! Everything else blends two already-hardened patterns in this crate: the
//! P-256 / RFC 6979 signing + external-custody signing-bytes/assemble seam from
//! [`crate::MeshRoot`] / [`crate::external_cert_signing_bytes`], and the
//! `Verified*`-no-public-constructor + guarded-clock-free-mint discipline from
//! the [`crate::VerifiedEnvelope`] module. The signature covers
//! [`VOUCHER_DOMAIN_LABEL`]` || payload_bytes` (the [`crate::labeled`] idiom —
//! `future/0042`'s per-type, per-version domain separation), so a voucher
//! signature can never be confused with any other artifact this key signs.
//!
//! ADR 0019 decision 2 is upheld: the voucher is a **parallel** artifact that
//! never reads — or rides — the membership snapshot.
//!
//! Two `sha2` uses, neither on the signature-trust path (which stays byte-exact
//! P-256 over full SEC1 keys): [`RelayVoucherPayload::issuer_key_id`] is an
//! 8-byte SHA-256 prefix — a *selector* into the pinned set, never a key (a
//! forged id just picks a key the forger cannot sign under); and
//! [`VerifiedVoucher::root_pub_hash`] is a derived identifier (the 10.2 slot
//! key), the same `SHA-256(SEC1)` recipe the app renders as a root fingerprint.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use prost::Message;
use sha2::{Digest, Sha256};

/// The voucher-format version this crate mints and validates. Trust-affecting
/// evolution is a new version WITH a new [`VOUCHER_DOMAIN_LABEL`] — unknown
/// versions are refused BY NAME, never silently ignored (the
/// [`crate::FORMAT_VERSION`] discipline).
pub const VOUCHER_FORMAT_VERSION: u32 = 1;

/// The maximum voucher-token length, in base64url characters, checked by
/// [`decode_token`] before any decode (`owed/release-readiness/t8/06`). A token
/// over it is [`VoucherError::Malformed`], so the reason vocabulary is unchanged.
/// Today's widest voucher is 171 bytes, 228 characters
/// (`voucher_token_cap_derivation` in this module's tests). The cap equals the
/// free path's [`crate::CONNECT_TOKEN_MAX_LEN`], whose token carries a whole
/// voucher and a cert, so a voucher that rides a free relay's connect token also
/// passes a paid relay. It is its own constant all the same: a change to one is a
/// decision about that one.
///
/// Room to grow. A longer voucher up to the cap, about 18 times today's widest,
/// decodes on every relay and installed seat already deployed, so growth inside
/// it needs no redeploy first. Only a token past the cap would: that change
/// ships a higher cap to the relays and to the installed seats (a seat decodes
/// its cached voucher, `proxenos-mesh`'s `decode_voucher_payload`) before any
/// issuer mints one. A new `format_version` is a separate matter: every deployed
/// relay refuses it by name ([`verify_voucher`]) whatever its length, so it
/// ships its verifiers first, cap or no cap.
pub const VOUCHER_TOKEN_MAX_LEN: usize = 4096;

/// The domain-separation label for voucher-format v1: the signed bytes are
/// **`VOUCHER_DOMAIN_LABEL || payload_bytes`**, never the bare payload (the
/// [`crate::CERT_DOMAIN_LABEL`] pattern). The trailing NUL is part of the
/// label; it is **append-only-versioned** — a v2 gets a NEW `…-v2\0` constant,
/// never an edit here.
pub const VOUCHER_DOMAIN_LABEL: &[u8] = b"proxenos-relay-voucher-v1\0";

/// [`RelayVoucherPayload::tier`] discriminant: the PREMIUM relay tier (the
/// paid relays; named PAID until 2026-10-15). A closed enum by convention (bare
/// `u32` + these consts, never a prost `enumeration`, so an unknown
/// discriminant is refused, not silently defaulted to zero); values are
/// append-only, and every one is `≥ 1` so the proto3 default (0, omitted on the
/// wire) reads as "unknown ⇒ reject".
pub const VOUCHER_TIER_PREMIUM: u32 = 1;

/// [`RelayVoucherPayload::tier`] discriminant: the BASIC relay tier (the free
/// relays; ADR 0028 binding rule 14, ruled 2026-10-15: value 2 under the
/// existing v1 label). Only [`verify_basic_voucher`] accepts it;
/// [`verify_voucher`] refuses it as [`VoucherError::UnknownTier`], so a BASIC
/// voucher can never pass a PREMIUM gate (binding rule 13).
pub const VOUCHER_TIER_BASIC: u32 = 2;

/// The tiers a voucher may be minted for. Each verify function admits exactly
/// one of them.
fn mintable_tier(tier: u32) -> bool {
    tier == VOUCHER_TIER_PREMIUM || tier == VOUCHER_TIER_BASIC
}

/// The hard maximum validity window (30 days) — the FORMAT ceiling, enforced at
/// mint AND re-enforced at verify. This is *not* the operational validity:
/// `ee/entitlementd` (10.3) mints ~7-day vouchers well inside this ceiling
/// (ADR 0028 decision 7's {7 d / daily / 24 h} triple); 30 d is deliberately
/// generous structural headroom.
pub const VOUCHER_MAX_VALIDITY_SECS: u64 = 30 * 24 * 3600;

/// Forward clock-skew tolerance on `issued_at` (300 s): a voucher minted by an
/// entitlement service whose clock runs slightly ahead still verifies
/// (`issued_at ≤ now + skew`); anything further ahead is `not_yet_valid`.
pub const VOUCHER_FORWARD_SKEW_SECS: u64 = 300;

/// The signed body of a relay-entitlement voucher. Canonical bytes =
/// `encode_to_vec()` (the [`crate::CertPayload`] discipline). Field tags are
/// **append-only from birth**; the format is golden-vectored in `tests/vectors/`.
#[derive(Clone, PartialEq, Message)]
pub struct RelayVoucherPayload {
    /// See [`VOUCHER_FORMAT_VERSION`]. Stamped by [`mint_voucher`] /
    /// [`voucher_signing_bytes`], never the caller.
    #[prost(uint32, tag = "1")]
    pub format_version: u32,
    /// The FULL 65-byte uncompressed SEC1 public key of the mesh root this
    /// voucher entitles — **payload data** (which mesh), NOT the signer. Carried
    /// in full (not a hash) so the multi-tenant slot is self-bootstrapping from
    /// the voucher alone; [`VerifiedVoucher::root_pub_hash`] derives the slot
    /// key. Verification requires exactly 65 bytes (a 33-byte compressed key
    /// would hash differently — see [`VerifiedVoucher::root_pub_hash`]).
    #[prost(bytes = "vec", tag = "2")]
    pub root_pub_sec1: Vec<u8>,
    /// The entitled tier — a closed enum ([`VOUCHER_TIER_PREMIUM`],
    /// [`VOUCHER_TIER_BASIC`]); an unknown value is refused at mint and verify,
    /// and each verify function admits only its own tier (fail closed).
    #[prost(uint32, tag = "3")]
    pub tier: u32,
    /// Validity lower bound (unix seconds; [`VOUCHER_FORWARD_SKEW_SECS`] forward
    /// tolerance).
    #[prost(uint64, tag = "4")]
    pub issued_at_unix: u64,
    /// Validity upper bound (unix seconds, **exclusive**: valid while
    /// `now < expires_at_unix` — the [`crate::CapabilityEnvelopePayload`] grain).
    #[prost(uint64, tag = "5")]
    pub expires_at_unix: u64,
    /// An 8-byte SHA-256 prefix of the issuing Proxenos key's SEC1 bytes — a
    /// *selector* into the verifier's pinned issuer-key set (JWT-`kid`
    /// discipline), **never a key**: you cannot verify a signature against an
    /// 8-byte hash, so a forged id only selects a pinned key the forger cannot
    /// sign under. Stamped from the signing key, never caller-supplied.
    #[prost(bytes = "vec", tag = "6")]
    pub issuer_key_id: Vec<u8>,
}

/// A relay voucher = the canonical payload bytes + the P-256 issuer signature
/// over [`VOUCHER_DOMAIN_LABEL`]` || payload` (the `{payload, signature}`
/// container idiom of [`crate::DeviceCert`] — but the signer is the issuer, not
/// the mesh root, so the field is `signature`, not `root_sig`).
#[derive(Clone, PartialEq, Message)]
pub struct RelayVoucher {
    /// Canonical [`RelayVoucherPayload`] bytes (the payload half of the signed
    /// message; the signature covers the domain label too).
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    /// The 64-byte `r||s` P-256/ECDSA signature by the Proxenos issuer key over
    /// `VOUCHER_DOMAIN_LABEL || payload`.
    #[prost(bytes = "vec", tag = "2")]
    pub signature: Vec<u8>,
}

/// A Proxenos issuer signing key (P-256, RFC 6979 deterministic) — the software
/// signer for [`mint_voucher`]. Semantically the *issuer*, NOT a mesh root: a
/// voucher it signs entitles some *other* key's mesh. Deliberately opaque: no
/// secret accessor, `Debug` redacts to the public half (the [`crate::MeshRoot`]
/// shape with the [`crate::CapabilityKey`] `Debug` hardening added).
///
/// `ee/entitlementd`'s KMS/HSM signer uses the external
/// [`voucher_signing_bytes`] / [`assemble_voucher`] seam instead — this type is
/// the software default (a key-file loader is [`VoucherIssuerKey::from_seed`]).
pub struct VoucherIssuerKey {
    signing: SigningKey,
}

impl std::fmt::Debug for VoucherIssuerKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let pk = self.public_sec1();
        write!(
            f,
            "VoucherIssuerKey(pub={})",
            pk.iter().fold(String::with_capacity(130), |mut s, b| {
                use std::fmt::Write as _;
                let _ = write!(s, "{b:02x}");
                s
            })
        )
    }
}

impl VoucherIssuerKey {
    /// Generate a fresh software issuer key.
    pub fn generate() -> Self {
        Self {
            signing: <SigningKey as p256::elliptic_curve::Generate>::generate(),
        }
    }

    /// Rebuild from a 32-byte scalar seed (the key-file artifact form). Returns
    /// `None` if the bytes are not a valid P-256 scalar (zero or ≥ the group
    /// order) — a corrupt key file must not panic. The caller owns seed hygiene.
    pub fn from_seed(seed: &[u8; 32]) -> Option<Self> {
        SigningKey::from_slice(seed)
            .ok()
            .map(|signing| Self { signing })
    }

    /// The 65-byte uncompressed SEC1 public key — what a relay pins to verify
    /// vouchers this key signs, and the preimage of [`Self::issuer_key_id`].
    pub fn public_sec1(&self) -> Vec<u8> {
        self.signing.verifying_key().to_sec1_bytes().to_vec()
    }

    /// The 8-byte selector this key stamps into
    /// [`RelayVoucherPayload::issuer_key_id`] — `SHA-256(public_sec1())[..8]`.
    pub fn issuer_key_id(&self) -> [u8; 8] {
        issuer_key_id_of(&self.public_sec1())
    }
}

/// Why a voucher failed mint-time validation or verification. Variants map
/// **1:1 onto the append-only reason strings** ([`VoucherError::reason`]) — the
/// vocabulary the relay gate (10.2) composes the `entitlement:` wire grammar
/// from; frozen from birth (the [`crate::EnvelopeError`] discipline).
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum VoucherError {
    /// The payload's `format_version` is not one this validator implements —
    /// refused BY NAME (the version gate runs before the signature check, so a
    /// wrong version never surfaces as a bad signature).
    #[error("unsupported voucher format_version")]
    UnsupportedVersion,
    /// The payload bytes do not decode, a base64url token does not decode into
    /// a [`RelayVoucher`] ([`decode_token`]), or the validity window is empty or
    /// inverted (`expires_at ≤ issued_at`, checked without wrap). A well-behaved
    /// issuer never emits any of these.
    #[error("malformed voucher")]
    Malformed,
    /// No pinned issuer key's `SHA-256` prefix matches the voucher's
    /// `issuer_key_id` (covers an empty pinned set, and an unparseable pinned
    /// key that would otherwise have matched).
    #[error("voucher issuer is not in the pinned set")]
    UnknownIssuer,
    /// A caller-supplied issuer public key ([`voucher_signing_bytes`]) does not
    /// parse as a SEC1 P-256 point — a builder must not emit bytes that can
    /// never verify (distinct from [`Self::BadRootKey`], the *subject* key).
    #[error("bad voucher issuer key")]
    BadIssuerKey,
    /// The signature bytes are not a well-formed 64-byte `r||s` — distinct from
    /// [`Self::BadSignature`] (a well-formed but non-verifying signature).
    #[error("bad voucher signature encoding")]
    BadSignatureEncoding,
    /// A pinned issuer key's id-prefix matched but the signature did not verify
    /// under it — a wrong signer or a tampered voucher.
    #[error("bad voucher signature")]
    BadSignature,
    /// The payload's `root_pub_sec1` is not a full 65-byte uncompressed SEC1
    /// point. Validated AFTER the signature (it is signed subject data, so this
    /// is only ever an issuer bug, never attacker-reachable) but before the
    /// value is trusted — a 33-byte compressed key parses yet hashes
    /// differently, so the length is checked, not merely "parses".
    #[error("bad voucher root key")]
    BadRootKey,
    /// The `tier` is not the tier the operation admits: at mint, neither
    /// [`VOUCHER_TIER_PREMIUM`] nor [`VOUCHER_TIER_BASIC`]; at verify, not the
    /// verify function's own tier — fail closed. A tier mismatch and a truly
    /// unknown value are deliberately the SAME refusal (ADR 0028 binding rule
    /// 1, "one generic refusal").
    #[error("unknown voucher tier")]
    UnknownTier,
    /// `issued_at` is more than [`VOUCHER_FORWARD_SKEW_SECS`] in the future.
    #[error("voucher not yet valid")]
    NotYetValid,
    /// `now` has reached `expires_at` (the bound is exclusive).
    #[error("voucher expired")]
    Expired,
    /// The validity window is empty/inverted, or exceeds
    /// [`VOUCHER_MAX_VALIDITY_SECS`] — refused at mint and re-enforced at verify.
    #[error("voucher validity window exceeds the hard maximum")]
    ValidityWindowExceedsMax,
    /// [`assemble_voucher`] was handed signing bytes that do not carry the
    /// voucher domain label (a stale or cross-typed signer output).
    #[error("voucher signing bytes carry the wrong label")]
    SigningBytesLabelMismatch,
}

impl VoucherError {
    /// The append-only reason string — the vocabulary 10.2 folds into the
    /// `entitlement:` wire grammar. Strings are frozen from birth; a new failure
    /// mode is a NEW variant + string, never a rename.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::UnsupportedVersion => "unsupported_version",
            Self::Malformed => "malformed",
            Self::UnknownIssuer => "unknown_issuer",
            Self::BadIssuerKey => "bad_issuer_key",
            Self::BadSignatureEncoding => "bad_signature_encoding",
            Self::BadSignature => "bad_signature",
            Self::BadRootKey => "bad_root_key",
            Self::UnknownTier => "unknown_tier",
            Self::NotYetValid => "not_yet_valid",
            Self::Expired => "expired",
            Self::ValidityWindowExceedsMax => "validity_window_exceeds_max",
            Self::SigningBytesLabelMismatch => "signing_bytes_label_mismatch",
        }
    }
}

/// The 8-byte issuer selector for a SEC1 public key: `SHA-256(pub_sec1)[..8]`.
/// A non-authoritative hint into the pinned set — the full pinned key does the
/// signature verifying.
///
/// Public so an operator-facing loader (agora's `issuer_pubs` pinning) can log
/// which pin it holds: the id is exactly what a voucher's `issuer_key_id` is
/// matched against, so it is the one value that makes a `unknown_issuer` denial
/// diagnosable from a startup line. Feed it the SAME bytes the pin artifact
/// carries — see [`valid_pub_sec1`] for why the form matters.
pub fn issuer_key_id_of(pub_sec1: &[u8]) -> [u8; 8] {
    let digest = Sha256::digest(pub_sec1);
    let mut id = [0u8; 8];
    id.copy_from_slice(&digest[..8]);
    id
}

/// A P-256 public key in a voucher — root or issuer — must be the FULL 65-byte
/// uncompressed SEC1 form AND a valid point. Both gates, always:
/// [`VerifyingKey::from_sec1_bytes`] also accepts a 33-byte compressed key, and
/// every identity this crate derives from these bytes is a hash OF them, so the
/// compressed form of the same key is a different identity:
///
/// - a compressed `root_pub_sec1` hashes to a different [`root_pub_hash`] — a
///   10.2 slot key that never matches the mesh's membership root (a silent
///   isolation bug);
/// - a compressed ISSUER key hashes to a different [`issuer_key_id_of`], so a
///   correctly-signed voucher carries a selector that can never match the pin
///   the relay holds — every seat denied `unknown_issuer` with nothing visibly
///   wrong at either end.
///
/// The length is the load-bearing half.
pub fn valid_pub_sec1(bytes: &[u8]) -> bool {
    bytes.len() == 65 && VerifyingKey::from_sec1_bytes(bytes).is_ok()
}

/// Shape-check a payload's validity window — the `expires - issued` bound only,
/// shared by mint and verify (the [`crate::verify_cert`] discipline; an exact
/// mirror of the envelope module's `check_shape`). It deliberately does NOT
/// touch `tier` (checked inline at each site, the cert-idiom for enum
/// discriminants) or the key lengths (a separate gate).
fn check_voucher_shape(payload: &RelayVoucherPayload) -> Result<(), VoucherError> {
    let window = payload
        .expires_at_unix
        .checked_sub(payload.issued_at_unix)
        .ok_or(VoucherError::Malformed)?;
    if window == 0 {
        return Err(VoucherError::Malformed);
    }
    if window > VOUCHER_MAX_VALIDITY_SECS {
        return Err(VoucherError::ValidityWindowExceedsMax);
    }
    Ok(())
}

/// Mint a voucher over `payload`, signed by `key` (the software issuer). Stamps
/// [`VOUCHER_FORMAT_VERSION`] and `issuer_key_id` (from `key` — the mint, not
/// the caller, owns both), and refuses at the source what a well-behaved issuer
/// never emits: a `tier` that is neither PREMIUM nor BASIC, a non-65-byte `root_pub_sec1`, or a validity
/// window that is empty/inverted or over [`VOUCHER_MAX_VALIDITY_SECS`].
///
/// Timestamps are the caller's (`issued_at_unix` = the caller's now) — this
/// crate stays clock-free, which is what makes the golden vectors byte-stable.
pub fn mint_voucher(
    key: &VoucherIssuerKey,
    mut payload: RelayVoucherPayload,
) -> Result<RelayVoucher, VoucherError> {
    payload.format_version = VOUCHER_FORMAT_VERSION;
    payload.issuer_key_id = key.issuer_key_id().to_vec();
    if !mintable_tier(payload.tier) {
        return Err(VoucherError::UnknownTier);
    }
    if !valid_pub_sec1(&payload.root_pub_sec1) {
        return Err(VoucherError::BadRootKey);
    }
    check_voucher_shape(&payload)?;
    let bytes = payload.encode_to_vec();
    let sig: Signature = key
        .signing
        .sign(&crate::labeled(VOUCHER_DOMAIN_LABEL, &bytes));
    Ok(RelayVoucher {
        payload: bytes,
        signature: sig.to_bytes().to_vec(),
    })
}

/// Build the canonical, ready-to-sign SIGNING BYTES for an EXTERNAL voucher
/// signer (`ee/entitlementd`'s KMS/HSM path) — [`mint_voucher`]'s stamping with
/// the signature factored out, so the trust logic stays here and only the
/// signature happens on the platform side. The [`crate::external_cert_signing_bytes`]
/// idiom.
///
/// Force-stamps `format_version` + `issuer_key_id` (from `issuer_pub_sec1`, the
/// external signer's own public key — the self-attestation contract: the
/// external signature MUST be by the key whose SEC1 bytes these are, or the
/// voucher will not verify) and runs the same validation as [`mint_voucher`];
/// fails fast ([`VoucherError::BadIssuerKey`]) on an issuer key that is not a
/// full 65-byte SEC1 point ([`valid_pub_sec1`] — the same gate the root key
/// gets, because [`mint_voucher`] always stamps the id from the 65-byte form
/// and a compressed key would stamp one no pin can match). Returns
/// `VOUCHER_DOMAIN_LABEL || payload_bytes` — the exact message to sign
/// (P-256/ECDSA, 64-byte `r||s`); reattach with [`assemble_voucher`].
///
/// Note: over the same payload + issuer, this and [`mint_voucher`] produce
/// **byte-identical** signing bytes (unlike the cert seam, which differs by the
/// provenance varint) — the load-bearing cross-workspace contract.
pub fn voucher_signing_bytes(
    mut payload: RelayVoucherPayload,
    issuer_pub_sec1: &[u8],
) -> Result<Vec<u8>, VoucherError> {
    if !valid_pub_sec1(issuer_pub_sec1) {
        return Err(VoucherError::BadIssuerKey);
    }
    payload.format_version = VOUCHER_FORMAT_VERSION;
    payload.issuer_key_id = issuer_key_id_of(issuer_pub_sec1).to_vec();
    if !mintable_tier(payload.tier) {
        return Err(VoucherError::UnknownTier);
    }
    if !valid_pub_sec1(&payload.root_pub_sec1) {
        return Err(VoucherError::BadRootKey);
    }
    check_voucher_shape(&payload)?;
    Ok(crate::labeled(
        VOUCHER_DOMAIN_LABEL,
        &payload.encode_to_vec(),
    ))
}

/// Assemble a [`RelayVoucher`] from externally-produced parts: the exact bytes
/// [`voucher_signing_bytes`] returned and the platform's 64-byte `r||s`
/// signature over them. Validates + strips the known label (marshaling, not
/// trust — a mismatched label means a stale or cross-typed signer output) and
/// stores the bare payload; every trust decision stays in [`verify_voucher`].
pub fn assemble_voucher(
    signing_bytes: Vec<u8>,
    sig64: Vec<u8>,
) -> Result<RelayVoucher, VoucherError> {
    let payload = signing_bytes
        .strip_prefix(VOUCHER_DOMAIN_LABEL)
        .ok_or(VoucherError::SigningBytesLabelMismatch)?
        .to_vec();
    Ok(RelayVoucher {
        payload,
        signature: sig64,
    })
}

/// The mesh-root fingerprint: `SHA-256` over the 65-byte SEC1 public key. The
/// external root identifier — the app's root-fingerprint recipe AND the
/// byzantion/10.2 multi-tenant relay slot key. Single-sourced here so a
/// coordinator fetch's authority claim hashes to the SAME slot that a verified
/// voucher's [`VerifiedVoucher::root_pub_hash`] names (the relay↔coordinator
/// join is byte-exact by construction, never two copies of the recipe).
pub fn root_pub_hash(pub_sec1: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(pub_sec1);
    let mut hash = [0u8; 32];
    hash.copy_from_slice(&digest);
    hash
}

/// The result of a successful [`verify_voucher`]: the verified payload, exposed
/// read-only. **No public constructor** — only verification builds one (the
/// [`crate::VerifiedEnvelope`] discipline), so holding a `VerifiedVoucher` IS
/// the evidence that the voucher verified against the pinned issuer set at the
/// supplied clock.
#[derive(Debug)]
pub struct VerifiedVoucher {
    payload: RelayVoucherPayload,
}

impl VerifiedVoucher {
    /// The FULL 65-byte SEC1 public key of the entitled mesh root.
    pub fn root_pub_sec1(&self) -> &[u8] {
        &self.payload.root_pub_sec1
    }

    /// The 32-byte `SHA-256(root_pub_sec1)` — the external identifier / 10.2
    /// multi-tenant slot key. Byte-identical to the app's root-fingerprint
    /// recipe (`SHA-256` over the same 65-byte SEC1 bytes); a display layer may
    /// truncate, but the slot key is the full digest.
    pub fn root_pub_hash(&self) -> [u8; 32] {
        root_pub_hash(&self.payload.root_pub_sec1)
    }

    /// The entitled tier ([`VOUCHER_TIER_PREMIUM`]).
    pub fn tier(&self) -> u32 {
        self.payload.tier
    }

    /// The validity upper bound (unix seconds, exclusive).
    pub fn expires_at_unix(&self) -> u64 {
        self.payload.expires_at_unix
    }
}

/// Verify a voucher against the verifier's `issuers` (a plural pinned set of
/// SEC1 issuer public keys) at `now_unix` — offline, stateless, fail-closed, in
/// order:
///
/// 1. the payload decodes ([`VoucherError::Malformed`]) and its `format_version`
///    is known ([`VoucherError::UnsupportedVersion`] — checked BEFORE the
///    signature, so a wrong version refuses by name);
/// 2. the signature bytes are well-formed 64-byte `r||s`
///    ([`VoucherError::BadSignatureEncoding`]) and some pinned key whose
///    `SHA-256` prefix equals `issuer_key_id` verifies it over
///    [`VOUCHER_DOMAIN_LABEL`]` || payload` — every prefix-matching (parseable)
///    pinned key is tried, so an 8-byte collision never denies a legit mesh; no
///    prefix match ⇒ [`VoucherError::UnknownIssuer`], prefix match but no
///    verifying key ⇒ [`VoucherError::BadSignature`];
/// 3. `root_pub_sec1` is a full 65-byte SEC1 point
///    ([`VoucherError::BadRootKey`]);
/// 4. `tier` is [`VOUCHER_TIER_PREMIUM`] ([`VoucherError::UnknownTier`] —
///    a BASIC voucher included: [`verify_basic_voucher`] is its one verifier);
/// 5. the validity window is within [`VOUCHER_MAX_VALIDITY_SECS`]
///    ([`VoucherError::ValidityWindowExceedsMax`]);
/// 6. `now` sits inside the window ([`VoucherError::NotYetValid`] /
///    [`VoucherError::Expired`], the exclusive upper bound).
///
/// The signature is checked over the RECEIVED payload bytes exactly as
/// carried — never a re-encoding — so a signature-covered unknown payload
/// field verifies and is semantically inert (mint services and relay gates
/// update on their own cadences).
pub fn verify_voucher(
    voucher: &RelayVoucher,
    issuers: &[&[u8]],
    now_unix: u64,
) -> Result<VerifiedVoucher, VoucherError> {
    let payload = verify_for_tier(voucher, issuers, now_unix, VOUCHER_TIER_PREMIUM)?;
    Ok(VerifiedVoucher { payload })
}

/// The result of a successful [`verify_basic_voucher`]: a BASIC voucher's
/// verified payload, exposed read-only. A DISTINCT type from
/// [`VerifiedVoucher`] (ADR 0028 binding rule 13), so a PREMIUM gate that takes
/// a `VerifiedVoucher` cannot compile against a BASIC voucher:
///
/// ```compile_fail,E0308
/// // If this ever compiles, a BASIC voucher can reach a PREMIUM gate.
/// use proxenos_mesh_cert::{VerifiedBasicVoucher, VerifiedVoucher};
///
/// fn premium_gate(_: &VerifiedVoucher) {}
/// fn admit(basic: &VerifiedBasicVoucher) {
///     premium_gate(basic);
/// }
/// ```
///
/// **No public constructor** — only [`verify_basic_voucher`] builds one (the
/// [`VerifiedVoucher`] discipline):
///
/// ```compile_fail,E0451
/// // If this ever compiles, a VerifiedBasicVoucher is no longer evidence.
/// use proxenos_mesh_cert::{RelayVoucherPayload, VerifiedBasicVoucher};
///
/// let _ = VerifiedBasicVoucher { payload: RelayVoucherPayload::default() };
/// ```
#[derive(Debug)]
pub struct VerifiedBasicVoucher {
    payload: RelayVoucherPayload,
}

impl VerifiedBasicVoucher {
    /// The FULL 65-byte SEC1 public key of the entitled mesh root.
    pub fn root_pub_sec1(&self) -> &[u8] {
        &self.payload.root_pub_sec1
    }

    /// The 32-byte `SHA-256(root_pub_sec1)` — the root fingerprint
    /// ([`root_pub_hash`]).
    pub fn root_pub_hash(&self) -> [u8; 32] {
        root_pub_hash(&self.payload.root_pub_sec1)
    }

    /// The validity upper bound (unix seconds, exclusive).
    pub fn expires_at_unix(&self) -> u64 {
        self.payload.expires_at_unix
    }
}

/// Verify a BASIC voucher: [`verify_voucher`]'s six ordered checks, with step 4
/// admitting [`VOUCHER_TIER_BASIC`] only — a PREMIUM voucher is refused as
/// [`VoucherError::UnknownTier`], exactly as `verify_voucher` refuses a BASIC
/// one (ADR 0028 binding rules 13 and 14). `issuers` is the BASIC issuer set,
/// which a free box pins and a paid box never does; the tier check is the
/// second, independent layer.
pub fn verify_basic_voucher(
    voucher: &RelayVoucher,
    issuers: &[&[u8]],
    now_unix: u64,
) -> Result<VerifiedBasicVoucher, VoucherError> {
    let payload = verify_for_tier(voucher, issuers, now_unix, VOUCHER_TIER_BASIC)?;
    Ok(VerifiedBasicVoucher { payload })
}

/// The one verifier behind [`verify_voucher`] and [`verify_basic_voucher`]: the
/// two differ ONLY in `tier`, so no check can drift between them.
fn verify_for_tier(
    voucher: &RelayVoucher,
    issuers: &[&[u8]],
    now_unix: u64,
    tier: u32,
) -> Result<RelayVoucherPayload, VoucherError> {
    // 1. decode + version gate (before the signature: the crate::verify_cert
    //    lesson — under labeled signing a wrong version otherwise surfaces as a
    //    bad signature; refuse it by name).
    let payload = RelayVoucherPayload::decode(voucher.payload.as_slice())
        .map_err(|_| VoucherError::Malformed)?;
    if payload.format_version != VOUCHER_FORMAT_VERSION {
        return Err(VoucherError::UnsupportedVersion);
    }

    // 2. issuer selection + signature. The signature encoding is checked once
    //    (it is one signature). Then try every pinned key whose id-prefix
    //    matches AND parses — the id is a hint, the signature is the authority.
    let sig = Signature::from_slice(&voucher.signature)
        .map_err(|_| VoucherError::BadSignatureEncoding)?;
    let msg = crate::labeled(VOUCHER_DOMAIN_LABEL, &voucher.payload);
    let mut prefix_matched = false;
    let mut verified = false;
    for pinned in issuers {
        if issuer_key_id_of(pinned).as_slice() != payload.issuer_key_id.as_slice() {
            continue;
        }
        let Ok(vk) = VerifyingKey::from_sec1_bytes(pinned) else {
            continue; // unparseable pinned key: not a usable issuer, skip
        };
        prefix_matched = true;
        if vk.verify(&msg, &sig).is_ok() {
            verified = true;
            break;
        }
    }
    if !verified {
        return Err(if prefix_matched {
            VoucherError::BadSignature
        } else {
            VoucherError::UnknownIssuer
        });
    }

    // 3–6. the semantic guards, on the now-authenticated payload.
    if !valid_pub_sec1(&payload.root_pub_sec1) {
        return Err(VoucherError::BadRootKey);
    }
    if payload.tier != tier {
        return Err(VoucherError::UnknownTier);
    }
    check_voucher_shape(&payload)?;
    if payload.issued_at_unix > now_unix.saturating_add(VOUCHER_FORWARD_SKEW_SECS) {
        return Err(VoucherError::NotYetValid);
    }
    if now_unix >= payload.expires_at_unix {
        return Err(VoucherError::Expired);
    }

    Ok(payload)
}

/// Encode a voucher as a base64url-no-pad token (~220 chars) — the carriage
/// form presented connect-time as a Bearer token. `URL_SAFE_NO_PAD` is the ONLY
/// encoding correct on both of iroh-relay's carriages: the header, and the
/// `?token=` query-parameter fallback, where `STANDARD`'s `+` decodes as a space
/// and `=` padding is hostile.
pub fn encode_token(voucher: &RelayVoucher) -> String {
    URL_SAFE_NO_PAD.encode(voucher.encode_to_vec())
}

/// Decode a base64url-no-pad token back into a [`RelayVoucher`]. Kept SEPARATE
/// from [`verify_voucher`]: the seat (10.5) decodes for display without
/// verifying (it pins no issuer key). Does NOT verify — [`verify_voucher`] is
/// the one validator. A token over [`VOUCHER_TOKEN_MAX_LEN`] is refused before
/// the base64 step, so no caller decodes one.
pub fn decode_token(token: &str) -> Result<RelayVoucher, VoucherError> {
    if token.len() > VOUCHER_TOKEN_MAX_LEN {
        return Err(VoucherError::Malformed);
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(token)
        .map_err(|_| VoucherError::Malformed)?;
    RelayVoucher::decode(bytes.as_slice()).map_err(|_| VoucherError::Malformed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Signer;
    use p256::ecdsa::{Signature, SigningKey};

    const NOW: u64 = 1_800_000_000;

    fn issuer() -> VoucherIssuerKey {
        VoucherIssuerKey::from_seed(&[0x11u8; 32]).unwrap()
    }

    /// A fixed, valid 65-byte SEC1 mesh root (the voucher's SUBJECT — a mesh
    /// root, distinct from the issuer). Built from a raw P-256 key: a mesh root
    /// is not a `VoucherIssuerKey`.
    fn root_pub() -> Vec<u8> {
        SigningKey::from_slice(&[0x55u8; 32])
            .unwrap()
            .verifying_key()
            .to_sec1_bytes()
            .to_vec()
    }

    fn valid_payload() -> RelayVoucherPayload {
        RelayVoucherPayload {
            format_version: 0, // stamped by mint
            root_pub_sec1: root_pub(),
            tier: VOUCHER_TIER_PREMIUM,
            issued_at_unix: NOW - 3600,
            expires_at_unix: NOW - 3600 + 7 * 24 * 3600,
            issuer_key_id: vec![], // stamped by mint
        }
    }

    /// Sign a payload WITHOUT the mint-time stamping/validation — to build
    /// vouchers a well-behaved issuer never emits (the `sign_raw_for_tests`
    /// pattern). Signs under the correct label, so exactly the perturbed
    /// semantics are under test.
    fn sign_raw_voucher(key: &VoucherIssuerKey, payload: &RelayVoucherPayload) -> RelayVoucher {
        let bytes = payload.encode_to_vec();
        let sig: Signature = key
            .signing
            .sign(&crate::labeled(VOUCHER_DOMAIN_LABEL, &bytes));
        RelayVoucher {
            payload: bytes,
            signature: sig.to_bytes().to_vec(),
        }
    }

    fn pin(key: &VoucherIssuerKey) -> Vec<u8> {
        key.public_sec1()
    }

    #[test]
    fn verified_accessors_report_the_payload_not_a_constant() {
        // Only a direct construction can carry a non-paid tier: the verifier
        // refuses everything else, which would otherwise mask a constant-1
        // accessor stub forever.
        let v = VerifiedVoucher {
            payload: RelayVoucherPayload {
                tier: 7,
                ..valid_payload()
            },
        };
        assert_eq!(v.tier(), 7);
    }

    #[test]
    fn mint_verify_round_trip_exposes_the_verified_fields() {
        let k = issuer();
        let voucher = mint_voucher(&k, valid_payload()).unwrap();
        let pinned = pin(&k);
        let verified = verify_voucher(&voucher, &[pinned.as_slice()], NOW).unwrap();
        assert_eq!(verified.root_pub_sec1(), root_pub().as_slice());
        assert_eq!(verified.tier(), VOUCHER_TIER_PREMIUM);
        assert_eq!(verified.expires_at_unix(), NOW - 3600 + 7 * 24 * 3600);
        // root_pub_hash IS SHA-256 over the raw 65-byte SEC1 (the app recipe).
        let mut want = [0u8; 32];
        want.copy_from_slice(&Sha256::digest(root_pub()));
        assert_eq!(verified.root_pub_hash(), want);
    }

    #[test]
    fn a_resigned_unknown_voucher_payload_field_verifies_with_known_field_semantics() {
        // The grant plane's payload compatibility rule at the voucher: an
        // unknown payload field the ISSUER signed verifies, with semantics
        // equal to the known-field decode — the mixed-version property between
        // the mint service and relay gates that update on their own cadence.
        // Pins the verifier against the two canonicalizing refactor shapes
        // (re-encode-then-verify, strict non-canonical refusal), either of
        // which would land green on every round-trip test because mint output
        // is canonical by construction.
        let k = issuer();
        let original = mint_voucher(&k, valid_payload()).unwrap();

        // Field 1000, wire type 2: key = (1000 << 3) | 2 = 8002 = varint
        // [0xC2, 0x3E], then a 3-byte body — far above every real payload tag.
        let mut appended = original.payload.clone();
        appended.extend_from_slice(&[0xC2, 0x3E, 0x03, 0xAA, 0xBB, 0xCC]);
        let sig: Signature = k
            .signing
            .sign(&crate::labeled(VOUCHER_DOMAIN_LABEL, &appended));
        let resigned = RelayVoucher {
            payload: appended,
            signature: sig.to_bytes().to_vec(),
        };

        let pinned = pin(&k);
        let verified = verify_voucher(&resigned, &[pinned.as_slice()], NOW)
            .expect("a signature-covered unknown payload field must verify");
        assert_eq!(verified.root_pub_sec1(), root_pub().as_slice());
        assert_eq!(verified.tier(), VOUCHER_TIER_PREMIUM);
        // "Semantically inert" made exact: the decode equals the known-field
        // decode, field for field.
        assert_eq!(
            RelayVoucherPayload::decode(resigned.payload.as_slice()).expect("decode"),
            RelayVoucherPayload::decode(original.payload.as_slice()).expect("decode"),
        );
    }

    #[test]
    fn mint_stamps_version_and_issuer_key_id() {
        let k = issuer();
        let mut p = valid_payload();
        p.format_version = 999; // the mint owns the version
        p.issuer_key_id = vec![0xAA; 8]; // and the id
        let voucher = mint_voucher(&k, p).unwrap();
        let decoded = RelayVoucherPayload::decode(voucher.payload.as_slice()).unwrap();
        assert_eq!(decoded.format_version, VOUCHER_FORMAT_VERSION);
        assert_eq!(decoded.issuer_key_id, k.issuer_key_id().to_vec());
    }

    #[test]
    fn issuer_key_id_is_the_sha256_prefix() {
        let k = issuer();
        assert_eq!(k.issuer_key_id(), issuer_key_id_of(&k.public_sec1()));
        assert_eq!(k.issuer_key_id()[..], Sha256::digest(k.public_sec1())[..8]);
    }

    #[test]
    fn signature_is_domain_separated_not_bare_or_cross_typed() {
        let k = issuer();
        let voucher = mint_voucher(&k, valid_payload()).unwrap();
        let pinned = pin(&k);

        // A signature over the BARE payload (no label) must be refused.
        let bare_sig: Signature = k.signing.sign(&voucher.payload);
        let bare = RelayVoucher {
            payload: voucher.payload.clone(),
            signature: bare_sig.to_bytes().to_vec(),
        };
        assert_eq!(
            verify_voucher(&bare, &[pinned.as_slice()], NOW).unwrap_err(),
            VoucherError::BadSignature
        );

        // A signature under the CERT label (cross-type) must be refused: the
        // voucher is a distinct label signed by the same P-256 algorithm.
        let cross_sig: Signature = k
            .signing
            .sign(&crate::labeled(crate::CERT_DOMAIN_LABEL, &voucher.payload));
        let cross = RelayVoucher {
            payload: voucher.payload.clone(),
            signature: cross_sig.to_bytes().to_vec(),
        };
        assert_eq!(
            verify_voucher(&cross, &[pinned.as_slice()], NOW).unwrap_err(),
            VoucherError::BadSignature
        );
    }

    #[test]
    fn mint_refuses_malformed_shapes_at_the_source() {
        let k = issuer();
        let compressed = SigningKey::from_slice(&[0x55u8; 32])
            .unwrap()
            .verifying_key()
            .to_sec1_point(true)
            .as_bytes()
            .to_vec();
        type Mutation = fn(&mut RelayVoucherPayload, &[u8]);
        let cases: &[(&str, Mutation, VoucherError)] = &[
            ("tier zero", |p, _| p.tier = 0, VoucherError::UnknownTier),
            // 2 is BASIC since 2026-10-15; 3 is the first unassigned value.
            ("tier unknown", |p, _| p.tier = 3, VoucherError::UnknownTier),
            (
                "compressed root",
                |p, c| p.root_pub_sec1 = c.to_vec(),
                VoucherError::BadRootKey,
            ),
            (
                "garbage root",
                |p, _| p.root_pub_sec1 = vec![0xEE; 65],
                VoucherError::BadRootKey,
            ),
            (
                "short root",
                |p, _| p.root_pub_sec1 = vec![0x04; 10],
                VoucherError::BadRootKey,
            ),
            (
                "zero window",
                |p, _| p.expires_at_unix = p.issued_at_unix,
                VoucherError::Malformed,
            ),
            (
                "inverted window",
                |p, _| p.expires_at_unix = p.issued_at_unix - 1,
                VoucherError::Malformed,
            ),
            (
                "over-max window",
                |p, _| p.expires_at_unix = p.issued_at_unix + VOUCHER_MAX_VALIDITY_SECS + 1,
                VoucherError::ValidityWindowExceedsMax,
            ),
        ];
        for (name, mutate, expected) in cases {
            let mut p = valid_payload();
            mutate(&mut p, &compressed);
            assert_eq!(
                mint_voucher(&k, p).unwrap_err(),
                *expected,
                "mint case {name:?}"
            );
        }
        // The max window itself is allowed (the bound is inclusive).
        let mut at_max = valid_payload();
        at_max.expires_at_unix = at_max.issued_at_unix + VOUCHER_MAX_VALIDITY_SECS;
        assert!(mint_voucher(&k, at_max).is_ok());
    }

    #[test]
    fn mint_and_signing_bytes_admit_exactly_the_two_tiers() {
        let k = issuer();
        for tier in [0, VOUCHER_TIER_PREMIUM, VOUCHER_TIER_BASIC, 3, u32::MAX] {
            let mut p = valid_payload();
            p.tier = tier;
            let known = tier == VOUCHER_TIER_PREMIUM || tier == VOUCHER_TIER_BASIC;
            assert_eq!(
                mint_voucher(&k, p.clone()).is_ok(),
                known,
                "mint tier {tier}"
            );
            assert_eq!(
                voucher_signing_bytes(p, &k.public_sec1()).is_ok(),
                known,
                "signing bytes tier {tier}"
            );
        }
    }

    #[test]
    fn basic_round_trip_and_each_verifier_admits_only_its_own_tier() {
        let k = issuer();
        let pinned = pin(&k);
        let mut p = valid_payload();
        p.tier = VOUCHER_TIER_BASIC;
        let basic = mint_voucher(&k, p).unwrap();
        let premium = mint_voucher(&k, valid_payload()).unwrap();

        let verified = verify_basic_voucher(&basic, &[pinned.as_slice()], NOW).unwrap();
        assert_eq!(verified.root_pub_sec1(), root_pub().as_slice());
        assert_eq!(verified.root_pub_hash(), root_pub_hash(&root_pub()));
        assert_eq!(verified.expires_at_unix(), NOW - 3600 + 7 * 24 * 3600);

        // The same issuer pinned on both sides: the tier alone refuses.
        assert_eq!(
            verify_voucher(&basic, &[pinned.as_slice()], NOW).unwrap_err(),
            VoucherError::UnknownTier
        );
        assert_eq!(
            verify_basic_voucher(&premium, &[pinned.as_slice()], NOW).unwrap_err(),
            VoucherError::UnknownTier
        );
    }

    #[test]
    fn basic_verify_runs_the_same_ordered_checks() {
        // verify_basic_voucher is verify_voucher with the tier swapped: every
        // other refusal keeps its name and its place in the order.
        let k = issuer();
        let pinned = pin(&k);
        let stamped = |tier: u32| {
            let mut p = valid_payload();
            p.format_version = VOUCHER_FORMAT_VERSION;
            p.issuer_key_id = k.issuer_key_id().to_vec();
            p.tier = tier;
            p
        };
        type Mutation = fn(&mut RelayVoucherPayload);
        let cases: &[(&str, Mutation, VoucherError)] = &[
            (
                "future version",
                |p| p.format_version = VOUCHER_FORMAT_VERSION + 1,
                VoucherError::UnsupportedVersion,
            ),
            ("zero tier", |p| p.tier = 0, VoucherError::UnknownTier),
            ("unassigned tier", |p| p.tier = 3, VoucherError::UnknownTier),
            (
                "short root",
                |p| p.root_pub_sec1 = vec![0x04; 10],
                VoucherError::BadRootKey,
            ),
            (
                "expired",
                |p| {
                    p.issued_at_unix = NOW - 7200;
                    p.expires_at_unix = NOW - 3600;
                },
                VoucherError::Expired,
            ),
            (
                "not yet valid",
                |p| {
                    p.issued_at_unix = NOW + VOUCHER_FORWARD_SKEW_SECS + 1;
                    p.expires_at_unix = NOW + 7200;
                },
                VoucherError::NotYetValid,
            ),
            (
                "over-max window",
                |p| p.expires_at_unix = p.issued_at_unix + VOUCHER_MAX_VALIDITY_SECS + 1,
                VoucherError::ValidityWindowExceedsMax,
            ),
            (
                // tier precedes expiry, as in ordering_tier_gate_precedes_expiry
                "premium and expired",
                |p| {
                    p.tier = VOUCHER_TIER_PREMIUM;
                    p.issued_at_unix = NOW - 7200;
                    p.expires_at_unix = NOW - 3600;
                },
                VoucherError::UnknownTier,
            ),
        ];
        for (name, mutate, expected) in cases {
            let mut p = stamped(VOUCHER_TIER_BASIC);
            mutate(&mut p);
            let v = sign_raw_voucher(&k, &p);
            assert_eq!(
                verify_basic_voucher(&v, &[pinned.as_slice()], NOW).unwrap_err(),
                *expected,
                "basic case {name:?}"
            );
        }
        // Issuer selection: no pin, then a prefix-matching wrong key.
        let v = sign_raw_voucher(&k, &stamped(VOUCHER_TIER_BASIC));
        assert_eq!(
            verify_basic_voucher(&v, &[], NOW).unwrap_err(),
            VoucherError::UnknownIssuer
        );
        let other = VoucherIssuerKey::from_seed(&[0x22u8; 32]).unwrap();
        let forged = sign_raw_voucher(&other, &stamped(VOUCHER_TIER_BASIC));
        assert_eq!(
            verify_basic_voucher(&forged, &[pinned.as_slice()], NOW).unwrap_err(),
            VoucherError::BadSignature
        );
    }

    #[test]
    fn verify_refusal_matrix() {
        let k = issuer();
        let pinned = pin(&k);
        let compressed = SigningKey::from_slice(&[0x55u8; 32])
            .unwrap()
            .verifying_key()
            .to_sec1_point(true)
            .as_bytes()
            .to_vec();
        assert!(
            VerifyingKey::from_sec1_bytes(&compressed).is_ok() && compressed.len() == 33,
            "the compressed key must PARSE — the guard is length, not parseability"
        );

        // (name, mutate payload after it is otherwise valid+stamped, expected)
        type Mutation = fn(&mut RelayVoucherPayload, &[u8]);
        let cases: &[(&str, Mutation, VoucherError)] = &[
            (
                "future version",
                |p, _| p.format_version = VOUCHER_FORMAT_VERSION + 1,
                VoucherError::UnsupportedVersion,
            ),
            // BASIC at the PREMIUM verifier: the deliberate pin that a BASIC
            // voucher never passes `verify_voucher` (binding rule 13).
            (
                "BASIC tier",
                |p, _| p.tier = VOUCHER_TIER_BASIC,
                VoucherError::UnknownTier,
            ),
            // Non-zero values no tier names: the first unassigned one and the
            // top of the range, so a gate that lists the tiers it refuses
            // (`== BASIC || == 0`) rather than the one it admits goes red.
            (
                "unassigned tier",
                |p, _| p.tier = 3,
                VoucherError::UnknownTier,
            ),
            (
                "max tier",
                |p, _| p.tier = u32::MAX,
                VoucherError::UnknownTier,
            ),
            // The proto3-default tier: an omitted field decodes as 0, and the
            // refusal rests on a single `!=` no generated mutant can regress
            // into an ordering — pinned deterministically here.
            ("zero tier", |p, _| p.tier = 0, VoucherError::UnknownTier),
            (
                "raw zero version",
                |p, _| p.format_version = 0,
                VoucherError::UnsupportedVersion,
            ),
            // The verify-side re-enforcement of the mint-only window shapes:
            // a rogue signer's zero or inverted window must die at verify too.
            (
                "zero window",
                |p, _| p.expires_at_unix = p.issued_at_unix,
                VoucherError::Malformed,
            ),
            (
                "inverted window",
                |p, _| p.expires_at_unix = p.issued_at_unix - 1,
                VoucherError::Malformed,
            ),
            (
                "over-max window",
                |p, _| p.expires_at_unix = p.issued_at_unix + VOUCHER_MAX_VALIDITY_SECS + 1,
                VoucherError::ValidityWindowExceedsMax,
            ),
            (
                "expired",
                |p, _| {
                    p.issued_at_unix = NOW - 7200;
                    p.expires_at_unix = NOW - 3600;
                },
                VoucherError::Expired,
            ),
            (
                "not yet valid",
                |p, _| {
                    p.issued_at_unix = NOW + VOUCHER_FORWARD_SKEW_SECS + 1;
                    p.expires_at_unix = p.issued_at_unix + 3600;
                },
                VoucherError::NotYetValid,
            ),
            (
                "compressed root",
                |p, c| p.root_pub_sec1 = c.to_vec(),
                VoucherError::BadRootKey,
            ),
            (
                "garbage root",
                |p, _| p.root_pub_sec1 = vec![0xEE; 65],
                VoucherError::BadRootKey,
            ),
        ];
        for (name, mutate, expected) in cases {
            let mut p = valid_payload();
            p.format_version = VOUCHER_FORMAT_VERSION;
            p.issuer_key_id = k.issuer_key_id().to_vec();
            mutate(&mut p, &compressed);
            let voucher = sign_raw_voucher(&k, &p);
            assert_eq!(
                verify_voucher(&voucher, &[pinned.as_slice()], NOW).unwrap_err(),
                *expected,
                "verify case {name:?}"
            );
        }
    }

    #[test]
    fn issuer_selection_arms() {
        let k = issuer();
        let other = VoucherIssuerKey::from_seed(&[0x22u8; 32]).unwrap();
        let voucher = mint_voucher(&k, valid_payload()).unwrap();
        let k_pin = pin(&k);
        let other_pin = pin(&other);

        // Empty pinned set → UnknownIssuer.
        assert_eq!(
            verify_voucher(&voucher, &[], NOW).unwrap_err(),
            VoucherError::UnknownIssuer
        );
        // Only a DIFFERENT issuer pinned → no prefix match → UnknownIssuer.
        assert_eq!(
            verify_voucher(&voucher, &[other_pin.as_slice()], NOW).unwrap_err(),
            VoucherError::UnknownIssuer
        );
        // The right issuer among several pinned → verifies (plural set).
        verify_voucher(&voucher, &[other_pin.as_slice(), k_pin.as_slice()], NOW).unwrap();

        // A voucher CLAIMING k's id but signed by `other`, with k pinned:
        // prefix matches k, signature fails under k → BadSignature.
        let mut p = valid_payload();
        p.format_version = VOUCHER_FORMAT_VERSION;
        p.issuer_key_id = k.issuer_key_id().to_vec();
        let spoofed = sign_raw_voucher(&other, &p);
        assert_eq!(
            verify_voucher(&spoofed, &[k_pin.as_slice()], NOW).unwrap_err(),
            VoucherError::BadSignature
        );

        // An unparseable pinned key whose (SHA-256) prefix happens to be tried:
        // it is skipped, so a voucher with no OTHER match is UnknownIssuer.
        let garbage_pin: &[u8] = b"not-a-sec1-key";
        assert_eq!(
            verify_voucher(&voucher, &[garbage_pin], NOW).unwrap_err(),
            VoucherError::UnknownIssuer
        );
    }

    #[test]
    fn payload_and_signature_tamper_arms() {
        let k = issuer();
        let voucher = mint_voucher(&k, valid_payload()).unwrap();
        let pinned = pin(&k);

        // A byte inside root_pub_sec1 (index 5 is safely inside the tag-2 value):
        // the payload stays decodable, so the failure is the signature check.
        let mut payload_tamper = voucher.clone();
        payload_tamper.payload[5] ^= 0x01;
        assert_eq!(
            verify_voucher(&payload_tamper, &[pinned.as_slice()], NOW).unwrap_err(),
            VoucherError::BadSignature
        );

        // A flipped signature byte → BadSignature.
        let mut sig_tamper = voucher.clone();
        sig_tamper.signature[0] ^= 0xff;
        assert_eq!(
            verify_voucher(&sig_tamper, &[pinned.as_slice()], NOW).unwrap_err(),
            VoucherError::BadSignature
        );

        // A wrong-length signature → BadSignatureEncoding (distinct).
        let mut sig_truncated = voucher.clone();
        sig_truncated.signature.truncate(63);
        assert_eq!(
            verify_voucher(&sig_truncated, &[pinned.as_slice()], NOW).unwrap_err(),
            VoucherError::BadSignatureEncoding
        );

        // Undecodable payload bytes → Malformed.
        let garbage = RelayVoucher {
            payload: vec![0xff, 0xff, 0xff],
            signature: vec![0u8; 64],
        };
        assert_eq!(
            verify_voucher(&garbage, &[pinned.as_slice()], NOW).unwrap_err(),
            VoucherError::Malformed
        );
    }

    #[test]
    fn ordering_version_gate_precedes_signature() {
        // A future-version voucher with a garbage signature refuses BY NAME
        // (UnsupportedVersion), never BadSignature — the gate precedes the sig.
        let k = issuer();
        let mut p = valid_payload();
        p.format_version = VOUCHER_FORMAT_VERSION + 1;
        let mut voucher = sign_raw_voucher(&k, &p);
        voucher.signature[0] ^= 0xff;
        assert_eq!(
            verify_voucher(&voucher, &[pin(&k).as_slice()], NOW).unwrap_err(),
            VoucherError::UnsupportedVersion
        );
    }

    #[test]
    fn ordering_tier_gate_precedes_expiry() {
        // An expired BASIC voucher at the PREMIUM verifier returns
        // UnknownTier (tier is checked before the expiry window).
        let k = issuer();
        let mut p = valid_payload();
        p.format_version = VOUCHER_FORMAT_VERSION;
        p.issuer_key_id = k.issuer_key_id().to_vec();
        p.tier = VOUCHER_TIER_BASIC;
        p.issued_at_unix = NOW - 7200;
        p.expires_at_unix = NOW - 3600; // expired
        let voucher = sign_raw_voucher(&k, &p);
        assert_eq!(
            verify_voucher(&voucher, &[pin(&k).as_slice()], NOW).unwrap_err(),
            VoucherError::UnknownTier
        );
    }

    #[test]
    fn validity_window_boundaries() {
        let k = issuer();
        let pinned = pin(&k);

        // issued_at exactly at the skew bound passes; one past fails.
        let mut at_skew = valid_payload();
        at_skew.issued_at_unix = NOW + VOUCHER_FORWARD_SKEW_SECS;
        at_skew.expires_at_unix = at_skew.issued_at_unix + 3600;
        let v = mint_voucher(&k, at_skew).unwrap();
        assert!(verify_voucher(&v, &[pinned.as_slice()], NOW).is_ok());

        let mut past_skew = valid_payload();
        past_skew.issued_at_unix = NOW + VOUCHER_FORWARD_SKEW_SECS + 1;
        past_skew.expires_at_unix = past_skew.issued_at_unix + 3600;
        let v = mint_voucher(&k, past_skew).unwrap();
        assert_eq!(
            verify_voucher(&v, &[pinned.as_slice()], NOW).unwrap_err(),
            VoucherError::NotYetValid
        );

        // expires_at is exclusive: now == expires_at is expired; one past is not.
        let mut expiring = valid_payload();
        expiring.issued_at_unix = NOW - 3600;
        expiring.expires_at_unix = NOW;
        let v = mint_voucher(&k, expiring).unwrap();
        assert_eq!(
            verify_voucher(&v, &[pinned.as_slice()], NOW).unwrap_err(),
            VoucherError::Expired
        );
        let mut alive = valid_payload();
        alive.issued_at_unix = NOW - 3600;
        alive.expires_at_unix = NOW + 1;
        let v = mint_voucher(&k, alive).unwrap();
        assert!(verify_voucher(&v, &[pinned.as_slice()], NOW).is_ok());
    }

    #[test]
    fn over_max_window_is_reenforced_at_verify() {
        // A rogue mint (raw-signed) granting past the hard max: the verifier
        // refuses it even though the signature is genuine.
        let k = issuer();
        let mut p = valid_payload();
        p.format_version = VOUCHER_FORMAT_VERSION;
        p.issuer_key_id = k.issuer_key_id().to_vec();
        p.expires_at_unix = p.issued_at_unix + VOUCHER_MAX_VALIDITY_SECS + 1;
        let voucher = sign_raw_voucher(&k, &p);
        assert_eq!(
            verify_voucher(&voucher, &[pin(&k).as_slice()], NOW).unwrap_err(),
            VoucherError::ValidityWindowExceedsMax
        );
    }

    #[test]
    fn custody_seam_round_trips_and_validates_the_label() {
        let signer = SigningKey::from_slice(&[0x33u8; 32]).unwrap();
        let issuer_pub = signer.verifying_key().to_sec1_bytes().to_vec();
        let signing_bytes = voucher_signing_bytes(valid_payload(), &issuer_pub).unwrap();
        let sig: Signature = signer.sign(&signing_bytes);
        let voucher = assemble_voucher(signing_bytes, sig.to_bytes().to_vec()).unwrap();
        // The externally-assembled voucher verifies against the pinned issuer.
        verify_voucher(&voucher, &[issuer_pub.as_slice()], NOW).unwrap();

        // A bad issuer key fails fast (distinct from a bad root key).
        assert_eq!(
            voucher_signing_bytes(valid_payload(), b"not-a-sec1-key").unwrap_err(),
            VoucherError::BadIssuerKey
        );
        // And a COMPRESSED issuer key too, which is the sharp one: it parses.
        // `mint_voucher` always stamps `issuer_key_id` from the 65-byte form,
        // and the pin artifact this repo writes is 65 bytes, so a KMS handing
        // back compressed SEC1 (several do) would produce a correctly-signed
        // voucher stamped with a selector no relay pin can ever match — every
        // seat denied `unknown_issuer`, nothing visibly wrong at either end.
        // The gate is length, exactly as it is for the root key.
        let compressed = signer
            .verifying_key()
            .to_sec1_point(true)
            .as_bytes()
            .to_vec();
        assert!(
            VerifyingKey::from_sec1_bytes(&compressed).is_ok() && compressed.len() == 33,
            "the compressed key must PARSE — the guard is length, not parseability"
        );
        assert_ne!(
            issuer_key_id_of(&compressed),
            issuer_key_id_of(&issuer_pub),
            "…and it selects differently, which is the whole harm"
        );
        assert_eq!(
            voucher_signing_bytes(valid_payload(), &compressed).unwrap_err(),
            VoucherError::BadIssuerKey
        );
        // assemble validates the label: cert-labeled or bare bytes refuse.
        let cert_labeled = crate::labeled(crate::CERT_DOMAIN_LABEL, b"payload");
        assert_eq!(
            assemble_voucher(cert_labeled, vec![0u8; 64]).unwrap_err(),
            VoucherError::SigningBytesLabelMismatch
        );
        assert_eq!(
            assemble_voucher(b"bare".to_vec(), vec![0u8; 64]).unwrap_err(),
            VoucherError::SigningBytesLabelMismatch
        );
    }

    #[test]
    fn mint_and_signing_bytes_are_byte_identical() {
        // The load-bearing cross-workspace contract: over the same payload +
        // issuer, mint_voucher and voucher_signing_bytes produce byte-identical
        // signing bytes — so ee/entitlementd's externally-signed voucher (10.3)
        // verifies exactly like a software-minted one.
        let k = issuer();
        let p = valid_payload();
        let minted = mint_voucher(&k, p.clone()).unwrap();
        let signing_bytes = voucher_signing_bytes(p, &k.public_sec1()).unwrap();
        assert_eq!(
            signing_bytes,
            crate::labeled(VOUCHER_DOMAIN_LABEL, &minted.payload)
        );
    }

    #[test]
    fn token_round_trips() {
        let k = issuer();
        let voucher = mint_voucher(&k, valid_payload()).unwrap();
        let token = encode_token(&voucher);
        assert!(!token.contains('+') && !token.contains('/') && !token.contains('='));
        let decoded = decode_token(&token).unwrap();
        assert_eq!(decoded, voucher);
        // The decoded voucher still verifies (the codec is lossless).
        verify_voucher(&decoded, &[pin(&k).as_slice()], NOW).unwrap();

        // Non-base64url and non-RelayVoucher tokens are Malformed.
        assert_eq!(
            decode_token("!!! not base64 !!!").unwrap_err(),
            VoucherError::Malformed
        );
        assert_eq!(
            decode_token(&URL_SAFE_NO_PAD.encode([0xffu8; 3])).unwrap_err(),
            VoucherError::Malformed
        );
    }

    #[test]
    fn from_seed_is_fallible_deterministic_and_debug_redacts() {
        // The all-zero scalar is not a valid P-256 key → None (no panic).
        assert!(VoucherIssuerKey::from_seed(&[0u8; 32]).is_none());
        // Deterministic, and distinct from a fresh generate.
        let a = VoucherIssuerKey::from_seed(&[7u8; 32]).unwrap();
        let b = VoucherIssuerKey::from_seed(&[7u8; 32]).unwrap();
        assert_eq!(a.public_sec1(), b.public_sec1());
        assert_ne!(VoucherIssuerKey::generate().public_sec1(), a.public_sec1());
        // Debug redacts to the public half only.
        let pk_hex: String = a.public_sec1().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(format!("{a:?}"), format!("VoucherIssuerKey(pub={pk_hex})"));
    }

    #[test]
    fn reason_strings_are_the_frozen_vocabulary() {
        let table: &[(VoucherError, &str)] = &[
            (VoucherError::UnsupportedVersion, "unsupported_version"),
            (VoucherError::Malformed, "malformed"),
            (VoucherError::UnknownIssuer, "unknown_issuer"),
            (VoucherError::BadIssuerKey, "bad_issuer_key"),
            (VoucherError::BadSignatureEncoding, "bad_signature_encoding"),
            (VoucherError::BadSignature, "bad_signature"),
            (VoucherError::BadRootKey, "bad_root_key"),
            (VoucherError::UnknownTier, "unknown_tier"),
            (VoucherError::NotYetValid, "not_yet_valid"),
            (VoucherError::Expired, "expired"),
            (
                VoucherError::ValidityWindowExceedsMax,
                "validity_window_exceeds_max",
            ),
            (
                VoucherError::SigningBytesLabelMismatch,
                "signing_bytes_label_mismatch",
            ),
        ];
        for (err, expected) in table {
            assert_eq!(err.reason(), *expected);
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
        URL_SAFE_NO_PAD.encode(buf)
    }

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
}
