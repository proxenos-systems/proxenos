// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The P-256 mesh DeviceCert (ADR 0011 field model) — **without `mesh_ip`**,
//! format **FROZEN at byzantion/1.2** (the seven-item checklist of ADR 0015 as
//! amended by ADR 0016).
//!
//! Per ADR 0015: the cert binds the Ed25519 iroh `EndpointId` as the
//! transport-identity slot; the addressing anchor is
//! `DeviceCert-signs-EndpointId` (no overlay IP). The slot is **type-tagged**
//! ([`CertPayload::transport_key_kind`]) so the transport-reversibility hedge
//! is real at the format level: a hypothetical WireGuard-fallback X25519 key
//! is byte-indistinguishable from an Ed25519 key without it. `role`,
//! `chain_depth`, `allowed_routes` are retained reserved authorization fields;
//! the `capability_pubkey` is the **distinct** `future/0022` slot (never the
//! same key as the transport `EndpointId` — enforced at mint AND verify).
//! Root signing is P-256/ECDSA, deterministic (RFC 6979, `ecdsa`'s default) —
//! the software stand-in for the phone Secure Enclave root (ADR 0011); a real
//! platform secure element signs through the external-signer mint API
//! ([`ExternalKeyCustody`], [`external_cert_payload_bytes`] — byzantion/1.5):
//! the stamping discipline stays in this crate, only the signature comes from
//! outside. This crate is deliberately iroh-free (pure trust logic); the
//! transport that consumes it lives behind `proxenos-ipc`'s `mesh` feature.
//!
//! The byzantion/1.2 freeze items this crate enforces:
//!
//! - **⑥ key provenance** ([`CertPayload::key_provenance`]): a closed-enum tag
//!   describing the custody class of the **issuing** key (self-attested by the
//!   signer — ADR 0016 as clarified by the byzantion/1.2 spec). Mint-stamped,
//!   never caller-supplied; unknown values are rejected — fail closed. Which
//!   values a verifier *accepts* is the explicit [`VerifierPolicy`]
//!   (`Production` never accepts `dev_software`); the policy selects verifier
//!   strictness only, never which cryptography runs.
//! - **⑦ issuer chain** ([`CertPayload::issuer_key_sec1`]): every cert names
//!   its issuer explicitly (the root self-roots — no empty sentinel), and
//!   [`verify_cert`] runs a real chain walk: resolve the claim **byte-equal**
//!   against the pinned trust anchor, then verify with the **resolved pinned**
//!   key. The claim is never a key source. v1 input has no intermediates, so
//!   the walk terminates in one step and `chain_depth` must be 1.
//! - **⑤ the signed, authority-scoped snapshot epoch** ([`SignedSnapshot`]):
//!   membership state travels as ONE root-signed blob — epoch, cert set, and
//!   revocation are atomic, so an untrusted cache cannot serve new revocation
//!   with an old cert set. [`AuthorizedSet::from_snapshot`] hard-errors on an
//!   outer-signature/authority/version failure (the consumer keeps its
//!   installed set — installing empty on tamper would hand a tamperer a
//!   mesh-wide DoS lever); rollback resistance is the **caller's**
//!   install-iff-greater check on [`AuthorizedSet::epoch`].
//!
//! Revocation is **device-scoped** (ADR 0011 decision 1: the identity is the
//! stable device UUID; keys are rotatable *attributes* of it) — revoking a
//! device invalidates every cert bound to that UUID without the phone having
//! to enumerate every `EndpointId` it ever issued. **Cert-hash-scoped
//! revocation was DECLINED at byzantion/1.2** (freeze item ②): retiring a
//! superseded cert is *omitting it from the next snapshot* — its `EndpointId`
//! leaves the set at epoch N+1, atomically with provisioning the replacement,
//! and epoch monotonicity blocks resurrection-by-replay. A second revocation
//! namespace would cost verifier/coordinator/phone-UX coherence forever for a
//! case membership enumeration already covers. **Recorded revisit trigger:**
//! the first presentation-based verification flow — a verifier trusting a
//! directly-presented cert without consulting current snapshot membership
//! (offline verification; `future/0038` depth-≥2 org flows) — where
//! absence-from-snapshot stops meaning "retired". Re-openable as a snapshot
//! `format_version` bump (old verifiers reject-unknown and fail closed).
//!
//! Graduated from `spikes/iroh-mesh` (the recorded H1/H9 evidence).
//!
//! Since byzantion/3.1 this crate also carries the **signed capability
//! envelope** ([`CapabilityEnvelope`] and friends in the `envelope` module —
//! the `future/0022` seam made real): a domain-separated Ed25519 artifact
//! signed by the cert's distinct tag-9 capability key, golden-vectored beside
//! the cert vectors. The frozen cert/snapshot format above is UNTOUCHED by it.
#![deny(missing_docs)]

use std::collections::{HashMap, HashSet};

use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use prost::Message;

mod envelope;

pub use envelope::{
    CapabilityEnvelope, CapabilityEnvelopePayload, CapabilityKey, ENVELOPE_DEFAULT_TTL_SECS,
    ENVELOPE_DOMAIN_LABEL, ENVELOPE_FORMAT_VERSION, ENVELOPE_FORWARD_SKEW_SECS,
    ENVELOPE_MAX_VALIDITY_SECS, EnvelopeError, FLEET_VIEW_ENVELOPE_TTL_SECS,
    INFERENCE_ENVELOPE_TTL_SECS, VerifiedEnvelope, mint_envelope, verify_envelope,
};

/// The cert-format version this crate mints and validates. Trust-affecting
/// evolution (a new signature algorithm, a new transport-key kind, new
/// semantics for an existing field) is a new version — ADR 0011's sole
/// migration hook; an unknown version is rejected, never silently ignored.
pub const FORMAT_VERSION: u32 = 1;

/// The snapshot-format version [`MeshRoot::sign_snapshot`] stamps and
/// [`AuthorizedSet::from_snapshot`] validates. Versioned from birth,
/// reject-unknown (ADR 0011's principle) — this is also freeze item ②'s
/// reversibility hook and the future channel for chain intermediates.
pub const SNAPSHOT_FORMAT_VERSION: u32 = 1;

/// [`CertPayload::transport_key_kind`] discriminant: the transport-identity
/// slot holds a 32-byte Ed25519 iroh `EndpointId` (ADR 0015). The only kind
/// format-version 1 admits.
pub const TRANSPORT_KEY_ED25519_IROH: u32 = 1;

/// [`CertPayload::key_provenance`]: the issuing key lives in an Apple Secure
/// Enclave (the phone root's v1 custody class).
pub const KEY_PROVENANCE_SE: u32 = 1;

/// [`CertPayload::key_provenance`]: the issuing key lives in Android
/// StrongBox (the phone root's other v1 custody class).
pub const KEY_PROVENANCE_STRONGBOX: u32 = 2;

/// [`CertPayload::key_provenance`]: the issuing key is software-resident (the
/// in-repo [`MeshRoot`]). Never accepted under [`VerifierPolicy::Production`].
pub const KEY_PROVENANCE_DEV_SOFTWARE: u32 = 3;

// NOTE: provenance consts are APPEND-ONLY (anticipated future values — tpm2,
// pkcs11, fido2, piv — are finalized in future/0038). Token growth is NOT a
// format_version bump: an old verifier rejects a new token surgically (its
// known-provenance certs still pass) until upgraded — ADR 0016's intended
// fail-closed. format_version gates changes to the field's *semantics*.

/// The signed body of a DeviceCert. Canonical bytes = `encode_to_vec()` (prost
/// encodes non-map fields in tag order, deterministic within this impl).
/// Field tags are append-only and **frozen at byzantion/1.2**.
#[derive(Clone, PartialEq, Message)]
pub struct CertPayload {
    /// The 32-byte transport-identity key — under
    /// [`TRANSPORT_KEY_ED25519_IROH`], the Ed25519 iroh `EndpointId`.
    #[prost(bytes = "vec", tag = "1")]
    pub endpoint_id: Vec<u8>,
    /// Stable opaque device identity (ADR 0011 decision 1). Keys are rotatable
    /// attributes of it, not the identity itself; revocation keys on THIS.
    #[prost(string, tag = "2")]
    pub device_uuid: String,
    /// The owning user/seat identity.
    #[prost(string, tag = "3")]
    pub user_id: String,
    /// Retained reserved authorization field (ADR 0015 decision 3).
    #[prost(string, tag = "4")]
    pub role: String,
    /// Chain position. v1 verifiers enforce depth 1 (phone→device); a deeper
    /// chain fails closed until a future `format_version` defines
    /// intermediates (≥2 reserved for `ee/` / `future/0038`).
    #[prost(uint32, tag = "5")]
    pub chain_depth: u32,
    /// Retained reserved authorization field. Under ADR 0015 the semantics are
    /// "CIDRs this node may **proxy egress to**" (application-layer gateway) —
    /// dial-by-`EndpointId` has no packet routing, so the 0011 "route for"
    /// reading no longer exists.
    #[prost(string, repeated, tag = "6")]
    pub allowed_routes: Vec<String>,
    /// Validity upper bound (unix seconds, inclusive).
    #[prost(uint64, tag = "7")]
    pub not_after_unix: u64,
    /// See [`FORMAT_VERSION`]. Stamped by [`MeshRoot::mint`].
    #[prost(uint32, tag = "8")]
    pub format_version: u32,
    /// The **distinct** `future/0022` capability-envelope key slot (Ed25519),
    /// never equal to `endpoint_id` (unifying them would let a forged software
    /// transport key mint capability grants — ADR 0015 decision 4; enforced by
    /// [`MeshRoot::mint`] and [`verify_cert`]).
    #[prost(bytes = "vec", tag = "9")]
    pub capability_pubkey: Vec<u8>,
    /// What kind of key the transport-identity slot holds — the format-level
    /// reversibility hedge (see [`TRANSPORT_KEY_ED25519_IROH`]). Stamped by
    /// [`MeshRoot::mint`]; an unknown kind is rejected at verify.
    #[prost(uint32, tag = "10")]
    pub transport_key_kind: u32,
    /// Validity lower bound (unix seconds, inclusive) — the Nebula field model
    /// carries both bounds; without it a backdated-validity cert is
    /// inexpressible to reject.
    #[prost(uint64, tag = "11")]
    pub not_before_unix: u64,
    /// Freeze item ⑥ (ADR 0016): the custody class of the **issuing** key —
    /// the key whose signature is on this cert, self-attested by the signer
    /// (at depth 1, the mesh root; in a future deeper chain each link
    /// describes its own signer, so the walk learns custody at every level).
    /// A closed enum ([`KEY_PROVENANCE_SE`] / [`KEY_PROVENANCE_STRONGBOX`] /
    /// [`KEY_PROVENANCE_DEV_SOFTWARE`], consts append-only). Stamped by
    /// [`MeshRoot::mint`], never caller-supplied; unknown values are rejected
    /// at verify (fail closed), and which known values are *accepted* is the
    /// caller's explicit [`VerifierPolicy`].
    #[prost(uint32, tag = "12")]
    pub key_provenance: u32,
    /// Freeze item ⑦ (ADR 0016): the SEC1 public key of this cert's issuer —
    /// a **claim, never a key source**. [`verify_cert`] resolves it byte-equal
    /// against the pinned trust anchor and verifies with the resolved pinned
    /// key. The root self-roots explicitly (mint stamps its own public key;
    /// an empty sentinel would special-case depth-1 *out of* the walk and
    /// alias legacy tag-13-less certs to "self-rooted").
    #[prost(bytes = "vec", tag = "13")]
    pub issuer_key_sec1: Vec<u8>,
    // NOTE: there is deliberately NO `mesh_ip` field (ADR 0015 decision 2).
}

/// A DeviceCert = the canonical payload bytes + the P-256 root signature over them.
#[derive(Clone, PartialEq, Message)]
pub struct DeviceCert {
    /// Canonical [`CertPayload`] bytes (the exact signed message).
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    /// P-256/ECDSA signature by the phone-rooted chain over `payload`.
    #[prost(bytes = "vec", tag = "2")]
    pub root_sig: Vec<u8>,
}

/// The signed body of a revocation list. Device-scoped: revoking a UUID
/// invalidates every cert bound to it (past, and future until the UUID leaves
/// the list) — see the crate docs for why this keys on the device rather than
/// on the rotatable `EndpointId`.
#[derive(Clone, PartialEq, Message)]
pub struct RevocationPayload {
    /// **Doc-deprecated at byzantion/1.2** (wire-valid — tags are one-way —
    /// but no consumer enforces it): rollback resistance lives at snapshot
    /// scope on [`SnapshotPayload::epoch`]. [`MeshRoot::sign_snapshot`] stamps
    /// this equal to the snapshot epoch.
    #[prost(uint64, tag = "1")]
    pub seq: u64,
    /// The revoked device UUIDs ([`CertPayload::device_uuid`]).
    #[prost(string, repeated, tag = "2")]
    pub revoked_device_uuids: Vec<String>,
}

/// A revocation list = canonical payload bytes + the P-256 root signature.
#[derive(Clone, PartialEq, Message)]
pub struct RevocationList {
    /// Canonical [`RevocationPayload`] bytes (the exact signed message).
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    /// P-256/ECDSA signature by the phone-rooted chain over `payload`.
    #[prost(bytes = "vec", tag = "2")]
    pub root_sig: Vec<u8>,
}

/// The signed body of a membership snapshot (freeze item ⑤): epoch, cert set,
/// and revocation as ONE atomic signed unit — a cache cannot mix-and-match new
/// revocation with an old cert set. Inner artifacts keep their individual
/// signatures (shapes append-only; every granularity stays independently
/// verifiable through an untrusted cache). Field tags are append-only and
/// **frozen at byzantion/1.2**.
#[derive(Clone, PartialEq, Message)]
pub struct SnapshotPayload {
    /// See [`SNAPSHOT_FORMAT_VERSION`]. Unknown versions are rejected, never
    /// silently ignored — which is also what makes declining cert-hash
    /// revocation reversible (a future field arrives under a version bump and
    /// old verifiers fail CLOSED, never the fail-open trap of a
    /// silently-ignored new revocation field).
    #[prost(uint32, tag = "1")]
    pub format_version: u32,
    /// The authority-scoped monotonic epoch (ADR 0016's tightened ⑤). The
    /// consumer's install-iff-greater check keys on this; authorities publish
    /// from epoch 1 (a fresh consumer starts at 0).
    #[prost(uint64, tag = "2")]
    pub epoch: u64,
    /// The issuing authority's SEC1 public key — the epoch's scoping key and,
    /// like [`CertPayload::issuer_key_sec1`], a **claim, never a key source**:
    /// [`AuthorizedSet::from_snapshot`] matches it byte-equal against the
    /// pinned anchor and verifies with the pinned key. Living inside the
    /// signed payload, it cannot be replayed across authorities.
    #[prost(bytes = "vec", tag = "3")]
    pub authority_key_sec1: Vec<u8>,
    /// Every provisioned device's cert. Individually-invalid certs inside a
    /// validly-signed snapshot drop silently at rebuild (never admitted).
    #[prost(message, repeated, tag = "4")]
    pub certs: Vec<DeviceCert>,
    /// The revocation state as of this epoch, if any device is revoked.
    #[prost(message, optional, tag = "5")]
    pub revocation: Option<RevocationList>,
}

/// A membership snapshot = canonical [`SnapshotPayload`] bytes + the P-256
/// authority signature over them (mirroring [`DeviceCert`]). **The signature
/// IS the atomicity.**
#[derive(Clone, PartialEq, Message)]
pub struct SignedSnapshot {
    /// Canonical [`SnapshotPayload`] bytes (the exact signed message).
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    /// P-256/ECDSA signature by the issuing authority over `payload`.
    #[prost(bytes = "vec", tag = "2")]
    pub root_sig: Vec<u8>,
}

/// How strict a verifier is about [`CertPayload::key_provenance`] — freeze
/// item ⑥'s "dev/test builds" realized as an explicit runtime posture (a
/// build-time gate is untenable while evidence runs are release binaries on
/// software roots, and a cargo feature would let any crate silently enable
/// acceptance workspace-wide via feature unification).
///
/// Deliberately **no `Default`**: the compiler forces every callsite to state
/// its posture. The policy selects verifier *strictness* only — never which
/// cryptography runs ([`FORMAT_VERSION`] stays the sole algorithm hook).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifierPolicy {
    /// Reject [`KEY_PROVENANCE_DEV_SOFTWARE`] chains: only hardware-custody
    /// issuers admit. What production mesh code runs unless an explicit dev
    /// config opts in.
    Production,
    /// Additionally accept software-resident issuing keys (the in-repo
    /// [`MeshRoot`]) — dev/test and the pre-hardware evidence runs. Unknown
    /// provenance values are rejected under BOTH policies.
    AllowDevSoftware,
}

/// Why a cert, revocation list, or snapshot failed mint-time validation or
/// verification.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CertError {
    /// The signature does not verify under the resolved pinned key (covers
    /// tampered payloads and signatures by a key other than the claimed —
    /// resolved — issuer, e.g. a forged issuer claim).
    #[error("bad signature (chain to trusted root failed)")]
    BadSignature,
    /// The cert's validity window has not opened yet (`not_before_unix`).
    #[error("cert not yet valid")]
    NotYetValid,
    /// The cert's `not_after_unix` is in the past.
    #[error("cert expired")]
    Expired,
    /// The signed payload bytes do not decode.
    #[error("malformed payload")]
    BadPayload,
    /// The pinned root public key bytes do not parse as SEC1 P-256.
    #[error("malformed root public key")]
    BadRootKey,
    /// The signature bytes are not a valid P-256 signature encoding.
    #[error("malformed signature bytes")]
    BadSignatureEncoding,
    /// The cert's `format_version` is not one this validator implements —
    /// trust-affecting fields gate on the version, never silent-ignore
    /// (ADR 0011 decision 4).
    #[error("unsupported cert format_version")]
    UnsupportedFormatVersion,
    /// The transport-identity slot holds a key kind this validator does not
    /// implement (the type-tagged slot; ADR 0015).
    #[error("unsupported transport_key_kind")]
    UnsupportedTransportKeyKind,
    /// `capability_pubkey` equals `endpoint_id` — the forbidden key-slot
    /// unification (ADR 0015 decision 4): it would escalate the accepted
    /// phone software-key downgrade from "impersonate an endpoint" to
    /// "forge capability grants".
    #[error("capability key slot equals the transport EndpointId (forbidden unification)")]
    UnifiedKeySlots,
    /// `key_provenance` is outside this validator's closed enum — fail closed
    /// (freeze item ⑥; a future custody class is rejected until the verifier
    /// upgrades, without breaking its known-provenance certs).
    #[error("unknown key_provenance (fail closed)")]
    UnknownKeyProvenance,
    /// A `dev_software`-provenance chain under [`VerifierPolicy::Production`].
    #[error("dev_software key provenance rejected under Production policy")]
    DevSoftwareRejected,
    /// The cert's issuer claim does not resolve (byte-equal) to the pinned
    /// trust anchor — including legacy certs minted before byzantion/1.2
    /// (their empty tag-13 resolves to nothing; fail closed, re-mint).
    #[error("issuer claim does not resolve to a pinned trust anchor")]
    UnknownIssuer,
    /// `chain_depth` is not 1. v1 defines no intermediates; a deeper chain
    /// fails closed until a future `format_version` defines their shape
    /// (freeze item ⑦'s designed old-verifier behavior).
    #[error("unsupported chain_depth (v1 verifies depth 1 only)")]
    UnsupportedChainDepth,
    /// The snapshot's authority claim does not match (byte-equal) the pinned
    /// authority key.
    #[error("snapshot authority claim does not match the pinned authority")]
    SnapshotAuthorityMismatch,
    /// The snapshot's `format_version` is not one this validator implements.
    #[error("unsupported snapshot format_version")]
    UnsupportedSnapshotFormatVersion,
}

/// A mesh root signer: a P-256 signing key that mints DeviceCerts and signs
/// membership snapshots. The private key never leaves this struct — an
/// untrusted cache redistributes only the signed outputs (the H9 property).
///
/// This is the **software** root (RFC 6979 deterministic ECDSA per ADR 0011),
/// so everything it signs carries [`KEY_PROVENANCE_DEV_SOFTWARE`] — it cannot
/// honestly claim secure-element custody. The phone Secure-Enclave root (H6,
/// byzantion/1.5) replaces it with format-identical cert output stamped
/// [`KEY_PROVENANCE_SE`], built via the external-signer mint API
/// ([`external_cert_payload_bytes`] + [`assemble_cert`]).
pub struct MeshRoot {
    signing: SigningKey,
}

impl MeshRoot {
    /// Generate a fresh software root.
    pub fn generate() -> Self {
        Self {
            signing: SigningKey::random(&mut rand_core::OsRng),
        }
    }

    /// SEC1-encoded root public key — what a peer pins to verify the chain.
    /// These exact bytes are the authority/issuer identity (the canonical
    /// form): a hash key-ID would add a canonical-encoding decision AND a
    /// hashing-conformance surface to every future signer, and a name would
    /// need a signer above the root — circular.
    pub fn root_public_sec1(&self) -> Vec<u8> {
        self.signing.verifying_key().to_sec1_bytes().to_vec()
    }

    /// Mint a DeviceCert over `payload`. The root — not the caller — stamps
    /// `format_version`, `transport_key_kind`, `key_provenance` (always
    /// [`KEY_PROVENANCE_DEV_SOFTWARE`]: a software root cannot honestly claim
    /// SE custody), and `issuer_key_sec1` (its own public key — explicit
    /// self-rooting, never an empty sentinel), and refuses the forbidden
    /// key-slot unification at the source, not just at verify.
    pub fn mint(&self, mut payload: CertPayload) -> Result<DeviceCert, CertError> {
        payload.format_version = FORMAT_VERSION;
        payload.transport_key_kind = TRANSPORT_KEY_ED25519_IROH;
        payload.key_provenance = KEY_PROVENANCE_DEV_SOFTWARE;
        payload.issuer_key_sec1 = self.root_public_sec1();
        if !payload.capability_pubkey.is_empty() && payload.capability_pubkey == payload.endpoint_id
        {
            return Err(CertError::UnifiedKeySlots);
        }
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&bytes);
        Ok(DeviceCert {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        })
    }

    /// Sign a membership snapshot at `epoch`: certs + revocation as one
    /// atomic root-signed unit (freeze item ⑤). Stamps
    /// [`SNAPSHOT_FORMAT_VERSION`], the authority claim (its own public key),
    /// and — when any device is revoked — an inner [`RevocationList`] whose
    /// doc-deprecated `seq` equals `epoch`. Epoch discipline is the caller's:
    /// publish monotonically from 1.
    pub fn sign_snapshot(
        &self,
        epoch: u64,
        certs: &[DeviceCert],
        revoked_device_uuids: &[&str],
    ) -> SignedSnapshot {
        let revocation = if revoked_device_uuids.is_empty() {
            None
        } else {
            Some(self.sign_revocation(epoch, revoked_device_uuids))
        };
        let payload = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch,
            authority_key_sec1: self.root_public_sec1(),
            certs: certs.to_vec(),
            revocation,
        };
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&bytes);
        SignedSnapshot {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        }
    }

    /// Sign a revocation list. Private: snapshot signing is the one public
    /// path, so nothing can stamp a `seq` that disagrees with its snapshot's
    /// epoch.
    fn sign_revocation(&self, seq: u64, revoked_device_uuids: &[&str]) -> RevocationList {
        let payload = RevocationPayload {
            seq,
            revoked_device_uuids: revoked_device_uuids.iter().map(|s| s.to_string()).collect(),
        };
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&bytes);
        RevocationList {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        }
    }

    /// Sign an arbitrary cert payload WITHOUT the mint-time
    /// stamping/validation — test-only, for exercising verify-side rejection
    /// of payloads a well-behaved root would never emit.
    #[cfg(test)]
    fn sign_raw_for_tests(&self, payload: &CertPayload) -> DeviceCert {
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&bytes);
        DeviceCert {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        }
    }

    /// Sign an arbitrary snapshot payload WITHOUT the stamping — test-only,
    /// for exercising verify-side rejection (authority mismatch, alien
    /// versions, tampered inner artifacts under a valid outer signature).
    #[cfg(test)]
    fn sign_snapshot_raw_for_tests(&self, payload: &SnapshotPayload) -> SignedSnapshot {
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&bytes);
        SignedSnapshot {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        }
    }
}

/// The custody class of an **external** (platform secure-element) issuing key
/// — freeze item ⑥ crossing the process/FFI boundary as a CLOSED enum, never
/// a raw `u32` (a numeric custody parameter would let a platform layer stamp
/// arbitrary provenance — the exact hole this API must never grow).
/// [`KEY_PROVENANCE_DEV_SOFTWARE`] is structurally unrepresentable here:
/// software roots use [`MeshRoot`], which stamps it itself; the external path
/// exists precisely for keys this process cannot hold. A future TEE-class
/// custody (ADR 0016's anticipated growth) is a NEW variant over a NEW
/// appended const — never an aliasing of an existing token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalKeyCustody {
    /// The issuing key lives in an Apple Secure Enclave
    /// ([`KEY_PROVENANCE_SE`]) — the byzantion/1.5 phone root.
    SecureEnclave,
    /// The issuing key lives in Android StrongBox
    /// ([`KEY_PROVENANCE_STRONGBOX`]) — the planned Android root's hardware
    /// tier. TEE-backed Keystore has NO token and is never aliased here.
    StrongBox,
}

impl ExternalKeyCustody {
    /// The wire provenance token. Private: the closed enum IS the surface.
    fn provenance(self) -> u32 {
        match self {
            Self::SecureEnclave => KEY_PROVENANCE_SE,
            Self::StrongBox => KEY_PROVENANCE_STRONGBOX,
        }
    }
}

/// Build the canonical, ready-to-sign [`CertPayload`] bytes for an external
/// signer — [`MeshRoot::mint`]'s stamping discipline with the signature
/// factored out, so the trust logic stays in this crate and only the
/// signature happens on the platform side (Swift/SE now, Kotlin/StrongBox
/// later).
///
/// Force-stamps `format_version`, `transport_key_kind`, `key_provenance`
/// (from the closed [`ExternalKeyCustody`] — the signer self-attests its
/// custody class per ADR 0016; this crate cannot and does not check the
/// claim), and `issuer_key_sec1` (`issuer_pub_sec1`, the external signer's
/// own public key — explicit self-rooting), exactly as `mint` does; refuses
/// the forbidden key-slot unification at the source; and fails fast
/// ([`CertError::BadRootKey`]) on an issuer key that does not parse as SEC1
/// P-256 — a builder must not emit payload bytes that can never verify.
///
/// The returned bytes are the EXACT message to sign (P-256/ECDSA over
/// SHA-256, 64-byte `r||s`); reattach the signature with [`assemble_cert`].
pub fn external_cert_payload_bytes(
    mut payload: CertPayload,
    custody: ExternalKeyCustody,
    issuer_pub_sec1: &[u8],
) -> Result<Vec<u8>, CertError> {
    parse_root(issuer_pub_sec1)?;
    payload.format_version = FORMAT_VERSION;
    payload.transport_key_kind = TRANSPORT_KEY_ED25519_IROH;
    payload.key_provenance = custody.provenance();
    payload.issuer_key_sec1 = issuer_pub_sec1.to_vec();
    if !payload.capability_pubkey.is_empty() && payload.capability_pubkey == payload.endpoint_id {
        return Err(CertError::UnifiedKeySlots);
    }
    Ok(payload.encode_to_vec())
}

/// Assemble a [`DeviceCert`] from externally-produced parts: the exact bytes
/// [`external_cert_payload_bytes`] returned and the platform's 64-byte
/// `r||s` signature over them. A pure constructor — deliberately NO
/// validation: [`verify_cert`] is the one validator, and a partial check
/// here would only invite trusting unverified assembly.
pub fn assemble_cert(payload_bytes: Vec<u8>, sig64: Vec<u8>) -> DeviceCert {
    DeviceCert {
        payload: payload_bytes,
        root_sig: sig64,
    }
}

/// Build the canonical, ready-to-sign [`SnapshotPayload`] bytes for an
/// external signer — [`MeshRoot::sign_snapshot`]'s shape with the signature
/// factored out (byte-exact parity under a software key: RFC 6979 makes the
/// full [`SignedSnapshot`] deterministic). Stamps [`SNAPSHOT_FORMAT_VERSION`]
/// and the authority claim (`authority_pub_sec1`, the external signer's own
/// public key), failing fast ([`CertError::BadRootKey`]) on an unparseable
/// key.
///
/// `revocation` embeds an ALREADY-SIGNED [`RevocationList`]. There is
/// deliberately no external revocation-payload builder: the byzantion/1.5
/// provision is epoch 1 with no revocation, so the path has no consumer
/// (recorded trigger: the first phone-driven revocation ceremony — likely
/// coordinator-era).
pub fn external_snapshot_payload_bytes(
    epoch: u64,
    certs: &[DeviceCert],
    revocation: Option<RevocationList>,
    authority_pub_sec1: &[u8],
) -> Result<Vec<u8>, CertError> {
    parse_root(authority_pub_sec1)?;
    let payload = SnapshotPayload {
        format_version: SNAPSHOT_FORMAT_VERSION,
        epoch,
        authority_key_sec1: authority_pub_sec1.to_vec(),
        certs: certs.to_vec(),
        revocation,
    };
    Ok(payload.encode_to_vec())
}

/// Assemble a [`SignedSnapshot`] from externally-produced parts: the exact
/// bytes [`external_snapshot_payload_bytes`] returned and the platform's
/// 64-byte `r||s` signature over them. A pure constructor, like
/// [`assemble_cert`] — [`AuthorizedSet::from_snapshot`] is the validator.
pub fn assemble_snapshot(payload_bytes: Vec<u8>, sig64: Vec<u8>) -> SignedSnapshot {
    SignedSnapshot {
        payload: payload_bytes,
        root_sig: sig64,
    }
}

fn parse_root(root_public_sec1: &[u8]) -> Result<VerifyingKey, CertError> {
    VerifyingKey::from_sec1_bytes(root_public_sec1).map_err(|_| CertError::BadRootKey)
}

fn verify_sig(vk: &VerifyingKey, msg: &[u8], sig_bytes: &[u8]) -> Result<(), CertError> {
    let sig = Signature::from_slice(sig_bytes).map_err(|_| CertError::BadSignatureEncoding)?;
    vk.verify(msg, &sig).map_err(|_| CertError::BadSignature)
}

/// Verify a DeviceCert chains to the pinned `root_public_sec1` and is valid
/// at `now_unix` under `policy`; return its decoded payload.
///
/// This is the freeze-item-⑦ chain walk: decode → resolve the issuer claim
/// **byte-equal** against the pinned anchor ([`CertError::UnknownIssuer`] on
/// no match — the claim is never a key source) → verify the signature with
/// the **resolved pinned** key → enforce the semantic guards (`format_version`
/// and `transport_key_kind` reject-unknown, `chain_depth` must be 1, the
/// closed provenance enum under `policy`, the validity window, the forbidden
/// key-slot unification). v1 input has no intermediates, so the walk
/// terminates at the anchor in one step; certs minted before byzantion/1.2
/// (no provenance, empty issuer) fail closed — re-mint, never convert.
pub fn verify_cert(
    cert: &DeviceCert,
    root_public_sec1: &[u8],
    now_unix: u64,
    policy: VerifierPolicy,
) -> Result<CertPayload, CertError> {
    let payload =
        CertPayload::decode(cert.payload.as_slice()).map_err(|_| CertError::BadPayload)?;
    let anchor = parse_root(root_public_sec1)?;
    // Resolution: with v1's single pinned anchor, "find the anchor whose
    // bytes equal the claim" degenerates to one byte-comparison. A cert
    // validly signed by the pinned root but claiming a different issuer MUST
    // fail here — that this check gates is what the wrong-issuer test proves.
    if payload.issuer_key_sec1.as_slice() != root_public_sec1 {
        return Err(CertError::UnknownIssuer);
    }
    verify_sig(&anchor, &cert.payload, &cert.root_sig)?;
    if payload.format_version != FORMAT_VERSION {
        return Err(CertError::UnsupportedFormatVersion);
    }
    if payload.transport_key_kind != TRANSPORT_KEY_ED25519_IROH {
        return Err(CertError::UnsupportedTransportKeyKind);
    }
    if payload.chain_depth != 1 {
        return Err(CertError::UnsupportedChainDepth);
    }
    match payload.key_provenance {
        KEY_PROVENANCE_SE | KEY_PROVENANCE_STRONGBOX => {}
        KEY_PROVENANCE_DEV_SOFTWARE => {
            if policy == VerifierPolicy::Production {
                return Err(CertError::DevSoftwareRejected);
            }
        }
        _ => return Err(CertError::UnknownKeyProvenance),
    }
    if now_unix < payload.not_before_unix {
        return Err(CertError::NotYetValid);
    }
    if payload.not_after_unix < now_unix {
        return Err(CertError::Expired);
    }
    if !payload.capability_pubkey.is_empty() && payload.capability_pubkey == payload.endpoint_id {
        return Err(CertError::UnifiedKeySlots);
    }
    Ok(payload)
}

/// Verify a revocation list chains to the root; return its decoded payload.
/// (The revocation shape predates the issuer claim and stays append-only; it
/// travels inside the snapshot, whose authority claim covers the container.)
pub fn verify_revocation(
    list: &RevocationList,
    root_public_sec1: &[u8],
) -> Result<RevocationPayload, CertError> {
    let anchor = parse_root(root_public_sec1)?;
    verify_sig(&anchor, &list.payload, &list.root_sig)?;
    RevocationPayload::decode(list.payload.as_slice()).map_err(|_| CertError::BadPayload)
}

fn to_id32(v: &[u8]) -> Option<[u8; 32]> {
    <[u8; 32]>::try_from(v).ok()
}

/// The validated membership result a peer enforces at connection admission:
/// the set of `EndpointId`s that presented a valid, in-window cert chaining to
/// the pinned root whose **device** is unrevoked. This is the H1 enforcement
/// input and the H9 rebuild target — *distribution* of who is authorized (an
/// untrusted cache serving signed state) is distinct from *enforcement at
/// connection time*, and both funnel through this type.
///
/// The `Default` value (empty, epoch 0) is the fail-closed boot posture:
/// deny-all until the first snapshot installs.
#[derive(Clone, Default, Debug)]
pub struct AuthorizedSet {
    ids: HashSet<[u8; 32]>,
    /// Per-member cert facts the envelope verifier resolves against
    /// (byzantion/3.1): device UUID → the cert-bound `EndpointId` + the tag-9
    /// capability key. Retained from the same decode pass that builds `ids`
    /// — a member appears in both or neither. Public material only. On a
    /// (pathological) snapshot carrying two certs for one device UUID, the
    /// later cert wins here, mirroring plain map insertion.
    members: HashMap<String, MemberRecord>,
    epoch: u64,
}

/// One authorized member's cert-derived facts (see [`AuthorizedSet::members`]).
#[derive(Clone, Debug)]
pub(crate) struct MemberRecord {
    pub(crate) endpoint_id: [u8; 32],
    pub(crate) capability_pubkey: Vec<u8>,
}

impl AuthorizedSet {
    /// Rebuild from a root-signed membership snapshot (as an untrusted cache
    /// distributes it), validated against the pinned authority under
    /// `policy`.
    ///
    /// Hard `Err` — the consumer MUST keep its currently-installed set
    /// (installing empty on tamper would hand a tamperer a mesh-wide DoS
    /// lever) — on: an undecodable payload, an unknown snapshot
    /// `format_version`, an authority claim that doesn't match the pinned key
    /// byte-equal, a bad outer signature, or an inner revocation list that
    /// fails verification (silently dropping revocation would resurrect
    /// revoked devices — the mix-and-match hole the signed snapshot exists to
    /// close; an honest authority can never produce that state).
    ///
    /// Individually-invalid certs inside a validly-signed snapshot still drop
    /// silently (their `EndpointId` never enters the set).
    ///
    /// Rollback resistance is the **caller's** cross-snapshot check on
    /// [`epoch`](Self::epoch): install iff `candidate.epoch() >
    /// installed.epoch()` (a byte-identical re-read is an idempotent no-op; a
    /// fresh consumer starts at 0, authorities publish from 1).
    pub fn from_snapshot(
        snapshot: &SignedSnapshot,
        root_public_sec1: &[u8],
        now_unix: u64,
        policy: VerifierPolicy,
    ) -> Result<Self, CertError> {
        let payload = SnapshotPayload::decode(snapshot.payload.as_slice())
            .map_err(|_| CertError::BadPayload)?;
        let anchor = parse_root(root_public_sec1)?;
        if payload.authority_key_sec1.as_slice() != root_public_sec1 {
            return Err(CertError::SnapshotAuthorityMismatch);
        }
        verify_sig(&anchor, &snapshot.payload, &snapshot.root_sig)?;
        if payload.format_version != SNAPSHOT_FORMAT_VERSION {
            return Err(CertError::UnsupportedSnapshotFormatVersion);
        }
        let mut revoked_devices: HashSet<String> = HashSet::new();
        if let Some(list) = &payload.revocation {
            let rev = verify_revocation(list, root_public_sec1)?;
            revoked_devices.extend(rev.revoked_device_uuids);
        }
        let mut ids = HashSet::new();
        let mut members = HashMap::new();
        for cert in &payload.certs {
            if let Ok(cert_payload) = verify_cert(cert, root_public_sec1, now_unix, policy) {
                if revoked_devices.contains(&cert_payload.device_uuid) {
                    continue;
                }
                if let Some(id) = to_id32(&cert_payload.endpoint_id) {
                    ids.insert(id);
                    members.insert(
                        cert_payload.device_uuid,
                        MemberRecord {
                            endpoint_id: id,
                            capability_pubkey: cert_payload.capability_pubkey,
                        },
                    );
                }
            }
        }
        Ok(Self {
            ids,
            members,
            epoch: payload.epoch,
        })
    }

    /// The cert-derived facts for `device_uuid`, if it is an authorized
    /// member — the envelope verifier's clause-2/clause-4 resolution source.
    /// Crate-internal: [`verify_envelope`] is the consumer; the two narrow
    /// public accessors below ([`device_uuid_of`](Self::device_uuid_of) /
    /// [`endpoint_of`](Self::endpoint_of)) expose only the device↔endpoint
    /// binding, never the per-member record.
    pub(crate) fn member(&self, device_uuid: &str) -> Option<&MemberRecord> {
        self.members.get(device_uuid)
    }

    /// The device UUID whose installed cert binds `endpoint_id`, if any —
    /// public cert claims only. Added at byzantion/3.2 for the outbound
    /// envelope mint (the issuer stamps its OWN device UUID, resolved from
    /// its endpoint identity against the installed set — the recorded
    /// "caller that needs one").
    pub fn device_uuid_of(&self, endpoint_id: &[u8; 32]) -> Option<&str> {
        self.members
            .iter()
            .find(|(_, m)| &m.endpoint_id == endpoint_id)
            .map(|(uuid, _)| uuid.as_str())
    }

    /// The cert-bound `EndpointId` for `device_uuid`, if it is an authorized
    /// member — public cert claims only. Added at byzantion/3.2 for the
    /// outbound a2a dial (the caller names a peer by its stable device UUID;
    /// the transport dials the cert-bound endpoint).
    pub fn endpoint_of(&self, device_uuid: &str) -> Option<[u8; 32]> {
        self.members.get(device_uuid).map(|m| m.endpoint_id)
    }

    /// Whether `id` presented a valid, in-window cert for an unrevoked device.
    pub fn contains(&self, id: &[u8; 32]) -> bool {
        self.ids.contains(id)
    }

    /// Number of authorized endpoints.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether no endpoint is authorized.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The verified snapshot epoch this set was built from (`0` for the
    /// default empty set). Callers compare across snapshots to refuse
    /// rollback: install iff `candidate.epoch() > installed.epoch()`.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Iterate the authorized member `EndpointId`s (unordered).
    ///
    /// Read-only enumeration of the already-verified set — every trust
    /// decision happened in [`from_snapshot`](Self::from_snapshot); this adds
    /// none. byzantion/2.1's consumers: the coordinator's directory prune
    /// (drop non-members on epoch advance) and the daemon's
    /// once-per-peer-per-epoch removal diff (`mesh.peer_removed`).
    pub fn member_ids(&self) -> impl Iterator<Item = &[u8; 32]> {
        self.ids.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;
    const VALID_FROM: u64 = NOW - 3600;
    const VALID_UNTIL: u64 = NOW + 3600;
    const POLICY: VerifierPolicy = VerifierPolicy::AllowDevSoftware;

    /// A mint input: the mint-stamped fields deliberately zeroed so the tests
    /// prove the root — not the caller — stamps them.
    fn payload_for(id: [u8; 32], device: &str) -> CertPayload {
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

    /// A raw-signing input: every mint-stamped field set to the value a
    /// well-behaved `root` would stamp, for tests that perturb exactly one.
    fn valid_raw_payload(root: &MeshRoot, id: [u8; 32], device: &str) -> CertPayload {
        CertPayload {
            format_version: FORMAT_VERSION,
            transport_key_kind: TRANSPORT_KEY_ED25519_IROH,
            key_provenance: KEY_PROVENANCE_DEV_SOFTWARE,
            issuer_key_sec1: root.root_public_sec1(),
            ..payload_for(id, device)
        }
    }

    fn mint_for(root: &MeshRoot, id: [u8; 32], device: &str) -> DeviceCert {
        root.mint(payload_for(id, device)).unwrap()
    }

    fn snapshot_for(
        root: &MeshRoot,
        epoch: u64,
        members: &[([u8; 32], &str)],
        revoked: &[&str],
    ) -> SignedSnapshot {
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| mint_for(root, *id, dev))
            .collect();
        root.sign_snapshot(epoch, &certs, revoked)
    }

    #[test]
    fn member_ids_enumerates_the_verified_set_and_supports_the_removal_diff() {
        let root = MeshRoot::generate();
        let (a, b) = ([1u8; 32], [2u8; 32]);
        let members = [(a, "dev-a"), (b, "dev-b")];
        let old = AuthorizedSet::from_snapshot(
            &snapshot_for(&root, 1, &members, &[]),
            &root.root_public_sec1(),
            NOW,
            POLICY,
        )
        .unwrap();
        let new = AuthorizedSet::from_snapshot(
            &snapshot_for(&root, 2, &members, &["dev-b"]),
            &root.root_public_sec1(),
            NOW,
            POLICY,
        )
        .unwrap();

        let mut old_ids: Vec<_> = old.member_ids().copied().collect();
        old_ids.sort();
        assert_eq!(old_ids, vec![a, b]);

        // The byzantion/2.1 consumer shape: old ∖ new = the departed peers
        // (once per peer per epoch, never per connection).
        let removed: Vec<_> = old
            .member_ids()
            .filter(|id| !new.contains(id))
            .copied()
            .collect();
        assert_eq!(removed, vec![b]);
        assert!(AuthorizedSet::default().member_ids().next().is_none());
    }

    #[test]
    fn minted_cert_verifies_and_roundtrips() {
        let root = MeshRoot::generate();
        let id = [7u8; 32];
        let mut p = payload_for(id, "dev-uuid");
        p.allowed_routes = vec!["10.0.0.0/8".into()];
        p.capability_pubkey = [9u8; 32].to_vec();
        // A caller-supplied provenance/issuer must be overwritten by mint —
        // the software root cannot be talked into claiming SE custody.
        p.key_provenance = KEY_PROVENANCE_SE;
        p.issuer_key_sec1 = vec![0xde, 0xad];
        let cert = root.mint(p).unwrap();
        let payload = verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert_eq!(payload.endpoint_id, id.to_vec());
        assert_eq!(payload.device_uuid, "dev-uuid");
        assert_eq!(payload.user_id, "user");
        assert_eq!(payload.role, "member");
        assert_eq!(payload.chain_depth, 1);
        assert_eq!(payload.allowed_routes, vec!["10.0.0.0/8".to_string()]);
        assert_eq!(payload.format_version, FORMAT_VERSION);
        assert_eq!(payload.transport_key_kind, TRANSPORT_KEY_ED25519_IROH);
        assert_eq!(payload.capability_pubkey, [9u8; 32].to_vec());
        assert_eq!(payload.not_before_unix, VALID_FROM);
        assert_eq!(payload.not_after_unix, VALID_UNTIL);
        assert_eq!(payload.key_provenance, KEY_PROVENANCE_DEV_SOFTWARE);
        assert_eq!(payload.issuer_key_sec1, root.root_public_sec1());
    }

    #[test]
    fn tampered_payload_fails() {
        let root = MeshRoot::generate();
        let cert = mint_for(&root, [1u8; 32], "d1");

        // Flip a byte inside the endpoint_id VALUE (tag 1 encodes as
        // [0x0a, 0x20, <32 id bytes>], so index 5 is id byte 3): the payload
        // stays prost-decodable and the issuer claim is untouched, so the
        // failure is exactly the signature check.
        let mut sig_tamper = cert.clone();
        sig_tamper.payload[5] ^= 0x01;
        assert_eq!(
            verify_cert(&sig_tamper, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::BadSignature)
        );

        // Break the first tag byte: undecodable payload.
        let mut decode_tamper = cert;
        decode_tamper.payload[0] = 0xff;
        let res = verify_cert(&decode_tamper, &root.root_public_sec1(), NOW, POLICY);
        assert!(res.is_err(), "undecodable payload must reject, got {res:?}");
    }

    #[test]
    fn validity_window_is_enforced_both_ends() {
        let root = MeshRoot::generate();
        let mut expired = payload_for([2u8; 32], "d2");
        expired.not_after_unix = NOW - 1;
        let cert = root.mint(expired).unwrap();
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::Expired)
        );

        let mut premature = payload_for([3u8; 32], "d3");
        premature.not_before_unix = NOW + 1;
        let cert = root.mint(premature).unwrap();
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::NotYetValid)
        );
    }

    #[test]
    fn foreign_root_cert_fails_at_issuer_resolution() {
        // A foreign root's mint stamps ITS OWN key as the issuer claim, which
        // does not resolve against our pinned anchor — the walk rejects
        // before any signature check.
        let root = MeshRoot::generate();
        let foreign = MeshRoot::generate();
        let cert = mint_for(&foreign, [3u8; 32], "d3");
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnknownIssuer)
        );
    }

    #[test]
    fn forged_issuer_claim_fails_bad_signature() {
        // The claim is never a key source: a cert claiming the pinned root as
        // its issuer but signed by an attacker key resolves fine (the claim
        // matches) and then MUST fail signature verification under the
        // RESOLVED PINNED key — passing would mean we verified against the
        // embedded claim bytes.
        let root = MeshRoot::generate();
        let attacker = MeshRoot::generate();
        let mut forged = valid_raw_payload(&attacker, [4u8; 32], "d4");
        forged.issuer_key_sec1 = root.root_public_sec1();
        let cert = attacker.sign_raw_for_tests(&forged);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::BadSignature)
        );
    }

    #[test]
    fn wrong_issuer_claim_on_root_signed_cert_is_rejected() {
        // The walk-runs proof (falsifiable): a cert VALIDLY signed by the
        // pinned root whose issuer claim names a different key would pass iff
        // the verifier ignored the field — rejection proves the resolution
        // step executes and gates.
        let root = MeshRoot::generate();
        let other = MeshRoot::generate();
        let mut wrong = valid_raw_payload(&root, [5u8; 32], "d5");
        wrong.issuer_key_sec1 = other.root_public_sec1();
        let cert = root.sign_raw_for_tests(&wrong);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnknownIssuer)
        );
    }

    #[test]
    fn malformed_root_key_and_signature_are_distinguished() {
        let root = MeshRoot::generate();
        let cert = mint_for(&root, [4u8; 32], "d4");
        assert_eq!(
            verify_cert(&cert, b"not-a-sec1-key", NOW, POLICY),
            Err(CertError::BadRootKey)
        );
        let mut bad_sig = cert.clone();
        bad_sig.root_sig = vec![0u8; 3];
        assert_eq!(
            verify_cert(&bad_sig, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::BadSignatureEncoding)
        );
    }

    #[test]
    fn unknown_format_version_and_key_kind_are_rejected() {
        // A well-behaved root never emits these; a validator must still refuse
        // them rather than silent-ignore (ADR 0011 decision 4).
        let root = MeshRoot::generate();
        let mut future_version = valid_raw_payload(&root, [5u8; 32], "d5");
        future_version.format_version = FORMAT_VERSION + 1;
        let cert = root.sign_raw_for_tests(&future_version);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnsupportedFormatVersion)
        );

        let mut alien_kind = valid_raw_payload(&root, [6u8; 32], "d6");
        alien_kind.transport_key_kind = TRANSPORT_KEY_ED25519_IROH + 1;
        let cert = root.sign_raw_for_tests(&alien_kind);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnsupportedTransportKeyKind)
        );
    }

    #[test]
    fn chain_depth_other_than_one_is_rejected() {
        // v1 defines no intermediates: a deeper (or zero) chain fails closed —
        // the designed old-verifier behavior for future chain shapes.
        let root = MeshRoot::generate();
        for depth in [0u32, 2, 7] {
            let mut deep = valid_raw_payload(&root, [7u8; 32], "d7");
            deep.chain_depth = depth;
            let cert = root.sign_raw_for_tests(&deep);
            assert_eq!(
                verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
                Err(CertError::UnsupportedChainDepth),
                "chain_depth {depth} must be rejected"
            );
        }
    }

    #[test]
    fn dev_software_is_rejected_under_production_policy() {
        // The provenance × policy matrix lives in tests/format_freeze_table.rs;
        // this is the load-bearing arm for everything the software root mints.
        let root = MeshRoot::generate();
        let cert = mint_for(&root, [8u8; 32], "d8");
        assert!(
            verify_cert(
                &cert,
                &root.root_public_sec1(),
                NOW,
                VerifierPolicy::AllowDevSoftware
            )
            .is_ok()
        );
        assert_eq!(
            verify_cert(
                &cert,
                &root.root_public_sec1(),
                NOW,
                VerifierPolicy::Production
            ),
            Err(CertError::DevSoftwareRejected)
        );
    }

    #[test]
    fn legacy_cert_without_provenance_and_issuer_is_rejected() {
        // A pre-byzantion/1.2 cert lacks tags 12/13: prost decodes 0/empty.
        // The empty issuer claim fails resolution — fail closed; re-mint,
        // never convert.
        let root = MeshRoot::generate();
        let mut legacy = valid_raw_payload(&root, [9u8; 32], "d9");
        legacy.key_provenance = 0;
        legacy.issuer_key_sec1 = vec![];
        let cert = root.sign_raw_for_tests(&legacy);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnknownIssuer)
        );

        // With only the issuer present (tag 13 but no tag 12), the zero
        // provenance is outside the closed enum — rejected under BOTH
        // policies.
        let mut no_provenance = valid_raw_payload(&root, [9u8; 32], "d9");
        no_provenance.key_provenance = 0;
        let cert = root.sign_raw_for_tests(&no_provenance);
        for policy in [VerifierPolicy::Production, VerifierPolicy::AllowDevSoftware] {
            assert_eq!(
                verify_cert(&cert, &root.root_public_sec1(), NOW, policy),
                Err(CertError::UnknownKeyProvenance)
            );
        }
    }

    #[test]
    fn unified_key_slots_are_rejected_at_mint_and_verify() {
        // ADR 0015 decision 4: capability_pubkey == endpoint_id is forbidden.
        let root = MeshRoot::generate();
        let id = [5u8; 32];
        let mut unified = payload_for(id, "d5");
        unified.capability_pubkey = id.to_vec();
        // Mint refuses at the source…
        assert_eq!(root.mint(unified), Err(CertError::UnifiedKeySlots));
        // …and a validator refuses even a root-signed unified cert.
        let mut unified_raw = valid_raw_payload(&root, id, "d5");
        unified_raw.capability_pubkey = id.to_vec();
        let cert = root.sign_raw_for_tests(&unified_raw);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY),
            Err(CertError::UnifiedKeySlots)
        );
        // A distinct (or absent) capability key passes.
        let mut distinct = payload_for(id, "d5");
        distinct.capability_pubkey = [6u8; 32].to_vec();
        let cert = root.mint(distinct).unwrap();
        assert!(verify_cert(&cert, &root.root_public_sec1(), NOW, POLICY).is_ok());
    }

    #[test]
    fn snapshot_roundtrip_provisions_and_revokes_by_device() {
        let root = MeshRoot::generate();
        let a = [10u8; 32];
        let b = [11u8; 32];
        let members = [(a, "device-a"), (b, "device-b")];
        let pk = root.root_public_sec1();

        // Epoch 1: everyone provisioned, no revocation.
        let snap1 = snapshot_for(&root, 1, &members, &[]);
        let set = AuthorizedSet::from_snapshot(&snap1, &pk, NOW, POLICY).unwrap();
        assert_eq!(set.len(), 2);
        assert!(set.contains(&a) && set.contains(&b));
        assert_eq!(set.epoch(), 1);

        // Epoch 2: device-b revoked — its endpoint leaves the set atomically
        // with the epoch advance.
        let snap2 = snapshot_for(&root, 2, &members, &["device-b"]);
        let set2 = AuthorizedSet::from_snapshot(&snap2, &pk, NOW, POLICY).unwrap();
        assert!(set2.contains(&a) && !set2.contains(&b));
        assert_eq!(set2.epoch(), 2);

        // The inner revocation's doc-deprecated seq is stamped = epoch.
        let payload = SnapshotPayload::decode(snap2.payload.as_slice()).unwrap();
        let rev = verify_revocation(payload.revocation.as_ref().unwrap(), &pk).unwrap();
        assert_eq!(rev.seq, 2);
        // No revocation ever happened at epoch 1: the field is absent.
        let payload1 = SnapshotPayload::decode(snap1.payload.as_slice()).unwrap();
        assert!(payload1.revocation.is_none());
    }

    #[test]
    fn epoch_monotonicity_is_caller_owned() {
        // Retiring a cert = omitting it from the next snapshot (freeze item ②
        // declined); resurrection-by-replay is blocked by the CALLER's
        // install-iff-greater check, demonstrated here.
        let root = MeshRoot::generate();
        let old_key = [12u8; 32];
        let new_key = [13u8; 32];
        let pk = root.root_public_sec1();

        let snap1 = snapshot_for(&root, 1, &[(old_key, "device-x")], &[]);
        let snap2 = snapshot_for(&root, 2, &[(new_key, "device-x")], &[]);

        let mut installed = AuthorizedSet::from_snapshot(&snap1, &pk, NOW, POLICY).unwrap();
        let candidate = AuthorizedSet::from_snapshot(&snap2, &pk, NOW, POLICY).unwrap();
        // Epoch 2 supersedes: the rotated-out key is gone at install.
        assert!(candidate.epoch() > installed.epoch());
        installed = candidate;
        assert!(installed.contains(&new_key) && !installed.contains(&old_key));

        // Replaying the (validly signed) old snapshot yields a LOWER epoch —
        // the caller refuses to install it.
        let replay = AuthorizedSet::from_snapshot(&snap1, &pk, NOW, POLICY).unwrap();
        assert!(
            replay.epoch() <= installed.epoch(),
            "replay must not supersede"
        );
    }

    #[test]
    fn device_revocation_covers_every_cert_for_that_device() {
        // The 0011 point of device-scoped revocation: a rotated (re-keyed)
        // cert for the same device is dead too — no per-EndpointId
        // enumeration by the root.
        let root = MeshRoot::generate();
        let old_key = [12u8; 32];
        let new_key = [13u8; 32];
        let members = [(old_key, "device-x"), (new_key, "device-x")];
        let snap = snapshot_for(&root, 1, &members, &["device-x"]);
        let set =
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert!(set.is_empty());
    }

    #[test]
    fn invalid_and_foreign_certs_inside_a_valid_snapshot_drop_silently() {
        let root = MeshRoot::generate();
        let foreign = MeshRoot::generate();
        let good = [20u8; 32];
        let bad = [21u8; 32];
        let mut tampered = mint_for(&root, [22u8; 32], "d-t");
        tampered.payload[0] ^= 0xff;
        let certs = vec![
            mint_for(&root, good, "d-good"),
            mint_for(&foreign, bad, "d-bad"), // chains to the wrong root
            tampered,
        ];
        let snap = root.sign_snapshot(1, &certs, &[]);
        let set =
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).unwrap();
        assert_eq!(set.len(), 1);
        assert!(set.contains(&good));
        assert!(!set.contains(&bad));
    }

    #[test]
    fn snapshot_outer_tamper_is_a_hard_err() {
        // A tampered snapshot must never verify into a (silently empty or
        // altered) set — the consumer keeps its installed one.
        let root = MeshRoot::generate();
        let snap = snapshot_for(&root, 3, &[([30u8; 32], "device-a")], &[]);
        let pk = root.root_public_sec1();

        let mut payload_tamper = snap.clone();
        let idx = payload_tamper.payload.len() / 2;
        payload_tamper.payload[idx] ^= 0xff;
        assert!(AuthorizedSet::from_snapshot(&payload_tamper, &pk, NOW, POLICY).is_err());

        let mut sig_tamper = snap;
        sig_tamper.root_sig[0] ^= 0xff;
        assert!(AuthorizedSet::from_snapshot(&sig_tamper, &pk, NOW, POLICY).is_err());
    }

    #[test]
    fn foreign_or_mismatched_snapshot_authority_is_a_hard_err() {
        let root = MeshRoot::generate();
        let foreign = MeshRoot::generate();
        let cert = mint_for(&root, [31u8; 32], "device-a");

        // A snapshot signed by (and claiming) a foreign authority.
        let foreign_snap = foreign.sign_snapshot(1, std::slice::from_ref(&cert), &[]);
        assert_eq!(
            AuthorizedSet::from_snapshot(&foreign_snap, &root.root_public_sec1(), NOW, POLICY)
                .err(),
            Some(CertError::SnapshotAuthorityMismatch)
        );

        // The claim is never a key source: a snapshot CLAIMING our pinned
        // authority but signed by a foreign key resolves, then fails the
        // signature check under the pinned key.
        let forged_payload = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch: 1,
            authority_key_sec1: root.root_public_sec1(),
            certs: vec![cert],
            revocation: None,
        };
        let forged = foreign.sign_snapshot_raw_for_tests(&forged_payload);
        assert_eq!(
            AuthorizedSet::from_snapshot(&forged, &root.root_public_sec1(), NOW, POLICY).err(),
            Some(CertError::BadSignature)
        );
    }

    #[test]
    fn unknown_snapshot_format_version_is_a_hard_err() {
        let root = MeshRoot::generate();
        let alien = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION + 1,
            epoch: 1,
            authority_key_sec1: root.root_public_sec1(),
            certs: vec![mint_for(&root, [32u8; 32], "device-a")],
            revocation: None,
        };
        let snap = root.sign_snapshot_raw_for_tests(&alien);
        assert_eq!(
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).err(),
            Some(CertError::UnsupportedSnapshotFormatVersion)
        );
    }

    #[test]
    fn invalid_inner_revocation_is_a_hard_err() {
        // Silently dropping an unverifiable revocation list would resurrect
        // revoked devices while keeping the certs — the mix-and-match hole
        // the signed snapshot closes. An honest authority can never produce
        // this state (the outer signature covers the inner list), so it
        // always indicates malfunction or cross-key mixing: fail closed.
        let root = MeshRoot::generate();
        let foreign = MeshRoot::generate();
        let cert = mint_for(&root, [33u8; 32], "device-a");
        // Build a foreign-signed revocation list naming device-a…
        let foreign_snap = foreign.sign_snapshot(1, &[], &["device-a"]);
        let foreign_payload = SnapshotPayload::decode(foreign_snap.payload.as_slice()).unwrap();
        // …and embed it in an otherwise-valid snapshot signed by OUR root.
        let mixed = SnapshotPayload {
            format_version: SNAPSHOT_FORMAT_VERSION,
            epoch: 2,
            authority_key_sec1: root.root_public_sec1(),
            certs: vec![cert],
            revocation: foreign_payload.revocation,
        };
        let snap = root.sign_snapshot_raw_for_tests(&mixed);
        assert_eq!(
            AuthorizedSet::from_snapshot(&snap, &root.root_public_sec1(), NOW, POLICY).err(),
            Some(CertError::BadSignature)
        );
    }

    // =========================================================================
    // The external-signer mint API (byzantion/1.5): the same stamping
    // discipline as mint/sign_snapshot, signature factored out. The
    // format-identity and Production-admission arms live in
    // tests/format_freeze_table.rs (+ the proptest sibling).
    // =========================================================================

    /// A fixed software signer standing in for the platform secure element —
    /// shared between a [`MeshRoot`] and direct p256 signing so the parity
    /// checks are byte-exact end-to-end (RFC 6979 determinism).
    fn fixed_signing_key() -> SigningKey {
        SigningKey::from_slice(&[0x42u8; 32]).unwrap()
    }

    #[test]
    fn external_builder_stamps_like_mint_with_external_custody() {
        let root = MeshRoot::generate();
        let issuer = root.root_public_sec1();
        // Caller-supplied stamped fields must be overwritten — in particular
        // the external path cannot be talked INTO dev_software (the mirror of
        // mint's cannot-be-talked-into-SE test).
        let mut p = payload_for([7u8; 32], "dev-uuid");
        p.format_version = 99;
        p.transport_key_kind = 7;
        p.key_provenance = KEY_PROVENANCE_DEV_SOFTWARE;
        p.issuer_key_sec1 = vec![0xde, 0xad];
        let bytes =
            external_cert_payload_bytes(p, ExternalKeyCustody::SecureEnclave, &issuer).unwrap();
        let decoded = CertPayload::decode(bytes.as_slice()).unwrap();
        assert_eq!(decoded.format_version, FORMAT_VERSION);
        assert_eq!(decoded.transport_key_kind, TRANSPORT_KEY_ED25519_IROH);
        assert_eq!(decoded.key_provenance, KEY_PROVENANCE_SE);
        assert_eq!(decoded.issuer_key_sec1, issuer);
    }

    #[test]
    fn external_custody_enum_is_closed_over_exactly_the_two_hardware_tokens() {
        let root = MeshRoot::generate();
        let issuer = root.root_public_sec1();
        // No wildcard arm: adding a variant fails compilation here, forcing
        // the wire mapping (and the verifier matrix) to be revisited.
        for custody in [
            ExternalKeyCustody::SecureEnclave,
            ExternalKeyCustody::StrongBox,
        ] {
            let expected = match custody {
                ExternalKeyCustody::SecureEnclave => KEY_PROVENANCE_SE,
                ExternalKeyCustody::StrongBox => KEY_PROVENANCE_STRONGBOX,
            };
            let bytes = external_cert_payload_bytes(payload_for([9u8; 32], "d9"), custody, &issuer)
                .unwrap();
            let decoded = CertPayload::decode(bytes.as_slice()).unwrap();
            assert_eq!(decoded.key_provenance, expected);
        }
    }

    #[test]
    fn external_builders_refuse_unified_slots_and_garbage_keys() {
        let root = MeshRoot::generate();
        let id = [5u8; 32];
        // mint's unified-slot guard, verbatim, at the external source.
        let mut unified = payload_for(id, "d5");
        unified.capability_pubkey = id.to_vec();
        assert_eq!(
            external_cert_payload_bytes(
                unified,
                ExternalKeyCustody::SecureEnclave,
                &root.root_public_sec1()
            ),
            Err(CertError::UnifiedKeySlots)
        );
        // Fail fast on an issuer/authority key that can never verify.
        assert_eq!(
            external_cert_payload_bytes(
                payload_for(id, "d5"),
                ExternalKeyCustody::SecureEnclave,
                b"not-a-sec1-key"
            ),
            Err(CertError::BadRootKey)
        );
        assert_eq!(
            external_snapshot_payload_bytes(1, &[], None, b"not-a-sec1-key"),
            Err(CertError::BadRootKey)
        );
    }

    #[test]
    fn externally_signed_cert_verifies_under_production() {
        let signer = fixed_signing_key();
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let bytes = external_cert_payload_bytes(
            payload_for([8u8; 32], "d8"),
            ExternalKeyCustody::SecureEnclave,
            &issuer,
        )
        .unwrap();
        let sig: Signature = signer.sign(&bytes);
        let cert = assemble_cert(bytes, sig.to_bytes().to_vec());
        let payload = verify_cert(&cert, &issuer, NOW, VerifierPolicy::Production).unwrap();
        assert_eq!(payload.key_provenance, KEY_PROVENANCE_SE);
    }

    #[test]
    fn external_snapshot_builder_is_byte_exact_with_sign_snapshot() {
        // One key drives both paths: sign_snapshot internally, and the
        // external build-sign-assemble sequence with direct p256 signing.
        // RFC 6979 makes equality byte-exact end-to-end, signature included.
        let signing = fixed_signing_key();
        let root = MeshRoot {
            signing: signing.clone(),
        };
        let certs = vec![
            mint_for(&root, [1u8; 32], "device-a"),
            mint_for(&root, [2u8; 32], "device-b"),
        ];

        // No-revocation arm (the byzantion/1.5 provision shape).
        let via_root = root.sign_snapshot(1, &certs, &[]);
        let payload_bytes =
            external_snapshot_payload_bytes(1, &certs, None, &root.root_public_sec1()).unwrap();
        assert_eq!(payload_bytes, via_root.payload);
        let sig: Signature = signing.sign(&payload_bytes);
        assert_eq!(
            assemble_snapshot(payload_bytes, sig.to_bytes().to_vec()),
            via_root
        );

        // Revocation arm: the external builder embeds a PRE-SIGNED inner
        // list (extracted from sign_snapshot's output — there is no external
        // revocation builder, by decision).
        let via_root2 = root.sign_snapshot(2, &certs, &["device-b"]);
        let decoded = SnapshotPayload::decode(via_root2.payload.as_slice()).unwrap();
        let pb2 = external_snapshot_payload_bytes(
            2,
            &certs,
            decoded.revocation,
            &root.root_public_sec1(),
        )
        .unwrap();
        assert_eq!(pb2, via_root2.payload);
        let sig2: Signature = signing.sign(&pb2);
        assert_eq!(assemble_snapshot(pb2, sig2.to_bytes().to_vec()), via_root2);
    }
}
