// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for the native Linux sandbox backend
//! ([`NativeLinuxBackend`]).
//!
//! These tests drive the backend end-to-end: real `Store`, real
//! `AuditLog`, real `IdentityStore`, real `CapabilityEngineImpl`,
//! real `BrokerImpl` (memory backend), real libcontainer.
//!
//! Each test gates on a runtime probe ([`should_skip`]) that
//! checks the kernel features the backend depends on (user
//! namespaces, cgroup v2). When any prerequisite is missing —
//! typically inside a toolbox container without nested
//! user-namespaces, or on a host where AppArmor blocks
//! unprivileged user-ns — the test prints a clear "skipping"
//! reason and returns successfully, or fails when
//! `PROXENOS_REQUIRE_LIVE_SANDBOX` is set. A build that embeds no
//! base image does the same.
//!
//! The fixture unpacks the base image embedded in this test binary into a
//! TempDir, so each test runs against a private copy of the rootfs its own
//! build embedded. `PROXENOS_PREBUILT_BASE_IMAGE` acts when the tests are BUILT:
//! `build.rs` embeds the `proxenos-base-image.tar.zst` it names instead of
//! building one (useful in environments without podman), and cargo rebuilds
//! when the variable changes. Setting it for an already built test binary
//! changes nothing.

#![cfg(target_os = "linux")]

use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    AllowedDestination, CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
    CheckContext, DnsHostPattern, NetworkPolicy, Protocol,
};
use proxenos_credentials::BrokerImpl;
use proxenos_credentials::backend::MemoryBackend;
use proxenos_identity::{ClientInfo, IdentityStore, OsUserInfo, SqliteIdentityStore};
use proxenos_sandbox::SandboxStore;
use proxenos_sandbox::attribution::Attribution;
use proxenos_sandbox::backend::native_linux::NativeLinuxBackendDeps;
use proxenos_sandbox::backend::{NativeLinuxBackend, NativeSandboxBackend};
use proxenos_sandbox::egress::EgressProxy;
use proxenos_sandbox::record::SandboxRecord;
use proxenos_sandbox::sandbox::{Sandbox, SandboxKind};
use proxenos_sandbox::spec::{
    EnvEntry, NetworkingMode, ResourceLimits, SandboxKindRequest, SandboxSpec, WasiFeatures,
};
use proxenos_store::Store;
use proxenos_types::{CapabilityId, SandboxId, SessionId, UserId};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

/// `cargo test` runs test fns in parallel by default, but each create-dependent
/// test here spawns a REAL container, and the rootless systemd-user manager
/// cannot reliably handle many concurrent transient-scope creations over dbus:
/// at `--test-threads=4` the suite wedged ~1-in-6 (the exec tests hang), and
/// only `--test-threads=1` was wedge-free. The wedge is inherent to CONCURRENT
/// scope creation, so we serialize the integration tests through a process-wide
/// async mutex — container creation never overlaps, making `cargo test` (any
/// `--test-threads`) reliable. `tokio`'s `Mutex` does NOT poison on panic, so a
/// failing test still releases it. See docs/future/0009.
static SERIAL: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

async fn serial_guard() -> tokio::sync::MutexGuard<'static, ()> {
    SERIAL.lock().await
}

/// Returns `Some(reason)` when the current environment cannot run
/// libcontainer-based sandboxes; the caller skips the test. The reason is
/// the first refusal `create` itself would return here: the skip and the
/// refusal read ONE predicate (`host_posture::classify`), so a host the
/// backend refuses is skipped with its fix, and a host it admits is tested.
///
/// Not a pure predicate: under `PROXENOS_REQUIRE_LIVE_SANDBOX` (ci.yml's
/// `linux` job) a refused host FAILS the calling test instead of skipping it,
/// as the daemon suites' `common::kernel_skip_reason` does, so a misprovisioned
/// runner (no session bus, no `busctl`, ...) can never pass by skipping.
#[track_caller]
fn should_skip() -> Option<&'static str> {
    use proxenos_sandbox::backend::host_posture::{classify, probe};
    let root = rustix::process::getuid().is_root();
    let reason = classify(&probe::host_facts(root))
        .refusals
        .first()
        .map(|r| r.describe());
    if let Some(why) = reason {
        assert!(
            std::env::var_os("PROXENOS_REQUIRE_LIVE_SANDBOX").is_none(),
            "PROXENOS_REQUIRE_LIVE_SANDBOX is set, but this host refuses container sandboxes: {why}"
        );
    }
    reason
}

/// A live test gives up here: a failure under `PROXENOS_REQUIRE_LIVE_SANDBOX`
/// (ci.yml's `linux` job), else a `skipping <test>: DEFERRED[live-sandbox]:
/// <why>` line. The daemon suites' `common::defer_live_sandbox` shape, so a
/// host that cannot create or exec in a container never passes by skipping
/// (`future/0299`). The probe tests give up through [`defer_probe`] instead.
#[track_caller]
fn defer_live_sandbox(test: &str, why: &str) {
    let required = std::env::var_os("PROXENOS_REQUIRE_LIVE_SANDBOX").is_some();
    match live_give_up(required, test, why) {
        Ok(line) => eprintln!("{line}"),
        Err(refusal) => panic!("{refusal}"),
    }
}

/// [`defer_live_sandbox`]'s decision: the skip line, or the failure where a
/// live run is `required`.
fn live_give_up(required: bool, test: &str, why: &str) -> Result<String, String> {
    if required {
        Err(format!(
            "PROXENOS_REQUIRE_LIVE_SANDBOX is set, but {test} gave up: {why}"
        ))
    } else {
        Ok(format!("skipping {test}: DEFERRED[live-sandbox]: {why}"))
    }
}

/// `future/0299`: a give-up fails the test where live runs are required, and
/// is a greppable deferral elsewhere.
#[test]
fn a_required_live_give_up_is_a_failure() {
    assert_eq!(
        live_give_up(false, "a_test", "create failed: no"),
        Ok("skipping a_test: DEFERRED[live-sandbox]: create failed: no".to_string())
    );
    assert_eq!(
        live_give_up(true, "a_test", "create failed: no"),
        Err(
            "PROXENOS_REQUIRE_LIVE_SANDBOX is set, but a_test gave up: create failed: no"
                .to_string()
        )
    );
}

/// Unpack the base image this test binary embeds into
/// `<state_dir>/base-image` with proxd's own startup call, and return that
/// rootfs. The image is therefore the one this binary embeds, not the first one
/// found under `target/` (owed/release-readiness/t7/17). In a kept `target/` it
/// can still predate a change to `proto/`, `crates/proxenos-proto` or
/// `Cargo.lock` alone: `build.rs` watches none of them.
///
/// `None` when the build embedded no image (its
/// `PROXENOS_PREBUILT_BASE_IMAGE` named an empty file); under
/// `PROXENOS_REQUIRE_LIVE_SANDBOX` that fails the calling test instead.
fn unpack_embedded_rootfs(state_dir: &Path) -> Option<PathBuf> {
    if proxenos_sandbox::BASE_IMAGE_TARBALL.is_empty() {
        assert!(
            std::env::var_os("PROXENOS_REQUIRE_LIVE_SANDBOX").is_none(),
            "PROXENOS_REQUIRE_LIVE_SANDBOX is set, but this build embeds no base image"
        );
        return None;
    }
    proxenos_sandbox::unpack_if_needed(state_dir).expect("unpack the embedded base image");
    Some(proxenos_sandbox::rootfs_path(state_dir))
}

fn workspace_root() -> Option<PathBuf> {
    let mut here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    while !here.join("Cargo.lock").exists() {
        if !here.pop() {
            return None;
        }
    }
    Some(here)
}

/// Bundle of dependencies the backend needs. Each test owns one;
/// `Drop` of the inner [`TempDir`] tears down the per-test workspace.
#[allow(dead_code)] // Some fields aren't used by every test in this file.
struct Harness {
    _tmp: TempDir,
    state_dir: PathBuf,
    rootfs_path: PathBuf,
    /// The pool every component shares. Tests read rows back through it
    /// rather than opening a second one: a new pool keeps a sqlx maintenance
    /// task alive for its whole life, which `TaskBaseline` would count.
    pool: sqlx::SqlitePool,
    audit: Arc<dyn AuditLog>,
    identity: Arc<dyn IdentityStore>,
    capabilities: Arc<dyn CapabilityEngine>,
    broker: Arc<proxenos_credentials::BrokerImpl>,
    backend: Arc<NativeLinuxBackend>,
    egress: Option<Arc<EgressProxy>>,
}

async fn build_harness() -> Option<Harness> {
    build_harness_inner(false).await
}

/// Like [`build_harness`] but wires a live [`EgressProxy`] that shares
/// the backend's [`Attribution`], so a `DnsAllowList` sandbox's policy
/// is registered at create and unregistered at destroy (v1.0/3.4).
async fn build_egress_harness() -> Option<Harness> {
    build_harness_inner(true).await
}

async fn build_harness_inner(with_egress: bool) -> Option<Harness> {
    build_harness_with(with_egress, None, false).await
}

/// [`build_harness_inner`] with an agent sink wired (gortyn/6.2's
/// container-notice pin needs the `RefusalNotice` the backend hands it).
///
/// `refuse_created`: the BACKEND's audit log refuses the `sandbox.created`
/// append (future/0155's fault); everything else shares the real log.
async fn build_harness_with(
    with_egress: bool,
    agent: Option<Arc<dyn proxenos_sandbox::agent::AgentConnectionSink>>,
    refuse_created: bool,
) -> Option<Harness> {
    let tmp = TempDir::new().unwrap();
    let state_dir = tmp.path().to_path_buf();
    let rootfs_path = unpack_embedded_rootfs(&state_dir)?;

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

    let sandbox_store = Arc::new(SandboxStore::new(pool.clone()));
    let attribution = Arc::new(Attribution::new());

    // Optionally wire a live egress proxy sharing `attribution` so the
    // backend's create/destroy register/unregister the sandbox policy.
    let (egress, egress_socket_path) = if with_egress {
        let path = state_dir.join("egress.sock");
        let proxy = Arc::new(EgressProxy::new(
            capabilities.clone(),
            audit.clone(),
            attribution.clone(),
            sandbox_store.clone(),
        ));
        proxy.bind_uds(&path).await.unwrap();
        (Some(proxy), Some(path))
    } else {
        (None, None)
    };

    let host_uid = rustix::process::getuid().as_raw();
    let host_gid = rustix::process::getgid().as_raw();
    // ADR 0007: the backend binds a real per-sandbox control-channel
    // listener under this dir at create() (the dir is created by the
    // backend); a real container's entrypoint connects to it.
    let backend = Arc::new(NativeLinuxBackend::new(NativeLinuxBackendDeps {
        state_dir: state_dir.clone(),
        rootfs_path: rootfs_path.clone(),
        host_uid,
        host_gid,
        sandbox_socket_dir: state_dir.join("sandbox-sockets"),
        store: sandbox_store,
        audit: if refuse_created {
            Arc::new(crate::lifecycle_parity::RefusesCreated(audit.clone()))
        } else {
            audit.clone()
        },
        attribution,
        broker: broker.clone(),
        egress: egress.clone(),
        egress_socket_path,
        inference: None,
        agent,
        operator_known_hosts: Vec::new(),
        seat_pins: None,
    }));

    Some(Harness {
        _tmp: tmp,
        state_dir,
        rootfs_path,
        pool,
        audit,
        identity,
        capabilities,
        broker,
        backend,
        egress,
    })
}

/// The fixture's rootfs is the image THIS test binary embeds, not the first one
/// found under `target/` (owed/release-readiness/t7/17).
/// `unpack_if_needed` writes `.hash` last, once the embedded image is
/// unpacked. Starts no container, so it needs no [`should_skip`].
#[tokio::test]
async fn the_fixture_unpacks_the_image_this_build_embeds() {
    let Some(harness) = build_harness().await else {
        defer_live_sandbox(
            "the_fixture_unpacks_the_image_this_build_embeds",
            "this build embeds no base image",
        );
        return;
    };
    let unpacked = std::fs::read_to_string(harness.rootfs_path.join(".hash"))
        .expect("the fixture unpacked the embedded image, which records its hash");
    assert_eq!(
        unpacked.trim(),
        proxenos_types::hex(&proxenos_sandbox::embedded_hash())
    );
}

async fn issue_sandbox_lifecycle(
    harness: &Harness,
) -> (
    proxenos_types::UserId,
    proxenos_types::SessionId,
    proxenos_capabilities::CapabilityCheckPass,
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
                name: "native-linux-test".into(),
                version: "0".into(),
                host: "localhost".into(),
            },
        )
        .await
        .unwrap();

    let cap = harness
        .capabilities
        .issue(
            CapabilityGrant::sandbox_lifecycle_all(),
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
            &CapabilityGrant::sandbox_lifecycle_all(),
            CheckContext {
                calling_task: None,
                calling_session: Some(session.id),
                calling_sandbox: None,
                operation_summary: "test.create".into(),
            },
        )
        .await
        .unwrap();

    (user.id, session.id, pass)
}

fn fixture_spec() -> SandboxSpec {
    SandboxSpec {
        kind_requested: SandboxKindRequest::Native,
        limits: ResourceLimits {
            memory_bytes: 128 * 1024 * 1024,
            cpu_millicores: 500,
            pids_max: Some(64),
            wall_time: Duration::from_secs(60),
            wasm_fuel: None,
            wasm_epoch_deadline_ms: None,
        },
        // A long-lived (`--daemon`) sandbox needs its control-channel
        // socket bind-mounted at /run/proxenos/daemon.sock; without it
        // the entrypoint can't connect, exits immediately, and exec /
        // destroy have nothing live to talk to. (One-shot sandboxes omit
        // this and run argv_initial to completion.)
        mounts: vec![proxenos_sandbox::spec::Mount::DaemonSocket],
        env: vec![EnvEntry {
            name: "PROXENOS_TEST".into(),
            value: proxenos_sandbox::spec::EnvValue::Literal("hello".into()),
        }],
        networking: NetworkingMode::None,
        wasm_module: None,
        wasi_features: WasiFeatures {
            preopened_dirs: vec![],
            env_vars: vec![],
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
        label: "native_linux integration test".into(),
        recipe_id: String::new(),
        recipe_content_hash: String::new(),
        name_hint: "test-sandbox".into(),
    }
}

fn dns_policy() -> NetworkPolicy {
    NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("127.0.0.1").unwrap(),
                vec![443],
                vec![Protocol::Https],
            )
            .unwrap(),
        ],
        false,
        false,
        None,
    )
    .unwrap()
}

/// v1.0/3.4: `create()` registers a `DnsAllowList` sandbox's
/// egress policy with the proxy, and `destroy()` unregisters it. The
/// assertions are timing-independent: `create` registers before
/// returning, nothing unregisters in between (the supervisor's
/// unobserved-exit path leaves the registry alone), and `destroy`
/// unregisters up front.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn egress_policy_registered_on_create_unregistered_on_destroy() {
    let _serial = serial_guard().await;
    if let Some(reason) = should_skip() {
        defer_live_sandbox(
            "egress_policy_registered_on_create_unregistered_on_destroy",
            reason,
        );
        return;
    }
    let Some(harness) = build_egress_harness().await else {
        defer_live_sandbox(
            "egress_policy_registered_on_create_unregistered_on_destroy",
            "this build embeds no base image",
        );
        return;
    };
    let egress = harness
        .egress
        .clone()
        .expect("egress harness wires a proxy");
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;

    let mut spec = fixture_spec();
    spec.networking = NetworkingMode::DnsAllowList(dns_policy());

    // v1.0/3.7: the backend now registers the authorizing `NetworkPolicy`
    // capability (not the `SandboxLifecycle` pass) with the egress proxy.
    // Mint one bound to the same session the sandbox is created under.
    let np_cap = harness
        .capabilities
        .issue(
            CapabilityGrant::NetworkPolicy(dns_policy()),
            CapabilityBinding::Session(session_id),
            user_id,
            session_id,
            Some(time::OffsetDateTime::now_utc() + time::Duration::hours(1)),
            "test.network_policy".into(),
        )
        .await
        .unwrap();

    let sandbox = match harness
        .backend
        .create(
            pass,
            spec,
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap.id),
                ssh_dial: None,
            },
        )
        .await
    {
        Ok(s) => s,
        Err(e) => {
            defer_live_sandbox(
                "egress_policy_registered_on_create_unregistered_on_destroy",
                &format!("backend.create failed: {e}"),
            );
            return;
        }
    };

    assert!(
        egress.is_registered(sandbox.id).await,
        "egress policy should be registered immediately after create"
    );

    let (_u, _s, pass_destroy) = issue_sandbox_lifecycle(&harness).await;
    harness
        .backend
        .destroy(pass_destroy, sandbox.id, "test cleanup".into())
        .await
        .unwrap();

    assert!(
        !egress.is_registered(sandbox.id).await,
        "egress policy should be unregistered after destroy"
    );
}

/// future/0214 clause-1 evidence, LIVE on the container tier: a CONNECT the
/// sandbox's policy refuses writes `/run/proxenos/egress-refusal`, and the
/// guest reads exactly one notice line through the read-only control-dir
/// bind — `group=unlisted reason=destination_not_in_policy` with its gloss —
/// that never names the refused host.
///
/// The host is a syntactically valid name outside the policy, so the proxy
/// refuses it on POLICY (step 5), never on DNS. The guest's curl reaches the
/// proxy through the `HTTPS_PROXY` the backend injects, and prints the exact
/// status line under `-v` (its own error message drops the line's phrase).
///
/// Prerequisites (without one, the test gives up through
/// [`defer_live_sandbox`]: a failure under its switch): a host the container
/// tier admits ([`should_skip`]), and an embedded base image with curl
/// (`assets/base-image/Containerfile`) and an entrypoint from this tree.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_connect_writes_the_egress_refusal_file_in_the_container() {
    let _serial = serial_guard().await;
    use proxenos_sandbox::ExecCommand;
    if let Some(reason) = should_skip() {
        defer_live_sandbox(
            "a_refused_connect_writes_the_egress_refusal_file_in_the_container",
            reason,
        );
        return;
    }
    let Some(harness) = build_egress_harness().await else {
        defer_live_sandbox(
            "a_refused_connect_writes_the_egress_refusal_file_in_the_container",
            "this build embeds no base image",
        );
        return;
    };
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;

    let mut spec = fixture_spec();
    spec.networking = NetworkingMode::DnsAllowList(dns_policy());
    let np_cap = harness
        .capabilities
        .issue(
            CapabilityGrant::NetworkPolicy(dns_policy()),
            CapabilityBinding::Session(session_id),
            user_id,
            session_id,
            Some(time::OffsetDateTime::now_utc() + time::Duration::hours(1)),
            "test.network_policy".into(),
        )
        .await
        .unwrap();

    let sandbox = match harness
        .backend
        .create(
            pass,
            spec,
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap.id),
                ssh_dial: None,
            },
        )
        .await
    {
        Ok(s) => s,
        Err(e) => {
            defer_live_sandbox(
                "a_refused_connect_writes_the_egress_refusal_file_in_the_container",
                &format!("backend.create failed: {e}"),
            );
            return;
        }
    };

    let path = format!(
        "/run/proxenos/{}",
        proxenos_sandbox::egress::EGRESS_REFUSAL_FILENAME
    );
    let backend = harness.backend.clone();
    let (_u2, _s2, exec_pass) = issue_sandbox_lifecycle(&harness).await;
    let result = await_handshake_then(&backend, sandbox.id, Duration::from_secs(10), || async {
        backend
            .exec_in(
                exec_pass,
                sandbox.id,
                ExecCommand {
                    argv: vec![
                        "/bin/sh".into(),
                        "-c".into(),
                        "curl -sv --max-time 20 -o /dev/null https://not-in-policy.example/".into(),
                    ],
                    env: vec![],
                    cwd: None,
                    stdin: None,
                    capture_stdout: true,
                    capture_stderr: true,
                    wall_time: Duration::from_secs(30),
                },
            )
            .await
    })
    .await;
    let Some(result) = result else {
        defer_live_sandbox(
            "a_refused_connect_writes_the_egress_refusal_file_in_the_container",
            "handshake timeout",
        );
        return;
    };
    let report = match result {
        Ok(report) => report,
        Err(e) => {
            defer_live_sandbox(
                "a_refused_connect_writes_the_egress_refusal_file_in_the_container",
                &format!("exec_in failed: {e}"),
            );
            return;
        }
    };
    let stderr = String::from_utf8_lossy(report.stderr.as_deref().unwrap_or_default());
    assert!(
        stderr.lines().any(|l| l.trim_end()
            == "< HTTP/1.1 403 Forbidden (proxenos: destination_not_in_policy; \
                why: /run/proxenos/egress-refusal)"),
        "the refusal names its reason and the file, got exit {:?}, stderr:\n{stderr}",
        report.exit_code
    );

    // The proxy publishes the line before it answers, so it is there now.
    let (code, notice) = sh_in(&harness, sandbox.id, &format!("cat {path}")).await;
    assert_eq!(code, Some(0), "the guest reads {path}");
    assert_eq!(
        notice.lines().count(),
        1,
        "exactly one notice line, got {notice:?}"
    );
    assert!(
        notice.starts_with("proxenos-egress-refusal/1 at="),
        "notice grammar, got {notice:?}"
    );
    assert!(
        notice.contains(" group=unlisted reason=destination_not_in_policy meaning=\""),
        "notice names the group and reason, got {notice:?}"
    );
    assert!(
        !notice.contains("not-in-policy"),
        "the notice must never name the refused host, got {notice:?}"
    );

    let (_u, _s, pass_destroy) = issue_sandbox_lifecycle(&harness).await;
    harness
        .backend
        .destroy(pass_destroy, sandbox.id, "test cleanup".into())
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_destroy_round_trip() {
    let _serial = serial_guard().await;
    if let Some(reason) = should_skip() {
        // Routed through the parity reporter: this test carries the
        // container tier's M6 parity arm, so a skip here means that arm
        // covered nothing (PROXENOS_REQUIRE_LIFECYCLE_PARITY makes it fatal).
        crate::lifecycle_parity::parity_skip("native_linux", reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        crate::lifecycle_parity::parity_skip(
            "native_linux",
            "this build embeds no base image (it was built with \
             PROXENOS_PREBUILT_BASE_IMAGE naming an empty file)",
        );
        return;
    };
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;

    // M6 acceptance: capture BEFORE create so the accept loops this sandbox
    // spawns are outside the baseline.
    let baseline = crate::lifecycle_parity::TaskBaseline::capture().await;
    let spec = fixture_spec();
    let create_result = harness
        .backend
        .create(
            pass,
            spec,
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await;
    let sandbox = match create_result {
        Ok(s) => s,
        Err(e) => {
            let why = format!("backend.create failed (likely a kernel-feature mismatch): {e}");
            crate::lifecycle_parity::parity_skip("native_linux", &why);
            defer_live_sandbox("create_destroy_round_trip", &why);
            return;
        }
    };

    // Confirm the create-time invariants we can check synchronously.
    assert_eq!(
        sandbox.kind,
        proxenos_sandbox::SandboxKind::NativeLinux,
        "sandbox.kind"
    );
    assert!(
        sandbox.terminated_at.is_none(),
        "should be live post-create"
    );

    // Mint a fresh pass for destroy. Because `CapabilityCheckPass`
    // can't be cloned (private fields, single-use semantics from
    // Phase 2's structural-defense design), each backend call needs
    // its own pass minted via the engine.
    let (_u2, _s2, pass_destroy) = issue_sandbox_lifecycle(&harness).await;
    harness
        .backend
        .destroy(pass_destroy, sandbox.id, "test cleanup".into())
        .await
        .unwrap();

    // Read back the persisted record, through the rig's own pool (a second
    // pool would add a task the baseline below does not hold). Nothing checks
    // the rule statically, and nothing needs to: because the baseline is
    // settled, a stray `Store::open` whose pool is still held at the check
    // fails this test on every run where it executes, so its author finds it
    // at once.
    let store = SandboxStore::new(harness.pool.clone());
    let record = store.get_sandbox(sandbox.id).await.unwrap().unwrap();
    assert!(
        record.sandbox.terminated_at.is_some(),
        "expected terminated_at to be populated after destroy"
    );
    // future/0088: destroy closes the row only on an observation — the
    // init was seen dead within the bound, so the reason is the kill.
    assert_eq!(
        record.sandbox.termination_reason,
        Some(proxenos_sandbox::TerminationReason::Killed { signal: 9 }),
        "a confirmed destroy records the observed kill"
    );

    // M6 acceptance (repo-correctness hardening): the cross-backend parity
    // clause. Post-destroy the backend must hold NOTHING for the sandbox.
    crate::lifecycle_parity::assert_torn_down(&*harness.backend, sandbox.id).await;
    baseline.assert_returned("native_linux").await;
}

/// Wait up to `timeout` for the entrypoint to complete its
/// control-channel handshake, then run `op` at once. Returns `Some(result)`
/// on handshake; `None` if the timeout elapsed first (the test then
/// gives up through [`defer_live_sandbox`]).
async fn await_handshake_then<F, Fut, T>(
    backend: &proxenos_sandbox::backend::NativeLinuxBackend,
    sandbox_id: proxenos_types::SandboxId,
    timeout: Duration,
    op: F,
) -> Option<T>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = T>,
{
    let deadline = std::time::Instant::now() + timeout;
    // The handshake installs the channel; until then `exec_in` and `signal`
    // answer `NotFound`.
    while !backend
        .teardown_snapshot(sandbox_id)
        .await
        .live_control_channel
    {
        if std::time::Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    Some(op().await)
}

/// Smoke test for [`NativeLinuxBackend::exec_in`]: long-lived
/// sandbox + exec /bin/echo, assert stdout. Gives up
/// ([`defer_live_sandbox`]) when `exec_in` fails: it returns `NotFound`
/// when no handshake installed a
/// `LiveControlChannel`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exec_in_echo_hello() {
    let _serial = serial_guard().await;
    use proxenos_sandbox::ExecCommand;
    if let Some(reason) = should_skip() {
        defer_live_sandbox("exec_in_echo_hello", reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox("exec_in_echo_hello", "this build embeds no base image");
        return;
    };
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
    let spec = fixture_spec();
    let sandbox = match harness
        .backend
        .create(
            pass,
            spec,
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
    {
        Ok(s) => s,
        Err(e) => {
            defer_live_sandbox("exec_in_echo_hello", &format!("backend.create failed: {e}"));
            return;
        }
    };
    let backend = harness.backend.clone();
    let (_u2, _s2, exec_pass) = issue_sandbox_lifecycle(&harness).await;
    let result = await_handshake_then(&backend, sandbox.id, Duration::from_secs(10), || async {
        backend
            .exec_in(
                exec_pass,
                sandbox.id,
                ExecCommand {
                    argv: vec!["/bin/echo".into(), "hello".into()],
                    env: vec![],
                    cwd: None,
                    stdin: None,
                    capture_stdout: true,
                    capture_stderr: true,
                    wall_time: Duration::from_secs(10),
                },
            )
            .await
    })
    .await;
    let Some(result) = result else {
        defer_live_sandbox("exec_in_echo_hello", "handshake timeout");
        return;
    };
    match result {
        Ok(report) => {
            assert_eq!(report.exit_code, Some(0));
            let stdout = report.stdout.unwrap_or_default();
            assert_eq!(&stdout[..], b"hello\n", "stdout was {:?}", stdout);
        }
        Err(e) => {
            defer_live_sandbox("exec_in_echo_hello", &format!("exec_in failed: {e}"));
        }
    }
}

/// Smoke test for [`NativeLinuxBackend::signal`]: create + signal
/// + assert audit row. Gives up as exec_in_echo_hello does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signal_sent_audited() {
    let _serial = serial_guard().await;
    use proxenos_sandbox::Signal;
    if let Some(reason) = should_skip() {
        defer_live_sandbox("signal_sent_audited", reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox("signal_sent_audited", "this build embeds no base image");
        return;
    };
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
    let spec = fixture_spec();
    let sandbox = match harness
        .backend
        .create(
            pass,
            spec,
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
    {
        Ok(s) => s,
        Err(e) => {
            defer_live_sandbox(
                "signal_sent_audited",
                &format!("backend.create failed: {e}"),
            );
            return;
        }
    };
    let backend = harness.backend.clone();
    let (_u2, _s2, sig_pass) = issue_sandbox_lifecycle(&harness).await;
    let result = await_handshake_then(&backend, sandbox.id, Duration::from_secs(10), || {
        backend.signal(sig_pass, sandbox.id, Signal::Term)
    })
    .await;
    let Some(result) = result else {
        defer_live_sandbox("signal_sent_audited", "handshake timeout");
        return;
    };
    if let Err(e) = result {
        defer_live_sandbox("signal_sent_audited", &format!("signal failed: {e}"));
        return;
    }
    use prost::Message;
    let entries = harness
        .audit
        .query(AuditQuery {
            event_kind: Some("sandbox.signal_sent".to_string()),
            actor_sandbox: Some(sandbox.id),
            ..Default::default()
        })
        .await
        .unwrap();
    let signals: Vec<String> = entries
        .iter()
        .map(|e| {
            proxenos_proto::audit::SandboxSignalSentPayload::decode(e.payload.as_slice())
                .unwrap()
                .signal
        })
        .collect();
    assert_eq!(signals, ["term"], "one audit row for the one signal sent");
}

/// Shared harness for the reconcile tests: real store + audit +
/// identity + capability engine + a `NativeLinuxBackend`, plus a live
/// user/session and an issued `SandboxLifecycle` capability so inserted
/// `sandboxes` rows satisfy their FKs.
struct ReconcileFixture {
    _tmp: TempDir,
    backend: Arc<NativeLinuxBackend>,
    sandbox_store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    user: UserId,
    session: SessionId,
    cap: CapabilityId,
}

async fn reconcile_fixture() -> ReconcileFixture {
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
            username: "reconcile-test".into(),
            display_name: "U".into(),
        })
        .await
        .unwrap();
    let session = identity
        .open_session(
            &user,
            ClientInfo {
                name: "reconcile-test".into(),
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
        attribution,
        broker,
        egress: None,
        egress_socket_path: None,
        inference: None,
        agent: None,
        operator_known_hosts: Vec::new(),
        seat_pins: None,
    }));

    ReconcileFixture {
        _tmp: tmp,
        backend,
        sandbox_store,
        audit,
        user: user.id,
        session: session.id,
        cap: cap.id,
    }
}

/// Insert an active `native_linux` row with the given `backend_handle`
/// and return its id.
async fn insert_active_sandbox(fx: &ReconcileFixture, backend_handle: Option<String>) -> SandboxId {
    let id = SandboxId(uuid::Uuid::new_v4());
    let now = time::OffsetDateTime::now_utc();
    let limits = ResourceLimits {
        memory_bytes: 64 * 1024 * 1024,
        cpu_millicores: 500,
        pids_max: Some(64),
        wall_time: Duration::from_secs(60),
        wasm_fuel: None,
        wasm_epoch_deadline_ms: None,
    };
    let record = SandboxRecord {
        sandbox: Sandbox {
            recipe_content_hash: String::new(),
            id,
            kind: SandboxKind::NativeLinux,
            name: "orphan-test".into(),
            owner_user: fx.user,
            owning_task: None,
            created_by_session: fx.session,
            authorizing_capability: fx.cap,
            created_at: now,
            terminated_at: None,
            termination_reason: None,
            limits,
        },
        spec_payload: vec![],
        limits_payload: vec![],
        wasm_module_id: None,
        backend_handle,
        effective_cpu_millicores: 500,
        label: "orphan".into(),
        network_policy_capability_id: None,
        network_policy_blob: None,
    };
    fx.sandbox_store.insert_sandbox(&record).await.unwrap();
    id
}

/// The `sandbox.orphan_reconciled` reason string recorded for `id`, if
/// any — decoded from the audit payload BLOB.
async fn orphan_reason(audit: &Arc<dyn AuditLog>, id: SandboxId) -> Option<String> {
    use prost::Message;
    let entries = audit
        .query(AuditQuery {
            event_kind: Some("sandbox.orphan_reconciled".to_string()),
            actor_sandbox: Some(id),
            ..Default::default()
        })
        .await
        .unwrap();
    let entry = entries.last()?;
    let payload =
        proxenos_proto::audit::SandboxOrphanReconciledPayload::decode(entry.payload.as_slice())
            .unwrap();
    Some(payload.reason)
}

/// 4.4d / 4.7: a row whose init PID is dead reconciles as `Orphaned`
/// with audit reason `pid_dead`.
#[tokio::test(flavor = "multi_thread")]
async fn reconcile_orphans_dead_pid_as_pid_dead() {
    let _serial = serial_guard().await;
    let fx = reconcile_fixture().await;
    // i32::MAX is above any realistic /proc/sys/kernel/pid_max ceiling
    // (default 4_194_304 ≈ 2^22; i32::MAX ≈ 2^31), so /proc/<i32::MAX>
    // always returns ENOENT.
    let id = insert_active_sandbox(&fx, Some(i32::MAX.to_string())).await;

    let report = fx.backend.reconcile_at_startup().await.unwrap();
    assert!(report.probed >= 1, "expected probed >= 1");
    assert!(report.orphaned_terminated >= 1, "expected >= 1 orphaned");

    let row = fx.sandbox_store.get_sandbox(id).await.unwrap().unwrap();
    assert!(row.sandbox.terminated_at.is_some());
    assert!(matches!(
        row.sandbox.termination_reason,
        Some(proxenos_sandbox::sandbox::TerminationReason::Orphaned)
    ));
    assert_eq!(
        orphan_reason(&fx.audit, id).await.as_deref(),
        Some("pid_dead")
    );
}

/// 4.7 orphan-all: a survivor whose init PID is alive but whose
/// libcontainer state is absent (no real container backs the row)
/// reconciles as `Orphaned` with audit reason `backend_unreachable`.
///
/// R14 (repo-correctness hardening): the PID here is a child THIS TEST
/// owns, not `std::process::id()`. The old form fed the test runner's
/// own pid to the arm that derives a `cgroup.kill` target from
/// `/proc/<pid>/cgroup`, and the doc comment claiming the write was "a
/// no-op (no such cgroup)" was false — the derivation succeeded and
/// wrote `1` to the RUNNER'S real `cgroup.kill`, surviving only
/// because an unprivileged, non-delegated session cannot write that
/// file. Under a delegated subtree, as root, or in a rootful container
/// it SIGKILLs the whole nextest process group.
///
/// This test asserts the reconcile CLASSIFICATION only. The assertion
/// that reconcile refuses a cgroup it cannot prove is its own is the
/// in-crate unit test
/// `native_linux::tests::reconcile_refuses_to_kill_a_cgroup_that_is_not_ours`,
/// which can look at the derived target directly.
#[tokio::test(flavor = "multi_thread")]
async fn reconcile_orphans_alive_survivor_as_backend_unreachable() {
    let _serial = serial_guard().await;
    let fx = reconcile_fixture().await;
    // An alive PID that is NOT backed by libcontainer state, and that
    // this test is responsible for reaping.
    let mut child = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .expect("spawn sleep");
    let child_pid = child.id() as i32;
    let id = insert_active_sandbox(&fx, Some(child_pid.to_string())).await;

    let report = fx.backend.reconcile_at_startup().await.unwrap();
    assert!(report.orphaned_terminated >= 1);

    let row = fx.sandbox_store.get_sandbox(id).await.unwrap().unwrap();
    assert!(matches!(
        row.sandbox.termination_reason,
        Some(proxenos_sandbox::sandbox::TerminationReason::Orphaned)
    ));
    assert_eq!(
        orphan_reason(&fx.audit, id).await.as_deref(),
        Some("backend_unreachable")
    );
    // The unrelated (alive) process was not signalled.
    assert!(PathBuf::from(format!("/proc/{child_pid}")).exists());

    let _ = child.kill();
    let _ = child.wait();
}

/// Enrolls a credential and issues a session handle that may inject it as
/// `MY_SECRET`, so a create registers pending credentials.
async fn issue_env_inject_handle(
    harness: &Harness,
    user_id: UserId,
    session_id: SessionId,
) -> proxenos_types::HandleId {
    use proxenos_capabilities::{CapabilityBinding, CapabilityGrant, CredentialOperation};
    use proxenos_credentials::{Broker, CredentialKind, Secret};
    use std::time::Duration as StdDuration;

    // Mint a CredentialManage capability so the broker's enroll()
    // check passes.
    let manage_cap = harness
        .capabilities
        .issue(
            CapabilityGrant::CredentialManage,
            CapabilityBinding::Session(session_id),
            user_id,
            session_id,
            None,
            "test.cred_manage".into(),
        )
        .await
        .unwrap();
    let manage_pass = harness
        .capabilities
        .check(
            manage_cap.id,
            &CapabilityGrant::CredentialManage,
            CheckContext {
                calling_task: None,
                calling_session: Some(session_id),
                calling_sandbox: None,
                operation_summary: "test.enroll".into(),
            },
        )
        .await
        .unwrap();

    let credential = harness
        .broker
        .enroll(
            manage_pass,
            user_id,
            "test-provider".into(),
            CredentialKind::Generic,
            "test-label".into(),
            vec![],
            Secret::new(b"plaintext-secret-bytes".to_vec()),
            None,
            session_id,
        )
        .await
        .unwrap();

    let use_cap = harness
        .capabilities
        .issue(
            CapabilityGrant::CredentialUse {
                credential_ids: vec![credential.id],
                operations: vec![CredentialOperation::EnvInject("MY_SECRET".into())],
            },
            CapabilityBinding::Session(session_id),
            user_id,
            session_id,
            None,
            "test.cred_use".into(),
        )
        .await
        .unwrap();
    let use_pass = harness
        .capabilities
        .check(
            use_cap.id,
            &CapabilityGrant::CredentialUse {
                credential_ids: vec![credential.id],
                operations: vec![CredentialOperation::EnvInject("MY_SECRET".into())],
            },
            CheckContext {
                calling_task: None,
                calling_session: Some(session_id),
                calling_sandbox: None,
                operation_summary: "test.issue_handle".into(),
            },
        )
        .await
        .unwrap();

    harness
        .broker
        .issue_handle(
            use_pass,
            credential.id,
            None,
            Some(session_id),
            vec![CredentialOperation::EnvInject("MY_SECRET".into())],
            StdDuration::from_secs(60),
            None,
            session_id,
        )
        .await
        .unwrap()
        .id
}

/// 4.4d: replaces the no-op `credential_injection_smoke` from
/// 4.4c-1. Walks the full broker enrollment + handle issuance +
/// sandbox creation path with `EnvValue::Credential` and verifies
/// the create() call completes (or gives up through
/// [`defer_live_sandbox`]).
///
/// Does NOT verify the H.3 create-time invariant (credential bytes
/// never reach the OCI spec / cmdline) — that is enforced
/// deterministically by the `split_env` unit tests in
/// `src/backend/native_linux.rs`. This test stays focused on the
/// happy-path shape of the `EnvValue::Credential` resolution flow.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credential_injection_writes_env() {
    let _serial = serial_guard().await;
    use proxenos_capabilities::CredentialOperation;
    use proxenos_sandbox::spec::{EnvEntry, EnvValue};

    if let Some(reason) = should_skip() {
        defer_live_sandbox("credential_injection_writes_env", reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox(
            "credential_injection_writes_env",
            "this build embeds no base image",
        );
        return;
    };
    let (user_id, session_id, _pass) = issue_sandbox_lifecycle(&harness).await;

    let handle = issue_env_inject_handle(&harness, user_id, session_id).await;

    let mut spec = fixture_spec();
    spec.env = vec![EnvEntry {
        name: "MY_SECRET".into(),
        value: EnvValue::Credential {
            handle_id: handle,
            operation: CredentialOperation::EnvInject("MY_SECRET".into()),
        },
    }];

    let (u2, _s2, sandbox_pass) = issue_sandbox_lifecycle(&harness).await;
    match harness
        .backend
        .create(
            sandbox_pass,
            spec,
            u2,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
    {
        Ok(_) => {
            // Successful injection — credential resolved, env entry
            // constructed, libcontainer accepted the spec. Heap-
            // scrub assertion deferred per CLAUDE.md.
        }
        Err(e) => {
            defer_live_sandbox(
                "credential_injection_writes_env",
                &format!("backend.create failed (likely kernel-feature mismatch): {e}"),
            );
        }
    }
}

/// PRD line 833 heap-scrub mandate (H.3): `create()` adds NO credential
/// plaintext to the daemon's heap, because it never resolves the
/// credential at all. `EnvValue::Credential` entries are deferred — the
/// broker is never called from `create()`; resolution happens only in the
/// post-handshake `CredentialEnv` frame, where the owner task
/// `String::zeroize()`s the in-frame values after its writer's send
/// succeeds (`send_then_scrub`).
///
/// This proves the create-time invariant *deterministically* by observing
/// the broker rather than scanning raw memory: `use_handle_from_sandbox`
/// (the SOLE path that decrypts a credential to plaintext) atomically
/// increments the handle's `use_count`, so a `use_count` that is still 0
/// after `create()` proves no plaintext was ever produced in the daemon at
/// create time. This is strictly stronger than observing the *absence* of
/// bytes — it shows the bytes were never created — and unlike a
/// `/proc/self/mem` differential scan it is immune to parallel-test memory
/// churn AND safe: scanning the live process's address space deadlocks
/// against the concurrent `clone()`/`mmap` activity of the other
/// container-creating tests in this binary (an early scan-based draft hung
/// the suite). The `split_env` unit tests cover the same deferral at the
/// OCI-spec boundary; this adds the live integration check across a real
/// `create()`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credential_bytes_not_added_to_daemon_heap_by_create() {
    let _serial = serial_guard().await;
    use proxenos_capabilities::{CapabilityBinding, CapabilityGrant, CredentialOperation};
    use proxenos_credentials::{Broker, CredentialKind, Secret};
    use proxenos_sandbox::spec::{EnvEntry, EnvValue};
    use std::time::Duration as StdDuration;

    if let Some(reason) = should_skip() {
        defer_live_sandbox(
            "credential_bytes_not_added_to_daemon_heap_by_create",
            reason,
        );
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox(
            "credential_bytes_not_added_to_daemon_heap_by_create",
            "this build embeds no base image",
        );
        return;
    };
    let (user_id, session_id, _pass) = issue_sandbox_lifecycle(&harness).await;

    // A real, deliverable credential. The test never delivers it (the sandbox
    // carries no daemon-socket mount, so the entrypoint never handshakes); the
    // point is that `create()` itself must not resolve it.
    const SECRET: &[u8] = b"proxenos-heapscrub-credential-plaintext";
    let env_name = "HEAP_SECRET";

    // Mint CredentialManage and enroll the secret.
    let manage_cap = harness
        .capabilities
        .issue(
            CapabilityGrant::CredentialManage,
            CapabilityBinding::Session(session_id),
            user_id,
            session_id,
            None,
            "test.cred_manage".into(),
        )
        .await
        .unwrap();
    let manage_pass = harness
        .capabilities
        .check(
            manage_cap.id,
            &CapabilityGrant::CredentialManage,
            CheckContext {
                calling_task: None,
                calling_session: Some(session_id),
                calling_sandbox: None,
                operation_summary: "test.enroll".into(),
            },
        )
        .await
        .unwrap();
    let credential = harness
        .broker
        .enroll(
            manage_pass,
            user_id,
            "test-provider".into(),
            CredentialKind::Generic,
            "heapscrub".into(),
            vec![],
            Secret::new(SECRET.to_vec()),
            None,
            session_id,
        )
        .await
        .unwrap();

    // Mint CredentialUse + issue a handle (the spec references the handle).
    let use_grant = CapabilityGrant::CredentialUse {
        credential_ids: vec![credential.id],
        operations: vec![CredentialOperation::EnvInject(env_name.into())],
    };
    let use_cap = harness
        .capabilities
        .issue(
            use_grant.clone(),
            CapabilityBinding::Session(session_id),
            user_id,
            session_id,
            None,
            "test.cred_use".into(),
        )
        .await
        .unwrap();
    let use_pass = harness
        .capabilities
        .check(
            use_cap.id,
            &use_grant,
            CheckContext {
                calling_task: None,
                calling_session: Some(session_id),
                calling_sandbox: None,
                operation_summary: "test.issue_handle".into(),
            },
        )
        .await
        .unwrap();
    let handle = harness
        .broker
        .issue_handle(
            use_pass,
            credential.id,
            None,
            Some(session_id),
            vec![CredentialOperation::EnvInject(env_name.into())],
            StdDuration::from_secs(60),
            None,
            session_id,
        )
        .await
        .unwrap();

    // Sanity: a freshly-issued handle has never been used.
    assert_eq!(
        handle.use_count, 0,
        "freshly-issued handle should have use_count 0"
    );

    // A spec carrying the credential as an `EnvValue::Credential`, but with NO
    // daemon-socket mount. With no control channel the entrypoint never
    // handshakes, so the post-handshake `CredentialEnv` delivery can NEVER fire
    // — `create()` is the only thing that could resolve the credential, making
    // the `use_count == 0` assertion below deterministic. (A socketed spec would
    // race: delivery resolves the credential and bumps use_count, and on a warm
    // host that can beat the `get_handle` check below.) The socketless
    // container's `--daemon` entrypoint exits immediately for lack of a socket;
    // that is safe here because the file-wide `serial_guard` serializes
    // container creation, so this never overlaps another test's create (the
    // overlap is what wedged the rootless systemd-scope path — docs/future/0009).
    let mut spec = fixture_spec();
    spec.mounts = vec![];
    spec.env = vec![EnvEntry {
        name: env_name.into(),
        value: EnvValue::Credential {
            handle_id: handle.id,
            operation: CredentialOperation::EnvInject(env_name.into()),
        },
    }];

    let (u2, _s2, sandbox_pass) = issue_sandbox_lifecycle(&harness).await;
    let sandbox = match harness
        .backend
        .create(
            sandbox_pass,
            spec,
            u2,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
    {
        Ok(s) => s,
        Err(e) => {
            defer_live_sandbox(
                "credential_bytes_not_added_to_daemon_heap_by_create",
                &format!("backend.create failed (likely kernel-feature mismatch): {e}"),
            );
            return;
        }
    };

    // The invariant: `create()` never invoked the broker, so the handle's
    // use_count is unchanged. `use_handle_from_sandbox` is the only path that
    // decrypts the credential, and it increments use_count — so an unchanged
    // count proves no plaintext was produced in the daemon at create time.
    // With the socketless spec above there is no handshake and thus no
    // post-handshake delivery, so use_count is 0 regardless of timing.
    let after = harness
        .broker
        .get_handle(handle.id)
        .await
        .expect("get_handle")
        .expect("handle should still exist after create");
    assert_eq!(
        after.use_count, 0,
        "create() resolved the credential (use_count={}) — H.3 create-time \
         deferral violated: the broker must not be called from create()",
        after.use_count
    );

    // We intentionally do NOT call destroy() here (the harness drop tears the
    // state dir down, mirroring credential_injection_writes_env): destroying a
    // still-booting credential sandbox can wedge (docs/future/0008), and the
    // create-time invariant this test checks needs only `create()`.
    let _ = &sandbox;
}

// ============================================================
// 4.4c-2: probe-execution-based security tests.
// ============================================================

/// Every way a probe test gives up without running the probe (kernel
/// features, the probe build, the rootfs, `create`, `exec_in`, a kernel
/// too old for the right under test) exits through here: a greppable
/// deferral, and a hard failure where `PROXENOS_REQUIRE_SECCOMP_PROBE`
/// is set. CI's Linux job sets it. These tests are what proves the
/// seccomp and landlock denials, and a skip passes green, so a fixture
/// that stops building (a toolchain change, a lock bump) would otherwise
/// switch them off unseen. Same contract as `PROXENOS_REQUIRE_LANDLOCK`,
/// which keeps `landlock_blocks_etc_write`'s no-landlock deferral.
fn defer_probe(why: &str) {
    assert!(
        std::env::var_os("PROXENOS_REQUIRE_SECCOMP_PROBE").is_none(),
        "PROXENOS_REQUIRE_SECCOMP_PROBE is set, but a probe test did not run the probe: {why}"
    );
    eprintln!("DEFERRED[seccomp-probe-not-run]: {why}");
}

/// Build the static-pie musl `seccomp-probe` test fixture and
/// return the artifact path, or `None` through [`defer_probe`] if
/// it cannot be built (typically: no `x86_64-unknown-linux-musl`
/// target installed for the active toolchain).
///
/// The probe lives at
/// `crates/proxenos-sandbox/tests/fixtures/seccomp-probe/`. It's
/// a standalone crate (not a workspace member) so the workspace
/// acceptance gate doesn't operate on it; we build via
/// `--manifest-path`.
fn build_probe() -> Option<PathBuf> {
    let Some(workspace) = workspace_root() else {
        defer_probe("build_probe: no workspace root above CARGO_MANIFEST_DIR");
        return None;
    };
    let manifest =
        workspace.join("crates/proxenos-sandbox/tests/fixtures/seccomp-probe/Cargo.toml");
    if !manifest.exists() {
        defer_probe(&format!(
            "build_probe: manifest not found at {}",
            manifest.display()
        ));
        return None;
    }
    let status = match std::process::Command::new("cargo")
        .args([
            "build",
            "--target",
            "x86_64-unknown-linux-musl",
            "--release",
            "--manifest-path",
        ])
        .arg(&manifest)
        .status()
    {
        Ok(status) => status,
        Err(e) => {
            defer_probe(&format!("build_probe: could not run cargo: {e}"));
            return None;
        }
    };
    if !status.success() {
        defer_probe(&format!("build_probe: cargo build failed: {status}"));
        return None;
    }
    let probe = workspace.join(
        "crates/proxenos-sandbox/tests/fixtures/seccomp-probe/target/x86_64-unknown-linux-musl/release/seccomp-probe",
    );
    if !probe.exists() {
        defer_probe(&format!(
            "build_probe: artifact not found at {}",
            probe.display()
        ));
        return None;
    }
    Some(probe)
}

/// Bind-mount the probe binary at `/host/seccomp-probe` and
/// `exec_in` it with `subcommand`. Returns the `ExecutionReport`,
/// or `None` through [`defer_probe`] to skip (kernel features
/// missing, build failed, rootfs unavailable, create failed, or
/// the handshake didn't complete).
async fn exec_probe(
    subcommand: &str,
    spec_overrides: impl FnOnce(&mut SandboxSpec),
) -> Option<proxenos_sandbox::ExecutionReport> {
    use proxenos_sandbox::ExecCommand;
    use proxenos_sandbox::spec::Mount;

    if let Some(reason) = should_skip() {
        defer_probe(&format!("probe ({subcommand}): {reason}"));
        return None;
    }
    let probe = build_probe()?;
    let Some(harness) = build_harness().await else {
        defer_probe(&format!(
            "probe ({subcommand}): this build embeds no base image"
        ));
        return None;
    };
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
    let mut spec = fixture_spec();
    spec.mounts.push(Mount::Bind {
        host: probe.clone(),
        guest: PathBuf::from("/host/seccomp-probe"),
        readonly: true,
    });
    spec_overrides(&mut spec);
    let sandbox = match harness
        .backend
        .create(
            pass,
            spec,
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
    {
        Ok(s) => s,
        Err(e) => {
            defer_probe(&format!("probe ({subcommand}): backend.create failed: {e}"));
            return None;
        }
    };
    let backend = harness.backend.clone();
    let (_u2, _s2, exec_pass) = issue_sandbox_lifecycle(&harness).await;
    // Generous handshake wait — the entrypoint must connect +
    // verify nonce + send EntrypointHello before exec_in works.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let result = backend
        .exec_in(
            exec_pass,
            sandbox.id,
            ExecCommand {
                argv: vec!["/host/seccomp-probe".into(), subcommand.to_string()],
                env: vec![],
                cwd: None,
                stdin: None,
                capture_stdout: true,
                capture_stderr: true,
                wall_time: Duration::from_secs(30),
            },
        )
        .await;
    match result {
        Ok(report) => Some(report),
        Err(e) => {
            defer_probe(&format!("probe ({subcommand}): exec_in failed: {e}"));
            None
        }
    }
}

/// 4.4b's seccomp profile must deny `keyctl(2)` with EPERM.
/// Probe exits 0 when EPERM is observed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn seccomp_blocks_keyctl() {
    let _serial = serial_guard().await;
    let Some(report) = exec_probe("keyctl", |_spec| {}).await else {
        return;
    };
    let stderr = String::from_utf8_lossy(report.stderr.as_deref().unwrap_or(&[])).into_owned();
    assert_eq!(
        report.exit_code,
        Some(0),
        "expected probe exit 0 (EPERM observed); stderr: {stderr}"
    );
}

/// The seccomp profile must refuse `clone` with any `CLONE_NEW*` flag
/// (future/0159) while fork, threads and posix_spawn keep working, AS
/// LOADED by libcontainer into a real container sandbox. The probe's rows
/// tell a seccomp refusal (`EPERM`) from the kernel's own (`EINVAL`) without
/// depending on this host's userns policy; its last row is a real nested
/// `clone(CLONE_NEWUSER)`, which a rootless container could otherwise make.
/// This is future/0159's close proof: a profile-shape test alone passes
/// even when libcontainer drops the rule.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn seccomp_blocks_clone_namespace_flags() {
    let _serial = serial_guard().await;
    let Some(report) = exec_probe("clone-ns", |_spec| {}).await else {
        return;
    };
    let stderr = String::from_utf8_lossy(report.stderr.as_deref().unwrap_or(&[])).into_owned();
    assert_eq!(
        report.exit_code,
        Some(0),
        "expected probe exit 0 (every clone row as expected); stderr: {stderr}"
    );
    // The rows, for the record: a pass prints what each clone returned.
    eprintln!("{stderr}");
}

/// A write to the rootfs must be denied. Probe expects EROFS (the
/// read-only rootfs mount, which the kernel checks first) or EACCES (the
/// landlock rule beneath it) when opening `/etc/passwd` for writing; the
/// landlock layer is checked on a writable mount by
/// [`landlock_blocks_dev_create`]. Skipped on
/// kernels too old for landlock V2 (<5.19).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn landlock_blocks_etc_write() {
    let _serial = serial_guard().await;
    if landlock_defers("landlock_blocks_etc_write", false) {
        return;
    }
    let Some(report) = exec_probe("etc-write", |_spec| {}).await else {
        return;
    };
    let stderr = String::from_utf8_lossy(report.stderr.as_deref().unwrap_or(&[])).into_owned();
    assert_eq!(
        report.exit_code,
        Some(0),
        "expected probe exit 0 (EACCES/EROFS observed); stderr: {stderr}"
    );
}

/// `truncate("/etc/passwd", 0)` must be denied: the read-only rootfs mount
/// answers EROFS first, and landlock's `AccessFs::Truncate` (ABI 3 / kernel
/// 6.2) would answer EACCES beneath it. Skipped below kernel 6.2, where the
/// landlock right does not exist.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn landlock_blocks_etc_truncate() {
    let _serial = serial_guard().await;
    if !kernel_at_least(6, 2) {
        defer_probe("landlock_blocks_etc_truncate: kernel < 6.2 (no landlock TRUNCATE)");
        return;
    }
    let Some(report) = exec_probe("etc-truncate", |_spec| {}).await else {
        return;
    };
    let stderr = String::from_utf8_lossy(report.stderr.as_deref().unwrap_or(&[])).into_owned();
    assert_eq!(
        report.exit_code,
        Some(0),
        "expected probe exit 0 (truncate denied with EROFS or EACCES); stderr: {stderr}"
    );
}

/// Landlock enforces on the writable mounts beneath the read-only rootfs:
/// `/dev` is a writable tmpfs, so only the landlock rule on `/` (no
/// `MakeReg`) denies a create there, with `EACCES`. The rootfs probes above
/// now see the mount's `EROFS` first (future/0277), so they no longer
/// exercise landlock; this test does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn landlock_blocks_dev_create() {
    let _serial = serial_guard().await;
    if landlock_defers("landlock_blocks_dev_create", false) {
        return;
    }
    let Some(report) = exec_probe("dev-create", |_spec| {}).await else {
        return;
    };
    let stderr = String::from_utf8_lossy(report.stderr.as_deref().unwrap_or(&[])).into_owned();
    assert_eq!(
        report.exit_code,
        Some(0),
        "expected probe exit 0 (EACCES from landlock); stderr: {stderr}"
    );
}

/// Landlock's `WriteFile` beneath the read-only rootfs: `/proc` is a
/// writable mount, and the sandbox's uid owns `/proc/self/oom_score_adj`, so
/// only the landlock rule on `/` denies a write-open of it, with `EACCES`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn landlock_blocks_proc_write() {
    let _serial = serial_guard().await;
    if landlock_defers("landlock_blocks_proc_write", false) {
        return;
    }
    let Some(report) = exec_probe("proc-write", |_spec| {}).await else {
        return;
    };
    let stderr = String::from_utf8_lossy(report.stderr.as_deref().unwrap_or(&[])).into_owned();
    assert_eq!(
        report.exit_code,
        Some(0),
        "expected probe exit 0 (EACCES from landlock); stderr: {stderr}"
    );
}

/// Landlock's `Truncate` (ABI 3 / kernel 6.2) beneath the read-only rootfs,
/// on the same `/proc` file as [`landlock_blocks_proc_write`]: the rootfs
/// truncate probe now sees the mount's `EROFS` first, so this is where the
/// right is exercised.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn landlock_blocks_proc_truncate() {
    let _serial = serial_guard().await;
    if landlock_defers("landlock_blocks_proc_truncate", true) {
        return;
    }
    let Some(report) = exec_probe("proc-truncate", |_spec| {}).await else {
        return;
    };
    let stderr = String::from_utf8_lossy(report.stderr.as_deref().unwrap_or(&[])).into_owned();
    assert_eq!(
        report.exit_code,
        Some(0),
        "expected probe exit 0 (EACCES from landlock TRUNCATE); stderr: {stderr}"
    );
}

/// The writes Landlock cannot restrict at any ABI, xattrs and inode flags,
/// fail `EROFS` on the shared rootfs (future/0277).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_rootfs_refuses_xattr_and_inode_flag_writes() {
    let _serial = serial_guard().await;
    let Some(report) = exec_probe("rootfs-xattr", |_spec| {}).await else {
        return;
    };
    let stderr = String::from_utf8_lossy(report.stderr.as_deref().unwrap_or(&[])).into_owned();
    assert_eq!(
        report.exit_code,
        Some(0),
        "expected probe exit 0 (EROFS for both); stderr: {stderr}"
    );
}

/// Whether a landlock pin must defer on this host, and the deferral if so:
/// greppable, and a hard failure under `PROXENOS_REQUIRE_LANDLOCK` when no
/// ruleset can be armed at all (the 9p share tests' contract, fc_shares.rs).
/// `truncate`: the pin needs `AccessFs::Truncate` (ABI 3), read from the
/// LSM's own answer, never the kernel version.
fn landlock_defers(test: &str, truncate: bool) -> bool {
    use proxenos_sandbox::backend::host_posture::{LandlockLevel, probe::landlock_level};
    match landlock_level() {
        LandlockLevel::Unavailable => {
            assert!(
                std::env::var_os("PROXENOS_REQUIRE_LANDLOCK").is_none(),
                "PROXENOS_REQUIRE_LANDLOCK is set, but this host cannot arm a landlock \
                 ruleset — refusing to defer {test}"
            );
            eprintln!("DEFERRED[landlock-unenforceable]: {test}");
            true
        }
        LandlockLevel::NoTruncate if truncate => {
            defer_probe(&format!("{test}: landlock ABI < 3 (no TRUNCATE)"));
            true
        }
        _ => false,
    }
}

/// Parse `<major>.<minor>` from `/proc/sys/kernel/osrelease` and compare
/// to a floor. Anything unparseable returns `false`.
fn kernel_at_least(want_major: u32, want_minor: u32) -> bool {
    let Ok(rel) = std::fs::read_to_string("/proc/sys/kernel/osrelease") else {
        return false;
    };
    let mut parts = rel.trim().split('.');
    let major = parts.next().and_then(|s| s.parse::<u32>().ok());
    let minor = parts.next().map(|s| {
        s.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u32>()
            .unwrap_or(0)
    });
    match (major, minor) {
        (Some(maj), Some(min)) => (maj, min) >= (want_major, want_minor),
        _ => false,
    }
}

/// 4.4b's cgroup memory limit must trigger OOM-kill before a 1 GB
/// allocation completes. Probe `memhog` chunks 4 MB at a time; we
/// expect it to be SIGKILL'd long before reaching 1 GB.
///
/// The `ExecutionReport` for an OOM-killed child has
/// `termination = Some(TerminationReason::Killed { signal: 9 })`
/// and `exit_code = None` (the supervisor's per-exec ExitFrame
/// reports signal=9 for SIGKILL). The test asserts on either
/// signal observation OR a non-zero exit, since exact reporting
/// depends on the entrypoint's reaping path.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn memory_limit_terminates() {
    let _serial = serial_guard().await;
    let Some(report) = exec_probe("memhog", |spec| {
        spec.limits.memory_bytes = 64 * 1024 * 1024;
    })
    .await
    else {
        return;
    };
    // Either: process was signal-killed OR exited non-zero.
    // Treat exit_code == Some(0) as failure (probe reached 1 GB).
    let killed_or_failed = !matches!((report.exit_code, &report.termination), (Some(0), None));
    let stderr = String::from_utf8_lossy(report.stderr.as_deref().unwrap_or(&[])).into_owned();
    assert!(
        killed_or_failed,
        "expected OOM-kill or non-zero exit; got exit_code={:?} termination={:?}; stderr: {stderr}",
        report.exit_code, report.termination
    );
}

/// Wall-clock supervisor: a sandbox with `wall_time = 3s` started
/// against the parking entrypoint must be killed by the supervisor
/// task and reach `TerminationReason::WallClockExceeded` within
/// the 6s grace window of this test.
///
/// Generous timing margin (3s wall_time, 6s wait) chosen so the
/// test is robust on slower CI hardware: rootfs inflate +
/// libcontainer fork can hit ~1.5s on cold caches.
///
/// As a free smoke test this also exercises the seccomp profile —
/// the parking entrypoint must not have `clock_nanosleep` denied
/// or `thread::park()` would crash before the wall-clock fires.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wall_clock_terminates() {
    let _serial = serial_guard().await;
    if let Some(reason) = should_skip() {
        defer_live_sandbox("wall_clock_terminates", reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox("wall_clock_terminates", "this build embeds no base image");
        return;
    };
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;

    let mut spec = fixture_spec();
    spec.limits.wall_time = Duration::from_secs(3);
    let create_result = harness
        .backend
        .create(
            pass,
            spec,
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await;
    let sandbox = match create_result {
        Ok(s) => s,
        Err(e) => {
            defer_live_sandbox(
                "wall_clock_terminates",
                &format!("backend.create failed (likely a kernel-feature mismatch): {e}"),
            );
            return;
        }
    };

    // Wait past the 3s wall_time + grace + cleanup; 6s gives a
    // 3-second safety margin on slow CI.
    tokio::time::sleep(Duration::from_secs(6)).await;

    // Read back the persisted record and assert WallClockExceeded.
    let store = SandboxStore::new(harness.pool.clone());
    let record = store
        .get_sandbox(sandbox.id)
        .await
        .unwrap()
        .expect("sandbox row present");
    assert!(
        record.sandbox.terminated_at.is_some(),
        "expected terminated_at to be populated after wall-clock kill"
    );
    assert_eq!(
        record.sandbox.termination_reason,
        Some(proxenos_sandbox::sandbox::TerminationReason::WallClockExceeded),
        "expected WallClockExceeded, got {:?}",
        record.sandbox.termination_reason
    );
}

/// Poll the row until it closes, or `None` at the bound.
async fn await_termination(
    harness: &Harness,
    id: SandboxId,
    bound: Duration,
) -> Option<proxenos_sandbox::sandbox::TerminationReason> {
    let store = SandboxStore::new(harness.pool.clone());
    let deadline = tokio::time::Instant::now() + bound;
    while tokio::time::Instant::now() < deadline {
        let record = store.get_sandbox(id).await.unwrap().expect("row present");
        if record.sandbox.terminated_at.is_some() {
            return record.sandbox.termination_reason;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    None
}

/// future/0086, live: an ORDINARY exit (the entrypoint leaves on a SIGTERM
/// it was sent; the supervisor's pidfd arm observes it) removes the
/// libcontainer state dir, as `destroy()` and the wall-clock arm do. Before
/// the fix the pidfd arm only finalized and `<state_dir>/sandbox-state/<id>`
/// stayed on disk for the daemon's lifetime and across restarts.
///
/// Discrimination: with the state removal dropped from `handle_exited`, the
/// last assertion is red.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_ordinary_exit_leaves_no_container_state() {
    let _serial = serial_guard().await;
    use proxenos_sandbox::Signal;
    if let Some(reason) = should_skip() {
        defer_live_sandbox("an_ordinary_exit_leaves_no_container_state", reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox(
            "an_ordinary_exit_leaves_no_container_state",
            "this build embeds no base image",
        );
        return;
    };
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
    let sandbox = match harness
        .backend
        .create(
            pass,
            fixture_spec(),
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
    {
        Ok(s) => s,
        Err(e) => {
            defer_live_sandbox(
                "an_ordinary_exit_leaves_no_container_state",
                &format!("create failed: {e}"),
            );
            return;
        }
    };
    let state = harness
        .state_dir
        .join("sandbox-state")
        .join(sandbox.id.to_string());
    assert!(
        state.exists(),
        "positive control: libcontainer state exists"
    );

    // The entrypoint signals its own process group and its SIGTERM handler
    // exits: an ordinary exit, not a destroy and not the wall clock.
    let (_u, _s, sig_pass) = issue_sandbox_lifecycle(&harness).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    harness
        .backend
        .signal(sig_pass, sandbox.id, Signal::Term)
        .await
        .expect("the handshaked entrypoint takes the signal");

    assert_eq!(
        await_termination(&harness, sandbox.id, Duration::from_secs(10)).await,
        Some(proxenos_sandbox::sandbox::TerminationReason::Graceful),
        "the supervisor's pidfd arm records the ordinary exit"
    );
    assert!(
        !state.exists(),
        "the ordinary exit must remove {} (future/0086)",
        state.display()
    );
}

/// SIGKILLs `pid` on drop if it is still alive — test hygiene for a red run.
/// The daemon's own kills are cgroup-scoped, but for one: that of an init refused
/// at or before its start (`discard_container`).
struct KillOnDrop(i32);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if proc_alive(self.0)
            && let Some(pid) = rustix::process::Pid::from_raw(self.0)
        {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
    }
}

/// `/proc/<pid>/stat` reads a live (non-zombie) process.
fn proc_alive(pid: i32) -> bool {
    let Ok(stat) = std::fs::read(format!("/proc/{pid}/stat")) else {
        return false;
    };
    let Some(end) = stat.iter().rposition(|b| *b == b')') else {
        return true;
    };
    !matches!(stat.get(end + 2), Some(b'Z' | b'X'))
}

/// future/0155, live: a create whose `sandbox.created` append fails AFTER the
/// container is running, the row inserted, the egress policy registered and
/// the supervisor spawned tears the sandbox down. The caller gets `Err` and
/// never learns the id; pre-fix the container kept running, the row stayed
/// ACTIVE and the policy stayed registered.
///
/// The rollback is `destroy()`'s own gated close: the init is killed and
/// observed dead, the row closes `Killed { 9 }`, the host-side state and the
/// libcontainer state go, and no terminal event is appended.
///
/// Discrimination: with the rollback removed from `create`'s append arm, the
/// row reads ACTIVE and the init is alive.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_created_append_tears_the_container_down() {
    let _serial = serial_guard().await;
    if let Some(reason) = should_skip() {
        defer_live_sandbox("a_failed_created_append_tears_the_container_down", reason);
        return;
    }
    let Some(harness) = build_harness_with(true, None, true).await else {
        defer_live_sandbox(
            "a_failed_created_append_tears_the_container_down",
            "this build embeds no base image",
        );
        return;
    };
    let egress = harness
        .egress
        .clone()
        .expect("egress harness wires a proxy");
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
    let mut spec = fixture_spec();
    spec.networking = NetworkingMode::DnsAllowList(dns_policy());
    let np_cap = harness
        .capabilities
        .issue(
            CapabilityGrant::NetworkPolicy(dns_policy()),
            CapabilityBinding::Session(session_id),
            user_id,
            session_id,
            Some(time::OffsetDateTime::now_utc() + time::Duration::hours(1)),
            "test.network_policy".into(),
        )
        .await
        .unwrap();

    let result = harness
        .backend
        .create(
            pass,
            spec,
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities {
                network_policy: Some(np_cap.id),
                ssh_dial: None,
            },
        )
        .await;
    let rows = SandboxStore::new(harness.pool.clone())
        .list_sandboxes(user_id, true)
        .await
        .unwrap();
    let Some(record) = rows.first() else {
        defer_live_sandbox(
            "a_failed_created_append_tears_the_container_down",
            &format!(
                "create failed before the row existed (a kernel-feature mismatch): {result:?}"
            ),
        );
        return;
    };
    let pid: i32 = record
        .backend_handle
        .as_deref()
        .and_then(|h| h.parse().ok())
        .expect("the row carries the init pid");
    // A red run must not leave a parked container behind on the gate box.
    let _reaper = KillOnDrop(pid);
    let err = result.expect_err("the sandbox.created append was refused");
    assert!(err.to_string().contains("audit append"), "{err}");
    let id = record.sandbox.id;
    assert_eq!(
        record.sandbox.termination_reason,
        Some(proxenos_sandbox::sandbox::TerminationReason::Killed { signal: 9 }),
        "the rollback closes the row on its observation"
    );
    assert!(!proc_alive(pid), "the init must be dead");
    assert!(
        !egress.is_registered(id).await,
        "the egress policy must be released"
    );
    for dir in ["sandbox-state", "sandboxes"] {
        let path = harness.state_dir.join(dir).join(id.to_string());
        assert!(!path.exists(), "{} must be removed", path.display());
    }
    crate::lifecycle_parity::assert_torn_down(&*harness.backend, id).await;
    for kind in [
        "sandbox.created",
        "sandbox.destroyed",
        "sandbox.unexpected_termination",
    ] {
        let entries = harness
            .audit
            .query(AuditQuery {
                since_sequence: None,
                limit: None,
                event_kind: Some(kind.into()),
                actor_user: None,
                actor_session: None,
                actor_task: None,
                actor_sandbox: None,
            })
            .await
            .unwrap();
        assert!(entries.is_empty(), "no {kind} for a rolled-back create");
    }
}

/// owed/release-readiness/t11/03, live: a create whose `pidfd_open` fails
/// AFTER the container is running and its row inserted tears the container
/// down. Pre-fix the `?` returned with the container running unsupervised,
/// the row ACTIVE, the pending nonce and credentials held and the three dirs
/// on disk, until the next start's reconcile.
///
/// The rollback stops the container and closes the row on the stop's
/// observation (`Killed { 9 }`), with no audit entry: the caller gets `Err`
/// and never learns the id.
///
/// Discrimination: with the rollback removed from the pidfd arm (back to `?`),
/// the row reads ACTIVE and the init is alive.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_pidfd_open_tears_the_container_down() {
    use proxenos_capabilities::CredentialOperation;
    use proxenos_sandbox::spec::{EnvEntry, EnvValue};

    let _serial = serial_guard().await;
    if let Some(reason) = should_skip() {
        defer_live_sandbox("a_failed_pidfd_open_tears_the_container_down", reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox(
            "a_failed_pidfd_open_tears_the_container_down",
            "this build embeds no base image",
        );
        return;
    };
    let (owner, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
    // A brokered env entry, so the create registers pending credentials.
    // One user and session own the credential, the pass and the create.
    let handle = issue_env_inject_handle(&harness, owner, session_id).await;
    let mut spec = fixture_spec();
    spec.env = vec![EnvEntry {
        name: "MY_SECRET".into(),
        value: EnvValue::Credential {
            handle_id: handle,
            operation: CredentialOperation::EnvInject("MY_SECRET".into()),
        },
    }];
    harness.backend.fail_pidfd_open_for_tests();

    let result = harness
        .backend
        .create(
            pass,
            spec,
            owner,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await;
    let rows = SandboxStore::new(harness.pool.clone())
        .list_sandboxes(owner, true)
        .await
        .unwrap();
    let Some(record) = rows.first() else {
        defer_live_sandbox(
            "a_failed_pidfd_open_tears_the_container_down",
            &format!(
                "create failed before the row existed (a kernel-feature mismatch): {result:?}"
            ),
        );
        return;
    };
    let pid: i32 = record
        .backend_handle
        .as_deref()
        .and_then(|h| h.parse().ok())
        .expect("the row carries the init pid");
    // A red run must not leave a parked container behind on the gate box.
    let _reaper = KillOnDrop(pid);
    let err = result.expect_err("the pidfd_open was failed");
    assert!(err.to_string().contains("pidfd_open"), "{err}");
    let id = record.sandbox.id;
    assert_eq!(
        record.sandbox.termination_reason,
        Some(proxenos_sandbox::sandbox::TerminationReason::Killed { signal: 9 }),
        "the rollback closes the row on its observation"
    );
    assert!(!proc_alive(pid), "the init must be dead");
    for dir in [
        harness.state_dir.join("sandbox-state").join(id.to_string()),
        harness.state_dir.join("sandboxes").join(id.to_string()),
        harness
            .state_dir
            .join("sandbox-sockets")
            .join(id.to_string()),
    ] {
        assert!(!dir.exists(), "{} must be removed", dir.display());
    }
    // The pending nonce and credentials, among the rest.
    crate::lifecycle_parity::assert_torn_down(&*harness.backend, id).await;
    for kind in [
        "sandbox.created",
        "sandbox.destroyed",
        "sandbox.unexpected_termination",
    ] {
        let entries = harness
            .audit
            .query(AuditQuery {
                since_sequence: None,
                limit: None,
                event_kind: Some(kind.into()),
                actor_user: None,
                actor_session: None,
                actor_task: None,
                actor_sandbox: None,
            })
            .await
            .unwrap();
        assert!(entries.is_empty(), "no {kind} for a rolled-back create");
    }
}

// ============================================================
// gortyn/6.2 P6-9: the container tier's refusal notice, in a REAL container
// (the privileged tier false-passes on macOS; this runs on the Linux gate).
// ============================================================

/// An agent sink that records the `RefusalNotice` the backend hands each
/// sandbox's door — the daemon's door is not under test here, the DELIVERY
/// is: what the door would publish, the guest must read and never write.
#[derive(Default)]
struct NoticeRecordingSink {
    notices: std::sync::Mutex<Vec<(SandboxId, proxenos_sandbox::agent::RefusalNotice)>>,
    /// The doors' queues, held open for the sandboxes' lives (nothing dials
    /// them in this pin).
    queues: std::sync::Mutex<
        Vec<tokio::sync::mpsc::Receiver<proxenos_sandbox::agent::BoxedAgentStream>>,
    >,
}

impl proxenos_sandbox::agent::AgentConnectionSink for NoticeRecordingSink {
    fn available(&self, forward_target: Option<&str>) -> bool {
        forward_target.is_none()
    }

    fn open(
        &self,
        scope: proxenos_sandbox::agent::AgentScope,
        notice: proxenos_sandbox::agent::RefusalNotice,
    ) -> proxenos_sandbox::agent::AgentChannelHandle {
        self.notices.lock().unwrap().push((scope.sandbox, notice));
        let (sender, receiver) = tokio::sync::mpsc::channel(1);
        self.queues.lock().unwrap().push(receiver);
        proxenos_sandbox::agent::AgentChannelHandle::new(
            sender,
            tokio_util::sync::CancellationToken::new(),
        )
    }

    fn open_forward(
        &self,
        _scope: proxenos_sandbox::agent::AgentScope,
        _forward: proxenos_sandbox::agent::AgentForwardScope,
    ) -> proxenos_sandbox::agent::AgentChannelHandle {
        unreachable!("this pin mounts a local agent socket only")
    }
}

/// `sh -c <script>` in `sandbox`, returning `(exit code, stdout)`; stderr
/// is logged (the refused writes' errno is the record's detail).
async fn sh_in(harness: &Harness, sandbox: SandboxId, script: &str) -> (Option<i32>, String) {
    let (_user, _session, pass) = issue_sandbox_lifecycle(harness).await;
    let report = harness
        .backend
        .exec_in(
            pass,
            sandbox,
            proxenos_sandbox::ExecCommand {
                argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
                env: vec![],
                cwd: None,
                stdin: None,
                capture_stdout: true,
                capture_stderr: true,
                wall_time: Duration::from_secs(10),
            },
        )
        .await
        .unwrap_or_else(|e| panic!("exec `{script}` in {sandbox}: {e}"));
    eprintln!(
        "notice pin: `{script}` in {sandbox} → exit {:?}, stderr {:?}",
        report.exit_code,
        String::from_utf8_lossy(report.stderr.as_deref().unwrap_or_default())
    );
    (
        report.exit_code,
        String::from_utf8(report.stdout.unwrap_or_default()).unwrap(),
    )
}

/// P6-9 on the real Linux gate: two container sandboxes with agent mounts
/// each get their OWN notice (no crossing); the guest reads the line the
/// door published through the read-only control-directory bind and can
/// NEVER write it — neither create the file while it is absent (absent =
/// no refusal yet, Q-G) nor overwrite it once present — and a refused
/// write leaves the host's file unchanged.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_container_notice_is_per_sandbox_readable_and_guest_unwritable() {
    let _serial = serial_guard().await;
    if let Some(reason) = should_skip() {
        defer_live_sandbox(
            "the_container_notice_is_per_sandbox_readable_and_guest_unwritable",
            reason,
        );
        return;
    }
    let sink = Arc::new(NoticeRecordingSink::default());
    let Some(harness) = build_harness_with(
        false,
        Some(sink.clone() as Arc<dyn proxenos_sandbox::agent::AgentConnectionSink>),
        false,
    )
    .await
    else {
        defer_live_sandbox(
            "the_container_notice_is_per_sandbox_readable_and_guest_unwritable",
            "this build embeds no base image",
        );
        return;
    };
    let mut sandboxes = Vec::new();
    for _ in 0..2 {
        let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
        let mut spec = fixture_spec();
        spec.mounts
            .push(proxenos_sandbox::spec::Mount::AgentSocket {
                capability_id: Some(CapabilityId(uuid::Uuid::new_v4())),
                forward_target_device_uuid: None,
                forward_capability_id: None,
            });
        let sandbox = harness
            .backend
            .create(
                pass,
                spec,
                user_id,
                None,
                session_id,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await
            .expect("an agent-mounted container sandbox creates");
        sandboxes.push(sandbox.id);
    }
    let notice_of = |id: SandboxId| {
        sink.notices
            .lock()
            .unwrap()
            .iter()
            .find(|(sandbox, _)| *sandbox == id)
            .map(|(_, notice)| notice.clone())
            .expect("the backend handed this sandbox's door its notice")
    };
    let (a, b) = (sandboxes[0], sandboxes[1]);
    let path = proxenos_sandbox::agent::AGENT_GUEST_SOCKET.replace(
        proxenos_sandbox::agent::AGENT_SOCKET_FILENAME,
        proxenos_sandbox::agent::AGENT_REFUSAL_FILENAME,
    );
    assert_eq!(path, "/run/proxenos/agent-refusal");
    // Let both entrypoints finish their control handshakes.
    tokio::time::sleep(Duration::from_secs(3)).await;

    // The guest sees its control directory as a READ-ONLY mount — the
    // boundary the pin is about (landlock's write denial is a second one).
    let (code, mountinfo) = sh_in(&harness, a, "cat /proc/self/mountinfo").await;
    assert_eq!(code, Some(0));
    let options = mountinfo
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .find(|fields| fields.get(4) == Some(&"/run/proxenos"))
        .and_then(|fields| fields.get(5).map(|options| options.to_string()))
        .unwrap_or_else(|| panic!("no /run/proxenos mount in {mountinfo}"));
    assert!(
        options.split(',').any(|option| option == "ro"),
        "/run/proxenos must be mounted read-only, got {options}"
    );

    // Absent until the first refusal, and the guest cannot create it.
    let (code, _) = sh_in(&harness, b, &format!("test ! -e {path}")).await;
    assert_eq!(code, Some(0), "no notice before the first refusal");
    let (code, _) = sh_in(&harness, b, &format!("echo forged > {path}")).await;
    assert_ne!(code, Some(0), "the guest created its own notice");

    let line_a = "proxenos-agent-refusal/1 at=2026-09-30T01:00:00Z reason=key_not_covered key=- \
                  timeout_secs=- meaning=\"no grant lets this sandbox use this key; ask your user\"\n";
    let line_b = "proxenos-agent-refusal/1 at=2026-09-30T01:00:01Z reason=forbidden_type key=- \
                  timeout_secs=- meaning=\"this agent never adds, removes or locks keys; only \
                  listing keys and signing are available\"\n";
    let publish = |id, reason: &str, line: &str| {
        let line = proxenos_sandbox::agent::RefusalLine::shared(reason, line.into());
        let notice = notice_of(id);
        async move { notice.publish(line).await }
    };
    publish(a, "key_not_covered", line_a).await.unwrap();
    publish(b, "forbidden_type", line_b).await.unwrap();
    assert_eq!(
        sh_in(&harness, a, &format!("cat {path}")).await,
        (Some(0), line_a.into())
    );
    assert_eq!(
        sh_in(&harness, b, &format!("cat {path}")).await,
        (Some(0), line_b.into())
    );

    // Present, and still guest-unwritable: overwrite, append, replace.
    for forge in [
        format!("echo forged > {path}"),
        format!("echo forged >> {path}"),
        format!("echo forged > {path}.new && mv {path}.new {path}"),
        format!("rm -f {path}"),
    ] {
        let (code, _) = sh_in(&harness, a, &forge).await;
        assert_ne!(code, Some(0), "the guest wrote its notice: {forge}");
    }
    assert_eq!(
        sh_in(&harness, a, &format!("cat {path}")).await,
        (Some(0), line_a.into())
    );
    let host = harness
        .state_dir
        .join("sandbox-sockets")
        .join(a.to_string())
        .join(proxenos_sandbox::agent::AGENT_REFUSAL_FILENAME);
    assert_eq!(std::fs::read_to_string(host).unwrap(), line_a);
}

/// The cgroup of `sandbox`'s init on the host, read beside the container:
/// libcontainer's state names the init pid. An error is returned, so the caller
/// can destroy the sandbox before it fails.
fn init_cgroup_dir(harness: &Harness, sandbox: SandboxId) -> Result<PathBuf, String> {
    let state = harness
        .state_dir
        .join("sandbox-state")
        .join(sandbox.to_string())
        .join("state.json");
    let state = std::fs::read(state).map_err(|e| format!("libcontainer state.json: {e}"))?;
    let state: serde_json::Value =
        serde_json::from_slice(&state).map_err(|e| format!("state.json: {e}"))?;
    let pid = state["pid"]
        .as_i64()
        .ok_or("state.json names no init pid")?;
    cgroup_dir_of(pid)
}

/// The cgroup folder of the process `pid`.
fn cgroup_dir_of(pid: i64) -> Result<PathBuf, String> {
    let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup"))
        .map_err(|e| format!("the cgroup of init {pid}: {e}"))?;
    let rel = cgroup
        .lines()
        .find_map(|l| l.strip_prefix("0::"))
        .ok_or("no cgroup v2 line")?;
    Ok(Path::new("/sys/fs/cgroup").join(rel.trim_start_matches('/')))
}

/// One file of that cgroup, trimmed; `None` when the cgroup has no such file.
fn read_init_cgroup(
    harness: &Harness,
    sandbox: SandboxId,
    file: &str,
) -> Result<Option<String>, String> {
    let path = init_cgroup_dir(harness, sandbox)?.join(file);
    match std::fs::read_to_string(&path) {
        Ok(s) => Ok(Some(s.trim().to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("read {}: {e}", path.display())),
    }
}

/// T7 batch (b) on the container tier, one sandbox:
/// - future/0192: the entrypoint (PID 1 of the container's PID namespace)
///   collects an orphan, so its `/proc` entry goes away instead of staying a
///   zombie;
/// - future/0181: the container's cgroup has no swap past its memory limit
///   (`memory.swap.max` reads 0, read beside the container from the host).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_container_init_reaps_orphans_and_has_no_swap() {
    let _serial = serial_guard().await;
    const TEST: &str = "the_container_init_reaps_orphans_and_has_no_swap";
    if let Some(reason) = should_skip() {
        defer_live_sandbox(TEST, reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox(TEST, "this build embeds no base image");
        return;
    };
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
    let sandbox = match harness
        .backend
        .create(
            pass,
            fixture_spec(),
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
    {
        Ok(s) => s,
        Err(e) => {
            defer_live_sandbox(TEST, &format!("create failed: {e}"));
            return;
        }
    };
    tokio::time::sleep(Duration::from_secs(3)).await;

    // Read and probe, then destroy, then assert: a failing assertion leaks no
    // container.
    let swap_max = read_init_cgroup(&harness, sandbox.id, "memory.swap.max");
    let (_, orphan) = sh_in(
        &harness,
        sandbox.id,
        "sleep 1 </dev/null >/dev/null 2>&1 & echo $!",
    )
    .await;
    let orphan = orphan.trim().to_string();
    let (_, probe) = sh_in(
        &harness,
        sandbox.id,
        &format!(
            "sleep 4; if [ -e /proc/{orphan} ]; then echo \"PRESENT $(cut -d' ' -f3 /proc/{orphan}/stat)\"; else echo GONE; fi"
        ),
    )
    .await;
    let (_u, _s, pass) = issue_sandbox_lifecycle(&harness).await;
    harness
        .backend
        .destroy(pass, sandbox.id, "test done".into())
        .await
        .expect("destroy");

    // future/0181.
    if proxenos_sandbox::backend::host_has_cgroup_swap_accounting() {
        assert_eq!(
            swap_max,
            Ok(Some("0".into())),
            "the container must not swap past its memory limit (memory.swap.max)"
        );
    } else {
        // No per-cgroup swap accounting on this host: no cgroup has the file,
        // proxd sets no swap ceiling, and the limit caps RAM only.
        assert_eq!(
            swap_max,
            Ok(None),
            "a host the probe calls swap-accounting-free still has memory.swap.max"
        );
        eprintln!("the host has no per-cgroup swap accounting: no memory.swap.max, as expected");
    }

    // future/0192.
    assert!(
        orphan.parse::<u32>().is_ok(),
        "the orphan's pid: {orphan:?}"
    );
    assert_eq!(
        probe.trim(),
        "GONE",
        "orphan {orphan} must be reaped by the container's PID 1"
    );
}

/// Every limit a container asks for is in its cgroup, read from the host: the
/// memory, CPU and task ceilings each reach the kernel through libcontainer and
/// libcgroups, whose drivers change between versions
/// (`owed/release-readiness/t7/03`), and a sandbox that lost one would still
/// run. A failed create fails the test: a refused limit is the regression.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_containers_limits_reach_its_cgroup() {
    let _serial = serial_guard().await;
    const TEST: &str = "a_containers_limits_reach_its_cgroup";
    if let Some(reason) = should_skip() {
        defer_live_sandbox(TEST, reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox(TEST, "this build embeds no base image");
        return;
    };
    let spec = fixture_spec();
    let limits = spec.limits;
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
    let sandbox = harness
        .backend
        .create(
            pass,
            spec,
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .unwrap_or_else(|e| panic!("{TEST}: create: {e}"));

    // Read everything, then destroy, then assert: a failing assertion leaks
    // no container.
    let read = |file: &str| read_init_cgroup(&harness, sandbox.id, file);
    let (memory, cpu, pids) = (read("memory.max"), read("cpu.max"), read("pids.max"));
    let (_u, _s, pass) = issue_sandbox_lifecycle(&harness).await;
    harness
        .backend
        .destroy(pass, sandbox.id, "test done".into())
        .await
        .expect("destroy");

    assert_eq!(
        memory,
        Ok(Some(limits.memory_bytes.to_string())),
        "memory.max"
    );
    // `<quota> <period>` in microseconds. The spec sets a period of 100000
    // (`oci_spec::build_resources`), and 1000 millicores are one full period.
    assert_eq!(
        cpu,
        Ok(Some(format!(
            "{} 100000",
            u64::from(limits.cpu_millicores) * 100
        ))),
        "cpu.max"
    );
    assert_eq!(
        pids,
        Ok(Some(
            limits.pids_max.expect("the fixture sets one").to_string(),
        )),
        "pids.max"
    );
}

/// Lower this process's soft limit on open files to zero, and restore it after
/// `time`: until then every open fails with `EMFILE`. Files already open stay
/// open. nextest gives each test its own process, so no other test meets it.
fn open_no_file_for(time: Duration) {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let before = getrlimit(Resource::Nofile);
    setrlimit(
        Resource::Nofile,
        Rlimit {
            current: Some(0),
            maximum: before.maximum,
        },
    )
    .expect("lower the limit on open files");
    std::thread::spawn(move || {
        std::thread::sleep(time);
        setrlimit(Resource::Nofile, before).expect("restore the limit on open files");
    });
}

/// A create whose init is not in the sandbox's own cgroup, whose cgroup cannot be
/// read, or whose start fails leaves no process, folder or row. The kernel cannot
/// be made to refuse the move here, so a seam answers for the read; the init
/// itself is a real one.
///
/// The last two run while this process can open no file, one way for a read of
/// `/proc` and for libcontainer's start to fail. libcontainer's own kill sends
/// nothing then.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_container_that_is_not_started_leaves_nothing() {
    let _serial = serial_guard().await;
    const TEST: &str = "a_container_that_is_not_started_leaves_nothing";
    if let Some(reason) = should_skip() {
        defer_live_sandbox(TEST, reason);
        return;
    }
    type Answer = fn(i32) -> Option<PathBuf>;
    let foreign: Answer = |_| Some(PathBuf::from("/sys/fs/cgroup"));
    let unreadable: Answer = |_| {
        open_no_file_for(Duration::from_millis(300));
        None
    };
    let own_then_no_file: Answer = |pid| {
        let own = cgroup_dir_of(pid.into()).expect("the init's own cgroup");
        open_no_file_for(Duration::from_millis(300));
        Some(own)
    };
    for (answer, want) in [
        (foreign, "not in its own cgroup"),
        (unreadable, "could not be read"),
        (own_then_no_file, "libcontainer start"),
    ] {
        let Some(harness) = build_harness().await else {
            defer_live_sandbox(TEST, "this build embeds no base image");
            return;
        };
        let asked = Arc::new(std::sync::Mutex::new(None));
        let seen = asked.clone();
        harness.backend.read_init_cgroup_with_for_tests(move |pid| {
            *seen.lock().unwrap() = Some(pid);
            answer(pid)
        });
        let (owner, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
        let result = harness
            .backend
            .create(
                pass,
                fixture_spec(),
                owner,
                None,
                session_id,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await;
        // By now files can be opened again, or no look at `/proc` below counts.
        tokio::time::sleep(Duration::from_millis(400)).await;
        let asked = *asked.lock().unwrap();
        // A red run must not leave a container behind on the gate box.
        let _reaper = asked.map(KillOnDrop);
        let err = match result {
            Ok(sandbox) => {
                let (_u, _s, pass) = issue_sandbox_lifecycle(&harness).await;
                harness
                    .backend
                    .destroy(pass, sandbox.id, "test done".into())
                    .await
                    .expect("destroy");
                panic!("{want}: the container was started");
            }
            Err(err) => err,
        };
        let Some(pid) = asked else {
            defer_live_sandbox(TEST, &format!("create failed before the check: {err}"));
            return;
        };
        assert!(!proc_alive(pid), "{want}: init {pid} must be dead: {err}");
        assert!(err.to_string().contains(want), "{want}: {err}");
        for dir in ["sandbox-state", "sandboxes", "sandbox-sockets"] {
            let left = std::fs::read_dir(harness.state_dir.join(dir))
                .map(|entries| entries.count())
                .unwrap_or(0);
            assert_eq!(left, 0, "{want}: {dir} must be empty");
        }
        let rows = SandboxStore::new(harness.pool.clone())
            .list_sandboxes(owner, true)
            .await
            .unwrap();
        assert!(rows.is_empty(), "{want}: no row");
    }
}

/// One socket as a bind source is refused at create, reached directly, through
/// a symbolic link, or below a folder without search permission. libcontainer
/// 0.6.0 failed such a create; 0.7.0 can mount a socket.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_single_socket_file_is_refused_as_a_bind_source() {
    use std::os::unix::fs::PermissionsExt as _;
    let _serial = serial_guard().await;
    const TEST: &str = "a_single_socket_file_is_refused_as_a_bind_source";
    if let Some(reason) = should_skip() {
        defer_live_sandbox(TEST, reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox(TEST, "this build embeds no base image");
        return;
    };
    let dir = TempDir::new().expect("tempdir");
    let socket = dir.path().join("one.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).expect("bind the host socket");
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&socket, &link).expect("link to the socket");
    let closed = dir.path().join("closed");
    std::fs::create_dir(&closed).expect("closed folder");
    // Bound while the folder is open; the mode is taken away for each create.
    let hidden = closed.join("one.sock");
    let _hidden = std::os::unix::net::UnixListener::bind(&hidden).expect("bind the hidden socket");
    let set_mode = |mode| {
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(mode)).expect("mode")
    };
    for host in [socket, link, hidden] {
        let mut spec = fixture_spec();
        // Under the guest's own `/tmp` tmpfs, so a create that succeeds leaves
        // no mount point in the shared base image
        // (`owed/release-readiness/t7/01`).
        spec.mounts.push(proxenos_sandbox::spec::Mount::Bind {
            host: host.clone(),
            guest: PathBuf::from("/tmp/one.sock"),
            readonly: true,
        });
        let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
        set_mode(0o000);
        let created = harness
            .backend
            .create(
                pass,
                spec,
                user_id,
                None,
                session_id,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await;
        // Before any assertion, so the temp folder can be removed.
        set_mode(0o700);
        match created {
            Err(proxenos_sandbox::SandboxError::InvalidSpec(why)) => {
                assert!(why.starts_with("bind source "), "{host:?}: {why}");
            }
            Err(other) => panic!("{TEST}: {host:?}: refused for another reason: {other}"),
            Ok(sandbox) => {
                let (_u, _s, pass) = issue_sandbox_lifecycle(&harness).await;
                harness
                    .backend
                    .destroy(pass, sandbox.id, "test done".into())
                    .await
                    .expect("destroy");
                panic!("{TEST}: {host:?} was mounted; it must be refused");
            }
        }
    }
}

/// future/0277's pin. Every container sandbox shares ONE base-image
/// directory, and landlock cannot restrict metadata writes, so before the fix
/// a rootless sandbox's `chmod 000` reached every later sandbox (measured on
/// odin, 2026-10-16). Now the rootfs is a read-only mount in every mode:
/// sandbox A's chmod, chown, utime, truncate and create on the rootfs all fail
/// `EROFS`, and sandbox B and the host see the file unchanged. The harness
/// state dir is a tempdir, so on a `/tmp` tmpfs (`nosuid,nodev`) this also
/// covers the locked-flag source youki 0.6.0's own remount EPERMed on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sandbox_cannot_change_the_shared_rootfs() {
    use std::os::unix::fs::MetadataExt as _;
    let _serial = serial_guard().await;
    const TEST: &str = "a_sandbox_cannot_change_the_shared_rootfs";
    if let Some(reason) = should_skip() {
        defer_live_sandbox(TEST, reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox(TEST, "this build embeds no base image");
        return;
    };
    let target = "/etc/debian_version";
    let on_host = harness.rootfs_path.join(target.trim_start_matches('/'));
    let stat_of = |p: &Path| {
        let m = std::fs::metadata(p).unwrap_or_else(|e| panic!("stat {}: {e}", p.display()));
        (m.mode() & 0o7777, m.uid(), m.mtime())
    };
    let before = stat_of(&on_host);

    // A create failure is the regression this test exists for (a host the
    // read-only mount cannot reach), so it fails rather than skips.
    let mut ids = Vec::new();
    for _ in 0..2 {
        let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
        let sb = harness
            .backend
            .create(
                pass,
                fixture_spec(),
                user_id,
                None,
                session_id,
                proxenos_sandbox::EgressCapabilities::default(),
            )
            .await
            .unwrap_or_else(|e| panic!("{TEST}: create: {e}"));
        ids.push(sb.id);
    }
    tokio::time::sleep(Duration::from_secs(3)).await;

    // Every exec runs first and the sandboxes are destroyed BEFORE any
    // assertion, so a failing ASSERTION leaks no container. A panic in a
    // create, an exec or a destroy still can.
    let (_, mountinfo) = sh_in(
        &harness,
        ids[0],
        "awk '{ print $5, $6 }' /proc/self/mountinfo",
    )
    .await;
    let mut writes = Vec::new();
    for (what, cmd) in [
        ("chmod", format!("chmod 000 {target}")),
        ("chown", format!("chown 0:0 {target}")),
        ("utime", format!("touch -d 2000-01-01T00:00:00Z {target}")),
        ("truncate", format!("truncate -s 0 {target}")),
        ("create", "touch /etc/proxenos-t7e".to_string()),
    ] {
        let (_, out) = sh_in(&harness, ids[0], &format!("{cmd} 2>&1; echo rc=$?")).await;
        writes.push((what, out));
    }
    let (_, seen) = sh_in(
        &harness,
        ids[1],
        &format!("stat -c '%a %u %Y' {target} && cat {target} >/dev/null && echo readable"),
    )
    .await;
    for id in ids {
        let (_u, _s, pass) = issue_sandbox_lifecycle(&harness).await;
        harness
            .backend
            .destroy(pass, id, "test done".into())
            .await
            .expect("destroy");
    }

    // Mount point and per-mount options of every mount the sandbox saw.
    let opts_at = |point: &str| -> Vec<Vec<&str>> {
        mountinfo
            .lines()
            .filter_map(|l| l.split_once(' '))
            .filter(|(p, _)| *p == point)
            .map(|(_, o)| o.split(',').collect())
            .collect()
    };
    let root = opts_at("/");
    assert!(
        root.len() == 1 && root[0].contains(&"ro"),
        "the sandbox must see ONE `/`, mounted read-only; mountinfo:\n{mountinfo}"
    );
    // The recursive clone keeps each submount's own flags.
    assert!(
        opts_at("/sys").iter().all(|o| o.contains(&"ro")) && !opts_at("/sys").is_empty(),
        "/sys stays read-only; mountinfo:\n{mountinfo}"
    );
    for writable in ["/tmp", "/dev"] {
        let o = opts_at(writable);
        assert!(
            o.len() == 1 && o[0].contains(&"rw"),
            "{writable} stays writable; mountinfo:\n{mountinfo}"
        );
    }
    for (what, out) in &writes {
        assert!(
            !out.contains("rc=0") && out.contains("Read-only file system"),
            "sandbox A's {what} on the shared rootfs must fail EROFS; got {out:?}"
        );
    }

    let mut seen = seen.split_whitespace();
    let (mode, uid, mtime) = before;
    assert_eq!(
        (seen.next(), seen.next(), seen.next(), seen.next()),
        (
            Some(format!("{mode:o}").as_str()),
            // The container's uid 0 is the daemon's uid on the host.
            Some("0"),
            Some(mtime.to_string().as_str()),
            Some("readable")
        ),
        "sandbox B must see {target} as the image shipped it (host owner uid {uid})"
    );
    assert_eq!(
        stat_of(&on_host),
        before,
        "the host's copy must be unchanged"
    );
}

/// owed/release-readiness/t7/05: the per-exec wall clock on the container
/// tier (the shared arm, `exec_wall_clock`). Needs a base image built with
/// the per-exec-signal entrypoint.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exec_per_exec_wall_clock() {
    let _serial = serial_guard().await;
    use proxenos_sandbox::ExecCommand;
    if let Some(reason) = should_skip() {
        defer_live_sandbox("exec_per_exec_wall_clock", reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox(
            "exec_per_exec_wall_clock",
            "this build embeds no base image",
        );
        return;
    };
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
    let sandbox = harness
        .backend
        .create(
            pass,
            fixture_spec(),
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a container sandbox");
    let backend = harness.backend.clone();
    let id = sandbox.id;
    let (_u, _s, ready_pass) = issue_sandbox_lifecycle(&harness).await;
    let ready = await_handshake_then(&backend, id, Duration::from_secs(10), || async {
        backend
            .exec_in(
                ready_pass,
                id,
                ExecCommand {
                    argv: vec!["true".into()],
                    env: vec![],
                    cwd: None,
                    stdin: None,
                    capture_stdout: false,
                    capture_stderr: false,
                    wall_time: Duration::from_secs(10),
                },
            )
            .await
    })
    .await;
    assert!(
        matches!(ready, Some(Ok(_))),
        "the container's control channel never came up"
    );
    let harness_ref = &harness;
    crate::exec_wall_clock::assert_per_exec_wall_clock(
        "CONTAINER",
        &harness.audit,
        id,
        &|argv: &'static [&'static str], wall: Duration| {
            Box::pin(async move {
                let (_u, _s, pass) = issue_sandbox_lifecycle(harness_ref).await;
                let fut = harness_ref.backend.exec_in(
                    pass,
                    id,
                    ExecCommand {
                        argv: argv.iter().map(|a| a.to_string()).collect(),
                        env: vec![],
                        cwd: None,
                        stdin: None,
                        capture_stdout: true,
                        capture_stderr: true,
                        wall_time: wall,
                    },
                );
                crate::exec_wall_clock::capped(argv, wall, fut).await
            })
        },
        &|| {
            Box::pin(async move {
                let (_u, _s, pass) = issue_sandbox_lifecycle(harness_ref).await;
                harness_ref
                    .backend
                    .signal(pass, id, proxenos_sandbox::Signal::Kill)
                    .await
                    .map_err(|e| format!("signal: {e:?}"))
            })
        },
    )
    .await;
    let (_u, _s, pass) = issue_sandbox_lifecycle(&harness).await;
    harness
        .backend
        .destroy(pass, id, "test done".into())
        .await
        .unwrap();
}

/// owed/release-readiness/t13/03: a caller's stop on the container tier
/// (the shared arm, `exec_stop`). With PROXENOS_T7_08_SWEEP=1 it also runs
/// the owed t7/08 early-stop measurement.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exec_caller_stop() {
    let _serial = serial_guard().await;
    use proxenos_sandbox::ExecCommand;
    if let Some(reason) = should_skip() {
        defer_live_sandbox("exec_caller_stop", reason);
        return;
    }
    let Some(harness) = build_harness().await else {
        defer_live_sandbox("exec_caller_stop", "this build embeds no base image");
        return;
    };
    let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
    let sandbox = harness
        .backend
        .create(
            pass,
            fixture_spec(),
            user_id,
            None,
            session_id,
            proxenos_sandbox::EgressCapabilities::default(),
        )
        .await
        .expect("create a container sandbox");
    let backend = harness.backend.clone();
    let id = sandbox.id;
    let (_u, _s, ready_pass) = issue_sandbox_lifecycle(&harness).await;
    let ready = await_handshake_then(&backend, id, Duration::from_secs(10), || async {
        backend
            .exec_in(
                ready_pass,
                id,
                ExecCommand {
                    argv: vec!["true".into()],
                    env: vec![],
                    cwd: None,
                    stdin: None,
                    capture_stdout: false,
                    capture_stderr: false,
                    wall_time: Duration::from_secs(10),
                },
            )
            .await
    })
    .await;
    assert!(
        matches!(ready, Some(Ok(_))),
        "the container's control channel never came up"
    );
    let harness_ref = &harness;
    let exec_until = |argv: &'static [&'static str], stop: proxenos_sandbox::ExecStop| {
        Box::pin(async move {
            let (_u, _s, pass) = issue_sandbox_lifecycle(harness_ref).await;
            let fut = harness_ref.backend.exec_in_until(
                pass,
                id,
                ExecCommand {
                    argv: argv.iter().map(|a| a.to_string()).collect(),
                    env: vec![],
                    cwd: None,
                    stdin: None,
                    capture_stdout: true,
                    capture_stderr: true,
                    wall_time: Duration::ZERO,
                },
                stop,
            );
            crate::exec_stop::capped(argv, fut).await
        }) as std::pin::Pin<Box<dyn std::future::Future<Output = _> + Send + '_>>
    };
    crate::exec_stop::assert_exec_stop("CONTAINER", &harness.audit, id, &exec_until).await;
    if std::env::var_os("PROXENOS_T7_08_SWEEP").is_some() {
        crate::exec_stop::measure_early_stop(
            "CONTAINER",
            &harness.audit,
            id,
            &exec_until,
            &[0, 2, 5, 10, 15, 20],
            3,
        )
        .await;
    }
    let (_u, _s, pass) = issue_sandbox_lifecycle(&harness).await;
    harness
        .backend
        .destroy(pass, id, "test done".into())
        .await
        .unwrap();
}
