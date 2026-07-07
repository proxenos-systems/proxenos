// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The non-streaming inference dispatch path (v1.0/7.2).
//!
//! Per request: lenient-parse `{model, stream}` → route through the phase-6
//! engine (flavor-filtered) → emit `route.decided` → **rewrite `model`** (the
//! only body mutation) → forward to the selected backend with the backend's
//! bind-time credential (the client's key died at ingress) → pass the response
//! through verbatim. Connection failures before the first byte fail over down the
//! ranked chain; a response that has begun (any status) is returned as-is.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::pin::Pin;
use std::task::{Context, Poll};

use axum::Extension;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use futures_util::Stream;
use proxenos_credentials::ResolveConsumer;
use proxenos_pools::{BackendInstance, BackendInstanceId, BackendKind, PoolFilter, Residency};
use proxenos_routing::{
    ApiFlavor, DefaultScorer, FilterStage, InFlightGuard, NoEligiblePool, RegistrySnapshot,
    RouteCandidate, RouteOutcome, RouteRequest, RouteScorer, decide, route_decided_payload,
};
use proxenos_types::{Requestor, SessionId};
use serde_json::Value;
use uuid::Uuid;

use crate::attribution::Attribution;
use crate::error::EndpointError;
use crate::state::EndpointState;

/// Anthropic's required API-version header value (mirrors the phase-5 adapter).
const ANTHROPIC_VERSION: &str = "2023-06-01";

/// `POST /v1/messages` (Anthropic flavor).
pub async fn messages(
    State(state): State<EndpointState>,
    Extension(attribution): Extension<Attribution>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    dispatch(state, attribution, ApiFlavor::Anthropic, headers, body).await
}

/// `POST /v1/chat/completions` (OpenAI-compatible flavor).
pub async fn chat_completions(
    State(state): State<EndpointState>,
    Extension(attribution): Extension<Attribution>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    dispatch(
        state,
        attribution,
        ApiFlavor::OpenAiCompatible,
        headers,
        body,
    )
    .await
}

async fn dispatch(
    state: EndpointState,
    attribution: Attribution,
    flavor: ApiFlavor,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // The ingress strip (decision 4) happens HERE, before anything else can
    // observe the map: client auth dies at the daemon — never logged, never
    // forwarded, never compared. Hop-by-hop + entity headers go too (reqwest
    // owns the new hop's transport headers; `.json()` sets content-type).
    let forward_headers = strip_ingress_headers(headers);
    match dispatch_inner(&state, &attribution, flavor, &forward_headers, &body).await {
        Ok(resp) => resp,
        Err(e) => e.into_response(),
    }
}

/// Drop client auth + hop-by-hop/entity headers; everything else forwards
/// verbatim to the selected backend (the live-found 7.4 fix: Claude Code's
/// `anthropic-beta` headers gate fields it also puts in the BODY — e.g.
/// `context_management` — so a forward that drops them turns a valid request
/// into a 400 at the real API. The verbatim invariant always covered
/// headers; 7.2's forward under-delivered).
fn strip_ingress_headers(mut headers: HeaderMap) -> HeaderMap {
    for name in [
        // The ingress strip (decision 4).
        header::AUTHORIZATION,
        header::HeaderName::from_static("x-api-key"),
        // Hop-by-hop + entity headers owned by the new hop.
        header::HOST,
        header::CONTENT_LENGTH,
        header::CONTENT_TYPE,
        header::ACCEPT_ENCODING,
        header::CONNECTION,
        header::TRANSFER_ENCODING,
        header::TE,
        header::TRAILER,
        header::UPGRADE,
        header::PROXY_AUTHENTICATE,
        header::PROXY_AUTHORIZATION,
        header::EXPECT,
    ] {
        headers.remove(name);
    }
    headers
}

async fn dispatch_inner(
    state: &EndpointState,
    attribution: &Attribution,
    flavor: ApiFlavor,
    forward_headers: &HeaderMap,
    body: &Bytes,
) -> Result<Response, EndpointError> {
    // 1. Lenient parse — only `model` + `stream` are read; the rest is opaque
    //    and forwarded verbatim.
    let parsed: Value = serde_json::from_slice(body)
        .map_err(|_| EndpointError::bad_request(flavor, "request body is not valid JSON"))?;
    let model = parsed
        .get("model")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            EndpointError::bad_request(flavor, "request is missing a string `model` field")
        })?
        .to_string();
    // The client's `stream` flag drives how we relay the response: streamed
    // byte-for-byte (7.3) vs buffered (7.2). It is also forwarded verbatim in the
    // body, so the backend produces the matching shape.
    let stream = parsed
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    // 2. Route. Session-less — structural attribution rides the audit envelope +
    //    route.decided's requestor_context; `allow_hosted` is the alias's call
    //    (no request-level widening surface over HTTP in v1).
    let route_request = RouteRequest {
        target: model.clone(),
        allow_hosted: false,
        min_context: None,
        required_modality: None,
        api_flavor: Some(flavor),
        policy_override: None,
        requestor: Requestor::Session(SessionId(Uuid::nil())),
        prefill_decode_ratio: None,
        latency_budget_ms: None,
        // byzantion/4.1: dispatch is the ONE setter of the body-size input —
        // it scales the network-distance factor for mesh-peer candidates
        // (big prefill tolerates distance; `future/0033` §3).
        request_bytes: Some(body.len() as u64),
    };
    let snapshot = build_snapshot(state).await.map_err(|e| {
        tracing::warn!(error = %e, "endpoint dispatch: registry snapshot read failed");
        EndpointError::internal(flavor, "registry read failed")
    })?;
    let scorer = DefaultScorer;
    let outcome = decide(
        &route_request,
        &snapshot,
        &state.router_state,
        &scorer,
        state.default_preset,
    );

    // 3. route.decided per request (warn-and-continue — the request still serves).
    emit_route_decided(state, &outcome, &model, scorer.id(), attribution).await;

    // 4. Act on the outcome.
    let chain = match &outcome {
        RouteOutcome::Decided(d) => &d.chain,
        RouteOutcome::NoEligible(n) => return Err(no_eligible_error(flavor, n)),
        RouteOutcome::Unresolved => {
            return Err(EndpointError::not_found(
                flavor,
                format!("model `{model}` is not a known alias or model"),
            ));
        }
    };
    forward_chain(
        state,
        &snapshot,
        chain,
        flavor,
        stream,
        forward_headers,
        &parsed,
    )
    .await
}

/// Walk the ranked chain, failing over on a connection failure **before the
/// first response byte**. A response that has begun (any status) is returned
/// verbatim — no mid-stream/after-first-byte retry, ever (decision 6).
#[allow(clippy::too_many_arguments)]
async fn forward_chain(
    state: &EndpointState,
    snapshot: &RegistrySnapshot,
    chain: &[RouteCandidate],
    flavor: ApiFlavor,
    stream: bool,
    forward_headers: &HeaderMap,
    body: &Value,
) -> Result<Response, EndpointError> {
    let mut last_err: Option<String> = None;
    for candidate in chain {
        let Some(pool) = snapshot.pools.iter().find(|p| p.id == candidate.pool_id) else {
            continue;
        };
        let Some(backend) = snapshot.backend_for(pool) else {
            continue;
        };

        // Resolve the backend's bind-time credential iff it has one. The client's
        // key already died at ingress (never read, never forwarded, never compared).
        let secret = match &backend.credential {
            Some(cid) => {
                let consumer = ResolveConsumer::EndpointDispatch {
                    backend_id: backend.id.0.to_string(),
                };
                match state.credential_resolver.resolve(*cid, &consumer).await {
                    Ok(s) => Some(s),
                    Err(e) => {
                        tracing::warn!(error = %e, backend = %backend.id.0, "endpoint dispatch: credential resolve failed; skipping candidate");
                        last_err = Some("credential resolution failed".to_string());
                        continue;
                    }
                }
            }
            None => None,
        };
        let key: Option<&str> = match &secret {
            Some(s) => match s.as_str() {
                Ok(k) => Some(k),
                Err(_) => {
                    last_err = Some("backend credential is not valid UTF-8".to_string());
                    continue;
                }
            },
            None => None,
        };

        // Load-on-demand (v1.0/0.10.5 Item 3, gate widened v1.0/0.10.7): a target
        // whose ADVISORY residency is PagedOut OR Evictable may not actually be in
        // memory — LM Studio reports a loaded model as Evictable (never Resident),
        // and the snapshot is reconcile-stale, so a model JIT-evicted since the
        // last probe reads Evictable. Ask the backend's adapter to load it before
        // we forward. The adapter's own live check is the source of truth (and it
        // memoizes a confirmed load, so this is not a per-request round-trip); the
        // default impl is a no-op (oMLX/Anthropic/OpenAI untouched). The probe
        // NEVER does this — only this demand path. The load is advisory: on error
        // we log and forward anyway (a still-unloaded target then fails on its
        // own, through the normal before-first-byte path). `routable = enabled AND
        // reachable` is untouched — residency stays advisory; this is an
        // inference-path action, not a routing gate.
        if matches!(pool.residency, Residency::PagedOut | Residency::Evictable) {
            if let Some(adapter) = state.adapters.iter().find(|a| a.kind() == backend.kind) {
                if let Err(e) = adapter
                    .ensure_loaded(
                        &backend.endpoint_url,
                        secret.as_ref(),
                        &pool.model_variant_id,
                    )
                    .await
                {
                    tracing::warn!(
                        error = %e,
                        backend = %backend.id.0,
                        model = %pool.model_variant_id,
                        "ensure_loaded failed; forwarding anyway"
                    );
                }
            }
        }

        // The model rewrite — the ONLY body mutation; everything else verbatim.
        let mut out_body = body.clone();
        out_body["model"] = Value::String(pool.model_variant_id.clone());

        // Hold the in-flight counter raised for this attempt. The guard is moved
        // into `passthrough`: it drops (decrementing) when the buffered response
        // is built, or — for a stream — when the streamed body completes or the
        // client disconnects. On a failover hop it drops here, at end of scope.
        let guard = state.router_state.enter(pool.backend_instance);
        let url = inference_url(&backend.endpoint_url, flavor);
        let req = build_request(
            &state.http,
            &url,
            backend.kind,
            key,
            forward_headers,
            &out_body,
        );
        match req.send().await {
            // A response began (any status) → pass it through verbatim.
            Ok(resp) => return passthrough(resp, flavor, stream, guard).await,
            // Connection failure before the first byte → try the next candidate.
            Err(e) => {
                tracing::warn!(error = %e, backend = %backend.id.0, "endpoint dispatch: forward failed before first byte; failing over");
                last_err = Some(e.to_string());
            }
        }
    }
    Err(EndpointError::bad_gateway(
        flavor,
        match last_err {
            Some(e) => format!("all candidate backends were unreachable: {e}"),
            None => "no candidate backend could be reached".to_string(),
        },
    ))
}

/// Build the forward request: the client's surviving headers (auth +
/// hop-by-hop already stripped at ingress — see [`strip_ingress_headers`]),
/// the rewritten JSON body, then per-**backend-kind** auth (the request
/// flavor does not pick the auth scheme; the backend does). The client's own
/// auth can never reappear or shadow the backend's — `authorization` /
/// `x-api-key` never survive the ingress strip, so the headers set here are
/// the only auth on the wire; `anthropic-version` defaults only when the
/// client didn't send one (the client knows which API shape it speaks).
fn build_request(
    http: &reqwest::Client,
    url: &str,
    kind: BackendKind,
    key: Option<&str>,
    forward_headers: &HeaderMap,
    body: &Value,
) -> reqwest::RequestBuilder {
    let mut req = http.post(url).headers(forward_headers.clone()).json(body);
    if let Some(key) = key {
        req = match kind {
            BackendKind::Anthropic => {
                let mut req = req.header("x-api-key", key);
                if !forward_headers.contains_key("anthropic-version") {
                    req = req.header("anthropic-version", ANTHROPIC_VERSION);
                }
                req
            }
            _ => req.header(header::AUTHORIZATION, format!("Bearer {key}")),
        };
    }
    req
}

/// The backend inference URL for a flavor — the "translate, never concatenate"
/// rule (the third translation site): strip one trailing `/v1` from the stored
/// `endpoint_url`, then append the flavor's canonical path. Correct across the
/// stored conventions — oMLX `http://h/v1`, Anthropic `https://api.anthropic.com`,
/// OpenRouter `https://openrouter.ai/api/v1`.
fn inference_url(endpoint_url: &str, flavor: ApiFlavor) -> String {
    let base = endpoint_url.trim_end_matches('/');
    let base = base.strip_suffix("/v1").unwrap_or(base);
    let path = match flavor {
        ApiFlavor::Anthropic => "/v1/messages",
        ApiFlavor::OpenAiCompatible => "/v1/chat/completions",
    };
    format!("{base}{path}")
}

/// Pass a backend response through verbatim — status, content-type, and body
/// (buffered for non-streaming; a byte stream for `stream: true`). The in-flight
/// `guard` is held for the response's lifetime: it drops when the buffered body
/// is read, or — for a stream — when the streamed body completes OR the client
/// disconnects (axum drops the body → the reqwest stream aborts the upstream
/// request → the guard decrements). No SSE parsing: bytes pass through as the
/// transport chunks them.
async fn passthrough(
    resp: reqwest::Response,
    flavor: ApiFlavor,
    stream: bool,
    guard: InFlightGuard,
) -> Result<Response, EndpointError> {
    let status = resp.status().as_u16();
    let content_type = resp.headers().get(header::CONTENT_TYPE).cloned();

    let body = if stream {
        // Move the guard into the streamed body so it lives exactly as long as the
        // stream. A reqwest mid-stream error surfaces as a stream `Err` item (a
        // truncated body to the client), never a retry (decision 6).
        Body::from_stream(GuardedStream {
            inner: Box::pin(resp.bytes_stream()),
            _guard: guard,
        })
    } else {
        let bytes = resp.bytes().await.map_err(|e| {
            tracing::warn!(error = %e, "endpoint dispatch: reading backend response body failed");
            EndpointError::bad_gateway(flavor, "backend response body read failed")
        })?;
        // `guard` drops at the end of this function (the buffered body is read).
        Body::from(bytes)
    };

    let mut builder = Response::builder().status(status);
    if let Some(ct) = content_type {
        builder = builder.header(header::CONTENT_TYPE, ct.as_bytes());
    }
    builder
        .body(body)
        .map_err(|_| EndpointError::internal(flavor, "failed to build the response"))
}

/// A byte stream that carries an [`InFlightGuard`] for its lifetime: dropping the
/// stream (its body completes OR the client disconnects) drops the guard, which
/// decrements the in-flight counter — the streaming half of the "balanced on
/// every exit path" invariant. `poll_next` delegates to the boxed inner reqwest
/// stream; boxing makes the wrapper `Unpin`, so no pin-projection is needed.
struct GuardedStream {
    inner: Pin<Box<dyn Stream<Item = reqwest::Result<Bytes>> + Send>>,
    _guard: InFlightGuard,
}

impl Stream for GuardedStream {
    type Item = reqwest::Result<Bytes>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.inner.as_mut().poll_next(cx)
    }
}

/// Assemble the routing snapshot the same way the kernel's `route_dry_run` does
/// — routable pools, their backends, per-model class overrides, and the aliases.
async fn build_snapshot(state: &EndpointState) -> Result<RegistrySnapshot, String> {
    let pools = state
        .pool_registry
        .list_routable_pools(PoolFilter::default())
        .await
        .map_err(|e| e.to_string())?;
    let backends: HashMap<BackendInstanceId, BackendInstance> = state
        .pool_registry
        .list_backends()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|b| (b.id, b))
        .collect();
    let unique_models: BTreeSet<String> =
        pools.iter().map(|p| p.model_variant_id.clone()).collect();
    let mut class_overrides = BTreeMap::new();
    for model in &unique_models {
        if let Some(c) = state
            .pool_registry
            .get_class_override(model)
            .await
            .map_err(|e| e.to_string())?
        {
            class_overrides.insert(model.clone(), c);
        }
    }
    let aliases = state
        .alias_registry
        .list_aliases()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|a| (a.name.clone(), a))
        .collect();
    let mut snapshot = RegistrySnapshot::new(pools, backends, class_overrides, aliases);
    // byzantion/4.2: merge the fleet view when the operator opted in
    // (`use_fleet_inference` — the daemon passes `Some` iff set). An empty
    // view merges to a no-op.
    if let Some(fleet) = &state.fleet_view {
        snapshot.merge_fleet(&fleet.read(time::OffsetDateTime::now_utc()));
    }
    Ok(snapshot)
}

/// Emit `route.decided` for one request. The structural attribution (decision 5)
/// rides both the audit envelope (`actor_sandbox` for a sandbox channel) and the
/// payload's `requestor_context`. Warn-and-continue: a request still serves even
/// if the audit append fails (the decision, not the credential, is at stake).
async fn emit_route_decided(
    state: &EndpointState,
    outcome: &RouteOutcome,
    target: &str,
    scorer: &str,
    attribution: &Attribution,
) {
    let payload = route_decided_payload(outcome, target, scorer, &attribution.context_str());
    let actor_sandbox = match attribution {
        Attribution::Sandbox(id) => Some(*id),
        Attribution::HostLoopback => None,
    };
    if let Err(e) = state
        .audit
        .append(proxenos_audit::build_event(
            payload,
            None,
            None,
            None,
            actor_sandbox,
        ))
        .await
    {
        tracing::warn!(error = %e, "endpoint dispatch: failed to audit route.decided (continuing)");
    }
}

/// Map a `NoEligiblePool` outcome to a flavor-correct 404, naming the
/// `allow_hosted` escape when a hosted pool matched but was gated (single-operator
/// v1: topology disclosure to the operator's own sandboxes is acceptable).
fn no_eligible_error(flavor: ApiFlavor, n: &NoEligiblePool) -> EndpointError {
    let hosted_gated = n
        .near_misses
        .iter()
        .any(|m| m.eliminated_by == FilterStage::HostedGate);
    if hosted_gated {
        EndpointError::not_found(
            flavor,
            "no eligible local pool for this model; a hosted pool matched but is gated — \
             route an alias whose `allow_hosted` is set to use it",
        )
    } else {
        EndpointError::not_found(
            flavor,
            format!(
                "no eligible pool for this model ({} candidate(s) filtered out)",
                n.near_misses.len()
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inference_url_strips_one_v1_then_appends_flavor_path() {
        // oMLX: endpoint_url stored WITH /v1.
        assert_eq!(
            inference_url("http://127.0.0.1:8080/v1", ApiFlavor::Anthropic),
            "http://127.0.0.1:8080/v1/messages"
        );
        assert_eq!(
            inference_url("http://127.0.0.1:8080/v1", ApiFlavor::OpenAiCompatible),
            "http://127.0.0.1:8080/v1/chat/completions"
        );
        // Anthropic hosted: stored WITHOUT /v1.
        assert_eq!(
            inference_url("https://api.anthropic.com", ApiFlavor::Anthropic),
            "https://api.anthropic.com/v1/messages"
        );
        // OpenRouter: a base path prefix + /v1 (the strip must not eat /api).
        assert_eq!(
            inference_url("https://openrouter.ai/api/v1", ApiFlavor::OpenAiCompatible),
            "https://openrouter.ai/api/v1/chat/completions"
        );
        // A trailing slash is tolerated.
        assert_eq!(
            inference_url("http://h/v1/", ApiFlavor::Anthropic),
            "http://h/v1/messages"
        );
    }
}
