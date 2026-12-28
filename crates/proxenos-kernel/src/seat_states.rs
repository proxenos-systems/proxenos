// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What the other seats of the mesh have (`future/0102`): each member's last answer
//! in a keryx exchange, and how the last try with it ended. Memory only. The daemon
//! fills it; tag 99 reads it.
//!
//! The word for a member's list or set is worked out when somebody asks, against what
//! decides on this seat then: after an install here a member that has not answered
//! again reads `older` at once.
//!
//! A member's own text never gets in here: every reason is a fixed word of this build.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use proxenos_mesh_cert::AuthorizedSet;
use proxenos_proto::ipc as proto;

use crate::{EnforcePosture, GrantPlane};

/// A seat's endpoint id.
pub type SeatId = [u8; 32];

/// The reason when a seat has no capability key: the word a peer gives for it.
pub const NO_CAPABILITY_KEY: &str = "issuer_has_no_capability_key";
/// The reason when a seat is not in the member list: the word a peer gives for it.
pub const NOT_IN_THE_LIST: &str = "unknown_issuer";

/// How a member says that its list or set stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It decides there.
    InForce,
    /// It is there and refuses everything.
    Stale,
    /// It decides there and a restart may lose it.
    NotSaved,
    /// Refused there; `None` is a reason this build does not know.
    Refused(Option<&'static str>),
    /// Not judged there yet.
    Waiting,
    /// A word this build does not know.
    Unknown,
}

/// A list or a set, as the member that has it describes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// How it stands there.
    pub standing: Standing,
    /// Its number; a list's is its epoch.
    pub seq: u64,
    /// SHA-256 of its signed payload.
    pub payload_sha256: [u8; 32],
}

/// What a member said that it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// SHA-256 of its mesh root's public key.
    pub root_sha256: [u8; 32],
    /// Its member list.
    pub list: Option<Held>,
    /// Its grant set.
    pub set: Option<Held>,
    /// What it enforces; `None` = not said, or a word this build does not know.
    pub posture: Option<EnforcePosture>,
    /// Whether it serves mesh SSH.
    pub serves_ssh: Option<bool>,
    /// Whether it signs for other seats.
    pub serves_ssh_agent: Option<bool>,
    /// Whether it gives its list and its set to others.
    pub serves_signed_state: Option<bool>,
}

/// How an exchange with a member ended, whichever side dialed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Both proofs held and it said what it has.
    Answered(Answer),
    /// This seat refused its proof.
    ProofRefused(&'static str),
    /// It refused this seat's proof; `None` is a reason this build does not know.
    OwnProofRefused(Option<&'static str>),
    /// It does not offer the protocol. Not proven: somebody on the way can forge that.
    NotOffered,
    /// Anything else.
    Failed,
}

/// How the last try ended, without its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    Answered,
    ProofRefused,
    OwnProofRefused(Option<&'static str>),
    NotOffered,
    Failed,
}

#[derive(Debug)]
struct Row {
    /// The capability key in the member's certificate: an answer counts for the key
    /// that proved it.
    key: Vec<u8>,
    answer: Option<(Answer, u64)>,
    /// How many answers came, so that the asking task sees a new one.
    answers: u64,
    /// Why this seat refused its proof. It stays until the member answers after a proof
    /// that held: another end of a try in between proves nothing about its key.
    refused: Option<&'static str>,
    /// It did not offer the protocol, so it may run an older build with other files by now.
    /// It stays until the member answers: a try that fails after it says nothing new.
    not_offered: bool,
    last: Option<Last>,
    connected: bool,
}

impl Row {
    fn new(key: &[u8]) -> Self {
        Self {
            key: key.to_vec(),
            answer: None,
            answers: 0,
            refused: None,
            not_offered: false,
            last: None,
            connected: false,
        }
    }

    /// The member's connection has ended, and proxd there may have. What only its memory
    /// held may be gone, also when it is connected again: only a new answer says so.
    fn forget_what_was_not_saved(&mut self) {
        let Some((answer, _)) = &mut self.answer else {
            return;
        };
        for held in [&mut answer.list, &mut answer.set].into_iter().flatten() {
            if held.standing == Standing::NotSaved {
                held.standing = Standing::Unknown;
            }
        }
    }
}

#[derive(Default, Debug)]
struct Inner {
    rows: HashMap<SeatId, Row>,
    /// Why this seat can prove nothing, so that nobody is asked.
    own_fault: Option<&'static str>,
    /// This seat's own list, and its set, are too large to hand over.
    too_large: [bool; 2],
}

/// See the module's text.
#[derive(Default, Debug)]
pub struct SeatStates(Mutex<Inner>);

impl SeatStates {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// An exchange with `peer` ended, whose certificate has the capability key `key`.
    pub fn record(&self, peer: SeatId, key: &[u8], how: Outcome, now_unix: u64) {
        let mut inner = self.lock();
        let row = inner.rows.entry(peer).or_insert_with(|| Row::new(key));
        if row.key != key {
            *row = Row::new(key);
        }
        row.last = Some(match how {
            Outcome::Answered(answer) => {
                row.answer = Some((answer, now_unix));
                row.answers += 1;
                row.refused = None;
                row.not_offered = false;
                Last::Answered
            }
            Outcome::ProofRefused(reason) => {
                row.refused = Some(reason);
                Last::ProofRefused
            }
            Outcome::OwnProofRefused(reason) => Last::OwnProofRefused(reason),
            Outcome::NotOffered => {
                row.not_offered = true;
                Last::NotOffered
            }
            Outcome::Failed => Last::Failed,
        });
    }

    /// The members and who of them is connected, as the asking task sees them now. The
    /// rows of everybody else go, and those of a member with another key than before.
    /// `too_large`: whether this seat's own list, and its set, are too large to hand over.
    pub fn look(
        &self,
        members: &AuthorizedSet,
        connected: &HashSet<SeatId>,
        own_fault: Option<&'static str>,
        too_large: [bool; 2],
    ) {
        let mut inner = self.lock();
        inner.own_fault = own_fault;
        inner.too_large = too_large;
        inner
            .rows
            .retain(|peer, row| members.capability_pubkey_of(peer) == Some(row.key.as_slice()));
        for peer in members.member_ids() {
            let key = members.capability_pubkey_of(peer).unwrap_or_default();
            let row = inner.rows.entry(*peer).or_insert_with(|| Row::new(key));
            let is_connected = connected.contains(peer);
            if row.connected && !is_connected {
                row.forget_what_was_not_saved();
            }
            row.connected = is_connected;
        }
    }

    /// How many answers `peer` gave.
    pub fn answers(&self, peer: &SeatId) -> u64 {
        self.lock().rows.get(peer).map_or(0, |row| row.answers)
    }

    /// One entry for every member of the installed list but this seat, by device UUID.
    pub fn members(&self, plane: &GrantPlane) -> Vec<proto::MemberSignedStateProto> {
        let list = plane.membership();
        let own = Own {
            root: list.hashes().map(|hashes| hashes.root),
            list: list.hashes().map(|hashes| (list.epoch(), hashes.payload)),
            set: plane
                .installed()
                .map(|set| (set.seq(), set.payload_sha256())),
            too_large: [false; 2],
        };
        let inner = self.lock();
        let own = Own {
            too_large: inner.too_large,
            ..own
        };
        let mut members: Vec<_> = list
            .member_ids()
            .filter(|peer| **peer != plane.local_endpoint_id())
            .filter_map(|peer| {
                let key = list.capability_pubkey_of(peer)?;
                let row = inner.rows.get(peer).filter(|row| row.key == key);
                let uuid = list.device_uuid_of(peer)?;
                Some(entry(uuid, key.is_empty(), row, &own, inner.own_fault))
            })
            .collect();
        members.sort_by(|a, b| a.device_uuid.cmp(&b.device_uuid));
        members
    }
}

/// What decides on this seat: numbers and payload hashes.
struct Own {
    root: Option<[u8; 32]>,
    list: Option<(u64, [u8; 32])>,
    set: Option<(u64, [u8; 32])>,
    /// [`Inner::too_large`].
    too_large: [bool; 2],
}

fn entry(
    device_uuid: &str,
    keyless: bool,
    row: Option<&Row>,
    own: &Own,
    own_fault: Option<&'static str>,
) -> proto::MemberSignedStateProto {
    let last = row.and_then(|row| row.last);
    let connected = row.is_some_and(|row| row.connected);
    // Why the member's answer, if there is one, does not count.
    let refused = if keyless {
        Some(NO_CAPABILITY_KEY)
    } else {
        row.and_then(|row| row.refused)
    };
    let answer = row
        .filter(|row| !row.not_offered)
        .and_then(|row| row.answer.as_ref())
        .filter(|_| refused.is_none())
        .map(|(answer, _)| answer);
    let word =
        |held: fn(&Answer) -> Option<Held>, own_has: Option<(u64, [u8; 32])>, too_large: bool| {
            if let Some(reason) = refused {
                return Some(state("proof_refused", None, reason));
            }
            let Some(answer) = answer else {
                // The reason here is why this seat's own proof was refused.
                let reason = match last {
                    Some(Last::OwnProofRefused(reason)) => reason,
                    _ => own_fault,
                };
                return Some(state("not_confirmed", None, reason.unwrap_or_default()));
            };
            if Some(answer.root_sha256) != own.root {
                return Some(state("other_root", None, ""));
            }
            let mut state = compare(held(answer), own_has, connected);
            // The two words that a hand-over would end.
            if let Some(state) = &mut state
                && too_large
                && matches!(state.state.as_str(), "older" | "none")
            {
                state.state = "too_large".to_owned();
            }
            state
        };
    proto::MemberSignedStateProto {
        device_uuid: device_uuid.to_owned(),
        connected,
        last_exchange_at_unix: row
            .and_then(|row| row.answer.as_ref())
            .map(|(_, at_unix)| *at_unix),
        serves_signed_state: answer.and_then(|answer| answer.serves_signed_state),
        older_build_suspected: connected && last == Some(Last::NotOffered),
        posture: answer
            .and_then(|answer| answer.posture)
            .map(|posture| posture.as_str().to_owned())
            .unwrap_or_default(),
        serves_ssh: answer.and_then(|answer| answer.serves_ssh),
        serves_ssh_agent: answer.and_then(|answer| answer.serves_ssh_agent),
        list: word(|answer| answer.list, own.list, own.too_large[0]),
        set: word(|answer| answer.set, own.set, own.too_large[1]),
    }
}

/// What the member has against what this seat has; `None` when neither has one.
fn compare(
    theirs: Option<Held>,
    own: Option<(u64, [u8; 32])>,
    connected: bool,
) -> Option<proto::SignedArtifactStateProto> {
    let Some(theirs) = theirs else {
        return own.map(|_| state("none", None, ""));
    };
    let seq = Some(theirs.seq);
    let same = match theirs.standing {
        Standing::Refused(reason) => {
            return Some(state("refused", seq, reason.unwrap_or_default()));
        }
        Standing::Waiting => return Some(state("waiting", seq, "")),
        Standing::Unknown => return Some(state("not_confirmed", None, "")),
        // What only its memory holds is not known to be there any more.
        Standing::NotSaved if !connected => return Some(state("not_confirmed", seq, "")),
        Standing::InForce => "in_force",
        Standing::Stale => "stale",
        Standing::NotSaved => "not_saved",
    };
    // A newer one that is not saved can be an older one after the next start there.
    let newer = if same == "not_saved" { same } else { "newer" };
    let word = match own {
        None => newer,
        Some((own, _)) if theirs.seq > own => newer,
        Some((own, _)) if theirs.seq < own => "older",
        Some((_, hash)) if theirs.payload_sha256 != hash => "conflict",
        Some(_) => same,
    };
    Some(state(word, seq, ""))
}

fn state(word: &str, seq: Option<u64>, reason: &str) -> proto::SignedArtifactStateProto {
    proto::SignedArtifactStateProto {
        state: word.to_owned(),
        seq,
        reason: reason.to_owned(),
    }
}
