// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The relay-side membership gate + revocation complement (byzantion/1.1,
//! graduated from `spikes/iroh-mesh` at byzantion/2.1).
//!
//! [`MeshAccessControl`] implements iroh-relay's `AccessControl` trait backed
//! by the phone-rooted [`AuthorizedSet`] — relay admission = mesh membership,
//! the same trust logic the transport's `AdmissionHook` enforces at
//! `after_handshake`. **Never an open relay**: there is no allow-all path; a
//! relay with an empty set admits nobody.
//!
//! Its second job is the half the stock `iroh-relay` binary cannot do (its
//! config-native access modes are all connect-time-only): on a snapshot
//! refresh, [`MeshAccessControl::sweep`] diffs the installed set against the
//! LIVE connection registry (maintained via `on_connect`/`on_disconnect`)
//! and proactively disconnects every connection whose endpoint left the set,
//! via `Clients::disconnect` — the relay-side complement of H9's daemon-side
//! teardown that ADR 0015's Consequences require.
//!
//! The graduation adaptation (the ONE structural change from the spike): the
//! gate no longer owns its `AuthorizedSet` — it holds the process-wide shared
//! `Arc<RwLock<AuthorizedSet>>`, and the install door lives in the ONE gate
//! (`store::AgoraState::install`) both halves consume, so relay admission
//! and the coordinator half's served snapshot are in lockstep by
//! construction (the PRD's fork-1 rationale). The run loop sweeps this gate
//! on every install AND on a periodic tick.
//!
//! Every decision is appended as JSONL (the deployment-configurable
//! operational event stream — a strict-ZDR deployment ships it off-box or
//! disables it): `allow`, `deny`, `disconnect` (peer-initiated),
//! `revocation_disconnect`.
//!
//! **Hosted multi-tenant mode** (byzantion/10.2, ADR 0028): when constructed
//! with [`MeshAccessControl::with_entitlement`], admission generalizes to the
//! singular predicate — a valid `tier=paid` relay-voucher for a phone-rooted
//! mesh AND membership in that mesh's per-slot verified snapshot (the
//! [`crate::slots`] registry) — with a bounded warming window. The single-mesh
//! `authorized`/`live`/`sweep` path above is untouched and used verbatim when
//! `entitlement` is absent. The hosted kinds add `entitlement_deny` here (plus
//! the registry's `slot_created` / `slot_filled` / `warming_expired` /
//! `entitlement_disconnect` / `slot_pruned`), and the `allow`/`deny`/
//! `disconnect`/`revocation_disconnect` lines gain a `slot` attribution field.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use iroh::EndpointId;
use iroh_relay::server::clients::Clients;
use iroh_relay::server::{Access, AccessControl, ClientRequest, ConnectionId};
use proxenos_mesh_cert::{AuthorizedSet, VoucherError, decode_token, verify_voucher};

use crate::events::EventLog;
use crate::slots::SlotRegistry;

/// The AuthorizedSet-backed relay gate. See the module docs.
#[derive(Debug)]
pub struct MeshAccessControl {
    /// The process-wide shared set (single-mesh mode; see the module docs on
    /// the graduation adaptation). Unused when `entitlement` is `Some`. Never
    /// held across an await.
    authorized: Arc<RwLock<AuthorizedSet>>,
    /// Live relay connections: endpoint → its (possibly several) connection
    /// ids. Maintained by `on_connect`/`on_disconnect`; the sweep diffs
    /// against THIS (only live connections can need disconnecting). Unused when
    /// `entitlement` is `Some` (the per-slot registry owns hosted live state).
    live: Mutex<HashMap<[u8; 32], HashSet<ConnectionId>>>,
    events: Arc<EventLog>,
    /// Hosted multi-tenant admission (byzantion/10.2, ADR 0028). `Some` ⇒
    /// `on_connect` verifies a relay-voucher and gates on the per-slot registry;
    /// `None` ⇒ the single-mesh path above, byte-identical to pre-10.2.
    entitlement: Option<Entitlement>,
}

/// The hosted admission carrier — the pinned issuer keys + the slot registry.
#[derive(Debug)]
struct Entitlement {
    registry: Arc<SlotRegistry>,
    /// Pinned issuer SEC1 public keys; a voucher is admitted if ANY signed it.
    issuers: Vec<Vec<u8>>,
    warming_secs: u64,
}

impl MeshAccessControl {
    /// Gate against the shared `authorized` set; append events to
    /// `events_path` when given.
    pub fn new(authorized: Arc<RwLock<AuthorizedSet>>, events_path: Option<PathBuf>) -> Self {
        Self {
            authorized,
            live: Mutex::new(HashMap::new()),
            events: Arc::new(EventLog::new(events_path)),
            entitlement: None,
        }
    }

    /// The hosted multi-tenant gate (byzantion/10.2): admission is a valid
    /// `tier=paid` relay-voucher (signed by one of `issuers`) naming a
    /// phone-rooted mesh AND membership in that mesh's per-slot verified
    /// snapshot. The `events` sink is shared with the `registry` so all
    /// telemetry lands in one stream; the single-mesh `authorized`/`live` fields
    /// are vestigial in this mode.
    pub fn with_entitlement(
        events: Arc<EventLog>,
        registry: Arc<SlotRegistry>,
        issuers: Vec<Vec<u8>>,
        warming_secs: u64,
    ) -> Self {
        Self {
            authorized: Arc::new(RwLock::new(AuthorizedSet::default())),
            live: Mutex::new(HashMap::new()),
            events,
            entitlement: Some(Entitlement {
                registry,
                issuers,
                warming_secs,
            }),
        }
    }

    /// The snapshot epoch of the currently installed set.
    pub fn epoch(&self) -> u64 {
        self.authorized
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .epoch()
    }

    /// Endpoints with at least one live relay connection.
    pub fn live_endpoints(&self) -> Vec<[u8; 32]> {
        self.live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .copied()
            .collect()
    }

    /// Disconnect every live connection whose endpoint is not in the currently
    /// installed set, returning `(endpoint, found_a_live_conn)` per kill.
    ///
    /// Idempotent and cheap when nothing is revoked-live. The relay MUST call
    /// this on every poll tick, not only when the snapshot file changes: iroh
    /// registers a connection in `Clients` only *after* `on_connect` returns
    /// `Allow` and the accept completes, and `on_connect` reads membership
    /// then inserts into the live registry non-atomically — so a connection
    /// admitted against the old set in the instant a revoking snapshot lands
    /// is momentarily invisible to a change-triggered sweep (either not yet in
    /// the live map, or not yet in `Clients`). Re-sweeping every tick bounds
    /// that exposure to one `sweep_secs`, closing the race without holding the
    /// membership check under the live lock (which would tangle lock order
    /// with `revoked_live`). A connection torn down here leaves the live map
    /// via `on_disconnect`, so a steady state re-sweeps to a no-op.
    pub fn sweep(&self, clients: &Clients) -> Vec<([u8; 32], bool)> {
        let mut disconnected = Vec::new();
        for id in self.revoked_live() {
            let found = match EndpointId::from_bytes(&id) {
                Ok(endpoint) => clients.disconnect(endpoint, None),
                // A live-registry id that is not a valid key cannot exist (the
                // relay handshake proved it); record rather than panic.
                Err(_) => false,
            };
            self.events.emit(
                "revocation_disconnect",
                Some(id),
                None,
                Some(format!("found_live_conn={found}")),
            );
            disconnected.push((id, found));
        }
        disconnected
    }

    /// Live endpoints that are NOT in the installed set (the sweep's kill
    /// list). Pure bookkeeping diff, unit-testable without a relay.
    fn revoked_live(&self) -> Vec<[u8; 32]> {
        let set = self
            .authorized
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        self.live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .filter(|id| !set.contains(id))
            .copied()
            .collect()
    }

    /// The hosted admission decision (byzantion/10.2): token → decode → offline
    /// verify → purchase-gated slot + horizon ratchet → membership-or-warming.
    /// Everything here is synchronous (voucher verify is offline), so no lock is
    /// held across an await. The typed deny grammar is parsing-stable (the seat
    /// classifies by the `entitlement:` / `unauthorized:` prefix): a voucher
    /// failure is `entitlement: …` + an `entitlement_deny` event; a valid
    /// voucher whose endpoint is not a member is `unauthorized: …` + a `deny`
    /// event (the "AND membership" arm).
    fn admit_entitlement(
        &self,
        ent: &Entitlement,
        id: [u8; 32],
        cid: ConnectionId,
        request: &ClientRequest,
    ) -> Access {
        let now = crate::boot::now_unix();

        // 1. token present? (there is no `VoucherError` for absence — a
        //    10.2-level condition, before decode.)
        let Some(token) = request.auth_token() else {
            return self.entitlement_deny(id, cid, "missing voucher");
        };
        // 2. decode (base64url; only ever `Malformed`).
        let voucher = match decode_token(&token) {
            Ok(v) => v,
            Err(e) => {
                return self.entitlement_deny(
                    id,
                    cid,
                    &format!("invalid voucher ({})", e.reason()),
                );
            }
        };
        // 3. verify offline against the pinned issuers (tier=paid enforced here).
        let issuers: Vec<&[u8]> = ent.issuers.iter().map(Vec::as_slice).collect();
        let verified = match verify_voucher(&voucher, &issuers, now) {
            Ok(v) => v,
            Err(VoucherError::Expired) => {
                return self.entitlement_deny(id, cid, "voucher expired");
            }
            Err(e) => {
                return self.entitlement_deny(
                    id,
                    cid,
                    &format!("invalid voucher ({})", e.reason()),
                );
            }
        };

        // 4. purchase-gated slot registration + the per-slot horizon ratchet.
        let slot = ent.registry.get_or_create(verified.root_pub_sec1(), now);
        slot.ratchet(verified.expires_at_unix());

        // 5. admission = membership OR warming (the bounded provisional window).
        if slot.is_member(&id) || slot.is_warming(now, ent.warming_secs) {
            ent.registry.record_live(&slot, id, cid);
            self.events.emit_slot(
                "allow",
                Some(id),
                Some(cid),
                Some(slot.root_pub_hash()),
                None,
            );
            Access::Allow
        } else {
            // Valid paid voucher, filled slot, not a member — the membership arm.
            self.events.emit_slot(
                "deny",
                Some(id),
                Some(cid),
                Some(slot.root_pub_hash()),
                None,
            );
            Access::Deny {
                reason: Some("unauthorized: endpoint not in mesh membership".into()),
            }
        }
    }

    /// Emit an `entitlement_deny` (slot-less — no purchase-gated slot exists for
    /// an unverified voucher) and return the typed `entitlement:` wire deny.
    fn entitlement_deny(&self, id: [u8; 32], cid: ConnectionId, reason: &str) -> Access {
        self.events.emit_slot(
            "entitlement_deny",
            Some(id),
            Some(cid),
            None,
            Some(reason.to_string()),
        );
        Access::Deny {
            reason: Some(format!("entitlement: {reason}")),
        }
    }
}

impl AccessControl for MeshAccessControl {
    async fn on_connect(&self, request: &ClientRequest) -> Access {
        let id = *request.endpoint_id().as_bytes();
        if let Some(ent) = &self.entitlement {
            // Hosted multi-tenant mode — everything synchronous, no await.
            return self.admit_entitlement(ent, id, request.connection_id(), request);
        }
        // Single-mesh (entitlement absent) — byte-identical to pre-10.2.
        // Fail closed on a poisoned lock, like the transport AdmissionHook.
        let admitted = self
            .authorized
            .read()
            .map(|s| s.contains(&id))
            .unwrap_or(false);
        if admitted {
            self.live
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(id)
                .or_default()
                .insert(request.connection_id());
            self.events
                .emit("allow", Some(id), Some(request.connection_id()), None);
            Access::Allow
        } else {
            self.events
                .emit("deny", Some(id), Some(request.connection_id()), None);
            Access::Deny {
                reason: Some("unauthorized: endpoint not in mesh membership".into()),
            }
        }
    }

    fn on_disconnect(&self, endpoint_id: EndpointId, connection_id: ConnectionId) {
        let id = *endpoint_id.as_bytes();
        if let Some(ent) = &self.entitlement {
            // Hosted: the registry owns live state (conn → slot attribution).
            let slot = ent.registry.remove_live(connection_id);
            self.events
                .emit_slot("disconnect", Some(id), Some(connection_id), slot, None);
            return;
        }
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(conns) = live.get_mut(&id) {
            conns.remove(&connection_id);
            if conns.is_empty() {
                live.remove(&id);
            }
        }
        drop(live);
        self.events
            .emit("disconnect", Some(id), Some(connection_id), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    use proxenos_mesh_cert::{
        CertPayload, MeshRoot, RelayVoucherPayload, VOUCHER_TIER_PAID, VerifierPolicy,
        VoucherIssuerKey, encode_token, mint_voucher,
    };

    const NOW: u64 = 1_800_000_000;
    const WARMING: u64 = 120;
    const SLACK: u64 = 86_400;

    fn payload(id: [u8; 32], device: &str) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: NOW + 3600,
            format_version: 0, // stamped by mint
            capability_pubkey: vec![],
            transport_key_kind: 0, // stamped by mint
            not_before_unix: 0,
            key_provenance: 0,       // stamped by mint
            issuer_key_sec1: vec![], // stamped by mint
        }
    }

    /// A ClientRequest as the relay would build it post-handshake.
    fn request_for(id: [u8; 32]) -> ClientRequest {
        let endpoint = EndpointId::from_bytes(&id).expect("test ids are valid keys");
        let (parts, _) = http::Request::builder()
            .uri("/relay")
            .body(())
            .expect("static request")
            .into_parts();
        ClientRequest::new(
            endpoint,
            iroh_relay::http::ProtocolVersion::default(),
            parts,
        )
    }

    /// Valid Ed25519 public keys for tests (arbitrary bytes are not points on
    /// the curve; derive from real secrets).
    fn test_ids(n: usize) -> Vec<[u8; 32]> {
        (0..n)
            .map(|i| {
                let seed = [i as u8 + 1; 32];
                *iroh::SecretKey::from_bytes(&seed).public().as_bytes()
            })
            .collect()
    }

    /// Build a set the byzantion/1.2 way: sign a snapshot at `epoch` and
    /// rebuild through the verified path (software root → AllowDevSoftware).
    fn set_for(
        root: &MeshRoot,
        epoch: u64,
        members: &[([u8; 32], &str)],
        revoked: &[&str],
    ) -> AuthorizedSet {
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| root.mint(payload(*id, dev)).unwrap())
            .collect();
        let snapshot = root.sign_snapshot(epoch, &certs, revoked);
        AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap()
    }

    fn gate_for(set: AuthorizedSet) -> MeshAccessControl {
        MeshAccessControl::new(Arc::new(RwLock::new(set)), None)
    }

    fn shared_gate_for(set: AuthorizedSet) -> (Arc<RwLock<AuthorizedSet>>, MeshAccessControl) {
        let shared = Arc::new(RwLock::new(set));
        let gate = MeshAccessControl::new(shared.clone(), None);
        (shared, gate)
    }

    // --- Hosted (entitlement) helpers (byzantion/10.2) ---
    //
    // The entitlement path reads REAL wall-clock (`boot::now_unix`), so tokens
    // are minted relative to a `now` captured at the start of each test, and
    // filled slots are made via `seed_boot_slot` (pre-filled, never warms).

    fn issuer() -> VoucherIssuerKey {
        VoucherIssuerKey::from_seed(&[7u8; 32]).expect("valid P-256 scalar")
    }

    /// Mint + encode a token for `root`, valid `[now-60, now+valid_secs)`.
    fn token_for(iss: &VoucherIssuerKey, root: &MeshRoot, now: u64, valid_secs: u64) -> String {
        let voucher = mint_voucher(
            iss,
            RelayVoucherPayload {
                format_version: 0, // stamped by mint
                root_pub_sec1: root.root_public_sec1(),
                tier: VOUCHER_TIER_PAID,
                issued_at_unix: now.saturating_sub(60),
                expires_at_unix: now + valid_secs,
                issuer_key_id: vec![], // stamped by mint
            },
        )
        .expect("mint");
        encode_token(&voucher)
    }

    fn snapshot_bytes(root: &MeshRoot, epoch: u64, members: &[([u8; 32], &str)]) -> Vec<u8> {
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| root.mint(payload(*id, dev)).unwrap())
            .collect();
        root.sign_snapshot(epoch, &certs, &[]).encode_to_vec()
    }

    fn request_with_token(id: [u8; 32], token: Option<&str>) -> ClientRequest {
        let endpoint = EndpointId::from_bytes(&id).expect("valid key");
        let mut builder = http::Request::builder().uri("/relay");
        if let Some(t) = token {
            builder = builder.header(http::header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let (parts, _) = builder.body(()).expect("static request").into_parts();
        ClientRequest::new(
            endpoint,
            iroh_relay::http::ProtocolVersion::default(),
            parts,
        )
    }

    fn hosted_gate(issuers: &[Vec<u8>]) -> (Arc<SlotRegistry>, MeshAccessControl) {
        let events = Arc::new(EventLog::new(None));
        let registry = Arc::new(SlotRegistry::new(
            VerifierPolicy::AllowDevSoftware,
            WARMING,
            SLACK,
            events.clone(),
        ));
        let gate = MeshAccessControl::with_entitlement(
            events,
            registry.clone(),
            issuers.to_vec(),
            WARMING,
        );
        (registry, gate)
    }

    fn deny_reason(access: Access) -> String {
        match access {
            Access::Deny { reason } => reason.expect("a typed reason"),
            Access::Allow => panic!("expected Deny, got Allow"),
        }
    }

    #[tokio::test]
    async fn entitlement_deny_grammar_is_parsing_stable() {
        let iss = issuer();
        let (_reg, gate) = hosted_gate(&[iss.public_sec1()]);
        let member = test_ids(1)[0];
        let now = crate::boot::now_unix();
        let root = MeshRoot::generate();

        // Missing token.
        assert_eq!(
            deny_reason(gate.on_connect(&request_with_token(member, None)).await),
            "entitlement: missing voucher"
        );
        // Malformed token (not base64url / not a voucher).
        assert_eq!(
            deny_reason(
                gate.on_connect(&request_with_token(member, Some("!!!not-a-token!!!")))
                    .await
            ),
            "entitlement: invalid voucher (malformed)"
        );
        // Expired token.
        let expired = token_for(&iss, &root, now.saturating_sub(1000), 500); // expires ~now-500
        assert_eq!(
            deny_reason(
                gate.on_connect(&request_with_token(member, Some(&expired)))
                    .await
            ),
            "entitlement: voucher expired"
        );
        // Unknown issuer (pinned set does not contain the signer).
        let (_r2, gate2) = hosted_gate(&[VoucherIssuerKey::from_seed(&[9u8; 32])
            .unwrap()
            .public_sec1()]);
        let good = token_for(&iss, &root, now, 3600);
        assert_eq!(
            deny_reason(
                gate2
                    .on_connect(&request_with_token(member, Some(&good)))
                    .await
            ),
            "entitlement: invalid voucher (unknown_issuer)"
        );
    }

    #[tokio::test]
    async fn valid_voucher_admits_member_and_warming_denies_post_fill_nonmember() {
        let iss = issuer();
        let (reg, gate) = hosted_gate(&[iss.public_sec1()]);
        let idv = test_ids(2);
        let (member, stranger) = (idv[0], idv[1]);
        let root = MeshRoot::generate();
        let now = crate::boot::now_unix();
        let token = token_for(&iss, &root, now, 3600);

        // Empty slot ⇒ warming ⇒ a valid voucher admits ANY endpoint (bootstrap).
        assert!(matches!(
            gate.on_connect(&request_with_token(stranger, Some(&token)))
                .await,
            Access::Allow
        ));

        // Fill the slot (member only) via the boot seed — the SAME slot key, now
        // non-warming. get_or_create in on_connect returns this slot.
        reg.seed_boot_slot(
            &root.root_public_sec1(),
            &snapshot_bytes(&root, 1, &[(member, "dev-m")]),
            now,
        );
        // The member is admitted by membership.
        assert!(matches!(
            gate.on_connect(&request_with_token(member, Some(&token)))
                .await,
            Access::Allow
        ));
        // A non-member with a VALID voucher on a filled slot ⇒ the membership arm.
        assert_eq!(
            deny_reason(
                gate.on_connect(&request_with_token(stranger, Some(&token)))
                    .await
            ),
            "unauthorized: endpoint not in mesh membership"
        );
    }

    #[tokio::test]
    async fn no_exempt_boot_seeded_member_without_voucher_denies_typed() {
        // The no-exempt arm (ADR 0028 decision 7): a boot-seeded member still
        // needs a voucher — a voucher-less connect is denied typed.
        let iss = issuer();
        let (reg, gate) = hosted_gate(&[iss.public_sec1()]);
        let member = test_ids(1)[0];
        let root = MeshRoot::generate();
        let now = crate::boot::now_unix();
        reg.seed_boot_slot(
            &root.root_public_sec1(),
            &snapshot_bytes(&root, 1, &[(member, "dev-m")]),
            now,
        );

        // Member, no voucher ⇒ missing voucher (NOT admitted despite membership).
        assert_eq!(
            deny_reason(gate.on_connect(&request_with_token(member, None)).await),
            "entitlement: missing voucher"
        );
        // Member, valid voucher ⇒ admitted.
        let token = token_for(&iss, &root, now, 3600);
        assert!(matches!(
            gate.on_connect(&request_with_token(member, Some(&token)))
                .await,
            Access::Allow
        ));
    }

    #[tokio::test]
    async fn on_disconnect_attributes_to_the_owning_slot() {
        let iss = issuer();
        let (reg, gate) = hosted_gate(&[iss.public_sec1()]);
        let member = test_ids(1)[0];
        let root = MeshRoot::generate();
        let now = crate::boot::now_unix();
        let token = token_for(&iss, &root, now, 3600);

        let req = request_with_token(member, Some(&token));
        let cid = req.connection_id();
        assert!(matches!(gate.on_connect(&req).await, Access::Allow)); // warming admit

        // on_disconnect routes through the registry, clearing the slot's live
        // conn — so a direct remove afterward finds nothing.
        let endpoint = EndpointId::from_bytes(&member).unwrap();
        gate.on_disconnect(endpoint, cid);
        assert_eq!(
            reg.remove_live(cid),
            None,
            "on_disconnect already cleared it"
        );
    }

    #[tokio::test]
    async fn member_allowed_and_registered_nonmember_denied() {
        let ids = test_ids(2);
        let (member, stranger) = (ids[0], ids[1]);
        let root = MeshRoot::generate();
        let gate = gate_for(set_for(&root, 1, &[(member, "dev-a")], &[]));

        assert!(matches!(
            gate.on_connect(&request_for(member)).await,
            Access::Allow
        ));
        assert_eq!(gate.live_endpoints(), vec![member]);

        // No cert -> denied, never registered. There is no allow-all path.
        assert!(matches!(
            gate.on_connect(&request_for(stranger)).await,
            Access::Deny { .. }
        ));
        assert_eq!(gate.live_endpoints(), vec![member]);
    }

    #[tokio::test]
    async fn disconnect_unregisters_only_the_ended_connection() {
        let ids = test_ids(1);
        let member = ids[0];
        let root = MeshRoot::generate();
        let gate = gate_for(set_for(&root, 1, &[(member, "dev-a")], &[]));

        // The same endpoint holds two concurrent relay connections.
        let first = request_for(member);
        let second = request_for(member);
        gate.on_connect(&first).await;
        gate.on_connect(&second).await;
        assert_eq!(gate.live_endpoints(), vec![member]);

        let endpoint = EndpointId::from_bytes(&member).unwrap();
        gate.on_disconnect(endpoint, first.connection_id());
        assert_eq!(gate.live_endpoints(), vec![member]); // second still live
        gate.on_disconnect(endpoint, second.connection_id());
        assert!(gate.live_endpoints().is_empty());
    }

    #[tokio::test]
    async fn sweep_disconnects_exactly_the_revoked_live_endpoint() {
        let ids = test_ids(2);
        let (a, b) = (ids[0], ids[1]);
        let root = MeshRoot::generate();
        let members = [(a, "dev-a"), (b, "dev-b")];
        let (shared, gate) = shared_gate_for(set_for(&root, 1, &members, &[]));
        gate.on_connect(&request_for(a)).await;
        gate.on_connect(&request_for(b)).await;

        // The epoch-2 revocation of b lands through the shared set (the ONE
        // install gate's write); the next sweep's kill list is exactly B.
        *shared.write().unwrap() = set_for(&root, 2, &members, &["dev-b"]);
        // `false`: the default Clients registry holds no real relay
        // connection to shut down — the live end-to-end disconnect is
        // recorded-run territory (M1.1; re-proven at m22).
        assert_eq!(gate.sweep(&Clients::default()), vec![(b, false)]);

        // A subsequently-connecting revoked endpoint is denied at on_connect.
        assert!(matches!(
            gate.on_connect(&request_for(b)).await,
            Access::Deny { .. }
        ));
    }

    #[tokio::test]
    async fn periodic_sweep_retries_until_the_revoked_endpoint_leaves_the_live_map() {
        // The relay sweeps every tick (not only on snapshot change) to close
        // the admit-vs-register race. A connection admitted in that window is
        // still in the live map after the installing sweep ran, so a later
        // sweep must re-target it — idempotently — until on_disconnect
        // removes it.
        let ids = test_ids(2);
        let (a, b) = (ids[0], ids[1]);
        let root = MeshRoot::generate();
        let members = [(a, "dev-a"), (b, "dev-b")];
        let (shared, gate) = shared_gate_for(set_for(&root, 1, &members, &[]));
        gate.on_connect(&request_for(a)).await;
        let b_req = request_for(b);
        gate.on_connect(&b_req).await;

        // The epoch-2 revocation installs; b was disconnect-attempted by the
        // install-driven sweep but (no real relay) stays in the live map.
        *shared.write().unwrap() = set_for(&root, 2, &members, &["dev-b"]);
        assert_eq!(gate.sweep(&Clients::default()), vec![(b, false)]);
        assert!(gate.live_endpoints().contains(&b));

        // A no-change tick still re-sweeps b (the race-closing property).
        assert_eq!(gate.sweep(&Clients::default()), vec![(b, false)]);
        // a is unaffected across sweeps.
        assert!(gate.live_endpoints().contains(&a));

        // Once b's connection ends, the steady-state sweep is a no-op.
        gate.on_disconnect(EndpointId::from_bytes(&b).unwrap(), b_req.connection_id());
        assert!(gate.sweep(&Clients::default()).is_empty());
    }

    /// The graduation adaptation: the gate reads the SHARED set — an install
    /// performed by another consumer of the same `Arc` (the coordinator half's
    /// door) is immediately what admission gates on, no copy to fall stale.
    #[tokio::test]
    async fn admission_follows_the_shared_set_written_by_another_consumer() {
        let ids = test_ids(2);
        let (a, b) = (ids[0], ids[1]);
        let root = MeshRoot::generate();
        let members = [(a, "dev-a"), (b, "dev-b")];
        let shared = Arc::new(RwLock::new(set_for(&root, 1, &members, &[])));
        let gate = MeshAccessControl::new(shared.clone(), None);

        assert!(matches!(
            gate.on_connect(&request_for(b)).await,
            Access::Allow
        ));

        // Another holder of the Arc installs the epoch-2 revocation of b.
        *shared.write().unwrap() = set_for(&root, 2, &members, &["dev-b"]);

        // New admission refuses b, and the very next sweep kills its live
        // connection — no install_and_sweep call on the gate itself needed.
        assert!(matches!(
            gate.on_connect(&request_for(b)).await,
            Access::Deny { .. }
        ));
        assert_eq!(gate.sweep(&Clients::default()), vec![(b, false)]);
        assert!(matches!(
            gate.on_connect(&request_for(a)).await,
            Access::Allow
        ));
    }
}
