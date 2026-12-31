// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The RAM-only membership store + the ONE install gate (byzantion/2.1).
//!
//! Every intake channel routes through [`AgoraState::install`] — the boot
//! file (startup + SIGHUP), any-member publish, and fetch-reconciliation
//! pulls — and both serving halves consume its output: the relay gate and
//! the coordinator half's admission share the ONE
//! `Arc<RwLock<AuthorizedSet>>`, and the served snapshot is whatever this
//! gate last installed. Lockstep by construction (ratified fork 1).
//!
//! **Freshness rides the coordination channels, never file polling.** The
//! boot file is a SIGHUP-only intake (the deployment channel — read-only to
//! the service); steady-state freshness is THIS half's job: publish,
//! push-notify, member polls, and bidirectional reconciliation bound the
//! update window to ~one poll interval (the stated ZDR freshness
//! limitation), and to about 75 seconds more for a list that was refused for
//! some minutes before. There is deliberately no periodic file re-read.
//!
//! **Zero-Data-Retention**: nothing here has a persistence API. The store is
//! process RAM; restart ⇒ deny-all until the deploy channel re-feeds it,
//! then current within ~one poll interval of the first member contact (the
//! reconciliation arm). Verification always resolves against the PINNED
//! anchor, never a key carried in the artifact. (The per-authority
//! snapshots map — ADR 0016 ⑤ keying, ≤ 1 entry — collapsed into the shared
//! single installed slot at byzantion/5.4, the recorded ADR 0020
//! simplification; fetch still byte-checks the authority claim, and the map
//! returns when a second authority is real.)
//!
//! Since byzantion/5.4 (ADR 0020) the serving state and its methods live in
//! `proxenos_mesh::coord_server` — ONE implementation for both personas.
//! [`AgoraState`] composes a [`CoordServerState`] and keeps only what is
//! agora's: the standalone install gate (this file) and the relay half's
//! shared set. Fetch/directory/notify delegate.
//!
//! Observability: tracing on target `agora` — `snapshot_installed`,
//! `snapshot_rejected`, `snapshot_rollback_refused`, `directory_pruned`
//! (names are parsing-stable for the recorded-run harnesses, the
//! observability-contract idiom; agora-side events are an operational
//! stream, never a seat's tamper-evident chain).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockWriteGuard, TryLockError};

use proxenos_ipc::MeshId;
use proxenos_mesh::coord::NodeAddr;
use proxenos_mesh::coord_server::{
    CoordInstallSink, CoordServerState, InstallDisposition, InstalledSnapshot,
};
use proxenos_mesh_cert::{AuthorizedSet, SignedSnapshot, SnapshotPayload, VerifierPolicy};

use crate::door::DoorRefusal;
use crate::slots::{MAX_LIST_BYTES, too_large};

pub use proxenos_mesh::coord_server::FetchOutcome;

/// The list in a fetch's finished answer.
#[cfg(test)]
pub(crate) fn list_in(frame: &[u8]) -> Vec<u8> {
    use prost::Message as _;
    use proxenos_mesh::coord::{CoordResponse, coord_response::Body};
    match CoordResponse::decode(&frame[4..]).expect("an answer").body {
        Some(Body::Newer(newer)) => newer.snapshot,
        other => panic!("not a list: {other:?}"),
    }
}

/// Where install bytes came from — log attribution only (the daemon-side
/// audit discriminants are the seat's concern, not agora's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IngestSource {
    /// The read-only deployment boot file (startup or SIGHUP).
    Boot,
    /// A member's `publish` over `proxenos/coord/1` (including the client's
    /// answer to the `send-me-yours` reconciliation arm).
    Publish,
    /// The relay's snapshot door (ADR 0028's door amendment).
    Door,
}

impl std::fmt::Display for IngestSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl IngestSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::Boot => "boot",
            Self::Publish => "publish",
            Self::Door => "door",
        }
    }
}

/// The `snapshot_installed` source string of the same-bytes re-evaluate
/// ([`Intake::Reevaluate`]) — the seat's word for the same heal.
const REEVALUATE_SOURCE: &str = "reevaluate";

/// What the ONE install gate ([`AgoraState::gate`]) is handed — the seat's
/// two intakes, on agora.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Intake<'a> {
    /// Bytes an intake channel offers: verify, then install-iff-greater.
    Offer {
        /// The candidate bytes.
        bytes: &'a [u8],
        /// The channel (log attribution).
        source: IngestSource,
    },
    /// The same-bytes re-evaluate (release-readiness T8 D2(b), closing
    /// `owed/release-readiness/t8/03`): re-verify the gate's OWN installed
    /// bytes at the gate's clock, so a cert dropped for the member-cert
    /// ceiling is admitted once this box's clock admits it. It carries no
    /// bytes on purpose: it can never install anything but what is already
    /// installed.
    Reevaluate,
    /// The snapshot door's candidate, already verified at the door's ONE
    /// clock sample (its step 8): the decision commits exactly this set and
    /// verifies nothing again. Only into a slot still registered AND filled;
    /// identical bytes answer "already current" only when the current set
    /// names `submitter`.
    Door {
        /// The submitted bytes.
        bytes: &'a [u8],
        /// The set step 8 verified from them.
        candidate: &'a AuthorizedSet,
        /// The handshake-proven submitter.
        submitter: [u8; 32],
    },
}

/// Outcome of one pass through the install gate.
#[derive(Debug)]
pub enum InstallOutcome {
    /// Verified and installed; both halves now gate on the new set.
    Installed {
        /// The new epoch.
        epoch: u64,
        /// Members in the new set.
        members: usize,
        /// Peers that left the set (old ∖ new) — the sweeps' kill list and
        /// the once-per-peer-per-epoch removal record.
        removed: Vec<[u8; 32]>,
    },
    /// Byte-identical to the installed snapshot — an idempotent no-op (a
    /// re-publish of current state is not an error and not a rollback).
    AlreadyCurrent {
        /// The (unchanged) installed epoch.
        epoch: u64,
    },
    /// Equal-or-lower epoch refused (install-iff-greater, byzantion/1.2) —
    /// the untrusted channel cannot replay stale state to un-revoke.
    RollbackRefused {
        /// The installed epoch.
        current: u64,
        /// The refused candidate's epoch.
        candidate: u64,
    },
    /// Decode/verification failure — the installed set is kept (fail
    /// closed; installing empty on tamper would be a DoS lever).
    Invalid {
        /// What failed (operational text).
        reason: String,
    },
}

/// A hosted slot's registration flag and its root's replay floor, handed to
/// the gate so that BOTH are read, and the floor advanced, inside the gate's
/// serialized decision (the `install` mutex) rather than around it.
///
/// Before this, the slot checked "still registered" and read the floor
/// before calling the gate and advanced the floor after it returned, all
/// outside the mutex, so a prune could detach the slot between the check and
/// the commit. [`SlotRegistry::prune`](crate::slots::SlotRegistry::prune)
/// now takes the same mutex ([`AgoraState::try_decision_lock`]) for its
/// observe-and-detach, so pruning and every intake's final decision (boot
/// seed, re-evaluation, publish and the door) are one serialized step. Prune
/// never waits for it: a slot whose decision is in progress is not observed,
/// so not detached, and is kept for the next tick.
pub(crate) struct SlotFence<'a> {
    /// The slot's `detached` flag (set only by prune, under the mutex).
    pub(crate) detached: &'a AtomicBool,
    /// The registry's process-lifetime `root_pub_hash → max epoch` map.
    pub(crate) floors: &'a Mutex<HashMap<[u8; 32], u64>>,
    /// This slot's key in `floors`.
    pub(crate) key: [u8; 32],
}

impl SlotFence<'_> {
    fn registered(&self) -> bool {
        !self.detached.load(Ordering::Acquire)
    }

    fn floor(&self) -> u64 {
        *self
            .floors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&self.key)
            .unwrap_or(&0)
    }

    pub(crate) fn advance(&self, epoch: u64) {
        let mut floors = self.floors.lock().unwrap_or_else(PoisonError::into_inner);
        let max = floors.entry(self.key).or_insert(0);
        *max = (*max).max(epoch);
    }
}

/// The refusal an [`Intake::Offer`] gets when the slot was pruned. One string
/// for the early check and the serialized one.
pub(crate) const SLOT_DETACHED_REASON: &str = "slot no longer registered (pruned); reconnect";

/// The refusal of a list that would fill an empty slot and does not name its
/// publisher. One string for the look before the wait and the decision's.
pub(crate) const NOT_INCLUDED_REASON: &str =
    "publisher not included in the snapshot filling an empty set";

/// [`NOT_INCLUDED_REASON`] with its one log line.
pub(crate) fn not_included(source: IngestSource, epoch: u64) -> InstallOutcome {
    // No `peer`: an endpoint id at `warn` reaches the journal under
    // the default filter (future/0188).
    tracing::warn!(target: "agora", source = %source, epoch, "snapshot_rejected");
    InstallOutcome::Invalid {
        reason: NOT_INCLUDED_REASON.to_string(),
    }
}

/// The decision's refusal of a door intake on a slot emptied since its early
/// check. Internal only: the door's wire carries the one refusal.
pub(crate) const DOOR_EMPTY_REASON: &str = "door: slot empty at the decision";

/// The decision's refusal of a door intake whose bytes are current but whose
/// current set does not name the submitter. Internal only.
pub(crate) const DOOR_CURRENT_NOT_NAMED_REASON: &str = "door: current bytes, submitter not named";

/// A list refused as it came (it does not decode or verify, or there is no room
/// for it now), with its one log line.
pub(crate) fn rejected(source: IngestSource, reason: String) -> InstallOutcome {
    tracing::warn!(target: "agora", source = %source, reason = %reason, "snapshot_rejected");
    InstallOutcome::Invalid { reason }
}

/// An offer whose epoch is not above the installed one, or is below the floor,
/// with its one log line.
///
/// Honest in the refusal: it reports the effective bar the candidate failed, so
/// a recreated slot names the remembered floor rather than its own 0.
/// `installed`/`floor` ride the tracing line so the operator can tell the two
/// rules apart.
fn rollback_refused(
    source: IngestSource,
    installed: u64,
    floor: u64,
    candidate: u64,
) -> InstallOutcome {
    let current = installed.max(floor);
    tracing::warn!(
        target: "agora",
        source = %source,
        current,
        candidate,
        installed,
        floor,
        "snapshot_rollback_refused"
    );
    InstallOutcome::RollbackRefused { current, candidate }
}

/// What the door's staged intake (`AgoraState::door_gate`) decided. The
/// two answers are the only outcomes a submitter can tell apart; every
/// [`Refused`](Self::Refused) reaches it as the one identical refusal, and
/// its step is kept only as a count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoorDecision {
    /// The candidate was committed.
    Installed {
        /// The new epoch.
        epoch: u64,
        /// Peers the new set removed (the sweep evicts them).
        removed: Vec<[u8; 32]>,
    },
    /// The installed bytes are the submitted bytes and the installed set
    /// names the submitter.
    AlreadyCurrent,
    /// Refused at the named step.
    Refused(DoorRefusal),
}

/// Where the gate's test hook fires (unit tests only): the window between
/// the unlocked verification and the serialized decision; the decision
/// itself, after its "still registered" check and before its commit; and a
/// commit's tail, still inside the decision.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The door's early "already current" check is done and its lock
    /// released; its signature and epoch checks are next.
    DoorEarlyChecked,
    /// A certificate pass begins.
    Pass,
    BeforeDecision,
    InDecision,
    /// A commit's tail, still inside the decision.
    Committed,
    /// A slot intake's read of the reclaim mark, with `live` held, between
    /// its "no live connection" read and its "due" read.
    ReclaimBetweenReads,
}

#[cfg(test)]
type StageHook = Arc<dyn Fn(Stage) + Send + Sync>;

/// The standalone persona's state: the install gate + the composed serving
/// state. See the module docs.
pub struct AgoraState {
    policy: VerifierPolicy,
    /// The ONE set both halves gate on.
    shared: Arc<RwLock<AuthorizedSet>>,
    /// The single installed/served slot (shared with `coord`; written only
    /// by [`install`](Self::install)).
    installed: Arc<RwLock<InstalledSnapshot>>,
    /// The composed serving state (byzantion/5.4) — fetch, the advisory
    /// directory, and the notify watch live there.
    coord: Arc<CoordServerState>,
    /// Serializes the install DECISION together with its two COMMITS
    /// (byzantion/10.4a).
    ///
    /// Membership (`shared`) and the served bytes (`installed`) are separate
    /// locks, and they were written in separate critical sections. Two
    /// concurrent publishes of epochs N and N+1 could therefore commit
    /// membership in order and served bytes in the opposite order, leaving
    /// admission gating on one epoch while `Fetch` served the other — and
    /// `installed.epoch` moving BACKWARDS, which is exactly what
    /// install-iff-greater exists to make impossible. Concurrency here is not
    /// hypothetical: inbound `Publish` runs per connection, and a fresh
    /// ceremony has several seats publishing the new epoch at once.
    ///
    /// Held across the already-current check, both commits, and the
    /// `on_installed` hook, so the push a receiver sees never precedes the
    /// state it announces. Verification stays OUTSIDE it — it is pure, it is
    /// the expensive part, and holding a lock across it would serialize
    /// signature checks for no benefit.
    install: Mutex<()>,
    /// The installed epoch whose re-evaluate refused: never retried until a
    /// newer install, so a refusal costs one WARN, not one per tick.
    reevaluate_refused: Mutex<Option<u64>>,
    #[cfg(test)]
    stage_hook: Mutex<Option<StageHook>>,
}

impl AgoraState {
    /// New state around the process-wide shared set (empty, epoch 0 — the
    /// deny-all boot posture until [`install`](Self::install) feeds it).
    pub fn new(
        root_pub: Vec<u8>,
        policy: VerifierPolicy,
        shared: Arc<RwLock<AuthorizedSet>>,
    ) -> Self {
        let installed = Arc::new(RwLock::new(InstalledSnapshot::default()));
        let coord = Arc::new(CoordServerState::new(
            root_pub,
            shared.clone(),
            installed.clone(),
        ));
        Self {
            policy,
            shared,
            installed,
            coord,
            install: Mutex::new(()),
            reevaluate_refused: Mutex::new(None),
            #[cfg(test)]
            stage_hook: Mutex::new(None),
        }
    }

    /// The gate's decision lock, for [`SlotRegistry::prune`](crate::slots::SlotRegistry::prune)'s
    /// observe-and-detach (see [`SlotFence`]), WITHOUT waiting: `None` only
    /// while a decision holds it. Prune holds the registry-wide write lock
    /// here, so waiting would stall every tenant's admission behind one
    /// slot's decision. A poisoned lock is taken, as everywhere else. Lock
    /// order: the registry map, then the slot's `live`, then this; nothing
    /// holding this takes either.
    pub(crate) fn try_decision_lock(&self) -> Option<MutexGuard<'_, ()>> {
        match self.install.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_stage_hook(&self, hook: Option<StageHook>) {
        *self
            .stage_hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = hook;
    }

    #[cfg(test)]
    pub(crate) fn stage(&self, stage: Stage) {
        let hook = self
            .stage_hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(hook) = hook {
            hook(stage);
        }
    }

    /// Whether [`reevaluate`](Self::reevaluate) at `now` would verify anything:
    /// a certificate dropped for the ceiling that `now` admits, in a list whose
    /// heal has not been refused.
    pub(crate) fn heal_due(&self, now: u64) -> bool {
        let epoch = {
            let set = self.shared.read().unwrap_or_else(PoisonError::into_inner);
            if !set.ceiling_heal_due(now) {
                return false;
            }
            set.epoch()
        };
        *self
            .reevaluate_refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            != Some(epoch)
    }

    /// The cheap questions about a list that a member publishes, in the door's
    /// order, asked before the certificate pass and never in its place. A slot
    /// with members answers "already current" for the bytes it holds; then the size
    /// is asked, before the list is decoded; then the root's signature alone is
    /// checked; then the epoch. `Ok`: only the pass can say; it holds what the root
    /// signed, and its hash. An EMPTY slot asks for the size and the signature only,
    /// so a stranger in a warming window learns nothing about the floor.
    ///
    /// Nothing is installed on this answer's word: [`gate_fenced`](Self::gate_fenced)
    /// checks the signature again in its pass, and asks what can change (the bytes,
    /// the epoch, the floor) again under the decision lock.
    pub(crate) fn offer_early(
        &self,
        bytes: &[u8],
        source: IngestSource,
        fence: &SlotFence<'_>,
    ) -> Result<(SnapshotPayload, [u8; 32]), InstallOutcome> {
        // The installed bytes and their epoch are one pair, read in one hold.
        let held = |bytes: &[u8]| {
            let installed = self
                .installed
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            let same = installed.bytes.as_deref() == Some(bytes);
            (same, installed.epoch)
        };
        let filled = !self.membership_is_empty();
        if filled && let (true, epoch) = held(bytes) {
            return Err(InstallOutcome::AlreadyCurrent { epoch });
        }
        if bytes.len() > MAX_LIST_BYTES {
            return Err(too_large());
        }
        let signed = crate::boot::root_signed_payload(self.coord.authority(), bytes)
            .map_err(|e| rejected(source, e.to_string()))?;
        if !filled {
            return Ok(signed);
        }
        // Another member's copy of the same list may have been installed since.
        let (same, epoch) = held(bytes);
        if same {
            return Err(InstallOutcome::AlreadyCurrent { epoch });
        }
        let (floor, offered) = (fence.floor(), signed.0.epoch);
        if offered < floor || offered <= epoch {
            return Err(rollback_refused(source, epoch, floor, offered));
        }
        Ok(signed)
    }

    /// The composed serving state — the accept loop hands it to the shared
    /// `serve_conn` (byzantion/5.4).
    pub fn coord_state(&self) -> Arc<CoordServerState> {
        self.coord.clone()
    }

    /// The pinned authority (SEC1 bytes) this instance serves.
    pub fn authority(&self) -> &[u8] {
        self.coord.authority()
    }

    /// The installed epoch (0 = deny-all boot state).
    pub fn epoch(&self) -> u64 {
        self.shared
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .epoch()
    }

    /// Whether `id` is a member now: in the installed set, its certificate not
    /// lapsed. Fail closed on a poisoned lock, like every other consumer of
    /// the shared set.
    pub fn is_member(&self, id: &[u8; 32]) -> bool {
        self.coord.is_member(id)
    }

    /// [`is_member`](Self::is_member) at an instant the caller already holds.
    pub fn is_member_at(&self, id: &[u8; 32], now: u64) -> bool {
        self.coord.is_member_at(id, now)
    }

    /// Whether the installed membership set is empty — the input to a hosted
    /// slot's warming predicate (byzantion/10.2). A poisoned lock reports
    /// NON-empty so a corrupt slot never enters the relaxed warming admission
    /// (fail closed, matching [`is_member`](Self::is_member)). Note emptiness
    /// is NOT `epoch == 0`: a Production-policy install over a software-custody
    /// snapshot yields `epoch > 0` with an empty set.
    pub fn membership_is_empty(&self) -> bool {
        self.shared.read().map(|s| s.is_empty()).unwrap_or(false)
    }

    /// Subscribe to install pushes (the coordinator half's notify feed).
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.coord.subscribe()
    }

    /// THE install gate: decode + verify against the pinned anchor +
    /// install-iff-greater + the `on_installed` directory-prune/push hook.
    /// Every intake channel routes here; hygiene, not trust — consumers
    /// re-verify (H9).
    pub fn install(&self, bytes: &[u8], source: IngestSource) -> InstallOutcome {
        self.install_floored(bytes, source, 0)
    }

    /// [`install`](Self::install) under an external epoch floor (byzantion/10.2
    /// hardening H3). Two SEPARATE rules decide: a candidate strictly BELOW
    /// `floor` is a replay and is refused, and — independently — a candidate
    /// not strictly greater than the INSTALLED epoch is the ordinary
    /// install-iff-greater refusal. So a hosted slot recreated after a prune
    /// refuses a revoked ex-member's retained stale (self-including) snapshot,
    /// which necessarily predates the epoch that revoked them, while the
    /// mesh's own live epoch — equal to the floor, strictly greater than the
    /// fresh slot's 0 — still refills it. Floor 0 (every single-mesh caller,
    /// via `install`) is behavior-identical to the pre-floor gate.
    pub fn install_floored(
        &self,
        bytes: &[u8],
        source: IngestSource,
        floor: u64,
    ) -> InstallOutcome {
        self.install_gated(bytes, source, floor, None)
    }

    /// [`install_floored`](Self::install_floored) plus hardening H3's
    /// self-inclusion clause (byzantion/10.5.0).
    ///
    /// `require_self_included` names the AUTHENTICATED publisher. When it is
    /// `Some` AND the installed membership is currently EMPTY, the verified
    /// candidate must contain that peer or the install is refused. Filling an
    /// empty slot is the one moment a non-member can reach this gate at all: a
    /// hosted slot with empty membership is WARMING, so it binds any
    /// voucher-holder, and the epoch floor only bounds the replay within one
    /// process lifetime — after a relay restart the floors reset and an old
    /// validly-signed snapshot installs. Filling the slot then ends warming,
    /// stranding every member the stale snapshot omits.
    ///
    /// Scoped to the empty case on purpose: once membership is non-empty the
    /// slot no longer warms, so the router's own `is_member` check before the
    /// request has established the publisher is a member, and a member
    /// publishing a snapshot that removes THEMSELVES is legitimate (a seat
    /// retiring).
    ///
    /// A hosted slot asks who may publish (membership, the warming window, the
    /// entitlement) before a publish waits for its turn, and not again after it.
    /// So until its turn comes, also after its publisher heard "busy", a list may
    /// come from a publisher who was removed meanwhile, fill an empty slot whose
    /// window has ended, or be checked for a mesh that has lapsed. It still needs the
    /// root's signature and a newer epoch, and holds one of its publishers where it
    /// fills.
    ///
    /// The refusal reuses `Invalid` rather than adding a variant:
    /// [`InstallDisposition`]
    /// is the publish response's vocabulary, and this phase adds no wire
    /// surface. The snapshot is genuinely valid — it is the PUBLISHER that is
    /// unauthorized — so the reason string says so and stays greppable.
    pub fn install_gated(
        &self,
        bytes: &[u8],
        source: IngestSource,
        floor: u64,
        require_self_included: Option<[u8; 32]>,
    ) -> InstallOutcome {
        self.gate(
            Intake::Offer { bytes, source },
            floor,
            require_self_included.as_ref().map(std::slice::from_ref),
            crate::boot::now_unix(),
        )
    }

    /// The ceiling heal on agora: the gate's same-bytes
    /// `Intake::Reevaluate` at `now`. Both tick loops drive it (a hosted
    /// relay through [`MeshSlot`](crate::slots::MeshSlot), per slot). Silent
    /// [`AlreadyCurrent`](InstallOutcome::AlreadyCurrent) unless the installed
    /// set holds a ceiling drop that `now` would admit.
    pub fn reevaluate(&self, now: u64) -> InstallOutcome {
        self.gate(Intake::Reevaluate, 0, None, now)
    }

    /// THE gate behind every entrance. An [`Intake::Offer`] is
    /// [`install_gated`](Self::install_gated)'s contract. An
    /// [`Intake::Reevaluate`] runs only while the installed set holds a cert
    /// dropped for the member-cert ceiling that `now` would admit
    /// ([`AuthorizedSet::ceiling_heal_due`]): it re-verifies the INSTALLED
    /// bytes at `now` and commits the result at the unchanged epoch, the set a
    /// fresh boot at `now` builds from those bytes (a cert that EXPIRED since
    /// the install drops in the same pass). Its decision is taken under the
    /// `install` mutex like an offer's: the bytes it verified must still be
    /// the installed bytes (a byte compare, never an epoch compare), at the
    /// same epoch. The floor, the self-inclusion clause and the
    /// already-current check are an offer's: the re-evaluate brings no new
    /// bytes to floor, no publisher to include, and is by definition the
    /// installed bytes. A refused rebuild keeps the set, WARNs, and latches
    /// its epoch until a newer install. `now` is the clock for every
    /// cert-validity check.
    pub(crate) fn gate(
        &self,
        intake: Intake<'_>,
        floor: u64,
        require_self_included: Option<&[[u8; 32]]>,
        now: u64,
    ) -> InstallOutcome {
        self.gate_fenced(intake, floor, None, require_self_included, now)
    }

    /// [`gate`](Self::gate) for a hosted slot: with a `fence`, the decision
    /// (under the `install` mutex) refuses a slot prune has detached, reads
    /// the root's floor in place of `floor`, and the commit advances that
    /// floor, all inside the same hold. See [`SlotFence`].
    ///
    /// `require_self_included` holds everybody who published this very list: to
    /// fill an empty slot, one of them in the verified set is enough.
    pub(crate) fn gate_fenced(
        &self,
        intake: Intake<'_>,
        floor: u64,
        fence: Option<&SlotFence<'_>>,
        require_self_included: Option<&[[u8; 32]]>,
        now: u64,
    ) -> InstallOutcome {
        // `heal_epoch` is the epoch a re-evaluate found heal-due; its bytes are
        // read as one pair with that epoch, and it commits only at that epoch.
        // Publishes run concurrently here, so the set, the bytes and the
        // commit are each read separately and must all name the same epoch.
        let mut door: Option<(&AuthorizedSet, [u8; 32])> = None;
        let (bytes, source, heal_epoch) = match intake {
            Intake::Offer { bytes, source } => (Cow::Borrowed(bytes), Some(source), 0),
            Intake::Door {
                bytes,
                candidate,
                submitter,
            } => {
                door = Some((candidate, submitter));
                (Cow::Borrowed(bytes), Some(IngestSource::Door), 0)
            }
            Intake::Reevaluate => {
                let epoch = {
                    let set = self.shared.read().unwrap_or_else(PoisonError::into_inner);
                    if !set.ceiling_heal_due(now) {
                        return InstallOutcome::AlreadyCurrent { epoch: set.epoch() };
                    }
                    set.epoch()
                };
                let latched = *self
                    .reevaluate_refused
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                let installed = self
                    .installed
                    .read()
                    .unwrap_or_else(PoisonError::into_inner);
                match &installed.bytes {
                    Some(bytes) if installed.epoch == epoch && latched != Some(epoch) => {
                        (Cow::Owned(bytes.clone()), None, epoch)
                    }
                    _ => {
                        return InstallOutcome::AlreadyCurrent {
                            epoch: installed.epoch,
                        };
                    }
                }
            }
        };
        let refuse_reevaluate = |reason: String| {
            tracing::warn!(target: "agora", epoch = heal_epoch, reason = %reason, "snapshot_reevaluate_refused");
            *self
                .reevaluate_refused
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(heal_epoch);
            InstallOutcome::Invalid { reason }
        };
        let verified = match door {
            // The door verified at its own clock sample; that set is the one
            // committed, never a second verification.
            Some((candidate, _)) => Ok(candidate.clone()),
            None => {
                #[cfg(test)]
                self.stage(Stage::Pass);
                crate::boot::verify_snapshot_bytes(self.coord.authority(), &bytes, self.policy, now)
            }
        };
        let candidate = match verified {
            Ok(c) => c,
            Err(e) => {
                let reason = e.to_string();
                let Some(source) = source else {
                    return refuse_reevaluate(reason);
                };
                return rejected(source, reason);
            }
        };

        // Everything from here to the push is ONE install (byzantion/10.4a):
        // the decision and both commits, so concurrent publishes cannot
        // interleave their writes. See the field's docs. Taken BEFORE the
        // self-inclusion check so "is membership empty" and "install" are one
        // decision — otherwise two racing strangers could both observe an
        // empty slot.
        #[cfg(test)]
        self.stage(Stage::BeforeDecision);
        let _install = self.install.lock().unwrap_or_else(PoisonError::into_inner);

        // The slot may have been pruned since its early check; prune decides
        // under this same mutex, so this read is exact.
        if fence.is_some_and(|f| !f.registered()) {
            return InstallOutcome::Invalid {
                reason: SLOT_DETACHED_REASON.to_string(),
            };
        }
        #[cfg(test)]
        self.stage(Stage::InDecision);
        let floor = fence.map_or(floor, SlotFence::floor);

        let Some(source) = source else {
            let still_installed = self
                .installed
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .bytes
                .as_deref()
                == Some(&*bytes);
            let cur = self.shared.write().unwrap_or_else(PoisonError::into_inner);
            if !still_installed || cur.epoch() != heal_epoch {
                // A newer install landed since the reads; it verified at its
                // own clock, so there is nothing left to heal.
                return InstallOutcome::AlreadyCurrent { epoch: cur.epoch() };
            }
            // The installed bytes ARE the installed epoch's; anything else
            // means the two slots skewed, and the heal must not paper over it.
            if candidate.epoch() != cur.epoch() {
                let (current, cand) = (cur.epoch(), candidate.epoch());
                drop(cur);
                return refuse_reevaluate(format!(
                    "epoch skew: installed={current} candidate={cand}"
                ));
            }
            return self.commit(cur, candidate, &bytes, REEVALUATE_SOURCE, fence);
        };

        // The door only updates a slot that already has members; a member's
        // publish may still fill an empty one in its warming window.
        if door.is_some()
            && self
                .shared
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty()
        {
            return InstallOutcome::Invalid {
                reason: DOOR_EMPTY_REASON.to_string(),
            };
        }

        // H3's self-inclusion clause (byzantion/10.5.0) — only while the slot
        // is empty; see the method docs.
        if let Some(peers) = require_self_included {
            let empty = self
                .shared
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty();
            if empty && !peers.iter().any(|peer| candidate.contains(peer)) {
                return not_included(source, candidate.epoch());
            }
        }

        // Byte-identical to the installed snapshot: idempotent, silent.
        {
            let installed = self
                .installed
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            if installed.bytes.as_deref() == Some(&*bytes) {
                // For the door, "already current" also needs the current set,
                // read in this same hold, to name the submitter.
                if let Some((_, submitter)) = door
                    && !self
                        .shared
                        .read()
                        .unwrap_or_else(PoisonError::into_inner)
                        .contains(&submitter)
                {
                    return InstallOutcome::Invalid {
                        reason: DOOR_CURRENT_NOT_NAMED_REASON.to_string(),
                    };
                }
                return InstallOutcome::AlreadyCurrent {
                    epoch: installed.epoch,
                };
            }
        }

        let cur = self.shared.write().unwrap_or_else(PoisonError::into_inner);
        let installed = cur.epoch();
        // Two rules, deliberately separate. A candidate strictly BELOW
        // anything ever installed for this root is a replay (H3); a
        // candidate not strictly newer than what IS installed is the
        // ordinary install-iff-greater refusal. Folding them into one `<=`
        // against `max(installed, floor)` permanently locks a returning
        // mesh out of a slot recreated after a prune: there the installed
        // epoch is 0 while the floor is the mesh's own live epoch, so its
        // CURRENT snapshot refuses itself and nothing can ever fill the
        // slot again. H3's threat is a revoked ex-member's retained
        // snapshot, necessarily at an epoch strictly below the one that
        // revoked them — `<` defeats it, and the `<=` bought only the
        // honest refill's permanent denial.
        if candidate.epoch() < floor || candidate.epoch() <= installed {
            drop(cur);
            return rollback_refused(source, installed, floor, candidate.epoch());
        }
        self.commit(cur, candidate, &bytes, source.as_str(), fence)
    }

    /// Commit a verified candidate: swap it in, record the installed bytes,
    /// then log `snapshot_installed` and run the shared post-install hook. The
    /// ONE tail behind both intakes, called under the `install` mutex.
    ///
    /// A re-evaluate pushes its UNCHANGED epoch too, unlike the seat's (which
    /// only prunes its directory): agora's coord connections re-check
    /// membership only on that signal, while a seat's tick sweep closes its
    /// own. So a member the rebuild removes is closed the way an epoch
    /// advance closes it, and a receiver's fetch answers not-newer.
    fn commit(
        &self,
        mut cur: RwLockWriteGuard<'_, AuthorizedSet>,
        candidate: AuthorizedSet,
        bytes: &[u8],
        source: &'static str,
        fence: Option<&SlotFence<'_>>,
    ) -> InstallOutcome {
        let removed: Vec<[u8; 32]> = cur
            .member_ids()
            .filter(|id| !candidate.contains(id))
            .copied()
            .collect();
        *cur = candidate;
        let (epoch, members) = (cur.epoch(), cur.len());
        drop(cur);
        // Inside the decision, so a slot recreated for this root after a
        // prune can never read a floor this commit has not yet raised.
        if let Some(fence) = fence {
            fence.advance(epoch);
        }
        #[cfg(test)]
        self.stage(Stage::Committed);

        {
            let mut installed = self
                .installed
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            installed.bytes = Some(bytes.to_vec());
            installed.epoch = epoch;
        }

        // Display, not the bare `&str`: the journal prints a str field through
        // Debug (quoted), and these lines are parsing-stable (`source=publish`).
        tracing::info!(target: "agora", source = %source, epoch, members, "snapshot_installed");
        // The shared post-install hook: prune the advisory directory to
        // current members, then push — receivers (live coord connections)
        // fetch on the SAME path they poll on; push is a latency
        // optimization, never the only path.
        self.coord.on_installed(epoch);
        InstallOutcome::Installed {
            epoch,
            members,
            removed,
        }
    }

    /// Step 5 on one hold of the decision lock: the slot detached or empty,
    /// or `bytes` exactly the installed snapshot ("already current" if the
    /// current set names `submitter`, the refusal if not). `None`: none of
    /// these, and the door goes on.
    fn door_current(
        &self,
        bytes: &[u8],
        submitter: [u8; 32],
        fence: &SlotFence<'_>,
    ) -> Option<DoorDecision> {
        use DoorRefusal as R;
        let _decision = self.install.lock().unwrap_or_else(PoisonError::into_inner);
        if !fence.registered() {
            return Some(DoorDecision::Refused(R::SlotDetached));
        }
        let set = self.shared.read().unwrap_or_else(PoisonError::into_inner);
        if set.is_empty() {
            return Some(DoorDecision::Refused(R::EmptySlot));
        }
        let installed = self
            .installed
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        if installed.bytes.as_deref() == Some(bytes) {
            return Some(if set.contains(&submitter) {
                DoorDecision::AlreadyCurrent
            } else {
                DoorDecision::Refused(R::CurrentNotNamed)
            });
        }
        None
    }

    /// The door's staged intake (ADR 0028's door amendment; the PRD's steps 5
    /// to 9). `now` is the door's ONE clock sample; `submitter` is the
    /// handshake-proven endpoint.
    ///
    /// 5. One coherent read under the decision lock: a detached or empty slot
    ///    refuses; byte-identical bytes answer "already current" only if the
    ///    installed set names the submitter.
    /// 6. Decode, then the root's signature ALONE (version, authority claim,
    ///    signature): bytes the root did not sign never reach step 7, so no
    ///    one without the root's signature learns the installed epoch or the
    ///    floor by timing.
    /// 7. The early epoch check: below the installed epoch or the floor
    ///    refuses. An EQUAL epoch repeats step 5 on one coherent read (another
    ///    member's offer of the same bytes may have been installed since), and
    ///    anything but step 5's answer refuses. No equal epoch reaches step 8.
    /// 8. The standing verification at `now` (revocation, every certificate,
    ///    duplicate bindings); the resulting set must name the submitter.
    ///    That set is the one step 9 commits: nothing re-verifies it.
    /// 9. The gate's ONE serialized decision ([`Intake::Door`] through
    ///    [`gate_fenced`](Self::gate_fenced)), shared with every other intake:
    ///    still registered and FILLED; identical bytes take step 5's rule;
    ///    otherwise strictly above the installed epoch and not below the
    ///    floor (an epoch refusal logs `snapshot_rollback_refused`), then
    ///    commit. The door never fills an empty slot.
    pub(crate) fn door_gate(
        &self,
        bytes: &[u8],
        submitter: [u8; 32],
        fence: &SlotFence<'_>,
        now: u64,
    ) -> DoorDecision {
        use DoorRefusal as R;
        let snapshot = match self.door_early(bytes, submitter, fence) {
            Ok(snapshot) => snapshot,
            Err(decided) => return decided,
        };
        // Step 8.
        #[cfg(test)]
        self.stage(Stage::Pass);
        let Ok(candidate) =
            AuthorizedSet::from_snapshot(&snapshot, self.coord.authority(), now, self.policy)
        else {
            return DoorDecision::Refused(R::Verify);
        };
        if !candidate.contains(&submitter) {
            return DoorDecision::Refused(R::NotNamed);
        }
        // Step 9.
        let intake = Intake::Door {
            bytes,
            candidate: &candidate,
            submitter,
        };
        match self.gate_fenced(intake, 0, Some(fence), None, now) {
            InstallOutcome::Installed { epoch, removed, .. } => {
                DoorDecision::Installed { epoch, removed }
            }
            InstallOutcome::AlreadyCurrent { .. } => DoorDecision::AlreadyCurrent,
            InstallOutcome::RollbackRefused { .. } => DoorDecision::Refused(R::FinalEpoch),
            InstallOutcome::Invalid { reason } => DoorDecision::Refused(match reason.as_str() {
                SLOT_DETACHED_REASON => R::FinalDetached,
                DOOR_EMPTY_REASON => R::FinalEmpty,
                DOOR_CURRENT_NOT_NAMED_REASON => R::FinalCurrentNotNamed,
                // The candidate was verified before the decision, so no other
                // refusal is reachable; refused all the same.
                _ => R::FinalEpoch,
            }),
        }
    }

    /// Steps 5 to 7 of [`door_gate`](Self::door_gate), the ones before the
    /// certificate pass: the decoded, root-signed snapshot, or the decision. The
    /// door's handler asks them once more on their own, before it waits for its
    /// turn.
    pub(crate) fn door_early(
        &self,
        bytes: &[u8],
        submitter: [u8; 32],
        fence: &SlotFence<'_>,
    ) -> Result<SignedSnapshot, DoorDecision> {
        use DoorRefusal as R;
        use prost::Message as _;
        // Step 5.
        if let Some(decided) = self.door_current(bytes, submitter, fence) {
            return Err(decided);
        }
        #[cfg(test)]
        self.stage(Stage::DoorEarlyChecked);
        // Step 6.
        let Ok(snapshot) = SignedSnapshot::decode(bytes) else {
            return Err(DoorDecision::Refused(R::Decode));
        };
        // The payload's version and authority are read before the signature is
        // checked, the rest after it. So bytes no key signed are a decode
        // refusal only if the payload's own fields cannot be told apart or
        // one of those two is of another type, else a signature one.
        let payload = match proxenos_mesh_cert::verify_snapshot_root_signature(
            &snapshot,
            self.coord.authority(),
        ) {
            Ok(payload) => payload,
            Err(proxenos_mesh_cert::CertError::BadPayload) => {
                return Err(DoorDecision::Refused(R::Decode));
            }
            Err(_) => return Err(DoorDecision::Refused(R::Signature)),
        };
        // Step 7. An epoch equal to the installed one is not yet early: the
        // same bytes may have been installed since step 5 (another member's
        // offer of the same snapshot), so step 5 is repeated on one coherent
        // read under the decision lock. Anything but its answer is the
        // refusal. No equal epoch goes on to step 8's certificate pass.
        let current = self.epoch();
        if payload.epoch < fence.floor() || payload.epoch < current {
            return Err(DoorDecision::Refused(R::EarlyEpoch));
        }
        if payload.epoch == current {
            return Err(self
                .door_current(bytes, submitter, fence)
                .unwrap_or(DoorDecision::Refused(R::EarlyEpoch)));
        }
        Ok(snapshot)
    }

    /// Serve a fetch claim (delegates to the shared serving state).
    pub fn fetch(&self, authority_claim: &[u8], installed_epoch: u64) -> FetchOutcome {
        self.coord.fetch(authority_claim, installed_epoch)
    }

    /// Upsert a member's self-published directory entry (delegates —
    /// about-self + membership re-check live in the shared serving state).
    pub fn directory_publish(&self, peer: [u8; 32], entry: NodeAddr) -> Result<(), String> {
        self.coord.directory_publish(peer, entry)
    }

    /// The advisory directory listing (current members' entries).
    pub fn directory_list(&self) -> Vec<NodeAddr> {
        self.coord.directory_list()
    }
}

/// The standalone persona's install sink (byzantion/5.4 — the second of
/// EXACTLY two [`CoordInstallSink`] implementations, ADR 0020): an inbound
/// coord `Publish` routes through [`AgoraState::install`], the same gate
/// the boot file and SIGHUP feed.
#[async_trait::async_trait]
impl CoordInstallSink for AgoraState {
    async fn publish(&self, _peer: MeshId, bytes: Vec<u8>) -> InstallDisposition {
        // Unused, like proxd's sink and for the same reason: the single-mesh
        // `serve_conn` admits only members, and a single-mesh relay with an
        // empty set admits nobody at all — there is no warming window here, so
        // no empty slot for a stranger to fill (H3 is a hosted-path clause).
        match self.install(&bytes, IngestSource::Publish) {
            InstallOutcome::Installed { epoch, .. } => InstallDisposition::Installed { epoch },
            InstallOutcome::AlreadyCurrent { epoch } => {
                InstallDisposition::AlreadyCurrent { epoch }
            }
            InstallOutcome::RollbackRefused { current, candidate } => {
                InstallDisposition::RollbackRefused { current, candidate }
            }
            InstallOutcome::Invalid { reason } => InstallDisposition::Invalid { reason },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    use proxenos_mesh_cert::{CertPayload, MeshRoot};

    fn payload(id: [u8; 32], device: &str) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: crate::boot::now_unix() + 30 * 86_400,
            format_version: 0, // stamped by mint
            capability_pubkey: vec![],
            transport_key_kind: 0, // stamped by mint
            not_before_unix: 0,
            key_provenance: 0,       // stamped by mint
            issuer_key_sec1: vec![], // stamped by mint
        }
    }

    fn snapshot_bytes(
        root: &MeshRoot,
        epoch: u64,
        members: &[([u8; 32], &str)],
        revoked: &[&str],
    ) -> Vec<u8> {
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| root.mint(payload(*id, dev)).unwrap())
            .collect();
        root.sign_snapshot(epoch, &certs, revoked)
            .expect("sign snapshot")
            .encode_to_vec()
    }

    fn state_for(root: &MeshRoot) -> AgoraState {
        AgoraState::new(
            root.root_public_sec1(),
            VerifierPolicy::AllowDevSoftware,
            Arc::new(RwLock::new(AuthorizedSet::default())),
        )
    }

    fn ids(n: usize) -> Vec<[u8; 32]> {
        (0..n).map(|i| [i as u8 + 1; 32]).collect()
    }

    #[test]
    fn install_matrix_verify_failures_keep_the_installed_set() {
        let root = MeshRoot::generate();
        let idv = ids(1);
        let members = [(idv[0], "00000000-0000-4000-8000-0000000000da")];
        let state = state_for(&root);
        let good = snapshot_bytes(&root, 1, &members, &[]);
        assert!(matches!(
            state.install(&good, IngestSource::Boot),
            InstallOutcome::Installed {
                epoch: 1,
                members: 1,
                ..
            }
        ));

        // Outer tamper: flipped byte → Invalid, set kept.
        let mut tampered = snapshot_bytes(&root, 2, &members, &[]);
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        assert!(matches!(
            state.install(&tampered, IngestSource::Publish),
            InstallOutcome::Invalid { .. }
        ));
        assert_eq!(state.epoch(), 1);
        assert!(state.is_member(&idv[0]));

        // Foreign authority: signed by another root → Invalid, set kept.
        let other = MeshRoot::generate();
        let foreign = snapshot_bytes(&other, 2, &members, &[]);
        assert!(matches!(
            state.install(&foreign, IngestSource::Publish),
            InstallOutcome::Invalid { .. }
        ));
        assert_eq!(state.epoch(), 1);

        // Undecodable garbage → Invalid, set kept.
        assert!(matches!(
            state.install(b"not a snapshot", IngestSource::Publish),
            InstallOutcome::Invalid { .. }
        ));
        assert_eq!(state.epoch(), 1);
    }

    #[test]
    fn install_iff_greater_and_the_removal_diff() {
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (a, b) = (idv[0], idv[1]);
        let members = [
            (a, "00000000-0000-4000-8000-0000000000da"),
            (b, "00000000-0000-4000-8000-0000000000db"),
        ];
        let state = state_for(&root);

        let snap2 = snapshot_bytes(&root, 2, &members, &[]);
        assert!(matches!(
            state.install(&snap2, IngestSource::Boot),
            InstallOutcome::Installed { epoch: 2, .. }
        ));

        // Lower epoch → rollback refused, set kept.
        let snap1 = snapshot_bytes(
            &root,
            1,
            &members,
            &["00000000-0000-4000-8000-0000000000db"],
        );
        assert!(matches!(
            state.install(&snap1, IngestSource::Publish),
            InstallOutcome::RollbackRefused {
                current: 2,
                candidate: 1
            }
        ));
        assert!(state.is_member(&b), "rollback cannot un-admit or revoke");

        // Equal epoch, DIFFERENT bytes → refused (publishing a change
        // requires a new epoch).
        let snap2_revoking = snapshot_bytes(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000db"],
        );
        assert!(matches!(
            state.install(&snap2_revoking, IngestSource::Publish),
            InstallOutcome::RollbackRefused {
                current: 2,
                candidate: 2
            }
        ));

        // Byte-identical re-publish → idempotent, not an error.
        assert!(matches!(
            state.install(&snap2, IngestSource::Publish),
            InstallOutcome::AlreadyCurrent { epoch: 2 }
        ));

        // Greater epoch revoking b → installed, removal diff names exactly b.
        let snap3 = snapshot_bytes(
            &root,
            3,
            &members,
            &["00000000-0000-4000-8000-0000000000db"],
        );
        match state.install(&snap3, IngestSource::Publish) {
            InstallOutcome::Installed {
                epoch,
                members,
                removed,
            } => {
                assert_eq!(epoch, 3);
                assert_eq!(members, 1);
                assert_eq!(removed, vec![b]);
            }
            other => panic!("expected install, got {other:?}"),
        }
        assert!(!state.is_member(&b));
    }

    /// byzantion/10.4a: membership and served bytes are ONE install. Two
    /// publishes racing — a fresh ceremony has several seats publishing the new
    /// epoch at once — must never leave admission gating on one epoch while
    /// `Fetch` serves another, and the served epoch must never move backwards.
    #[test]
    fn concurrent_installs_keep_membership_and_served_bytes_in_lockstep() {
        use std::sync::Barrier;

        // Shape chosen by measurement against the unserialized version, since
        // the commit region is a few instructions and verification — the
        // expensive part — runs BEFORE it, so racers largely desynchronize
        // before they reach the locks. Caught it: 2 racers × 64 rounds ≈ 1 run
        // in 5; 8 × 256 → 15/20; 8 × 1024 → 19/20 (≈1.3 s). MORE racers made
        // it worse (32 × 64 → 7/20): past the core count they queue instead of
        // overlapping, so rounds are the lever, not width.
        //
        // So this is an exact guard on the invariant — it cannot false-fail
        // against correct code — and a PROBABILISTIC reproducer of the race
        // itself. Sized for the former; the latter is why it is worth its
        // second of runtime.
        const ROUNDS: usize = 1024;
        const EPOCHS: u64 = 8;
        let root = MeshRoot::generate();
        let idv = ids(2);
        let members = [
            (idv[0], "00000000-0000-4000-8000-0000000000da"),
            (idv[1], "00000000-0000-4000-8000-0000000000db"),
        ];
        let authority = root.root_public_sec1();
        let snaps: Vec<Vec<u8>> = (2..2 + EPOCHS)
            .map(|epoch| snapshot_bytes(&root, epoch, &members, &[]))
            .collect();
        let top = 2 + EPOCHS - 1;
        let top_snap = snaps.last().expect("snapshots").clone();

        for round in 0..ROUNDS {
            let state = Arc::new(state_for(&root));
            let barrier = Arc::new(Barrier::new(snaps.len()));
            std::thread::scope(|scope| {
                for snap in &snaps {
                    let (state, barrier) = (Arc::clone(&state), Arc::clone(&barrier));
                    scope.spawn(move || {
                        barrier.wait();
                        state.install(snap, IngestSource::Publish);
                    });
                }
            });

            // The highest epoch can never be refused by install-iff-greater,
            // so it always wins — whatever order the racers landed in.
            assert_eq!(state.epoch(), top, "round {round}: install-iff-greater");
            // ...and what we SERVE is the epoch we admit on. With the commits
            // in separate critical sections a lower epoch's bytes could land
            // last, serving stale membership while gating on the newest.
            match state.fetch(&authority, 0) {
                FetchOutcome::Newer { frame } => assert_eq!(
                    list_in(&frame),
                    top_snap,
                    "round {round}: served bytes must match the installed epoch"
                ),
                other => panic!("round {round}: expected newer, got {other:?}"),
            }
        }
    }

    #[test]
    fn fetch_arms_and_the_unknown_authority_refusal() {
        let root = MeshRoot::generate();
        let idv = ids(1);
        let members = [(idv[0], "00000000-0000-4000-8000-0000000000da")];
        let state = state_for(&root);
        let snap2 = snapshot_bytes(&root, 2, &members, &[]);
        state.install(&snap2, IngestSource::Boot);

        let authority = root.root_public_sec1();
        // Behind → the stored bytes come back verbatim.
        match state.fetch(&authority, 1) {
            FetchOutcome::Newer { frame } => assert_eq!(list_in(&frame), snap2),
            other => panic!("expected newer, got {other:?}"),
        }
        // Current → not-newer. Deny-all boot (0) → newer.
        assert!(matches!(state.fetch(&authority, 2), FetchOutcome::NotNewer));
        assert!(matches!(
            state.fetch(&authority, 0),
            FetchOutcome::Newer { .. }
        ));
        // Ahead → the reconciliation arm.
        assert!(matches!(
            state.fetch(&authority, 3),
            FetchOutcome::SendMeYours
        ));
        // Unknown authority → refused (a claim the pinned anchor can't
        // resolve is never served, never guessed).
        assert!(matches!(
            state.fetch(b"someone else", 1),
            FetchOutcome::Refused { .. }
        ));
    }

    #[test]
    fn directory_about_self_membership_and_prune() {
        let root = MeshRoot::generate();
        let idv = ids(3);
        let (a, b, stranger) = (idv[0], idv[1], idv[2]);
        let members = [
            (a, "00000000-0000-4000-8000-0000000000da"),
            (b, "00000000-0000-4000-8000-0000000000db"),
        ];
        let state = state_for(&root);
        state.install(&snapshot_bytes(&root, 1, &members, &[]), IngestSource::Boot);

        let entry = |id: [u8; 32]| NodeAddr {
            endpoint_id: id.to_vec(),
            services: vec!["presence".into()],
            relay_url: None,
            published_at_unix: 1_800_000_000,
        };

        // About-self holds: a may publish a's entry, not b's.
        state.directory_publish(a, entry(a)).unwrap();
        let err = state.directory_publish(a, entry(b)).unwrap_err();
        assert!(err.contains("about-self"));

        // A non-member peer (revoked between admit and sweep) is refused.
        let err = state
            .directory_publish(stranger, entry(stranger))
            .unwrap_err();
        assert!(err.contains("member"));

        state.directory_publish(b, entry(b)).unwrap();
        assert_eq!(state.directory_list().len(), 2);

        // Epoch advance revoking b prunes b's entry.
        state.install(
            &snapshot_bytes(
                &root,
                2,
                &members,
                &["00000000-0000-4000-8000-0000000000db"],
            ),
            IngestSource::Publish,
        );
        let listing = state.directory_list();
        assert_eq!(listing.len(), 1);
        assert_eq!(listing[0].endpoint_id, a.to_vec());
    }

    #[test]
    fn install_pushes_the_epoch_to_subscribers() {
        let root = MeshRoot::generate();
        let idv = ids(1);
        let members = [(idv[0], "00000000-0000-4000-8000-0000000000da")];
        let state = state_for(&root);
        let mut rx = state.subscribe();
        assert_eq!(*rx.borrow_and_update(), 0);

        state.install(&snapshot_bytes(&root, 1, &members, &[]), IngestSource::Boot);
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), 1);

        // A refused install pushes nothing.
        state.install(
            &snapshot_bytes(&root, 1, &members, &[]),
            IngestSource::Publish,
        );
        assert!(!rx.has_changed().unwrap());
    }

    // The same-bytes re-evaluate (release-readiness T8 D2(b), t8/03).

    const CEILING_SECS: u64 = proxenos_mesh_cert::MEMBER_CERT_MAX_REMAINING_LIFE_SECS
        + proxenos_mesh_cert::MEMBER_CERT_CLOCK_SKEW_SECS;

    fn cert_expiring(
        root: &MeshRoot,
        id: [u8; 32],
        device: &str,
        not_after: u64,
    ) -> proxenos_mesh_cert::DeviceCert {
        let mut p = payload(id, device);
        p.not_after_unix = not_after;
        root.mint(p).unwrap()
    }

    /// Offer `bytes` at an injected clock (the boot file's channel).
    fn offer_at(state: &AgoraState, bytes: &[u8], now: u64) -> InstallOutcome {
        state.gate(
            Intake::Offer {
                bytes,
                source: IngestSource::Boot,
            },
            0,
            None,
            now,
        )
    }

    fn members_of(state: &AgoraState) -> Vec<[u8; 32]> {
        let mut v: Vec<[u8; 32]> = state.shared.read().unwrap().member_ids().copied().collect();
        v.sort_unstable();
        v
    }

    /// The t8/03 pin: a relay whose clock ran behind refuses a cert at install,
    /// then admits it once its clock moves — from the SAME installed bytes, at
    /// the SAME epoch, with the unchanged epoch pushed to subscribers.
    #[test]
    fn a_relay_heals_a_ceiling_drop_on_the_same_bytes() {
        let root = MeshRoot::generate();
        let idv = ids(2);
        let now = crate::boot::now_unix();
        let certs = [
            cert_expiring(
                &root,
                idv[0],
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            // An hour past the ceiling at `now`: the signer's clock leads ours.
            cert_expiring(
                &root,
                idv[1],
                "00000000-0000-4000-8000-0000000000e2",
                now + CEILING_SECS + 3600,
            ),
        ];
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        let state = state_for(&root);
        assert!(matches!(
            offer_at(&state, &snap, now),
            InstallOutcome::Installed { .. }
        ));
        assert!(!state.is_member(&idv[1]), "refused at install");
        let mut rx = state.subscribe();
        let _ = *rx.borrow_and_update();

        assert!(matches!(
            state.reevaluate(now + 3599),
            InstallOutcome::AlreadyCurrent { epoch: 1 }
        ));
        assert!(!state.is_member(&idv[1]));
        assert!(!rx.has_changed().unwrap(), "not due: nothing pushed");

        match state.reevaluate(now + 3600) {
            InstallOutcome::Installed {
                epoch,
                members,
                removed,
            } => {
                assert_eq!((epoch, members), (1, 2));
                assert!(removed.is_empty());
            }
            other => panic!("expected the heal, got {other:?}"),
        }
        assert!(state.is_member(&idv[1]), "healed");
        assert_eq!(state.epoch(), 1, "no new epoch");
        assert_eq!(
            state.installed.read().unwrap().bytes.as_deref(),
            Some(snap.as_slice()),
            "the same installed bytes"
        );
        assert!(rx.has_changed().unwrap(), "the unchanged epoch is pushed");
        assert_eq!(*rx.borrow_and_update(), 1);

        // Healed: nothing left to re-verify.
        assert!(matches!(
            state.reevaluate(now + 7200),
            InstallOutcome::AlreadyCurrent { epoch: 1 }
        ));
    }

    /// The README's lockout: a relay that boots before time sync drops every
    /// member at the boot install, and heals from the boot bytes on the first
    /// tick with a corrected clock — no restart, no new epoch.
    #[test]
    fn a_relay_booted_before_clock_sync_heals_when_the_clock_corrects() {
        let root = MeshRoot::generate();
        let idv = ids(2);
        let members = [
            (idv[0], "00000000-0000-4000-8000-0000000000e1"),
            (idv[1], "00000000-0000-4000-8000-0000000000e2"),
        ];
        let snap = snapshot_bytes(&root, 1, &members, &[]);
        let state = state_for(&root);
        // A 1970 clock: every 30-day cert is decades past the ceiling.
        assert!(matches!(
            offer_at(&state, &snap, 1_000),
            InstallOutcome::Installed { members: 0, .. }
        ));
        assert!(state.membership_is_empty());
        assert!(matches!(
            state.reevaluate(crate::boot::now_unix()),
            InstallOutcome::Installed { members: 2, .. }
        ));
        assert_eq!(members_of(&state).len(), 2);
    }

    /// The heal rebuilds at the new clock, so a cert that EXPIRED since the
    /// install drops in the same pass and is reported in `removed` (the
    /// sweeps' kill list).
    #[test]
    fn a_relay_heal_drops_a_cert_that_expired_since_the_install() {
        let root = MeshRoot::generate();
        let idv = ids(3);
        let now = crate::boot::now_unix();
        let certs = [
            cert_expiring(
                &root,
                idv[0],
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(
                &root,
                idv[1],
                "00000000-0000-4000-8000-0000000000e3",
                now + 60,
            ),
            cert_expiring(
                &root,
                idv[2],
                "00000000-0000-4000-8000-0000000000e2",
                now + CEILING_SECS + 3600,
            ),
        ];
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        let state = state_for(&root);
        offer_at(&state, &snap, now);
        assert!(state.is_member(&idv[1]));
        match state.reevaluate(now + 3600) {
            InstallOutcome::Installed { removed, .. } => assert_eq!(removed, vec![idv[1]]),
            other => panic!("expected the heal, got {other:?}"),
        }
        assert!(state.is_member(&idv[2]) && !state.is_member(&idv[1]));
    }

    /// The re-evaluate builds exactly the set a fresh relay builds from the
    /// same bytes at the same clock.
    #[test]
    fn a_relay_reevaluate_equals_a_fresh_install_at_the_same_clock() {
        let root = MeshRoot::generate();
        let idv = ids(4);
        let now = crate::boot::now_unix();
        let certs = [
            cert_expiring(
                &root,
                idv[0],
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(
                &root,
                idv[1],
                "00000000-0000-4000-8000-0000000000e2",
                now + CEILING_SECS + 3600,
            ),
            cert_expiring(
                &root,
                idv[2],
                "00000000-0000-4000-8000-0000000000e3",
                now + 60,
            ),
            cert_expiring(
                &root,
                idv[3],
                "00000000-0000-4000-8000-0000000000e4",
                now + 30 * 86_400,
            ),
        ];
        let snap = root
            .sign_snapshot(1, &certs, &["00000000-0000-4000-8000-0000000000e4"])
            .unwrap()
            .encode_to_vec();
        let healed = state_for(&root);
        offer_at(&healed, &snap, now);
        assert!(matches!(
            healed.reevaluate(now + 3600),
            InstallOutcome::Installed { .. }
        ));
        let fresh = state_for(&root);
        offer_at(&fresh, &snap, now + 3600);
        assert_eq!(members_of(&healed), members_of(&fresh));
        assert_eq!(members_of(&healed), {
            let mut v = vec![idv[0], idv[1]];
            v.sort_unstable();
            v
        });
        assert_eq!(healed.epoch(), fresh.epoch());
    }

    /// The re-evaluate is reachable only with the INSTALLED bytes: equal-epoch
    /// NEW bytes stay refused by install-iff-greater while a heal is due.
    #[test]
    fn equal_epoch_new_bytes_stay_refused_while_a_relay_heal_is_due() {
        let root = MeshRoot::generate();
        let idv = ids(3);
        let now = crate::boot::now_unix();
        let own = cert_expiring(
            &root,
            idv[0],
            "00000000-0000-4000-8000-0000000000e1",
            now + 30 * 86_400,
        );
        let over = cert_expiring(
            &root,
            idv[1],
            "00000000-0000-4000-8000-0000000000e2",
            now + CEILING_SECS + 3600,
        );
        let snap = root
            .sign_snapshot(1, &[own.clone(), over.clone()], &[])
            .unwrap()
            .encode_to_vec();
        let other = root
            .sign_snapshot(
                1,
                &[
                    own,
                    over,
                    cert_expiring(
                        &root,
                        idv[2],
                        "00000000-0000-4000-8000-0000000000e3",
                        now + 30 * 86_400,
                    ),
                ],
                &[],
            )
            .unwrap()
            .encode_to_vec();
        let state = state_for(&root);
        offer_at(&state, &snap, now);
        assert!(matches!(
            state.gate(
                Intake::Offer {
                    bytes: &other,
                    source: IngestSource::Publish,
                },
                0,
                None,
                now + 3600,
            ),
            InstallOutcome::RollbackRefused {
                current: 1,
                candidate: 1
            }
        ));
        assert!(!state.is_member(&idv[1]));
        assert!(matches!(
            state.reevaluate(now + 3600),
            InstallOutcome::Installed { .. }
        ));
        assert!(state.is_member(&idv[1]) && !state.is_member(&idv[2]));
        assert_eq!(
            state.installed.read().unwrap().bytes.as_deref(),
            Some(snap.as_slice())
        );
    }

    /// A healed cert colliding on a binding refuses the rebuild: the set is
    /// kept and the epoch latched, so later ticks never re-verify those bytes;
    /// a newer install clears the latch.
    #[test]
    fn a_refused_relay_heal_keeps_the_set_and_is_not_retried() {
        let root = MeshRoot::generate();
        let idv = ids(2);
        let now = crate::boot::now_unix();
        let certs = [
            cert_expiring(
                &root,
                idv[0],
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(
                &root,
                idv[1],
                "00000000-0000-4000-8000-0000000000e3",
                now + 30 * 86_400,
            ),
            // The same EndpointId under a second device_uuid, over the
            // ceiling: dropped (not a refusal) at install.
            cert_expiring(
                &root,
                idv[1],
                "00000000-0000-4000-8000-0000000000e4",
                now + CEILING_SECS + 3600,
            ),
        ];
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        let state = state_for(&root);
        offer_at(&state, &snap, now);
        let before = members_of(&state);
        assert!(matches!(
            state.reevaluate(now + 3600),
            InstallOutcome::Invalid { .. }
        ));
        assert_eq!(*state.reevaluate_refused.lock().unwrap(), Some(1));
        assert_eq!(members_of(&state), before, "set kept");

        // The latch, not the bytes, stops the retry: installed bytes that
        // WOULD rebuild cleanly at this epoch are never re-verified.
        let clean = [
            cert_expiring(
                &root,
                idv[0],
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(
                &root,
                idv[1],
                "00000000-0000-4000-8000-0000000000e4",
                now + CEILING_SECS + 3600,
            ),
        ];
        state.installed.write().unwrap().bytes =
            Some(root.sign_snapshot(1, &clean, &[]).unwrap().encode_to_vec());
        assert!(matches!(
            state.reevaluate(now + 3600),
            InstallOutcome::AlreadyCurrent { epoch: 1 }
        ));
        assert!(state.shared.read().unwrap().ceiling_heal_due(now + 3600));

        let snap2 = snapshot_bytes(
            &root,
            2,
            &[(idv[0], "00000000-0000-4000-8000-0000000000e1")],
            &[],
        );
        assert!(matches!(
            offer_at(&state, &snap2, now),
            InstallOutcome::Installed { epoch: 2, .. }
        ));
        assert!(!state.shared.read().unwrap().ceiling_heal_due(u64::MAX));
    }

    /// The skew guard: installed bytes whose epoch is not the installed set's
    /// refuse the heal (latched, set kept) rather than installing a different
    /// epoch outside install-iff-greater.
    #[test]
    fn a_relay_heal_refuses_installed_bytes_of_another_epoch() {
        let root = MeshRoot::generate();
        let idv = ids(2);
        let now = crate::boot::now_unix();
        let certs = [
            cert_expiring(
                &root,
                idv[0],
                "00000000-0000-4000-8000-0000000000e1",
                now + 30 * 86_400,
            ),
            cert_expiring(
                &root,
                idv[1],
                "00000000-0000-4000-8000-0000000000e2",
                now + CEILING_SECS + 3600,
            ),
        ];
        let state = state_for(&root);
        offer_at(
            &state,
            &root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec(),
            now,
        );
        state.installed.write().unwrap().bytes =
            Some(root.sign_snapshot(2, &certs, &[]).unwrap().encode_to_vec());
        assert!(matches!(
            state.reevaluate(now + 3600),
            InstallOutcome::Invalid { .. }
        ));
        assert_eq!(*state.reevaluate_refused.lock().unwrap(), Some(1));
        assert_eq!(state.epoch(), 1);
        assert!(!state.is_member(&idv[1]));
    }
}
