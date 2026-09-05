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

use core::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use sha2::{Digest, Sha256};

/// `SHA256:` followed by 43 unpadded base64 characters — the grammar
/// `proxenos-grants` enforces on every fingerprint a grant carries.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Fingerprint(String);

impl Fingerprint {
    /// The fingerprint of a public-key blob as the wire carried it.
    pub fn of_blob(blob: &[u8]) -> Self {
        let digest = Sha256::digest(blob);
        Self(format!("SHA256:{}", STANDARD_NO_PAD.encode(digest)))
    }

    /// The `SHA256:…` string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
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
