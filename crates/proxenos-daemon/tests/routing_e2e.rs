// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! v1.0/phase-6 milestone 6.3 end-to-end test: drive the routing RPCs
//! (`route_dry_run` + the route-alias CRUD) through the IPC wire protocol
//! against a real `proxd`.
//!
//! Asserts: the seeded `proxenos/{small,mid,large,frontier}` aliases resolve;
//! a backend-less daemon dry-run yields `no_eligible` (the resolution + the
//! in-force preset are reported) and an unknown target yields `unresolved`;
//! the `route_dry_run` preset override actually overrides (two presets, two
//! recorded outcomes); the alias CRUD round-trips (set custom → get → list →
//! remove → gone, idempotent re-remove); the `PoolManage` gate denies all five
//! new tags with a wrong-grant cap (the 1.6 denial-sweep pattern); and that
//! `route.decided` / `route.alias_set` / `route.alias_removed` fire with the
//! expected payloads. The rich Decided-chain wire encoding is pinned by
//! `proxenos-routing`'s codec unit tests (a backend-less daemon has no routable
//! pools to score); the live-chain e2e arrives with phase-7's traffic.

mod common;

use anyhow::{Result, anyhow};
use common::*;
use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::routing as routing_proto;

use prost::Message;

fn preset_i32(p: routing_proto::PolicyPresetProto) -> i32 {
    p as i32
}

/// All six new routing/calibrate RPC frames carrying `cap` — for the gate-denial
/// sweep. Field values are dummies: the gate runs before any decode/registry
/// work.
fn all_route_frames(cap: &str) -> Vec<(&'static str, proto::client_frame::Body)> {
    use proto::client_frame::Body;
    vec![
        (
            "route_dry_run",
            Body::RouteDryRun(proto::RouteDryRunRequest {
                capability_id: cap.into(),
                target: "proxenos/small".into(),
                allow_hosted: false,
                min_context: 0,
                required_modality: 0,
                policy_override: 0,
            }),
        ),
        (
            "calibrate_pool",
            Body::CalibratePool(proto::CalibratePoolRequest {
                capability_id: cap.into(),
                pool_id: "00000000-0000-0000-0000-000000000000".into(),
            }),
        ),
        (
            "set_route_alias",
            Body::SetRouteAlias(proto::SetRouteAliasRequest {
                capability_id: cap.into(),
                alias: Some(routing_proto::RouteAliasProto {
                    name: "x".into(),
                    target_kind: "class".into(),
                    target_value: "small".into(),
                    policy: 0,
                    allow_hosted: false,
                }),
            }),
        ),
        (
            "remove_route_alias",
            Body::RemoveRouteAlias(proto::RemoveRouteAliasRequest {
                capability_id: cap.into(),
                name: "x".into(),
            }),
        ),
        (
            "list_route_aliases",
            Body::ListRouteAliases(proto::ListRouteAliasesRequest {
                capability_id: cap.into(),
            }),
        ),
        (
            "get_route_alias",
            Body::GetRouteAlias(proto::GetRouteAliasRequest {
                capability_id: cap.into(),
                name: "x".into(),
            }),
        ),
    ]
}

async fn dry_run(
    d: &mut LiveDaemon,
    cap: &str,
    target: &str,
    policy_override: i32,
) -> Result<proto::RouteDryRunResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::RouteDryRun(proto::RouteDryRunRequest {
            capability_id: cap.into(),
            target: target.into(),
            allow_hosted: false,
            min_context: 0,
            required_modality: 0,
            policy_override,
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::RouteDryRun(r) => Some(r),
        _ => None,
    })
}

async fn set_alias(
    d: &mut LiveDaemon,
    cap: &str,
    alias: routing_proto::RouteAliasProto,
) -> Result<proto::server_frame::Body> {
    let id = d.req_id();
    round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SetRouteAlias(proto::SetRouteAliasRequest {
            capability_id: cap.into(),
            alias: Some(alias),
        }),
    )
    .await
}

async fn get_alias(
    d: &mut LiveDaemon,
    cap: &str,
    name: &str,
) -> Result<proto::GetRouteAliasResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::GetRouteAlias(proto::GetRouteAliasRequest {
            capability_id: cap.into(),
            name: name.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::GetRouteAlias(r) => Some(r),
        _ => None,
    })
}

async fn list_aliases(d: &mut LiveDaemon, cap: &str) -> Result<proto::ListRouteAliasesResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::ListRouteAliases(proto::ListRouteAliasesRequest {
            capability_id: cap.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::ListRouteAliases(r) => Some(r),
        _ => None,
    })
}

async fn remove_alias(d: &mut LiveDaemon, cap: &str, name: &str) -> Result<bool> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::RemoveRouteAlias(proto::RemoveRouteAliasRequest {
            capability_id: cap.into(),
            name: name.into(),
        }),
    )
    .await?;
    let r = expect_ok(body, |b| match b {
        proto::server_frame::Body::RemoveRouteAlias(r) => Some(r),
        _ => None,
    })?;
    Ok(r.existed)
}

#[tokio::test]
async fn routing_through_ipc() -> Result<()> {
    // Bound concurrent daemon spawns (shared `serial_guard`); the macOS
    // shared-proxd codesign is independently flock-guarded in `ensure_proxd_signed`.
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "pool_manage")?;

    // --- dry-run a seeded alias: resolves, but no routable pools => no_eligible.
    let resp = dry_run(&mut d, &cap, "proxenos/small", 0).await?;
    match resp.outcome {
        Some(proto::route_dry_run_response::Outcome::NoEligible(n)) => {
            let res = n.resolution.ok_or_else(|| anyhow!("missing resolution"))?;
            anyhow::ensure!(res.kind == "alias", "kind: {}", res.kind);
            anyhow::ensure!(res.value == "proxenos/small", "value: {}", res.value);
            // No --policy, seeded alias has no policy => the daemon default
            // (PreferLocal, the unset PROXENOS_ROUTE_POLICY).
            anyhow::ensure!(
                n.preset == preset_i32(routing_proto::PolicyPresetProto::PolicyPresetPreferLocal),
                "preset: {}",
                n.preset
            );
            anyhow::ensure!(n.near_misses.is_empty(), "no pools => no near-misses");
        }
        other => return Err(anyhow!("expected no_eligible, got {other:?}")),
    }

    // --- the preset override actually overrides (two presets => two presets in
    //     the report). The seeded alias carries no policy, so the request
    //     override is what `decide()` resolves.
    let cheap = dry_run(
        &mut d,
        &cap,
        "proxenos/small",
        preset_i32(routing_proto::PolicyPresetProto::PolicyPresetPreferCheapest),
    )
    .await?;
    match cheap.outcome {
        Some(proto::route_dry_run_response::Outcome::NoEligible(n)) => anyhow::ensure!(
            n.preset == preset_i32(routing_proto::PolicyPresetProto::PolicyPresetPreferCheapest),
            "override not applied: {}",
            n.preset
        ),
        other => return Err(anyhow!("expected no_eligible, got {other:?}")),
    }
    let fast = dry_run(
        &mut d,
        &cap,
        "proxenos/small",
        preset_i32(routing_proto::PolicyPresetProto::PolicyPresetPreferFastest),
    )
    .await?;
    match fast.outcome {
        Some(proto::route_dry_run_response::Outcome::NoEligible(n)) => anyhow::ensure!(
            n.preset == preset_i32(routing_proto::PolicyPresetProto::PolicyPresetPreferFastest),
            "override not applied: {}",
            n.preset
        ),
        other => return Err(anyhow!("expected no_eligible, got {other:?}")),
    }

    // --- an unknown target is unresolved (neither alias nor known model).
    let unknown = dry_run(&mut d, &cap, "definitely-not-a-model", 0).await?;
    match unknown.outcome {
        Some(proto::route_dry_run_response::Outcome::Unresolved(u)) => {
            anyhow::ensure!(u.target == "definitely-not-a-model", "target: {}", u.target);
        }
        other => return Err(anyhow!("expected unresolved, got {other:?}")),
    }

    // --- alias CRUD round-trip. Set a custom model-target alias.
    let custom = routing_proto::RouteAliasProto {
        name: "test/fast".into(),
        target_kind: "model".into(),
        target_value: "qwen3-32b".into(),
        policy: preset_i32(routing_proto::PolicyPresetProto::PolicyPresetPreferFastest),
        allow_hosted: true,
    };
    let set_body = set_alias(&mut d, &cap, custom.clone()).await?;
    expect_ok(set_body, |b| match b {
        proto::server_frame::Body::SetRouteAlias(_) => Some(()),
        _ => None,
    })?;

    // get => present, byte-identical to what we set.
    let got = get_alias(&mut d, &cap, "test/fast").await?;
    anyhow::ensure!(got.present, "set alias not present on get");
    anyhow::ensure!(
        got.alias == Some(custom.clone()),
        "alias mismatch: {:?}",
        got.alias
    );

    // list => the four seeded class aliases + our custom one.
    let listed = list_aliases(&mut d, &cap).await?;
    let names: Vec<&str> = listed.aliases.iter().map(|a| a.name.as_str()).collect();
    for seeded in [
        "proxenos/small",
        "proxenos/mid",
        "proxenos/large",
        "proxenos/frontier",
        "test/fast",
    ] {
        anyhow::ensure!(
            names.contains(&seeded),
            "missing alias {seeded} in {names:?}"
        );
    }

    // remove => existed; re-get => gone; re-remove => idempotent (existed=false).
    anyhow::ensure!(
        remove_alias(&mut d, &cap, "test/fast").await?,
        "remove existed=false"
    );
    let gone = get_alias(&mut d, &cap, "test/fast").await?;
    anyhow::ensure!(!gone.present, "alias still present after remove");
    anyhow::ensure!(
        !remove_alias(&mut d, &cap, "test/fast").await?,
        "idempotent re-remove should report existed=false"
    );

    // --- calibrate_pool (v1.0/6.4): the same PoolManage cap passes the gate, so
    //     an unknown pool reaches the handler and answers not_found — proving the
    //     gate admits a valid cap (the wrong-grant sweep proves it denies others)
    //     and the handler resolves pool-before-backend. Done while the daemon is
    //     still up (before the shutdown-to-read-audit below). The happy path (a
    //     real bench) is covered by the backends wiremock + live tests; this e2e
    //     has no live oMLX backend to produce a pool.
    let id = d.req_id();
    match round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::CalibratePool(proto::CalibratePoolRequest {
            capability_id: cap.clone(),
            pool_id: "00000000-0000-4000-8000-0000000000aa".into(),
        }),
    )
    .await?
    {
        proto::server_frame::Body::Error(e) => anyhow::ensure!(
            e.code == "not_found",
            "calibrate unknown pool: expected not_found, got {} {}",
            e.code,
            e.message
        ),
        other => {
            return Err(anyhow!(
                "calibrate unknown pool should be not_found: {other:?}"
            ));
        }
    }

    // --- audit: route.decided per dry-run + the alias mutations.
    let (_store, audit) = d.shutdown_and_open_audit().await?;

    let decided = audit
        .query(AuditQuery {
            event_kind: Some("route.decided".into()),
            limit: Some(1000),
            ..Default::default()
        })
        .await?;
    anyhow::ensure!(
        decided.len() == 4,
        "expected 4 route.decided, got {}",
        decided.len()
    );
    let payloads: Vec<audit_proto::RouteDecidedPayload> = decided
        .iter()
        .map(|e| audit_proto::RouteDecidedPayload::decode(e.payload.as_slice()).unwrap())
        .collect();
    anyhow::ensure!(
        payloads
            .iter()
            .any(|p| p.preset == "prefer_cheapest" && p.outcome == "no_eligible"),
        "no cheapest-override route.decided: {payloads:?}"
    );
    anyhow::ensure!(
        payloads
            .iter()
            .any(|p| p.preset == "prefer_fastest" && p.outcome == "no_eligible"),
        "no fastest-override route.decided"
    );
    anyhow::ensure!(
        payloads
            .iter()
            .any(|p| p.outcome == "unresolved" && p.target == "definitely-not-a-model"),
        "no unresolved route.decided"
    );
    // Every decision records the installed scorer (append-only set).
    anyhow::ensure!(
        payloads.iter().all(|p| p.scorer == "default_v1"),
        "unexpected scorer discriminant: {payloads:?}"
    );

    let set_events = audit
        .query(AuditQuery {
            event_kind: Some("route.alias_set".into()),
            limit: Some(100),
            ..Default::default()
        })
        .await?;
    anyhow::ensure!(set_events.len() == 1, "expected 1 route.alias_set");
    let set_payload =
        audit_proto::RouteAliasSetPayload::decode(set_events[0].payload.as_slice()).unwrap();
    anyhow::ensure!(
        set_payload.name == "test/fast",
        "set name: {}",
        set_payload.name
    );
    anyhow::ensure!(set_payload.target_kind == "model", "target_kind");
    anyhow::ensure!(set_payload.target_value == "qwen3-32b", "target_value");
    anyhow::ensure!(
        set_payload.policy == "prefer_fastest",
        "policy: {}",
        set_payload.policy
    );
    anyhow::ensure!(set_payload.allow_hosted, "allow_hosted");

    let removed_events = audit
        .query(AuditQuery {
            event_kind: Some("route.alias_removed".into()),
            limit: Some(100),
            ..Default::default()
        })
        .await?;
    // One actual removal (the idempotent re-remove found no row -> no event).
    anyhow::ensure!(
        removed_events.len() == 1,
        "expected 1 route.alias_removed, got {}",
        removed_events.len()
    );
    let removed_payload =
        audit_proto::RouteAliasRemovedPayload::decode(removed_events[0].payload.as_slice())
            .unwrap();
    anyhow::ensure!(removed_payload.name == "test/fast", "removed name");

    Ok(())
}

#[tokio::test]
async fn route_rpcs_require_pool_manage() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    let _open = open_session(&mut d).await?;
    let caps = list_capabilities(&mut d, "session").await?;

    // Every routing RPC gates on PoolManage: a valid-but-wrong-grant cap
    // (sandbox_lifecycle) is permission_denied on each. The gate runs before
    // any decode/registry work, so the other request fields are irrelevant —
    // this catches a future edit that drops a gate from any handler.
    let wrong = find_cap(&caps, "sandbox_lifecycle")?;
    for (name, body) in all_route_frames(&wrong) {
        let id = d.req_id();
        match round_trip(&mut d.conn, id, body).await? {
            proto::server_frame::Body::Error(e) => anyhow::ensure!(
                e.code == "permission_denied",
                "{name}: expected permission_denied, got {} {}",
                e.code,
                e.message
            ),
            other => {
                return Err(anyhow!(
                    "{name} with a wrong-grant cap should be permission_denied: {other:?}"
                ));
            }
        }
    }

    // An unknown capability id is not_found (opacity), checked on one RPC.
    let id = d.req_id();
    match round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::ListRouteAliases(proto::ListRouteAliasesRequest {
            capability_id: "00000000-0000-4000-8000-0000000000ff".into(),
        }),
    )
    .await?
    {
        proto::server_frame::Body::Error(e) => {
            anyhow::ensure!(e.code == "not_found", "got {} {}", e.code, e.message);
        }
        other => return Err(anyhow!("unknown cap should be not_found: {other:?}")),
    }

    Ok(())
}
