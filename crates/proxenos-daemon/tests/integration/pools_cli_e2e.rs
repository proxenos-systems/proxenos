// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/phase-1 milestone 1.6 end-to-end test: drive the `proxenos-test-client`
//! `backend`/`pool` subcommands as a real subprocess against a live `proxd`.
//!
//! Where `pools_e2e.rs` exercises the ten RPCs at the IPC frame level, this
//! suite exercises the operator-facing CLI on top of them: argument parsing,
//! the `ValueEnum` vocabulary, the session-cap auto-discovery (each invocation
//! is its own session, so the gated commands look up their own `pool_manage`
//! cap), and the JSON rendering. The CLI binary is located as a sibling of
//! `proxd`; under a narrow `-p proxenos-daemon` run it may be unbuilt, so the
//! test self-skips (CI runs `--workspace`, where it is present).
//!
//! Pool-row coverage needs a pool, which only the (phase-2) probe creates. We
//! seed one through a side `SqlitePoolRegistry` on the daemon's live DB — the
//! audit append reads the chain tip inside `BEGIN IMMEDIATE`, so the
//! cross-process write chains correctly behind WAL. If that seeding ever fails
//! (lock contention), the test records the deferral and still covers backend +
//! class-override + the authorized-but-empty pool list.

use crate::common::*;
use anyhow::Result;
use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_pools::{
    Acceleration, BackendInstanceId, CostVector, Modality, ModelFacts, PoolId, PoolRegistry,
    ProbedPool, Residency, SqlitePoolRegistry,
};
use serde_json::Value;
use std::path::Path;
use std::process::Output;
use std::str::FromStr;
use std::sync::Arc;

/// Run the CLI against the live daemon's state dir (it discovers the socket from
/// `<state_dir>/socket-path`), returning the raw process output.
fn run_cli(state_dir: &Path, args: &[&str]) -> Output {
    let bin = locate_test_client_bin().expect("test-client bin located by the caller");
    std::process::Command::new(&bin)
        .arg("--state-dir")
        .arg(state_dir)
        .args(args)
        .output()
        .expect("spawn proxenos-test-client")
}

/// Assert the command succeeded and parse its stdout JSON.
fn cli_ok(out: &Output) -> Value {
    assert!(
        out.status.success(),
        "expected success; stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("parse CLI stdout as JSON")
}

/// Assert the command failed and return its stderr (the daemon error message
/// or the client-side validation error).
fn cli_err(out: &Output) -> String {
    assert!(
        !out.status.success(),
        "expected failure; stdout={}",
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn contains_id(list: &Value, id: &str) -> bool {
    list.as_array()
        .expect("list response is a JSON array")
        .iter()
        .any(|e| e["id"] == id)
}

/// A minimal probe for `backend`, exactly what the phase-2 probe will upsert.
fn sample_probe(backend: BackendInstanceId) -> ProbedPool {
    ProbedPool {
        backend_instance: backend,
        model_variant_id: "seed-model".to_string(),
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
    }
}

/// Seed a probe-derived, routable pool for `backend_id` via a side registry on
/// the daemon's live DB (the phase-2 probe's job, driven from the harness). Sets
/// the backend Reachable so the pool is routable. Returns the new `PoolId`.
async fn seed_routable_pool(state_dir: &Path, backend_id: &str) -> Result<PoolId> {
    let side = open_side_pool(state_dir).await?;
    let audit = Arc::new(SqliteAuditLog::open(side.clone()).await?) as Arc<dyn AuditLog>;
    let reg = SqlitePoolRegistry::new(side.clone(), audit);
    let bid = BackendInstanceId::from_str(backend_id)?;
    let pool_id = reg.upsert_pool_from_probe(sample_probe(bid)).await?;
    reg.record_backend_probe(&bid, true, None, None).await?;
    Ok(pool_id)
}

#[tokio::test]
async fn pool_management_through_cli() -> Result<()> {
    let _serial = serial_guard().await;
    if locate_test_client_bin().is_none() {
        eprintln!(
            "skipping pool_management_through_cli: proxenos-test-client binary not found \
             (run via `cargo test --workspace`)"
        );
        return Ok(());
    }
    // The harness owns the daemon subprocess (dropping it SIGKILLs and reaps proxd); we drive
    // everything through the CLI subprocess + a side DB pool, so `conn` is unused.
    let d = LiveDaemon::spawn().await?;
    let state_dir = d.state_dir.path().to_path_buf();
    let pinned = std::fs::read_to_string(state_dir.join("node-name"))?
        .trim()
        .to_string();

    // --- backend register: the daemon stamps its pinned node (no --node flag);
    //     the output is the full descriptor via a follow-up get.
    let reg = cli_ok(&run_cli(
        &state_dir,
        &[
            "backend",
            "register",
            "--kind",
            "mlx",
            "--paging-policy",
            "demand-paged",
            "--endpoint",
            "http://127.0.0.1:9001/v1",
            "--concurrency-budget",
            "4",
            "--concurrency-profile",
            "serializes-strict",
        ],
    ));
    let backend_id = reg["id"]
        .as_str()
        .expect("register prints the descriptor id")
        .to_string();
    assert_eq!(
        reg["node"],
        Value::String(pinned.clone()),
        "register output shows the daemon-stamped node"
    );
    // The CLI ValueEnum vocabulary maps to the stored discriminants.
    assert_eq!(reg["kind"], "mlx");
    assert_eq!(reg["paging_policy"], "demand_paged");
    assert_eq!(reg["sovereignty_default"], "local"); // PRD §37 default
    assert_eq!(reg["concurrency_profile"], "serializes_strict");

    // --- get / list round-trip.
    let got = cli_ok(&run_cli(&state_dir, &["backend", "get", &backend_id]));
    assert_eq!(got["id"], backend_id);
    let backends = cli_ok(&run_cli(&state_dir, &["backend", "list"]));
    assert_eq!(backends.as_array().unwrap().len(), 1);
    assert!(contains_id(&backends, &backend_id));
    assert_eq!(backends[0]["reachability"], "unreachable"); // no probe yet

    // --- duplicate (node, endpoint) and malformed URL both bad_request.
    let dup = cli_err(&run_cli(
        &state_dir,
        &[
            "backend",
            "register",
            "--kind",
            "vllm",
            "--paging-policy",
            "pinned",
            "--endpoint",
            "http://127.0.0.1:9001/v1",
            "--concurrency-budget",
            "1",
            "--concurrency-profile",
            "concurrent-ok",
        ],
    ));
    assert!(
        dup.contains("bad_request"),
        "duplicate endpoint should be bad_request: {dup}"
    );
    let bad_url = cli_err(&run_cli(
        &state_dir,
        &[
            "backend",
            "register",
            "--kind",
            "vllm",
            "--paging-policy",
            "pinned",
            "--endpoint",
            "not-a-url",
            "--concurrency-budget",
            "1",
            "--concurrency-profile",
            "concurrent-ok",
        ],
    ));
    assert!(
        bad_url.contains("bad_request"),
        "malformed url should be bad_request: {bad_url}"
    );

    // --- queue profile without --queue-depth is rejected client-side (mirrors
    //     the oneof), before any daemon round-trip.
    let queue_err = cli_err(&run_cli(
        &state_dir,
        &[
            "backend",
            "register",
            "--kind",
            "vllm",
            "--paging-policy",
            "pinned",
            "--endpoint",
            "http://127.0.0.1:9002/v1",
            "--concurrency-budget",
            "1",
            "--concurrency-profile",
            "queue",
        ],
    ));
    assert!(
        queue_err.contains("queue-depth"),
        "queue profile without --queue-depth should error: {queue_err}"
    );

    // --- pool-row coverage via cross-process seeding (or the documented fallback).
    match seed_routable_pool(&state_dir, &backend_id).await {
        Ok(pool_id) => {
            let pool_id = pool_id.to_string();
            let pools = cli_ok(&run_cli(&state_dir, &["pool", "list"]));
            assert!(contains_id(&pools, &pool_id), "seeded pool in `pool list`");

            let pool = cli_ok(&run_cli(&state_dir, &["pool", "get", &pool_id]));
            assert_eq!(pool["model_variant_id"], "seed-model");
            assert_eq!(pool["enabled"], Value::Bool(true));
            // A full descriptor carries the probe sub-descriptors.
            assert!(pool["model_facts"].is_object());
            assert_eq!(pool["residency"], "resident");

            // Enabled + reachable => routable.
            let routable = cli_ok(&run_cli(&state_dir, &["pool", "routable"]));
            assert!(contains_id(&routable, &pool_id), "seeded pool is routable");

            // Disable: gone from routable, still present with --include-disabled.
            cli_ok(&run_cli(&state_dir, &["pool", "disable", &pool_id]));
            let routable_after = cli_ok(&run_cli(&state_dir, &["pool", "routable"]));
            assert!(
                !contains_id(&routable_after, &pool_id),
                "disabled pool is not routable"
            );
            let all = cli_ok(&run_cli(
                &state_dir,
                &["pool", "list", "--include-disabled"],
            ));
            assert!(
                contains_id(&all, &pool_id),
                "disabled pool under --include-disabled"
            );
            eprintln!("pools_cli_e2e: ran with cross-process pool-row coverage");
        }
        Err(e) => {
            eprintln!(
                "pools_cli_e2e: pool-row seeding deferred ({e}); covering backend + \
                 class-override + authorized-empty pool list only (pool-row client \
                 coverage arrives with the phase-2 probe)"
            );
            let pools = cli_ok(&run_cli(&state_dir, &["pool", "list"]));
            assert!(
                pools.is_array(),
                "pool list is authorized even with no rows"
            );
        }
    }

    // --- class override: set / get / clear (the explicit-bool wire encoding).
    cli_ok(&run_cli(
        &state_dir,
        &["pool", "class", "set", "seed-model", "large"],
    ));
    let class = cli_ok(&run_cli(
        &state_dir,
        &["pool", "class", "get", "seed-model"],
    ));
    assert_eq!(class["class"], "large");
    cli_ok(&run_cli(
        &state_dir,
        &["pool", "class", "clear", "seed-model"],
    ));
    let cleared = cli_ok(&run_cli(
        &state_dir,
        &["pool", "class", "get", "seed-model"],
    ));
    assert_eq!(cleared["class"], Value::Null, "cleared override is null");

    // --- remove the backend; its pools cascade away.
    cli_ok(&run_cli(&state_dir, &["backend", "remove", &backend_id]));
    let backends_after = cli_ok(&run_cli(&state_dir, &["backend", "list"]));
    assert!(
        backends_after.as_array().unwrap().is_empty(),
        "backend removed"
    );
    let pools_after = cli_ok(&run_cli(
        &state_dir,
        &["pool", "list", "--include-disabled"],
    ));
    assert!(
        pools_after.as_array().unwrap().is_empty(),
        "pools cascade-removed with the backend"
    );

    Ok(())
}
