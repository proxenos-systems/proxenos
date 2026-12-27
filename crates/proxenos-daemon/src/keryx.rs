// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon's half of `proxenos/keryx/1` (`future/0102`): it judges another
//! seat's proof, writes the row for a refused one, and says what this seat has.
//! The wire and its order are [`proxenos_mesh::keryx`]'s; both sides of an
//! exchange judge here.
//!
//! What a peer says of itself is the peer's text: nothing here logs it.

use std::sync::Arc;
use std::time::Duration;

use prost::Message as _;
use proxenos_audit::{AuditLog, build_event};
use proxenos_capabilities::CapabilityGrant;
use proxenos_ipc::MeshId;
use proxenos_kernel::seat_states::Outcome;
use proxenos_kernel::stoa::{encode_delegated_grant, enforce_envelope_grant};
use proxenos_kernel::{EnforcePosture, GrantPlane};
use proxenos_mesh::keryx::{Artifact, Heard, Posture, Standing, State};
use proxenos_mesh::{
    AuthorizedSet, CapabilityEnvelopePayload, KeryxHandler, SavedList, verify_envelope,
};
use proxenos_mesh_cert::CapabilityEnvelope;
use proxenos_proto::audit as audit_proto;

use crate::grants::SetRecord;
use crate::grants::refusal_budget::{RefusalBudget, RowVerdict};
use crate::keryx_task::{Asked, answered};
use crate::mesh::hex;

/// Rows for one seat's refused proofs in [`REFUSAL_WINDOW_SECS`]: enough to show that
/// the reason changed, and a seat that dials in a loop cannot fill the chain.
const REFUSAL_ROWS: u32 = 3;
const REFUSAL_WINDOW_SECS: u64 = 600;

/// The budget's one key here: the bound is on the seat, whatever the reasons.
const ONE_BUDGET: &str = "keryx";

/// Which of the seat's own doors other seats can use.
#[derive(Clone, Copy)]
pub(crate) struct Serves {
    pub(crate) ssh: bool,
    pub(crate) ssh_agent: bool,
}

pub(crate) struct KernelKeryxHandler {
    plane: Arc<GrantPlane>,
    sets: SetRecord,
    lists: SavedList,
    asked: Arc<Asked>,
    audit: Arc<dyn AuditLog>,
    local_endpoint_id: MeshId,
    serves: Serves,
    refusals: RefusalBudget,
    clock: fn() -> u64,
}

impl KernelKeryxHandler {
    pub(crate) fn new(
        plane: Arc<GrantPlane>,
        sets: SetRecord,
        lists: SavedList,
        asked: Arc<Asked>,
        audit: Arc<dyn AuditLog>,
        local_endpoint_id: MeshId,
        serves: Serves,
    ) -> Self {
        Self {
            plane,
            sets,
            lists,
            asked,
            audit,
            local_endpoint_id,
            serves,
            refusals: RefusalBudget::new(REFUSAL_ROWS, REFUSAL_WINDOW_SECS),
            clock: crate::grants::now_unix,
        }
    }

    /// Pin the clock (tests only).
    #[cfg(test)]
    pub(crate) fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    /// The envelope's own check does not ask who shows it, so the issuer is compared
    /// with the connection's peer here, before the grant: that somebody shows another
    /// seat's proof says more than what is in it.
    fn verdict(
        &self,
        peer: &MeshId,
        set: &AuthorizedSet,
        envelope: &CapabilityEnvelope,
        now: u64,
    ) -> Result<(), &'static str> {
        let proof =
            verify_envelope(envelope, &self.local_endpoint_id, set, now).map_err(|e| e.reason())?;
        if set.endpoint_of(proof.issuer_device_uuid()) != Some(*peer) {
            return Err("issuer_not_peer");
        }
        enforce_envelope_grant(proof.grant_payload(), &CapabilityGrant::Keryx)
    }

    /// The refusal's line, and its row while the seat's budget lasts. If the row cannot
    /// be written the proof stays refused, and the count that the row carried is in the
    /// line alone.
    async fn record_refusal(
        &self,
        peer: MeshId,
        envelope: &CapabilityEnvelope,
        reason: &'static str,
        now: u64,
    ) {
        let RowVerdict::Write { suppressed } = self.refusals.admit(peer, ONE_BUDGET, now) else {
            tracing::debug!(target: "mesh", peer = %hex(&peer), reason, "keryx proof refused");
            return;
        };
        tracing::warn!(target: "mesh", peer = %hex(&peer), reason, suppressed, "keryx proof refused");
        let claimed = CapabilityEnvelopePayload::decode(envelope.payload.as_slice())
            .map(|payload| payload.issuer_device_uuid)
            .unwrap_or_default();
        let row = audit_proto::MeshEnvelopeDeniedPayload {
            reason: reason.to_owned(),
            presenting_endpoint_id: hex(&peer),
            issuer_device_uuid: claimed,
            suppressed,
        };
        let event = build_event(row, None, None, None, None);
        if let Err(e) = self.audit.append(event).await {
            tracing::warn!(target: "mesh", error = %e, reason, "failed to audit mesh.envelope_denied");
        }
    }

    /// The set that decides here, by the clock and the rule that the verdicts use. A
    /// stale one refuses everything, saved or not. If none decides, the newest one that
    /// was refused or waits.
    fn grant_set(&self, now: u64) -> Option<Artifact> {
        let Some(set) = self.plane.installed() else {
            let held = self.sets.held_back()?;
            let standing = match held.refused {
                Some(_) => Standing::Refused,
                None => Standing::Waiting,
            };
            return Some(Artifact {
                reason: held.refused.unwrap_or_default().to_owned(),
                ..artifact(standing, held.seq, held.payload_sha256)
            });
        };
        let ceiling = self.plane.effective_staleness_secs(&set);
        let stale = proxenos_grants::set_freshness(set.issued_at_unix(), now, ceiling).stale;
        let standing = if stale {
            Standing::Stale
        } else if self.sets.is_saved(set.payload_sha256()) {
            Standing::InForce
        } else {
            Standing::NotSaved
        };
        Some(artifact(standing, set.seq(), set.payload_sha256()))
    }
}

/// The member list in force. Whether it is saved asks for proxd's own copy, also of a list
/// that the operator's file holds: that file can be replaced at any moment.
pub(crate) fn member_list(saved: &SavedList, set: &AuthorizedSet) -> Option<Artifact> {
    let payload = set.hashes()?.payload;
    let standing = if saved.holds(payload) {
        Standing::InForce
    } else {
        Standing::NotSaved
    };
    Some(artifact(standing, set.epoch(), payload))
}

fn artifact(standing: Standing, seq: u64, payload_sha256: [u8; 32]) -> Artifact {
    Artifact {
        standing: standing.into(),
        seq: Some(seq),
        payload_sha256: payload_sha256.to_vec(),
        reason: String::new(),
    }
}

#[async_trait::async_trait]
impl KeryxHandler for KernelKeryxHandler {
    fn grant(&self) -> Vec<u8> {
        encode_delegated_grant(&CapabilityGrant::Keryx).expect("only CapabilityIssue is refused")
    }

    async fn judge(
        &self,
        peer: MeshId,
        set: AuthorizedSet,
        envelope: CapabilityEnvelope,
    ) -> Result<(), &'static str> {
        let now = (self.clock)();
        let verdict = self.verdict(&peer, &set, &envelope, now);
        if let Err(reason) = verdict {
            self.record_refusal(peer, &envelope, reason, now).await;
            if let Some(key) = set.capability_pubkey_of(&peer) {
                self.asked.ended(peer, key, Outcome::ProofRefused(reason));
            }
        }
        verdict
    }

    async fn state(&self, _peer: MeshId, set: AuthorizedSet) -> State {
        let hashes = set.hashes();
        let posture = match self.plane.posture() {
            EnforcePosture::Off => Posture::Off,
            EnforcePosture::Audit => Posture::Audit,
            EnforcePosture::On => Posture::On,
        };
        State {
            root_sha256: hashes.map(|h| h.root.to_vec()).unwrap_or_default(),
            list: member_list(&self.lists, &set),
            set: self.grant_set((self.clock)()),
            posture: posture.into(),
            serves_ssh: Some(self.serves.ssh),
            serves_ssh_agent: Some(self.serves.ssh_agent),
            // Nothing hands a list or a set over yet.
            serves_signed_state: Some(false),
        }
    }

    async fn heard(&self, peer: MeshId, heard: Heard) {
        let how = match heard {
            Heard::State(state) => answered(&state),
            Heard::Refused(reason) => Outcome::OwnProofRefused(reason),
        };
        if let Some(key) = self.plane.membership().capability_pubkey_of(&peer) {
            self.asked.ended(peer, key, how);
        }
    }

    fn ask_again(&self, peer: MeshId, after: Duration) {
        self.asked.ask_again(peer, after);
    }
}

#[cfg(test)]
#[path = "keryx_tests.rs"]
pub(crate) mod tests;
