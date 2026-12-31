// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The kernel's stoa seams (byzantion/3.2 — the mesh ingress): the outbound
//! [`PeerAuditDialer`] trait the daemon implements over its mesh supervisor,
//! and the grant-side halves of the envelope contract that the mesh layers
//! deliberately cannot perform (they never decode grants):
//!
//! - [`encode_delegated_grant`] — the MINT-side half of the double refusal:
//!   envelopes never wrap `CapabilityIssue` (a remote peer cannot mint,
//!   issue, or delegate onward; `future/0006` is the recorded trigger for
//!   any remote-issuance design).
//! - [`enforce_envelope_grant`] — clause 5 of the five-clause contract, run
//!   by the serving handler on [`VerifiedEnvelope::grant_payload`] bytes
//!   after mesh-cert verified clauses 1–4: the wrapped grant decodes, is not
//!   `CapabilityIssue`, and dominates the operation's required grant under
//!   the canonical [`Attenuable`] order — the SAME order the local session
//!   gate uses, so the mesh ingress differs from the local path only in how
//!   the grant arrives and how the requestor is attributed.
//!
//! The clause-5 reason strings (`refused_grant_kind`, `insufficient_grant`,
//! and `malformed` for undecodable grant bytes — reusing the envelope
//! vocabulary's string) are APPEND-ONLY from birth: they are
//! `mesh.envelope_denied` payload vocabulary.
//!
//! [`VerifiedEnvelope::grant_payload`]: https://docs.rs/proxenos-mesh-cert

use async_trait::async_trait;
use proxenos_capabilities::{Attenuable, CapabilityGrant, codec};

/// The `op` string for the cross-node audit read — what the
/// `mesh.stoa_requested`/`mesh.stoa_served` payloads' `op` field carries. The
/// op-string vocabulary is APPEND-ONLY from birth (audit-payload row data);
/// the pin test below is its append guard.
pub const STOA_OP_QUERY_AUDIT: &str = "query_audit";

/// The `op` string for the fleet-view pool read (byzantion/4.2).
pub const STOA_OP_QUERY_POOLS: &str = "query_pools";

/// The daemon-installed handle to the RAM-only fleet view (byzantion/4.2):
/// set ONCE into [`crate::Kernel::fleet_view`] at startup (the `peer_audit`
/// OnceLock idiom — no constructor churn). The view itself is mesh-free
/// ([`proxenos_pools::FleetView`]) and exists on EVERY seat — empty when the
/// puller is off — so the tag-97 read always answers; only the routing
/// merge is config-gated.
pub struct FleetViewHandle {
    /// The shared store the daemon's puller writes and the snapshot-merge
    /// sites + tag 97 read.
    pub view: std::sync::Arc<proxenos_pools::FleetView>,
    /// `[mesh].use_fleet_inference`: gates the dry-run snapshot merge
    /// (tag 97 reads the view regardless).
    pub route_merge: bool,
}

/// The mesh-status read's source (byzantion/6.1, ADR 0021): implemented by
/// the daemon over the mesh supervisor's `MeshStatusClient` and installed
/// into [`crate::Kernel::mesh_status`] after mesh startup (the
/// [`PeerAuditDialer`] idiom — the kernel side stays mesh-free). The report
/// is the tag-98 wire body with `enabled = true`, assembled inside the
/// supervisor loop: RAM-only advisory, never dials, never mints, and
/// carries nothing about served coordinator traffic (the ADR 0020 ZDR
/// posture — no fetcher roster).
#[async_trait]
pub trait MeshStatusSource: Send + Sync {
    /// The seat's own point-in-time mesh-status report. The one failure is
    /// the supervisor being gone mid-shutdown — the dispatch arm maps it to
    /// the `unavailable` wire code (`message` rides the error text).
    async fn status(&self)
    -> Result<proxenos_proto::ipc::QueryMeshStatusResponse, MeshStatusError>;
}

/// Why a mesh-status read failed (see [`MeshStatusSource::status`]).
#[derive(Debug)]
pub struct MeshStatusError {
    /// The operator-facing message (rides the `unavailable` wire error).
    pub message: String,
}

/// The origin-tagged result of a cross-node audit read: the serving seat's
/// entries verbatim plus its device UUID — origin identity is added at
/// AGGREGATION time, never stamped into any entry hash (Amendment 03), and
/// the entries are NEVER persisted locally.
pub struct PeerAuditReply {
    /// The serving seat's device UUID.
    pub origin_device_uuid: String,
    /// The serving seat's entries, verbatim.
    pub entries: Vec<proxenos_proto::ipc::AuditEntry>,
    /// Whether rows follow, as the serving seat says; an older one does not.
    pub more: Option<bool>,
}

/// Why an outbound peer-audit call failed — the dispatch arm maps these onto
/// the eight wire error codes (no new codes, the standing rule):
/// `NoCapabilityKey`/`Unavailable` → `unavailable`, `UnknownPeer` →
/// `not_found`, `Refused` → `permission_denied`, `Internal` → `internal`.
#[derive(Debug)]
pub enum PeerAuditError {
    /// This seat has no capability signing key (the phase-3 rider's
    /// outbound-refusal posture); `path` names the keyfile to provision.
    NoCapabilityKey {
        /// The configured keyfile path, for the operator-facing message.
        path: String,
    },
    /// The named peer device is not in this seat's installed authorized set.
    UnknownPeer(String),
    /// The mesh/peer is unreachable (dial failure, timeout, supervisor
    /// stopped, or this seat has no cert in its own installed set).
    Unavailable(String),
    /// The serving seat refused (envelope denial or insufficient grant);
    /// carries the append-only denial reason.
    Refused(String),
    /// A structural fault (mint refusal, protocol violation).
    Internal(String),
}

/// The outbound stoa seam: implemented by the daemon over its mesh
/// supervisor's `StoaClient` and installed into [`crate::Kernel::peer_audit`]
/// after mesh startup. The kernel side stays mesh-free: no iroh, no
/// capability key — minting happens inside the mesh supervisor loop.
#[async_trait]
pub trait PeerAuditDialer: Send + Sync {
    /// The fast, static outbound-readiness check (capability-key presence is
    /// fixed per daemon run): lets the dispatch arm refuse loudly BEFORE
    /// auditing `mesh.stoa_requested`, so a keyless seat produces no phantom
    /// "delegation requested" record.
    fn outbound_ready(&self) -> Result<(), PeerAuditError>;

    /// The cross-node audit read: mint an envelope wrapping `grant_payload`
    /// (already pre-checked by [`encode_delegated_grant`]) on behalf of
    /// `on_behalf_of`, dial `peer_device_uuid` on `proxenos/stoa/1`, and
    /// return the origin-tagged result.
    async fn query_peer_audit(
        &self,
        peer_device_uuid: String,
        grant_payload: Vec<u8>,
        on_behalf_of: String,
        since_sequence: Option<u64>,
        limit: u32,
        event_kind_filter: String,
    ) -> Result<PeerAuditReply, PeerAuditError>;
}

/// Encode a grant for envelope delegation — the MINT-side half of the double
/// refusal: `CapabilityIssue` never crosses a node boundary. Every outbound
/// arm routes its grant through here (the pre-check the mesh-cert rustdoc
/// assigns to the daemon-side caller).
pub fn encode_delegated_grant(grant: &CapabilityGrant) -> Result<Vec<u8>, &'static str> {
    if matches!(grant, CapabilityGrant::CapabilityIssue) {
        return Err("refused_grant_kind");
    }
    Ok(codec::encode_grant(grant))
}

/// Clause 5 of the envelope contract (the serving side, after mesh-cert's
/// clauses 1–4): decode the wrapped grant (`malformed` on undecodable
/// bytes — the envelope vocabulary's string, reused), refuse
/// `CapabilityIssue` (`refused_grant_kind` — the VERIFY-side half of the
/// double refusal), and require `required ≤ wrapped` under the canonical
/// [`Attenuable`] order (`insufficient_grant`). The returned strings are
/// the append-only `mesh.envelope_denied` vocabulary.
pub fn enforce_envelope_grant(
    grant_payload: &[u8],
    required: &CapabilityGrant,
) -> Result<(), &'static str> {
    let wrapped = codec::decode_grant(grant_payload).map_err(|_| "malformed")?;
    if matches!(wrapped, CapabilityGrant::CapabilityIssue) {
        return Err("refused_grant_kind");
    }
    if !required.is_at_most_as_permissive_as(&wrapped) {
        return Err("insufficient_grant");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clause-5 table (the PRD 3.2 test matrix): CapabilityIssue refused
    /// on BOTH sides, insufficiency refused (cross-variant grants are never
    /// comparable), sufficiency passes (reflexivity), undecodable bytes are
    /// malformed.
    #[test]
    fn clause_5_table() {
        let required = CapabilityGrant::SystemMetadata;

        // Sufficient: the envelope wraps the SAME grant the local gate
        // demands (reflexivity under the canonical order).
        let ok = encode_delegated_grant(&CapabilityGrant::SystemMetadata).unwrap();
        assert!(enforce_envelope_grant(&ok, &required).is_ok());

        // CapabilityIssue: refused at ENCODE (the mint-side half) …
        assert_eq!(
            encode_delegated_grant(&CapabilityGrant::CapabilityIssue).unwrap_err(),
            "refused_grant_kind"
        );
        // … AND at VERIFY (the serving-side half), even when the bytes
        // arrive from a mint that skipped the pre-check.
        let smuggled = codec::encode_grant(&CapabilityGrant::CapabilityIssue);
        assert_eq!(
            enforce_envelope_grant(&smuggled, &required).unwrap_err(),
            "refused_grant_kind"
        );

        // Insufficient: a cross-variant grant is never comparable, so it
        // never dominates the required one.
        let other = encode_delegated_grant(&CapabilityGrant::TaskManage).unwrap();
        assert_eq!(
            enforce_envelope_grant(&other, &required).unwrap_err(),
            "insufficient_grant"
        );

        // Undecodable grant bytes: malformed (the reused envelope string).
        assert_eq!(
            enforce_envelope_grant(&[0xff, 0xff, 0xff], &required).unwrap_err(),
            "malformed"
        );
        assert_eq!(
            enforce_envelope_grant(&[], &required).unwrap_err(),
            "malformed"
        );
    }

    /// The clause-5 arm for the fleet-view op (byzantion/4.2): `PoolManage`
    /// wraps and dominates itself (unit variant, reflexive), and the
    /// query-audit grant never suffices for the pools op (cross-variant).
    #[test]
    fn clause_5_pool_manage_arm() {
        let required = CapabilityGrant::PoolManage;
        let ok = encode_delegated_grant(&CapabilityGrant::PoolManage).unwrap();
        assert!(enforce_envelope_grant(&ok, &required).is_ok());
        let other = encode_delegated_grant(&CapabilityGrant::SystemMetadata).unwrap();
        assert_eq!(
            enforce_envelope_grant(&other, &required).unwrap_err(),
            "insufficient_grant"
        );
    }

    /// future/0102: the grant inside a hand-over envelope opens no stoa op, and
    /// what opens a stoa op does not open the hand-over.
    #[test]
    fn clause_5_keryx_opens_no_stoa_op() {
        let keryx = encode_delegated_grant(&CapabilityGrant::Keryx).unwrap();
        for op in [CapabilityGrant::SystemMetadata, CapabilityGrant::PoolManage] {
            assert_eq!(
                enforce_envelope_grant(&keryx, &op).unwrap_err(),
                "insufficient_grant"
            );
            let other = encode_delegated_grant(&op).unwrap();
            assert_eq!(
                enforce_envelope_grant(&other, &CapabilityGrant::Keryx).unwrap_err(),
                "insufficient_grant"
            );
        }
        assert!(enforce_envelope_grant(&keryx, &CapabilityGrant::Keryx).is_ok());
    }

    /// The stoa op-string vocabulary is append-only: this pins the COMPLETE
    /// set. Growing it is an append here plus the proto `op`-field comment
    /// (`MeshStoaRequestedPayload`/`MeshStoaServedPayload`), never a rename.
    #[test]
    fn stoa_op_vocabulary_is_append_only() {
        assert_eq!(
            [STOA_OP_QUERY_AUDIT, STOA_OP_QUERY_POOLS],
            ["query_audit", "query_pools"]
        );
    }
}
