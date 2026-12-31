// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon's two halves of the byzantion/3.2 mesh ingress:
//!
//! - [`KernelStoaHandler`] — the SERVING gate: the `proxenos-mesh`
//!   [`StoaHandler`] impl that wraps the kernel and runs the five-clause
//!   envelope contract per request (clauses 1–4 via
//!   [`proxenos_mesh::verify_envelope`] against the per-request snapshot of
//!   the CURRENT installed set; clause 5 via
//!   [`proxenos_kernel::stoa::enforce_envelope_grant`]), then the EXISTING
//!   query internals verbatim ([`Kernel::query_audit_wire`] —
//!   `MAX_QUERY_LIMIT` included). On pass it constructs
//!   [`Requestor::FleetPeer`] — the enum's first real construction site —
//!   and threads it into the `mesh.stoa_served` payload enrichment (the
//!   actor columns stay `None` BY DESIGN: no session is ever minted for a
//!   fleet peer). Every denial audits `mesh.envelope_denied` with the
//!   append-only reason.
//! - [`MeshPeerAuditDialer`] — the OUTBOUND seam: the kernel's
//!   [`PeerAuditDialer`] impl over the mesh supervisor's [`StoaClient`],
//!   installed into `Kernel::peer_audit` after mesh startup. Key presence
//!   is captured at wiring time (static per daemon run), so the dispatch
//!   arm refuses a keyless seat loudly — naming the keyfile — before any
//!   audit or dial.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use proxenos_ipc::MeshId;
use proxenos_kernel::Kernel;
use proxenos_kernel::stoa::{
    MeshStatusError, MeshStatusSource, PeerAuditDialer, PeerAuditError, PeerAuditReply,
    STOA_OP_QUERY_AUDIT, STOA_OP_QUERY_POOLS,
};
use proxenos_mesh::stoa::{
    StoaClient, StoaHandler, StoaQueryAuditResult, StoaQueryPoolsResult, StoaRefused, StoaRequest,
    StoaResponse, stoa_request, stoa_response,
};
use proxenos_mesh::{AuthorizedSet, MeshCallError, verify_envelope};
use proxenos_pools::codec::{cross_node_view_to_proto, pool_cross_node_proto};
use proxenos_pools::registry::PoolFilter;
use proxenos_proto::audit as audit_proto;
use proxenos_types::{Requestor, SessionId};

use crate::mesh::{claimed_issuer, hex};

/// The serving-side handler (see the module docs). Fail-closed everywhere:
/// verification failures, clause-5 refusals, unexpected ops, and even an
/// audit-append failure on the success path all refuse the request.
pub(crate) struct KernelStoaHandler {
    kernel: Arc<Kernel>,
    /// This seat's own endpoint id — the clause-4 resolution input: the
    /// envelope's audience must be THIS device (resolved through the
    /// installed set), which is what makes an envelope minted for another
    /// seat useless here (`audience_mismatch`).
    local_endpoint_id: MeshId,
    /// `[mesh].serve_inference` (byzantion/4.2): whether this seat serves
    /// the `query_pools` op. Static per boot; `false` refuses the op as
    /// `unexpected_op` (an unserved op IS unexpected on this seat).
    serve_inference: bool,
    /// The per-(peer, boot) coalescing set for `mesh.stoa_served
    /// {op=query_pools}` (ledger entry 3): keyed by the VERIFIED issuer
    /// device UUID; in-memory, lost on restart — which is exactly the
    /// "(peer, boot)" key.
    ///
    /// A `tokio` mutex, not a `std` one, because the guard is deliberately
    /// held ACROSS the audit append (M10/R35): the set membership and the
    /// chain record have to be one atomic fact w.r.t. concurrent same-peer
    /// requests, and a `std` guard cannot cross an `.await`. Serializing
    /// per-peer serving is acceptable — `query_pools` is a low-cadence pull.
    pools_served: tokio::sync::Mutex<HashSet<String>>,
}

impl KernelStoaHandler {
    pub(crate) fn new(
        kernel: Arc<Kernel>,
        local_endpoint_id: MeshId,
        serve_inference: bool,
    ) -> Self {
        Self {
            kernel,
            local_endpoint_id,
            serve_inference,
            pools_served: tokio::sync::Mutex::new(HashSet::new()),
        }
    }

    /// Refuse + audit `mesh.envelope_denied` (all-`None` actors — a foreign
    /// principal that failed verification is attributed only by
    /// observation: the TLS-verified presenting endpoint + the CLAIMED
    /// issuer, by the rule of [`claimed_issuer`]). An append failure here warns
    /// and still refuses — the refusal is already the fail-closed outcome.
    async fn deny(&self, peer: MeshId, issuer_claim: &str, reason: &str) -> StoaResponse {
        if let Err(e) = self
            .kernel
            .audit
            .append(proxenos_audit::build_event(
                audit_proto::MeshEnvelopeDeniedPayload {
                    reason: reason.to_string(),
                    presenting_endpoint_id: hex(&peer),
                    issuer_device_uuid: issuer_claim.to_string(),
                    suppressed: 0,
                },
                None,
                None,
                None,
                None,
            ))
            .await
        {
            tracing::warn!(target: "mesh", error = %e, reason, "failed to audit mesh.envelope_denied");
        }
        refused(reason)
    }
}

fn refused(reason: &str) -> StoaResponse {
    StoaResponse {
        body: Some(stoa_response::Body::Refused(StoaRefused {
            reason: reason.to_string(),
        })),
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[async_trait::async_trait]
impl StoaHandler for KernelStoaHandler {
    async fn handle(&self, peer: MeshId, set: AuthorizedSet, request: StoaRequest) -> StoaResponse {
        let Some(envelope) = request.envelope.as_ref() else {
            return self.deny(peer, "", "malformed").await;
        };
        // Clauses 1–4, fail-closed, against the CURRENT installed set.
        let verified = match verify_envelope(envelope, &self.local_endpoint_id, &set, now_unix()) {
            Ok(v) => v,
            // Nothing is verified, so the row has the CLAIMED issuer. Every later
            // refusal has the verified one.
            Err(e) => {
                let claimed = claimed_issuer(envelope);
                return self.deny(peer, &claimed, e.reason()).await;
            }
        };
        // The op decides clause 5's required grant (byzantion/4.2 — each
        // op's envelope must dominate the SAME grant the local gate for
        // that read demands), so the op match precedes clause 5: the gate
        // keeps all five clauses, ordered 1–4 → op → 5.
        //
        // That rule has ONE fail-open coupling, and this match is where it
        // would land (gortyn/1.1, ADR 0029): a grant-read op added here would
        // inherit `SystemMetadata` from the local tag-99 gate, and every peer
        // already holding a `query_audit` envelope would gain this seat's
        // binding graph with no new authorization decision anywhere. Mint a
        // narrower grant and move tag 99 onto it BEFORE adding such an op —
        // see `stoa_request::Op`'s docs.
        let Some(op) = request.op else {
            return self
                .deny(peer, verified.issuer_device_uuid(), "unexpected_op")
                .await;
        };
        let required = match &op {
            stoa_request::Op::QueryAudit(_) => {
                proxenos_capabilities::CapabilityGrant::SystemMetadata
            }
            // An unserved op IS an unexpected op on this seat (fail-closed;
            // `serve_inference` is static per boot, and the vocabulary
            // gains no reason string for it).
            stoa_request::Op::QueryPools(_) if !self.serve_inference => {
                return self
                    .deny(peer, verified.issuer_device_uuid(), "unexpected_op")
                    .await;
            }
            stoa_request::Op::QueryPools(_) => proxenos_capabilities::CapabilityGrant::PoolManage,
        };
        if let Err(reason) =
            proxenos_kernel::stoa::enforce_envelope_grant(verified.grant_payload(), &required)
        {
            return self.deny(peer, verified.issuer_device_uuid(), reason).await;
        }
        // `on_behalf_of` is inside the signed payload (non-forgeable
        // attribution); a well-behaved mint always writes a session UUID,
        // so a non-UUID value is a malformed payload. (The nil UUID parses:
        // it is the kernel-initiated puller's sentinel, byzantion/4.2.)
        let Ok(on_behalf_of) = verified.on_behalf_of_session().parse::<uuid::Uuid>() else {
            return self
                .deny(peer, verified.issuer_device_uuid(), "malformed")
                .await;
        };
        // The typed requestor's first real construction site (byzantion/3.2
        // — future/0040 trigger 1): the verified foreign principal, built
        // from the envelope + the TLS-verified connection, threaded into
        // the audit enrichment below. NO session is minted for it.
        let requestor = Requestor::FleetPeer {
            device_uuid: verified.issuer_device_uuid().to_string(),
            endpoint_id: peer,
            on_behalf_of: SessionId(on_behalf_of),
        };
        // The origin tag — added at AGGREGATION time, never hashed into any
        // entry. Clause 4 just resolved US as the audience in this set, so
        // the lookup cannot miss; refuse internal rather than panic.
        let Some(origin) = set.device_uuid_of(&self.local_endpoint_id) else {
            return refused("internal");
        };
        let origin = origin.to_string();

        match op {
            stoa_request::Op::QueryAudit(query) => {
                self.serve_query_audit(query, requestor, origin).await
            }
            stoa_request::Op::QueryPools(_) => self.serve_query_pools(requestor, origin).await,
        }
    }
}

impl KernelStoaHandler {
    /// The audit-read arm: the EXISTING query internals verbatim (the shared
    /// wire-shape door — `MAX_QUERY_LIMIT` included), audited PER REQUEST
    /// (the tag-96 session-initiated rule, unchanged at 4.2).
    async fn serve_query_audit(
        &self,
        query: proxenos_proto::ipc::QueryAuditLogRequest,
        requestor: Requestor,
        origin: String,
    ) -> StoaResponse {
        let response = match self
            .kernel
            .query_audit_wire(
                query.since_sequence,
                query.limit,
                query.event_kind_filter,
                proxenos_mesh::coord::MAX_FRAME_LEN as usize,
            )
            .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(target: "mesh", error = %e, "stoa query internals failed");
                // An internal fault is NOT an envelope denial: no
                // mesh.envelope_denied, just the wire refusal.
                return refused("internal");
            }
        };
        // mesh.stoa_served — the FleetPeer requestor rides these APPEND-ONLY
        // payload fields; the actor columns stay None BY DESIGN (reserved
        // for local principals). Fail closed: a request this consequential
        // is not served unaudited.
        let Requestor::FleetPeer {
            device_uuid,
            endpoint_id,
            on_behalf_of,
        } = &requestor
        else {
            unreachable!("constructed as FleetPeer by the caller");
        };
        let served = audit_proto::MeshStoaServedPayload {
            issuer_device_uuid: device_uuid.clone(),
            issuer_endpoint_id: hex(endpoint_id),
            on_behalf_of_session: on_behalf_of.to_string(),
            op: STOA_OP_QUERY_AUDIT.to_string(),
            entries_returned: u32::try_from(response.entries.len()).unwrap_or(u32::MAX),
            views_returned: 0,
            pools_returned: 0,
            grant_set_seq: 0,
        };
        if let Err(e) = self
            .kernel
            .audit
            .append(proxenos_audit::build_event(served, None, None, None, None))
            .await
        {
            tracing::warn!(target: "mesh", error = %e, "failed to audit mesh.stoa_served; refusing");
            return refused("internal");
        }

        StoaResponse {
            body: Some(stoa_response::Body::QueryAudit(StoaQueryAuditResult {
                origin_device_uuid: origin,
                response: Some(response),
            })),
        }
    }

    /// The fleet-view arm (byzantion/4.2): the explicit allowlist projection
    /// — only `Local`-sovereignty backends project
    /// ([`proxenos_pools::BackendInstance::cross_node_view`], ledger entry
    /// 6's serving half), and pools cross only on a projecting backend,
    /// through the documented field-by-field projection (never a reflexive
    /// pool encode). The served set is the same routable set the local
    /// snapshot uses: what this seat would route is what it offers.
    async fn serve_query_pools(&self, requestor: Requestor, origin: String) -> StoaResponse {
        let Requestor::FleetPeer {
            device_uuid,
            endpoint_id,
            on_behalf_of,
        } = &requestor
        else {
            unreachable!("constructed as FleetPeer by the caller");
        };
        // A pool-registry-less seat cannot serve pools: an internal absence,
        // not an envelope denial (the query-internals-failure posture).
        let Some(registry) = self.kernel.pool_registry.as_ref() else {
            return refused("internal");
        };
        let backends = match registry.list_backends().await {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!(target: "mesh", error = %e, "stoa pools internals failed");
                return refused("internal");
            }
        };
        let routable = match registry.list_routable_pools(PoolFilter::default()).await {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(target: "mesh", error = %e, "stoa pools internals failed");
                return refused("internal");
            }
        };
        let mut projected_ids = HashSet::new();
        let mut views = Vec::new();
        for b in &backends {
            if let Some(v) = b.cross_node_view() {
                projected_ids.insert(v.id);
                views.push(cross_node_view_to_proto(&v));
            }
        }
        let pools: Vec<_> = routable
            .iter()
            .filter(|p| projected_ids.contains(&p.backend_instance))
            .map(pool_cross_node_proto)
            .collect();

        // COALESCED serving audit (ledger entry 3): ONE mesh.stoa_served
        // {op=query_pools} per (peer, boot) — the boundary crossing lands
        // on the chain without the pull cadence spamming it.
        //
        // Fail closed, and ATOMICALLY so (M10/R35). The guard is held across
        // the append, and the peer is inserted only once the append has
        // succeeded. Previously the `std` guard was a temporary dropped at
        // the end of the insert statement, so the set was unlocked for the
        // whole `.await`: a second same-peer request arriving in that window
        // read `first_serve == false`, skipped the audit entirely, and was
        // SERVED — and if the first append then failed, the peer was removed
        // and the chain never recorded a crossing that had already happened.
        // `handle` is `&self` on an `Arc`-shared handler driven per stream,
        // so concurrent same-peer requests are the normal shape, not a race
        // to argue about. (Contrast `fleet.rs`'s `mesh.stoa_requested`, which
        // already appends BEFORE it inserts — but is single-task `&mut self`
        // and so had no window to close.)
        let mut served_peers = self.pools_served.lock().await;
        if !served_peers.contains(device_uuid) {
            let served = audit_proto::MeshStoaServedPayload {
                issuer_device_uuid: device_uuid.clone(),
                issuer_endpoint_id: hex(endpoint_id),
                on_behalf_of_session: on_behalf_of.to_string(),
                op: STOA_OP_QUERY_POOLS.to_string(),
                entries_returned: 0,
                views_returned: u32::try_from(views.len()).unwrap_or(u32::MAX),
                pools_returned: u32::try_from(pools.len()).unwrap_or(u32::MAX),
                grant_set_seq: 0,
            };
            if let Err(e) = self
                .kernel
                .audit
                .append(proxenos_audit::build_event(served, None, None, None, None))
                .await
            {
                tracing::warn!(target: "mesh", error = %e, "failed to audit mesh.stoa_served; refusing");
                return refused("internal");
            }
            served_peers.insert(device_uuid.clone());
        }
        drop(served_peers);

        StoaResponse {
            body: Some(stoa_response::Body::QueryPools(StoaQueryPoolsResult {
                origin_device_uuid: origin,
                views,
                pools,
            })),
        }
    }
}

/// The outbound seam (see the module docs).
pub(crate) struct MeshPeerAuditDialer {
    client: StoaClient,
    /// Capability-key presence, captured at wiring time — static per daemon
    /// run (the keyfile is read once at supervisor start, never reloaded).
    has_capability_key: bool,
    capability_key_path: PathBuf,
}

impl MeshPeerAuditDialer {
    pub(crate) fn new(
        client: StoaClient,
        has_capability_key: bool,
        capability_key_path: PathBuf,
    ) -> Self {
        Self {
            client,
            has_capability_key,
            capability_key_path,
        }
    }
}

#[async_trait::async_trait]
impl PeerAuditDialer for MeshPeerAuditDialer {
    fn outbound_ready(&self) -> Result<(), PeerAuditError> {
        if self.has_capability_key {
            Ok(())
        } else {
            Err(PeerAuditError::NoCapabilityKey {
                path: self.capability_key_path.display().to_string(),
            })
        }
    }

    async fn query_peer_audit(
        &self,
        peer_device_uuid: String,
        grant_payload: Vec<u8>,
        on_behalf_of: String,
        since_sequence: Option<u64>,
        limit: u32,
        event_kind_filter: String,
    ) -> Result<PeerAuditReply, PeerAuditError> {
        let request = proxenos_proto::ipc::QueryAuditLogRequest {
            since_sequence,
            limit,
            event_kind_filter,
        };
        let asked = peer_device_uuid.clone();
        let result = self
            .client
            .query_peer_audit(peer_device_uuid, grant_payload, on_behalf_of, request)
            .await
            .map_err(map_call_error)?;
        // The name is the peer's own word, so it goes no further when it is wrong.
        if result.origin_device_uuid != asked {
            return Err(PeerAuditError::Internal(
                "the answer names another device than the one that was asked, so it is not shown"
                    .into(),
            ));
        }
        let answer = result.response.unwrap_or_default();
        Ok(PeerAuditReply {
            origin_device_uuid: asked,
            entries: answer.entries,
            more: answer.more,
        })
    }
}

/// The mesh-status passthrough (byzantion/6.1, ADR 0021): the kernel's
/// [`MeshStatusSource`] impl over the supervisor's
/// [`proxenos_mesh::MeshStatusClient`],
/// installed into `Kernel::mesh_status` after mesh startup — beside the
/// dialer, and like the dialer NOT gated on `use_fleet_inference`. The
/// report is assembled inside the supervisor loop; this adapter only
/// carries it across the kernel's mesh-free boundary — plus TWO fields of
/// its own, daemon facts the loop never carries: the transport's bound
/// sockets (gortyn/2.2, tag-98 field 10), captured at construction because
/// they are fixed for the daemon's life, and the host's last wake from sleep
/// (field 11), read per call from the `host_clock` watch task's slot.
pub(crate) struct MeshStatusAdapter {
    client: proxenos_mesh::MeshStatusClient,
    /// `bound_sockets()` rendered once, "ip:port" exactly as bound.
    bound: Vec<String>,
    host_resume: crate::host_clock::HostResumeSlot,
}

impl MeshStatusAdapter {
    pub(crate) fn new(
        client: proxenos_mesh::MeshStatusClient,
        bound: Vec<std::net::SocketAddr>,
        host_resume: crate::host_clock::HostResumeSlot,
    ) -> Self {
        Self {
            client,
            bound: bound.iter().map(ToString::to_string).collect(),
            host_resume,
        }
    }
}

#[async_trait::async_trait]
impl MeshStatusSource for MeshStatusAdapter {
    async fn status(
        &self,
    ) -> Result<proxenos_proto::ipc::QueryMeshStatusResponse, MeshStatusError> {
        // The one failure is the supervisor being gone mid-shutdown.
        let mut report = self.client.status().await.map_err(|e| MeshStatusError {
            message: e.to_string(),
        })?;
        report.bound_addrs = self.bound.clone();
        // A poisoned lock still holds a whole value — the watch task only
        // ever replaces it — so reading through the poison is safe.
        let last = self
            .host_resume
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        report.last_host_resume = last.map(|r| proxenos_proto::ipc::HostResumeProto {
            resumed_at: r.resumed_at,
            slept_secs: r.slept_secs,
        });
        Ok(report)
    }
}

/// Map the mesh-layer call error onto the kernel seam's vocabulary (the
/// dispatch arm maps THAT onto the eight wire codes).
fn map_call_error(e: MeshCallError) -> PeerAuditError {
    match e {
        MeshCallError::NoCapabilityKey { path } => PeerAuditError::NoCapabilityKey {
            path: path.display().to_string(),
        },
        MeshCallError::UnknownPeer(device) => PeerAuditError::UnknownPeer(device),
        MeshCallError::SelfNotInSet | MeshCallError::SupervisorStopped => {
            PeerAuditError::Unavailable(e.to_string())
        }
        MeshCallError::Unreachable(_) => PeerAuditError::Unavailable(e.to_string()),
        MeshCallError::Refused(reason) => PeerAuditError::Refused(reason),
        MeshCallError::Mint(_) | MeshCallError::Protocol(_) => {
            PeerAuditError::Internal(e.to_string())
        }
    }
}

// The hermetic two-seat stoa e2e (the PRD 3.2 mesh-lane matrix): two full
// in-process seats (Store + SqliteAuditLog + Kernel + MeshSupervisor +
// handler + dialer) over real loopback iroh endpoints, software certs WITH
// capability keys, `AllowDevSoftware` stated — the M1.3/coord.rs full-loop
// idiom. Unit tests (not tests/*.rs) so the pub(crate) handler/dialer are
// reachable and no new test binary exists (the macOS binary-count rule).
#[cfg(test)]
mod tests {
    use super::*;

    use prost::Message as _;
    use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog, build_event};
    use proxenos_capabilities::{
        CapabilityEngine, CapabilityEngineImpl, CapabilityGrant, default_templates,
    };
    use proxenos_credentials::backend::MemoryBackend;
    use proxenos_credentials::{Broker, BrokerImpl};
    use proxenos_identity::{IdentityStore, SqliteIdentityStore};
    use proxenos_kernel::stoa::encode_delegated_grant;
    use proxenos_mesh::coord::{read_frame, write_frame};
    use proxenos_mesh::stoa::stoa_response;
    use proxenos_mesh::{
        CapabilityEnvelopePayload, KeepaliveConfig, MeshConfig, MeshSupervisor, StaticPeer,
        VerifierPolicy, load_or_create_transport_key,
    };
    use proxenos_mesh_cert::{
        CapabilityEnvelope, CapabilityKey, CertPayload, MeshRoot, SignedSnapshot, mint_envelope,
    };
    use proxenos_proto::audit as audit_proto;
    use proxenos_store::Store;
    use std::path::Path;
    use std::sync::{Arc, RwLock};
    use std::time::Duration;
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

    fn set_from(bytes: &[u8], root_pub: &[u8]) -> proxenos_mesh::AuthorizedSet {
        proxenos_mesh::AuthorizedSet::from_snapshot(
            &SignedSnapshot::decode(bytes).unwrap(),
            root_pub,
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap()
    }

    async fn build_kernel(state_dir: &Path) -> (Arc<Kernel>, Store) {
        let store = Store::open(state_dir).await.unwrap();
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
        let resolver = Arc::new(proxenos_credentials::CredentialResolver::new(
            broker.clone(),
        ));
        let adapters: Arc<[Box<dyn proxenos_backends::BackendAdapter>]> = Arc::from(Vec::new());
        // A real pool registry (byzantion/4.2): the serving arm's gather
        // surface; seats without seeded pools simply serve empty sets.
        let pool_registry: Arc<dyn proxenos_pools::registry::PoolRegistry> = Arc::new(
            proxenos_pools::SqlitePoolRegistry::new(store.pool().clone(), audit.clone()),
        );
        let kernel = Arc::new(Kernel::new(
            identity,
            audit,
            capabilities,
            broker,
            None,
            Some(pool_registry),
            None,
            None,
            Arc::new(proxenos_routing::RouterState::new()),
            adapters,
            resolver,
            proxenos_routing::PolicyPreset::PreferLocal,
            proxenos_types::NodeId::local(),
            "0.0.1-test",
            None, // grants: the stoa gate is envelope-plane, not factor-plane
        ));
        (kernel, store)
    }

    struct Seat {
        kernel: Arc<Kernel>,
        _store: Store,
        local_id: MeshId,
        dialer: MeshPeerAuditDialer,
        client: StoaClient,
        status: proxenos_mesh::PeerStatusClient,
        token: CancellationToken,
        run: tokio::task::JoinHandle<()>,
        bound: Vec<std::net::SocketAddr>,
        /// The daemon's tag-98 source, built the main.rs way (gortyn/2.2).
        mesh_status: MeshStatusAdapter,
        /// The adapter's host-resume slot — the watch task's side of it.
        host_resume: crate::host_clock::HostResumeSlot,
    }

    /// Bring up one full seat: kernel + supervisor (handler configured, stoa
    /// bound) + dialer, mesh state under `dir`. `serve_inference` is the
    /// seat's `[mesh].serve_inference` (byzantion/4.2 — gates the
    /// query_pools arm).
    async fn seat(
        dir: &Path,
        root: &MeshRoot,
        snapshot: &[u8],
        cap_seed: Option<[u8; 32]>,
        static_peers: Vec<StaticPeer>,
        serve_inference: bool,
    ) -> Seat {
        seat_behind(
            dir,
            root,
            snapshot,
            cap_seed,
            static_peers,
            serve_inference,
            |handler| handler,
        )
        .await
    }

    /// [`seat`], with its stoa handler put behind another one.
    async fn seat_behind(
        dir: &Path,
        root: &MeshRoot,
        snapshot: &[u8],
        cap_seed: Option<[u8; 32]>,
        static_peers: Vec<StaticPeer>,
        serve_inference: bool,
        behind: fn(Arc<dyn StoaHandler>) -> Arc<dyn StoaHandler>,
    ) -> Seat {
        // The seat's files are read in custody (Astra review A8-02).
        crate::custody_dir(dir);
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
        // The store gets its own subdirectory, which nothing has written into:
        // on Windows `Store::open` creates it in owner + SYSTEM custody
        // (gortyn/phase-8 review W44), while a directory that already holds
        // files refuses — and the callers mint `mesh/transport.key` under
        // `dir` before the seat exists, to put its id in the snapshot.
        let (kernel, store) = build_kernel(&dir.join("store")).await;
        let transport_key_path = mesh_dir.join("transport.key");
        // The main.rs wiring idiom: pre-load the transport key for the
        // handler's clause-4 endpoint; start() re-reads it idempotently.
        let local_id = load_or_create_transport_key(&transport_key_path)
            .unwrap()
            .endpoint_id();
        let cfg = MeshConfig {
            root_pub_path: dir.join("root-pub.sec1"),
            snapshot_path: dir.join("snapshot.bin"),
            kept_list: None,
            root_sha256: None,
            transport_key_path,
            capability_key_path: cap_path.clone(),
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
            stoa_handler: Some(behind(Arc::new(KernelStoaHandler::new(
                kernel.clone(),
                local_id,
                serve_inference,
            )))),
            advertise_inference: serve_inference,
            // The stoa-focused harness serves no inference plane; the 4.3
            // two-seat e2e (inference.rs tests) builds its own seats with a
            // real handler.
            inference_handler: None,
            ssh_handler: None,
            // gortyn/4.1: `None` IS the inertness claim.
            ssh_agent_handler: None,
            keryx_handler: None,
            serve_coordinator: false,
            authorized: None,
        };
        let supervisor = MeshSupervisor::start(cfg).await.unwrap();
        let dialer = MeshPeerAuditDialer::new(
            supervisor.stoa_client(),
            supervisor.capability_key().is_some(),
            cap_path,
        );
        let client = supervisor.stoa_client();
        let status = supervisor.peer_status_client();
        let bound = supervisor.bound_sockets();
        let host_resume = crate::host_clock::HostResumeSlot::default();
        let mesh_status = MeshStatusAdapter::new(
            supervisor.mesh_status_client(),
            bound.clone(),
            host_resume.clone(),
        );
        let token = CancellationToken::new();
        let run = tokio::spawn(supervisor.run(token.clone()));
        Seat {
            kernel,
            _store: store,
            local_id,
            dialer,
            client,
            status,
            token,
            run,
            bound,
            mesh_status,
            host_resume,
        }
    }

    fn chain_fingerprint(entries: &[proxenos_audit::AuditEntry]) -> Vec<(u64, String, String)> {
        entries
            .iter()
            .map(|e| (e.sequence, e.id.to_string(), e.event_kind.clone()))
            .collect()
    }

    async fn full_chain(kernel: &Kernel) -> Vec<proxenos_audit::AuditEntry> {
        kernel.audit.query(AuditQuery::default()).await.unwrap()
    }

    /// One hand-crafted stoa request over an open stream: envelope + op.
    async fn present(
        conn: &Arc<dyn proxenos_ipc::MeshConn>,
        envelope: Option<CapabilityEnvelope>,
        op: Option<proxenos_mesh::stoa::stoa_request::Op>,
    ) -> StoaResponse {
        let mut stream = conn.open_stream().await.unwrap();
        let frame = StoaRequest { envelope, op };
        write_frame(&mut stream, &frame).await.unwrap();
        tokio::time::timeout(PATIENCE, read_frame(&mut stream))
            .await
            .expect("stoa response timed out")
            .unwrap()
    }

    /// Seed a real session row (user + auth method + session) — operator-
    /// attributed registry writes carry a session id with an FK into
    /// `sessions(id)` (the pools registry-test fixture idiom).
    async fn seed_session(pool: &sqlx::SqlitePool) -> SessionId {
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
        .bind("A2a Fixture")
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
             VALUES (?, ?, ?, 'stoa-fixture', '0.0.0', 'localhost', ?, ?)",
        )
        .bind(session_id.to_string())
        .bind(user_id.to_string())
        .bind(auth_id.to_string())
        .bind(&now)
        .bind(&later)
        .execute(pool)
        .await
        .unwrap();
        SessionId(session_id)
    }

    fn pools_op() -> Option<proxenos_mesh::stoa::stoa_request::Op> {
        Some(proxenos_mesh::stoa::stoa_request::Op::QueryPools(
            proxenos_mesh::stoa::StoaQueryPoolsRequest {},
        ))
    }

    fn query_op() -> Option<proxenos_mesh::stoa::stoa_request::Op> {
        Some(proxenos_mesh::stoa::stoa_request::Op::QueryAudit(
            proxenos_proto::ipc::QueryAuditLogRequest::default(),
        ))
    }

    // ---- M10/R35: the query_pools coalescing set vs its audit -------------

    /// An [`AuditLog`] whose `append` announces that it has been entered and
    /// then WAITS for a permit before answering. That gate is what makes the
    /// R35 window observable without a sleep: the test knows, as a
    /// happens-before rather than a timeout, that the first request is inside
    /// its append when the second one starts.
    struct GatedAudit {
        entered: tokio::sync::mpsc::UnboundedSender<()>,
        release: Arc<tokio::sync::Semaphore>,
        inner: Arc<dyn AuditLog>,
        fail: bool,
    }

    #[async_trait::async_trait]
    impl AuditLog for GatedAudit {
        async fn append(
            &self,
            event: proxenos_audit::AuditEvent,
        ) -> Result<proxenos_audit::AuditEntry, proxenos_audit::AuditError> {
            let _ = self.entered.send(());
            self.release
                .acquire()
                .await
                .expect("the test never closes the semaphore")
                .forget();
            if self.fail {
                Err(proxenos_audit::AuditError::ChainBroken(0))
            } else {
                self.inner.append(event).await
            }
        }

        async fn query(
            &self,
            filter: AuditQuery,
        ) -> Result<Vec<proxenos_audit::AuditEntry>, proxenos_audit::AuditError> {
            self.inner.query(filter).await
        }

        async fn verify_chain(
            &self,
            fast: bool,
        ) -> Result<proxenos_audit::ChainVerification, proxenos_audit::AuditError> {
            self.inner.verify_chain(fast).await
        }
    }

    /// `build_kernel`, but the KERNEL's audit handle (the one
    /// `serve_query_pools` appends through) is the gated fake. The
    /// sub-components keep the real log so seeding still works.
    async fn kernel_with_gated_audit(
        state_dir: &Path,
        fail: bool,
    ) -> (
        Arc<Kernel>,
        Store,
        tokio::sync::mpsc::UnboundedReceiver<()>,
        Arc<tokio::sync::Semaphore>,
        Arc<dyn AuditLog>,
    ) {
        let (kernel, store) = build_kernel(state_dir).await;
        let real = kernel.audit.clone();
        let (entered_tx, entered_rx) = tokio::sync::mpsc::unbounded_channel();
        let release = Arc::new(tokio::sync::Semaphore::new(0));
        let gated: Arc<dyn AuditLog> = Arc::new(GatedAudit {
            entered: entered_tx,
            release: release.clone(),
            inner: real.clone(),
            fail,
        });
        let kernel = Arc::new(Kernel::new(
            kernel.identity.clone(),
            gated,
            kernel.capabilities.clone(),
            kernel.broker.clone(),
            None,
            kernel.pool_registry.clone(),
            None,
            None,
            Arc::new(proxenos_routing::RouterState::new()),
            Arc::from(Vec::new()),
            Arc::new(proxenos_credentials::CredentialResolver::new(
                kernel.broker.clone(),
            )),
            proxenos_routing::PolicyPreset::PreferLocal,
            proxenos_types::NodeId::local(),
            "0.0.1-test",
            None,
        ));
        (kernel, store, entered_rx, release, real)
    }

    /// A wait that FAILS instead of hanging: the happens-before tests below
    /// block on a channel the handler feeds from inside its audit append, so
    /// a handler that never appends (a mutant, a regression) must show up
    /// as a red assertion within `PATIENCE`, not as a sweep timeout.
    async fn within<F: std::future::Future>(what: &str, f: F) -> F::Output {
        tokio::time::timeout(PATIENCE, f)
            .await
            .unwrap_or_else(|_| panic!("{what} did not happen within {PATIENCE:?}"))
    }

    fn fleet_peer(device: &str) -> Requestor {
        Requestor::FleetPeer {
            device_uuid: device.to_string(),
            endpoint_id: [9u8; 32],
            on_behalf_of: SessionId(uuid::Uuid::from_u128(1)),
        }
    }

    async fn served_rows(audit: &Arc<dyn AuditLog>) -> usize {
        audit
            .query(AuditQuery {
                event_kind: Some("mesh.stoa_served".into()),
                ..Default::default()
            })
            .await
            .unwrap()
            .len()
    }

    /// M10/R35 — the coalescing set is inserted into only once the chain
    /// record is durable, so a second same-peer request can never be served
    /// ahead of the audit that records the crossing.
    ///
    /// Pre-fix the `std::sync::Mutex` guard was a temporary dropped at the end
    /// of the `let first_serve = …insert(…)` statement, leaving the set
    /// unlocked for the whole `.append().await`. A request arriving in that
    /// window read `first_serve == false`, skipped the audit entirely, and was
    /// SERVED — and when the first append then failed, the peer was removed
    /// again and the chain held no record of a crossing that had already
    /// happened. `handle` is `&self` on an `Arc`-shared handler driven per
    /// stream, so concurrent same-peer requests are the normal shape.
    #[tokio::test]
    async fn a_second_same_peer_query_pools_is_never_served_ahead_of_the_audit() {
        let dir = tempfile::tempdir().unwrap();
        let (kernel, _store, mut entered, release, real) =
            kernel_with_gated_audit(dir.path(), true).await;
        let handler = Arc::new(KernelStoaHandler::new(kernel, [7u8; 32], true));

        let h1 = handler.clone();
        let first = tokio::spawn(async move {
            h1.serve_query_pools(fleet_peer("peer-1"), "me".into())
                .await
        });
        // Happens-before, not a timeout: the first request is INSIDE its
        // append when the second one is issued.
        within("the first append being entered", entered.recv())
            .await
            .expect("first append entered");

        let h2 = handler.clone();
        let second = tokio::spawn(async move {
            h2.serve_query_pools(fleet_peer("peer-1"), "me".into())
                .await
        });

        // Let the second request run its whole path while the first is still
        // inside its append. This delay is not the happens-before — that came
        // from `entered.recv()` above; it only gives the SECOND task room to
        // reach the coalescing check. Its failure mode is one-directional: too
        // short and pre-fix code passes spuriously; it can never make FIXED
        // code flaky, because after the fix the second request is blocked on
        // the guard no matter how long it is given.
        tokio::time::sleep(Duration::from_millis(250)).await;
        // Two permits: the first append, and (post-fix) the second request's
        // own append once it inherits the guard.
        release.add_permits(2);
        let a = within("the first request", first).await.unwrap();
        let b = within("the second request", second).await.unwrap();

        assert_eq!(refused_reason(&a), "internal");
        assert_eq!(
            refused_reason(&b),
            "internal",
            "the second request was served while the first request's audit \
             was still in flight — and that append then failed"
        );
        assert_eq!(
            served_rows(&real).await,
            0,
            "no crossing was recorded, so no crossing may be served"
        );
    }

    /// The bound on the fix: the coalescing contract itself is unchanged —
    /// concurrent same-peer requests are BOTH served off exactly ONE
    /// `mesh.stoa_served` row (ledger entry 3's per-(peer, boot) rule).
    #[tokio::test]
    async fn concurrent_same_peer_query_pools_still_coalesces_to_one_audit_row() {
        let dir = tempfile::tempdir().unwrap();
        let (kernel, _store, mut entered, release, real) =
            kernel_with_gated_audit(dir.path(), false).await;
        let handler = Arc::new(KernelStoaHandler::new(kernel, [7u8; 32], true));

        let h1 = handler.clone();
        let first = tokio::spawn(async move {
            h1.serve_query_pools(fleet_peer("peer-1"), "me".into())
                .await
        });
        within("the first append being entered", entered.recv())
            .await
            .expect("first append entered");
        let h2 = handler.clone();
        let second = tokio::spawn(async move {
            h2.serve_query_pools(fleet_peer("peer-1"), "me".into())
                .await
        });
        release.add_permits(2);

        for r in [
            within("the first request", first).await.unwrap(),
            within("the second request", second).await.unwrap(),
        ] {
            assert!(
                matches!(r.body, Some(stoa_response::Body::QueryPools(_))),
                "both requests are served: {r:?}"
            );
        }
        assert_eq!(
            served_rows(&real).await,
            1,
            "ONE mesh.stoa_served per (peer, boot), not one per request"
        );
    }

    fn refused_reason(resp: &StoaResponse) -> &str {
        match &resp.body {
            Some(stoa_response::Body::Refused(r)) => &r.reason,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    /// owed/release-readiness/t13/85: an audit read issued in the name of a
    /// member whose capability slot is empty is refused for the empty slot. By
    /// that item's rule a tester's relay coordinator is such a member. One key
    /// signs here and stands for any other: `verify_envelope` judges the slot
    /// (clause 2) before the signature. The control puts the key's public half
    /// into the slot, and the request is served. The issuer is not tied to the
    /// connection (owed/release-readiness/t13/89): a keyed member presents both.
    #[tokio::test]
    async fn an_audit_read_in_a_keyless_coordinators_name_is_refused_for_the_empty_slot() {
        const SEAT: &str = "00000000-0000-4000-8000-0000000000da";
        const CARRIER: &str = "00000000-0000-4000-8000-0000000000db";
        const COORDINATOR: &str = "00000000-0000-4000-8000-0000000000dc";
        let (id_seat, id_carrier, id_coordinator) = ([0x51u8; 32], [0x52u8; 32], [0x53u8; 32]);
        // Signs both requests; only the control's list makes it the coordinator's.
        let held = CapabilityKey::from_seed(&[0x85; 32]);
        let root = MeshRoot::generate();
        let root_pub = root.root_public_sec1();
        let list = |coordinator_slot: Vec<u8>| {
            let key = |seed: u8| {
                CapabilityKey::from_seed(&[seed; 32])
                    .public_bytes()
                    .to_vec()
            };
            let members = [
                member_payload(id_seat, SEAT, key(1)),
                member_payload(id_carrier, CARRIER, key(2)),
                member_payload(id_coordinator, COORDINATOR, coordinator_slot),
            ];
            set_from(&snapshot_bytes(&root, 1, &members), &root_pub)
        };
        let now = now_unix();
        let request = || StoaRequest {
            envelope: Some(
                mint_envelope(
                    &held,
                    CapabilityEnvelopePayload {
                        format_version: 0,
                        grant_payload: encode_delegated_grant(&CapabilityGrant::SystemMetadata)
                            .unwrap(),
                        issuer_device_uuid: COORDINATOR.to_string(),
                        audience_device_uuid: SEAT.to_string(),
                        issued_at_unix: now - 60,
                        expires_at_unix: now + 3600,
                        on_behalf_of_session: uuid::Uuid::from_u128(85).to_string(),
                    },
                )
                .unwrap(),
            ),
            op: query_op(),
        };
        let dir = tempfile::tempdir().unwrap();
        let (kernel, _store) = build_kernel(dir.path()).await;
        let handler = KernelStoaHandler::new(kernel, id_seat, false);

        let refused = handler.handle(id_carrier, list(vec![]), request()).await;
        assert_eq!(refused_reason(&refused), "issuer_has_no_capability_key");

        let keyed = list(held.public_bytes().to_vec());
        let served = handler.handle(id_carrier, keyed, request()).await;
        assert!(
            matches!(served.body, Some(stoa_response::Body::QueryAudit(_))),
            "the control: with the key's public half in the slot, the same request is served: \
             {served:?}"
        );
    }

    /// The outbound pre-check's two arms (byzantion/3.2): a keyless seat
    /// refuses naming the keyfile BEFORE any dial; a keyed one passes. The
    /// kernel's dispatch-arm test pins the seam with a fake dialer — this
    /// pins the daemon's real impl (the a2a.rs sweep's one survivor).
    #[tokio::test]
    async fn outbound_ready_refuses_without_a_capability_key_naming_the_keyfile() {
        let root = MeshRoot::generate();
        let dir = tempfile::tempdir().unwrap();
        let id = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let seed = [11u8; 32];
        let members = vec![member_payload(
            id,
            "00000000-0000-4000-8000-0000000000dd",
            CapabilityKey::from_seed(&seed).public_bytes().to_vec(),
        )];
        let snap = snapshot_bytes(&root, 1, &members);
        let s = seat(dir.path(), &root, &snap, Some(seed), vec![], false).await;

        let keyfile = dir.path().join("mesh/capability.key");
        let keyless = MeshPeerAuditDialer::new(s.client.clone(), false, keyfile.clone());
        match keyless.outbound_ready() {
            Err(PeerAuditError::NoCapabilityKey { path }) => {
                assert_eq!(
                    path,
                    keyfile.display().to_string(),
                    "the refusal names the keyfile"
                );
            }
            other => panic!("a keyless dialer refuses up front, got {other:?}"),
        }
        assert!(
            s.dialer.outbound_ready().is_ok(),
            "the keyed seat's dialer passes the pre-check"
        );

        s.token.cancel();
        s.run.await.unwrap();
    }

    /// gortyn/2.2 (C5): tag-98 field 10 is the ADAPTER's — the supervisor
    /// loop hands back an empty list, and the daemon's construction-time
    /// capture is what fills it. Two adapters over ONE live seat: the
    /// main.rs-shaped one carries the bound set; one built with nothing
    /// carries nothing (the field is never invented from loop state).
    #[tokio::test]
    async fn mesh_status_adapter_fills_bound_addrs_at_construction() {
        let root = MeshRoot::generate();
        let dir = tempfile::tempdir().unwrap();
        let id = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let seed = [9u8; 32];
        let members = vec![member_payload(
            id,
            "00000000-0000-4000-8000-0000000000d9",
            CapabilityKey::from_seed(&seed).public_bytes().to_vec(),
        )];
        let snap = snapshot_bytes(&root, 1, &members);
        let s = seat(dir.path(), &root, &snap, Some(seed), vec![], false).await;

        let filled = tokio::time::timeout(PATIENCE, s.mesh_status.status())
            .await
            .unwrap()
            .unwrap();
        assert!(filled.enabled);
        assert!(
            !s.bound.is_empty(),
            "the rig's seat bound at least one socket"
        );
        assert_eq!(
            filled.bound_addrs,
            s.bound.iter().map(ToString::to_string).collect::<Vec<_>>()
        );
        for addr in &filled.bound_addrs {
            addr.parse::<std::net::SocketAddr>()
                .unwrap_or_else(|e| panic!("{addr:?} is not ip:port as bound: {e}"));
        }

        let empty = MeshStatusAdapter::new(
            s.mesh_status.client.clone(),
            vec![],
            crate::host_clock::HostResumeSlot::default(),
        );
        let none = tokio::time::timeout(PATIENCE, empty.status())
            .await
            .unwrap()
            .unwrap();
        assert!(none.enabled, "same live seat, same report");
        assert!(
            none.bound_addrs.is_empty(),
            "nothing captured ⇒ nothing reported: the loop never fills field 10"
        );
        assert_eq!(none.installed_epoch, filled.installed_epoch);

        s.token.cancel();
        s.run.await.unwrap();
    }

    /// Tag-98 field 11 is the ADAPTER's too, and read per CALL, not captured:
    /// absent until the watch task records a wake, then exactly what it
    /// recorded — on the same live adapter, with no rebuild in between.
    #[tokio::test]
    async fn mesh_status_adapter_reports_the_last_host_resume() {
        let root = MeshRoot::generate();
        let dir = tempfile::tempdir().unwrap();
        let id = load_or_create_transport_key(&dir.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let seed = [9u8; 32];
        let members = vec![member_payload(
            id,
            "00000000-0000-4000-8000-0000000000da",
            CapabilityKey::from_seed(&seed).public_bytes().to_vec(),
        )];
        let snap = snapshot_bytes(&root, 1, &members);
        let s = seat(dir.path(), &root, &snap, Some(seed), vec![], false).await;

        let before = tokio::time::timeout(PATIENCE, s.mesh_status.status())
            .await
            .unwrap()
            .unwrap();
        assert!(before.enabled);
        assert_eq!(before.last_host_resume, None, "no wake seen yet");

        *s.host_resume.lock().unwrap() = Some(crate::host_clock::HostResume {
            resumed_at: "2026-09-26T18:33:51Z".to_string(),
            slept_secs: 34_200,
        });
        let after = tokio::time::timeout(PATIENCE, s.mesh_status.status())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            after.last_host_resume,
            Some(proxenos_proto::ipc::HostResumeProto {
                resumed_at: "2026-09-26T18:33:51Z".to_string(),
                slept_secs: 34_200,
            })
        );

        s.token.cancel();
        s.run.await.unwrap();
    }

    const ASKING: &str = "00000000-0000-4000-8000-0000000000da";
    const ASKED: &str = "00000000-0000-4000-8000-0000000000db";

    /// An asking seat and the one it asks, whose answers go through `behind`.
    async fn two_seats(
        dirs: &[tempfile::TempDir; 2],
        behind: fn(Arc<dyn StoaHandler>) -> Arc<dyn StoaHandler>,
    ) -> (Seat, Seat) {
        let root = MeshRoot::generate();
        let seeds = [[1u8; 32], [2u8; 32]];
        let mut members = Vec::new();
        for ((dir, seed), device) in dirs.iter().zip(&seeds).zip([ASKING, ASKED]) {
            let key = load_or_create_transport_key(&dir.path().join("mesh/transport.key"));
            let public = CapabilityKey::from_seed(seed).public_bytes().to_vec();
            members.push(member_payload(key.unwrap().endpoint_id(), device, public));
        }
        let list = snapshot_bytes(&root, 1, &members);
        let [asking, asked] = dirs;
        let asked = seat_behind(
            asked.path(),
            &root,
            &list,
            Some(seeds[1]),
            vec![],
            true,
            behind,
        )
        .await;
        let peers = vec![StaticPeer {
            id: asked.local_id,
            relay_url: None,
            hints: asked.bound.clone(),
        }];
        let asking = seat(asking.path(), &root, &list, Some(seeds[0]), peers, false).await;
        (asking, asked)
    }

    async fn ask(
        asking: &Seat,
        since: Option<u64>,
        kind: &str,
    ) -> Result<PeerAuditReply, PeerAuditError> {
        let grant = encode_delegated_grant(&CapabilityGrant::SystemMetadata).unwrap();
        let session = uuid::Uuid::from_u128(42).to_string();
        let ask =
            asking
                .dialer
                .query_peer_audit(ASKED.into(), grant, session, since, 0, kind.into());
        within("the answer", ask).await
    }

    /// Another device's log that is larger than one answer comes in parts, each entry
    /// once and in order, with a kind filter and without. The serving seat records what
    /// each answer held. An entry that no answer holds comes without its payload and
    /// with its size, and the read goes on behind it.
    #[tokio::test]
    async fn a_peers_log_larger_than_one_answer_is_read_in_parts() {
        const MIB: usize = 1024 * 1024;
        let dirs = [(); 2].map(|_| tempfile::tempdir().unwrap());
        let (asking, asked) = two_seats(&dirs, |handler| handler).await;
        let mut written = Vec::new();
        for size in [MIB, MIB, MIB, MIB, 5 * MIB, 10] {
            let event = proxenos_audit::AuditEvent {
                kind: "a.test".into(),
                actor_user: None,
                actor_session: None,
                actor_task: None,
                actor_sandbox: None,
                payload: vec![7; size],
            };
            let entry = asked.kernel.audit.append(event).await.unwrap();
            written.push((entry.sequence, size));
        }

        let mut sent = Vec::new();
        for kind in ["a.test", ""] {
            let (mut entries, mut since, mut answers) = (Vec::new(), None, 0);
            loop {
                answers += 1;
                assert!(answers < 20, "{kind:?}: the read does not end");
                let answer = ask(&asking, since, kind).await.unwrap();
                assert_eq!(answer.origin_device_uuid, ASKED);
                sent.push(answer.entries.len());
                since = answer.entries.last().map(|last| last.sequence);
                entries.extend(answer.entries);
                if !answer.more.expect("this seat always says") {
                    break;
                }
                assert!(since.is_some(), "{kind:?}: an empty answer leads nowhere");
            }
            assert!(answers > 1, "{kind:?}: one answer does not hold them");
            assert!(
                entries.is_sorted_by(|a, b| a.sequence < b.sequence),
                "{kind:?}: each entry once, in order"
            );
            let read: Vec<_> = entries
                .iter()
                .filter(|e| e.event_kind == "a.test")
                .map(|e| match e.payload_bytes_left_out {
                    None => (e.sequence, e.payload.len()),
                    Some(size) => {
                        assert!(e.payload.is_empty(), "{kind:?}");
                        assert_eq!(size as usize, 5 * MIB, "{kind:?}: only the largest");
                        (e.sequence, size as usize)
                    }
                })
                .collect();
            assert_eq!(read, written, "{kind:?}");
        }

        let recorded: Vec<_> = full_chain(&asked.kernel)
            .await
            .iter()
            .filter(|e| e.event_kind == "mesh.stoa_served")
            .map(|e| audit_proto::MeshStoaServedPayload::decode(e.payload.as_slice()).unwrap())
            .map(|served| served.entries_returned as usize)
            .collect();
        assert_eq!(recorded, sent, "the serving seat records what it sent");
        for seat in [asking, asked] {
            seat.token.cancel();
            seat.run.await.unwrap();
        }
    }

    /// Gives its seat's answers under another device's name.
    struct OtherName(Arc<dyn StoaHandler>);

    const CLAIMED: &str = "00000000-0000-4000-8000-0000000000ee";

    #[async_trait::async_trait]
    impl StoaHandler for OtherName {
        async fn handle(
            &self,
            peer: MeshId,
            set: AuthorizedSet,
            request: StoaRequest,
        ) -> StoaResponse {
            let mut answer = self.0.handle(peer, set, request).await;
            match &mut answer.body {
                Some(stoa_response::Body::QueryAudit(r)) => r.origin_device_uuid = CLAIMED.into(),
                Some(stoa_response::Body::QueryPools(r)) => r.origin_device_uuid = CLAIMED.into(),
                other => panic!("the seat serves both reads, got {other:?}"),
            }
            answer
        }
    }

    /// An answer that names another device than the one that was asked is not used, for
    /// the log and for the pools, and the name that it claims is neither in the error
    /// nor in this seat's log.
    #[tokio::test]
    async fn an_answer_in_another_devices_name_is_refused() {
        let (log, _guard) = crate::keryx::tests::logged();
        let dirs = [(); 2].map(|_| tempfile::tempdir().unwrap());
        let (asking, asked) = two_seats(&dirs, |handler| Arc::new(OtherName(handler))).await;

        let Err(refused) = ask(&asking, None, "").await else {
            panic!("the answer is refused");
        };
        assert!(
            matches!(&refused, PeerAuditError::Internal(why) if why
                == "the answer names another device than the one that was asked, so it is not shown"),
            "{refused:?}"
        );

        let view = Arc::new(proxenos_pools::FleetView::new(Duration::from_secs(30)));
        let mut puller = crate::fleet::FleetPuller::new(
            asking.status.clone(),
            asking.client.clone(),
            view.clone(),
            asking.kernel.audit.clone(),
        );
        let status = proxenos_mesh::PeerStatus {
            device_uuid: ASKED.to_string(),
            endpoint_id: asked.local_id,
            present: true,
            rtt_ms: None,
            path_changes: 0,
            advertises_inference: true,
        };
        within("the pull", puller.pass_over(vec![status])).await;
        assert!(view.read(time::OffsetDateTime::now_utc()).is_empty());

        let logged = std::fs::read_to_string(log.path()).unwrap();
        assert!(logged.contains("fleet-view pull failed"), "{logged}");
        assert!(!logged.contains(CLAIMED), "{logged}");
        for seat in [asking, asked] {
            seat.token.cancel();
            seat.run.await.unwrap();
        }
    }

    #[tokio::test]
    async fn a2a_two_seat_end_to_end() {
        let root = MeshRoot::generate();
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();

        // Endpoint ids exist before certs (certs bind them).
        let id_a = load_or_create_transport_key(&dir_a.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        let id_b = load_or_create_transport_key(&dir_b.path().join("mesh/transport.key"))
            .unwrap()
            .endpoint_id();
        // C: a live member presenter whose cert carries an EMPTY capability
        // slot (the keyless-issuer arm); its transport key is its own.
        let dir_c = tempfile::tempdir().unwrap();
        let c_key = load_or_create_transport_key(&dir_c.path().join("transport.key")).unwrap();
        let id_c = c_key.endpoint_id();
        // E: a member issuer at epoch 1, revoked at epoch 2 — cert + key
        // only, no runtime.
        let e_capability = CapabilityKey::generate();
        let id_e = [7u8; 32];

        let a_seed = [1u8; 32];
        let b_seed = [2u8; 32];
        let a_capability_pub = CapabilityKey::from_seed(&a_seed).public_bytes().to_vec();
        let b_capability_pub = CapabilityKey::from_seed(&b_seed).public_bytes().to_vec();
        // C carries the refusal arms over its own connection, so it is keyed:
        // the keyless rule (coordinator-roles part 1) would refuse a keyless
        // carrier at admission, before any envelope. The keyless ISSUER arm
        // names Z, a member with an empty slot that dials nothing.
        let c_capability_pub = CapabilityKey::generate().public_bytes().to_vec();
        let id_z = *iroh::SecretKey::from_bytes(&[0x5a; 32]).public().as_bytes();
        let members_epoch1 = vec![
            member_payload(
                id_a,
                "00000000-0000-4000-8000-0000000000da",
                a_capability_pub.clone(),
            ),
            member_payload(
                id_b,
                "00000000-0000-4000-8000-0000000000db",
                b_capability_pub.clone(),
            ),
            member_payload(
                id_c,
                "00000000-0000-4000-8000-0000000000dc",
                c_capability_pub.clone(),
            ),
            member_payload(id_z, "00000000-0000-4000-8000-0000000000df", vec![]),
            member_payload(
                id_e,
                "00000000-0000-4000-8000-0000000000de",
                e_capability.public_bytes().to_vec(),
            ),
        ];
        let members_epoch2 = vec![
            member_payload(
                id_a,
                "00000000-0000-4000-8000-0000000000da",
                a_capability_pub,
            ),
            member_payload(
                id_b,
                "00000000-0000-4000-8000-0000000000db",
                b_capability_pub,
            ),
            member_payload(
                id_c,
                "00000000-0000-4000-8000-0000000000dc",
                c_capability_pub,
            ),
            member_payload(id_z, "00000000-0000-4000-8000-0000000000df", vec![]),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members_epoch1);
        let snap2 = snapshot_bytes(&root, 2, &members_epoch2);

        // B first (A's static hints need B's sockets). B serves fleet
        // inference (byzantion/4.2); A deliberately does NOT — its
        // query_pools arm must refuse `unexpected_op`.
        let b = seat(dir_b.path(), &root, &snap1, Some(b_seed), vec![], true).await;
        let a = seat(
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

        // gortyn/2.2 (C5): a LIVE seat's tag-98 report names its bound
        // sockets — the port a same-host peer dials it on.
        let b_report = tokio::time::timeout(PATIENCE, b.mesh_status.status())
            .await
            .unwrap()
            .unwrap();
        assert!(
            !b_report.bound_addrs.is_empty(),
            "a live seat reports at least one bound socket"
        );
        assert_eq!(
            b_report.bound_addrs,
            b.bound.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "field 10 is the transport's bound set, rendered ip:port as bound"
        );

        // A marker on B's chain so the happy path returns a recognizable
        // entry (any registered kind works; the payload names itself).
        b.kernel
            .audit
            .append(build_event(
                audit_proto::MeshStoaRequestedPayload {
                    audience_device_uuid: "marker".to_string(),
                    op: "query_audit".to_string(),
                },
                None,
                None,
                None,
                None,
            ))
            .await
            .unwrap();

        let a_chain_before = chain_fingerprint(&full_chain(&a.kernel).await);
        let on_behalf_of = uuid::Uuid::from_u128(42).to_string();

        // ---- The happy path: A → B, origin-tagged, both chains right ----
        let grant = encode_delegated_grant(&CapabilityGrant::SystemMetadata).unwrap();
        let reply = tokio::time::timeout(
            PATIENCE,
            a.dialer.query_peer_audit(
                "00000000-0000-4000-8000-0000000000db".to_string(),
                grant.clone(),
                on_behalf_of.clone(),
                None,
                0,
                String::new(),
            ),
        )
        .await
        .expect("outbound stoa timed out")
        .expect("the two-member happy path must serve");
        assert_eq!(
            reply.origin_device_uuid,
            "00000000-0000-4000-8000-0000000000db"
        );
        assert!(
            reply
                .entries
                .iter()
                .any(|e| e.event_kind == "mesh.stoa_requested"),
            "the marker entry travels verbatim"
        );

        // The serving chain: mesh.stoa_served with all-None actors and the
        // FleetPeer payload attribution.
        let b_chain = full_chain(&b.kernel).await;
        let served: Vec<_> = b_chain
            .iter()
            .filter(|e| e.event_kind == "mesh.stoa_served")
            .collect();
        assert_eq!(served.len(), 1);
        let e = served[0];
        assert!(
            e.actor_user.is_none() && e.actor_session.is_none(),
            "None BY DESIGN"
        );
        let payload = audit_proto::MeshStoaServedPayload::decode(e.payload.as_slice()).unwrap();
        assert_eq!(
            payload.issuer_device_uuid,
            "00000000-0000-4000-8000-0000000000da"
        );
        assert_eq!(payload.issuer_endpoint_id, hex(&a.local_id));
        assert_eq!(payload.on_behalf_of_session, on_behalf_of);
        assert_eq!(payload.op, "query_audit");
        assert_eq!(payload.entries_returned as usize, reply.entries.len());

        // The aggregation rule: A's chain is byte-unaffected — no foreign
        // entry persisted, no local write from the dialer path. (The
        // genesis entry at sequence 0 is migration-seeded with the same id
        // on every store — exclude it from the foreign-id check.)
        let a_chain_after = full_chain(&a.kernel).await;
        assert_eq!(a_chain_before, chain_fingerprint(&a_chain_after));
        let b_ids: std::collections::HashSet<String> = b_chain
            .iter()
            .filter(|e| e.sequence > 0)
            .map(|e| e.id.to_string())
            .collect();
        assert!(
            a_chain_after
                .iter()
                .all(|e| !b_ids.contains(&e.id.to_string())),
            "foreign entries are never persisted locally"
        );
        let verify = a.kernel.audit.verify_chain(false).await.unwrap();
        assert!(verify.valid);

        // An absent cursor and an explicit zero are distinct on the peer
        // path too. With a one-entry page the first request returns genesis;
        // feeding its sequence back must advance instead of repeating it.
        let genesis_page = a
            .dialer
            .query_peer_audit(
                "00000000-0000-4000-8000-0000000000db".to_string(),
                grant.clone(),
                on_behalf_of.clone(),
                None,
                1,
                String::new(),
            )
            .await
            .unwrap();
        assert_eq!(genesis_page.entries.len(), 1);
        assert_eq!(genesis_page.entries[0].sequence, 0);
        let next_page = a
            .dialer
            .query_peer_audit(
                "00000000-0000-4000-8000-0000000000db".to_string(),
                grant.clone(),
                on_behalf_of.clone(),
                Some(0),
                1,
                String::new(),
            )
            .await
            .unwrap();
        assert_eq!(next_page.entries.len(), 1);
        assert!(next_page.entries[0].sequence > 0);

        // ---- query_pools (byzantion/4.2): the pull round-trip + the
        // allowlist projection + the coalesced serving audit ----
        // Seed B's registry through the real write surfaces: one Local
        // backend with a routable pool, one Hosted backend with a pool
        // that must NEVER cross a node boundary.
        {
            use proxenos_pools::registry::ProbedPool;
            use proxenos_pools::{
                Acceleration, BackendConfig, BackendKind, BackendManagement, BatchBehavior,
                ConcurrencyProfile, CostVector, ModelFacts, PagingPolicy, Residency,
                SovereigntyClass, TrustClassIsolation,
            };
            let registry = b.kernel.pool_registry.as_ref().unwrap();
            // register_backend is operator-attributed and
            // audit_entries.actor_session has an FK to sessions(id) — seed a
            // real session on B (the pools registry-test fixture idiom).
            let actor = seed_session(b._store.pool()).await;
            let config = |kind, paging, sovereignty, url: &str| BackendConfig {
                node: proxenos_types::NodeId::local(),
                kind,
                paging_policy: paging,
                endpoint_url: url.to_string(),
                memory_ceiling_bytes: None,
                concurrency_budget: 2,
                concurrency_profile: ConcurrencyProfile::ConcurrentOk,
                batch_behavior: BatchBehavior::Neutral,
                sovereignty_default: sovereignty,
                trust_class_isolation: TrustClassIsolation::Shared,
                backend_management: BackendManagement::External,
                credential: None,
                model_filter: vec![],
            };
            let base = config(
                BackendKind::LmStudio,
                PagingPolicy::DemandPaged,
                SovereigntyClass::Local,
                "http://127.0.0.1:1234/v1",
            );
            let hosted = config(
                BackendKind::Anthropic,
                PagingPolicy::Hosted,
                SovereigntyClass::HostedTrusted,
                "https://api.anthropic.com/v1",
            );
            let probed = |backend, model: &str| ProbedPool {
                backend_instance: backend,
                model_variant_id: model.to_string(),
                serving_variant: None,
                model_facts: ModelFacts {
                    total_params: None,
                    active_params: None,
                    context_window: Some(32_768),
                    modality: vec![],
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
                residency: Residency::Evictable,
                effective_throughput: None,
            };
            let local_backend = registry.register_backend(base, actor).await.unwrap();
            registry
                .record_backend_probe(&local_backend, true, None, None)
                .await
                .unwrap();
            registry
                .upsert_pool_from_probe(probed(local_backend, "odin-model"))
                .await
                .unwrap();
            let hosted_backend = registry.register_backend(hosted, actor).await.unwrap();
            registry
                .record_backend_probe(&hosted_backend, true, None, None)
                .await
                .unwrap();
            registry
                .upsert_pool_from_probe(probed(hosted_backend, "hosted-model"))
                .await
                .unwrap();
        }
        let pool_grant = encode_delegated_grant(&CapabilityGrant::PoolManage).unwrap();
        let nil_session = uuid::Uuid::nil().to_string();
        let pools_reply = tokio::time::timeout(
            PATIENCE,
            a.client.query_peer_pools(
                "00000000-0000-4000-8000-0000000000db".to_string(),
                pool_grant.clone(),
                nil_session.clone(),
            ),
        )
        .await
        .expect("outbound query_pools timed out")
        .expect("B serves inference; the pull must succeed");
        assert_eq!(
            pools_reply.origin_device_uuid,
            "00000000-0000-4000-8000-0000000000db"
        );
        // The allowlist projection: the Local backend + its pool cross; the
        // hosted pair is excluded STRUCTURALLY (cross_node_view() -> None,
        // and CrossNodeBackendViewProto has no endpoint_url field to leak
        // — absence BY TYPE, not by filtering).
        assert_eq!(pools_reply.views.len(), 1);
        assert_eq!(pools_reply.pools.len(), 1);
        assert_eq!(pools_reply.pools[0].model_variant_id, "odin-model");
        assert_eq!(
            pools_reply.views[0].id,
            pools_reply.pools[0].backend_instance
        );
        // A second pull serves again but audits NOTHING new: the serving
        // audit is coalesced per (peer, boot).
        let second = tokio::time::timeout(
            PATIENCE,
            a.client.query_peer_pools(
                "00000000-0000-4000-8000-0000000000db".to_string(),
                pool_grant.clone(),
                nil_session.clone(),
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(second.pools.len(), 1);
        let b_chain_now = full_chain(&b.kernel).await;
        let pools_served: Vec<audit_proto::MeshStoaServedPayload> = b_chain_now
            .iter()
            .filter(|e| e.event_kind == "mesh.stoa_served")
            .map(|e| audit_proto::MeshStoaServedPayload::decode(e.payload.as_slice()).unwrap())
            .filter(|p| p.op == "query_pools")
            .collect();
        assert_eq!(
            pools_served.len(),
            1,
            "exactly ONE mesh.stoa_served{{op=query_pools}} per (peer, boot)"
        );
        assert_eq!(
            pools_served[0].issuer_device_uuid,
            "00000000-0000-4000-8000-0000000000da"
        );
        assert_eq!(pools_served[0].on_behalf_of_session, nil_session);
        assert_eq!(pools_served[0].entries_returned, 0);
        assert_eq!(pools_served[0].views_returned, 1);
        assert_eq!(pools_served[0].pools_returned, 1);
        assert!(
            b_chain_now
                .iter()
                .filter(|e| e.event_kind == "mesh.stoa_served")
                .all(|e| e.actor_user.is_none() && e.actor_session.is_none()),
            "all-None actors BY DESIGN on every served record"
        );

        // ---- The refusal arms, presented by live member C ----
        let c_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let c_transport = Arc::new(
            proxenos_mesh::endpoint::bind_endpoint_local(
                &c_key,
                vec![proxenos_mesh::STOA_ALPN.to_vec()],
                c_set,
            )
            .await
            .unwrap()
            .0,
        );
        let c_conn: Arc<dyn proxenos_ipc::MeshConn> = tokio::time::timeout(
            PATIENCE,
            c_transport.dial_for_test(id_b, &b.bound, proxenos_mesh::STOA_ALPN),
        )
        .await
        .expect("c dial timed out")
        .expect("member C must be admitted");

        let a_key = CapabilityKey::from_seed(&a_seed);
        let now = now_unix();
        let mint = |key: &CapabilityKey,
                    issuer: &str,
                    audience: &str,
                    grant: Vec<u8>,
                    issued: u64,
                    expires: u64| {
            mint_envelope(
                key,
                proxenos_mesh_cert::CapabilityEnvelopePayload {
                    format_version: 0,
                    grant_payload: grant,
                    issuer_device_uuid: issuer.to_string(),
                    audience_device_uuid: audience.to_string(),
                    issued_at_unix: issued,
                    expires_at_unix: expires,
                    on_behalf_of_session: uuid::Uuid::from_u128(7).to_string(),
                },
            )
            .unwrap()
        };

        // audience-mismatch: minted for dev-a, presented to B.
        let env = mint(
            &a_key,
            "00000000-0000-4000-8000-0000000000da",
            "00000000-0000-4000-8000-0000000000da",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "audience_mismatch");

        // expired: a window entirely in the past.
        let env = mint(
            &a_key,
            "00000000-0000-4000-8000-0000000000da",
            "00000000-0000-4000-8000-0000000000db",
            grant.clone(),
            now - 7200,
            now - 3600,
        );
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "expired");

        // keyless issuer: dev-z's cert has an empty capability slot.
        let env = mint(
            &a_key,
            "00000000-0000-4000-8000-0000000000df",
            "00000000-0000-4000-8000-0000000000db",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "issuer_has_no_capability_key");

        // bad signature: a valid envelope with a tampered sig.
        let mut env = mint(
            &a_key,
            "00000000-0000-4000-8000-0000000000da",
            "00000000-0000-4000-8000-0000000000db",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        env.sig[0] ^= 0xff;
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "bad_signature");

        // An issuer that is no device uuid: refused, and its row does not hold the text.
        let claim = "x".repeat(100_000);
        let env = mint(
            &a_key,
            &claim,
            "00000000-0000-4000-8000-0000000000db",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "unknown_issuer");
        let rows = full_chain(&b.kernel).await;
        let row = rows.last().unwrap();
        assert_eq!(row.event_kind, "mesh.envelope_denied");
        assert_eq!(
            audit_proto::MeshEnvelopeDeniedPayload::decode(row.payload.as_slice()).unwrap(),
            audit_proto::MeshEnvelopeDeniedPayload {
                reason: "unknown_issuer".into(),
                presenting_endpoint_id: hex(&id_c),
                issuer_device_uuid: String::new(),
                suppressed: 0,
            }
        );

        // clause 5, insufficient: cross-variant grants never dominate.
        let other = encode_delegated_grant(&CapabilityGrant::TaskManage).unwrap();
        let env = mint(
            &a_key,
            "00000000-0000-4000-8000-0000000000da",
            "00000000-0000-4000-8000-0000000000db",
            other,
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "insufficient_grant");

        // clause 5, refused kind: a rogue mint wrapping CapabilityIssue
        // (bypassing encode_delegated_grant) dies at the serving side.
        let smuggled =
            proxenos_capabilities::codec::encode_grant(&CapabilityGrant::CapabilityIssue);
        let env = mint(
            &a_key,
            "00000000-0000-4000-8000-0000000000da",
            "00000000-0000-4000-8000-0000000000db",
            smuggled,
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "refused_grant_kind");

        // unexpected op: a valid envelope with no operation.
        let env = mint(
            &a_key,
            "00000000-0000-4000-8000-0000000000da",
            "00000000-0000-4000-8000-0000000000db",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(env), None).await;
        assert_eq!(refused_reason(&resp), "unexpected_op");

        // missing envelope entirely.
        let resp = present(&c_conn, None, query_op()).await;
        assert_eq!(refused_reason(&resp), "malformed");

        // ---- The byzantion/4.2 query_pools refusal arms ----
        // An expired SHORT-TTL envelope (the exact fleet-view window,
        // lapsed): the pools op refuses `expired` like any other.
        let short_ttl = proxenos_mesh_cert::FLEET_VIEW_ENVELOPE_TTL_SECS;
        let env = mint(
            &a_key,
            "00000000-0000-4000-8000-0000000000da",
            "00000000-0000-4000-8000-0000000000db",
            encode_delegated_grant(&CapabilityGrant::PoolManage).unwrap(),
            now - short_ttl - 60,
            now - 60,
        );
        let resp = present(&c_conn, Some(env), pools_op()).await;
        assert_eq!(refused_reason(&resp), "expired");

        // Clause 5 is PER-OP: the audit-read grant wrapped around a pools
        // op never dominates PoolManage.
        let env = mint(
            &a_key,
            "00000000-0000-4000-8000-0000000000da",
            "00000000-0000-4000-8000-0000000000db",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(env), pools_op()).await;
        assert_eq!(refused_reason(&resp), "insufficient_grant");

        // A seat's proof on proxenos/keryx/1 opens neither op.
        for op in [query_op(), pools_op()] {
            let env = mint(
                &a_key,
                "00000000-0000-4000-8000-0000000000da",
                "00000000-0000-4000-8000-0000000000db",
                encode_delegated_grant(&CapabilityGrant::Keryx).unwrap(),
                now - 60,
                now + 3600,
            );
            let resp = present(&c_conn, Some(env), op).await;
            assert_eq!(refused_reason(&resp), "insufficient_grant");
        }

        // An UNSERVING seat (A: serve_inference=false): a valid PoolManage
        // envelope still refuses `unexpected_op` — an unserved op IS an
        // unexpected op on this seat — and the denial audits on A's chain.
        let ca_conn: Arc<dyn proxenos_ipc::MeshConn> = tokio::time::timeout(
            PATIENCE,
            c_transport.dial_for_test(a.local_id, &a.bound, proxenos_mesh::STOA_ALPN),
        )
        .await
        .expect("c dial to a timed out")
        .expect("member C must be admitted at A");
        let b_key = CapabilityKey::from_seed(&b_seed);
        let env = mint(
            &b_key,
            "00000000-0000-4000-8000-0000000000db",
            "00000000-0000-4000-8000-0000000000da",
            encode_delegated_grant(&CapabilityGrant::PoolManage).unwrap(),
            now - 60,
            now + 3600,
        );
        let resp = present(&ca_conn, Some(env), pools_op()).await;
        assert_eq!(refused_reason(&resp), "unexpected_op");
        let a_denied: Vec<audit_proto::MeshEnvelopeDeniedPayload> = full_chain(&a.kernel)
            .await
            .iter()
            .filter(|e| e.event_kind == "mesh.envelope_denied")
            .map(|e| audit_proto::MeshEnvelopeDeniedPayload::decode(e.payload.as_slice()).unwrap())
            .collect();
        assert!(
            a_denied.iter().any(|d| d.reason == "unexpected_op"
                && d.issuer_device_uuid == "00000000-0000-4000-8000-0000000000db"),
            "the unserving seat audits the pools-op denial"
        );

        // ---- revoked-issuer-after-install (clause (v) rides clause 2) ----
        // dev-e's envelope verifies under epoch 1 (served), then dies the
        // moment B installs epoch 2 — no new machinery, the same lookup.
        let e_env = mint(
            &e_capability,
            "00000000-0000-4000-8000-0000000000de",
            "00000000-0000-4000-8000-0000000000db",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(e_env.clone()), query_op()).await;
        assert!(
            matches!(resp.body, Some(stoa_response::Body::QueryAudit(_))),
            "dev-e is a valid issuer under epoch 1"
        );
        std::fs::write(dir_b.path().join("snapshot.bin"), &snap2).unwrap();
        let deadline = std::time::Instant::now() + PATIENCE;
        loop {
            let resp = present(&c_conn, Some(e_env.clone()), query_op()).await;
            match resp.body {
                Some(stoa_response::Body::Refused(r)) => {
                    assert_eq!(r.reason, "unknown_issuer");
                    break;
                }
                Some(stoa_response::Body::QueryAudit(_))
                    if std::time::Instant::now() < deadline =>
                {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                other => panic!("expected unknown_issuer before the deadline, got {other:?}"),
            }
        }

        // Every refusal arm audited mesh.envelope_denied on B's chain with
        // the named reason and the presenting endpoint.
        let b_chain = full_chain(&b.kernel).await;
        let denied: Vec<audit_proto::MeshEnvelopeDeniedPayload> = b_chain
            .iter()
            .filter(|e| e.event_kind == "mesh.envelope_denied")
            .map(|e| audit_proto::MeshEnvelopeDeniedPayload::decode(e.payload.as_slice()).unwrap())
            .collect();
        for reason in [
            "audience_mismatch",
            "expired",
            "issuer_has_no_capability_key",
            "bad_signature",
            "insufficient_grant",
            "refused_grant_kind",
            "unexpected_op",
            "malformed",
            "unknown_issuer",
        ] {
            assert!(
                denied
                    .iter()
                    .any(|d| d.reason == reason && d.presenting_endpoint_id == hex(&id_c)),
                "missing mesh.envelope_denied for {reason}"
            );
        }
        // All-None actors on every denial (foreign principals never touch
        // the actor columns).
        assert!(
            b_chain
                .iter()
                .filter(|e| e.event_kind == "mesh.envelope_denied")
                .all(|e| e.actor_user.is_none() && e.actor_session.is_none())
        );

        // ---- non-member admission refusal (before any stoa byte) ----
        let d_dir = tempfile::tempdir().unwrap();
        let d_key = load_or_create_transport_key(&d_dir.path().join("transport.key")).unwrap();
        let d_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let d_transport = Arc::new(
            proxenos_mesh::endpoint::bind_endpoint_local(
                &d_key,
                vec![proxenos_mesh::STOA_ALPN.to_vec()],
                d_set,
            )
            .await
            .unwrap()
            .0,
        );
        let refused = tokio::time::timeout(
            PATIENCE,
            d_transport.dial_for_test(id_b, &b.bound, proxenos_mesh::STOA_ALPN),
        )
        .await;
        match refused {
            // Rejected during the dial itself.
            Ok(Err(_)) => {}
            // Admission rejection at after_handshake surfaces dial-side as
            // an immediately-closed connection (the accept side never
            // yields it — H1); either way, no application byte flows.
            Ok(Ok(conn)) => {
                let cause = tokio::time::timeout(PATIENCE, conn.closed())
                    .await
                    .expect("the rejected non-member connection must close promptly");
                if let proxenos_ipc::CloseCause::Peer { code, .. } = cause {
                    assert_eq!(code, u64::from(proxenos_mesh::CLOSE_ADMISSION_REJECT));
                }
            }
            Err(_) => panic!("a non-member stoa dial must not hang"),
        }

        // ---- The fleet puller (byzantion/4.2): pull → view → merge →
        // decide, coalesced requested audit, presence loss → PeerUnreachable
        // in a REAL dry-run ----
        use proxenos_routing::{
            DefaultScorer, FilterStage, PolicyPreset, RegistrySnapshot, RouteOutcome, RouteRequest,
            RouterState, decide,
        };
        let fleet_view = Arc::new(proxenos_pools::FleetView::new(Duration::from_secs(30)));
        let mut puller = crate::fleet::FleetPuller::new(
            a.status.clone(),
            a.client.clone(),
            fleet_view.clone(),
            a.kernel.audit.clone(),
        );
        // The harness has no coordinator, so the REAL enumeration path never
        // sees an `inference` directory flag — drive the pass core with a
        // fabricated status row (the recorded pass/pass_over split).
        let b_status = proxenos_mesh::PeerStatus {
            device_uuid: "00000000-0000-4000-8000-0000000000db".to_string(),
            endpoint_id: b.local_id,
            present: true,
            rtt_ms: Some(5.2),
            path_changes: 0,
            advertises_inference: true,
        };
        puller.pass_over(vec![b_status.clone()]).await;
        let slices = fleet_view.read(time::OffsetDateTime::now_utc());
        assert_eq!(slices.len(), 1, "the pull landed a slice");
        assert_eq!(
            slices[0].device_uuid,
            "00000000-0000-4000-8000-0000000000db"
        );
        assert!(slices[0].present);
        assert_eq!(slices[0].rtt_ms, Some(5));
        assert_eq!(slices[0].views.len(), 1, "the Local backend crossed");
        assert_eq!(slices[0].pools.len(), 1, "the hosted pool did NOT cross");
        assert_eq!(slices[0].pools[0].model_variant_id, "odin-model");
        // A second pass re-pulls but audits NOTHING new: mesh.stoa_requested
        // {op=query_pools} is coalesced per (peer, boot), all-None actors.
        puller.pass_over(vec![b_status.clone()]).await;
        let a_requested: Vec<_> = full_chain(&a.kernel)
            .await
            .into_iter()
            .filter(|e| e.event_kind == "mesh.stoa_requested")
            .filter(|e| {
                audit_proto::MeshStoaRequestedPayload::decode(e.payload.as_slice())
                    .map(|p| p.op == "query_pools")
                    .unwrap_or(false)
            })
            .collect();
        assert_eq!(
            a_requested.len(),
            1,
            "exactly ONE mesh.stoa_requested{{op=query_pools}} per (peer, boot)"
        );
        assert!(
            a_requested[0].actor_user.is_none() && a_requested[0].actor_session.is_none(),
            "the kernel-initiated puller rides all-None actors BY DESIGN"
        );

        // future/0194: B's backend goes down. The REAL projection still sends
        // its view, now `Unreachable`, but no pool (routable-only), and the
        // REAL pull's ingest turns that into a down-set entry — the
        // discriminator the endpoint's 503 reads. Then B recovers.
        {
            let registry = b.kernel.pool_registry.as_ref().unwrap();
            let local_backend = registry
                .list_backends()
                .await
                .unwrap()
                .into_iter()
                .find(|b| b.sovereignty_default == proxenos_pools::SovereigntyClass::Local)
                .unwrap()
                .id;
            registry
                .record_backend_probe(&local_backend, false, None, None)
                .await
                .unwrap();
            puller.pass_over(vec![b_status.clone()]).await;
            let slices = fleet_view.read(time::OffsetDateTime::now_utc());
            assert_eq!(
                slices[0].views.len(),
                1,
                "a down backend's view still crosses"
            );
            assert_eq!(
                slices[0].views[0].reachability,
                proxenos_pools::Reachability::Unreachable
            );
            assert!(slices[0].pools.is_empty(), "a down backend's pool does not");
            let down = fleet_view.down_backends_for("odin-model", time::OffsetDateTime::now_utc());
            assert_eq!(down.len(), 1);
            assert_eq!(down[0].device_uuid, "00000000-0000-4000-8000-0000000000db");
            assert!(down[0].peer_present);
            registry
                .record_backend_probe(&local_backend, true, None, None)
                .await
                .unwrap();
            puller.pass_over(vec![b_status.clone()]).await;
            assert!(
                fleet_view
                    .down_backends_for("odin-model", time::OffsetDateTime::now_utc())
                    .is_empty()
            );
        }
        // The merged snapshot routes the remote-only model.
        let route_request = RouteRequest {
            target: "odin-model".to_string(),
            allow_hosted: false,
            min_context: None,
            required_modality: None,
            api_flavor: None,
            policy_override: None,
            requestor: proxenos_types::Requestor::Kernel {
                reason: "fleet-view-test".to_string(),
            },
            prefill_decode_ratio: None,
            latency_budget_ms: None,
            request_bytes: None,
        };
        let mut snap = RegistrySnapshot::new(
            vec![],
            std::collections::HashMap::new(),
            std::collections::BTreeMap::new(),
            std::collections::BTreeMap::new(),
        );
        let _ = snap.merge_fleet(&fleet_view.read(time::OffsetDateTime::now_utc()));
        let out = decide(
            &route_request,
            &snap,
            &RouterState::new(),
            &DefaultScorer,
            PolicyPreset::PreferLocal,
        );
        let RouteOutcome::Decided(d) = out else {
            panic!("expected Decided over the merged fleet view, got {out:?}");
        };
        let origin = d.chain[0].origin.as_ref().expect("remote origin stamped");
        assert_eq!(origin.device_uuid, "00000000-0000-4000-8000-0000000000db");

        // Presence loss: B goes down; A's status surface loses dev-b; the
        // REAL pass() syncs the loss into the view; the merged dry-run
        // explains itself with the PeerUnreachable near-miss.
        b.token.cancel();
        b.run.await.unwrap();
        let deadline = std::time::Instant::now() + PATIENCE;
        loop {
            let peers = a.status.peers().await.unwrap();
            let b_present = peers
                .iter()
                .any(|p| p.device_uuid == "00000000-0000-4000-8000-0000000000db" && p.present);
            if !b_present {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "dev-b must drop from A's status surface"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        puller.pass().await; // the REAL enumeration path
        let slices = fleet_view.read(time::OffsetDateTime::now_utc());
        assert_eq!(slices.len(), 1, "presence loss never deletes the slice");
        assert!(!slices[0].present);
        let mut snap = RegistrySnapshot::new(
            vec![],
            std::collections::HashMap::new(),
            std::collections::BTreeMap::new(),
            std::collections::BTreeMap::new(),
        );
        let _ = snap.merge_fleet(&fleet_view.read(time::OffsetDateTime::now_utc()));
        let out = decide(
            &route_request,
            &snap,
            &RouterState::new(),
            &DefaultScorer,
            PolicyPreset::PreferLocal,
        );
        let RouteOutcome::NoEligible(n) = out else {
            panic!("expected NoEligible after presence loss, got {out:?}");
        };
        assert_eq!(n.near_misses.len(), 1);
        assert_eq!(n.near_misses[0].eliminated_by, FilterStage::PeerUnreachable);

        a.token.cancel();
        a.run.await.unwrap();
    }
}
