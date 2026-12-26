// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The engine's pure part: the refusals an import can already see, and the
//! recovery rebuild (the iOS app's `CeremonyEngine.swift`).
//!
//! `preflight` lists, as text, the refusals signing will enforce, in the
//! order iOS's `preflight` lists them, so the approval screen shows them at
//! import. That is not signing's order: iOS's `sign` checks the grant-seq
//! floor before the `existing` members. Signing itself (allocation, the
//! signing batch, the store) is session S4's; every `CeremonyError` text is
//! here now so one table holds the engine's words.

use std::collections::BTreeSet;
use std::fmt;

use crate::baseline::{Baseline, BaselineAnchor, GrantPlaneBaseline, Tombstone};
use crate::digest::canonical_digest;
use crate::request::{CeremonyRequest, Grants};

/// The validity a member cert is minted with: 90 days.
pub const DEFAULT_VALIDITY_SECONDS: u64 = 90 * 24 * 3600;

/// A signing refusal. `Display` is the text the approver reads, iOS's
/// `CeremonyError.errorDescription` verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CeremonyError {
    /// No baseline and no confirmed epoch.
    BaselineMissing,
    /// The request was signed before, as this epoch (0: lost in recovery).
    AlreadySigned {
        /// The epoch it signed as.
        epoch: u64,
    },
    /// `existing` members with no baseline to check them against.
    ExistingMembersWithoutBaseline,
    /// This phone's next epoch is not ahead of the fleet's.
    EpochBehindFleet {
        /// The epoch this phone would sign.
        signing: u64,
        /// The fleet's installed epoch.
        installed: u64,
    },
    /// An `existing` uuid is not a current member.
    ExistingNotInBaseline(String),
    /// An `existing` uuid is retired.
    IdentityTombstoned(String),
    /// The request drops a capability key the record holds (named by its
    /// local name, else its uuid).
    CapabilityKeyRemoved(String),
    /// Allocations or petnames do not match the new members.
    AllocationMismatch {
        /// New members.
        expected: usize,
        /// Supplied.
        got: usize,
    },
    /// An allocated uuid is not canonical.
    AllocatedNotCanonical(String),
    /// Records exist but the restore witness is absent and the fleet's
    /// counters were not confirmed.
    RestoreUnreconciled,
    /// Total loss and no confirmed grant seq.
    GrantSeqConfirmationMissing,
    /// This phone's next grant seq is not ahead of the fleet's.
    GrantSeqBehindFleet {
        /// The seq this phone would sign.
        signing: u64,
        /// The fleet's installed seq.
        installed: u64,
    },
    /// A record's seat is not an `existing` member of this ceremony.
    GrantSeatNotInCeremony {
        /// The grant.
        grant_id: String,
        /// Its seat.
        uuid: String,
    },
    /// A record's seat is retired.
    GrantSeatTombstoned {
        /// The grant.
        grant_id: String,
        /// Its seat.
        uuid: String,
    },
    /// A record's seat is removed by this ceremony.
    GrantSeatLeavingFleet {
        /// The grant.
        grant_id: String,
        /// Its seat.
        uuid: String,
    },
    /// An empty set revokes this many standing grants, unacknowledged.
    RevokeAllUnacknowledged {
        /// Standing grants revoked.
        revoking: usize,
    },
    /// An empty set against a rebuilt inventory, unacknowledged.
    RevokeAllUnacknowledgedUnknownInventory,
    /// The phone's records are no longer the ones the review was made from.
    RecordsChangedSinceReview,
    /// No record: the phone holds files of the epoch that the entered
    /// last-signed epoch would sign, or of a later one, and this root signed
    /// them or they do not say which root did.
    EnteredEpochTooLow {
        /// The epoch of the files.
        epoch: u64,
    },
    /// The phone holds files of an epoch its record has not signed, and this
    /// root signed them or they do not say which root did.
    RecordOlderThanFiles {
        /// The epoch of the files.
        epoch: u64,
    },
    /// No root key is stored; a signing never makes one.
    NoStoredRoot,
}

impl fmt::Display for CeremonyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BaselineMissing => write!(
                f,
                "This phone has no record of what it last signed. Confirm the last-signed \
                 epoch manually — the app never guesses."
            ),
            // Epoch 0 is unreachable by a real ceremony: the recovery
            // rebuild's sentinel for an entry whose epoch the anchor lost.
            Self::AlreadySigned { epoch: 0 } => write!(
                f,
                "This exact request was already signed in a prior ceremony — the exact epoch \
                 was lost when this phone's records were rebuilt in recovery — and replaying it \
                 is refused. Compose a fresh request for a new ceremony."
            ),
            Self::AlreadySigned { epoch } => write!(
                f,
                "This exact request was already signed as epoch {epoch} — replaying it is \
                 refused. Compose a fresh request for a new ceremony."
            ),
            Self::ExistingMembersWithoutBaseline => write!(
                f,
                "The request carries existing members but this phone has no baseline to \
                 validate them against. There is no trust-the-composer recovery: only an \
                 identity reset can sign (every member new — new identities, every grant \
                 re-issued). Do not restore this phone from a backup: the root key may not \
                 survive that."
            ),
            Self::EpochBehindFleet { signing, installed } => write!(
                f,
                "Nothing was signed. The mesh's installed epoch was given as {installed}, but \
                 this phone would sign epoch {signing} next. The number may be wrong, or the \
                 request may be meant for another mesh. If you entered a number on this screen \
                 yourself, check that one first. Compare it with the Fleet pane of a machine you \
                 trust in this phone's mesh. If that shows a lower number, ask for a new request. \
                 If it shows {installed} or a higher number, this phone's records are older than \
                 the mesh: keep the phone as it is and get help first. Do not restore it from a \
                 backup: the root key may not survive that."
            ),
            Self::ExistingNotInBaseline(uuid) => write!(
                f,
                "Existing member {uuid} is not in this phone's baseline — an existing entry \
                 must name a CURRENT member. A machine that left the fleet re-enrolls as new (a \
                 fresh identity), never by re-presenting an old one."
            ),
            Self::IdentityTombstoned(uuid) => write!(
                f,
                "Identity {uuid} is RETIRED (tombstoned) — presenting it again is exactly the \
                 identity-reuse this design exists to refuse. A returning machine enrolls as \
                 new."
            ),
            Self::CapabilityKeyRemoved(member) => write!(
                f,
                "Refused: this request would remove {member}'s capability key. This phone's \
                 record has a key for it, and the request has none."
            ),
            Self::AllocationMismatch { expected, got } => write!(
                f,
                "Internal mismatch: {expected} new member(s) but {got} allocation(s)/petname(s) \
                 supplied."
            ),
            Self::AllocatedNotCanonical(uuid) => write!(
                f,
                "An allocated identity ({uuid}) is not canonical — allocator bug; refusing."
            ),
            Self::RestoreUnreconciled => write!(
                f,
                "Signing refused: this phone was likely restored from a backup (or its \
                 passcode was removed), so its records may be stale. Enter the fleet's \
                 installed epoch and grant-set sequence, read from a seat you trust (its Fleet \
                 and Grants panes). The app never guesses."
            ),
            Self::GrantSeqConfirmationMissing => write!(
                f,
                "This phone has no record of the last grant-set sequence it signed. Read that \
                 sequence from independent records (0 only if no set has ever been signed) and \
                 enter it with the last-signed epoch — the app never guesses or resets a \
                 signer-owned counter."
            ),
            Self::GrantSeqBehindFleet { signing, installed } => write!(
                f,
                "Nothing was signed. The mesh's installed grant-set sequence was given as \
                 {installed}, but this phone would sign grant set {signing} next. The number may \
                 be wrong, or the request may be meant for another mesh. If you entered a number \
                 on this screen yourself, check that one first. Compare it with the Grants pane \
                 of a machine you trust in this phone's mesh. If that shows a lower number, ask \
                 for a new request. If it shows {installed} or a higher number, this phone's \
                 records are older than the mesh: keep the phone as it is and get help first. Do \
                 not restore it from a backup: the root key may not survive that."
            ),
            Self::GrantSeatNotInCeremony { grant_id, uuid } => write!(
                f,
                "Grant {grant_id} names seat {uuid}, which is not part of this ceremony's \
                 membership — a grant can only bind a seat this ceremony signs as an existing \
                 member."
            ),
            Self::GrantSeatTombstoned { grant_id, uuid } => write!(
                f,
                "Grant {grant_id} names seat {uuid}, which is RETIRED (tombstoned) — a retired \
                 identity cannot hold a grant. A returning machine enrolls as new and gets its \
                 grants under its fresh identity."
            ),
            Self::GrantSeatLeavingFleet { grant_id, uuid } => write!(
                f,
                "Grant {grant_id} names seat {uuid}, which this ceremony REMOVES from the \
                 fleet — a grant cannot bind a seat that is leaving. Drop the grant, or keep the \
                 seat."
            ),
            Self::RevokeAllUnacknowledged { revoking } => write!(
                f,
                "This request revokes EVERY standing grant ({revoking} currently authorized) — \
                 an empty record list is fleet-wide revocation by omission. Confirm the \
                 revoke-everything acknowledgment to proceed; nothing was signed."
            ),
            Self::RevokeAllUnacknowledgedUnknownInventory => write!(
                f,
                "This request revokes EVERY standing grant, but this phone's rebuilt record \
                 cannot show how many are currently authorized — an empty record list is still \
                 fleet-wide revocation by omission. Confirm the revoke-everything \
                 acknowledgment to proceed; nothing was signed."
            ),
            Self::RecordsChangedSinceReview => write!(
                f,
                "Nothing was signed. This phone's records have changed since you opened this \
                 request, for example by a signing in another window. Import the request again \
                 and review it as it is now."
            ),
            Self::EnteredEpochTooLow { epoch } => write!(
                f,
                "Nothing was signed. This phone already holds signed files for epoch {epoch}, \
                 so the last-signed epoch you entered is too low. Enter the last epoch that this \
                 root signed: {epoch} or higher."
            ),
            Self::RecordOlderThanFiles { epoch } => write!(
                f,
                "Nothing was signed. This phone already holds signed files for epoch {epoch}, \
                 but its record of what it signed is older than that. The app cannot put this \
                 right. Keep the phone as it is and get help first. Do not restore it from a \
                 backup: the root key may not survive that."
            ),
            Self::NoStoredRoot => write!(
                f,
                "Nothing was signed, and no root was made: this phone's root key was not found. \
                 Close the app and open it again. If it then offers to create a root, do not: \
                 the mesh does not know a new root. Keep the phone as it is and get help first."
            ),
        }
    }
}

impl std::error::Error for CeremonyError {}

/// The refusals signing will enforce that an import can already see, as
/// text, in iOS `preflight`'s order. `recovering` marks an anchor-seeded rebuild
/// standing in for a lost record: `existing` members then refuse with the
/// loss-path text and the per-member checks are skipped.
pub fn preflight(
    request: &CeremonyRequest,
    baseline: Option<&Baseline>,
    recovering: bool,
) -> Vec<String> {
    let mut refusals = Vec::new();
    let Some(baseline) = baseline else {
        if !request.existing.is_empty() {
            refusals.push(CeremonyError::ExistingMembersWithoutBaseline.to_string());
        }
        refusals.extend(grant_refusals(request, None));
        return refusals;
    };
    if recovering && !request.existing.is_empty() {
        refusals.push(CeremonyError::ExistingMembersWithoutBaseline.to_string());
    }
    if let Some(epoch) = baseline
        .signed_request_digests
        .get(&canonical_digest(request))
    {
        refusals.push(CeremonyError::AlreadySigned { epoch: *epoch }.to_string());
    }
    let signing = baseline.last_signed_epoch + 1;
    if signing <= request.installed_epoch {
        refusals.push(
            CeremonyError::EpochBehindFleet {
                signing,
                installed: request.installed_epoch,
            }
            .to_string(),
        );
    }
    if !recovering {
        let tombstoned = tombstoned(baseline);
        for member in &request.existing {
            let record = baseline.members.iter().find(|m| m.name == member.uuid);
            if tombstoned.contains(member.uuid.as_str()) {
                refusals.push(CeremonyError::IdentityTombstoned(member.uuid.clone()).to_string());
            } else if record.is_none() {
                refusals
                    .push(CeremonyError::ExistingNotInBaseline(member.uuid.clone()).to_string());
            } else if member.capability_pubkey_hex.is_none()
                && record.is_some_and(|m| m.capability_pubkey_hex.is_some())
            {
                // A key the record holds, dropped by the request: refused,
                // never signed as unchanged. Named by the local name.
                let petname = baseline
                    .petnames
                    .as_ref()
                    .and_then(|names| names.get(&member.uuid))
                    .map(|name| name.trim())
                    .unwrap_or_default();
                let name = if petname.is_empty() {
                    member.uuid.clone()
                } else {
                    petname.to_owned()
                };
                refusals.push(CeremonyError::CapabilityKeyRemoved(name).to_string());
            }
        }
    }
    refusals.extend(grant_refusals(request, Some(baseline)));
    refusals
}

fn tombstoned(baseline: &Baseline) -> BTreeSet<&str> {
    baseline
        .tombstones
        .iter()
        .flatten()
        .map(|tombstone| tombstone.uuid.as_str())
        .collect()
}

/// The grant-plane refusals signing will enforce: the seq floor against
/// the request's `installed_seq`, and each record's seat. The
/// revoke-everything acknowledgment is a screen toggle, not listed here.
fn grant_refusals(request: &CeremonyRequest, baseline: Option<&Baseline>) -> Vec<String> {
    let Grants::Replace(replace) = &request.grants else {
        return Vec::new();
    };
    let mut refusals = Vec::new();
    let grant_signing = baseline
        .and_then(|b| b.grants.as_ref())
        .map_or(0, |grants| grants.last_signed_seq)
        + 1;
    if grant_signing <= replace.installed_seq {
        refusals.push(
            CeremonyError::GrantSeqBehindFleet {
                signing: grant_signing,
                installed: replace.installed_seq,
            }
            .to_string(),
        );
    }
    let existing: BTreeSet<&str> = request.existing.iter().map(|m| m.uuid.as_str()).collect();
    let members: BTreeSet<&str> = baseline
        .map(|b| b.members.iter().map(|m| m.name.as_str()).collect())
        .unwrap_or_default();
    let tombstoned = baseline.map(tombstoned).unwrap_or_default();
    for record in &replace.records {
        let seat = record.seat_device_uuid.as_str();
        let (grant_id, uuid) = (record.grant_id.clone(), seat.to_owned());
        if tombstoned.contains(seat) {
            refusals.push(CeremonyError::GrantSeatTombstoned { grant_id, uuid }.to_string());
        } else if existing.contains(seat) {
            continue;
        } else if members.contains(seat) {
            refusals.push(CeremonyError::GrantSeatLeavingFleet { grant_id, uuid }.to_string());
        } else {
            refusals.push(CeremonyError::GrantSeatNotInCeremony { grant_id, uuid }.to_string());
        }
    }
    refusals
}

/// The rebuild for a lost or unreadable record beside a surviving anchor,
/// seeded from the anchor's monotonic quantities so it can never regress
/// against it; the human confirmations raise the counters, never lower
/// them. Membership is not recoverable (the anchor holds none). `None` with
/// no anchor and no confirmation.
pub fn recovery_baseline(
    anchor: Option<&BaselineAnchor>,
    confirmed_last_signed_epoch: Option<u64>,
    confirmed_last_signed_grant_seq: Option<u64>,
) -> Option<Baseline> {
    if anchor.is_none()
        && confirmed_last_signed_epoch.is_none()
        && confirmed_last_signed_grant_seq.is_none()
    {
        return None;
    }
    let empty = BaselineAnchor::empty();
    let seed = anchor.unwrap_or(&empty);
    let tombstones = (!seed.tombstone_uuids.is_empty()).then(|| {
        seed.tombstone_uuids
            .iter()
            .map(|uuid| Tombstone {
                uuid: uuid.clone(),
                last_petname: None,
            })
            .collect()
    });
    let grants = [seed.last_signed_grant_seq, confirmed_last_signed_grant_seq]
        .into_iter()
        .flatten()
        .max()
        .map(|seq| GrantPlaneBaseline {
            last_signed_seq: seq,
            records: Vec::new(),
            refresh_interval_secs: None,
            last_issued_at_unix: None,
            rebuilt_from_anchor_at_seq: Some(seq),
            revoked_ids: None,
        });
    Some(Baseline {
        last_signed_epoch: seed
            .last_signed_epoch
            .max(confirmed_last_signed_epoch.unwrap_or(0)),
        members: Vec::new(),
        signed_request_digests: seed
            .signed_request_digest_keys
            .iter()
            .map(|key| (key.clone(), 0))
            .collect(),
        relays: None,
        petnames: None,
        tombstones,
        grants,
        known_user_ids: None,
    })
}
