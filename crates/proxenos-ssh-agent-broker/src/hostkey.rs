// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A server host key as the two destination channels carry it: inside a
//! `publickey-hostbound-v00@openssh.com` to-be-signed blob, and in a
//! `session-bind@openssh.com` extension (where its signature over the session
//! id is what makes the bind a proof).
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
//! Two refusal classes are kept apart on purpose: "this broker cannot check
//! that" ([`VerifyError::UnsupportedSignatureAlgorithm`]) and "that is not
//! this key's signature" ([`VerifyError::Invalid`]). An audit line must tell a
//! forged or replayed bind from a hash or a key size this build does not
//! verify.

use ed25519_dalek::ed25519::signature::Verifier;
use ssh_key::public::EcdsaPublicKey;
use ssh_key::{Algorithm, EcdsaCurve, HashAlg, PublicKey, Signature};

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
    /// The algorithm is supported but the key bytes did not parse as one, did
    /// not re-encode to the same bytes (a non-canonical mpint, a wrong point
    /// size), or — for ECDSA — are not an uncompressed SEC1 point on the
    /// curve. Refused so the fingerprint is always over a canonical blob:
    /// OpenSSH's `get_ec` admits only `POINT_CONVERSION_UNCOMPRESSED` and
    /// `sshkey_ec_validate_public` refuses an off-curve point, so a compressed
    /// re-encoding of a real host key would verify here yet hash to a
    /// fingerprint no `ssh-keygen -lf` prints and no grant names.
    #[error("host key bytes do not parse canonically")]
    InvalidKey,
    /// An Ed25519 key of small order — a point for which a signature can be
    /// forged with no private key. Refused before any signature is checked.
    #[error("weak host key")]
    WeakKey,
}

impl HostKeyError {
    /// The audit-facing name. Four classes, not one: a certificate, an
    /// unsupported plain algorithm (FIDO, DSA), a key whose bytes are not
    /// canonical, and a small-order (weak) key — the last a forgery signal
    /// that must never be audited as a merely-unsupported host key.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Certificate => "hostkey_certificate_unsupported",
            Self::UnsupportedAlgorithm => "unsupported_hostkey_algorithm",
            Self::Malformed(_) | Self::InvalidKey => "hostkey_invalid",
            Self::WeakKey => "hostkey_weak",
        }
    }
}

/// Why a host key's signature was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    /// The signature blob (`string algorithm || string data`) did not parse,
    /// or its data has the wrong shape for its algorithm.
    #[error("malformed signature blob")]
    MalformedSignature,
    /// The signature names a different key class or curve than the key.
    #[error("signature algorithm does not match the host key")]
    AlgorithmMismatch,
    /// A signature this broker does not check: `ssh-rsa` (SHA-1), or any by an
    /// RSA key outside 2048 to 4096 bits.
    #[error("unsupported signature algorithm")]
    UnsupportedSignatureAlgorithm,
    /// The signature is well-formed for this key and does not verify.
    #[error("signature does not verify")]
    Invalid,
}

/// The SEC1 point check `ssh-key` defers to signature time, made at parse:
/// the uncompressed tag with both coordinates present (`sec1` accepts the
/// compressed tags too and stores whatever bytes it was given), and a point
/// the curve arithmetic admits (the verifying-key constructor refuses one off
/// the curve or at infinity).
fn ec_point_is_uncompressed_and_on_curve(ec: &EcdsaPublicKey) -> bool {
    const UNCOMPRESSED: u8 = 0x04;
    let point = ec.as_sec1_bytes();
    let (coordinate, on_curve) = match ec {
        EcdsaPublicKey::NistP256(_) => (
            32,
            p256::ecdsa::VerifyingKey::from_sec1_bytes(point).is_ok(),
        ),
        EcdsaPublicKey::NistP384(_) => (
            48,
            p384::ecdsa::VerifyingKey::from_sec1_bytes(point).is_ok(),
        ),
        EcdsaPublicKey::NistP521(_) => (
            66,
            p521::ecdsa::VerifyingKey::from_sec1_bytes(point).is_ok(),
        ),
    };
    point.len() == 1 + 2 * coordinate && point[0] == UNCOMPRESSED && on_curve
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
        if let Some(ec) = key.key_data().ecdsa()
            && !ec_point_is_uncompressed_and_on_curve(ec)
        {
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

    /// Verify a wire-format signature blob (`string algorithm || string
    /// data`) over `message`. Ed25519 uses the strict equation, as the mesh
    /// certificate verifier does: the permissive one admits a forgery for a
    /// small-order key without any private key.
    pub fn verify(&self, signature_blob: &[u8], message: &[u8]) -> Result<(), VerifyError> {
        let mut reader = Reader::new(signature_blob);
        let name = reader
            .read_string()
            .map_err(|_| VerifyError::MalformedSignature)?;
        let data = reader
            .read_string()
            .map_err(|_| VerifyError::MalformedSignature)?;
        reader
            .finish()
            .map_err(|_| VerifyError::MalformedSignature)?;
        let algorithm = match (name, self.algorithm) {
            (b"ssh-ed25519", HostKeyAlgorithm::Ed25519) => Algorithm::Ed25519,
            (b"ecdsa-sha2-nistp256", HostKeyAlgorithm::EcdsaP256) => Algorithm::Ecdsa {
                curve: EcdsaCurve::NistP256,
            },
            (b"ecdsa-sha2-nistp384", HostKeyAlgorithm::EcdsaP384) => Algorithm::Ecdsa {
                curve: EcdsaCurve::NistP384,
            },
            (b"ecdsa-sha2-nistp521", HostKeyAlgorithm::EcdsaP521) => Algorithm::Ecdsa {
                curve: EcdsaCurve::NistP521,
            },
            (b"rsa-sha2-256", HostKeyAlgorithm::Rsa) => Algorithm::Rsa {
                hash: Some(HashAlg::Sha256),
            },
            (b"rsa-sha2-512", HostKeyAlgorithm::Rsa) => Algorithm::Rsa {
                hash: Some(HashAlg::Sha512),
            },
            // SHA-1 over RSA: OpenSSH's own client has not negotiated it since
            // 8.8, and this broker never accepts it as proof.
            (b"ssh-rsa", HostKeyAlgorithm::Rsa) => {
                return Err(VerifyError::UnsupportedSignatureAlgorithm);
            }
            _ => return Err(VerifyError::AlgorithmMismatch),
        };
        // `ssh-key` would verify 1024- to 8192-bit keys; this broker vouches
        // for 2048 to 4096 only. `key_size` counts whole bytes, so a 2047-bit
        // modulus is in.
        if let Some(rsa) = self.key.key_data().rsa()
            && !(2048..=4096).contains(&rsa.key_size())
        {
            return Err(VerifyError::UnsupportedSignatureAlgorithm);
        }
        let signature =
            Signature::new(algorithm, data).map_err(|_| VerifyError::MalformedSignature)?;
        match self.key.key_data().ed25519() {
            Some(ed) => {
                let key = ed25519_dalek::VerifyingKey::from_bytes(ed.as_ref())
                    .map_err(|_| VerifyError::Invalid)?;
                let sig = ed25519_dalek::Signature::from_slice(signature.as_bytes())
                    .map_err(|_| VerifyError::MalformedSignature)?;
                key.verify_strict(message, &sig)
                    .map_err(|_| VerifyError::Invalid)
            }
            // UFCS: `PublicKey` has an inherent SSHSIG `verify` that would
            // shadow the trait method; `KeyData` has only the trait.
            None => Verifier::verify(self.key.key_data(), message, &signature)
                .map_err(|_| VerifyError::Invalid),
        }
    }
}
