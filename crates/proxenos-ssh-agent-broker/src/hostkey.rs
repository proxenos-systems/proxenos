// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A server host key as the two destination channels carry it: inside a
//! `publickey-hostbound-v00@openssh.com` to-be-signed blob, and in a
//! `session-bind@openssh.com` extension (where its signature over the session
//! id is what will make the bind a proof).
//!
//! The algorithm is read from the blob here and only the five plain
//! algorithms a fleet sshd or a git front end presents reach `ssh-key`:
//! `ssh-ed25519`, `ecdsa-sha2-nistp{256,384,521}`, `ssh-rsa`. Certificates
//! (`*-cert-v01@openssh.com`) are refused with their own reason — OpenSSH
//! fingerprints a certificate as the key it certifies, so accepting the blob
//! and hashing it would silently match no grant; verifying through the
//! certified key is the named growth path. FIDO (`sk-*`) and DSA host keys
//! are refused as unsupported: sshd offers neither.
//!
//! Signature verification over a session id — the session-bind proof —
//! arrives with the session-bind module.

use ssh_key::PublicKey;

use crate::fingerprint::Fingerprint;
use crate::wire::{Reader, WireError};

/// The host-key algorithms this broker parses and verifies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyAlgorithm {
    /// `ssh-ed25519`
    Ed25519,
    /// `ecdsa-sha2-nistp256`
    EcdsaP256,
    /// `ecdsa-sha2-nistp384`
    EcdsaP384,
    /// `ecdsa-sha2-nistp521`
    EcdsaP521,
    /// `ssh-rsa` (signatures `rsa-sha2-256` / `rsa-sha2-512` only).
    Rsa,
}

impl HostKeyAlgorithm {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ed25519 => "ssh-ed25519",
            Self::EcdsaP256 => "ecdsa-sha2-nistp256",
            Self::EcdsaP384 => "ecdsa-sha2-nistp384",
            Self::EcdsaP521 => "ecdsa-sha2-nistp521",
            Self::Rsa => "ssh-rsa",
        }
    }

    fn from_name(name: &[u8]) -> Option<Self> {
        match name {
            b"ssh-ed25519" => Some(Self::Ed25519),
            b"ecdsa-sha2-nistp256" => Some(Self::EcdsaP256),
            b"ecdsa-sha2-nistp384" => Some(Self::EcdsaP384),
            b"ecdsa-sha2-nistp521" => Some(Self::EcdsaP521),
            b"ssh-rsa" => Some(Self::Rsa),
            _ => None,
        }
    }
}

/// Why a host-key blob was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HostKeyError {
    /// The blob's leading algorithm string did not parse.
    #[error("malformed host key blob: {0}")]
    Malformed(WireError),
    /// A `*-cert-v01@openssh.com` blob: host certificates are not supported
    /// in this release (the certified key is the growth path).
    #[error("host certificates are not supported")]
    Certificate,
    /// An algorithm this broker does not verify (FIDO, DSA, unknown).
    #[error("unsupported host key algorithm")]
    UnsupportedAlgorithm,
    /// The algorithm is supported but the key bytes did not parse as one, or
    /// did not re-encode to the same bytes (a non-canonical mpint, a wrong
    /// point size). Refused so the fingerprint is always over a canonical
    /// blob.
    #[error("host key bytes do not parse canonically")]
    InvalidKey,
    /// An Ed25519 key of small order — a point for which a signature can be
    /// forged with no private key. Refused before any signature is checked.
    #[error("weak host key")]
    WeakKey,
}

/// A parsed, canonical, supported host key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostKey {
    key: PublicKey,
    algorithm: HostKeyAlgorithm,
    fingerprint: Fingerprint,
}

impl HostKey {
    /// Parse a host-key blob as the wire carried it.
    pub fn parse(blob: &[u8]) -> Result<Self, HostKeyError> {
        let mut reader = Reader::new(blob);
        let name = reader.read_string().map_err(HostKeyError::Malformed)?;
        if name.ends_with(b"-cert-v01@openssh.com") {
            return Err(HostKeyError::Certificate);
        }
        let algorithm =
            HostKeyAlgorithm::from_name(name).ok_or(HostKeyError::UnsupportedAlgorithm)?;
        let key = PublicKey::from_bytes(blob).map_err(|_| HostKeyError::InvalidKey)?;
        // A supported name with a key body of another type cannot happen
        // through `from_bytes` (the name selects the body's parser), but the
        // canonical re-encoding check below is what makes the fingerprint
        // unambiguous: the raw blob IS the canonical blob.
        let canonical = key.to_bytes().map_err(|_| HostKeyError::InvalidKey)?;
        if canonical != blob {
            return Err(HostKeyError::InvalidKey);
        }
        if let Some(ed) = key.key_data().ed25519()
            && ed25519_dalek::VerifyingKey::from_bytes(ed.as_ref())
                .map_err(|_| HostKeyError::InvalidKey)?
                .is_weak()
        {
            return Err(HostKeyError::WeakKey);
        }
        Ok(Self {
            fingerprint: Fingerprint::of_blob(blob),
            key,
            algorithm,
        })
    }

    /// The key's algorithm.
    pub fn algorithm(&self) -> HostKeyAlgorithm {
        self.algorithm
    }

    /// The key's `SHA256:` fingerprint — the destination the grant plane
    /// names.
    pub fn fingerprint(&self) -> &Fingerprint {
        &self.fingerprint
    }

    /// The key as a wire blob — identical to the bytes it was parsed from,
    /// since only canonical blobs are admitted.
    pub fn to_blob(&self) -> Vec<u8> {
        self.key.to_bytes().expect("an admitted key re-encodes")
    }
}
