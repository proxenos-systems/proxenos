// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/4.3: the DIALING seat's side of the agent sink. Kept apart from
//! `tests.rs`, which is phase 3's local-door suite and whose behaviour this
//! milestone must not change (P4-31) — the only edit there is the one struct
//! field the compiler requires.

use super::*;
use proxenos_audit::SqliteAuditLog;
use proxenos_capabilities::CapabilityEngineImpl;
use proxenos_mesh_cert::{AuthorizedSet, CertPayload, MeshRoot, VerifierPolicy};
use proxenos_store::Store;
use std::sync::RwLock;
use tempfile::TempDir;

const FORWARD_TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";

/// A broker with the two availability inputs set INDEPENDENTLY. The grant
/// plane is a real one over an empty membership because the type demands it —
/// `available` and `open_forward` never read it, which these tests rely on:
/// nothing here is a posture or a grant question.
async fn broker(upstream: bool, mesh_configured: bool) -> (TempDir, AgentBroker) {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let pool = store.pool().clone();
    let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
    let root = MeshRoot::generate();
    let now = now_unix();
    let endpoint = [1u8; 32];
    let cert = root
        .mint(CertPayload {
            endpoint_id: endpoint.to_vec(),
            device_uuid: SEAT.to_owned(),
            chain_depth: 1,
            not_before_unix: now - 60,
            not_after_unix: now + 3600,
            ..Default::default()
        })
        .unwrap();
    let membership = AuthorizedSet::from_snapshot(
        &root.sign_snapshot(1, &[cert], &[]).unwrap(),
        &root.root_public_sec1(),
        now,
        VerifierPolicy::AllowDevSoftware,
    )
    .unwrap();
    let plane = Arc::new(GrantPlane::new(
        Arc::new(proxenos_kernel::SqliteGrantLedger::new(pool.clone())),
        Arc::new(RwLock::new(membership)),
        endpoint,
        None,
        proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
        EnforcePosture::Off,
    ));
    let broker = AgentBroker {
        capabilities: Arc::new(CapabilityEngineImpl::new(pool, audit.clone())),
        shutdown: CancellationToken::new(),
        upstream: upstream.then(|| dir.path().join("upstream.sock")),
        mesh_configured,
        plane,
        audit,
        pins: Arc::new(proxenos_kernel::ssh::SshPinStore::new(dir.path())),
    };
    (dir, broker)
}

/// P4-33 / P4-31, the whole 2x2: a LOCAL mount's answer is the local upstream
/// and NOTHING else — an upstream-less seat still refuses a local create even
/// with a mesh — while a FORWARDING mount's answer is the mesh and nothing
/// else, because the keys it reaches are the target seat's.
#[tokio::test]
async fn availability_answers_per_plane_and_never_crosses() {
    for (upstream, mesh) in [(false, false), (false, true), (true, false), (true, true)] {
        let (_dir, broker) = broker(upstream, mesh).await;
        assert_eq!(
            broker.available(None),
            upstream,
            "local mount, upstream={upstream} mesh={mesh}"
        );
        assert_eq!(
            broker.available(Some(FORWARD_TARGET)),
            mesh,
            "forwarding mount, upstream={upstream} mesh={mesh}"
        );
    }
}

/// The target is not consulted beyond its presence: `available` is a
/// configuration question, and per-target authority is the capability check's
/// job at the door. A seat-shaped answer here would be a second, unaudited
/// place for forwarding policy to live.
#[tokio::test]
async fn availability_does_not_judge_which_seat() {
    let (_dir, broker) = broker(false, true).await;
    for target in [
        FORWARD_TARGET,
        "0b1c2d3e-4f5a-4b6c-8d7e-9f0a1b2c3d4e",
        "not-even-a-uuid",
    ] {
        assert!(broker.available(Some(target)), "{target}");
    }
}

/// S4a's forwarding door is the honest stub: it accepts nothing. A sandbox
/// that reaches it has its connections refused rather than served locally —
/// the one outcome that can never leak the dialing seat's own upstream to a
/// sandbox that asked for another seat's keys.
#[tokio::test]
async fn the_forward_door_stub_serves_nothing() {
    let (_dir, broker) = broker(true, true).await;
    let handle = broker.open_forward(
        AgentScope {
            sandbox: SandboxId(uuid::Uuid::new_v4()),
            session: proxenos_types::SessionId(uuid::Uuid::new_v4()),
            capability: proxenos_types::CapabilityId(uuid::Uuid::new_v4()),
        },
        AgentForwardScope {
            target_device_uuid: FORWARD_TARGET.into(),
            capability: proxenos_types::CapabilityId(uuid::Uuid::new_v4()),
            recipe_content_hash: String::new(),
        },
    );
    let (client, sandbox_side) = tokio::io::duplex(64);
    assert!(
        !handle.push(Box::new(sandbox_side)),
        "the stub door must refuse every connection until S4b lands the real one"
    );
    drop(client);
}
