// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The owned registry snapshot the engine decides over (v1.0/phase-6 milestone
//! 6.2; the remote-view side added at byzantion/4.1).
//!
//! [`crate::decide`] takes no `&dyn` registry and makes no I/O — the kernel
//! (6.3) reads the pool registry and the alias registry once, packs the result
//! into a [`RegistrySnapshot`], and hands it in. Owning the snapshot (rather
//! than borrowing a live query handle) is the deliberate simplicity choice the
//! PRD leaned toward: there are tens of pools, a decision is cheap, and a frozen
//! view makes the engine a pure, fully unit-testable function.
//!
//! ## The remote side (byzantion/4.1)
//!
//! Fleet routing adds a second backend map: remote pools merge into
//! [`RegistrySnapshot::pools`] (a [`Pool`] already carries `node` and no
//! `endpoint_url`), and their backends resolve in
//! [`RegistrySnapshot::remote_backends`] as [`RemoteBackendEntry`] — a
//! [`CrossNodeBackendView`] plus the advisory presence/RTT the fleet view
//! (byzantion/4.2) stamps. The engine reasons over both maps through
//! [`BackendRef`]; a view is NEVER widened into a [`BackendInstance`] (there
//! is no `endpoint_url` to invent — the compiler-enforced omission is the
//! point). Until 4.2 feeds the fleet view, only synthetic test snapshots
//! populate the remote side.

use std::collections::{BTreeMap, HashMap, HashSet};

use proxenos_pools::{
    BackendInstance, BackendKind, CapabilityClass, CrossNodeBackendView, FleetMergeRefusals,
    PeerFleetSlice, Pool, SovereigntyClass,
};
use proxenos_types::BackendInstanceId;

use crate::types::RouteAlias;

/// One remote backend in the snapshot: the peer's safe projection plus the
/// advisory candidacy inputs the supervisor/fleet view attaches
/// (byzantion/4.1; fed live at 4.2).
///
/// Keyed by the origin peer's `device_uuid` — the peer's `NodeId`
/// ([`CrossNodeBackendView::node`]) is a hostname-derived pin that is NOT
/// fleet-unique and stays display-only everywhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBackendEntry {
    /// The peer's cross-node projection (structurally `endpoint_url`-free).
    pub view: CrossNodeBackendView,
    /// The owning peer's device UUID (canonical mesh identity).
    pub origin_device_uuid: String,
    /// Advisory smoothed round-trip time to the owning peer, in milliseconds.
    /// `None` = unmeasured (the scorer treats it neutrally).
    pub rtt_ms: Option<u32>,
    /// Advisory presence: whether the owning peer is currently reachable and
    /// its view slice fresh. `false` gates CANDIDACY (the
    /// [`FilterStage::PeerUnreachable`] near-miss), never authorization.
    ///
    /// [`FilterStage::PeerUnreachable`]: crate::FilterStage::PeerUnreachable
    pub present: bool,
}

/// The engine's internal view over the two backend maps: everything a routing
/// decision may know about a candidate's backend (kind / sovereignty /
/// concurrency budget / origin), local or remote. Deliberately NOT a widening:
/// the remote arm exposes only what a [`CrossNodeBackendView`] carries.
#[derive(Debug, Clone, Copy)]
pub enum BackendRef<'a> {
    /// A locally-owned backend (hosted providers included).
    Local(&'a BackendInstance),
    /// A mesh peer's backend, through its safe projection.
    Remote(&'a RemoteBackendEntry),
}

impl BackendRef<'_> {
    /// The engine / provider kind.
    pub fn kind(&self) -> BackendKind {
        match self {
            BackendRef::Local(b) => b.kind,
            BackendRef::Remote(r) => r.view.kind,
        }
    }

    /// The authoritative sovereignty signal. A mesh peer's pools arrive
    /// sovereignty-`Local` (your hardware, your trust domain) and score as
    /// Local on the sovereignty factor; the network hop is the appended
    /// `network_distance` factor's job.
    pub fn sovereignty(&self) -> SovereigntyClass {
        match self {
            BackendRef::Local(b) => b.sovereignty_default,
            BackendRef::Remote(r) => r.view.sovereignty_default,
        }
    }

    /// Concurrent requests the backend tolerates (`0` = unbounded).
    pub fn concurrency_budget(&self) -> u32 {
        match self {
            BackendRef::Local(b) => b.concurrency_budget,
            BackendRef::Remote(r) => r.view.concurrency_budget,
        }
    }

    /// The remote entry, if this is a mesh peer's backend.
    pub fn remote(&self) -> Option<&RemoteBackendEntry> {
        match self {
            BackendRef::Local(_) => None,
            BackendRef::Remote(r) => Some(r),
        }
    }
}

/// A frozen view of everything [`crate::decide`] reads: the routable pools, the
/// backends they sit on (for sovereignty / paging / concurrency), the
/// per-model class overrides, the route aliases, and — as of byzantion/4.1 —
/// the remote-backend views and the operator's fleet-use scope.
///
/// Built by the kernel from `list_routable_pools` + `list_backends` +
/// `get_class_override` + the alias registry (the fleet view merges in at
/// byzantion/4.2); built synthetically by the scenario tests. The pools are
/// assumed already routable (enabled on a reachable backend) — the engine does
/// not re-apply that filter.
///
/// Backends are keyed by id in a [`HashMap`] (the id newtypes are `Hash` but
/// not `Ord`); the engine only ever does point lookups on it, so its iteration
/// order never affects a decision — final ordering is an explicit sort in the
/// engine.
#[derive(Debug, Clone)]
pub struct RegistrySnapshot {
    /// The routable pools (the `list_routable_pools` result, plus the merged
    /// remote pools once byzantion/4.2 feeds the fleet view).
    pub pools: Vec<Pool>,
    /// The LOCAL backends those pools sit on, keyed by [`BackendInstanceId`].
    pub backends: HashMap<BackendInstanceId, BackendInstance>,
    /// The REMOTE backends (mesh peers' safe projections), keyed by
    /// [`BackendInstanceId`] like the local map. Empty until the fleet view
    /// feeds it (byzantion/4.2); synthetic in tests before that.
    pub remote_backends: HashMap<BackendInstanceId, RemoteBackendEntry>,
    /// Operator class overrides, keyed by `model_variant_id`. Absent ⇒ the
    /// model's class derives from facts (or is unclassified).
    pub class_overrides: BTreeMap<String, CapabilityClass>,
    /// The route aliases, name-keyed (what [`crate::resolve`] consumes).
    pub aliases: BTreeMap<String, RouteAlias>,
    /// The operator's fleet-use scope: case-sensitive prefix patterns against
    /// `model_variant_id` (the `model_filter` idiom) that a REMOTE pool's
    /// model must match to be a candidate. `None` = the blanket default —
    /// every remote model is in scope and [`FilterStage::CapabilityGate`]
    /// never fires. Local pools are never scoped by this.
    ///
    /// [`FilterStage::CapabilityGate`]: crate::FilterStage::CapabilityGate
    pub fleet_use_patterns: Option<Vec<String>>,
}

impl RegistrySnapshot {
    /// Construct a snapshot from its local parts (the remote side starts empty
    /// and the fleet-use scope blanket; both are public fields the fleet-view
    /// merge — or a test — sets directly).
    pub fn new(
        pools: Vec<Pool>,
        backends: HashMap<BackendInstanceId, BackendInstance>,
        class_overrides: BTreeMap<String, CapabilityClass>,
        aliases: BTreeMap<String, RouteAlias>,
    ) -> Self {
        Self {
            pools,
            backends,
            remote_backends: HashMap::new(),
            class_overrides,
            aliases,
            fleet_use_patterns: None,
        }
    }

    /// The LOCAL backend a pool sits on, if present in the local map. This is
    /// the dispatch-side lookup (it reaches `endpoint_url`); the engine ranks
    /// through [`RegistrySnapshot::backend_ref_for`] instead. A remote
    /// candidate deliberately resolves to `None` here — there is no
    /// `BackendInstance` to reach, which is what keeps the byzantion/4.3
    /// divert structural.
    pub fn backend_for(&self, pool: &Pool) -> Option<&BackendInstance> {
        self.backends.get(&pool.backend_instance)
    }

    /// Merge the fleet view into this snapshot (byzantion/4.2) — the ONE
    /// place remote state enters a routing decision. Each slice's views land
    /// in [`RegistrySnapshot::remote_backends`] as [`RemoteBackendEntry`]
    /// (stamped with the slice's origin/presence/RTT) and its pools append
    /// to [`RegistrySnapshot::pools`]. `fleet_use_patterns` is untouched: the
    /// operator scope is a separate input, not fleet-view state.
    ///
    /// ## Backend-id collisions are FIRST-WRITER-WINS, on both axes
    ///
    /// A backend id in a [`CrossNodeBackendView`] is SELF-REPORTED by the
    /// peer that published it, so a misbehaving member can claim an id it
    /// does not own.
    ///
    /// - **vs. a LOCAL backend:** the view and every pool in that slice which
    ///   references it are skipped. A peer must never be able to attach its
    ///   model metadata to a local endpoint merely by copying its backend id.
    /// - **vs. ANOTHER PEER's view (M5/R13):** the view is skipped AND that
    ///   slice's pools referencing the collided id are dropped. This arm used
    ///   to be a plain `insert`, i.e. LAST-writer-wins — and because
    ///   `FleetView::read` sorts slices by `device_uuid`, the lexicographically
    ///   greatest uuid won deterministically while BOTH peers' pools stayed
    ///   merged. Peer A's pool rows then resolved through `backend_ref_for` to
    ///   peer B's entry and inherited B's `origin_device_uuid`, which
    ///   `engine` stamps into [`crate::RemoteOrigin`] and dispatch dials: B
    ///   received inference traffic addressed to A's pools. Dropping the
    ///   colliding slice's pools is what makes the refusal complete — a
    ///   retained pool with no resolvable backend would be dropped by the
    ///   engine anyway, but only silently and only by accident.
    ///
    /// A device_uuid is phone-allocated (ADR 0030), so a hijacker cannot
    /// choose one; first-writer-wins therefore also means a peer can only ever
    /// be shadowed by a member whose uuid sorts lower, never by a fresh
    /// identity of the attacker's choosing.
    ///
    /// ## A refusal must be visible
    ///
    /// Every refusal above means a peer's models are not routable for this
    /// decision, and the realistic cause — a cloned `state.db` — looks exactly
    /// like "that machine's models just disappeared". The per-merge occurrence
    /// counts are therefore RETURNED, not merely logged: this function runs
    /// once per routing decision over a snapshot rebuilt per request, so a
    /// persistent collision contributes again on later decisions, a per-event
    /// `warn!` here would be noise, and nothing in the snapshot outlives the
    /// decision. Callers fold the result into the persistent
    /// [`proxenos_pools::FleetView`], which logs the first occurrence of each
    /// kind and answers the tag-97 fleet-view read with historical totals since
    /// daemon start.
    #[must_use = "a refusal hides a peer's models; fold it into the FleetView"]
    pub fn merge_fleet(&mut self, slices: &[PeerFleetSlice]) -> FleetMergeRefusals {
        let mut refusals = FleetMergeRefusals::default();
        let mut claimed_backends: HashSet<_> = self.backends.keys().copied().collect();
        claimed_backends.extend(self.remote_backends.keys().copied());
        let mut claimed_pools: HashSet<_> = self.pools.iter().map(|pool| pool.id).collect();
        let mut ordered: Vec<_> = slices.iter().collect();
        ordered.sort_by(|a, b| a.device_uuid.cmp(&b.device_uuid));

        for slice in ordered {
            let mut accepted_from_slice: HashSet<BackendInstanceId> = HashSet::new();
            for view in &slice.views {
                if !claimed_backends.insert(view.id) {
                    let held_by = if self.backends.contains_key(&view.id) {
                        "local"
                    } else {
                        self.remote_backends
                            .get(&view.id)
                            .map_or("earlier view", |held| held.origin_device_uuid.as_str())
                    };
                    refusals.backend_id_collisions += 1;
                    tracing::debug!(
                        backend_id = %view.id,
                        claimed_by = %slice.device_uuid,
                        held_by,
                        "remote_backend_id_collision: view and its pools refused"
                    );
                    continue;
                }
                accepted_from_slice.insert(view.id);
                self.remote_backends.insert(
                    view.id,
                    RemoteBackendEntry {
                        view: view.clone(),
                        origin_device_uuid: slice.device_uuid.clone(),
                        rtt_ms: slice.rtt_ms,
                        present: slice.present,
                    },
                );
            }
            for pool in &slice.pools {
                if !accepted_from_slice.contains(&pool.backend_instance) {
                    refusals.pools_without_accepted_backend += 1;
                    tracing::debug!(
                        pool_id = %pool.id,
                        backend_id = %pool.backend_instance,
                        claimed_by = %slice.device_uuid,
                        "remote_pool_without_accepted_backend: pool refused"
                    );
                    continue;
                }
                if !claimed_pools.insert(pool.id) {
                    refusals.pool_id_collisions += 1;
                    tracing::debug!(
                        pool_id = %pool.id,
                        claimed_by = %slice.device_uuid,
                        "remote_pool_id_collision: later pool refused"
                    );
                    continue;
                }
                self.pools.push(pool.clone());
            }
        }
        refusals
    }

    /// The backend a pool sits on, local or remote (byzantion/4.1) — what the
    /// engine reasons over. The local map wins if an id ever appeared in both
    /// (it cannot from a well-formed feed; local state is authoritative). A
    /// pool whose backend is in NEITHER map cannot be reasoned about
    /// (sovereignty / headroom unknown) and the engine drops it from
    /// consideration.
    pub fn backend_ref_for(&self, pool: &Pool) -> Option<BackendRef<'_>> {
        if let Some(b) = self.backends.get(&pool.backend_instance) {
            return Some(BackendRef::Local(b));
        }
        self.remote_backends
            .get(&pool.backend_instance)
            .map(BackendRef::Remote)
    }
}
