// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The subscribe-bind proof-of-possession (byzantion/10.4, PRD hardening item
//! H5(b)): the signed challenge that proves whoever is binding an App Store
//! transaction to a mesh root actually **holds that root's private key**.
//!
//! The problem it closes: `/v1/subscribe` is handed a `root_pub_sec1` by an
//! untrusted client, and mesh root public keys are semi-public (they ride the
//! QR ceremony, the app renders their fingerprint). Without a
//! proof-of-possession, anyone who learns a mesh's root key could bind their
//! own $0 trial transaction to that mesh — or, worse, rebind a paying mesh's
//! transaction away from it. The entitlement service therefore issues a nonce
//! and requires a root signature over it before any row is written.
//!
//! **This module is the LABEL and the byte layout only.** The signature check
//! and every entitlement decision live in the commercial service (`ee/`) — the
//! open core never learns who paid. What must be single-sourced here is the
//! domain label: this crate is the registry for every `LABEL || payload`
//! root-signed family (cert / snapshot / revocation / voucher, and now this),
//! and a fifth label minted somewhere else is exactly how two families
//! eventually collide.
//!
//! The signed message is
//! `SUBSCRIBE_BIND_DOMAIN_LABEL || nonce || SHA-256(jws) || root_pub_sec1`:
//!
//! - the **nonce** (server-issued, single-use) is what makes a captured
//!   signature un-replayable;
//! - the **JWS digest** binds the signature to one specific Apple transaction,
//!   so a signature harvested for transaction A cannot be presented with
//!   transaction B (the full JWS is kilobytes and is hashed, not carried —
//!   the digest is inside the signed message, so it is not a shortcut);
//! - the **root key** binds it to the mesh being claimed, closing the
//!   substitution where a valid signature is re-presented under someone else's
//!   `root_pub_sec1`.
//!
//! Every component after the label is FIXED-WIDTH — [`SUBSCRIBE_BIND_NONCE_LEN`]
//! bytes, then 32, then 65 — so the concatenation is unambiguous by
//! construction rather than by suffix arithmetic, the same reason the other
//! families encode rather than concatenate.
//!
//! Unlike the voucher (signed by a Proxenos **issuer** key over a mesh root as
//! payload data), this artifact is signed BY the mesh root — the ordinary
//! direction, matching cert/snapshot/revocation. On the phone that signature
//! comes from the Secure Enclave through the existing generic
//! "P-256/ECDSA over SHA-256, 64-byte `r||s`" signer; nothing about the
//! ceremony or custody surface changes to produce it.
//!
//! It is also deliberately EPHEMERAL: unlike the other four families this
//! artifact is never stored, never re-verified later, and carries no validity
//! window — the nonce's own lifetime is the window. That is why there is no
//! `Verified…` type here; there is nothing to hold evidence about after the
//! bind succeeds.

use sha2::{Digest, Sha256};

/// The domain-separation label for subscribe-bind v1: the signed bytes are
/// **`SUBSCRIBE_BIND_DOMAIN_LABEL || nonce || SHA-256(jws) || root_pub_sec1`**,
/// never the bare concatenation (the [`crate::VOUCHER_DOMAIN_LABEL`] pattern).
/// The trailing NUL is part of the label; it is **append-only-versioned** — a
/// v2 gets a NEW `…-v2\0` constant, never an edit here.
pub const SUBSCRIBE_BIND_DOMAIN_LABEL: &[u8] = b"proxenos-subscribe-bind-v1\0";

/// The exact server-nonce width (32 bytes). Fixed rather than
/// caller-determined so the signed message parses unambiguously, and wide
/// enough that a nonce is never guessable within its short server-side life.
pub const SUBSCRIBE_BIND_NONCE_LEN: usize = 32;

/// Why signing bytes could not be built. Both arms are caller-input faults
/// caught BEFORE any signature exists — a builder must never emit bytes that
/// can only ever fail to verify.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SubscribeBindError {
    /// The nonce is not exactly [`SUBSCRIBE_BIND_NONCE_LEN`] bytes.
    #[error("subscribe-bind nonce is not {SUBSCRIBE_BIND_NONCE_LEN} bytes")]
    BadNonceLength,
    /// `root_pub_sec1` is not a full 65-byte uncompressed SEC1 P-256 point.
    /// Length is checked, not merely "parses": a 33-byte compressed key is a
    /// valid point that hashes to a DIFFERENT `root_pub_hash`, so accepting it
    /// would bind the signature to a different store key than the caller means
    /// (the [`crate::root_pub_hash`] rule).
    #[error("bad subscribe-bind root key")]
    BadRootKey,
}

impl SubscribeBindError {
    /// The append-only reason string — the refusal vocabulary the entitlement
    /// service surfaces. Strings are frozen from birth; a new failure mode is a
    /// NEW variant + string, never a rename ([`crate::VoucherError::reason`]).
    pub fn reason(&self) -> &'static str {
        match self {
            Self::BadNonceLength => "bad_nonce_length",
            Self::BadRootKey => "bad_root_key",
        }
    }
}

/// Build the exact message a mesh root must sign to bind `jws` to itself:
/// `LABEL || nonce || SHA-256(jws) || root_pub_sec1`.
///
/// Both sides call this — the phone to know what to hand its Secure Enclave,
/// the entitlement service to know what to verify against the supplied
/// `root_pub_sec1` — so the byte layout has exactly one definition. The
/// signature itself is P-256/ECDSA over SHA-256 in the 64-byte `r||s` form (the
/// [`crate::MeshRoot`] convention; the phone's `RootSigner` already emits it).
///
/// `jws` is hashed as its ASCII bytes exactly as transmitted — the compact
/// serialization is the canonical form, so no re-encoding step can drift
/// between signer and verifier.
///
/// Clock-free and allocation-only: this crate never decides whether a nonce is
/// still live (the service owns that) and never verifies (that is `ee/`).
pub fn subscribe_bind_signing_bytes(
    nonce: &[u8],
    jws: &str,
    root_pub_sec1: &[u8],
) -> Result<Vec<u8>, SubscribeBindError> {
    if nonce.len() != SUBSCRIBE_BIND_NONCE_LEN {
        return Err(SubscribeBindError::BadNonceLength);
    }
    if root_pub_sec1.len() != 65 {
        return Err(SubscribeBindError::BadRootKey);
    }
    let mut body = Vec::with_capacity(SUBSCRIBE_BIND_NONCE_LEN + 32 + 65);
    body.extend_from_slice(nonce);
    body.extend_from_slice(&Sha256::digest(jws.as_bytes()));
    body.extend_from_slice(root_pub_sec1);
    Ok(crate::labeled(SUBSCRIBE_BIND_DOMAIN_LABEL, &body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::SigningKey;

    const NONCE: [u8; SUBSCRIBE_BIND_NONCE_LEN] = [0x11; SUBSCRIBE_BIND_NONCE_LEN];
    const JWS: &str = "eyJhbGciOiJFUzI1NiJ9.eyJmaXh0dXJlIjp0cnVlfQ.c2ln";

    fn root_pub() -> Vec<u8> {
        SigningKey::from_slice(&[0x42u8; 32])
            .unwrap()
            .verifying_key()
            .to_sec1_bytes()
            .to_vec()
    }

    #[test]
    fn layout_is_label_then_fixed_width_components() {
        let root = root_pub();
        let bytes = subscribe_bind_signing_bytes(&NONCE, JWS, &root).unwrap();
        assert_eq!(
            bytes.len(),
            SUBSCRIBE_BIND_DOMAIN_LABEL.len() + SUBSCRIBE_BIND_NONCE_LEN + 32 + 65
        );
        let body = bytes.strip_prefix(SUBSCRIBE_BIND_DOMAIN_LABEL).unwrap();
        assert_eq!(&body[..SUBSCRIBE_BIND_NONCE_LEN], &NONCE[..]);
        assert_eq!(
            &body[SUBSCRIBE_BIND_NONCE_LEN..SUBSCRIBE_BIND_NONCE_LEN + 32],
            &Sha256::digest(JWS.as_bytes())[..]
        );
        assert_eq!(&body[SUBSCRIBE_BIND_NONCE_LEN + 32..], &root[..]);
    }

    /// Each of the three components must actually move the signed bytes —
    /// otherwise the corresponding substitution attack is live.
    #[test]
    fn every_component_changes_the_signed_bytes() {
        let root = root_pub();
        let base = subscribe_bind_signing_bytes(&NONCE, JWS, &root).unwrap();

        let mut other_nonce = NONCE;
        other_nonce[0] ^= 0x01;
        assert_ne!(
            base,
            subscribe_bind_signing_bytes(&other_nonce, JWS, &root).unwrap()
        );

        assert_ne!(
            base,
            subscribe_bind_signing_bytes(&NONCE, "eyJhbGciOiJFUzI1NiJ9.eyJ4IjoxfQ.c2ln", &root)
                .unwrap()
        );

        let other_root = SigningKey::from_slice(&[0x43u8; 32])
            .unwrap()
            .verifying_key()
            .to_sec1_bytes()
            .to_vec();
        assert_ne!(
            base,
            subscribe_bind_signing_bytes(&NONCE, JWS, &other_root).unwrap()
        );
    }

    #[test]
    fn refuses_wrong_width_inputs() {
        let root = root_pub();
        assert_eq!(
            subscribe_bind_signing_bytes(&[0x11; 31], JWS, &root),
            Err(SubscribeBindError::BadNonceLength)
        );
        assert_eq!(
            subscribe_bind_signing_bytes(&[0x11; 33], JWS, &root),
            Err(SubscribeBindError::BadNonceLength)
        );
        // A COMPRESSED (33-byte) key is a valid point that hashes differently —
        // the length gate is the point, not parseability.
        let compressed = SigningKey::from_slice(&[0x42u8; 32])
            .unwrap()
            .verifying_key()
            .to_encoded_point(true)
            .as_bytes()
            .to_vec();
        assert_eq!(compressed.len(), 33);
        assert_eq!(
            subscribe_bind_signing_bytes(&NONCE, JWS, &compressed),
            Err(SubscribeBindError::BadRootKey)
        );
        assert_eq!(
            subscribe_bind_signing_bytes(&NONCE, JWS, &[]),
            Err(SubscribeBindError::BadRootKey)
        );
        // Over-length: the fixed-width layout admits exactly 65 bytes, and
        // every other bad-root fixture is shorter — an ordering-shaped
        // regression of the length gate would accept this.
        assert_eq!(
            subscribe_bind_signing_bytes(&NONCE, JWS, &[0x11; 97]),
            Err(SubscribeBindError::BadRootKey)
        );
    }

    /// The label is a PREFIX, so a cross-family confusion is structural: no
    /// voucher/cert/snapshot signing bytes can ever equal these.
    #[test]
    fn label_prefix_separates_this_family() {
        let bytes = subscribe_bind_signing_bytes(&NONCE, JWS, &root_pub()).unwrap();
        assert!(bytes.starts_with(SUBSCRIBE_BIND_DOMAIN_LABEL));
        assert!(!bytes.starts_with(crate::VOUCHER_DOMAIN_LABEL));
        assert!(!bytes.starts_with(crate::CERT_DOMAIN_LABEL));
        assert!(!bytes.starts_with(crate::SNAPSHOT_DOMAIN_LABEL));
    }

    /// The end-to-end shape the phone and the service each perform half of.
    #[test]
    fn a_root_signature_over_the_bytes_verifies() {
        use p256::ecdsa::signature::{Signer, Verifier};
        use p256::ecdsa::{Signature, VerifyingKey};

        let key = SigningKey::from_slice(&[0x42u8; 32]).unwrap();
        let root = key.verifying_key().to_sec1_bytes().to_vec();
        let bytes = subscribe_bind_signing_bytes(&NONCE, JWS, &root).unwrap();
        let sig: Signature = key.sign(&bytes);

        let verifying = VerifyingKey::from_sec1_bytes(&root).unwrap();
        assert!(verifying.verify(&bytes, &sig).is_ok());

        // The same signature under a DIFFERENT nonce must not verify — the
        // replay defence, stated as a test rather than assumed.
        let mut replayed = NONCE;
        replayed[0] ^= 0xff;
        let other = subscribe_bind_signing_bytes(&replayed, JWS, &root).unwrap();
        assert!(verifying.verify(&other, &sig).is_err());
    }
}
