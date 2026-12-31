// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`proxenos_kernel::recipe_launch`] over a real
//! capability engine, audit log, and recipe registry (tempdir SQLite) with
//! a FAKE sandbox registry capturing the create/exec calls — the
//! pre-issuance and resolution are real; only the heavyweight backend is
//! faked (the real-create path is 4.7's live e2e).

use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    AllowedDestination, CapabilityBinding, CapabilityCheckPass, CapabilityEngine,
    CapabilityEngineImpl, CapabilityGrant, CheckContext, CredentialOperation, DnsHostPattern,
    IsolationTier, NetworkPolicy, Protocol, default_templates,
};
use proxenos_credentials::backend::MemoryBackend;
use proxenos_credentials::{Broker, BrokerImpl, CredentialKind, Secret};
use proxenos_identity::{IdentityStore, SqliteIdentityStore};
use proxenos_kernel::harness_folder::HarnessFolderError;
#[cfg(unix)]
use proxenos_kernel::harness_folder::record_collection;
use proxenos_kernel::{
    EnforcePosture, GrantPlane, Kernel, RecipeLaunchError, recipe_launch, recipe_launch_until,
};
use proxenos_proto::audit as audit_proto;
use proxenos_recipes::{
    ApiFlavor, CredentialHandleRef, EndpointConfig, HarnessRecipe, LaunchParams, Lifetime,
    MountRole, RecipeEnvEntry, RecipeId, RecipeMount, RecipeRegistry, SqliteRecipeRegistry,
};
use proxenos_sandbox::backend::control_channel::LiveControlChannel;
use proxenos_sandbox::{
    EgressCapabilities, EnvValue, ExecCommand, ExecutionReport, Mount, NetworkConnectionRow,
    NetworkingMode, ResourceLimits, Sandbox, SandboxError, SandboxKind, SandboxKindRequest,
    SandboxRegistry, Signal,
};
use proxenos_store::Store;
use proxenos_types::{CapabilityId, CredentialId, NodeId, SandboxId, SessionId, TaskId, UserId};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

// =============================================================================
// The fake sandbox registry
// =============================================================================

pub(crate) struct CreateCall {
    spec_env_names: Vec<String>,
    spec_env_values: Vec<(String, String)>,
    /// Credential env entries: `(name, handle_id)` from `EnvValue::Credential`
    /// (v1.0/phase-5). Separate from the literal values; the supervisor resolves
    /// these post-handshake.
    spec_env_credentials: Vec<(String, String)>,
    pub(crate) spec_mounts: Vec<Mount>,
    spec_networking_is_dns_allow_list: bool,
    spec_label: String,
    spec_name_hint: String,
    pub(crate) recipe_content_hash: String,
    pub(crate) recipe_id: String,
    owner: UserId,
    owning_task: Option<TaskId>,
    by_session: SessionId,
    network_policy_cap: Option<CapabilityId>,
    /// gortyn/5.1 P5-1b: the `SshDial` id threaded in-process to the
    /// registry beside the network-policy id.
    ssh_dial_cap: Option<CapabilityId>,
    lifecycle_cap: CapabilityId,
}

/// The checkpoints of a held exec ([`FakeSandboxRegistry::hold_next_exec`]):
/// `entered` once it runs, `stopped` once its stop is cancelled; it returns
/// only after `release`, and `finished` then counts it, so a test can tell
/// an exec awaited to its end from one whose future was dropped.
#[derive(Clone, Default)]
pub(crate) struct ExecHold {
    pub(crate) entered: Arc<tokio::sync::Notify>,
    pub(crate) stopped: Arc<tokio::sync::Notify>,
    pub(crate) release: Arc<tokio::sync::Notify>,
    pub(crate) finished: Arc<std::sync::atomic::AtomicU32>,
    /// The cause the stop fired with.
    pub(crate) cause: Arc<Mutex<Option<proxenos_sandbox::ExecStopCause>>>,
    /// Return a report with the fake's exit code after the release, as an
    /// exec whose exit won the race against the stop does.
    pub(crate) finish_ok: bool,
}

/// The `SandboxError` variant a failing fake create refuses with.
type CreateRefusalKind = fn(String) -> SandboxError;

pub(crate) struct FakeSandboxRegistry {
    pub(crate) creates: Mutex<Vec<CreateCall>>,
    pub(crate) execs: Mutex<Vec<(SandboxId, ExecCommand)>>,
    exec_exit_code: i32,
    /// What each exec prints on stdout and stderr.
    pub(crate) exec_output: Mutex<(Vec<u8>, Vec<u8>)>,
    /// What the next execs answer, one each, before `exec_exit_code` and
    /// `exec_output` apply again.
    exec_answers: Mutex<std::collections::VecDeque<Result<ExecutionReport, SandboxError>>>,
    /// When set, a sandbox's row is closed before its exec answers.
    exec_ends_the_sandbox: Mutex<bool>,
    /// When set, an exec's caller is gone before the exec answers.
    exec_loses_its_caller: Mutex<bool>,
    /// When set, `get` stops this launch and then answers: its caller leaves
    /// while the row is read.
    get_loses_the_caller: Mutex<Option<proxenos_sandbox::ExecStop>>,
    /// How many leading `exec_in` calls report `NotFound` before one
    /// succeeds — models a live backend whose control channel hasn't
    /// completed its handshake yet (a VM still booting). The launch path's
    /// bounded ready-wait must absorb these.
    exec_not_ready_first: Mutex<u32>,
    /// Every sandbox `create` produced (plus any a test planted via
    /// [`Self::insert_sandbox`]) — the backing store for `get`/`list`.
    pub(crate) sandboxes: Mutex<Vec<Sandbox>>,
    /// Recorded `destroy` calls: `(id, reason)`.
    pub(crate) destroys: Mutex<Vec<(SandboxId, String)>>,
    /// Recorded `signal` calls.
    pub(crate) signals: Mutex<Vec<(SandboxId, Signal)>>,
    /// Canned rows `list_recent_network_events` answers with.
    pub(crate) network_events: Mutex<Vec<NetworkConnectionRow>>,
    /// When set, `create` records its call and then fails with this error
    /// (a backend error, or the registry's tier refusal) — a backend failing
    /// AFTER it saw (and, in production, may have registered) the pre-issued
    /// ids (`future/0155`'s shape).
    fail_create: Mutex<Option<(String, CreateRefusalKind)>>,
    /// When set, the next `create` signals the first `Notify` on entry and
    /// waits for the second before returning — a launch held mid-create, so
    /// a concurrent launch meets its in-flight harness-folder reservation.
    create_gate: Mutex<Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>>,
    /// When set, the next exec waits for its caller's stop
    /// (`owed/release-readiness/t13/03`): see [`ExecHold`].
    exec_hold: Mutex<Option<ExecHold>>,
    /// When set, `get` fails — a holder whose row cannot be read.
    fail_get: Mutex<bool>,
    /// `exec_in_until` calls made with the caller's stop already fired
    /// (`owed/release-readiness/t13/03`: a stopped launch never tries again).
    pub(crate) execs_after_stop: std::sync::atomic::AtomicU32,
    /// When set, `attach_in` starts a real attach on this control channel
    /// (`owed/release-readiness/t13/219`), whose far end the test holds.
    attaches: Mutex<Option<AttachSeam>>,
}

/// What the fake starts its attaches on ([`FakeSandboxRegistry::serve_attaches`]).
#[derive(Clone)]
struct AttachSeam {
    channel: LiveControlChannel,
    audit: Arc<dyn AuditLog>,
    /// Holds an attach that has started, before its session is handed back:
    /// `(entered, release)`.
    hold: Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>,
}

/// The exec id of every attach the fake starts.
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) const FAKE_ATTACH_EXEC_ID: i64 = 91;

impl FakeSandboxRegistry {
    pub(crate) fn new(exec_exit_code: i32) -> Self {
        Self {
            creates: Mutex::new(Vec::new()),
            execs: Mutex::new(Vec::new()),
            exec_exit_code,
            exec_output: Mutex::new((b"setup-stdout".to_vec(), b"setup-stderr".to_vec())),
            exec_answers: Mutex::new(std::collections::VecDeque::new()),
            exec_ends_the_sandbox: Mutex::new(false),
            exec_loses_its_caller: Mutex::new(false),
            get_loses_the_caller: Mutex::new(None),
            exec_not_ready_first: Mutex::new(0),
            sandboxes: Mutex::new(Vec::new()),
            destroys: Mutex::new(Vec::new()),
            signals: Mutex::new(Vec::new()),
            network_events: Mutex::new(Vec::new()),
            fail_create: Mutex::new(None),
            create_gate: Mutex::new(None),
            exec_hold: Mutex::new(None),
            fail_get: Mutex::new(false),
            execs_after_stop: std::sync::atomic::AtomicU32::new(0),
            attaches: Mutex::new(None),
        }
    }

    /// Serve every attach from now on over `channel`; with `hold`, park each
    /// one after its program was started and before the door has its session.
    /// (Its callers are the `cfg(unix)` wire tests.)
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn serve_attaches(
        &self,
        channel: LiveControlChannel,
        audit: Arc<dyn AuditLog>,
        hold: Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>,
    ) {
        *self.attaches.lock().unwrap() = Some(AttachSeam {
            channel,
            audit,
            hold,
        });
    }

    /// Hold the next exec until its `stop` is cancelled, then until the
    /// test releases it: a running exec whose caller may go away. (Its
    /// callers are the `cfg(unix)` wire tests.)
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn hold_next_exec(&self, hold: ExecHold) {
        *self.exec_hold.lock().unwrap() = Some(hold);
    }

    /// Queue one exec's answer (see `exec_answers`).
    pub(crate) fn answer_next_exec(&self, answer: Result<ExecutionReport, SandboxError>) {
        self.exec_answers.lock().unwrap().push_back(answer);
    }

    /// Hold the next `create` until `release` is notified; `entered` is
    /// notified once it is inside.
    pub(crate) fn gate_next_create(
        &self,
        entered: Arc<tokio::sync::Notify>,
        release: Arc<tokio::sync::Notify>,
    ) {
        *self.create_gate.lock().unwrap() = Some((entered, release));
    }

    /// Make `get` fail from now on.
    pub(crate) fn fail_gets(&self) {
        *self.fail_get.lock().unwrap() = true;
    }

    /// Stop failing creates (after [`Self::failing_create`]).
    pub(crate) fn stop_failing_create(&self) {
        *self.fail_create.lock().unwrap() = None;
    }

    /// Mark a created sandbox's row terminated, as the backend does on an
    /// observed exit.
    pub(crate) fn terminate(&self, id: SandboxId) {
        for s in self.sandboxes.lock().unwrap().iter_mut() {
            if s.id == id {
                s.terminated_at = Some(OffsetDateTime::now_utc());
            }
        }
    }

    pub(crate) fn failing_create(self, error: &str) -> Self {
        *self.fail_create.lock().unwrap() = Some((error.to_owned(), SandboxError::Backend));
        self
    }

    /// Fail every `create` as a host without the requested isolation tier
    /// does (`TierUnavailable`, the `unavailable` wire code).
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(crate) fn failing_create_unavailable(self, error: &str) -> Self {
        *self.fail_create.lock().unwrap() = Some((error.to_owned(), SandboxError::TierUnavailable));
        self
    }

    pub(crate) fn not_ready_for_first(self, n: u32) -> Self {
        *self.exec_not_ready_first.lock().unwrap() = n;
        self
    }

    /// Plant a sandbox row directly — the cross-user fixture (a
    /// `CapabilityCheckPass` cannot be constructed outside the engine, so
    /// user B's sandbox cannot arrive through `create`). Its only callers
    /// are the `#![cfg(unix)]` wire modules, so it is gated with them —
    /// this file itself compiles on Windows (the NativeVm realization test).
    #[cfg(unix)]
    pub(crate) fn insert_sandbox(&self, s: Sandbox) {
        self.sandboxes.lock().unwrap().push(s);
    }
}

// Test double: the arms recipe_launch never drives are deliberate
// `unimplemented!` stubs (integration binaries have no cfg(test), so the
// workspace `clippy::unimplemented` warn needs this scoped allow).
#[allow(clippy::unimplemented)]
#[async_trait::async_trait]
impl SandboxRegistry for FakeSandboxRegistry {
    async fn create(
        &self,
        pass: CapabilityCheckPass,
        spec: proxenos_sandbox::SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
        egress: EgressCapabilities,
    ) -> Result<Sandbox, SandboxError> {
        let gate = self.create_gate.lock().unwrap().take();
        if let Some((entered, release)) = gate {
            entered.notify_one();
            release.notified().await;
        }
        let sandbox = Sandbox {
            recipe_content_hash: spec.recipe_content_hash.clone(),
            id: SandboxId(Uuid::new_v4()),
            kind: SandboxKind::NativeLinuxVm,
            name: format!("{}-0", spec.name_hint),
            owner_user: owner,
            owning_task,
            created_by_session: by_session,
            authorizing_capability: pass.capability_id(),
            created_at: OffsetDateTime::now_utc(),
            terminated_at: None,
            termination_reason: None,
            limits: spec.limits,
        };
        self.creates.lock().unwrap().push(CreateCall {
            spec_env_names: spec.env.iter().map(|e| e.name.clone()).collect(),
            spec_env_values: spec
                .env
                .iter()
                .filter_map(|e| match &e.value {
                    EnvValue::Literal(v) => Some((e.name.clone(), v.clone())),
                    _ => None,
                })
                .collect(),
            spec_env_credentials: spec
                .env
                .iter()
                .filter_map(|e| match &e.value {
                    EnvValue::Credential { handle_id, .. } => {
                        Some((e.name.clone(), handle_id.0.to_string()))
                    }
                    _ => None,
                })
                .collect(),
            spec_mounts: spec.mounts.clone(),
            spec_networking_is_dns_allow_list: matches!(
                spec.networking,
                NetworkingMode::DnsAllowList(_)
            ),
            spec_label: spec.label.clone(),
            spec_name_hint: spec.name_hint.clone(),
            recipe_content_hash: spec.recipe_content_hash.clone(),
            recipe_id: spec.recipe_id.clone(),
            owner,
            owning_task,
            by_session,
            network_policy_cap: egress.network_policy,
            ssh_dial_cap: egress.ssh_dial,
            lifecycle_cap: pass.capability_id(),
        });
        if let Some((error, refusal)) = self.fail_create.lock().unwrap().clone() {
            return Err(refusal(error));
        }
        self.sandboxes.lock().unwrap().push(sandbox.clone());
        Ok(sandbox)
    }

    async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError> {
        self.exec_in_until(pass, sandbox_id, command, proxenos_sandbox::ExecStop::new())
            .await
    }

    async fn exec_in_until(
        &self,
        _pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
        stop: proxenos_sandbox::ExecStop,
    ) -> Result<ExecutionReport, SandboxError> {
        if stop.is_stopped() {
            self.execs_after_stop
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let hold = self.exec_hold.lock().unwrap().take();
        if let Some(hold) = hold {
            hold.entered.notify_one();
            *hold.cause.lock().unwrap() = Some(stop.stopped().await);
            hold.stopped.notify_one();
            hold.release.notified().await;
            hold.finished
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if hold.finish_ok {
                return Ok(ExecutionReport {
                    exit_code: Some(self.exec_exit_code),
                    termination: None,
                    stdout: Some(Vec::new()),
                    stdout_left_out: Some(0),
                    stderr: Some(Vec::new()),
                    stderr_left_out: Some(0),
                    wall_time_elapsed: Duration::from_millis(5),
                    peak_memory_bytes: 0,
                });
            }
            stop.mark_ended();
            return Err(SandboxError::Backend(
                "exec stopped: its caller is gone".into(),
            ));
        }
        {
            let mut not_ready = self.exec_not_ready_first.lock().unwrap();
            if *not_ready > 0 {
                *not_ready -= 1;
                return Err(SandboxError::NotFound);
            }
        }
        self.execs.lock().unwrap().push((sandbox_id, command));
        if *self.exec_ends_the_sandbox.lock().unwrap() {
            self.terminate(sandbox_id);
        }
        if *self.exec_loses_its_caller.lock().unwrap() {
            stop.stop(proxenos_sandbox::ExecStopCause::ClientDisconnected);
        }
        if let Some(answer) = self.exec_answers.lock().unwrap().pop_front() {
            return answer;
        }
        let (stdout, stderr) = self.exec_output.lock().unwrap().clone();
        Ok(ExecutionReport {
            exit_code: Some(self.exec_exit_code),
            termination: None,
            stdout: Some(stdout),
            stdout_left_out: Some(0),
            stderr: Some(stderr),
            stderr_left_out: Some(0),
            wall_time_elapsed: Duration::from_millis(5),
            peak_memory_bytes: 0,
        })
    }

    async fn attach_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: proxenos_sandbox::AttachCommand,
    ) -> Result<proxenos_sandbox::AttachSession, SandboxError> {
        // Without a channel to serve attaches on, a modeled transport
        // failure: the refusal paths need no session.
        let Some(seam) = self.attaches.lock().unwrap().clone() else {
            return Err(SandboxError::FeatureUnsupported(
                "attach success is not modeled by the fake".into(),
            ));
        };
        let session = seam
            .channel
            .start_attach(
                sandbox_id,
                FAKE_ATTACH_EXEC_ID,
                &command,
                seam.audit,
                pass.capability_id().to_string(),
            )
            .await?;
        if let Some((entered, release)) = seam.hold {
            entered.notify_one();
            release.notified().await;
        }
        Ok(session)
    }

    async fn invoke_wasm(
        &self,
        _pass: CapabilityCheckPass,
        _sandbox_id: SandboxId,
        _function: &str,
        _input: &[u8],
    ) -> Result<Vec<u8>, SandboxError> {
        unimplemented!("not exercised by recipe_launch tests")
    }

    async fn signal(
        &self,
        _pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        signal: Signal,
    ) -> Result<(), SandboxError> {
        self.signals.lock().unwrap().push((sandbox_id, signal));
        Ok(())
    }

    async fn destroy(
        &self,
        _pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        self.destroys.lock().unwrap().push((sandbox_id, reason));
        Ok(())
    }

    async fn get(&self, id: SandboxId) -> Result<Option<Sandbox>, SandboxError> {
        if *self.fail_get.lock().unwrap() {
            return Err(SandboxError::Backend("store unreadable".into()));
        }
        if let Some(stop) = self.get_loses_the_caller.lock().unwrap().as_ref() {
            stop.stop(proxenos_sandbox::ExecStopCause::ClientDisconnected);
        }
        Ok(self
            .sandboxes
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.id == id)
            .cloned())
    }

    async fn list(
        &self,
        owner: UserId,
        include_terminated: bool,
    ) -> Result<Vec<Sandbox>, SandboxError> {
        Ok(self
            .sandboxes
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.owner_user == owner)
            .filter(|s| include_terminated || s.terminated_at.is_none())
            .cloned()
            .collect())
    }

    async fn attribute_connection_vsock(&self, _cid: u32) -> Option<SandboxId> {
        None
    }

    async fn list_recent_network_events(
        &self,
        _owner: UserId,
        _sandbox_filter: Option<SandboxId>,
        _after_event_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<NetworkConnectionRow>, SandboxError> {
        // Canned pass-through honoring the LIMIT (the dispatch layer's
        // 0-means-server-cap translation must be observable); the owner
        // scoping is the real registry's store-layer concern.
        let mut rows = self.network_events.lock().unwrap().clone();
        rows.truncate(limit as usize);
        Ok(rows)
    }
}

// =============================================================================
// Fixture
// =============================================================================

struct Harness {
    _tmp: TempDir,
    pool: sqlx::SqlitePool,
    audit: Arc<dyn AuditLog>,
    recipes: Arc<dyn RecipeRegistry>,
    kernel: Kernel,
    user: UserId,
    session: SessionId,
}

async fn harness(sandbox: Option<Arc<FakeSandboxRegistry>>) -> Harness {
    harness_at(sandbox, None).await
}

/// [`harness`] with a live [`GrantPlane`] at `posture` — `None` keeps the
/// plane absent, the state of every other test here (gortyn/5.1 P5-13's
/// per-posture rig). The plane needs no installed set: the posture is all
/// `recipe_launch` reads.
async fn harness_at(
    sandbox: Option<Arc<FakeSandboxRegistry>>,
    posture: Option<EnforcePosture>,
) -> Harness {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit: Arc<dyn AuditLog> =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
    let identity: Arc<dyn IdentityStore> = Arc::new(SqliteIdentityStore::new(
        store.pool().clone(),
        audit.clone(),
    ));
    let engine = CapabilityEngineImpl::new(store.pool().clone(), audit.clone());
    engine
        .seed_default_templates(default_templates())
        .await
        .unwrap();
    let capabilities: Arc<dyn CapabilityEngine> = Arc::new(engine);
    let broker: Arc<dyn Broker> = Arc::new(BrokerImpl::new(
        store.pool().clone(),
        Box::new(MemoryBackend::new()),
        Arc::clone(&capabilities),
        audit.clone(),
    ));
    let recipes: Arc<dyn RecipeRegistry> = Arc::new(SqliteRecipeRegistry::new(
        store.pool().clone(),
        audit.clone(),
    ));
    let (user, session) = seed_session(store.pool()).await;
    let credential_resolver = Arc::new(proxenos_credentials::CredentialResolver::new(
        broker.clone(),
    ));
    let backend_adapters: Arc<[Box<dyn proxenos_backends::BackendAdapter>]> = Arc::from(Vec::new());
    let kernel = Kernel::new(
        identity,
        audit.clone(),
        capabilities,
        broker,
        sandbox.clone().map(|f| f as Arc<dyn SandboxRegistry>),
        None, // pool_registry: not exercised here
        Some(recipes.clone()),
        None, // route_alias_registry: not exercised here
        Arc::new(proxenos_routing::RouterState::new()),
        backend_adapters, // empty: calibrate not exercised here
        credential_resolver,
        proxenos_routing::PolicyPreset::PreferLocal,
        NodeId::local(),
        "0.0.0-test",
        posture.map(|posture| {
            Arc::new(GrantPlane::new(
                Arc::new(proxenos_kernel::SqliteGrantLedger::new(
                    store.pool().clone(),
                )),
                Arc::new(std::sync::RwLock::new(
                    proxenos_mesh_cert::AuthorizedSet::default(),
                )),
                [0x5e; 32],
                None,
                proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
                posture,
            ))
        }),
    );
    Harness {
        _tmp: tmp,
        pool: store.pool().clone(),
        audit,
        recipes,
        kernel,
        user,
        session,
    }
}

async fn seed_session(pool: &sqlx::SqlitePool) -> (UserId, SessionId) {
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (OffsetDateTime::now_utc() + time::Duration::days(1))
        .format(&Rfc3339)
        .unwrap();
    let user_id = Uuid::new_v4();
    let auth_id = Uuid::new_v4();
    let session_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, ?, ?, 'active', ?, ?)",
    )
    .bind(user_id.to_string())
    .bind(format!("user-{}", &user_id.to_string()[..8]))
    .bind("Launch Fixture")
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?, ?, 'local_os', ?, ?)",
    )
    .bind(auth_id.to_string())
    .bind(user_id.to_string())
    .bind(format!("{{\"uid_or_sid\":\"{auth_id}\"}}"))
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, \
            client_host, opened_at, expires_at) \
         VALUES (?, ?, ?, 'launch-fixture', '0.0.0', 'localhost', ?, ?)",
    )
    .bind(session_id.to_string())
    .bind(user_id.to_string())
    .bind(auth_id.to_string())
    .bind(&now)
    .bind(&later)
    .execute(pool)
    .await
    .unwrap();
    (UserId(user_id), SessionId(session_id))
}

pub(crate) fn policy() -> NetworkPolicy {
    NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("registry.npmjs.org").unwrap(),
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

pub(crate) fn recipe(name: &str) -> HarnessRecipe {
    HarnessRecipe {
        id: RecipeId(Uuid::nil()), // server-assigned at register
        name: name.to_string(),
        recipe_version: "1".into(),
        setup_command: Some(vec!["npm".into(), "install".into(), "-g".into()]),
        entrypoint: vec!["claude".into()],
        kind_requested: SandboxKindRequest::NativeVm,
        limits: ResourceLimits {
            memory_bytes: 4 << 30,
            cpu_millicores: 2000,
            pids_max: Some(512),
            wall_time: Duration::from_secs(4 * 60 * 60),
            wasm_fuel: None,
            wasm_epoch_deadline_ms: None,
        },
        mount_spec: vec![RecipeMount {
            role: MountRole::Workspace,
            guest_path: PathBuf::from("/workspace"),
            read_write: true,
        }],
        network_policy: policy(),
        agent_brokering: false,
        agent_forward_target: None,
        agent_approval: proxenos_capabilities::AgentApproval::Deny,
        agent_instructions: None,
        credential_handles: vec![],
        endpoint_config: EndpointConfig {
            base_url: "http://127.0.0.1:8080/v1".into(),
            api_flavor: ApiFlavor::Anthropic,
            model_override: Some("Qwen3.6-35B-A3B-OptiQ-4bit".into()),
        },
        lifetime: Lifetime::Session,
        extra_env: vec![RecipeEnvEntry {
            name: "NO_COLOR".into(),
            value: "1".into(),
        }],
        enabled: true,
    }
}

/// An absolute host path in the running platform's own shape — the
/// FAKE registry never touches the filesystem, but launch validation
/// requires `Path::is_absolute()`, and a unix-style `/home/…` is not
/// absolute on Windows.
pub(crate) fn host_proj() -> PathBuf {
    #[cfg(unix)]
    return PathBuf::from("/nowhere/op/proj");
    #[cfg(windows)]
    return PathBuf::from(r"C:\Users\op\proj");
}

fn params() -> LaunchParams {
    LaunchParams {
        host_paths: vec![(MountRole::Workspace, host_proj())],
        harness_image: None,
    }
}

/// A second absolute host path, for the harness role (same platform note as
/// [`host_proj`]). On macOS only: elsewhere the harness role is the recipe's
/// image and takes no host path.
#[cfg(target_os = "macos")]
fn host_harness() -> PathBuf {
    PathBuf::from("/nowhere/op/harness")
}

/// What this thread logs while the guard of [`Log::start`] lives.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);
impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Log {
    fn start() -> (Self, tracing::subscriber::DefaultGuard) {
        let log = Self::default();
        let writer = log.clone();
        let guard = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(move || writer.clone())
                .finish(),
        );
        (log, guard)
    }

    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

async fn count_kind(audit: &Arc<dyn AuditLog>, kind: &str) -> usize {
    audit
        .query(AuditQuery {
            event_kind: Some(kind.to_string()),
            ..Default::default()
        })
        .await
        .unwrap()
        .len()
}

/// Enroll an Anthropic API-key credential for the harness owner and return its
/// id (mirrors the broker's own test enroll path: mint a `CredentialManage`
/// pass, then enroll).
async fn enroll_anthropic_key(h: &Harness) -> CredentialId {
    let grant = CapabilityGrant::CredentialManage;
    let cap = h
        .kernel
        .capabilities
        .issue(
            grant.clone(),
            CapabilityBinding::Session(h.session),
            h.user,
            h.session,
            None,
            "test-cred-manage".to_string(),
        )
        .await
        .unwrap();
    let pass = h
        .kernel
        .capabilities
        .check(
            cap.id,
            &grant,
            CheckContext {
                calling_task: None,
                calling_session: Some(h.session),
                calling_sandbox: None,
                operation_summary: "enroll".to_string(),
            },
        )
        .await
        .unwrap();
    h.kernel
        .broker
        .enroll(
            pass,
            h.user,
            "anthropic".to_string(),
            CredentialKind::ApiKey,
            "claude-code-api".to_string(),
            vec![],
            Secret::new(b"sk-ant-api03-recipe-key".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap()
        .id
}

// =============================================================================
// Tests
// =============================================================================

#[tokio::test]
async fn launch_provisions_pre_issues_and_emits() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(recipe("claude-code"), h.session)
        .await
        .unwrap();

    let outcome = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();

    // ---- the pre-issued capabilities carry EXACTLY the recipe's grants --
    let lifecycle = h
        .kernel
        .capabilities
        .get(outcome.lifecycle_capability_id)
        .await
        .unwrap()
        .expect("lifecycle cap exists");
    // byzantion/8.3: direct-scoped to the recipe's tier (this recipe is
    // NativeVm → SeparateKernel), NOT the maximal owner template, and labeled by
    // the launch (not the template prefix). byzantion/9.11: the writable
    // axis is claimed because the resolved spec carries the supplied
    // workspace path as a writable HostBind on this platform × tier.
    assert_eq!(
        lifecycle.grant,
        CapabilityGrant::SandboxLifecycle {
            allowed_tiers: vec![IsolationTier::SeparateKernel],
            allow_writable_binds: true,
        }
    );
    assert!(
        lifecycle
            .label
            .starts_with("recipe_launch.claude-code.sandbox_lifecycle"),
        "direct-scoped by recipe_launch (got label {})",
        lifecycle.label
    );

    let np = h
        .kernel
        .capabilities
        .get(outcome.network_policy_capability_id)
        .await
        .unwrap()
        .expect("network policy cap exists");
    assert_eq!(
        np.grant,
        CapabilityGrant::NetworkPolicy(policy()),
        "the issued policy grant is byte-for-byte the recipe's policy — the caller cannot widen it"
    );

    let exec = h
        .kernel
        .capabilities
        .get(outcome.exec_capability_id)
        .await
        .unwrap()
        .expect("exec cap exists");
    assert_eq!(
        exec.grant,
        CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![outcome.sandbox.name.clone()],
        },
        "the exec grant names exactly the created sandbox"
    );

    // ---- the create call got the resolved spec + the pre-issued ids -----
    // (Block-scoped: the await_holding_lock lint is lexical.)
    {
        let creates = fake.creates.lock().unwrap();
        assert_eq!(creates.len(), 1);
        let call = &creates[0];
        assert_eq!(call.owner, h.user);
        assert_eq!(call.by_session, h.session);
        assert_eq!(call.owning_task, None, "Session lifetime");
        assert_eq!(call.lifecycle_cap, outcome.lifecycle_capability_id);
        assert_eq!(
            call.network_policy_cap,
            Some(outcome.network_policy_capability_id)
        );
        assert!(call.spec_networking_is_dns_allow_list);
        assert_eq!(call.spec_label, "recipe:claude-code");
        assert_eq!(call.spec_name_hint, "claude-code");
        assert_eq!(
            call.spec_mounts,
            vec![
                Mount::Bind {
                    host: host_proj(),
                    guest: PathBuf::from("/workspace"),
                    readonly: false,
                },
                // resolve_launch injects the control-channel mount — the
                // Linux backend realizes it; AVF ignores it (vsock).
                Mount::DaemonSocket,
            ]
        );
        assert!(
            call.spec_env_values.contains(&(
                "ANTHROPIC_BASE_URL".to_string(),
                "http://127.0.0.1:8080/v1".to_string()
            )),
            "endpoint env injected: {:?}",
            call.spec_env_names
        );
        assert!(
            call.spec_env_values
                .contains(&("NO_COLOR".to_string(), "1".to_string()))
        );
    }

    // ---- the setup command ran through the exec path --------------------
    {
        let execs = fake.execs.lock().unwrap();
        assert_eq!(execs.len(), 1);
        assert_eq!(execs[0].0, outcome.sandbox.id);
        assert_eq!(execs[0].1.argv, vec!["npm", "install", "-g"]);
        assert!(
            execs[0].1.env.is_empty(),
            "setup exec inherits the sandbox env; no per-exec env"
        );
    }
    assert_eq!(
        outcome.setup_report.as_ref().and_then(|r| r.exit_code),
        Some(0)
    );
    assert_eq!(outcome.entrypoint, vec!["claude"]);

    // ---- recipe.launched links recipe -> sandbox -> capabilities --------
    let launched = h
        .audit
        .query(AuditQuery {
            event_kind: Some("recipe.launched".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(launched.len(), 1);
    let payload =
        audit_proto::RecipeLaunchedPayload::decode(launched[0].payload.as_slice()).unwrap();
    assert_eq!(payload.recipe_id, id.0.to_string());
    assert_eq!(payload.name, "claude-code");
    assert_eq!(payload.sandbox_id, outcome.sandbox.id.0.to_string());
    assert_eq!(
        payload.lifecycle_capability_id,
        outcome.lifecycle_capability_id.0.to_string()
    );
    assert_eq!(
        payload.network_policy_capability_id,
        outcome.network_policy_capability_id.0.to_string()
    );
    assert_eq!(
        payload.exec_capability_id,
        outcome.exec_capability_id.0.to_string()
    );
    // byzantion/9.1: launch-intent mount records — role joined from the
    // recipe's mount_spec, realization following the chosen
    // MountRealization (HostBind here ⇒ "bind"); the DaemonSocket
    // channel is never recorded as a mount.
    assert_eq!(payload.mounts.len(), 1);
    let m = &payload.mounts[0];
    assert_eq!(m.guest_path, "/workspace");
    assert_eq!(m.host_path, host_proj().to_string_lossy().into_owned());
    assert!(m.read_write);
    assert_eq!(m.realization, "bind");
    assert_eq!(m.role, "workspace");
    // The three pre-issues each emitted their own capability.issued.
    assert_eq!(count_kind(&h.audit, "capability.issued").await, 3);
}

/// byzantion/9.5's platform-baked half of the realization matrix: on the
/// VM-floor tiers (Linux Firecracker / Windows HCS) a NativeVm launch
/// realizes the workspace as a host Bind IFF a path was supplied for that
/// role, guest tmpfs otherwise. `launch_realization_is_per_role` pins the
/// pure table with platform booleans as values; this drives the REAL launch
/// flow, where cfg! bakes them — the only observer of the role comparison
/// in `launch_recipe_operation`'s `supplied` closure (0074's last
/// Linux-owned kernel survivor).
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn native_vm_launch_realizes_workspace_by_supplied_path() {
    async fn launched_mounts(params: LaunchParams) -> Vec<audit_proto::MountRecordProto> {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        let h = harness(Some(fake.clone())).await;
        let vm = recipe("vm-recipe");
        let id = h.recipes.register_recipe(vm, h.session).await.unwrap();
        recipe_launch(&h.kernel, h.user, h.session, id, params)
            .await
            .unwrap();
        let launched = h
            .audit
            .query(AuditQuery {
                event_kind: Some("recipe.launched".to_string()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(launched.len(), 1);
        audit_proto::RecipeLaunchedPayload::decode(launched[0].payload.as_slice())
            .unwrap()
            .mounts
    }

    // Supplied: the workspace realizes as the writable host Bind (the share
    // vehicle on these tiers).
    let mounts = launched_mounts(params()).await;
    assert_eq!(mounts.len(), 1);
    assert_eq!(mounts[0].role, "workspace");
    assert_eq!(mounts[0].realization, "bind");
    assert_eq!(
        mounts[0].host_path,
        host_proj().to_string_lossy().into_owned()
    );

    // Unsupplied: the same recipe's workspace realizes as scratch tmpfs.
    let mounts = launched_mounts(LaunchParams {
        host_paths: vec![],
        harness_image: None,
    })
    .await;
    assert_eq!(mounts.len(), 1);
    assert_eq!(mounts[0].role, "workspace");
    assert_eq!(mounts[0].realization, "tmpfs");
}

#[tokio::test]
async fn launch_with_credential_handle_issues_and_injects() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let cred = enroll_anthropic_key(&h).await;

    // A claude-code-api-shaped recipe: the brokered key fills ANTHROPIC_API_KEY.
    let mut r = recipe("claude-code-api");
    r.endpoint_config.base_url = "https://api.anthropic.com".into();
    r.credential_handles.push(CredentialHandleRef {
        credential_id: cred,
        operation: CredentialOperation::EnvInject("ANTHROPIC_API_KEY".into()),
        env_name: "ANTHROPIC_API_KEY".into(),
    });
    let id = h.recipes.register_recipe(r, h.session).await.unwrap();

    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();

    {
        let creates = fake.creates.lock().unwrap();
        assert_eq!(creates.len(), 1);
        let call = &creates[0];
        // The credential slot is filled by an EnvValue::Credential entry with a
        // real (non-empty) handle id — the supervisor resolves it post-handshake.
        let cred_entry = call
            .spec_env_credentials
            .iter()
            .find(|(n, _)| n == "ANTHROPIC_API_KEY")
            .expect("a credential env entry for the api-key var");
        assert!(!cred_entry.1.is_empty(), "a real issued handle id");
        // The keyless placeholder is GONE — not present as a literal anywhere.
        assert!(
            !call
                .spec_env_values
                .iter()
                .any(|(n, _)| n == "ANTHROPIC_API_KEY"),
            "no literal for the api-key var (the credential is its sole source)"
        );
        assert!(
            !call
                .spec_env_values
                .iter()
                .any(|(_, v)| v == "proxenos-keyless-local"),
            "the keyless placeholder string must be absent from the resolved spec"
        );
        // The var appears exactly once overall (the credential entry).
        assert_eq!(
            call.spec_env_names
                .iter()
                .filter(|n| *n == "ANTHROPIC_API_KEY")
                .count(),
            1
        );
        // The endpoint-controlled base url is untouched.
        assert!(call.spec_env_values.contains(&(
            "ANTHROPIC_BASE_URL".to_string(),
            "https://api.anthropic.com".to_string()
        )));
    }

    // The handle issuance is audited exactly once (foundation 4.9's
    // handle.issued) — the load-bearing signal that the wiring minted a handle.
    assert_eq!(count_kind(&h.audit, "handle.issued").await, 1);
    // capability.issued: the CredentialManage cap the test's enroll minted, the
    // three launch pre-issues (lifecycle / network / exec), and the one
    // CredentialUse cap recipe_launch minted to issue the handle.
    assert_eq!(count_kind(&h.audit, "capability.issued").await, 5);
}

#[tokio::test]
async fn one_shot_lifetime_mints_an_owning_task() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let mut r = recipe("one-shot");
    r.lifetime = Lifetime::OneShot;
    let id = h.recipes.register_recipe(r, h.session).await.unwrap();

    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    assert!(fake.creates.lock().unwrap()[0].owning_task.is_some());
}

#[tokio::test]
async fn no_setup_command_skips_the_exec_but_still_emits() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let mut r = recipe("no-setup");
    r.setup_command = None;
    let id = h.recipes.register_recipe(r, h.session).await.unwrap();

    let outcome = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    assert!(fake.execs.lock().unwrap().is_empty());
    assert!(outcome.setup_report.is_none());
    assert_eq!(count_kind(&h.audit, "recipe.launched").await, 1);
}

// ---- the agent instructions (future/0214) -----------------------------------

/// A report as `exec_in` gives it for a command that ended this way.
fn exec_report(
    exit_code: Option<i32>,
    termination: Option<proxenos_sandbox::TerminationReason>,
    stderr: &[u8],
) -> ExecutionReport {
    ExecutionReport {
        exit_code,
        termination,
        stdout: Some(Vec::new()),
        stdout_left_out: Some(0),
        stderr: Some(stderr.to_vec()),
        stderr_left_out: Some(0),
        wall_time_elapsed: Duration::from_millis(5),
        peak_memory_bytes: 0,
    }
}

/// A recipe with agent instructions and no setup, so its first exec is the
/// install command.
fn with_instructions(name: &str, text: Option<&str>) -> HarnessRecipe {
    let mut r = recipe(name);
    r.setup_command = None;
    r.agent_instructions = Some(proxenos_recipes::AgentInstructions {
        command: "place \"$PROXENOS_INSTRUCTIONS\"".into(),
        text: text.map(Into::into),
        off: false,
    });
    r
}

async fn launched_payload(audit: &Arc<dyn AuditLog>) -> audit_proto::RecipeLaunchedPayload {
    let rows = audit
        .query(AuditQuery {
            event_kind: Some("recipe.launched".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(rows.len(), 1, "one launch, one row");
    audit_proto::RecipeLaunchedPayload::decode(rows[0].payload.as_slice()).unwrap()
}

/// The text goes to the install command, after the setup, as a variable of that
/// one exec: whole, line breaks included, and nowhere in the sandbox's spec.
#[tokio::test]
async fn the_install_command_runs_after_the_setup_with_its_text_in_that_execs_env() {
    for (text, want) in [
        (None, proxenos_recipes::DEFAULT_AGENT_INSTRUCTIONS_TEXT),
        (
            Some("two\nlines, a \"quote\" and $HOME"),
            "two\nlines, a \"quote\" and $HOME",
        ),
        (Some(""), ""),
    ] {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        let h = harness(Some(fake.clone())).await;
        let mut r = with_instructions("with-instructions", text);
        r.setup_command = recipe("with-instructions").setup_command;
        let id = h.recipes.register_recipe(r, h.session).await.unwrap();
        let outcome = recipe_launch(&h.kernel, h.user, h.session, id, params())
            .await
            .unwrap();
        let execs = fake.execs.lock().unwrap().clone();
        assert_eq!(execs.len(), 2);
        assert_eq!(execs[0].1.argv[0], "npm", "the setup comes first");
        assert!(
            execs[0].1.env.is_empty(),
            "the setup is not handed the text"
        );
        let install = &execs[1].1;
        assert_eq!(
            install.argv,
            ["/bin/sh", "-e", "-c", "place \"$PROXENOS_INSTRUCTIONS\""]
        );
        assert_eq!(install.env.len(), 1);
        assert_eq!(install.env[0].name, "PROXENOS_INSTRUCTIONS");
        match &install.env[0].value {
            EnvValue::Literal(text) => assert_eq!(text, want),
            other => panic!("expected the text, got {other:?}"),
        }
        assert_eq!(install.wall_time, Duration::from_secs(60));
        assert!(
            !fake.creates.lock().unwrap()[0]
                .spec_env_names
                .contains(&"PROXENOS_INSTRUCTIONS".to_string()),
            "the text is no variable of the sandbox"
        );
        assert_eq!(outcome.agent_instructions.unwrap().result.as_str(), "ran");
        let row = launched_payload(&h.audit).await;
        assert_eq!(row.agent_instructions_result, "ran");
        assert_eq!(row.agent_instructions_exit_code, Some(0));
    }
}

/// Instructions that are switched off are as none: no exec, and nothing about it in the
/// launch's outcome and row.
#[tokio::test]
async fn instructions_that_are_switched_off_run_nothing() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let mut r = with_instructions("with-instructions", Some("mine"));
    r.setup_command = recipe("with-instructions").setup_command;
    r.agent_instructions.as_mut().unwrap().off = true;
    let id = h.recipes.register_recipe(r, h.session).await.unwrap();
    let outcome = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    let execs = fake.execs.lock().unwrap().clone();
    assert_eq!(execs.len(), 1, "the setup alone");
    assert_eq!(execs[0].1.argv[0], "npm");
    assert!(outcome.agent_instructions.is_none());
    let row = launched_payload(&h.audit).await;
    assert_eq!(row.agent_instructions_result, "");
    assert_eq!(row.agent_instructions_exit_code, None);
}

/// Whatever becomes of the install command, the launch goes on, and its row and
/// its outcome say how it ended. The log and the audit rows hold neither what the
/// command printed nor the text.
#[tokio::test]
async fn an_install_command_that_fails_never_fails_the_launch() {
    use proxenos_sandbox::TerminationReason;
    type Case = (
        &'static str,
        Result<ExecutionReport, SandboxError>,
        &'static str,
        Option<i32>,
        &'static str,
    );
    let cases: Vec<Case> = vec![
        (
            "an exit code",
            Ok(exec_report(Some(3), None, b"SECRET")),
            "failed",
            Some(3),
            "",
        ),
        (
            "a signal",
            Ok(exec_report(
                None,
                Some(TerminationReason::Killed { signal: 9 }),
                b"SECRET",
            )),
            "failed",
            None,
            "signal 9",
        ),
        (
            "the time limit",
            Ok(exec_report(
                None,
                Some(TerminationReason::WallClockExceeded),
                b"SECRET",
            )),
            "wall_clock",
            None,
            "60 seconds",
        ),
        (
            "lost output",
            Err(SandboxError::ExecOutputLost),
            "failed",
            None,
            "output was lost",
        ),
        (
            "a store fault",
            Err(SandboxError::Storage(sqlx::Error::PoolTimedOut)),
            "failed",
            None,
            "the command did not run",
        ),
    ];
    for (what, answer, word, exit_code, detail) in cases {
        let printed = answer.is_ok();
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        fake.answer_next_exec(answer);
        let h = harness(Some(fake.clone())).await;
        let (log, guard) = Log::start();
        let id = h
            .recipes
            .register_recipe(
                with_instructions("with-instructions", Some("OWNTEXT")),
                h.session,
            )
            .await
            .unwrap();
        let outcome = recipe_launch(&h.kernel, h.user, h.session, id, params())
            .await
            .unwrap_or_else(|e| panic!("{what} failed the launch: {e}"));
        drop(guard);
        let log = log.text();
        let warns: Vec<&str> = log
            .lines()
            .filter(|l| l.contains("agent instructions were not installed"))
            .collect();
        assert_eq!(warns.len(), 1, "{what}: {log}");
        for named in [
            id.0.to_string(),
            "recipe=with-instructions".into(),
            outcome.sandbox.id.to_string(),
            format!("exit_code={exit_code:?}"),
            detail.into(),
        ] {
            assert!(warns[0].contains(&named), "{what}: {named} in {}", warns[0]);
        }
        assert!(
            !log.contains("SECRET") && !log.contains("OWNTEXT"),
            "{what}: {log}"
        );
        let report = outcome
            .agent_instructions
            .expect("the outcome names the install command");
        assert_eq!(report.result.as_str(), word, "{what}");
        assert_eq!(report.exit_code, exit_code, "{what}");
        assert!(report.detail.contains(detail), "{what}: {}", report.detail);
        if printed {
            assert_eq!(
                report.stderr, b"SECRET",
                "{what}: the caller sees the output"
            );
        }
        let row = launched_payload(&h.audit).await;
        assert_eq!(row.agent_instructions_result, word, "{what}");
        assert_eq!(row.agent_instructions_exit_code, exit_code, "{what}");
        let rows = h.audit.query(AuditQuery::default()).await.unwrap();
        assert!(rows.len() > 1, "{what}: more than the launch's row");
        for row in rows {
            let payload = String::from_utf8_lossy(&row.payload);
            assert!(
                !payload.contains("SECRET") && !payload.contains("OWNTEXT"),
                "{what}: {payload}"
            );
        }
    }
}

/// A lost control channel is a lost sandbox, as in the setup: that does end the
/// launch.
#[tokio::test]
async fn a_channel_lost_during_the_install_command_fails_the_launch() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    fake.answer_next_exec(Err(SandboxError::Backend("channel closed".into())));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(with_instructions("with-instructions", None), h.session)
        .await
        .unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap_err();
    assert!(
        matches!(err, RecipeLaunchError::Sandbox(SandboxError::Backend(_))),
        "{err}"
    );
    assert_eq!(count_kind(&h.audit, "recipe.launched").await, 0);
}

/// Drive a launch whose sandbox never readies through its ready-wait. The clock
/// stands still for most of that wait and runs again before it ends, because the
/// launch then writes to the database (the clock discipline of
/// `setup_exec_gives_up_when_the_sandbox_never_readies`). `ends` ends the
/// sandbox's row during the wait.
async fn launch_never_ready(
    ends: bool,
) -> (
    Harness,
    Result<proxenos_kernel::LaunchOutcome, RecipeLaunchError>,
) {
    const NEVER_READY_ROUNDS: u32 = 400;
    // Ends before the launch's own wait of 30 s, so that the clock runs when the
    // launch writes to the database.
    const STANDS_STILL: Duration = Duration::from_secs(29);
    let fake = Arc::new(FakeSandboxRegistry::new(0).not_ready_for_first(NEVER_READY_ROUNDS));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(with_instructions("never-ready", None), h.session)
        .await
        .unwrap();
    let clock = async {
        // The last look before the launch's wait began. The 29 s count from here:
        // on a busy machine the next look can come more than a second late.
        let mut before_wait = tokio::time::Instant::now();
        while *fake.exec_not_ready_first.lock().unwrap() == NEVER_READY_ROUNDS {
            before_wait = tokio::time::Instant::now();
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        if ends {
            let id = fake.sandboxes.lock().unwrap()[0].id;
            fake.terminate(id);
        }
        tokio::time::pause();
        tokio::time::sleep_until(before_wait + STANDS_STILL).await;
        tokio::time::resume();
        std::future::pending::<std::convert::Infallible>().await
    };
    let result = tokio::select! {
        biased;
        res = recipe_launch(&h.kernel, h.user, h.session, id, params()) => res,
        never = clock => match never {},
    };
    assert!(fake.execs.lock().unwrap().is_empty(), "no command ran");
    (h, result)
}

/// A recipe without a setup does not wait for its sandbox today, so a boot that
/// takes longer than the wait must not fail its launch because of the instructions.
#[tokio::test]
async fn an_install_command_in_a_sandbox_that_is_not_ready_in_time_leaves_the_launch() {
    let (h, launched) = launch_never_ready(false).await;
    let report = launched
        .expect("a slow boot is no failed launch")
        .agent_instructions
        .unwrap();
    assert_eq!(report.result.as_str(), "failed");
    assert_eq!(report.exit_code, None);
    assert!(
        report.detail.contains("not ready within 30 seconds"),
        "{}",
        report.detail
    );
    let row = launched_payload(&h.audit).await;
    assert_eq!(row.agent_instructions_result, "failed");
    assert_eq!(row.agent_instructions_exit_code, None);
}

/// Its counterpart: the sandbox ended during that wait, so there is nothing to
/// hand back.
#[tokio::test]
async fn an_install_command_in_a_sandbox_that_has_ended_fails_the_launch() {
    let (h, launched) = launch_never_ready(true).await;
    let err = launched.expect_err("the sandbox is gone");
    assert!(
        matches!(err, RecipeLaunchError::Sandbox(SandboxError::NotFound)),
        "{err}"
    );
    assert_eq!(count_kind(&h.audit, "recipe.launched").await, 0);
}

/// After a setup the sandbox has been ready, so a channel that is not there is
/// gone: the launch waits for no boot and ends, though the row is still open.
#[tokio::test]
async fn a_channel_gone_after_the_setup_fails_the_launch_at_once() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    fake.answer_next_exec(Ok(exec_report(Some(0), None, b"")));
    fake.answer_next_exec(Err(SandboxError::NotFound));
    let h = harness(Some(fake.clone())).await;
    let mut r = with_instructions("with-instructions", None);
    r.setup_command = recipe("with-instructions").setup_command;
    let id = h.recipes.register_recipe(r, h.session).await.unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("the channel is gone");
    assert!(
        matches!(err, RecipeLaunchError::Sandbox(SandboxError::NotFound)),
        "{err}"
    );
    let execs = fake.execs.lock().unwrap().len();
    assert_eq!(execs, 2, "the setup, and the install command once");
    assert_eq!(count_kind(&h.audit, "recipe.launched").await, 0);
}

/// The ends of an install command that say nothing about the sandbox or the
/// launch's caller.
fn ends_that_say_nothing() -> [(&'static str, Result<ExecutionReport, SandboxError>); 4] {
    use proxenos_sandbox::TerminationReason::{Killed, WallClockExceeded};
    [
        (
            "the time limit",
            Ok(exec_report(None, Some(WallClockExceeded), b"")),
        ),
        (
            "a signal",
            Ok(exec_report(None, Some(Killed { signal: 9 }), b"")),
        ),
        ("lost output", Err(SandboxError::ExecOutputLost)),
        (
            "a store fault",
            Err(SandboxError::Storage(sqlx::Error::PoolTimedOut)),
        ),
    ]
}

/// A launch whose caller left before such an end is not reported as launched,
/// and the stop records that it ended the launch.
#[tokio::test]
async fn an_install_command_whose_caller_left_with_it_fails_the_launch() {
    for (what, answer) in ends_that_say_nothing() {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        fake.answer_next_exec(answer);
        *fake.exec_loses_its_caller.lock().unwrap() = true;
        let h = harness(Some(fake.clone())).await;
        let id = h
            .recipes
            .register_recipe(with_instructions("with-instructions", None), h.session)
            .await
            .unwrap();
        let stop = proxenos_sandbox::ExecStop::new();
        let err = recipe_launch_until(&h.kernel, h.user, h.session, id, params(), stop.clone())
            .await
            .expect_err(what);
        assert!(
            matches!(err, RecipeLaunchError::Sandbox(SandboxError::NotFound)),
            "{what}: {err}"
        );
        assert!(stop.ended(), "{what}: the stop ended the launch");
        assert_eq!(count_kind(&h.audit, "recipe.launched").await, 0, "{what}");
    }
}

/// The same for a caller that leaves later, while the launch reads the
/// sandbox's row.
#[tokio::test]
async fn an_install_command_whose_caller_leaves_while_the_row_is_read_fails_the_launch() {
    for (what, answer) in ends_that_say_nothing() {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        fake.answer_next_exec(answer);
        let stop = proxenos_sandbox::ExecStop::new();
        *fake.get_loses_the_caller.lock().unwrap() = Some(stop.clone());
        let h = harness(Some(fake.clone())).await;
        let id = h
            .recipes
            .register_recipe(with_instructions("with-instructions", None), h.session)
            .await
            .unwrap();
        let err = recipe_launch_until(&h.kernel, h.user, h.session, id, params(), stop.clone())
            .await
            .expect_err(what);
        assert!(
            matches!(err, RecipeLaunchError::Sandbox(SandboxError::NotFound)),
            "{what}: {err}"
        );
        assert_eq!(
            fake.execs.lock().unwrap().len(),
            1,
            "{what}: the install command ran"
        );
        let late = fake
            .execs_after_stop
            .load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!(late, 0, "{what}: the caller was still there then");
        assert!(stop.ended(), "{what}: the stop ended the launch");
        assert_eq!(count_kind(&h.audit, "recipe.launched").await, 0, "{what}");
    }
}

/// The same for a sandbox that ended before such an end.
#[tokio::test]
async fn an_install_command_whose_sandbox_ended_with_it_fails_the_launch() {
    for (what, answer) in ends_that_say_nothing() {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        fake.answer_next_exec(answer);
        *fake.exec_ends_the_sandbox.lock().unwrap() = true;
        let h = harness(Some(fake.clone())).await;
        let id = h
            .recipes
            .register_recipe(with_instructions("with-instructions", None), h.session)
            .await
            .unwrap();
        let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
            .await
            .expect_err(what);
        assert!(
            matches!(err, RecipeLaunchError::Sandbox(SandboxError::NotFound)),
            "{what}: {err}"
        );
        assert_eq!(count_kind(&h.audit, "recipe.launched").await, 0, "{what}");
    }
}

/// A row that cannot be read does not say that the sandbox has ended, so the
/// launch goes on.
#[tokio::test]
async fn an_install_command_whose_sandbox_row_cannot_be_read_leaves_the_launch() {
    use proxenos_sandbox::TerminationReason::WallClockExceeded;
    for (what, answer, word) in [
        (
            "the time limit",
            Ok(exec_report(None, Some(WallClockExceeded), b"")),
            "wall_clock",
        ),
        ("lost output", Err(SandboxError::ExecOutputLost), "failed"),
    ] {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        fake.answer_next_exec(answer);
        fake.fail_gets();
        let h = harness(Some(fake.clone())).await;
        let id = h
            .recipes
            .register_recipe(with_instructions("with-instructions", None), h.session)
            .await
            .unwrap();
        let outcome = recipe_launch(&h.kernel, h.user, h.session, id, params())
            .await
            .unwrap_or_else(|e| panic!("{what} failed the launch: {e}"));
        assert_eq!(
            outcome.agent_instructions.unwrap().result.as_str(),
            word,
            "{what}"
        );
        let row = launched_payload(&h.audit).await;
        assert_eq!(row.agent_instructions_result, word, "{what}");
    }
}

/// A recipe without agent instructions runs no second exec and says nothing about one.
#[tokio::test]
async fn a_recipe_without_agent_instructions_reports_none() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(recipe("no-instructions"), h.session)
        .await
        .unwrap();
    let outcome = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    assert_eq!(outcome.agent_instructions, None);
    assert_eq!(fake.execs.lock().unwrap().len(), 1, "the setup alone");
    let row = launched_payload(&h.audit).await;
    assert_eq!(row.agent_instructions_result, "");
    assert_eq!(row.agent_instructions_exit_code, None);
}

#[tokio::test]
async fn disabled_recipe_is_refused_before_any_mint() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let mut r = recipe("staged");
    r.enabled = false;
    let id = h.recipes.register_recipe(r, h.session).await.unwrap();

    let before = count_kind(&h.audit, "capability.issued").await;
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap_err();
    assert!(matches!(err, RecipeLaunchError::RecipeDisabled), "{err}");
    assert_eq!(
        count_kind(&h.audit, "capability.issued").await,
        before,
        "a refused launch must not leave orphan capabilities"
    );
    assert!(fake.creates.lock().unwrap().is_empty());
}

#[tokio::test]
async fn unknown_recipe_is_not_found() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake)).await;
    let err = recipe_launch(
        &h.kernel,
        h.user,
        h.session,
        RecipeId(Uuid::new_v4()),
        params(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, RecipeLaunchError::RecipeNotFound), "{err}");
}

#[tokio::test]
async fn missing_sandbox_backend_fails_fast_without_minting() {
    let h = harness(None).await;
    let id = h
        .recipes
        .register_recipe(recipe("claude-code"), h.session)
        .await
        .unwrap();

    let before = count_kind(&h.audit, "capability.issued").await;
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap_err();
    assert!(
        matches!(err, RecipeLaunchError::SandboxBackendUnavailable),
        "{err}"
    );
    assert_eq!(
        count_kind(&h.audit, "capability.issued").await,
        before,
        "the availability check runs BEFORE the pre-issues"
    );
}

#[tokio::test]
async fn setup_failure_keeps_the_sandbox_and_emits_no_launched() {
    let fake = Arc::new(FakeSandboxRegistry::new(1));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(recipe("claude-code"), h.session)
        .await
        .unwrap();

    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap_err();
    assert_eq!(
        fake.creates.lock().unwrap().len(),
        1,
        "the create happened before the setup failed"
    );
    match &err {
        RecipeLaunchError::SetupCommandFailed {
            sandbox_id,
            exit_code,
            stderr_tail,
            ..
        } => {
            let execs = fake.execs.lock().unwrap();
            assert_eq!(*sandbox_id, execs[0].0, "the error names the live sandbox");
            assert_eq!(*exit_code, Some(1));
            assert!(stderr_tail.contains("setup-stderr"));
        }
        other => panic!("expected SetupCommandFailed, got {other}"),
    }
    assert_eq!(
        count_kind(&h.audit, "recipe.launched").await,
        0,
        "recipe.launched is the full-success record"
    );
    // The three mints remain (harmless, session-bound).
    assert_eq!(count_kind(&h.audit, "capability.issued").await, 3);
}

/// A live backend's `exec_in` reports `NotFound` until the in-sandbox
/// entrypoint's control handshake lands (a VM still booting on AVF). The
/// setup exec's bounded ready-wait must absorb those leading refusals and
/// land the setup once the sandbox is ready — found by the 4.7 live AVF
/// e2e, pinned here against the fake.
#[tokio::test]
async fn setup_exec_waits_out_the_control_handshake() {
    let fake = Arc::new(FakeSandboxRegistry::new(0).not_ready_for_first(2));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(recipe("claude-code"), h.session)
        .await
        .unwrap();

    let outcome = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect("the ready-wait should absorb the leading NotFounds");

    assert!(
        outcome.setup_report.is_some(),
        "the setup ran after the handshake window"
    );
    assert_eq!(
        fake.execs.lock().unwrap().len(),
        1,
        "exactly one setup exec landed (the NotFound rounds never recorded)"
    );
    assert_eq!(
        *fake.exec_not_ready_first.lock().unwrap(),
        0,
        "both not-ready rounds were consumed"
    );
    assert_eq!(count_kind(&h.audit, "recipe.launched").await, 1);
}

/// byzantion/9.1: the `recipe.launched` mount records carry each mount's
/// ROLE, joined from the recipe's declared `mount_spec` — a harness mount
/// must read `"harness"`, not the unknown-role fallback. (Both roles bind
/// on this platform × tier, so both paths are supplied and both records
/// appear.)
#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn launch_mount_records_carry_the_harness_role() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let mut r = recipe("two-roles");
    r.mount_spec.push(RecipeMount {
        role: MountRole::Harness,
        guest_path: PathBuf::from("/harness"),
        read_write: true,
    });
    let id = h.recipes.register_recipe(r, h.session).await.unwrap();

    let two_role_params = LaunchParams {
        host_paths: vec![
            (MountRole::Workspace, host_proj()),
            (MountRole::Harness, host_harness()),
        ],
        harness_image: None,
    };
    recipe_launch(&h.kernel, h.user, h.session, id, two_role_params)
        .await
        .unwrap();

    let launched = h
        .audit
        .query(AuditQuery {
            event_kind: Some("recipe.launched".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(launched.len(), 1);
    let payload =
        audit_proto::RecipeLaunchedPayload::decode(launched[0].payload.as_slice()).unwrap();
    assert_eq!(payload.mounts.len(), 2);
    let role_of = |guest: &str| {
        payload
            .mounts
            .iter()
            .find(|m| m.guest_path == guest)
            .unwrap_or_else(|| panic!("a mount record for {guest}"))
            .role
            .clone()
    };
    assert_eq!(role_of("/workspace"), "workspace");
    assert_eq!(role_of("/harness"), "harness");
}

/// The ready-wait GIVES UP: a sandbox whose control channel never lands its
/// handshake fails the launch once `SETUP_READY_WAIT` runs out — it does not
/// poll forever.
///
/// The fake stays "not ready" for far more rounds than the window admits and
/// would then SUCCEED — so a loop that never gives up produces an `Ok`
/// launch here, which the test rejects, without any real-time hang.
///
/// Clock discipline: sqlx registers acquire-timeout timers, and a paused
/// clock's auto-advance jumps straight to them (`PoolTimedOut`), so the
/// DB-heavy phase of the launch must run on the REAL clock. The test pauses
/// tokio time only once the ready-wait loop is demonstrably running (the
/// fake has absorbed an attempt); from there auto-advance drives the
/// remaining 30 s of 200 ms polls in milliseconds of real time.
#[tokio::test]
async fn setup_exec_gives_up_when_the_sandbox_never_readies() {
    const NEVER_READY_ROUNDS: u32 = 400;
    let fake = Arc::new(FakeSandboxRegistry::new(0).not_ready_for_first(NEVER_READY_ROUNDS));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(recipe("never-ready"), h.session)
        .await
        .unwrap();

    let launch = recipe_launch(&h.kernel, h.user, h.session, id, params());
    tokio::pin!(launch);
    let mut paused = false;
    let result = loop {
        tokio::select! {
            biased;
            res = &mut launch => break res,
            _ = tokio::time::sleep(std::time::Duration::from_millis(2)), if !paused => {
                if *fake.exec_not_ready_first.lock().unwrap() < NEVER_READY_ROUNDS {
                    tokio::time::pause();
                    paused = true;
                }
            }
        }
    };
    tokio::time::resume();

    let err = result.expect_err("the bounded ready-wait must give up, not launch");
    assert!(
        matches!(err, RecipeLaunchError::Sandbox(SandboxError::NotFound)),
        "the give-up propagates the transport's NotFound: {err}"
    );

    // Attempts land at t0, t0+0.2 s, …, t0+29.8 s (each retried after
    // `SETUP_READY_POLL`) plus the give-up attempt just past t0+30 s: 151.
    // Post-pause sleeps advance exactly 200 ms, so the count is stable as
    // long as the few pre-pause real rounds drift less than one poll.
    let remaining = *fake.exec_not_ready_first.lock().unwrap();
    assert_eq!(
        NEVER_READY_ROUNDS - remaining,
        151,
        "30 s / 200 ms = 150 retried attempts + the give-up attempt"
    );
    assert_eq!(
        count_kind(&h.audit, "recipe.launched").await,
        0,
        "a launch that never readied emits no recipe.launched"
    );
}

#[tokio::test]
async fn mitm_recipe_is_refused_by_the_create_gate() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let mut r = recipe("mitm");
    r.network_policy.mitm_enabled = true;
    let id = h.recipes.register_recipe(r, h.session).await.unwrap();

    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap_err();
    match &err {
        RecipeLaunchError::Create(refusal) => {
            assert!(
                refusal.to_string().contains("mitm_enabled"),
                "the v1.0/3.9 guardrail holds for recipe launches: {refusal}"
            );
        }
        other => panic!("expected Create(BadRequest(mitm)), got {other}"),
    }
    assert!(fake.creates.lock().unwrap().is_empty());
    assert_eq!(count_kind(&h.audit, "recipe.launched").await, 0);
}

/// gortyn/phase-6 (P6-18): `recipe_launch` pre-issues tag 28 with EXACTLY the
/// recipe's approval rung — `deny` for a recipe that says nothing, `prompt` for
/// one that declares it — and the one presence check the door runs reports
/// that held rung (O2).
#[tokio::test]
async fn a_launch_preissues_exactly_the_recipes_approval_rung() {
    use proxenos_capabilities::AgentApproval;
    for rung in [AgentApproval::Deny, AgentApproval::Prompt] {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        let h = harness(Some(fake.clone())).await;
        let mut recipe = recipe("with-agent");
        recipe.agent_brokering = true;
        recipe.agent_approval = rung;
        let id = h.recipes.register_recipe(recipe, h.session).await.unwrap();
        recipe_launch(&h.kernel, h.user, h.session, id, params())
            .await
            .unwrap();
        let capability = fake.creates.lock().unwrap()[0]
            .spec_mounts
            .iter()
            .find_map(|mount| match mount {
                Mount::AgentSocket {
                    capability_id: Some(id),
                    ..
                } => Some(*id),
                _ => None,
            })
            .expect("the launch resolves the agent capability");
        let cap = h
            .kernel
            .capabilities
            .get(capability)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            cap.grant,
            CapabilityGrant::AgentBrokering { approval: rung },
            "exactly the recipe's rung, never a default or an upgrade"
        );
        let pass = h
            .kernel
            .capabilities
            .check(
                capability,
                &CapabilityGrant::agent_brokering_presence(),
                CheckContext {
                    calling_task: None,
                    calling_session: Some(h.session),
                    calling_sandbox: None,
                    operation_summary: "test".into(),
                },
            )
            .await
            .unwrap();
        assert_eq!(pass.agent_approval(), Some(rung));
    }
}

#[tokio::test]
async fn opted_in_launch_preissues_the_presence_capability_and_records_recipe_provenance() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let mut recipe = recipe("with-agent");
    recipe.agent_brokering = true;
    let id = h.recipes.register_recipe(recipe, h.session).await.unwrap();
    let stored = h.recipes.get_recipe(&id).await.unwrap().unwrap();
    let hash = proxenos_recipes::content_hash(&stored).unwrap();
    let _outcome = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    let capability = {
        let creates = fake.creates.lock().unwrap();
        assert_eq!(creates.len(), 1);
        assert_eq!(creates[0].recipe_content_hash, hash);
        // release-readiness T13 (R-5): and the recipe's stable id.
        assert_eq!(creates[0].recipe_id, id.0.to_string());
        creates[0]
            .spec_mounts
            .iter()
            .find_map(|mount| match mount {
                Mount::AgentSocket {
                    capability_id: Some(id),
                    ..
                } => Some(*id),
                _ => None,
            })
            .expect("launch resolves the requested agent capability")
    };
    let cap = h
        .kernel
        .capabilities
        .get(capability)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cap.grant, CapabilityGrant::agent_brokering_presence());
    assert_eq!(cap.owner_user, h.user);
    assert_eq!(cap.bound_to_session, Some(h.session));
    assert_eq!(cap.bound_to_task, None);
    h.kernel
        .capabilities
        .check(
            capability,
            &CapabilityGrant::agent_brokering_presence(),
            CheckContext {
                calling_task: None,
                calling_session: Some(h.session),
                calling_sandbox: None, // This registry captures creates without a database sandbox row.
                operation_summary: "test".into(),
            },
        )
        .await
        .unwrap();
    let rows = h
        .audit
        .query(AuditQuery {
            event_kind: Some("recipe.launched".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    let row = audit_proto::RecipeLaunchedPayload::decode(rows[0].payload.as_slice()).unwrap();
    assert_eq!(row.recipe_content_hash, hash);
    assert_eq!(row.kind_requested, "native_vm");

    // gortyn/3.2 (PRD decision 9): the registry's lifecycle view carries the
    // same hash the two audit rows do (the fake copies it from the spec at
    // create, as every backend does), so the metadata read can answer it.
    let created_id = fake.sandboxes.lock().unwrap()[0].id;
    let seen = fake
        .get(created_id)
        .await
        .unwrap()
        .expect("created sandbox");
    assert_eq!(seen.recipe_content_hash, hash);
}

/// gortyn/4.3 (P4-34): a recipe naming a forwarding target pre-issues EXACTLY
/// tag 28 AND tag 29 scoped to that ONE seat — two more than a non-agent
/// launch, never a factory. The tag-29 grant's VALUE is what this asserts, in
/// both directions: a re-`check` against `{the declared target}` passes, and
/// one against another seat fails `grant_exceeded`.
#[tokio::test]
async fn a_forwarding_recipe_preissues_exactly_the_presence_and_one_target_forward_capability() {
    const TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
    const OTHER: &str = "0b1c2d3e-4f5a-4b6c-8d7e-9f0a1b2c3d4e";

    // Two launches in one harness: a NON-AGENT one first, so what this test
    // asserts is a delta against a measured baseline rather than an absolute
    // nobody can read. The claim is "exactly TWO more than a launch without
    // the directive" — the presence capability and one target-scoped forward
    // capability, never a third and never a factory.
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let start = count_kind(&h.audit, "capability.issued").await;
    let plain = h
        .recipes
        .register_recipe(recipe("no-agent"), h.session)
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, plain, params())
        .await
        .unwrap();
    let after_plain = count_kind(&h.audit, "capability.issued").await;
    let plain_delta = after_plain - start;

    let mut recipe = recipe("forwards-to-a-seat");
    recipe.agent_brokering = true;
    recipe.agent_forward_target = Some(TARGET.into());
    let id = h.recipes.register_recipe(recipe, h.session).await.unwrap();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    let forward_delta = count_kind(&h.audit, "capability.issued").await - after_plain;
    assert_eq!(
        forward_delta,
        plain_delta + 2,
        "a forwarding launch pre-issues the presence capability AND exactly one \
         target-scoped forward capability — {forward_delta} vs the non-agent \
         baseline's {plain_delta}"
    );

    let (presence, forward) = {
        let creates = fake.creates.lock().unwrap();
        assert_eq!(creates.len(), 2);
        creates[1]
            .spec_mounts
            .iter()
            .find_map(|mount| match mount {
                Mount::AgentSocket {
                    capability_id: Some(presence),
                    forward_target_device_uuid: Some(target),
                    forward_capability_id: Some(forward),
                } => {
                    assert_eq!(target, TARGET, "the mount carries the declared target");
                    Some((*presence, *forward))
                }
                _ => None,
            })
            .expect("a forwarding launch resolves both capabilities")
    };
    assert_ne!(
        presence, forward,
        "two distinct capabilities, not one reused"
    );

    let cap = h.kernel.capabilities.get(forward).await.unwrap().unwrap();
    assert_eq!(
        cap.grant,
        CapabilityGrant::AgentForward {
            target_device_uuids: vec![TARGET.into()],
        },
        "scoped to exactly the declared seat"
    );
    assert_eq!(cap.owner_user, h.user);
    assert_eq!(cap.bound_to_session, Some(h.session));
    assert_eq!(cap.bound_to_task, None);
    assert_eq!(cap.label, "recipe_launch.forwards-to-a-seat.agent_forward");

    let context = || CheckContext {
        calling_task: None,
        calling_session: Some(h.session),
        calling_sandbox: None,
        operation_summary: "test".into(),
    };
    h.kernel
        .capabilities
        .check(
            forward,
            &CapabilityGrant::AgentForward {
                target_device_uuids: vec![TARGET.into()],
            },
            context(),
        )
        .await
        .expect("the declared target checks out");
    let err = h
        .kernel
        .capabilities
        .check(
            forward,
            &CapabilityGrant::AgentForward {
                target_device_uuids: vec![OTHER.into()],
            },
            context(),
        )
        .await
        .expect_err("another seat must not");
    assert!(
        matches!(&err, proxenos_capabilities::CapabilityError::GrantExceeded),
        "another seat must fail grant_exceeded, got {err:?}"
    );
}

// =============================================================================
// gortyn/5.1 P5-1a — a pre-rule `.mesh` row is refused at launch
// =============================================================================

/// A pre-rule `*.mesh` recipe — `recipe register --ssh` stored such rows from
/// gortyn/3.4 until the shape rule; no writer door accepts one now, so it is
/// written raw — still decodes, and its launch is refused at resolution
/// before ANY capability is minted: `capability.issued` unchanged and no
/// create reached the registry.
#[tokio::test]
async fn a_pre_rule_mesh_recipe_is_refused_at_launch_before_any_mint() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let mut legacy = recipe("legacy-seat-glob");
    legacy.id = RecipeId(Uuid::new_v4());
    legacy.network_policy.allowed_destinations.push(
        AllowedDestination::new(
            DnsHostPattern::parse("*.mesh").unwrap(),
            vec![],
            vec![Protocol::Ssh],
        )
        .unwrap(),
    );
    let blob = proxenos_recipes::codec::encode_recipe(&legacy).unwrap();
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    sqlx::query(
        "INSERT INTO recipes (id, name, enabled, descriptor_blob, created_at, updated_at) \
         VALUES (?, ?, 1, ?, ?, ?)",
    )
    .bind(legacy.id.0.to_string())
    .bind(&legacy.name)
    .bind(&blob)
    .bind(&now)
    .bind(&now)
    .execute(&h.pool)
    .await
    .unwrap();
    assert!(
        h.recipes.get_recipe(&legacy.id).await.unwrap().is_some(),
        "the pre-rule row decodes"
    );

    let before = count_kind(&h.audit, "capability.issued").await;
    let err = recipe_launch(&h.kernel, h.user, h.session, legacy.id, params())
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            RecipeLaunchError::Recipe(proxenos_recipes::RecipeError::Policy(
                proxenos_capabilities::CapabilityError::InvalidNetworkPolicy(_)
            ))
        ),
        "{err}"
    );
    assert_eq!(
        count_kind(&h.audit, "capability.issued").await,
        before,
        "refused before any mint"
    );
    assert!(fake.creates.lock().unwrap().is_empty(), "no create reached");
}

// =============================================================================
// gortyn/5.1 P5-1b / P5-13 — the fleet-seat pre-issue and its posture gate
// =============================================================================

const SEAT_A: &str = "6060a0f4-f377-446e-bf5f-0258acbb48f4";
const SEAT_B: &str = "c41d6486-5f89-4b3e-9e51-357baef8e1da";
const NOT_DECLARED: &str = "9b412944-0cff-47cc-a1d8-9da529b81d41";

/// `recipe(name)` plus `.mesh` rows for `seats` (each spelled as given).
fn seat_recipe(name: &str, seats: &[(&str, Vec<u16>)]) -> HarnessRecipe {
    let mut r = recipe(name);
    for (host, ports) in seats {
        r.network_policy.allowed_destinations.push(
            AllowedDestination::new(
                DnsHostPattern::parse(host).unwrap(),
                ports.clone(),
                vec![Protocol::Ssh],
            )
            .unwrap(),
        );
    }
    r
}

/// Two seats, one of them declared twice in another spelling — the shape
/// rule's canonical, deduplicated, sorted set is what gets minted.
fn two_seat_recipe(name: &str) -> HarnessRecipe {
    seat_recipe(
        name,
        &[
            (&format!("{SEAT_B}.mesh"), vec![]),
            (&format!("{SEAT_A}.mesh"), vec![22]),
            (&format!("{}.MESH", SEAT_B.to_ascii_uppercase()), vec![22]),
        ],
    )
}

/// P5-1b: a recipe declaring fleet seats pre-issues EXACTLY one `SshDial`
/// over its canonical, deduplicated seats — one more `capability.issued`
/// than a MEASURED non-`.mesh` baseline in the same harness — with the exact
/// value, label, owner and binding; the id and the owner reach the registry
/// in-process; and the grant re-checks both ways.
#[tokio::test]
async fn a_seat_declaring_recipe_preissues_exactly_one_ssh_dial_for_its_seats() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness_at(Some(fake.clone()), Some(EnforcePosture::On)).await;

    let start = count_kind(&h.audit, "capability.issued").await;
    let plain = h
        .recipes
        .register_recipe(recipe("no-seat"), h.session)
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, plain, params())
        .await
        .unwrap();
    let after_plain = count_kind(&h.audit, "capability.issued").await;
    let plain_delta = after_plain - start;

    let id = h
        .recipes
        .register_recipe(two_seat_recipe("dials-two-seats"), h.session)
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    let seat_delta = count_kind(&h.audit, "capability.issued").await - after_plain;
    assert_eq!(
        seat_delta,
        plain_delta + 1,
        "exactly ONE SshDial over the non-seat baseline ({plain_delta})"
    );

    let (dial, owner, plain_dial) = {
        let creates = fake.creates.lock().unwrap();
        assert_eq!(creates.len(), 2);
        (
            creates[1].ssh_dial_cap,
            creates[1].owner,
            creates[0].ssh_dial_cap,
        )
    };
    assert_eq!(plain_dial, None, "a recipe with no seat threads no dial id");
    let dial = dial.expect("the seat recipe's dial id reached the registry");
    assert_eq!(owner, h.user, "the owner reached the registry beside it");

    let cap = h.kernel.capabilities.get(dial).await.unwrap().unwrap();
    assert_eq!(
        cap.grant,
        CapabilityGrant::SshDial {
            target_device_uuids: vec![SEAT_A.to_string(), SEAT_B.to_string()],
        },
        "exactly the declared seats: canonical, deduplicated, sorted"
    );
    assert_eq!(cap.label, "recipe_launch.dials-two-seats.ssh_dial");
    assert_eq!(cap.owner_user, h.user);
    assert_eq!(cap.bound_to_session, Some(h.session));
    assert_eq!(cap.bound_to_task, None);

    check_dial(&h, dial, &[SEAT_A])
        .await
        .expect("a declared seat checks out");
    check_dial(&h, dial, &[SEAT_B])
        .await
        .expect("so does the other");
    for undeclared in [vec![NOT_DECLARED], vec![SEAT_A, NOT_DECLARED]] {
        let err = check_dial(&h, dial, &undeclared)
            .await
            .expect_err("an undeclared seat must not");
        assert!(
            matches!(err, proxenos_capabilities::CapabilityError::GrantExceeded),
            "{undeclared:?}: {err:?}"
        );
    }
}

/// The gortyn/5.3 security review's U2 (the operator's ruling, 2026-09-28): a
/// create that fails after the pre-issues REVOKES them. A backend can fail
/// after registering the sandbox's egress entry and leave it running
/// (`future/0155`); revoked, the `NetworkPolicy` and the `SshDial` it
/// registered refuse every later CONNECT. The create's own error is still
/// what the caller gets.
#[tokio::test]
async fn a_failed_create_revokes_the_launchs_pre_issues() {
    let fake =
        Arc::new(FakeSandboxRegistry::new(0).failing_create("audit append: database is locked"));
    let h = harness_at(Some(fake.clone()), Some(EnforcePosture::On)).await;
    let id = h
        .recipes
        .register_recipe(two_seat_recipe("fails-after-registration"), h.session)
        .await
        .unwrap();
    let revoked_before = count_kind(&h.audit, "capability.revoked").await;
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            RecipeLaunchError::Create(proxenos_kernel::CreateRefusal::Sandbox(
                SandboxError::Backend(m)
            )) if m.contains("database is locked")
        ),
        "the create's own error: {err}"
    );

    let (lifecycle, network_policy, ssh_dial) = {
        let creates = fake.creates.lock().unwrap();
        assert_eq!(creates.len(), 1, "the create was reached");
        (
            creates[0].lifecycle_cap,
            creates[0].network_policy_cap.expect("a policy id"),
            creates[0].ssh_dial_cap.expect("a dial id"),
        )
    };
    for (what, cap) in [
        ("lifecycle", lifecycle),
        ("network policy", network_policy),
        ("ssh dial", ssh_dial),
    ] {
        let cap = h.kernel.capabilities.get(cap).await.unwrap().unwrap();
        assert!(cap.revoked_at.is_some(), "{what}: revoked");
        assert_eq!(
            cap.revoke_reason.as_deref(),
            Some("recipe_launch: the sandbox create failed"),
            "{what}"
        );
    }
    assert_eq!(
        count_kind(&h.audit, "capability.revoked").await - revoked_before,
        3,
        "one capability.revoked row per pre-issue"
    );
    let refused = check_dial(&h, ssh_dial, &[SEAT_A]).await;
    assert!(
        matches!(
            refused,
            Err(proxenos_capabilities::CapabilityError::Revoked)
        ),
        "{refused:?}"
    );
}

/// U2 over EVERY kind of pre-issue: a seat, agent-brokering, forwarding and
/// credential-handle recipe whose create fails leaves not one of its
/// `recipe_launch.<name>.*` capabilities live — the lifecycle, the
/// `NetworkPolicy`, the `SshDial`, the presence and forward capabilities and
/// the credential use (whose handle re-validates it on every use) — and
/// writes one `capability.revoked` row for each.
#[tokio::test]
async fn a_failed_create_revokes_every_kind_of_pre_issue() {
    const TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
    let fake =
        Arc::new(FakeSandboxRegistry::new(0).failing_create("audit append: database is locked"));
    let h = harness_at(Some(fake.clone()), Some(EnforcePosture::On)).await;
    let cred = enroll_anthropic_key(&h).await;
    let mut r = two_seat_recipe("fails-with-every-pre-issue");
    r.agent_brokering = true;
    r.agent_forward_target = Some(TARGET.into());
    r.endpoint_config.base_url = "https://api.anthropic.com".into();
    r.credential_handles.push(CredentialHandleRef {
        credential_id: cred,
        operation: CredentialOperation::EnvInject("ANTHROPIC_API_KEY".into()),
        env_name: "ANTHROPIC_API_KEY".into(),
    });
    let id = h.recipes.register_recipe(r, h.session).await.unwrap();
    let revoked_before = count_kind(&h.audit, "capability.revoked").await;
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap_err();
    assert!(matches!(err, RecipeLaunchError::Create(_)), "{err}");

    let minted: Vec<_> = h
        .kernel
        .capabilities
        .list_for_session(h.session)
        .await
        .unwrap()
        .into_iter()
        .filter(|c| {
            c.label
                .starts_with("recipe_launch.fails-with-every-pre-issue.")
        })
        .collect();
    let mut kinds: Vec<_> = minted
        .iter()
        .map(|c| c.label.rsplit('.').next().unwrap().to_owned())
        .collect();
    kinds.sort();
    assert_eq!(
        kinds,
        [
            "agent_brokering",
            "agent_forward",
            "credential_use",
            "network_policy",
            "sandbox_lifecycle",
            "ssh_dial"
        ],
        "every kind of pre-issue was minted"
    );
    for cap in &minted {
        assert!(cap.revoked_at.is_some(), "{}: revoked", cap.label);
        assert_eq!(
            cap.revoke_reason.as_deref(),
            Some("recipe_launch: the sandbox create failed"),
            "{}",
            cap.label
        );
    }
    assert_eq!(
        count_kind(&h.audit, "capability.revoked").await - revoked_before,
        minted.len(),
        "one capability.revoked row per pre-issue"
    );
}

/// The launch's own capabilities (labelled `recipe_launch.<name>.*`) are
/// exactly `kinds`, each revoked with `reason`.
async fn assert_launch_caps_revoked(h: &Harness, name: &str, kinds: &[&str], reason: &str) {
    let prefix = format!("recipe_launch.{name}.");
    let minted: Vec<_> = h
        .kernel
        .capabilities
        .list_for_session(h.session)
        .await
        .unwrap()
        .into_iter()
        .filter(|c| c.label.starts_with(&prefix))
        .collect();
    let mut found: Vec<_> = minted.iter().map(|c| &c.label[prefix.len()..]).collect();
    found.sort_unstable();
    assert_eq!(found, kinds, "the pre-issues that were minted");
    for cap in &minted {
        assert!(cap.revoked_at.is_some(), "{}: revoked", cap.label);
        assert_eq!(cap.revoke_reason.as_deref(), Some(reason), "{}", cap.label);
    }
}

/// owed/release-readiness/t13/25: a launch whose credential handle is refused
/// (no such credential) revokes every pre-issue it had made, the refused
/// handle's own `credential_use` included, with one row each. The caller gets
/// the credential's error, and nothing is created.
#[tokio::test]
async fn a_refused_credential_handle_revokes_the_launchs_pre_issues() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness_at(Some(fake.clone()), Some(EnforcePosture::On)).await;
    let mut r = two_seat_recipe("no-such-credential");
    r.agent_brokering = true;
    r.endpoint_config.base_url = "https://api.anthropic.com".into();
    r.credential_handles.push(CredentialHandleRef {
        credential_id: CredentialId(Uuid::new_v4()),
        operation: CredentialOperation::EnvInject("ANTHROPIC_API_KEY".into()),
        env_name: "ANTHROPIC_API_KEY".into(),
    });
    let id = h.recipes.register_recipe(r, h.session).await.unwrap();
    let revoked_before = count_kind(&h.audit, "capability.revoked").await;

    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            RecipeLaunchError::Credential(proxenos_credentials::CredentialError::NotFound)
        ),
        "the credential's own error: {err}"
    );
    assert!(fake.creates.lock().unwrap().is_empty(), "nothing created");
    let kinds = [
        "agent_brokering",
        "credential_use",
        "network_policy",
        "sandbox_lifecycle",
        "ssh_dial",
    ];
    assert_launch_caps_revoked(
        &h,
        "no-such-credential",
        &kinds,
        "recipe_launch: a pre-issue failed",
    )
    .await;
    assert_eq!(
        count_kind(&h.audit, "capability.revoked").await - revoked_before,
        kinds.len(),
        "one capability.revoked row per pre-issue"
    );
}

/// owed/release-readiness/t13/25, a store fault: when a later mint fails, the
/// ones before it are revoked. The trigger refuses only the `ssh_dial` row,
/// the third mint, so two pre-issues exist when the launch fails.
#[tokio::test]
async fn a_mint_that_fails_revokes_the_pre_issues_before_it() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness_at(Some(fake.clone()), Some(EnforcePosture::On)).await;
    let id = h
        .recipes
        .register_recipe(two_seat_recipe("dial-mint-fails"), h.session)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TRIGGER refuse_dial BEFORE INSERT ON capabilities \
         WHEN NEW.grant_kind = 'ssh_dial' BEGIN \
         SELECT RAISE(ABORT, 'refused by the test'); END",
    )
    .execute(&h.pool)
    .await
    .unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap_err();
    assert!(
        matches!(&err, RecipeLaunchError::Capability(_))
            && err.to_string().contains("refused by the test"),
        "the store's own error: {err}"
    );
    assert!(fake.creates.lock().unwrap().is_empty(), "nothing created");
    assert_launch_caps_revoked(
        &h,
        "dial-mint-fails",
        &["network_policy", "sandbox_lifecycle"],
        "recipe_launch: a pre-issue failed",
    )
    .await;
}

/// Re-check `dial` against `SshDial{seats}` as the launching session.
async fn check_dial(
    h: &Harness,
    dial: CapabilityId,
    seats: &[&str],
) -> Result<CapabilityCheckPass, proxenos_capabilities::CapabilityError> {
    h.kernel
        .capabilities
        .check(
            dial,
            &CapabilityGrant::SshDial {
                target_device_uuids: seats.iter().map(|s| s.to_string()).collect(),
            },
            CheckContext {
                calling_task: None,
                calling_session: Some(h.session),
                calling_sandbox: None,
                operation_summary: "test".into(),
            },
        )
        .await
}

/// P5-13: the posture table. Only (`on`, `.mesh`) and (any posture, no
/// `.mesh`) launch; `off`, `audit` and NO grant plane (kernel tests only,
/// which counts as `off`) refuse a seat-declaring recipe `bad_request`,
/// naming the posture and the arming runbook, with the capability count
/// unchanged — the refusal comes before ANY mint.
#[cfg(not(windows))]
#[tokio::test]
async fn a_seat_declaring_recipe_launches_only_at_posture_on() {
    let seat = || seat_recipe("seat", &[(&format!("{SEAT_A}.mesh"), vec![])]);
    let cases = [
        (None, "off"),
        (Some(EnforcePosture::Off), "off"),
        (Some(EnforcePosture::Audit), "audit"),
        (Some(EnforcePosture::On), "on"),
    ];
    for (posture, name) in cases {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        let h = harness_at(Some(fake.clone()), posture).await;

        let plain = h
            .recipes
            .register_recipe(recipe("plain"), h.session)
            .await
            .unwrap();
        recipe_launch(&h.kernel, h.user, h.session, plain, params())
            .await
            .unwrap_or_else(|e| panic!("{name}: a recipe with no seat launches: {e}"));

        // Registration is allowed at every posture: launch is the gate.
        let id = h
            .recipes
            .register_recipe(seat(), h.session)
            .await
            .unwrap_or_else(|e| panic!("{name}: registering a seat recipe: {e}"));
        let before = count_kind(&h.audit, "capability.issued").await;
        let outcome = recipe_launch(&h.kernel, h.user, h.session, id, params()).await;
        if posture == Some(EnforcePosture::On) {
            outcome.expect("on: the seat recipe launches");
            assert_eq!(fake.creates.lock().unwrap().len(), 2);
            continue;
        }
        let err = outcome.expect_err("refused below on");
        assert!(
            matches!(&err, RecipeLaunchError::FleetSeatNeedsArmedSeat { posture } if *posture == name),
            "{name}: {err}"
        );
        let msg = err.to_string();
        assert!(msg.contains(&format!("this seat is `{name}`")), "{msg}");
        assert!(msg.contains("phase-1-grant-arming-runbook.md"), "{msg}");
        assert_eq!(
            count_kind(&h.audit, "capability.issued").await,
            before,
            "{name}: refused before any mint"
        );
        assert_eq!(fake.creates.lock().unwrap().len(), 1, "{name}: no create");
    }
}

/// A stored recipe whose kind does not exist (the removed container's, ADR 0039)
/// refuses before any mint, on every system, and never reaches create. The same
/// recipe, updated in place to the VM, launches.
#[tokio::test]
async fn a_recipe_whose_kind_does_not_exist_refuses_before_any_mint() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(recipe("old"), h.session)
        .await
        .unwrap();
    // As an earlier version stored it: no door writes such a row any more.
    let mut old = h.recipes.get_recipe(&id).await.unwrap().unwrap();
    old.kind_requested = SandboxKindRequest::Unknown(1);
    sqlx::query("UPDATE recipes SET descriptor_blob = ? WHERE id = ?")
        .bind(proxenos_recipes::codec::encode_recipe(&old).unwrap())
        .bind(id.0.to_string())
        .execute(&h.pool)
        .await
        .unwrap();
    let before = count_kind(&h.audit, "capability.issued").await;
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("the kind does not exist");
    assert!(
        matches!(
            &err,
            RecipeLaunchError::Recipe(proxenos_recipes::RecipeError::InvalidEncoding(m))
                if *m == "unknown sandbox kind"
        ),
        "{err}"
    );
    assert_eq!(
        count_kind(&h.audit, "capability.issued").await,
        before,
        "refused before any mint"
    );
    assert!(fake.creates.lock().unwrap().is_empty(), "no create");

    let mut changed = old.clone();
    changed.kind_requested = SandboxKindRequest::NativeVm;
    h.recipes
        .update_recipe(
            changed,
            &proxenos_recipes::content_hash(&old).unwrap(),
            h.session,
        )
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect("the changed recipe launches");
    assert_eq!(fake.creates.lock().unwrap().len(), 1);
}

// =============================================================================
// release-readiness future/0141 B-lite: the managed harness folder
// =============================================================================

/// A recipe with both roles, launched with only the workspace path.
fn two_roles(name: &str) -> HarnessRecipe {
    let mut r = recipe(name);
    r.mount_spec.push(RecipeMount {
        role: MountRole::Harness,
        guest_path: PathBuf::from("/harness"),
        read_write: true,
    });
    r
}

/// Whether a launch names the recipe's own harness folder itself: possible only
/// where that role binds a folder. An image tier refuses any path for it.
#[cfg(unix)]
const SUPPLIED: &[bool] = if cfg!(target_os = "macos") {
    &[false, true]
} else {
    &[false]
};

#[cfg(unix)]
fn with_harness(path: PathBuf) -> LaunchParams {
    LaunchParams {
        host_paths: vec![
            (MountRole::Workspace, host_proj()),
            (MountRole::Harness, path),
        ],
        harness_image: None,
    }
}

/// [`harness`] with the managed collection in a tempdir — never the real home.
async fn managed_rig(fake: Arc<FakeSandboxRegistry>) -> (Harness, TempDir, PathBuf) {
    let h = harness(Some(fake)).await;
    let home = TempDir::new().unwrap();
    // Resolved, as a bind is: the scratch folder lies behind `/var` on macOS.
    let collection = std::fs::canonicalize(home.path())
        .unwrap()
        .join(".proxenos")
        .join("recipes");
    h.kernel
        .harness_collection
        .set(Ok(collection.clone()))
        .unwrap();
    (h, home, collection)
}

#[cfg(target_os = "macos")]
fn bound_harness(fake: &FakeSandboxRegistry, create: usize) -> PathBuf {
    fake.creates.lock().unwrap()[create]
        .spec_mounts
        .iter()
        .find_map(|m| match m {
            Mount::Bind { host, guest, .. } if guest == &PathBuf::from("/harness") => {
                Some(host.clone())
            }
            _ => None,
        })
        .expect("a harness bind")
}

#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn an_omitted_harness_path_binds_the_managed_folder() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("claude-code"), h.session)
        .await
        .unwrap();

    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();

    let payload = own_folder(&collection, id);
    assert_eq!(bound_harness(&fake, 0), payload);
    assert!(payload.is_dir(), "created on first launch");
}

/// release-readiness T13: the folder is keyed by the stable id.
fn own_folder(collection: &std::path::Path, id: RecipeId) -> PathBuf {
    collection.join(id.0.to_string()).join("harness")
}

#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn a_second_launch_is_refused_while_the_first_sandbox_runs() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, _collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("hermes"), h.session)
        .await
        .unwrap();

    let first = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    let issued = count_kind(&h.audit, "capability.issued").await;

    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("the folder is held");
    assert!(
        matches!(&err, RecipeLaunchError::HarnessFolder(HarnessFolderError::InUse { holder, .. }) if *holder == first.sandbox.id),
        "{err}"
    );
    assert!(
        err.to_string().contains(&first.sandbox.id.0.to_string()),
        "names the holder: {err}"
    );
    assert_eq!(fake.creates.lock().unwrap().len(), 1, "no second create");
    assert_eq!(
        count_kind(&h.audit, "capability.issued").await,
        issued,
        "refused before any mint"
    );

    // An observed exit frees the folder; the next launch adopts it.
    fake.terminate(first.sandbox.id);
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    assert_eq!(bound_harness(&fake, 1), bound_harness(&fake, 0));
}

#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn a_supplied_path_that_is_the_managed_folder_takes_the_same_rule() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();

    // An explicit spelling of the recipe's own path is the managed folder.
    let explicit = own_folder(&collection, id);
    let err = recipe_launch(&h.kernel, h.user, h.session, id, with_harness(explicit))
        .await
        .expect_err("same folder, same rule");
    assert!(
        matches!(
            err,
            RecipeLaunchError::HarnessFolder(HarnessFolderError::InUse { .. })
        ),
        "{err}"
    );
}

#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn another_path_inside_the_collection_is_refused() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    let other = collection
        .join("00000000-0000-4000-8000-0000000000ff")
        .join("harness");
    for foreign in [
        other,
        collection.join(id.0.to_string()),
        own_folder(&collection, id).join("sub"),
    ] {
        let err = recipe_launch(
            &h.kernel,
            h.user,
            h.session,
            id,
            with_harness(foreign.clone()),
        )
        .await
        .expect_err("not this recipe's folder");
        assert!(
            matches!(&err, RecipeLaunchError::HarnessFolder(HarnessFolderError::ForeignManagedPath { expected }) if *expected == own_folder(&collection, id)),
            "{}: {err}",
            foreign.display()
        );
    }
    assert!(fake.creates.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn an_explicit_path_outside_the_collection_keeps_the_override() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, _collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    for _ in 0..2 {
        recipe_launch(
            &h.kernel,
            h.user,
            h.session,
            id,
            with_harness(host_harness()),
        )
        .await
        .unwrap();
    }
    assert_eq!(bound_harness(&fake, 1), host_harness());
}

/// release-readiness T13 (0268): a RENAME is an in-place update, so it
/// moves nothing on disk — the next launch gets the same folder or image. Splice:
/// keying the folder by name (or re-minting the id on update) turns this red.
#[cfg(unix)]
#[tokio::test]
async fn a_rename_moves_nothing_on_disk() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    let first = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    let kept = kept_harness(&fake);
    assert_own_harness(&kept, &collection, id);
    let login = login_in(&kept);
    std::fs::write(&login, b"signed-in").unwrap();
    fake.terminate(first.sandbox.id);

    let loaded = h.recipes.get_recipe(&id).await.unwrap().unwrap();
    let mut renamed = loaded.clone();
    renamed.name = "pi-renamed".into();
    h.recipes
        .update_recipe(
            renamed,
            &proxenos_recipes::content_hash(&loaded).unwrap(),
            h.session,
        )
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    assert_eq!(kept_harness(&fake), kept);
    assert_eq!(std::fs::read(&login).unwrap(), b"signed-in");
}

/// release-readiness T13 (0268): a SAVE (any in-place edit) keeps the
/// harness folder or image, its sign-in included. Splice: the app's old
/// remove-then-register (a new id) turns this red.
#[cfg(unix)]
#[tokio::test]
async fn a_save_keeps_the_harness_folder() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, _collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("hermes"), h.session)
        .await
        .unwrap();
    let first = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    let kept = kept_harness(&fake);
    let login = login_in(&kept);
    std::fs::write(&login, b"token-file").unwrap();
    fake.terminate(first.sandbox.id);

    let loaded = h.recipes.get_recipe(&id).await.unwrap().unwrap();
    let mut edited = loaded.clone();
    edited.recipe_version = "2".into();
    edited.limits.memory_bytes /= 2;
    h.recipes
        .update_recipe(
            edited,
            &proxenos_recipes::content_hash(&loaded).unwrap(),
            h.session,
        )
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    assert_eq!(kept_harness(&fake), kept);
    assert_eq!(std::fs::read(&login).unwrap(), b"token-file");
}

/// release-readiness T13: a name the retired folder-name guard refused now
/// launches into its id folder.
#[cfg(unix)]
#[tokio::test]
async fn any_recipe_name_launches_into_its_id_folder() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("my recipe"), h.session)
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    assert_own_harness(&kept_harness(&fake), &collection, id);
}

/// release-readiness T13 (R-12, Q2, Q3): every role's supplied path is
/// tested against the collection BEFORE any mint — inside another recipe's
/// folder, the own folder through a non-harness role, and a path CONTAINING
/// the collection (a home-directory workspace) are each refused — even for a recipe that declares no harness mount, so the
/// harness-role early returns do not skip it. Splice: running the check only
/// for the harness role (today's) turns the workspace rows red.
#[cfg(not(windows))] // Windows HCS takes the harness image on every kind
#[tokio::test]
async fn a_launch_refuses_any_role_inside_or_containing_the_collection() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, home, collection) = managed_rig(fake.clone()).await;
    let workspace_only = h
        .recipes
        .register_recipe(recipe("ws-only"), h.session)
        .await
        .unwrap();
    let both = h
        .recipes
        .register_recipe(two_roles("both"), h.session)
        .await
        .unwrap();
    let issued = count_kind(&h.audit, "capability.issued").await;
    let other_folder = own_folder(&collection, both);
    let workspace = |path: PathBuf| LaunchParams {
        host_paths: vec![(MountRole::Workspace, path)],
        harness_image: None,
    };
    let cases: Vec<(RecipeId, LaunchParams, &str)> = vec![
        (workspace_only, workspace(other_folder.clone()), "inside"),
        (
            workspace_only,
            workspace(home.path().to_path_buf()),
            "contains",
        ),
        (
            workspace_only,
            workspace(home.path().join(".proxenos")),
            "contains",
        ),
        (
            both,
            LaunchParams {
                host_paths: vec![(MountRole::Workspace, own_folder(&collection, both))],
                harness_image: None,
            },
            "inside",
        ),
    ];
    for (id, launch, shape) in cases {
        let shown = format!("{:?}", launch.host_paths);
        let err = recipe_launch(&h.kernel, h.user, h.session, id, launch)
            .await
            .expect_err("refused");
        let ok = match shape {
            "inside" => matches!(
                &err,
                RecipeLaunchError::HarnessFolder(HarnessFolderError::ManagedCollectionPath {
                    role: "workspace",
                    ..
                })
            ),
            _ => matches!(
                &err,
                RecipeLaunchError::HarnessFolder(HarnessFolderError::ContainsCollection { .. })
            ),
        };
        // (bad_request on the wire: the dispatch table's own test.)
        assert!(ok, "{shown}: {err}");
    }
    assert!(fake.creates.lock().unwrap().is_empty());
    assert_eq!(
        count_kind(&h.audit, "capability.issued").await,
        issued,
        "refused before any mint"
    );
}

/// release-readiness T13 (R-12): the collection refusal holds on a tier
/// where the harness role does NOT bind (a NativeVm launch on the VM-floor
/// tiers), for a recipe that declares a harness, so the managed-folder
/// guard's tier arm does not skip it either. Splice: the step placed behind
/// `if !harness_binds { return }` turns this red.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn the_collection_refusal_holds_where_the_harness_does_not_bind() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let vm = two_roles("vm-both");
    let id = h.recipes.register_recipe(vm, h.session).await.unwrap();
    let err = recipe_launch(
        &h.kernel,
        h.user,
        h.session,
        id,
        LaunchParams {
            host_paths: vec![(MountRole::Workspace, own_folder(&collection, id))],
            harness_image: None,
        },
    )
    .await
    .expect_err("refused on the VM tier");
    assert!(
        matches!(
            &err,
            RecipeLaunchError::HarnessFolder(HarnessFolderError::ManagedCollectionPath {
                role: "workspace",
                ..
            })
        ),
        "{err}"
    );
    assert!(fake.creates.lock().unwrap().is_empty());
}

/// release-readiness T13 (Q5): the collection's canonical spelling, recorded
/// beside the configured one, catches a collection-side alias; the own
/// folder through that spelling is refused with the expected path.
#[cfg(not(windows))] // Windows HCS takes the harness image on every kind
#[tokio::test]
async fn the_canonical_collection_spelling_is_tested_too() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, home, collection) = managed_rig(fake.clone()).await;
    let alias = home.path().join("alias-of-recipes");
    h.kernel
        .harness_collection_canonical
        .set(alias.clone())
        .unwrap();
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    let err = recipe_launch(
        &h.kernel,
        h.user,
        h.session,
        id,
        LaunchParams {
            host_paths: vec![(MountRole::Workspace, alias.join("x"))],
            harness_image: None,
        },
    )
    .await
    .expect_err("inside the alias");
    assert!(
        matches!(
            &err,
            RecipeLaunchError::HarnessFolder(HarnessFolderError::ManagedCollectionPath { .. })
        ),
        "{err}"
    );
    if cfg!(target_os = "macos") {
        let launch = with_harness(alias.join(id.0.to_string()).join("harness"));
        let err = recipe_launch(&h.kernel, h.user, h.session, id, launch)
            .await
            .expect_err("the own folder by the other spelling");
        assert!(
            matches!(&err, RecipeLaunchError::HarnessFolder(HarnessFolderError::ForeignManagedPath { expected }) if *expected == own_folder(&collection, id)),
            "{err}"
        );
    }
    assert!(fake.creates.lock().unwrap().is_empty());
}

/// A `~/.proxenos` that the operator made a link still launches: proxd resolved
/// it when it started, and binds the folder behind it, whether the harness path
/// is omitted or names the own folder by the configured spelling.
#[cfg(unix)]
#[tokio::test]
async fn the_managed_folder_is_bound_behind_the_operators_own_link() {
    for &supplied in SUPPLIED {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        let h = harness(Some(fake.clone())).await;
        let tmp = TempDir::new().unwrap();
        let home = std::fs::canonicalize(tmp.path()).unwrap();
        std::fs::create_dir(home.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink("elsewhere", home.join(".proxenos")).unwrap();
        let collection = home.join(".proxenos/recipes");
        let behind = home.join("elsewhere/recipes");
        record_collection(&h.kernel, Ok(collection.clone()));
        let id = h
            .recipes
            .register_recipe(two_roles("linked-home"), h.session)
            .await
            .unwrap();
        let launch = if supplied {
            with_harness(own_folder(&collection, id))
        } else {
            params()
        };
        let again = launch.clone();
        recipe_launch(&h.kernel, h.user, h.session, id, launch)
            .await
            .unwrap();
        assert_own_harness(&kept_harness(&fake), &behind, id);
        // It is the managed folder: held, so a second launch is refused.
        let err = recipe_launch(&h.kernel, h.user, h.session, id, again)
            .await
            .expect_err("the first sandbox runs");
        assert!(matches!(err, RecipeLaunchError::HarnessFolder(_)), "{err}");
    }
}

/// Only what stands above the collection is the operator's to link. The
/// collection itself is proxd's: a link in its place is not adopted, whether it
/// was there when proxd started or not, and nothing is made behind it.
#[cfg(unix)]
#[tokio::test]
async fn a_collection_that_is_a_link_is_not_adopted() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    for (&supplied, before_the_start) in SUPPLIED
        .iter()
        .flat_map(|supplied| [(supplied, true), (supplied, false)])
    {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        let h = harness(Some(fake.clone())).await;
        let tmp = TempDir::new().unwrap();
        let home = std::fs::canonicalize(tmp.path()).unwrap();
        let behind = home.join("elsewhere");
        // Private, so only the link speaks against it.
        std::fs::create_dir(&behind).unwrap();
        std::fs::set_permissions(&behind, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::create_dir(home.join(".proxenos")).unwrap();
        let collection = home.join(".proxenos/recipes");
        if before_the_start {
            symlink(&behind, &collection).unwrap();
            record_collection(&h.kernel, Ok(collection.clone()));
        } else {
            record_collection(&h.kernel, Ok(collection.clone()));
            symlink(&behind, &collection).unwrap();
        }
        let id = h
            .recipes
            .register_recipe(two_roles("linked-collection"), h.session)
            .await
            .unwrap();
        let launch = if supplied {
            with_harness(own_folder(&collection, id))
        } else {
            params()
        };
        let issued = count_kind(&h.audit, "capability.issued").await;
        let refusal = recipe_launch(&h.kernel, h.user, h.session, id, launch)
            .await
            .expect_err("a link in the collection's place")
            .to_string();
        assert!(
            refusal.contains(&collection.display().to_string()) && refusal.contains("a link"),
            "{refusal}"
        );
        assert_eq!(count_kind(&h.audit, "capability.issued").await, issued);
        assert_eq!(std::fs::read_dir(&behind).unwrap().count(), 0);
        assert!(fake.creates.lock().unwrap().is_empty());
    }
}

/// A link that takes the place of `~/.proxenos` after proxd started is refused
/// before anything is minted or made behind it, whether the harness path is
/// omitted or supplied.
#[cfg(unix)]
#[tokio::test]
async fn a_link_put_above_the_collection_after_the_start_is_refused() {
    for &supplied in SUPPLIED {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        let h = harness(Some(fake.clone())).await;
        let tmp = TempDir::new().unwrap();
        let home = std::fs::canonicalize(tmp.path()).unwrap();
        let behind = home.join("elsewhere");
        std::fs::create_dir(&behind).unwrap();
        let collection = home.join(".proxenos/recipes");
        record_collection(&h.kernel, Ok(collection.clone()));
        std::os::unix::fs::symlink(&behind, home.join(".proxenos")).unwrap();
        let id = h
            .recipes
            .register_recipe(two_roles("linked-late"), h.session)
            .await
            .unwrap();
        let launch = if supplied {
            with_harness(own_folder(&collection, id))
        } else {
            params()
        };
        let issued = count_kind(&h.audit, "capability.issued").await;
        let err = recipe_launch(&h.kernel, h.user, h.session, id, launch)
            .await
            .expect_err("a link that was not there at the start");
        assert!(matches!(err, RecipeLaunchError::SharedPath(_)), "{err}");
        assert_eq!(count_kind(&h.audit, "capability.issued").await, issued);
        assert_eq!(std::fs::read_dir(&behind).unwrap().count(), 0);
        assert!(fake.creates.lock().unwrap().is_empty());
    }
}

/// The placement check sees the folder that is bound: a state directory behind
/// the operator's link is refused though the configured spelling is beside it.
#[cfg(unix)]
#[tokio::test]
async fn a_state_dir_behind_the_operators_link_is_not_shared_with_the_collection() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let tmp = TempDir::new().unwrap();
    let home = std::fs::canonicalize(tmp.path()).unwrap();
    std::fs::create_dir(home.join("elsewhere")).unwrap();
    std::os::unix::fs::symlink("elsewhere", home.join(".proxenos")).unwrap();
    record_collection(&h.kernel, Ok(home.join(".proxenos/recipes")));
    h.kernel.state_dir.set(home.join("elsewhere")).unwrap();
    let id = h
        .recipes
        .register_recipe(two_roles("state-behind"), h.session)
        .await
        .unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("the collection is in the state directory");
    // For a recipe whose harness is an image, the same refusal in its own words.
    let refusal = match &err {
        RecipeLaunchError::HarnessFolder(HarnessFolderError::ForImage { inner }) => inner,
        RecipeLaunchError::HarnessFolder(refusal) => refusal,
        _ => panic!("{err}"),
    };
    assert!(
        matches!(refusal, HarnessFolderError::Placement { .. }),
        "{err}"
    );
    assert!(!home.join("elsewhere/recipes").exists());
}

/// Where proxd's home is no absolute path, its harness folder is refused and not
/// made in proxd's working folder.
#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn a_collection_below_a_relative_home_is_refused() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let home = format!("relative-home-{}", Uuid::new_v4());
    let collection = PathBuf::from(&home).join(".proxenos/recipes");
    record_collection(&h.kernel, Ok(collection.clone()));
    let id = h
        .recipes
        .register_recipe(two_roles("homeless"), h.session)
        .await
        .unwrap();
    let issued = count_kind(&h.audit, "capability.issued").await;
    for &supplied in SUPPLIED {
        let launch = if supplied {
            with_harness(own_folder(&collection, id))
        } else {
            params()
        };
        let launched = recipe_launch(&h.kernel, h.user, h.session, id, launch).await;
        let made = std::fs::remove_dir_all(&home).is_ok();
        let err = launched.expect_err("no absolute path");
        assert!(err.to_string().contains("not absolute"), "{err}");
        assert!(!made, "nothing is made in the working folder");
    }
    assert_eq!(count_kind(&h.audit, "capability.issued").await, issued);
    assert!(fake.creates.lock().unwrap().is_empty());
}

/// A home that is reached through a link (`/home` for `/var/home`), with the
/// state directory at its default place below it: both launch, and what proxd
/// keeps for the recipe is bound behind the link.
#[cfg(unix)]
#[tokio::test]
async fn a_home_behind_a_link_launches_with_the_default_folders() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let tmp = TempDir::new().unwrap();
    let base = std::fs::canonicalize(tmp.path()).unwrap();
    std::fs::create_dir(base.join("var-home")).unwrap();
    std::os::unix::fs::symlink("var-home", base.join("home")).unwrap();
    let home = base.join("home");
    let state = if cfg!(target_os = "macos") {
        "Library/Application Support/proxenos"
    } else {
        ".local/share/proxenos"
    };
    std::fs::create_dir_all(home.join(state)).unwrap();
    h.kernel.state_dir.set(home.join(state)).unwrap();
    record_collection(&h.kernel, Ok(home.join(".proxenos/recipes")));
    let id = h
        .recipes
        .register_recipe(two_roles("linked-home"), h.session)
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    let kept = kept_harness(&fake);
    assert!(
        kept.starts_with(base.join("var-home/.proxenos/recipes")),
        "{kept:?}"
    );
}

/// The harness is the recipe's own by its whole path: its folder, which the launch
/// made, or its image, whose directory the launch made (the file is the backend's).
#[cfg(unix)]
fn assert_own_harness(kept: &std::path::Path, collection: &std::path::Path, id: RecipeId) {
    #[cfg(target_os = "macos")]
    let (own, made) = (own_folder(collection, id), kept);
    #[cfg(not(target_os = "macos"))]
    let (own, made) = (own_image(collection, id), kept.parent().unwrap());
    assert_eq!(kept, own);
    assert!(made.is_dir(), "not made: {}", made.display());
}

/// Where a test leaves a sign-in: in the harness folder, or as the image file,
/// which only a backend makes.
#[cfg(unix)]
fn login_in(kept: &std::path::Path) -> PathBuf {
    if kept.is_dir() {
        kept.join("login")
    } else {
        kept.to_path_buf()
    }
}

/// The host path of the harness folder or image in the last create.
#[cfg(unix)]
fn kept_harness(fake: &FakeSandboxRegistry) -> PathBuf {
    let creates = fake.creates.lock().unwrap();
    let harness = |m: &Mount| match m {
        Mount::Bind { host, guest, .. } if guest == &PathBuf::from("/harness") => {
            Some(host.clone())
        }
        Mount::HarnessImage { image, .. } => Some(image.clone()),
        _ => None,
    };
    let last = creates.last().expect("a create");
    last.spec_mounts
        .iter()
        .find_map(harness)
        .expect("a harness mount")
}

/// The operator moves what `~/.proxenos` is while proxd runs. Pointed elsewhere,
/// the link is refused, and nothing is made at its old or its new target; back
/// where it was, it is followed again. The folder itself in the link's place is
/// used, and it is still the one that a running sandbox holds.
#[cfg(unix)]
#[tokio::test]
async fn a_link_above_the_collection_is_followed_only_where_it_led_at_the_start() {
    use std::os::unix::fs::symlink;
    for &supplied in SUPPLIED {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        let h = harness(Some(fake.clone())).await;
        let tmp = TempDir::new().unwrap();
        let home = std::fs::canonicalize(tmp.path()).unwrap();
        let (old, new) = (home.join("old"), home.join("new"));
        std::fs::create_dir(&old).unwrap();
        std::fs::create_dir(&new).unwrap();
        let link = home.join(".proxenos");
        symlink(&old, &link).unwrap();
        let collection = link.join("recipes");
        record_collection(&h.kernel, Ok(collection.clone()));
        let id = h
            .recipes
            .register_recipe(two_roles("moved"), h.session)
            .await
            .unwrap();
        let launch = || {
            let launch = if supplied {
                with_harness(own_folder(&collection, id))
            } else {
                params()
            };
            recipe_launch(&h.kernel, h.user, h.session, id, launch)
        };

        std::fs::remove_file(&link).unwrap();
        symlink(&new, &link).unwrap();
        let issued = count_kind(&h.audit, "capability.issued").await;
        let err = launch().await.expect_err("it leads elsewhere now");
        assert!(matches!(err, RecipeLaunchError::SharedPath(_)), "{err}");
        assert!(
            err.to_string().contains(&new.display().to_string()),
            "{err}"
        );
        assert_eq!(count_kind(&h.audit, "capability.issued").await, issued);
        for target in [&old, &new] {
            assert_eq!(std::fs::read_dir(target).unwrap().count(), 0);
        }

        std::fs::remove_file(&link).unwrap();
        symlink(&old, &link).unwrap();
        let launched = launch().await.expect("it leads where it led");
        assert!(kept_harness(&fake).starts_with(old.join("recipes")));

        std::fs::remove_file(&link).unwrap();
        std::fs::rename(&old, &link).unwrap();
        let err = launch().await.expect_err("the first sandbox has it open");
        assert!(
            matches!(
                &err,
                RecipeLaunchError::HarnessFolder(
                    HarnessFolderError::InUse { holder, .. }
                        | HarnessFolderError::ImageInUse { holder, .. }
                ) if *holder == launched.sandbox.id
            ),
            "{err}"
        );
        assert_eq!(fake.creates.lock().unwrap().len(), 1);
        fake.terminate(launched.sandbox.id);
        launch().await.expect("nobody holds it now");
        assert!(kept_harness(&fake).starts_with(&collection));
    }
}

/// t13/22, with a look that takes its time: a caller that is gone when the look
/// at its workspace is over gets no sandbox, and the pre-issues are revoked.
#[tokio::test]
async fn a_caller_gone_during_the_look_gets_no_sandbox() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(recipe("slow-look"), h.session)
        .await
        .unwrap();
    let stop = proxenos_sandbox::ExecStop::new();
    let looks = &h.kernel.shared_path_looks;
    let every_place = u32::try_from(looks.available_permits()).unwrap();
    let before = count_kind(&h.audit, "capability.issued").await;
    let mut places = looks.acquire_many(every_place).await.unwrap();
    let launch = recipe_launch_until(&h.kernel, h.user, h.session, id, params(), stop.clone());
    let caller = async {
        // One place, given back, stays free until the first look waits for it: then
        // it is that look's at once.
        loop {
            drop(places.split(1).unwrap());
            if looks.available_permits() == 0 {
                break;
            }
            places.merge(looks.try_acquire().unwrap());
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // The queue is fair, so the place comes back here before a second look
        // gets one.
        places.merge(looks.acquire().await.unwrap());
        while count_kind(&h.audit, "capability.issued").await < before + 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // Time for a launch that asks for its caller before the look to do so.
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(fake.creates.lock().unwrap().is_empty());
        stop.stop(proxenos_sandbox::ExecStopCause::ClientDisconnected);
        drop(places);
    };
    let both = async { tokio::join!(launch, caller) };
    let (launched, ()) = tokio::time::timeout(Duration::from_secs(60), both)
        .await
        .expect("the launch gets its looks and ends");
    let err = launched.expect_err("its caller is gone");
    assert!(matches!(err, RecipeLaunchError::Stopped), "{err}");
    assert!(stop.ended(), "the stop ended the launch");
    assert!(fake.creates.lock().unwrap().is_empty(), "nothing created");
    let issued = count_kind(&h.audit, "capability.issued").await - before;
    assert_eq!(count_kind(&h.audit, "capability.revoked").await, issued);
}

/// Where the collection is a link and stands behind a link of the operator's, a
/// workspace that holds it by none of its other names is refused as well.
#[cfg(unix)]
#[tokio::test]
async fn a_path_that_contains_the_collection_behind_two_links_is_refused() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let tmp = TempDir::new().unwrap();
    let home = std::fs::canonicalize(tmp.path()).unwrap();
    for folder in ["dot", "data"] {
        std::fs::create_dir(home.join(folder)).unwrap();
    }
    std::os::unix::fs::symlink("dot", home.join(".proxenos")).unwrap();
    std::os::unix::fs::symlink("../data", home.join("dot/recipes")).unwrap();
    record_collection(&h.kernel, Ok(home.join(".proxenos/recipes")));
    let id = h
        .recipes
        .register_recipe(recipe("around"), h.session)
        .await
        .unwrap();
    for folder in ["dot", "data"] {
        let launch = LaunchParams {
            host_paths: vec![(MountRole::Workspace, home.join(folder))],
            harness_image: None,
        };
        let err = recipe_launch(&h.kernel, h.user, h.session, id, launch)
            .await
            .expect_err("the collection's folder, or the one that holds its link");
        assert!(
            matches!(err, RecipeLaunchError::HarnessFolder(_)),
            "{folder}: {err}"
        );
    }
    assert!(fake.creates.lock().unwrap().is_empty());
}

/// A launch warns (threat-model N12) by the path that the caller gave as well as
/// by the resolved one: the daemon's own folders are spelled as its environment
/// spells them, here through a link of the system. The registry and the records
/// get the resolved path.
#[cfg(unix)]
#[tokio::test]
async fn a_launch_warns_by_the_path_as_given_and_records_the_resolved_one() {
    // Through `/var` on macOS, a link itself on most Linux systems.
    let given = PathBuf::from("/var/run");
    let resolved = std::fs::canonicalize(&given).unwrap_or_default();
    // Where proxd is root it follows no link, so there is nothing to show.
    if rustix::process::geteuid().is_root() || resolved == given || !resolved.is_absolute() {
        eprintln!("SKIP a_launch_warns_by_the_path_as_given: root, or no link at /var/run");
        return;
    }
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    h.kernel.state_dir.set(given.clone()).unwrap();
    let id = h
        .recipes
        .register_recipe(recipe("spelled"), h.session)
        .await
        .unwrap();
    let launch = LaunchParams {
        host_paths: vec![(MountRole::Workspace, given)],
        harness_image: None,
    };
    let (log, guard) = Log::start();
    recipe_launch(&h.kernel, h.user, h.session, id, launch)
        .await
        .unwrap();
    drop(guard);
    let log = log.text();
    let warns = log.lines().filter(|l| l.contains("[\"state_dir\"]"));
    assert_eq!(warns.count(), 1, "one warning for the bind: {log}");
    assert!(
        matches!(
            &fake.creates.lock().unwrap()[0].spec_mounts[0],
            Mount::Bind { host, .. } if *host == resolved
        ),
        "the registry gets the resolved path"
    );
    let rows = h
        .audit
        .query(AuditQuery {
            event_kind: Some("recipe.launched".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    let launched = audit_proto::RecipeLaunchedPayload::decode(&rows[0].payload[..]).unwrap();
    assert_eq!(PathBuf::from(&launched.mounts[0].host_path), resolved);

    // A relative path is refused as before, not completed by proxd's own folder.
    let relative = LaunchParams {
        host_paths: vec![(MountRole::Workspace, "somewhere".into())],
        harness_image: None,
    };
    let err = recipe_launch(&h.kernel, h.user, h.session, id, relative)
        .await
        .expect_err("relative");
    assert!(err.to_string().contains("not absolute"), "{err}");
}

/// The collection refusal holds for what a path resolves to as well: `/var` is
/// a link of the system on macOS, and the scratch folder lies behind it.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_path_into_the_collection_through_a_system_link_is_refused() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, home, _collection) = managed_rig(fake.clone()).await;
    if home
        .path()
        .starts_with(std::fs::canonicalize(home.path()).unwrap())
    {
        eprintln!("SKIP a_path_into_the_collection_through_a_system_link: TMPDIR holds no link");
        return;
    }
    let id = h
        .recipes
        .register_recipe(recipe("ws"), h.session)
        .await
        .unwrap();
    for path in [
        home.path().join(".proxenos/recipes/x"),
        home.path().to_path_buf(),
    ] {
        let launch = LaunchParams {
            host_paths: vec![(MountRole::Workspace, path.clone())],
            harness_image: None,
        };
        let err = recipe_launch(&h.kernel, h.user, h.session, id, launch)
            .await
            .expect_err("in or above the collection");
        assert!(
            matches!(err, RecipeLaunchError::HarnessFolder(_)),
            "{}: {err}",
            path.display()
        );
    }
    assert!(fake.creates.lock().unwrap().is_empty());
}

/// The same recipe with the same workspace path, launched twice, and in
/// between the folder makes way for a link: the second launch is refused with
/// the link and its target, before anything is minted.
#[cfg(unix)]
#[tokio::test]
async fn a_workspace_that_became_a_link_is_not_launched_into() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(recipe("again"), h.session)
        .await
        .unwrap();
    let tmp = TempDir::new().unwrap();
    let base = std::fs::canonicalize(tmp.path()).unwrap();
    let app = base.join("parent/app");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir(base.join("beside")).unwrap();
    let launch = || {
        recipe_launch(
            &h.kernel,
            h.user,
            h.session,
            id,
            LaunchParams {
                host_paths: vec![(MountRole::Workspace, app.clone())],
                harness_image: None,
            },
        )
    };
    launch().await.expect("the folder itself");
    let issued = count_kind(&h.audit, "capability.issued").await;

    std::fs::rename(&app, base.join("parent/app.old")).unwrap();
    std::os::unix::fs::symlink("../beside", &app).unwrap();
    let refusal = launch().await.expect_err("a link").to_string();
    for named in [&app, &base.join("beside")] {
        let named = format!("\"{}\"", named.display());
        assert!(refusal.contains(&named), "{named}: {refusal}");
    }
    assert_eq!(count_kind(&h.audit, "capability.issued").await, issued);
    assert_eq!(
        fake.creates.lock().unwrap().len(),
        1,
        "one create, the first"
    );
}

#[tokio::test]
async fn without_a_collection_an_omitted_path_keeps_the_missing_path_refusal() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("no collection, no folder");
    assert!(
        matches!(
            err,
            RecipeLaunchError::Recipe(proxenos_recipes::RecipeError::InvalidLaunchParams(_))
        ),
        "{err}"
    );
}

/// Ordering 1: a second launch while the first is still inside create is
/// refused at once; once the first completes, the folder is its sandbox's.
#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn a_launch_in_flight_holds_the_folder() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, _collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    fake.gate_next_create(entered.clone(), release.clone());

    let first = recipe_launch(&h.kernel, h.user, h.session, id, params());
    let second = async {
        entered.notified().await;
        let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
            .await
            .expect_err("in flight");
        release.notify_one();
        err
    };
    let (first, err) = tokio::join!(first, second);
    assert!(
        matches!(
            err,
            RecipeLaunchError::HarnessFolder(HarnessFolderError::LaunchInProgress { .. })
        ),
        "{err}"
    );
    let first = first.unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("now the sandbox holds it");
    assert!(
        matches!(&err, RecipeLaunchError::HarnessFolder(HarnessFolderError::InUse { holder, .. }) if *holder == first.sandbox.id),
        "{err}"
    );
}

/// Ordering 2: a launch whose create fails releases its reservation, so the
/// next launch is admitted.
#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn a_failed_create_releases_the_folder() {
    let fake = Arc::new(FakeSandboxRegistry::new(0).failing_create("backend down"));
    let (h, _home, _collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("create fails");
    fake.stop_failing_create();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect("the failed launch held nothing");
}

/// A failed setup leaves its sandbox running, so it keeps the folder: the
/// error says to destroy it, and a relaunch is refused naming it.
#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn a_failed_setup_keeps_the_folder_and_says_so() {
    let fake = Arc::new(FakeSandboxRegistry::new(1));
    let (h, _home, _collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("setup exits 1");
    let RecipeLaunchError::SetupCommandFailed { sandbox_id, .. } = err else {
        panic!("expected SetupCommandFailed, got {err}");
    };
    assert!(
        err.to_string()
            .contains("destroy it before you launch this recipe again"),
        "{err}"
    );
    let again = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("held by the failed-setup sandbox");
    assert!(
        matches!(&again, RecipeLaunchError::HarnessFolder(HarnessFolderError::InUse { holder, .. }) if *holder == sandbox_id),
        "{again}"
    );
}

/// A launch refused for another reason (here, a missing workspace path)
/// leaves no folder on disk: the folder is made only once every other
/// refusal has passed.
#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn a_launch_refused_elsewhere_creates_no_folder() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, LaunchParams::default())
        .await
        .expect_err("no workspace path");
    assert!(matches!(err, RecipeLaunchError::Recipe(_)), "{err}");
    assert!(!collection.join(id.0.to_string()).exists());
    // ...and the refusal released its reservation.
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
}

/// A `..` spelling of the managed path binds the canonical path the
/// no-follow checks ran on, never the caller's spelling.
#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn a_dotted_spelling_of_the_managed_path_binds_the_canonical_one() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    let dotted = collection
        .join("x")
        .join("..")
        .join(id.0.to_string())
        .join("harness");
    recipe_launch(&h.kernel, h.user, h.session, id, with_harness(dotted))
        .await
        .unwrap();
    assert_eq!(bound_harness(&fake, 0), own_folder(&collection, id));
}

/// A holder whose row cannot be read is a conflict, never a silent share.
#[cfg(target_os = "macos")] // elsewhere the harness role is an image
#[tokio::test]
async fn an_unreadable_holder_is_a_conflict() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, _collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(two_roles("pi"), h.session)
        .await
        .unwrap();
    let first = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    fake.fail_gets();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("the holder's state is unknown");
    assert!(
        matches!(&err, RecipeLaunchError::HarnessFolder(HarnessFolderError::HolderUnconfirmed { holder, .. }) if *holder == first.sandbox.id),
        "{err}"
    );
    assert_eq!(fake.creates.lock().unwrap().len(), 1);
}

// ---- the harness image (release-readiness harness image) ----------------

/// The recipe's harness image path, as the kernel derives it on this host.
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn own_image(collection: &std::path::Path, id: RecipeId) -> PathBuf {
    let name = if cfg!(windows) {
        "harness_image.vhdx"
    } else {
        "harness_image"
    };
    collection.join(id.0.to_string()).join(name)
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn image_mount(fake: &FakeSandboxRegistry, create: usize) -> (PathBuf, PathBuf) {
    fake.creates.lock().unwrap()[create]
        .spec_mounts
        .iter()
        .find_map(|m| match m {
            Mount::HarnessImage { image, guest } => Some((image.clone(), guest.clone())),
            _ => None,
        })
        .expect("a harness image mount")
}

/// On an image tier the harness role is the recipe's image: the spec names
/// the kernel-derived file at the role's guest path, the recipe's directory
/// is prepared private and the FILE is left to the backend, the launch
/// record says `image`, and the pre-issued lifecycle does NOT claim
/// `allow_writable_binds` for it (the operator's Q6 ruling) — with no
/// workspace path supplied, nothing in the spec claims the axis.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn an_image_tier_launch_mounts_the_recipes_image_and_claims_no_axis() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let vm = two_roles("vm-image");
    let id = h.recipes.register_recipe(vm, h.session).await.unwrap();

    let outcome = recipe_launch(&h.kernel, h.user, h.session, id, LaunchParams::default())
        .await
        .unwrap();

    let image = own_image(&collection, id);
    assert_eq!(
        image_mount(&fake, 0),
        (image.clone(), PathBuf::from("/harness"))
    );
    assert!(
        image.parent().unwrap().is_dir(),
        "the recipe's directory is prepared"
    );
    assert!(!image.exists(), "the image file is the backend's to create");

    let lifecycle = h
        .kernel
        .capabilities
        .get(outcome.lifecycle_capability_id)
        .await
        .unwrap()
        .expect("lifecycle cap exists");
    assert_eq!(
        lifecycle.grant,
        CapabilityGrant::SandboxLifecycle {
            allowed_tiers: vec![IsolationTier::SeparateKernel],
            allow_writable_binds: false,
        },
        "the image claims no writable-binds axis"
    );

    let launched = h
        .audit
        .query(AuditQuery {
            event_kind: Some("recipe.launched".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    let mounts = audit_proto::RecipeLaunchedPayload::decode(launched[0].payload.as_slice())
        .unwrap()
        .mounts;
    let harness = mounts
        .iter()
        .find(|m| m.role == "harness")
        .expect("{mounts:?}");
    assert_eq!(harness.realization, "image");
    assert_eq!(harness.host_path, image.to_string_lossy());
}

/// The image goes the managed folder's way: a link of the operator's that stood
/// above the collection when proxd started is resolved, one that came later is
/// refused before anything is minted or made behind it.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_link_above_the_collection_is_judged_for_the_image_too() {
    for before_the_start in [true, false] {
        let fake = Arc::new(FakeSandboxRegistry::new(0));
        let h = harness(Some(fake.clone())).await;
        let tmp = TempDir::new().unwrap();
        let home = std::fs::canonicalize(tmp.path()).unwrap();
        let behind = home.join("elsewhere");
        std::fs::create_dir(&behind).unwrap();
        let link = || std::os::unix::fs::symlink(&behind, home.join(".proxenos")).unwrap();
        if before_the_start {
            link();
        }
        record_collection(&h.kernel, Ok(home.join(".proxenos/recipes")));
        if !before_the_start {
            link();
        }
        let vm = two_roles("vm-linked");
        let id = h.recipes.register_recipe(vm, h.session).await.unwrap();
        let issued = count_kind(&h.audit, "capability.issued").await;
        let launched =
            recipe_launch(&h.kernel, h.user, h.session, id, LaunchParams::default()).await;
        if before_the_start {
            launched.unwrap();
            assert_eq!(
                image_mount(&fake, 0).0,
                own_image(&behind.join("recipes"), id)
            );
            continue;
        }
        let err = launched.expect_err("a link that was not there at the start");
        assert!(matches!(err, RecipeLaunchError::SharedPath(_)), "{err}");
        assert_eq!(count_kind(&h.audit, "capability.issued").await, issued);
        assert_eq!(std::fs::read_dir(&behind).unwrap().count(), 0);
        assert!(fake.creates.lock().unwrap().is_empty());
    }
}

/// H1 on an image tier: a second launch of the same recipe on this daemon
/// is refused before any mint, naming the holder and the destroy command;
/// an observed exit frees the image for the next launch.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn a_second_image_launch_is_refused_naming_the_holder_and_the_destroy_command() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let vm = two_roles("vm-held");
    let id = h.recipes.register_recipe(vm, h.session).await.unwrap();

    let first = recipe_launch(&h.kernel, h.user, h.session, id, LaunchParams::default())
        .await
        .unwrap();
    let issued = count_kind(&h.audit, "capability.issued").await;
    let err = recipe_launch(&h.kernel, h.user, h.session, id, LaunchParams::default())
        .await
        .expect_err("the image is held");
    assert!(
        matches!(&err, RecipeLaunchError::HarnessFolder(HarnessFolderError::ImageInUse { holder, path })
            if *holder == first.sandbox.id && *path == own_image(&collection, id)),
        "{err}"
    );
    assert!(
        err.to_string().contains(&format!(
            "proxenos-test-client sandbox destroy {}",
            first.sandbox.id
        )),
        "{err}"
    );
    assert_eq!(fake.creates.lock().unwrap().len(), 1, "no second create");
    assert_eq!(
        count_kind(&h.audit, "capability.issued").await,
        issued,
        "refused before any mint"
    );

    fake.terminate(first.sandbox.id);
    recipe_launch(&h.kernel, h.user, h.session, id, LaunchParams::default())
        .await
        .unwrap();
    assert_eq!(image_mount(&fake, 1), image_mount(&fake, 0));
}

/// D5: one form per tier — a supplied harness path is refused on an image
/// tier, before any mint, even the path to the recipe's own folder.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn an_image_tier_refuses_a_supplied_harness_path() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, home, collection) = managed_rig(fake.clone()).await;
    let vm = two_roles("vm-supplied");
    let id = h.recipes.register_recipe(vm, h.session).await.unwrap();
    let elsewhere = home.path().join("my-harness");
    std::fs::create_dir_all(&elsewhere).unwrap();
    for path in [elsewhere, own_folder(&collection, id)] {
        let issued = count_kind(&h.audit, "capability.issued").await;
        let err = recipe_launch(
            &h.kernel,
            h.user,
            h.session,
            id,
            LaunchParams {
                host_paths: vec![(MountRole::Harness, path.clone())],
                harness_image: None,
            },
        )
        .await
        .expect_err("refused");
        assert!(
            err.to_string().contains("harness image"),
            "{}: {err}",
            path.display()
        );
        assert!(fake.creates.lock().unwrap().is_empty());
        assert_eq!(count_kind(&h.audit, "capability.issued").await, issued);
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn vm_two_roles(name: &str) -> HarnessRecipe {
    let mut vm = two_roles(name);
    vm.kind_requested = SandboxKindRequest::NativeVm;
    vm
}

/// A launch refused for another reason (here, a path supplied for the harness
/// role) leaves no directory for the image: it is made only once every other
/// refusal has passed. The refusal releases the reservation.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn a_launch_refused_elsewhere_creates_no_image_directory() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(vm_two_roles("vm-elsewhere"), h.session)
        .await
        .unwrap();
    let supplied = LaunchParams {
        host_paths: vec![(MountRole::Harness, home.path().join("my-harness"))],
        harness_image: None,
    };
    let err = recipe_launch(&h.kernel, h.user, h.session, id, supplied)
        .await
        .expect_err("no path for an image");
    assert!(matches!(err, RecipeLaunchError::Recipe(_)), "{err}");
    let own = own_image(&collection, id);
    let dir = own.parent().unwrap();
    assert!(!dir.exists());
    recipe_launch(&h.kernel, h.user, h.session, id, LaunchParams::default())
        .await
        .unwrap();
    assert!(dir.is_dir(), "the next launch makes it");
}

/// The image reservation, ordering 1: a second launch while the first is
/// still inside create is refused at once; once the first completes, the
/// image is its sandbox's.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn a_launch_in_flight_holds_the_image() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, _collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(vm_two_roles("vm-flight"), h.session)
        .await
        .unwrap();
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    fake.gate_next_create(entered.clone(), release.clone());

    let first = recipe_launch(&h.kernel, h.user, h.session, id, params());
    let second = async {
        entered.notified().await;
        let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
            .await
            .expect_err("in flight");
        release.notify_one();
        err
    };
    let (first, err) = tokio::join!(first, second);
    assert!(
        matches!(
            &err,
            RecipeLaunchError::HarnessFolder(HarnessFolderError::ForImage { inner })
                if matches!(**inner, HarnessFolderError::LaunchInProgress { .. })
        ),
        "{err}"
    );
    let first = first.unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("now the sandbox holds it");
    assert!(
        matches!(&err, RecipeLaunchError::HarnessFolder(HarnessFolderError::ImageInUse { holder, .. }) if *holder == first.sandbox.id),
        "{err}"
    );
}

/// The image reservation, ordering 2: a create that fails — the shape a
/// cross-daemon lock refusal takes, since the backend takes that lock —
/// revokes the pre-issues and releases the reservation, so the next launch
/// is admitted.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn a_failed_create_releases_the_image() {
    let fake = Arc::new(
        FakeSandboxRegistry::new(0)
            .failing_create("harness image in use by another sandbox or another proxd"),
    );
    let (h, _home, _collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(vm_two_roles("vm-fail"), h.session)
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("create fails");
    fake.stop_failing_create();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect("the failed launch held nothing");
}

/// owed release-readiness/t4/12: a VM-tier create the registry refuses
/// (`unavailable`, a host without the tier) removes the recipe directory the
/// launch made for the image. The collection is shared by every recipe and
/// stays. The reservation is released, so a later launch is admitted.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn a_refused_vm_tier_create_leaves_no_recipe_dir_it_created() {
    let fake =
        Arc::new(FakeSandboxRegistry::new(0).failing_create_unavailable("no KVM on this host"));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(vm_two_roles("vm-refused"), h.session)
        .await
        .unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("the tier is unavailable");
    assert!(
        matches!(
            &err,
            RecipeLaunchError::Create(proxenos_kernel::CreateRefusal::Sandbox(
                SandboxError::TierUnavailable(_)
            ))
        ),
        "{err}"
    );
    let recipe_dir = own_image(&collection, id).parent().unwrap().to_path_buf();
    assert!(!recipe_dir.exists(), "{}", recipe_dir.display());
    assert!(collection.is_dir(), "the collection stays");
    fake.stop_failing_create();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect("the refused launch held nothing");
}

/// owed release-readiness/t4/12, the control: a recipe directory that
/// existed before the refused launch is not the launch's to remove.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn a_refused_vm_tier_create_keeps_a_recipe_dir_that_existed() {
    let fake =
        Arc::new(FakeSandboxRegistry::new(0).failing_create_unavailable("no KVM on this host"));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(vm_two_roles("vm-kept"), h.session)
        .await
        .unwrap();
    let recipe_dir = own_image(&collection, id).parent().unwrap().to_path_buf();
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&recipe_dir).unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("the tier is unavailable");
    assert!(
        matches!(
            &err,
            RecipeLaunchError::Create(proxenos_kernel::CreateRefusal::Sandbox(
                SandboxError::TierUnavailable(_)
            ))
        ),
        "{err}"
    );
    assert!(recipe_dir.is_dir(), "{}", recipe_dir.display());
}

/// owed release-readiness/t4/12, the create's other failure arm: a create
/// that fails on the capability store, before the registry is asked, removes
/// the recipe directory too. The trigger spoils the lifecycle capability's
/// payload as it is minted, so the mint succeeds and the create's own read of
/// that row fails to decode. Only a read of that row gives this error, so the
/// launch reached the create.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn a_create_failing_on_the_capability_store_leaves_no_recipe_dir() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(vm_two_roles("vm-store-error"), h.session)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TRIGGER spoil_lifecycle AFTER INSERT ON capabilities \
         WHEN NEW.grant_kind = 'sandbox_lifecycle' BEGIN \
         UPDATE capabilities SET grant_payload = x'ff' WHERE id = NEW.id; END",
    )
    .execute(&h.pool)
    .await
    .unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("the lifecycle row does not decode");
    assert!(
        matches!(
            &err,
            RecipeLaunchError::Capability(proxenos_capabilities::CapabilityError::GrantDecode(_))
        ),
        "{err}"
    );
    assert!(
        fake.creates.lock().unwrap().is_empty(),
        "never reached the registry"
    );
    let recipe_dir = own_image(&collection, id).parent().unwrap().to_path_buf();
    assert!(!recipe_dir.exists(), "{}", recipe_dir.display());
    assert!(collection.is_dir(), "the collection stays");
}

/// A VM-tier recipe whose launch fails in its pre-issues: it declares a
/// credential that does not exist.
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn vm_missing_credential(name: &str) -> HarnessRecipe {
    let mut r = vm_two_roles(name);
    r.endpoint_config.base_url = "https://api.anthropic.com".into();
    r.credential_handles.push(CredentialHandleRef {
        credential_id: CredentialId(Uuid::new_v4()),
        operation: CredentialOperation::EnvInject("ANTHROPIC_API_KEY".into()),
        env_name: "ANTHROPIC_API_KEY".into(),
    });
    r
}

/// owed release-readiness/t4/18: a launch that fails in its pre-issues
/// removes the recipe directory it made for the image, as a refused create
/// does, and leaves the collection.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn a_failed_pre_issue_leaves_no_recipe_dir_it_created() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(vm_missing_credential("vm-no-credential"), h.session)
        .await
        .unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("the credential does not exist");
    assert!(matches!(err, RecipeLaunchError::Credential(_)), "{err}");
    let recipe_dir = own_image(&collection, id).parent().unwrap().to_path_buf();
    assert!(!recipe_dir.exists(), "{}", recipe_dir.display());
    assert!(collection.is_dir(), "the launch prepared its folder first");
}

/// owed release-readiness/t4/18, the control: a recipe directory that existed
/// before the failed launch is not the launch's to remove.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn a_failed_pre_issue_keeps_a_recipe_dir_that_existed() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(vm_missing_credential("vm-kept-pre-issue"), h.session)
        .await
        .unwrap();
    let recipe_dir = own_image(&collection, id).parent().unwrap().to_path_buf();
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&recipe_dir).unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("the credential does not exist");
    assert!(matches!(err, RecipeLaunchError::Credential(_)), "{err}");
    assert!(recipe_dir.is_dir(), "{}", recipe_dir.display());
}

/// owed release-readiness/t4/18, the stop: a launch whose caller is already
/// gone removes the recipe directory it made, and the stop still records that
/// it ended the launch.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn a_launch_whose_caller_is_already_gone_leaves_no_recipe_dir() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(vm_two_roles("vm-gone"), h.session)
        .await
        .unwrap();
    let stop = proxenos_sandbox::ExecStop::new();
    stop.stop(proxenos_sandbox::ExecStopCause::ClientDisconnected);
    let err = recipe_launch_until(&h.kernel, h.user, h.session, id, params(), stop.clone())
        .await
        .expect_err("its caller is gone");
    assert!(matches!(err, RecipeLaunchError::Stopped), "{err}");
    assert!(stop.ended(), "the stop ended the launch");
    let recipe_dir = own_image(&collection, id).parent().unwrap().to_path_buf();
    assert!(!recipe_dir.exists(), "{}", recipe_dir.display());
    assert!(collection.is_dir(), "the launch prepared its folder first");
}

/// H1: a failed setup leaves its sandbox running with the image attached,
/// so a relaunch is refused naming that sandbox and the destroy command.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn a_failed_setup_keeps_the_image_and_names_the_destroy_command() {
    let fake = Arc::new(FakeSandboxRegistry::new(1));
    let (h, _home, _collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(vm_two_roles("vm-setup"), h.session)
        .await
        .unwrap();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("setup exits 1");
    let RecipeLaunchError::SetupCommandFailed {
        sandbox_id: kept, ..
    } = err
    else {
        panic!("expected SetupCommandFailed, got {err}");
    };
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("the failed setup's sandbox keeps the image");
    assert!(
        matches!(&err, RecipeLaunchError::HarnessFolder(HarnessFolderError::ImageInUse { holder, .. }) if *holder == kept),
        "{err}"
    );
    assert!(
        err.to_string()
            .contains(&format!("proxenos-test-client sandbox destroy {kept}")),
        "{err}"
    );
}

/// An unreadable holder row is a conflict, never a silent share, and its
/// text carries no "explicit harness path" way out on an image tier.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[tokio::test]
async fn an_unreadable_image_holder_is_a_conflict() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let (h, _home, _collection) = managed_rig(fake.clone()).await;
    let id = h
        .recipes
        .register_recipe(vm_two_roles("vm-unread"), h.session)
        .await
        .unwrap();
    recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .unwrap();
    fake.fail_gets();
    let err = recipe_launch(&h.kernel, h.user, h.session, id, params())
        .await
        .expect_err("unconfirmed");
    assert!(
        matches!(
            &err,
            RecipeLaunchError::HarnessFolder(HarnessFolderError::ForImage { inner })
                if matches!(**inner, HarnessFolderError::HolderUnconfirmed { .. })
        ),
        "{err}"
    );
    assert!(!err.to_string().contains("explicit harness path"), "{err}");
}

/// owed/release-readiness/t13/22: a launch whose caller is already gone
/// (its stop fired) mints nothing and creates nothing, and the stop records
/// that it ended the launch. It pins the check just before the first
/// pre-issue: without it the launch would mint them and only the check
/// before the create would stop it.
#[tokio::test]
async fn a_launch_whose_caller_is_already_gone_mints_nothing() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = harness(Some(fake.clone())).await;
    let id = h
        .recipes
        .register_recipe(recipe("claude-code"), h.session)
        .await
        .unwrap();
    let issued_before = count_kind(&h.audit, "capability.issued").await;
    let stop = proxenos_sandbox::ExecStop::new();
    stop.stop(proxenos_sandbox::ExecStopCause::ClientDisconnected);

    let err = recipe_launch_until(&h.kernel, h.user, h.session, id, params(), stop.clone())
        .await
        .unwrap_err();
    assert!(matches!(err, RecipeLaunchError::Stopped), "got {err}");
    assert!(stop.ended(), "the stop ended the launch");
    assert_eq!(
        count_kind(&h.audit, "capability.issued").await,
        issued_before,
        "nothing minted"
    );
    assert!(fake.creates.lock().unwrap().is_empty(), "nothing created");
}
