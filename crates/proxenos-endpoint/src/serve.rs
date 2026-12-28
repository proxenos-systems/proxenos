// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The serve-core (byzantion/4.3): serve ONE named local pool, axum-free.
//!
//! The extraction of the per-candidate serving body out of `dispatch.rs` so
//! the axum handlers and the mesh serving handler share one pipeline. The
//! public entries ([`resolve_serve_target`] + [`serve_target`]) are the mesh
//! serving seat's door: live registry reads (every stream start re-verifies
//! against CURRENT state — the contract), the cross-node admission checks
//! (`hosted_excluded`, `saturated`), then the shared engine. The LOCAL axum
//! path enters one layer down at `serve_resolved` with snapshot-resolved
//! objects — none of these checks applies to it, frozen-snapshot semantics,
//! bit-preserving the pre-4.3 behavior (the existing endpoint suites are the
//! regression bar).
//!
//! The engine, in order: the hosted-egress grant gate (the axum path only) →
//! the ONE `model` rewrite (the serving seat's rewrite; a mesh requester
//! forwards the body VERBATIM — one rewrite total across the fleet) → the
//! place in the backend's budget (the mesh path only) → RE-run the ingress strip
//! (idempotent for the axum path — dispatch already stripped;
//! defense-in-depth for the mesh path — a peer must never inject
//! `authorization`/`x-api-key` under the serving seat's credential attach) →
//! bind-time credential attach under the caller's consumer discriminant →
//! advisory `ensure_loaded` → `RouterState::enter` (the axum path only) → forward.

use std::pin::Pin;
use std::task::{Context, Poll};

use axum::body::Bytes;
use axum::http::{HeaderMap, header};
use futures_util::{Stream, StreamExt};
use proxenos_credentials::ResolveConsumer;
use proxenos_pools::{
    BackendInstance, BackendKind, Pool, PoolId, Reachability, Residency, SovereigntyClass,
};
use proxenos_routing::{ApiFlavor, InFlightGuard};
use proxenos_types::{MAX_REQUEST_BODY_BYTES, SandboxId};

use crate::body::ParseGate;
use crate::state::EndpointState;

/// Anthropic's required API-version header value (mirrors the phase-5 adapter).
pub(crate) const ANTHROPIC_VERSION: &str = "2023-06-01";

/// The boxed error type carried by [`GuardedByteStream`] items — one wrapper
/// serves both byte sources (reqwest on the local path, the mesh dialer's
/// stream on the remote path).
pub type ByteStreamError = Box<dyn std::error::Error + Send + Sync>;

/// Which daemon-internal consumer the serve attaches the backend's bind-time
/// credential under (the `credential.resolved` discriminant — the client's
/// key died at ingress on every path), and, on the axum path, who the egress
/// gate's audit row names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ServeConsumer {
    /// The axum dispatch path — `"endpoint_dispatch"`.
    EndpointDispatch {
        /// The sandbox whose per-sandbox channel carried the request, or `None`
        /// from the host listener; handed to the egress gate as
        /// [`crate::egress_grant::EgressOp::requester`]. [`serve_target`], the
        /// mesh door, never takes this arm: no local sandbox drew a peer's request.
        requester: Option<SandboxId>,
    },
    /// The mesh serving handler — `"mesh_dispatch"` (byzantion/4.3).
    MeshDispatch,
}

/// A resolved local serve target: the pool + its backend, read LIVE from the
/// registry by [`resolve_serve_target`] (never from a routing snapshot — the
/// mesh contract re-verifies against current state per stream).
#[derive(Debug, Clone)]
pub struct ServeTarget {
    /// The target pool (its `model_variant_id` is the clause-5 pattern-check
    /// input on the serving seat).
    pub pool: Pool,
    /// The pool's backend instance.
    pub backend: BackendInstance,
}

/// A serve result, axum-free: upstream status + headers verbatim, and the
/// body. Each edge shapes it for its own client (the axum wrapper keeps
/// today's content-type-only response; the mesh handler pumps it into
/// frames).
pub struct ServeReply {
    /// The upstream HTTP status, verbatim.
    pub status: u16,
    /// The upstream response headers, verbatim (each edge picks what its
    /// client sees).
    pub headers: HeaderMap,
    /// The response body.
    pub body: ServeBody,
}

/// The body half of a [`ServeReply`].
pub enum ServeBody {
    /// `stream: false` — fully read inside the core; the in-flight guard was
    /// already released at read-completion (exactly the pre-4.3 buffered
    /// life).
    Buffered(Bytes),
    /// `stream: true` — the in-flight guard rides inside; dropping the
    /// stream (body complete OR consumer gone) aborts the upstream and
    /// decrements.
    Streamed(GuardedByteStream),
}

/// A byte stream that carries an [`InFlightGuard`] for its lifetime:
/// dropping the stream (its body completes OR the consumer disconnects)
/// drops the guard, which decrements the in-flight counter — the streaming
/// half of the "balanced on every exit path" invariant. `poll_next`
/// delegates to the boxed inner stream; boxing makes the wrapper `Unpin`,
/// so no pin-projection is needed.
pub struct GuardedByteStream {
    inner: Pin<Box<dyn Stream<Item = Result<Bytes, ByteStreamError>> + Send>>,
    _guard: InFlightGuard,
}

impl GuardedByteStream {
    /// Wrap a byte source with the in-flight guard that must live exactly as
    /// long as it.
    pub(crate) fn new(
        inner: impl Stream<Item = Result<Bytes, ByteStreamError>> + Send + 'static,
        guard: InFlightGuard,
    ) -> Self {
        Self {
            inner: Box::pin(inner),
            _guard: guard,
        }
    }
}

impl Stream for GuardedByteStream {
    type Item = Result<Bytes, ByteStreamError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.inner.as_mut().poll_next(cx)
    }
}

/// Why a serve refused or failed. The [`ServeError::wire_reason`] /
/// [`ServeError::failover_eligible`] / [`ServeError::audit_as_denied`]
/// policy methods carry the byzantion/4.3 contract so the two edges (the
/// axum failover walk, the mesh handler's `InfRefused` +
/// `mesh.inference_denied` mapping) cannot diverge on semantics.
///
/// `Display` yields the exact pre-4.3 failover-detail strings (the
/// chain-exhaustion 502 text is asserted by the standing endpoint suites).
#[derive(Debug)]
#[non_exhaustive]
pub enum ServeError {
    /// The named pool does not exist locally (fast-reject `unknown_pool`;
    /// remote pools never enter the SQLite registry, so this IS the
    /// "exists locally" check).
    UnknownPool,
    /// The pool exists but is not routable — disabled, backend missing, or
    /// backend unreachable (fast-reject `not_routable`; mirrors the
    /// `list_routable_pools` predicate).
    NotRoutable,
    /// The pool's backend is not `Local` sovereignty — hosted pools are
    /// never served cross-node (fast-reject `hosted_excluded`, fail-closed
    /// on both sides; ADR 0017 item 5).
    HostedExcluded,
    /// `in_flight >= concurrency_budget` with a budget > 0 (fast-reject
    /// `saturated`; an unbounded budget of 0 NEVER fast-rejects).
    Saturated,
    /// The request body is not a JSON OBJECT (wire reason `malformed` — the
    /// envelope-string reuse; the serving seat must parse to rewrite).
    ///
    /// Semantic, not just syntactic: `[]`, `1`, `"x"`, `true` and `null` all
    /// parse and are all refused, because the `model` rewrite is only defined
    /// on an object and the mesh plane hands this core a peer's body verbatim.
    MalformedBody,
    /// The backend's bind-time credential could not be resolved (or is not
    /// valid UTF-8). Before-first-byte: a failover walks on. Wire reason
    /// `internal` (an internal fault, never audited as a denial).
    CredentialUnavailable(String),
    /// The forward failed before the first response byte. The failover arm.
    /// Wire reason `internal`.
    ConnectFailed(String),
    /// Reading a buffered response body failed AFTER the response began —
    /// never failed over / retried (decision 6); the caller returns its 502.
    UpstreamBodyRead(String),
    /// A structural fault (registry read failure). Wire reason `internal`,
    /// never audited as a denial.
    Internal(String),
    /// The seat's grant plane refused this HOSTED dispatch attempt
    /// (gortyn/1.1, ADR 0029). Carries the daemon's append-only denial reason
    /// as OWNED data — a recorded deviation from this enum's `&'static str`
    /// habit, because the reason crosses the object-safe
    /// [`crate::EgressAuthorizer`] seam and the seam deliberately knows no
    /// grants vocabulary to borrow from.
    ///
    /// Before-first-byte and failover-eligible: this candidate is refused, not
    /// the request. A chain that reaches exhaustion on nothing BUT grant
    /// denials answers 403 naming the reason (see `forward_chain`).
    EgressDenied(String),
}

impl ServeError {
    /// The append-only mesh wire reason (the `InfRefused` /
    /// `mesh.inference_denied` vocabulary — fast-rejects + `malformed`; every
    /// internal fault collapses to `internal` on the wire).
    pub fn wire_reason(&self) -> &'static str {
        match self {
            ServeError::UnknownPool => "unknown_pool",
            ServeError::NotRoutable => "not_routable",
            ServeError::HostedExcluded => "hosted_excluded",
            ServeError::Saturated => "saturated",
            ServeError::MalformedBody => "malformed",
            // Registered for completeness and structurally unreachable on the
            // mesh plane (the `unexpected_op` precedent): the gate runs only
            // for `ServeConsumer::EndpointDispatch`, and a hosted target
            // cannot reach `serve_target` at all — `resolve_serve_target`
            // fast-rejects it `hosted_excluded` first. `audit_as_denied` is
            // false, so this string can never enter the
            // `mesh.inference_denied` vocabulary either.
            ServeError::EgressDenied(_) => "grant_denied",
            ServeError::CredentialUnavailable(_)
            | ServeError::ConnectFailed(_)
            | ServeError::UpstreamBodyRead(_)
            | ServeError::Internal(_) => "internal",
        }
    }

    /// True iff a requester may walk its chain past this error — everything
    /// that happens before the first response byte except structural faults.
    /// [`ServeError::UpstreamBodyRead`] is the one after-first-byte arm:
    /// never failed over.
    /// An exhaustive `match`, not a `matches!`, DELIBERATELY (gortyn/1.1): a
    /// `matches!` silently answers `false` for a variant nobody remembered to
    /// classify, and "not failover-eligible" is the arm that turns a
    /// per-candidate refusal into a whole-request 500. The next variant must
    /// be a compile error here, exactly as it already is in
    /// [`ServeError::wire_reason`].
    pub fn failover_eligible(&self) -> bool {
        match self {
            ServeError::CredentialUnavailable(_)
            | ServeError::ConnectFailed(_)
            // A grant denial refuses this CANDIDATE. The chain walks on so a
            // seat granted local inference and not hosted still serves from a
            // local pool ranked below the hosted one; a chain with nothing
            // else left answers 403, never a laundered 502.
            | ServeError::EgressDenied(_) => true,
            ServeError::UnknownPool
            | ServeError::NotRoutable
            | ServeError::HostedExcluded
            | ServeError::Saturated
            | ServeError::MalformedBody
            | ServeError::UpstreamBodyRead(_)
            | ServeError::Internal(_) => false,
        }
    }

    /// True iff the mesh handler audits `mesh.inference_denied` for it: the
    /// admission rejects + `malformed`. Internal faults refuse `internal` on
    /// the wire WITHOUT the denied audit (the phase-3 rule).
    /// Exhaustive for the same reason as [`ServeError::failover_eligible`] —
    /// a forgotten variant would default to "not a denial" and vanish from the
    /// audit chain.
    pub fn audit_as_denied(&self) -> bool {
        match self {
            ServeError::UnknownPool
            | ServeError::NotRoutable
            | ServeError::HostedExcluded
            | ServeError::Saturated
            | ServeError::MalformedBody => true,
            // The DAEMON authorizer writes `grant.allowed`/`grant.denied` — it
            // is where the posture, the grant id and the enforcement point
            // are. A second row here would double-count, and this variant
            // cannot reach the mesh handler in any case.
            ServeError::EgressDenied(_)
            | ServeError::CredentialUnavailable(_)
            | ServeError::ConnectFailed(_)
            | ServeError::UpstreamBodyRead(_)
            | ServeError::Internal(_) => false,
        }
    }
}

impl std::fmt::Display for ServeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // The detail-carrying arms yield EXACTLY the inner string — the
            // failover walk's `last_err` and the chain-exhaustion 502 text
            // are built from it and are asserted by the standing suites.
            ServeError::CredentialUnavailable(s)
            | ServeError::ConnectFailed(s)
            | ServeError::UpstreamBodyRead(s)
            | ServeError::Internal(s)
            // The denial reason verbatim — `forward_chain` names it in the
            // 403 body, so an operator reads `budget_exhausted` and not
            // `grant_denied`.
            | ServeError::EgressDenied(s) => f.write_str(s),
            other => f.write_str(other.wire_reason()),
        }
    }
}

impl std::error::Error for ServeError {}

/// Resolve a pool id to a servable LOCAL target with LIVE registry reads —
/// the mesh serving seat's validation half (every stream start re-verifies
/// against CURRENT state, never a frozen snapshot). Rejects, in order:
/// `unknown_pool` → `not_routable` (disabled / backend gone / unreachable —
/// the `list_routable_pools` predicate) → `hosted_excluded` (non-`Local`
/// sovereignty; hosted pools never serve cross-node).
///
/// The saturation check deliberately lives in [`serve_target`] instead —
/// the serving handler runs its clause-5 pattern check between resolution
/// and serving (the grant needs the resolved `model_variant_id`), and an
/// insufficient grant must refuse ahead of a saturation report.
pub async fn resolve_serve_target(
    state: &EndpointState,
    pool_id: &PoolId,
) -> Result<ServeTarget, ServeError> {
    let pool = state
        .pool_registry
        .get_pool(pool_id)
        .await
        .map_err(|e| ServeError::Internal(e.to_string()))?
        .ok_or(ServeError::UnknownPool)?;
    let backend = state
        .pool_registry
        .get_backend(&pool.backend_instance)
        .await
        .map_err(|e| ServeError::Internal(e.to_string()))?
        .ok_or(ServeError::NotRoutable)?;
    if !pool.enabled || backend.reachability != Reachability::Reachable {
        return Err(ServeError::NotRoutable);
    }
    if backend.sovereignty_default != SovereigntyClass::Local {
        return Err(ServeError::HostedExcluded);
    }
    Ok(ServeTarget { pool, backend })
}

/// Serve ONE resolved local target — the mesh serving seat's forwarding
/// half. Runs the saturation fast-reject (pre-`enter`, so a parked stream
/// on a budget-1 seat refuses), checks the body (`malformed`), then the
/// shared engine (`serve_resolved`), which takes the place in the budget. A
/// cold pool serves THROUGH `ensure_loaded` — residency never rejects on any
/// path.
///
/// The door passes its own consumer, and the type is not nameable outside this
/// crate: a caller choosing the endpoint arm could fire this seat's egress gate on
/// a peer's request, name a sandbox on its row and relabel `credential.resolved`
/// (`docs/future/0150`). The guarantee is the visibility; these two doctests are
/// tripwires for its two plain openings, a root re-export and a public module. Their
/// limits are in that item's residuals.
///
/// ```compile_fail,E0432
/// use proxenos_endpoint::ServeConsumer;
/// ```
///
/// ```compile_fail,E0603
/// use proxenos_endpoint::serve::ServeConsumer;
/// ```
pub async fn serve_target(
    state: &EndpointState,
    target: &ServeTarget,
    flavor: ApiFlavor,
    stream: bool,
    headers: &HeaderMap,
    body: Bytes,
    gate: &ParseGate,
) -> Result<ServeReply, ServeError> {
    // Before the body is read: a full backend costs no reading.
    refuse_if_saturated(state, &target.backend)?;
    // The mesh plane hands this core a peer's body as it came. The local path
    // has done this before it routed.
    gate.check(&body)
        .await
        .map_err(|_| ServeError::MalformedBody)?;
    serve_resolved(
        state,
        &target.pool,
        &target.backend,
        flavor,
        stream,
        headers,
        body,
        gate,
        // The ONE consumer of this door, and not the caller's to choose: another
        // could fire this seat's egress gate on a peer's request, name a sandbox
        // on its row and relabel `credential.resolved` (`docs/future/0150`).
        ServeConsumer::MeshDispatch,
    )
    .await
}

/// The saturation fast-reject, for the mesh path only: saturation admission is a
/// mesh-gate concept, and the local axum path never refuses by it. It reads the
/// SAME counter the serve raises (in `serve_resolved`), so mesh serves
/// feed the serving seat's own headroom. budget == 0 is unbounded and never
/// fast-rejects (the contract).
///
/// The mesh handler asks it from a request's header alone, before the body is read;
/// [`serve_target`] asks it again.
pub fn refuse_if_saturated(
    state: &EndpointState,
    backend: &BackendInstance,
) -> Result<(), ServeError> {
    let budget = backend.concurrency_budget;
    if budget > 0 && state.router_state.in_flight(&backend.id) >= budget {
        return Err(ServeError::Saturated);
    }
    Ok(())
}

/// The pool's derived capability class as the grant vocabulary spells it, or
/// `None` for an unclassified model — the `request_class` half of an
/// `inference-egress` binding match.
///
/// Read LIVE (one indexed `model_class_overrides` lookup, on the hosted arm
/// only) rather than threaded from the request: class semantics are dynamic by
/// ratified decision, so a relabel must re-point class-scoped coverage — and
/// the request may name a concrete model that never passed through a class
/// alias at all.
///
/// A registry read failure yields `None` — the same value an unclassified
/// model produces, which a class-constrained grant already refuses (the
/// binding fails closed on `None`). It deliberately does NOT raise
/// [`ServeError::Internal`]: that would refuse the request outright, and under
/// `enforce = "audit"` — the posture the runbook makes a REQUIRED pre-arming
/// step — a transient store hiccup would then take hosted inference down on a
/// seat that is only observing.
async fn request_class_of(state: &EndpointState, pool: &Pool) -> Option<String> {
    let override_class = match state
        .pool_registry
        .get_class_override(&pool.model_variant_id)
        .await
    {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(
                error = %e,
                model = %pool.model_variant_id,
                "endpoint dispatch: class-override read failed; treating the model as \
                 unclassified for the egress grant check"
            );
            None
        }
    };
    proxenos_routing::derive_class(override_class, &pool.model_facts)
        .map(|c| proxenos_pools::types::capability_class_str(c).to_string())
}

/// The shared serving engine over an already-resolved `(pool, backend)`
/// pair. The local axum path calls this with SNAPSHOT references and no
/// admission check, bit-preserving the pre-4.3 per-candidate behavior; the
/// mesh path arrives through [`serve_target`], which ran them. Of those the
/// budget is asked for here again, for the mesh path alone, as it takes its place.
///
/// The gortyn/1.1 hosted-egress gate at the very top is not an admission check
/// on the caller but an authorization check on the SEAT's own off-box spending,
/// so it belongs to every path that spends.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn serve_resolved(
    state: &EndpointState,
    pool: &Pool,
    backend: &BackendInstance,
    flavor: ApiFlavor,
    stream: bool,
    headers: &HeaderMap,
    body: Bytes,
    gate: &ParseGate,
    consumer: ServeConsumer,
) -> Result<ServeReply, ServeError> {
    // ---- The hosted-egress grant gate (gortyn/1.1, ADR 0029) ----
    //
    // FIRST, ahead of everything the attempt would consume: the ingress
    // re-strip, the bind-time credential resolve, `ensure_loaded`, the model
    // rewrite, and `router_state.enter`. A refusal must touch no credential
    // and raise no counter.
    //
    // Three conjuncts, each load-bearing:
    //  * `EndpointDispatch` — this seat's OWN egress. A `MeshDispatch` serve
    //    is a peer's request that the peer's own seat already gated (and
    //    `resolve_serve_target` fast-rejects a hosted target there anyway);
    //    gating it here would enforce this seat's grants against another
    //    seat's spending.
    //  * non-`Local` sovereignty — `inference-egress` is about off-box
    //    spending. A local pool is not egress, and gating it would make an
    //    armed seat unable to serve from its own GPU.
    //  * an installed authorizer — `[grants]` absent or `off` leaves the
    //    whole gate structurally dead (the `mesh_dialer` discipline).
    if let ServeConsumer::EndpointDispatch { requester } = consumer
        && backend.sovereignty_default != SovereigntyClass::Local
        && let Some(authorizer) = &state.egress_authorizer
    {
        let op = crate::egress_grant::EgressOp {
            requester,
            provider: proxenos_pools::types::backend_kind_str(backend.kind).to_string(),
            // VERBATIM. The host derivation is the daemon's, in the one place
            // it can also be audited (see `EgressOp::endpoint_url`).
            endpoint_url: backend.endpoint_url.clone(),
            model: pool.model_variant_id.clone(),
            request_class: request_class_of(state, pool).await,
        };
        if let crate::egress_grant::EgressVerdict::Deny { reason } =
            authorizer.authorize_egress(&op).await
        {
            tracing::info!(
                backend = %backend.id.0,
                model = %pool.model_variant_id,
                reason = %reason,
                "endpoint dispatch: hosted egress refused by the grant plane"
            );
            return Err(ServeError::EgressDenied(reason));
        }
    }

    // The model rewrite — the ONLY body mutation; everything else verbatim.
    // On the mesh path this is the ONE rewrite total: the requester forwarded
    // the client body verbatim, so the serving seat's rewrite is the first
    // and last. A peer's body that is JSON but no object is refused here, before
    // a credential is read or a counter raised.
    let out_body = gate
        .rewrite_model(&body, &pool.model_variant_id)
        .await
        .map_err(|_| ServeError::MalformedBody)?;
    // A peer's request takes its place in the backend's budget here, because it
    // may have waited at the gate while others took the last ones, and keeps it
    // while a cold model loads: who has waited for that is served. The local path
    // is never refused by the budget, and counts from the forward on.
    let place = match consumer {
        ServeConsumer::MeshDispatch => Some(
            state
                .router_state
                .try_enter(pool.backend_instance, backend.concurrency_budget)
                .ok_or(ServeError::Saturated)?,
        ),
        ServeConsumer::EndpointDispatch { .. } => None,
    };
    // Before a cold model's load: on the mesh path this is the last hold on the
    // peer's body, so one copy waits for the load, not two. The local path keeps
    // the client's body for a failover.
    drop(body);

    // RE-run the ingress strip. Idempotent on the axum path (dispatch
    // stripped at ingress); defense-in-depth on the mesh path — a peer must
    // NEVER inject `authorization`/`x-api-key` under the serving seat's
    // credential attach.
    let forward_headers = strip_ingress_headers(headers.clone());

    // Resolve the backend's bind-time credential iff it has one. The client's
    // key already died at ingress: only the host listener's key check
    // (`host_key.rs`) read it, before the strip, and it is never forwarded.
    let secret = match &backend.credential {
        Some(cid) => {
            let resolve_consumer = match consumer {
                ServeConsumer::EndpointDispatch { .. } => ResolveConsumer::EndpointDispatch {
                    backend_id: backend.id.0.to_string(),
                },
                ServeConsumer::MeshDispatch => ResolveConsumer::MeshDispatch {
                    backend_id: backend.id.0.to_string(),
                },
            };
            match state
                .credential_resolver
                .resolve(*cid, &resolve_consumer)
                .await
            {
                Ok(s) => Some(s),
                Err(e) => {
                    tracing::warn!(error = %e, backend = %backend.id.0, "endpoint dispatch: credential resolve failed; skipping candidate");
                    return Err(ServeError::CredentialUnavailable(
                        "credential resolution failed".to_string(),
                    ));
                }
            }
        }
        None => None,
    };
    let key: Option<&str> = match &secret {
        Some(s) => match s.as_str() {
            Ok(k) => Some(k),
            Err(_) => {
                return Err(ServeError::CredentialUnavailable(
                    "backend credential is not valid UTF-8".to_string(),
                ));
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
    // inference-path action, not a routing gate. On the mesh path this is the
    // serve-through-load arm: the peer waits under progress heartbeats, never
    // a fast-reject.
    if matches!(pool.residency, Residency::PagedOut | Residency::Evictable)
        && let Some(adapter) = state.adapters.iter().find(|a| a.kind() == backend.kind)
        && let Err(e) = adapter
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

    // Hold the in-flight counter raised for this attempt. The guard rides the
    // reply: it drops (decrementing) when the buffered response is read, or —
    // for a stream — when the streamed body completes or the consumer
    // disconnects. On a failover hop it drops at the early return below.
    let guard = place.unwrap_or_else(|| state.router_state.enter(pool.backend_instance));
    let url = inference_url(&backend.endpoint_url, flavor);
    let req = build_request(
        state.http.for_backend(backend),
        &url,
        backend.kind,
        key,
        &forward_headers,
        out_body,
    );
    let resp = match req.send().await {
        // A response began (any status) → pass it through verbatim.
        Ok(resp) => resp,
        // Connection failure before the first byte → the caller may fail over.
        Err(e) => {
            tracing::warn!(error = %e, backend = %backend.id.0, "endpoint dispatch: forward failed before first byte; failing over");
            return Err(ServeError::ConnectFailed(e.to_string()));
        }
    };

    let status = resp.status().as_u16();
    let resp_headers = resp.headers().clone();
    let body = if stream {
        // Move the guard into the streamed body so it lives exactly as long
        // as the stream. A reqwest mid-stream error surfaces as a stream
        // `Err` item (a truncated body to the consumer), never a retry
        // (decision 6).
        ServeBody::Streamed(GuardedByteStream::new(
            resp.bytes_stream()
                .map(|r| r.map_err(|e| Box::new(e) as ByteStreamError)),
            guard,
        ))
    } else {
        // Accumulate with a cumulative cap rather than `resp.bytes()`, which
        // is unbounded. Same bound as every other inference body on this seat
        // (`proxenos_types::MAX_REQUEST_BODY_BYTES`). Lower risk than the
        // mesh-peer arm — the source is an operator-registered, loopback-only
        // backend — but a compromised local engine is precisely the threat the
        // dispatch redirect policy exists for, so the shape is the same.
        // `UpstreamBodyRead` is deliberate: the response BEGAN, so this is
        // never failed over (decision 6).
        let mut collected: Vec<u8> = Vec::new();
        let mut chunks = resp.bytes_stream();
        while let Some(chunk) = chunks.next().await {
            let bytes = chunk.map_err(|e| {
                tracing::warn!(error = %e, "endpoint dispatch: reading backend response body failed");
                ServeError::UpstreamBodyRead("backend response body read failed".to_string())
            })?;
            if collected.len().saturating_add(bytes.len()) > MAX_REQUEST_BODY_BYTES {
                tracing::warn!(
                    cap = MAX_REQUEST_BODY_BYTES,
                    backend = %backend.id.0,
                    "endpoint dispatch: backend response body exceeded the cap; refusing"
                );
                return Err(ServeError::UpstreamBodyRead(
                    "backend response body exceeded the maximum size".to_string(),
                ));
            }
            collected.extend_from_slice(&bytes);
        }
        // `guard` drops at the end of this function (the buffered body is read).
        ServeBody::Buffered(Bytes::from(collected))
    };
    Ok(ServeReply {
        status,
        headers: resp_headers,
        body,
    })
}

/// Drop client auth + hop-by-hop/entity headers; everything else forwards
/// verbatim to the selected backend (the live-found 7.4 fix: Claude Code's
/// `anthropic-beta` headers gate fields it also puts in the BODY — e.g.
/// `context_management` — so a forward that drops them turns a valid request
/// into a 400 at the real API. The verbatim invariant always covered
/// headers; 7.2's forward under-delivered).
pub(crate) fn strip_ingress_headers(mut headers: HeaderMap) -> HeaderMap {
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

/// Build the forward request: the caller's surviving headers (auth +
/// hop-by-hop already stripped — see [`strip_ingress_headers`]),
/// the rewritten JSON body, then per-**backend-kind** auth (the request
/// flavor does not pick the auth scheme; the backend does). The client's own
/// auth can never reappear or shadow the backend's — `authorization` /
/// `x-api-key` never survive the strip, so the headers set here are
/// the only auth on the wire. Anthropic's API gets `anthropic-version` in the
/// OpenAI form too, and it defaults only when the client didn't send one (the
/// client knows which API shape it speaks).
pub(crate) fn build_request(
    http: &reqwest::Client,
    url: &str,
    kind: BackendKind,
    key: Option<&str>,
    forward_headers: &HeaderMap,
    body: Bytes,
) -> reqwest::RequestBuilder {
    let mut req = http
        .post(url)
        .headers(forward_headers.clone())
        .header(header::CONTENT_TYPE, "application/json")
        .body(body);
    if let Some(key) = key {
        req = match kind {
            BackendKind::Anthropic => req.header("x-api-key", key),
            _ => req.header(header::AUTHORIZATION, format!("Bearer {key}")),
        };
        if (kind == BackendKind::Anthropic || proxenos_pools::is_anthropic_api(url))
            && !forward_headers.contains_key("anthropic-version")
        {
            req = req.header("anthropic-version", ANTHROPIC_VERSION);
        }
    }
    req
}

/// The backend inference URL for a flavor — the "translate, never concatenate"
/// rule (the third translation site): strip one trailing `/v1` from the stored
/// `endpoint_url`, then append the flavor's canonical path. Correct across the
/// stored conventions — oMLX `http://h/v1`, Anthropic `https://api.anthropic.com`,
/// OpenRouter `https://openrouter.ai/api/v1`.
pub(crate) fn inference_url(endpoint_url: &str, flavor: ApiFlavor) -> String {
    let base = endpoint_url.trim_end_matches('/');
    let base = base.strip_suffix("/v1").unwrap_or(base);
    let path = match flavor {
        ApiFlavor::Anthropic => "/v1/messages",
        ApiFlavor::OpenAiCompatible => "/v1/chat/completions",
    };
    format!("{base}{path}")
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

    /// The `anthropic-version` values of a request built for `endpoint_url` in
    /// the OpenAI form.
    fn openai_form_versions(endpoint_url: &str, client: &HeaderMap) -> Vec<String> {
        let req = build_request(
            &reqwest::Client::new(),
            &inference_url(endpoint_url, ApiFlavor::OpenAiCompatible),
            BackendKind::OpenAiCompatible,
            Some("test-key"),
            client,
            Bytes::from_static(b"{}"),
        )
        .build()
        .expect("a well-formed request");
        assert_eq!(req.headers()["authorization"], "Bearer test-key");
        assert!(!req.headers().contains_key("x-api-key"));
        req.headers()
            .get_all("anthropic-version")
            .iter()
            .map(|v| v.to_str().expect("ASCII").to_string())
            .collect()
    }

    #[test]
    fn the_openai_form_sends_anthropics_version_to_anthropic_alone() {
        let none = HeaderMap::new();
        for endpoint in ["https://api.anthropic.com/v1", "https://api.anthropic.com"] {
            assert_eq!(openai_form_versions(endpoint, &none), [ANTHROPIC_VERSION]);
        }
        for endpoint in [
            "https://openrouter.ai/api/v1",
            "https://api.anthropic.com.evil.example/v1",
            "http://127.0.0.1:8000/v1",
        ] {
            assert!(
                openai_form_versions(endpoint, &none).is_empty(),
                "{endpoint}"
            );
        }
    }

    #[test]
    fn a_clients_own_anthropic_version_wins_in_the_openai_form() {
        let mut client = HeaderMap::new();
        client.insert("anthropic-version", "2099-01-01".parse().expect("ASCII"));
        assert_eq!(
            openai_form_versions("https://api.anthropic.com/v1", &client),
            ["2099-01-01"]
        );
    }

    #[test]
    fn anthropics_own_form_sends_the_version_to_every_address() {
        let req = build_request(
            &reqwest::Client::new(),
            "http://127.0.0.1:8000/v1/messages",
            BackendKind::Anthropic,
            Some("test-key"),
            &HeaderMap::new(),
            Bytes::from_static(b"{}"),
        )
        .build()
        .expect("a well-formed request");
        assert_eq!(req.headers()["anthropic-version"], ANTHROPIC_VERSION);
        assert_eq!(req.headers()["x-api-key"], "test-key");
        assert!(!req.headers().contains_key("authorization"));
    }

    #[test]
    fn serve_error_policy_methods_agree_with_the_contract() {
        // wire_reason: the four fast-rejects + malformed are named; every
        // internal-fault arm collapses to "internal".
        assert_eq!(ServeError::UnknownPool.wire_reason(), "unknown_pool");
        assert_eq!(ServeError::NotRoutable.wire_reason(), "not_routable");
        assert_eq!(ServeError::HostedExcluded.wire_reason(), "hosted_excluded");
        assert_eq!(ServeError::Saturated.wire_reason(), "saturated");
        assert_eq!(ServeError::MalformedBody.wire_reason(), "malformed");
        assert_eq!(
            ServeError::EgressDenied("x".into()).wire_reason(),
            "grant_denied"
        );
        for e in [
            ServeError::CredentialUnavailable("x".into()),
            ServeError::ConnectFailed("x".into()),
            ServeError::UpstreamBodyRead("x".into()),
            ServeError::Internal("x".into()),
        ] {
            assert_eq!(e.wire_reason(), "internal");
        }

        // failover_eligible: exactly the pre-first-byte forward failures.
        assert!(ServeError::CredentialUnavailable("x".into()).failover_eligible());
        assert!(ServeError::ConnectFailed("x".into()).failover_eligible());
        assert!(ServeError::EgressDenied("x".into()).failover_eligible());
        for e in [
            ServeError::UnknownPool,
            ServeError::NotRoutable,
            ServeError::HostedExcluded,
            ServeError::Saturated,
            ServeError::MalformedBody,
            ServeError::UpstreamBodyRead("x".into()),
            ServeError::Internal("x".into()),
        ] {
            assert!(!e.failover_eligible(), "{e:?} must not fail over");
        }

        // audit_as_denied: admission rejects + malformed audit; internal
        // faults never do (the phase-3 rule).
        for e in [
            ServeError::UnknownPool,
            ServeError::NotRoutable,
            ServeError::HostedExcluded,
            ServeError::Saturated,
            ServeError::MalformedBody,
        ] {
            assert!(e.audit_as_denied(), "{e:?} must audit as denied");
        }
        for e in [
            ServeError::EgressDenied("x".into()),
            ServeError::CredentialUnavailable("x".into()),
            ServeError::ConnectFailed("x".into()),
            ServeError::UpstreamBodyRead("x".into()),
            ServeError::Internal("x".into()),
        ] {
            assert!(!e.audit_as_denied(), "{e:?} must not audit as denied");
        }

        // Display carries the failover-detail strings verbatim (the 502
        // exhaustion text is built from them).
        assert_eq!(ServeError::ConnectFailed("boom".into()).to_string(), "boom");
        assert_eq!(ServeError::Saturated.to_string(), "saturated");
    }
}
