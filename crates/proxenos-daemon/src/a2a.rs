// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The daemon's two halves of the byzantion/3.2 mesh ingress:
//!
//! - [`KernelA2aHandler`] — the SERVING gate: the `proxenos-mesh`
//!   [`A2aHandler`] impl that wraps the kernel and runs the five-clause
//!   envelope contract per request (clauses 1–4 via
//!   [`proxenos_mesh::verify_envelope`] against the per-request snapshot of
//!   the CURRENT installed set; clause 5 via
//!   [`proxenos_kernel::a2a::enforce_envelope_grant`]), then the EXISTING
//!   query internals verbatim ([`Kernel::query_audit_wire`] —
//!   `MAX_QUERY_LIMIT` included). On pass it constructs
//!   [`Requestor::FleetPeer`] — the enum's first real construction site —
//!   and threads it into the `mesh.a2a_served` payload enrichment (the
//!   actor columns stay `None` BY DESIGN: no session is ever minted for a
//!   fleet peer). Every denial audits `mesh.envelope_denied` with the
//!   append-only reason.
//! - [`MeshPeerAuditDialer`] — the OUTBOUND seam: the kernel's
//!   [`PeerAuditDialer`] impl over the mesh supervisor's [`A2aClient`],
//!   installed into `Kernel::peer_audit` after mesh startup. Key presence
//!   is captured at wiring time (static per daemon run), so the dispatch
//!   arm refuses a keyless seat loudly — naming the keyfile — before any
//!   audit or dial.

use std::path::PathBuf;
use std::sync::Arc;

use prost::Message as _;
use proxenos_ipc::MeshId;
use proxenos_kernel::Kernel;
use proxenos_kernel::a2a::{PeerAuditDialer, PeerAuditError, PeerAuditReply};
use proxenos_mesh::a2a::{
    A2aCallError, A2aClient, A2aHandler, A2aQueryAuditResult, A2aRefused, A2aRequest, A2aResponse,
    a2a_request, a2a_response,
};
use proxenos_mesh::{AuthorizedSet, CapabilityEnvelopePayload, verify_envelope};
use proxenos_proto::audit as audit_proto;
use proxenos_types::{Requestor, SessionId};

use crate::mesh::hex;

/// The serving-side handler (see the module docs). Fail-closed everywhere:
/// verification failures, clause-5 refusals, unexpected ops, and even an
/// audit-append failure on the success path all refuse the request.
pub(crate) struct KernelA2aHandler {
    kernel: Arc<Kernel>,
    /// This seat's own endpoint id — the clause-4 resolution input: the
    /// envelope's audience must be THIS device (resolved through the
    /// installed set), which is what makes an envelope minted for another
    /// seat useless here (`audience_mismatch`).
    local_endpoint_id: MeshId,
}

impl KernelA2aHandler {
    pub(crate) fn new(kernel: Arc<Kernel>, local_endpoint_id: MeshId) -> Self {
        Self {
            kernel,
            local_endpoint_id,
        }
    }

    /// Refuse + audit `mesh.envelope_denied` (all-`None` actors — a foreign
    /// principal that failed verification is attributed only by
    /// observation: the TLS-verified presenting endpoint + the CLAIMED
    /// issuer when the payload decoded). An append failure here warns and
    /// still refuses — the refusal is already the fail-closed outcome.
    async fn deny(&self, peer: MeshId, issuer_claim: &str, reason: &str) -> A2aResponse {
        if let Err(e) = self
            .kernel
            .audit
            .append(proxenos_audit::build_event(
                audit_proto::MeshEnvelopeDeniedPayload {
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
            tracing::warn!(target: "mesh", error = %e, reason, "failed to audit mesh.envelope_denied");
        }
        refused(reason)
    }
}

fn refused(reason: &str) -> A2aResponse {
    A2aResponse {
        body: Some(a2a_response::Body::Refused(A2aRefused {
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
impl A2aHandler for KernelA2aHandler {
    async fn handle(&self, peer: MeshId, set: AuthorizedSet, request: A2aRequest) -> A2aResponse {
        // The CLAIMED issuer for denial attribution — decoded, NOT verified
        // ("" when the payload never decodes); the verified value replaces
        // it the moment clauses 1–4 pass.
        let issuer_claim = request
            .envelope
            .as_ref()
            .and_then(|e| CapabilityEnvelopePayload::decode(e.payload.as_slice()).ok())
            .map(|p| p.issuer_device_uuid)
            .unwrap_or_default();
        let Some(envelope) = request.envelope.as_ref() else {
            return self.deny(peer, "", "malformed").await;
        };
        // Clauses 1–4, fail-closed, against the CURRENT installed set.
        let verified = match verify_envelope(envelope, &self.local_endpoint_id, &set, now_unix()) {
            Ok(v) => v,
            Err(e) => return self.deny(peer, &issuer_claim, e.reason()).await,
        };
        // Clause 5: the wrapped grant decodes, is not CapabilityIssue, and
        // dominates the SAME grant the local gate demands.
        if let Err(reason) = proxenos_kernel::a2a::enforce_envelope_grant(
            verified.grant_payload(),
            &proxenos_capabilities::CapabilityGrant::SystemMetadata,
        ) {
            return self.deny(peer, verified.issuer_device_uuid(), reason).await;
        }
        let Some(a2a_request::Op::QueryAudit(query)) = request.op else {
            return self
                .deny(peer, verified.issuer_device_uuid(), "unexpected_op")
                .await;
        };
        // `on_behalf_of` is inside the signed payload (non-forgeable
        // attribution); a well-behaved mint always writes a session UUID,
        // so a non-UUID value is a malformed payload.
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

        // The EXISTING query internals, verbatim (the shared wire-shape
        // door — MAX_QUERY_LIMIT included).
        let response = match self
            .kernel
            .query_audit_wire(query.since_sequence, query.limit, query.event_kind_filter)
            .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(target: "mesh", error = %e, "a2a query internals failed");
                // An internal fault is NOT an envelope denial: no
                // mesh.envelope_denied, just the wire refusal.
                return refused("internal");
            }
        };
        // The origin tag — added at AGGREGATION time, never hashed into
        // entries. Clause 4 just resolved US as the audience in this set,
        // so the lookup cannot miss; refuse internal rather than panic.
        let Some(origin) = set.device_uuid_of(&self.local_endpoint_id) else {
            return refused("internal");
        };

        // mesh.a2a_served — the FleetPeer requestor rides these APPEND-ONLY
        // payload fields; the actor columns stay None BY DESIGN (reserved
        // for local principals). Fail closed: a request this consequential
        // is not served unaudited.
        let Requestor::FleetPeer {
            device_uuid,
            endpoint_id,
            on_behalf_of,
        } = &requestor
        else {
            unreachable!("constructed as FleetPeer above");
        };
        let served = audit_proto::MeshA2aServedPayload {
            issuer_device_uuid: device_uuid.clone(),
            issuer_endpoint_id: hex(endpoint_id),
            on_behalf_of_session: on_behalf_of.to_string(),
            op: "query_audit".to_string(),
            entries_returned: u32::try_from(response.entries.len()).unwrap_or(u32::MAX),
        };
        if let Err(e) = self
            .kernel
            .audit
            .append(proxenos_audit::build_event(served, None, None, None, None))
            .await
        {
            tracing::warn!(target: "mesh", error = %e, "failed to audit mesh.a2a_served; refusing");
            return refused("internal");
        }

        A2aResponse {
            body: Some(a2a_response::Body::QueryAudit(A2aQueryAuditResult {
                origin_device_uuid: origin.to_string(),
                response: Some(response),
            })),
        }
    }
}

/// The outbound seam (see the module docs).
pub(crate) struct MeshPeerAuditDialer {
    client: A2aClient,
    /// Capability-key presence, captured at wiring time — static per daemon
    /// run (the keyfile is read once at supervisor start, never reloaded).
    has_capability_key: bool,
    capability_key_path: PathBuf,
}

impl MeshPeerAuditDialer {
    pub(crate) fn new(
        client: A2aClient,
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
        since_sequence: u64,
        limit: u32,
        event_kind_filter: String,
    ) -> Result<PeerAuditReply, PeerAuditError> {
        let request = proxenos_proto::ipc::QueryAuditLogRequest {
            since_sequence,
            limit,
            event_kind_filter,
        };
        match self
            .client
            .query_peer_audit(peer_device_uuid, grant_payload, on_behalf_of, request)
            .await
        {
            Ok(result) => Ok(PeerAuditReply {
                origin_device_uuid: result.origin_device_uuid,
                entries: result.response.map(|r| r.entries).unwrap_or_default(),
            }),
            Err(e) => Err(map_call_error(e)),
        }
    }
}

/// Map the mesh-layer call error onto the kernel seam's vocabulary (the
/// dispatch arm maps THAT onto the eight wire codes).
fn map_call_error(e: A2aCallError) -> PeerAuditError {
    match e {
        A2aCallError::NoCapabilityKey { path } => PeerAuditError::NoCapabilityKey {
            path: path.display().to_string(),
        },
        A2aCallError::UnknownPeer(device) => PeerAuditError::UnknownPeer(device),
        A2aCallError::SelfNotInSet | A2aCallError::SupervisorStopped => {
            PeerAuditError::Unavailable(e.to_string())
        }
        A2aCallError::Unreachable(_) => PeerAuditError::Unavailable(e.to_string()),
        A2aCallError::Refused(reason) => PeerAuditError::Refused(reason),
        A2aCallError::Mint(_) | A2aCallError::Protocol(_) => {
            PeerAuditError::Internal(e.to_string())
        }
    }
}

// The hermetic two-seat a2a e2e (the PRD 3.2 mesh-lane matrix): two full
// in-process seats (Store + SqliteAuditLog + Kernel + MeshSupervisor +
// handler + dialer) over real loopback iroh endpoints, software certs WITH
// capability keys, `AllowDevSoftware` stated — the M1.3/coord.rs full-loop
// idiom. Unit tests (not tests/*.rs) so the pub(crate) handler/dialer are
// reachable and no new test binary exists (the macOS binary-count rule).
#[cfg(test)]
mod tests {
    use super::*;

    use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog, build_event};
    use proxenos_capabilities::{
        CapabilityEngine, CapabilityEngineImpl, CapabilityGrant, default_templates,
    };
    use proxenos_credentials::backend::MemoryBackend;
    use proxenos_credentials::{Broker, BrokerImpl};
    use proxenos_identity::{IdentityStore, SqliteIdentityStore};
    use proxenos_kernel::a2a::encode_delegated_grant;
    use proxenos_mesh::a2a::a2a_response;
    use proxenos_mesh::coord::{read_frame, write_frame};
    use proxenos_mesh::{
        KeepaliveConfig, MeshConfig, MeshSupervisor, StaticPeer, VerifierPolicy,
        load_or_create_transport_key,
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
        root.sign_snapshot(epoch, &certs, &[]).encode_to_vec()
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
        let kernel = Arc::new(Kernel::new(
            identity,
            audit,
            capabilities,
            broker,
            None,
            None,
            None,
            None,
            Arc::new(proxenos_routing::RouterState::new()),
            adapters,
            resolver,
            proxenos_routing::PolicyPreset::PreferLocal,
            proxenos_types::NodeId::local(),
            "0.0.1-test",
        ));
        (kernel, store)
    }

    struct Seat {
        kernel: Arc<Kernel>,
        _store: Store,
        local_id: MeshId,
        dialer: MeshPeerAuditDialer,
        token: CancellationToken,
        run: tokio::task::JoinHandle<()>,
        bound: Vec<std::net::SocketAddr>,
    }

    /// Bring up one full seat: kernel + supervisor (handler configured, a2a
    /// bound) + dialer, mesh state under `dir`.
    async fn seat(
        dir: &Path,
        root: &MeshRoot,
        snapshot: &[u8],
        cap_seed: Option<[u8; 32]>,
        static_peers: Vec<StaticPeer>,
    ) -> Seat {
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
        }
        let (kernel, store) = build_kernel(dir).await;
        let transport_key_path = mesh_dir.join("transport.key");
        // The main.rs wiring idiom: pre-load the transport key for the
        // handler's clause-4 endpoint; start() re-reads it idempotently.
        let local_id = load_or_create_transport_key(&transport_key_path)
            .unwrap()
            .endpoint_id();
        let cfg = MeshConfig {
            root_pub_path: dir.join("root-pub.sec1"),
            snapshot_path: dir.join("snapshot.bin"),
            transport_key_path,
            capability_key_path: cap_path.clone(),
            policy: VerifierPolicy::AllowDevSoftware,
            relay_urls: vec![],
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
            a2a_handler: Some(Arc::new(KernelA2aHandler::new(kernel.clone(), local_id))),
        };
        let supervisor = MeshSupervisor::start(cfg).await.unwrap();
        let dialer = MeshPeerAuditDialer::new(
            supervisor.a2a_client(),
            supervisor.capability_key().is_some(),
            cap_path,
        );
        let bound = supervisor.bound_sockets();
        let token = CancellationToken::new();
        let run = tokio::spawn(supervisor.run(token.clone()));
        Seat {
            kernel,
            _store: store,
            local_id,
            dialer,
            token,
            run,
            bound,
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

    /// One hand-crafted a2a request over an open stream: envelope + op.
    async fn present(
        conn: &Arc<dyn proxenos_ipc::MeshConn>,
        envelope: Option<CapabilityEnvelope>,
        op: Option<proxenos_mesh::a2a::a2a_request::Op>,
    ) -> A2aResponse {
        let mut stream = conn.open_stream().await.unwrap();
        let frame = A2aRequest { envelope, op };
        write_frame(&mut stream, &frame).await.unwrap();
        tokio::time::timeout(PATIENCE, read_frame(&mut stream))
            .await
            .expect("a2a response timed out")
            .unwrap()
    }

    fn query_op() -> Option<proxenos_mesh::a2a::a2a_request::Op> {
        Some(proxenos_mesh::a2a::a2a_request::Op::QueryAudit(
            proxenos_proto::ipc::QueryAuditLogRequest::default(),
        ))
    }

    fn refused_reason(resp: &A2aResponse) -> &str {
        match &resp.body {
            Some(a2a_response::Body::Refused(r)) => &r.reason,
            other => panic!("expected a refusal, got {other:?}"),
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
        let members_epoch1 = vec![
            member_payload(id_a, "dev-a", a_capability_pub.clone()),
            member_payload(id_b, "dev-b", b_capability_pub.clone()),
            member_payload(id_c, "dev-c", vec![]),
            member_payload(id_e, "dev-e", e_capability.public_bytes().to_vec()),
        ];
        let members_epoch2 = vec![
            member_payload(id_a, "dev-a", a_capability_pub),
            member_payload(id_b, "dev-b", b_capability_pub),
            member_payload(id_c, "dev-c", vec![]),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members_epoch1);
        let snap2 = snapshot_bytes(&root, 2, &members_epoch2);

        // B first (A's static hints need B's sockets).
        let b = seat(dir_b.path(), &root, &snap1, Some(b_seed), vec![]).await;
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
        )
        .await;

        // A marker on B's chain so the happy path returns a recognizable
        // entry (any registered kind works; the payload names itself).
        b.kernel
            .audit
            .append(build_event(
                audit_proto::MeshA2aRequestedPayload {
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
                "dev-b".to_string(),
                grant.clone(),
                on_behalf_of.clone(),
                0,
                0,
                String::new(),
            ),
        )
        .await
        .expect("outbound a2a timed out")
        .expect("the two-member happy path must serve");
        assert_eq!(reply.origin_device_uuid, "dev-b");
        assert!(
            reply
                .entries
                .iter()
                .any(|e| e.event_kind == "mesh.a2a_requested"),
            "the marker entry travels verbatim"
        );

        // The serving chain: mesh.a2a_served with all-None actors and the
        // FleetPeer payload attribution.
        let b_chain = full_chain(&b.kernel).await;
        let served: Vec<_> = b_chain
            .iter()
            .filter(|e| e.event_kind == "mesh.a2a_served")
            .collect();
        assert_eq!(served.len(), 1);
        let e = served[0];
        assert!(
            e.actor_user.is_none() && e.actor_session.is_none(),
            "None BY DESIGN"
        );
        let payload = audit_proto::MeshA2aServedPayload::decode(e.payload.as_slice()).unwrap();
        assert_eq!(payload.issuer_device_uuid, "dev-a");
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

        // ---- The refusal arms, presented by live member C ----
        let c_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let c_transport = Arc::new(
            proxenos_mesh::endpoint::bind_endpoint_local(
                &c_key,
                vec![proxenos_mesh::A2A_ALPN.to_vec()],
                c_set,
            )
            .await
            .unwrap(),
        );
        use proxenos_ipc::MeshTransport as _;
        let c_conn: Arc<dyn proxenos_ipc::MeshConn> = Arc::from(
            tokio::time::timeout(
                PATIENCE,
                c_transport.dial(id_b, &b.bound, proxenos_mesh::A2A_ALPN),
            )
            .await
            .expect("c dial timed out")
            .expect("member C must be admitted"),
        );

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
            "dev-a",
            "dev-a",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "audience_mismatch");

        // expired: a window entirely in the past.
        let env = mint(
            &a_key,
            "dev-a",
            "dev-b",
            grant.clone(),
            now - 7200,
            now - 3600,
        );
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "expired");

        // keyless issuer: dev-c's cert has an empty capability slot.
        let env = mint(
            &a_key,
            "dev-c",
            "dev-b",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "issuer_has_no_capability_key");

        // bad signature: a valid envelope with a tampered sig.
        let mut env = mint(
            &a_key,
            "dev-a",
            "dev-b",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        env.sig[0] ^= 0xff;
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "bad_signature");

        // clause 5, insufficient: cross-variant grants never dominate.
        let other = encode_delegated_grant(&CapabilityGrant::TaskManage).unwrap();
        let env = mint(&a_key, "dev-a", "dev-b", other, now - 60, now + 3600);
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "insufficient_grant");

        // clause 5, refused kind: a rogue mint wrapping CapabilityIssue
        // (bypassing encode_delegated_grant) dies at the serving side.
        let smuggled =
            proxenos_capabilities::codec::encode_grant(&CapabilityGrant::CapabilityIssue);
        let env = mint(&a_key, "dev-a", "dev-b", smuggled, now - 60, now + 3600);
        let resp = present(&c_conn, Some(env), query_op()).await;
        assert_eq!(refused_reason(&resp), "refused_grant_kind");

        // unexpected op: a valid envelope with no operation.
        let env = mint(
            &a_key,
            "dev-a",
            "dev-b",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(env), None).await;
        assert_eq!(refused_reason(&resp), "unexpected_op");

        // missing envelope entirely.
        let resp = present(&c_conn, None, query_op()).await;
        assert_eq!(refused_reason(&resp), "malformed");

        // ---- revoked-issuer-after-install (clause (v) rides clause 2) ----
        // dev-e's envelope verifies under epoch 1 (served), then dies the
        // moment B installs epoch 2 — no new machinery, the same lookup.
        let e_env = mint(
            &e_capability,
            "dev-e",
            "dev-b",
            grant.clone(),
            now - 60,
            now + 3600,
        );
        let resp = present(&c_conn, Some(e_env.clone()), query_op()).await;
        assert!(
            matches!(resp.body, Some(a2a_response::Body::QueryAudit(_))),
            "dev-e is a valid issuer under epoch 1"
        );
        std::fs::write(dir_b.path().join("snapshot.bin"), &snap2).unwrap();
        let deadline = std::time::Instant::now() + PATIENCE;
        loop {
            let resp = present(&c_conn, Some(e_env.clone()), query_op()).await;
            match resp.body {
                Some(a2a_response::Body::Refused(r)) => {
                    assert_eq!(r.reason, "unknown_issuer");
                    break;
                }
                Some(a2a_response::Body::QueryAudit(_)) if std::time::Instant::now() < deadline => {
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

        // ---- non-member admission refusal (before any a2a byte) ----
        let d_dir = tempfile::tempdir().unwrap();
        let d_key = load_or_create_transport_key(&d_dir.path().join("transport.key")).unwrap();
        let d_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let d_transport = Arc::new(
            proxenos_mesh::endpoint::bind_endpoint_local(
                &d_key,
                vec![proxenos_mesh::A2A_ALPN.to_vec()],
                d_set,
            )
            .await
            .unwrap(),
        );
        let refused = tokio::time::timeout(
            PATIENCE,
            d_transport.dial(id_b, &b.bound, proxenos_mesh::A2A_ALPN),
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
            Err(_) => panic!("a non-member a2a dial must not hang"),
        }

        a.token.cancel();
        b.token.cancel();
        a.run.await.unwrap();
        b.run.await.unwrap();
    }
}
