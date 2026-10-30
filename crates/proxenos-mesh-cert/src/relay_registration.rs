// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The relay-registration proof-of-possession (release-readiness T8.4; ADR
//! 0028 decisions 14 and 18, binding rule 14): the root signature that
//! registers, renews or deletes a mesh's BASIC relay registration at the
//! entitlement service.
//!
//! The problem it closes is the subscribe-bind one ([`crate::subscribe_bind`]):
//! a mesh root public key is semi-public, so without a proof anyone holding it
//! could create, extend or remove that mesh's registration row. The service
//! issues a single-use nonce and requires the root's signature over it.
//!
//! **The action is bound IN THE SIGNED BYTES** (the T8 PRD's §Approval
//! surface): Root shows the approver one action ("Renew free relays for this
//! mesh", "Delete this mesh's free registration", …), and the signature covers
//! that action. A nonce fetched for a renew and signed as a renew therefore
//! cannot be spent on a delete: the service verifies against the action of
//! the route it serves, never one the client names. Scoping nonces per action
//! on the server was the alternative; it was rejected because it trusts the
//! server's bookkeeping for what the approver authorized.
//!
//! The signed message is
//! `RELAY_REGISTRATION_DOMAIN_LABEL || action || nonce || root_pub_sec1`:
//!
//! - the **action** is one byte ([`RelayRegistrationAction`]);
//! - the **nonce** (server-issued, single-use) makes a captured signature
//!   un-replayable;
//! - the **root key** binds the signature to the mesh whose row it touches.
//!
//! Every component after the label is FIXED-WIDTH (1, then
//! [`RELAY_REGISTRATION_NONCE_LEN`], then 65 bytes), so the concatenation is
//! unambiguous by construction, as in [`crate::subscribe_bind`].
//!
//! **This module is the label and the byte layout only.** The signature check,
//! the nonce store and every registration decision live in the commercial
//! service (`ee/`), as for subscribe-bind. The artifact is ephemeral: never
//! stored, never re-verified, no validity window (the nonce's life is the
//! window), so there is no `Verified…` type.

/// The domain-separation label for relay-registration proofs v1: the signed
/// bytes are **`RELAY_REGISTRATION_DOMAIN_LABEL || action || nonce ||
/// root_pub_sec1`**. The trailing NUL is part of the label; it is
/// **append-only-versioned** — a v2 gets a NEW `…-v2\0` constant, never an edit
/// here.
pub const RELAY_REGISTRATION_DOMAIN_LABEL: &[u8] = b"proxenos-relay-registration-v1\0";

/// The exact server-nonce width (32 bytes), fixed for the same reasons as
/// [`crate::SUBSCRIBE_BIND_NONCE_LEN`].
pub const RELAY_REGISTRATION_NONCE_LEN: usize = 32;

/// The action a relay-registration proof authorizes. The discriminant is the
/// signed byte; values are append-only, and every one is `≥ 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayRegistrationAction {
    /// Create the mesh's registration row (decision 18).
    Register,
    /// Extend an existing, unexpired row; never create one (decision 14).
    Renew,
    /// Remove the row (decision 14).
    Delete,
}

impl RelayRegistrationAction {
    /// The signed byte. Append-only: a new action is a NEW value, never a
    /// reuse.
    pub fn as_byte(self) -> u8 {
        match self {
            Self::Register => 1,
            Self::Renew => 2,
            Self::Delete => 3,
        }
    }
}

/// Why signing bytes could not be built. Both arms are caller-input faults
/// caught BEFORE any signature exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RelayRegistrationError {
    /// The nonce is not exactly [`RELAY_REGISTRATION_NONCE_LEN`] bytes.
    #[error("relay-registration nonce is not {RELAY_REGISTRATION_NONCE_LEN} bytes")]
    BadNonceLength,
    /// `root_pub_sec1` is not a full 65-byte uncompressed SEC1 P-256 point
    /// (length checked, not merely "parses": the [`crate::root_pub_hash`]
    /// rule).
    #[error("bad relay-registration root key")]
    BadRootKey,
}

impl RelayRegistrationError {
    /// The append-only reason string. Strings are frozen from birth; a new
    /// failure mode is a NEW variant + string, never a rename.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::BadNonceLength => "bad_nonce_length",
            Self::BadRootKey => "bad_root_key",
        }
    }
}

/// Build the exact message a mesh root signs to authorize `action` on its
/// relay registration: `LABEL || action || nonce || root_pub_sec1`.
///
/// Both sides call this — the phone to know what to hand its Secure Enclave,
/// the entitlement service to know what to verify against the supplied
/// `root_pub_sec1` and the action of the route it serves — so the layout has
/// exactly one definition. The signature is P-256/ECDSA over SHA-256 in the
/// 64-byte `r||s` form (the [`crate::MeshRoot`] convention).
pub fn relay_registration_signing_bytes(
    action: RelayRegistrationAction,
    nonce: &[u8],
    root_pub_sec1: &[u8],
) -> Result<Vec<u8>, RelayRegistrationError> {
    if nonce.len() != RELAY_REGISTRATION_NONCE_LEN {
        return Err(RelayRegistrationError::BadNonceLength);
    }
    if !crate::valid_pub_sec1(root_pub_sec1) {
        return Err(RelayRegistrationError::BadRootKey);
    }
    let mut body = Vec::with_capacity(1 + RELAY_REGISTRATION_NONCE_LEN + 65);
    body.push(action.as_byte());
    body.extend_from_slice(nonce);
    body.extend_from_slice(root_pub_sec1);
    Ok(crate::labeled(RELAY_REGISTRATION_DOMAIN_LABEL, &body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::SigningKey;

    const NONCE: [u8; RELAY_REGISTRATION_NONCE_LEN] = [0x11; RELAY_REGISTRATION_NONCE_LEN];

    fn root_pub() -> Vec<u8> {
        SigningKey::from_slice(&[0x42u8; 32])
            .unwrap()
            .verifying_key()
            .to_sec1_bytes()
            .to_vec()
    }

    #[test]
    fn layout_is_label_action_nonce_root() {
        let root = root_pub();
        let bytes = relay_registration_signing_bytes(RelayRegistrationAction::Renew, &NONCE, &root)
            .unwrap();
        let (label, rest) = bytes.split_at(RELAY_REGISTRATION_DOMAIN_LABEL.len());
        assert_eq!(label, RELAY_REGISTRATION_DOMAIN_LABEL);
        assert_eq!(rest[0], 2);
        assert_eq!(&rest[1..33], &NONCE);
        assert_eq!(&rest[33..], root.as_slice());
        assert_eq!(rest.len(), 1 + 32 + 65);
    }

    #[test]
    fn actions_are_distinct_append_only_bytes() {
        use RelayRegistrationAction::*;
        assert_eq!(
            [Register, Renew, Delete].map(RelayRegistrationAction::as_byte),
            [1, 2, 3]
        );
    }

    #[test]
    fn malformed_inputs_are_refused_before_any_bytes() {
        let root = root_pub();
        let compressed = SigningKey::from_slice(&[0x42u8; 32])
            .unwrap()
            .verifying_key()
            .to_encoded_point(true)
            .as_bytes()
            .to_vec();
        let a = RelayRegistrationAction::Register;
        assert_eq!(
            relay_registration_signing_bytes(a, &NONCE[..31], &root).unwrap_err(),
            RelayRegistrationError::BadNonceLength
        );
        assert_eq!(
            relay_registration_signing_bytes(a, &[0x11; 33], &root).unwrap_err(),
            RelayRegistrationError::BadNonceLength
        );
        assert_eq!(
            relay_registration_signing_bytes(a, &NONCE, &compressed).unwrap_err(),
            RelayRegistrationError::BadRootKey
        );
        assert_eq!(
            relay_registration_signing_bytes(a, &NONCE, &[0xEE; 65]).unwrap_err(),
            RelayRegistrationError::BadRootKey
        );
    }

    #[test]
    fn reason_strings_are_the_frozen_vocabulary() {
        assert_eq!(
            RelayRegistrationError::BadNonceLength.reason(),
            "bad_nonce_length"
        );
        assert_eq!(RelayRegistrationError::BadRootKey.reason(), "bad_root_key");
    }
}
