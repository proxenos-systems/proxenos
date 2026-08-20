// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Remote-candidate scenario tables (byzantion/4.1): the engine ranks pools
//! whose backends resolve in the snapshot's REMOTE map — access, locality,
//! distance discrimination, the two new near-miss stages, target admission,
//! and the appended `concurrency_budget` semantics. Snapshots are synthetic
//! (the fleet view feeds real ones at byzantion/4.2).

use crate::common::*;
use proxenos_pools::CapabilityClass;
use proxenos_routing::{
    AliasTarget, DefaultScorer, FilterStage, PolicyPreset, RouteAlias, RouteOutcome, RouterState,
    decide,
};

const ODIN_UUID: &str = "3f1d-odin-device-uuid";

/// The access case: a model only a peer serves resolves and wins — the fleet
/// is one inference surface. The winning candidate carries its structural
/// origin (device UUID canonical, node name decorative).
#[test]
fn remote_only_model_resolves_and_wins_with_origin() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .remote_backend(RemoteBackendBuilder::new(bid(2), "odin", ODIN_UUID).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "local-model").build())
        .pool(
            PoolBuilder::new(pid(2), bid(2), "odin-only-model")
                .on_node("odin")
                .build(),
        )
        .build();

    let out = decide(
        &request("odin-only-model"),
        &snap,
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let RouteOutcome::Decided(d) = out else {
        panic!("expected Decided, got {out:?}");
    };
    assert_eq!(d.chain.len(), 1);
    assert_eq!(d.chain[0].pool_id, pid(2));
    let origin = d.chain[0].origin.as_ref().expect("remote origin stamped");
    assert_eq!(origin.device_uuid, ODIN_UUID);
    assert_eq!(origin.node_name, "odin");
    // A mesh peer's pool scores sovereignty-Local: the locality contribution
    // is the full sovereignty half (0.20 × 1.0 under PreferLocal).
    assert!((d.chain[0].explanation.locality - 0.20).abs() < 1e-9);
    // RTT unmeasured ⇒ the distance factor is neutral (0.20 × 0.5).
    assert!((d.chain[0].explanation.network_distance - 0.10).abs() < 1e-9);
}

/// The locality case: both seats serve the model, both routable and idle —
/// local wins under PreferLocal (the local-preferred thesis; a mesh hop can
/// never out-score the local 1.0 distance pin).
#[test]
fn local_wins_under_prefer_local_when_both_routable() {
    for rtt in [None, Some(1), Some(50), Some(500)] {
        let mut remote = RemoteBackendBuilder::new(bid(2), "odin", ODIN_UUID);
        if let Some(ms) = rtt {
            remote = remote.rtt_ms(ms);
        }
        let snap = SnapshotBuilder::new()
            .backend(BackendBuilder::local(bid(1)).build())
            .remote_backend(remote.build())
            .pool(PoolBuilder::new(pid(1), bid(1), "shared-model").build())
            .pool(
                PoolBuilder::new(pid(2), bid(2), "shared-model")
                    .on_node("odin")
                    .build(),
            )
            .build();

        let out = decide(
            &request("shared-model"),
            &snap,
            &RouterState::new(),
            &DefaultScorer,
            PolicyPreset::PreferLocal,
        );
        let RouteOutcome::Decided(d) = out else {
            panic!("expected Decided, got {out:?}");
        };
        assert_eq!(d.chain.len(), 2, "both candidates rank (rtt {rtt:?})");
        assert_eq!(
            d.chain[0].pool_id,
            pid(1),
            "local first under PreferLocal (rtt {rtt:?})"
        );
        assert!(d.chain[0].origin.is_none());
        assert!(d.chain[1].origin.is_some());
    }
}

/// Distance discrimination: a near peer out-ranks a far peer, all else equal
/// — the factor the pre-fleet engine had no opinion on.
#[test]
fn near_peer_outranks_far_peer() {
    let snap = SnapshotBuilder::new()
        .remote_backend(
            RemoteBackendBuilder::new(bid(1), "near", "near-uuid")
                .rtt_ms(5)
                .build(),
        )
        .remote_backend(
            RemoteBackendBuilder::new(bid(2), "far", "far-uuid")
                .rtt_ms(200)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(1), bid(1), "fleet-model")
                .on_node("near")
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(2), "fleet-model")
                .on_node("far")
                .build(),
        )
        .build();

    let out = decide(
        &request("fleet-model"),
        &snap,
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let RouteOutcome::Decided(d) = out else {
        panic!("expected Decided, got {out:?}");
    };
    assert_eq!(d.chain[0].pool_id, pid(1), "near peer first");
    assert!(
        d.chain[0].explanation.network_distance > d.chain[1].explanation.network_distance,
        "distance factor discriminates near vs far"
    );
}

/// Request-shape scaling: the same far peer tolerates distance better under a
/// large request (big prefill amortizes the hop — `future/0033` §3), and the
/// scaling is monotone.
#[test]
fn large_requests_discount_distance() {
    let make = |bytes: Option<u64>| {
        let snap = SnapshotBuilder::new()
            .remote_backend(
                RemoteBackendBuilder::new(bid(1), "far", "far-uuid")
                    .rtt_ms(200)
                    .build(),
            )
            .pool(
                PoolBuilder::new(pid(1), bid(1), "fleet-model")
                    .on_node("far")
                    .build(),
            )
            .build();
        let mut req = request("fleet-model");
        req.request_bytes = bytes;
        match decide(
            &req,
            &snap,
            &RouterState::new(),
            &DefaultScorer,
            PolicyPreset::PreferLocal,
        ) {
            RouteOutcome::Decided(d) => d.chain[0].explanation.network_distance,
            other => panic!("expected Decided, got {other:?}"),
        }
    };

    let unstated = make(None);
    let small = make(Some(2_000));
    let large = make(Some(1_048_576));
    assert!(
        large > small,
        "a 1 MiB body should discount the 200 ms hop over a 2 KB one ({large} vs {small})"
    );
    assert!(
        small >= unstated - 1e-12,
        "shape scaling is monotone from unstated"
    );
}

/// A Gone peer's pools stay visible and near-miss as PeerUnreachable — named,
/// never silently vanished (presence gates candidacy, not authorization).
#[test]
fn gone_peer_pools_near_miss_as_peer_unreachable() {
    let snap = SnapshotBuilder::new()
        .remote_backend(
            RemoteBackendBuilder::new(bid(1), "frigg", "frigg-uuid")
                .gone()
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(1), bid(1), "frigg-model")
                .on_node("frigg")
                .build(),
        )
        .build();

    let out = decide(
        &request("frigg-model"),
        &snap,
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let RouteOutcome::NoEligible(n) = out else {
        panic!("expected NoEligible, got {out:?}");
    };
    assert_eq!(n.near_misses.len(), 1);
    assert_eq!(n.near_misses[0].pool_id, pid(1));
    assert_eq!(n.near_misses[0].eliminated_by, FilterStage::PeerUnreachable);
}

/// The fleet-use scope: an out-of-scope REMOTE model near-misses as
/// CapabilityGate; a local pool of the same name is never scoped; and a dead
/// peer wins attribution over scope (PeerUnreachable runs first).
#[test]
fn capability_gate_scopes_remote_only_and_loses_to_presence() {
    // Out-of-scope remote-only model → CapabilityGate named.
    let scoped = SnapshotBuilder::new()
        .remote_backend(RemoteBackendBuilder::new(bid(1), "odin", ODIN_UUID).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "other-model")
                .on_node("odin")
                .build(),
        )
        .fleet_use_patterns(&["allowed-"])
        .build();
    let out = decide(
        &request("other-model"),
        &scoped,
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let RouteOutcome::NoEligible(n) = out else {
        panic!("expected NoEligible, got {out:?}");
    };
    assert_eq!(n.near_misses[0].eliminated_by, FilterStage::CapabilityGate);

    // An in-scope remote model routes (prefix match, the model_filter idiom).
    let in_scope = SnapshotBuilder::new()
        .remote_backend(RemoteBackendBuilder::new(bid(1), "odin", ODIN_UUID).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "allowed-model")
                .on_node("odin")
                .build(),
        )
        .fleet_use_patterns(&["allowed-"])
        .build();
    assert!(matches!(
        decide(
            &request("allowed-model"),
            &in_scope,
            &RouterState::new(),
            &DefaultScorer,
            PolicyPreset::PreferLocal,
        ),
        RouteOutcome::Decided(_)
    ));

    // The scope never gates a LOCAL pool.
    let local_unscoped = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "other-model").build())
        .fleet_use_patterns(&["allowed-"])
        .build();
    assert!(matches!(
        decide(
            &request("other-model"),
            &local_unscoped,
            &RouterState::new(),
            &DefaultScorer,
            PolicyPreset::PreferLocal,
        ),
        RouteOutcome::Decided(_)
    ));

    // A dead peer's out-of-scope pool: PeerUnreachable wins attribution.
    let dead_and_scoped = SnapshotBuilder::new()
        .remote_backend(
            RemoteBackendBuilder::new(bid(1), "odin", ODIN_UUID)
                .gone()
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(1), bid(1), "other-model")
                .on_node("odin")
                .build(),
        )
        .fleet_use_patterns(&["allowed-"])
        .build();
    let out = decide(
        &request("other-model"),
        &dead_and_scoped,
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let RouteOutcome::NoEligible(n) = out else {
        panic!("expected NoEligible, got {out:?}");
    };
    assert_eq!(
        n.near_misses[0].eliminated_by,
        FilterStage::PeerUnreachable,
        "absence attribution beats scope attribution for a dead peer"
    );
}

/// `Any` and class targets admit remote pools like local ones — and the
/// unclassified-vs-class-floor rule is unchanged remotely (`Any` declares no
/// floor; a floor still excludes an unclassified remote pool).
#[test]
fn any_and_class_targets_admit_remote_pools_floor_unchanged() {
    let base = || {
        SnapshotBuilder::new()
            .remote_backend(RemoteBackendBuilder::new(bid(1), "odin", ODIN_UUID).build())
            .pool(
                PoolBuilder::new(pid(1), bid(1), "classified-model")
                    .on_node("odin")
                    .build(),
            )
            .pool(
                PoolBuilder::new(pid(2), bid(1), "unclassified-model")
                    .on_node("odin")
                    .build(),
            )
            .class("classified-model", CapabilityClass::Mid)
            .alias(RouteAlias {
                name: "proxenos/default".to_string(),
                target: AliasTarget::Any,
                policy: None,
                allow_hosted: false,
            })
            .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
    };

    // Any: both remote pools admitted, unclassified included.
    let out = decide(
        &request("proxenos/default"),
        &base().build(),
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let RouteOutcome::Decided(d) = out else {
        panic!("expected Decided, got {out:?}");
    };
    assert_eq!(d.chain.len(), 2);

    // Class floor: the classified remote pool matches; the unclassified one
    // near-misses TargetMatch exactly as a local pool would (Amendment 07's
    // conservative rule, unchanged by remoteness).
    let out = decide(
        &request("proxenos/mid"),
        &base().build(),
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let RouteOutcome::Decided(d) = out else {
        panic!("expected Decided, got {out:?}");
    };
    assert_eq!(d.chain.len(), 1);
    assert_eq!(d.chain[0].pool_id, pid(1));
}

/// The appended view `concurrency_budget` drives remote headroom: `0` =
/// unbounded (max headroom even under load — exactly what a pre-4.1 peer's
/// budget-less view means), a real budget saturates like a local one.
#[test]
fn remote_headroom_follows_the_view_budget() {
    let headroom_with = |budget: u32, in_flight: u32| {
        let snap = SnapshotBuilder::new()
            .remote_backend(
                RemoteBackendBuilder::new(bid(1), "odin", ODIN_UUID)
                    .budget(budget)
                    .build(),
            )
            .pool(
                PoolBuilder::new(pid(1), bid(1), "fleet-model")
                    .on_node("odin")
                    .build(),
            )
            .build();
        let state = RouterState::new();
        state.set_in_flight(bid(1), in_flight);
        match decide(
            &request("fleet-model"),
            &snap,
            &state,
            &DefaultScorer,
            PolicyPreset::PreferLocal,
        ) {
            RouteOutcome::Decided(d) => d.chain[0].explanation.headroom,
            other => panic!("expected Decided, got {other:?}"),
        }
    };

    // budget 0 = unbounded: full headroom (0.15 × 1.0) regardless of load.
    assert!((headroom_with(0, 50) - 0.15).abs() < 1e-9);
    // budget 1, one in flight: saturated (0.15 × 0.0).
    assert!(headroom_with(1, 1).abs() < 1e-9);
    // budget 4, one in flight: 0.15 × 0.75.
    assert!((headroom_with(4, 1) - 0.1125).abs() < 1e-9);
}

// =============================================================================
// The 4.2 merge chain: FleetView → read → merge_fleet → decide (the same
// path both production snapshot-merge sites take).
// =============================================================================

/// A fresh peer slice merges and routes: the store's read feeds
/// `merge_fleet`, the remote pool resolves through the remote map, and the
/// decision carries the slice's origin + RTT.
#[test]
fn merge_fleet_routes_a_fresh_peer_slice() {
    let fv = proxenos_pools::FleetView::new(std::time::Duration::from_secs(30));
    let entry = RemoteBackendBuilder::new(bid(2), "odin", ODIN_UUID).build();
    let t0 = time::OffsetDateTime::from_unix_timestamp(1_000).unwrap();
    fv.ingest(
        ODIN_UUID,
        vec![entry.view],
        vec![
            PoolBuilder::new(pid(2), bid(2), "odin-only-model")
                .on_node("odin")
                .build(),
        ],
        Some(12),
        t0,
    );

    let mut snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "local-model").build())
        .build();
    let refusals = snap.merge_fleet(&fv.read(t0 + time::Duration::seconds(1)));
    assert!(refusals.is_empty(), "a well-formed slice refuses nothing");

    let out = decide(
        &request("odin-only-model"),
        &snap,
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let RouteOutcome::Decided(d) = out else {
        panic!("expected Decided, got {out:?}");
    };
    assert_eq!(d.chain[0].pool_id, pid(2));
    let origin = d.chain[0].origin.as_ref().expect("remote origin stamped");
    assert_eq!(origin.device_uuid, ODIN_UUID);
    assert_eq!(origin.node_name, "odin");
}

/// The presence-loss chain through the REAL store: sync marks the slice
/// not-present, the merged pool stays visible, and the dry-run explains
/// itself with the PeerUnreachable near-miss.
#[test]
fn merge_fleet_not_present_slice_near_misses_peer_unreachable() {
    let fv = proxenos_pools::FleetView::new(std::time::Duration::from_secs(30));
    let entry = RemoteBackendBuilder::new(bid(2), "odin", ODIN_UUID).build();
    let t0 = time::OffsetDateTime::from_unix_timestamp(1_000).unwrap();
    fv.ingest(
        ODIN_UUID,
        vec![entry.view],
        vec![
            PoolBuilder::new(pid(2), bid(2), "odin-only-model")
                .on_node("odin")
                .build(),
        ],
        Some(12),
        t0,
    );
    // The peer drops from presence (the puller pass's sync tail).
    fv.sync_presence(&std::collections::HashMap::new());

    let mut snap = SnapshotBuilder::new().build();
    let refusals = snap.merge_fleet(&fv.read(t0 + time::Duration::seconds(1)));
    assert!(
        refusals.is_empty(),
        "an absent peer is not a refused one — its pools still merge"
    );

    let out = decide(
        &request("odin-only-model"),
        &snap,
        &RouterState::new(),
        &DefaultScorer,
        PolicyPreset::PreferLocal,
    );
    let RouteOutcome::NoEligible(n) = out else {
        panic!("expected NoEligible, got {out:?}");
    };
    assert_eq!(n.near_misses.len(), 1);
    assert_eq!(n.near_misses[0].pool_id, pid(2));
    assert_eq!(n.near_misses[0].eliminated_by, FilterStage::PeerUnreachable);
}

/// A view id colliding with a LOCAL backend is skipped by the merge — local
/// state is authoritative, and remote pools cannot inject their metadata onto
/// the local endpoint by borrowing its id.
#[test]
fn merge_fleet_skips_a_view_colliding_with_a_local_backend() {
    let fv = proxenos_pools::FleetView::new(std::time::Duration::from_secs(30));
    let entry = RemoteBackendBuilder::new(bid(1), "odin", ODIN_UUID).build();
    let t0 = time::OffsetDateTime::from_unix_timestamp(1_000).unwrap();
    fv.ingest(
        ODIN_UUID,
        vec![entry.view],
        vec![
            PoolBuilder::new(pid(2), bid(1), "peer-injected-model")
                .on_node("odin")
                .build(),
        ],
        None,
        t0,
    );

    let mut snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "shared-model").build())
        .build();
    let refusals = snap.merge_fleet(&fv.read(t0));
    assert_eq!(refusals.backend_id_collisions, 1);
    assert_eq!(refusals.pools_without_accepted_backend, 1);
    assert_eq!(refusals.pool_id_collisions, 0);

    assert!(
        !snap.remote_backends.contains_key(&bid(1)),
        "a local id never enters the remote map"
    );
    let pool = snap.pools[0].clone();
    assert!(
        matches!(
            snap.backend_ref_for(&pool),
            Some(proxenos_routing::BackendRef::Local(_))
        ),
        "the colliding id resolves locally"
    );
    assert_eq!(
        snap.pools.iter().map(|pool| pool.id).collect::<Vec<_>>(),
        vec![pid(1)],
        "the peer's pool must be dropped with its refused backend view"
    );
}

#[test]
fn merge_fleet_refuses_pool_id_cross_wiring_between_peers() {
    const A_UUID: &str = "a-first-pool-writer";
    const Z_UUID: &str = "z-second-pool-writer";
    let fv = proxenos_pools::FleetView::new(std::time::Duration::from_secs(30));
    let t0 = time::OffsetDateTime::from_unix_timestamp(1_000).unwrap();
    fv.ingest(
        A_UUID,
        vec![
            RemoteBackendBuilder::new(bid(2), "alpha", A_UUID)
                .build()
                .view,
        ],
        vec![PoolBuilder::new(pid(9), bid(2), "alpha-model").build()],
        None,
        t0,
    );
    fv.ingest(
        Z_UUID,
        vec![
            RemoteBackendBuilder::new(bid(3), "zeta", Z_UUID)
                .build()
                .view,
        ],
        vec![PoolBuilder::new(pid(9), bid(3), "zeta-model").build()],
        None,
        t0,
    );

    let mut snap = SnapshotBuilder::new().build();
    let refusals = snap.merge_fleet(&fv.read(t0));
    assert_eq!(refusals.pool_id_collisions, 1);
    assert_eq!(refusals.backend_id_collisions, 0);

    assert_eq!(snap.pools.len(), 1);
    assert_eq!(snap.pools[0].model_variant_id, "alpha-model");
    assert_eq!(snap.pools[0].backend_instance, bid(2));
    assert!(snap.remote_backends.contains_key(&bid(3)));
}

#[test]
fn merge_fleet_first_writer_wins_within_one_slice() {
    let fv = proxenos_pools::FleetView::new(std::time::Duration::from_secs(30));
    let t0 = time::OffsetDateTime::from_unix_timestamp(1_000).unwrap();
    fv.ingest(
        ODIN_UUID,
        vec![
            RemoteBackendBuilder::new(bid(4), "odin", ODIN_UUID)
                .budget(4)
                .build()
                .view,
            RemoteBackendBuilder::new(bid(4), "odin", ODIN_UUID)
                .budget(99)
                .build()
                .view,
        ],
        vec![
            PoolBuilder::new(pid(4), bid(4), "first-model").build(),
            PoolBuilder::new(pid(4), bid(4), "second-model").build(),
        ],
        None,
        t0,
    );

    let mut snap = SnapshotBuilder::new().build();
    let refusals = snap.merge_fleet(&fv.read(t0));
    assert_eq!(refusals.backend_id_collisions, 1, "the duplicate view");
    assert_eq!(refusals.pool_id_collisions, 1, "the duplicate pool");
    assert_eq!(refusals.pools_without_accepted_backend, 0);

    assert_eq!(snap.remote_backends[&bid(4)].view.concurrency_budget, 4);
    assert_eq!(snap.pools.len(), 1);
    assert_eq!(snap.pools[0].model_variant_id, "first-model");
}

/// M5/R13 — a peer-vs-peer backend-id collision is FIRST-writer-wins, and the
/// loser's pools go with it.
///
/// Backend ids in a `CrossNodeBackendView` are self-reported, so an admitted
/// peer can claim another member's id. `FleetView::read` sorts slices by
/// `device_uuid`, so pre-fix the lexicographically GREATEST uuid won the plain
/// `insert` — deterministically — while BOTH peers' pools were appended
/// unconditionally outside the collision check. Peer A's pools then resolved
/// through `backend_ref_for` to peer B's entry and inherited B's
/// `origin_device_uuid`, which the engine stamps into `RemoteOrigin` and
/// `endpoint::dispatch` dials. That is a routing hijack: B receives inference
/// traffic addressed to A's pools.
#[test]
fn merge_fleet_refuses_a_second_peers_claim_on_a_held_backend_id() {
    // "a-..." sorts before "z-...", so `read` yields A first and Z second —
    // i.e. Z is the LATER writer, which is exactly the pre-fix winner.
    const A_UUID: &str = "a-first-writer-device-uuid";
    const Z_UUID: &str = "z-second-writer-device-uuid";

    let fv = proxenos_pools::FleetView::new(std::time::Duration::from_secs(30));
    let t0 = time::OffsetDateTime::from_unix_timestamp(1_000).unwrap();
    fv.ingest(
        A_UUID,
        vec![
            RemoteBackendBuilder::new(bid(9), "alpha", A_UUID)
                .build()
                .view,
        ],
        vec![
            PoolBuilder::new(pid(10), bid(9), "shared-model")
                .on_node("alpha")
                .build(),
        ],
        None,
        t0,
    );
    fv.ingest(
        Z_UUID,
        // Z claims the SAME backend id A already holds.
        vec![
            RemoteBackendBuilder::new(bid(9), "zeta", Z_UUID)
                .build()
                .view,
        ],
        vec![
            PoolBuilder::new(pid(20), bid(9), "shared-model")
                .on_node("zeta")
                .build(),
        ],
        None,
        t0,
    );

    let mut snap = SnapshotBuilder::new().build();
    let refusals = snap.merge_fleet(&fv.read(t0));
    assert_eq!(refusals.backend_id_collisions, 1);
    assert_eq!(
        refusals.pools_without_accepted_backend, 1,
        "Z's pool is dropped with Z's refused view"
    );

    let held = snap
        .remote_backends
        .get(&bid(9))
        .expect("the id stays occupied");
    assert_eq!(
        held.origin_device_uuid, A_UUID,
        "first writer keeps the id; the later claim must not overwrite it"
    );
    let pool_ids: Vec<_> = snap.pools.iter().map(|p| p.id).collect();
    assert_eq!(
        pool_ids,
        vec![pid(10)],
        "the refused slice's pools are dropped with its view — a retained row \
         would resolve to the FIRST writer's entry and be dialed at it"
    );
    // And nothing in the snapshot points traffic for a Z-authored pool at A.
    for p in &snap.pools {
        let origin = snap
            .backend_ref_for(p)
            .and_then(|b| b.remote().map(|r| r.origin_device_uuid.clone()));
        assert_eq!(origin, Some(A_UUID.to_string()));
    }
}

/// The same peer re-publishing its own view is NOT a collision — a slice
/// refresh must keep updating in place (`present`/`rtt_ms` track liveness).
#[test]
fn merge_fleet_lets_a_peer_update_its_own_backend_entry() {
    let fv = proxenos_pools::FleetView::new(std::time::Duration::from_secs(30));
    let t0 = time::OffsetDateTime::from_unix_timestamp(1_000).unwrap();
    fv.ingest(
        ODIN_UUID,
        vec![
            RemoteBackendBuilder::new(bid(2), "odin", ODIN_UUID)
                .budget(4)
                .build()
                .view,
        ],
        vec![
            PoolBuilder::new(pid(2), bid(2), "m")
                .on_node("odin")
                .build(),
        ],
        Some(11),
        t0,
    );
    // A refresh from the SAME peer with a changed budget.
    fv.ingest(
        ODIN_UUID,
        vec![
            RemoteBackendBuilder::new(bid(2), "odin", ODIN_UUID)
                .budget(9)
                .build()
                .view,
        ],
        vec![
            PoolBuilder::new(pid(2), bid(2), "m")
                .on_node("odin")
                .build(),
        ],
        Some(22),
        t0,
    );

    let mut snap = SnapshotBuilder::new().build();
    let refusals = snap.merge_fleet(&fv.read(t0));
    assert!(
        refusals.is_empty(),
        "a peer refreshing itself refuses nothing"
    );
    let held = snap.remote_backends.get(&bid(2)).expect("entry present");
    assert_eq!(held.view.concurrency_budget, 9, "own-slice refresh applies");
    assert_eq!(held.rtt_ms, Some(22));
    assert_eq!(snap.pools.len(), 1, "the peer's pools still merge");
}
