//! Integration tests for the macOS AVF sandbox backend
//! ([`NativeMacOsVmBackend`]).
//!
//! These tests drive the backend end-to-end: real `Store`, real
//! `AuditLog`, real `IdentityStore`, real `CapabilityEngineImpl`,
//! real `BrokerImpl` (memory backend), and a real AVF VM.
//!
//! ## Gates
//!
//! Each test self-skips on either of two conditions:
//!
//! 1. **Entitlement missing.** The standard `cargo test` test
//!    binary is unsigned, so AVF refuses every `validate()` /
//!    `start()` call with the
//!    `com.apple.security.virtualization`-entitlement error. The
//!    test detects this error string and prints a skip notice.
//!
//! 2. **Boot images missing.** Three env vars must be set:
//!    - `SOLENOID_TEST_KERNEL` — path to a Linux kernel binary
//!    - `SOLENOID_TEST_INITRD` — path to an initrd image
//!    - `SOLENOID_TEST_ROOTDISK` — path to a read-only root disk
//!
//!    Without all three, the test self-skips with a clear notice
//!    pointing at 4.5d's planned embedded-image work.

#![cfg(target_os = "macos")]

use solenoid_audit::{AuditLog, SqliteAuditLog};
use solenoid_capabilities::{
    CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant, CheckContext,
};
use solenoid_credentials::BrokerImpl;
use solenoid_credentials::backend::MemoryBackend;
use solenoid_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
use solenoid_sandbox::SandboxStore;
use solenoid_sandbox::attribution::Attribution;
use solenoid_sandbox::backend::NativeMacOsVmBackend;
use solenoid_sandbox::backend::native_macos_vm::NativeMacOsVmBackendDeps;
use solenoid_sandbox::error::SandboxError;
use solenoid_sandbox::spec::{
    NetworkingMode, ResourceLimits, SandboxKindRequest, SandboxSpec, WasiFeatures,
};
use solenoid_store::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

#[allow(dead_code)] // Some fields aren't used by every test in this file.
struct Harness {
    _tmp: TempDir,
    state_dir: PathBuf,
    audit: Arc<dyn AuditLog>,
    identity: Arc<dyn IdentityStore>,
    capabilities: Arc<dyn CapabilityEngine>,
    broker: Arc<solenoid_credentials::BrokerImpl>,
    backend: Arc<NativeMacOsVmBackend>,
}

/// Locate boot images via the SOLENOID_TEST_* env vars. Returns
/// `None` (and the test self-skips) if any is missing or
/// non-existent.
fn locate_boot_images() -> Option<(PathBuf, PathBuf, PathBuf)> {
    let kernel = std::env::var("SOLENOID_TEST_KERNEL")
        .ok()
        .map(PathBuf::from)?;
    let initrd = std::env::var("SOLENOID_TEST_INITRD")
        .ok()
        .map(PathBuf::from)?;
    let rootdisk = std::env::var("SOLENOID_TEST_ROOTDISK")
        .ok()
        .map(PathBuf::from)?;
    if !kernel.exists() || !initrd.exists() || !rootdisk.exists() {
        return None;
    }
    Some((kernel, initrd, rootdisk))
}

async fn build_harness() -> Option<Harness> {
    let (kernel, initrd, rootdisk) = locate_boot_images()?;
    let tmp = TempDir::new().unwrap();
    let state_dir = tmp.path().to_path_buf();

    let store = Store::open(&state_dir).await.unwrap();
    let pool = store.pool().clone();

    let audit_log = SqliteAuditLog::open(pool.clone()).await.unwrap();
    let audit: Arc<dyn AuditLog> = Arc::new(audit_log);
    let identity_impl = SqliteIdentityStore::new(pool.clone(), audit.clone());
    let identity: Arc<dyn IdentityStore> = Arc::new(identity_impl);

    let engine = CapabilityEngineImpl::new(pool.clone(), audit.clone());
    let capabilities: Arc<dyn CapabilityEngine> = Arc::new(engine);

    let memory_backend = Box::new(MemoryBackend::new());
    let broker_impl = BrokerImpl::new(
        pool.clone(),
        memory_backend,
        capabilities.clone(),
        audit.clone(),
    );
    let broker = Arc::new(broker_impl);

    let sandbox_store = Arc::new(SandboxStore::new(pool));
    let attribution = Arc::new(Attribution::new());
    let backend = Arc::new(NativeMacOsVmBackend::new(NativeMacOsVmBackendDeps {
        state_dir: state_dir.clone(),
        store: sandbox_store,
        audit: audit.clone(),
        attribution,
        broker: broker.clone(),
        guest_kernel: Some(kernel),
        guest_initrd: Some(initrd),
        guest_rootdisk: Some(rootdisk),
    }));

    Some(Harness {
        _tmp: tmp,
        state_dir,
        audit,
        identity,
        capabilities,
        broker,
        backend,
    })
}

async fn issue_sandbox_lifecycle(
    harness: &Harness,
) -> (
    solenoid_types::UserId,
    solenoid_types::SessionId,
    solenoid_capabilities::CapabilityCheckPass,
) {
    use time::OffsetDateTime;

    let user = harness
        .identity
        .get_or_create_local_user(OsUserInfo {
            uid_or_sid: rustix::process::getuid().as_raw().to_string(),
            username: "test-user".into(),
            display_name: "Test User".into(),
        })
        .await
        .unwrap();
    let session = harness
        .identity
        .open_session(
            &user,
            ClientInfo {
                name: "native-macos-vm-test".into(),
                version: "0".into(),
                host: "localhost".into(),
            },
        )
        .await
        .unwrap();

    let cap = harness
        .capabilities
        .issue(
            CapabilityGrant::SandboxLifecycle,
            CapabilityBinding::Session(session.id),
            user.id,
            session.id,
            Some(OffsetDateTime::now_utc() + time::Duration::hours(1)),
            "test.sandbox_lifecycle".into(),
        )
        .await
        .unwrap();

    let pass = harness
        .capabilities
        .check(
            cap.id,
            &CapabilityGrant::SandboxLifecycle,
            CheckContext {
                calling_task: None,
                calling_session: session.id,
                calling_sandbox: None,
                operation_summary: "test.create".into(),
            },
        )
        .await
        .unwrap();

    (user.id, session.id, pass)
}

fn minimal_spec() -> SandboxSpec {
    SandboxSpec {
        kind_requested: SandboxKindRequest::Native,
        limits: ResourceLimits {
            memory_bytes: 512 * 1024 * 1024,
            cpu_millicores: 1000,
            pids_max: None,
            wall_time: Duration::from_secs(60),
            wasm_fuel: None,
            wasm_epoch_deadline_ms: None,
        },
        mounts: Vec::new(),
        env: Vec::new(),
        networking: NetworkingMode::None,
        wasm_module: None,
        wasi_features: WasiFeatures {
            preopened_dirs: Vec::new(),
            env_vars: Vec::new(),
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
        label: "test".into(),
        name_hint: "macos-vm-roundtrip".into(),
    }
}

/// Full create → destroy round trip. Requires a real boot image
/// AND a codesigned test binary. Both gate via self-skip.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vm_create_destroy_round_trip() {
    let Some(harness) = build_harness().await else {
        eprintln!(
            "skipping vm_create_destroy_round_trip: set SOLENOID_TEST_KERNEL, \
             SOLENOID_TEST_INITRD, and SOLENOID_TEST_ROOTDISK to existing files \
             to exercise the full lifecycle. 4.5d's embedded-image work will \
             remove this prerequisite."
        );
        return;
    };
    let (user, session, pass) = issue_sandbox_lifecycle(&harness).await;
    let spec = minimal_spec();

    let sandbox = match harness
        .backend
        .create(pass.clone(), spec, user, None, session)
        .await
    {
        Ok(s) => s,
        Err(SandboxError::Backend(msg)) if msg.contains("com.apple.security.virtualization") => {
            eprintln!(
                "skipping vm_create_destroy_round_trip: test binary lacks the \
                 com.apple.security.virtualization entitlement. Codesign the \
                 test binary (see scripts/codesign-daemon-macos.sh for the recipe \
                 — the same flags apply) to run this test."
            );
            return;
        }
        Err(e) => panic!("create failed unexpectedly: {e}"),
    };

    // Backend handle should be "vm_<cid>" per the create() impl.
    let record = harness
        .backend
        .reconcile_at_startup()
        .await
        .expect("reconcile probe");
    // reconcile_at_startup walks active rows; the just-created row
    // would be marked Orphaned and so would skew this assertion.
    // Instead, just verify the create returned a Sandbox with the
    // expected kind + a sane name.
    assert_eq!(sandbox.kind, solenoid_sandbox::SandboxKind::NativeMacOsVm);
    assert!(sandbox.name.starts_with("macos-vm-roundtrip-"));
    // (reconcile call above also exercises the path for coverage.)
    let _ = record;

    // Tear down. destroy() is idempotent so a second call returns
    // Ok(()) — verify both calls succeed.
    harness
        .backend
        .destroy(pass.clone(), sandbox.id, "test cleanup".into())
        .await
        .expect("destroy");
    harness
        .backend
        .destroy(pass, sandbox.id, "test cleanup (idempotent)".into())
        .await
        .expect("destroy idempotent");
}

/// Without `--macos-guest-*` paths supplied, `create()` returns
/// `FeatureUnsupported` with the documented message. Doesn't
/// require AVF or the entitlement — exercisable on every macOS
/// test run.
#[tokio::test]
async fn create_without_guest_image_paths_returns_feature_unsupported() {
    let tmp = TempDir::new().unwrap();
    let state_dir = tmp.path().to_path_buf();
    let store = Store::open(&state_dir).await.unwrap();
    let pool = store.pool().clone();
    let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
    let identity: Arc<dyn IdentityStore> =
        Arc::new(SqliteIdentityStore::new(pool.clone(), audit.clone()));
    let engine = CapabilityEngineImpl::new(pool.clone(), audit.clone());
    let capabilities: Arc<dyn CapabilityEngine> = Arc::new(engine);
    let broker = Arc::new(BrokerImpl::new(
        pool.clone(),
        Box::new(MemoryBackend::new()),
        capabilities.clone(),
        audit.clone(),
    ));
    let sandbox_store = Arc::new(SandboxStore::new(pool));
    let attribution = Arc::new(Attribution::new());
    let backend = Arc::new(NativeMacOsVmBackend::new(NativeMacOsVmBackendDeps {
        state_dir,
        store: sandbox_store,
        audit,
        attribution,
        broker,
        guest_kernel: None,
        guest_initrd: None,
        guest_rootdisk: None,
    }));

    use time::OffsetDateTime;
    let user = identity
        .get_or_create_local_user(OsUserInfo {
            uid_or_sid: rustix::process::getuid().as_raw().to_string(),
            username: "test-user".into(),
            display_name: "Test User".into(),
        })
        .await
        .unwrap();
    let session = identity
        .open_session(
            &user,
            ClientInfo {
                name: "feature-unsupported-test".into(),
                version: "0".into(),
                host: "localhost".into(),
            },
        )
        .await
        .unwrap();
    let cap = capabilities
        .issue(
            CapabilityGrant::SandboxLifecycle,
            CapabilityBinding::Session(session.id),
            user.id,
            session.id,
            Some(OffsetDateTime::now_utc() + time::Duration::hours(1)),
            "test.sandbox_lifecycle".into(),
        )
        .await
        .unwrap();
    let pass = capabilities
        .check(
            cap.id,
            &CapabilityGrant::SandboxLifecycle,
            CheckContext {
                calling_task: None,
                calling_session: session.id,
                calling_sandbox: None,
                operation_summary: "test.create".into(),
            },
        )
        .await
        .unwrap();

    let res = backend
        .create(pass, minimal_spec(), user.id, None, session.id)
        .await;
    match res {
        Err(SandboxError::FeatureUnsupported(msg)) => {
            assert!(
                msg.contains("--macos-guest-kernel"),
                "FeatureUnsupported message should mention the missing CLI flags: {msg}"
            );
        }
        other => panic!("expected FeatureUnsupported, got {other:?}"),
    }
}
