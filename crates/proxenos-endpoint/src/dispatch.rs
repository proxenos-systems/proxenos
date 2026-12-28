// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The non-streaming inference dispatch path (v1.0/7.2).
//!
//! Per request: read `{model, stream}` off the top level → route through the phase-6
//! engine (flavor-filtered) → emit `route.decided` → **rewrite `model`** (the
//! only body mutation) → forward to the selected backend with the backend's
//! bind-time credential (the client's key died at ingress) → pass the response
//! through verbatim. Connection failures before the first byte fail over down the
//! ranked chain; a response that has begun (any status) is returned as-is.
//!
//! Since byzantion/4.3 the per-candidate serving body lives in the serve-core
//! (`serve.rs`, shared with the mesh serving handler) and a candidate with a
//! structural REMOTE origin diverts to the [`MeshInferenceDialer`] seam — the
//! request body crosses the mesh VERBATIM (the ONE model rewrite happens on
//! the serving seat), and every dial failure is before-first-byte, so the
//! chain walks on exactly as for a local connect failure.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use axum::Extension;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use proxenos_pools::{
    BackendInstance, BackendInstanceId, PoolFilter, Reachability, SovereigntyClass,
};
use proxenos_routing::{
    AliasTarget, ApiFlavor, DefaultScorer, FilterStage, InFlightGuard, NoEligiblePool,
    RegistrySnapshot, ResolvedKind, RouteCandidate, RouteOutcome, RouteRequest, RouteScorer,
    TARGET_MAX_BYTES, TARGET_TOO_LONG, decide, flavor_admits_kind, route_decided_payload,
};
use proxenos_types::{MAX_REQUEST_BODY_BYTES, Requestor, SessionId};
use uuid::Uuid;

use crate::attribution::Attribution;
use crate::body::ParseGate;
use crate::error::EndpointError;
use crate::mesh_dialer::MeshInferenceRequest;
use crate::serve::{
    GuardedByteStream, ServeBody, ServeConsumer, ServeError, ServeReply, serve_resolved,
    strip_ingress_headers,
};
use crate::state::EndpointState;

/// `POST /v1/messages` (Anthropic flavor).
pub async fn messages(
    State(state): State<EndpointState>,
    Extension(attribution): Extension<Attribution>,
    Extension(gate): Extension<ParseGate>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body_or_error(body, ApiFlavor::Anthropic) {
        Ok(b) => b,
        Err(e) => return e.into_response(),
    };
    dispatch(
        state,
        attribution,
        gate,
        ApiFlavor::Anthropic,
        headers,
        body,
    )
    .await
}

/// `POST /v1/chat/completions` (OpenAI-compatible flavor).
pub async fn chat_completions(
    State(state): State<EndpointState>,
    Extension(attribution): Extension<Attribution>,
    Extension(gate): Extension<ParseGate>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body_or_error(body, ApiFlavor::OpenAiCompatible) {
        Ok(b) => b,
        Err(e) => return e.into_response(),
    };
    dispatch(
        state,
        attribution,
        gate,
        ApiFlavor::OpenAiCompatible,
        headers,
        body,
    )
    .await
}

/// Turn axum's `Bytes` extractor rejection into a FLAVOR-CORRECT error.
///
/// The `router`'s `DefaultBodyLimit` layer is enforced by the extractor, which
/// runs BEFORE the handler body — so without this the caller gets axum's
/// plain-text `413 Payload Too Large`, not the `{"error": ...}` /
/// `{"type": "error", ...}` shape every other failure on this surface emits,
/// and an SDK sees an unparseable body. Taking the rejection by value is the
/// only place the route's flavor is still known.
fn body_or_error(
    body: Result<Bytes, BytesRejection>,
    flavor: ApiFlavor,
) -> Result<Bytes, EndpointError> {
    body.map_err(|rejection| {
        // Match on the rejection's OWN status rather than its variant shape:
        // `BytesRejection` is a non-exhaustive composite whose nesting has
        // moved across axum versions, and the status is the part of the
        // contract that is stable.
        if rejection.status() == axum::http::StatusCode::PAYLOAD_TOO_LARGE {
            EndpointError::payload_too_large(
                flavor,
                format!(
                    "request body exceeds the {} MiB limit",
                    MAX_REQUEST_BODY_BYTES / (1024 * 1024)
                ),
            )
        } else {
            EndpointError::bad_request(flavor, format!("request body unreadable: {rejection}"))
        }
    })
}

async fn dispatch(
    state: EndpointState,
    attribution: Attribution,
    gate: ParseGate,
    flavor: ApiFlavor,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // The ingress strip (decision 4) happens HERE, before the rest of dispatch
    // can observe the map: client auth dies at the daemon — never logged, never
    // forwarded. Only the host listener's key check (`host_key.rs`), a layer
    // around the router, has compared it. Hop-by-hop + entity headers go too
    // (reqwest owns the new hop's transport headers; `build_request` sets
    // content-type).
    // The serve-core re-runs the strip per candidate (idempotent here; the
    // mesh serving seat's defense-in-depth).
    let forward_headers = strip_ingress_headers(headers);
    match dispatch_inner(&state, &attribution, &gate, flavor, &forward_headers, &body).await {
        Ok(resp) => resp,
        Err(e) => e.into_response(),
    }
}

async fn dispatch_inner(
    state: &EndpointState,
    attribution: &Attribution,
    gate: &ParseGate,
    flavor: ApiFlavor,
    forward_headers: &HeaderMap,
    body: &Bytes,
) -> Result<Response, EndpointError> {
    // 1. Lenient parse — only `model` + `stream` are read; the rest is opaque
    //    and forwarded verbatim.
    let not_json = |_| EndpointError::bad_request(flavor, "request body is not valid JSON");
    gate.check(body).await.map_err(not_json)?;
    let asked = gate.read_asked(body).await.map_err(not_json)?;
    let model = asked.model.ok_or_else(|| {
        EndpointError::bad_request(flavor, "request is missing a string `model` field")
    })?;
    if model.len() > TARGET_MAX_BYTES {
        tracing::debug!(
            bytes = model.len(),
            "endpoint dispatch: refused a model name over the limit"
        );
        return Err(EndpointError::bad_request(flavor, TARGET_TOO_LONG));
    }
    // The client's `stream` flag drives how we relay the response: streamed
    // byte-for-byte (7.3) vs buffered (7.2). It is also forwarded verbatim in the
    // body, so the backend produces the matching shape.
    let stream = asked.stream;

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
    // On every request, not only a refused one: a served request is what shows
    // that an outage ended.
    state.down_warned.forget_recovered(&snapshot);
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
        RouteOutcome::NoEligible(n) => {
            let err = no_eligible_error(flavor, &model, n, &snapshot);
            // A model that still resolves (an alias to it, or one of its pools
            // is routable but filtered out) can have its servable pool down.
            let Some(target) = down_target(n, &snapshot) else {
                return Err(err);
            };
            if err.status() == StatusCode::NOT_FOUND {
                // The 404: any known-but-down backend (local, or a peer's) replaces it.
                if let Some(down) =
                    backend_down_error(state, flavor, &model, &target, &snapshot).await?
                {
                    return Err(down);
                }
            } else if let Ok(Some(down)) =
                local_down_error(state, flavor, &model, &target, &snapshot).await
            {
                // The peer-unreachable 503: only a LOCAL restart replaces it. A
                // down peer backend never hides the asleep peer the engine
                // named, and a failed read keeps the 503 already in hand.
                return Err(down);
            }
            return Err(err);
        }
        RouteOutcome::Unresolved => {
            let target = DownTarget::Model(model.clone());
            if let Some(down) =
                backend_down_error(state, flavor, &model, &target, &snapshot).await?
            {
                return Err(down);
            }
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
        body,
        gate,
        attribution,
    )
    .await
}

/// Walk the ranked chain, failing over on a failure **before the first
/// response byte**. A response that has begun (any status) is returned
/// verbatim — no mid-stream/after-first-byte retry, ever (decision 6). Local
/// candidates serve through the serve-core; a candidate with a structural
/// remote origin (byzantion/4.3) diverts to the mesh dialer, whose every
/// error is before-first-byte by construction.
#[allow(clippy::too_many_arguments)]
async fn forward_chain(
    state: &EndpointState,
    snapshot: &RegistrySnapshot,
    chain: &[RouteCandidate],
    flavor: ApiFlavor,
    stream: bool,
    forward_headers: &HeaderMap,
    body_bytes: &Bytes,
    gate: &ParseGate,
    attribution: &Attribution,
) -> Result<Response, EndpointError> {
    let mut last_err: Option<LastFailure> = None;
    for candidate in chain {
        let Some(pool) = snapshot.pools.iter().find(|p| p.id == candidate.pool_id) else {
            continue;
        };

        // ---- The remote divert (byzantion/4.3) ----
        // Structural origin: the engine stamps `origin` iff the candidate's
        // backend resolved in the snapshot's REMOTE map — never a NodeId
        // comparison. A `None` dialer means remote candidates could not have
        // entered the snapshot (the daemon gates both on
        // `use_fleet_inference`), so this arm is structurally dead in
        // mesh-less builds; the `continue` is the same silent skip as a
        // local candidate whose backend vanished.
        if let Some(origin) = &candidate.origin {
            let Some(dialer) = &state.mesh_dialer else {
                continue;
            };
            // Count the remote flight in OUR RouterState under the remote
            // BackendInstanceId — the advisory self-throttle. The serving
            // seat counts the same request in its own state, which is the
            // authoritative (fast-reject) counter; the deliberate double
            // count is two seats' independent views, not a bug.
            let guard = state.router_state.enter(pool.backend_instance);
            let request = MeshInferenceRequest {
                peer_device_uuid: origin.device_uuid.clone(),
                pool_id: pool.id,
                model_variant_id: pool.model_variant_id.clone(),
                flavor,
                stream,
                headers: forward_headers.clone(),
                // VERBATIM — the requester never rewrites; the ONE model
                // rewrite happens on the serving seat.
                body: body_bytes.clone(),
            };
            match dialer.dial_inference(request).await {
                Ok(resp) => return respond_remote(resp, flavor, stream, guard).await,
                // Every dial error is before-first-byte (the trait
                // contract) → the chain walks on. The guard drops here.
                Err(e) => {
                    tracing::warn!(error = %e, peer = %origin.device_uuid, "endpoint dispatch: mesh dial failed before first byte; failing over");
                    last_err = Some(LastFailure::Unreachable(e.to_string()));
                }
            }
            continue;
        }

        // ---- The local arm (the pre-4.3 behavior, through the core) ----
        let Some(backend) = snapshot.backend_for(pool) else {
            continue;
        };
        match serve_resolved(
            state,
            pool,
            backend,
            flavor,
            stream,
            forward_headers,
            body_bytes.clone(),
            gate,
            ServeConsumer::EndpointDispatch {
                requester: attribution.sandbox(),
            },
        )
        .await
        {
            Ok(reply) => return respond(reply, flavor),
            // BEFORE the general failover arm — a grant denial IS
            // failover-eligible, and this arm is what keeps its reason
            // distinguishable from a connectivity failure at exhaustion.
            Err(ServeError::EgressDenied(reason)) => {
                last_err = Some(LastFailure::GrantDenied(reason));
            }
            Err(e) if e.failover_eligible() => {
                last_err = Some(LastFailure::Unreachable(e.to_string()));
            }
            // After the response began: never failed over (decision 6).
            Err(ServeError::UpstreamBodyRead(msg)) => {
                return Err(EndpointError::bad_gateway(flavor, msg));
            }
            Err(e) => return Err(EndpointError::internal(flavor, e.to_string())),
        }
    }
    Err(match last_err {
        // Last-wins across the walk: a chain whose LAST failure was a
        // connectivity one reports 502 even if an earlier candidate was
        // grant-denied, because the operator's next action is the one the
        // final candidate calls for.
        Some(LastFailure::GrantDenied(reason)) => EndpointError::forbidden(
            flavor,
            format!("no installed grant authorizes this request: {reason}"),
        ),
        // Byte-identical to the pre-gortyn text — the standing endpoint
        // suites assert this string.
        Some(LastFailure::Unreachable(e)) => EndpointError::bad_gateway(
            flavor,
            format!("all candidate backends were unreachable: {e}"),
        ),
        None => EndpointError::bad_gateway(flavor, "no candidate backend could be reached"),
    })
}

/// The last before-first-byte failure a chain walk saw, kept typed so
/// exhaustion can answer 403-with-a-reason or 502-with-a-detail without
/// re-parsing a string (gortyn/1.1).
enum LastFailure {
    /// A transport/credential failure — the pre-gortyn `last_err` string.
    Unreachable(String),
    /// The seat's grant plane refused this candidate; carries the append-only
    /// denial reason.
    GrantDenied(String),
}

/// Shape a serve-core reply for the axum client — status, content-type, and
/// body only (the pre-4.3 `passthrough` shaping, bit-preserved: the full
/// upstream header map stays inside the reply; this edge exposes exactly
/// what it always did).
fn respond(reply: ServeReply, flavor: ApiFlavor) -> Result<Response, EndpointError> {
    let content_type = reply.headers.get(header::CONTENT_TYPE).cloned();
    let body = match reply.body {
        ServeBody::Buffered(bytes) => Body::from(bytes),
        ServeBody::Streamed(stream) => Body::from_stream(stream),
    };
    let mut builder = Response::builder().status(reply.status);
    if let Some(ct) = content_type {
        builder = builder.header(header::CONTENT_TYPE, ct.as_bytes());
    }
    builder
        .body(body)
        .map_err(|_| EndpointError::internal(flavor, "failed to build the response"))
}

/// Shape a mesh dialer response for the axum client — identical shaping to
/// [`respond`], so a remote candidate is client-indistinguishable from a
/// local one. For `stream: false` the frame stream is buffered HERE (the
/// requester edge); a mid-buffer error is the same 502 as the local
/// buffered arm — the response began on the serving seat's backend, so it
/// is never failed over.
async fn respond_remote(
    resp: crate::mesh_dialer::MeshInferenceResponse,
    flavor: ApiFlavor,
    stream: bool,
    guard: InFlightGuard,
) -> Result<Response, EndpointError> {
    let content_type = resp.headers.get(header::CONTENT_TYPE).cloned();
    let body = if stream {
        Body::from_stream(GuardedByteStream::new(resp.body, guard))
    } else {
        let mut collected: Vec<u8> = Vec::new();
        let mut frames = resp.body;
        while let Some(chunk) = frames.next().await {
            match chunk {
                Ok(bytes) => {
                    // The RESPONSE direction had no cumulative bound at all —
                    // only `coord::MAX_FRAME_LEN` (4 MiB) PER FRAME, and the
                    // serving side's `MAX_REQUEST_BODY_BYTES` guards the
                    // request direction only. These bytes are peer-controlled
                    // (they arrive over `proxenos/inference/1`), so an admitted
                    // seat that keeps emitting `InfChunk`s grew this buffer
                    // until the requester ran out of memory. Same 502 as the
                    // mid-buffer error arm: the response began, so it is never
                    // failed over.
                    if collected.len().saturating_add(bytes.len()) > MAX_REQUEST_BODY_BYTES {
                        tracing::warn!(
                            cap = MAX_REQUEST_BODY_BYTES,
                            "endpoint dispatch: remote response body exceeded the cap; refusing"
                        );
                        return Err(EndpointError::bad_gateway(
                            flavor,
                            "backend response body exceeded the maximum size",
                        ));
                    }
                    collected.extend_from_slice(&bytes);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "endpoint dispatch: reading remote response body failed");
                    return Err(EndpointError::bad_gateway(
                        flavor,
                        "backend response body read failed",
                    ));
                }
            }
        }
        // `guard` drops at the end of this function (the buffered body is read).
        Body::from(Bytes::from(collected))
    };
    let mut builder = Response::builder().status(resp.status);
    if let Some(ct) = content_type {
        builder = builder.header(header::CONTENT_TYPE, ct.as_bytes());
    }
    builder
        .body(body)
        .map_err(|_| EndpointError::internal(flavor, "failed to build the response"))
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
    let aliases = state
        .alias_registry
        .list_aliases()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|a| (a.name.clone(), a))
        .collect();
    let mut snapshot = RegistrySnapshot::new(pools, backends, BTreeMap::new(), aliases);
    // byzantion/4.2: merge the fleet view when the operator opted in
    // (`use_fleet_inference` — the daemon passes `Some` iff set). An empty
    // view merges to a no-op.
    if let Some(fleet) = &state.fleet_view {
        let refusals = snapshot.merge_fleet(&fleet.read(time::OffsetDateTime::now_utc()));
        fleet.record_merge_refusals(refusals);
    }
    // AFTER the merge (repo-correctness hardening, R12). The override follows
    // the MODEL, not the pool, and `unique_models` used to be computed over the
    // LOCAL pool list only — so a model that exists ONLY on a peer never had an
    // entry and fell through to the facts table. `derive.rs` documents that
    // `total_params` is `None` for every current adapter, i.e. real
    // classification flows through this table, and `evaluate_pool`'s
    // `AliasTarget::Class(floor)` arm rejects `None` unconditionally. Net: the
    // four seeded class aliases (`proxenos/small|mid|large|frontier`) could
    // never select a fleet pool at all. One extra `get_class_override` per
    // remote-only model is the whole cost.
    let unique_models: BTreeSet<String> = snapshot
        .pools
        .iter()
        .map(|p| p.model_variant_id.clone())
        .collect();
    for model in &unique_models {
        if let Some(c) = state
            .pool_registry
            .get_class_override(model)
            .await
            .map_err(|e| e.to_string())?
        {
            snapshot.class_overrides.insert(model.clone(), c);
        }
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
    if let Err(e) = state
        .audit
        .append(proxenos_audit::build_event(
            payload,
            None,
            None,
            None,
            attribution.sandbox(),
        ))
        .await
    {
        tracing::warn!(error = %e, "endpoint dispatch: failed to audit route.decided (continuing)");
    }
}

/// `Retry-After` on the backend-down `503` (future/0194). A constant, not the
/// probe interval: a requester cannot see a peer's interval. Basis: the one
/// measured outage (hermes-daily S4: 269 s down + 27 s to re-list = 296 s)
/// against Hermes's retry budget at this value — by reading at its pinned
/// v2026.9.21, not measured: every inner retry waits the full value and each
/// of the 5 recovery cycles waits it again, so at 60 s the floor is 360 s. It is
/// also the longest wait the common SDKs honour.
pub const BACKEND_DOWN_RETRY_AFTER_SECS: u32 = 60;

/// A backend-down refusal's log line: a WARN when the refusal is news
/// ([`DownWarned::is_news`](crate::DownWarned)), `debug` for every repeat in
/// the same outage (owed/release-readiness/t13/28).
macro_rules! log_down_refusal {
    ($news:expr, $($line:tt)+) => {
        if $news {
            tracing::warn!($($line)+)
        } else {
            tracing::debug!($($line)+)
        }
    };
}

/// What a refusal's down check looks for.
enum DownTarget {
    /// One exact model: the requested id, or an alias's `AliasTarget::Model`.
    Model(String),
    /// Any model: an `AliasTarget::Any` alias (every seeded brokered recipe's
    /// `proxenos/default`) declares no floor, so any servable down pool is the
    /// one it would have used.
    Any,
}

impl DownTarget {
    fn admits(&self, model: &str) -> bool {
        match self {
            Self::Model(m) => m == model,
            Self::Any => true,
        }
    }
}

impl std::fmt::Display for DownTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Model(m) => f.write_str(m),
            Self::Any => f.write_str("<any model>"),
        }
    }
}

/// What a [`NoEligiblePool`]'s down check looks for. A class alias has none:
/// telling whether a down model meets the floor needs its class, which the
/// peer down set does not carry (owed/release-readiness/t13/33).
fn down_target(n: &NoEligiblePool, snapshot: &RegistrySnapshot) -> Option<DownTarget> {
    match &n.resolution {
        ResolvedKind::ExactModel(id) => Some(DownTarget::Model(id.clone())),
        ResolvedKind::Alias(name) => match &snapshot.aliases.get(name)?.target {
            AliasTarget::Model(id) => Some(DownTarget::Model(id.clone())),
            AliasTarget::Any => Some(DownTarget::Any),
            AliasTarget::Class(_) => None,
        },
    }
}

/// future/0194: `target` resolved to nothing servable, but a backend that
/// served it is KNOWN and DOWN — answer `503` + `Retry-After`, not `404`, so a
/// client that retries 5xx rides out a restart. Known-but-down is an enabled
/// pool on a `Local` backend that reads `Unreachable` (rows survive a down
/// probe), or a model a peer last advertised on a backend whose view now reads
/// `Unreachable` and survived this snapshot's merge (the fleet view's down set;
/// peer views are `Local` by construction). Hosted backends never count: a
/// hosted provider is never a restart case. `Unreachable` is also what a failed
/// credential records, on a keyed local backend too, so such a backend answers
/// `503` until its credential is fixed (reconcile WARNs "marking unreachable
/// (credential)" every pass) — the same class as a backend stopped for good.
/// Each must pass the gates it would face when up — flavor, the fleet-use
/// scope, a view the merge kept — so a model that is `404` while up is never
/// `503` while down (a peer POOL refused for an id collision is not caught: its
/// view survives). A down backend on an absent peer is the peer's outage
/// first: today's peer-unreachable `503`, no `Retry-After` — except for an
/// `Any` target, which ignores it (below).
/// Pre-forward by construction: `RouterState` is never entered.
///
/// For the 404 and `Unresolved` paths only: when the engine already answered
/// the peer-unreachable 503, the `NoEligible` arm calls [`local_down_error`]
/// alone, since a down PEER backend must not hide the asleep peer it named.
async fn backend_down_error(
    state: &EndpointState,
    flavor: ApiFlavor,
    requested: &str,
    target: &DownTarget,
    snapshot: &RegistrySnapshot,
) -> Result<Option<EndpointError>, EndpointError> {
    if let Some(down) = local_down_error(state, flavor, requested, target, snapshot).await? {
        return Ok(Some(down));
    }
    Ok(peer_down_error(state, flavor, requested, target, snapshot))
}

/// The local half of [`backend_down_error`]: an enabled pool for `target` on a
/// `Local` backend that reads `Unreachable` and admits the flavor.
async fn local_down_error(
    state: &EndpointState,
    flavor: ApiFlavor,
    requested: &str,
    target: &DownTarget,
    snapshot: &RegistrySnapshot,
) -> Result<Option<EndpointError>, EndpointError> {
    // No backend in the snapshot could qualify, so no pool can: skip the read
    // (and its failure) on every 404 while nothing local is down.
    let qualifies = |b: &BackendInstance| {
        b.reachability == Reachability::Unreachable
            && flavor_admits_kind(flavor, b.kind)
            && b.sovereignty_default == SovereigntyClass::Local
    };
    if !snapshot.backends.values().any(qualifies) {
        return Ok(None);
    }
    // A failed read is a 500, as `build_snapshot`'s own read failure is: it
    // cannot tell "never existed" (404) from "restarting" (503), and only a 5xx
    // keeps a retrying client alive through an outage it cannot see.
    let pools = state.pool_registry.list_pools(false).await.map_err(|e| {
        tracing::warn!(error = %e, "endpoint dispatch: registry pool read failed");
        EndpointError::internal(flavor, "registry read failed")
    })?;
    let local_down: Vec<_> = pools
        .iter()
        .filter(|p| {
            target.admits(&p.model_variant_id)
                && snapshot
                    .backends
                    .get(&p.backend_instance)
                    .is_some_and(qualifies)
        })
        .map(|p| (p.backend_instance, p.model_variant_id.as_str()))
        .collect();
    if !local_down.is_empty() {
        // `down` names each backend and model: under an `Any` target the
        // requested name says neither, and a backend down for good is found
        // only from here.
        log_down_refusal!(
            state.down_warned.is_news(local_down.iter().copied()),
            model = %requested,
            target = %target,
            seat = "local",
            down = %down_list(&local_down),
            last_probe = "unreachable",
            "endpoint dispatch: refused a model whose backend is known but down (503)"
        );
        return Ok(Some(
            EndpointError::service_unavailable(
                flavor,
                format!(
                    "model `{requested}` is served by a backend on this seat that is not \
                     answering its probe right now (restarting, stopped, or refusing its \
                     credential); retry shortly"
                ),
            )
            .with_retry_after(BACKEND_DOWN_RETRY_AFTER_SECS),
        ));
    }
    Ok(None)
}

/// The mesh half of [`backend_down_error`]: the fleet view's down set, gated
/// as the model would be while up. RAM only, so it cannot fail.
fn peer_down_error(
    state: &EndpointState,
    flavor: ApiFlavor,
    requested: &str,
    target: &DownTarget,
    snapshot: &RegistrySnapshot,
) -> Option<EndpointError> {
    let Some(fleet) = &state.fleet_view else {
        return None;
    };
    let now = time::OffsetDateTime::now_utc();
    let candidates = match target {
        DownTarget::Model(m) => fleet.down_backends_for(m, now),
        DownTarget::Any => fleet.down_backends_any(now),
    };
    let entries: Vec<_> = candidates
        .into_iter()
        .filter(|e| {
            snapshot.fleet_use_patterns.as_ref().is_none_or(|ps| {
                ps.iter()
                    .any(|p| e.model_variant_id.starts_with(p.as_str()))
            })
        })
        .filter(|e| flavor_admits_kind(flavor, e.kind))
        // The view must have survived THIS snapshot's merge as the same peer's:
        // a refused VIEW (a backend-id collision) hides the model while up, so
        // it must not surface it as down either.
        .filter(|e| {
            snapshot
                .remote_backends
                .get(&e.backend)
                .is_some_and(|r| r.origin_device_uuid == e.device_uuid)
        })
        .collect();
    let present: BTreeSet<(String, String)> = entries
        .iter()
        .filter(|e| e.peer_present)
        .map(|e| (e.node.to_string(), e.device_uuid.clone()))
        .collect();
    if !present.is_empty() {
        let (noun, whose) = if present.len() == 1 {
            ("mesh peer", "whose backend is")
        } else {
            ("mesh peers", "whose backends are")
        };
        let peers = peer_list(&present);
        let down: Vec<_> = entries
            .iter()
            .filter(|e| e.peer_present)
            .map(|e| (e.backend, e.model_variant_id.as_str()))
            .collect();
        log_down_refusal!(
            state.down_warned.is_news(down.iter().copied()),
            model = %requested,
            target = %target,
            peers = %peers,
            down = %down_list(&down),
            last_probe = "unreachable",
            "endpoint dispatch: refused a model whose peer backend is known but down (503)"
        );
        return Some(
            EndpointError::service_unavailable(
                flavor,
                format!(
                    "model `{requested}` is served by {noun} {peers}, {whose} not answering \
                     its probe right now (restarting, stopped, or refusing its credential); \
                     retry shortly"
                ),
            )
            .with_retry_after(BACKEND_DOWN_RETRY_AFTER_SECS),
        );
    }
    // An `Any` target ignores absent peers' entries: nothing deletes an absent
    // peer's down set until this seat restarts, and under `Any` one such entry
    // would answer for every request nothing else can serve.
    if matches!(target, DownTarget::Any) {
        return None;
    }
    let absent: BTreeSet<(String, String)> = entries
        .iter()
        .map(|e| (e.node.to_string(), e.device_uuid.clone()))
        .collect();
    if absent.is_empty() {
        return None;
    }
    let down: Vec<_> = entries
        .iter()
        .map(|e| (e.backend, e.model_variant_id.as_str()))
        .collect();
    log_down_refusal!(
        state.down_warned.is_news(down.iter().copied()),
        model = %requested,
        target = %target,
        peers = %peer_list(&absent),
        down = %down_list(&down),
        last_probe = "unreachable",
        "endpoint dispatch: refused a model whose backend on an absent peer was last seen down (503)"
    );
    Some(peer_unreachable_error(flavor, requested, &absent))
}

/// `backend/model, …` — how a refusal's log line names what is down.
fn down_list(down: &[(BackendInstanceId, &str)]) -> String {
    down.iter()
        .map(|(backend, model)| format!("{backend}/{model}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `node (uuid8), …` — the display form both peer `503`s name peers in.
fn peer_list(peers: &BTreeSet<(String, String)>) -> String {
    peers
        .iter()
        .map(|(node, uuid)| format!("{node} ({})", uuid.get(..8).unwrap_or(uuid)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The `503` for a model served only by mesh peers that are unreachable.
fn peer_unreachable_error(
    flavor: ApiFlavor,
    model: &str,
    peers: &BTreeSet<(String, String)>,
) -> EndpointError {
    let noun = if peers.len() == 1 {
        "mesh peer"
    } else {
        "mesh peers"
    };
    EndpointError::service_unavailable(
        flavor,
        format!(
            "model `{model}` is served only by {noun} {}, unreachable right now \
             (asleep or offline); retry once it reconnects",
            peer_list(peers)
        ),
    )
}

/// Map a `NoEligiblePool` outcome to a flavor-correct error.
///
/// A [`FilterStage::PeerUnreachable`] near-miss passed every filter that asks
/// "could this pool serve the request" (target, flavor, context, modality) and
/// was held back only because its peer is gone or its view is stale — so when
/// nothing survived, the model is served ONLY by unreachable peers. That is a
/// `503` naming them, not a `404`: a client retries a 5xx, the condition clears
/// when the peer reconnects (a laptop seat waking up is the common case), and
/// "no eligible pool" would send the operator to debug their pool config.
/// Otherwise a `404`, naming the `allow_hosted` escape when a hosted pool
/// matched but was gated. Single-operator v1: topology disclosure to the
/// operator's own sandboxes is acceptable and useful.
fn no_eligible_error(
    flavor: ApiFlavor,
    model: &str,
    n: &NoEligiblePool,
    snapshot: &RegistrySnapshot,
) -> EndpointError {
    let unreachable: BTreeSet<(String, String)> = n
        .near_misses
        .iter()
        .filter(|m| m.eliminated_by == FilterStage::PeerUnreachable)
        .filter_map(|m| snapshot.pools.iter().find(|p| p.id == m.pool_id))
        .filter_map(|p| snapshot.remote_backends.get(&p.backend_instance))
        .map(|r| (r.view.node.to_string(), r.origin_device_uuid.clone()))
        .collect();
    if !unreachable.is_empty() {
        return peer_unreachable_error(flavor, model, &unreachable);
    }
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
        // A `TargetMatch` near-miss is a pool for some OTHER model; counting it
        // inflated the number by every unrelated pool in the fleet.
        let matching = n
            .near_misses
            .iter()
            .filter(|m| m.eliminated_by != FilterStage::TargetMatch)
            .count();
        EndpointError::not_found(
            flavor,
            format!("no eligible pool for this model ({matching} matching pool(s) filtered out)"),
        )
    }
}
