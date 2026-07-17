// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/phase-1 milestone 1.5 end-to-end test: drive the pool-registry
//! management RPCs through the IPC wire protocol against a real `proxd`.
//!
//! Asserts the `PoolManage` gate (allowed with it, denied with a wrong-grant
//! cap or an unknown cap), the daemon-stamped node identity (the request
//! carries no node), the register-time conflict / URL-validation behavior, the
//! explicit-bool class-override encoding, and that the existing
//! `backend.registered` audit kind fires. Reuses the live `common` harness for
//! the daemon spawn + IPC plumbing.

use crate::common::*;
use anyhow::{Result, anyhow};
use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_pools::codec::backend_config_to_proto;
use proxenos_pools::{
    BackendConfig, BackendKind, BackendManagement, BatchBehavior, ConcurrencyProfile, NodeId,
    PagingPolicy, SovereigntyClass, TrustClassIsolation,
};
use proxenos_proto::ipc as proto;
use proxenos_proto::pools as pools_proto;

/// A fixed credential id for the register round-trip (v1.0/phase-5: the field
/// is registry data only — nothing dereferences it until the 5.2 resolver).
const CREDENTIAL_ID: &str = "00000000-0000-4000-8000-00000000c0fe";

// The proto carries no node (the handler stamps kernel.node), so the `node`
// here is dropped by `backend_config_to_proto` — whatever we pass is irrelevant.
fn backend_config(endpoint: &str) -> pools_proto::BackendConfigProto {
    backend_config_to_proto(&BackendConfig {
        node: NodeId::local(),
        kind: BackendKind::Mlx,
        paging_policy: PagingPolicy::DemandPaged,
        endpoint_url: endpoint.to_string(),
        memory_ceiling_bytes: Some(96 << 30),
        concurrency_budget: 4,
        concurrency_profile: ConcurrencyProfile::SerializesWithQueue { depth: 8 },
        batch_behavior: BatchBehavior::Neutral,
        sovereignty_default: SovereigntyClass::Local,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        credential: Some(proxenos_types::CredentialId(
            uuid::Uuid::parse_str(CREDENTIAL_ID).unwrap(),
        )),
        model_filter: vec!["gpt-oss-".to_string()],
    })
}

async fn register_backend(
    d: &mut LiveDaemon,
    cap: &str,
    endpoint: &str,
) -> Result<proto::server_frame::Body> {
    let id = d.req_id();
    round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::RegisterBackend(proto::RegisterBackendRequest {
            capability_id: cap.into(),
            config: Some(backend_config(endpoint)),
        }),
    )
    .await
}

async fn set_class_override(
    d: &mut LiveDaemon,
    cap: &str,
    model: &str,
    clear: bool,
    class: i32,
) -> Result<proto::server_frame::Body> {
    let id = d.req_id();
    round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SetClassOverride(proto::SetClassOverrideRequest {
            capability_id: cap.into(),
            model_variant_id: model.into(),
            clear,
            class,
        }),
    )
    .await
}

async fn get_class_override(
    d: &mut LiveDaemon,
    cap: &str,
    model: &str,
) -> Result<proto::GetClassOverrideResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::GetClassOverride(proto::GetClassOverrideRequest {
            capability_id: cap.into(),
            model_variant_id: model.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::GetClassOverride(r) => Some(r),
        _ => None,
    })
}

/// All ten pool RPC frames carrying `cap` — for the gate-denial sweep. The
/// non-capability fields are dummies: the gate runs first, before any decode.
fn all_pool_frames(cap: &str) -> Vec<(&'static str, proto::client_frame::Body)> {
    use proto::client_frame::Body;
    let uuid = "00000000-0000-4000-8000-0000000000bb";
    vec![
        (
            "register_backend",
            Body::RegisterBackend(proto::RegisterBackendRequest {
                capability_id: cap.into(),
                config: Some(backend_config("http://127.0.0.1:8080/v1")),
            }),
        ),
        (
            "remove_backend",
            Body::RemoveBackend(proto::RemoveBackendRequest {
                capability_id: cap.into(),
                backend_id: uuid.into(),
            }),
        ),
        (
            "list_backends",
            Body::ListBackends(proto::ListBackendsRequest {
                capability_id: cap.into(),
            }),
        ),
        (
            "get_backend",
            Body::GetBackend(proto::GetBackendRequest {
                capability_id: cap.into(),
                backend_id: uuid.into(),
            }),
        ),
        (
            "list_pools",
            Body::ListPools(proto::ListPoolsRequest {
                capability_id: cap.into(),
                include_disabled: true,
            }),
        ),
        (
            "get_pool",
            Body::GetPool(proto::GetPoolRequest {
                capability_id: cap.into(),
                pool_id: uuid.into(),
            }),
        ),
        (
            "list_routable_pools",
            Body::ListRoutablePools(proto::ListRoutablePoolsRequest {
                capability_id: cap.into(),
                model_variant_id: String::new(),
                node: String::new(),
            }),
        ),
        (
            "set_pool_enablement",
            Body::SetPoolEnablement(proto::SetPoolEnablementRequest {
                capability_id: cap.into(),
                pool_id: uuid.into(),
                enabled: false,
            }),
        ),
        (
            "get_class_override",
            Body::GetClassOverride(proto::GetClassOverrideRequest {
                capability_id: cap.into(),
                model_variant_id: "m".into(),
            }),
        ),
        (
            "set_class_override",
            Body::SetClassOverride(proto::SetClassOverrideRequest {
                capability_id: cap.into(),
                model_variant_id: "m".into(),
                clear: false,
                class: 1,
            }),
        ),
    ]
}

#[tokio::test]
async fn pool_management_through_ipc() -> Result<()> {
    // Bound concurrent daemon spawns (shared `serial_guard`); the macOS
    // shared-proxd codesign is independently flock-guarded in `ensure_proxd_signed`.
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "pool_manage")?;

    // Register a backend. The request carries NO node — the handler stamps the
    // daemon's pinned identity.
    let backend_id = match register_backend(&mut d, &cap, "http://127.0.0.1:8080/v1").await? {
        proto::server_frame::Body::RegisterBackend(r) => r.backend_id,
        other => return Err(anyhow!("register_backend: {other:?}")),
    };

    // get_backend reads the stored backend (whose node the handler stamped).
    let backend = {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::GetBackend(proto::GetBackendRequest {
                capability_id: cap.clone(),
                backend_id: backend_id.clone(),
            }),
        )
        .await?;
        expect_ok(body, |b| match b {
            proto::server_frame::Body::GetBackend(r) => r.backend,
            _ => None,
        })?
    };
    // The request carried no node; the handler stamps the daemon's pinned node
    // (whatever the daemon resolved at startup and wrote to its pin file).
    let pinned = std::fs::read_to_string(d.state_dir.path().join("node-name"))?
        .trim()
        .to_string();
    anyhow::ensure!(!pinned.is_empty(), "daemon should have pinned a node");
    anyhow::ensure!(
        backend.node == pinned,
        "handler should stamp the daemon's pinned node `{pinned}`, got `{}`",
        backend.node
    );
    anyhow::ensure!(backend.endpoint_url == "http://127.0.0.1:8080/v1");
    // The v1.0/phase-5 fields round-trip the register -> store -> get path.
    anyhow::ensure!(
        backend.credential == CREDENTIAL_ID,
        "credential should round-trip, got `{}`",
        backend.credential
    );
    anyhow::ensure!(backend.model_filter == ["gpt-oss-"]);

    // list_backends returns it.
    let listed = {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::ListBackends(proto::ListBackendsRequest {
                capability_id: cap.clone(),
            }),
        )
        .await?;
        expect_ok(body, |b| match b {
            proto::server_frame::Body::ListBackends(r) => Some(r),
            _ => None,
        })?
    };
    anyhow::ensure!(listed.backends.len() == 1 && listed.backends[0].id == backend_id);

    // Duplicate (node, endpoint_url) -> bad_request naming the conflict.
    match register_backend(&mut d, &cap, "http://127.0.0.1:8080/v1").await? {
        proto::server_frame::Body::Error(e) => {
            anyhow::ensure!(
                e.code == "bad_request",
                "duplicate: {} {}",
                e.code,
                e.message
            );
            anyhow::ensure!(
                e.message.contains("endpoint"),
                "conflict msg: {}",
                e.message
            );
        }
        other => return Err(anyhow!("duplicate register should error: {other:?}")),
    }

    // Malformed endpoint URL -> bad_request.
    match register_backend(&mut d, &cap, "not a url").await? {
        proto::server_frame::Body::Error(e) => anyhow::ensure!(e.code == "bad_request"),
        other => return Err(anyhow!("malformed url should error: {other:?}")),
    }

    // ADR 0012 addendum: a non-loopback endpoint on a local backend (the
    // helper's config is kind mlx / sovereignty Local) -> bad_request naming
    // the rule. The hatch-admits twin is its own daemon spawn below.
    match register_backend(&mut d, &cap, "http://192.168.1.107:8000/v1").await? {
        proto::server_frame::Body::Error(e) => {
            anyhow::ensure!(
                e.code == "bad_request",
                "loopback guard: {} {}",
                e.code,
                e.message
            );
            anyhow::ensure!(e.message.contains("loopback"), "guard msg: {}", e.message);
        }
        other => {
            return Err(anyhow!(
                "non-loopback local register should error: {other:?}"
            ));
        }
    }

    // list_pools / list_routable_pools are empty (no probe ran) but authorized.
    for body in [
        {
            let id = d.req_id();
            round_trip(
                &mut d.conn,
                id,
                proto::client_frame::Body::ListPools(proto::ListPoolsRequest {
                    capability_id: cap.clone(),
                    include_disabled: true,
                }),
            )
            .await?
        },
        {
            let id = d.req_id();
            round_trip(
                &mut d.conn,
                id,
                proto::client_frame::Body::ListRoutablePools(proto::ListRoutablePoolsRequest {
                    capability_id: cap.clone(),
                    model_variant_id: String::new(),
                    node: String::new(),
                }),
            )
            .await?
        },
    ] {
        let empty = match body {
            proto::server_frame::Body::ListPools(r) => r.pools.is_empty(),
            proto::server_frame::Body::ListRoutablePools(r) => r.pools.is_empty(),
            other => return Err(anyhow!("list pools: {other:?}")),
        };
        anyhow::ensure!(empty, "no pools exist without a probe");
    }

    // get_pool / set_pool_enablement on a non-existent pool -> not_found (the
    // dispatch + error-map path for the two pool-id RPCs).
    let missing = "00000000-0000-4000-8000-0000000000aa";
    {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::SetPoolEnablement(proto::SetPoolEnablementRequest {
                capability_id: cap.clone(),
                pool_id: missing.into(),
                enabled: false,
            }),
        )
        .await?;
        match body {
            proto::server_frame::Body::Error(e) => anyhow::ensure!(e.code == "not_found"),
            other => return Err(anyhow!("set_pool_enablement(missing): {other:?}")),
        }
    }

    // Class override: set -> get(present) -> clear -> get(absent); explicit-bool.
    let large = pools_proto::CapabilityClassProto::CapabilityClassLarge as i32;
    expect_ok(
        set_class_override(&mut d, &cap, "gpt-oss-120b", false, large).await?,
        |b| match b {
            proto::server_frame::Body::SetClassOverride(_) => Some(()),
            _ => None,
        },
    )?;
    let got = get_class_override(&mut d, &cap, "gpt-oss-120b").await?;
    anyhow::ensure!(
        got.present && got.class == large,
        "override should be present+large"
    );
    // clear=true with a non-UNSPECIFIED class is rejected (the bool invariant).
    match set_class_override(&mut d, &cap, "gpt-oss-120b", true, large).await? {
        proto::server_frame::Body::Error(e) => anyhow::ensure!(e.code == "bad_request"),
        other => return Err(anyhow!("clear+class should be rejected: {other:?}")),
    }
    // A proper clear (class=UNSPECIFIED) deletes it.
    expect_ok(
        set_class_override(&mut d, &cap, "gpt-oss-120b", true, 0).await?,
        |b| match b {
            proto::server_frame::Body::SetClassOverride(_) => Some(()),
            _ => None,
        },
    )?;
    anyhow::ensure!(
        !get_class_override(&mut d, &cap, "gpt-oss-120b")
            .await?
            .present,
        "override should be cleared"
    );

    // remove_backend.
    {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::RemoveBackend(proto::RemoveBackendRequest {
                capability_id: cap.clone(),
                backend_id: backend_id.clone(),
            }),
        )
        .await?;
        expect_ok(body, |b| match b {
            proto::server_frame::Body::RemoveBackend(_) => Some(()),
            _ => None,
        })?;
    }

    // The existing backend.registered audit kind fired (session-attributed).
    let (_store, audit) = d.shutdown_and_open_audit().await?;
    let events = audit
        .query(AuditQuery {
            event_kind: Some("backend.registered".into()),
            ..Default::default()
        })
        .await?;
    anyhow::ensure!(!events.is_empty(), "backend.registered should have fired");
    Ok(())
}

#[tokio::test]
async fn pool_rpcs_require_pool_manage() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    let _open = open_session(&mut d).await?;
    let caps = list_capabilities(&mut d, "session").await?;

    // Every one of the ten RPCs gates on PoolManage: a valid-but-wrong-grant
    // capability (sandbox_lifecycle) is permission_denied on each. The gate runs
    // before any decode/registry work, so the other request fields are
    // irrelevant — this catches a future edit that drops a gate from any handler.
    let wrong = find_cap(&caps, "sandbox_lifecycle")?;
    for (name, body) in all_pool_frames(&wrong) {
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

    // An unknown capability id is not_found (opacity).
    match register_backend(
        &mut d,
        "00000000-0000-4000-8000-0000000000ff",
        "http://127.0.0.1:8080/v1",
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

/// ADR 0012 (registration-enforcement addendum), the hatch arm: with
/// `PROXENOS_ALLOW_NONLOCAL_BACKENDS` set on the daemon, a non-loopback local
/// backend registers (bring-up flows) — the refusal arm lives inside
/// `pool_management_through_ipc`. Its own spawn because the hatch is read once
/// per daemon process.
#[tokio::test]
async fn loopback_guard_hatch_admits_nonlocal_backend() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn_with_env(&[("PROXENOS_ALLOW_NONLOCAL_BACKENDS", "1")]).await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "pool_manage")?;
    match register_backend(&mut d, &cap, "http://192.168.7.7:8000/v1").await? {
        proto::server_frame::Body::RegisterBackend(r) => {
            anyhow::ensure!(!r.backend_id.is_empty(), "hatch register returned no id");
        }
        other => return Err(anyhow!("hatch should admit the register: {other:?}")),
    }
    Ok(())
}
