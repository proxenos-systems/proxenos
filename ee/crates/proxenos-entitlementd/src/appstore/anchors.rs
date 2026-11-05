// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The pinned trust anchors for Apple's App Store server signing chain
//! (byzantion/10.4, PRD hardening item H6).
//!
//! H6's first clause is "pin root AND intermediate". Chaining to *some* Apple
//! root is not enough: Apple operates many CAs, and a certificate from an
//! unrelated Apple product line would still chain to a shared root. Pinning
//! both ends means the only chain shape this service accepts is
//! `App-Store-server leaf ← Apple WWDR G6 ← Apple Root CA - G3`.
//!
//! **The chain is P-384, the payload signature is P-256.** Both pinned
//! certificates carry `secp384r1` keys and sign `ecdsa-with-SHA384`; only the
//! leaf's own key is P-256, for the ES256 JWS body signature. A verifier that
//! assumed one curve throughout would reject every real Apple artifact.
//!
//! [`TrustAnchors`] is a VALUE, passed to the verifier, so tests can drive the
//! predicate with a locally-generated chain. What is compile-gated is
//! [`configured`] — what a *deployed binary* will accept:
//!
//! - default build: the Apple anchors below, compiled in;
//! - `--features storekit-dev`: an operator-supplied local StoreKit test root,
//!   loaded from the environment, and the Apple bytes are **not compiled in at
//!   all**.
//!
//! That is H6's "mutually exclusive with the production root" read
//! structurally rather than as a runtime flag: a dev build has no Apple anchor
//! to accept, and a production build has no way to load a foreign one.
//!
//! Re-pinning runbook: the intermediate rotates (G6 expires 2036-03-19; the
//! root 2039-04-30). Replace the `.der` beside this file, update the
//! fingerprint constants, re-record fixtures. Both files are Apple's public
//! CA certificates, published for exactly this use at
//! <https://www.apple.com/certificateauthority/>.

/// SHA-256 of the pinned root DER — asserted in tests so a silent file swap
/// cannot pass review (the bytes are the contract, the fingerprint is the
/// human-checkable restatement).
pub const APPLE_ROOT_G3_SHA256: [u8; 32] = [
    0x63, 0x34, 0x3a, 0xbf, 0xb8, 0x9a, 0x6a, 0x03, 0xeb, 0xb5, 0x7e, 0x9b, 0x3f, 0x5f, 0xa7, 0xbe,
    0x7c, 0x4f, 0x5c, 0x75, 0x6f, 0x30, 0x17, 0xb3, 0xa8, 0xc4, 0x88, 0xc3, 0x65, 0x3e, 0x91, 0x79,
];

/// SHA-256 of the pinned intermediate DER (Apple WWDR CA G6).
pub const APPLE_WWDR_G6_SHA256: [u8; 32] = [
    0xbd, 0xd4, 0xed, 0x6e, 0x74, 0x69, 0x1f, 0x0c, 0x2b, 0xfd, 0x01, 0xbe, 0x02, 0x96, 0x19, 0x7a,
    0xf1, 0x37, 0x9e, 0x04, 0x18, 0xe2, 0xd3, 0x00, 0xef, 0xa9, 0xc3, 0xbe, 0xf6, 0x42, 0xca, 0x30,
];

/// The exact two-certificate anchor set a chain must terminate in. Owned bytes
/// rather than `&'static [u8]` so the dev arm (which loads at runtime) and the
/// production arm (compiled in) have one type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustAnchors {
    /// The self-signed root, byte-pinned.
    pub root_der: Vec<u8>,
    /// The intermediate that must have issued the leaf, byte-pinned.
    pub intermediate_der: Vec<u8>,
}

/// The Apple production anchors. Present ONLY in a default build — under
/// `storekit-dev` these bytes are not compiled into the binary.
#[cfg(not(feature = "storekit-dev"))]
pub fn production() -> TrustAnchors {
    TrustAnchors {
        root_der: include_bytes!("anchors/AppleRootCA-G3.der").to_vec(),
        intermediate_der: include_bytes!("anchors/AppleWWDRCAG6.der").to_vec(),
    }
}

/// Why the configured anchors could not be assembled (dev build only).
#[derive(Debug, thiserror::Error)]
pub enum AnchorError {
    /// The dev build needs both anchor paths in the environment.
    #[error(
        "storekit-dev build requires {0} (export the local StoreKit test chain from Xcode); \
         this build cannot accept Apple production artifacts"
    )]
    MissingDevAnchor(&'static str),
    /// A dev anchor file could not be read.
    #[error("storekit-dev anchor {path}: {source}")]
    Io {
        /// The offending path.
        path: String,
        /// The underlying error.
        source: std::io::Error,
    },
}

/// Env var naming the dev root certificate (DER), `storekit-dev` builds only.
#[cfg(feature = "storekit-dev")]
pub const DEV_ROOT_ENV: &str = "PROXENOS_ENTITLEMENT_STOREKIT_DEV_ROOT";

/// Env var naming the dev intermediate certificate (DER), `storekit-dev` only.
#[cfg(feature = "storekit-dev")]
pub const DEV_INTERMEDIATE_ENV: &str = "PROXENOS_ENTITLEMENT_STOREKIT_DEV_INTERMEDIATE";

/// The anchors this BINARY accepts. The compile gate lives here and only here.
#[cfg(not(feature = "storekit-dev"))]
pub fn configured() -> Result<TrustAnchors, AnchorError> {
    Ok(production())
}

/// The dev arm: the local StoreKit test chain, loaded from the environment.
/// Apple's production bytes are absent from this build entirely, so a
/// production JWS cannot verify here no matter what is configured.
#[cfg(feature = "storekit-dev")]
pub fn configured() -> Result<TrustAnchors, AnchorError> {
    fn read(var: &'static str) -> Result<Vec<u8>, AnchorError> {
        let path = std::env::var(var).map_err(|_| AnchorError::MissingDevAnchor(var))?;
        std::fs::read(&path).map_err(|source| AnchorError::Io { path, source })
    }
    Ok(TrustAnchors {
        root_der: read(DEV_ROOT_ENV)?,
        intermediate_der: read(DEV_INTERMEDIATE_ENV)?,
    })
}

#[cfg(all(test, feature = "storekit-dev"))]
mod dev_tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// H6's mutual-exclusion clause, stated executably: a `storekit-dev` build
    /// has NO path to Apple's production anchors. `production()` does not exist
    /// in this build at all (the cfg above), so the only remaining question is
    /// whether [`configured`] could somehow yield them — it cannot, because it
    /// reads operator-supplied files and has no fallback.
    ///
    /// Written to hold whether or not the dev env vars happen to be set on the
    /// running machine, rather than mutating the environment (which would race
    /// other tests and is `unsafe` in edition 2024).
    #[test]
    fn dev_builds_have_no_apple_production_fallback() {
        match configured() {
            // No dev anchors configured: refuses outright. Critically, it does
            // NOT quietly fall back to Apple's.
            Err(AnchorError::MissingDevAnchor(_) | AnchorError::Io { .. }) => {}
            Ok(anchors) => {
                assert_ne!(
                    Sha256::digest(&anchors.root_der)[..],
                    APPLE_ROOT_G3_SHA256[..],
                    "a storekit-dev build must never load Apple's production root"
                );
                assert_ne!(
                    Sha256::digest(&anchors.intermediate_der)[..],
                    APPLE_WWDR_G6_SHA256[..],
                    "a storekit-dev build must never load Apple's production intermediate"
                );
            }
        }
    }
}

#[cfg(all(test, not(feature = "storekit-dev")))]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use x509_cert::Certificate;
    use x509_cert::der::Decode as _;

    /// The committed anchor bytes are the contract; the fingerprints are the
    /// reviewable restatement. A file swap that changes either fails here.
    #[test]
    fn pinned_anchor_fingerprints_match_the_committed_bytes() {
        let anchors = production();
        assert_eq!(
            Sha256::digest(&anchors.root_der)[..],
            APPLE_ROOT_G3_SHA256[..]
        );
        assert_eq!(
            Sha256::digest(&anchors.intermediate_der)[..],
            APPLE_WWDR_G6_SHA256[..]
        );
    }

    /// The anchors really are the certificates the docs claim, and really are
    /// the P-384 pair the verifier is written for.
    #[test]
    fn pinned_anchors_are_the_expected_apple_certificates() {
        let anchors = production();
        let root = Certificate::from_der(&anchors.root_der).expect("root parses");
        let inter = Certificate::from_der(&anchors.intermediate_der).expect("intermediate parses");

        assert!(
            root.tbs_certificate()
                .subject()
                .to_string()
                .contains("Apple Root CA - G3"),
            "root subject was {}",
            root.tbs_certificate().subject()
        );
        // The root is self-signed, and it issued the intermediate.
        assert_eq!(
            root.tbs_certificate().subject(),
            root.tbs_certificate().issuer()
        );
        assert_eq!(
            root.tbs_certificate().subject(),
            inter.tbs_certificate().issuer()
        );
        assert!(
            inter
                .tbs_certificate()
                .subject()
                .to_string()
                .contains("Apple Worldwide Developer Relations"),
            "intermediate subject was {}",
            inter.tbs_certificate().subject()
        );

        // secp384r1 SEC1 points are 97 bytes — the load-bearing curve check
        // (a P-256 assumption here would reject every real Apple chain).
        for cert in [&root, &inter] {
            let spki = cert
                .tbs_certificate()
                .subject_public_key_info()
                .subject_public_key
                .as_bytes()
                .expect("SPKI bit string is byte-aligned");
            assert_eq!(spki.len(), 97, "expected a secp384r1 point");
        }
    }
}
