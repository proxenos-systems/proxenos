// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Who asks whom what it has (`future/0102`): one task that runs a keryx exchange with
//! each keyed member of the installed list when its time has come, and [`Asked`], where
//! every exchange ends, whichever side dialed it.
//!
//! **A peer's text goes nowhere.** [`outcome`] is the one place that reads an exchange's
//! error, and it hands on fixed words of this build only: the strings inside can hold the
//! peer's own bytes, a close reason for one.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use proxenos_ipc::MeshId;
use proxenos_kernel::seat_states::{
    Answer, Held, NO_CAPABILITY_KEY, NOT_IN_THE_LIST, Outcome, SeatStates, Standing,
};
use proxenos_kernel::{EnforcePosture, GrantPlane};
use proxenos_mesh::keryx::{self, Artifact, State};
use proxenos_mesh::{KeryxError, MeshCallError};
use proxenos_mesh_cert::{AuthorizedSet, GrantError};
use tokio::task::JoinSet;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::mesh::hex;
use crate::seat_warnings::Warnings;

/// How often the task looks at the list, at what this seat has and at who is connected.
/// All of it is in memory. An install here is asked about within this time.
const LOOK: Duration = Duration::from_secs(2);

/// How often it looks whom to warn about.
const WARN_LOOK: Duration = Duration::from_secs(60);

/// From an answer to the next question. The seat with the higher endpoint id waits
/// longer, so that normally one exchange serves both.
const AGAIN: Duration = Duration::from_secs(600);
const AGAIN_HIGHER_ID: Duration = Duration::from_secs(660);

/// The pause after a failed try, doubled each time up to [`AGAIN`], and the least time
/// between two tries with a member whose connection comes and goes.
const PAUSE: Duration = Duration::from_secs(30);

/// Tries under way at a time. Members that are not connected have their own count, so
/// that dials to machines that are off do not hold up the others.
const CONNECTED_AT_A_TIME: usize = 4;
const OTHERS_AT_A_TIME: usize = 2;

/// How long nobody is asked while this seat's set waits for a poll of the member list's
/// file ([`set_waits`]). The poll normally ends within milliseconds; one that cannot read
/// the file must not hold back a new list.
const LIST_POLL_WAIT: Duration = Duration::from_secs(10);

/// The longest wait after a file that a member handed over, before the others are asked.
const WAIT_MAX_MS: u64 = 5000;

/// One WARN for each reason that this seat's proof was refused for, in this time.
const OWN_REFUSAL_WARN_EVERY: Duration = Duration::from_secs(3600);

/// Where every exchange ends: the log, and what tag 99 shows.
pub(crate) struct Asked {
    states: Arc<SeatStates>,
    warned: Mutex<HashMap<&'static str, Instant>>,
    /// When a member is to be asked again: the two have different files, or it has one that
    /// it had not saved yet.
    again: Mutex<HashMap<MeshId, Instant>>,
    /// The list and the set in force here that a member had not saved when it was last
    /// asked again for that, by payload hash.
    not_saved: Mutex<HashMap<MeshId, [Option<[u8; 32]>; 2]>>,
    /// The payload hashes of the last list and the last set that members handed over.
    handed_over: Mutex<[Option<[u8; 32]>; 2]>,
}

impl Asked {
    pub(crate) fn new(states: Arc<SeatStates>) -> Self {
        Self {
            states,
            warned: Mutex::default(),
            again: Mutex::default(),
            not_saved: Mutex::default(),
            handed_over: Mutex::default(),
        }
    }

    /// Said before the gate judges it, so that a look which finds the file in force knows
    /// where it came from.
    pub(crate) fn list_handed_over(&self, payload_sha256: [u8; 32]) {
        self.handed_over()[0] = Some(payload_sha256);
    }

    /// The same for a set.
    pub(crate) fn set_handed_over(&self, payload_sha256: [u8; 32]) {
        self.handed_over()[1] = Some(payload_sha256);
    }

    pub(crate) fn handed_over(&self) -> MutexGuard<'_, [Option<[u8; 32]>; 2]> {
        self.handed_over
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// A difference with `peer` is left. An earlier time that is still to come stays.
    pub(crate) fn ask_again(&self, peer: MeshId, after: Duration) {
        let now = Instant::now();
        let mut again = self.again.lock().unwrap_or_else(PoisonError::into_inner);
        let at = again.entry(peer).or_insert(now + after);
        if *at <= now || *at > now + after {
            *at = now + after;
        }
    }

    /// The word of [`Self::ask_again`] for each member of `list`; the others' is
    /// forgotten.
    fn again(&self, list: &AuthorizedSet) -> HashMap<MeshId, Instant> {
        let mut not_saved = self
            .not_saved
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        not_saved.retain(|peer, _| list.contains(peer));
        drop(not_saved);
        let mut again = self.again.lock().unwrap_or_else(PoisonError::into_inner);
        again.retain(|peer, _| list.contains(peer));
        again.clone()
    }

    /// An exchange with `peer` ended, whose certificate had the capability key `key` then.
    /// If it has another one in the installed list, the outcome says nothing about the
    /// member any more, and must not take the place of an answer under the new key.
    pub(crate) fn ended(&self, plane: &GrantPlane, peer: MeshId, key: &[u8], how: Outcome) {
        let list = plane.membership();
        if list.capability_pubkey_of(&peer) != Some(key) {
            tracing::debug!(target: "mesh", peer = %hex(&peer), "a keryx exchange ended under a key that is no longer the member's");
            return;
        }
        let (word, reason) = match &how {
            Outcome::Answered(_) => ("answered", ""),
            Outcome::ProofRefused(reason) => ("proof_refused", *reason),
            Outcome::OwnProofRefused(reason) => {
                let reason = reason.unwrap_or("a reason this version does not know");
                self.warn_own_refusal(reason);
                ("own_proof_refused", reason)
            }
            Outcome::NotOffered => ("not_offered", ""),
            Outcome::Failed => ("failed", ""),
        };
        tracing::debug!(target: "mesh", peer = %hex(&peer), word, reason, "keryx exchange ended");
        if let Outcome::Answered(answer) = &how {
            let own = [
                list.hashes().map(|hashes| hashes.payload),
                plane.installed().map(|set| set.payload_sha256()),
            ];
            self.ask_again_if_not_saved(peer, answer, own);
        }
        self.states
            .record(peer, key, how, crate::grants::now_unix());
    }

    /// A new file is in force a moment before it is saved, and an answer from that moment
    /// would stand until the next one. Once for each file in force here (`own`), so that
    /// no word of the member's begins it anew.
    fn ask_again_if_not_saved(&self, peer: MeshId, answer: &Answer, own: [Option<[u8; 32]>; 2]) {
        let held = [answer.list, answer.set];
        let files = [0, 1].map(|n| {
            held[n]
                .filter(|held| held.standing == Standing::NotSaved)
                .map(|held| held.payload_sha256)
                .filter(|file| Some(*file) == own[n])
        });
        let mut not_saved = self
            .not_saved
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let before = not_saved.get(&peer).copied().unwrap_or_default();
        not_saved.insert(peer, [0, 1].map(|n| files[n].or(before[n])));
        drop(not_saved);
        let is_new = |n: usize| files[n].is_some() && before[n] != files[n];
        if !(0..2).any(is_new) {
            return;
        }
        self.ask_again(peer, PAUSE);
    }

    /// Bounded by the reason, not by the member: a wrong clock makes every member refuse,
    /// and one member can give two reasons in turn.
    fn warn_own_refusal(&self, reason: &'static str) {
        let now = Instant::now();
        let mut warned = self.warned.lock().unwrap_or_else(PoisonError::into_inner);
        let due = warned
            .get(reason)
            .is_none_or(|last| now.duration_since(*last) >= OWN_REFUSAL_WARN_EVERY);
        if due {
            warned.insert(reason, now);
            tracing::warn!(
                target: "mesh",
                reason,
                "another machine of the mesh refused this machine's proof, so neither can tell \
                 which member list and grant set the other has: check this machine's clock and \
                 its capability key"
            );
        }
    }
}

/// How an exchange that this seat dialed ended. Every variant by name, so that a new one
/// does not compile until somebody decides; no text of one goes on.
pub(crate) fn outcome(result: Result<State, KeryxError>) -> Outcome {
    match result {
        Ok(state) => answered(&state),
        Err(KeryxError::NotOffered) => Outcome::NotOffered,
        Err(KeryxError::Refused(reason)) => Outcome::OwnProofRefused(reason),
        Err(KeryxError::ProofRefused(reason)) => Outcome::ProofRefused(reason),
        Err(KeryxError::NotAdmitted) => Outcome::Failed,
        Err(KeryxError::Call(call)) => match call {
            MeshCallError::NoCapabilityKey { .. } => {
                Outcome::OwnProofRefused(Some(NO_CAPABILITY_KEY))
            }
            MeshCallError::SelfNotInSet => Outcome::OwnProofRefused(Some(NOT_IN_THE_LIST)),
            MeshCallError::UnknownPeer(_)
            | MeshCallError::Mint(_)
            | MeshCallError::Unreachable(_)
            | MeshCallError::Refused(_)
            | MeshCallError::Protocol(_)
            | MeshCallError::SupervisorStopped => Outcome::Failed,
        },
    }
}

/// A member's state as this build reads it. One that is not well formed is no answer.
pub(crate) fn answered(state: &State) -> Outcome {
    let read = || {
        Some(Answer {
            root_sha256: state.root_sha256.as_slice().try_into().ok()?,
            list: state.list.as_ref().map(held).transpose().ok()?,
            set: state.set.as_ref().map(held).transpose().ok()?,
            posture: match state.posture() {
                keryx::Posture::Unspecified => None,
                keryx::Posture::Off => Some(EnforcePosture::Off),
                keryx::Posture::Audit => Some(EnforcePosture::Audit),
                keryx::Posture::On => Some(EnforcePosture::On),
            },
            serves_ssh: state.serves_ssh,
            serves_ssh_agent: state.serves_ssh_agent,
            serves_signed_state: state.serves_signed_state,
        })
    };
    read().map_or(Outcome::Failed, Outcome::Answered)
}

/// The number or the hash is missing or of the wrong length.
struct NotWellFormed;

fn held(artifact: &Artifact) -> Result<Held, NotWellFormed> {
    Ok(Held {
        standing: match artifact.standing() {
            keryx::Standing::Unspecified => Standing::Unknown,
            keryx::Standing::InForce => Standing::InForce,
            keryx::Standing::Stale => Standing::Stale,
            keryx::Standing::NotSaved => Standing::NotSaved,
            keryx::Standing::Refused => {
                Standing::Refused(GrantError::known_reason(&artifact.reason))
            }
            keryx::Standing::Waiting => Standing::Waiting,
        },
        seq: artifact.seq.ok_or(NotWellFormed)?,
        payload_sha256: artifact
            .payload_sha256
            .as_slice()
            .try_into()
            .map_err(|_| NotWellFormed)?,
    })
}

/// What this seat has when it looks.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Own {
    /// What decides here, by hash: the member list and the grant set.
    files: [Option<[u8; 32]>; 2],
    /// A set from another seat can be judged now.
    takes_sets: bool,
    /// The set does not wait for a poll of the member list's file ([`set_waits`]).
    gives_set: bool,
}

/// A keyed member as one look finds it.
struct Member {
    peer: MeshId,
    connected: bool,
    /// [`SeatStates::answers`].
    answers: u64,
    /// [`Asked::ask_again`].
    again: Option<Instant>,
}

struct Ask {
    connected: bool,
    answers: u64,
    next: Instant,
    pause: Duration,
    /// When the last try began.
    began: Option<Instant>,
    /// The count that the running try is in: whether the member was connected.
    running: Option<bool>,
    /// This seat's own list or set changed during the running try.
    again: bool,
    /// It became connected and that has not moved `next` yet: a running try's end would
    /// overwrite it.
    woken: bool,
    /// The member's [`Member::again`] that has moved `next` already.
    again_seen: Option<Instant>,
}

/// Whose time has come. No clock, no network and no task of its own.
struct Due {
    this: MeshId,
    own: Option<Own>,
    /// After a file that a member handed over: the members are asked then, not at once.
    not_before: Option<Instant>,
    rows: HashMap<MeshId, Ask>,
}

impl Due {
    fn new(this: MeshId) -> Self {
        Self {
            this,
            own: None,
            not_before: None,
            rows: HashMap::new(),
        }
    }

    fn after_an_answer(&self, peer: &MeshId) -> Duration {
        if self.this < *peer {
            AGAIN
        } else {
            AGAIN_HIGHER_ID
        }
    }

    /// The members to ask now; each counts as under way until [`Self::ended`].
    /// `handed_over`: the last list and the last set that came from members. Everybody
    /// gets a new file at about the same time that way, so the seat waits for `wait`
    /// before it asks the others; a second such file does not begin another wait.
    fn look(
        &mut self,
        now: Instant,
        own: Own,
        members: &[Member],
        handed_over: [Option<[u8; 32]>; 2],
        wait: Duration,
    ) -> Vec<MeshId> {
        let before = self.own.replace(own);
        let changed = before != Some(own);
        if changed {
            let by_members = before.is_some_and(|before| {
                before.takes_sets == own.takes_sets
                    && before.gives_set == own.gives_set
                    && (0..2).all(|n| {
                        own.files[n] == before.files[n]
                            || own.files[n].is_some() && own.files[n] == handed_over[n]
                    })
            });
            let waiting = self.not_before.filter(|at| *at > now);
            self.not_before = by_members.then(|| waiting.unwrap_or(now + wait));
        }
        let soon = self.not_before.filter(|at| *at > now).unwrap_or(now);
        let listed: HashSet<_> = members.iter().map(|member| member.peer).collect();
        // A member that left keeps its place until its try has ended.
        self.rows
            .retain(|peer, ask| listed.contains(peer) || ask.running.is_some());
        for member in members {
            let after = self.after_an_answer(&member.peer);
            let ask = self.rows.entry(member.peer).or_insert(Ask {
                connected: member.connected,
                answers: member.answers,
                next: now,
                pause: Duration::ZERO,
                began: None,
                running: None,
                again: false,
                woken: false,
                again_seen: None,
            });
            // Fewer: the member got another key, under which it has not answered yet.
            if ask.answers < member.answers {
                ask.pause = Duration::ZERO;
                ask.next = now + after;
                ask.woken = false;
                // The difference is left all the same, and its time counts again. One that
                // is over does not: the member would be asked without end.
                if member.again.is_some_and(|at| at > now) {
                    ask.again_seen = None;
                }
            }
            ask.answers = member.answers;
            ask.woken |= member.connected && !ask.connected;
            if ask.woken && ask.running.is_none() {
                let earliest = ask.began.map_or(now, |began| (began + PAUSE).max(now));
                ask.next = ask.next.min(earliest);
                ask.woken = false;
            }
            // After the answers: the exchange that brought one may have said this too. Not
            // while a try runs, whose end would overwrite it.
            if ask.again_seen != member.again && ask.running.is_none() {
                ask.again_seen = member.again;
                ask.next = member.again.map_or(ask.next, |at| ask.next.min(at));
            }
            ask.connected = member.connected;
            if changed || (ask.again && ask.running.is_none()) {
                ask.pause = Duration::ZERO;
                ask.next = soon;
                ask.again = ask.running.is_some();
            }
        }
        let mut under_way = [0, 0];
        for ask in self.rows.values() {
            if let Some(connected) = ask.running {
                under_way[usize::from(connected)] += 1;
            }
        }
        let mut due: Vec<_> = self
            .rows
            .iter_mut()
            .filter(|(peer, ask)| {
                listed.contains(*peer) && ask.running.is_none() && ask.next <= now
            })
            .collect();
        due.sort_by_key(|(peer, ask)| (ask.next, **peer));
        due.into_iter()
            .filter_map(|(peer, ask)| {
                let places = [OTHERS_AT_A_TIME, CONNECTED_AT_A_TIME];
                let class = usize::from(ask.connected);
                if under_way[class] == places[class] {
                    return None;
                }
                under_way[class] += 1;
                ask.running = Some(ask.connected);
                ask.began = Some(now);
                Some(*peer)
            })
            .collect()
    }

    /// The try with `peer` ended. After an answer the next look sees that there is one
    /// more of them; `None` = the try ended without an outcome.
    fn ended(&mut self, now: Instant, peer: &MeshId, how: Option<&Outcome>) {
        let after = self.after_an_answer(peer);
        let Some(ask) = self.rows.get_mut(peer) else {
            return;
        };
        ask.running = None;
        match how {
            Some(Outcome::Answered(_)) => {}
            Some(Outcome::NotOffered) => {
                ask.pause = Duration::ZERO;
                ask.next = now + after;
            }
            Some(Outcome::ProofRefused(_) | Outcome::OwnProofRefused(_) | Outcome::Failed)
            | None => {
                ask.pause = (ask.pause * 2).clamp(PAUSE, AGAIN);
                ask.next = now + ask.pause;
            }
        }
    }
}

/// Whether the set that decides here cannot be given to other members yet: the member
/// list's file was not polled since (`polled_after`), or the install has not told the set's
/// time yet.
pub(crate) fn set_waits(
    plane: &GrantPlane,
    sets: &crate::grants::SetRecord,
    polled_after: impl Fn(Option<Instant>) -> bool,
) -> bool {
    plane.installed().is_some_and(|decides| {
        sets.in_force().is_none_or(|told| {
            told.payload_sha256 != decides.payload_sha256() || !polled_after(told.installed_at)
        })
    })
}

/// Ask every keyed member of the installed list what it has, until `shutdown`.
/// `exchange` is one exchange with a member by its device UUID, `connected` the members
/// with a live presence connection: an exchange's own connection is none; `too_large`
/// whether this seat's own list, and its set, are too large to hand over; `waits`:
/// [`set_waits`].
#[allow(clippy::too_many_arguments)]
pub(crate) async fn ask_members<C, X>(
    plane: Arc<GrantPlane>,
    asked: Arc<Asked>,
    has_capability_key: bool,
    connected: impl Fn() -> C,
    too_large: impl Fn() -> [bool; 2],
    waits: impl Fn() -> bool,
    exchange: impl Fn(String) -> X,
    shutdown: CancellationToken,
) where
    C: Future<Output = HashSet<MeshId>>,
    X: Future<Output = Result<State, KeryxError>> + Send + 'static,
{
    let this = plane.local_endpoint_id();
    let mut due = Due::new(this);
    let mut warnings = Warnings::default();
    let mut warned_at: Option<Instant> = None;
    let mut waits_since: Option<Instant> = None;
    let mut tries = JoinSet::new();
    // Whom each running task asks, and the key in its certificate then.
    let mut asking: HashMap<tokio::task::Id, (MeshId, Vec<u8>)> = HashMap::new();
    let mut looks = tokio::time::interval(LOOK);
    looks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let done = tokio::select! {
            biased;
            () = shutdown.cancelled() => return,
            Some(done) = tries.join_next_with_id() => Some(done),
            _ = looks.tick() => None,
        };
        if let Some(done) = done {
            let (id, how) = match done {
                Ok((id, result)) => (id, Some(outcome(result))),
                Err(e) => (e.id(), None),
            };
            if let Some((peer, key)) = asking.remove(&id) {
                due.ended(Instant::now(), &peer, how.as_ref());
                if let Some(how) = how {
                    asked.ended(&plane, peer, &key, how);
                }
            }
            continue;
        }
        let connected = connected().await;
        let list = plane.membership();
        // The words that another member's gate would have for this seat's proof; its clock
        // ends an expired certificate there too.
        let own_fault = if !has_capability_key || list.is_keyless(&this) {
            Some(NO_CAPABILITY_KEY)
        } else if !list.contains_at(&this, crate::grants::now_unix()) {
            Some(NOT_IN_THE_LIST)
        } else {
            None
        };
        asked.states.look(&list, &connected, own_fault, too_large());
        let now = Instant::now();
        if warned_at.is_none_or(|at| now.duration_since(at) >= WARN_LOOK) {
            warned_at = Some(now);
            let own = [
                list.hashes().map(|_| list.epoch()),
                plane.installed().map(|set| set.seq()),
            ];
            let members = asked.states.members(&plane);
            for warning in warnings.look(now, own, &members, own_fault.is_some()) {
                warning.say();
            }
        }
        if own_fault.is_some() {
            continue;
        }
        // Asked now, a member would want a set that it cannot have yet, and then leave this
        // seat alone for a while.
        let waits = waits();
        waits_since = waits.then(|| waits_since.unwrap_or(now));
        if waits_since.is_some_and(|since| now - since < LIST_POLL_WAIT) {
            continue;
        }
        let again = asked.again(&list);
        let members: Vec<_> = list
            .member_ids()
            .filter(|peer| **peer != this && !list.is_keyless(peer))
            .map(|peer| Member {
                peer: *peer,
                connected: connected.contains(peer),
                answers: asked.states.answers(peer),
                again: again.get(peer).copied(),
            })
            .collect();
        let own = Own {
            files: [
                list.hashes().map(|hashes| hashes.payload),
                plane.installed().map(|set| set.payload_sha256()),
            ],
            takes_sets: plane.is_open_to_peers(),
            gives_set: !waits,
        };
        let handed_over = *asked.handed_over();
        let wait = rand_core::RngCore::next_u64(&mut rand_core::OsRng) % (WAIT_MAX_MS + 1);
        let wait = Duration::from_millis(wait);
        for peer in due.look(Instant::now(), own, &members, handed_over, wait) {
            let (Some(uuid), Some(key)) =
                (list.device_uuid_of(&peer), list.capability_pubkey_of(&peer))
            else {
                due.ended(Instant::now(), &peer, None);
                continue;
            };
            let task = tries.spawn(exchange(uuid.to_owned()));
            asking.insert(task.id(), (peer, key.to_vec()));
        }
    }
}

#[cfg(test)]
#[path = "keryx_task_tests.rs"]
mod tests;
