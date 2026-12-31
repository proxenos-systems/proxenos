// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The hosted multi-tenant slot registry (byzantion/10.2, ADR 0028).
//!
//! When `[relay.entitlement]` is set, the single-mesh relay generalizes into an
//! N-slot gate keyed by `root_pub_hash = SHA-256(root_pub_sec1)` — the exact
//! value a verified relay-voucher names (`proxenos_mesh_cert::root_pub_hash`),
//! so the relay-side voucher and the coordinator-side authority claim resolve
//! to the SAME [`MeshSlot`]. A slot IS a per-root [`crate::store::AgoraState`]:
//! its install gate verifies against ITS OWN pinned root, so a mesh-A snapshot
//! can never install into slot B (verify-on-ingest is the isolation fence,
//! routing is a convenience). Everything here is RAM-only (the ZDR guard).
//!
//! Admission is the singular predicate — a valid `tier=paid` voucher for root R
//! AND membership in R's verified snapshot — with two bounded relaxations, both
//! per-slot:
//!
//! - **the warming window**: while a slot's membership set is still empty, it
//!   provisionally admits any voucher-valid connection for `warming_secs` so a
//!   seat can ride a relay connection to (re)publish its snapshot; when the
//!   snapshot installs, the membership sweep evicts the squatters
//!   (`revocation_disconnect`), and if the window lapses still-empty the
//!   provisional admits are dropped (`warming_expired`). Warming admits are
//!   bounded at [`WARMING_MAX_CONCURRENT`] distinct ENDPOINTS (hardening H4 —
//!   bounded concurrency, not a defence of the member). A boot-seeded slot is
//!   pre-filled, so it never warms.
//! - **the entitlement horizon ratchet**: expiry is per-SLOT, not
//!   per-connection (a live iroh connection never re-presents its token). Every
//!   admitted connect ratchets the slot's monotonic horizon to the max voucher
//!   `expires_at`; the sweep disconnects a slot's connections only once
//!   `now > horizon + sweep_slack_secs` (`entitlement_disconnect`).
//!
//! Slot creation is purchase-gated: only the voucher-verified relay path
//! ([`SlotRegistry::get_or_create`]) or the boot seed creates a slot; the
//! coordinator only ever fills existing ones. A (re)created slot's install
//! gate refuses anything BELOW the max epoch EVER installed for its root this
//! process lifetime (hardening H3 — the floor survives prune, NOT restart; the
//! recorded ZDR cost) while still admitting that epoch itself, which is how a
//! returning mesh refills its own recreated slot.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};

use iroh::EndpointId;
use iroh_relay::server::ConnectionId;
use iroh_relay::server::clients::Clients;
use proxenos_ipc::{ConnSide, KeylessAnswer, MembershipView, MeshId};
use proxenos_mesh::coord_server::{
    CoordInstallSink, CoordServerState, InstallDisposition, MAX_HOSTED_LIST_BYTES,
};
use proxenos_mesh_cert::{
    AuthorizedSet, CertPayload, SnapshotPayload, VerifierPolicy, root_pub_hash,
};
use tokio::sync::{Notify, Semaphore};
use tokio::task::{JoinHandle, spawn_blocking};

use crate::events::EventLog;
use crate::passes::{BoxPasses, MeshPasses, Turn, ran};
use crate::sessions::{BOX_EXCHANGE_ROOM, MESH_EXCHANGE_ROOM, Sessions};
use crate::store::{
    AgoraState, DoorDecision, IngestSource, InstallOutcome, Intake, NOT_INCLUDED_REASON,
    SLOT_DETACHED_REASON, SlotFence, not_included, rejected,
};
use crate::waiting::{Offer, Said, WaitingList};

/// Slack past a slot's entitlement horizon before it is eligible for pruning
/// while idle — the RAM-reclaim bound, not a security bound. A never-filled
/// slot is pruned on its warming window lapsing; an idle FILLED slot is kept
/// until its entitlement horizon plus this slack.
const PRUNE_SLACK_SECS: u64 = 7 * 24 * 3600;

/// Maximum concurrent warming admits per slot, counted as DISTINCT ENDPOINTS
/// (byzantion/10.2 hardening H4). `/v1/voucher` is unauthenticated and root
/// keys are semi-public, so a voucher-holder is not the same as a member — and
/// prune→recreate renews the warming window.
///
/// **Bounded concurrency and nothing more** (byzantion/10 audit P2). This is
/// NOT protection for a bootstrapping member, and the earlier text saying it
/// left "a bootstrapping (CGNAT) member a seat beside one squatter" claimed a
/// property no per-slot cap can hold: the voucher is not endpoint-bound and
/// endpoint keys are free, so any cap K is fillable by K minted keys, and a
/// warming slot's membership is empty BY CONSTRUCTION — that emptiness is
/// exactly what admits a voucher-holder — so the relay holds no bit by which it
/// could prefer a real member. Counting endpoints rather than connections only
/// raises the price of filling the window from K connections to K keypairs, and
/// keeps one endpoint's own reconnect from costing it a second seat.
///
/// Two residuals, both recorded in the PRD, both bounded by the window and both
/// only on a MEMBERLESS slot: an attacker harvests ~`warming_secs` of relay
/// transit per prune→recreate cycle, and while it holds the window a real
/// seat's bootstrap is DENIED (`unauthorized: warming window at capacity`)
/// until those admits lapse.
pub const WARMING_MAX_CONCURRENT: usize = 2;

/// Connections one warming slot may hold, across all its seated endpoints.
///
/// The distinct-ENDPOINT count above admits an endpoint that already holds a
/// seat, which is the point — a NAT rebind must not cost its own second seat.
/// But that alone leaves `live` unbounded, and the mechanism is worth stating
/// exactly, because the first draft of this comment got it wrong.
///
/// `iroh_relay::server::clients::Clients::register` does not CLOSE the
/// connection it replaces: it pushes the old client onto an unbounded
/// `inactive` `Vec` and sends it a health frame. Reaping is real but
/// COOPERATIVE — the server keepalive pings an idle client and drops it on a
/// pong timeout, so a genuinely dead rebind IS reclaimed, and `unregister`
/// pops one `inactive` entry when the active connection ends. What none of
/// that bounds is a peer that keeps its replaced connections open on purpose.
/// Our seat accounting follows those same hooks, so `live` follows it too.
///
/// So the ceiling stays, one layer out: `WARMING_MAX_CONCURRENT` endpoints,
/// each allowed one active connection plus one replaced-but-not-yet-unregistered
/// one, which is exactly the honest-actor rebind this admits at all. Nothing is
/// derived from taste — it is the cap times the two states one endpoint can
/// legitimately occupy at once. It also bounds the distinct-count scan, which
/// is O(`live.len()`) under the slot lock on every admit, and would otherwise
/// have gone quadratic in the same connections it failed to bound.
///
/// The time bound was never in question and is not what this adds: `sweep`
/// disconnects EVERY live cid of a lapsed still-empty slot (iroh's `disconnect`
/// searches `inactive` as well as `active`), and `prune` keeps any slot whose
/// `live` is non-empty, so the exposure was always at most `warming_secs` plus
/// a sweep tick. What this bounds is the COUNT inside that window.
///
/// A FILLED slot has ceilings of its own (`record_live`): its connections belong
/// to signed members, and one that already has a connection is seated and loses
/// its oldest where a warming endpoint is refused.
pub const WARMING_MAX_LIVE_CONNS: usize = WARMING_MAX_CONCURRENT * 2;

/// Connections of one mesh that count (rr-operator-2834). A machine holds one at
/// rest and 2 to 4 for a moment when it comes back, so 256 machines may all
/// change connection at once if none holds more than 2.
pub const MESH_MAX_CONNS: usize = 512;

/// Connections of one endpoint that count in one mesh.
pub const ENDPOINT_MAX_CONNS: usize = 8;

/// The hard end for one mesh, the connections marked for closing included. The
/// sweep that closes them is woken at once, so few are marked at a time; this
/// many more mean that it does not keep up.
pub const MESH_HARD_CONNS: usize = MESH_MAX_CONNS + 128;

/// The hard end for one endpoint, the connections marked for closing included.
pub const ENDPOINT_HARD_CONNS: usize = 2 * ENDPOINT_MAX_CONNS;

/// The least time between two heals of one slot, in seconds.
const HEAL_EVERY_SECS: u64 = 60;

/// The least time between two lines of one kind on one mesh, in seconds: on its
/// ceiling, and on its lists that are too large.
const MESH_LINE_SECS: u64 = 60;

/// Why a publish has no answer yet or no place: its certificate pass had no turn in
/// time (the list stays in the queue, [`crate::waiting`]), a newer list took its
/// place, a list of its mesh waits already, there is no room to wait, its pass
/// panicked, or agora is stopping.
const BUSY_REASON: &str = "busy: the coordinator has no room for this list now";

/// Certificates in one list that a member publishes to a hosted slot. A pass takes
/// its time by their number.
pub const MAX_LIST_CERTS: usize = 2048;

/// Bytes of one list that a member publishes to a hosted slot. Asked before the list
/// is decoded.
pub const MAX_LIST_BYTES: usize = MAX_HOSTED_LIST_BYTES;

/// Why a publish was refused for good that is past either bound.
pub(crate) const TOO_LARGE_REASON: &str =
    "too large: a hosted relay takes a list of at most 2048 certificates and 1 MiB";

/// The key that relayed dials are counted under when no slot can place their
/// endpoint. No root key hashes to it.
const UNPLACED: [u8; 32] = [0; 32];

/// One live relay connection of a slot.
#[derive(Debug, Clone, Copy)]
struct Seat {
    endpoint: [u8; 32],
    /// The order of admission in this slot.
    nth: u64,
    /// Marked for closing by a newer connection. The next sweep closes it; until
    /// then it counts toward the hard ends only.
    closing: bool,
}

/// One tenant's slot: a per-root install gate + serving state, its entitlement
/// horizon, and its live relay connections. See the module docs.
pub struct MeshSlot {
    /// Itself, for the passes that run beside the runtime's workers.
    me: Weak<MeshSlot>,
    root_pub_hash: [u8; 32],
    /// The per-slot install gate + coordinator serving state, pinned to this
    /// slot's root. THE isolation unit — its install verifies against this root.
    state: Arc<AgoraState>,
    /// The monotonic entitlement horizon: `max` presented voucher `expires_at`.
    horizon: AtomicU64,
    /// Wall-clock seconds at creation — the warming window origin.
    created_at: u64,
    /// The registry's warming window, kept so the slot can say on its own
    /// whether it is due for reclaim ([`MeshSlot::due_for_reclaim`]).
    warming_secs: u64,
    /// The operator's boot-seeded slot is pre-filled at startup and NEVER warms
    /// (membership bootstrap; SIGHUP-preserved; never pruned).
    boot_seeded: bool,
    /// This slot's live relay connections.
    live: Mutex<HashMap<ConnectionId, Seat>>,
    /// The number of the next connection, taken under `live`.
    next_seat: AtomicU64,
    /// When the last line on this mesh's ceiling was written, and how often the
    /// ceiling was met since.
    ceiling_line: Mutex<(u64, u64)>,
    /// The same for its lists that were too large.
    too_large_line: Mutex<(u64, u64)>,
    /// Whose turn it is to verify a list for this mesh.
    passes: MeshPasses,
    /// The published list that waits for its turn.
    waiting: WaitingList,
    /// Room for what this mesh's coordinator sessions read and send at the same time.
    exchanges: Arc<Semaphore>,
    /// When the last heal's pass started ([`HEAL_EVERY_SECS`]).
    last_heal: AtomicU64,
    /// One place, for the heal that waits for its turn or runs.
    heal: Arc<Semaphore>,
    /// Set by [`SlotRegistry::prune`] when this slot leaves the registry map,
    /// under the SAME `live` lock the admission recorders take. A pruned slot
    /// survives only as an `Arc` some racing caller already resolved; the
    /// sweep iterates the registry map and can never reach it again, so
    /// anything seated or installed here would be invisible forever. Every
    /// path that would give a detached slot new work refuses it.
    detached: AtomicBool,
    /// Set by a prune tick that found this slot due for reclaim but its
    /// decision busy (owed t9/47): every new intake on a slot still due then
    /// refuses as detached BEFORE it takes the decision lock, so the
    /// decisions in flight drain and the next tick gets the lock. Cleared by
    /// a tick that finds the slot no longer due. The tick reads "due" while a
    /// decision may be changing it, so an intake re-reads it
    /// ([`MeshSlot::reclaim_pending`]).
    prune_pending: AtomicBool,
    events: Arc<EventLog>,
    /// Fired on every successful install so the run loop sweeps promptly
    /// (sweep-on-fill for squatters; per-slot revocation).
    wake: Arc<Notify>,
    /// The registry's process-lifetime `root_pub_hash → max epoch ever
    /// installed` map (hardening H3), shared by every slot: read as this
    /// slot's install floor, advanced on every successful install, NEVER
    /// cleared by prune.
    epoch_floors: Arc<Mutex<HashMap<[u8; 32], u64>>>,
}

impl MeshSlot {
    /// A fresh slot wired to its registry's shared pieces (policy, event
    /// sink, sweep wake, and the process-lifetime epoch-floor map).
    fn new(
        registry: &SlotRegistry,
        root_pub_hash: [u8; 32],
        root_pub_sec1: Vec<u8>,
        now: u64,
        boot_seeded: bool,
    ) -> Arc<Self> {
        let state = Arc::new(AgoraState::new(
            root_pub_sec1,
            registry.policy,
            Arc::new(RwLock::new(AuthorizedSet::default())),
        ));
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            root_pub_hash,
            state,
            horizon: AtomicU64::new(0),
            created_at: now,
            warming_secs: registry.warming_secs,
            boot_seeded,
            live: Mutex::new(HashMap::new()),
            next_seat: AtomicU64::new(0),
            ceiling_line: Mutex::new((0, 0)),
            too_large_line: Mutex::new((0, 0)),
            passes: MeshPasses::new(registry.passes.clone()),
            waiting: WaitingList::default(),
            exchanges: Arc::new(Semaphore::new(MESH_EXCHANGE_ROOM)),
            last_heal: AtomicU64::new(0),
            heal: Arc::new(Semaphore::new(1)),
            detached: AtomicBool::new(false),
            prune_pending: AtomicBool::new(false),
            events: registry.events.clone(),
            wake: registry.wake.clone(),
            epoch_floors: registry.epoch_floors.clone(),
        })
    }

    /// This slot's key (`SHA-256(root_pub_sec1)`).
    pub fn root_pub_hash(&self) -> [u8; 32] {
        self.root_pub_hash
    }

    /// The composed coordinator serving state (fed to `coord_server::dispatch`).
    pub fn coord_state(&self) -> Arc<CoordServerState> {
        self.state.coord_state()
    }

    /// Its room for the large requests and the directory answers of its sessions.
    pub(crate) fn exchanges(&self) -> Arc<Semaphore> {
        self.exchanges.clone()
    }

    /// Ratchet the entitlement horizon forward: `horizon = max(horizon,
    /// expires_at)`. Lock-free, commutative, idempotent — concurrent admits
    /// converge to the true max.
    pub fn ratchet(&self, expires_at: u64) {
        self.horizon.fetch_max(expires_at, Ordering::AcqRel);
    }

    /// The current entitlement horizon.
    pub fn horizon(&self) -> u64 {
        self.horizon.load(Ordering::Acquire)
    }

    /// Whether `id` is a member of this slot's mesh now.
    pub fn is_member(&self, id: &[u8; 32]) -> bool {
        self.state.is_member(id)
    }

    /// [`is_member`](Self::is_member) at an instant the caller already holds.
    pub fn is_member_at(&self, id: &[u8; 32], now: u64) -> bool {
        self.state.is_member_at(id, now)
    }

    /// Whether [`SlotRegistry::prune`] has dropped this slot from the registry.
    /// A detached slot is unreachable by the sweep, so it takes no new
    /// connections and no new installs; the caller re-resolves.
    pub fn detached(&self) -> bool {
        self.detached.load(Ordering::Acquire)
    }

    /// This slot's live relay connection count. NOT the warming cap's input:
    /// that counts DISTINCT ENDPOINTS over the same map, so an endpoint's
    /// second connection raises this and not the cap.
    pub fn live_conn_count(&self) -> usize {
        self.live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// The next connection's seat. The caller holds `live`.
    fn seat(&self, endpoint: [u8; 32]) -> Seat {
        Seat {
            endpoint,
            nth: self.next_seat.fetch_add(1, Ordering::Relaxed),
            closing: false,
        }
    }

    /// Say that this mesh refused a member's connection for its ceiling: a line
    /// the first time, then at most one in [`MESH_LINE_SECS`], with the count
    /// since the last. No endpoint and no mesh is named (the event stream has
    /// both).
    pub(crate) fn log_ceiling(&self, now: u64) {
        if let Some(count) = line_due(&self.ceiling_line, now) {
            tracing::warn!(target: "agora", count, "mesh_at_capacity");
        }
    }

    /// The warming predicate: not boot-seeded, membership still empty, and
    /// inside the window. A boot-seeded slot is pre-filled ⇒ never empty ⇒ never
    /// warms; a poisoned membership lock reports non-empty (fail closed — a
    /// corrupt slot never enters the relaxed admission). Nor does a slot warm
    /// at `now == 0`, a clock that cannot be read: every window is open then.
    ///
    /// Empty is judged without the clock: a filled slot whose members have all
    /// lapsed does not warm again.
    pub fn is_warming(&self, now: u64, warming_secs: u64) -> bool {
        now != 0
            && !self.boot_seeded
            && self.state.membership_is_empty()
            && now < self.created_at.saturating_add(warming_secs)
    }

    /// Whether this slot's entitlement horizon has lapsed past `slack` — the
    /// ONE spelling, shared by [`SlotRegistry::sweep`] and by session
    /// admission, so the plane that tears a connection down and the plane that
    /// lets one in cannot disagree about what "paid up" means.
    ///
    /// `horizon == 0` is deliberately NOT lapsed: that is a slot no voucher
    /// has been presented against yet — the boot-seeded operator slot before
    /// its first member connects. Only a horizon that once advanced can expire.
    pub fn entitlement_lapsed(&self, now: u64, slack_secs: u64) -> bool {
        let horizon = self.horizon();
        horizon > 0 && now > horizon.saturating_add(slack_secs)
    }

    /// Whether this slot is due for reclaim at `now`: empty past its warming
    /// window, or its entitlement horizon lapsed past `PRUNE_SLACK_SECS`. The
    /// ONE spelling, shared by [`SlotRegistry::prune`] and by the intakes'
    /// read of the mark.
    fn due_for_reclaim(&self, now: u64) -> bool {
        let empty_past_window = self.state.membership_is_empty()
            && now >= self.created_at.saturating_add(self.warming_secs);
        empty_past_window || self.entitlement_lapsed(now, PRUNE_SLACK_SECS)
    }

    /// Owed t9/47's mark as an intake reads it: set by a tick that found this
    /// slot due while its decision was busy, AND the slot still one prune
    /// would reclaim at the intake's `now`: no live connection, and due. The
    /// decision the tick could not wait for may have filled the slot, a
    /// voucher may have moved its horizon, or a connection may have been
    /// seated since, so the mark alone is not a reason to refuse.
    ///
    /// Both reads are made under ONE hold of `live`, as prune makes them
    /// (lock order: `live`, then the membership). Read apart, a connection
    /// seated after the first and a membership emptied before the second
    /// combine into a slot prune never sees, and refuse an intake on a slot
    /// prune would keep.
    fn reclaim_pending(&self, now: u64) -> bool {
        if !self.prune_pending.load(Ordering::Acquire) {
            return false;
        }
        let live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        let idle = live.is_empty();
        #[cfg(test)]
        self.state.stage(crate::store::Stage::ReclaimBetweenReads);
        idle && self.due_for_reclaim(now)
    }

    /// May `peer` hold a session on this slot right now? The singular
    /// admission predicate, and the same closure the coord router binds with
    /// and re-checks against:
    ///
    /// the slot is still registered, AND its entitlement has not lapsed, AND
    /// (`peer` is a member OR the slot is warming).
    ///
    /// The entitlement conjunct is what `is_member || is_warming` was missing.
    /// `verify_voucher` runs only on the relay plane, and the sweep's kill list
    /// comes from `slot.live`, which only relay admission writes — so a coord
    /// session on a direct or holepunched path was never gated on payment at
    /// all, and Phase 2's only teardown trigger was an epoch advance, which
    /// entitlement lapse does not cause. A lapsed mesh could fetch, publish and
    /// receive notifies indefinitely, for free.
    pub fn admits_session(
        &self,
        peer: &[u8; 32],
        now: u64,
        warming_secs: u64,
        slack_secs: u64,
    ) -> bool {
        !self.detached()
            && !self.entitlement_lapsed(now, slack_secs)
            && (self.is_member_at(peer, now) || self.is_warming(now, warming_secs))
    }

    /// Whether a relayed dial from `peer` may be counted in this slot's mesh
    /// before its handshake: `peer` is a member, or the slot warms and a relay
    /// connection of `peer` is seated in it. Narrower than
    /// [`admits_session`](Self::admits_session) while the slot warms, where that
    /// one asks nothing of `peer`: here the mesh whose voucher let `peer` onto
    /// the relay is what counts.
    fn counts_relayed(
        &self,
        peer: &[u8; 32],
        now: u64,
        warming_secs: u64,
        slack_secs: u64,
    ) -> bool {
        self.admits_session(peer, now, warming_secs, slack_secs)
            && (self.is_member_at(peer, now)
                || self
                    .live
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .values()
                    .any(|seat| seat.endpoint == *peer))
    }

    /// Per-slot install: the AgoraState gate wholesale (verify-against-pinned-
    /// root + install-iff-greater), under the max epoch EVER installed for
    /// this root this process lifetime as a REPLAY floor (hardening H3 — a
    /// slot recreated after a prune refuses a revoked ex-member's retained
    /// stale snapshot, which necessarily predates its own revocation, while
    /// the mesh's live epoch still refills the slot; the floor resets only at
    /// process restart, recorded as the ZDR cost),
    /// then the empty→non-empty `slot_filled` telemetry and a sweep wake (a
    /// fill evicts squatters; a revocation sweeps — both ride the run loop's
    /// next sweep, bounded by one `sweep_secs`).
    fn install(&self, bytes: &[u8], source: IngestSource) -> InstallOutcome {
        self.install_by(
            Intake::Offer { bytes, source },
            None,
            crate::boot::now_unix(),
        )
    }

    /// The slot's same-bytes re-evaluate ([`AgoraState::reevaluate`]) through
    /// the same tail as an install: a detached slot refuses, and a heal that
    /// fills an empty slot (a boot install whose clock dropped every cert)
    /// reports `slot_filled` and wakes the sweep. The epoch does not move, so
    /// the floor does not either.
    fn reevaluate(&self, now: u64) -> InstallOutcome {
        self.install_by(Intake::Reevaluate, None, now)
    }

    /// Whether a heal at `now` would verify anything, and none started in the
    /// last [`HEAL_EVERY_SECS`]. Asking costs no certificate pass.
    fn heal_due(&self, now: u64) -> bool {
        // `abs_diff`: a clock set back must not put the next heal off for good.
        self.state.heal_due(now)
            && now.abs_diff(self.last_heal.load(Ordering::Acquire)) >= HEAL_EVERY_SECS
    }

    /// Start this slot's heal beside the runtime's workers, if one is due at
    /// `now` and none waits or runs. It takes its turn in the order of asking, as
    /// a publish does, and asks everything again then, at `clock`'s time: a newer
    /// list may have settled it, or a tick may have marked the slot for reclaim.
    /// A heal that installs wakes the sweep, as every install does.
    ///
    /// It holds no list, so its wait has no limit of its own. The order bounds
    /// it: ahead of it in the box's queue is one pass of each other mesh at most.
    /// Prune keeps the slot for as long as it waits.
    fn start_heal(
        &self,
        now: u64,
        clock: impl Fn() -> u64 + Send + 'static,
    ) -> Option<JoinHandle<InstallOutcome>> {
        if self.refused_detached(now).is_some() || !self.heal_due(now) {
            return None;
        }
        let slot = self.me.upgrade()?;
        let only = self.heal.clone().try_acquire_owned().ok()?;
        Some(tokio::spawn(async move {
            let turn = slot.passes.next().await;
            let now = clock();
            if let Some(refused) = slot.refused_detached(now) {
                return refused;
            }
            if turn.is_none() || !slot.heal_due(now) {
                return InstallOutcome::AlreadyCurrent {
                    epoch: slot.state.epoch(),
                };
            }
            slot.last_heal.store(now, Ordering::Release);
            let epoch = slot.state.epoch();
            let pass = spawn_blocking(move || {
                let _held = (turn, only);
                slot.reevaluate(now)
            });
            ran(pass.await).unwrap_or(InstallOutcome::AlreadyCurrent { epoch })
        }))
    }

    /// The refusal of a slot that prune has dropped, or marked for it.
    fn refused_detached(&self, now: u64) -> Option<InstallOutcome> {
        (self.detached() || self.reclaim_pending(now)).then(|| InstallOutcome::Invalid {
            reason: SLOT_DETACHED_REASON.to_string(),
        })
    }

    /// What can be said about a member's list before its certificate pass. `Ok`:
    /// only the pass can say; what the root signed, and its hash.
    fn publish_early(
        &self,
        bytes: &[u8],
        now: u64,
    ) -> Result<(SnapshotPayload, [u8; 32]), InstallOutcome> {
        if let Some(refused) = self.refused_detached(now) {
            return Err(refused);
        }
        self.state
            .offer_early(bytes, IngestSource::Publish, &self.fence())
    }

    /// Whether a member's list may wait for its turn: the cheap questions, its size
    /// among them, then the number of its certificates, then whether this list has
    /// failed its pass just now. An empty slot has one place too, so a list that does
    /// not name its publisher never takes it; the gate's own look at the verified
    /// list is the one that counts.
    fn publish_offer(
        &self,
        publisher: [u8; 32],
        bytes: Vec<u8>,
        now: u64,
    ) -> Result<Offer, InstallOutcome> {
        let early = match self.publish_early(&bytes, now) {
            Ok((signed, _)) if signed.certs.len() > MAX_LIST_CERTS => Err(too_large()),
            early => early,
        };
        if let Err(InstallOutcome::Invalid { reason }) = &early
            && reason == TOO_LARGE_REASON
        {
            self.list_too_large(now);
        }
        let (signed, payload) = early?;
        if self.state.membership_is_empty() && !names(&signed, &publisher) {
            return Err(not_included(IngestSource::Publish, signed.epoch));
        }
        if let Some(reason) = self.waiting.failed_before(&payload) {
            return Err(InstallOutcome::Invalid { reason });
        }
        Ok(Offer {
            payload,
            epoch: signed.epoch,
            publishers: vec![publisher],
            bytes,
        })
    }

    /// Why a list past either bound is refused. Every machine that has such a list
    /// sends it again, a machine of an older version at each of its polls and a machine
    /// of a newer version about once a minute, so not each of them gets a line.
    pub(crate) fn list_too_large(&self, now: u64) -> String {
        let (source, reason) = (IngestSource::Publish, TOO_LARGE_REASON);
        if let Some(count) = line_due(&self.too_large_line, now) {
            tracing::warn!(target: "agora", source = %source, reason = %reason, count, "snapshot_rejected");
        }
        reason.to_string()
    }

    /// Queue for this mesh's turn with whatever list has the mesh's place then. The
    /// pass runs beside the runtime's workers with its turn moved into it (owed
    /// t9/95), and needs no publisher that still waits.
    fn queue_for_a_turn(self: Arc<Self>) {
        let place = Place(Some(self.clone()));
        tokio::spawn(async move {
            let turn = self.passes.next().await;
            let (Some((offer, said)), Some(turn)) = (place.take(), turn) else {
                return;
            };
            let pass = spawn_blocking(move || {
                let outcome = {
                    let _turn = turn;
                    self.publish_in_turn(&offer, crate::boot::now_unix())
                };
                said.send_replace(Some(disposition(outcome)));
            });
            if let Err(e) = pass.await
                && e.is_panic()
            {
                tracing::warn!(target: "agora", error = %e, "coord task panicked");
            }
        });
    }

    /// A member's list, with its turn held: the cheap questions once more, since
    /// another copy or a newer list may have been installed while this one
    /// waited, or a copy may have failed its pass; then the gate.
    fn publish_in_turn(&self, offer: &Offer, now: u64) -> InstallOutcome {
        if let Err(decided) = self.publish_early(&offer.bytes, now) {
            return decided;
        }
        if let Some(reason) = self.waiting.failed_before(&offer.payload) {
            return InstallOutcome::Invalid { reason };
        }
        let (bytes, source) = (&offer.bytes[..], IngestSource::Publish);
        let publishers = Some(&offer.publishers[..]);
        let outcome = self.install_by(Intake::Offer { bytes, source }, publishers, now);
        // Only what is wrong with the list itself holds for its next publisher too.
        if let InstallOutcome::Invalid { reason } = &outcome
            && ![SLOT_DETACHED_REASON, NOT_INCLUDED_REASON].contains(&reason.as_str())
        {
            self.waiting.remember_failed(offer.payload, reason.clone());
        }
        outcome
    }

    /// Wait for a turn to verify a list of `bytes` ([`MeshPasses::wait`]).
    pub(crate) async fn turn(&self, bytes: usize) -> Option<Turn> {
        self.passes.wait(bytes).await
    }

    /// The slot's ONE gate entrance — [`install`](Self::install),
    /// [`reevaluate`](Self::reevaluate) and an inbound publish all land here —
    /// attributing an offered candidate to its publishers.
    ///
    /// `publishers` is `Some` only for an inbound coord `Publish`, and carries
    /// H3's self-inclusion requirement into the gate: while this slot's
    /// membership is EMPTY, a snapshot that holds none of those who sent it is
    /// refused (byzantion/10.5.0). The boot seed and any
    /// internal path pass `None` — a slot pre-filled by the operator has no
    /// publisher to include.
    fn install_by(
        &self,
        intake: Intake<'_>,
        publishers: Option<&[[u8; 32]]>,
        now: u64,
    ) -> InstallOutcome {
        // A detached slot takes no installs. `epoch_floors` is SHARED across
        // every slot for a root, so an install here would advance the floor
        // that the live, registry-resident slot for the same root gates on,
        // from a membership set nothing will ever sweep. The refusal reuses
        // `Invalid`, which is `InstallDisposition`'s existing vocabulary for
        // "the snapshot may be fine, this publish is not" — the phase adds no
        // wire surface.
        //
        // This check is early and cheap; the exact one is the gate's, under
        // the decision lock prune also takes (the fence), which also reads
        // and advances the floor.
        if let Some(refused) = self.refused_detached(now) {
            return refused;
        }
        let was_empty = self.state.membership_is_empty();
        let outcome = self
            .state
            .gate_fenced(intake, 0, Some(&self.fence()), publishers, now);
        if let InstallOutcome::Installed { .. } = &outcome {
            if was_empty && !self.state.membership_is_empty() {
                self.events
                    .emit_slot("slot_filled", None, None, Some(self.root_pub_hash), None);
            }
            self.waiting.forget_failed();
            self.wake.notify_one();
        }
        outcome
    }
}

impl MeshSlot {
    /// This slot's registration flag and its root's floor, for the gate's
    /// serialized decision.
    fn fence(&self) -> SlotFence<'_> {
        SlotFence {
            detached: &self.detached,
            floors: &self.epoch_floors,
            key: self.root_pub_hash,
        }
    }

    /// The door's steps 5 to 7 alone ([`AgoraState::door_early`]): its answer if
    /// they have one, `None` if the offer needs the certificate pass.
    pub(crate) fn door_early(
        &self,
        bytes: &[u8],
        submitter: [u8; 32],
        now: u64,
    ) -> Option<DoorDecision> {
        if self.reclaim_pending(now) {
            return Some(DoorDecision::Refused(
                crate::door::DoorRefusal::SlotDetached,
            ));
        }
        self.state.door_early(bytes, submitter, &self.fence()).err()
    }

    /// The door's offer into this slot ([`AgoraState::door_gate`]): an
    /// existing, filled slot only. A commit wakes the sweep, which evicts the
    /// members the new set removed; it never fills, so `slot_filled` cannot
    /// follow.
    pub(crate) fn door_offer(&self, bytes: &[u8], submitter: [u8; 32], now: u64) -> DoorDecision {
        // A slot marked for reclaim, and still due, takes no new decision
        // (owed t9/47).
        if self.reclaim_pending(now) {
            return DoorDecision::Refused(crate::door::DoorRefusal::SlotDetached);
        }
        // No early "detached" or "filled" check, here or in the door's
        // `decide`: the gate's step 5 reads both under the decision lock,
        // "still registered" first, so a pruned slot (empty or not) is
        // counted once, as `SlotDetached`.
        let decision = self.state.door_gate(bytes, submitter, &self.fence(), now);
        if matches!(decision, DoorDecision::Installed { .. }) {
            self.waiting.forget_failed();
            self.wake.notify_one();
        }
        decision
    }
}

/// The install sink so an inbound coordinator `Publish` for this slot routes
/// through its own pinned gate (byzantion/10.2 — the per-slot third
/// [`CoordInstallSink`], never crossing slots).
#[async_trait::async_trait]
impl CoordInstallSink for MeshSlot {
    async fn publish(&self, peer: MeshId, bytes: Vec<u8>) -> InstallDisposition {
        // The publisher is threaded in: an EMPTY slot is warming, so the
        // router bound this connection on the warming relaxation rather than
        // on membership, and only the snapshot itself can say whether this
        // peer belongs (H3, byzantion/10.5.0).
        let offer = match self.publish_offer(peer, bytes, crate::boot::now_unix()) {
            Ok(offer) => offer,
            Err(decided) => return disposition(decided),
        };
        let Some(slot) = self.me.upgrade() else {
            return InstallDisposition::Invalid {
                reason: SLOT_DETACHED_REASON.to_string(),
            };
        };
        let busy = || disposition(rejected(IngestSource::Publish, BUSY_REASON.to_string()));
        let Some(entered) = self.waiting.enter(offer, &self.passes) else {
            return busy();
        };
        if entered.queue {
            slot.queue_for_a_turn();
        }
        let first = entered.heard.first;
        match self.waiting.answer(entered.heard).await {
            // The list was installed once, for the one who brought it.
            Some(InstallDisposition::Installed { epoch }) if !first => {
                InstallDisposition::AlreadyCurrent { epoch }
            }
            Some(said) => said,
            None => busy(),
        }
    }
}

/// The queue's hold on a mesh's place. A runtime that is stopping drops the queue
/// before the turn came, or without running it at all: that gives the place up, and
/// the list's publishers hear "busy".
struct Place(Option<Arc<MeshSlot>>);

impl Place {
    fn take(mut self) -> Option<(Offer, Said)> {
        // Not left to the drop: the next list may have the place by then.
        self.0.take()?.waiting.take()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if let Some(slot) = self.0.take() {
            slot.waiting.take();
        }
    }
}

/// Count one more reason for a line. `Some`: the line is due, with the count since
/// the last one.
pub(crate) fn line_due(line: &Mutex<(u64, u64)>, now: u64) -> Option<u64> {
    let mut line = line.lock().unwrap_or_else(PoisonError::into_inner);
    line.1 += 1;
    if now.abs_diff(line.0) < MESH_LINE_SECS {
        return None;
    }
    Some(std::mem::replace(&mut *line, (now, 0)).1)
}

/// The refusal of a list past either bound. The slot writes its line.
pub(crate) fn too_large() -> InstallOutcome {
    InstallOutcome::Invalid {
        reason: TOO_LARGE_REASON.to_string(),
    }
}

/// Whether a list holds a certificate for `id`, by its own words: nothing of the
/// certificate is verified.
fn names(list: &SnapshotPayload, id: &[u8; 32]) -> bool {
    use prost::Message as _;
    let certs = list.certs.iter();
    certs
        .filter_map(|cert| CertPayload::decode(&*cert.payload).ok())
        .any(|cert| cert.endpoint_id == id)
}

fn disposition(outcome: InstallOutcome) -> InstallDisposition {
    match outcome {
        InstallOutcome::Installed { epoch, .. } => InstallDisposition::Installed { epoch },
        InstallOutcome::AlreadyCurrent { epoch } => InstallDisposition::AlreadyCurrent { epoch },
        InstallOutcome::RollbackRefused { current, candidate } => {
            InstallDisposition::RollbackRefused { current, candidate }
        }
        InstallOutcome::Invalid { reason } => InstallDisposition::Invalid { reason },
    }
}

/// One connection disconnected by a sweep — the return value the run loop logs
/// and the tests assert against (mirrors `MeshAccessControl::sweep`'s shape).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SweptConn {
    /// The endpoint disconnected.
    pub endpoint: [u8; 32],
    /// The EXACT connection disconnected. `live` is keyed by connection, and
    /// one endpoint can hold several — on this slot or on another one — so the
    /// sweep's unit is the connection, never the endpoint.
    pub conn: ConnectionId,
    /// The owning slot's key.
    pub slot: [u8; 32],
    /// The JSONL kind emitted (`entitlement_disconnect` / `warming_expired` /
    /// `revocation_disconnect` / `ceiling_disconnect`).
    pub reason: &'static str,
    /// Whether a live relay connection was actually found and closed.
    pub found: bool,
}

/// How many connections a sweep closed, for its line in the journal. A close at a
/// ceiling is left out: a machine that comes back over and over would write a line
/// each time. The event stream has each of them.
pub(crate) fn closes_to_log(swept: &[SweptConn]) -> usize {
    swept
        .iter()
        .filter(|s| s.found && s.reason != "ceiling_disconnect")
        .count()
}

/// The N-slot registry. See the module docs.
pub struct SlotRegistry {
    slots: RwLock<HashMap<[u8; 32], Arc<MeshSlot>>>,
    /// Connection → owning slot key, for O(1) `on_disconnect` attribution.
    conn_index: Mutex<HashMap<ConnectionId, [u8; 32]>>,
    policy: VerifierPolicy,
    warming_secs: u64,
    sweep_slack_secs: u64,
    events: Arc<EventLog>,
    /// Woken on any slot install, so the run loop sweeps promptly.
    wake: Arc<Notify>,
    /// The meshes in which a connection was marked for closing since the last
    /// [`sweep_marked`](Self::sweep_marked).
    marked: Mutex<HashSet<[u8; 32]>>,
    /// Woken on every such mark.
    marked_wake: Arc<Notify>,
    /// Process-lifetime `root_pub_hash → max epoch ever installed` (hardening
    /// H3). NEVER cleared — [`prune`](Self::prune) drops the slot, not the
    /// memory — so a recreated slot's install gate floors at the epoch the
    /// pruned one reached (a stale self-including snapshot cannot re-seed
    /// it). Honest limit: this survives PRUNE, not process RESTART — a hosted
    /// relay's revocation view is best-effort and resets at restart (the ZDR
    /// cost); the SEAT's own admission, not the relay's, is the security
    /// boundary.
    epoch_floors: Arc<Mutex<HashMap<[u8; 32], u64>>>,
    /// The box's share of certificate passes, over all slots.
    passes: BoxPasses,
    /// The box's room for what coordinator sessions read and send, over all slots.
    exchanges: Arc<Semaphore>,
    /// The box's coordinator sessions. They outlive the endpoint that took them.
    sessions: Arc<Sessions>,
}

impl std::fmt::Debug for SlotRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // MembershipView requires Debug; the slots hold non-Debug serving state,
        // so print shape only, never the membership.
        let n = self.slots.read().map(|m| m.len()).unwrap_or(0);
        f.debug_struct("SlotRegistry")
            .field("slots", &n)
            .field("warming_secs", &self.warming_secs)
            .field("sweep_slack_secs", &self.sweep_slack_secs)
            .finish_non_exhaustive()
    }
}

impl SlotRegistry {
    /// A fresh, empty registry (no slots until a voucher or the boot seed
    /// creates one).
    pub fn new(
        policy: VerifierPolicy,
        warming_secs: u64,
        sweep_slack_secs: u64,
        events: Arc<EventLog>,
    ) -> Self {
        Self {
            slots: RwLock::new(HashMap::new()),
            conn_index: Mutex::new(HashMap::new()),
            policy,
            warming_secs,
            sweep_slack_secs,
            events,
            wake: Arc::new(Notify::new()),
            marked: Mutex::new(HashSet::new()),
            marked_wake: Arc::new(Notify::new()),
            epoch_floors: Arc::new(Mutex::new(HashMap::new())),
            passes: BoxPasses::for_this_box(),
            exchanges: Arc::new(Semaphore::new(BOX_EXCHANGE_ROOM)),
            sessions: Arc::default(),
        }
    }

    /// The box's coordinator sessions.
    pub(crate) fn sessions(&self) -> &Arc<Sessions> {
        &self.sessions
    }

    /// The box's room for the large requests and the directory answers of all
    /// coordinator sessions.
    pub(crate) fn exchanges(&self) -> Arc<Semaphore> {
        self.exchanges.clone()
    }

    /// The sweep wake — the run loop awaits this to sweep promptly on an install.
    pub fn wake_handle(&self) -> Arc<Notify> {
        self.wake.clone()
    }

    /// Woken when a connection is marked for closing: the run loop then sweeps the
    /// meshes concerned ([`sweep_marked`](Self::sweep_marked)).
    pub fn marked_handle(&self) -> Arc<Notify> {
        self.marked_wake.clone()
    }

    /// The configured warming window (seconds) — the coord router's session
    /// admission recheck needs it alongside a slot's `is_warming`.
    pub fn warming_secs(&self) -> u64 {
        self.warming_secs
    }

    /// The configured sweep slack (seconds) — the grace past a slot's
    /// entitlement horizon. The coord router's admission closure needs it for
    /// the same reason: it evaluates [`MeshSlot::admits_session`], and both
    /// planes must read the same lapse bound.
    pub fn sweep_slack_secs(&self) -> u64 {
        self.sweep_slack_secs
    }

    /// PURCHASE-GATED registration: get the slot for `root_pub_sec1`, creating
    /// it (empty, warming) if absent. Called ONLY from the voucher-verified
    /// relay path. Idempotent; `slot_created` fires exactly once per key.
    pub fn get_or_create(&self, root_pub_sec1: &[u8], now: u64) -> Arc<MeshSlot> {
        let key = root_pub_hash(root_pub_sec1);
        {
            let m = self.slots.read().unwrap_or_else(PoisonError::into_inner);
            if let Some(s) = m.get(&key) {
                return s.clone();
            }
        }
        let (slot, created) = {
            let mut w = self.slots.write().unwrap_or_else(PoisonError::into_inner);
            match w.get(&key) {
                Some(s) => (s.clone(), false),
                None => {
                    let s = MeshSlot::new(self, key, root_pub_sec1.to_vec(), now, false);
                    w.insert(key, s.clone());
                    (s, true)
                }
            }
        };
        if created {
            self.events
                .emit_slot("slot_created", None, None, Some(key), None);
        }
        slot
    }

    /// Pre-create + pre-fill the operator's boot-seeded slot (membership
    /// bootstrap; never warms, SIGHUP-preserved, never pruned). Returns the
    /// install outcome so the run loop bails on a bad boot file exactly as the
    /// single-mesh path does. Idempotent on SIGHUP (`slot_created` fires once).
    pub fn seed_boot_slot(
        &self,
        root_pub_sec1: &[u8],
        boot_bytes: &[u8],
        now: u64,
    ) -> InstallOutcome {
        let key = root_pub_hash(root_pub_sec1);
        let (slot, created) = {
            let mut w = self.slots.write().unwrap_or_else(PoisonError::into_inner);
            match w.get(&key) {
                Some(s) => (s.clone(), false),
                None => {
                    let s = MeshSlot::new(self, key, root_pub_sec1.to_vec(), now, true);
                    w.insert(key, s.clone());
                    (s, true)
                }
            }
        };
        if created {
            self.events
                .emit_slot("slot_created", None, None, Some(key), None);
        }
        slot.install(boot_bytes, IngestSource::Boot)
    }

    /// The hosted tick's ceiling heal: start the same-bytes re-evaluate of every
    /// registered slot that is due one at `now`, each beside the runtime's workers
    /// (`MeshSlot::start_heal`). The tick does not wait for them; the handles
    /// are for a caller that does.
    pub fn reevaluate(&self, now: u64) -> Vec<JoinHandle<InstallOutcome>> {
        self.start_heals(now, crate::boot::now_unix)
    }

    /// [`reevaluate`](Self::reevaluate), with the clock that each heal reads when
    /// it has its turn.
    fn start_heals(
        &self,
        now: u64,
        clock: impl Fn() -> u64 + Clone + Send + 'static,
    ) -> Vec<JoinHandle<InstallOutcome>> {
        let slots: Vec<Arc<MeshSlot>> = self
            .slots
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect();
        slots
            .iter()
            .filter_map(|slot| slot.start_heal(now, clock.clone()))
            .collect()
    }

    /// Resolve a slot by its key (never creates — the coordinator router).
    pub fn resolve(&self, key: &[u8; 32]) -> Option<Arc<MeshSlot>> {
        self.slots
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    /// Resolve a slot by an authority SEC1 claim (hashes to the key — the same
    /// recipe a voucher uses, so the coordinator fetch and the relay voucher
    /// land on the same slot). Never creates.
    pub fn resolve_by_authority(&self, authority_sec1: &[u8]) -> Option<Arc<MeshSlot>> {
        self.resolve(&root_pub_hash(authority_sec1))
    }

    /// Record a member's relay connection against its slot (for sweep targeting
    /// and `on_disconnect` attribution), within the mesh's ceilings, checked and
    /// taken under ONE hold of `live`. Returns `false` if the slot is DETACHED —
    /// the caller must re-resolve rather than seat into it — or if the mesh is
    /// full for this endpoint; [`MeshSlot::detached`] tells the two apart, as for
    /// a warming admit.
    ///
    /// An endpoint that already has an unmarked connection here is seated at
    /// either ceiling, and its oldest is marked for a sweep of this mesh, which is
    /// woken at once: a gate cannot close a connection by itself. So, short of a hard end,
    /// a machine that comes back on a new path is not kept out by its own old
    /// connections, and the count does not grow by it. Refused are an endpoint
    /// with no unmarked one at the mesh's ceiling, and everybody at a hard end,
    /// where the marked ones count too.
    ///
    /// Lock discipline, shared with [`Self::try_record_warming_live`] and
    /// [`Self::remove_live`]: the slot's `live` map and the registry's
    /// `conn_index` are taken SEQUENTIALLY, never held together. `remove_live`
    /// takes them in the opposite order, so holding both would be an ABBA
    /// deadlock; a connection cannot disconnect before its admission returns,
    /// so the momentary gap between the two is not observable.
    ///
    /// The detach check is under `live`, not under the registry lock, because
    /// this path never takes the registry lock at all — `get_or_create`
    /// released it before returning the `Arc`. `live` is the ONE lock this and
    /// `prune` share, so taking the decision there makes "observed empty, now
    /// detached" and "checked detached, now seated" mutually exclusive.
    #[must_use = "a refused seat is either a ceiling or a pruned slot; both need a decision"]
    pub fn record_live(&self, slot: &Arc<MeshSlot>, endpoint: [u8; 32], cid: ConnectionId) -> bool {
        let mut marked = false;
        {
            let mut live = slot.live.lock().unwrap_or_else(PoisonError::into_inner);
            if slot.detached() {
                return false;
            }
            let (mut mesh, mut own, mut own_all) = (0, 0, 0);
            for seat in live.values() {
                let mine = seat.endpoint == endpoint;
                mesh += usize::from(!seat.closing);
                own += usize::from(mine && !seat.closing);
                own_all += usize::from(mine);
            }
            let replaces = own > 0 && (own >= ENDPOINT_MAX_CONNS || mesh >= MESH_MAX_CONNS);
            if live.len() >= MESH_HARD_CONNS
                || own_all >= ENDPOINT_HARD_CONNS
                || (mesh >= MESH_MAX_CONNS && !replaces)
            {
                return false;
            }
            if replaces
                && let Some(oldest) = live
                    .values_mut()
                    .filter(|seat| seat.endpoint == endpoint && !seat.closing)
                    .min_by_key(|seat| seat.nth)
            {
                oldest.closing = true;
                marked = true;
            }
            live.insert(cid, slot.seat(endpoint));
        }
        self.conn_index
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(cid, slot.root_pub_hash);
        if marked {
            self.marked
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(slot.root_pub_hash);
            self.marked_wake.notify_one();
        }
        true
    }

    /// Record a WARMING admit subject to the concurrency cap — DISTINCT
    /// ENDPOINTS, not connections (see [`WARMING_MAX_CONCURRENT`]) — checking
    /// and inserting under ONE lock (byzantion/10.4a). Returns `false` when
    /// seating this endpoint would exceed `cap` OR the slot is detached, in
    /// which case nothing is recorded; the two are distinguishable by
    /// [`MeshSlot::detached`] and are mutually exclusive at the moment of the
    /// check, since `prune` only detaches a slot it observed with NO live
    /// connections.
    ///
    /// The cap was previously a `live_conn_count()` read followed by a
    /// separate `record_live`, with the lock released in between: N concurrent
    /// warming admits could each observe `count < cap` and then all insert,
    /// seating more than the cap. The window is small but the admits it gates
    /// are exactly the ones a squatter drives in parallel — H4's threat model
    /// is concurrent ADMITS, so a check that only holds under sequential
    /// admission is not a cap at all.
    #[must_use = "a refused seat is either the H4 cap or a pruned slot; both need a decision"]
    pub fn try_record_warming_live(
        &self,
        slot: &Arc<MeshSlot>,
        endpoint: [u8; 32],
        cid: ConnectionId,
        cap: usize,
    ) -> bool {
        {
            let mut live = slot.live.lock().unwrap_or_else(PoisonError::into_inner);
            // The predicate is "would seating THIS endpoint exceed `cap`", so an
            // endpoint already holding a seat is always re-admitted: a reconnect
            // iroh has not yet unregistered (it deactivates the replaced
            // connection rather than dropping it) spends the seat it already
            // owns instead of a second one.
            let distinct_after = {
                let mut endpoints: HashSet<&[u8; 32]> =
                    live.values().map(|s| &s.endpoint).collect();
                endpoints.insert(&endpoint);
                endpoints.len()
            };
            // Two ceilings, and both are needed. The endpoint count is what H4
            // bounds; the connection count is what keeps `live` finite, because
            // an already-seated endpoint always clears the first one and
            // iroh-relay does not retire the connection it replaces (see
            // [`WARMING_MAX_LIVE_CONNS`]).
            if slot.detached() || distinct_after > cap || live.len() >= WARMING_MAX_LIVE_CONNS {
                return false;
            }
            live.insert(cid, slot.seat(endpoint));
        }
        self.conn_index
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(cid, slot.root_pub_hash);
        true
    }

    /// Drop a closed connection from its slot + the index. Returns the slot key
    /// it belonged to, if known.
    pub fn remove_live(&self, cid: ConnectionId) -> Option<[u8; 32]> {
        let key = self
            .conn_index
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&cid)?;
        if let Some(slot) = self.resolve(&key) {
            slot.live
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&cid);
        }
        Some(key)
    }

    /// The coarse transport-admission predicate (the ADR 0028 decision 7
    /// recast): SOME slot admits `id` a session — the same
    /// [`MeshSlot::admits_session`] the coord router binds and re-checks with,
    /// so the transport gate and the session gate are one rule read at two
    /// moments rather than two rules that can disagree. Fail closed on a
    /// poisoned registry lock.
    pub fn any_admits(&self, id: &[u8; 32], now: u64) -> bool {
        let Ok(m) = self.slots.read() else {
            return false;
        };
        m.values()
            .any(|s| s.admits_session(id, now, self.warming_secs, self.sweep_slack_secs))
    }

    /// Whether `id` is a member of SOME slot that admits it:
    /// [`any_admits`](Self::any_admits) without what a warming slot lets in. Fail
    /// closed on a poisoned registry lock.
    fn any_has_member(&self, id: &[u8; 32], now: u64) -> bool {
        let Ok(m) = self.slots.read() else {
            return false;
        };
        m.values().any(|s| {
            s.is_member_at(id, now)
                && s.admits_session(id, now, self.warming_secs, self.sweep_slack_secs)
        })
    }

    /// The meshes, by root key hash, that a relayed dial from `id` may be counted
    /// in before its handshake ([`MeshSlot::counts_relayed`]). An id that no slot
    /// can place, admitted only because some slot warms, or whose relay connection
    /// has just gone, is counted in [`UNPLACED`] with all others like it. The key is
    /// the root's, not the slot's: a slot that is pruned and made again goes on
    /// with the handshakes its mesh still holds.
    fn relayed_meshes_at(&self, id: &[u8; 32], now: u64) -> Vec<[u8; 32]> {
        let Ok(m) = self.slots.read() else {
            return vec![UNPLACED];
        };
        let mut meshes: Vec<_> = m
            .iter()
            .filter(|(_, s)| s.counts_relayed(id, now, self.warming_secs, self.sweep_slack_secs))
            .map(|(key, _)| *key)
            .collect();
        if meshes.is_empty() {
            meshes.push(UNPLACED);
        }
        meshes
    }

    /// The unified disconnect sweep — sibling of the single-mesh revocation
    /// sweep, run on every install (via the wake) AND on the periodic tick.
    /// Per slot, in precedence order:
    ///
    /// 1. entitlement expiry (`now > horizon + slack`) → disconnect ALL live
    ///    (`entitlement_disconnect`);
    /// 2. else warming → keep (the provisional admits ride the window);
    /// 3. else empty (window lapsed still-empty) → disconnect all
    ///    (`warming_expired`);
    /// 4. else filled → disconnect live connections whose endpoint is not a
    ///    member at `now` (`revocation_disconnect`; this is the fill-time
    ///    squatter eviction, ordinary revocation and a lapsed certificate, one
    ///    pass), and a member's own connection that a newer one of its took the
    ///    place of at a ceiling (`ceiling_disconnect`, [`Self::record_live`]).
    ///
    /// The unit is the CONNECTION, not the endpoint: each `(cid, endpoint)`
    /// pair in this slot's `live` map is disconnected by its exact
    /// `ConnectionId`, so a sweep on one slot cannot reach the same endpoint's
    /// connection to another, and `found` reports whether THAT connection was
    /// registered rather than whether the endpoint was. Membership (rule 4) is
    /// still decided by endpoint — that is what the snapshot names.
    ///
    /// Registry read lock is dropped before any `clients.disconnect`; the sweep
    /// is idempotent (a still-registered conn is re-targeted next tick until
    /// `on_disconnect` clears it — the byzantion/1.1 race-close, per slot).
    pub fn sweep(&self, clients: &Clients, now: u64) -> Vec<SweptConn> {
        let slots: Vec<Arc<MeshSlot>> = self
            .slots
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect();
        self.sweep_slots(&slots, clients, now)
    }

    /// [`sweep`](Self::sweep) of the meshes in which a connection was marked for
    /// closing since the last call, and of no other: a machine that keeps coming
    /// back at its ceiling makes the box walk its own mesh alone.
    pub fn sweep_marked(&self, clients: &Clients, now: u64) -> Vec<SweptConn> {
        let marked =
            std::mem::take(&mut *self.marked.lock().unwrap_or_else(PoisonError::into_inner));
        let slots: Vec<_> = marked.iter().filter_map(|key| self.resolve(key)).collect();
        self.sweep_slots(&slots, clients, now)
    }

    fn sweep_slots(&self, slots: &[Arc<MeshSlot>], clients: &Clients, now: u64) -> Vec<SweptConn> {
        let mut swept = Vec::new();
        for slot in slots {
            // (connection, endpoint) pairs — NOT deduped endpoints. `live` is
            // keyed by `ConnectionId` and `Clients::disconnect(_, None)` tears
            // down EVERY registered connection for the endpoint, active and
            // inactive alike. An endpoint holding a member connection on slot B
            // and a warming connection on slot A therefore lost both when A's
            // window lapsed, and `found` reported true merely because the
            // endpoint was registered somewhere. The decision below is
            // per-connection, so the action is too.
            let mut conns: Vec<(ConnectionId, [u8; 32], bool)> = slot
                .live
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .map(|(cid, seat)| (*cid, seat.endpoint, seat.closing))
                .collect();
            // Deterministic order for the tests and the event stream.
            // `ConnectionId` is an opaque process-unique handle and is not
            // `Ord`, so its `Display` form breaks ties within an endpoint.
            conns.sort_unstable_by(|a, b| {
                a.1.cmp(&b.1)
                    .then_with(|| a.0.to_string().cmp(&b.0.to_string()))
            });
            if conns.is_empty() {
                continue;
            }

            let entitlement_expired = slot.entitlement_lapsed(now, self.sweep_slack_secs);
            if !entitlement_expired && slot.is_warming(now, self.warming_secs) {
                continue; // keep the provisional warming admits
            }
            let empty = slot.state.membership_is_empty();

            for (cid, endpoint, closing) in conns {
                let reason = if entitlement_expired {
                    "entitlement_disconnect"
                } else if empty {
                    "warming_expired"
                } else if !slot.is_member_at(&endpoint, now) {
                    "revocation_disconnect"
                } else if closing {
                    "ceiling_disconnect"
                } else {
                    continue; // a current member of a filled slot stays
                };
                let found = EndpointId::from_bytes(&endpoint)
                    .map(|e| clients.disconnect(e, Some(cid)))
                    .unwrap_or(false);
                self.events.emit_slot(
                    reason,
                    Some(endpoint),
                    Some(cid),
                    Some(slot.root_pub_hash),
                    Some(format!("found_live_conn={found}")),
                );
                swept.push(SweptConn {
                    endpoint,
                    conn: cid,
                    slot: slot.root_pub_hash,
                    reason,
                    found,
                });
            }
        }
        swept
    }

    /// Drop dead slots (RAM reclaim), tick-only. A slot is pruned iff it has NO
    /// live connections AND (its warming window has lapsed while still empty, OR
    /// its entitlement horizon plus `PRUNE_SLACK_SECS` has elapsed). The
    /// boot-seeded slot is never pruned. Returns the pruned keys.
    /// `epoch_floors` deliberately survives every prune (hardening H3) — a
    /// recreated slot must not restart at epoch 0's install gate.
    pub fn prune(&self, now: u64) -> Vec<[u8; 32]> {
        let mut pruned = Vec::new();
        {
            let mut w = self.slots.write().unwrap_or_else(PoisonError::into_inner);
            w.retain(|key, slot| {
                if slot.boot_seeded {
                    return true;
                }
                // Observe emptiness and mark the slot detached under ONE hold
                // of `live`. The registry write lock is not enough: an
                // admission that already resolved this slot holds an `Arc` and
                // never takes the registry lock again, so without this it could
                // seat a connection into a slot we are removing — one the sweep
                // iterates the registry map and can never reach, so it would be
                // neither warming-expired, entitlement-disconnected, nor
                // revocation-swept. Unbounded free transit where the design
                // bounds it at `warming_secs`.
                let live = slot.live.lock().unwrap_or_else(PoisonError::into_inner);
                if !live.is_empty() {
                    slot.prune_pending.store(false, Ordering::Release);
                    return true;
                }
                // And under the slot's decision lock, so this observe-and-
                // detach is one serialized step with every intake's final
                // decision (`SlotFence`): an install
                // either commits before this reads the membership, or sees
                // the slot detached and refuses. Taken without waiting: a
                // slot whose decision is in progress is kept for the next
                // tick (prune is RAM reclaim), so one tenant's decision never
                // holds this registry write lock against every other
                // tenant's admission.
                //
                // The mesh's turn is taken with it, in the same way: a slot whose
                // certificate pass runs or waits is kept, so that no new slot of
                // its root runs a second one beside it. It is held through the
                // detach, and a pass that has its turn after that is refused.
                //
                // A list that waits keeps the slot too, also in the moment before it
                // stands in the queue.
                //
                // Kept, a slot due for reclaim is marked (owed t9/47): new
                // intakes then refuse before taking the lock, so it cannot be
                // held busy at every tick. Read outside the lock, the mark is
                // only a hint; the detach below decides under it.
                let (false, Some(_turn), Some(_decision)) = (
                    slot.waiting.occupied(),
                    slot.passes.try_own(),
                    slot.state.try_decision_lock(),
                ) else {
                    slot.prune_pending
                        .store(slot.due_for_reclaim(now), Ordering::Release);
                    return true;
                };
                let prune = slot.due_for_reclaim(now);
                if prune {
                    slot.detached.store(true, Ordering::Release);
                    pruned.push(*key);
                } else {
                    slot.prune_pending.store(false, Ordering::Release);
                }
                !prune
            });
        }
        for key in &pruned {
            self.events
                .emit_slot("slot_pruned", None, None, Some(*key), None);
        }
        pruned
    }

    /// Drop every remembered epoch floor (hardening H3), returning how many
    /// roots were forgotten. The operator's in-band recovery lever, wired to
    /// SIGHUP.
    ///
    /// The floor is a process-lifetime replay bar with exactly one documented
    /// escape: a process restart. That is a blunt instrument — it drops every
    /// tenant's live connections to recover one — and it is needed for a real
    /// state (byzantion/10 audit P32): a relay whose floor lags a revocation it
    /// never received can be refilled at that floor by the revoked device,
    /// which ends warming and strands seats added at the newer epoch.
    ///
    /// This confers nothing new. Clearing the floors is precisely what the
    /// restart already does, and triggering either requires shell on the relay
    /// host, so the capability is identical and only the blast radius changes.
    /// What it costs is honesty in the invariant: the floor now survives PRUNE
    /// and is reset by RESTART **or SIGHUP**.
    pub fn clear_epoch_floors(&self) -> usize {
        let mut floors = self
            .epoch_floors
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let count = floors.len();
        floors.clear();
        count
    }

    #[cfg(test)]
    fn slot_count(&self) -> usize {
        self.slots
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

impl MembershipView for SlotRegistry {
    fn admits(&self, id: &MeshId) -> bool {
        self.any_admits(id, crate::boot::now_unix())
    }

    fn is_member(&self, id: &MeshId) -> bool {
        self.any_has_member(id, crate::boot::now_unix())
    }

    fn relayed_meshes(&self, id: &MeshId) -> Vec<[u8; 32]> {
        self.relayed_meshes_at(id, crate::boot::now_unix())
    }

    fn has_room(&self, relay_named: Option<&MeshId>) -> bool {
        self.sessions
            .have_room(relay_named, |id| self.relayed_meshes(id))
    }

    /// The hosted coordinator's named exemption from the keyless rule
    /// (coordinator-roles part 1): admission stays membership, slot and
    /// entitlement, with no keyless restriction.
    fn keyless_answer(&self, _: &MeshId, _: &[u8], _: ConnSide, _: &MeshId) -> KeylessAnswer {
        KeylessAnswer::Exempt
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::*;
    use prost::Message;
    use proxenos_mesh::coord_server::FetchOutcome;
    use proxenos_mesh_cert::{CertPayload, MeshRoot};

    /// The real clock, sampled once per test process: membership is judged
    /// against it, and one sample keeps the exact-second boundaries exact.
    static NOW: LazyLock<u64> = LazyLock::new(crate::boot::now_unix);
    const WARMING: u64 = 120;
    const SLACK: u64 = 86_400;

    fn events() -> Arc<EventLog> {
        Arc::new(EventLog::new(None))
    }

    fn registry() -> SlotRegistry {
        SlotRegistry::new(VerifierPolicy::AllowDevSoftware, WARMING, SLACK, events())
    }

    /// Valid Ed25519 public keys (arbitrary bytes are not curve points; derive
    /// from real secrets so `EndpointId::from_bytes` / `ClientRequest::new`
    /// succeed).
    fn ids(n: usize) -> Vec<[u8; 32]> {
        (0..n)
            .map(|i| {
                let seed = [i as u8 + 1; 32];
                *iroh::SecretKey::from_bytes(&seed).public().as_bytes()
            })
            .collect()
    }

    fn payload(id: [u8; 32], device: &str) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: *NOW + 30 * 86_400,
            format_version: 0,
            capability_pubkey: vec![],
            transport_key_kind: 0,
            not_before_unix: 0,
            key_provenance: 0,
            issuer_key_sec1: vec![],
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

    /// Mint a fresh process-unique `ConnectionId` (the only public path).
    fn conn(endpoint: [u8; 32]) -> ConnectionId {
        let ep = EndpointId::from_bytes(&endpoint).expect("valid key");
        let (parts, _) = http::Request::builder()
            .uri("/relay")
            .body(())
            .expect("static request")
            .into_parts();
        iroh_relay::server::ClientRequest::new(
            ep,
            iroh_relay::http::ProtocolVersion::default(),
            parts,
        )
        .connection_id()
    }

    #[test]
    fn horizon_ratchet_is_monotonic_max() {
        let reg = registry();
        let root = MeshRoot::generate();
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        let sequence = [100u64, 50, 300, 200];
        let expected = [100u64, 100, 300, 300];
        for (present, want) in sequence.into_iter().zip(expected) {
            slot.ratchet(present);
            assert_eq!(slot.horizon(), want, "ratchet is max, never lower");
        }
    }

    #[test]
    fn get_or_create_is_purchase_gated_and_idempotent() {
        let reg = registry();
        let root = MeshRoot::generate();
        assert_eq!(
            reg.slot_count(),
            0,
            "no slot exists until a voucher creates one"
        );
        let a = reg.get_or_create(&root.root_public_sec1(), *NOW);
        let b = reg.get_or_create(&root.root_public_sec1(), *NOW);
        assert!(Arc::ptr_eq(&a, &b), "same root ⇒ same slot");
        assert_eq!(reg.slot_count(), 1);
    }

    #[test]
    fn slot_key_is_the_full_65_byte_sec1_hash() {
        let reg = registry();
        let root = MeshRoot::generate();
        let sec1 = root.root_public_sec1();
        assert_eq!(sec1.len(), 65, "uncompressed SEC1");
        let slot = reg.get_or_create(&sec1, *NOW);
        // The slot key is exactly the voucher's root_pub_hash recipe.
        assert_eq!(slot.root_pub_hash(), root_pub_hash(&sec1));
        assert!(reg.resolve_by_authority(&sec1).is_some());
        assert!(reg.resolve_by_authority(b"someone else").is_none());
    }

    #[test]
    fn warming_predicate_empty_in_window_only_and_boot_never() {
        let reg = registry();
        let root = MeshRoot::generate();
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        // Empty + inside the window ⇒ warming.
        assert!(slot.is_warming(*NOW, WARMING));
        assert!(slot.is_warming(*NOW + WARMING - 1, WARMING));
        // Window lapsed ⇒ not warming.
        assert!(!slot.is_warming(*NOW + WARMING, WARMING));
        // Filled ⇒ not warming.
        let member = ids(1)[0];
        slot.install(
            &snapshot_bytes(
                &root,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000da")],
                &[],
            ),
            IngestSource::Publish,
        );
        assert!(!slot.is_warming(*NOW, WARMING), "a filled slot never warms");

        // A boot-seeded slot is pre-filled ⇒ never warms.
        let boot = registry();
        boot.seed_boot_slot(
            &root.root_public_sec1(),
            &snapshot_bytes(
                &root,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000da")],
                &[],
            ),
            *NOW,
        );
        let boot_slot = boot.resolve_by_authority(&root.root_public_sec1()).unwrap();
        assert!(!boot_slot.is_warming(*NOW, WARMING));
    }

    #[test]
    fn cross_slot_snapshot_is_refused_structurally() {
        // Mesh-A's snapshot can NEVER install into slot B — B's gate pins B's
        // root, so A's outer signature fails (verify-on-ingest is the fence).
        let reg = registry();
        let root_a = MeshRoot::generate();
        let root_b = MeshRoot::generate();
        let (a_id, b_id) = (ids(2)[0], ids(2)[1]);

        let slot_a = reg.get_or_create(&root_a.root_public_sec1(), *NOW);
        let slot_b = reg.get_or_create(&root_b.root_public_sec1(), *NOW);

        let a_snap = snapshot_bytes(
            &root_a,
            1,
            &[(a_id, "00000000-0000-4000-8000-0000000000da")],
            &[],
        );
        assert!(matches!(
            slot_a.install(&a_snap, IngestSource::Publish),
            InstallOutcome::Installed { epoch: 1, .. }
        ));
        // The SAME A-signed bytes into slot B ⇒ Invalid, B untouched.
        assert!(matches!(
            slot_b.install(&a_snap, IngestSource::Publish),
            InstallOutcome::Invalid { .. }
        ));
        assert!(slot_a.is_member(&a_id));
        assert!(!slot_b.is_member(&a_id), "A's member never enters slot B");
        assert!(!slot_b.is_member(&b_id));
        assert_eq!(reg.slot_count(), 2, "two isolated slots");
    }

    #[test]
    fn ratchet_and_slack_sweep_boundary_is_strict() {
        let reg = registry();
        let root = MeshRoot::generate();
        let member = ids(1)[0];
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        // Fill it so membership admits the member, and register a live conn.
        slot.install(
            &snapshot_bytes(
                &root,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
                &[],
            ),
            IngestSource::Publish,
        );
        slot.ratchet(*NOW + 1000); // horizon = NOW+1000
        assert!(reg.record_live(&slot, member, conn(member)), "seated");

        // now == horizon + slack: NOT swept (strict `>`).
        assert!(
            reg.sweep(&Clients::default(), *NOW + 1000 + SLACK)
                .is_empty()
        );
        // now == horizon + slack + 1: entitlement_disconnect (kills the member).
        let swept = reg.sweep(&Clients::default(), *NOW + 1000 + SLACK + 1);
        assert_eq!(swept.len(), 1);
        assert_eq!(swept[0].endpoint, member);
        assert_eq!(swept[0].reason, "entitlement_disconnect");
    }

    #[test]
    fn sweep_on_fill_evicts_the_squatter_keeps_the_member() {
        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (member, squatter) = (idv[0], idv[1]);
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        slot.ratchet(*NOW + 10 * SLACK); // not entitlement-expired
        // Both admitted during warming (empty slot).
        assert!(reg.record_live(&slot, member, conn(member)), "seated");
        assert!(reg.record_live(&slot, squatter, conn(squatter)), "seated");
        // While warming, the sweep keeps both.
        assert!(reg.sweep(&Clients::default(), *NOW).is_empty());

        // The snapshot installs `member` only → fill.
        slot.install(
            &snapshot_bytes(
                &root,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
                &[],
            ),
            IngestSource::Publish,
        );
        let swept = reg.sweep(&Clients::default(), *NOW);
        assert_eq!(swept.len(), 1, "only the squatter is evicted");
        assert_eq!(swept[0].endpoint, squatter);
        assert_eq!(swept[0].reason, "revocation_disconnect");
    }

    #[test]
    fn a_sweep_targets_connections_not_endpoints() {
        // One endpoint, two connections, two slots: a MEMBER connection on
        // slot B and a warming connection on slot A. When A's window lapses,
        // A's sweep must reach exactly the connection seated on A.
        //
        // `live` is keyed by `ConnectionId`, but the sweep used to dedup to
        // endpoints and pass `None` to `Clients::disconnect`, which tears down
        // every registered connection for that endpoint — including B's, which
        // no rule on A had any opinion about.
        let reg = registry();
        let root_a = MeshRoot::generate();
        let root_b = MeshRoot::generate();
        let both = ids(1)[0];

        let a = reg.get_or_create(&root_a.root_public_sec1(), *NOW);
        let b = reg.get_or_create(&root_b.root_public_sec1(), *NOW);
        a.ratchet(*NOW + 10 * SLACK);
        b.ratchet(*NOW + 10 * SLACK);
        // B is filled and `both` is a member there; A stays empty (warming).
        b.install(
            &snapshot_bytes(
                &root_b,
                1,
                &[(both, "00000000-0000-4000-8000-0000000000d5")],
                &[],
            ),
            IngestSource::Publish,
        );
        let cid_a = conn(both);
        let cid_b = conn(both);
        assert!(reg.record_live(&a, both, cid_a), "seated");
        assert!(reg.record_live(&b, both, cid_b), "seated");

        // A's window lapses while still empty ⇒ warming_expired on A ONLY.
        let swept = reg.sweep(&Clients::default(), *NOW + WARMING + 1);
        assert_eq!(swept.len(), 1, "one connection, not one endpoint");
        assert_eq!(swept[0].slot, a.root_pub_hash());
        assert_eq!(swept[0].conn, cid_a, "A's connection, by id");
        assert_ne!(swept[0].conn, cid_b, "never B's");
        assert_eq!(swept[0].reason, "warming_expired");
        // B still tracks its own connection; nothing on B was decided.
        assert_eq!(b.live_conn_count(), 1);
    }

    #[test]
    fn a_sweep_reports_every_connection_of_a_revoked_endpoint() {
        // The other half: within ONE slot, an endpoint holding two connections
        // loses both — but as two decisions naming two ids, not one action
        // that happens to catch both.
        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (member, squatter) = (idv[0], idv[1]);
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        slot.ratchet(*NOW + 10 * SLACK);
        assert!(reg.record_live(&slot, member, conn(member)), "seated");
        let s1 = conn(squatter);
        let s2 = conn(squatter);
        assert!(reg.record_live(&slot, squatter, s1), "seated");
        assert!(reg.record_live(&slot, squatter, s2), "seated");

        slot.install(
            &snapshot_bytes(
                &root,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
                &[],
            ),
            IngestSource::Publish,
        );
        let swept = reg.sweep(&Clients::default(), *NOW);
        assert_eq!(swept.len(), 2, "both of the squatter's connections");
        assert!(swept.iter().all(|s| s.endpoint == squatter));
        assert!(swept.iter().all(|s| s.reason == "revocation_disconnect"));
        let ids: Vec<_> = swept.iter().map(|s| s.conn).collect();
        assert!(ids.contains(&s1) && ids.contains(&s2));
    }

    /// H3's self-inclusion clause (byzantion/10.5.0): while a slot is EMPTY it
    /// is warming, so the coord router bound the connection on the warming
    /// relaxation rather than on membership — anyone holding a voucher can
    /// reach the install gate. Only the snapshot can say whether they belong.
    ///
    /// Without this, a stranger fills the slot with any validly-root-signed
    /// snapshot they retained; filling it ENDS warming, so every member that
    /// snapshot omits then loses both membership and the relaxation and cannot
    /// connect to correct it. The epoch floor bounds this within one process
    /// lifetime; after a relay restart the floors reset, which is exactly when
    /// slots are empty.
    #[tokio::test]
    async fn an_empty_slot_refuses_a_publisher_the_snapshot_omits() {
        use proxenos_mesh::coord_server::CoordInstallSink as _;

        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (member, stranger) = (idv[0], idv[1]);
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        let snap = snapshot_bytes(
            &root,
            1,
            &[(member, "00000000-0000-4000-8000-0000000000d2")],
            &[],
        );

        // The stranger is not in the snapshot they are pushing.
        let refused = slot.publish(stranger, snap.clone()).await;
        assert!(
            matches!(&refused, InstallDisposition::Invalid { reason }
                     if reason.contains("publisher not included")),
            "expected a publisher refusal, got {refused:?}"
        );
        assert!(
            slot.is_warming(*NOW, WARMING),
            "a refused fill must leave the slot empty and still warming"
        );

        // The member in that same snapshot installs it.
        assert!(matches!(
            slot.publish(member, snap).await,
            InstallDisposition::Installed { epoch: 1 }
        ));
        assert!(slot.is_member(&member));
    }

    /// The clause is scoped to the EMPTY case on purpose. Once membership is
    /// non-empty the slot no longer warms, so the router's own `is_member`
    /// bind check has already established the publisher is a member — and a
    /// member publishing a snapshot that removes THEMSELVES is legitimate (a
    /// seat retiring). Re-checking there would break that.
    #[tokio::test]
    async fn a_filled_slot_lets_a_member_publish_their_own_removal() {
        use proxenos_mesh::coord_server::CoordInstallSink as _;

        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (leaving, staying) = (idv[0], idv[1]);
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);

        let epoch1 = snapshot_bytes(
            &root,
            1,
            &[
                (leaving, "00000000-0000-4000-8000-0000000000d1"),
                (staying, "00000000-0000-4000-8000-0000000000d4"),
            ],
            &[],
        );
        assert!(matches!(
            slot.publish(leaving, epoch1).await,
            InstallDisposition::Installed { epoch: 1 }
        ));

        // Epoch 2 drops the publisher. The slot is filled, so no self-inclusion
        // requirement applies and the retirement installs.
        let epoch2 = snapshot_bytes(
            &root,
            2,
            &[(staying, "00000000-0000-4000-8000-0000000000d4")],
            &["00000000-0000-4000-8000-0000000000d1"],
        );
        assert!(matches!(
            slot.publish(leaving, epoch2).await,
            InstallDisposition::Installed { epoch: 2 }
        ));
        assert!(!slot.is_member(&leaving));
        assert!(slot.is_member(&staying));
    }

    /// byzantion/10.4a: the H4 cap holds under CONCURRENT admits, which is the
    /// only shape that matters — a squatter opens connections in parallel, not
    /// one at a time. The previous count-then-insert released the lock between
    /// the two, so every racer could observe room and then seat itself.
    ///
    /// Repeated: one round catches the old code only about one run in five on
    /// a fast machine, which is too weak to defend the invariant. Rounds make
    /// the guard near-certain while staying deterministic against correct code
    /// — the assertion holds on EVERY round when check-and-seat is atomic.
    /// Reviewing P2's own fix turned this up: counting DISTINCT endpoints means
    /// an already-seated endpoint always clears that count, so the endpoint cap
    /// alone leaves `live` unbounded. iroh-relay does not close the gap for us —
    /// `Clients::register` pushes the connection it replaces onto an unbounded
    /// `inactive` `Vec` and pops one only when the ACTIVE connection
    /// unregisters — so a peer that reconnects and never closes accumulates
    /// entries here. [`WARMING_MAX_LIVE_CONNS`] is the second ceiling, and it
    /// must not cost the honest NAT rebind its seat.
    #[test]
    fn a_warming_slot_bounds_connections_as_well_as_endpoints() {
        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(3);
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);

        // Two endpoints take the two seats.
        for id in &idv[..2] {
            assert!(reg.try_record_warming_live(&slot, *id, conn(*id), WARMING_MAX_CONCURRENT));
        }
        // A third ENDPOINT is refused by the endpoint cap.
        assert!(!reg.try_record_warming_live(&slot, idv[2], conn(idv[2]), WARMING_MAX_CONCURRENT));

        // Each seated endpoint may rebind ONCE while its replaced connection is
        // still registered — that is the case the endpoint count exists for.
        for id in &idv[..2] {
            assert!(
                reg.try_record_warming_live(&slot, *id, conn(*id), WARMING_MAX_CONCURRENT),
                "an honest NAT rebind must not cost a seat"
            );
        }
        assert_eq!(slot.live_conn_count(), WARMING_MAX_LIVE_CONNS);

        // Past that the CONNECTION ceiling refuses, even though the distinct
        // count is unchanged and the slot is not detached.
        assert!(!reg.try_record_warming_live(&slot, idv[0], conn(idv[0]), WARMING_MAX_CONCURRENT));
        assert!(!slot.detached(), "refused by the ceiling, not by a prune");
        assert_eq!(slot.live_conn_count(), WARMING_MAX_LIVE_CONNS);
    }

    #[test]
    fn the_warming_cap_holds_under_concurrent_admits() {
        use std::sync::Barrier;

        const RACERS: usize = 16;
        const ROUNDS: usize = 64;
        let idv = ids(RACERS);

        for round in 0..ROUNDS {
            let reg = Arc::new(registry());
            let root = MeshRoot::generate();
            let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
            let barrier = Arc::new(Barrier::new(RACERS));

            let seated: usize = std::thread::scope(|scope| {
                let handles: Vec<_> = idv
                    .iter()
                    .map(|id| {
                        let (reg, slot, barrier, id) = (
                            Arc::clone(&reg),
                            Arc::clone(&slot),
                            Arc::clone(&barrier),
                            *id,
                        );
                        scope.spawn(move || {
                            // Release every racer into the cap at once.
                            barrier.wait();
                            usize::from(reg.try_record_warming_live(
                                &slot,
                                id,
                                conn(id),
                                WARMING_MAX_CONCURRENT,
                            ))
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().expect("racer")).sum()
            });

            assert_eq!(
                seated, WARMING_MAX_CONCURRENT,
                "round {round}: exactly the cap may seat, whatever the interleaving"
            );
            assert_eq!(
                slot.live_conn_count(),
                WARMING_MAX_CONCURRENT,
                "round {round}: the slot must agree with what it told its callers"
            );
        }
    }

    #[test]
    fn warming_lapse_sweeps_the_provisional_admits() {
        let reg = registry();
        let root = MeshRoot::generate();
        let stranger = ids(1)[0];
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        slot.ratchet(*NOW + 10 * SLACK);
        assert!(reg.record_live(&slot, stranger, conn(stranger)), "seated");
        // Inside the window: kept.
        assert!(
            reg.sweep(&Clients::default(), *NOW + WARMING - 1)
                .is_empty()
        );
        // Window lapsed, still empty: the provisional admit is dropped.
        let swept = reg.sweep(&Clients::default(), *NOW + WARMING);
        assert_eq!(swept.len(), 1);
        assert_eq!(swept[0].endpoint, stranger);
        assert_eq!(swept[0].reason, "warming_expired");
    }

    #[test]
    fn prune_drops_lapsed_empty_slots_keeps_active_and_boot() {
        let reg = registry();
        let root_a = MeshRoot::generate();
        let root_b = MeshRoot::generate();
        let root_c = MeshRoot::generate();
        let member = ids(1)[0];

        // A: never-filled, warming window lapsed → pruned.
        let a = reg.get_or_create(&root_a.root_public_sec1(), *NOW);
        a.ratchet(*NOW + 10 * SLACK);
        // B: filled + valid entitlement, no live conns → kept (idle-but-active).
        let b = reg.get_or_create(&root_b.root_public_sec1(), *NOW);
        b.ratchet(*NOW + 10 * SLACK);
        b.install(
            &snapshot_bytes(
                &root_b,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
                &[],
            ),
            IngestSource::Publish,
        );
        // C: boot-seeded → never pruned even when idle.
        reg.seed_boot_slot(
            &root_c.root_public_sec1(),
            &snapshot_bytes(
                &root_c,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
                &[],
            ),
            *NOW,
        );

        let pruned = reg.prune(*NOW + WARMING);
        assert_eq!(
            pruned,
            vec![a.root_pub_hash()],
            "only the lapsed-empty slot"
        );
        assert_eq!(reg.slot_count(), 2);
        assert!(reg.resolve(&b.root_pub_hash()).is_some());
    }

    #[test]
    fn stale_snapshot_replay_refused_by_epoch_floor() {
        // Hardening H3: a revoked ex-member holding a retained stale
        // (self-including) snapshot + a free voucher must not re-seed a slot
        // that was pruned and recreated — the registry's process-lifetime
        // floor refuses any epoch BELOW the max ever installed for that root.
        // Strictly below: the floor is a replay bar, not a second
        // install-iff-greater. See `a_pruned_slot_is_refilled_at_its_own_epoch`
        // for the honest half the two-rule split exists to keep working.
        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (legit, ex_member) = (idv[0], idv[1]);
        let both = [
            (legit, "00000000-0000-4000-8000-0000000000d1"),
            (ex_member, "00000000-0000-4000-8000-0000000000d5"),
        ];
        let legit_only = [(legit, "00000000-0000-4000-8000-0000000000d1")];

        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        slot.ratchet(*NOW + 1); // a short entitlement → prunable soon
        assert!(matches!(
            slot.install(&snapshot_bytes(&root, 1, &both, &[]), IngestSource::Publish),
            InstallOutcome::Installed { epoch: 1, .. }
        ));
        assert!(matches!(
            slot.install(
                &snapshot_bytes(&root, 2, &legit_only, &[]),
                IngestSource::Publish
            ),
            InstallOutcome::Installed { epoch: 2, .. }
        ));

        // Idle past horizon + slack ⇒ pruned (no live conns).
        let later = *NOW + 1 + PRUNE_SLACK_SECS + 1;
        assert_eq!(reg.prune(later), vec![slot.root_pub_hash()]);
        assert_eq!(reg.slot_count(), 0);

        // Recreated: fresh, empty, warming — but the floor survived the prune.
        let recreated = reg.get_or_create(&root.root_public_sec1(), later);
        assert!(recreated.state.membership_is_empty());
        assert!(recreated.is_warming(later, WARMING));

        // The ex-member's retained epoch-1 snapshot (self-including) refuses
        // against the remembered floor, not the fresh slot's epoch 0 …
        assert!(matches!(
            recreated.install(&snapshot_bytes(&root, 1, &both, &[]), IngestSource::Publish),
            InstallOutcome::RollbackRefused {
                current: 2,
                candidate: 1
            }
        ));
        assert!(
            recreated.state.membership_is_empty(),
            "the replay never seeded"
        );
        assert!(!recreated.is_member(&ex_member));
        // A genuinely fresher epoch installs normally.
        assert!(matches!(
            recreated.install(
                &snapshot_bytes(&root, 3, &legit_only, &[]),
                IngestSource::Publish
            ),
            InstallOutcome::Installed { epoch: 3, .. }
        ));
    }

    #[test]
    fn a_pruned_slot_is_refilled_at_its_own_epoch() {
        // The honest half of H3's floor, and the reason the two comparisons
        // are separate. A paying mesh idles past its horizon + slack, the slot
        // is pruned, and a seat returns with a valid voucher: it is warming-
        // admitted and publishes THE SNAPSHOT IT HAS, which is the mesh's
        // current epoch — exactly the floor. Under one `<=` against
        // `max(installed, floor)` that refuses itself, the slot never fills,
        // warming lapses, prune drops it, and the cycle repeats until the
        // relay process restarts. The floor is a replay bar (`< floor`); the
        // install-iff-greater rule is against the INSTALLED epoch, which a
        // fresh slot leaves at 0.
        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (a, b) = (idv[0], idv[1]);
        let members = [
            (a, "00000000-0000-4000-8000-0000000000da"),
            (b, "00000000-0000-4000-8000-0000000000db"),
        ];

        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        slot.ratchet(*NOW + 1);
        assert!(matches!(
            slot.install(
                &snapshot_bytes(&root, 7, &members, &[]),
                IngestSource::Publish
            ),
            InstallOutcome::Installed { epoch: 7, .. }
        ));

        let later = *NOW + 1 + PRUNE_SLACK_SECS + 1;
        assert_eq!(reg.prune(later), vec![slot.root_pub_hash()]);
        assert_eq!(reg.slot_count(), 0);

        // The returning seat republishes epoch 7 — its own current snapshot,
        // equal to the remembered floor.
        let recreated = reg.get_or_create(&root.root_public_sec1(), later);
        assert!(matches!(
            recreated.install(
                &snapshot_bytes(&root, 7, &members, &[]),
                IngestSource::Publish
            ),
            InstallOutcome::Installed { epoch: 7, .. }
        ));
        assert!(recreated.is_member(&a) && recreated.is_member(&b));
        // And the ordinary install-iff-greater rule still holds against what
        // is now installed: a second epoch-7 publish is not newer.
        assert!(matches!(
            recreated.install(
                &snapshot_bytes(
                    &root,
                    7,
                    &[(a, "00000000-0000-4000-8000-0000000000da")],
                    &[]
                ),
                IngestSource::Publish
            ),
            InstallOutcome::RollbackRefused {
                current: 7,
                candidate: 7
            }
        ));
    }

    #[test]
    fn any_admits_is_member_or_warming() {
        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (member, stranger) = (idv[0], idv[1]);
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        // While warming, admits anyone (the coarse coord gate).
        assert!(reg.any_admits(&stranger, *NOW));
        // After fill + window lapse, admits only the member.
        slot.install(
            &snapshot_bytes(
                &root,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
                &[],
            ),
            IngestSource::Publish,
        );
        assert!(reg.any_admits(&member, *NOW + WARMING));
        assert!(!reg.any_admits(&stranger, *NOW + WARMING));
    }

    /// A member of a filled slot is one, for as long as the slot admits it. Whom a
    /// warming slot lets in is not.
    #[test]
    fn a_warming_slot_makes_nobody_a_member() {
        let reg = registry();
        let (filled, warming) = (MeshRoot::generate(), MeshRoot::generate());
        let idv = ids(2);
        let (member, stranger) = (idv[0], idv[1]);
        let slot = reg.get_or_create(&filled.root_public_sec1(), *NOW);
        slot.install(
            &snapshot_bytes(
                &filled,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
                &[],
            ),
            IngestSource::Publish,
        );
        reg.get_or_create(&warming.root_public_sec1(), *NOW);
        assert!(reg.any_admits(&stranger, *NOW), "the warming slot does");
        assert!(!reg.any_has_member(&stranger, *NOW));
        assert!(reg.any_has_member(&member, *NOW));
        let view: &dyn proxenos_ipc::MembershipView = &reg;
        assert!(view.is_member(&member) && !view.is_member(&stranger));

        // Its slot's entitlement lapses, and only a slot that warms then lets it in.
        slot.ratchet(*NOW);
        let lapsed = *NOW + SLACK + 1;
        reg.get_or_create(&MeshRoot::generate().root_public_sec1(), lapsed);
        assert!(slot.is_member_at(&member, lapsed) && reg.any_admits(&member, lapsed));
        assert!(!reg.any_has_member(&member, lapsed));
    }

    /// Which mesh a relayed dial is counted in: the slots where its endpoint is a
    /// member, or sits while they warm. An endpoint that no slot places is counted
    /// with all others like it, also when a slot warms and so admits it. The key is
    /// the root's, so a slot pruned and made again keeps it.
    #[test]
    fn a_relayed_dial_is_counted_in_the_meshes_that_let_its_endpoint_in() {
        let reg = registry();
        let (one, two, warming) = (
            MeshRoot::generate(),
            MeshRoot::generate(),
            MeshRoot::generate(),
        );
        let key = |root: &MeshRoot| root_pub_hash(&root.root_public_sec1());
        let idv = ids(5);
        let [first, second, both, seated, nobody] = idv[..] else {
            panic!("five ids")
        };
        let dev = |n: u8| format!("00000000-0000-4000-8000-0000000000{n:02x}");
        let fill = |root: &MeshRoot, members: &[[u8; 32]]| {
            let devs: Vec<_> = (0xd0..).map(dev).take(members.len()).collect();
            let named: Vec<_> = members
                .iter()
                .copied()
                .zip(devs.iter().map(String::as_str))
                .collect();
            let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
            slot.install(&snapshot_bytes(root, 1, &named, &[]), IngestSource::Publish);
            slot
        };
        fill(&one, &[first, both]);
        fill(&two, &[second, both]);
        let slot = reg.get_or_create(&warming.root_public_sec1(), *NOW);
        assert!(reg.try_record_warming_live(&slot, seated, conn(seated), WARMING_MAX_CONCURRENT));
        assert!(
            reg.any_admits(&nobody, *NOW),
            "a warming slot admits anybody"
        );

        let meshes = |id: &[u8; 32], now| {
            let mut meshes = reg.relayed_meshes_at(id, now);
            meshes.sort_unstable();
            meshes
        };
        let mut two_keys = vec![key(&one), key(&two)];
        two_keys.sort_unstable();
        for (what, id, now, want) in [
            ("a member of one", first, *NOW, vec![key(&one)]),
            ("a member of another", second, *NOW, vec![key(&two)]),
            ("a member of both", both, *NOW, two_keys),
            (
                "seated while its slot warms",
                seated,
                *NOW,
                vec![key(&warming)],
            ),
            ("known to no slot", nobody, *NOW, vec![UNPLACED]),
            (
                "seated, the window over",
                seated,
                *NOW + WARMING,
                vec![UNPLACED],
            ),
        ] {
            assert_eq!(meshes(&id, now), want, "{what}");
        }

        // The warming slot goes once nobody sits in it, and comes back.
        let cid = *slot.live.lock().unwrap().keys().next().expect("one seat");
        reg.remove_live(cid);
        assert_eq!(reg.prune(*NOW + WARMING), vec![key(&warming)]);
        assert_eq!(meshes(&seated, *NOW), vec![UNPLACED], "its slot is gone");
        let again = reg.get_or_create(&warming.root_public_sec1(), *NOW + WARMING);
        assert!(reg.try_record_warming_live(&again, seated, conn(seated), WARMING_MAX_CONCURRENT));
        assert_eq!(
            meshes(&seated, *NOW + WARMING),
            vec![key(&warming)],
            "the same key"
        );
    }

    /// A member's certificate can lapse with no install behind it. Both
    /// instants are inside the slot's warming window, so the refusal is also
    /// the proof that a filled slot whose members have all lapsed does not
    /// warm again.
    #[test]
    fn a_lapsed_member_is_admitted_nowhere_and_reopens_no_window() {
        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (member, stranger) = (idv[0], idv[1]);
        let end = *NOW + 100;
        assert!(end + 1 < *NOW + WARMING, "inside the window");
        let slot = gate_pins::filled(&reg, &root, &[(member, gate_pins::OTHER, end)], *NOW);
        slot.ratchet(*NOW + 10 * SLACK);

        assert!(slot.admits_session(&member, end, WARMING, SLACK));
        assert!(reg.any_admits(&member, end), "its last second");

        assert!(!slot.admits_session(&member, end + 1, WARMING, SLACK));
        assert!(!reg.any_admits(&member, end + 1));
        assert!(!slot.is_warming(end + 1, WARMING));
        assert!(!reg.any_admits(&stranger, end + 1));
    }

    #[test]
    fn a_sweep_closes_a_lapsed_member_and_keeps_the_rest() {
        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (lapsing, staying) = (idv[0], idv[1]);
        let end = *NOW + 100;
        let slot = gate_pins::filled(
            &reg,
            &root,
            &[
                (lapsing, "00000000-0000-4000-8000-0000000000a1", end),
                (staying, gate_pins::OTHER, end + 1000),
            ],
            *NOW,
        );
        slot.ratchet(*NOW + 10 * SLACK);
        let cid = conn(lapsing);
        assert!(reg.record_live(&slot, lapsing, cid), "seated");
        assert!(reg.record_live(&slot, staying, conn(staying)), "seated");

        assert!(reg.sweep(&Clients::default(), end).is_empty());

        let swept = reg.sweep(&Clients::default(), end + 1);
        assert_eq!(swept.len(), 1, "{swept:?}");
        assert_eq!((swept[0].endpoint, swept[0].conn), (lapsing, cid));
        assert_eq!(swept[0].reason, "revocation_disconnect");
    }

    /// 0 is what the clock helper answers when it cannot read the clock.
    #[test]
    fn a_slot_does_not_warm_at_an_unreadable_clock() {
        let reg = registry();
        let root = MeshRoot::generate();
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        assert!(slot.is_warming(*NOW, WARMING), "the control");
        assert!(!slot.is_warming(0, WARMING));
        assert!(!reg.any_admits(&ids(1)[0], 0));
    }

    #[test]
    fn sighup_clears_the_epoch_floors_and_unstrands_the_slot() {
        // The P32 recovery lever. A relay whose floor lags a revocation it
        // never received can be refilled AT that floor by a stale publisher,
        // which ends warming and strands seats added at the newer epoch. The
        // documented escape was a process restart — which drops every other
        // tenant's connections to recover one. SIGHUP does the same clearing.
        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (a, b) = (idv[0], idv[1]);

        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        slot.ratchet(*NOW + 1);
        assert!(matches!(
            slot.install(
                &snapshot_bytes(
                    &root,
                    9,
                    &[
                        (a, "00000000-0000-4000-8000-0000000000da"),
                        (b, "00000000-0000-4000-8000-0000000000db")
                    ],
                    &[]
                ),
                IngestSource::Publish
            ),
            InstallOutcome::Installed { epoch: 9, .. }
        ));
        let later = *NOW + 1 + PRUNE_SLACK_SECS + 1;
        assert_eq!(reg.prune(later), vec![slot.root_pub_hash()]);

        // The floor survives the prune, so anything below 9 is still refused.
        let recreated = reg.get_or_create(&root.root_public_sec1(), later);
        assert!(matches!(
            recreated.install(
                &snapshot_bytes(
                    &root,
                    8,
                    &[(a, "00000000-0000-4000-8000-0000000000da")],
                    &[]
                ),
                IngestSource::Publish
            ),
            InstallOutcome::RollbackRefused {
                current: 9,
                candidate: 8
            }
        ));

        // SIGHUP forgets it — for every root, exactly as a restart would.
        assert_eq!(reg.clear_epoch_floors(), 1, "one root was remembered");
        assert!(matches!(
            recreated.install(
                &snapshot_bytes(
                    &root,
                    8,
                    &[(a, "00000000-0000-4000-8000-0000000000da")],
                    &[]
                ),
                IngestSource::Publish
            ),
            InstallOutcome::Installed { epoch: 8, .. }
        ));
        // Idempotent: a second SIGHUP has nothing left to forget.
        assert_eq!(
            reg.clear_epoch_floors(),
            1,
            "the epoch-8 install re-armed it"
        );
        assert_eq!(reg.clear_epoch_floors(), 0);
    }

    #[test]
    fn a_lapsed_slot_admits_no_session_on_either_plane() {
        // P12: the session predicate was `is_member || is_warming`, with no
        // reference to the entitlement horizon. `verify_voucher` runs only on
        // the relay plane, and the sweep's kill list comes from `slot.live`,
        // which only relay admission writes — so a coord session on a direct
        // or holepunched path was never gated on payment, and Phase 2's only
        // teardown trigger is an epoch advance, which a lapse does not cause.
        let reg = registry();
        let root = MeshRoot::generate();
        let member = ids(1)[0];
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        slot.install(
            &snapshot_bytes(
                &root,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
                &[],
            ),
            IngestSource::Publish,
        );

        // No horizon yet ⇒ NOT lapsed. That is the boot-seeded operator slot
        // before its first voucher-bearing connect; only a horizon that once
        // advanced can expire.
        assert!(!slot.entitlement_lapsed(*NOW, SLACK));
        assert!(slot.admits_session(&member, *NOW, WARMING, SLACK));
        assert!(reg.any_admits(&member, *NOW));

        slot.ratchet(*NOW + 1000);
        // Strictly `>`, the same boundary the sweep uses.
        let boundary = *NOW + 1000 + SLACK;
        assert!(!slot.entitlement_lapsed(boundary, SLACK));
        assert!(slot.admits_session(&member, boundary, WARMING, SLACK));

        let lapsed = boundary + 1;
        assert!(slot.entitlement_lapsed(lapsed, SLACK));
        assert!(
            !slot.admits_session(&member, lapsed, WARMING, SLACK),
            "membership does not outlive payment"
        );
        assert!(
            !reg.any_admits(&member, lapsed),
            "and the transport gate reads the same rule"
        );
        // Membership itself is untouched — the slot is unpaid, not revoked.
        assert!(slot.is_member(&member));
    }

    #[test]
    fn a_detached_slot_admits_no_session() {
        // The P18 flag is a conjunct of the same predicate, so a coord session
        // bound to an orphan loses its admission on the next recheck — the
        // half of finding P18(b) that does NOT require counting coord sessions
        // toward `has_live` (which would keep a memberless slot alive past
        // every prune and unbound H4's recorded residual).
        let reg = registry();
        let root = MeshRoot::generate();
        let member = ids(1)[0];
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        slot.install(
            &snapshot_bytes(
                &root,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
                &[],
            ),
            IngestSource::Publish,
        );
        slot.ratchet(*NOW + 10 * SLACK);
        assert!(slot.admits_session(&member, *NOW, WARMING, SLACK));

        // Idle past the horizon + prune slack with no live connections.
        let later = *NOW + 10 * SLACK + PRUNE_SLACK_SECS + 1;
        assert_eq!(reg.prune(later), vec![slot.root_pub_hash()]);
        assert!(slot.detached());
        assert!(
            !slot.admits_session(&member, *NOW, WARMING, SLACK),
            "an orphan admits nobody, paid or not"
        );
    }

    #[test]
    fn remove_live_clears_both_indexes() {
        let reg = registry();
        let root = MeshRoot::generate();
        let member = ids(1)[0];
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        let cid = conn(member);
        assert!(reg.record_live(&slot, member, cid), "seated");
        assert_eq!(
            slot.live.lock().unwrap().len(),
            1,
            "the slot tracks the live conn"
        );
        let key = reg.remove_live(cid);
        assert_eq!(key, Some(slot.root_pub_hash()));
        assert!(slot.live.lock().unwrap().is_empty());
    }

    #[test]
    fn a_pruned_slot_refuses_new_seats_and_new_installs() {
        // `get_or_create` releases the registry lock before the caller records
        // the connection, so a tick landing in between drops the slot and
        // leaves the admission holding an `Arc` the registry no longer knows
        // about. `sweep` iterates the registry map, so a connection seated
        // there is never warming-expired, never entitlement-disconnected and
        // never revocation-swept: unbounded free transit where the design
        // bounds it at `warming_secs`.
        let reg = registry();
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (a, b) = (idv[0], idv[1]);
        let orphan = reg.get_or_create(&root.root_public_sec1(), *NOW);
        assert!(!orphan.detached());

        // The window lapses while empty ⇒ pruned, and the Arc we still hold is
        // exactly what a racing admission would have.
        assert_eq!(reg.prune(*NOW + WARMING), vec![orphan.root_pub_hash()]);
        assert_eq!(reg.slot_count(), 0);
        assert!(orphan.detached());

        // Neither recorder will seat into it, and nothing lands in `live` or
        // the registry's connection index.
        assert!(!reg.record_live(&orphan, a, conn(a)));
        assert!(!reg.try_record_warming_live(&orphan, b, conn(b), WARMING_MAX_CONCURRENT));
        assert_eq!(orphan.live_conn_count(), 0);
        assert_eq!(reg.remove_live(conn(a)), None, "nothing was indexed");

        // Nor will it take an install. `epoch_floors` is SHARED per root, so an
        // install here would advance the floor that the live slot for the same
        // root gates on, out of a membership set nothing sweeps.
        assert!(matches!(
            orphan.install(
                &snapshot_bytes(
                    &root,
                    5,
                    &[(a, "00000000-0000-4000-8000-0000000000da")],
                    &[]
                ),
                IngestSource::Publish
            ),
            InstallOutcome::Invalid { .. }
        ));
        assert!(orphan.state.membership_is_empty());

        // And the re-mint is clean: a fresh slot for the same root seats
        // normally and is NOT locked out by a floor the orphan advanced.
        let fresh = reg.get_or_create(&root.root_public_sec1(), *NOW + WARMING);
        assert!(!fresh.detached());
        assert!(reg.record_live(&fresh, a, conn(a)));
        assert!(matches!(
            fresh.install(
                &snapshot_bytes(
                    &root,
                    5,
                    &[(a, "00000000-0000-4000-8000-0000000000da")],
                    &[]
                ),
                IngestSource::Publish
            ),
            InstallOutcome::Installed { epoch: 5, .. }
        ));
    }

    /// The early "detached" refusal in `install_by` runs BEFORE verification,
    /// so a pruned slot refuses even bytes that would fail to verify, with
    /// the detached reason: no verification work and no `snapshot_rejected`
    /// line for a slot nothing serves. The fence's own check, after
    /// verification, cannot give this answer (it would be the verifier's),
    /// so this is what tells the early check apart from it.
    #[test]
    fn a_pruned_slot_refuses_unverifiable_bytes_before_verifying() {
        let reg = registry();
        let root = MeshRoot::generate();
        let orphan = reg.get_or_create(&root.root_public_sec1(), *NOW);
        assert_eq!(reg.prune(*NOW + WARMING), vec![orphan.root_pub_hash()]);
        assert!(orphan.detached());
        match orphan.install(b"not a snapshot", IngestSource::Publish) {
            InstallOutcome::Invalid { reason } => assert_eq!(reason, SLOT_DETACHED_REASON),
            other => panic!("expected the detached refusal, got {other:?}"),
        }
    }

    /// The hosted tick's heal (release-readiness T8 D2(b), t8/03): a slot whose
    /// install ran on a clock far behind dropped every cert; the registry's
    /// re-evaluate at a corrected clock fills it from the same bytes and wakes
    /// the sweep, while a detached slot is never re-evaluated.
    #[tokio::test]
    async fn the_registry_reevaluate_heals_a_slot_and_skips_a_detached_one() {
        let reg = registry();
        let wake = reg.wake_handle();
        let (root_a, root_b) = (MeshRoot::generate(), MeshRoot::generate());
        let idv = ids(2);
        let members = [
            (idv[0], "00000000-0000-4000-8000-0000000000e1"),
            (idv[1], "00000000-0000-4000-8000-0000000000e2"),
        ];
        let offer_at_1970 = |slot: &MeshSlot, root: &MeshRoot| {
            slot.install_by(
                Intake::Offer {
                    bytes: &snapshot_bytes(root, 1, &members, &[]),
                    source: IngestSource::Boot,
                },
                None,
                1_000,
            )
        };
        let a = reg.get_or_create(&root_a.root_public_sec1(), *NOW);
        let b = reg.get_or_create(&root_b.root_public_sec1(), *NOW);
        assert!(matches!(
            offer_at_1970(&a, &root_a),
            InstallOutcome::Installed { members: 0, .. }
        ));
        assert!(matches!(
            offer_at_1970(&b, &root_b),
            InstallOutcome::Installed { members: 0, .. }
        ));
        b.detached.store(true, Ordering::Release);
        // Drain the installs' wake permit.
        tokio::time::timeout(std::time::Duration::from_secs(1), wake.notified())
            .await
            .expect("the installs woke the sweep");

        let mut healing = reg.reevaluate(crate::boot::now_unix());
        assert_eq!(healing.len(), 1);
        assert!(matches!(
            healing.pop().unwrap().await.unwrap(),
            InstallOutcome::Installed { members: 2, .. }
        ));
        assert!(a.is_member(&idv[0]) && a.is_member(&idv[1]), "healed");
        assert!(!b.is_member(&idv[0]), "a detached slot is not re-evaluated");
        tokio::time::timeout(std::time::Duration::from_secs(1), wake.notified())
            .await
            .expect("the heal woke the sweep");
    }

    /// The slot fence (prune serialized with every intake's final decision),
    /// pinned at unit level: a prune is injected
    /// at the gate's test hook, between the slot's early "still registered"
    /// check and the serialized decision (`Stage::BeforeDecision`), or inside
    /// the decision (`Stage::InDecision`).
    mod gate_pins {
        use std::sync::atomic::AtomicBool;

        use super::*;
        use crate::store::Stage;

        /// A fixed clock, before the real one, so a certificate can be valid
        /// at it and expired at the wall clock.
        pub(super) const T0: u64 = 1_790_000_000;
        pub(super) const DAY: u64 = 86_400;
        pub(super) const OTHER: &str = "00000000-0000-4000-8000-0000000000b1";

        pub(super) fn snap(
            root: &MeshRoot,
            epoch: u64,
            members: &[([u8; 32], &str, u64)],
        ) -> Vec<u8> {
            let certs: Vec<_> = members
                .iter()
                .map(|(id, dev, not_after)| {
                    let mut p = payload(*id, dev);
                    p.not_after_unix = *not_after;
                    root.mint(p).unwrap()
                })
                .collect();
            root.sign_snapshot(epoch, &certs, &[])
                .expect("sign snapshot")
                .encode_to_vec()
        }

        /// A registered slot filled at epoch 1 by `members`, at clock `now`.
        pub(super) fn filled(
            reg: &SlotRegistry,
            root: &MeshRoot,
            members: &[([u8; 32], &str, u64)],
            now: u64,
        ) -> Arc<MeshSlot> {
            let slot = reg.get_or_create(&root.root_public_sec1(), now);
            assert!(matches!(
                slot.install_by(
                    Intake::Offer {
                        bytes: &snap(root, 1, members),
                        source: IngestSource::Boot,
                    },
                    None,
                    now,
                ),
                InstallOutcome::Installed { epoch: 1, .. }
            ));
            assert!(!slot.state.membership_is_empty());
            slot
        }

        /// Run `f` once, the first time the gate reaches `at`.
        pub(super) fn once(slot: &MeshSlot, at: Stage, f: impl Fn() + Send + Sync + 'static) {
            let fired = AtomicBool::new(false);
            slot.state.set_stage_hook(Some(Arc::new(move |stage| {
                if stage == at && !fired.swap(true, Ordering::AcqRel) {
                    f();
                }
            })));
        }

        pub(super) fn floor(reg: &SlotRegistry, slot: &MeshSlot) -> u64 {
            *reg.epoch_floors
                .lock()
                .unwrap()
                .get(&slot.root_pub_hash())
                .unwrap_or(&0)
        }

        /// Lapse a slot's entitlement so `prune` detaches it while filled.
        pub(super) fn prunable(slot: &MeshSlot) {
            slot.ratchet(1);
        }

        /// How long a prune started inside a decision may take to return.
        /// The correct path never waits (it skips a slot whose decision lock
        /// is held), so tens of seconds hold at any load seen on the
        /// mac-dev box; a prune that waits never returns while the decision
        /// is held, and the pin fails by its own assertion instead of the
        /// runner's timeout.
        pub(super) const PRUNE_PATIENCE: std::time::Duration = std::time::Duration::from_secs(30);

        /// Run `f` (a prune, then whatever follows it) on its own thread
        /// while the calling decision holds the decision lock, and return its
        /// result, or fail naming the block. A blocked thread is left behind
        /// (the test process exits).
        pub(super) fn off_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(f());
            });
            rx.recv_timeout(PRUNE_PATIENCE)
                .expect("prune blocked on a slot mid-decision")
        }

        /// Prune never waits on a slot's decision. Started on another thread
        /// while a decision holds the decision lock, it returns without
        /// detaching the slot, so the commit lands in a registered slot, and
        /// the next prune detaches it.
        pub(super) fn prune_skips_mid(decide: impl FnOnce(&Arc<MeshSlot>, &MeshRoot) -> bool) {
            let reg = Arc::new(registry());
            let root = MeshRoot::generate();
            let other = ids(2)[1];
            let slot = filled(&reg, &root, &[(other, OTHER, T0 + 30 * DAY)], T0);
            prunable(&slot);
            let (pruner, kept) = (reg.clone(), slot.clone());
            // What the prune returned, and whether the slot was detached after it.
            type Seen = Option<(Vec<[u8; 32]>, bool)>;
            let inside: Arc<Mutex<Seen>> = Arc::default();
            let out = inside.clone();
            once(&slot, Stage::InDecision, move || {
                let (pruner, kept) = (pruner.clone(), kept.clone());
                *out.lock().unwrap() = Some(off_thread(move || {
                    let pruned = pruner.prune(*NOW);
                    (pruned, kept.detached())
                }));
            });
            assert!(decide(&slot, &root), "the decision committed");
            assert_eq!(
                inside.lock().unwrap().take(),
                Some((vec![], false)),
                "a prune during the decision returned, pruned nothing, and left the slot registered"
            );
            assert!(!slot.detached(), "the commit landed in a registered slot");
            assert_eq!(reg.prune(*NOW).len(), 1, "the next prune detaches it");
            assert!(slot.detached());
        }

        /// The standing publish path: a prune after the slot's early "still registered" check and
        /// before the gate's decision refuses the publish, and neither the set
        /// nor the shared floor moves.
        #[test]
        fn a_prune_mid_publish_refuses_the_publish() {
            let reg = Arc::new(registry());
            let root = MeshRoot::generate();
            let other = ids(2)[1];
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            prunable(&slot);
            let pruner = reg.clone();
            once(&slot, Stage::BeforeDecision, move || {
                assert_eq!(pruner.prune(*NOW).len(), 1);
            });
            let bytes = snap(&root, 2, &[(other, OTHER, until)]);
            match slot.install_by(
                Intake::Offer {
                    bytes: &bytes,
                    source: IngestSource::Publish,
                },
                Some(&[other]),
                T0,
            ) {
                InstallOutcome::Invalid { reason } => assert_eq!(reason, SLOT_DETACHED_REASON),
                other => panic!("expected the detached refusal, got {other:?}"),
            }
            assert_eq!(slot.state.epoch(), 1);
            assert_eq!(floor(&reg, &slot), 1);
        }

        /// The commit raises the root's floor inside the decision, so no
        /// later reader (a slot recreated for the root after a prune) can see
        /// the commit without its floor.
        #[test]
        fn the_floor_rises_inside_the_decision() {
            let reg = registry();
            let root = MeshRoot::generate();
            let other = ids(2)[1];
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            let seen = Arc::new(Mutex::new(None));
            let (floors, key, out) = (reg.epoch_floors.clone(), slot.root_pub_hash(), seen.clone());
            once(&slot, Stage::Committed, move || {
                *out.lock().unwrap() = floors.lock().unwrap().get(&key).copied();
            });
            let bytes = snap(&root, 2, &[(other, OTHER, until)]);
            assert!(matches!(
                slot.install_by(
                    Intake::Offer {
                        bytes: &bytes,
                        source: IngestSource::Publish,
                    },
                    Some(&[other]),
                    T0,
                ),
                InstallOutcome::Installed { epoch: 2, .. }
            ));
            assert_eq!(
                *seen.lock().unwrap(),
                Some(2),
                "the floor read inside the decision"
            );
        }

        #[test]
        fn prune_skips_a_slot_mid_publish_decision() {
            prune_skips_mid(|slot, root| {
                let other = ids(2)[1];
                let bytes = snap(root, 2, &[(other, OTHER, T0 + 30 * DAY)]);
                matches!(
                    slot.install_by(
                        Intake::Offer {
                            bytes: &bytes,
                            source: IngestSource::Publish,
                        },
                        Some(&[other]),
                        T0,
                    ),
                    InstallOutcome::Installed { epoch: 2, .. }
                )
            });
        }
        /// One tenant's decision never stalls another tenant's admission:
        /// while a publish decision on one mesh's slot holds its decision
        /// lock, a prune and then an admission of a member of ANOTHER mesh
        /// run on another thread and return. A prune that waited on the
        /// decision lock would hold the registry write lock until the
        /// decision ended, and the admission behind it with it.
        #[test]
        fn prune_does_not_block_admission_during_a_decision() {
            let reg = Arc::new(registry());
            let until = T0 + 30 * DAY;
            let (root, other_root) = (MeshRoot::generate(), MeshRoot::generate());
            let [member, tenant]: [[u8; 32]; 2] = ids(2).try_into().unwrap();
            let slot = filled(&reg, &root, &[(member, OTHER, until)], T0);
            filled(&reg, &other_root, &[(tenant, OTHER, until)], T0);
            prunable(&slot);
            let admitted = Arc::new(Mutex::new(None));
            let (pruner, out) = (reg.clone(), admitted.clone());
            once(&slot, Stage::InDecision, move || {
                let pruner = pruner.clone();
                *out.lock().unwrap() = Some(off_thread(move || {
                    pruner.prune(T0);
                    pruner.any_admits(&tenant, T0)
                }));
            });
            let bytes = snap(&root, 2, &[(member, OTHER, until)]);
            assert!(matches!(
                slot.install_by(
                    Intake::Offer {
                        bytes: &bytes,
                        source: IngestSource::Publish,
                    },
                    Some(&[member]),
                    T0,
                ),
                InstallOutcome::Installed { epoch: 2, .. }
            ));
            assert_eq!(
                *admitted.lock().unwrap(),
                Some(true),
                "the other mesh's member was admitted during the decision"
            );
        }
    }

    /// The door's staged intake (the first run's vehicle), pinned at unit
    /// level with the same hook: each concurrent change lands between the
    /// intake's unlocked verification and its serialized decision.
    mod door_pins {
        use super::gate_pins::*;
        use super::*;
        use crate::door::DoorRefusal as R;
        use crate::store::{DoorDecision, Stage};

        const SUB: &str = "00000000-0000-4000-8000-0000000000a1";

        /// One clock sample: the submitter's certificate is valid at the
        /// door's clock and expired at the wall clock. The set that passed
        /// submitter inclusion is the set committed, so the submitter is a
        /// member after the install. A gate that re-verified at another clock
        /// would drop it (and refuse, or commit a set without it).
        #[test]
        fn the_door_commits_the_set_verified_at_its_one_clock() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            assert!(
                T0 + DAY < crate::boot::now_unix(),
                "expired at the wall clock"
            );
            let slot = filled(&reg, &root, &[(other, OTHER, T0 + 30 * DAY)], T0);
            let bytes = snap(
                &root,
                2,
                &[(sub, SUB, T0 + DAY), (other, OTHER, T0 + 30 * DAY)],
            );
            assert_eq!(
                slot.door_offer(&bytes, sub, T0),
                DoorDecision::Installed {
                    epoch: 2,
                    removed: vec![]
                }
            );
            assert!(
                slot.is_member_at(&sub, T0),
                "the committed set names the submitter"
            );
            assert_eq!(floor(&reg, &slot), 2, "the commit advanced the floor");
        }

        /// The staged intake's own refusals, each beside its control.
        #[test]
        fn the_door_refuses_each_case_and_never_fills() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);

            let foreign = snap(&MeshRoot::generate(), 5, &[(sub, SUB, until)]);
            assert_eq!(
                slot.door_offer(&foreign, sub, T0),
                DoorDecision::Refused(R::Signature),
                "another root's snapshot fails the root's signature alone"
            );
            // Root-signed and newer, refused by the full pass: one endpoint
            // under two names.
            let doubled = snap(
                &root,
                3,
                &[
                    (sub, SUB, until),
                    (sub, "00000000-0000-4000-8000-0000000000a9", until),
                ],
            );
            assert_eq!(
                slot.door_offer(&doubled, sub, T0),
                DoorDecision::Refused(R::Verify)
            );
            assert_eq!(
                slot.door_offer(b"not a snapshot", sub, T0),
                DoorDecision::Refused(R::Decode)
            );
            let unnamed = snap(&root, 2, &[(other, OTHER, until)]);
            assert_eq!(
                slot.door_offer(&unnamed, sub, T0),
                DoorDecision::Refused(R::NotNamed)
            );

            let two = snap(&root, 2, &[(sub, SUB, until), (other, OTHER, until)]);
            assert!(matches!(
                slot.door_offer(&two, sub, T0),
                DoorDecision::Installed { epoch: 2, .. }
            ));
            // The same bytes again: current, and only to a machine they name.
            assert_eq!(slot.door_offer(&two, sub, T0), DoorDecision::AlreadyCurrent);
            let stranger = ids(3)[2];
            assert_eq!(
                slot.door_offer(&two, stranger, T0),
                DoorDecision::Refused(R::CurrentNotNamed)
            );
            // An older snapshot that names the submitter (a removed machine
            // holds one): the same refusal as a stranger's bytes.
            let old = snap(&root, 1, &[(sub, SUB, until)]);
            assert_eq!(
                slot.door_offer(&old, sub, T0),
                DoorDecision::Refused(R::EarlyEpoch)
            );
            assert_eq!(slot.state.epoch(), 2);

            // An empty registered slot is never filled by the door.
            let empty_root = MeshRoot::generate();
            let empty = reg.get_or_create(&empty_root.root_public_sec1(), T0);
            let fill = snap(&empty_root, 1, &[(sub, SUB, until)]);
            assert_eq!(
                empty.door_offer(&fill, sub, T0),
                DoorDecision::Refused(R::EmptySlot)
            );
            assert!(empty.state.membership_is_empty());
        }

        /// Step 6 before step 7: bytes the root did not sign are refused at
        /// the signature at ANY epoch (below, at and above the installed
        /// one), so their epoch is never compared and never tells a
        /// voucher-holder the installed epoch or the floor.
        #[test]
        fn bytes_the_root_did_not_sign_never_reach_the_epoch_check() {
            use prost::Message as _;
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            let two = snap(&root, 2, &[(sub, SUB, until), (other, OTHER, until)]);
            assert!(matches!(
                slot.door_offer(&two, sub, T0),
                DoorDecision::Installed { epoch: 2, .. }
            ));
            for epoch in [1, 2, 9] {
                let mut forged = proxenos_mesh_cert::SignedSnapshot::decode(
                    snap(&root, epoch, &[(sub, SUB, until)]).as_slice(),
                )
                .unwrap();
                let last = forged.root_sig.len() - 1;
                forged.root_sig[last] ^= 0x01;
                assert_eq!(
                    slot.door_offer(&forged.encode_to_vec(), sub, T0),
                    DoorDecision::Refused(R::Signature),
                    "an unsigned epoch {epoch} reached a later step"
                );
            }
            assert_eq!(slot.state.epoch(), 2);
        }

        /// A wrapper that decodes around a payload whose own fields cannot be told
        /// apart: its version and authority cannot be read, and that is asked before
        /// the signature, so the door counts a decode refusal, not a signature one.
        #[test]
        fn a_payload_that_does_not_decode_is_a_decode_refusal() {
            use prost::Message as _;
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            let mut junk = proxenos_mesh_cert::SignedSnapshot::decode(
                snap(&root, 2, &[(sub, SUB, until), (other, OTHER, until)]).as_slice(),
            )
            .unwrap();
            // An unterminated varint: no payload decodes from it.
            junk.payload = vec![0xff; 8];
            assert_eq!(
                slot.door_offer(&junk.encode_to_vec(), sub, T0),
                DoorDecision::Refused(R::Decode)
            );
            assert_eq!(slot.state.epoch(), 1);
        }

        /// A payload whose version and authority can be read, with a certificate
        /// that does not decode, signed by no key: a signature refusal.
        #[test]
        fn an_unsigned_payload_with_a_cut_certificate_is_a_signature_refusal() {
            use prost::Message as _;
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            let mut cut = proxenos_mesh_cert::SignedSnapshot::decode(
                snap(&root, 2, &[(sub, SUB, until), (other, OTHER, until)]).as_slice(),
            )
            .unwrap();
            // One more certificate, cut short: tag 1 claims five bytes, one is there.
            cut.payload
                .extend_from_slice(&[0x22, 0x03, 0x0a, 0x05, 0x78]);
            assert_eq!(
                slot.door_offer(&cut.encode_to_vec(), sub, T0),
                DoorDecision::Refused(R::Signature)
            );
            assert_eq!(slot.state.epoch(), 1);
        }

        /// A publish that empties the slot between the early check and the
        /// decision: the door refuses at the decision and the slot stays
        /// empty. The candidate's epoch is ABOVE the emptying one, so only the
        /// decision's FILLED check can refuse it.
        #[test]
        fn a_publish_that_empties_the_slot_mid_intake_is_refused() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            let emptying = snap(&root, 2, &[]);
            let racer = slot.clone();
            once(&slot, Stage::BeforeDecision, move || {
                assert!(matches!(
                    racer.install_by(
                        Intake::Offer {
                            bytes: &emptying,
                            source: IngestSource::Publish,
                        },
                        None,
                        T0,
                    ),
                    InstallOutcome::Installed { epoch: 2, .. }
                ));
            });
            let bytes = snap(&root, 3, &[(sub, SUB, until), (other, OTHER, until)]);
            assert_eq!(
                slot.door_offer(&bytes, sub, T0),
                DoorDecision::Refused(R::FinalEmpty)
            );
            assert!(
                slot.state.membership_is_empty(),
                "the door never fills a slot"
            );
            assert_eq!(slot.state.epoch(), 2);
        }

        /// A concurrent newer epoch: the candidate is stale at the decision.
        #[test]
        fn a_concurrent_newer_epoch_refuses_the_stale_candidate() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            let newer = snap(&root, 4, &[(sub, SUB, until), (other, OTHER, until)]);
            let racer = slot.clone();
            once(&slot, Stage::BeforeDecision, move || {
                assert!(matches!(
                    racer.install_by(
                        Intake::Offer {
                            bytes: &newer,
                            source: IngestSource::Publish,
                        },
                        None,
                        T0,
                    ),
                    InstallOutcome::Installed { epoch: 4, .. }
                ));
            });
            let bytes = snap(&root, 3, &[(sub, SUB, until), (other, OTHER, until)]);
            assert_eq!(
                slot.door_offer(&bytes, sub, T0),
                DoorDecision::Refused(R::FinalEpoch)
            );
            assert_eq!(slot.state.epoch(), 4, "never backwards");
            assert_eq!(floor(&reg, &slot), 4);
        }

        /// Step 9 is the gate's one decision, so the door's epoch refusal
        /// there logs the gate's own `snapshot_rollback_refused` line, with
        /// source `door`, as every intake's does (the vehicle's second copy
        /// logged nothing).
        #[test]
        fn a_door_epoch_refusal_at_the_decision_logs_the_rollback_line() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            let newer = snap(&root, 4, &[(sub, SUB, until), (other, OTHER, until)]);
            let racer = slot.clone();
            once(&slot, Stage::BeforeDecision, move || {
                assert!(matches!(
                    racer.install_by(
                        Intake::Offer {
                            bytes: &newer,
                            source: IngestSource::Publish,
                        },
                        None,
                        T0,
                    ),
                    InstallOutcome::Installed { epoch: 4, .. }
                ));
            });
            let bytes = snap(&root, 3, &[(sub, SUB, until), (other, OTHER, until)]);
            let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
            let sink = buf.clone();
            let subscriber = tracing_subscriber::fmt()
                .with_ansi(false)
                .with_max_level(tracing::Level::WARN)
                .with_writer(move || LineSink(sink.clone()))
                .finish();
            let decision =
                tracing::subscriber::with_default(subscriber, || slot.door_offer(&bytes, sub, T0));
            assert_eq!(decision, DoorDecision::Refused(R::FinalEpoch));
            let logged = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
            let line = logged
                .lines()
                .find(|l| l.contains("snapshot_rollback_refused"))
                .unwrap_or_else(|| panic!("no rollback line was logged: {logged}"));
            assert!(line.contains("source=door"), "{line}");
        }

        struct LineSink(Arc<Mutex<Vec<u8>>>);

        impl std::io::Write for LineSink {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        /// A concurrent install of DIFFERENT bytes at the candidate's own
        /// epoch: the candidate is not strictly newer at the decision, so it
        /// is refused and the racing install stands. The floor alone cannot
        /// refuse it (the floor equals the epoch); only the decision's
        /// comparison with the installed epoch does.
        #[test]
        fn a_concurrent_install_at_the_same_epoch_refuses_the_candidate() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            let racing = snap(&root, 3, &[(sub, SUB, until), (other, OTHER, until)]);
            let candidate = snap(&root, 3, &[(sub, SUB, until - DAY), (other, OTHER, until)]);
            assert_ne!(racing, candidate);
            let racer = slot.clone();
            let theirs = racing.clone();
            once(&slot, Stage::BeforeDecision, move || {
                assert!(matches!(
                    racer.install_by(
                        Intake::Offer {
                            bytes: &theirs,
                            source: IngestSource::Publish,
                        },
                        None,
                        T0,
                    ),
                    InstallOutcome::Installed { epoch: 3, .. }
                ));
            });
            assert_eq!(
                slot.door_offer(&candidate, sub, T0),
                DoorDecision::Refused(R::FinalEpoch)
            );
            let served = match slot.coord_state().fetch(&root.root_public_sec1(), 0) {
                proxenos_mesh::coord_server::FetchOutcome::Newer { frame } => {
                    crate::store::list_in(&frame)
                }
                other => panic!("expected the installed bytes, got {other:?}"),
            };
            assert_eq!(served, racing, "the racing install stands");
        }

        /// A concurrent install of the very bytes submitted: the decision
        /// answers "already current" to the machine they name.
        #[test]
        fn a_concurrent_identical_install_answers_already_current() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            let bytes = snap(&root, 3, &[(sub, SUB, until), (other, OTHER, until)]);
            let racer = slot.clone();
            let same = bytes.clone();
            once(&slot, Stage::BeforeDecision, move || {
                assert!(matches!(
                    racer.install_by(
                        Intake::Offer {
                            bytes: &same,
                            source: IngestSource::Publish,
                        },
                        None,
                        T0,
                    ),
                    InstallOutcome::Installed { epoch: 3, .. }
                ));
            });
            assert_eq!(
                slot.door_offer(&bytes, sub, T0),
                DoorDecision::AlreadyCurrent
            );
        }

        /// "Already current" reads the CURRENT verified set: bytes installed
        /// at a clock that dropped the submitter (the member-cert ceiling)
        /// refuse it, and the same-epoch re-evaluation that heals the drop
        /// makes the same bytes current for it.
        #[test]
        fn already_current_follows_same_epoch_re_evaluation() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let early = T0;
            let slot = filled(&reg, &root, &[(other, OTHER, early + 85 * DAY)], early);
            // 100 days of life at `early` is over the ceiling: dropped there.
            let bytes = snap(
                &root,
                2,
                &[
                    (sub, SUB, early + 100 * DAY),
                    (other, OTHER, early + 85 * DAY),
                ],
            );
            assert!(matches!(
                slot.install_by(
                    Intake::Offer {
                        bytes: &bytes,
                        source: IngestSource::Publish,
                    },
                    None,
                    early,
                ),
                InstallOutcome::Installed { epoch: 2, .. }
            ));
            assert!(
                !slot.is_member_at(&sub, early),
                "ceiling-dropped at the install's clock"
            );
            assert_eq!(
                slot.door_offer(&bytes, sub, early),
                DoorDecision::Refused(R::CurrentNotNamed)
            );
            let later = early + 70 * DAY;
            assert!(matches!(
                slot.reevaluate(later),
                InstallOutcome::Installed { epoch: 2, .. }
            ));
            assert!(slot.is_member_at(&sub, later), "healed at the same epoch");
            assert_eq!(
                slot.door_offer(&bytes, sub, later),
                DoorDecision::AlreadyCurrent
            );
        }

        /// A prune between the door's early check and its decision: refused,
        /// nothing committed, the floor not advanced.
        #[test]
        fn a_prune_mid_intake_refuses_the_door() {
            let reg = Arc::new(registry());
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            prunable(&slot);
            let pruner = reg.clone();
            once(&slot, Stage::BeforeDecision, move || {
                assert_eq!(pruner.prune(*NOW).len(), 1);
            });
            let bytes = snap(&root, 2, &[(sub, SUB, until), (other, OTHER, until)]);
            assert_eq!(
                slot.door_offer(&bytes, sub, T0),
                DoorDecision::Refused(R::FinalDetached)
            );
            assert_eq!(slot.state.epoch(), 1);
            assert_eq!(floor(&reg, &slot), 1);
        }

        /// A slot pruned before the door reaches it is refused at step 5 and
        /// counted as `SlotDetached`, the one label for that condition.
        #[test]
        fn a_slot_pruned_before_the_door_is_refused_as_detached() {
            let reg = Arc::new(registry());
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            prunable(&slot);
            assert_eq!(reg.prune(*NOW).len(), 1);
            let bytes = snap(&root, 2, &[(sub, SUB, until), (other, OTHER, until)]);
            assert_eq!(
                slot.door_offer(&bytes, sub, T0),
                DoorDecision::Refused(R::SlotDetached)
            );
            assert_eq!(slot.state.epoch(), 1);
        }

        /// A slot pruned for being empty (past its warming window) is counted
        /// as detached, not empty: the gate's step 5 checks "still
        /// registered" before "filled", and nothing ahead of it checks either.
        #[test]
        fn a_slot_pruned_for_being_empty_is_refused_as_detached() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
            assert!(slot.state.membership_is_empty());
            assert_eq!(reg.prune(*NOW + WARMING), vec![slot.root_pub_hash()]);
            let bytes = snap(&root, 2, &[(sub, SUB, until), (other, OTHER, until)]);
            assert_eq!(
                slot.door_offer(&bytes, sub, T0),
                DoorDecision::Refused(R::SlotDetached)
            );
        }

        #[test]
        fn prune_skips_a_slot_mid_door_decision() {
            prune_skips_mid(|slot, root| {
                let (sub, other) = (ids(2)[0], ids(2)[1]);
                let until = T0 + 30 * DAY;
                let bytes = snap(root, 2, &[(sub, SUB, until), (other, OTHER, until)]);
                matches!(
                    slot.door_offer(&bytes, sub, T0),
                    DoorDecision::Installed { epoch: 2, .. }
                )
            });
        }

        /// Owed t9/47's bound: a slot due for reclaim whose decision lock is
        /// held at a tick is marked, every new intake on it then refuses
        /// before it takes the lock, and the next tick reclaims it. Each
        /// "tick" here runs INSIDE a decision when an intake reaches one (the
        /// adversary keeping the lock busy at every tick); with the mark, the
        /// second intake never reaches one.
        #[test]
        fn a_slot_held_busy_at_every_tick_is_reclaimed_within_two_ticks() {
            let reg = Arc::new(registry());
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            prunable(&slot);
            let mut ticks = 0;
            for epoch in 2..=3 {
                if slot.detached() {
                    break;
                }
                ticks += 1;
                let (pruner, ran) = (reg.clone(), Arc::new(AtomicBool::new(false)));
                let ran_inside = ran.clone();
                once(&slot, Stage::InDecision, move || {
                    let pruner = pruner.clone();
                    off_thread(move || pruner.prune(*NOW));
                    ran_inside.store(true, Ordering::Release);
                });
                let bytes = snap(&root, epoch, &[(sub, SUB, until), (other, OTHER, until)]);
                let _ = slot.door_offer(&bytes, sub, T0);
                slot.state.set_stage_hook(None);
                if !ran.load(Ordering::Acquire) {
                    // The intake took no decision: the tick runs on its own.
                    reg.prune(*NOW);
                }
            }
            assert!(
                slot.detached(),
                "a slot held busy at every tick was never reclaimed"
            );
            assert!(ticks <= 2, "reclaimed only after {ticks} ticks");
        }

        /// The publish path's read of owed t9/47's mark (`install_by`): the
        /// same bound as the door's intake above, driven by a member's
        /// publish. A tick inside the first publish's decision marks the
        /// slot; the second publish then refuses before it takes the lock,
        /// so the tick runs on its own and reclaims the slot.
        #[test]
        fn a_slot_held_busy_by_publishes_is_reclaimed_within_two_ticks() {
            let reg = Arc::new(registry());
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            prunable(&slot);
            let mut ticks = 0;
            for epoch in 2..=3 {
                if slot.detached() {
                    break;
                }
                ticks += 1;
                let (pruner, ran) = (reg.clone(), Arc::new(AtomicBool::new(false)));
                let ran_inside = ran.clone();
                once(&slot, Stage::InDecision, move || {
                    let pruner = pruner.clone();
                    off_thread(move || pruner.prune(*NOW));
                    ran_inside.store(true, Ordering::Release);
                });
                let bytes = snap(&root, epoch, &[(sub, SUB, until), (other, OTHER, until)]);
                let _ = slot.install_by(
                    Intake::Offer {
                        bytes: &bytes,
                        source: IngestSource::Publish,
                    },
                    Some(&[other]),
                    T0,
                );
                slot.state.set_stage_hook(None);
                if !ran.load(Ordering::Acquire) {
                    // The publish took no decision: the tick runs on its own.
                    reg.prune(*NOW);
                }
            }
            assert!(
                slot.detached(),
                "a slot held busy by publishes at every tick was never reclaimed"
            );
            assert!(ticks <= 2, "reclaimed only after {ticks} ticks");
        }

        /// The mark is a hint, read again at the intake (owed t9/47's
        /// mark): a tick inside the decision that FILLS an empty slot past
        /// its warming window marks it, and the commit then makes it no longer
        /// due. The next publish and the next door offer are decided, not
        /// refused as pruned.
        #[test]
        fn a_mark_left_by_a_tick_during_a_fill_refuses_nothing_after_it() {
            let reg = Arc::new(registry());
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = reg.get_or_create(&root.root_public_sec1(), T0);
            let past_window = T0 + WARMING;
            let pruner = reg.clone();
            once(&slot, Stage::InDecision, move || {
                let pruner = pruner.clone();
                off_thread(move || pruner.prune(past_window));
            });
            let fill = snap(&root, 1, &[(other, OTHER, until)]);
            let filled = slot.install_by(
                Intake::Offer {
                    bytes: &fill,
                    source: IngestSource::Publish,
                },
                Some(&[other]),
                past_window,
            );
            slot.state.set_stage_hook(None);
            assert!(matches!(filled, InstallOutcome::Installed { epoch: 1, .. }));
            assert!(
                slot.prune_pending.load(Ordering::Acquire) && !slot.detached(),
                "the tick inside the fill did not leave its mark"
            );
            the_next_intakes_are_decided(&slot, &root, (sub, other), until, past_window);
        }

        /// The same, for a horizon that lapsed and was renewed: a tick
        /// inside a publish's decision marks the lapsed slot, a voucher then
        /// moves its horizon, and the next publish and the next door offer
        /// are decided.
        #[test]
        fn a_mark_left_before_a_renewal_refuses_nothing_after_it() {
            let reg = Arc::new(registry());
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            prunable(&slot);
            let pruner = reg.clone();
            once(&slot, Stage::InDecision, move || {
                let pruner = pruner.clone();
                off_thread(move || pruner.prune(*NOW));
            });
            let publish = snap(&root, 2, &[(other, OTHER, until)]);
            let published = slot.install_by(
                Intake::Offer {
                    bytes: &publish,
                    source: IngestSource::Publish,
                },
                Some(&[other]),
                T0,
            );
            slot.state.set_stage_hook(None);
            assert!(matches!(
                published,
                InstallOutcome::Installed { epoch: 2, .. }
            ));
            assert!(
                slot.prune_pending.load(Ordering::Acquire) && !slot.detached(),
                "the tick inside the publish did not leave its mark"
            );
            slot.ratchet(until);
            the_next_intakes_are_decided(&slot, &root, (sub, other), until, T0);
        }

        /// The mark is read with prune's own test: a connection seated after
        /// a busy tick marked the slot makes prune keep it, so no intake
        /// refuses it as pruned either.
        #[test]
        fn a_mark_on_a_slot_with_a_live_connection_refuses_nothing() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            prunable(&slot);
            slot.prune_pending.store(true, Ordering::Release);
            assert!(reg.record_live(&slot, other, conn(other)), "seated");
            the_next_intakes_are_decided(&slot, &root, (sub, other), until, T0);
        }

        /// How long the hook below waits for its racer. The fixed path spends
        /// all of it on every run (the racer waits on the held `live`); the
        /// unfixed path must see the racer finish inside it (one seat and one
        /// verification), or the pin passes without the fix.
        const RACER_PATIENCE: std::time::Duration = std::time::Duration::from_secs(2);

        /// The mark is read in ONE observation of the slot: a racer that
        /// seats a connection and then empties the membership, started
        /// between the intake's two reads, cannot make the intake see "no
        /// connection" from before the seat and "due" from after the
        /// emptying. Prune would keep the slot at each moment (filled, then
        /// live), so the member's publish is decided, not refused as pruned.
        #[test]
        fn a_mark_is_read_in_one_observation_of_the_slot() {
            let reg = Arc::new(registry());
            let root = MeshRoot::generate();
            let other = ids(2)[1];
            let until = T0 + 30 * DAY;
            let past_window = T0 + WARMING;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            slot.prune_pending.store(true, Ordering::Release);
            assert!(!slot.due_for_reclaim(past_window), "filled, not lapsed");
            assert_eq!(slot.live_conn_count(), 0);
            type Racer = Arc<Mutex<Option<std::thread::JoinHandle<()>>>>;
            let racer: Racer = Arc::default();
            let (seats, seat, handle) = (reg.clone(), slot.clone(), racer.clone());
            let emptying = snap(&root, 2, &[]);
            once(&slot, Stage::ReclaimBetweenReads, move || {
                let (reg, slot, emptying) = (seats.clone(), seat.clone(), emptying.clone());
                let (done, finished) = std::sync::mpsc::channel();
                *handle.lock().unwrap() = Some(std::thread::spawn(move || {
                    assert!(reg.record_live(&slot, other, conn(other)), "seated");
                    let _ = slot.install_by(
                        Intake::Offer {
                            bytes: &emptying,
                            source: IngestSource::Publish,
                        },
                        None,
                        past_window,
                    );
                    let _ = done.send(());
                }));
                let _ = finished.recv_timeout(RACER_PATIENCE);
            });
            let publish = snap(&root, 3, &[(other, OTHER, until)]);
            let published = slot.install_by(
                Intake::Offer {
                    bytes: &publish,
                    source: IngestSource::Publish,
                },
                Some(&[other]),
                past_window,
            );
            racer
                .lock()
                .unwrap()
                .take()
                .expect("the hook started the racer")
                .join()
                .expect("the racer ran");
            slot.state.set_stage_hook(None);
            let refused = matches!(
                &published,
                InstallOutcome::Invalid { reason } if reason == SLOT_DETACHED_REASON
            );
            assert!(
                !refused,
                "a publish to a slot prune would keep was refused as pruned"
            );
        }

        /// Two named members offer the door the same next snapshot, and one
        /// is installed between the other's early "already current" check
        /// and its epoch check. The other is told "already current", not
        /// refused as early, and no equal epoch reaches the certificate pass.
        #[test]
        fn a_racing_identical_door_offer_answers_already_current() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(other, OTHER, until)], T0);
            let bytes = snap(&root, 2, &[(sub, SUB, until), (other, OTHER, until)]);
            let racer = slot.clone();
            let same = bytes.clone();
            once(&slot, Stage::DoorEarlyChecked, move || {
                assert!(matches!(
                    racer.install_by(
                        Intake::Offer {
                            bytes: &same,
                            source: IngestSource::Publish,
                        },
                        Some(&[other]),
                        T0,
                    ),
                    InstallOutcome::Installed { epoch: 2, .. }
                ));
            });
            assert_eq!(
                slot.door_offer(&bytes, sub, T0),
                DoorDecision::AlreadyCurrent
            );
            slot.state.set_stage_hook(None);
            assert_eq!(slot.state.epoch(), 2);
        }

        /// An offer at the installed epoch in other bytes is refused as early
        /// at step 7 and never reaches the certificate pass (#867's security
        /// review; ADR 0028 rule 7's cost). The race above passes without
        /// step 7's equal-epoch check, through step 9's identical-bytes arm,
        /// so this pin is that check's own. The twin would also fail the
        /// certificate pass (one endpoint under two names), so a pass run
        /// before step 7 refuses it as `Verify`, not `EarlyEpoch`.
        #[test]
        fn a_door_offer_at_the_installed_epoch_in_other_bytes_is_refused_as_early() {
            let reg = registry();
            let root = MeshRoot::generate();
            let (sub, other) = (ids(2)[0], ids(2)[1]);
            let until = T0 + 30 * DAY;
            let slot = filled(&reg, &root, &[(sub, SUB, until), (other, OTHER, until)], T0);
            // Epoch 1, as installed, in other bytes that the certificate pass
            // refuses: `sub` under two names.
            let twin = snap(
                &root,
                1,
                &[
                    (sub, SUB, until),
                    (sub, "00000000-0000-4000-8000-0000000000a9", until),
                ],
            );
            assert_eq!(
                slot.door_offer(&twin, sub, T0),
                DoorDecision::Refused(R::EarlyEpoch)
            );
            assert_eq!(slot.state.epoch(), 1);
        }

        /// After a mark the slot no longer warrants: a member's publish
        /// installs the next epoch, and a door offer naming `sub` the one
        /// after it.
        fn the_next_intakes_are_decided(
            slot: &MeshSlot,
            root: &MeshRoot,
            (sub, other): ([u8; 32], [u8; 32]),
            until: u64,
            now: u64,
        ) {
            let current = slot.state.epoch();
            let publish = snap(root, current + 1, &[(other, OTHER, until)]);
            let published = slot.install_by(
                Intake::Offer {
                    bytes: &publish,
                    source: IngestSource::Publish,
                },
                Some(&[other]),
                now,
            );
            assert!(
                matches!(published, InstallOutcome::Installed { .. }),
                "a publish to a slot no longer due was refused: {published:?}"
            );
            let offer = snap(
                root,
                current + 2,
                &[(sub, SUB, until), (other, OTHER, until)],
            );
            let offered = slot.door_offer(&offer, sub, now);
            assert!(
                matches!(offered, DoorDecision::Installed { .. }),
                "a door offer to a slot no longer due was refused: {offered:?}"
            );
        }
    }

    /// Which lists reach the certificate pass, when it runs, and whose turn it is
    /// (owed t9/95).
    mod turns {
        use std::sync::atomic::AtomicUsize;
        use std::sync::mpsc;
        use std::time::Duration;

        use super::*;
        use crate::store::Stage;

        const A: &str = "00000000-0000-4000-8000-0000000000a1";
        const B: &str = "00000000-0000-4000-8000-0000000000a2";

        /// Count the certificate passes of `slot`.
        fn count_passes(slot: &MeshSlot) -> Arc<AtomicUsize> {
            let passes = Arc::new(AtomicUsize::new(0));
            let counted = passes.clone();
            slot.state.set_stage_hook(Some(Arc::new(move |stage| {
                if stage == Stage::Pass {
                    counted.fetch_add(1, Ordering::SeqCst);
                }
            })));
            passes
        }

        /// Hold the first arrival at `at` until the sender is used or dropped. The
        /// receiver hears of it.
        fn hold_first(slot: &MeshSlot, at: Stage) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
            let (arrived_tx, arrived) = mpsc::channel();
            let (release, released) = mpsc::channel::<()>();
            let held = Mutex::new(Some((arrived_tx, released)));
            slot.state.set_stage_hook(Some(Arc::new(move |stage| {
                if stage != at {
                    return;
                }
                let first = held.lock().unwrap().take();
                if let Some((arrived, released)) = first {
                    arrived.send(()).unwrap();
                    let _ = released.recv();
                }
            })));
            (arrived, release)
        }

        /// A slot filled at `epoch` with two members, and their ids.
        fn filled(reg: &SlotRegistry, epoch: u64) -> (MeshRoot, Arc<MeshSlot>, Vec<[u8; 32]>) {
            let root = MeshRoot::generate();
            let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
            let idv = ids(3);
            let bytes = snapshot_bytes(&root, epoch, &[(idv[0], A), (idv[1], B)], &[]);
            assert!(matches!(
                slot.install(&bytes, IngestSource::Boot),
                InstallOutcome::Installed { members: 2, .. }
            ));
            (root, slot, idv)
        }

        fn refusal(answer: InstallDisposition) -> String {
            match answer {
                InstallDisposition::Invalid { reason } => reason,
                other => panic!("not refused: {other:?}"),
            }
        }

        fn refusal_of(outcome: InstallOutcome) -> String {
            match outcome {
                InstallOutcome::Invalid { reason } => reason,
                other => panic!("not refused: {other:?}"),
            }
        }

        /// A member's list is asked for its bytes, the root's signature and its
        /// epoch, in this order, before its certificates are verified.
        #[tokio::test]
        async fn a_publish_reaches_the_pass_only_with_a_newer_signed_list() {
            use InstallDisposition as D;
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 5);
            let passes = count_passes(&slot);
            let me = idv[0];
            let good = |epoch| snapshot_bytes(&root, epoch, &[(me, A), (idv[2], B)], &[]);
            // One endpoint under two names: the root signed it, and the pass refuses it.
            let broken = |epoch| snapshot_bytes(&root, epoch, &[(me, A), (me, B)], &[]);
            let installed = slot.state.coord_state().fetch(&root.root_public_sec1(), 0);
            let FetchOutcome::Newer { frame } = installed else {
                panic!("the slot serves its list: {installed:?}");
            };
            let held = crate::store::list_in(&frame);
            let mut unsigned = proxenos_mesh_cert::SignedSnapshot::decode(&*good(6)).unwrap();
            unsigned.root_sig[10] ^= 1;
            let rollback = |current, candidate| D::RollbackRefused { current, candidate };

            for (what, bytes, want, cost) in [
                (
                    "the installed bytes",
                    held,
                    D::AlreadyCurrent { epoch: 5 },
                    0,
                ),
                ("an older list", good(4), rollback(5, 4), 0),
                ("an equal epoch in other bytes", good(5), rollback(5, 5), 0),
                ("an older and broken list", broken(4), rollback(5, 4), 0),
            ] {
                assert_eq!(slot.publish(me, bytes).await, want, "{what}");
                assert_eq!(passes.swap(0, Ordering::SeqCst), cost, "{what}: passes");
            }
            let said = refusal(slot.publish(me, unsigned.encode_to_vec()).await);
            assert!(said.starts_with("verify: "), "{said}");
            let said = refusal(slot.publish(me, b"no list".to_vec()).await);
            assert!(said.starts_with("decode: "), "{said}");
            assert_eq!(passes.swap(0, Ordering::SeqCst), 0, "neither is signed");

            let said = refusal(slot.publish(me, broken(6)).await);
            assert!(said.starts_with("verify: "), "{said}");
            assert_eq!(passes.swap(0, Ordering::SeqCst), 1, "newer and broken");

            // Below the root's floor, although above what this slot holds.
            slot.fence().advance(9);
            assert_eq!(slot.publish(me, good(7)).await, rollback(9, 7));
            assert_eq!(passes.swap(0, Ordering::SeqCst), 0, "below the floor");
            assert_eq!(slot.publish(me, good(9)).await, D::Installed { epoch: 9 });
            assert_eq!(passes.load(Ordering::SeqCst), 1, "newer");
        }

        /// An empty slot tells a publisher whom the list does not name nothing of
        /// the floor: it hears of the list alone, as before.
        #[tokio::test]
        async fn an_empty_slot_says_nothing_of_its_floor_to_a_stranger() {
            let reg = registry();
            let root = MeshRoot::generate();
            let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
            slot.fence().advance(9);
            let idv = ids(2);
            let old = snapshot_bytes(&root, 3, &[(idv[0], A)], &[]);
            let said = refusal(slot.publish(idv[1], old.clone()).await);
            assert!(said.contains("publisher not included"), "{said}");
            assert_eq!(
                slot.publish(idv[0], old).await,
                InstallDisposition::RollbackRefused {
                    current: 9,
                    candidate: 3
                }
            );
        }

        /// Machines hand each other a new list, so all of them send it at about the
        /// same time. It is verified once.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn one_new_list_from_twenty_machines_costs_one_pass() {
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let passes = count_passes(&slot);
            let list = snapshot_bytes(&root, 2, &[(idv[0], A), (idv[1], B)], &[]);
            let sent: Vec<_> = (0..20)
                .map(|_| {
                    let (slot, me, list) = (slot.clone(), idv[0], list.clone());
                    tokio::spawn(async move { slot.publish(me, list).await })
                })
                .collect();
            let mut installed = 0;
            for answer in sent {
                match answer.await.unwrap() {
                    InstallDisposition::Installed { epoch: 2 } => installed += 1,
                    InstallDisposition::AlreadyCurrent { epoch: 2 } => {}
                    other => panic!("{other:?}"),
                }
            }
            assert_eq!((installed, passes.load(Ordering::SeqCst)), (1, 1));
        }

        /// Two lists of one mesh, the first held in its pass, leave both of the
        /// runtime's workers to the others: another mesh is answered meanwhile.
        #[test]
        fn a_held_pass_leaves_the_workers_to_other_meshes() {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let (_, other, _) = filled(&reg, 1);
            let (arrived, release) = hold_first(&slot, Stage::Pass);
            let me = idv[0];
            let publish = |epoch| {
                let list = snapshot_bytes(&root, epoch, &[(me, A), (idv[1], B)], &[]);
                let slot = slot.clone();
                runtime.spawn(async move { slot.publish(me, list).await })
            };
            let first = publish(2);
            arrived.recv_timeout(Duration::from_secs(10)).unwrap();
            let second = publish(3);

            // Both workers must be free at once: each of the two holds one until
            // the other is there.
            let (met_tx, met) = mpsc::channel();
            let meeting = Arc::new(std::sync::Barrier::new(2));
            for _ in 0..2 {
                let (met_tx, meeting, other) = (met_tx.clone(), meeting.clone(), other.clone());
                runtime.spawn(async move {
                    meeting.wait();
                    met_tx.send(other.is_member(&me)).unwrap();
                });
            }
            for _ in 0..2 {
                let answered = met.recv_timeout(Duration::from_secs(10));
                assert_eq!(answered, Ok(true), "the other mesh is answered");
            }
            assert!(!first.is_finished() && !second.is_finished());
            release.send(()).unwrap();
            runtime.block_on(async {
                assert!(first.await.unwrap().installed());
                assert!(second.await.unwrap().installed());
            });
        }

        const PATIENCE: Duration = Duration::from_secs(30);

        async fn comes(what: &str, done: impl Fn() -> bool) {
            let polled = async {
                while !done() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            tokio::time::timeout(PATIENCE, polled).await.expect(what);
        }

        /// The turn belongs to the pass: a publisher who goes away does not give it
        /// back, and the list it left is installed all the same. The pass's end
        /// does, after a panic too, whose publisher hears "busy" and which has its line
        /// in the journal.
        #[tokio::test]
        async fn a_turn_is_given_back_by_the_end_of_the_pass() {
            let journal = tempfile::NamedTempFile::new().unwrap();
            let sink = journal.reopen().unwrap();
            let log = crate::logging::subscriber(None, move || sink.try_clone().unwrap());
            let _here = tracing::dispatcher::set_default(&tracing::Dispatch::new(log));
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let me = idv[0];
            let list = |epoch| snapshot_bytes(&root, epoch, &[(me, A), (idv[1], B)], &[]);
            let publish = |epoch| {
                let (slot, list) = (slot.clone(), list(epoch));
                tokio::spawn(async move { slot.publish(me, list).await })
            };
            let (arrived, release) = hold_first(&slot, Stage::Pass);
            let left = publish(2);
            let arrived = tokio::task::spawn_blocking(move || arrived.recv());
            arrived.await.unwrap().unwrap();
            left.abort();
            assert!(left.await.unwrap_err().is_cancelled());
            assert!(slot.passes.try_now().is_none(), "the pass still runs");
            release.send(()).unwrap();
            drop(slot.passes.wait(0).await.expect("the pass ended"));
            assert_eq!(slot.state.epoch(), 2);

            slot.state.set_stage_hook(Some(Arc::new(|stage| {
                assert_ne!(stage, Stage::Pass, "a pass that panics");
            })));
            assert_eq!(refusal(publish(3).await.unwrap()), BUSY_REASON);
            assert!(slot.passes.try_now().is_some(), "after a panic");
            comes("the panic's line", || {
                let journal = std::fs::read_to_string(journal.path()).unwrap();
                journal.contains("coord task panicked")
            })
            .await;
            slot.state.set_stage_hook(None);
            assert!(publish(4).await.unwrap().installed());
        }

        /// A list whose turn comes when the runtime is stopping gets no pass. That is
        /// no panic: its sender hears "busy".
        #[test]
        fn a_pass_that_a_stop_keeps_from_running_is_no_panic() {
            use std::task::{Context, Poll, Waker};
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let reg = Arc::new(registry());
            let (root, slot, idv) = filled(&reg, 1);
            let passes = count_passes(&slot);
            let (door, request) = door_to(&reg, &root);
            let list = snapshot_bytes(&root, 2, &[(idv[0], A), (idv[2], B)], &[]);
            let handle = runtime.handle().clone();
            drop(runtime);
            let _stopped = handle.enter();
            let mut cx = Context::from_waker(Waker::noop());

            let mut publish = slot.publish(idv[0], list.clone());
            let Poll::Ready(answer) = publish.as_mut().poll(&mut cx) else {
                panic!("a publish waits for a pass that never runs");
            };
            assert_eq!(refusal(answer), BUSY_REASON);
            let mut offer = Box::pin(door.decide_in_turn(idv[2], request(list)));
            let Poll::Ready(answer) = offer.as_mut().poll(&mut cx) else {
                panic!("an offer waits for a pass that never runs");
            };
            let key = Some(slot.root_pub_hash());
            assert_eq!(answer, (key, Err(crate::door::DoorRefusal::Busy)));
            assert_eq!(passes.load(Ordering::SeqCst), 0);
            assert!(slot.passes.try_now().is_some(), "both turns are back");
        }

        /// A list that waits for its turn stays when its connection goes, with the
        /// coordinator's old endpoint and with a stop. It has its pass when its turn
        /// comes, and one is enough for both times it was sent.
        #[tokio::test]
        async fn a_list_that_waits_outlives_the_endpoint_it_came_by() {
            use proxenos_ipc::{
                AdmissionHook, BindAddr, IrohTransport, MeshConn, RegistrationExemption, SourceCap,
            };
            use proxenos_mesh::COORD_ALPN;
            use proxenos_mesh::coord::{
                CoordRequest, CoordResponse, FetchRequest, PublishRequest,
                coord_request::Body as Ask, read_frame, write_frame,
            };

            let reg = Arc::new(registry());
            let (root, slot, idv) = filled(&reg, 1);
            let passes = count_passes(&slot);
            let me = idv[0];
            let list = snapshot_bytes(&root, 2, &[(me, A), (idv[1], B)], &[]);

            // The coordinator, as `run_hosted` serves it, on loopback and no relay.
            let own = iroh::SecretKey::from_bytes(&[0xC0; 32]);
            let own_id = *own.public().as_bytes();
            let bound = Arc::new(Mutex::new(Vec::<Arc<IrohTransport>>::new()));
            let bind = {
                let (reg, bound) = (reg.clone(), bound.clone());
                move || {
                    let view: Arc<dyn MembershipView> = reg.clone();
                    let (own, bound) = (own.clone(), bound.clone());
                    async move {
                        let endpoint = IrohTransport::bind_exempt(
                            RegistrationExemption::HostedCoordinator,
                            own,
                            iroh::RelayMode::Disabled,
                            view,
                            BindAddr::LoopbackOnly,
                            None,
                            SourceCap::off(),
                        )
                        .await?;
                        bound.lock().unwrap().push(endpoint.transport().clone());
                        Ok(endpoint)
                    }
                }
            };
            let gate = crate::access::MeshAccessControl::with_entitlement(
                events(),
                reg.clone(),
                vec![],
                WARMING,
                own_id,
            );
            let stop = tokio_util::sync::CancellationToken::new();
            let serving = tokio::spawn(crate::replace::serve_hosted(
                reg.clone(),
                Arc::new(gate),
                Clients::default(),
                bind().await.unwrap(),
                bind,
                crate::replace::Policy {
                    after_arrivals: 2,
                    min_gap: Duration::ZERO,
                    own_close_gap: Duration::ZERO,
                    old_endpoint_out: Duration::from_secs(2),
                    on_own_relay: None,
                },
                stop.clone(),
            ));

            let (member, _registrar) = IrohTransport::bind(
                iroh::SecretKey::from_bytes(&[1; 32]),
                vec![COORD_ALPN.to_vec()],
                iroh::RelayMode::Disabled,
                AdmissionHook::with_view(Arc::new(crate::door::AdmitAny)),
                true,
                None,
            )
            .await
            .unwrap();
            let dial = async || -> Arc<dyn MeshConn> {
                let at = bound.lock().unwrap().last().unwrap().bound_sockets();
                let dialed = member.dial_for_test(own_id, &at, COORD_ALPN).await;
                dialed.expect("the coordinator lets its member in")
            };
            // Bind the session to the slot, then send the list and leave it waiting.
            let send = async || {
                let conn = dial().await;
                let mut stream = conn.open_stream().await.unwrap();
                let fetch = Ask::Fetch(FetchRequest {
                    authority_key_sec1: root.root_public_sec1(),
                    installed_epoch: 1,
                });
                let fetch = CoordRequest { body: Some(fetch) };
                write_frame(&mut stream, &fetch).await.unwrap();
                read_frame::<_, CoordResponse>(&mut stream).await.unwrap();
                let mut stream = conn.open_stream().await.unwrap();
                let publish = Ask::Publish(PublishRequest {
                    snapshot: list.clone(),
                });
                let publish = CoordRequest {
                    body: Some(publish),
                };
                write_frame(&mut stream, &publish).await.unwrap();
                comes("its sender waits", || slot.waiting.heard_by() == 1).await;
                (conn, stream)
            };

            let turn = slot.passes.try_now().unwrap();
            let _first = send().await;
            // The second arrival: one that is refused.
            let (stranger, _registrar) = IrohTransport::bind(
                iroh::SecretKey::from_bytes(&[0x77; 32]),
                vec![COORD_ALPN.to_vec()],
                iroh::RelayMode::Disabled,
                AdmissionHook::with_view(Arc::new(crate::door::AdmitAny)),
                true,
                None,
            )
            .await
            .unwrap();
            let at = bound.lock().unwrap().last().unwrap().bound_sockets();
            let _ = stranger.dial_for_test(own_id, &at, COORD_ALPN).await;
            comes("a new endpoint", || bound.lock().unwrap().len() == 2).await;
            comes("its sender is gone", || slot.waiting.heard_by() == 0).await;
            assert!(slot.waiting.occupied(), "it outlives the old endpoint");

            let _at_the_new_one = send().await;
            stop.cancel();
            let stopped = tokio::time::timeout(PATIENCE, serving).await;
            stopped.expect("the stop does not wait for a turn").unwrap();
            assert!(slot.waiting.occupied(), "it outlives the service");

            assert_eq!(passes.load(Ordering::SeqCst), 0, "no turn yet");
            drop(turn);
            comes("the list is installed", || slot.state.epoch() == 2).await;
            assert_eq!(passes.load(Ordering::SeqCst), 1);
            assert!(!slot.passes.somebody_waits(), "its room is free");
        }

        /// A publisher whose list gets no turn hears "busy" after 10 s, and only then.
        /// The list keeps its place. A list that needs no pass never waits.
        #[tokio::test(start_paused = true)]
        async fn a_list_waits_ten_seconds_for_its_turn() {
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 5);
            let me = idv[0];
            let list = |epoch| snapshot_bytes(&root, epoch, &[(me, A), (idv[1], B)], &[]);
            let journal = tempfile::NamedTempFile::new().unwrap();
            let sink = journal.reopen().unwrap();
            let _guard =
                tracing::subscriber::set_default(crate::logging::subscriber(None, move || {
                    sink.try_clone().unwrap()
                }));
            let turn = slot.passes.try_now().unwrap();
            let asked = tokio::time::Instant::now();
            assert!(matches!(
                slot.publish(me, list(4)).await,
                InstallDisposition::RollbackRefused { .. }
            ));
            assert_eq!(asked.elapsed(), Duration::ZERO, "an older list");
            assert_eq!(
                refusal(slot.publish(me, list(6)).await),
                "busy: the coordinator has no room for this list now"
            );
            assert_eq!(asked.elapsed().as_secs(), 10);
            let journal = std::fs::read_to_string(journal.path()).unwrap();
            let busy = journal.lines().filter(|l| l.contains("busy: "));
            assert_eq!(
                busy.count(),
                1,
                "the relay's operator hears of it: {journal}"
            );
            assert!(slot.waiting.occupied(), "the list keeps its place");
            drop(turn);
            installed_at(&slot, 6).await;
        }

        /// A publisher whose list has its pass waits for the end of it, after the 10 s
        /// too: it hears the pass's answer and not "busy".
        #[tokio::test(start_paused = true)]
        async fn a_pass_that_has_begun_is_waited_for_after_ten_seconds() {
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let (arrived, release) = hold_first(&slot, Stage::Pass);
            let list = snapshot_bytes(&root, 2, &[(idv[0], A)], &[]);
            let sent = sends(&slot, idv[0], &list).await;
            let arrived = tokio::task::spawn_blocking(move || arrived.recv());
            arrived.await.unwrap().unwrap();
            tokio::time::advance(Duration::from_secs(11)).await;
            tokio::task::yield_now().await;
            assert!(!sent.is_finished(), "an answer before the pass has ended");
            release.send(()).unwrap();
            assert!(sent.await.unwrap().installed());
            assert_eq!(slot.state.epoch(), 2);
        }

        /// Until the slot holds `epoch`. The slot is asked, since a push that came
        /// before the subscription is not kept. The test's own limit ends a wait in vain.
        async fn installed_at(slot: &MeshSlot, epoch: u64) {
            let mut pushes = slot.state.subscribe();
            while slot.state.epoch() < epoch {
                pushes.changed().await.unwrap();
            }
            assert_eq!(slot.state.epoch(), epoch);
        }

        /// Publish on a task of its own, and let it get as far as it can.
        async fn sends(
            slot: &Arc<MeshSlot>,
            me: [u8; 32],
            list: &[u8],
        ) -> JoinHandle<InstallDisposition> {
            let (slot, list) = (slot.clone(), list.to_vec());
            let sent = tokio::spawn(async move { slot.publish(me, list).await });
            tokio::task::yield_now().await;
            sent
        }

        /// Four meshes send a new list as soon as their last one is settled, on a box
        /// with one turn. A fifth mesh's list still has its pass, after one of each at
        /// most, although its publisher heard "busy" and never came back.
        #[tokio::test(start_paused = true)]
        async fn a_list_has_its_turn_while_four_meshes_send_without_end() {
            const FIFTH: usize = 4;
            let reg = with_one_turn();
            let meshes: Vec<_> = (0..5).map(|_| filled(&reg, 1)).collect();
            let passes = Arc::new(Mutex::new(Vec::new()));
            for (n, (_, slot, _)) in meshes.iter().enumerate() {
                let passes = passes.clone();
                slot.state.set_stage_hook(Some(Arc::new(move |stage| {
                    if stage == Stage::Pass {
                        passes.lock().unwrap().push(n);
                    }
                })));
            }
            let (_, busy, _) = filled(&reg, 1);
            let turn = busy.passes.try_now().unwrap();

            let mut others = Vec::new();
            let mut meshes = meshes.into_iter();
            for (root, slot, idv) in meshes.by_ref().take(FIFTH) {
                others.push(tokio::spawn(async move {
                    for epoch in 2..=u64::MAX {
                        let list = snapshot_bytes(&root, epoch, &[(idv[0], A)], &[]);
                        let mut sent = 0;
                        while slot.state.epoch() < epoch {
                            // Refusals at once, without end, would keep the paused clock
                            // from moving.
                            assert!(sent < 100, "epoch {epoch} is never settled");
                            slot.publish(idv[0], list.clone()).await;
                            sent += 1;
                        }
                    }
                }));
                tokio::task::yield_now().await;
            }
            let (root, slot, idv) = meshes.next().unwrap();
            let list = snapshot_bytes(&root, 2, &[(idv[0], A)], &[]);
            assert_eq!(refusal(slot.publish(idv[0], list).await), BUSY_REASON);
            drop(turn);
            let began = std::time::Instant::now();
            let ahead = loop {
                assert!(began.elapsed() < Duration::from_secs(30), "no pass for it");
                let so_far = passes.lock().unwrap().clone();
                if let Some(ahead) = so_far.iter().position(|n| *n == FIFTH) {
                    break ahead;
                }
                assert!(so_far.len() < 40, "never its turn: {so_far:?}");
                tokio::task::yield_now().await;
            };
            assert!(ahead <= 4, "{ahead} passes before it");
            installed_at(&slot, 2).await;
            for other in others {
                assert!(!other.is_finished(), "it sends to the end");
                other.abort();
            }
        }

        /// A mesh has one place. A newer list takes it from the one that waits, whose
        /// publisher hears "busy" at once; an older one does not.
        #[tokio::test(start_paused = true)]
        async fn a_newer_list_takes_the_place_of_the_one_that_waits() {
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let passes = count_passes(&slot);
            let list = |epoch| snapshot_bytes(&root, epoch, &[(idv[0], A)], &[]);
            let turn = slot.passes.try_now().unwrap();
            let asked = tokio::time::Instant::now();
            let third = sends(&slot, idv[0], &list(3)).await;
            let fourth = sends(&slot, idv[0], &list(4)).await;
            assert_eq!(refusal(third.await.unwrap()), BUSY_REASON);
            assert_eq!(refusal(slot.publish(idv[0], list(2)).await), BUSY_REASON);
            assert_eq!(asked.elapsed(), Duration::ZERO);
            drop(turn);
            assert_eq!(
                fourth.await.unwrap(),
                InstallDisposition::Installed { epoch: 4 }
            );
            assert_eq!(passes.load(Ordering::SeqCst), 1);
            assert!(!slot.passes.somebody_waits(), "the room of both is free");
        }

        /// Copies of the list that waits hear its answer, after one pass. Another list
        /// with the same epoch hears "busy" at once, and the first one stays.
        #[tokio::test(start_paused = true)]
        async fn copies_of_a_list_wait_with_it() {
            use InstallDisposition as D;
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let passes = count_passes(&slot);
            let list = snapshot_bytes(&root, 2, &[(idv[0], A), (idv[1], B)], &[]);
            let other = snapshot_bytes(&root, 2, &[(idv[0], A)], &[]);
            let turn = slot.passes.try_now().unwrap();
            let asked = tokio::time::Instant::now();
            let first = sends(&slot, idv[0], &list).await;
            let second = sends(&slot, idv[1], &list).await;
            let third = sends(&slot, idv[1], &rewrapped(&list)).await;
            assert_eq!(refusal(slot.publish(idv[0], other).await), BUSY_REASON);
            assert_eq!(asked.elapsed(), Duration::ZERO);
            drop(turn);
            assert_eq!(first.await.unwrap(), D::Installed { epoch: 2 });
            assert_eq!(second.await.unwrap(), D::AlreadyCurrent { epoch: 2 });
            assert_eq!(third.await.unwrap(), D::AlreadyCurrent { epoch: 2 });
            assert_eq!(passes.load(Ordering::SeqCst), 1);
            assert!(slot.is_member(&idv[1]), "the list that came first");
        }

        /// The same signed list in other bytes: an unknown field beside it, which the
        /// signature does not cover.
        fn rewrapped(list: &[u8]) -> Vec<u8> {
            [list, &[0x18, 1]].concat()
        }

        /// `list` in `bytes` bytes: an unknown field of zeros beside it.
        fn filled_up(mut list: Vec<u8>, bytes: usize) -> Vec<u8> {
            let zeros = bytes - list.len() - 4;
            assert!((1 << 14..1 << 21).contains(&zeros), "a length of 3 bytes");
            let length = [
                zeros as u8 | 0x80,
                (zeros >> 7) as u8 | 0x80,
                (zeros >> 14) as u8,
            ];
            list.push(0x1a);
            list.extend(length);
            list.resize(bytes, 0);
            list
        }

        /// The size of a list is asked before its signature, in an empty slot too.
        #[tokio::test]
        async fn the_size_of_a_list_is_asked_before_its_signature() {
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let list = snapshot_bytes(&root, 2, &[(idv[0], A)], &[]);
            let mut forged = proxenos_mesh_cert::SignedSnapshot::decode(&*list).unwrap();
            forged.root_sig[10] ^= 1;
            let forged = |bytes| filled_up(forged.encode_to_vec(), bytes);
            let empty = reg.get_or_create(&MeshRoot::generate().root_public_sec1(), *NOW);
            for slot in [&slot, &empty] {
                let said = refusal(slot.publish(idv[0], forged(MAX_LIST_BYTES + 1)).await);
                assert_eq!(said, TOO_LARGE_REASON);
                let said = refusal(slot.publish(idv[0], forged(MAX_LIST_BYTES)).await);
                assert!(said.starts_with("verify: "), "{said}");
            }
        }

        /// The bytes that the slot holds are "already current" whatever their size: a
        /// boot file has no such bound.
        #[tokio::test]
        async fn an_installed_list_past_the_bound_is_already_current() {
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let list = snapshot_bytes(&root, 2, &[(idv[0], A)], &[]);
            let list = filled_up(list, MAX_LIST_BYTES + 1);
            slot.install(&list, IngestSource::Boot);
            assert_eq!(
                slot.publish(idv[0], list).await,
                InstallDisposition::AlreadyCurrent { epoch: 2 }
            );
        }

        /// The bounds on one list are exact, and they come before the wait. Past
        /// either the answer is not "busy", which would ask for the list again.
        #[tokio::test(start_paused = true)]
        async fn a_list_past_a_bound_is_refused_without_a_pass() {
            assert_eq!((MAX_LIST_CERTS, MAX_LIST_BYTES), (2_048, 1_048_576));
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let passes = count_passes(&slot);
            // Certificates that do not verify count too: each costs its look.
            let good = root.mint(payload(idv[0], A)).unwrap();
            let bad = proxenos_mesh_cert::DeviceCert {
                payload: vec![],
                root_sig: vec![],
            };
            let list = |epoch, certs: usize| {
                let mut all = vec![bad.clone(); certs];
                all[0] = good.clone();
                let list = root.sign_snapshot(epoch, &all, &[]).unwrap();
                list.encode_to_vec()
            };
            let long = |epoch, bytes| filled_up(list(epoch, 1), bytes);
            let turn = slot.passes.try_now().unwrap();
            let asked = tokio::time::Instant::now();
            for past in [list(2, MAX_LIST_CERTS + 1), long(2, MAX_LIST_BYTES + 1)] {
                assert_eq!(refusal(slot.publish(idv[0], past).await), TOO_LARGE_REASON);
            }
            assert_eq!(asked.elapsed(), Duration::ZERO);
            assert!(!slot.waiting.occupied());
            drop(turn);
            assert_eq!(passes.load(Ordering::SeqCst), 0);
            assert!(TOO_LARGE_REASON.contains(&format!("{MAX_LIST_CERTS} certificates")));
            assert!(TOO_LARGE_REASON.contains(&format!("{} MiB", MAX_LIST_BYTES >> 20)));

            for at in [list(2, MAX_LIST_CERTS), long(3, MAX_LIST_BYTES)] {
                assert!(slot.publish(idv[0], at).await.installed());
            }
        }

        /// The lists of a mesh that are too large share one line a minute, with their
        /// number, whichever bound they are past. Another mesh has a line of its own.
        #[tokio::test]
        async fn lists_past_a_bound_share_a_line_a_minute() {
            let journal = tempfile::NamedTempFile::new().unwrap();
            let sink = journal.reopen().unwrap();
            let _guard =
                tracing::subscriber::set_default(crate::logging::subscriber(None, move || {
                    sink.try_clone().unwrap()
                }));
            let reg = registry();
            let sends = |(root, slot, idv): &(MeshRoot, Arc<MeshSlot>, Vec<[u8; 32]>), after| {
                let cert = root.mint(payload(idv[0], A)).unwrap();
                let list = root.sign_snapshot(2, &vec![cert; MAX_LIST_CERTS + 1], &[]);
                let many = list.unwrap().encode_to_vec();
                assert!(many.len() < MAX_LIST_BYTES);
                let long = snapshot_bytes(root, 2, &[(idv[0], A)], &[]);
                let long = filled_up(long, MAX_LIST_BYTES + 1);
                for list in [many, long] {
                    let refused = slot.publish_offer(idv[0], list, *NOW + after);
                    assert_eq!(refusal_of(refused.unwrap_err()), TOO_LARGE_REASON);
                }
            };
            let (mesh, other) = (filled(&reg, 1), filled(&reg, 1));
            for after in [0, 59, 60] {
                sends(&mesh, after);
            }
            sends(&other, 60);
            let journal = std::fs::read_to_string(journal.path()).unwrap();
            let lines: Vec<_> = journal
                .lines()
                .filter(|l| l.contains("too large: "))
                .collect();
            let counts = ["count=1", "count=4", "count=1"];
            assert_eq!(lines.len(), counts.len(), "{journal}");
            for (line, count) in lines.iter().zip(counts) {
                assert!(
                    line.contains("snapshot_rejected") && line.contains(count),
                    "{line}"
                );
            }
        }

        /// Prune keeps a slot whose list waits, also before the list stands in the
        /// queue, and marks it. The list then finds the mark, and the slot goes.
        #[tokio::test]
        async fn prune_keeps_a_slot_whose_list_waits() {
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            gate_pins::prunable(&slot);
            let list = snapshot_bytes(&root, 2, &[(idv[0], A)], &[]);
            let offer = |list: &[u8]| slot.publish_offer(idv[0], list.to_vec(), *NOW).unwrap();
            let entered = slot.waiting.enter(offer(&list), &slot.passes).unwrap();
            assert!(entered.queue);
            assert!(reg.prune(*NOW).is_empty(), "a list has the place");
            assert!(!slot.detached());
            slot.clone().queue_for_a_turn();
            assert_eq!(
                slot.waiting.answer(entered.heard).await.map(refusal),
                Some(SLOT_DETACHED_REASON.to_string()),
                "the mark"
            );
            assert!(!slot.passes.somebody_waits());
            assert_eq!(reg.prune(*NOW), [slot.root_pub_hash()]);
        }

        /// A list that fails its pass after its publisher heard "busy" is not checked
        /// again: its next publisher hears why at once, whatever the bytes around the
        /// signed part. The journal has it once. A newer list is not held up.
        #[tokio::test(start_paused = true)]
        async fn a_list_that_failed_its_pass_is_answered_from_memory() {
            let journal = tempfile::NamedTempFile::new().unwrap();
            let sink = journal.reopen().unwrap();
            let log = crate::logging::subscriber(None, move || sink.try_clone().unwrap());
            let log = tracing::Dispatch::new(log);
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let passes = Arc::new(AtomicUsize::new(0));
            {
                // The pass runs on a thread of its own, which needs the journal too.
                let (passes, log) = (passes.clone(), log.clone());
                slot.state.set_stage_hook(Some(Arc::new(move |stage| {
                    if stage == Stage::Pass {
                        passes.fetch_add(1, Ordering::SeqCst);
                        KEPT.with(|kept| {
                            *kept.borrow_mut() = Some(tracing::dispatcher::set_default(&log));
                        });
                    }
                })));
            }
            let _here = tracing::dispatcher::set_default(&log);
            let broken = snapshot_bytes(&root, 2, &[(idv[0], A), (idv[0], B)], &[]);
            let turn = slot.passes.try_now().unwrap();
            assert_eq!(
                refusal(slot.publish(idv[0], broken.clone()).await),
                BUSY_REASON
            );
            drop(turn);
            drop(slot.passes.next().await);
            assert_eq!(passes.load(Ordering::SeqCst), 1);
            for again in [broken.clone(), rewrapped(&broken)] {
                let said = refusal(slot.publish(idv[1], again).await);
                assert!(said.starts_with("verify: "), "{said}");
            }
            assert_eq!(passes.load(Ordering::SeqCst), 1, "no second pass");
            let journal = std::fs::read_to_string(journal.path()).unwrap();
            let lines = journal.lines().filter(|l| l.contains("reason=verify: "));
            assert_eq!(lines.count(), 1, "{journal}");

            let newer = snapshot_bytes(&root, 3, &[(idv[0], A)], &[]);
            assert!(slot.publish(idv[0], newer).await.installed());
            assert_eq!(passes.load(Ordering::SeqCst), 2);
        }

        /// A copy that comes while the list has its pass takes the place, since that is
        /// free again. If the pass fails, the copy hears why at its turn, without a
        /// pass of its own.
        #[tokio::test]
        async fn a_copy_that_comes_during_a_failing_pass_has_none_of_its_own() {
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let passes = Arc::new(AtomicUsize::new(0));
            let (arrived_tx, arrived) = mpsc::channel();
            let (release, released) = mpsc::channel::<()>();
            let (counted, released) = (passes.clone(), Mutex::new(released));
            slot.state.set_stage_hook(Some(Arc::new(move |stage| {
                if stage == Stage::Pass && counted.fetch_add(1, Ordering::SeqCst) == 0 {
                    arrived_tx.send(()).unwrap();
                    let _ = released.lock().unwrap().recv();
                }
            })));
            let broken = snapshot_bytes(&root, 2, &[(idv[0], A), (idv[0], B)], &[]);
            let first = sends(&slot, idv[0], &broken).await;
            let arrived = tokio::task::spawn_blocking(move || arrived.recv());
            arrived.await.unwrap().unwrap();
            let copy = sends(&slot, idv[1], &broken).await;
            assert!(slot.waiting.occupied(), "the copy waits for a turn");
            release.send(()).unwrap();
            let said = refusal(first.await.unwrap());
            assert!(said.starts_with("verify: "), "{said}");
            assert_eq!(refusal(copy.await.unwrap()), said);
            assert_eq!(passes.load(Ordering::SeqCst), 1);
        }

        thread_local! {
            /// The journal of a pass's thread, for as long as the thread lives.
            static KEPT: std::cell::RefCell<Option<tracing::dispatcher::DefaultGuard>> =
                const { std::cell::RefCell::new(None) };
        }

        /// The memory of a failed list ends after 10 minutes, and with an install.
        /// What made the list fail can have lapsed by then.
        #[tokio::test(start_paused = true)]
        async fn a_failed_list_has_a_pass_again_after_ten_minutes() {
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let lapses = *NOW + 60;
            let mut second = payload(idv[0], B);
            second.not_after_unix = lapses;
            let certs = [
                root.mint(payload(idv[0], A)).unwrap(),
                root.mint(second).unwrap(),
            ];
            let list = root.sign_snapshot(2, &certs, &[]).unwrap().encode_to_vec();
            let offer = slot.publish_offer(idv[0], list.clone(), *NOW).unwrap();
            let said = refusal_of(slot.publish_in_turn(&offer, *NOW));
            assert!(said.starts_with("verify: "), "{said}");

            let asked = |at| slot.publish_offer(idv[0], list.clone(), at);
            tokio::time::advance(Duration::from_secs(599)).await;
            assert_eq!(refusal_of(asked(lapses + 1).unwrap_err()), said);
            tokio::time::advance(Duration::from_secs(1)).await;
            let offer = asked(lapses + 1).unwrap();
            assert!(matches!(
                slot.publish_in_turn(&offer, lapses + 1),
                InstallOutcome::Installed { epoch: 2, .. }
            ));

            slot.waiting.remember_failed([7; 32], "why".to_string());
            assert_eq!(slot.waiting.failed_before(&[7; 32]).unwrap(), "why");
            let newer = snapshot_bytes(&root, 3, &[(idv[0], A)], &[]);
            slot.install(&newer, IngestSource::Boot);
            assert!(slot.waiting.failed_before(&[7; 32]).is_none());

            slot.waiting.remember_failed([7; 32], "why".to_string());
            let newest = snapshot_bytes(&root, 4, &[(idv[0], A)], &[]);
            let at_the_door = slot.door_offer(&newest, idv[0], *NOW);
            assert!(matches!(
                at_the_door,
                DoorDecision::Installed { epoch: 4, .. }
            ));
            assert!(slot.waiting.failed_before(&[7; 32]).is_none());
        }

        /// An empty slot has one place too. A publisher whom the list does not name is
        /// refused before the wait and takes none.
        #[tokio::test(start_paused = true)]
        async fn a_stranger_takes_no_place_in_an_empty_slot() {
            let reg = registry();
            let root = MeshRoot::generate();
            let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
            let idv = ids(2);
            let list = snapshot_bytes(&root, 1, &[(idv[0], A)], &[]);
            let turn = slot.passes.try_now().unwrap();
            let asked = tokio::time::Instant::now();
            assert_eq!(
                refusal(slot.publish(idv[1], list.clone()).await),
                NOT_INCLUDED_REASON
            );
            assert_eq!(asked.elapsed(), Duration::ZERO);
            assert!(!slot.waiting.occupied());
            let named = sends(&slot, idv[0], &list).await;
            drop(turn);
            assert!(named.await.unwrap().installed());
        }

        /// An empty slot, and a list of two members, the first of them lapsed.
        fn half_lapsed(reg: &SlotRegistry) -> (Arc<MeshSlot>, Vec<[u8; 32]>, Vec<u8>) {
            let root = MeshRoot::generate();
            let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
            let idv = ids(2);
            let mut lapsed = payload(idv[0], A);
            lapsed.not_after_unix = *NOW - 60;
            let certs = [
                root.mint(lapsed).unwrap(),
                root.mint(payload(idv[1], B)).unwrap(),
            ];
            let list = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
            (slot, idv, list)
        }

        /// A list that waits for an empty slot is installed when one of those who sent
        /// it is a member by it, whoever came first.
        #[tokio::test(start_paused = true)]
        async fn one_member_among_its_publishers_is_enough_for_an_empty_slot() {
            use InstallDisposition as D;
            let reg = registry();
            let (slot, idv, list) = half_lapsed(&reg);
            let passes = count_passes(&slot);
            let turn = slot.passes.try_now().unwrap();
            let lapsed = sends(&slot, idv[0], &list).await;
            let member = sends(&slot, idv[1], &list).await;
            drop(turn);
            assert_eq!(lapsed.await.unwrap(), D::Installed { epoch: 1 });
            assert_eq!(member.await.unwrap(), D::AlreadyCurrent { epoch: 1 });
            assert_eq!(passes.load(Ordering::SeqCst), 1);
            assert!(slot.is_member(&idv[1]) && !slot.is_member(&idv[0]));
        }

        /// A publisher whose own certificate has lapsed fills no slot. That says
        /// nothing against the list: it is not remembered as failed, and a member's
        /// copy has its pass.
        #[tokio::test]
        async fn a_list_refused_for_its_publisher_is_not_remembered() {
            let reg = registry();
            let (slot, idv, list) = half_lapsed(&reg);
            let passes = count_passes(&slot);
            let said = refusal(slot.publish(idv[0], list.clone()).await);
            assert_eq!(said, NOT_INCLUDED_REASON);
            assert_eq!(passes.load(Ordering::SeqCst), 1, "only the pass can say");
            assert!(slot.publish(idv[1], list).await.installed());
        }

        /// A door to `reg`, and what makes the request that offers it a list of
        /// `root`.
        fn door_to(
            reg: &Arc<SlotRegistry>,
            root: &MeshRoot,
        ) -> (
            Arc<crate::door::SnapshotDoor>,
            impl Fn(Vec<u8>) -> Vec<u8> + use<>,
        ) {
            use proxenos_mesh_cert::{
                RelayVoucherPayload, VOUCHER_TIER_PREMIUM, VoucherIssuerKey, encode_token,
                mint_voucher,
            };
            let issuer = VoucherIssuerKey::from_seed(&[7; 32]).unwrap();
            let claims = RelayVoucherPayload {
                format_version: 0, // stamped by mint
                root_pub_sec1: root.root_public_sec1(),
                tier: VOUCHER_TIER_PREMIUM,
                issued_at_unix: *NOW - 60,
                expires_at_unix: *NOW + 3600,
                issuer_key_id: vec![], // stamped by mint
            };
            let token = encode_token(&mint_voucher(&issuer, claims).unwrap());
            let door = crate::door::SnapshotDoor::new(
                reg.clone(),
                vec![issuer.public_sec1()],
                crate::door::DoorBounds::PROVISIONAL,
                Arc::new(crate::boot::now_unix),
            );
            let request = move |list: Vec<u8>| {
                let mut body = (token.len() as u16).to_be_bytes().to_vec();
                body.extend(token.as_bytes());
                body.extend(list);
                body
            };
            (door, request)
        }

        /// The door's pass leaves the runtime's one worker free, and the turn
        /// belongs to the pass here too: a submitter who goes away does not give it
        /// back.
        #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
        async fn a_door_offers_turn_ends_with_its_pass() {
            let reg = Arc::new(registry());
            let (root, slot, idv) = filled(&reg, 5);
            let (door, request) = door_to(&reg, &root);
            let list = snapshot_bytes(&root, 6, &[(idv[0], A), (idv[2], B)], &[]);
            let (arrived, release) = hold_first(&slot, Stage::Pass);
            let left = tokio::spawn(door.decide_in_turn(idv[2], request(list)));
            arrived.recv_timeout(Duration::from_secs(10)).unwrap();
            let (free_tx, free) = mpsc::channel();
            tokio::spawn(async move { free_tx.send(()).unwrap() });
            let worker = free.recv_timeout(Duration::from_secs(10));
            assert_eq!(worker, Ok(()), "the worker is free");
            left.abort();
            assert!(left.await.unwrap_err().is_cancelled());
            assert!(slot.passes.try_now().is_none(), "the pass still runs");
            release.send(()).unwrap();
            drop(slot.passes.wait(0).await.expect("the pass ended"));
            assert_eq!(slot.state.epoch(), 6);
        }

        /// The door's offers take their turns beside the members' lists. What the
        /// steps before the certificate pass can answer never waits; an offer that
        /// gets no turn in 10 s is refused and counted as `busy`.
        #[tokio::test(start_paused = true)]
        async fn a_door_offer_waits_ten_seconds_for_its_turn() {
            use crate::door::{ANSWER_ALREADY_CURRENT, ANSWER_INSTALLED, DoorRefusal};
            let reg = Arc::new(registry());
            let (root, slot, idv) = filled(&reg, 5);
            let passes = count_passes(&slot);
            let (door, request) = door_to(&reg, &root);
            let key = Some(slot.root_pub_hash());
            let offer = |epoch| {
                let list = snapshot_bytes(&root, epoch, &[(idv[0], A), (idv[2], B)], &[]);
                door.clone().decide_in_turn(idv[2], request(list))
            };
            let turn = slot.passes.try_now().unwrap();
            let asked = tokio::time::Instant::now();
            assert_eq!(offer(4).await, (key, Err(DoorRefusal::EarlyEpoch)));
            assert_eq!(asked.elapsed(), Duration::ZERO, "an older list");
            assert_eq!(offer(6).await, (key, Err(DoorRefusal::Busy)));
            assert_eq!(asked.elapsed().as_secs(), 10);
            assert_eq!(passes.load(Ordering::SeqCst), 0);
            drop(turn);
            assert_eq!(offer(6).await, (key, Ok(ANSWER_INSTALLED)));
            let turn = slot.passes.try_now().expect("the pass gave its turn back");
            assert_eq!(offer(6).await, (key, Ok(ANSWER_ALREADY_CURRENT)));
            assert_eq!(passes.load(Ordering::SeqCst), 1);
            drop(turn);
        }

        /// What a list waited for may have changed by its turn: a newer list that
        /// came in meanwhile stands, for a publish and for a heal.
        #[tokio::test]
        async fn a_pass_that_ends_after_a_newer_list_installs_nothing() {
            let reg = registry();
            let (root, slot, idv) = filled(&reg, 1);
            let me = idv[0];
            let list = |epoch| snapshot_bytes(&root, epoch, &[(me, A), (idv[1], B)], &[]);
            let (arrived, release) = hold_first(&slot, Stage::BeforeDecision);
            let publish = {
                let (slot, list) = (slot.clone(), list(2));
                tokio::spawn(async move { slot.publish(me, list).await })
            };
            let arrived = tokio::task::spawn_blocking(move || arrived.recv());
            arrived.await.unwrap().unwrap();
            assert!(matches!(
                slot.install(&list(3), IngestSource::Boot),
                InstallOutcome::Installed { epoch: 3, .. }
            ));
            release.send(()).unwrap();
            assert_eq!(
                publish.await.unwrap(),
                InstallDisposition::RollbackRefused {
                    current: 3,
                    candidate: 2
                }
            );

            // A list whose second certificate this clock does not admit yet.
            let (root, slot, _) = with_due_dates(&reg, 1);
            let (arrived, release) = hold_first(&slot, Stage::BeforeDecision);
            let mut healing = heals_at(&reg, *NOW + 1);
            assert_eq!(healing.len(), 1);
            let arrived = tokio::task::spawn_blocking(move || arrived.recv());
            arrived.await.unwrap().unwrap();
            let newer = snapshot_bytes(&root, 2, &[(me, A)], &[]);
            assert!(matches!(
                slot.install(&newer, IngestSource::Boot),
                InstallOutcome::Installed { epoch: 2, .. }
            ));
            release.send(()).unwrap();
            assert!(matches!(
                healing.pop().unwrap().await.unwrap(),
                InstallOutcome::AlreadyCurrent { epoch: 2 }
            ));
        }

        /// A slot installed at [`NOW`] with one good member and `n` whose
        /// certificates this box's clock admits only later, one more each second.
        fn with_due_dates(reg: &SlotRegistry, n: u64) -> (MeshRoot, Arc<MeshSlot>, usize) {
            const CEILING_SECS: u64 = proxenos_mesh_cert::MEMBER_CERT_MAX_REMAINING_LIFE_SECS
                + proxenos_mesh_cert::MEMBER_CERT_CLOCK_SKEW_SECS;
            let root = MeshRoot::generate();
            let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
            let certs: Vec<_> = (0..=n)
                .map(|i| {
                    let id = *iroh::SecretKey::from_bytes(&[i as u8 + 1; 32])
                        .public()
                        .as_bytes();
                    let mut p = payload(id, &format!("00000000-0000-4000-8000-{i:012}"));
                    if i > 0 {
                        p.not_after_unix = *NOW + CEILING_SECS + i;
                    }
                    root.mint(p).unwrap()
                })
                .collect();
            let bytes = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
            let intake = Intake::Offer {
                bytes: &bytes,
                source: IngestSource::Boot,
            };
            assert!(matches!(
                slot.install_by(intake, None, *NOW),
                InstallOutcome::Installed { members: 1, .. }
            ));
            (root, slot, certs.len())
        }

        /// Twenty certificates that become good one after another are twenty reasons
        /// to verify the whole list again. It is done at most once a minute.
        #[tokio::test]
        async fn a_slot_heals_at_most_once_a_minute() {
            let reg = registry();
            let (_, slot, members) = with_due_dates(&reg, 20);
            let passes = count_passes(&slot);
            for tick in 1..=20 {
                for heal in heals_at(&reg, *NOW + tick) {
                    heal.await.unwrap();
                }
            }
            assert_eq!(passes.load(Ordering::SeqCst), 1, "twenty ticks");
            assert!(heals_at(&reg, *NOW + 60).is_empty(), "59 s after the first");
            for heal in heals_at(&reg, *NOW + 61) {
                heal.await.unwrap();
            }
            assert_eq!(passes.load(Ordering::SeqCst), 2, "a minute later");
            let set = slot.state.coord_state();
            let all = (1..=members as u8).filter(|&i| {
                let id = iroh::SecretKey::from_bytes(&[i; 32]).public();
                set.is_member(id.as_bytes())
            });
            assert_eq!(all.count(), members, "everybody is in");
        }

        /// The heals that a tick at `at` starts, on a clock that stands still.
        fn heals_at(reg: &SlotRegistry, at: u64) -> Vec<JoinHandle<InstallOutcome>> {
            reg.start_heals(at, move || at)
        }

        /// A registry on a box with one turn.
        fn with_one_turn() -> SlotRegistry {
            let mut reg = registry();
            reg.passes = BoxPasses::new(1, 1 << 20);
            reg
        }

        /// Two other meshes hand the box's one turn to each other without a pause, so
        /// that it is never free. A heal has its turn between them.
        #[tokio::test]
        async fn a_heal_has_its_turn_while_other_meshes_keep_the_box_busy() {
            let reg = with_one_turn();
            let (_, slot, _) = with_due_dates(&reg, 1);
            let others: Vec<_> = (0..2)
                .map(|_| {
                    let (_, other, _) = filled(&reg, 1);
                    tokio::spawn(async move {
                        loop {
                            let turn = other.passes.next().await;
                            tokio::task::yield_now().await;
                            drop(turn);
                        }
                    })
                })
                .collect();
            let mut healed = 0;
            for tick in 1..=20 {
                tokio::task::yield_now().await;
                assert!(slot.passes.try_now().is_none(), "the box is busy");
                for heal in heals_at(&reg, *NOW + tick) {
                    let heal = tokio::time::timeout(Duration::from_secs(10), heal);
                    let outcome = heal.await.expect("it has its turn").unwrap();
                    assert!(matches!(
                        outcome,
                        InstallOutcome::Installed { members: 2, .. }
                    ));
                    healed += 1;
                }
            }
            others.iter().for_each(JoinHandle::abort);
            assert_eq!(healed, 1);
        }

        /// One heal of a mesh waits or runs, and no second one beside it. The place is
        /// free again when it is cancelled while it waits, and when its pass panics.
        #[tokio::test]
        async fn one_heal_of_a_mesh_waits_at_a_time() {
            let reg = registry();
            let (_, slot, _) = with_due_dates(&reg, 1);
            let turn = slot.passes.try_now().unwrap();
            let waits = heals_at(&reg, *NOW + 1).pop().expect("it waits");
            tokio::task::yield_now().await;
            assert!(heals_at(&reg, *NOW + 2).is_empty(), "one waits already");
            waits.abort();
            assert!(waits.await.unwrap_err().is_cancelled());

            let waits = heals_at(&reg, *NOW + 3).pop().expect("the place is free");
            slot.state.set_stage_hook(Some(Arc::new(|stage| {
                assert_ne!(stage, Stage::Pass, "a pass that panics");
            })));
            drop(turn);
            assert!(waits.await.unwrap_err().is_panic());
            slot.state.set_stage_hook(None);
            let again = heals_at(&reg, *NOW + 63).pop().expect("after a panic");
            assert!(matches!(
                again.await.unwrap(),
                InstallOutcome::Installed { members: 2, .. }
            ));
        }

        /// What a heal waited for may be settled by its turn. It asks again then, on
        /// the clock of that moment, and runs no pass for nothing.
        #[tokio::test]
        async fn a_heal_asks_again_when_it_has_its_turn() {
            let reg = registry();
            let (root, slot, _) = with_due_dates(&reg, 1);
            let passes = count_passes(&slot);
            let turn = slot.passes.try_now().unwrap();
            let waits = reg.start_heals(*NOW + 1, || *NOW).pop().unwrap();
            drop(turn);
            assert!(matches!(
                waits.await.unwrap(),
                InstallOutcome::AlreadyCurrent { epoch: 1 }
            ));
            assert_eq!(passes.load(Ordering::SeqCst), 0, "the clock was set back");

            let turn = slot.passes.try_now().unwrap();
            let waits = heals_at(&reg, *NOW + 2).pop().expect("it was not counted");
            let newer = snapshot_bytes(&root, 2, &[(ids(1)[0], A)], &[]);
            assert!(matches!(
                slot.install(&newer, IngestSource::Boot),
                InstallOutcome::Installed { epoch: 2, .. }
            ));
            assert_eq!(passes.swap(0, Ordering::SeqCst), 1, "the newer list's own");
            drop(turn);
            assert!(matches!(
                waits.await.unwrap(),
                InstallOutcome::AlreadyCurrent { epoch: 2 }
            ));
            assert_eq!(passes.load(Ordering::SeqCst), 0, "settled by a newer list");
        }

        /// Prune keeps a slot while its heal waits, and marks it. The heal then does
        /// nothing at its turn, and the slot goes at the tick after. No heal starts
        /// on a slot with the mark.
        #[tokio::test]
        async fn a_slot_goes_at_the_tick_after_its_heal_has_waited() {
            let reg = with_one_turn();
            let (_, slot, _) = with_due_dates(&reg, 1);
            let (_, other, _) = filled(&reg, 1);
            let passes = count_passes(&slot);
            let turn = other.passes.try_now().unwrap();
            let waits = heals_at(&reg, *NOW + 1).pop().unwrap();
            tokio::task::yield_now().await;
            gate_pins::prunable(&slot);
            assert!(reg.prune(*NOW + 2).is_empty(), "its heal waits");
            assert!(!slot.detached());
            waits.abort();
            assert!(waits.await.unwrap_err().is_cancelled());
            assert!(heals_at(&reg, *NOW + 2).is_empty(), "it has the mark");

            slot.prune_pending.store(false, Ordering::Release);
            let waits = heals_at(&reg, *NOW + 3).pop().unwrap();
            tokio::task::yield_now().await;
            assert!(reg.prune(*NOW + 4).is_empty(), "the next heal waits");
            drop(turn);
            assert_eq!(
                refusal_of(waits.await.unwrap()),
                SLOT_DETACHED_REASON,
                "the mark"
            );
            assert_eq!(passes.load(Ordering::SeqCst), 0);
            assert_eq!(reg.prune(*NOW + 5), [slot.root_pub_hash()]);
            let gone = Arc::downgrade(&slot);
            slot.state.set_stage_hook(None);
            drop(slot);
            assert!(gone.upgrade().is_none(), "nothing holds it");
        }

        /// A slot with a certificate pass in progress is kept, so its root has no new
        /// slot that could run a second one. It takes no list meanwhile, and goes at
        /// the tick after the pass.
        #[tokio::test]
        async fn prune_keeps_a_slot_whose_pass_runs() {
            let reg = registry();
            let root = MeshRoot::generate();
            let slot = reg.get_or_create(&root.root_public_sec1(), *NOW - WARMING);
            let idv = ids(3);
            // One endpoint under two names: the pass refuses it, and the slot stays empty.
            let publish = |epoch| {
                let list = snapshot_bytes(&root, epoch, &[(idv[0], A), (idv[0], B)], &[]);
                let (slot, me) = (slot.clone(), idv[0]);
                tokio::spawn(async move { slot.publish(me, list).await })
            };
            let (arrived, release) = hold_first(&slot, Stage::Pass);
            let first = publish(1);
            let arrived = tokio::task::spawn_blocking(move || arrived.recv());
            arrived.await.unwrap().unwrap();
            assert!(reg.prune(*NOW).is_empty(), "its pass runs");
            assert!(!slot.detached());
            assert_eq!(refusal(publish(2).await.unwrap()), SLOT_DETACHED_REASON);
            release.send(()).unwrap();
            let said = refusal(first.await.unwrap());
            assert!(said.starts_with("verify: "), "{said}");
            assert_eq!(reg.prune(*NOW), [slot.root_pub_hash()]);
            assert!(slot.detached());
        }

        /// An offer whose slot was dropped before it had its turn runs no pass, also
        /// when the root has a new slot by then: the turn is not that one's.
        #[tokio::test]
        async fn a_door_offer_runs_no_pass_on_the_turn_of_a_dropped_slot() {
            let reg = Arc::new(registry());
            let (root, slot, idv) = filled(&reg, 5);
            let (door, request) = door_to(&reg, &root);
            let list = |epoch| snapshot_bytes(&root, epoch, &[(idv[0], A), (idv[2], B)], &[]);
            let turn = slot.passes.try_now().unwrap();
            let waits = tokio::spawn(door.decide_in_turn(idv[2], request(list(6))));
            tokio::task::yield_now().await;
            let key = slot.root_pub_hash();
            reg.slots.write().unwrap().remove(&key);
            slot.detached.store(true, Ordering::Release);
            let new = reg.get_or_create(&root.root_public_sec1(), *NOW);
            assert!(matches!(
                new.install(&list(5), IngestSource::Boot),
                InstallOutcome::Installed { epoch: 5, .. }
            ));
            let passes = count_passes(&new);
            drop(turn);
            assert_eq!(
                waits.await.unwrap(),
                (Some(key), Err(crate::door::DoorRefusal::SlotDetached))
            );
            assert_eq!(passes.load(Ordering::SeqCst), 0);
        }

        /// The journal's count is of closed connections, without those at a ceiling.
        #[test]
        fn a_close_at_a_ceiling_is_not_counted_for_the_journal() {
            let endpoint = ids(1)[0];
            let swept = |reason, found| SweptConn {
                endpoint,
                conn: conn(endpoint),
                slot: [0; 32],
                reason,
                found,
            };
            let ceiling = swept("ceiling_disconnect", true);
            assert_eq!(closes_to_log(std::slice::from_ref(&ceiling)), 0);
            let some = [
                ceiling,
                swept("entitlement_disconnect", true),
                swept("warming_expired", true),
                swept("revocation_disconnect", true),
                swept("revocation_disconnect", false),
            ];
            assert_eq!(closes_to_log(&some), 3);
        }
    }

    /// The ceilings on a filled slot's connections (rr-operator-2834).
    mod ceilings {
        use super::*;

        /// A connection of `endpoint`: the id is all that matters here.
        fn cid() -> ConnectionId {
            static VALID: LazyLock<[u8; 32]> = LazyLock::new(|| ids(1)[0]);
            conn(*VALID)
        }

        fn endpoint(n: usize) -> [u8; 32] {
            let mut id = [0; 32];
            id[..8].copy_from_slice(&(n as u64).to_be_bytes());
            id
        }

        fn slot(reg: &SlotRegistry) -> Arc<MeshSlot> {
            reg.get_or_create(&MeshRoot::generate().root_public_sec1(), *NOW)
        }

        fn marked(slot: &MeshSlot) -> Vec<ConnectionId> {
            let live = slot.live.lock().unwrap();
            let marked = live.iter().filter(|(_, seat)| seat.closing);
            marked.map(|(cid, _)| *cid).collect()
        }

        /// The ninth connection of one endpoint is seated and its oldest is marked;
        /// with eight marked ones still there, a seventeenth is refused.
        #[tokio::test]
        async fn a_ninth_connection_takes_the_place_of_the_oldest() {
            let reg = registry();
            let slot = slot(&reg);
            let (wake, marks) = (reg.wake_handle(), reg.marked_handle());
            let mut all = Box::pin(wake.notified());
            let mut woken = Box::pin(marks.notified());
            let me = endpoint(1);
            let cids: Vec<_> = (0..16).map(|_| cid()).collect();
            for cid in &cids[..8] {
                assert!(reg.record_live(&slot, me, *cid));
            }
            assert!(marked(&slot).is_empty(), "eight are allowed");
            assert!(!woken.as_mut().enable(), "nothing to sweep yet");
            assert!(reg.record_live(&slot, me, cids[8]));
            assert_eq!(marked(&slot), [cids[0]], "the oldest makes room");
            assert!(woken.as_mut().enable(), "the mesh's sweep is woken");
            assert!(!all.as_mut().enable(), "and not the whole box's");

            // The marked one ends, and its place is free again.
            assert_eq!(reg.remove_live(cids[0]), Some(slot.root_pub_hash()));
            assert!(reg.record_live(&slot, me, cids[0]));
            assert_eq!(marked(&slot), [cids[1]], "now the next oldest");
            for cid in &cids[9..] {
                assert!(reg.record_live(&slot, me, *cid));
            }
            assert_eq!(slot.live_conn_count(), 16);
            let refused = cid();
            assert!(!reg.record_live(&slot, me, refused), "the hard end");
            assert!(!slot.detached());
            assert_eq!(reg.remove_live(refused), None, "it left nothing");
            assert_eq!(slot.live_conn_count(), 16);
            assert!(
                reg.record_live(&slot, endpoint(2), refused),
                "another endpoint"
            );
        }

        /// At 512 an endpoint with no connection is refused and one that has some is
        /// seated in place of its oldest, up to 640 with the marked ones. Another
        /// mesh is not touched by it, and a place that ends is free at once.
        #[test]
        fn a_full_mesh_seats_only_who_is_there_already() {
            let reg = registry();
            let slot = slot(&reg);
            let first: Vec<_> = (0..MESH_MAX_CONNS).map(|_| cid()).collect();
            for (n, cid) in first.iter().enumerate() {
                assert!(reg.record_live(&slot, endpoint(n), *cid), "{n}");
            }
            let newcomer = endpoint(MESH_MAX_CONNS);
            assert!(
                !reg.record_live(&slot, newcomer, cid()),
                "the 513th machine"
            );
            assert!(marked(&slot).is_empty(), "a refusal marks nothing");

            assert!(
                reg.record_live(&slot, endpoint(0), cid()),
                "one that is there"
            );
            assert_eq!(marked(&slot), [first[0]]);
            assert!(!reg.record_live(&slot, newcomer, cid()), "still full");
            assert!(reg.remove_live(first[0]).is_some(), "the sweep closed it");
            assert!(!reg.record_live(&slot, newcomer, cid()), "512 still count");
            assert!(reg.remove_live(first[1]).is_some());
            assert!(reg.record_live(&slot, newcomer, cid()), "a place was free");

            for n in 2..=MESH_HARD_CONNS - MESH_MAX_CONNS + 1 {
                assert!(reg.record_live(&slot, endpoint(n), cid()), "{n}");
            }
            assert_eq!(slot.live_conn_count(), MESH_HARD_CONNS);
            assert!(
                !reg.record_live(&slot, endpoint(300), cid()),
                "the hard end"
            );
            assert!(reg.record_live(&super::ceilings::slot(&reg), newcomer, cid()));
        }

        /// Both ceilings are checked and taken in one step, however many come at once.
        #[test]
        fn the_ceilings_hold_when_many_come_at_once() {
            const RACERS: usize = 24;
            for _ in 0..32 {
                let reg = registry();
                let slot = slot(&reg);
                for n in 0..MESH_MAX_CONNS - 4 {
                    assert!(reg.record_live(&slot, endpoint(n), cid()));
                }
                let start = std::sync::Barrier::new(2 * RACERS);
                let (new, own) = std::thread::scope(|scope| {
                    let race = |id: fn(usize) -> [u8; 32]| {
                        let (reg, slot, start) = (&reg, &slot, &start);
                        let racers: Vec<_> = (0..RACERS)
                            .map(|n| {
                                scope.spawn(move || {
                                    let cid = cid();
                                    start.wait();
                                    usize::from(reg.record_live(slot, id(n), cid))
                                })
                            })
                            .collect();
                        racers
                    };
                    let (new, own) = (race(|n| endpoint(1000 + n)), race(|_| endpoint(0)));
                    let sum = |racers: Vec<std::thread::ScopedJoinHandle<'_, usize>>| {
                        racers.into_iter().map(|r| r.join().unwrap()).sum::<usize>()
                    };
                    (sum(new), sum(own))
                });
                assert_eq!(own, ENDPOINT_HARD_CONNS - 1, "one endpoint, with its first");
                assert!(new <= 4, "{new} new machines on 4 places");
                let all = slot.live_conn_count();
                assert!(all - marked(&slot).len() <= MESH_MAX_CONNS, "{all}");
            }
        }

        /// The sweep closes exactly the marked connection of a member, once more at
        /// each run until its end is seen, and leaves the newer ones alone.
        #[test]
        fn the_sweep_closes_what_was_marked() {
            let reg = registry();
            let root = MeshRoot::generate();
            let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
            slot.ratchet(*NOW + 10 * SLACK);
            let me = ids(1)[0];
            let list = snapshot_bytes(
                &root,
                1,
                &[(me, "00000000-0000-4000-8000-0000000000a1")],
                &[],
            );
            slot.install(&list, IngestSource::Boot);
            let cids: Vec<_> = (0..=ENDPOINT_MAX_CONNS).map(|_| cid()).collect();
            for cid in &cids {
                assert!(reg.record_live(&slot, me, *cid));
            }
            for _ in 0..2 {
                let swept = reg.sweep(&Clients::default(), *NOW);
                assert_eq!(swept.len(), 1, "{swept:?}");
                assert_eq!(
                    (swept[0].conn, swept[0].reason),
                    (cids[0], "ceiling_disconnect")
                );
            }
            reg.remove_live(cids[0]);
            assert!(reg.sweep(&Clients::default(), *NOW).is_empty());
        }

        /// A mark in one mesh closes its connection and does not walk the other
        /// mesh, where a sweep would find a connection to close too.
        #[test]
        fn a_mark_sweeps_its_own_mesh_alone() {
            let reg = registry();
            let me = ids(1)[0];
            let filled = || {
                let root = MeshRoot::generate();
                let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
                let device = "00000000-0000-4000-8000-0000000000a1";
                let list = snapshot_bytes(&root, 1, &[(me, device)], &[]);
                slot.install(&list, IngestSource::Boot);
                slot
            };
            let (slot, other) = (filled(), filled());
            let (stranger, theirs) = (ids(2)[1], cid());
            assert!(reg.record_live(&other, stranger, theirs));
            let cids: Vec<_> = (0..=ENDPOINT_MAX_CONNS).map(|_| cid()).collect();
            for cid in &cids {
                assert!(reg.record_live(&slot, me, *cid));
            }
            let closed = |swept: Vec<SweptConn>| {
                let mut closed: Vec<_> = swept.iter().map(|s| (s.reason, s.conn)).collect();
                closed.sort_unstable_by_key(|(reason, _)| *reason);
                closed
            };
            let ours = ("ceiling_disconnect", cids[0]);
            let clients = Clients::default();
            assert_eq!(closed(reg.sweep_marked(&clients, *NOW)), [ours]);
            assert!(reg.sweep_marked(&clients, *NOW).is_empty(), "no new mark");
            assert_eq!(
                closed(reg.sweep(&clients, *NOW)),
                [ours, ("revocation_disconnect", theirs)],
                "the box's sweep walks both"
            );
        }
    }
}
