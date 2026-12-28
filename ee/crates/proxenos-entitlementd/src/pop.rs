// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The two proofs-of-possession of a mesh root key, the verifying half: the
//! subscribe bind (byzantion/10.4, PRD item H5(b)) and the BASIC relay
//! registration (release-readiness T8.5, ADR 0028 rule 4).
//!
//! # The subscribe bind
//!
//! `/v1/subscribe` is handed a `root_pub_sec1` by an untrusted client, and mesh
//! root public keys are semi-public: they ride the QR ceremony and the phone
//! renders their fingerprint. Without a proof-of-possession, knowing a mesh's
//! root key would be enough to bind your own $0 trial to that mesh — or to
//! rebind a paying mesh's transaction away from it. So the service issues a
//! single-use nonce and requires a signature by the root being claimed.
//!
//! The signed bytes are built by
//! [`proxenos_mesh_cert::subscribe_bind_signing_bytes`] — deliberately over in
//! the AGPL crate, which is the registry for every root-signed domain label.
//! What lives here is the VERIFY and, in the caller, the decision: the open
//! core never learns who paid.
//!
//! The key the signature is checked against is the one the CLIENT SUPPLIED.
//! That looks circular for a heartbeat and is not: the supplied key is also
//! what the row is keyed by (via its hash), so proving possession of exactly
//! that key is proving the right to bind exactly that mesh. A client who
//! substitutes a key they control ends up binding the transaction to a mesh
//! they control — which is not an attack, it is a purchase.
//!
//! # The relay registration
//!
//! The same argument, for the free row a root registers, renews or deletes. The
//! signed bytes ([`proxenos_mesh_cert::relay_registration_signing_bytes`]) carry
//! the ACTION the approver saw, so the action to verify against is the one of
//! the route being served, never one the request names.

use p256::ecdsa::signature::Verifier as _;
use p256::ecdsa::{Signature, VerifyingKey};
use proxenos_mesh_cert::RelayRegistrationAction;

/// A raw P-256 signature: `r || s`, two 32-byte scalars. The same form the
/// phone's `RootSigner` already emits (CryptoKit's `rawRepresentation`).
const SIG_LEN: usize = 64;

/// Why a proof-of-possession was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PopError {
    /// The nonce is unknown, already spent, or expired.
    #[error("nonce is unknown, already used, or expired")]
    BadNonce,
    /// The supplied root key is not a 65-byte uncompressed SEC1 point, or the
    /// nonce is the wrong width for the signing-bytes layout.
    #[error("proof-of-possession inputs are malformed: {0}")]
    Malformed(&'static str),
    /// The signature is not a 64-byte `r||s`.
    #[error("proof-of-possession signature encoding is not raw r||s")]
    BadSignatureEncoding,
    /// The signature does not verify under the supplied root key.
    #[error("proof-of-possession signature does not verify")]
    BadSignature,
}

impl PopError {
    /// The append-only refusal vocabulary (the house `reason()` rule).
    pub fn reason(&self) -> &'static str {
        match self {
            Self::BadNonce => "bad_nonce",
            Self::Malformed(_) => "malformed_bind",
            Self::BadSignatureEncoding => "bad_signature_encoding",
            Self::BadSignature => "bad_pop_signature",
        }
    }
}

/// Verify that `sig64` is `root_pub_sec1`'s signature over the canonical
/// subscribe-bind message for `(nonce, jws)`.
///
/// Nonce liveness is NOT checked here — that is the caller's single-use store.
/// This function is pure so it can be tested against the committed
/// cross-language vector without a server.
pub fn verify_subscribe_bind(
    nonce: &[u8],
    jws: &str,
    root_pub_sec1: &[u8],
    sig64: &[u8],
) -> Result<(), PopError> {
    let message = proxenos_mesh_cert::subscribe_bind_signing_bytes(nonce, jws, root_pub_sec1)
        .map_err(|e| PopError::Malformed(e.reason()))?;
    verify_by_claimed_root(&message, root_pub_sec1, sig64)
}

/// Verify that `sig64` is `root_pub_sec1`'s signature authorizing `action` on
/// its own BASIC relay registration, over `nonce`.
///
/// `action` is the serving route's own. Nonce liveness is the caller's, as for
/// [`verify_subscribe_bind`].
pub fn verify_relay_registration(
    action: RelayRegistrationAction,
    nonce: &[u8],
    root_pub_sec1: &[u8],
    sig64: &[u8],
) -> Result<(), PopError> {
    let message =
        proxenos_mesh_cert::relay_registration_signing_bytes(action, nonce, root_pub_sec1)
            .map_err(|e| PopError::Malformed(e.reason()))?;
    verify_by_claimed_root(&message, root_pub_sec1, sig64)
}

/// The check both proofs end in, against the key the client supplied (the
/// module docs say why that is not circular).
fn verify_by_claimed_root(
    message: &[u8],
    root_pub_sec1: &[u8],
    sig64: &[u8],
) -> Result<(), PopError> {
    if sig64.len() != SIG_LEN {
        return Err(PopError::BadSignatureEncoding);
    }
    let signature = Signature::from_slice(sig64).map_err(|_| PopError::BadSignatureEncoding)?;
    let key = VerifyingKey::from_sec1_bytes(root_pub_sec1)
        .map_err(|_| PopError::Malformed("bad_root_key"))?;
    key.verify(message, &signature)
        .map_err(|_| PopError::BadSignature)
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::SigningKey;
    use p256::ecdsa::signature::Signer as _;

    const NONCE: [u8; 32] = [0x5a; 32];
    const JWS: &str = "eyJhbGciOiJFUzI1NiJ9.eyJmaXh0dXJlIjp0cnVlfQ.c2ln";

    fn root() -> (SigningKey, Vec<u8>) {
        let key = SigningKey::from_slice(&[0x21; 32]).unwrap();
        let pubkey = key.verifying_key().to_sec1_bytes().to_vec();
        (key, pubkey)
    }

    fn sign(key: &SigningKey, nonce: &[u8], jws: &str, root_pub: &[u8]) -> Vec<u8> {
        let msg = proxenos_mesh_cert::subscribe_bind_signing_bytes(nonce, jws, root_pub).unwrap();
        let sig: p256::ecdsa::Signature = key.sign(&msg);
        sig.to_bytes().to_vec()
    }

    #[test]
    fn a_genuine_proof_verifies() {
        let (key, pubkey) = root();
        let sig = sign(&key, &NONCE, JWS, &pubkey);
        assert_eq!(verify_subscribe_bind(&NONCE, JWS, &pubkey, &sig), Ok(()));
    }

    /// The three substitutions the layout exists to stop. Each reuses a
    /// perfectly valid signature under changed context.
    #[test]
    fn substituting_any_component_breaks_the_proof() {
        let (key, pubkey) = root();
        let sig = sign(&key, &NONCE, JWS, &pubkey);

        // A different nonce — the replay defence.
        let mut other_nonce = NONCE;
        other_nonce[0] ^= 0xff;
        assert_eq!(
            verify_subscribe_bind(&other_nonce, JWS, &pubkey, &sig),
            Err(PopError::BadSignature)
        );

        // A different transaction — harvesting a proof for JWS A and
        // presenting transaction B.
        assert_eq!(
            verify_subscribe_bind(
                &NONCE,
                "eyJhbGciOiJFUzI1NiJ9.eyJ4IjoxfQ.c2ln",
                &pubkey,
                &sig
            ),
            Err(PopError::BadSignature)
        );

        // A different mesh — the hijack this whole mechanism exists to stop:
        // re-presenting someone's valid proof under YOUR root key.
        let (_, other_pub) = {
            let k = SigningKey::from_slice(&[0x22; 32]).unwrap();
            let p = k.verifying_key().to_sec1_bytes().to_vec();
            (k, p)
        };
        assert_eq!(
            verify_subscribe_bind(&NONCE, JWS, &other_pub, &sig),
            Err(PopError::BadSignature)
        );
    }

    #[test]
    fn a_signature_by_a_different_root_is_refused() {
        let (_, pubkey) = root();
        let impostor = SigningKey::from_slice(&[0x99; 32]).unwrap();
        // Signs the CORRECT message, but is not the claimed root.
        let sig = sign(&impostor, &NONCE, JWS, &pubkey);
        assert_eq!(
            verify_subscribe_bind(&NONCE, JWS, &pubkey, &sig),
            Err(PopError::BadSignature)
        );
    }

    #[test]
    fn malformed_inputs_are_refused() {
        let (key, pubkey) = root();
        let sig = sign(&key, &NONCE, JWS, &pubkey);

        assert_eq!(
            verify_subscribe_bind(&[0x5a; 31], JWS, &pubkey, &sig),
            Err(PopError::Malformed("bad_nonce_length"))
        );
        // A compressed key parses as a point but hashes to a different root —
        // the mesh-cert length rule, surfaced here.
        let compressed = key.verifying_key().to_sec1_point(true).as_bytes().to_vec();
        assert_eq!(
            verify_subscribe_bind(&NONCE, JWS, &compressed, &sig),
            Err(PopError::Malformed("bad_root_key"))
        );
        for bad in [vec![], vec![0u8; 63], vec![0u8; 65]] {
            assert_eq!(
                verify_subscribe_bind(&NONCE, JWS, &pubkey, &bad),
                Err(PopError::BadSignatureEncoding)
            );
        }
    }

    const ACTIONS: [RelayRegistrationAction; 3] = [
        RelayRegistrationAction::Register,
        RelayRegistrationAction::Renew,
        RelayRegistrationAction::Delete,
    ];

    fn sign_registration(
        key: &SigningKey,
        action: RelayRegistrationAction,
        nonce: &[u8],
        root_pub: &[u8],
    ) -> Vec<u8> {
        let msg =
            proxenos_mesh_cert::relay_registration_signing_bytes(action, nonce, root_pub).unwrap();
        let sig: p256::ecdsa::Signature = key.sign(&msg);
        sig.to_bytes().to_vec()
    }

    /// Each proof is good for its own action and for neither of the others:
    /// what the approver read on the phone is all the signature can do.
    #[test]
    fn a_registration_proof_verifies_for_its_own_action_only() {
        let (key, pubkey) = root();
        for signed in ACTIONS {
            let sig = sign_registration(&key, signed, &NONCE, &pubkey);
            for served in ACTIONS {
                let expected = if served == signed {
                    Ok(())
                } else {
                    Err(PopError::BadSignature)
                };
                assert_eq!(
                    verify_relay_registration(served, &NONCE, &pubkey, &sig),
                    expected,
                    "signed for {signed:?}, served as {served:?}"
                );
            }
        }
    }

    #[test]
    fn a_registration_proof_is_bound_to_its_nonce_and_its_root() {
        let (key, pubkey) = root();
        let action = RelayRegistrationAction::Delete;
        let sig = sign_registration(&key, action, &NONCE, &pubkey);

        let mut other_nonce = NONCE;
        other_nonce[31] ^= 0x01;
        assert_eq!(
            verify_relay_registration(action, &other_nonce, &pubkey, &sig),
            Err(PopError::BadSignature)
        );

        // Somebody else's valid proof, presented under another root key, and
        // another key's signature over this root's own message.
        let impostor = SigningKey::from_slice(&[0x99; 32]).unwrap();
        let impostor_pub = impostor.verifying_key().to_sec1_bytes().to_vec();
        assert_eq!(
            verify_relay_registration(action, &NONCE, &impostor_pub, &sig),
            Err(PopError::BadSignature)
        );
        let forged = sign_registration(&impostor, action, &NONCE, &pubkey);
        assert_eq!(
            verify_relay_registration(action, &NONCE, &pubkey, &forged),
            Err(PopError::BadSignature)
        );
    }

    /// The two proofs carry different domain labels: a purchase proof registers
    /// nothing.
    #[test]
    fn a_subscribe_proof_is_no_registration_proof() {
        let (key, pubkey) = root();
        let sig = sign(&key, &NONCE, JWS, &pubkey);
        for action in ACTIONS {
            assert_eq!(
                verify_relay_registration(action, &NONCE, &pubkey, &sig),
                Err(PopError::BadSignature)
            );
        }
    }

    #[test]
    fn malformed_registration_inputs_are_refused() {
        let (key, pubkey) = root();
        let action = RelayRegistrationAction::Register;
        let sig = sign_registration(&key, action, &NONCE, &pubkey);

        assert_eq!(
            verify_relay_registration(action, &NONCE[..31], &pubkey, &sig),
            Err(PopError::Malformed("bad_nonce_length"))
        );
        let compressed = key.verifying_key().to_sec1_point(true).as_bytes().to_vec();
        assert_eq!(
            verify_relay_registration(action, &NONCE, &compressed, &sig),
            Err(PopError::Malformed("bad_root_key"))
        );
        for bad in [vec![], vec![0u8; 63], vec![0u8; 65]] {
            assert_eq!(
                verify_relay_registration(action, &NONCE, &pubkey, &bad),
                Err(PopError::BadSignatureEncoding)
            );
        }
    }
}
