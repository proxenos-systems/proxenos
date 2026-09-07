// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! OpenSSH `SHA256:` fingerprints — the identity of a key everywhere in this
//! crate, in the grant plane, and in `ssh-add -l`.
//!
//! The digest is over the raw public-key blob exactly as the wire carried it.
//! For the keys an OpenSSH agent lists, the blob is its canonical encoding, so
//! this equals what `ssh-keygen -lf` prints and what a grant's
//! `key_fingerprints` / `dest_hostkey_fingerprints` name. A blob that is not
//! canonical hashes to a fingerprint no grant carries — fail-closed by
//! construction, never by a special case.
//!
//! Two doors: [`Fingerprint::of_blob`] for a key the wire carried, and
//! [`Fingerprint::parse`] for a string a grant carries — the daemon builds the
//! covered-key set from `key_fingerprints: Vec<String>`. `parse` accepts
//! exactly the grammar `proxenos-grants` enforces on every fingerprint at
//! mint and decode (`SHA256:` + 43 unpadded standard-alphabet characters
//! whose final sextet's two unused low bits are zero); the equality is pinned
//! through the grants crate's public `Binding::validate`.

use core::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use sha2::{Digest, Sha256};

const PREFIX: &str = "SHA256:";
/// 32 digest bytes in unpadded base64.
const DIGEST_CHARS: usize = 43;

/// `SHA256:` followed by 43 unpadded base64 characters — the grammar
/// `proxenos-grants` enforces on every fingerprint a grant carries.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Fingerprint(String);

/// Why a fingerprint string was refused. Each variant is one rule of the
/// grammar, so a grant string the daemon cannot use names its defect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FingerprintError {
    /// Not `SHA256:`-prefixed (`MD5:`, lowercase, or bare).
    #[error("fingerprint does not start with SHA256:")]
    MissingPrefix,
    /// The digest is not 43 characters (padded `=` forms are 44).
    #[error("fingerprint digest is {len} character(s), not 43")]
    Length {
        /// The refused length.
        len: usize,
    },
    /// A character outside the standard base64 alphabet (`=` included).
    #[error("fingerprint digest carries a non-base64 character")]
    Alphabet,
    /// The final character's two unused low bits are nonzero — an alternate
    /// spelling of the same 32 bytes that OpenSSH never emits.
    #[error("fingerprint digest's final character carries nonzero padding bits")]
    PaddingBits,
}

impl Fingerprint {
    /// The fingerprint of a public-key blob as the wire carried it.
    pub fn of_blob(blob: &[u8]) -> Self {
        let digest = Sha256::digest(blob);
        Self(format!("{PREFIX}{}", STANDARD_NO_PAD.encode(digest)))
    }

    /// A fingerprint string as a grant carries it, checked against the
    /// grants crate's grammar. The string is stored as given: a valid one is
    /// already canonical.
    pub fn parse(s: &str) -> Result<Self, FingerprintError> {
        let digest = s
            .strip_prefix(PREFIX)
            .ok_or(FingerprintError::MissingPrefix)?;
        if digest.len() != DIGEST_CHARS {
            return Err(FingerprintError::Length { len: digest.len() });
        }
        let mut last = 0;
        for c in digest.bytes() {
            last = base64_value(c).ok_or(FingerprintError::Alphabet)?;
        }
        if last & 0b11 != 0 {
            return Err(FingerprintError::PaddingBits);
        }
        Ok(Self(s.to_owned()))
    }

    /// The `SHA256:…` string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The standard base64 alphabet.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The standard alphabet's value for one character, `None` off-alphabet. A
/// table lookup rather than range arithmetic: the only consumer is the final
/// character's low two bits, and `c - b'0'` vs `c + b'0'` differ by a
/// multiple of four — indistinguishable mod four, an unkillable equivalent
/// mutant. The position leaves no such arithmetic to weaken.
fn base64_value(c: u8) -> Option<u8> {
    ALPHABET
        .iter()
        .position(|&x| x == c)
        .map(|i| u8::try_from(i).expect("64 alphabet positions fit a byte"))
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
