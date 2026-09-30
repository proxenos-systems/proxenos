// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What a factor-signed grant *means* (gortyn/1.1, ADR 0029).
//!
//! `proxenos-mesh-cert` owns the grant record and grant-set FORMAT: the signed
//! bytes, the domain labels, the signature check. It carries the class-specific
//! binding as opaque bytes and deliberately knows nothing about it. This crate
//! owns the other half — the class registry, the per-class binding codecs and
//! their partial orders, the verdict logic, and the ledger seam — and it is
//! where every enforcement point comes for an answer.
//!
//! **One verify path, three consumers** (ADR 0029 decision 3). The SSH ALPN
//! accept, the ssh-agent sign verdict, and the endpoint's hosted-dispatch arm
//! all call [`verify()`](verify()). Three separately-written verifiers would be three
//! chances to disagree about what a grant authorizes, and a disagreement in
//! this layer surfaces as authorization nobody granted. The local agent door's
//! approval-aware entry (gortyn/phase-6: [`self_seat_verify`],
//! [`self_seat_spend`], [`self_seat_recheck`]) is not a fourth verifier: it runs
//! `verify`'s own candidate walk and differs only in setting a covering
//! `human_in_loop` record aside for a human instead of refusing it.
//!
//! **Pure and offline.** The dependency set is `proxenos-mesh-cert` and nothing
//! else in the workspace — no store, no mesh, no routing, no prover — so the
//! verify path structurally cannot acquire an I/O dependency. Time and the
//! ledger arrive as parameters.
//!
//! **Grants compose with the other planes, never substitute for them.** The
//! capability engine still mediates every IPC door (Principle 16) and mesh
//! enforcement points still sit behind membership admission. A factor grant is
//! the additional, human-rooted condition — "did a *human* authorize this?" —
//! not a replacement for "may this session?" or "may this seat?".

#![deny(missing_docs)]

pub mod approval;
pub mod binding;
pub mod ledger;
pub mod verify;

pub use binding::{
    Binding, InferenceEgressBindingV1, ProviderScopeV1, SshAdmissionBindingV1, SshSigningBindingV1,
    canonical_endpoint_host, decode_binding, encode_binding,
};
pub use ledger::{GrantLedger, LedgerError};
pub use verify::{
    ApprovalSpend, ClassOperation, DenyReason, Requester, SelfSeatDenial, SelfSeatSign,
    SelfSeatVerdict, SetFreshness, SignKind, SigningKeyCoverage, SigningRecordsNaming, Verdict,
    VerifyCtx, covered, covered_signing_keys, self_seat_recheck, self_seat_spend, self_seat_verify,
    set_freshness, sign_verdict, signing_key_coverage, signing_records_naming, verify,
};

use proxenos_mesh_cert::{
    GRANT_CLASS_INFERENCE_EGRESS, GRANT_CLASS_PRIVILEGED_COMMAND, GRANT_CLASS_SSH_ADMISSION,
    GRANT_CLASS_SSH_SIGNING, GrantProfile, GrantRecordPayload,
};

/// Why a binding failed to decode or validate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GrantsError {
    /// The bytes do not decode as this class's binding, or a field is outside
    /// its ceiling, or a dimension is set that the covered kinds do not govern.
    #[error("malformed grant binding")]
    MalformedBinding,
    /// The bytes decode but are not the canonical encoding — an unknown tag, an
    /// unsorted set, or a non-minimal varint. Refused because the signing
    /// device renders decoded fields: anything that survives decode without
    /// being rendered is a channel through a human's signature.
    #[error("non-canonical grant binding")]
    NonCanonicalBinding,
    /// A dimension that must name something names nothing. Wildcards are
    /// affirmative bits, so an empty set is a grant that authorizes nothing
    /// rather than one that authorizes everything.
    #[error("grant binding dimension is empty")]
    EmptyRequiredDimension,
    /// A set exceeds [`binding::BINDING_MAX_SET_LEN`].
    #[error("grant binding set exceeds the ceiling")]
    SetTooLarge,
    /// A fingerprint is not OpenSSH `SHA256:` + 43 unpadded base64 characters.
    #[error("malformed key fingerprint")]
    MalformedFingerprint,
    /// A closed-vocabulary field carries a value this version does not know.
    #[error("unknown vocabulary value in grant binding")]
    UnknownVocabularyValue,
    /// The class is registered but has no binding codec (`privileged-command`).
    #[error("grant class has no binding codec")]
    ClassHasNoCodec,
    /// The mesh-cert layer recognizes the record profile, but this version of
    /// the policy layer has not explicitly assigned it a binding codec.
    #[error("grant profile has no binding dispatch")]
    UnsupportedProfile,
    /// The class discriminant is not one this crate knows.
    #[error("unknown grant class")]
    UnknownClass,
}

/// The capability classes (ADR 0029 decision 8) — an open, domain-separated
/// registry. `PrivilegedCommand` is designed-not-implemented on purpose: it is
/// a citizen of the model from birth so its eventual arrival is not a format
/// change, and no enforcement point consumes it, so a minted one authorizes
/// nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GrantClass {
    /// SSH stream admission at the `proxenos/ssh/1` ALPN accept.
    SshAdmission,
    /// ssh-agent signing, per SIGN_REQUEST.
    SshSigning,
    /// Hosted inference egress, per dispatched request.
    InferenceEgress,
    /// Privileged-command approval — registered, no codec, no consumer.
    PrivilegedCommand,
}

impl GrantClass {
    /// The wire discriminant from `proxenos-mesh-cert`.
    pub fn discriminant(&self) -> u32 {
        match self {
            Self::SshAdmission => GRANT_CLASS_SSH_ADMISSION,
            Self::SshSigning => GRANT_CLASS_SSH_SIGNING,
            Self::InferenceEgress => GRANT_CLASS_INFERENCE_EGRESS,
            Self::PrivilegedCommand => GRANT_CLASS_PRIVILEGED_COMMAND,
        }
    }

    /// The append-only discriminant string, for audit and display.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SshAdmission => "ssh-admission",
            Self::SshSigning => "ssh-signing",
            Self::InferenceEgress => "inference-egress",
            Self::PrivilegedCommand => "privileged-command",
        }
    }

    /// Parse from the wire discriminant.
    pub fn from_discriminant(class: u32) -> Result<Self, GrantsError> {
        match class {
            GRANT_CLASS_SSH_ADMISSION => Ok(Self::SshAdmission),
            GRANT_CLASS_SSH_SIGNING => Ok(Self::SshSigning),
            GRANT_CLASS_INFERENCE_EGRESS => Ok(Self::InferenceEgress),
            GRANT_CLASS_PRIVILEGED_COMMAND => Ok(Self::PrivilegedCommand),
            _ => Err(GrantsError::UnknownClass),
        }
    }
}

/// Every class, for exhaustive iteration in tests and read surfaces.
pub const ALL_GRANT_CLASSES: &[GrantClass] = &[
    GrantClass::SshAdmission,
    GrantClass::SshSigning,
    GrantClass::InferenceEgress,
    GrantClass::PrivilegedCommand,
];

/// The effective maximum validity for a class, well below the 365-day FORMAT
/// ceiling `proxenos-mesh-cert` enforces.
///
/// The format ceiling bounds what can be *signed*; this bounds what a seat will
/// *honour*, and the two are deliberately different numbers. Standing
/// authorizations are the launch shape — the file ceremony is a human gesture
/// measured in minutes, so short TTLs would be hostile — but a stream-admission
/// grant and a signing grant do not deserve the same reach.
///
/// Checked at verify AND mirrored compose-side: a grant that is legal to mint
/// and refused at use would be a puzzle, which is the same defect a zero-use
/// grant would be.
pub fn class_max_validity_secs(class: GrantClass) -> u64 {
    const DAY: u64 = 24 * 3600;
    match class {
        GrantClass::SshAdmission => 180 * DAY,
        GrantClass::SshSigning => 90 * DAY,
        GrantClass::InferenceEgress => 90 * DAY,
        // No consumer, so no window is honoured; the format ceiling still
        // applies at mint.
        GrantClass::PrivilegedCommand => 0,
    }
}

/// How far ahead of a seat's own clock an installed set's `issued_at_unix` may
/// sit before it is refused. Small, because the only legitimate cause is clock
/// skew between the signing device and the seat; a larger gap means a composer
/// bug or a deliberate attempt to disable the staleness gate.
pub const GRANT_SET_FORWARD_SKEW_SECS: u64 = 300;

/// The default staleness ceiling for an installed grant set.
///
/// `seq` orders sets but cannot date them, so without this a seat cannot tell
/// "mine is the newest" from "a revocation was signed an hour ago and never
/// reached me". Seat-configurable; this is the launch default.
pub const DEFAULT_MAX_SET_STALENESS_SECS: u64 = 90 * 24 * 3600;

/// Why a proposed narrowing was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MintCompareError {
    /// A caller paired a payload with a profile whose class or format version
    /// does not describe that payload.
    #[error("grant payload does not match its supplied profile")]
    ProfileMismatch,
    /// The records use different binding profiles, whose partial orders are
    /// intentionally unrelated even when they represent versions of one class.
    #[error("grant profiles are not comparable")]
    IncomparableProfiles,
    /// The two records are not for the same subject or seat — dimensions that
    /// must match exactly, because a "narrower" binding scoped to a different
    /// seat or user is a widening the binding order cannot see. Profile/class
    /// comparability is checked separately first.
    #[error("grant identity fields differ")]
    IdentityMismatch,
    /// The child's validity window is not inside the parent's.
    #[error("child validity window exceeds the parent")]
    WindowWiden,
    /// The child's use budget exceeds the parent's (absent = unbounded).
    #[error("child use budget exceeds the parent")]
    BudgetWiden,
    /// The child drops a human-in-loop mark the parent carries — removing a
    /// review requirement is a widening.
    #[error("child drops the parent's human-in-loop mark")]
    PromptWiden,
    /// A binding failed to decode or validate.
    #[error("binding error: {0}")]
    Binding(#[from] GrantsError),
    /// The child's binding authorizes something the parent's does not.
    #[error("child binding is not within the parent")]
    BindingWiden,
}

/// Is `child` a legal narrowing of `parent`? The narrow-only mint gate (ADR
/// 0029 decision 7, spike gate G5).
///
/// A single factor signature expresses no holder-to-holder delegation, so
/// "derivation" at launch means the root minting something narrower — enforced
/// here, with no chain and therefore no depth to bound.
///
/// Each payload must first match the profile supplied beside it, and the two
/// profiles must be identical: distinct profile grammars have no implicit
/// cross-version order. Within one profile, the identity fields must match
/// **exactly**. The binding order alone cannot see a cross-seat or cross-subject
/// move, so a binding that is a strict subset while the seat scope changed would
/// otherwise pass as an attenuation while authorizing a machine the parent
/// never named.
pub fn mint_compare(
    child_profile: GrantProfile,
    child: &GrantRecordPayload,
    parent_profile: GrantProfile,
    parent: &GrantRecordPayload,
) -> Result<(), MintCompareError> {
    if child.class != child_profile.class()
        || child.format_version != child_profile.format_version()
        || parent.class != parent_profile.class()
        || parent.format_version != parent_profile.format_version()
    {
        return Err(MintCompareError::ProfileMismatch);
    }
    if child_profile != parent_profile {
        return Err(MintCompareError::IncomparableProfiles);
    }
    if child.subject_user != parent.subject_user
        || child.seat_device_uuid != parent.seat_device_uuid
    {
        return Err(MintCompareError::IdentityMismatch);
    }
    if child.not_before_unix < parent.not_before_unix
        || child.expires_at_unix > parent.expires_at_unix
    {
        return Err(MintCompareError::WindowWiden);
    }
    match (child.use_count, parent.use_count) {
        // Absent = unbounded: an unbounded child under a counted parent is a
        // widening, the reverse is fine.
        (None, Some(_)) => return Err(MintCompareError::BudgetWiden),
        (Some(c), Some(p)) if c > p => return Err(MintCompareError::BudgetWiden),
        _ => {}
    }
    if parent.human_in_loop && !child.human_in_loop {
        return Err(MintCompareError::PromptWiden);
    }
    let child_binding = decode_binding(child_profile, &child.binding)?;
    let parent_binding = decode_binding(parent_profile, &parent.binding)?;
    if !child_binding.is_at_most_as_permissive_as(&parent_binding) {
        return Err(MintCompareError::BindingWiden);
    }
    Ok(())
}
