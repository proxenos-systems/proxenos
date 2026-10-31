// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Each transition of a peer's down set, one row each. Every row starts from
//! the hermes-daily S4 shape: a peer serving `m` on backend 1, reachable.

use std::collections::HashMap;

use proxenos_pools::{FleetView, Reachability};

use super::{POLL, node, pool, t, view};

const U: Reachability = Reachability::Unreachable;
const R: Reachability = Reachability::Reachable;

/// A peer that served `m` on backend 1, then pulled once with backend 1 down.
fn served_then_down() -> FleetView {
    let fv = FleetView::new(POLL);
    fv.ingest("dev-a", vec![view(1, R)], vec![pool(1, "m")], None, t(1000));
    fv.ingest("dev-a", vec![view(1, U)], vec![], None, t(1030));
    fv
}

fn down_nodes(fv: &FleetView, model: &str, now: i64) -> Vec<(String, bool)> {
    fv.down_backends_for(model, t(now))
        .into_iter()
        .map(|e| (format!("{}@{}", e.device_uuid, e.node), e.peer_present))
        .collect()
}

#[test]
fn a_served_model_whose_backend_view_goes_unreachable_is_down() {
    let fv = served_then_down();
    assert_eq!(down_nodes(&fv, "m", 1031), [("dev-a@node-1".into(), true)]);
}

#[test]
fn the_entry_carries_across_consecutive_down_pulls() {
    // The S4 outage spanned ~9 pulls; the entry must survive every one, sourced
    // from the previous down set once the previous slice no longer has the pool.
    let fv = served_then_down();
    for i in 2..12 {
        fv.ingest("dev-a", vec![view(1, U)], vec![], None, t(1000 + 30 * i));
    }
    assert_eq!(down_nodes(&fv, "m", 1331), [("dev-a@node-1".into(), true)]);
}

#[test]
fn a_reachable_view_without_the_pool_drops_it_as_no_longer_served() {
    // probe_unserved on a reachable probe: a deliberate removal reads 404.
    let fv = served_then_down();
    fv.ingest("dev-a", vec![view(1, R)], vec![], None, t(1060));
    assert!(down_nodes(&fv, "m", 1061).is_empty());
}

#[test]
fn an_absent_view_drops_it_as_removed() {
    let fv = served_then_down();
    fv.ingest("dev-a", vec![], vec![], None, t(1060));
    assert!(down_nodes(&fv, "m", 1061).is_empty());
}

#[test]
fn recovery_relists_the_pool_and_clears_the_entry() {
    let fv = served_then_down();
    fv.ingest("dev-a", vec![view(1, R)], vec![pool(1, "m")], None, t(1060));
    assert!(down_nodes(&fv, "m", 1061).is_empty());
    let slices = fv.read(t(1061));
    assert_eq!(slices[0].pools.len(), 1);
    assert_eq!(slices[0].pools[0].model_variant_id, "m");
}

#[test]
fn once_dropped_an_entry_is_not_rebuilt_by_a_later_down_pull() {
    // The stated residual (a torn or empty pull): the source is the previous
    // pull, and a "reachable, no pool" pull leaves nothing to carry.
    let fv = served_then_down();
    fv.ingest("dev-a", vec![view(1, R)], vec![], None, t(1060));
    fv.ingest("dev-a", vec![view(1, U)], vec![], None, t(1090));
    assert!(down_nodes(&fv, "m", 1091).is_empty());
}

#[test]
fn an_unreachable_view_whose_pool_is_still_listed_is_not_down() {
    let fv = FleetView::new(POLL);
    fv.ingest("dev-a", vec![view(1, R)], vec![pool(1, "m")], None, t(1000));
    fv.ingest("dev-a", vec![view(1, U)], vec![pool(1, "m")], None, t(1030));
    assert!(down_nodes(&fv, "m", 1031).is_empty());
}

#[test]
fn a_model_never_advertised_is_not_down() {
    let fv = FleetView::new(POLL);
    fv.ingest("dev-a", vec![view(1, U)], vec![], None, t(1000));
    assert!(down_nodes(&fv, "m", 1001).is_empty());
    let fv = served_then_down();
    assert!(down_nodes(&fv, "other", 1031).is_empty());
}

#[test]
fn the_down_model_is_never_in_the_routable_read() {
    let fv = served_then_down();
    let slices = fv.read(t(1031));
    assert_eq!(slices.len(), 1);
    assert!(slices[0].pools.is_empty());
}

#[test]
fn only_the_down_backend_is_named_when_one_of_two_goes_down() {
    let fv = FleetView::new(POLL);
    fv.ingest(
        "dev-a",
        vec![view(1, R), view(2, R)],
        vec![pool(1, "m"), pool(2, "m")],
        None,
        t(1000),
    );
    fv.ingest(
        "dev-a",
        vec![view(1, U), view(2, R)],
        vec![pool(2, "m")],
        None,
        t(1030),
    );
    assert_eq!(down_nodes(&fv, "m", 1031), [("dev-a@node-1".into(), true)]);
}

#[test]
fn another_peers_pull_leaves_this_peers_entry_alone() {
    let fv = served_then_down();
    fv.ingest("dev-b", vec![view(2, R)], vec![pool(2, "x")], None, t(1040));
    assert_eq!(down_nodes(&fv, "m", 1041), [("dev-a@node-1".into(), true)]);
}

#[test]
fn an_absent_peer_keeps_its_entry_and_reads_not_present() {
    let fv = served_then_down();
    fv.sync_presence(&HashMap::new());
    assert_eq!(down_nodes(&fv, "m", 1031), [("dev-a@node-1".into(), false)]);
}

#[test]
fn a_stale_slice_reads_not_present_exactly_as_the_routable_read_does() {
    let fv = served_then_down();
    // 2x the 30 s cadence is the window: 1030 + 60 is still fresh, +61 is not.
    assert_eq!(down_nodes(&fv, "m", 1090), [("dev-a@node-1".into(), true)]);
    assert_eq!(down_nodes(&fv, "m", 1091), [("dev-a@node-1".into(), false)]);
    assert!(!fv.read(t(1091))[0].present);
}

#[test]
fn the_entry_names_the_node_from_the_backend_view() {
    let fv = served_then_down();
    assert_eq!(fv.down_backends_for("m", t(1031))[0].node, node(1));
}

// --- down_backends_any (an Any alias's question) ----------------------------

/// `(device, model, backend, present)` per entry, sorted.
fn down_any(fv: &FleetView, now: i64) -> Vec<(String, String, u8, bool)> {
    let mut rows: Vec<_> = fv
        .down_backends_any(t(now))
        .into_iter()
        .map(|e| {
            let b = (1..=4).find(|b| super::bid(*b) == e.backend).unwrap();
            (e.device_uuid, e.model_variant_id, b, e.peer_present)
        })
        .collect();
    rows.sort();
    rows
}

#[test]
fn any_names_each_down_model_on_one_backend_with_its_own_variant() {
    let fv = FleetView::new(POLL);
    fv.ingest(
        "dev-a",
        vec![view(1, R)],
        vec![pool(1, "m"), pool(1, "n")],
        None,
        t(1000),
    );
    fv.ingest("dev-a", vec![view(1, U)], vec![], None, t(1030));
    assert_eq!(
        down_any(&fv, 1031),
        [
            ("dev-a".into(), "m".into(), 1, true),
            ("dev-a".into(), "n".into(), 1, true),
        ]
    );
}

#[test]
fn any_leaves_out_a_model_still_served() {
    let fv = FleetView::new(POLL);
    fv.ingest(
        "dev-a",
        vec![view(1, R), view(2, R)],
        vec![pool(1, "m"), pool(2, "x")],
        None,
        t(1000),
    );
    fv.ingest(
        "dev-a",
        vec![view(1, U), view(2, R)],
        vec![pool(2, "x")],
        None,
        t(1030),
    );
    assert_eq!(down_any(&fv, 1031), [("dev-a".into(), "m".into(), 1, true)]);
}

#[test]
fn any_spans_peers_and_reads_presence_per_peer() {
    let fv = served_then_down();
    fv.ingest("dev-b", vec![view(2, R)], vec![pool(2, "x")], None, t(1000));
    fv.ingest("dev-b", vec![view(2, U)], vec![], None, t(1030));
    fv.sync_presence(&HashMap::from([("dev-b".to_string(), None)]));
    assert_eq!(
        down_any(&fv, 1031),
        [
            ("dev-a".into(), "m".into(), 1, false),
            ("dev-b".into(), "x".into(), 2, true),
        ]
    );
}
