// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Shared test harness for the endpoint crate: a full `EndpointState` over real
//! registries (a tempdir-backed `Store`) + a real credential resolver (over an
//! in-memory broker, inert for the keyless backends these tests use). Helpers
//! register routable pools pointing at arbitrary URLs (a `wiremock` mock, or a
//! dead port for failover) and seed exact-model aliases.

#![allow(dead_code)] // each test binary uses a different subset.

pub mod failing_pools;

use std::sync::Arc;

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_capabilities::{CapabilityEngine, CapabilityEngineImpl};
use proxenos_credentials::backend::MemoryBackend;
use proxenos_credentials::{Broker, BrokerImpl, CredentialResolver};
use proxenos_endpoint::EndpointState;
use proxenos_pools::{
    Acceleration, BackendConfig, BackendInstanceId, BackendKind, BackendManagement, BatchBehavior,
    ConcurrencyProfile, CostVector, Modality, ModelFacts, NodeId, PagingPolicy, PoolRegistry,
    ProbedPool, Residency, SovereigntyClass, SqlitePoolRegistry, TrustClassIsolation,
};
use proxenos_routing::{
    AliasTarget, PolicyPreset, RouteAlias, RouteAliasRegistry, RouterState,
    SqliteRouteAliasRegistry,
};
use proxenos_store::Store;
use proxenos_types::SessionId;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

/// A full endpoint test fixture. Owns the tempdir + store (kept alive for the
/// test) and the concrete registries + resolver an [`EndpointState`] is built from.
pub struct Harness {
    _tmp: TempDir,
    _store: Store,
    pub audit: Arc<dyn AuditLog>,
    pub pools: Arc<SqlitePoolRegistry>,
    pub aliases: Arc<SqliteRouteAliasRegistry>,
    /// The broker behind `resolver` — the serve-core consumer-threading
    /// tests enroll real credentials through it (byzantion/4.3).
    pub broker: Arc<dyn Broker>,
    pub resolver: Arc<CredentialResolver>,
    /// The shared in-flight counter `state()` feeds — query it to assert the
    /// streaming counter-balance invariant.
    pub router_state: Arc<RouterState>,
    pub actor: SessionId,
    /// The fixture user owning `actor` (and any seeded sandbox rows).
    pub user: proxenos_types::UserId,
    /// Kept so `seed_sandbox` can mint a real authorizing capability (the
    /// `sandboxes.authorizing_capability` FK).
    capabilities: Arc<dyn CapabilityEngine>,
}

impl Harness {
    pub async fn new() -> Self {
        let tmp = TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let audit: Arc<dyn AuditLog> =
            Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
        let capabilities: Arc<dyn CapabilityEngine> = Arc::new(CapabilityEngineImpl::new(
            store.pool().clone(),
            audit.clone(),
        ));
        // A real broker over the in-memory backend — never exercised by the
        // keyless dispatch tests (no backend has a credential), but required to
        // construct the resolver `EndpointState` holds.
        let broker: Arc<dyn Broker> = Arc::new(BrokerImpl::new(
            store.pool().clone(),
            Box::new(MemoryBackend::new()),
            capabilities.clone(),
            audit.clone(),
        ));
        let resolver = Arc::new(CredentialResolver::new(broker.clone()));
        let pools = Arc::new(SqlitePoolRegistry::new(store.pool().clone(), audit.clone()));
        let aliases = Arc::new(SqliteRouteAliasRegistry::new(
            store.pool().clone(),
            audit.clone(),
        ));
        let (user, actor) = seed_session(store.pool()).await;
        Self {
            _tmp: tmp,
            _store: store,
            audit,
            pools,
            aliases,
            broker,
            resolver,
            router_state: Arc::new(RouterState::new()),
            actor,
            user,
            capabilities,
        }
    }

    /// Insert a `sandboxes` row (authorizing capability minted for real) so a
    /// sandbox-attributed audit append satisfies the
    /// `audit_entries.actor_sandbox` FK — exactly what a live sandbox
    /// guarantees by construction (the channel only exists for a created
    /// sandbox). Returns the new id.
    pub async fn seed_sandbox(&self) -> proxenos_types::SandboxId {
        let cap = self
            .capabilities
            .issue(
                proxenos_capabilities::CapabilityGrant::sandbox_lifecycle_all(),
                proxenos_capabilities::CapabilityBinding::Session(self.actor),
                self.user,
                self.actor,
                None,
                "channel-test sandbox seed".to_string(),
            )
            .await
            .unwrap();
        let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO sandboxes (\
                id, kind, name, owner_user, owning_task, created_by_session, \
                authorizing_capability, spec_payload, limits_payload, \
                wasm_module_id, backend_handle, effective_cpu_millicores, \
                created_at, terminated_at, termination_reason, label) \
             VALUES (?, 'native_linux', 'channel-fixture', ?, NULL, ?, ?, X'00', X'00', \
                     NULL, NULL, 0, ?, NULL, NULL, 'channel-fixture')",
        )
        .bind(id.to_string())
        .bind(self.user.0.to_string())
        .bind(self.actor.0.to_string())
        .bind(cap.id.0.to_string())
        .bind(&now)
        .execute(self._store.pool())
        .await
        .unwrap();
        proxenos_types::SandboxId(id)
    }

    /// Register a keyless backend at `url` serving one pool of `model` at the
    /// given `(input, output)` cost (cost steers `PreferCheapest` ranking for
    /// deterministic failover ordering). Sovereignty is `Local` so the hosted
    /// gate never interferes.
    pub async fn register_backend(
        &self,
        url: &str,
        kind: BackendKind,
        model: &str,
        cost: (f64, f64),
    ) -> BackendInstanceId {
        self.register_backend_with_residency(url, kind, model, cost, Residency::Resident)
            .await
    }

    /// Like [`Self::register_backend`], but with an explicit advisory residency —
    /// the load-on-demand seam test (v1.0/0.10.5 Item 3) needs a `PagedOut` pool.
    pub async fn register_backend_with_residency(
        &self,
        url: &str,
        kind: BackendKind,
        model: &str,
        cost: (f64, f64),
        residency: Residency,
    ) -> BackendInstanceId {
        self.register_backend_custom(
            url,
            kind,
            model,
            cost,
            residency,
            4,
            SovereigntyClass::Local,
            None,
        )
        .await
    }

    /// Full-knob registration for the serve-core tests (byzantion/4.3):
    /// explicit concurrency budget (the `saturated` fast-reject input),
    /// sovereignty (the `hosted_excluded` arm), and bind-time credential
    /// (the consumer-threading arm).
    #[allow(clippy::too_many_arguments)]
    pub async fn register_backend_custom(
        &self,
        url: &str,
        kind: BackendKind,
        model: &str,
        cost: (f64, f64),
        residency: Residency,
        concurrency_budget: u32,
        sovereignty: SovereigntyClass,
        credential: Option<proxenos_types::CredentialId>,
    ) -> BackendInstanceId {
        let cfg = BackendConfig {
            node: NodeId::local(),
            kind,
            paging_policy: PagingPolicy::DemandPaged,
            endpoint_url: url.to_string(),
            memory_ceiling_bytes: None,
            concurrency_budget,
            concurrency_profile: ConcurrencyProfile::ConcurrentOk,
            batch_behavior: BatchBehavior::Neutral,
            sovereignty_default: sovereignty,
            trust_class_isolation: TrustClassIsolation::Shared,
            backend_management: BackendManagement::External,
            credential,
            model_filter: vec![],
        };
        let backend = self.pools.register_backend(cfg, self.actor).await.unwrap();
        self.pools
            .record_backend_probe(&backend, true, None, None)
            .await
            .unwrap();
        self.pools
            .upsert_pool_from_probe(ProbedPool {
                backend_instance: backend,
                model_variant_id: model.to_string(),
                serving_variant: None,
                model_facts: ModelFacts {
                    total_params: Some(8_000_000_000),
                    active_params: None,
                    context_window: Some(131_072),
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
                    input_usd_per_mtok: cost.0,
                    output_usd_per_mtok: cost.1,
                    free_tier_quota_tok: None,
                },
                residency,
                effective_throughput: None,
            })
            .await
            .unwrap();
        backend
    }

    /// Enroll a real credential through the broker (over the in-memory
    /// backend) so a keyed backend's bind-time resolve succeeds — the
    /// serve-core consumer-threading tests assert the `credential.resolved`
    /// discriminant per consumer.
    pub async fn enroll_test_credential(&self, secret: &[u8]) -> proxenos_types::CredentialId {
        let cap = self
            .capabilities
            .issue(
                proxenos_capabilities::CapabilityGrant::CredentialManage,
                proxenos_capabilities::CapabilityBinding::Session(self.actor),
                self.user,
                self.actor,
                None,
                "serve-core credential seed".to_string(),
            )
            .await
            .unwrap();
        let pass = self
            .capabilities
            .check(
                cap.id,
                &proxenos_capabilities::CapabilityGrant::CredentialManage,
                proxenos_capabilities::CheckContext {
                    calling_task: None,
                    calling_session: Some(self.actor),
                    calling_sandbox: None,
                    operation_summary: "serve-core credential seed".to_string(),
                },
            )
            .await
            .unwrap();
        self.broker
            .enroll(
                pass,
                self.user,
                "test-backend".to_string(),
                proxenos_credentials::CredentialKind::ApiKey,
                // Unique per call: the broker refuses duplicate
                // (provider, label) pairs.
                format!("serve-core-{}", Uuid::new_v4()),
                vec![],
                proxenos_credentials::Secret::new(secret.to_vec()),
                None,
                self.actor,
            )
            .await
            .unwrap()
            .id
    }

    /// Seed an exact-model alias (`name` → `model`), so a client can send `name`
    /// and the dispatch path rewrites `model` to `model` — making the rewrite
    /// visible at the backend without class-derivation fiddliness.
    pub async fn set_model_alias(&self, name: &str, model: &str) {
        self.set_model_alias_with_hosted(name, model, false).await;
    }

    /// Register `name` as an alias with an arbitrary target (an `Any` or class
    /// alias, as the seeded `proxenos/default` and `proxenos/mid` are).
    pub async fn set_alias_target(&self, name: &str, target: AliasTarget, allow_hosted: bool) {
        self.aliases
            .set_alias(
                RouteAlias {
                    name: name.to_string(),
                    target,
                    policy: None,
                    allow_hosted,
                },
                self.actor,
            )
            .await
            .unwrap();
    }

    /// [`Self::set_model_alias`] with an explicit `allow_hosted` — the ONLY
    /// widening surface for a hosted candidate (the request-level flag is
    /// hard-`false` over HTTP), so the gortyn/1.1 egress-gate tests need it to
    /// get a hosted pool into a real `forward_chain` walk.
    pub async fn set_model_alias_with_hosted(&self, name: &str, model: &str, allow_hosted: bool) {
        self.set_alias_target(name, AliasTarget::Model(model.to_string()), allow_hosted)
            .await;
    }

    /// Build an `EndpointState` over the harness registries + resolver, with the
    /// given default preset and a fresh dispatch HTTP client (short connect
    /// timeout so a dead backend fails over fast). No backend adapters — dispatch
    /// `ensure_loaded` is a no-op (the default for most tests).
    /// The host listener asks for no key here: `host_key.rs` tests the key.
    pub fn state(&self, default_preset: PolicyPreset) -> EndpointState {
        self.state_with_adapters(default_preset, Arc::from(Vec::new()))
    }

    /// Like [`Self::state`], but with the given backend adapters wired in — used
    /// by the load-on-demand seam test (v1.0/0.10.5 Item 3).
    pub fn state_with_adapters(
        &self,
        default_preset: PolicyPreset,
        adapters: Arc<[Box<dyn proxenos_backends::BackendAdapter>]>,
    ) -> EndpointState {
        // The PRODUCTION constructor — so every dispatch test runs against the
        // daemon's real redirect policy rather than a rig-local client.
        let http = proxenos_endpoint::dispatch_clients().unwrap();
        EndpointState::new(
            self.pools.clone() as Arc<dyn PoolRegistry>,
            self.aliases.clone() as Arc<dyn RouteAliasRegistry>,
            self.router_state.clone(),
            self.resolver.clone(),
            self.audit.clone(),
            default_preset,
            http,
            adapters,
            None,
        )
        .with_host_access(proxenos_endpoint::HostAccess::without_key())
    }

    /// Like [`Self::state`], with a fleet view merged into every snapshot —
    /// what the daemon passes under `use_fleet_inference`.
    pub fn state_with_fleet(
        &self,
        default_preset: PolicyPreset,
        fleet: Arc<proxenos_pools::FleetView>,
    ) -> EndpointState {
        EndpointState::new(
            self.pools.clone() as Arc<dyn PoolRegistry>,
            self.aliases.clone() as Arc<dyn RouteAliasRegistry>,
            self.router_state.clone(),
            self.resolver.clone(),
            self.audit.clone(),
            default_preset,
            proxenos_endpoint::dispatch_clients().unwrap(),
            Arc::from(Vec::new()),
            Some(fleet),
        )
        .with_host_access(proxenos_endpoint::HostAccess::without_key())
    }
}

/// Seed a real `users`/`auth_methods`/`sessions` row chain (the `register_backend`
/// audit's `actor_session` has an FK to `sessions(id)`); returns the user +
/// session ids.
async fn seed_session(pool: &sqlx::SqlitePool) -> (proxenos_types::UserId, SessionId) {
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
    .bind("Endpoint Fixture")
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
         VALUES (?, ?, ?, 'endpoint-fixture', '0.0.0', 'localhost', ?, ?)",
    )
    .bind(session_id.to_string())
    .bind(user_id.to_string())
    .bind(auth_id.to_string())
    .bind(&now)
    .bind(&later)
    .execute(pool)
    .await
    .unwrap();
    (proxenos_types::UserId(user_id), SessionId(session_id))
}

// =============================================================================
// Raw-TCP backends for the streaming tests (wiremock cannot half-close a body).
// =============================================================================

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

/// Read one full HTTP/1.1 request (headers + `content-length` body) from `sock`.
/// A raw backend that will CLOSE the socket must consume the entire request
/// first: closing with unread inbound bytes sends RST, which can destroy the
/// already-written response in flight — the endpoint's `send()` then fails
/// before the first byte and legitimately fails over, which is not the path
/// these tests probe.
async fn read_full_request(sock: &mut TcpStream) {
    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 2048];
    loop {
        match sock.read(&mut tmp).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
        let Some(headers_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let content_length = String::from_utf8_lossy(&buf[..headers_end])
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.trim()
                    .eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())
                    .flatten()
            })
            .unwrap_or(0);
        while buf.len() < headers_end + 4 + content_length {
            match sock.read(&mut tmp).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
            }
        }
        return;
    }
}

/// A raw-TCP backend that answers `200 text/event-stream` promising 1000 bytes,
/// sends one SSE event, then HOLDS the socket open until `kill` fires — at which
/// point it ABRUPTLY closes, far short of the promised content-length (a backend
/// that dies mid-stream; the endpoint's reqwest stream surfaces the truncation
/// as an error). The explicit kill signal sequences the death AFTER the caller
/// has observed the relayed head + first chunk: an unsignalled immediate close
/// races the endpoint's client-side head flush — when the upstream chunk and
/// error are both ready in one poll cycle, hyper aborts the client connection
/// without flushing, and the test client's own `send()` fails
/// (`IncompleteMessage`) before any invariant can be asserted (the CI flake this
/// replaced). Returns the `/v1` base URL + a counter of accepted connections
/// (assert it stays 1: no failover after the first byte) + the kill trigger.
/// The task keeps accepting (and counting) after the death, so a would-be
/// re-dial of this backend still moves the counter; it self-terminates with the
/// test.
pub async fn spawn_truncating_backend() -> (
    String,
    Arc<AtomicUsize>,
    oneshot::Sender<()>,
    JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let conns = Arc::new(AtomicUsize::new(0));
    let c = conns.clone();
    let (kill, die) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let Ok((mut sock, _)) = listener.accept().await else {
            return;
        };
        c.fetch_add(1, Ordering::SeqCst);
        read_full_request(&mut sock).await;
        let _ = sock
            .write_all(
                b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
                  content-length: 1000\r\n\r\ndata: partial\n\n",
            )
            .await;
        let _ = sock.flush().await;
        // Hold the stream open until the test has seen the first chunk...
        let _ = die.await;
        // ...then die: drop `sock` before the promised content-length is
        // satisfied. The request was fully read, so this is a clean FIN — the
        // truncation, not an RST, is what the endpoint observes.
        drop(sock);
        loop {
            let Ok(_) = listener.accept().await else {
                return;
            };
            c.fetch_add(1, Ordering::SeqCst);
        }
    });
    (format!("http://{addr}/v1"), conns, kill, task)
}

/// A raw-TCP backend that answers `200 text/event-stream` (`connection: close`,
/// body-until-EOF), writes one SSE event, then HOLDS the connection open and
/// watches for the peer (the endpoint, after the test client cancels) to
/// half-close it. Returns its `/v1` base URL + an `AtomicBool` set true once the
/// upstream is observed closing.
pub async fn spawn_hold_open_backend() -> (String, Arc<AtomicBool>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let observed = Arc::new(AtomicBool::new(false));
    let o = observed.clone();
    let task = tokio::spawn(async move {
        let Ok((mut sock, _)) = listener.accept().await else {
            return;
        };
        let mut buf = [0u8; 2048];
        let _ = sock.read(&mut buf).await; // drain the request
        let _ = sock
            .write_all(
                b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
                  connection: close\r\n\r\ndata: first\n\n",
            )
            .await;
        let _ = sock.flush().await;
        // Watch for the endpoint to abort the upstream when the client cancels.
        loop {
            match sock.read(&mut buf).await {
                Ok(0) | Err(_) => {
                    o.store(true, Ordering::SeqCst);
                    return;
                }
                Ok(_) => continue,
            }
        }
    });
    (format!("http://{addr}/v1"), observed, task)
}

/// RUSTSEC-2026-0650's own body generator: `layers` levels, each a
/// `"$serde_json::private::RawValue"` key whose string holds 120 more array
/// levels. Up to serde_json 1.0.156 that key let a parse skip the 128-level
/// depth limit, so the nesting overflowed the parsing thread's stack. At 150
/// layers it is 265,081 bytes.
pub fn raw_value_nested(layers: usize) -> String {
    let mut inner = "1".to_string();
    for _ in 0..layers {
        let text = format!("{}{inner}{}", "[".repeat(120), "]".repeat(120))
            .replace('\\', "\\u005c")
            .replace('"', "\\u0022");
        inner = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
    }
    inner
}
