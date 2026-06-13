// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Onboarding commands (v1.0/8.6) — the first-run flow that turns a
//! fresh daemon into a usable node: detect a running oMLX and offer to
//! register it, and (optionally) wire a hosted provider.
//!
//! The four oMLX tenets (phase-8 design-notes decision 1) hold here:
//! this module NEVER manages the engine — it probes for one (a one-shot
//! reachability check, not an adapter; the daemon's own probe loop is
//! still the only thing that talks to a backend on the routing path),
//! and then registers it as an ordinary backend over the existing
//! tag-70 RPC with the session's `PoolManage`. No new daemon surface;
//! every write is a plain pool-registry / broker call the CLI already
//! makes.

use crate::daemon::DaemonState;
use crate::types::{AppError, OmlxProbe};
use prost::Message;
use proxenos_pools::{
    BackendConfig, BackendKind, BackendManagement, BatchBehavior, ConcurrencyProfile, NodeId,
    PagingPolicy, SovereigntyClass, TrustClassIsolation,
};
use proxenos_proto::ipc as proto;
use proxenos_types::CredentialId;
use zeroize::Zeroizing;

/// oMLX's own `serve` default. The seeded recipes point here too
/// (`proxenos-recipes` `DEFAULT_OMLX_BASE_URL`), so a detected-and-
/// registered oMLX matches the seed out of the box.
const DEFAULT_OMLX_ENDPOINT: &str = "http://127.0.0.1:8000";

/// How many model ids the probe surfaces to the UI — enough to show the
/// engine is real, not the whole catalog.
const PROBE_MODEL_SAMPLE: usize = 12;

/// The shape of an OpenAI-style `/v1/models` body — only the fields the
/// probe needs.
#[derive(serde::Deserialize)]
struct ModelsBody {
    #[serde(default)]
    data: Vec<ModelEntry>,
}

#[derive(serde::Deserialize)]
struct ModelEntry {
    #[serde(default)]
    id: String,
}

/// Probe a candidate local-engine endpoint for an OpenAI-compatible
/// `/v1/models` listing — the "is oMLX running here?" check onboarding
/// runs BEFORE offering to register (tenet 4). Free: a model list, not
/// an inference call. Never errors as a command — an unreachable engine
/// is a normal answer (`serving: false`), not a failure.
#[tauri::command]
pub async fn omlx_probe(endpoint: Option<String>) -> OmlxProbe {
    let endpoint = endpoint
        .map(|e| e.trim().trim_end_matches('/').to_string())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| DEFAULT_OMLX_ENDPOINT.to_string());
    let url = format!("{endpoint}/v1/models");

    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return OmlxProbe {
                serving: false,
                endpoint,
                model_count: 0,
                models: vec![],
                error: Some(format!("build http client: {e}")),
            };
        }
    };

    match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => match resp.json::<ModelsBody>().await {
            Ok(body) => {
                let mut ids: Vec<String> = body
                    .data
                    .into_iter()
                    .map(|m| m.id)
                    .filter(|s| !s.is_empty())
                    .collect();
                let model_count = ids.len() as u32;
                ids.truncate(PROBE_MODEL_SAMPLE);
                OmlxProbe {
                    serving: true,
                    endpoint,
                    model_count,
                    models: ids,
                    error: None,
                }
            }
            // Reachable but not OpenAI-shaped — something else is on the
            // port. Report it as not-serving with the reason.
            Err(e) => OmlxProbe {
                serving: false,
                endpoint,
                model_count: 0,
                models: vec![],
                error: Some(format!("response was not a model list: {e}")),
            },
        },
        Ok(resp) => OmlxProbe {
            serving: false,
            endpoint,
            model_count: 0,
            models: vec![],
            error: Some(format!("engine responded {}", resp.status())),
        },
        Err(e) if e.is_connect() || e.is_timeout() => OmlxProbe {
            serving: false,
            endpoint,
            model_count: 0,
            models: vec![],
            error: None, // the ordinary "nothing there yet" case — no scary text
        },
        Err(e) => OmlxProbe {
            serving: false,
            endpoint,
            model_count: 0,
            models: vec![],
            error: Some(format!("{e}")),
        },
    }
}

/// Register a detected oMLX as a local MLX backend (tag 70) with the
/// canonical local-engine config (the `register_mlx_backend` test
/// helper's shape: demand-paged, local sovereignty, keyless). The
/// daemon's probe loop then discovers its pools within a probe interval.
///
/// Re-runnable: if an MLX backend at this endpoint already exists, its
/// id is returned without registering a duplicate (onboarding can be
/// revisited).
#[tauri::command]
pub async fn omlx_register(
    state: tauri::State<'_, DaemonState>,
    endpoint: Option<String>,
) -> Result<String, AppError> {
    let endpoint = endpoint
        .map(|e| e.trim().trim_end_matches('/').to_string())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| DEFAULT_OMLX_ENDPOINT.to_string());

    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("pool_manage").await?;

    // Idempotency: don't stack duplicate MLX backends at the same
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
        if decoded.kind == BackendKind::Mlx && decoded.endpoint_url == endpoint {
            return Ok(decoded.id.to_string());
        }
    }

    let cfg = BackendConfig {
        // The daemon stamps its own node identity; this field is ignored.
        node: NodeId::local(),
        kind: BackendKind::Mlx,
        paging_policy: PagingPolicy::DemandPaged,
        endpoint_url: endpoint,
        memory_ceiling_bytes: None,
        concurrency_budget: 4,
        concurrency_profile: ConcurrencyProfile::ConcurrentOk,
        batch_behavior: BatchBehavior::Neutral,
        sovereignty_default: SovereigntyClass::Local,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        credential: None,
        model_filter: vec![],
    };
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

    let mut slot = state.session.lock().await;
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
