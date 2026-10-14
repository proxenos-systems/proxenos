// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The runtime-approval factor's vocabulary and its request (gortyn/phase-6,
//! ADR 0034's screenless tier).
//!
//! A `human_in_loop` record is spendable only at the seat's own local agent
//! door, by an ask from a sandbox allowed to ask, with a user-verified factor
//! enrolled. Each ask spends one use BEFORE its sheet, answered or not (an
//! unlimited record counts nothing), and an `audit`-posture would-be ask
//! spends with no sheet; what the factor's signature over a fresh request that
//! proxd built decides is whether that spent use signs. This module owns the
//! two halves of that exchange that must never drift between the builder and
//! the checker, and it stays pure like the rest of the crate:
//!
//! - **The request** ([`ApprovalRequest`]) — the exact bytes the factor signs.
//!   A domain label, then the OPERATION KIND, then a fresh nonce, then a digest
//!   over everything the approval authorizes. Every variable-length field is
//!   length-prefixed, so no two contexts produce the same bytes. The request is
//!   seat-internal: never persisted, never on a wire.
//! - **The verify** ([`FactorPublicKey::verify`]) — P-256 ECDSA over those
//!   bytes with the enrolled key.
//!
//! Plus the closed vocabularies the audit rows carry: the factor kinds, their
//! policies, the registration source and the failure kinds. Each is an
//! append-only set with ONE string mapping (the `path_kind_str` rule: never
//! `{:?}` into a row).
//!
//! **The nonce arrives as a parameter.** Freshness is the caller's duty, because
//! a pure crate has no entropy source: the daemon draws 32 bytes from the OS per
//! ask and never reuses them. What this module guarantees is that a signature
//! over one request never verifies for another — a changed nonce, kind, key,
//! data, flags, grant or sandbox is a different request.

use p256::ecdsa::signature::Verifier as _;
use p256::ecdsa::{Signature, VerifyingKey};
use sha2::{Digest as _, Sha256};

/// The request's domain label, NUL-terminated so no label is a prefix of
/// another. A later request shape signs under a new operation kind, never a
/// `-v2` label (the gortyn/phase-6 step-back ruling): the label names the
/// protocol, the kind names the act.
pub const APPROVAL_DOMAIN_LABEL: &[u8] = b"proxenos-approval-v1\0";

/// The per-ask nonce length.
pub const APPROVAL_NONCE_LEN: usize = 32;

/// A factor signature on the helper's line: P-256 `r ‖ s`, 32 bytes each —
/// CryptoKit's `rawRepresentation`. The fixed-width form, never DER, so the
/// daemon parses no variable-length structure from the helper.
pub const APPROVAL_SIGNATURE_LEN: usize = 64;

/// An enrolled factor's public key: the uncompressed SEC1 point (`0x04 ‖ x ‖
/// y`), CryptoKit's `x963Representation`. Compressed points are refused: one
/// spelling per key.
pub const FACTOR_PUBLIC_KEY_LEN: usize = 65;

/// What the approval approves. The operation kind is inside the signed bytes,
/// so a signature for one kind never authorizes another; a later door (speech,
/// egress, a host action) appends its own kind under the same protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    /// One brokered ssh-agent `SIGN_REQUEST`.
    SshSign,
}

impl OperationKind {
    /// The kind's string, as it is signed.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SshSign => "ssh-sign",
        }
    }
}

/// The factor kinds a seat can enroll. **Append-only**: a kind names what a
/// row's approval was, and the phone's copy is REVIEWED for every kind the
/// verifier accepts (the `FACTOR-COPY-REVIEWED` tripwire scrapes
/// [`FACTOR_KINDS`]); it NAMES only the kinds proxd serves, from the phone's
/// one `GrantCard.approvalFactors` list. A kind's name joins that list in the
/// commit that gives the kind a helper (gortyn/7.1, the operator's ruling of
/// 2026-10-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactorKind {
    /// A P-256 key in this Mac's Secure Enclave, behind Touch ID.
    MacosSecureEnclave,
    /// A P-256 key generated in slot 9c of a YubiKey's PIV applet, behind its
    /// PIN and a touch on every use (gortyn/phase-7). The one kind that
    /// travels: the same key may be enrolled at several seats.
    YubikeyPiv,
}

/// Every [`FactorKind`], in registration order. New kinds append.
pub const FACTOR_KINDS: &[FactorKind] = &[FactorKind::MacosSecureEnclave, FactorKind::YubikeyPiv];

impl FactorKind {
    /// The append-only audit string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MacosSecureEnclave => "macos_secure_enclave",
            Self::YubikeyPiv => "yubikey_piv",
        }
    }

    /// The kind an audit string names, or `None` for one this version does not
    /// know. The inverse of [`Self::as_str`] over [`FACTOR_KINDS`].
    pub fn from_str_exact(s: &str) -> Option<Self> {
        FACTOR_KINDS.iter().copied().find(|k| k.as_str() == s)
    }

    /// The one policy this kind is enrolled under. A weaker mode is a new,
    /// explicit, recorded opt-in (decision 1), so each kind admits exactly one
    /// policy today.
    pub fn policy(self) -> FactorPolicy {
        match self {
            Self::MacosSecureEnclave => FactorPolicy::BiometryCurrentSet,
            Self::YubikeyPiv => FactorPolicy::PinTouch,
        }
    }
}

/// How a factor verifies its user. **Append-only**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactorPolicy {
    /// Biometry only, bound to the enrolled set: an added finger never
    /// inherits the power, and there is no passcode fallback.
    BiometryCurrentSet,
    /// The token's PIN AND a touch for every operation: PIN policy ALWAYS and
    /// touch policy ALWAYS on the token, read back from its attestation at
    /// enroll and on every read (never a cached touch, never a once-per-session
    /// PIN).
    PinTouch,
}

/// Every [`FactorPolicy`], in registration order. New policies append.
pub const FACTOR_POLICIES: &[FactorPolicy] =
    &[FactorPolicy::BiometryCurrentSet, FactorPolicy::PinTouch];

impl FactorPolicy {
    /// The append-only audit string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BiometryCurrentSet => "biometry_current_set",
            Self::PinTouch => "pin_touch",
        }
    }

    /// The policy an audit string names, or `None`.
    pub fn from_str_exact(s: &str) -> Option<Self> {
        FACTOR_POLICIES.iter().copied().find(|p| p.as_str() == s)
    }
}

/// Where the factor's public key was registered. **Append-only**: a
/// phone-signed registration is a later SECOND source, never a replacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactorRegistration {
    /// The seat's own enrollment file.
    SeatEnrolled,
}

impl FactorRegistration {
    /// The append-only audit string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SeatEnrolled => "seat_enrolled",
        }
    }
}

/// WHICH way the factor failed (`grant.denied`'s `factor_failure`, on every
/// `approval_failed` row). **Append-only**, one mapping. Most values are the
/// helper's `failed <kind>`; [`Self::HelperUnavailable`] and
/// [`Self::SignatureInvalid`] are also the daemon's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactorFailure {
    /// The login session is locked (seen before `ready`, or a lock in the gap
    /// after it).
    SessionLocked,
    /// Touch ID cannot be used now: the lid is closed, or there is no sensor.
    BiometryUnavailable,
    /// No finger is enrolled.
    BiometryNotEnrolled,
    /// Too many failed matches; biometry is locked until the password is
    /// entered.
    BiometryLockedOut,
    /// The enrolled finger set changed since enrollment, so the key refuses.
    KeyInvalidated,
    /// A finger that did not match, to the retry limit.
    NotMatched,
    /// The helper is missing, crashed, spoke another protocol version, or
    /// answered something malformed — or reported a failure no other value
    /// names.
    HelperUnavailable,
    /// The helper answered with a signature that does not verify against the
    /// enrolled key. Daemon-only: a helper that claims it is malformed.
    SignatureInvalid,
    /// The enrolled token is not attached (gortyn/phase-7).
    TokenAbsent,
    /// The enrolled token is held exclusively by another process (scdaemon,
    /// yubikey-agent).
    TokenBusy,
    /// The smart-card service cannot be reached (pcscd on Linux).
    SmartcardUnavailable,
    /// No PIN can be asked for: no live graphical session the prompt can draw
    /// on, or no prompt program. Seen before `ready`, so nothing is spent.
    PinRequired,
    /// The PIN entered was wrong; the ask ends there, with no re-prompt.
    PinWrong,
    /// The token's PIN is blocked (no retries left).
    PinBlocked,
}

/// Every [`FactorFailure`], in registration order. New values append.
pub const FACTOR_FAILURES: &[FactorFailure] = &[
    FactorFailure::SessionLocked,
    FactorFailure::BiometryUnavailable,
    FactorFailure::BiometryNotEnrolled,
    FactorFailure::BiometryLockedOut,
    FactorFailure::KeyInvalidated,
    FactorFailure::NotMatched,
    FactorFailure::HelperUnavailable,
    FactorFailure::SignatureInvalid,
    FactorFailure::TokenAbsent,
    FactorFailure::TokenBusy,
    FactorFailure::SmartcardUnavailable,
    FactorFailure::PinRequired,
    FactorFailure::PinWrong,
    FactorFailure::PinBlocked,
];

impl FactorFailure {
    /// The append-only audit string, and the helper's `failed <kind>` token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SessionLocked => "session_locked",
            Self::BiometryUnavailable => "biometry_unavailable",
            Self::BiometryNotEnrolled => "biometry_not_enrolled",
            Self::BiometryLockedOut => "biometry_locked_out",
            Self::KeyInvalidated => "key_invalidated",
            Self::NotMatched => "not_matched",
            Self::HelperUnavailable => "helper_unavailable",
            Self::SignatureInvalid => "signature_invalid",
            Self::TokenAbsent => "token_absent",
            Self::TokenBusy => "token_busy",
            Self::SmartcardUnavailable => "smartcard_unavailable",
            Self::PinRequired => "pin_required",
            Self::PinWrong => "pin_wrong",
            Self::PinBlocked => "pin_blocked",
        }
    }

    /// Whether the helper may report this value. [`Self::SignatureInvalid`] is
    /// the daemon's verdict on the helper's answer, so a helper that names it
    /// is speaking out of turn.
    pub fn helper_may_report(self) -> bool {
        !matches!(self, Self::SignatureInvalid)
    }

    /// Parse the helper's `failed <kind>` token: exact, and only a value the
    /// helper may report. Anything else is `None`, which the runner treats as a
    /// malformed answer ([`Self::HelperUnavailable`]), never a new free-text
    /// value.
    pub fn from_helper(token: &str) -> Option<Self> {
        FACTOR_FAILURES
            .iter()
            .copied()
            .find(|f| f.helper_may_report() && f.as_str() == token)
    }
}

/// The sign request an `ssh-sign` approval authorizes: the COMPLETE validated
/// `SIGN_REQUEST` (key blob, data AND flags — RSA flags 2 and 4 are both
/// admitted and forwarded verbatim, so they must be bound), plus the allowance
/// being spent and the sandbox asking.
///
/// The fields are borrowed from the frame the door will forward, so the
/// approved frame IS the forwarded frame.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SshSignApproval<'a> {
    /// The requested key's wire blob.
    pub key_blob: &'a [u8],
    /// The bytes to be signed.
    pub data: &'a [u8],
    /// The request flags, as forwarded.
    pub flags: u32,
    /// The allowance (`GrantRecordPayload::grant_id`) this ask spends.
    pub grant_id: &'a str,
    /// The asking sandbox's id.
    pub sandbox_id: &'a str,
}

impl core::fmt::Debug for SshSignApproval<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // The data is arbitrary client input (and may be a commit to be
        // signed); lengths only, like `SignRequest`'s Debug.
        f.debug_struct("SshSignApproval")
            .field("key_blob_len", &self.key_blob.len())
            .field("data_len", &self.data.len())
            .field("flags", &self.flags)
            .field("grant_id", &self.grant_id)
            .field("sandbox_id", &self.sandbox_id)
            .finish()
    }
}

/// The exact bytes an approval factor signs. Built only by the constructors
/// here, so a verify can never be handed bytes the daemon did not assemble.
#[derive(Clone, PartialEq, Eq)]
pub struct ApprovalRequest(Vec<u8>);

impl ApprovalRequest {
    /// The `ssh-sign` request:
    ///
    /// ```text
    /// APPROVAL_DOMAIN_LABEL
    /// ‖ u64be(len kind) ‖ "ssh-sign"
    /// ‖ nonce[32]
    /// ‖ SHA-256( u64be(len key_blob) ‖ key_blob
    ///          ‖ u64be(len data)     ‖ data
    ///          ‖ u32be(flags)
    ///          ‖ u64be(len grant_id)   ‖ grant_id
    ///          ‖ u64be(len sandbox_id) ‖ sandbox_id )
    /// ```
    ///
    /// The digest keeps the request small (the helper's stdin line) however
    /// large the data is; the length prefixes keep every field's boundary
    /// inside the hash, so moving bytes between fields changes the digest.
    pub fn ssh_sign(nonce: &[u8; APPROVAL_NONCE_LEN], sign: &SshSignApproval<'_>) -> Self {
        let mut digest = Sha256::new();
        put_field(&mut digest, sign.key_blob);
        put_field(&mut digest, sign.data);
        digest.update(sign.flags.to_be_bytes());
        put_field(&mut digest, sign.grant_id.as_bytes());
        put_field(&mut digest, sign.sandbox_id.as_bytes());
        let digest = digest.finalize();

        let kind = OperationKind::SshSign.as_str().as_bytes();
        let mut bytes = Vec::with_capacity(
            APPROVAL_DOMAIN_LABEL.len() + 8 + kind.len() + APPROVAL_NONCE_LEN + digest.len(),
        );
        bytes.extend_from_slice(APPROVAL_DOMAIN_LABEL);
        bytes.extend_from_slice(&(kind.len() as u64).to_be_bytes());
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(nonce);
        bytes.extend_from_slice(&digest);
        Self(bytes)
    }

    /// The bytes the factor signs (and the helper's request line, hex-encoded).
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl core::fmt::Debug for ApprovalRequest {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("ApprovalRequest")
            .field(&self.0.len())
            .finish()
    }
}

fn put_field(digest: &mut Sha256, field: &[u8]) {
    // usize → u64 is lossless on every target this workspace builds.
    digest.update((field.len() as u64).to_be_bytes());
    digest.update(field);
}

/// Why a factor public key was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FactorKeyError {
    /// Not exactly [`FACTOR_PUBLIC_KEY_LEN`] bytes with the uncompressed tag.
    #[error("factor public key is not an uncompressed SEC1 P-256 point")]
    NotUncompressed,
    /// The right shape, but not a point on the curve.
    #[error("factor public key is not a valid P-256 point")]
    NotOnCurve,
}

/// An enrolled factor's public key.
#[derive(Clone, PartialEq, Eq)]
pub struct FactorPublicKey {
    key: VerifyingKey,
    sec1: [u8; FACTOR_PUBLIC_KEY_LEN],
}

impl FactorPublicKey {
    /// Parse the uncompressed SEC1 point, refusing every other spelling.
    pub fn from_sec1(bytes: &[u8]) -> Result<Self, FactorKeyError> {
        let sec1: [u8; FACTOR_PUBLIC_KEY_LEN] = bytes
            .try_into()
            .map_err(|_| FactorKeyError::NotUncompressed)?;
        if sec1[0] != 0x04 {
            return Err(FactorKeyError::NotUncompressed);
        }
        let key = VerifyingKey::from_sec1_bytes(&sec1).map_err(|_| FactorKeyError::NotOnCurve)?;
        Ok(Self { key, sec1 })
    }

    /// The key's display identity on a row (`factor_key_fp`): `sha256:` and the
    /// lowercase hex SHA-256 of the SEC1 point. Deliberately NOT the OpenSSH
    /// `SHA256:<base64>` shape, which would read as an SSH key's fingerprint.
    pub fn fingerprint(&self) -> String {
        let digest = Sha256::digest(self.sec1);
        let mut out = String::with_capacity(7 + 2 * digest.len());
        out.push_str("sha256:");
        for byte in digest {
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        out
    }

    /// The uncompressed SEC1 point.
    pub fn sec1_bytes(&self) -> &[u8; FACTOR_PUBLIC_KEY_LEN] {
        &self.sec1
    }

    /// True iff `signature` (`r ‖ s`, [`APPROVAL_SIGNATURE_LEN`] bytes) is this
    /// key's P-256 ECDSA signature over `request`. Any other length, a zero
    /// scalar, or a signature over other bytes is `false`.
    pub fn verify(&self, request: &ApprovalRequest, signature: &[u8]) -> bool {
        if signature.len() != APPROVAL_SIGNATURE_LEN {
            return false;
        }
        let Ok(signature) = Signature::from_slice(signature) else {
            return false;
        };
        self.key.verify(request.as_bytes(), &signature).is_ok()
    }
}

impl core::fmt::Debug for FactorPublicKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("FactorPublicKey")
            .field(&self.fingerprint())
            .finish()
    }
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// One enrolled factor, as the verdict entry sees it: what it is, the policy it
/// was enrolled under, and the key its approvals verify against. The daemon
/// builds these from the enrollment directory; this crate never reads a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrolledFactor {
    /// The factor's kind.
    pub kind: FactorKind,
    /// The policy it was enrolled under ([`FactorKind::policy`] today).
    pub policy: FactorPolicy,
    /// Where its public key was registered.
    pub registration: FactorRegistration,
    /// The key its approvals verify against.
    pub public_key: FactorPublicKey,
}
