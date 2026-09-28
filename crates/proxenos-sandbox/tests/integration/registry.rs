// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Hermetic tests for [`SandboxRegistryImpl`] (milestone 4.7).
//!
//! These exercise the registry's dispatch surface — kind resolution,
//! the `KindMismatch`/`NotFound` pre-check, `get`/`list` projection,
//! and peer attribution — WITHOUT creating a real sandbox, so they
//! need no privilege and run on any host (unlike the libcontainer
//! create/exec tests in `native_linux.rs`, which self-skip on
//! unprivileged CI). The cgroup-scoped teardown of a real survivor
//! (the reconcile `daemon_restart` branch) is exercised on the
//! privileged devbox / milestone 4.9.

#![cfg(target_os = "linux")]

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityCheckPass, CapabilityEngine, CapabilityEngineImpl,
    CapabilityGrant, CheckContext,
};
use proxenos_credentials::BrokerImpl;
use proxenos_credentials::backend::MemoryBackend;
use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
use proxenos_sandbox::backend::NativeLinuxBackend;
use proxenos_sandbox::backend::native_linux::NativeLinuxBackendDeps;
use proxenos_sandbox::{
    Attribution, ExecCommand, NetworkingMode, ResourceLimits, Sandbox, SandboxError, SandboxKind,
    SandboxKindRequest, SandboxRecord, SandboxRegistry, SandboxRegistryImpl, SandboxSpec,
    SandboxStore, Signal, WasiFeatures,
};
use proxenos_store::Store;
use proxenos_types::{SandboxId, SessionId, UserId};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use time::OffsetDateTime;
use uuid::Uuid;

/// Everything a registry test needs: the registry under test plus the
/// shared handles a test writes through (store for direct inserts,
/// attribution for `register_pid`, the capability engine + a live
/// user/session/cap to mint passes).
struct Fixture {
    _tmp: TempDir,
    registry: SandboxRegistryImpl,
    sandbox_store: Arc<SandboxStore>,
    attribution: Arc<Attribution>,
    capabilities: Arc<dyn CapabilityEngine>,
    user: UserId,
    session: SessionId,
    cap_id: proxenos_types::CapabilityId,
}

async fn build_fixture() -> Fixture {
    let tmp = TempDir::new().unwrap();
    let state_dir = tmp.path().to_path_buf();
    let store = Store::open(&state_dir).await.unwrap();
    let pool = store.pool().clone();
    let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
    let sandbox_store = Arc::new(SandboxStore::new(pool.clone()));
    let attribution = Arc::new(Attribution::new());

    let identity: Arc<dyn IdentityStore> =
        Arc::new(SqliteIdentityStore::new(pool.clone(), audit.clone()));
    let user = identity
        .get_or_create_local_user(OsUserInfo {
            uid_or_sid: "1000".into(),
            username: "registry-test".into(),
            display_name: "U".into(),
        })
        .await
        .unwrap();
    let session = identity
        .open_session(
            &user,
            ClientInfo {
                name: "registry-test".into(),
                version: "0".into(),
                host: "h".into(),
            },
        )
        .await
        .unwrap();

    let capabilities: Arc<dyn CapabilityEngine> =
        Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
    let broker: Arc<dyn proxenos_credentials::Broker> = Arc::new(BrokerImpl::new(
        pool.clone(),
        Box::new(MemoryBackend::new()),
        capabilities.clone(),
        audit.clone(),
    ));

    // A real SandboxLifecycle capability so inserted rows can satisfy
    // the `authorizing_capability` FK and `mint_pass` has something to
    // check against.
    let cap = capabilities
        .issue(
            CapabilityGrant::sandbox_lifecycle_all(),
            CapabilityBinding::Session(session.id),
            user.id,
            session.id,
            None,
            "test.sandbox_lifecycle".into(),
        )
        .await
        .unwrap();

    let backend = Arc::new(NativeLinuxBackend::new(NativeLinuxBackendDeps {
        state_dir: state_dir.clone(),
        rootfs_path: state_dir.join("base-image"),
        host_uid: 1000,
        host_gid: 1000,
        sandbox_socket_dir: state_dir.join("sandbox-sockets"),
        store: sandbox_store.clone(),
        audit: audit.clone(),
        attribution: attribution.clone(),
        broker,
        egress: None,
        egress_socket_path: None,
        inference: None,
        agent: None,
        operator_known_hosts: Vec::new(),
        seat_pins: None,
    }));

    let registry = SandboxRegistryImpl::new(
        backend,
        SandboxStore::new(pool.clone()),
        attribution.clone(),
    );

    Fixture {
        _tmp: tmp,
        registry,
        sandbox_store,
        attribution,
        capabilities,
        user: user.id,
        session: session.id,
        cap_id: cap.id,
    }
}

impl Fixture {
    /// Mint a fresh `CapabilityCheckPass`. The pass is only consumed
    /// by paths that reach the backend; the `KindMismatch`/`NotFound`
    /// pre-check returns before touching it.
    async fn mint_pass(&self) -> CapabilityCheckPass {
        self.capabilities
            .check(
                self.cap_id,
                &CapabilityGrant::sandbox_lifecycle_all(),
                CheckContext {
                    calling_task: None,
                    calling_session: Some(self.session),
                    calling_sandbox: None,
                    operation_summary: "test.registry".into(),
                },
            )
            .await
            .unwrap()
    }

    /// Build a persistable record with the FK-satisfying ids from the
    /// fixture. `terminated` populates `terminated_at` so `list`'s
    /// filter can be exercised.
    fn record(&self, kind: SandboxKind, terminated: bool) -> SandboxRecord {
        let now = OffsetDateTime::now_utc();
        SandboxRecord {
            sandbox: Sandbox {
                recipe_content_hash: String::new(),
                id: SandboxId(Uuid::new_v4()),
                kind,
                name: "rec".into(),
                owner_user: self.user,
                owning_task: None,
                created_by_session: self.session,
                authorizing_capability: self.cap_id,
                created_at: now,
                terminated_at: terminated.then_some(now),
                termination_reason: terminated
                    .then_some(proxenos_sandbox::TerminationReason::Graceful),
                limits: limits(),
            },
            spec_payload: vec![],
            limits_payload: vec![],
            wasm_module_id: None,
            backend_handle: None,
            effective_cpu_millicores: 500,
            label: "rec".into(),
            network_policy_capability_id: None,
            network_policy_blob: None,
        }
    }
}

fn limits() -> ResourceLimits {
    ResourceLimits {
        memory_bytes: 64 * 1024 * 1024,
        cpu_millicores: 500,
        pids_max: Some(64),
        wall_time: Duration::from_secs(60),
        wasm_fuel: None,
        wasm_epoch_deadline_ms: None,
    }
}

fn wasm_spec() -> SandboxSpec {
    SandboxSpec {
        kind_requested: SandboxKindRequest::Wasm,
        limits: limits(),
        mounts: vec![],
        env: vec![],
        networking: NetworkingMode::None,
        wasm_module: None,
        wasi_features: WasiFeatures {
            preopened_dirs: vec![],
            env_vars: vec![],
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
        label: "w".into(),
        recipe_content_hash: String::new(),
        name_hint: "w".into(),
    }
}

fn exec_cmd() -> ExecCommand {
    ExecCommand {
        argv: vec!["/bin/true".into()],
        env: vec![],
        cwd: None,
        stdin: None,
        capture_stdout: false,
        capture_stderr: false,
        wall_time: Duration::from_secs(5),
    }
}

#[tokio::test]
async fn create_wasm_request_is_feature_unsupported() {
    let fx = build_fixture().await;
    let pass = fx.mint_pass().await;
    let err = fx
        .registry
        .create(
            pass,
            wasm_spec(),
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, SandboxError::FeatureUnsupported(_)),
        "expected FeatureUnsupported, got {err:?}"
    );
}

#[tokio::test]
async fn create_native_vm_request_refuses_tier_unavailable() {
    // byzantion/8.1: on Linux the separate-kernel floor is a typed
    // `TierUnavailable` refusal while the Firecracker backend is
    // absent — NEVER a silent youki downgrade (ADR 0008 / ADR 0023).
    let fx = build_fixture().await;
    let pass = fx.mint_pass().await;
    let spec = SandboxSpec {
        kind_requested: SandboxKindRequest::NativeVm,
        ..wasm_spec()
    };
    let err = fx
        .registry
        .create(
            pass,
            spec,
            fx.user,
            None,
            fx.session,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, SandboxError::TierUnavailable(_)),
        "expected TierUnavailable, got {err:?}"
    );
}

#[tokio::test]
async fn store_round_trips_native_linux_vm_kind() {
    // The `'native_linux_vm'` TEXT discriminator (byzantion/8.1) is
    // append-only row data; prove it survives the SQLite round-trip
    // and projects back through the registry.
    let fx = build_fixture().await;
    let rec = fx.record(SandboxKind::NativeLinuxVm, false);
    let id = rec.sandbox.id;
    fx.sandbox_store.insert_sandbox(&rec).await.unwrap();
    let got = fx.registry.get(id).await.unwrap().unwrap();
    assert_eq!(got.kind, SandboxKind::NativeLinuxVm);
}

#[tokio::test]
async fn invoke_wasm_is_feature_unsupported() {
    let fx = build_fixture().await;
    let pass = fx.mint_pass().await;
    let err = fx
        .registry
        .invoke_wasm(pass, SandboxId(Uuid::new_v4()), "run", b"")
        .await
        .unwrap_err();
    assert!(
        matches!(err, SandboxError::FeatureUnsupported(_)),
        "expected FeatureUnsupported, got {err:?}"
    );
}

#[tokio::test]
async fn exec_in_on_wasm_sandbox_is_kind_mismatch() {
    let fx = build_fixture().await;
    let rec = fx.record(SandboxKind::WasmInstance, false);
    let id = rec.sandbox.id;
    fx.sandbox_store.insert_sandbox(&rec).await.unwrap();

    let pass = fx.mint_pass().await;
    let err = fx.registry.exec_in(pass, id, exec_cmd()).await.unwrap_err();
    assert!(
        matches!(
            err,
            SandboxError::KindMismatch {
                actual: SandboxKind::WasmInstance,
                ..
            }
        ),
        "expected KindMismatch, got {err:?}"
    );

    // signal honors the same contract.
    let pass = fx.mint_pass().await;
    let err = fx
        .registry
        .signal(pass, id, Signal::Term)
        .await
        .unwrap_err();
    assert!(
        matches!(err, SandboxError::KindMismatch { .. }),
        "expected KindMismatch, got {err:?}"
    );
}

#[tokio::test]
async fn exec_in_on_unknown_sandbox_is_not_found() {
    let fx = build_fixture().await;
    let pass = fx.mint_pass().await;
    let err = fx
        .registry
        .exec_in(pass, SandboxId(Uuid::new_v4()), exec_cmd())
        .await
        .unwrap_err();
    assert!(
        matches!(err, SandboxError::NotFound),
        "expected NotFound, got {err:?}"
    );
}

#[tokio::test]
async fn get_and_list_project_records_and_honor_terminated_filter() {
    let fx = build_fixture().await;
    let live = fx.record(SandboxKind::NativeLinux, false);
    let dead = fx.record(SandboxKind::NativeLinux, true);
    let live_id = live.sandbox.id;
    fx.sandbox_store.insert_sandbox(&live).await.unwrap();
    fx.sandbox_store.insert_sandbox(&dead).await.unwrap();

    // get projects the stored Sandbox; unknown ids are None.
    let got = fx.registry.get(live_id).await.unwrap().unwrap();
    assert_eq!(got.id, live_id);
    assert_eq!(got.kind, SandboxKind::NativeLinux);
    assert!(
        fx.registry
            .get(SandboxId(Uuid::new_v4()))
            .await
            .unwrap()
            .is_none()
    );

    // list(include_terminated = false) drops the dead one.
    let live_only = fx.registry.list(fx.user, false).await.unwrap();
    assert_eq!(live_only.len(), 1);
    assert_eq!(live_only[0].id, live_id);

    // list(include_terminated = true) returns both.
    let all = fx.registry.list(fx.user, true).await.unwrap();
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn attribute_connection_consults_shared_attribution() {
    let fx = build_fixture().await;
    let sid = SandboxId(Uuid::new_v4());
    // Register on the shared Attribution; the registry holds a clone of
    // the same Arc, so the mapping is visible through it.
    fx.attribution.register_pid(4242, sid).await;

    assert_eq!(fx.registry.attribute_connection(4242).await, Some(sid));
    assert_eq!(fx.registry.attribute_connection(999).await, None);
    // The youki backend never populates the vsock map (the
    // Firecracker backend does, since byzantion/8.1 — but this
    // fixture has no VM tier), so an unregistered CID is None.
    assert_eq!(fx.registry.attribute_connection_vsock(7).await, None);
}
