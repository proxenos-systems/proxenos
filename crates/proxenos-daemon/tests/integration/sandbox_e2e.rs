// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Milestone 4.8 end-to-end test: exercise the host-facing
//! sandbox-management RPCs (`SandboxCreate`/`Destroy`/`Signal`/
//! `List`/`Get`/`Exec`) through the IPC wire protocol against a real
//! `proxd` subprocess — the capability/error/ownership layer, WITHOUT
//! ever creating a live container.
//!
//! Why hermetic: a real `create -> exec -> destroy` lifecycle needs
//! cgroup access (create) and a completed control-channel handshake
//! (exec); neither is available unprivileged, so the full lifecycle is
//! deferred to milestone 4.9 / the privileged x86_64 devbox (see
//! `docs/future/0005`). This test proves the dispatch -> capability ->
//! registry wiring and the `SandboxError` -> wire mapping instead.
//!
//! Cross-host robustness: the daemon's `sandbox_registry` is `None`
//! when the host has no usable native backend (e.g. an unsigned macOS
//! daemon with AVF disabled). The registry-dependent assertions
//! self-skip in that case — detected via a probe — so the test passes
//! on the dev mac and runs in full on CI Linux (where the Linux
//! backend is always composed). The capability-denial assertions are
//! ordered to hold on EITHER host (the cap check precedes the
//! backend-availability guard in `SandboxCreate`).

use crate::common::attach_spawned;
use crate::isolated::ReapOnDrop;
use anyhow::{Context, Result, anyhow};
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    AllowedDestination, CapabilityGrant, DnsHostPattern, IsolationTier, NetworkPolicy, Protocol,
    encode_grant,
};
use proxenos_ipc::Connection;
use proxenos_proto::ipc as proto;
use proxenos_proto::sandbox as sbx;
use proxenos_store::Store;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Pool, Sqlite};
use std::collections::HashSet;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::process::{Child, Command};
use uuid::Uuid;

/// Name of the pre-seeded user-A sandbox fixture. The `SandboxExec`
/// capability the test mints names exactly this.
const FIXTURE_A_NAME: &str = "e2e-fixture-a";

#[tokio::test]
async fn sandbox_management_through_ipc() -> Result<()> {
    let (_state_parent, state_dir) = crate::isolated::state_tempdir().context("create tempdir")?;
    let daemon_bin = env!("CARGO_BIN_EXE_proxd");
    crate::common::link_shared_images(state_dir.path())?;
    let child = Command::new(daemon_bin)
        .arg("--state-dir")
        .arg(state_dir.path())
        .arg("--log-level")
        .arg("info")
        .arg("--backend")
        .arg("memory")
        // Socket isolation (TMPDIR + the higher-precedence XDG_RUNTIME_DIR)
        // — see tests/common/mod.rs.
        .env("TMPDIR", state_dir.path())
        .env("XDG_RUNTIME_DIR", state_dir.path())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .context("spawn proxd")?;
    let mut child = ReapOnDrop(child);
    let pid = child.id().context("daemon child has no pid")?;

    run(state_dir.path(), &mut child, pid).await
}

async fn run(state_dir: &Path, child: &mut Child, pid: u32) -> Result<()> {
    let discovery = state_dir.join("socket-path");
    let mut conn = attach_spawned(child, &discovery, Duration::from_secs(30)).await?;

    // ---- Open session ---------------------------------------------------
    let open = send_open_session(&mut conn, 1).await?;
    assert_eq!(open.bindings[0].role_id, "owner");
    assert_eq!(
        open.capabilities_issued, 7,
        "owner should hold SandboxLifecycle + PoolManage + RecipeManage as of v1.0/phase-4; got {}",
        open.capabilities_issued
    );
    let user_a = open.user_id.clone();
    let session_a = open.session_id.clone();

    // ---- Resolve the caps the session holds -----------------------------
    let caps = send_list_capabilities(&mut conn, 2, "session").await?;
    let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;
    let system_metadata_cap = find_cap(&caps, "system_metadata")?;

    // ---- create DENIED: wrong-kind capability ---------------------------
    // The cap check precedes the backend-availability guard, so this is
    // `permission_denied` on every host regardless of `sandbox_registry`.
    let native_spec = build_spec_payload("native");
    let err = sandbox_create_expect_error(&mut conn, 3, &native_spec, "", &system_metadata_cap, "")
        .await?;
    assert_eq!(
        err.code, "permission_denied",
        "create with a non-SandboxLifecycle cap must be permission_denied; got {err:?}"
    );

    // ---- probe: is a native backend present on this host? ---------------
    // A WASM create with the RIGHT cap passes the cap gate, then either
    // reaches the registry (kind dispatch -> FeatureUnsupported ->
    // bad_request) or hits the no-backend guard (unavailable). The code
    // tells us which host we're on; either way it is NOT a cap error.
    let wasm_spec = build_spec_payload("wasm");
    let err = sandbox_create_expect_error(&mut conn, 4, &wasm_spec, "", &lifecycle_cap, "").await?;
    assert!(
        err.code == "bad_request" || err.code == "unavailable",
        "wasm create with a valid cap should be bad_request (backend present) or \
         unavailable (no backend), never a cap error; got {err:?}"
    );
    let registry_available = err.code == "bad_request";

    // ---- release-readiness T7f: the container tier is opt-in -------------
    // This daemon has no config.toml, so `[sandbox] allow_container` is unset
    // and a container create with the RIGHT cap refuses `unavailable` naming
    // the key and this daemon's file — typed, never a silent VM upgrade. The
    // id-3 create above (same spec, wrong cap) stays `permission_denied`: the
    // capability check precedes the gate. The pre-seeded container row below
    // still reaches get/list/exec: only create is gated.
    #[cfg(target_os = "linux")]
    {
        let err =
            sandbox_create_expect_error(&mut conn, 5_000, &native_spec, "", &lifecycle_cap, "")
                .await?;
        let config_path = state_dir.join("config.toml");
        assert_eq!(err.code, "unavailable", "keyless container create: {err:?}");
        assert!(
            err.message
                .contains("`allow_container = true` under `[sandbox]`")
                && err.message.contains(&config_path.display().to_string())
                && err.message.contains("--tier virtualized"),
            "the refusal names the key, the file and the VM alternative: {err:?}"
        );
    }
    // Off Linux there is no container tier (t7/13): the same create refuses
    // `unavailable` in its own words. It runs only on a Mac whose proxd embeds
    // a real guest image, never in CI: this module is unix-only, and CI's macOS
    // job embeds an empty image, so its proxd has no registry to ask.
    #[cfg(not(target_os = "linux"))]
    if registry_available {
        let err =
            sandbox_create_expect_error(&mut conn, 5_000, &native_spec, "", &lifecycle_cap, "")
                .await?;
        assert_eq!(
            err.code, "unavailable",
            "container create off Linux: {err:?}"
        );
        assert!(
            err.message.contains("this computer has no container tier"),
            "the refusal says that there is no container tier: {err:?}"
        );
    }

    // ---- v1.0/3.7 network-policy gate (host-independent: all reject in
    // the gate, before the backend-availability guard) -------------------
    //
    // (a) A DnsAllowList spec with NO network_policy_capability_id is a
    //     malformed request -> bad_request.
    let dns_spec = build_dns_spec_payload(&two_dest_policy());
    let err = sandbox_create_expect_error(&mut conn, 15, &dns_spec, "", &lifecycle_cap, "").await?;
    assert_eq!(
        err.code, "bad_request",
        "DnsAllowList create without a network-policy cap must be bad_request; got {err:?}"
    );

    // (b) A non-DnsAllowList spec that nonetheless supplies a network
    //     policy cap id is an evidently-confused client -> bad_request
    //     (rejected on non-emptiness, before any lookup).
    let err = sandbox_create_expect_error(
        &mut conn,
        16,
        &native_spec,
        "",
        &lifecycle_cap,
        &Uuid::new_v4().to_string(),
    )
    .await?;
    assert_eq!(
        err.code, "bad_request",
        "network_policy_capability_id on a non-DnsAllowList spec must be bad_request; got {err:?}"
    );

    // (c) A DnsAllowList spec whose requested policy EXCEEDS the granted
    //     NetworkPolicy capability -> permission_denied (the attenuation
    //     lattice, `requested ⊆ grant`, enforced over the wire). The cap
    //     grants only example.com; the spec requests example.com + evil.com.
    let narrow_cap = send_issue_capability(
        &mut conn,
        17,
        &encode_grant(&CapabilityGrant::NetworkPolicy(one_dest_policy())),
        "test-network-policy-narrow",
    )
    .await?;
    let err =
        sandbox_create_expect_error(&mut conn, 18, &dns_spec, "", &lifecycle_cap, &narrow_cap)
            .await?;
    assert_eq!(
        err.code, "permission_denied",
        "DnsAllowList create whose policy exceeds the cap grant must be permission_denied; \
         got {err:?}"
    );

    // (d) v1.0/3.9 guardrail: a DnsAllowList spec requesting MITM
    //     (mitm_enabled=true) is refused — MITM deep-audit is deferred to
    //     v1.x (docs/future/0013), so the daemon rejects it at create
    //     rather than silently downgrade to plaintext passthrough. The
    //     check sits at the top of the gate's DnsAllowList arm, so it
    //     fires before the cap-id check — no network-policy cap needed to
    //     reach it. Asserting the message names `mitm` distinguishes this
    //     from case (a)'s no-cap rejection (both are bad_request).
    let mitm_spec = build_dns_spec_payload(&mitm_policy());
    let err =
        sandbox_create_expect_error(&mut conn, 19, &mitm_spec, "", &lifecycle_cap, "").await?;
    assert_eq!(
        err.code, "bad_request",
        "a mitm_enabled DnsAllowList create must be bad_request; got {err:?}"
    );
    assert!(
        err.message.contains("mitm"),
        "the mitm rejection must name the offending field; got {err:?}"
    );

    // ---- byzantion/9.11: the writable-binds lifecycle axis --------------
    // (a) A lifecycle cap attenuated to `allow_writable_binds: false`
    //     (all tiers) refuses a create whose spec carries a WRITABLE host
    //     bind: `permission_denied` (grant_exceeded), BEFORE the
    //     backend-availability guard — so this holds on every host.
    let no_writable_cap = send_issue_capability(
        &mut conn,
        22,
        &encode_grant(&CapabilityGrant::SandboxLifecycle {
            allowed_tiers: IsolationTier::all(),
            allow_writable_binds: false,
        }),
        "test-lifecycle-no-writable",
    )
    .await?;
    let rw_bind_spec = build_bind_spec_payload("native", state_dir, false);
    let err =
        sandbox_create_expect_error(&mut conn, 23, &rw_bind_spec, "", &no_writable_cap, "").await?;
    assert_eq!(
        err.code, "permission_denied",
        "writable-Bind create against an allow_writable_binds:false cap must be \
         permission_denied; got {err:?}"
    );
    // (b) The SAME attenuated cap admits the read-only twin — the axis
    //     gates only writable binds. Wasm kind keeps the probe hermetic:
    //     past the cap gate the error is the id-4 probe shape
    //     (bad_request/unavailable), never a cap denial.
    let ro_bind_spec = build_bind_spec_payload("wasm", state_dir, true);
    let err =
        sandbox_create_expect_error(&mut conn, 24, &ro_bind_spec, "", &no_writable_cap, "").await?;
    assert!(
        err.code == "bad_request" || err.code == "unavailable",
        "read-only-Bind create must PASS the writable-binds cap gate; got {err:?}"
    );
    // (c) The owner's maximal cap admits the writable spec itself — (a)'s
    //     denial is the attenuation, not the mount being globally refused.
    let rw_wasm_spec = build_bind_spec_payload("wasm", state_dir, false);
    let err =
        sandbox_create_expect_error(&mut conn, 25, &rw_wasm_spec, "", &lifecycle_cap, "").await?;
    assert!(
        err.code == "bad_request" || err.code == "unavailable",
        "writable-Bind create with the maximal owner cap must pass the cap gate; got {err:?}"
    );

    if !registry_available {
        eprintln!(
            "sandbox_e2e: no native backend on this host (registry None); \
             skipping the registry-dependent assertions"
        );
    } else {
        // ---- Pre-seed a live-looking sandbox owned by user A ------------
        // Inserted out-of-band (no live container, invisible to the
        // daemon's in-memory supervisor) so get/list/exec reach the
        // store + capability layer without any container work.
        let sandbox_a = Uuid::new_v4().to_string();
        {
            let pool = open_side_pool(state_dir).await?;
            pre_seed_sandbox(
                &pool,
                &sandbox_a,
                FIXTURE_A_NAME,
                &user_a,
                &session_a,
                &lifecycle_cap,
            )
            .await?;
            // v1.0/3.8: two egress events for A's sandbox — one allowed
            // (closed, with bytes) and one denied (terminal) — so the
            // `list_recent_network_events` RPC has rows to page.
            pre_seed_network_connection(
                &pool,
                &Uuid::new_v4().to_string(),
                &sandbox_a,
                "allowed.example.com",
                "allowed",
                None,
                4096,
            )
            .await?;
            pre_seed_network_connection(
                &pool,
                &Uuid::new_v4().to_string(),
                &sandbox_a,
                "denied.example.com",
                "denied",
                Some("destination_not_in_policy"),
                0,
            )
            .await?;
            pool.close().await;
        }

        // get returns the fixture with the fields we seeded.
        let got = send_sandbox_get(&mut conn, 5, &sandbox_a).await?;
        let summary = got
            .sandbox
            .ok_or_else(|| anyhow!("get returned no sandbox"))?;
        assert_eq!(summary.id, sandbox_a);
        assert_eq!(summary.name, FIXTURE_A_NAME);
        assert_eq!(summary.owner_user, user_a);
        assert!(summary.terminated_at.is_empty(), "fixture should be live");

        // list includes it.
        let listed = send_sandbox_list(&mut conn, 6, false).await?;
        assert!(
            listed.sandboxes.iter().any(|s| s.id == sandbox_a),
            "list missing the pre-seeded sandbox"
        );

        // ---- exec DENIED: holding no SandboxExec cap -------------------
        // The system_metadata cap exists + is owned by A, so exec gets
        // past the ownership gate and is rejected at the cap check.
        let cmd = build_exec_command_payload();
        let err =
            sandbox_exec_expect_error(&mut conn, 7, &sandbox_a, &cmd, &system_metadata_cap).await?;
        assert_eq!(
            err.code, "permission_denied",
            "exec without a SandboxExec cap must be permission_denied; got {err:?}"
        );

        // ---- exec with a freshly-MINTED SandboxExec cap ----------------
        // The owner self-mints a scoped SandboxExec via IssueCapability
        // (the unbounded per-resource minting primitive, ADR 0007 D2).
        // The cap passes; exec reaches the backend, which has no live
        // control channel for this fixture -> not_found.
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![FIXTURE_A_NAME.to_string()],
        };
        let exec_cap = send_issue_capability(
            &mut conn,
            8,
            &encode_grant(&exec_grant),
            "test-sandbox-exec",
        )
        .await?;
        let err = sandbox_exec_expect_error(&mut conn, 9, &sandbox_a, &cmd, &exec_cap).await?;
        assert_eq!(
            err.code, "not_found",
            "exec with a valid cap reaches the backend; with no live channel it is \
             not_found (not a cap error); got {err:?}"
        );

        // ---- signal / destroy unknown id -> not_found ------------------
        let ghost = Uuid::new_v4().to_string();
        let err =
            sandbox_signal_expect_error(&mut conn, 10, &ghost, "term", &lifecycle_cap).await?;
        assert_eq!(err.code, "not_found", "signal unknown id; got {err:?}");
        let err = sandbox_destroy_expect_error(&mut conn, 11, &ghost, &lifecycle_cap).await?;
        assert_eq!(err.code, "not_found", "destroy unknown id; got {err:?}");

        // ---- attach (tag 91, v1.0/8.1) refusal arms --------------------
        // The gate chain mirrors exec verbatim; the load-bearing extra
        // property is that EVERY refusal answers an Error frame BEFORE
        // any mode switch — proven by the Ping at the end still working.
        let err = sandbox_attach_expect_error(&mut conn, 90, "not-a-uuid", &["/bin/sh"], &exec_cap)
            .await?;
        assert_eq!(
            err.code, "bad_request",
            "attach with a non-UUID sandbox id; got {err:?}"
        );
        let err =
            sandbox_attach_expect_error(&mut conn, 91, &ghost, &["/bin/sh"], &exec_cap).await?;
        assert_eq!(
            err.code, "not_found",
            "attach unknown sandbox id; got {err:?}"
        );
        let err = sandbox_attach_expect_error(
            &mut conn,
            92,
            &sandbox_a,
            &["/bin/sh"],
            &system_metadata_cap,
        )
        .await?;
        assert_eq!(
            err.code, "permission_denied",
            "attach without a SandboxExec cap; got {err:?}"
        );
        let err = sandbox_attach_expect_error(&mut conn, 93, &sandbox_a, &[], &exec_cap).await?;
        assert_eq!(
            err.code, "bad_request",
            "attach with empty argv; got {err:?}"
        );
        // Valid cap, but this fixture has no live control channel: the
        // backend answers not_found — still before any switch.
        let err =
            sandbox_attach_expect_error(&mut conn, 94, &sandbox_a, &["/bin/sh"], &exec_cap).await?;
        assert_eq!(
            err.code, "not_found",
            "attach with no live channel; got {err:?}"
        );
        // After five refusals the connection must still speak RPC.
        let body = round_trip(
            &mut conn,
            95,
            proto::client_frame::Body::Ping(proto::PingRequest {}),
        )
        .await?;
        assert!(
            matches!(body, proto::server_frame::Body::Ping(_)),
            "connection must remain in RPC mode after attach refusals; got {body:?}"
        );

        // ---- Multi-user opacity ----------------------------------------
        let sandbox_b = {
            let pool = open_side_pool(state_dir).await?;
            let id = pre_seed_user_b_sandbox(&pool, &lifecycle_cap).await?;
            // An egress event B owns — it must never surface in A's view.
            pre_seed_network_connection(
                &pool,
                &Uuid::new_v4().to_string(),
                &id,
                "secret-b.example.com",
                "allowed",
                None,
                2048,
            )
            .await?;
            pool.close().await;
            id
        };
        // A's get on B's sandbox -> not_found (no leak it exists).
        let err = sandbox_get_expect_error(&mut conn, 12, &sandbox_b).await?;
        assert_eq!(
            err.code, "not_found",
            "A must not see B's sandbox; got {err:?}"
        );
        // A's list excludes B's sandbox.
        let listed = send_sandbox_list(&mut conn, 13, true).await?;
        let ids: HashSet<&str> = listed.sandboxes.iter().map(|s| s.id.as_str()).collect();
        assert!(
            !ids.contains(sandbox_b.as_str()),
            "A's list leaked B's sandbox: {ids:?}"
        );

        // ---- v1.0/3.8: list_recent_network_events (owner-scoped) -------
        // The two pre-seeded events for A's sandbox page back; an
        // explicit sandbox filter and the empty (all-A's-sandboxes)
        // filter both return them, and B's event never leaks into A's
        // view (owner-scoping enforced at the store JOIN, over the wire).
        let events = send_list_recent_network_events(&mut conn, 19, &sandbox_a, 100).await?;
        assert_eq!(
            events.events.len(),
            2,
            "expected A's two egress events; got {events:?}"
        );
        let allowed = events
            .events
            .iter()
            .find(|e| e.decision == "allowed")
            .ok_or_else(|| anyhow!("no allowed event in {events:?}"))?;
        assert_eq!(allowed.destination_host, "allowed.example.com");
        assert_eq!(allowed.sandbox_id, sandbox_a);
        assert_eq!(allowed.protocol, "https");
        assert!(allowed.bytes_uploaded > 0, "allowed event lost its bytes");
        assert!(
            !allowed.ended_at.is_empty(),
            "allowed event should be closed"
        );
        assert!(allowed.reason.is_empty(), "allowed event has no reason");
        let denied = events
            .events
            .iter()
            .find(|e| e.decision == "denied")
            .ok_or_else(|| anyhow!("no denied event in {events:?}"))?;
        assert_eq!(denied.destination_host, "denied.example.com");
        assert_eq!(denied.reason, "destination_not_in_policy");
        assert!(
            denied.ended_at.is_empty(),
            "a denied connection never opens, so it has no close"
        );

        // Empty filter = every sandbox A owns; still excludes B's event.
        let all = send_list_recent_network_events(&mut conn, 20, "", 100).await?;
        let hosts: HashSet<&str> = all
            .events
            .iter()
            .map(|e| e.destination_host.as_str())
            .collect();
        assert!(
            hosts.contains("allowed.example.com") && hosts.contains("denied.example.com"),
            "A's own events missing from the unfiltered list: {hosts:?}"
        );
        assert!(
            !hosts.contains("secret-b.example.com"),
            "A's network events leaked B's egress: {hosts:?}"
        );

        // A non-UUID sandbox filter is a client error.
        let err = list_recent_network_events_expect_error(&mut conn, 21, "not-a-uuid").await?;
        assert_eq!(
            err.code, "bad_request",
            "non-UUID sandbox filter must be bad_request; got {err:?}"
        );
    }

    // ---- Close + SIGTERM ------------------------------------------------
    let _ = send_close_session(&mut conn, 14).await;
    drop(conn);
    let kill_status = std::process::Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .context("invoke kill -TERM")?;
    assert!(kill_status.success(), "kill -TERM failed");
    let exit = tokio::time::timeout(Duration::from_secs(10), child.wait())
        .await
        .context("daemon did not exit within 10 s")?
        .context("await daemon exit")?;
    assert!(exit.success(), "daemon exited non-zero");

    // ---- Verify the audit chain + the denial paths left a trail --------
    let store = Store::open(state_dir).await.context("re-open store")?;
    let audit_log = SqliteAuditLog::open(store.pool().clone())
        .await
        .context("open audit log post-shutdown")?;
    let chain = audit_log
        .verify_chain(false)
        .await
        .context("verify chain")?;
    assert!(
        chain.valid,
        "chain invalid at {:?}",
        chain.first_invalid_sequence
    );
    let entries = audit_log.query(AuditQuery::default()).await?;
    let kinds: HashSet<&str> = entries.iter().map(|e| e.event_kind.as_str()).collect();
    assert!(
        kinds.contains("capability.denied"),
        "expected a capability.denied audit from the create-denial path: {kinds:?}"
    );
    store.close().await;
    Ok(())
}

// =============================================================================
// Payload builders
// =============================================================================

fn build_spec_payload(kind: &str) -> Vec<u8> {
    let kind_requested = if kind == "wasm" {
        sbx::SandboxKindRequestProto::SandboxKindRequestWasm
    } else {
        sbx::SandboxKindRequestProto::SandboxKindRequestNative
    };
    sbx::SandboxSpecProto {
        kind_requested: kind_requested as i32,
        limits: Some(minimal_limits()),
        mounts: vec![],
        env: vec![],
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: String::new(),
        recipe_content_hash: String::new(),
        recipe_id: String::new(),
        name_hint: String::new(),
        policy: None,
    }
    .encode_to_vec()
}

/// A `SandboxSpecProto` payload carrying one host bind mount — the
/// shape the byzantion/9.11 writable-binds lifecycle gate inspects
/// (`readonly: false` claims the axis). The host path is the test's
/// own state dir: absolute and existing on every platform.
fn build_bind_spec_payload(kind: &str, host: &Path, readonly: bool) -> Vec<u8> {
    let kind_requested = if kind == "wasm" {
        sbx::SandboxKindRequestProto::SandboxKindRequestWasm
    } else {
        sbx::SandboxKindRequestProto::SandboxKindRequestNative
    };
    sbx::SandboxSpecProto {
        kind_requested: kind_requested as i32,
        limits: Some(minimal_limits()),
        mounts: vec![sbx::MountProto {
            mount: Some(sbx::mount_proto::Mount::Bind(sbx::BindMountProto {
                host: host.to_string_lossy().into_owned(),
                guest: "/workspace".into(),
                readonly,
            })),
        }],
        env: vec![],
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: String::new(),
        recipe_content_hash: String::new(),
        recipe_id: String::new(),
        name_hint: String::new(),
        policy: None,
    }
    .encode_to_vec()
}

/// A `SandboxSpecProto` payload in `DnsAllowList` mode carrying `policy`
/// — the shape the v1.0/3.7 network-policy gate inspects.
fn build_dns_spec_payload(policy: &NetworkPolicy) -> Vec<u8> {
    sbx::SandboxSpecProto {
        kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNative as i32,
        limits: Some(minimal_limits()),
        mounts: vec![],
        env: vec![],
        networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: String::new(),
        recipe_content_hash: String::new(),
        recipe_id: String::new(),
        name_hint: String::new(),
        policy: Some(proxenos_capabilities::network_policy_to_proto(policy)),
    }
    .encode_to_vec()
}

fn dest(host: &str) -> AllowedDestination {
    AllowedDestination::new(
        DnsHostPattern::parse(host).unwrap(),
        vec![443],
        vec![Protocol::Https],
    )
    .unwrap()
}

/// A single-destination policy permitting only `example.com:443` HTTPS.
fn one_dest_policy() -> NetworkPolicy {
    NetworkPolicy::new(vec![dest("example.com")], false, false, None).unwrap()
}

/// A two-destination policy (`example.com` + `evil.com`, both :443
/// HTTPS) — strictly broader than [`one_dest_policy`], so a sandbox
/// requesting it under a one-dest grant fails the attenuation gate.
fn two_dest_policy() -> NetworkPolicy {
    NetworkPolicy::new(
        vec![dest("example.com"), dest("evil.com")],
        false,
        false,
        None,
    )
    .unwrap()
}

/// A single-destination policy identical to [`one_dest_policy`] but with
/// MITM deep-audit requested (`mitm_enabled = true`). v1.0 refuses this at
/// sandbox-create — the TLS-terminating engine is deferred to v1.x (see
/// `docs/future/0013`).
fn mitm_policy() -> NetworkPolicy {
    NetworkPolicy::new(vec![dest("example.com")], false, true, None).unwrap()
}

fn build_exec_command_payload() -> Vec<u8> {
    sbx::ExecCommandProto {
        argv: vec!["/bin/true".to_string()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 5_000,
    }
    .encode_to_vec()
}

fn minimal_limits() -> sbx::ResourceLimitsProto {
    sbx::ResourceLimitsProto {
        memory_bytes: 256 * 1024 * 1024,
        cpu_millicores: 1000,
        pids_max: 0,
        wall_time_ms: 30_000,
        wasm_fuel: 0,
        wasm_epoch_deadline_ms: 0,
    }
}

// =============================================================================
// Pre-seed (side-channel SQLite, bypasses daemon.lock)
// =============================================================================

async fn open_side_pool(state_dir: &Path) -> Result<Pool<Sqlite>> {
    let opts = SqliteConnectOptions::new()
        .filename(state_dir.join("state.db"))
        .create_if_missing(false)
        .foreign_keys(true);
    sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .context("open side-channel sqlx pool")
}

/// Insert a live-looking sandbox owned by an existing user, attributed
/// to an existing session + capability (FKs must resolve).
async fn pre_seed_sandbox(
    pool: &Pool<Sqlite>,
    id: &str,
    name: &str,
    owner_user: &str,
    created_by_session: &str,
    authorizing_capability: &str,
) -> Result<()> {
    // 'native_linux' / 'native_macos_vm' both satisfy the registry's
    // ensure_native check; pick the host's kind so kind_from_str round
    // -trips cleanly.
    let kind = if cfg!(target_os = "macos") {
        "native_macos_vm"
    } else {
        "native_linux"
    };
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    sqlx::query(
        "INSERT INTO sandboxes (\
            id, kind, name, owner_user, owning_task, created_by_session, \
            authorizing_capability, spec_payload, limits_payload, \
            wasm_module_id, backend_handle, effective_cpu_millicores, \
            created_at, terminated_at, termination_reason, label) \
         VALUES (?, ?, ?, ?, NULL, ?, ?, ?, ?, NULL, NULL, ?, ?, NULL, NULL, ?)",
    )
    .bind(id)
    .bind(kind)
    .bind(name)
    .bind(owner_user)
    .bind(created_by_session)
    .bind(authorizing_capability)
    .bind(build_spec_payload("native"))
    .bind(minimal_limits().encode_to_vec())
    .bind(1000_i64)
    .bind(&now)
    .bind("e2e fixture")
    .execute(pool)
    .await
    .context("insert pre-seeded sandbox")?;
    Ok(())
}

/// Seed an independent user B (+ auth_method + session) and a sandbox
/// they own, reusing `authorizing_capability` purely to satisfy the FK
/// (ownership lives in `owner_user`, not the cap). Returns the
/// sandbox id.
async fn pre_seed_user_b_sandbox(
    pool: &Pool<Sqlite>,
    authorizing_capability: &str,
) -> Result<String> {
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let user_b = Uuid::new_v4().to_string();
    let auth_b = Uuid::new_v4().to_string();
    let session_b = Uuid::new_v4().to_string();
    let sandbox_b = Uuid::new_v4().to_string();

    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, ?, ?, 'active', ?, ?)",
    )
    .bind(&user_b)
    .bind("user-b-sandbox-fixture")
    .bind("User B (sandbox fixture)")
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    sqlx::query(
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?, ?, 'local_os', ?, ?)",
    )
    .bind(&auth_b)
    .bind(&user_b)
    .bind(r#"{"uid_or_sid":"99999997"}"#)
    .bind(&now)
    .execute(pool)
    .await?;

    sqlx::query(
        "INSERT INTO sessions (\
            id, user_id, auth_method_id, client_name, client_version, \
            client_host, sandbox_id, opened_at, expires_at, closed_at, close_reason) \
         VALUES (?, ?, ?, 'b-fixture', '0', 'test', NULL, ?, ?, NULL, NULL)",
    )
    .bind(&session_b)
    .bind(&user_b)
    .bind(&auth_b)
    .bind(&now)
    .bind("2999-01-01T00:00:00Z")
    .execute(pool)
    .await?;

    pre_seed_sandbox(
        pool,
        &sandbox_b,
        "e2e-fixture-b",
        &user_b,
        &session_b,
        authorizing_capability,
    )
    .await?;
    Ok(sandbox_b)
}

/// Insert a `network_connections` row out-of-band (the daemon's proxy
/// writes these in production; here we stand one in so the
/// `list_recent_network_events` RPC has rows to page). `decision` =
/// `"allowed"` rows are stamped closed (ended_at set, bytes recorded);
/// `"denied"` rows are terminal at insert (ended_at NULL). The
/// `sandboxes` row (FK target) must already exist.
async fn pre_seed_network_connection(
    pool: &Pool<Sqlite>,
    id: &str,
    sandbox_id: &str,
    destination_host: &str,
    decision: &str,
    reason: Option<&str>,
    bytes: i64,
) -> Result<()> {
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let ended_at = if decision == "allowed" {
        Some(now.clone())
    } else {
        None
    };
    sqlx::query(
        "INSERT INTO network_connections (\
            id, sandbox_id, recipe_id, destination_host, destination_port, \
            protocol, decision, reason, bytes_uploaded, bytes_downloaded, \
            started_at, ended_at) \
         VALUES (?, ?, NULL, ?, 443, 'https', ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(sandbox_id)
    .bind(destination_host)
    .bind(decision)
    .bind(reason)
    .bind(bytes)
    .bind(bytes)
    .bind(&now)
    .bind(ended_at)
    .execute(pool)
    .await
    .context("insert pre-seeded network_connection")?;
    Ok(())
}

// =============================================================================
// IPC helpers
// =============================================================================

fn find_cap(resp: &proto::ListCapabilitiesResponse, grant_kind: &str) -> Result<String> {
    resp.capabilities
        .iter()
        .find(|c| c.grant_kind == grant_kind)
        .map(|c| c.id.clone())
        .ok_or_else(|| anyhow!("session caps missing {grant_kind}: {resp:?}"))
}

/// Send one request frame and return the response body (which may be
/// an `Error` variant — callers decide whether that's expected).
async fn round_trip(
    conn: &mut Connection,
    request_id: u64,
    body: proto::client_frame::Body,
) -> Result<proto::server_frame::Body> {
    conn.send(&proto::ClientFrame {
        request_id,
        body: Some(body),
    })
    .await?;
    let frame: proto::ServerFrame = conn
        .recv()
        .await?
        .ok_or_else(|| anyhow!("daemon closed connection"))?;
    if frame.request_id != request_id {
        return Err(anyhow!(
            "request_id mismatch: expected {request_id}, got {}",
            frame.request_id
        ));
    }
    frame.body.ok_or_else(|| anyhow!("empty response body"))
}

fn expect_error(body: proto::server_frame::Body) -> Result<proto::Error> {
    match body {
        proto::server_frame::Body::Error(e) => Ok(e),
        other => Err(anyhow!("expected an Error frame, got {other:?}")),
    }
}

async fn send_open_session(conn: &mut Connection, id: u64) -> Result<proto::OpenSessionResponse> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::OpenSession(proto::OpenSessionRequest {
            client_name: "sandbox-e2e".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            client_host: "test".into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::OpenSession(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_list_capabilities(
    conn: &mut Connection,
    id: u64,
    scope: &str,
) -> Result<proto::ListCapabilitiesResponse> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::ListCapabilities(proto::ListCapabilitiesRequest {
            scope: scope.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::ListCapabilities(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_issue_capability(
    conn: &mut Connection,
    id: u64,
    grant_payload: &[u8],
    label: &str,
) -> Result<String> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::IssueCapability(proto::IssueCapabilityRequest {
            grant_payload: grant_payload.to_vec(),
            binding: "session".into(),
            expires_at: String::new(),
            label: label.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::IssueCapability(r) => Ok(r.capability_id),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn sandbox_create_expect_error(
    conn: &mut Connection,
    id: u64,
    spec_payload: &[u8],
    owning_task: &str,
    lifecycle_capability_id: &str,
    network_policy_capability_id: &str,
) -> Result<proto::Error> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::SandboxCreate(proto::SandboxCreateRequest {
            spec_payload: spec_payload.to_vec(),
            owning_task: owning_task.into(),
            lifecycle_capability_id: lifecycle_capability_id.into(),
            network_policy_capability_id: network_policy_capability_id.into(),
        }),
    )
    .await?;
    expect_error(body)
}

async fn send_sandbox_get(
    conn: &mut Connection,
    id: u64,
    sandbox_id: &str,
) -> Result<proto::SandboxGetResponse> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
            sandbox_id: sandbox_id.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SandboxGet(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn sandbox_get_expect_error(
    conn: &mut Connection,
    id: u64,
    sandbox_id: &str,
) -> Result<proto::Error> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
            sandbox_id: sandbox_id.into(),
        }),
    )
    .await?;
    expect_error(body)
}

async fn send_sandbox_list(
    conn: &mut Connection,
    id: u64,
    include_terminated: bool,
) -> Result<proto::SandboxListResponse> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::SandboxList(proto::SandboxListRequest { include_terminated }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SandboxList(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn send_list_recent_network_events(
    conn: &mut Connection,
    id: u64,
    sandbox_id: &str,
    limit: u32,
) -> Result<proto::ListRecentNetworkEventsResponse> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::ListRecentNetworkEvents(proto::ListRecentNetworkEventsRequest {
            sandbox_id: sandbox_id.into(),
            limit,
            after_event_id: String::new(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::ListRecentNetworkEvents(r) => Ok(r),
        other => Err(anyhow!("unexpected: {other:?}")),
    }
}

async fn list_recent_network_events_expect_error(
    conn: &mut Connection,
    id: u64,
    sandbox_id: &str,
) -> Result<proto::Error> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::ListRecentNetworkEvents(proto::ListRecentNetworkEventsRequest {
            sandbox_id: sandbox_id.into(),
            limit: 100,
            after_event_id: String::new(),
        }),
    )
    .await?;
    expect_error(body)
}

async fn sandbox_exec_expect_error(
    conn: &mut Connection,
    id: u64,
    sandbox_id: &str,
    command_payload: &[u8],
    exec_capability_id: &str,
) -> Result<proto::Error> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::SandboxExec(proto::SandboxExecRequest {
            sandbox_id: sandbox_id.into(),
            command_payload: command_payload.to_vec(),
            exec_capability_id: exec_capability_id.into(),
        }),
    )
    .await?;
    expect_error(body)
}

async fn sandbox_attach_expect_error(
    conn: &mut Connection,
    id: u64,
    sandbox_id: &str,
    argv: &[&str],
    exec_capability_id: &str,
) -> Result<proto::Error> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::SandboxAttach(proto::SandboxAttachRequest {
            sandbox_id: sandbox_id.into(),
            exec_capability_id: exec_capability_id.into(),
            argv: argv.iter().map(|s| s.to_string()).collect(),
            env: vec![],
            working_dir: String::new(),
            rows: 0,
            cols: 0,
            term: String::new(),
        }),
    )
    .await?;
    expect_error(body)
}

async fn sandbox_signal_expect_error(
    conn: &mut Connection,
    id: u64,
    sandbox_id: &str,
    signal: &str,
    lifecycle_capability_id: &str,
) -> Result<proto::Error> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::SandboxSignal(proto::SandboxSignalRequest {
            sandbox_id: sandbox_id.into(),
            signal: signal.into(),
            lifecycle_capability_id: lifecycle_capability_id.into(),
        }),
    )
    .await?;
    expect_error(body)
}

async fn sandbox_destroy_expect_error(
    conn: &mut Connection,
    id: u64,
    sandbox_id: &str,
    lifecycle_capability_id: &str,
) -> Result<proto::Error> {
    let body = round_trip(
        conn,
        id,
        proto::client_frame::Body::SandboxDestroy(proto::SandboxDestroyRequest {
            sandbox_id: sandbox_id.into(),
            reason: "e2e".into(),
            lifecycle_capability_id: lifecycle_capability_id.into(),
        }),
    )
    .await?;
    expect_error(body)
}

async fn send_close_session(conn: &mut Connection, id: u64) -> Result<()> {
    let _ = round_trip(
        conn,
        id,
        proto::client_frame::Body::CloseSession(proto::CloseSessionRequest {}),
    )
    .await?;
    Ok(())
}
