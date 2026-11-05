// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! The P-256 DeviceCert (ADR 0011 Nebula field model) — **without `mesh_ip`**.
//!
//! Per the plan's locked decision + ADR 0015: the cert binds the
//! Ed25519 iroh `EndpointId` as the transport-identity slot; the addressing
//! anchor is `DeviceCert-signs-EndpointId` (no overlay IP). `role`,
//! `chain_depth`, `allowed_routes` are retained reserved fields; the
//! `capability_pubkey` is the **distinct** future/0022 slot (never the same key
//! as the transport `EndpointId`). Root signing is P-256/ECDSA, deterministic
//! (RFC 6979, ecdsa's default) — the software stand-in for the phone Secure
//! Enclave. This module is deliberately iroh-free (pure trust logic).

use std::collections::HashSet;
use std::fmt;

use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use prost::Message;

/// The signed body of a DeviceCert. Canonical bytes = `encode_to_vec()` (prost
/// encodes non-map fields in tag order, deterministic within this impl).
#[derive(Clone, PartialEq, Message)]
pub struct CertPayload {
    /// The 32-byte Ed25519 iroh `EndpointId` — the transport-identity slot.
    #[prost(bytes = "vec", tag = "1")]
    pub endpoint_id: Vec<u8>,
    /// Stable opaque device identity (ADR 0011 dec 1). Keys are attributes of it.
    #[prost(string, tag = "2")]
    pub device_uuid: String,
    #[prost(string, tag = "3")]
    pub user_id: String,
    /// Retained reserved authorization field.
    #[prost(string, tag = "4")]
    pub role: String,
    /// Retained reserved field (depth-1 = phone->device; >=2 reserved for ee/).
    #[prost(uint32, tag = "5")]
    pub chain_depth: u32,
    /// Retained reserved authorization field.
    #[prost(string, repeated, tag = "6")]
    pub allowed_routes: Vec<String>,
    /// Validity bound (unix seconds).
    #[prost(uint64, tag = "7")]
    pub not_after_unix: u64,
    /// ADR 0011's sole algorithm-migration hook.
    #[prost(uint32, tag = "8")]
    pub format_version: u32,
    /// The **distinct** future/0022 capability-envelope key slot (Ed25519),
    /// never equal to `endpoint_id` (unifying them would let a forged software
    /// transport key mint capability grants).
    #[prost(bytes = "vec", tag = "9")]
    pub capability_pubkey: Vec<u8>,
    // NOTE: there is deliberately NO `mesh_ip` field (ADR 0015).
}

/// A DeviceCert = the canonical payload bytes + the P-256 root signature over them.
#[derive(Clone, PartialEq, Message)]
pub struct DeviceCert {
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub root_sig: Vec<u8>,
}

/// The signed body of a revocation list (monotonic `seq`).
#[derive(Clone, PartialEq, Message)]
pub struct RevocationPayload {
    #[prost(uint64, tag = "1")]
    pub seq: u64,
    #[prost(bytes = "vec", repeated, tag = "2")]
    pub revoked_endpoint_ids: Vec<Vec<u8>>,
}

/// A revocation list = canonical payload bytes + the P-256 root signature.
#[derive(Clone, PartialEq, Message)]
pub struct RevocationList {
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub root_sig: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CertError {
    BadSignature,
    Expired,
    BadPayload,
    BadRootKey,
    BadSignatureEncoding,
}

impl fmt::Display for CertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            CertError::BadSignature => "bad signature (chain to trusted root failed)",
            CertError::Expired => "cert expired",
            CertError::BadPayload => "malformed payload",
            CertError::BadRootKey => "malformed root public key",
            CertError::BadSignatureEncoding => "malformed signature bytes",
        };
        f.write_str(s)
    }
}
impl std::error::Error for CertError {}

/// The phone-root stand-in: a P-256 signing key that mints DeviceCerts and signs
/// revocation lists. The private key never leaves this struct (the coord-cache
/// holds none of this — it only redistributes the signed outputs).
pub struct MeshRoot {
    signing: SigningKey,
}

impl MeshRoot {
    /// Generate a fresh root. (The iOS variant, H6, replaces this with a real
    /// Secure-Enclave P-256 key; the cert bytes are format-identical.)
    pub fn generate() -> Self {
        Self {
            signing: <SigningKey as p256::elliptic_curve::Generate>::generate(),
        }
    }

    /// SEC1-encoded root public key — what a peer pins to verify the chain.
    pub fn root_public_sec1(&self) -> Vec<u8> {
        self.signing.verifying_key().to_sec1_bytes().to_vec()
    }

    /// Mint a DeviceCert binding `endpoint_id` (32-byte Ed25519 key).
    #[allow(clippy::too_many_arguments)]
    pub fn mint(
        &self,
        endpoint_id: &[u8; 32],
        device_uuid: &str,
        user_id: &str,
        role: &str,
        chain_depth: u32,
        allowed_routes: Vec<String>,
        not_after_unix: u64,
        capability_pubkey: &[u8],
    ) -> DeviceCert {
        let payload = CertPayload {
            endpoint_id: endpoint_id.to_vec(),
            device_uuid: device_uuid.to_string(),
            user_id: user_id.to_string(),
            role: role.to_string(),
            chain_depth,
            allowed_routes,
            not_after_unix,
            format_version: 1,
            capability_pubkey: capability_pubkey.to_vec(),
        };
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&bytes);
        DeviceCert {
            payload: bytes,
            root_sig: sig.to_bytes().to_vec(),
        }
    }

    /// Sign a revocation list at sequence `seq`.
    pub fn sign_revocation(&self, seq: u64, revoked: &[[u8; 32]]) -> RevocationList {
        let payload = RevocationPayload {
            seq,
            revoked_endpoint_ids: revoked.iter().map(|id| id.to_vec()).collect(),
        };
        let bytes = payload.encode_to_vec();
        let sig: Signature = self.signing.sign(&bytes);
        RevocationList {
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

/// Verify a DeviceCert chains to `root_public_sec1` and is unexpired at `now_unix`;
/// return its decoded payload. A tampered payload, a foreign-root signature, or a
/// self-signed cert all fail here (`BadSignature`).
pub fn verify_cert(
    cert: &DeviceCert,
    root_public_sec1: &[u8],
    now_unix: u64,
) -> Result<CertPayload, CertError> {
    verify_p256(root_public_sec1, &cert.payload, &cert.root_sig)?;
    let payload =
        CertPayload::decode(cert.payload.as_slice()).map_err(|_| CertError::BadPayload)?;
    if payload.not_after_unix < now_unix {
        return Err(CertError::Expired);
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

/// The validated membership result a peer enforces at `after_handshake`: the set
/// of `EndpointId`s that presented a valid, unexpired, **unrevoked** cert chaining
/// to the pinned root. This is H1's enforcement input and H9's rebuild target —
/// the *distribution* of who is authorized (H9) is distinct from *enforcement at
/// connection time* (H1), and both funnel through this type.
#[derive(Clone, Default, Debug)]
pub struct AuthorizedSet {
    ids: HashSet<[u8; 32]>,
    revocation_seq: u64,
}

impl AuthorizedSet {
    /// Rebuild from phone-root-signed state (as coord-cache would distribute it).
    /// Invalid certs are silently dropped (their `EndpointId` never enters the set);
    /// revoked ids are removed. A revocation list older than the current seq is
    /// ignored (monotonicity).
    pub fn from_state(
        certs: &[DeviceCert],
        revocation: Option<&RevocationList>,
        root_public_sec1: &[u8],
        now_unix: u64,
    ) -> Self {
        let mut ids = HashSet::new();
        for cert in certs {
            if let Ok(payload) = verify_cert(cert, root_public_sec1, now_unix)
                && let Some(id) = to_id32(&payload.endpoint_id)
            {
                ids.insert(id);
            }
        }
        let mut revocation_seq = 0;
        if let Some(list) = revocation
            && let Ok(rev) = verify_revocation(list, root_public_sec1)
        {
            revocation_seq = rev.seq;
            for rid in &rev.revoked_endpoint_ids {
                if let Some(id) = to_id32(rid) {
                    ids.remove(&id);
                }
            }
        }
        Self {
            ids,
            revocation_seq,
        }
    }

    pub fn contains(&self, id: &[u8; 32]) -> bool {
        self.ids.contains(id)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn revocation_seq(&self) -> u64 {
        self.revocation_seq
    }
}
