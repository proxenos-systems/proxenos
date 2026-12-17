// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Why a request is refused at import, in the words the approver reads.
//!
//! The variants and texts are `CeremonyRequestError` in the iOS app's
//! `CeremonyRequest.swift`, verbatim (curly quotes, dashes and the minus sign
//! included). Three are this crate's own: [`RequestError::Malformed`] carries
//! Foundation's `DecodingError` sentences, [`RequestError::RepeatedKey`] is the
//! operator's 2026-12-16 ruling (iOS takes the first value; owed
//! `release-readiness/t10/02`), and [`RequestError::MintRefusesGrant`] is a
//! grant the signing rules refuse after every iOS check passed.

use std::fmt;

use crate::json::MalformedKind;
use crate::request::SUPPORTED_VERSION;

/// One import refusal. `Display` is the text the approver reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    /// The bytes are not JSON, or a value is missing or of the wrong type.
    /// `path` (e.g. `existing[2].endpoint_id`) is for diagnostics; the text
    /// is Foundation's and does not name it.
    Malformed {
        /// Foundation's class of the failure.
        kind: MalformedKind,
        /// Where it happened.
        path: String,
    },
    /// One object names `key` twice.
    RepeatedKey(String),
    /// The request has no `version`.
    Unversioned,
    /// `version` is not 5.
    UnsupportedVersion(i64),
    /// No `ceremony_id`, or an empty one.
    MissingCeremonyId,
    /// No `installed_epoch`.
    MissingInstalledEpoch,
    /// No `existing` key.
    MissingExisting,
    /// No `new` key.
    MissingNew,
    /// Both member arrays are empty.
    Empty,
    /// An `existing` uuid is not a canonical device UUID.
    NonCanonicalExistingUuid(String),
    /// An `existing` uuid repeats.
    DuplicateUuid(String),
    /// A `new` entry carries a `uuid` key; the label is its proposed petname
    /// or `unnamed`.
    NewCarriesUuid(String),
    /// `(label, reason)`: a proposed petname fails the bound.
    BadPetname(String, String),
    /// A member's `endpoint_id` is not 32 bytes of hex.
    BadEndpointId(String),
    /// A member repeats another's `endpoint_id`.
    DuplicateEndpointId(String),
    /// A member's `capability_pubkey` is not 32 bytes of hex.
    BadCapabilityKey(String),
    /// A member's capability key equals its endpoint id.
    CapabilityEqualsEndpoint(String),
    /// A member repeats another's capability key.
    DuplicateCapabilityKey(String),
    /// No `relays` key.
    MissingRelays,
    /// `(position, reason)`: the 1-based entry and mint's own refusal.
    BadRelayEntry(usize, String),
    /// No `grants` key.
    MissingGrants,
    /// The grants block has no `op`.
    MissingGrantOp,
    /// An `op` other than `none` / `replace`.
    UnknownGrantOp(String),
    /// `(where)`: a `seq` key.
    GrantSeqSmuggled(String),
    /// `(where)`: an `issued_at` / `issued_at_unix` key.
    GrantIssuedAtSmuggled(String),
    /// `(where)`: a `scope_device_uuid` key.
    GrantScopeSmuggled(String),
    /// `(where, key)`: any other unknown key inside the grant block.
    GrantsUnknownField(String, String),
    /// `(where, key)`: a required grant-block field is absent.
    GrantsMissingField(String, String),
    /// `(id, reason)`: a non-canonical grant id.
    BadGrantId(String, String),
    /// A grant id repeats.
    DuplicateGrantId(String),
    /// `(grant, class)`: an unknown class.
    UnknownGrantClass(String, String),
    /// The grant names `privileged-command`.
    GrantClassHasNoCodec(String),
    /// `(grant, value)`: a non-canonical `subject_user`.
    NonCanonicalGrantSubject(String, String),
    /// `(grant, value)`: a non-canonical `seat_device_uuid`.
    NonCanonicalGrantSeat(String, String),
    /// `(grant, reason)`: an unacceptable validity window.
    BadGrantWindow(String, String),
    /// `use_count` is 0.
    ZeroGrantUseCount(String),
    /// `use_count` does not fit in 32 bits.
    UseCountBeyondBudgetRange(String),
    /// No `human_in_loop`.
    MissingHumanInLoop(String),
    /// `(grant, reason)`.
    MalformedBinding(String, String),
    /// `(grant, field)`: a required dimension names nothing.
    EmptyBindingDimension(String, String),
    /// `(grant, field)`: a set over the ceiling.
    BindingSetTooLarge(String, String),
    /// `(grant, field)`: a set not strictly ascending by bytes.
    UnsortedBindingSet(String, String),
    /// `(grant, field)`: an `any` bit beside members.
    AmbiguousWildcard(String, String),
    /// `(grant, value)`: a malformed OpenSSH fingerprint.
    BadFingerprint(String, String),
    /// `(grant, reason)`: an endpoint host fails the composition triple.
    BadEndpointHost(String, String),
    /// `(where, field)`: an integer above 2^53 − 1.
    IntegerNotJsonSafe(String, String),
    /// More than 1024 records.
    TooManyGrantRecords(usize),
    /// `refresh_interval_secs` is 0.
    ZeroRefreshInterval,
    /// A grant would put more than 256 rows on the screen.
    TooManyBindingRows(String),
    /// `(grant, reason)`: the signing rules (`proxenos-grants` /
    /// `proxenos-mesh-cert`) refuse a record every iOS check accepted.
    MintRefusesGrant(String, String),
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let v = SUPPORTED_VERSION;
        match self {
            Self::Malformed { kind, .. } => match kind {
                MalformedKind::Missing => {
                    write!(f, "The data couldn’t be read because it is missing.")
                }
                MalformedKind::Format => write!(
                    f,
                    "The data couldn’t be read because it isn’t in the correct format."
                ),
            },
            Self::RepeatedKey(key) => write!(
                f,
                "The request names the key “{key}” twice in one object — every key \
                 must appear once, so every reader sees the same value."
            ),
            Self::Unversioned => write!(
                f,
                "The request carries no version — refusing to guess its format."
            ),
            Self::UnsupportedVersion(version) => write!(
                f,
                "Unknown request version {version} (this app understands version {v}; \
                 versions 1–4 are refused — regenerate the request with a current composer)."
            ),
            Self::MissingCeremonyId => write!(
                f,
                "The request carries no ceremony_id — every ceremony needs a fresh one."
            ),
            Self::MissingInstalledEpoch => write!(
                f,
                "The request carries no installed_epoch — version {v} requires the fleet's \
                 installed epoch (the anti-rollback floor); the composer is stale."
            ),
            Self::MissingExisting => write!(
                f,
                "The request carries no existing key — version {v} requires it (an EMPTY \
                 list is legitimate; a missing key is a stale composer)."
            ),
            Self::MissingNew => write!(
                f,
                "The request carries no new key — version {v} requires it (an EMPTY list \
                 is legitimate; a missing key is a stale composer)."
            ),
            Self::Empty => write!(f, "The request contains no members."),
            Self::NonCanonicalExistingUuid(uuid) => write!(
                f,
                "Existing member “{uuid}” is not a canonical device UUID (36 bytes, \
                 lowercase hex, 8-4-4-4-12) — an existing entry must name an enrolled \
                 identity exactly."
            ),
            Self::DuplicateUuid(uuid) => {
                write!(f, "Existing member “{uuid}” appears more than once.")
            }
            Self::NewCarriesUuid(label) => write!(
                f,
                "New member “{label}” carries a uuid — a new member cannot select its own \
                 identity; this phone allocates it at approval. The composer is broken or \
                 hostile."
            ),
            Self::BadPetname(label, reason) => write!(
                f,
                "New member “{label}” has an unacceptable proposed petname ({reason})."
            ),
            Self::BadEndpointId(label) => write!(
                f,
                "Member “{label}” has a malformed endpoint_id (expected 32 bytes of hex)."
            ),
            Self::DuplicateEndpointId(label) => {
                write!(f, "Member “{label}” repeats another member's endpoint_id.")
            }
            Self::BadCapabilityKey(label) => write!(
                f,
                "Member “{label}” has a malformed capability_pubkey (expected 32 bytes of \
                 hex)."
            ),
            Self::CapabilityEqualsEndpoint(label) => write!(
                f,
                "Member “{label}” reuses its endpoint_id as its capability_pubkey — the key \
                 slots must stay distinct."
            ),
            Self::DuplicateCapabilityKey(label) => write!(
                f,
                "Member “{label}” repeats another member's capability_pubkey."
            ),
            Self::MissingRelays => write!(
                f,
                "The request carries no relays key — version {v} requires it (an EMPTY \
                 list is the explicit LAN-only posture; a missing key is a stale composer)."
            ),
            Self::BadRelayEntry(position, reason) => {
                write!(f, "Relay entry {position} is refused: {reason}.")
            }
            Self::MissingGrants => write!(
                f,
                "The request carries no grants key — version {v} requires it (a ceremony \
                 that leaves the grant plane untouched STATES {{\"op\":\"none\"}}; a \
                 missing key is a stale composer)."
            ),
            Self::MissingGrantOp => write!(
                f,
                "The grants block carries no op — the discriminant is required and closed, \
                 never null, never absence-as-meaning."
            ),
            Self::UnknownGrantOp(op) => write!(
                f,
                "Unknown grants op “{op}” — this app understands “none” and “replace” only."
            ),
            Self::GrantSeqSmuggled(context) => write!(
                f,
                "{context} carries “seq” — the SIGNER owns the sequence (this phone signs \
                 its own lastSignedSeq + 1); a composer carrying one is broken or hostile."
            ),
            Self::GrantIssuedAtSmuggled(context) => write!(
                f,
                "{context} carries an issued-at field — this phone stamps its own clock; a \
                 composer carrying one is broken or hostile."
            ),
            Self::GrantScopeSmuggled(context) => write!(
                f,
                "{context} carries “scope_device_uuid” — one set per fleet is the composed \
                 default; a scoped set cannot be composed through this rail."
            ),
            Self::GrantsUnknownField(context, key) => write!(
                f,
                "{context} carries an unknown field “{key}” — a field the approval screen \
                 never shows must not ride into a signature."
            ),
            Self::GrantsMissingField(context, key) => {
                write!(f, "{context} carries no “{key}” — the field is required.")
            }
            Self::BadGrantId(id, reason) => write!(
                f,
                "Grant id “{id}” is not canonical ({reason}) — ids are the ledger key and \
                 the revocation reference."
            ),
            Self::DuplicateGrantId(id) => write!(
                f,
                "Grant id “{id}” appears more than once — ids are the ledger key, so a \
                 duplicate refuses the whole import."
            ),
            Self::UnknownGrantClass(grant, class) => {
                write!(f, "Grant “{grant}” names unknown class “{class}”.")
            }
            Self::GrantClassHasNoCodec(grant) => write!(
                f,
                "Grant “{grant}” names class “privileged-command”, which has no binding \
                 codec — nothing to render means nothing a human can approve."
            ),
            Self::NonCanonicalGrantSubject(grant, value) => write!(
                f,
                "Grant “{grant}” subject_user “{value}” is not a canonical UUID."
            ),
            Self::NonCanonicalGrantSeat(grant, value) => write!(
                f,
                "Grant “{grant}” seat_device_uuid “{value}” is not a canonical UUID."
            ),
            Self::BadGrantWindow(grant, reason) => write!(
                f,
                "Grant “{grant}” has an unacceptable validity window: {reason}."
            ),
            Self::ZeroGrantUseCount(grant) => write!(
                f,
                "Grant “{grant}” has use_count 0 — a zero-use grant authorizes nothing; \
                 omit the field for unbounded."
            ),
            Self::UseCountBeyondBudgetRange(grant) => write!(
                f,
                "Grant “{grant}” has a use_count beyond the 32-bit budget range."
            ),
            Self::MissingHumanInLoop(grant) => write!(
                f,
                "Grant “{grant}” carries no human_in_loop — the mark is required and never \
                 defaulted (an absent mark reading as auto-allow would be the fail-open \
                 direction)."
            ),
            Self::MalformedBinding(grant, reason) => {
                write!(f, "Grant “{grant}” has a malformed binding: {reason}.")
            }
            Self::EmptyBindingDimension(grant, field) => write!(
                f,
                "Grant “{grant}” binding dimension “{field}” names nothing — wildcards are \
                 affirmative bits, so an empty required dimension authorizes nothing (a \
                 puzzle grant, refused at the source)."
            ),
            Self::BindingSetTooLarge(grant, field) => write!(
                f,
                "Grant “{grant}” binding set “{field}” exceeds the ceiling — a set nobody \
                 can read is a set nobody approved."
            ),
            Self::UnsortedBindingSet(grant, field) => write!(
                f,
                "Grant “{grant}” binding set “{field}” is not sorted strictly ascending — \
                 this phone refuses rather than sorts, so the rows the approver reads are \
                 byte-identical to what the crate signs."
            ),
            Self::AmbiguousWildcard(grant, field) => write!(
                f,
                "Grant “{grant}” sets the “any” bit on “{field}” while also naming members \
                 — the members would read as a limit while authorizing everything."
            ),
            Self::BadFingerprint(grant, value) => write!(
                f,
                "Grant “{grant}” carries a malformed key fingerprint “{}…” — expected \
                 SHA256: plus 43 unpadded base64 characters.",
                crate::text::prefix(value, 24)
            ),
            Self::BadEndpointHost(grant, reason) => write!(
                f,
                "Grant “{grant}” endpoint_host fails the composition triple: {reason}. A \
                 one-character disagreement with the seat's derivation is a silent, total \
                 hosted-inference outage."
            ),
            Self::IntegerNotJsonSafe(context, field) => write!(
                f,
                "{context} field “{field}” exceeds 2^53−1 — not exactly representable in a \
                 JSON number, so two readers could disagree."
            ),
            Self::TooManyGrantRecords(count) => write!(
                f,
                "The grants block carries {count} records — over the 1024-record set \
                 ceiling."
            ),
            Self::ZeroRefreshInterval => write!(
                f,
                "refresh_interval_secs is 0 — a zero cadence declares every set stale at \
                 birth; omit the field for no declared cadence."
            ),
            Self::TooManyBindingRows(grant) => write!(
                f,
                "Grant “{grant}” would put more than 256 rows on the approval screen — a \
                 grant nobody can finish reading is a grant nobody approved."
            ),
            Self::MintRefusesGrant(grant, reason) => write!(
                f,
                "Grant “{grant}” is refused by the signing rules ({reason}) — this phone \
                 shows only what it can sign."
            ),
        }
    }
}

impl std::error::Error for RequestError {}
