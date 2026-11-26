// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The fleet-view puller (byzantion/4.2): the kernel-initiated periodic
//! task that keeps this seat's RAM-only [`proxenos_pools::FleetView`]
//! current — presence-synced every pass, pools re-pulled from present
//! peers advertising the `inference` directory flag.
//!
//! One pass = enumerate peers through the supervisor's status surface
//! ([`proxenos_mesh::PeerStatusClient`] — loop-owned state leaves only as
//! point-in-time snapshots), pull each candidate over `query_pools`
//! (failure-isolated: one dead peer never stalls the pass), then sync
//! presence into the view (loss ⇒ slice not-present, never deleted; the
//! 2×-cadence staleness window is the backstop). The mint happens inside
//! the supervisor loop at `proxenos_mesh_cert::FLEET_VIEW_ENVELOPE_TTL_SECS`
//! (a plain reference — mesh-cert is only a dev-dep of this crate, so an
//! intra-doc link cannot resolve to it)
//! via the typed client method; `on_behalf_of` is the nil-UUID sentinel
//! (kernel work — no originating session exists).
//!
//! Audit: COALESCED `mesh.stoa_requested { op: query_pools }` — one record
//! per (peer, daemon boot), all-`None` actors BY DESIGN (the
//! `mesh.snapshot_*` precedent; the tag-96 real-actors rule is unchanged
//! for session-initiated ops) — appended BEFORE the dial (the tag-96
//! ordering) and re-attempted next pass if the append fails.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use proxenos_audit::AuditLog;
use proxenos_capabilities::CapabilityGrant;
use proxenos_kernel::stoa::{STOA_OP_QUERY_POOLS, encode_delegated_grant};
use proxenos_mesh::stoa::StoaClient;
use proxenos_mesh::{PeerStatus, PeerStatusClient};
use proxenos_pools::FleetView;
use proxenos_pools::codec::{proto_to_cross_node_view, proto_to_pool};
use proxenos_proto::audit as audit_proto;

pub(crate) struct FleetPuller {
    status: PeerStatusClient,
    stoa: StoaClient,
    view: Arc<FleetView>,
    audit: Arc<dyn AuditLog>,
    /// The per-(peer, boot) coalescing set for `mesh.stoa_requested
    /// {op=query_pools}` — in-memory, lost on restart: exactly the
    /// "(peer, boot)" key.
    requested: HashSet<String>,
}

impl FleetPuller {
    pub(crate) fn new(
        status: PeerStatusClient,
        stoa: StoaClient,
        view: Arc<FleetView>,
        audit: Arc<dyn AuditLog>,
    ) -> Self {
        Self {
            status,
            stoa,
            view,
            audit,
            requested: HashSet::new(),
        }
    }

    /// One puller pass over the LIVE supervisor state.
    pub(crate) async fn pass(&mut self) {
        match self.status.peers().await {
            Ok(peers) => self.pass_over(peers).await,
            // Only a shutdown race reaches here; the task exits with the
            // daemon.
            Err(e) => {
                tracing::debug!(target: "mesh", error = %e, "fleet puller status query failed")
            }
        }
    }

    /// The pass core over an explicit status snapshot (the mesh-lane tests
    /// drive this directly — the harness has no coordinator, so the real
    /// enumeration path never sees an `inference` directory flag there).
    pub(crate) async fn pass_over(&mut self, peers: Vec<PeerStatus>) {
        let present: HashMap<String, Option<u32>> = peers
            .iter()
            .filter(|p| p.present)
            .map(|p| (p.device_uuid.clone(), p.rtt_ms.map(round_rtt)))
            .collect();
        for peer in peers.iter().filter(|p| p.present && p.advertises_inference) {
            // Failure-isolated per peer: warn and continue; the slice ages
            // toward not-present under the staleness window if this keeps
            // failing.
            if let Err(reason) = self.pull_one(peer).await {
                tracing::warn!(target: "mesh", peer = %peer.device_uuid, error = %reason, "fleet-view pull failed");
            }
        }
        // Presence loss propagates within one pass; slices are never
        // deleted (the PeerUnreachable near-miss needs them visible).
        self.view.sync_presence(&present);
    }

    async fn pull_one(&mut self, peer: &PeerStatus) -> Result<(), String> {
        if !self.requested.contains(&peer.device_uuid) {
            let requested = audit_proto::MeshStoaRequestedPayload {
                audience_device_uuid: peer.device_uuid.clone(),
                op: STOA_OP_QUERY_POOLS.to_string(),
            };
            self.audit
                .append(proxenos_audit::build_event(
                    requested, None, None, None, None,
                ))
                .await
                .map_err(|e| format!("audit mesh.stoa_requested: {e}"))?;
            // Inserted only on append success: a failed append re-attempts
            // next pass — the delegation record precedes the dial.
            self.requested.insert(peer.device_uuid.clone());
        }
        let grant = encode_delegated_grant(&CapabilityGrant::PoolManage)
            .map_err(|e| format!("encode grant: {e}"))?;
        let reply = self
            .stoa
            .query_peer_pools(
                peer.device_uuid.clone(),
                grant,
                uuid::Uuid::nil().to_string(),
            )
            .await
            .map_err(|e| e.to_string())?;
        // The origin check: the responder's self-tag must be the peer we
        // dialed (the dial already resolved the device UUID against the
        // installed set — a mismatched tag is a misbehaving peer).
        if reply.origin_device_uuid != peer.device_uuid {
            return Err(format!(
                "origin mismatch: dialed {} but the reply claims {}",
                peer.device_uuid, reply.origin_device_uuid
            ));
        }
        // Row-wise decode, fail-closed: an undecodable row drops with a
        // warn and the rest of the slice still lands.
        let mut views = Vec::new();
        for v in reply.views {
            match proto_to_cross_node_view(v) {
                Ok(v) => views.push(v),
                Err(e) => {
                    tracing::warn!(target: "mesh", peer = %peer.device_uuid, error = %e, "dropping undecodable view row")
                }
            }
        }
        let mut pools = Vec::new();
        for p in reply.pools {
            match proto_to_pool(p) {
                Ok(p) => pools.push(p),
                Err(e) => {
                    tracing::warn!(target: "mesh", peer = %peer.device_uuid, error = %e, "dropping undecodable pool row")
                }
            }
        }
        let outcome = self.view.ingest(
            &peer.device_uuid,
            views,
            pools,
            peer.rtt_ms.map(round_rtt),
            time::OffsetDateTime::now_utc(),
        );
        if outcome.views_rejected > 0 || outcome.pools_dropped > 0 {
            // The serving side should never have projected these (ledger
            // entry 6's fail-closed pair) — a non-zero count is a
            // misbehaving peer, worth a look.
            tracing::warn!(
                target: "mesh",
                peer = %peer.device_uuid,
                views_rejected = outcome.views_rejected,
                pools_dropped = outcome.pools_dropped,
                "fleet-view ingest rejected rows"
            );
        }
        tracing::debug!(
            target: "mesh",
            peer = %peer.device_uuid,
            views = outcome.views_kept,
            pools = outcome.pools_kept,
            "fleet-view slice replaced"
        );
        Ok(())
    }
}

/// Advisory RTT for the view: transport-smoothed f64 milliseconds, rounded
/// and saturated into the wire's u32.
fn round_rtt(ms: f64) -> u32 {
    ms.round().clamp(0.0, u32::MAX as f64) as u32
}
