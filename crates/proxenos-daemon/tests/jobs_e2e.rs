// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! v1.0/8.2 daemon-socket e2e for the async-job surface (tags 92–95):
//! a wiremock oMLX bench drives a REAL `pool_calibrate` job end to end
//! through a real `proxd` — submit → job id → status poll → the
//! completed job's `result_payload` decoding with the sync response
//! codec — plus the failure door (a launch job failing `not_found`,
//! a wrong-grant capability failing `permission_denied` — jobs add no
//! authority), cross-session opacity, the malformed-request arms, and
//! the two-door equivalence (the sync tag-86 calibrate against the
//! same mock returns the identical sample).
//!
//! Hermetic: wiremock serves the bench surface over loopback TCP (the
//! daemon subprocess reaches it like any backend endpoint); the pool
//! row is seeded through a side `SqlitePoolRegistry` on the daemon's
//! live DB (the `pools_cli_e2e` pattern — pools are created only by
//! the probe write surface, which the harness drives by hand).

mod common;

use anyhow::{Result, anyhow};
use common::*;
use prost::Message;
use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_pools::codec::backend_config_to_proto;
use proxenos_pools::{
    Acceleration, BackendConfig, BackendInstanceId, BackendKind, BackendManagement, BatchBehavior,
    ConcurrencyProfile, CostVector, Modality, ModelFacts, PagingPolicy, PoolRegistry, ProbedPool,
    Residency, SovereigntyClass, SqlitePoolRegistry, TrustClassIsolation,
};
use proxenos_proto::ipc as proto;
use proxenos_types::NodeId;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;
use uuid::Uuid;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// The gen_tps the inline completed-results body reports — asserted at
/// the end of both doors.
const MOCK_GEN_TPS: f32 = 42.5;

/// Mount the minimal oMLX bench surface the `MlxAdapter` drives:
/// `POST /admin/api/bench/start` → a bench id, then
/// `GET /admin/api/bench/<id>/results` → a completed single-request
/// row (the fields the adapter actually reads; the committed full
/// fixtures live with the adapter's own tests in proxenos-backends).
async fn mount_bench_surface(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/admin/api/bench/start"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "bench_id": "bench-jobs-e2e" })),
        )
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/admin/api/bench/bench-jobs-e2e/results"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "completed",
            "results": [{ "test_type": "single", "gen_tps": 42.5 }],
            "error": null
        })))
        .mount(server)
        .await;
}

/// A keyless oMLX backend at `endpoint` (no credential — calibrate
/// must not enter the resolver path here; no model filter).
fn keyless_backend_config(endpoint: &str) -> proxenos_proto::pools::BackendConfigProto {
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
        credential: None,
        model_filter: vec![],
    })
}

/// Seed a probe-derived pool for `backend_id` via a side registry on
/// the daemon's live DB (the `pools_cli_e2e` pattern).
async fn seed_pool(state_dir: &Path, backend_id: &str) -> Result<String> {
    let side = open_side_pool(state_dir).await?;
    let audit = Arc::new(SqliteAuditLog::open(side.clone()).await?) as Arc<dyn AuditLog>;
    let reg = SqlitePoolRegistry::new(side.clone(), audit);
    let bid = BackendInstanceId::from_str(backend_id)?;
    let pool_id = reg
        .upsert_pool_from_probe(ProbedPool {
            backend_instance: bid,
            model_variant_id: "jobs-e2e-model".to_string(),
            serving_variant: None,
            model_facts: ModelFacts {
                total_params: Some(8_000_000_000),
                active_params: None,
                context_window: Some(8192),
                modality: vec![Modality::Text],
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
            residency: Residency::Resident,
            effective_throughput: None,
        })
        .await?;
    reg.record_backend_probe(&bid, true, None, None).await?;
    side.close().await;
    Ok(pool_id.0.to_string())
}

fn expect_error(body: proto::server_frame::Body) -> Result<proto::Error> {
    match body {
        proto::server_frame::Body::Error(e) => Ok(e),
        other => Err(anyhow!("expected Error frame, got {other:?}")),
    }
}

async fn submit_calibrate(
    d: &mut LiveDaemon,
    capability_id: &str,
    pool_id: &str,
) -> Result<proto::server_frame::Body> {
    let id = d.req_id();
    round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SubmitCalibratePool(proto::SubmitCalibratePoolRequest {
            request: Some(proto::CalibratePoolRequest {
                capability_id: capability_id.into(),
                pool_id: pool_id.into(),
            }),
        }),
    )
    .await
}

/// Poll `job_status` until the job leaves `running` (30s deadline).
async fn wait_job_terminal(d: &mut LiveDaemon, job_id: &str) -> Result<proto::JobProto> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::JobStatus(proto::JobStatusRequest {
                job_id: job_id.into(),
            }),
        )
        .await?;
        let job = expect_ok(body, |b| match b {
            proto::server_frame::Body::JobStatus(r) => r.job,
            _ => None,
        })?;
        if job.state != "running" {
            return Ok(job);
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "job {job_id} did not reach a terminal state"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn async_jobs_through_the_daemon_socket() -> Result<()> {
    let _serial = serial_guard().await;

    let server = MockServer::start().await;
    mount_bench_surface(&server).await;

    let mut d = LiveDaemon::spawn().await?;
    open_session(&mut d).await?;
    let caps = list_capabilities(&mut d, "session").await?;
    let pool_cap = find_cap(&caps, "pool_manage")?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;

    // A keyless oMLX backend pointing at the mock, plus a seeded pool.
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::RegisterBackend(proto::RegisterBackendRequest {
            capability_id: pool_cap.clone(),
            config: Some(keyless_backend_config(&format!("{}/v1", server.uri()))),
        }),
    )
    .await?;
    let backend_id = expect_ok(body, |b| match b {
        proto::server_frame::Body::RegisterBackend(r) => Some(r.backend_id),
        _ => None,
    })?;
    let pool_id = seed_pool(d.state_dir.path(), &backend_id).await?;

    // ---- 1. The async happy path: submit → poll → a completed job
    //         whose result decodes with the SYNC response codec. ----
    let job_id = expect_ok(
        submit_calibrate(&mut d, &pool_cap, &pool_id).await?,
        |b| match b {
            proto::server_frame::Body::SubmitCalibratePool(r) => Some(r.job_id),
            _ => None,
        },
    )?;
    let job = wait_job_terminal(&mut d, &job_id).await?;
    anyhow::ensure!(
        job.state == "completed",
        "calibrate job should complete: {job:?}"
    );
    anyhow::ensure!(job.kind == "pool_calibrate", "kind: {job:?}");
    anyhow::ensure!(!job.finished_at.is_empty(), "finished_at unset: {job:?}");
    let resp = proto::CalibratePoolResponse::decode(job.result_payload.as_slice())?;
    let sample = resp.sample.ok_or_else(|| anyhow!("no sample"))?;
    anyhow::ensure!(
        sample.tok_per_s == MOCK_GEN_TPS,
        "job-door sample: {sample:?}"
    );

    // ---- 2. job_list carries it, submission order. ----
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::JobList(proto::JobListRequest {}),
    )
    .await?;
    let jobs = expect_ok(body, |b| match b {
        proto::server_frame::Body::JobList(r) => Some(r.jobs),
        _ => None,
    })?;
    anyhow::ensure!(
        jobs.iter()
            .any(|j| j.id == job_id && j.state == "completed"),
        "job_list missing the completed job: {jobs:?}"
    );

    // ---- 3. The failure door: a launch job whose recipe id is not a
    //         UUID fails bad_request through job_status — the
    //         operation's own refusal arm, surfaced with the sync
    //         door's exact wire pair. (A ghost-UUID recipe would be
    //         environment-dependent here: recipe_launch fails fast on
    //         a missing sandbox backend BEFORE the recipe lookup, so
    //         on a host whose embedded guest image is the empty
    //         placeholder it answers `unavailable` — correct, but not
    //         deterministic across hosts. The non-UUID arm runs after
    //         the gate and before any backend involvement.) ----
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SubmitLaunchRecipe(proto::SubmitLaunchRecipeRequest {
            request: Some(proto::LaunchRecipeRequest {
                capability_id: recipe_cap.clone(),
                recipe_id: "not-a-uuid".to_string(),
                mounts: vec![],
            }),
        }),
    )
    .await?;
    let launch_job_id = expect_ok(body, |b| match b {
        proto::server_frame::Body::SubmitLaunchRecipe(r) => Some(r.job_id),
        _ => None,
    })?;
    let job = wait_job_terminal(&mut d, &launch_job_id).await?;
    anyhow::ensure!(job.state == "failed", "non-uuid-recipe launch: {job:?}");
    anyhow::ensure!(job.kind == "recipe_launch", "kind: {job:?}");
    anyhow::ensure!(
        job.error_code == "bad_request" && job.error_message == "recipe_id is not a UUID",
        "the job door must answer the sync door's exact wire pair: {job:?}"
    );
    anyhow::ensure!(job.result_payload.is_empty(), "failed job with payload");

    // ---- 4. Jobs add no authority: calibrate submitted with a
    //         WRONG-GRANT capability (RecipeManage) fails
    //         permission_denied at execution. ----
    let job_id_denied = expect_ok(
        submit_calibrate(&mut d, &recipe_cap, &pool_id).await?,
        |b| match b {
            proto::server_frame::Body::SubmitCalibratePool(r) => Some(r.job_id),
            _ => None,
        },
    )?;
    let job = wait_job_terminal(&mut d, &job_id_denied).await?;
    anyhow::ensure!(
        job.state == "failed" && job.error_code == "permission_denied",
        "wrong-grant calibrate job: {job:?}"
    );

    // ---- 5. Cross-session opacity: a second session cannot see the
    //         first session's job (not_found, like a ghost id). ----
    let socket_path = wait_for_discovery_file(
        &d.state_dir.path().join("socket-path"),
        Duration::from_secs(5),
    )
    .await?;
    let (mut second, mut rid) = open_attach_session(&socket_path).await?;
    second
        .send(&proto::ClientFrame {
            request_id: rid,
            body: Some(proto::client_frame::Body::JobStatus(
                proto::JobStatusRequest {
                    job_id: job_id.clone(),
                },
            )),
        })
        .await?;
    rid += 1;
    let _ = rid;
    let resp: proto::ServerFrame = second
        .recv()
        .await?
        .ok_or_else(|| anyhow!("eof on cross-session JobStatus"))?;
    let err = expect_error(resp.body.ok_or_else(|| anyhow!("empty frame"))?)?;
    anyhow::ensure!(
        err.code == "not_found",
        "another session's job must be opaque: {err:?}"
    );
    drop(second);

    // ---- 6. Malformed arms. ----
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SubmitCalibratePool(proto::SubmitCalibratePoolRequest {
            request: None,
        }),
    )
    .await?;
    let err = expect_error(body)?;
    anyhow::ensure!(err.code == "bad_request", "missing embedded req: {err:?}");
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::JobStatus(proto::JobStatusRequest {
            job_id: "not-a-uuid".into(),
        }),
    )
    .await?;
    let err = expect_error(body)?;
    anyhow::ensure!(err.code == "bad_request", "non-uuid job id: {err:?}");
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::JobStatus(proto::JobStatusRequest {
            job_id: Uuid::new_v4().to_string(),
        }),
    )
    .await?;
    let err = expect_error(body)?;
    anyhow::ensure!(err.code == "not_found", "ghost job id: {err:?}");

    // ---- 7. Two-door equivalence, live: the sync tag-86 calibrate
    //         against the same mock returns the identical sample. ----
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::CalibratePool(proto::CalibratePoolRequest {
            capability_id: pool_cap.clone(),
            pool_id: pool_id.clone(),
        }),
    )
    .await?;
    let resp = expect_ok(body, |b| match b {
        proto::server_frame::Body::CalibratePool(r) => Some(r),
        _ => None,
    })?;
    let sample = resp.sample.ok_or_else(|| anyhow!("no sync sample"))?;
    anyhow::ensure!(
        sample.tok_per_s == MOCK_GEN_TPS,
        "sync-door sample: {sample:?}"
    );

    Ok(())
}
