// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Hermetic tests for [`SandboxRegistryImpl`] (milestone 4.7).
//!
//! These exercise the registry's dispatch surface — kind resolution,
//! the `KindMismatch`/`NotFound` pre-check, `get`/`list` projection,
//! and peer attribution — WITHOUT creating a real sandbox and without the
//! micro-VM tier, so they need no privilege and run on any Linux host.

#![cfg(target_os = "linux")]

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityCheckPass, CapabilityEngine, CapabilityEngineImpl,
    CapabilityGrant, CheckContext,
};
use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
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
/// attribution for `register_vsock`, the capability engine + a live
/// user/session/cap to mint passes).
struct Fixture {
    _tmp: TempDir,
    store: Store,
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
    let store = Store::open(tmp.path()).await.unwrap();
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

    let registry = SandboxRegistryImpl::new(SandboxStore::new(pool.clone()), attribution.clone());

    Fixture {
        _tmp: tmp,
        store,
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
        recipe_id: String::new(),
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
    // absent — never a sandbox of a lesser kind (ADR 0023).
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

/// A create whose kind does not exist, the removed container's number (ADR
/// 0039) or any other, refuses at the registry's door, before any tier is
/// looked up: the same spec as a VM request gets the tier's answer instead.
/// `registry_off_linux.rs` has the twin of this name.
#[tokio::test]
async fn a_container_create_is_refused_before_the_backend_runs() {
    let fx = build_fixture().await;
    let spec = SandboxSpec {
        kind_requested: SandboxKindRequest::Unknown(1),
        ..wasm_spec()
    };
    let egress = proxenos_sandbox::EgressCapabilities::default;
    for number in [1, 99] {
        let err = fx
            .registry
            .create(
                fx.mint_pass().await,
                SandboxSpec {
                    kind_requested: SandboxKindRequest::Unknown(number),
                    ..spec.clone()
                },
                fx.user,
                None,
                fx.session,
                egress(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(&err, SandboxError::InvalidSpec(m) if m == "unknown sandbox kind"),
            "{number}: {err:?}"
        );
    }
    assert!(fx.registry.list(fx.user, true).await.unwrap().is_empty());

    let err = fx
        .registry
        .create(
            fx.mint_pass().await,
            SandboxSpec {
                kind_requested: SandboxKindRequest::NativeVm,
                ..spec
            },
            fx.user,
            None,
            fx.session,
            egress(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(&err, SandboxError::TierUnavailable(_)),
        "instrument: a VM request gets the tier's own answer, got {err:?}"
    );
}

/// No sandbox gets the host's network, and the answer is the same for every
/// kind: the unknown kind, the VM tier that is absent here and the WASM
/// tier would each answer something else.
#[tokio::test]
async fn host_networking_is_refused_at_the_door() {
    let fx = build_fixture().await;
    for kind_requested in [
        SandboxKindRequest::Unknown(1),
        SandboxKindRequest::NativeVm,
        SandboxKindRequest::Wasm,
    ] {
        let spec = SandboxSpec {
            kind_requested,
            networking: NetworkingMode::Host,
            ..wasm_spec()
        };
        let err = fx
            .registry
            .create(
                fx.mint_pass().await,
                spec,
                fx.user,
                None,
                fx.session,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(&err, SandboxError::FeatureUnsupported(m)
                if m == "a sandbox cannot use this computer's own network. Name the hosts \
                         that it may reach in its network policy instead."),
            "{kind_requested:?}: {err:?}"
        );
    }
    assert!(fx.registry.list(fx.user, true).await.unwrap().is_empty());
}

/// HIGH-1/HIGH-2 of the #459 `/tmp`-lens review (2026-10-01) at the
/// registry door, which every backend's create crosses.
///
/// A `:` in a guest path splits the Landlock RW list that the backend joins on
/// `:`, so a tmpfs at `/x:/` would grant landlock RW on `/`; whitespace forges
/// a kernel-command-line token. Every row must be refused typed at the door:
/// for an unknown kind before that refusal, and for `NativeVm` before the tier
/// lookup answers `TierUnavailable` (no Firecracker backend is wired here), so
/// the refusal is the spec's, never the host's. No row is written. The
/// backend's own door has `create_refuses_a_guest_path_that_would_inject`.
#[tokio::test]
async fn create_refuses_a_guest_path_that_would_inject_before_any_backend_runs() {
    use proxenos_sandbox::Mount;

    let fx = build_fixture().await;
    let spec = |kind_requested, mounts| SandboxSpec {
        kind_requested,
        mounts,
        ..wasm_spec()
    };

    let rows = [
        ("/x:/", "':'"),
        ("/x:/usr", "':'"),
        ("/proc", "reserved guest directory /proc"),
        ("/dev/shm", "reserved guest directory /dev"),
        ("/a proxenos.seccomp=off /b", "whitespace"),
        ("/a\u{85}b", "whitespace"),
        ("/a\0b", "control"),
    ];
    for kind in [SandboxKindRequest::Unknown(1), SandboxKindRequest::NativeVm] {
        for (guest, rule) in rows {
            for mount in [
                Mount::Tmpfs {
                    guest: guest.into(),
                    size_bytes: 1 << 20,
                },
                Mount::Bind {
                    host: "/srv/ws".into(),
                    guest: guest.into(),
                    readonly: true,
                },
                Mount::Bind {
                    host: "/srv/ws".into(),
                    guest: guest.into(),
                    readonly: false,
                },
            ] {
                let label = format!("{kind:?} {mount:?}");
                let err = fx
                    .registry
                    .create(
                        fx.mint_pass().await,
                        spec(kind, vec![mount.clone()]),
                        fx.user,
                        None,
                        fx.session,
                        proxenos_sandbox::EgressCapabilities::default(),
                    )
                    .await
                    .unwrap_err();
                assert!(
                    matches!(&err, SandboxError::InvalidSpec(m) if m.contains(rule)),
                    "registry door, {label}: expected the typed refusal naming {rule}, got {err:?}"
                );
            }
        }
    }
    assert!(fx.registry.list(fx.user, true).await.unwrap().is_empty());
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
    let live = fx.record(SandboxKind::NativeLinuxVm, false);
    let dead = fx.record(SandboxKind::NativeLinuxVm, true);
    let live_id = live.sandbox.id;
    fx.sandbox_store.insert_sandbox(&live).await.unwrap();
    fx.sandbox_store.insert_sandbox(&dead).await.unwrap();

    // get projects the stored Sandbox; unknown ids are None.
    let got = fx.registry.get(live_id).await.unwrap().unwrap();
    assert_eq!(got.id, live_id);
    assert_eq!(got.kind, SandboxKind::NativeLinuxVm);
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

/// Without the micro-VM tier a destroy cannot reach a VMM, so a row that is
/// still ACTIVE is an error that says what to do; a closed row keeps the
/// idempotent success (owed/release-readiness/t11/16).
#[tokio::test]
async fn a_destroy_without_the_vm_tier_errs_on_an_active_row_only() {
    for closed in [false, true] {
        let fx = build_fixture().await;
        let rec = fx.record(SandboxKind::NativeLinuxVm, closed);
        fx.sandbox_store.insert_sandbox(&rec).await.unwrap();
        let pass = fx.mint_pass().await;
        let registry = fx.registry.with_vm_tier_absent_reason("no /dev/kvm".into());
        let outcome = registry.destroy(pass, rec.sandbox.id, "test".into()).await;
        if closed {
            assert!(outcome.is_ok(), "a closed row: {outcome:?}");
        } else {
            assert!(
                matches!(&outcome, Err(SandboxError::TierUnavailable(m))
                    if m.contains("no /dev/kvm") && m.contains("restart proxd")),
                "an active row: {outcome:?}"
            );
        }
    }
}

/// A row whose kind has no backend in this build, here a container that an
/// earlier proxd made (ADR 0039): it is listed, every operation on an active
/// one says that it does not apply, the row stays ACTIVE because nobody saw
/// the sandbox end, and destroying a closed one keeps the idempotent success.
#[tokio::test]
async fn a_row_of_a_kind_without_a_backend_is_listed_and_an_active_one_is_never_destroyed() {
    let fx = build_fixture().await;
    let active = fx.record(SandboxKind::NativeLinux, false);
    let closed = fx.record(SandboxKind::NativeLinux, true);
    for rec in [&active, &closed] {
        fx.sandbox_store.insert_sandbox(rec).await.unwrap();
    }
    let id = active.sandbox.id;
    let registry = &fx.registry;
    let attach = proxenos_sandbox::AttachCommand {
        argv: vec!["/bin/true".into()],
        env: vec![],
        cwd: None,
        rows: 0,
        cols: 0,
        term: String::new(),
    };
    let refusals = [
        registry
            .exec_in(fx.mint_pass().await, id, exec_cmd())
            .await
            .unwrap_err(),
        registry
            .attach_in(fx.mint_pass().await, id, attach)
            .await
            .unwrap_err(),
        registry
            .signal(fx.mint_pass().await, id, Signal::Term)
            .await
            .unwrap_err(),
        registry
            .destroy(fx.mint_pass().await, id, "test".into())
            .await
            .unwrap_err(),
    ];
    for err in refusals {
        assert!(
            matches!(
                err,
                SandboxError::KindMismatch {
                    expected: SandboxKind::NativeLinuxVm,
                    actual: SandboxKind::NativeLinux,
                    ..
                }
            ),
            "{err:?}"
        );
    }
    registry
        .destroy(fx.mint_pass().await, closed.sandbox.id, "test".into())
        .await
        .expect("a closed row keeps the idempotent success");
    let live = registry.list(fx.user, false).await.unwrap();
    assert_eq!(live.len(), 1, "{live:?}");
    assert_eq!(live[0].id, id);
}

/// A destroy that cannot read the sandbox's row is an error, never the success
/// that a sandbox which does not exist gets. `registry_off_linux.rs`
/// has the twin.
#[tokio::test]
async fn a_destroy_that_cannot_read_the_row_is_an_error() {
    let fx = build_fixture().await;
    let unknown = SandboxId(Uuid::new_v4());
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

#[tokio::test]
async fn attribute_connection_vsock_consults_shared_attribution() {
    let fx = build_fixture().await;
    let sid = SandboxId(Uuid::new_v4());
    // Register on the shared Attribution; the registry holds a clone of
    // the same Arc, so the mapping is visible through it.
    fx.attribution.register_vsock(4242, sid).await;

    assert_eq!(
        fx.registry.attribute_connection_vsock(4242).await,
        Some(sid)
    );
    assert_eq!(fx.registry.attribute_connection_vsock(999).await, None);
}
