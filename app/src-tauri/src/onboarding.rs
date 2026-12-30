// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Onboarding commands (v1.0/8.6; generalized to multiple local engines
//! at v1.0/phase-9) — the first-run flow that turns a fresh daemon into a
//! usable node: detect a running LOCAL engine (oMLX or LM Studio) and
//! offer to register it, and (optionally) wire a hosted provider.
//!
//! The four oMLX tenets (phase-8 design-notes decision 1) hold per-engine:
//! this module NEVER manages an engine — it looks for one (a one-shot read
//! of the engine's own model list, not an adapter; the daemon's own probe
//! loop is still the only thing that talks to a backend on the routing path),
//! and then registers it as an ordinary backend over the existing
//! tag-70 RPC with the session's `PoolManage`. No new daemon surface;
//! every write is a plain pool-registry / broker call the CLI already
//! makes.

use crate::daemon::DaemonState;
use crate::types::{AppError, ModelServerLook};
use prost::Message;
use proxenos_pools::{
    BackendConfig, BackendKind, BackendManagement, BatchBehavior, ConcurrencyProfile, NodeId,
    PagingPolicy, SovereigntyClass, TrustClassIsolation,
};
use proxenos_proto::ipc as proto;
use proxenos_types::CredentialId;
use zeroize::Zeroizing;

/// oMLX's own `serve` default — where a detected-and-registered oMLX backend
/// listens (a pool/backend endpoint, NOT a recipe URL). The seeded brokered
/// `claude-code` recipe routes to whatever backend the daemon discovers here,
/// so it works against a detected oMLX with no per-recipe endpoint.
const DEFAULT_OMLX_ENDPOINT: &str = "http://127.0.0.1:8000";

/// LM Studio's own server default (`lms server start` / the app's local
/// server listen on `:1234`).
const DEFAULT_LMSTUDIO_ENDPOINT: &str = "http://127.0.0.1:1234";

/// Resolve a local-engine selector to its `BackendKind` and default
/// endpoint. The selector strings are the append-only `backend_kind_str`
/// discriminants the frontend already renders (`format.ts`).
fn local_engine_shape(engine: &str) -> Result<(BackendKind, &'static str), AppError> {
    match engine {
        "mlx" => Ok((BackendKind::Mlx, DEFAULT_OMLX_ENDPOINT)),
        "lm_studio" => Ok((BackendKind::LmStudio, DEFAULT_LMSTUDIO_ENDPOINT)),
        other => Err(AppError::local(
            "bad_request",
            format!("unknown local engine {other:?} (expected mlx | lm_studio)"),
        )),
    }
}

/// Each kind this page can add, with the path of the model list that only
/// this kind's own server answers: the one its adapter reads
/// (`proxenos-backends`).
const OWN_MODEL_LISTS: [(&str, BackendKind, &str); 2] = [
    ("mlx", BackendKind::Mlx, "/v1/models/status"),
    ("lm_studio", BackendKind::LmStudio, "/api/v1/models"),
];

/// The part both lists share. `models` is required: any other JSON answer is
/// not such a list.
#[derive(serde::Deserialize)]
struct OwnModelList {
    #[serde(rename = "models")]
    _models: Vec<serde::de::IgnoredAny>,
}

/// Look for a model server: at `address`, or without one at the default
/// address of each kind this page can add. One answer for each address, in
/// that order. Nothing is registered, and nothing is asked but a model list.
///
/// A server counts only by its own list, never by its port: the app cannot
/// remove a backend that was added as the wrong kind.
#[tauri::command]
pub async fn model_server_look(address: Option<String>) -> Result<Vec<ModelServerLook>, AppError> {
    let addresses = match address
        .map(|a| a.trim().trim_end_matches('/').to_string())
        .filter(|a| !a.is_empty())
    {
        Some(address) if address.contains("://") => vec![server_root(address)],
        Some(address) => vec![server_root(format!("http://{address}"))],
        None => vec![
            DEFAULT_OMLX_ENDPOINT.to_string(),
            DEFAULT_LMSTUDIO_ENDPOINT.to_string(),
        ],
    };
    // No redirect is followed: a hop would report another host's list under
    // the address that is about to be registered. Nobody there is known soon;
    // a server that is there gets the 10 seconds its adapter gives it. No
    // proxy from the environment: it would answer for an address of this
    // computer where nobody listens.
    let client = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(2))
        .timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::local("io", format!("build http client: {e}")))?;
    let mut looks = Vec::with_capacity(addresses.len());
    for address in addresses {
        looks.push(look_at(&client, address).await);
    }
    Ok(looks)
}

/// The server's own address, without a path such as `/v1`: the adapters read
/// the lists at the root too. Text that is no address stays as typed; nobody
/// answers there.
fn server_root(address: String) -> String {
    match reqwest::Url::parse(&address).map(|url| url.origin()) {
        Ok(origin) if origin.is_tuple() => origin.ascii_serialization(),
        _ => address,
    }
}

/// What answers at one address.
async fn look_at(client: &reqwest::Client, address: String) -> ModelServerLook {
    let mut answers = false;
    for (engine, kind, path) in OWN_MODEL_LISTS {
        match client.get(format!("{address}{path}")).send().await {
            Ok(resp) => {
                answers = true;
                if resp.status().is_success() && resp.json::<OwnModelList>().await.is_ok() {
                    return ModelServerLook {
                        answers,
                        engine: can_add(kind, &address).then(|| engine.to_string()),
                        address,
                    };
                }
            }
            // Nobody listens, or not in time: the second path would wait too.
            Err(e) if e.is_connect() || e.is_timeout() => break,
            // Something listens that does not speak HTTP.
            Err(e) => answers |= e.is_request(),
        }
    }
    ModelServerLook {
        address,
        answers,
        engine: None,
    }
}

/// Whether the daemon takes a server at `address`: it refuses a local backend
/// on another computer (ADR 0012).
fn can_add(kind: BackendKind, address: &str) -> bool {
    !local_engine_config(kind, address.to_string()).violates_loopback_rule()
}

/// The backend that this page registers for a local engine: demand-paged (so
/// a loaded model maps to `Evictable`), `Local` sovereignty (routes without
/// `allow_hosted`), keyless.
fn local_engine_config(kind: BackendKind, endpoint_url: String) -> BackendConfig {
    BackendConfig {
        // The daemon stamps its own node identity; this field is ignored.
        node: NodeId::local(),
        kind,
        paging_policy: PagingPolicy::DemandPaged,
        endpoint_url,
        memory_ceiling_bytes: None,
        concurrency_budget: 4,
        concurrency_profile: ConcurrencyProfile::ConcurrentOk,
        batch_behavior: BatchBehavior::Neutral,
        sovereignty_default: SovereigntyClass::Local,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        credential: None,
        model_filter: vec![],
    }
}

/// Register a detected local engine (oMLX or LM Studio) as a local
/// backend (tag 70) with [`local_engine_config`]. The daemon's probe loop
/// then discovers its pools within a probe interval. `engine` selects the kind
/// + default endpoint via [`local_engine_shape`].
///
/// Re-runnable: if a backend of this kind at this endpoint already exists,
/// its id is returned without registering a duplicate (onboarding can be
/// revisited).
#[tauri::command]
pub async fn local_engine_register(
    state: tauri::State<'_, DaemonState>,
    engine: String,
    endpoint: Option<String>,
) -> Result<String, AppError> {
    let (kind, default_endpoint) = local_engine_shape(&engine)?;
    let endpoint = endpoint
        .map(|e| e.trim().trim_end_matches('/').to_string())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| default_endpoint.to_string());

    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("pool_manage").await?;

    // Idempotency: don't stack duplicate backends of this kind at the same
    // endpoint if onboarding is re-run.
    let listed = session
        .round_trip(proto::client_frame::Body::ListBackends(
            proto::ListBackendsRequest {
                capability_id: capability_id.clone(),
            },
        ))
        .await?;
    let proto::server_frame::Body::ListBackends(listed) = listed else {
        return Err(AppError::local("io", "unexpected response to ListBackends"));
    };
    for b in &listed.backends {
        let decoded = proxenos_pools::codec::decode_backend_instance(&b.encode_to_vec())
            .map_err(|e| AppError::local("io", format!("decode backend descriptor: {e}")))?;
        if decoded.kind == kind && decoded.endpoint_url == endpoint {
            return Ok(decoded.id.to_string());
        }
    }

    let cfg = local_engine_config(kind, endpoint);
    let resp = session
        .round_trip(proto::client_frame::Body::RegisterBackend(
            proto::RegisterBackendRequest {
                capability_id,
                config: Some(proxenos_pools::codec::backend_config_to_proto(&cfg)),
            },
        ))
        .await?;
    let proto::server_frame::Body::RegisterBackend(resp) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to RegisterBackend",
        ));
    };
    Ok(resp.backend_id)
}

/// The hosted providers onboarding can wire in one step. The endpoint +
/// kind + sovereignty are the adapters' registered shapes
/// (`proxenos-backends`: Anthropic at `api.anthropic.com`,
/// `HostedTrusted`; OpenRouter at `openrouter.ai/api/v1`,
/// `HostedAggregator`).
fn hosted_shape(provider: &str) -> Result<(BackendKind, &'static str, SovereigntyClass), AppError> {
    match provider {
        "anthropic" => Ok((
            BackendKind::Anthropic,
            "https://api.anthropic.com",
            SovereigntyClass::HostedTrusted,
        )),
        "openrouter" => Ok((
            BackendKind::OpenAiCompatible,
            "https://openrouter.ai/api/v1",
            SovereigntyClass::HostedAggregator,
        )),
        other => Err(AppError::local(
            "bad_request",
            format!("unknown hosted provider {other:?} (expected anthropic | openrouter)"),
        )),
    }
}

/// Configure a hosted provider in one step: enroll the API key in the
/// broker (tag 30) and register the matching hosted backend (tag 70)
/// with a bind-time credential reference. `model_filter` (prefix
/// matches, applied daemon-side at reconcile) keeps the pool set
/// bounded — important for OpenRouter, whose catalog is huge.
///
/// The broker's `sk-ant-oat*` subscription-token refusal applies at
/// enroll (the daemon names the runbook); the pane surfaces it. On a
/// register failure after a successful enroll, the credential stays in
/// the broker (visible + reusable in the Credentials pane) and the
/// error says so — no silent orphan.
#[tauri::command]
pub async fn hosted_register(
    state: tauri::State<'_, DaemonState>,
    provider: String,
    api_key: String,
    model_filter: Vec<String>,
) -> Result<String, AppError> {
    let (kind, endpoint_url, sovereignty_default) = hosted_shape(&provider)?;
    // Into Zeroizing before anything else (the credential-module
    // convention); prost gets its own copy, this one clears at exit.
    let api_key = Zeroizing::new(api_key.into_bytes());
    let model_filter: Vec<String> = model_filter
        .into_iter()
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .collect();

    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;

    // ---- enroll the key (broker; the oat refusal lives here) ----------
    let manage_cap = session.session_cap("credential_manage").await?;
    let enroll = session
        .round_trip(proto::client_frame::Body::EnrollCredential(
            proto::EnrollCredentialRequest {
                provider: provider.clone(),
                kind: "api_key".into(),
                label: format!("onboarding-{provider}"),
                scopes: vec!["inference".into()],
                secret: api_key.to_vec(),
                expires_at: String::new(),
                manage_capability_id: manage_cap,
            },
        ))
        .await?;
    let proto::server_frame::Body::EnrollCredential(enroll) = enroll else {
        return Err(AppError::local(
            "io",
            "unexpected response to EnrollCredential",
        ));
    };
    let credential_id = enroll.credential_id;

    // ---- register the hosted backend with the bind-time cred ref ------
    let pool_cap = session.session_cap("pool_manage").await?;
    let cfg = BackendConfig {
        node: NodeId::local(),
        kind,
        paging_policy: PagingPolicy::Hosted,
        endpoint_url: endpoint_url.to_string(),
        memory_ceiling_bytes: None,
        concurrency_budget: 4,
        concurrency_profile: ConcurrencyProfile::ConcurrentOk,
        batch_behavior: BatchBehavior::Neutral,
        sovereignty_default,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        credential: Some(CredentialId(
            uuid::Uuid::parse_str(&credential_id)
                .map_err(|e| AppError::local("io", format!("credential id not a uuid: {e}")))?,
        )),
        model_filter,
    };
    let resp = session
        .round_trip(proto::client_frame::Body::RegisterBackend(
            proto::RegisterBackendRequest {
                capability_id: pool_cap,
                config: Some(proxenos_pools::codec::backend_config_to_proto(&cfg)),
            },
        ))
        .await;
    match resp {
        Ok(proto::server_frame::Body::RegisterBackend(r)) => Ok(r.backend_id),
        Ok(_) => Err(AppError::local(
            "io",
            "unexpected response to RegisterBackend",
        )),
        Err(e) => Err(AppError::local(
            e.code.as_str(),
            format!(
                "key enrolled (visible in Credentials as \"onboarding-{provider}\"), \
                 but backend registration failed: {}",
                e.message
            ),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::response::Redirect;
    use axum::routing::get;

    /// A server on a free port of this computer; ends with the test.
    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        address
    }

    /// The one answer for a typed address.
    async fn look(address: &str) -> ModelServerLook {
        let mut looks = model_server_look(Some(address.to_string())).await.unwrap();
        assert_eq!(looks.len(), 1);
        looks.remove(0)
    }

    fn says(body: &'static str) -> axum::routing::MethodRouter {
        get(move || async move { ([("content-type", "application/json")], body) })
    }

    #[tokio::test]
    async fn a_server_counts_by_its_own_model_list() {
        let mlx = says(r#"{"models":[{"id":"a","loaded":true}],"max_model_memory":1}"#);
        let lm_studio = says(r#"{"models":[{"key":"a","type":"llm","loaded_instances":[]}]}"#);
        // LM Studio answers a path it does not know with 200 and an error.
        let unknown = says(r#"{"error":"Unexpected endpoint or method."}"#);
        for (app, engine) in [
            (Router::new().route("/v1/models/status", mlx), "mlx"),
            (
                Router::new()
                    .route("/v1/models/status", unknown)
                    .route("/api/v1/models", lm_studio),
                "lm_studio",
            ),
            // No model yet.
            (
                Router::new().route("/v1/models/status", says(r#"{"models":[]}"#)),
                "mlx",
            ),
        ] {
            let address = serve(app).await;
            let found = ModelServerLook {
                address: address.clone(),
                answers: true,
                engine: Some(engine.to_string()),
            };
            assert_eq!(look(&address).await, found);
            // As a person may type it.
            let bare = address.trim_start_matches("http://");
            for typed in [
                format!(" {bare}/ "),
                format!("{bare}/v1"),
                format!("HTTP://{bare}/v1"),
            ] {
                assert_eq!(look(&typed).await, found, "{typed}");
            }
        }
    }

    /// Anything else answers, and is not one that this page can add.
    #[tokio::test]
    async fn another_program_is_not_a_server_to_add() {
        let own = serve(Router::new().route("/v1/models/status", says(r#"{"models":[]}"#))).await;
        let moved = move || async move { Redirect::temporary(&format!("{own}/v1/models/status")) };
        for (what, app) in [
            (
                "the OpenAI list alone",
                Router::new().route("/v1/models", says(r#"{"data":[{"id":"a"}]}"#)),
            ),
            (
                "JSON without a list",
                Router::new().fallback(says(r#"{"data":[]}"#)),
            ),
            ("a page", Router::new().fallback(|| async { "hello" })),
            (
                "a redirect",
                Router::new().route("/v1/models/status", get(moved)),
            ),
        ] {
            let address = serve(app).await;
            let looked = look(&address).await;
            assert_eq!((looked.answers, looked.engine), (true, None), "{what}");
        }
    }

    #[test]
    fn a_server_on_another_computer_is_not_offered() {
        for kind in [BackendKind::Mlx, BackendKind::LmStudio] {
            assert!(can_add(kind, "http://127.0.0.1:8000"));
            assert!(can_add(kind, "http://localhost:8000"));
            assert!(!can_add(kind, "http://192.0.2.1:8000"));
        }
    }

    #[tokio::test]
    async fn nobody_there_is_no_answer() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let looked = look(&address).await;
        assert_eq!((looked.answers, looked.engine), (false, None));
    }

    /// Without an address both default ones are looked at, whatever answers.
    #[tokio::test]
    async fn without_an_address_both_defaults_are_looked_at() {
        let looks = model_server_look(None).await.unwrap();
        let addresses: Vec<_> = looks.iter().map(|l| l.address.as_str()).collect();
        assert_eq!(
            addresses,
            ["http://127.0.0.1:8000", "http://127.0.0.1:1234"]
        );
    }
}
