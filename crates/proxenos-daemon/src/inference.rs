// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon's two halves of the byzantion/4.3 fleet inference data plane:
//!
//! - [`KernelInferenceHandler`] — the SERVING gate: the `proxenos-mesh`
//!   [`InferenceHandler`] impl that wraps the endpoint serve-core and runs
//!   the five-clause contract per stream (clauses 1–4 via
//!   [`proxenos_mesh::verify_envelope`] against the per-stream snapshot of
//!   the CURRENT installed set; the TWO-PHASE clause 5 — the grant-kind
//!   check before the pool lookup so a bad wrap never probes pool
//!   existence, the pattern check after it against the resolved
//!   `model_variant_id`), then target validation + saturation through the
//!   serve-core's typed rejects. The gate runs over the header before the body is
//!   read, and again when the body is there. On pass it constructs
//!   [`Requestor::FleetPeer`], audits `mesh.inference_served` FAIL-CLOSED
//!   (an append failure refuses the stream), and relays the backend bytes.
//!   Denials audit `mesh.inference_denied` per event; internal faults
//!   refuse `internal` on the wire WITHOUT the denied audit (the phase-3
//!   rule).
//! - [`SupervisorInferenceDialer`] — the OUTBOUND seam: the endpoint's
//!   [`MeshInferenceDialer`] impl over the mesh supervisor's
//!   [`InferenceClient`], installed after mesh startup (the
//!   `Kernel::peer_audit` OnceLock precedent — the `EndpointState` is
//!   built before the supervisor starts, so the dialer is constructed
//!   early and its client lands once). It encodes the per-call
//!   `MeshInference` grant (pattern = exactly the target pool's model),
//!   carries the nil-UUID `on_behalf_of` sentinel (daemon-initiated mint,
//!   ledger entry 5), and adapts the frame pump's channel into the
//!   endpoint's byte stream.

use std::sync::{Arc, Mutex, OnceLock};

use bytes::Bytes;
use futures_util::StreamExt;
use proxenos_audit::AuditLog;
use proxenos_capabilities::CapabilityGrant;
use proxenos_endpoint::{
    ApiFlavor, EndpointState, MemberGates, MeshDialError, MeshInferenceDialer,
    MeshInferenceRequest, MeshInferenceResponse, ServeBody, ServeTarget, refuse_if_saturated,
    resolve_serve_target, serve_target,
};
use proxenos_ipc::MeshId;
use proxenos_kernel::stoa::encode_delegated_grant;
use proxenos_mesh::MeshCallError;
use proxenos_mesh::inference::{
    InfHeader, InferenceOutcome, MAX_HEADERS, RemoteInferenceRequest, RequestBody,
};
use proxenos_mesh::{
    AuthorizedSet, InferenceClient, InferenceHandler, VerifiedEnvelope, verify_envelope,
};
use proxenos_pools::PoolId;
use proxenos_proto::audit as audit_proto;
use proxenos_types::{Requestor, SessionId};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};

use crate::mesh::{claimed_issuer, hex};

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The `InfHeader.flavor` wire strings (append-only from birth, like every
/// registry on this plane).
const FLAVOR_ANTHROPIC: &str = "anthropic";
const FLAVOR_OPENAI_COMPATIBLE: &str = "openai_compatible";

// =============================================================================
// The outbound dialer
// =============================================================================

/// The endpoint's remote-divert seam, over the mesh supervisor (see the
/// module docs). Constructed BEFORE the supervisor exists;
/// [`Self::install`] lands the loop handle once, post-start. A dial before
/// install refuses `Unavailable` — before-first-byte, so the requester's
/// chain walks on (in practice unreachable: remote candidates need the
/// fleet puller, which starts with the supervisor).
pub(crate) struct SupervisorInferenceDialer {
    client: OnceLock<InferenceClient>,
}

impl SupervisorInferenceDialer {
    pub(crate) fn new() -> Self {
        Self {
            client: OnceLock::new(),
        }
    }

    /// Install the supervisor's outbound handle (idempotent; the first
    /// install wins — there is exactly one supervisor per daemon run).
    pub(crate) fn install(&self, client: InferenceClient) {
        let _ = self.client.set(client);
    }
}

#[async_trait::async_trait]
impl MeshInferenceDialer for SupervisorInferenceDialer {
    async fn dial_inference(
        &self,
        request: MeshInferenceRequest,
    ) -> Result<MeshInferenceResponse, MeshDialError> {
        let Some(client) = self.client.get() else {
            return Err(MeshDialError::Unavailable(
                "mesh supervisor not started".into(),
            ));
        };
        // The per-call mint input (ledger entry 8: mint-per-call dissolves
        // the renewal dial): a MeshInference grant admitting EXACTLY the
        // target pool's model — deliberately minimal, the envelope's
        // audience already scopes the peer.
        let grant = CapabilityGrant::MeshInference {
            model_patterns: vec![request.model_variant_id.clone()],
        };
        let grant_payload =
            encode_delegated_grant(&grant).map_err(|e| MeshDialError::Internal(e.to_string()))?;
        let flavor = match request.flavor {
            ApiFlavor::Anthropic => FLAVOR_ANTHROPIC,
            ApiFlavor::OpenAiCompatible => FLAVOR_OPENAI_COMPATIBLE,
        };
        let headers = request
            .headers
            .iter()
            .map(|(name, value)| (name.as_str().to_string(), value.as_bytes().to_vec()))
            .collect();
        let reply = client
            .serve_remote(RemoteInferenceRequest {
                peer_device_uuid: request.peer_device_uuid,
                grant_payload,
                // The nil-UUID sentinel: endpoint dispatch has no session
                // (ledger entry 5 — the daemon-initiated mint is ratified;
                // real attribution lives on the requester's chain in
                // route.decided).
                on_behalf_of: uuid::Uuid::nil().to_string(),
                pool_id: request.pool_id.0.to_string(),
                flavor: flavor.to_string(),
                stream: request.stream,
                headers,
                body: request.body.to_vec(),
            })
            .await
            .map_err(map_call_error)?;

        // The reply headers came off a real reqwest HeaderMap on the serving
        // seat; a pair that no longer parses is wire corruption, refused as
        // a structural fault (still before-first-byte for the caller).
        let mut header_map = HeaderMap::new();
        for (name, value) in reply.headers {
            let name = HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| MeshDialError::Internal("malformed response header name".into()))?;
            let value = HeaderValue::from_bytes(&value)
                .map_err(|_| MeshDialError::Internal("malformed response header value".into()))?;
            header_map.append(name, value);
        }
        // Adapt the pump's channel into the endpoint's byte stream; dropping
        // the stream drops the receiver, which stops the reader and resets
        // the mesh stream (the cancel propagation chain).
        let body = futures_util::stream::unfold(reply.body, |mut rx| async move {
            rx.recv().await.map(|item| {
                let mapped = item
                    .map(Bytes::from)
                    .map_err(Box::<dyn std::error::Error + Send + Sync>::from);
                (mapped, rx)
            })
        })
        .boxed();
        Ok(MeshInferenceResponse {
            status: reply.status,
            headers: header_map,
            body,
        })
    }
}

/// Map the mesh call error onto the endpoint's dialer vocabulary — every
/// arm is before-first-byte, so the split is log honesty only (the
/// `MeshPeerAuditDialer::map_call_error` discipline).
fn map_call_error(e: MeshCallError) -> MeshDialError {
    match e {
        MeshCallError::Refused(reason) => MeshDialError::Refused(reason),
        MeshCallError::Mint(m) => MeshDialError::Internal(format!("envelope mint refused: {m}")),
        MeshCallError::Protocol(p) => MeshDialError::Internal(p),
        other => MeshDialError::Unavailable(other.to_string()),
    }
}

// =============================================================================
// The serving handler
// =============================================================================

/// The serving-side handler (see the module docs). Fail-closed everywhere:
/// verification failures, clause-5 refusals, target/saturation rejects, and
/// even an audit-append failure on the success path all refuse the stream.
pub(crate) struct KernelInferenceHandler {
    /// The endpoint serve-core's state (the daemon's own `EndpointState` —
    /// one pipeline for the axum handlers and this gate).
    endpoint: EndpointState,
    /// The seat's audit chain (== `endpoint.audit`; named separately so the
    /// audit calls read as what they are).
    audit: Arc<dyn AuditLog>,
    /// This seat's own endpoint id — the clause-4 resolution input.
    local_endpoint_id: MeshId,
    /// Serialized audit appends for served streams (the chain append is
    /// already serial in SQLite; this keeps the fail-closed check simple).
    _reserved: Mutex<()>,
    /// Each member's bodies are read one at a time.
    gates: MemberGates,
}

impl KernelInferenceHandler {
    pub(crate) fn new(endpoint: EndpointState, local_endpoint_id: MeshId) -> Self {
        let audit = endpoint.audit.clone();
        Self {
            endpoint,
            audit,
            local_endpoint_id,
            _reserved: Mutex::new(()),
            gates: MemberGates::default(),
        }
    }

    /// Refuse + audit `mesh.inference_denied` (all-`None` actors — the
    /// `mesh.envelope_denied` discipline). An append failure warns and
    /// still refuses.
    async fn deny(&self, peer: MeshId, issuer_claim: &str, reason: &str) -> String {
        if let Err(e) = self
            .audit
            .append(proxenos_audit::build_event(
                audit_proto::MeshInferenceDeniedPayload {
                    reason: reason.to_string(),
                    presenting_endpoint_id: hex(&peer),
                    issuer_device_uuid: issuer_claim.to_string(),
                },
                None,
                None,
                None,
                None,
            ))
            .await
        {
            tracing::warn!(target: "mesh", error = %e, reason, "failed to audit mesh.inference_denied");
        }
        reason.to_string()
    }

    /// Refuse `internal` on the wire WITHOUT the denied audit (the phase-3
    /// rule: an internal fault is not a denial).
    fn internal() -> String {
        "internal".to_string()
    }

    /// The whole gate over one header. It runs twice for a request: before its body is
    /// read, and when the body is there. A refusal is audited here, so it leaves one
    /// row whichever run made it.
    async fn judge(
        &self,
        peer: MeshId,
        set: &AuthorizedSet,
        header: &InfHeader,
    ) -> Result<Judged, String> {
        let Some(envelope) = header.envelope.as_ref() else {
            return Err(self.deny(peer, "", "malformed").await);
        };
        // Clauses 1–4, fail-closed, against the CURRENT installed set.
        let verified = match verify_envelope(envelope, &self.local_endpoint_id, set, now_unix()) {
            Ok(v) => v,
            Err(e) => {
                let claimed = claimed_issuer(envelope);
                return Err(self.deny(peer, &claimed, e.reason()).await);
            }
        };
        // Clause 5a — the grant-KIND gate, BEFORE the pool lookup: a wrap
        // that could never authorize inference refuses without learning
        // whether the named pool exists. (The pattern half necessarily
        // waits for the resolved model — clause 5b below; the contract's
        // "clause 5 then pool validation" is realized as this two-phase
        // split.)
        match proxenos_capabilities::decode_grant(verified.grant_payload()) {
            Err(_) => {
                return Err(self
                    .deny(peer, verified.issuer_device_uuid(), "malformed")
                    .await);
            }
            Ok(CapabilityGrant::CapabilityIssue) => {
                return Err(self
                    .deny(peer, verified.issuer_device_uuid(), "refused_grant_kind")
                    .await);
            }
            Ok(CapabilityGrant::MeshInference { .. }) => {}
            Ok(_) => {
                return Err(self
                    .deny(peer, verified.issuer_device_uuid(), "insufficient_grant")
                    .await);
            }
        }
        // Request-shape parses (the stoa on_behalf_of discipline: a
        // well-behaved requester always writes valid values; anything else
        // is a malformed request).
        let flavor = match header.flavor.as_str() {
            FLAVOR_ANTHROPIC => ApiFlavor::Anthropic,
            FLAVOR_OPENAI_COMPATIBLE => ApiFlavor::OpenAiCompatible,
            _ => {
                return Err(self
                    .deny(peer, verified.issuer_device_uuid(), "malformed")
                    .await);
            }
        };
        let Ok(pool_uuid) = header.pool_id.parse::<uuid::Uuid>() else {
            return Err(self
                .deny(peer, verified.issuer_device_uuid(), "malformed")
                .await);
        };
        let Ok(on_behalf_of) = verified.on_behalf_of_session().parse::<uuid::Uuid>() else {
            return Err(self
                .deny(peer, verified.issuer_device_uuid(), "malformed")
                .await);
        };
        // Past its own limit a `HeaderMap` panics.
        if header.headers.len() > MAX_HEADERS {
            return Err(self
                .deny(peer, verified.issuer_device_uuid(), "malformed")
                .await);
        }
        let mut forward_headers = HeaderMap::new();
        for kv in &header.headers {
            let (Ok(name), Ok(value)) = (
                HeaderName::from_bytes(kv.name.as_bytes()),
                HeaderValue::from_bytes(&kv.value),
            ) else {
                return Err(self
                    .deny(peer, verified.issuer_device_uuid(), "malformed")
                    .await);
            };
            forward_headers.append(name, value);
        }

        // Target validation — LIVE registry reads (every stream start
        // re-verifies against current state). The serve-core's typed
        // rejects carry the wire/audit policy.
        let target = match resolve_serve_target(&self.endpoint, &PoolId(pool_uuid)).await {
            Ok(t) => t,
            Err(e) if e.audit_as_denied() => {
                return Err(self
                    .deny(peer, verified.issuer_device_uuid(), e.wire_reason())
                    .await);
            }
            Err(e) => {
                tracing::warn!(target: "mesh", error = %e, "inference serve: target resolution fault");
                return Err(Self::internal());
            }
        };
        // Clause 5b — the pattern check against the RESOLVED model: the
        // wrapped MeshInference must dominate a grant admitting exactly
        // this pool's model_variant_id (the canonical Attenuable order).
        let required = CapabilityGrant::MeshInference {
            model_patterns: vec![target.pool.model_variant_id.clone()],
        };
        if let Err(reason) =
            proxenos_kernel::stoa::enforce_envelope_grant(verified.grant_payload(), &required)
        {
            return Err(self.deny(peer, verified.issuer_device_uuid(), reason).await);
        }
        Ok(Judged {
            verified,
            target,
            flavor,
            on_behalf_of,
            forward_headers,
        })
    }
}

/// A request that passed the gate.
struct Judged {
    verified: VerifiedEnvelope,
    target: ServeTarget,
    flavor: ApiFlavor,
    on_behalf_of: uuid::Uuid,
    forward_headers: HeaderMap,
}

#[async_trait::async_trait]
impl InferenceHandler for KernelInferenceHandler {
    async fn admit(
        &self,
        peer: MeshId,
        set: AuthorizedSet,
        header: &InfHeader,
    ) -> Result<(), String> {
        let judged = self.judge(peer, &set, header).await?;
        // `serve_target` asks this again. Here it spares the peer its upload.
        match refuse_if_saturated(&self.endpoint, &judged.target.backend) {
            Ok(()) => Ok(()),
            Err(e) => {
                let issuer = judged.verified.issuer_device_uuid();
                Err(self.deny(peer, issuer, e.wire_reason()).await)
            }
        }
    }

    async fn refused(&self, peer: MeshId, header: &InfHeader, reason: &'static str) {
        let claimed = header.envelope.as_ref().map(claimed_issuer);
        self.deny(peer, &claimed.unwrap_or_default(), reason).await;
    }

    async fn serve(
        &self,
        peer: MeshId,
        set: AuthorizedSet,
        header: InfHeader,
        body: RequestBody,
    ) -> InferenceOutcome {
        let Judged {
            verified,
            target,
            flavor,
            on_behalf_of,
            forward_headers,
        } = match self.judge(peer, &set, &header).await {
            Ok(judged) => judged,
            Err(reason) => return InferenceOutcome::Refused { reason },
        };
        // The verified foreign principal (nil `on_behalf_of` accepted — the
        // daemon-initiated dispatch sentinel, ledger entry 5, documented at
        // the payload). Attribution rides the mesh.inference_served payload
        // fields; the actor columns stay all-None BY DESIGN.
        let requestor = Requestor::FleetPeer {
            device_uuid: verified.issuer_device_uuid().to_string(),
            endpoint_id: peer,
            on_behalf_of: SessionId(on_behalf_of),
        };
        tracing::debug!(target: "mesh", requestor = ?requestor, pool = %header.pool_id, "inference serve admitted");

        // Serve — the relay is ALWAYS streamed on this plane (bytes flow as
        // the backend produces them; the requester's edge buffers for its
        // own stream=false client), so `stream: true` here regardless of
        // the client flag; `header.stream` is the AUDITED value.
        let gate = self.gates.of(peer).with_share(body.place);
        let reply = match serve_target(
            &self.endpoint,
            &target,
            flavor,
            true,
            &forward_headers,
            Bytes::from(body.bytes),
            &gate,
        )
        .await
        {
            Ok(r) => r,
            Err(e) if e.audit_as_denied() => {
                let reason = self.deny(peer, verified.issuer_device_uuid(), e.wire_reason());
                return InferenceOutcome::Refused {
                    reason: reason.await,
                };
            }
            // Credential/connect/internal faults: `internal` on the wire,
            // no denied audit — still before-first-byte, so the requester
            // walks its chain.
            Err(e) => {
                tracing::warn!(target: "mesh", error = %e, "inference serve: forward fault");
                return InferenceOutcome::Refused {
                    reason: Self::internal(),
                };
            }
        };

        // The serving record — fail-closed BEFORE the response header
        // crosses (the stoa idiom: a chain that cannot record the crossing
        // does not serve it). Dropping `reply` on failure aborts the
        // upstream via the in-flight guard.
        if let Err(e) = self
            .audit
            .append(proxenos_audit::build_event(
                audit_proto::MeshInferenceServedPayload {
                    issuer_device_uuid: verified.issuer_device_uuid().to_string(),
                    issuer_endpoint_id: hex(&peer),
                    on_behalf_of_session: verified.on_behalf_of_session().to_string(),
                    pool_id: header.pool_id.clone(),
                    model_variant_id: target.pool.model_variant_id.clone(),
                    streamed: header.stream,
                },
                None,
                None,
                None,
                None,
            ))
            .await
        {
            tracing::warn!(target: "mesh", error = %e, "failed to audit mesh.inference_served; refusing the stream");
            return InferenceOutcome::Refused {
                reason: Self::internal(),
            };
        }

        // Relay: feed the outcome channel from the serve-core stream. The
        // feeder holds the GuardedByteStream — dropping it (receiver gone,
        // send failure) drops the in-flight guard and aborts the backend
        // request (the three-hop cancel's middle hop).
        let (tx, rx) = tokio::sync::mpsc::channel::<Result<Vec<u8>, String>>(16);
        match reply.body {
            ServeBody::Streamed(mut stream) => {
                tokio::spawn(async move {
                    loop {
                        // Notice the relay walking away even while the
                        // backend is silent (the requester vanished — the
                        // serve loop dropped the receiver): returning drops
                        // the GuardedByteStream, releasing the in-flight
                        // guard and aborting the backend request — the last
                        // hop of the three-hop cancel.
                        let item = tokio::select! {
                            _ = tx.closed() => return,
                            item = stream.next() => match item {
                                Some(i) => i,
                                None => return,
                            },
                        };
                        let mapped = match item {
                            Ok(bytes) => Ok(bytes.to_vec()),
                            Err(e) => Err(e.to_string()),
                        };
                        let is_err = mapped.is_err();
                        if tx.send(mapped).await.is_err() || is_err {
                            return;
                        }
                    }
                });
            }
            // Unreachable (`stream: true` above) — but a buffered reply
            // still relays correctly rather than panicking.
            ServeBody::Buffered(bytes) => {
                tokio::spawn(async move {
                    let _ = tx.send(Ok(bytes.to_vec())).await;
                });
            }
        }
        InferenceOutcome::Response {
            status: reply.status,
            headers: reply
                .headers
                .iter()
                .map(|(name, value)| (name.as_str().to_string(), value.as_bytes().to_vec()))
                .collect(),
            body: rx,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::Path;
    use std::sync::RwLock;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use prost::Message as _;
    use proxenos_audit::{AuditQuery, SqliteAuditLog};
    use proxenos_capabilities::{CapabilityEngine, CapabilityEngineImpl};
    use proxenos_credentials::backend::MemoryBackend;
    use proxenos_credentials::{Broker, BrokerImpl, CredentialResolver};
    use proxenos_mesh::coord::{read_frame, write_frame};
    use proxenos_mesh::inference::{InfChunk, InfEnd, InfFrame, InfHeaderKv, inf_frame};
    use proxenos_mesh::{
        KeepaliveConfig, MeshConfig, MeshSupervisor, StaticPeer, VerifierPolicy,
        load_or_create_transport_key,
    };
    use proxenos_mesh_cert::{CapabilityKey, CertPayload, MeshRoot, mint_envelope};
    use proxenos_pools::registry::PoolFilter;
    use proxenos_pools::{
        Acceleration, BackendConfig, BackendInstanceId, BackendKind, BackendManagement,
        BatchBehavior, ConcurrencyProfile, CostVector, FleetView, Modality, ModelFacts, NodeId,
        PagingPolicy, PoolRegistry, ProbedPool, Residency, SovereigntyClass, SqlitePoolRegistry,
        TrustClassIsolation,
    };
    use proxenos_routing::{
        AliasTarget, PolicyPreset, RouteAlias, RouteAliasRegistry, RouterState,
    };
    use proxenos_store::Store;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_util::sync::CancellationToken;

    const PATIENCE: Duration = Duration::from_secs(15);

    fn member_payload(id: [u8; 32], device: &str, capability_pubkey: Vec<u8>) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: now_unix() + 30 * 24 * 3600,
            format_version: 0,
            capability_pubkey,
            transport_key_kind: 0,
            not_before_unix: 0,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        }
    }

    fn snapshot_bytes(root: &MeshRoot, epoch: u64, members: &[CertPayload]) -> Vec<u8> {
        let certs: Vec<_> = members
            .iter()
            .map(|p| root.mint(p.clone()).unwrap())
            .collect();
        root.sign_snapshot(epoch, &certs, &[])
            .expect("sign snapshot")
            .encode_to_vec()
    }

    /// Seed a real session row (the register_backend actor FK) — the
    /// pools registry-test fixture idiom.
    async fn seed_session(pool: &sqlx::SqlitePool) -> proxenos_types::SessionId {
        use time::OffsetDateTime;
        use time::format_description::well_known::Rfc3339;
        let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        let later = (OffsetDateTime::now_utc() + time::Duration::days(1))
            .format(&Rfc3339)
            .unwrap();
        let user_id = uuid::Uuid::new_v4();
        let auth_id = uuid::Uuid::new_v4();
        let session_id = uuid::Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
             VALUES (?, ?, ?, 'active', ?, ?)",
        )
        .bind(user_id.to_string())
        .bind(format!("user-{}", &user_id.to_string()[..8]))
        .bind("Inference Fixture")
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
             VALUES (?, ?, ?, 'inference-fixture', '0.0.0', 'localhost', ?, ?)",
        )
        .bind(session_id.to_string())
        .bind(user_id.to_string())
        .bind(auth_id.to_string())
        .bind(&now)
        .bind(&later)
        .execute(pool)
        .await
        .unwrap();
        proxenos_types::SessionId(session_id)
    }

    /// One inference seat: an endpoint state over real registries + the
    /// mesh supervisor. No kernel — the inference plane's daemon half needs
    /// only the serve-core state (the whole point of the extraction).
    struct InfSeat {
        _store: Store,
        audit: Arc<dyn AuditLog>,
        pools: Arc<SqlitePoolRegistry>,
        endpoint: EndpointState,
        router_state: Arc<RouterState>,
        fleet_view: Arc<FleetView>,
        actor: proxenos_types::SessionId,
        local_id: MeshId,
        client: InferenceClient,
        token: CancellationToken,
        _run: tokio::task::JoinHandle<()>,
        bound: Vec<std::net::SocketAddr>,
        /// What serves the peers' requests, on a seat that serves.
        handler: Option<Arc<KernelInferenceHandler>>,
    }

    async fn inf_seat(
        dir: &Path,
        root: &MeshRoot,
        snapshot: &[u8],
        cap_seed: Option<[u8; 32]>,
        static_peers: Vec<StaticPeer>,
        serve_inference: bool,
    ) -> InfSeat {
        // The store gets its own subdirectory, which nothing has written into:
        // on Windows `Store::open` creates it in owner + SYSTEM custody
        // (gortyn/phase-8 review W44), while a directory that already holds
        // files refuses — and `fleet()` mints `mesh/transport.key` under `dir`
        // before the seat exists, to put its id in the snapshot. The seat's
        // own files are read in custody (Astra review A8-02), so `dir` is
        // taken into it first on Windows.
        crate::custody_dir(dir);
        let store = Store::open(&dir.join("store")).await.unwrap();
        let mesh_dir = dir.join("mesh");
        std::fs::create_dir_all(&mesh_dir).unwrap();
        std::fs::write(dir.join("root-pub.sec1"), root.root_public_sec1()).unwrap();
        std::fs::write(dir.join("snapshot.bin"), snapshot).unwrap();
        let cap_path = mesh_dir.join("capability.key");
        if let Some(seed) = cap_seed {
            std::fs::write(&cap_path, hex(&seed)).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&cap_path, std::fs::Permissions::from_mode(0o600))
                    .unwrap();
            }
            #[cfg(windows)]
            proxenos_ipc::set_owner_only_acl(&cap_path).unwrap();
        }
        let audit: Arc<dyn AuditLog> =
            Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
        let capabilities: Arc<dyn CapabilityEngine> = Arc::new(CapabilityEngineImpl::new(
            store.pool().clone(),
            audit.clone(),
        ));
        let broker: Arc<dyn Broker> = Arc::new(BrokerImpl::new(
            store.pool().clone(),
            Box::new(MemoryBackend::new()),
            capabilities,
            audit.clone(),
        ));
        let resolver = Arc::new(CredentialResolver::new(broker));
        let pools = Arc::new(SqlitePoolRegistry::new(store.pool().clone(), audit.clone()));
        let aliases = Arc::new(proxenos_routing::SqliteRouteAliasRegistry::new(
            store.pool().clone(),
            audit.clone(),
        ));
        let actor = seed_session(store.pool()).await;
        let router_state = Arc::new(RouterState::new());
        let fleet_view = Arc::new(FleetView::new(Duration::from_secs(30)));
        // The PRODUCTION constructor (`proxenos_endpoint::dispatch_clients`) —
        // the rig must not build a client with a policy the daemon does not use.
        let http = proxenos_endpoint::dispatch_clients().unwrap();
        let dialer = Arc::new(SupervisorInferenceDialer::new());
        let endpoint = EndpointState::new(
            pools.clone() as Arc<dyn PoolRegistry>,
            aliases.clone() as Arc<dyn RouteAliasRegistry>,
            router_state.clone(),
            resolver,
            audit.clone(),
            PolicyPreset::PreferLocal,
            http,
            Arc::from(Vec::new()),
            Some(fleet_view.clone()),
        )
        .with_mesh_dialer(dialer.clone() as Arc<dyn MeshInferenceDialer>)
        .with_host_access(proxenos_endpoint::HostAccess::without_key());

        let transport_key_path = mesh_dir.join("transport.key");
        let local_id = load_or_create_transport_key(&transport_key_path)
            .unwrap()
            .endpoint_id();
        let handler = serve_inference
            .then(|| Arc::new(KernelInferenceHandler::new(endpoint.clone(), local_id)));
        let cfg = MeshConfig {
            root_pub_path: dir.join("root-pub.sec1"),
            snapshot_path: dir.join("snapshot.bin"),
            kept_list: None,
            root_sha256: None,
            transport_key_path,
            capability_key_path: cap_path,
            policy: VerifierPolicy::AllowDevSoftware,
            relay_urls: vec![],
            relay_selection: None,
            relay_auth_token: None,
            managed_relay_suffixes: vec![],
            entitlement_refresh: None,
            keepalive: KeepaliveConfig {
                interval: Duration::from_secs(600),
                degraded_misses: 2,
                gone_misses: 4,
            },
            poll_interval: Duration::from_millis(100),
            static_peers,
            coordinators: vec![],
            lan_discovery: false,
            loopback_only: true,
            events: None,
            stoa_handler: None,
            advertise_inference: serve_inference,
            inference_handler: handler.clone().map(|h| h as Arc<dyn InferenceHandler>),
            ssh_handler: None,
            // gortyn/4.1: `None` IS the inertness claim.
            ssh_agent_handler: None,
            keryx_handler: None,
            serve_coordinator: false,
            authorized: None,
        };
        let supervisor = MeshSupervisor::start(cfg).await.unwrap();
        let client = supervisor.inference_client();
        dialer.install(supervisor.inference_client());
        let bound = supervisor.bound_sockets();
        let token = CancellationToken::new();
        let run = tokio::spawn(supervisor.run(token.clone()));
        InfSeat {
            _store: store,
            audit,
            pools,
            endpoint,
            router_state,
            fleet_view,
            actor,
            local_id,
            client,
            token,
            _run: run,
            bound,
            handler,
        }
    }

    impl InfSeat {
        /// Register a keyless backend + one routable pool through the real
        /// write surfaces.
        async fn register_backend(
            &self,
            url: &str,
            model: &str,
            budget: u32,
            sovereignty: SovereigntyClass,
        ) -> BackendInstanceId {
            let cfg = BackendConfig {
                node: NodeId::local(),
                kind: BackendKind::LmStudio,
                paging_policy: PagingPolicy::DemandPaged,
                endpoint_url: url.to_string(),
                memory_ceiling_bytes: None,
                concurrency_budget: budget,
                concurrency_profile: ConcurrencyProfile::ConcurrentOk,
                batch_behavior: BatchBehavior::Neutral,
                sovereignty_default: sovereignty,
                trust_class_isolation: TrustClassIsolation::Shared,
                backend_management: BackendManagement::External,
                credential: None,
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
                        input_usd_per_mtok: 0.0,
                        output_usd_per_mtok: 0.0,
                        free_tier_quota_tok: None,
                    },
                    residency: Residency::Resident,
                    effective_throughput: None,
                })
                .await
                .unwrap();
            backend
        }

        async fn pool_id_of(&self, backend: &BackendInstanceId) -> proxenos_pools::PoolId {
            self.pools
                .list_routable_pools(PoolFilter::default())
                .await
                .unwrap()
                .into_iter()
                .find(|p| p.backend_instance == *backend)
                .unwrap()
                .id
        }

        /// Pull the serving seat's Local rows into OUR fleet view — the 4.2
        /// puller's outcome, synthesized (the pull round-trip is 4.2-proven;
        /// these tests exercise the 4.3 data plane).
        async fn ingest_peer(&self, peer: &InfSeat, device_uuid: &str) {
            let views = peer
                .pools
                .list_backends()
                .await
                .unwrap()
                .into_iter()
                .filter_map(|b| b.cross_node_view())
                .collect();
            let pools = peer
                .pools
                .list_routable_pools(PoolFilter::default())
                .await
                .unwrap();
            self.fleet_view.ingest(
                device_uuid,
                views,
                pools,
                Some(5),
                time::OffsetDateTime::now_utc(),
            );
        }

        async fn denied_reasons(&self) -> Vec<String> {
            let denied = self.denied().await;
            denied.into_iter().map(|row| row.reason).collect()
        }

        async fn denied(&self) -> Vec<audit_proto::MeshInferenceDeniedPayload> {
            self.audit
                .query(AuditQuery {
                    event_kind: Some("mesh.inference_denied".to_string()),
                    ..Default::default()
                })
                .await
                .unwrap()
                .into_iter()
                .map(|e| {
                    audit_proto::MeshInferenceDeniedPayload::decode(e.payload.as_slice()).unwrap()
                })
                .collect()
        }
    }

    /// A raw-TCP backend: reads the full request, waits `delay`, then
    /// serves `body` as a `text/event-stream` (`connection: close`,
    /// body-until-EOF) and closes cleanly. Records each received request's
    /// bytes.
    async fn spawn_sse_backend(
        delay: Duration,
        body: &'static [u8],
    ) -> (String, Arc<Mutex<Vec<Vec<u8>>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let received = Arc::new(Mutex::new(Vec::new()));
        let r = received.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let r = r.clone();
                tokio::spawn(async move {
                    let req = read_full_request(&mut sock).await;
                    r.lock().unwrap().push(req);
                    tokio::time::sleep(delay).await;
                    let _ = sock
                        .write_all(
                            b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
                              connection: close\r\n\r\n",
                        )
                        .await;
                    let _ = sock.write_all(body).await;
                    let _ = sock.flush().await;
                    // Clean close: body-until-EOF completes the stream.
                });
            }
        });
        (format!("http://{addr}/v1"), received)
    }

    /// A raw-TCP backend that serves an SSE head + one event, then HOLDS
    /// the socket until the peer half-closes (sets the flag) — the
    /// disconnect/sweep arms' witness.
    async fn spawn_hold_open_backend() -> (String, Arc<AtomicBool>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let observed = Arc::new(AtomicBool::new(false));
        let o = observed.clone();
        tokio::spawn(async move {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let _ = read_full_request(&mut sock).await;
            let _ = sock
                .write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
                      connection: close\r\n\r\ndata: first\n\n",
                )
                .await;
            let _ = sock.flush().await;
            let mut buf = [0u8; 1024];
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
        (format!("http://{addr}/v1"), observed)
    }

    /// Read one full HTTP/1.1 request (headers + content-length body).
    async fn read_full_request(sock: &mut tokio::net::TcpStream) -> Vec<u8> {
        let mut buf = Vec::with_capacity(4096);
        let mut tmp = [0u8; 4096];
        loop {
            match sock.read(&mut tmp).await {
                Ok(0) | Err(_) => return buf,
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
                    Ok(0) | Err(_) => return buf,
                    Ok(n) => buf.extend_from_slice(&tmp[..n]),
                }
            }
            return buf;
        }
    }

    fn mesh_grant(model: &str) -> Vec<u8> {
        encode_delegated_grant(&CapabilityGrant::MeshInference {
            model_patterns: vec![model.to_string()],
        })
        .unwrap()
    }

    fn remote_request(
        pool_id: &str,
        model: &str,
        grant: Vec<u8>,
        stream: bool,
    ) -> RemoteInferenceRequest {
        let body = serde_json::json!({
            "model": model,
            "stream": stream,
            "messages": [{"role": "user", "content": "hi"}],
        });
        RemoteInferenceRequest {
            peer_device_uuid: "00000000-0000-4000-8000-0000000000db".to_string(),
            grant_payload: grant,
            on_behalf_of: uuid::Uuid::nil().to_string(),
            pool_id: pool_id.to_string(),
            flavor: "openai_compatible".to_string(),
            stream,
            headers: vec![],
            body: serde_json::to_vec(&body).unwrap(),
        }
    }

    /// How long the release assertion below waits for both seats to drop
    /// their inference connections. Held under the serving seat's idle
    /// linger (const-asserted), so the serving seat's backstop close cannot
    /// pass the assertion for a requester that never closed its own.
    const CONN_RELEASE_WINDOW: Duration = Duration::from_secs(5);
    const _: () = assert!(
        CONN_RELEASE_WINDOW.as_secs() < proxenos_mesh::inference::IDLE_CONNECTION_LINGER.as_secs()
    );

    /// Every request's mesh connection is request-scoped: once no request
    /// is in flight, BOTH seats' registries must drop back to zero
    /// inference connections — the dialing seat's (`we_dialed`) and the
    /// serving seat's (`they_dialed`). Call it BEFORE the teardown cancel,
    /// which closes every connection and would hide a leftover.
    async fn assert_inference_conns_released(f: &Fleet) {
        let started = std::time::Instant::now();
        loop {
            let a = f.a.client.registered_connections().await.unwrap();
            let b = f.b.client.registered_connections().await.unwrap();
            if a == 0 && b == 0 {
                return;
            }
            assert!(
                started.elapsed() < CONN_RELEASE_WINDOW,
                "inference connections left open: dialing seat {a}, serving seat {b}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn drain(mut body: tokio::sync::mpsc::Receiver<Result<Vec<u8>, String>>) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some(item) = body.recv().await {
            out.extend_from_slice(&item.expect("clean stream"));
        }
        out
    }

    /// Two-seat bring-up: B serves fleet inference (one SSE backend +
    /// registered pool), A holds the dialer + fleet view. Shared by every
    /// arm below.
    struct Fleet {
        a: InfSeat,
        b: InfSeat,
        _dirs: (tempfile::TempDir, tempfile::TempDir),
        root: MeshRoot,
        a_seed: [u8; 32],
        snap1: Vec<u8>,
    }

    async fn fleet() -> Fleet {
        let root = MeshRoot::generate();
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        let id_a = load_or_create_transport_key(&dir_a.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let id_b = load_or_create_transport_key(&dir_b.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let a_seed = [1u8; 32];
        let b_seed = [2u8; 32];
        let members = vec![
            member_payload(
                id_a,
                "00000000-0000-4000-8000-0000000000da",
                CapabilityKey::from_seed(&a_seed).public_bytes().to_vec(),
            ),
            member_payload(
                id_b,
                "00000000-0000-4000-8000-0000000000db",
                CapabilityKey::from_seed(&b_seed).public_bytes().to_vec(),
            ),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members);
        let b = inf_seat(dir_b.path(), &root, &snap1, Some(b_seed), vec![], true).await;
        let a = inf_seat(
            dir_a.path(),
            &root,
            &snap1,
            Some(a_seed),
            vec![StaticPeer {
                id: id_b,
                relay_url: None,
                hints: b.bound.clone(),
            }],
            false,
        )
        .await;
        Fleet {
            a,
            b,
            _dirs: (dir_a, dir_b),
            root,
            a_seed,
            snap1,
        }
    }

    /// The streamed end-to-end: a client of A's endpoint reaches B's
    /// backend through the mesh hop — SSE bytes byte-identical, the ONE
    /// rewrite on the serving seat, FleetPeer attribution on B's chain,
    /// both counters balanced.
    #[tokio::test]
    async fn streamed_e2e_is_byte_identical_with_one_rewrite() {
        const SSE: &[u8] = b"data: {\"choice\":1}\n\ndata: {\"choice\":2}\n\ndata: [DONE]\n\n";
        let f = fleet().await;
        let (url, received) = spawn_sse_backend(Duration::ZERO, SSE).await;
        let backend =
            f.b.register_backend(&url, "b-model", 4, SovereigntyClass::Local)
                .await;
        f.a.ingest_peer(&f.b, "00000000-0000-4000-8000-0000000000db")
            .await;
        // The client names an alias A resolves to the remote model — the
        // body crosses VERBATIM carrying the alias; the ONE rewrite (to
        // "b-model") happens on B.
        f.a.endpoint
            .alias_registry
            .set_alias(
                RouteAlias {
                    name: "fleet-alias".to_string(),
                    target: AliasTarget::Model("b-model".to_string()),
                    policy: None,
                    allow_hosted: false,
                },
                f.a.actor,
            )
            .await
            .unwrap();

        // Serve A's endpoint over loopback HTTP and drive it as a client.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        tokio::spawn(proxenos_endpoint::serve_connections(
            listener,
            proxenos_endpoint::Attribution::HostLoopback,
            f.a.endpoint.clone(),
            shutdown.clone(),
        ));
        let resp = reqwest::Client::new()
            .post(format!("http://{addr}/v1/chat/completions"))
            .json(&serde_json::json!({
                "model": "fleet-alias",
                "stream": true,
                "messages": [{"role": "user", "content": "hi"}],
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        let body = resp.bytes().await.unwrap();
        assert_eq!(
            &body[..],
            SSE,
            "SSE bytes byte-identical through the mesh hop"
        );

        // The serving-seat rewrite: B's backend received model = "b-model"
        // (the requester forwarded "fleet-alias" verbatim — one rewrite
        // total, on B).
        let reqs = received.lock().unwrap().clone();
        assert_eq!(reqs.len(), 1);
        let backend_req = String::from_utf8_lossy(&reqs[0]).into_owned();
        assert!(
            backend_req.contains("\"model\":\"b-model\""),
            "the ONE rewrite happens on the serving seat: {backend_req}"
        );
        assert!(
            !backend_req.contains("fleet-alias"),
            "the alias never reaches the backend"
        );

        // B's chain: mesh.inference_served, all-None actors, FleetPeer in
        // the payload, the nil sentinel.
        let served: Vec<_> =
            f.b.audit
                .query(AuditQuery {
                    event_kind: Some("mesh.inference_served".to_string()),
                    ..Default::default()
                })
                .await
                .unwrap();
        assert_eq!(served.len(), 1);
        let e = &served[0];
        assert!(e.actor_user.is_none() && e.actor_session.is_none());
        let payload =
            audit_proto::MeshInferenceServedPayload::decode(e.payload.as_slice()).unwrap();
        assert_eq!(
            payload.issuer_device_uuid,
            "00000000-0000-4000-8000-0000000000da"
        );
        assert_eq!(payload.issuer_endpoint_id, hex(&f.a.local_id));
        assert_eq!(
            payload.on_behalf_of_session,
            uuid::Uuid::nil().to_string(),
            "the daemon-initiated sentinel"
        );
        assert_eq!(payload.model_variant_id, "b-model");
        assert!(payload.streamed);

        // Counters balanced on both seats.
        for _ in 0..100 {
            if f.b.router_state.in_flight(&backend) == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(f.b.router_state.in_flight(&backend), 0);
        assert_inference_conns_released(&f).await;

        shutdown.cancel();
        f.a.token.cancel();
        f.b.token.cancel();
    }

    /// Every refusal arm produces the named `mesh.inference_denied` on B's
    /// chain; `budget == 0` never fast-rejects.
    #[tokio::test]
    async fn refusal_arms_and_the_unbounded_budget() {
        let f = fleet().await;
        let (url, _received) = spawn_sse_backend(Duration::ZERO, b"data: ok\n\n").await;
        // The saturation target: budget 1.
        let sat_backend =
            f.b.register_backend(&url, "sat-model", 1, SovereigntyClass::Local)
                .await;
        let sat_pool = f.b.pool_id_of(&sat_backend).await;
        // The hosted target (never served cross-node).
        let hosted_backend =
            f.b.register_backend(
                "http://127.0.0.1:2/v1",
                "hosted-model",
                4,
                SovereigntyClass::HostedTrusted,
            )
            .await;
        let hosted_pool = f.b.pool_id_of(&hosted_backend).await;
        // The dead target (probed unreachable AFTER discovery).
        let dead_backend =
            f.b.register_backend(
                "http://127.0.0.1:3/v1",
                "dead-model",
                4,
                SovereigntyClass::Local,
            )
            .await;
        let dead_pool = f.b.pool_id_of(&dead_backend).await;
        f.b.pools
            .record_backend_probe(&dead_backend, false, None, None)
            .await
            .unwrap();
        // The unbounded target: budget 0.
        let free_backend =
            f.b.register_backend(&format!("{url}x"), "free-model", 0, SovereigntyClass::Local)
                .await;
        let free_pool = f.b.pool_id_of(&free_backend).await;

        // insufficient_grant: a PoolManage wrap presented to the inference
        // gate (the clause-5a kind check — no pool knowledge leaks).
        let poolmanage = encode_delegated_grant(&CapabilityGrant::PoolManage).unwrap();
        let got =
            f.a.client
                .serve_remote(remote_request(
                    &sat_pool.0.to_string(),
                    "sat-model",
                    poolmanage,
                    false,
                ))
                .await;
        assert!(
            matches!(&got, Err(MeshCallError::Refused(r)) if r == "insufficient_grant"),
            "PoolManage wrap must refuse the inference gate: {got:?}"
        );

        // A pattern that does NOT admit the target model: insufficient too
        // (clause 5b, post-resolve).
        let wrong_pattern = mesh_grant("some-other-model");
        let got =
            f.a.client
                .serve_remote(remote_request(
                    &sat_pool.0.to_string(),
                    "sat-model",
                    wrong_pattern,
                    false,
                ))
                .await;
        assert!(matches!(&got, Err(MeshCallError::Refused(r)) if r == "insufficient_grant"));

        // unknown_pool.
        let got =
            f.a.client
                .serve_remote(remote_request(
                    &uuid::Uuid::new_v4().to_string(),
                    "sat-model",
                    mesh_grant("sat-model"),
                    false,
                ))
                .await;
        assert!(matches!(&got, Err(MeshCallError::Refused(r)) if r == "unknown_pool"));

        // not_routable.
        let got =
            f.a.client
                .serve_remote(remote_request(
                    &dead_pool.0.to_string(),
                    "dead-model",
                    mesh_grant("dead-model"),
                    false,
                ))
                .await;
        assert!(matches!(&got, Err(MeshCallError::Refused(r)) if r == "not_routable"));

        // hosted_excluded.
        let got =
            f.a.client
                .serve_remote(remote_request(
                    &hosted_pool.0.to_string(),
                    "hosted-model",
                    mesh_grant("hosted-model"),
                    false,
                ))
                .await;
        assert!(matches!(&got, Err(MeshCallError::Refused(r)) if r == "hosted_excluded"));

        // saturated: budget 1 + one parked flight on the SERVING seat.
        f.b.router_state.set_in_flight(sat_backend, 1);
        let got =
            f.a.client
                .serve_remote(remote_request(
                    &sat_pool.0.to_string(),
                    "sat-model",
                    mesh_grant("sat-model"),
                    false,
                ))
                .await;
        assert!(matches!(&got, Err(MeshCallError::Refused(r)) if r == "saturated"));
        f.b.router_state.set_in_flight(sat_backend, 0);

        // budget == 0 NEVER fast-rejects: a preposterous in-flight count
        // still serves through.
        f.b.router_state.set_in_flight(free_backend, 1000);
        let reply = tokio::time::timeout(
            PATIENCE,
            f.a.client.serve_remote(remote_request(
                &free_pool.0.to_string(),
                "free-model",
                mesh_grant("free-model"),
                false,
            )),
        )
        .await
        .expect("serve timed out")
        .expect("budget 0 must serve");
        assert_eq!(reply.status, 200);
        let body = drain(reply.body).await;
        assert_eq!(&body[..], b"data: ok\n\n");

        // Every refusal audited per-event with its named reason; the served
        // stream did NOT add a denied record.
        let reasons = f.b.denied_reasons().await;
        assert_eq!(
            reasons,
            vec![
                "insufficient_grant",
                "insufficient_grant",
                "unknown_pool",
                "not_routable",
                "hosted_excluded",
                "saturated",
            ]
        );
        // Six refusals and one served stream: seven dialed connections,
        // every one closed — a refusal is a request's end too.
        assert_inference_conns_released(&f).await;

        f.a.token.cancel();
        f.b.token.cancel();
    }

    /// A member's bodies are read one at a time, and another member's do not wait
    /// for them.
    #[tokio::test]
    async fn a_member_s_requests_are_read_through_its_one_gate() {
        let f = fleet().await;
        let (url, received) = spawn_sse_backend(Duration::ZERO, b"data: ok\n\n").await;
        let backend =
            f.b.register_backend(&url, "b-model", 4, SovereigntyClass::Local)
                .await;
        let pool = f.b.pool_id_of(&backend).await.0.to_string();
        let ask = || {
            let grant = mesh_grant("b-model");
            f.a.client
                .serve_remote(remote_request(&pool, "b-model", grant, false))
        };
        let gates = &f.b.handler.as_ref().unwrap().gates;

        let _another = gates.of([9; 32]).hold().await;
        let reply = tokio::time::timeout(PATIENCE, ask()).await;
        let reply = reply.expect("another member's body holds this one up");
        drain(reply.unwrap().body).await;
        assert_eq!(received.lock().unwrap().len(), 1);

        let held = gates.of(f.a.local_id).hold().await;
        let mut waiting = std::pin::pin!(ask());
        let early = tokio::time::timeout(Duration::from_secs(1), &mut waiting).await;
        assert!(early.is_err(), "served while the member's gate was held");
        assert_eq!(received.lock().unwrap().len(), 1);

        drop(held);
        let reply = tokio::time::timeout(PATIENCE, waiting).await;
        drain(reply.expect("the gate is free").unwrap().body).await;
        assert_eq!(received.lock().unwrap().len(), 2);

        f.a.token.cancel();
        f.b.token.cancel();
    }

    /// A's own transport, for requests that the test writes frame by frame.
    struct RawTransport(Arc<proxenos_ipc::IrohTransport>);

    impl Fleet {
        async fn raw_transport(&self) -> RawTransport {
            let key = load_or_create_transport_key(&self._dirs.0.path().join("mesh/transport.key"))
                .unwrap();
            let set = proxenos_mesh::AuthorizedSet::from_snapshot(
                &proxenos_mesh_cert::SignedSnapshot::decode(self.snap1.as_slice()).unwrap(),
                &self.root.root_public_sec1(),
                now_unix(),
                VerifierPolicy::AllowDevSoftware,
            )
            .unwrap();
            let alpns = vec![proxenos_mesh::INFERENCE_ALPN.to_vec()];
            let set = Arc::new(RwLock::new(set));
            let bound = proxenos_mesh::endpoint::bind_endpoint_local(&key, alpns, set).await;
            RawTransport(Arc::new(bound.unwrap().0))
        }

        /// An envelope of A's for B, over `grant`.
        fn envelope(&self, grant: Vec<u8>) -> proxenos_mesh_cert::CapabilityEnvelope {
            let now = now_unix();
            mint_envelope(
                &CapabilityKey::from_seed(&self.a_seed),
                proxenos_mesh_cert::CapabilityEnvelopePayload {
                    format_version: 0,
                    grant_payload: grant,
                    issuer_device_uuid: "00000000-0000-4000-8000-0000000000da".to_string(),
                    audience_device_uuid: "00000000-0000-4000-8000-0000000000db".to_string(),
                    issued_at_unix: now,
                    expires_at_unix: now + 300,
                    on_behalf_of_session: uuid::Uuid::nil().to_string(),
                },
            )
            .unwrap()
        }

        /// How many rows of `kind` B's chain has.
        async fn rows_at_b(&self, kind: &str) -> usize {
            let query = AuditQuery {
                event_kind: Some(kind.to_string()),
                ..Default::default()
            };
            self.b.audit.query(query).await.unwrap().len()
        }
    }

    impl RawTransport {
        async fn dial_b(&self, f: &Fleet) -> Arc<dyn proxenos_ipc::MeshConn> {
            let dial =
                self.0
                    .dial_for_test(f.b.local_id, &f.b.bound, proxenos_mesh::INFERENCE_ALPN);
            let dialed = tokio::time::timeout(PATIENCE, dial).await;
            dialed
                .expect("dial timed out")
                .expect("member A must be admitted")
        }
    }

    fn raw_header(
        envelope: Option<proxenos_mesh_cert::CapabilityEnvelope>,
        pool: &str,
    ) -> InfFrame {
        InfFrame {
            body: Some(inf_frame::Body::Header(
                proxenos_mesh::inference::InfHeader {
                    envelope,
                    pool_id: pool.to_string(),
                    flavor: "openai_compatible".to_string(),
                    stream: false,
                    headers: vec![],
                },
            )),
        }
    }

    /// What B says to a request, heartbeats left out.
    async fn said(stream: &mut Box<dyn proxenos_ipc::MeshStream>) -> inf_frame::Body {
        loop {
            let frame: InfFrame = tokio::time::timeout(PATIENCE, read_frame(stream))
                .await
                .expect("B says nothing")
                .unwrap();
            match frame.body.unwrap() {
                inf_frame::Body::Progress(_) => {}
                said => return said,
            }
        }
    }

    /// Everything that B can refuse from the header, it refuses from the header: no
    /// byte of a body is sent here. Each refusal leaves one row, and so does a request
    /// that is served, which the gate judges twice.
    #[tokio::test]
    async fn one_request_leaves_one_row() {
        let f = fleet().await;
        let (url, _received) = spawn_sse_backend(Duration::ZERO, b"data: ok\n\n").await;
        let backend =
            f.b.register_backend(&url, "b-model", 1, SovereigntyClass::Local)
                .await;
        let pool = f.b.pool_id_of(&backend).await.0.to_string();
        let transport = f.raw_transport().await;
        let conn = transport.dial_b(&f).await;
        let wrong_kind = encode_delegated_grant(&CapabilityGrant::PoolManage).unwrap();
        let good = || Some(f.envelope(mesh_grant("b-model")));
        let nowhere = uuid::Uuid::new_v4().to_string();

        for (envelope, pool, busy, reason) in [
            (None, &pool, 0, "malformed"),
            (Some(f.envelope(wrong_kind)), &pool, 0, "insufficient_grant"),
            (good(), &nowhere, 0, "unknown_pool"),
            (
                Some(f.envelope(mesh_grant("another"))),
                &pool,
                0,
                "insufficient_grant",
            ),
            (good(), &pool, 1, "saturated"),
        ] {
            let before = f.rows_at_b("mesh.inference_denied").await;
            f.b.router_state.set_in_flight(backend, busy);
            let mut stream = conn.open_stream().await.unwrap();
            write_frame(&mut stream, &raw_header(envelope, pool))
                .await
                .unwrap();
            let said = said(&mut stream).await;
            assert!(
                matches!(&said, inf_frame::Body::Refused(r) if r.reason == reason),
                "{reason}: {said:?}"
            );
            assert_eq!(f.rows_at_b("mesh.inference_denied").await, before + 1);
        }
        // As many headers as a request may have, then one more, then more names than a
        // `HeaderMap` can hold. The budget is spent, so the first is refused later.
        for (count, reason) in [
            (1024, "saturated"),
            (1025, "malformed"),
            (30_000, "malformed"),
        ] {
            let before = f.rows_at_b("mesh.inference_denied").await;
            let mut asked = raw_header(good(), &pool);
            let Some(inf_frame::Body::Header(header)) = &mut asked.body else {
                unreachable!()
            };
            header.headers = (0..count)
                .map(|n| InfHeaderKv {
                    name: format!("{n:x}"),
                    value: vec![],
                })
                .collect();
            let mut stream = conn.open_stream().await.unwrap();
            write_frame(&mut stream, &asked).await.unwrap();
            let said = said(&mut stream).await;
            assert!(
                matches!(&said, inf_frame::Body::Refused(r) if r.reason == reason),
                "{count}: {said:?}"
            );
            assert_eq!(f.rows_at_b("mesh.inference_denied").await, before + 1);
        }
        f.b.router_state.set_in_flight(backend, 0);

        let denied = f.rows_at_b("mesh.inference_denied").await;
        let grant = mesh_grant("b-model");
        let ask =
            f.a.client
                .serve_remote(remote_request(&pool, "b-model", grant, false));
        let reply = tokio::time::timeout(PATIENCE, ask).await.unwrap().unwrap();
        drain(reply.body).await;
        assert_eq!(f.rows_at_b("mesh.inference_denied").await, denied);
        assert_eq!(f.rows_at_b("mesh.inference_served").await, 1);

        f.a.token.cancel();
        f.b.token.cancel();
    }

    /// A body may take long, and authority is never cached: a request whose issuer
    /// loses its key on the way is refused when the body is there.
    #[tokio::test]
    async fn a_grant_withdrawn_while_the_body_comes_is_refused() {
        let f = fleet().await;
        let (url, received) = spawn_sse_backend(Duration::ZERO, b"data: ok\n\n").await;
        let backend =
            f.b.register_backend(&url, "b-model", 4, SovereigntyClass::Local)
                .await;
        let pool = f.b.pool_id_of(&backend).await.0.to_string();
        let transport = f.raw_transport().await;
        let conn = transport.dial_b(&f).await;
        let good = || raw_header(Some(f.envelope(mesh_grant("b-model"))), &pool);

        let mut stream = conn.open_stream().await.unwrap();
        write_frame(&mut stream, &good()).await.unwrap();
        // More than a stream takes unread: once it is written, B reads the body, so it
        // has admitted the header.
        for _ in 0..8 {
            let data = vec![b' '; 1024 * 1024];
            let chunk = InfFrame {
                body: Some(inf_frame::Body::Chunk(InfChunk { data })),
            };
            let written = tokio::time::timeout(PATIENCE, write_frame(&mut stream, &chunk)).await;
            written.expect("B does not read the body").unwrap();
        }
        assert_eq!(f.rows_at_b("mesh.inference_denied").await, 0);

        // Epoch 2 gives A another key. Its connections stay, its envelopes do not hold.
        let member = |id, device: &str, seed: [u8; 32]| {
            let key = CapabilityKey::from_seed(&seed).public_bytes().to_vec();
            member_payload(id, device, key)
        };
        let members = [
            member(
                f.a.local_id,
                "00000000-0000-4000-8000-0000000000da",
                [3; 32],
            ),
            member(
                f.b.local_id,
                "00000000-0000-4000-8000-0000000000db",
                [2; 32],
            ),
        ];
        let next = snapshot_bytes(&f.root, 2, &members);
        std::fs::write(f._dirs.1.path().join("snapshot.bin"), next).unwrap();
        // B has it as soon as it refuses such a header.
        let asked_since = std::time::Instant::now();
        loop {
            let conn = transport.dial_b(&f).await;
            let mut probe = conn.open_stream().await.unwrap();
            write_frame(&mut probe, &good()).await.unwrap();
            let end = InfFrame {
                body: Some(inf_frame::Body::End(InfEnd {})),
            };
            write_frame(&mut probe, &end).await.unwrap();
            match said(&mut probe).await {
                inf_frame::Body::Refused(r) if r.reason == "bad_signature" => break,
                _ => assert!(asked_since.elapsed() < PATIENCE, "epoch 2 is not installed"),
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        // The body is one that B would serve.
        let data = br#"{"model":"b-model"}"#.to_vec();
        for body in [
            inf_frame::Body::Chunk(InfChunk { data }),
            inf_frame::Body::End(InfEnd {}),
        ] {
            let frame = InfFrame { body: Some(body) };
            write_frame(&mut stream, &frame).await.unwrap();
        }
        let said = said(&mut stream).await;
        assert!(
            matches!(&said, inf_frame::Body::Refused(r) if r.reason == "bad_signature"),
            "{said:?}"
        );
        assert!(received.lock().unwrap().is_empty());

        f.a.token.cancel();
        f.b.token.cancel();
    }

    /// A body keeps its place among its member's until the backend begins to answer,
    /// and a refusal that the mesh makes itself leaves its row.
    #[tokio::test]
    async fn a_body_keeps_its_place_until_the_backend_answers() {
        let f = fleet().await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let backend =
            f.b.register_backend(&url, "b-model", 1, SovereigntyClass::Local)
                .await;
        let pool = f.b.pool_id_of(&backend).await.0.to_string();
        let envelope = Some(f.envelope(mesh_grant("b-model")));
        let Some(inf_frame::Body::Header(header)) = raw_header(envelope, &pool).body else {
            unreachable!()
        };
        let set = proxenos_mesh::AuthorizedSet::from_snapshot(
            &proxenos_mesh_cert::SignedSnapshot::decode(f.snap1.as_slice()).unwrap(),
            &f.root.root_public_sec1(),
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let handler = f.b.handler.as_ref().unwrap();

        // Nothing is verified on this way, so a claim that is no device uuid stays out.
        let mut no_uuid = header.clone();
        let envelope = no_uuid.envelope.as_mut().unwrap();
        let mut claim =
            proxenos_mesh_cert::CapabilityEnvelopePayload::decode(envelope.payload.as_slice())
                .unwrap();
        let a_uuid = std::mem::replace(&mut claim.issuer_device_uuid, "x".repeat(100_000));
        envelope.payload = claim.encode_to_vec();
        for header in [&header, &no_uuid] {
            handler.refused(f.a.local_id, header, "saturated").await;
        }
        let denied = f.b.denied().await;
        let rows: Vec<_> = denied
            .iter()
            .map(|row| (row.reason.as_str(), row.issuer_device_uuid.as_str()))
            .collect();
        assert_eq!(rows, [("saturated", a_uuid.as_str()), ("saturated", "")]);

        let place = Arc::new(());
        let held = Arc::downgrade(&place);
        let bytes = br#"{"model":"b-model"}"#.to_vec();
        let body = RequestBody { bytes, place };
        let serve = handler.serve(f.a.local_id, set, header, body);
        let answer = async {
            let (mut sock, _) = listener.accept().await.unwrap();
            read_full_request(&mut sock).await;
            // The backend has it all, and may take long.
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(held.strong_count() > 0);
            let head = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n";
            sock.write_all(head).await.unwrap();
            sock
        };
        let (outcome, _sock) = tokio::join!(serve, answer);
        assert!(matches!(
            outcome,
            InferenceOutcome::Response { status: 200, .. }
        ));
        // reqwest lets go of the text on a task of its own.
        for _ in 0..250 {
            if held.strong_count() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(held.strong_count(), 0);

        f.a.token.cancel();
        f.b.token.cancel();
    }

    /// The envelope arms, presented raw (expired / audience mismatch) — the
    /// gate refuses at clauses 1–4 and audits the envelope reason.
    #[tokio::test]
    async fn envelope_arms_refuse_at_the_gate() {
        let f = fleet().await;
        let (url, _received) = spawn_sse_backend(Duration::ZERO, b"data: ok\n\n").await;
        f.b.register_backend(&url, "b-model", 4, SovereigntyClass::Local)
            .await;

        // A raw presenter on A's OWN transport key (A is a member; the
        // admission gate admits it) — frames written by hand so the
        // envelope window is ours to forge.
        let transport = f.raw_transport().await;
        let conn = transport.dial_b(&f).await;

        let a_key = CapabilityKey::from_seed(&f.a_seed);
        let now = now_unix();
        let issued_by = |issuer: &str, grant_payload, issued: u64, expires: u64, audience: &str| {
            mint_envelope(
                &a_key,
                proxenos_mesh_cert::CapabilityEnvelopePayload {
                    format_version: 0,
                    grant_payload,
                    issuer_device_uuid: issuer.to_string(),
                    audience_device_uuid: audience.to_string(),
                    issued_at_unix: issued,
                    expires_at_unix: expires,
                    on_behalf_of_session: uuid::Uuid::nil().to_string(),
                },
            )
            .unwrap()
        };
        let a_uuid = "00000000-0000-4000-8000-0000000000da";
        let mint_with = |grant, issued, expires, audience: &str| {
            issued_by(a_uuid, grant, issued, expires, audience)
        };
        let mint = |issued, expires, audience: &str| {
            mint_with(mesh_grant("b-model"), issued, expires, audience)
        };
        let present = |envelope| {
            let conn = conn.clone();
            async move {
                let mut stream = conn.open_stream().await.unwrap();
                let head = InfFrame {
                    body: Some(inf_frame::Body::Header(
                        proxenos_mesh::inference::InfHeader {
                            envelope: Some(envelope),
                            pool_id: uuid::Uuid::new_v4().to_string(),
                            flavor: "openai_compatible".to_string(),
                            stream: false,
                            headers: vec![InfHeaderKv {
                                name: "x".to_string(),
                                value: b"y".to_vec(),
                            }],
                        },
                    )),
                };
                write_frame(&mut stream, &head).await.unwrap();
                write_frame(
                    &mut stream,
                    &InfFrame {
                        body: Some(inf_frame::Body::Chunk(InfChunk {
                            data: b"{}".to_vec(),
                        })),
                    },
                )
                .await
                .unwrap();
                write_frame(
                    &mut stream,
                    &InfFrame {
                        body: Some(inf_frame::Body::End(InfEnd {})),
                    },
                )
                .await
                .unwrap();
                loop {
                    let frame: InfFrame = tokio::time::timeout(PATIENCE, read_frame(&mut stream))
                        .await
                        .expect("refusal timed out")
                        .unwrap();
                    match frame.body {
                        Some(inf_frame::Body::Progress(_)) => continue,
                        Some(inf_frame::Body::Refused(r)) => return r.reason,
                        other => panic!("expected a refusal, got {other:?}"),
                    }
                }
            }
        };

        // expired: a window entirely in the past.
        let reason = present(mint(
            now - 7200,
            now - 3600,
            "00000000-0000-4000-8000-0000000000db",
        ))
        .await;
        assert_eq!(reason, "expired");
        // audience mismatch: minted for dev-a, presented to B.
        let reason = present(mint(
            now - 60,
            now + 3600,
            "00000000-0000-4000-8000-0000000000da",
        ))
        .await;
        assert_eq!(reason, "audience_mismatch");
        // a seat's proof on proxenos/keryx/1 opens no model.
        let reason = present(mint_with(
            encode_delegated_grant(&CapabilityGrant::Keryx).unwrap(),
            now - 60,
            now + 3600,
            "00000000-0000-4000-8000-0000000000db",
        ))
        .await;
        assert_eq!(reason, "insufficient_grant");
        // an issuer that is no device uuid: its row does not hold the text.
        let reason = present(issued_by(
            &"x".repeat(100_000),
            mesh_grant("b-model"),
            now - 60,
            now + 3600,
            "00000000-0000-4000-8000-0000000000db",
        ))
        .await;
        assert_eq!(reason, "unknown_issuer");

        let denied = f.b.denied().await;
        let rows: Vec<_> = denied
            .iter()
            .map(|row| (row.reason.as_str(), row.issuer_device_uuid.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("expired", a_uuid),
                ("audience_mismatch", a_uuid),
                ("insufficient_grant", a_uuid),
                ("unknown_issuer", ""),
            ]
        );

        f.a.token.cancel();
        f.b.token.cancel();
    }

    /// Three-hop client-disconnect propagation: the requester's client
    /// drops mid-stream → the mesh stream resets → the serving seat aborts
    /// its backend request; both in-flight counters drain.
    #[tokio::test]
    async fn client_disconnect_propagates_three_hops() {
        let f = fleet().await;
        let (url, observed_close) = spawn_hold_open_backend().await;
        let backend =
            f.b.register_backend(&url, "b-model", 4, SovereigntyClass::Local)
                .await;
        f.a.ingest_peer(&f.b, "00000000-0000-4000-8000-0000000000db")
            .await;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        tokio::spawn(proxenos_endpoint::serve_connections(
            listener,
            proxenos_endpoint::Attribution::HostLoopback,
            f.a.endpoint.clone(),
            shutdown.clone(),
        ));
        let resp = reqwest::Client::new()
            .post(format!("http://{addr}/v1/chat/completions"))
            .json(&serde_json::json!({
                "model": "b-model",
                "stream": true,
                "messages": [{"role": "user", "content": "hi"}],
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        // Read the first chunk, then walk away (hop 1: axum drops the
        // response body).
        let mut stream = resp.bytes_stream();
        use futures_util::StreamExt as _;
        let first = stream.next().await.unwrap().unwrap();
        assert!(!first.is_empty());
        drop(stream);

        // Hop 2 (frame reset) + hop 3 (upstream abort): the backend
        // observes the close; both counters drain.
        for _ in 0..250 {
            if observed_close.load(Ordering::SeqCst)
                && f.b.router_state.in_flight(&backend) == 0
                && f.a.router_state.in_flight(&backend) == 0
            {
                // The walked-away request's connection is closed too, not
                // just its stream.
                assert_inference_conns_released(&f).await;
                shutdown.cancel();
                f.a.token.cancel();
                f.b.token.cancel();
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!(
            "cancel did not propagate: backend_closed={} b_inflight={} a_inflight={}",
            observed_close.load(Ordering::SeqCst),
            f.b.router_state.in_flight(&backend),
            f.a.router_state.in_flight(&backend),
        );
    }

    /// The sweep kills an in-flight generation on epoch advance: the
    /// serving seat installs a snapshot omitting the requester and the
    /// registered inference connection dies mid-stream — truncation on the
    /// requester, redial refused at admission.
    #[tokio::test]
    async fn sweep_kills_inflight_and_refuses_redial() {
        let f = fleet().await;
        let (url, _observed) = spawn_hold_open_backend().await;
        let backend =
            f.b.register_backend(&url, "b-model", 4, SovereigntyClass::Local)
                .await;
        let pool = f.b.pool_id_of(&backend).await;

        let reply = tokio::time::timeout(
            PATIENCE,
            f.a.client.serve_remote(remote_request(
                &pool.0.to_string(),
                "b-model",
                mesh_grant("b-model"),
                true,
            )),
        )
        .await
        .expect("serve timed out")
        .expect("the stream must begin");
        assert_eq!(reply.status, 200);
        let mut body = reply.body;
        let first = body.recv().await.expect("first chunk");
        assert!(first.is_ok());

        // Epoch 2 omits dev-a; B's poll installs it and the sweep tears the
        // registered inference connection down MID-STREAM.
        let id_b = f.b.local_id;
        let b_members = vec![member_payload(
            id_b,
            "00000000-0000-4000-8000-0000000000db",
            CapabilityKey::from_seed(&[2u8; 32]).public_bytes().to_vec(),
        )];
        let snap2 = snapshot_bytes(&f.root, 2, &b_members);
        std::fs::write(f._dirs.1.path().join("snapshot.bin"), &snap2).unwrap();

        // Truncation surfaces: an Err item (never a clean InfEnd).
        let mut truncated = false;
        while let Some(item) = tokio::time::timeout(PATIENCE, body.recv())
            .await
            .expect("teardown timed out")
        {
            if item.is_err() {
                truncated = true;
                break;
            }
        }
        assert!(
            truncated,
            "mid-stream revocation must surface as truncation"
        );

        // Redial refused at admission (dev-a is no longer in B's set).
        let got =
            f.a.client
                .serve_remote(remote_request(
                    &pool.0.to_string(),
                    "b-model",
                    mesh_grant("b-model"),
                    false,
                ))
                .await;
        assert!(
            matches!(&got, Err(MeshCallError::Unreachable(_))),
            "a revoked peer must not redial: {got:?}"
        );
        // The swept connection is gone from both registries, and the
        // refused redial registered nothing.
        assert_inference_conns_released(&f).await;

        f.a.token.cancel();
        f.b.token.cancel();
    }

    /// The heartbeat proof: a backend silent for 35 s — past the requester's
    /// ~30 s first-frame window — still serves, because every `InfProgress`
    /// resets that window. Without the heartbeats the requester would time
    /// it out before the header. Despite the name, this is not a QUIC idle-timeout
    /// test: iroh's 5 s transport keepalive holds a reachable peer's
    /// connection regardless (gortyn/4.1 P4-8). (The slow test in this module
    /// BY DESIGN: the window is real and deliberately not shortened.)
    #[tokio::test]
    async fn serve_through_load_survives_the_idle_timeout() {
        const SSE: &[u8] = b"data: slow-ok\n\n";
        let f = fleet().await;
        let (url, _received) = spawn_sse_backend(Duration::from_secs(35), SSE).await;
        let backend =
            f.b.register_backend(&url, "slow-model", 4, SovereigntyClass::Local)
                .await;
        let pool = f.b.pool_id_of(&backend).await;

        let started = std::time::Instant::now();
        let reply = tokio::time::timeout(
            Duration::from_secs(90),
            f.a.client.serve_remote(remote_request(
                &pool.0.to_string(),
                "slow-model",
                mesh_grant("slow-model"),
                false,
            )),
        )
        .await
        .expect("slow serve timed out")
        .expect("the heartbeats must keep the silent window alive");
        assert_eq!(reply.status, 200);
        assert!(
            started.elapsed() >= Duration::from_secs(30),
            "the fixture must actually cross the first-frame window"
        );
        let body = drain(reply.body).await;
        assert_eq!(&body[..], SSE);
        assert_inference_conns_released(&f).await;

        f.a.token.cancel();
        f.b.token.cancel();
    }
}
