// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The P-256 mesh DeviceCert (ADR 0011 field model) — **without `mesh_ip`**.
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
//! the software stand-in for the phone Secure Enclave root (ADR 0011). This
//! crate is deliberately iroh-free (pure trust logic); the transport that
//! consumes it lives behind `proxenos-ipc`'s `mesh` feature.
//!
//! Revocation is **device-scoped** (ADR 0011 decision 1: the identity is the
//! stable device UUID; keys are rotatable *attributes* of it) — revoking a
//! device invalidates every cert bound to that UUID without the phone having
//! to enumerate every `EndpointId` it ever issued. Cert-hash-scoped revocation
//! (single-cert rotation hygiene) is an explicitly-open format-freeze item.
//!
//! Graduated from `spikes/iroh-mesh` (the recorded H1/H9 evidence).
#![deny(missing_docs)]

use std::collections::HashSet;

use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use prost::Message;

/// The cert-format version this crate mints and validates. Trust-affecting
/// evolution (a new signature algorithm, a new transport-key kind) is a new
/// version — ADR 0011's sole migration hook; an unknown version is rejected,
/// never silently ignored.
pub const FORMAT_VERSION: u32 = 1;

/// [`CertPayload::transport_key_kind`] discriminant: the transport-identity
/// slot holds a 32-byte Ed25519 iroh `EndpointId` (ADR 0015). The only kind
/// format-version 1 admits.
pub const TRANSPORT_KEY_ED25519_IROH: u32 = 1;

/// The signed body of a DeviceCert. Canonical bytes = `encode_to_vec()` (prost
/// encodes non-map fields in tag order, deterministic within this impl).
/// Field tags are append-only.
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
    /// Retained reserved field (depth-1 = phone→device; ≥2 reserved for `ee/`).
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

/// The signed body of a revocation list (monotonic `seq`). Device-scoped:
/// revoking a UUID invalidates every cert bound to it (past, and future until
/// the UUID leaves the list) — see the crate docs for why this keys on the
/// device rather than on the rotatable `EndpointId`.
#[derive(Clone, PartialEq, Message)]
pub struct RevocationPayload {
    /// Monotonic sequence number — consumers refuse a lower-seq rollback.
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

/// Why a cert (or revocation list) failed mint-time validation or
/// verification.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CertError {
    /// The signature does not chain to the trusted root (covers tampered
    /// payloads, foreign-root signatures, and self-signed certs).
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
}

/// A mesh root signer: a P-256 signing key that mints DeviceCerts and signs
/// revocation lists. The private key never leaves this struct — an untrusted
/// cache redistributes only the signed outputs (the H9 property).
///
/// This is the **software** root (RFC 6979 deterministic ECDSA per ADR 0011);
/// the phone Secure-Enclave root (H6, deferred) replaces it with byte-identical
/// cert output.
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
    pub fn root_public_sec1(&self) -> Vec<u8> {
        self.signing.verifying_key().to_sec1_bytes().to_vec()
    }

    /// Mint a DeviceCert over `payload`. The root — not the caller — stamps
    /// `format_version` and `transport_key_kind` (this root only mints
    /// [`FORMAT_VERSION`] / [`TRANSPORT_KEY_ED25519_IROH`] certs), and refuses
    /// the forbidden key-slot unification at the source, not just at verify.
    pub fn mint(&self, mut payload: CertPayload) -> Result<DeviceCert, CertError> {
        payload.format_version = FORMAT_VERSION;
        payload.transport_key_kind = TRANSPORT_KEY_ED25519_IROH;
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

    /// Sign a revocation list at sequence `seq` revoking the given device
    /// UUIDs.
    pub fn sign_revocation(&self, seq: u64, revoked_device_uuids: &[&str]) -> RevocationList {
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

    /// Sign an arbitrary payload WITHOUT the mint-time stamping/validation —
    /// test-only, for exercising verify-side rejection of payloads a
    /// well-behaved root would never emit.
    #[cfg(test)]
    fn sign_raw_for_tests(&self, payload: &CertPayload) -> DeviceCert {
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&bytes);
        DeviceCert {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        }
    }
}

fn verify_p256(root_public_sec1: &[u8], msg: &[u8], sig_bytes: &[u8]) -> Result<(), CertError> {
    let vk = VerifyingKey::from_sec1_bytes(root_public_sec1).map_err(|_| CertError::BadRootKey)?;
    let sig = Signature::from_slice(sig_bytes).map_err(|_| CertError::BadSignatureEncoding)?;
    vk.verify(msg, &sig).map_err(|_| CertError::BadSignature)
}

/// Verify a DeviceCert chains to `root_public_sec1` and is valid at
/// `now_unix`; return its decoded payload. A tampered payload, a foreign-root
/// signature, or a self-signed cert all fail here (`BadSignature`); an unknown
/// `format_version` or `transport_key_kind` is rejected (never silent-ignored
/// — ADR 0011 decision 4); a cert whose `capability_pubkey` equals its
/// `endpoint_id` fails with [`CertError::UnifiedKeySlots`] (ADR 0015
/// decision 4).
pub fn verify_cert(
    cert: &DeviceCert,
    root_public_sec1: &[u8],
    now_unix: u64,
) -> Result<CertPayload, CertError> {
    verify_p256(root_public_sec1, &cert.payload, &cert.root_sig)?;
    let payload =
        CertPayload::decode(cert.payload.as_slice()).map_err(|_| CertError::BadPayload)?;
    if payload.format_version != FORMAT_VERSION {
        return Err(CertError::UnsupportedFormatVersion);
    }
    if payload.transport_key_kind != TRANSPORT_KEY_ED25519_IROH {
        return Err(CertError::UnsupportedTransportKeyKind);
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
pub fn verify_revocation(
    list: &RevocationList,
    root_public_sec1: &[u8],
) -> Result<RevocationPayload, CertError> {
    verify_p256(root_public_sec1, &list.payload, &list.root_sig)?;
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
#[derive(Clone, Default, Debug)]
pub struct AuthorizedSet {
    ids: HashSet<[u8; 32]>,
    revocation_seq: u64,
}

impl AuthorizedSet {
    /// Rebuild from phone-root-signed state (as an untrusted cache distributes
    /// it). Invalid certs are silently dropped (their `EndpointId` never enters
    /// the set); certs for revoked devices are excluded. Rollback resistance is
    /// the **caller's** cross-snapshot check: refuse to install a rebuilt set
    /// whose [`revocation_seq`](Self::revocation_seq) is lower than the
    /// currently installed one. (The production coordinator-cache design
    /// versions the *snapshot* — one monotonic epoch over certs + revocation
    /// delivered atomically — so provisioning updates are never hostage to
    /// revocation-list delivery; that epoch lives at snapshot scope, above
    /// this type.)
    pub fn from_state(
        certs: &[DeviceCert],
        revocation: Option<&RevocationList>,
        root_public_sec1: &[u8],
        now_unix: u64,
    ) -> Self {
        let mut revoked_devices: HashSet<String> = HashSet::new();
        let mut revocation_seq = 0;
        if let Some(list) = revocation {
            if let Ok(rev) = verify_revocation(list, root_public_sec1) {
                revocation_seq = rev.seq;
                revoked_devices.extend(rev.revoked_device_uuids);
            }
        }
        let mut ids = HashSet::new();
        for cert in certs {
            if let Ok(payload) = verify_cert(cert, root_public_sec1, now_unix) {
                if revoked_devices.contains(&payload.device_uuid) {
                    continue;
                }
                if let Some(id) = to_id32(&payload.endpoint_id) {
                    ids.insert(id);
                }
            }
        }
        Self {
            ids,
            revocation_seq,
        }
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

    /// The verified revocation-list sequence this set was built against
    /// (`0` when built without one). Callers compare across snapshots to
    /// refuse rollback (monotonicity).
    pub fn revocation_seq(&self) -> u64 {
        self.revocation_seq
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;
    const VALID_FROM: u64 = NOW - 3600;
    const VALID_UNTIL: u64 = NOW + 3600;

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
        }
    }

    fn mint_for(root: &MeshRoot, id: [u8; 32], device: &str) -> DeviceCert {
        root.mint(payload_for(id, device)).unwrap()
    }

    #[test]
    fn minted_cert_verifies_and_roundtrips() {
        let root = MeshRoot::generate();
        let id = [7u8; 32];
        let mut p = payload_for(id, "dev-uuid");
        p.allowed_routes = vec!["10.0.0.0/8".into()];
        p.capability_pubkey = [9u8; 32].to_vec();
        let cert = root.mint(p).unwrap();
        let payload = verify_cert(&cert, &root.root_public_sec1(), NOW).unwrap();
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
    }

    #[test]
    fn tampered_payload_fails_bad_signature() {
        let root = MeshRoot::generate();
        let mut cert = mint_for(&root, [1u8; 32], "d1");
        cert.payload[0] ^= 0xff;
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW),
            Err(CertError::BadSignature)
        );
    }

    #[test]
    fn validity_window_is_enforced_both_ends() {
        let root = MeshRoot::generate();
        let mut expired = payload_for([2u8; 32], "d2");
        expired.not_after_unix = NOW - 1;
        let cert = root.mint(expired).unwrap();
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW),
            Err(CertError::Expired)
        );

        let mut premature = payload_for([3u8; 32], "d3");
        premature.not_before_unix = NOW + 1;
        let cert = root.mint(premature).unwrap();
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW),
            Err(CertError::NotYetValid)
        );
    }

    #[test]
    fn foreign_root_cert_fails_bad_signature() {
        let root = MeshRoot::generate();
        let foreign = MeshRoot::generate();
        let cert = mint_for(&foreign, [3u8; 32], "d3");
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW),
            Err(CertError::BadSignature)
        );
    }

    #[test]
    fn malformed_root_key_and_signature_are_distinguished() {
        let root = MeshRoot::generate();
        let cert = mint_for(&root, [4u8; 32], "d4");
        assert_eq!(
            verify_cert(&cert, b"not-a-sec1-key", NOW),
            Err(CertError::BadRootKey)
        );
        let mut bad_sig = cert.clone();
        bad_sig.root_sig = vec![0u8; 3];
        assert_eq!(
            verify_cert(&bad_sig, &root.root_public_sec1(), NOW),
            Err(CertError::BadSignatureEncoding)
        );
    }

    #[test]
    fn unknown_format_version_and_key_kind_are_rejected() {
        // A well-behaved root never emits these; a validator must still refuse
        // them rather than silent-ignore (ADR 0011 decision 4).
        let root = MeshRoot::generate();
        let mut future_version = payload_for([5u8; 32], "d5");
        future_version.format_version = FORMAT_VERSION + 1;
        future_version.transport_key_kind = TRANSPORT_KEY_ED25519_IROH;
        let cert = root.sign_raw_for_tests(&future_version);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW),
            Err(CertError::UnsupportedFormatVersion)
        );

        let mut alien_kind = payload_for([6u8; 32], "d6");
        alien_kind.format_version = FORMAT_VERSION;
        alien_kind.transport_key_kind = TRANSPORT_KEY_ED25519_IROH + 1;
        let cert = root.sign_raw_for_tests(&alien_kind);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW),
            Err(CertError::UnsupportedTransportKeyKind)
        );
    }

    #[test]
    fn unified_key_slots_are_rejected_at_mint_and_verify() {
        // ADR 0015 decision 4: capability_pubkey == endpoint_id is forbidden.
        let root = MeshRoot::generate();
        let id = [5u8; 32];
        let mut unified = payload_for(id, "d5");
        unified.capability_pubkey = id.to_vec();
        // Mint refuses at the source…
        assert_eq!(root.mint(unified.clone()), Err(CertError::UnifiedKeySlots));
        // …and a validator refuses even a root-signed unified cert.
        unified.format_version = FORMAT_VERSION;
        unified.transport_key_kind = TRANSPORT_KEY_ED25519_IROH;
        let cert = root.sign_raw_for_tests(&unified);
        assert_eq!(
            verify_cert(&cert, &root.root_public_sec1(), NOW),
            Err(CertError::UnifiedKeySlots)
        );
        // A distinct (or absent) capability key passes.
        let mut distinct = payload_for(id, "d5");
        distinct.capability_pubkey = [6u8; 32].to_vec();
        let cert = root.mint(distinct).unwrap();
        assert!(verify_cert(&cert, &root.root_public_sec1(), NOW).is_ok());
    }

    #[test]
    fn authorized_set_provisions_and_revokes_by_device() {
        let root = MeshRoot::generate();
        let a = [10u8; 32];
        let b = [11u8; 32];
        let certs = vec![
            mint_for(&root, a, "device-a"),
            mint_for(&root, b, "device-b"),
        ];
        let pk = root.root_public_sec1();

        let set = AuthorizedSet::from_state(&certs, None, &pk, NOW);
        assert_eq!(set.len(), 2);
        assert!(set.contains(&a) && set.contains(&b));
        assert_eq!(set.revocation_seq(), 0);

        // Revoke device-b: its endpoint leaves the set; the seq is recorded
        // for the caller's cross-snapshot monotonicity check.
        let rev = root.sign_revocation(1, &["device-b"]);
        let set = AuthorizedSet::from_state(&certs, Some(&rev), &pk, NOW);
        assert!(set.contains(&a) && !set.contains(&b));
        assert_eq!(set.revocation_seq(), 1);

        // A rollback (older list) yields a LOWER seq — the caller refuses to
        // install it by comparing against the currently installed set.
        let stale = root.sign_revocation(0, &[]);
        let rolled = AuthorizedSet::from_state(&certs, Some(&stale), &pk, NOW);
        assert!(rolled.revocation_seq() < set.revocation_seq());
    }

    #[test]
    fn device_revocation_covers_every_cert_for_that_device() {
        // The 0011 point of device-scoped revocation: a rotated (re-keyed)
        // cert for the same device is dead too — no per-EndpointId
        // enumeration by the root.
        let root = MeshRoot::generate();
        let old_key = [12u8; 32];
        let new_key = [13u8; 32];
        let certs = vec![
            mint_for(&root, old_key, "device-x"),
            mint_for(&root, new_key, "device-x"),
        ];
        let rev = root.sign_revocation(1, &["device-x"]);
        let set = AuthorizedSet::from_state(&certs, Some(&rev), &root.root_public_sec1(), NOW);
        assert!(set.is_empty());
    }

    #[test]
    fn invalid_and_foreign_certs_never_enter_the_set() {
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
        let set = AuthorizedSet::from_state(&certs, None, &root.root_public_sec1(), NOW);
        assert_eq!(set.len(), 1);
        assert!(set.contains(&good));
        assert!(!set.contains(&bad));
    }

    #[test]
    fn tampered_revocation_list_is_ignored() {
        let root = MeshRoot::generate();
        let a = [30u8; 32];
        let certs = vec![mint_for(&root, a, "device-a")];
        let mut rev = root.sign_revocation(5, &["device-a"]);
        rev.payload[0] ^= 0xff;
        // The tampered list fails verification, so A stays authorized and the
        // seq stays 0 — a compromised cache cannot forge a revocation.
        let set = AuthorizedSet::from_state(&certs, Some(&rev), &root.root_public_sec1(), NOW);
        assert!(set.contains(&a));
        assert_eq!(set.revocation_seq(), 0);
    }
}
