// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The RAM-only fleet view (byzantion/4.2): what this seat currently knows
//! about its mesh peers' pools.
//!
//! Remote state is deliberately NOT registry state (the phase-4 ledger's
//! entry 4): persisting it would create a second pool write surface
//! (corrupting the probe-only invariant) and point at likely-stale foreign
//! state after any restart. The view lives here — the pools layer, below the
//! mesh crate in the dependency graph, so both snapshot consumers (the
//! endpoint's `build_snapshot` and the kernel's dry-run) read it without a
//! mesh dependency — and it is **lost on restart by design**: after a
//! requester restart, remote-only models are unroutable until the first pull
//! completes (~one cadence). Verify-on-ingest, re-pulled on cadence — the
//! agora-ZDR posture.
//!
//! Slices are keyed by the origin peer's `device_uuid` (canonical mesh
//! identity); the peer's self-reported `NodeId` is a hostname-derived pin
//! that is NOT fleet-unique and stays display-only. A peer that drops from
//! presence keeps its slice — marked not-present, never deleted — so its
//! pools stay visible to the routing engine and near-miss with an
//! explanation (`PeerUnreachable`) instead of silently vanishing.
//!
//! Beside the slices sits a per-peer **down set** (future/0194): the models a
//! peer advertised on a backend whose view now reads `Unreachable`. A serving
//! seat advertises only routable pools, so a restarting backend's models leave
//! the slice and an exact request for one resolves nowhere; the down set is
//! what lets the endpoint answer "restarting, retry" (503) instead of "never
//! existed" (404). The backend's VIEW is the discriminator — still projected
//! and `Unreachable` means down; absent means removed; `Reachable` without the
//! pool means no longer served — so an entry lives exactly as long as its down
//! view. It is deliberately outside [`PeerFleetSlice`] and [`FleetView::read`]:
//! nothing in it can become a routing candidate or a listed model.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{PoisonError, RwLock};

use time::OffsetDateTime;

use proxenos_types::{BackendInstanceId, NodeId};

use crate::types::{BackendKind, CrossNodeBackendView, Pool, Reachability, SovereigntyClass};

/// One peer's ingested slice of the fleet view.
#[derive(Debug, Clone, PartialEq)]
pub struct PeerFleetSlice {
    /// The origin peer's device UUID (canonical mesh identity — the slice
    /// key, and the `origin_device_uuid` the snapshot merge stamps).
    pub device_uuid: String,
    /// The peer's backend projections (`Local`-sovereignty only — ingest
    /// rejects the rest).
    pub views: Vec<CrossNodeBackendView>,
    /// The peer's pool descriptors, each resolving to one of `views`.
    pub pools: Vec<Pool>,
    /// When this slice was last replaced by a successful pull.
    pub fetched_at: OffsetDateTime,
    /// Advisory presence at the last sync. Reads fold freshness in on top
    /// (see [`FleetView::read`]); candidacy only, never authorization.
    pub present: bool,
    /// Advisory smoothed round-trip time to the peer, in milliseconds.
    /// `None` = unmeasured (the scorer treats it neutrally).
    pub rtt_ms: Option<u32>,
}

/// One peer that last advertised a model on a backend now known down
/// ([`FleetView::down_backends_for`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownEntry {
    /// The origin peer's device UUID.
    pub device_uuid: String,
    /// The model the peer advertised on the down backend.
    pub model_variant_id: String,
    /// The down backend's id, from its view — what a caller checks against
    /// the merged snapshot, so a view the merge refuses (a backend-id
    /// collision) yields no `503` for a model that would be `404` while up.
    pub backend: BackendInstanceId,
    /// The down backend's owning node (display-only, from its view).
    pub node: NodeId,
    /// The down backend's engine, from its view — what the flavor gate reads.
    pub kind: BackendKind,
    /// Advisory presence of the PEER, folded exactly as [`FleetView::read`]
    /// folds it. A down backend on an absent peer is the peer's outage first.
    pub peer_present: bool,
}

/// One peer's stored state: the routable slice every read sees, and beside it
/// — under the same lock, rewritten by the same ingest — the down models no
/// read of the slice can reach.
#[derive(Debug)]
struct PeerEntry {
    slice: PeerFleetSlice,
    down: Vec<DownModel>,
}

/// A (model, backend) a peer served before its backend's view went
/// `Unreachable`. RAM-only; never a [`Pool`], so never routable.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DownModel {
    model_variant_id: String,
    backend: BackendInstanceId,
    node: NodeId,
    kind: BackendKind,
}

/// What one snapshot merge refused, by reason. Returned by the merge and
/// accumulated into [`FleetView`] so a refusal is a readable seat fact, not
/// only a log line the operator has to already suspect.
///
/// Each value counts refusal occurrences in ONE snapshot merge. The same
/// persistent collision is therefore counted again on later routing decisions;
/// it is not a count of distinct currently-colliding objects. On a well-formed
/// fleet all three stay zero: pool and backend ids are freshly minted v4 UUIDs,
/// so a collision means a cloned `state.db` or a member claiming an id it does
/// not own — never chance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FleetMergeRefusals {
    /// Backend views refused because their id was already claimed — by a
    /// local backend or by an earlier peer's view. The whole view is dropped.
    pub backend_id_collisions: u64,
    /// Pools dropped because the backend they name was not accepted from the
    /// same slice (the collision above, cascading to that slice's pools).
    pub pools_without_accepted_backend: u64,
    /// Pools refused because their pool id was already claimed locally or by
    /// an earlier peer.
    pub pool_id_collisions: u64,
}

impl FleetMergeRefusals {
    /// Total refusals across all three reasons.
    pub fn total(&self) -> u64 {
        self.backend_id_collisions + self.pools_without_accepted_backend + self.pool_id_collisions
    }

    /// Nothing was refused — the expected state on a well-formed fleet.
    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }
}

/// What one [`FleetView::ingest`] call kept and rejected — the puller logs
/// these (a non-zero reject count on a well-behaved fleet is worth a look).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IngestOutcome {
    /// `Local`-sovereignty views accepted into the slice.
    pub views_kept: usize,
    /// Views rejected for claiming non-`Local` sovereignty (the requester
    /// half of the phase-4 ledger's entry-6 fail-closed pair — the serving
    /// side already refuses to project these).
    pub views_rejected: usize,
    /// Pools accepted (each resolves to an accepted view).
    pub pools_kept: usize,
    /// Pools dropped because their backend had no accepted view.
    pub pools_dropped: usize,
}

/// The shared RAM-only store: `device_uuid → slice`, written by the daemon's
/// fleet puller, read by both snapshot-merge sites and the `query_fleet_view`
/// IPC surface. Time is injected (`now` parameters) so staleness is
/// hermetically testable.
#[derive(Debug)]
pub struct FleetView {
    /// A slice older than this reads as not-present (2× the pull cadence —
    /// staleness is a latency miss under the standing advisory contract, so
    /// one missed pull is tolerated and the second is not).
    staleness: time::Duration,
    inner: RwLock<HashMap<String, PeerEntry>>,
    /// Cumulative refusal occurrences since process start. A persistent
    /// collision contributes again whenever a routing decision rebuilds and
    /// merges the snapshot; these are historical event totals, not a gauge of
    /// distinct currently-colliding objects. The count cannot live in the
    /// per-decision snapshot, so this handle is what outlives a decision.
    backend_id_collisions: AtomicU64,
    pools_without_accepted_backend: AtomicU64,
    pool_id_collisions: AtomicU64,
}

impl FleetView {
    /// Build a store for a puller running at `poll_interval`; the staleness
    /// window is fixed at construction as 2× that cadence.
    pub fn new(poll_interval: std::time::Duration) -> Self {
        let staleness = time::Duration::try_from(poll_interval.saturating_mul(2))
            .unwrap_or(time::Duration::MAX);
        Self {
            staleness,
            inner: RwLock::new(HashMap::new()),
            backend_id_collisions: AtomicU64::new(0),
            pools_without_accepted_backend: AtomicU64::new(0),
            pool_id_collisions: AtomicU64::new(0),
        }
    }

    /// Fold one snapshot merge's refusals into the seat's running totals.
    ///
    /// The FIRST refusal of each kind is logged at WARN — a merge refusal
    /// hides a peer's models, and the merge itself runs per routing decision,
    /// so it logs at `debug!` there rather than emitting the same warning on
    /// every request. Subsequent occurrences are counted only; the totals are
    /// what the `query_fleet_view` read (tag 97) answers with.
    pub fn record_merge_refusals(&self, refusals: FleetMergeRefusals) {
        let first = |slot: &AtomicU64, n: u64| -> bool {
            n > 0 && slot.fetch_add(n, AtomicOrdering::Relaxed) == 0
        };
        if first(&self.backend_id_collisions, refusals.backend_id_collisions) {
            tracing::warn!(
                count = refusals.backend_id_collisions,
                "fleet merge refused a peer's backend view: its id is already claimed. \
                 That peer's models are NOT routable from this seat. Ids are freshly \
                 minted UUIDs, so this means a cloned state.db or a member claiming an \
                 id it does not own."
            );
        }
        if first(
            &self.pools_without_accepted_backend,
            refusals.pools_without_accepted_backend,
        ) {
            tracing::warn!(
                count = refusals.pools_without_accepted_backend,
                "fleet merge dropped peer pools whose backend view was refused; those \
                 models are NOT routable from this seat"
            );
        }
        if first(&self.pool_id_collisions, refusals.pool_id_collisions) {
            tracing::warn!(
                count = refusals.pool_id_collisions,
                "fleet merge refused a peer pool: its pool id is already claimed. That \
                 pool is NOT routable from this seat."
            );
        }
    }

    /// The seat's cumulative per-decision refusal occurrences since process
    /// start. Repeated occurrences may describe the same persistent collision.
    pub fn merge_refusals(&self) -> FleetMergeRefusals {
        FleetMergeRefusals {
            backend_id_collisions: self.backend_id_collisions.load(AtomicOrdering::Relaxed),
            pools_without_accepted_backend: self
                .pools_without_accepted_backend
                .load(AtomicOrdering::Relaxed),
            pool_id_collisions: self.pool_id_collisions.load(AtomicOrdering::Relaxed),
        }
    }

    /// Replace `device_uuid`'s slice WHOLESALE with a fresh pull result,
    /// stamping `fetched_at = now` and `present = true`.
    ///
    /// Ingest validation happens here, row-wise and fail-closed: a view
    /// claiming non-[`SovereigntyClass::Local`] sovereignty is rejected (a
    /// hosted pool served cross-node would spend the serving seat's provider
    /// credential — never offered, never accepted), and a pool whose backend
    /// has no accepted view is dropped (it could not be reasoned about).
    ///
    /// The peer's down set is rewritten from the PREVIOUS slice's pools and
    /// the previous down set: an entry survives only while its backend's view
    /// is in this pull, reads `Unreachable`, and this pull has no pool for the
    /// same (model, backend).
    pub fn ingest(
        &self,
        device_uuid: &str,
        views: Vec<CrossNodeBackendView>,
        pools: Vec<Pool>,
        rtt_ms: Option<u32>,
        now: OffsetDateTime,
    ) -> IngestOutcome {
        let (kept_views, rejected): (Vec<_>, Vec<_>) = views
            .into_iter()
            .partition(|v| v.sovereignty_default == SovereigntyClass::Local);
        let accepted_ids: std::collections::HashSet<_> = kept_views.iter().map(|v| v.id).collect();
        let (kept_pools, dropped): (Vec<_>, Vec<_>) = pools
            .into_iter()
            .partition(|p| accepted_ids.contains(&p.backend_instance));
        let outcome = IngestOutcome {
            views_kept: kept_views.len(),
            views_rejected: rejected.len(),
            pools_kept: kept_pools.len(),
            pools_dropped: dropped.len(),
        };
        let mut inner = self.inner.write().unwrap_or_else(PoisonError::into_inner);
        let previous = inner.get(device_uuid).into_iter().flat_map(|e| {
            e.slice
                .pools
                .iter()
                .map(|p| (p.model_variant_id.as_str(), p.backend_instance))
                .chain(
                    e.down
                        .iter()
                        .map(|d| (d.model_variant_id.as_str(), d.backend)),
                )
        });
        let mut now_down: Vec<DownModel> = Vec::new();
        for (model, backend) in previous {
            let Some(v) = kept_views
                .iter()
                .find(|v| v.id == backend && v.reachability == Reachability::Unreachable)
            else {
                continue;
            };
            let served = kept_pools
                .iter()
                .any(|p| p.backend_instance == backend && p.model_variant_id == model);
            let seen = now_down
                .iter()
                .any(|d| d.backend == backend && d.model_variant_id == model);
            if !served && !seen {
                now_down.push(DownModel {
                    model_variant_id: model.to_string(),
                    backend,
                    node: v.node.clone(),
                    kind: v.kind,
                });
            }
        }
        let slice = PeerFleetSlice {
            device_uuid: device_uuid.to_string(),
            views: kept_views,
            pools: kept_pools,
            fetched_at: now,
            present: true,
            rtt_ms,
        };
        inner.insert(
            device_uuid.to_string(),
            PeerEntry {
                slice,
                down: now_down,
            },
        );
        outcome
    }

    /// The peers that last advertised `model` on a backend now known down,
    /// sorted by `device_uuid`. Empty when none did. Each entry's
    /// `peer_present` folds freshness in exactly as [`Self::read`] does.
    pub fn down_backends_for(&self, model: &str, now: OffsetDateTime) -> Vec<DownEntry> {
        self.down_entries(|m| m == model, now)
    }

    /// Every peer model on a backend now known down, whatever the model —
    /// what an `Any` alias that resolved to nothing servable asks.
    pub fn down_backends_any(&self, now: OffsetDateTime) -> Vec<DownEntry> {
        self.down_entries(|_| true, now)
    }

    fn down_entries(&self, wanted: impl Fn(&str) -> bool, now: OffsetDateTime) -> Vec<DownEntry> {
        let inner = self.inner.read().unwrap_or_else(PoisonError::into_inner);
        let mut entries: Vec<DownEntry> = inner
            .iter()
            .flat_map(|(uuid, e)| {
                let peer_present = self.reads_present(&e.slice, now);
                e.down
                    .iter()
                    .filter(|d| wanted(&d.model_variant_id))
                    .map(move |d| DownEntry {
                        device_uuid: uuid.clone(),
                        model_variant_id: d.model_variant_id.clone(),
                        backend: d.backend,
                        node: d.node.clone(),
                        kind: d.kind,
                        peer_present,
                    })
            })
            .collect();
        entries.sort_by(|a, b| a.device_uuid.cmp(&b.device_uuid));
        entries.dedup();
        entries
    }

    /// Presence as every read reports it: the last sync's verdict, and a
    /// slice staler than the window reads not-present regardless.
    fn reads_present(&self, s: &PeerFleetSlice, now: OffsetDateTime) -> bool {
        s.present && now - s.fetched_at <= self.staleness
    }

    /// Sync advisory presence from the puller pass: every stored slice whose
    /// peer appears in `present` refreshes its presence + RTT; every other
    /// stored slice is marked not-present. Slices are NEVER deleted here —
    /// an absent peer's pools stay visible and near-miss as unreachable.
    pub fn sync_presence(&self, present: &HashMap<String, Option<u32>>) {
        let mut inner = self.inner.write().unwrap_or_else(PoisonError::into_inner);
        for (uuid, PeerEntry { slice, .. }) in inner.iter_mut() {
            match present.get(uuid) {
                Some(rtt) => {
                    slice.present = true;
                    slice.rtt_ms = *rtt;
                }
                None => slice.present = false,
            }
        }
    }

    /// The one read surface (both snapshot-merge sites + `query_fleet_view`):
    /// cloned slices with freshness folded into `present` — a slice staler
    /// than the 2×-cadence window reads as not-present regardless of what
    /// the last sync said. Sorted by `device_uuid` for deterministic output.
    pub fn read(&self, now: OffsetDateTime) -> Vec<PeerFleetSlice> {
        let inner = self.inner.read().unwrap_or_else(PoisonError::into_inner);
        let mut slices: Vec<PeerFleetSlice> = inner
            .values()
            .map(|e| PeerFleetSlice {
                present: self.reads_present(&e.slice, now),
                ..e.slice.clone()
            })
            .collect();
        slices.sort_by(|a, b| a.device_uuid.cmp(&b.device_uuid));
        slices
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{
        Acceleration, BackendKind, CostVector, ModelFacts, PagingPolicy, Reachability, Residency,
        TrustClassIsolation,
    };
    use proxenos_types::{BackendInstanceId, NodeId, PoolId};
    use std::str::FromStr;

    fn bid(n: u8) -> BackendInstanceId {
        BackendInstanceId::from_str(&format!("00000000-0000-4000-8000-0000000000{n:02x}")).unwrap()
    }
    fn pid(n: u8) -> PoolId {
        PoolId::from_str(&format!("00000000-0000-4000-8000-0000000001{n:02x}")).unwrap()
    }

    fn view(n: u8, sovereignty: SovereigntyClass) -> CrossNodeBackendView {
        CrossNodeBackendView {
            id: bid(n),
            node: NodeId::from_str("odin").unwrap(),
            kind: BackendKind::LmStudio,
            paging_policy: PagingPolicy::DemandPaged,
            sovereignty_default: sovereignty,
            trust_class_isolation: TrustClassIsolation::Shared,
            reachability: Reachability::Reachable,
            concurrency_budget: 2,
        }
    }

    fn pool(n: u8, backend: u8, model: &str) -> Pool {
        Pool {
            id: pid(n),
            backend_instance: bid(backend),
            node: NodeId::from_str("odin").unwrap(),
            model_variant_id: model.to_string(),
            serving_variant: None,
            model_facts: ModelFacts {
                total_params: None,
                active_params: None,
                context_window: Some(32_768),
                modality: vec![],
                quantization: None,
                mtp_capable: false,
                family: None,
                size_bytes: None,
            },
            acceleration: Acceleration {
                mtp_active: false,
                draft_model: None,
            },
            cost_vector: CostVector {
                input_usd_per_mtok: 0.0,
                output_usd_per_mtok: 0.0,
                free_tier_quota_tok: None,
            },
            residency: Residency::Evictable,
            effective_throughput: None,
            enabled: true,
            last_probed_at: None,
        }
    }

    fn t(unix: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(unix).unwrap()
    }

    const POLL: std::time::Duration = std::time::Duration::from_secs(30);

    #[test]
    fn ingest_replaces_the_slice_wholesale() {
        let fv = FleetView::new(POLL);
        fv.ingest(
            "dev-a",
            vec![
                view(1, SovereigntyClass::Local),
                view(2, SovereigntyClass::Local),
            ],
            vec![pool(1, 1, "m1"), pool(2, 2, "m2")],
            Some(12),
            t(1000),
        );
        // The second pull replaces everything — nothing accumulates.
        let outcome = fv.ingest(
            "dev-a",
            vec![view(3, SovereigntyClass::Local)],
            vec![pool(3, 3, "m3")],
            Some(15),
            t(1030),
        );
        assert_eq!(outcome.views_kept, 1);
        assert_eq!(outcome.pools_kept, 1);
        let slices = fv.read(t(1031));
        assert_eq!(slices.len(), 1);
        assert_eq!(slices[0].device_uuid, "dev-a");
        assert_eq!(slices[0].views.len(), 1);
        assert_eq!(slices[0].views[0].id, bid(3));
        assert_eq!(slices[0].pools.len(), 1);
        assert_eq!(slices[0].pools[0].id, pid(3));
        assert_eq!(slices[0].fetched_at, t(1030));
        assert_eq!(slices[0].rtt_ms, Some(15));
        assert!(slices[0].present);
    }

    #[test]
    fn ingest_rejects_non_local_sovereignty_and_orphaned_pools() {
        // Ledger entry 6's requester half: a view row claiming hosted
        // sovereignty is rejected even though the serving side should never
        // have projected it (belt and suspenders), and its pools drop with it.
        let fv = FleetView::new(POLL);
        let outcome = fv.ingest(
            "dev-a",
            vec![
                view(1, SovereigntyClass::Local),
                view(2, SovereigntyClass::HostedTrusted),
                view(3, SovereigntyClass::HostedAggregator),
            ],
            vec![
                pool(1, 1, "m1"),
                pool(2, 2, "hosted-m"),
                pool(3, 9, "orphan"),
            ],
            None,
            t(1000),
        );
        assert_eq!(
            outcome,
            IngestOutcome {
                views_kept: 1,
                views_rejected: 2,
                pools_kept: 1,
                pools_dropped: 2,
            }
        );
        let slices = fv.read(t(1001));
        assert_eq!(slices[0].views.len(), 1);
        assert_eq!(slices[0].views[0].id, bid(1));
        assert_eq!(slices[0].pools.len(), 1);
        assert_eq!(slices[0].pools[0].id, pid(1));
    }

    #[test]
    fn sync_presence_marks_not_present_and_never_deletes() {
        let fv = FleetView::new(POLL);
        fv.ingest(
            "dev-a",
            vec![view(1, SovereigntyClass::Local)],
            vec![pool(1, 1, "m1")],
            Some(10),
            t(1000),
        );
        // The peer drops from the present set: the slice stays, not-present.
        fv.sync_presence(&HashMap::new());
        let slices = fv.read(t(1001));
        assert_eq!(slices.len(), 1, "presence loss never deletes a slice");
        assert!(!slices[0].present);
        assert_eq!(
            slices[0].pools.len(),
            1,
            "pools stay visible for the near-miss"
        );
        // The peer returns: presence + RTT refresh without a re-pull.
        let mut present = HashMap::new();
        present.insert("dev-a".to_string(), Some(42));
        fv.sync_presence(&present);
        let slices = fv.read(t(1002));
        assert!(slices[0].present);
        assert_eq!(slices[0].rtt_ms, Some(42));
    }

    #[test]
    fn a_slice_staler_than_twice_the_cadence_reads_not_present() {
        let fv = FleetView::new(POLL);
        fv.ingest(
            "dev-a",
            vec![view(1, SovereigntyClass::Local)],
            vec![pool(1, 1, "m1")],
            None,
            t(1000),
        );
        // Exactly at the window: still fresh (one missed pull tolerated).
        assert!(fv.read(t(1060))[0].present);
        // One second past 2× the cadence: a latency miss — not-present.
        assert!(!fv.read(t(1061))[0].present);
        // Staleness folds in at read time only; a fresh re-pull recovers.
        fv.ingest(
            "dev-a",
            vec![view(1, SovereigntyClass::Local)],
            vec![pool(1, 1, "m1")],
            None,
            t(1100),
        );
        assert!(fv.read(t(1101))[0].present);
    }

    #[test]
    fn read_is_sorted_by_device_uuid() {
        let fv = FleetView::new(POLL);
        for uuid in ["dev-c", "dev-a", "dev-b"] {
            fv.ingest(
                uuid,
                vec![view(1, SovereigntyClass::Local)],
                vec![],
                None,
                t(1000),
            );
        }
        let order: Vec<_> = fv
            .read(t(1001))
            .into_iter()
            .map(|s| s.device_uuid)
            .collect();
        assert_eq!(order, ["dev-a", "dev-b", "dev-c"]);
    }

    #[test]
    fn merge_refusal_occurrences_accumulate_without_lost_concurrent_updates() {
        let fv = FleetView::new(POLL);
        let threads = 8;
        let decisions_per_thread = 250;
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    for _ in 0..decisions_per_thread {
                        fv.record_merge_refusals(FleetMergeRefusals {
                            backend_id_collisions: 1,
                            pools_without_accepted_backend: 2,
                            pool_id_collisions: 3,
                        });
                    }
                });
            }
        });

        let decisions = threads * decisions_per_thread;
        assert_eq!(
            fv.merge_refusals(),
            FleetMergeRefusals {
                backend_id_collisions: decisions,
                pools_without_accepted_backend: decisions * 2,
                pool_id_collisions: decisions * 3,
            },
            "the totals count every per-decision occurrence, including repeats"
        );
    }
}
