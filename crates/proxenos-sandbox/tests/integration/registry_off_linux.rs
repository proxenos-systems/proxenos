// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The registry's create door on macOS and Windows, which have no container
//! tier (owed/release-readiness/t7/13). No VM starts: the backend is composed
//! over guest paths that do not exist, and every create here is refused.

#![cfg(any(target_os = "macos", target_os = "windows"))]

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityCheckPass, CapabilityEngine, CapabilityEngineImpl,
    CapabilityGrant, CheckContext,
};
use proxenos_credentials::BrokerImpl;
use proxenos_credentials::backend::MemoryBackend;
use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
use proxenos_sandbox::attribution::Attribution;
use proxenos_sandbox::{
    EgressCapabilities, EnvEntry, EnvValue, NetworkingMode, ResourceLimits, Sandbox, SandboxError,
    SandboxKind, SandboxKindRequest, SandboxRecord, SandboxRegistry, SandboxRegistryImpl,
    SandboxSpec, SandboxStore, TerminationReason, WasiFeatures,
};
use proxenos_store::Store;
use proxenos_types::{CapabilityId, SandboxId, SessionId, UserId};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

/// The registry over this host's real backend, which has no guest to boot.
struct Fixture {
    _tmp: TempDir,
    state_dir: std::path::PathBuf,
    store: Store,
    sandbox_store: Arc<SandboxStore>,
    registry: SandboxRegistryImpl,
    capabilities: Arc<dyn CapabilityEngine>,
    user: UserId,
    session: SessionId,
    cap_id: CapabilityId,
}

async fn build_fixture() -> Fixture {
    let tmp = TempDir::new().unwrap();
    // Not yet there, so `Store::open` creates it in custody on Windows.
    let state_dir = tmp.path().join("state");
    let store = Store::open(&state_dir).await.unwrap();
    let pool = store.pool().clone();
    let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
    let sandbox_store = Arc::new(SandboxStore::new(pool.clone()));
    let attribution = Arc::new(Attribution::new());
    let capabilities: Arc<dyn CapabilityEngine> =
        Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
    let broker = Arc::new(BrokerImpl::new(
        pool.clone(),
        Box::new(MemoryBackend::new()),
        capabilities.clone(),
        audit.clone(),
    ));

    #[cfg(target_os = "macos")]
    let backend = {
        use proxenos_sandbox::backend::NativeMacOsVmBackend;
        use proxenos_sandbox::backend::native_macos_vm::NativeMacOsVmBackendDeps;
        Arc::new(NativeMacOsVmBackend::new(NativeMacOsVmBackendDeps {
            state_dir: state_dir.clone(),
            store: sandbox_store.clone(),
            audit: audit.clone(),
            attribution: attribution.clone(),
            broker,
            guest_kernel: state_dir.join("no-kernel"),
            guest_initrd: state_dir.join("no-initrd"),
            guest_rootdisk: state_dir.join("no-rootdisk"),
            egress: None,
            inference: None,
            agent: None,
            operator_known_hosts: Vec::new(),
            seat_pins: None,
        }))
    };
    #[cfg(target_os = "windows")]
    let backend = {
        use proxenos_sandbox::backend::NativeWindowsVmBackend;
        use proxenos_sandbox::backend::native_windows_vm::NativeWindowsVmBackendDeps;
        Arc::new(NativeWindowsVmBackend::new(NativeWindowsVmBackendDeps {
            state_dir: state_dir.clone(),
            store: sandbox_store.clone(),
            audit: audit.clone(),
            attribution: attribution.clone(),
            broker,
            guest_kernel: state_dir.join("no-kernel"),
            guest_rootdisk: Some(state_dir.join("no-rootdisk")),
            control_service_principals:
                NativeWindowsVmBackendDeps::DEFAULT_CONTROL_SERVICE_PRINCIPALS.to_vec(),
            egress: None,
            inference: None,
            helper: proxenos_hcs_helper::HelperClient::new(r"\\.\pipe\proxenos-no-such-helper"),
            harness_images: None,
        }))
    };
    let registry = SandboxRegistryImpl::new(backend, SandboxStore::new(pool.clone()), attribution);

    let identity = SqliteIdentityStore::new(pool, audit);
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

    Fixture {
        _tmp: tmp,
        state_dir,
        store,
        sandbox_store,
        registry,
        capabilities,
        user: user.id,
        session: session.id,
        cap_id: cap.id,
    }
}

impl Fixture {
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

    /// Store a sandbox's row, as an earlier proxd left it.
    async fn insert_row(&self, kind: SandboxKind, closed: bool) -> SandboxId {
        let now = time::OffsetDateTime::now_utc();
        let id = SandboxId(uuid::Uuid::new_v4());
        self.sandbox_store
            .insert_sandbox(&SandboxRecord {
                sandbox: Sandbox {
                    recipe_content_hash: String::new(),
                    id,
                    kind,
                    name: "rec".into(),
                    owner_user: self.user,
                    owning_task: None,
                    created_by_session: self.session,
                    authorizing_capability: self.cap_id,
                    created_at: now,
                    terminated_at: closed.then_some(now),
                    termination_reason: closed.then_some(TerminationReason::Graceful),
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
            })
            .await
            .unwrap();
        id
    }
}

fn limits() -> ResourceLimits {
    ResourceLimits {
        memory_bytes: 1 << 30,
        cpu_millicores: 500,
        pids_max: Some(64),
        wall_time: Duration::from_secs(60),
        wasm_fuel: None,
        wasm_epoch_deadline_ms: None,
    }
}

/// The refusal of one create, which must allocate nothing. The spec carries an
/// environment value only the VM backends refuse (it would split their kernel
/// command line), so that answer shows that a create did reach the backend.
async fn refusal(kind_requested: SandboxKindRequest, networking: NetworkingMode) -> SandboxError {
    let fx = build_fixture().await;
    let spec = SandboxSpec {
        kind_requested,
        limits: limits(),
        mounts: vec![],
        env: vec![EnvEntry {
            name: "SPLITS_THE_LINE".into(),
            value: EnvValue::Literal("a b".into()),
        }],
        networking,
        wasm_module: None,
        wasi_features: WasiFeatures {
            preopened_dirs: vec![],
            env_vars: vec![],
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
        label: "t".into(),
        recipe_id: String::new(),
        recipe_content_hash: String::new(),
        name_hint: "t".into(),
    };
    let err = fx
        .registry
        .create(
            fx.mint_pass().await,
            spec,
            fx.user,
            None,
            fx.session,
            EgressCapabilities::default(),
        )
        .await
        .unwrap_err();
    assert!(fx.registry.list(fx.user, true).await.unwrap().is_empty());
    assert!(
        !fx.state_dir.join("sandboxes").exists(),
        "nothing allocated"
    );
    err
}

/// `registry.rs` has the Linux twin of this name.
#[tokio::test]
async fn a_container_create_is_refused_before_the_backend_runs() {
    for number in [1, 99] {
        let err = refusal(SandboxKindRequest::Unknown(number), NetworkingMode::None).await;
        assert!(
            matches!(&err, SandboxError::InvalidSpec(m) if m == "unknown sandbox kind"),
            "{number}: {err:?}"
        );
    }
    let err = refusal(SandboxKindRequest::NativeVm, NetworkingMode::None).await;
    assert!(
        matches!(&err, SandboxError::InvalidSpec(m) if m.contains("SPLITS_THE_LINE")),
        "the VM request must reach the backend's own refusal, got {err:?}"
    );
}

/// The Linux twin of this name shows the same for the tiers there.
#[tokio::test]
async fn host_networking_is_refused_at_the_door() {
    for kind_requested in [
        SandboxKindRequest::Unknown(1),
        SandboxKindRequest::NativeVm,
        SandboxKindRequest::Wasm,
    ] {
        let err = refusal(kind_requested, NetworkingMode::Host).await;
        assert!(
            matches!(&err, SandboxError::FeatureUnsupported(m)
                if m == "a sandbox cannot use this computer's own network. Name the hosts \
                         that it may reach in its network policy instead."),
            "{kind_requested:?}: {err:?}"
        );
    }
}

/// A row whose kind has no backend in this build: destroying an active one says
/// that it does not apply, and the row stays; a closed one keeps the idempotent
/// success. `registry.rs` has the Linux twin, with the other operations.
#[tokio::test]
async fn a_row_of_a_kind_without_a_backend_is_listed_and_an_active_one_is_never_destroyed() {
    let fx = build_fixture().await;
    let active = fx.insert_row(SandboxKind::NativeLinux, false).await;
    let closed = fx.insert_row(SandboxKind::NativeLinux, true).await;
    let err = fx
        .registry
        .destroy(fx.mint_pass().await, active, "test".into())
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            SandboxError::KindMismatch {
                actual: SandboxKind::NativeLinux,
                ..
            }
        ),
        "{err:?}"
    );
    fx.registry
        .destroy(fx.mint_pass().await, closed, "test".into())
        .await
        .expect("a closed row keeps the idempotent success");
    let live = fx.registry.list(fx.user, false).await.unwrap();
    assert_eq!(live.len(), 1, "{live:?}");
    assert_eq!(live[0].id, active);
}

/// A destroy that cannot read the sandbox's row is an error, never the success
/// that a sandbox which does not exist gets. `registry.rs` has the
/// Linux twin.
#[tokio::test]
async fn a_destroy_that_cannot_read_the_row_is_an_error() {
    let fx = build_fixture().await;
    let unknown = SandboxId(uuid::Uuid::new_v4());
    fx.registry
        .destroy(fx.mint_pass().await, unknown, "test".into())
        .await
        .expect("instrument: an unknown sandbox is a success");
    let pass = fx.mint_pass().await;
    fx.store.pool().close().await;
    let outcome = fx.registry.destroy(pass, unknown, "test".into()).await;
    assert!(
        matches!(outcome, Err(SandboxError::Storage(_))),
        "{outcome:?}"
    );
}
