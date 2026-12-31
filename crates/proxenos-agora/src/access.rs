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
//! and proactively disconnects every connection whose endpoint left the set
//! or whose certificate lapsed in it, via `Clients::disconnect` — the relay-side complement of H9's daemon-side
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
//! [`crate::slots`] registry) — with a bounded warming window
//! (per-connection-capped, hardening H4). The ONE structural exception is the
//! relay's OWN colocated coordinator endpoint, self-admitted voucher-less
//! (hardening H2 — the relay recognizing itself, never an operator
//! exempt-root). The single-mesh `authorized`/`live`/`sweep` path above is
//! untouched and used verbatim when `entitlement` is absent. The hosted kinds
//! add `entitlement_deny` here (plus the registry's `slot_created` /
//! `slot_filled` / `warming_expired` / `entitlement_disconnect` /
//! `slot_pruned` / `ceiling_disconnect`), and the `allow`/`deny`/
//! `disconnect`/`revocation_disconnect` lines gain a `slot` attribution field.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use iroh::EndpointId;
use iroh_relay::server::clients::Clients;
use iroh_relay::server::{Access, AccessControl, ClientRequest, ConnectionId};
use proxenos_mesh::coord_server::member_at;
use proxenos_mesh_cert::{AuthorizedSet, VoucherError, decode_token, verify_voucher};

use crate::arrivals::Arrivals;
use crate::events::EventLog;
use crate::slots::{SlotRegistry, WARMING_MAX_CONCURRENT};

/// How many times an admission re-resolves its slot after losing the seat to a
/// concurrent `prune`. A bound, not a convergence argument: `prune` runs on the
/// registry tick, so a second loss inside one synchronous admission is not a
/// state the loop can persist in.
const SEAT_ATTEMPTS: usize = 2;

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
    /// What this gate admitted and saw end, in either mode, and the open
    /// connections of the relay's own coordinator (hosted mode only).
    arrivals: Arrivals,
}

/// The hosted admission carrier — the pinned issuer keys + the slot registry.
#[derive(Debug)]
struct Entitlement {
    registry: Arc<SlotRegistry>,
    /// Pinned issuer SEC1 public keys; a voucher is admitted if ANY signed it.
    issuers: Vec<Vec<u8>>,
    warming_secs: u64,
    /// The relay's OWN colocated coordinator endpoint (hardening H2): in
    /// hosted mode the coordinator dials this very relay as a relay client,
    /// voucher-less, and without self-admission the `[relay.entitlement]`
    /// flip would deny it (`entitlement: missing voucher`) and kill
    /// fleet-wide membership distribution. NOT an operator exempt-root —
    /// structurally this is the relay recognizing ITSELF: the id is the
    /// process's own coordinator transport key (threaded from `run_hosted`),
    /// never configuration, so ADR 0028 decision 7's no-exempt-ROOT rule is
    /// intact.
    own_coordinator_id: [u8; 32],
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
            arrivals: Arrivals::default(),
        }
    }

    /// The hosted multi-tenant gate (byzantion/10.2): admission is a valid
    /// `tier=paid` relay-voucher (signed by one of `issuers`) naming a
    /// phone-rooted mesh AND membership in that mesh's per-slot verified
    /// snapshot. `own_coordinator_id` is the relay's OWN colocated coordinator
    /// endpoint, self-admitted voucher-less (hardening H2 — see the
    /// `Entitlement` field docs). The `events` sink is shared with the
    /// `registry` so all telemetry lands in one stream; the single-mesh
    /// `authorized`/`live` fields are vestigial in this mode.
    pub fn with_entitlement(
        events: Arc<EventLog>,
        registry: Arc<SlotRegistry>,
        issuers: Vec<Vec<u8>>,
        warming_secs: u64,
        own_coordinator_id: [u8; 32],
    ) -> Self {
        Self {
            authorized: Arc::new(RwLock::new(AuthorizedSet::default())),
            live: Mutex::new(HashMap::new()),
            events,
            entitlement: Some(Entitlement {
                registry,
                issuers,
                warming_secs,
                own_coordinator_id,
            }),
            arrivals: Arrivals::default(),
        }
    }

    /// What this gate admitted and saw end. See [`Arrivals`].
    pub fn arrivals(&self) -> &Arrivals {
        &self.arrivals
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

    /// Disconnect every live connection whose endpoint is not a member now,
    /// returning `(endpoint, found_a_live_conn)` per kill.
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

    /// Live endpoints that are not members now (the sweep's kill list): all of
    /// them if the set's lock is poisoned, as in the hosted sweep. Pure
    /// bookkeeping diff, unit-testable without a relay.
    fn revoked_live(&self) -> Vec<[u8; 32]> {
        let now = crate::boot::now_unix();
        let mut live = self.live_endpoints();
        live.retain(|id| !member_at(&self.authorized, id, now));
        live
    }

    /// The hosted admission decision (byzantion/10.2): token → decode → offline
    /// verify → purchase-gated slot + horizon ratchet → membership-or-warming.
    /// Everything here is synchronous (voucher verify is offline), so no lock is
    /// held across an await. The typed deny grammar is parsing-stable (the seat
    /// classifies by the `entitlement:` / `unauthorized:` prefix): a voucher
    /// failure is `entitlement: …` + an `entitlement_deny` event; a valid
    /// voucher whose endpoint is not a member — or a warming window at its
    /// concurrency cap (hardening H4) — is `unauthorized: …` + a `deny` event
    /// (the "AND membership" arm). So is a member whom its mesh's ceilings refuse
    /// ([`SlotRegistry::record_live`]): `unauthorized: mesh at capacity`.
    fn admit_entitlement(
        &self,
        ent: &Entitlement,
        id: [u8; 32],
        cid: ConnectionId,
        request: &ClientRequest,
    ) -> Access {
        let now = crate::boot::now_unix();

        // 0. the relay admitting its OWN coordinator endpoint (hardening H2)
        //    — before the voucher check: the colocated coordinator carries no
        //    voucher, and denying it at the flip would kill membership
        //    distribution. NOT an operator exempt-root; structurally the
        //    relay recognizing itself (see the `Entitlement` field docs).
        if id == ent.own_coordinator_id {
            self.events.emit_slot(
                "allow",
                Some(id),
                Some(cid),
                None,
                Some("self-admission: the relay's own coordinator endpoint".to_string()),
            );
            return Access::Allow;
        }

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
            // ADR 0028 binding rule 1, "one generic refusal": a voucher of
            // another tier is refused exactly as a voucher from an issuer this
            // box does not pin, and nothing here records its tier. A BASIC
            // voucher already lands on that arm (free boxes sign with keys a
            // paid box never pins); this arm makes an authenticated non-PREMIUM
            // tier indistinguishable from it on the wire and in every log.
            Err(VoucherError::UnknownTier) => {
                return self.entitlement_deny(
                    id,
                    cid,
                    &format!("invalid voucher ({})", VoucherError::UnknownIssuer.reason()),
                );
            }
            Err(e) => {
                return self.entitlement_deny(
                    id,
                    cid,
                    &format!("invalid voucher ({})", e.reason()),
                );
            }
        };

        // 4 + 5. purchase-gated slot registration, the per-slot horizon
        //    ratchet, and admission = membership OR warming (the bounded
        //    provisional window).
        //
        //    Bounded retry, because `get_or_create` releases the registry lock
        //    before we seat: the tick's `prune` can drop the slot in between
        //    and leave us holding a DETACHED `Arc`. The recorders refuse one,
        //    and re-resolving mints exactly the slot a prune landing one
        //    instant earlier would have produced — so no legitimate member is
        //    denied by a race it cannot observe. Two attempts is not a
        //    convergence argument, it is a bound: prune runs on the tick, so
        //    losing twice inside one admission is not a state the loop can
        //    stay in.
        for attempt in 1..=SEAT_ATTEMPTS {
            let slot = ent.registry.get_or_create(verified.root_pub_sec1(), now);
            slot.ratchet(verified.expires_at_unix());

            if slot.is_member_at(&id, now) {
                if !ent.registry.record_live(&slot, id, cid) {
                    if !slot.detached() {
                        slot.log_ceiling(now);
                        self.events.emit_slot(
                            "deny",
                            Some(id),
                            Some(cid),
                            Some(slot.root_pub_hash()),
                            Some("mesh at capacity".to_string()),
                        );
                        return Access::Deny {
                            reason: Some("unauthorized: mesh at capacity".into()),
                        };
                    }
                    if attempt < SEAT_ATTEMPTS {
                        continue; // detached: re-resolve
                    }
                    return self.seat_race_deny(id, cid, slot.root_pub_hash());
                }
                self.events.emit_slot(
                    "allow",
                    Some(id),
                    Some(cid),
                    Some(slot.root_pub_hash()),
                    None,
                );
                return Access::Allow;
            }
            if slot.is_warming(now, ent.warming_secs) {
                // Warming admits are bounded at WARMING_MAX_CONCURRENT distinct
                // ENDPOINTS (hardening H4) — bounded concurrency, not a defence
                // of the member: vouchers are free and so are keypairs, and a
                // warming slot's membership is empty by construction, so nothing
                // here can tell a bootstrapping seat from a squatter. Counting
                // endpoints prices the window in keypairs instead of connections.
                // Check-and-seat is ONE operation (byzantion/10.4a) — the threat
                // is concurrent admits, so a sequential-only check is no cap.
                if !ent
                    .registry
                    .try_record_warming_live(&slot, id, cid, WARMING_MAX_CONCURRENT)
                {
                    // At capacity or detached — mutually exclusive, since
                    // `prune` only detaches a slot with no live connections.
                    if slot.detached() {
                        if attempt < SEAT_ATTEMPTS {
                            continue;
                        }
                        return self.seat_race_deny(id, cid, slot.root_pub_hash());
                    }
                    self.events.emit_slot(
                        "deny",
                        Some(id),
                        Some(cid),
                        Some(slot.root_pub_hash()),
                        Some("warming window at capacity".to_string()),
                    );
                    return Access::Deny {
                        reason: Some("unauthorized: warming window at capacity".into()),
                    };
                }
                self.events.emit_slot(
                    "allow",
                    Some(id),
                    Some(cid),
                    Some(slot.root_pub_hash()),
                    None,
                );
                return Access::Allow;
            }
            // Valid paid voucher, filled slot, not a member — the membership arm.
            self.events.emit_slot(
                "deny",
                Some(id),
                Some(cid),
                Some(slot.root_pub_hash()),
                None,
            );
            return Access::Deny {
                reason: Some("unauthorized: endpoint not in mesh membership".into()),
            };
        }
        unreachable!("the seat loop returns on every arm of its last attempt")
    }

    /// Both seat attempts lost to a prune. Fail CLOSED on the existing wire
    /// grammar — the seat's classifier reads `unauthorized:` as "not admitted
    /// here right now", which is exactly right and is not a billing claim — and
    /// put the actual cause on the event stream's `detail`, where an operator
    /// can tell it from a real membership refusal.
    fn seat_race_deny(&self, id: [u8; 32], cid: ConnectionId, slot: [u8; 32]) -> Access {
        self.events.emit_slot(
            "deny",
            Some(id),
            Some(cid),
            Some(slot),
            Some("seat raced a prune twice; slot detached".to_string()),
        );
        Access::Deny {
            reason: Some("unauthorized: endpoint not in mesh membership".into()),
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
        let access = if let Some(ent) = &self.entitlement {
            // Hosted multi-tenant mode — everything synchronous, no await.
            self.admit_entitlement(ent, id, request.connection_id(), request)
        } else if member_at(&self.authorized, &id, crate::boot::now_unix()) {
            // Single-mesh (entitlement absent). Judged at the clock and fail
            // closed on a poisoned lock, like the transport AdmissionHook.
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
        };
        // Every `Allow`, from whichever arm above, passes here once.
        if matches!(access, Access::Allow) {
            let own_coordinator = self
                .entitlement
                .as_ref()
                .is_some_and(|ent| ent.own_coordinator_id == id);
            self.arrivals
                .admitted_one(id, request.connection_id(), own_coordinator);
        }
        access
    }

    fn on_disconnect(&self, endpoint_id: EndpointId, connection_id: ConnectionId) {
        // Before any lookup or early return: every end passes here once.
        let id = *endpoint_id.as_bytes();
        self.arrivals.ended_one(id, connection_id);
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
    use std::sync::LazyLock;

    use super::*;
    use prost::Message;
    use proxenos_mesh_cert::{
        CertPayload, MeshRoot, RelayVoucherPayload, VOUCHER_TIER_BASIC, VOUCHER_TIER_PREMIUM,
        VerifierPolicy, VoucherIssuerKey, encode_token, mint_voucher,
    };

    /// The real clock, sampled once per test process: membership is judged
    /// against it, and one sample keeps the exact-second boundaries exact.
    static NOW: LazyLock<u64> = LazyLock::new(crate::boot::now_unix);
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
            not_after_unix: *NOW + 3600,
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
        let snapshot = root
            .sign_snapshot(epoch, &certs, revoked)
            .expect("sign snapshot");
        AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            *NOW,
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
                tier: VOUCHER_TIER_PREMIUM,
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
        root.sign_snapshot(epoch, &certs, &[])
            .expect("sign snapshot")
            .encode_to_vec()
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

    /// The relay's own colocated coordinator endpoint (a fixed id no test
    /// member uses — `test_ids` seeds start at 1).
    fn own_coord_id() -> [u8; 32] {
        *iroh::SecretKey::from_bytes(&[0xC0; 32]).public().as_bytes()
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
            own_coord_id(),
        );
        (registry, gate)
    }

    /// A certificate of `root`'s for `id` whose last second is `not_after`.
    fn cert_until(
        root: &MeshRoot,
        id: [u8; 32],
        device: &str,
        not_after: u64,
    ) -> proxenos_mesh_cert::DeviceCert {
        let mut p = payload(id, device);
        p.not_after_unix = not_after;
        root.mint(p).unwrap()
    }

    const LAPSED_DEVICE: &str = "00000000-0000-4000-8000-0000000000da";
    const CURRENT_DEVICE: &str = "00000000-0000-4000-8000-0000000000db";

    /// A set naming both, `lapsed`'s certificate a minute past its end.
    fn set_with_a_lapse(root: &MeshRoot, lapsed: [u8; 32], current: [u8; 32]) -> AuthorizedSet {
        let certs = [
            cert_until(root, lapsed, LAPSED_DEVICE, *NOW - 60),
            cert_until(root, current, CURRENT_DEVICE, *NOW + 3600),
        ];
        let set = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(2, &certs, &[]).expect("sign snapshot"),
            &root.root_public_sec1(),
            *NOW - 3600,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert!(set.contains(&lapsed), "installed while it was good");
        set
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

    /// ADR 0028 binding rule 1: a tier mismatch is refused with the same
    /// string as an unknown issuer, byte for byte. The voucher is signed by
    /// the PINNED issuer, so only its tier can refuse it. Two tiers: a real
    /// BASIC voucher (`mint_voucher` builds one), and tier 0 for any value no
    /// tier names (`mint_voucher` refuses it, so it is signed by hand). The
    /// refusal must not tell them apart, nor either from an unknown issuer
    /// (binding rules 1, 13 and 14).
    #[tokio::test]
    async fn a_tier_mismatch_is_refused_as_an_unknown_issuer() {
        let iss = issuer();
        let (_reg, gate) = hosted_gate(&[iss.public_sec1()]);
        let now = crate::boot::now_unix();
        let payload = RelayVoucherPayload {
            format_version: proxenos_mesh_cert::VOUCHER_FORMAT_VERSION,
            root_pub_sec1: MeshRoot::generate().root_public_sec1(),
            tier: 0,
            issued_at_unix: now - 60,
            expires_at_unix: now + 3_600,
            issuer_key_id: proxenos_mesh_cert::issuer_key_id_of(&iss.public_sec1()).to_vec(),
        }
        .encode_to_vec();
        let mut message = proxenos_mesh_cert::VOUCHER_DOMAIN_LABEL.to_vec();
        message.extend_from_slice(&payload);
        let signing = p256::ecdsa::SigningKey::from_slice(&[7u8; 32]).expect("issuer()'s seed");
        let signature: p256::ecdsa::Signature =
            p256::ecdsa::signature::Signer::sign(&signing, &message);
        let voucher = proxenos_mesh_cert::RelayVoucher {
            payload,
            signature: signature.to_bytes().to_vec(),
        };
        // The fixture really is refused for its tier, not for its signature.
        assert_eq!(
            proxenos_mesh_cert::verify_voucher(&voucher, &[iss.public_sec1().as_slice()], now)
                .err(),
            Some(VoucherError::UnknownTier)
        );

        let refused = deny_reason(
            gate.on_connect(&request_with_token(
                test_ids(1)[0],
                Some(&encode_token(&voucher)),
            ))
            .await,
        );
        assert_eq!(refused, "entitlement: invalid voucher (unknown_issuer)");
        assert!(!refused.contains("tier"), "{refused}");

        // A real BASIC voucher from the same pinned issuer: the same string.
        let basic = mint_voucher(
            &iss,
            RelayVoucherPayload {
                format_version: 0, // stamped by mint
                root_pub_sec1: MeshRoot::generate().root_public_sec1(),
                tier: VOUCHER_TIER_BASIC,
                issued_at_unix: now - 60,
                expires_at_unix: now + 3_600,
                issuer_key_id: vec![], // stamped by mint
            },
        )
        .expect("mint BASIC");
        // Refused for its tier, not its signature or issuer: the gate folds
        // both causes into one string, so the string alone cannot tell.
        let pins = [iss.public_sec1()];
        let pins: Vec<&[u8]> = pins.iter().map(Vec::as_slice).collect();
        assert_eq!(
            proxenos_mesh_cert::verify_voucher(&basic, &pins, now).err(),
            Some(VoucherError::UnknownTier)
        );
        assert!(proxenos_mesh_cert::verify_basic_voucher(&basic, &pins, now).is_ok());
        let refused_basic = deny_reason(
            gate.on_connect(&request_with_token(
                test_ids(1)[0],
                Some(&encode_token(&basic)),
            ))
            .await,
        );
        assert_eq!(refused_basic, refused);
    }

    /// Why `run_loop::load_issuer_pins` bails rather than warns (P15): a pin
    /// that does not parse is not a pin. `verify_voucher` SKIPS it — correctly,
    /// since the 8-byte selector is a hint and a junk pin must never deny a mesh
    /// whose real issuer is also pinned — so the gate behaves exactly as if
    /// nothing were pinned, and every seat is denied for a reason naming the
    /// VOUCHER. Nothing downstream can tell the operator otherwise, because
    /// from here nothing is wrong: the config parsed, the gate is up.
    #[tokio::test]
    async fn a_pin_that_does_not_parse_denies_every_seat_as_unknown_issuer() {
        let iss = issuer();
        // The 66-byte file: `printf` or an editor adding a trailing newline.
        let mut malformed = iss.public_sec1();
        malformed.push(b'\n');
        let (_reg, gate) = hosted_gate(&[malformed]);
        let now = crate::boot::now_unix();
        let token = token_for(&iss, &MeshRoot::generate(), now, 3600);
        assert_eq!(
            deny_reason(
                gate.on_connect(&request_with_token(test_ids(1)[0], Some(&token)))
                    .await
            ),
            "entitlement: invalid voucher (unknown_issuer)"
        );
    }

    /// The ring boundary (`future/0057`): a ring is `{issuer keypair,
    /// entitlementd, relay set, app build}`, and separation between rings is
    /// STRUCTURAL — a ring's relays pin that ring's issuer and are never told
    /// another's, so a pre-release voucher is not *refused* on production, it
    /// is unverifiable there. Every ring boundary rests on `issuer_pubs` being
    /// plural and on `verify_voucher` selecting from it, so both directions are
    /// pinned here at the gate, not just inside the cert crate.
    #[tokio::test]
    async fn a_rings_voucher_verifies_only_where_its_issuer_is_pinned() {
        let ring_a = issuer();
        let ring_b = VoucherIssuerKey::from_seed(&[0x5Au8; 32]).expect("valid P-256 scalar");
        let seat = test_ids(1)[0];
        let now = crate::boot::now_unix();
        let root = MeshRoot::generate();
        let token_a = token_for(&ring_a, &root, now, 3600);
        let token_b = token_for(&ring_b, &root, now, 3600);

        // Ring A's relay pins only A. A's voucher is admitted (warming — the
        // slot is empty); B's is not even a claim it can evaluate.
        let (_ra, relay_a) = hosted_gate(&[ring_a.public_sec1()]);
        assert!(matches!(
            relay_a
                .on_connect(&request_with_token(seat, Some(&token_a)))
                .await,
            Access::Allow
        ));
        assert_eq!(
            deny_reason(
                relay_a
                    .on_connect(&request_with_token(seat, Some(&token_b)))
                    .await
            ),
            "entitlement: invalid voucher (unknown_issuer)"
        );

        // And symmetrically, so this is a boundary rather than an ordering.
        let (_rb, relay_b) = hosted_gate(&[ring_b.public_sec1()]);
        assert_eq!(
            deny_reason(
                relay_b
                    .on_connect(&request_with_token(seat, Some(&token_a)))
                    .await
            ),
            "entitlement: invalid voucher (unknown_issuer)"
        );

        // A relay pinning BOTH admits both — the rotation overlap the plural
        // set exists for (pin both, rotate mint, unpin old), and the only
        // supported way a ring boundary is ever crossed.
        let (_rab, relay_ab) = hosted_gate(&[ring_a.public_sec1(), ring_b.public_sec1()]);
        for token in [&token_a, &token_b] {
            assert!(matches!(
                relay_ab
                    .on_connect(&request_with_token(seat, Some(token)))
                    .await,
                Access::Allow
            ));
        }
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
            &snapshot_bytes(
                &root,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
            ),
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
            &snapshot_bytes(
                &root,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
            ),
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
    async fn colocated_coordinator_survives_the_flip() {
        // Hardening H2 (gates the 10.6 fsn1 flip — run this arm's live twin
        // BEFORE flipping [relay.entitlement] on): the relay admits its OWN
        // coordinator endpoint voucher-less — the relay recognizing itself,
        // never an operator exempt-root; every other voucher-less endpoint
        // stays denied typed, unchanged.
        let iss = issuer();
        let (_reg, gate) = hosted_gate(&[iss.public_sec1()]);

        assert!(matches!(
            gate.on_connect(&request_with_token(own_coord_id(), None))
                .await,
            Access::Allow
        ));
        assert_eq!(
            deny_reason(
                gate.on_connect(&request_with_token(test_ids(1)[0], None))
                    .await
            ),
            "entitlement: missing voucher"
        );
    }

    #[tokio::test]
    async fn warming_admits_are_endpoint_bounded() {
        // Hardening H4 as-built (byzantion/10 audit P2): K DISTINCT endpoints
        // fill the window and the (K+1)th is denied typed — including a real
        // bootstrapping seat. That denial is the honest RESIDUAL, not correct
        // protection: while a slot warms its membership is empty by
        // construction and vouchers are free, so no per-slot rule can prefer
        // the member, and counting endpoints instead of connections only prices
        // the window in keypairs. What the count does buy is below — ONE
        // endpoint takes ONE seat however many connections it holds.
        //
        // Once the squatters lapse (disconnect) a real bootstrapping member
        // still binds, and after the slot fills it binds by membership (the cap
        // never applies to members).
        let iss = issuer();
        let (reg, gate) = hosted_gate(&[iss.public_sec1()]);
        let idv = test_ids(WARMING_MAX_CONCURRENT + 1);
        let member = *idv.last().expect("K+1 ids");
        let root = MeshRoot::generate();
        let now = crate::boot::now_unix();
        let token = token_for(&iss, &root, now, 3600);

        // K squatters occupy the empty slot's warming seats.
        let mut squatter_reqs = Vec::new();
        for squatter in &idv[..WARMING_MAX_CONCURRENT] {
            let req = request_with_token(*squatter, Some(&token));
            assert!(matches!(gate.on_connect(&req).await, Access::Allow));
            squatter_reqs.push((*squatter, req.connection_id()));
        }
        // The (K+1)th warming admit — the bootstrapping member — is denied.
        assert_eq!(
            deny_reason(
                gate.on_connect(&request_with_token(member, Some(&token)))
                    .await
            ),
            "unauthorized: warming window at capacity"
        );

        // A seated endpoint's SECOND connection rides the seat it already
        // holds: iroh-relay deactivates a replaced connection rather than
        // unregistering it, so a NAT rebind arrives while the old cid is still
        // live — and a connection-counted cap spent the whole window on one
        // honest reconnect.
        let rebinder = idv[0];
        let rebind = request_with_token(rebinder, Some(&token));
        let rebind_cid = rebind.connection_id();
        assert!(matches!(gate.on_connect(&rebind).await, Access::Allow));
        squatter_reqs.push((rebinder, rebind_cid));
        // …and it opened a seat for nobody else.
        assert_eq!(
            deny_reason(
                gate.on_connect(&request_with_token(member, Some(&token)))
                    .await
            ),
            "unauthorized: warming window at capacity"
        );

        // The squatters lapse; the member's retry lands a warming seat.
        for (squatter, cid) in squatter_reqs {
            gate.on_disconnect(EndpointId::from_bytes(&squatter).unwrap(), cid);
        }
        assert!(matches!(
            gate.on_connect(&request_with_token(member, Some(&token)))
                .await,
            Access::Allow
        ));

        // Filled slot ⇒ the member binds by MEMBERSHIP; the cap is
        // warming-only.
        reg.seed_boot_slot(
            &root.root_public_sec1(),
            &snapshot_bytes(
                &root,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
            ),
            now,
        );
        assert!(matches!(
            gate.on_connect(&request_with_token(member, Some(&token)))
                .await,
            Access::Allow
        ));
    }

    /// Hosted: each admitted connection is counted once, whichever arm
    /// admitted it, and each end once. A refusal counts nothing.
    #[tokio::test]
    async fn hosted_arrivals_count_every_admission_and_every_end() {
        let iss = issuer();
        let (reg, gate) = hosted_gate(&[iss.public_sec1()]);
        let idv = test_ids(2);
        let (member, bootstrapping) = (idv[0], idv[1]);
        let (filled, empty) = (MeshRoot::generate(), MeshRoot::generate());
        let now = crate::boot::now_unix();
        reg.seed_boot_slot(
            &filled.root_public_sec1(),
            &snapshot_bytes(
                &filled,
                1,
                &[(member, "00000000-0000-4000-8000-0000000000d2")],
            ),
            now,
        );

        // The self-admission, a member of a filled slot, a warming admit.
        let admitted = [
            (own_coord_id(), request_with_token(own_coord_id(), None)),
            (
                member,
                request_with_token(member, Some(&token_for(&iss, &filled, now, 3600))),
            ),
            (
                bootstrapping,
                request_with_token(bootstrapping, Some(&token_for(&iss, &empty, now, 3600))),
            ),
        ];
        for (_, request) in &admitted {
            assert!(matches!(gate.on_connect(request).await, Access::Allow));
        }
        assert_eq!(
            deny_reason(
                gate.on_connect(&request_with_token(bootstrapping, None))
                    .await
            ),
            "entitlement: missing voucher"
        );
        let arrivals = gate.arrivals();
        assert_eq!((arrivals.admitted(), arrivals.ended()), (3, 0));
        assert_eq!(arrivals.count().arrivals(), 3);
        arrivals.count().start_anew();
        assert_eq!(arrivals.count().arrivals(), 3, "all three are open");

        for (id, request) in &admitted {
            gate.on_disconnect(EndpointId::from_bytes(id).unwrap(), request.connection_id());
        }
        assert_eq!((arrivals.admitted(), arrivals.ended()), (3, 3));
        assert_eq!(arrivals.count().arrivals(), 3, "an end takes nothing off");
        arrivals.count().start_anew();
        assert_eq!(arrivals.count().parts(), 0, "none is open");
    }

    /// Hosted: a connection that is admitted and ends before the relay registers it
    /// gives its place back. iroh-relay 1.7.0 makes its guard as soon as a
    /// connection is admitted, and the guard's drop is the end that the gate hears
    /// of (read in its server.rs); here the guard is dropped at once.
    #[tokio::test]
    async fn a_connection_that_ends_before_it_is_registered_gives_its_place_back() {
        let iss = issuer();
        let (reg, gate) = hosted_gate(&[iss.public_sec1()]);
        let gate = Arc::new(gate);
        let member = test_ids(1)[0];
        let root = MeshRoot::generate();
        let now = crate::boot::now_unix();
        let list = snapshot_bytes(
            &root,
            1,
            &[(member, "00000000-0000-4000-8000-0000000000d2")],
        );
        reg.seed_boot_slot(&root.root_public_sec1(), &list, now);
        let slot = reg.resolve_by_authority(&root.root_public_sec1()).unwrap();
        let token = token_for(&iss, &root, now, 3600);
        for n in 0..=crate::slots::ENDPOINT_HARD_CONNS {
            let request = request_with_token(member, Some(&token));
            let access = gate.on_connect(&request).await;
            assert!(matches!(access, Access::Allow), "{n}: {access:?}");
            assert_eq!(slot.live_conn_count(), 1);
            drop(iroh_relay::server::OnDisconnectGuard::for_access_control(
                gate.clone(),
                &request,
            ));
            assert_eq!(slot.live_conn_count(), 0);
        }
    }

    /// Hosted: a connection of the relay's own coordinator is open until that
    /// connection has ended, and a member's is never among them.
    #[tokio::test]
    async fn hosted_own_coordinator_connections_are_open_until_each_ends() {
        let iss = issuer();
        let (_reg, gate) = hosted_gate(&[iss.public_sec1()]);
        let member = test_ids(1)[0];
        let token = token_for(&iss, &MeshRoot::generate(), crate::boot::now_unix(), 3600);
        let own = EndpointId::from_bytes(&own_coord_id()).unwrap();
        let arrivals = gate.arrivals();

        let theirs = request_with_token(member, Some(&token));
        assert!(matches!(gate.on_connect(&theirs).await, Access::Allow));
        assert_eq!(arrivals.own_coordinator_open(), 0, "a member's connection");

        let first = request_with_token(own_coord_id(), None);
        let second = request_with_token(own_coord_id(), None);
        assert!(matches!(gate.on_connect(&first).await, Access::Allow));
        assert!(matches!(gate.on_connect(&second).await, Access::Allow));
        assert_eq!(arrivals.own_coordinator_open(), 2);

        let closed = arrivals.own_coordinator_closed();
        tokio::pin!(closed);
        let brief = std::time::Duration::from_millis(20);

        gate.on_disconnect(
            EndpointId::from_bytes(&member).unwrap(),
            theirs.connection_id(),
        );
        assert_eq!(arrivals.own_coordinator_open(), 2, "a member's end");
        gate.on_disconnect(own, first.connection_id());
        assert_eq!(arrivals.own_coordinator_open(), 1);
        assert!(
            tokio::time::timeout(brief, &mut closed).await.is_err(),
            "one is still open"
        );

        gate.on_disconnect(own, second.connection_id());
        assert_eq!(arrivals.own_coordinator_open(), 0);
        tokio::time::timeout(std::time::Duration::from_secs(5), closed)
            .await
            .expect("returns once the last has ended");
        assert_eq!(
            arrivals.own_coordinator_admitted(),
            2,
            "the coordinator's own, the member's left out, and no end taken off"
        );
    }

    /// Single-mesh: an admission and its end are counted too; a refusal is
    /// not, and no connection is the coordinator's own.
    #[tokio::test]
    async fn single_mesh_arrivals_count_an_admission_and_its_end() {
        let idv = test_ids(2);
        let (member, stranger) = (idv[0], idv[1]);
        let root = MeshRoot::generate();
        let gate = gate_for(set_for(
            &root,
            1,
            &[(member, "00000000-0000-4000-8000-0000000000d2")],
            &[],
        ));
        let arrivals = gate.arrivals();

        let request = request_for(member);
        assert!(matches!(gate.on_connect(&request).await, Access::Allow));
        assert!(matches!(
            gate.on_connect(&request_for(stranger)).await,
            Access::Deny { .. }
        ));
        assert_eq!((arrivals.admitted(), arrivals.ended()), (1, 0));
        assert_eq!(arrivals.own_coordinator_open(), 0);

        gate.on_disconnect(
            EndpointId::from_bytes(&member).unwrap(),
            request.connection_id(),
        );
        assert_eq!((arrivals.admitted(), arrivals.ended()), (1, 1));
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
        let gate = gate_for(set_for(
            &root,
            1,
            &[(member, "00000000-0000-4000-8000-0000000000da")],
            &[],
        ));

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
    async fn a_lapsed_member_is_refused_like_a_non_member() {
        let ids = test_ids(2);
        let (lapsed, current) = (ids[0], ids[1]);
        let gate = gate_for(set_with_a_lapse(&MeshRoot::generate(), lapsed, current));

        assert_eq!(
            deny_reason(gate.on_connect(&request_for(lapsed)).await),
            "unauthorized: endpoint not in mesh membership"
        );
        assert!(matches!(
            gate.on_connect(&request_for(current)).await,
            Access::Allow
        ));
        assert_eq!(gate.live_endpoints(), vec![current]);
    }

    /// Both connect as members; then one certificate lapses with no install.
    #[tokio::test]
    async fn the_sweep_closes_a_lapsed_member_and_everyone_on_a_poisoned_set() {
        let ids = test_ids(2);
        let (lapsed, current) = (ids[0], ids[1]);
        let root = MeshRoot::generate();
        let members = [(lapsed, LAPSED_DEVICE), (current, CURRENT_DEVICE)];
        let (shared, gate) = shared_gate_for(set_for(&root, 1, &members, &[]));
        for id in [lapsed, current] {
            assert!(matches!(
                gate.on_connect(&request_for(id)).await,
                Access::Allow
            ));
        }
        assert!(gate.sweep(&Clients::default()).is_empty());

        *shared.write().unwrap() = set_with_a_lapse(&root, lapsed, current);
        assert_eq!(gate.sweep(&Clients::default()), vec![(lapsed, false)]);

        let _ = std::thread::spawn(move || {
            let _guard = shared.write().unwrap();
            panic!("an install that dies in its write");
        })
        .join();
        let mut swept = gate.sweep(&Clients::default());
        swept.sort_unstable();
        let mut everyone = vec![(lapsed, false), (current, false)];
        everyone.sort_unstable();
        assert_eq!(swept, everyone);
    }

    /// The door is used to install at a past instant: its clock is a
    /// parameter, and the slot is an ordinary filled one afterwards.
    #[tokio::test]
    async fn a_good_voucher_does_not_admit_a_lapsed_member() {
        let iss = issuer();
        let (reg, gate) = hosted_gate(&[iss.public_sec1()]);
        let ids = test_ids(3);
        let (lapsed, current, stranger) = (ids[0], ids[1], ids[2]);
        let root = MeshRoot::generate();
        reg.seed_boot_slot(
            &root.root_public_sec1(),
            &snapshot_bytes(&root, 1, &[(current, CURRENT_DEVICE)]),
            *NOW,
        );
        let slot = reg.get_or_create(&root.root_public_sec1(), *NOW);
        let certs = [
            cert_until(&root, lapsed, LAPSED_DEVICE, *NOW - 60),
            cert_until(&root, current, CURRENT_DEVICE, *NOW + 3600),
        ];
        let bytes = root.sign_snapshot(2, &certs, &[]).unwrap().encode_to_vec();
        assert_eq!(
            slot.door_offer(&bytes, lapsed, *NOW - 3600),
            crate::store::DoorDecision::Installed {
                epoch: 2,
                removed: vec![]
            }
        );

        let token = token_for(&iss, &root, *NOW, 3600);
        let refused = |id| {
            let (gate, token) = (&gate, &token);
            async move { deny_reason(gate.on_connect(&request_with_token(id, Some(token))).await) }
        };
        assert_eq!(
            refused(lapsed).await,
            "unauthorized: endpoint not in mesh membership"
        );
        assert_eq!(refused(lapsed).await, refused(stranger).await);
        assert!(matches!(
            gate.on_connect(&request_with_token(current, Some(&token)))
                .await,
            Access::Allow
        ));
    }

    #[tokio::test]
    async fn disconnect_unregisters_only_the_ended_connection() {
        let ids = test_ids(1);
        let member = ids[0];
        let root = MeshRoot::generate();
        let gate = gate_for(set_for(
            &root,
            1,
            &[(member, "00000000-0000-4000-8000-0000000000da")],
            &[],
        ));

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
        let members = [
            (a, "00000000-0000-4000-8000-0000000000da"),
            (b, "00000000-0000-4000-8000-0000000000db"),
        ];
        let (shared, gate) = shared_gate_for(set_for(&root, 1, &members, &[]));
        gate.on_connect(&request_for(a)).await;
        gate.on_connect(&request_for(b)).await;

        // The epoch-2 revocation of b lands through the shared set (the ONE
        // install gate's write); the next sweep's kill list is exactly B.
        *shared.write().unwrap() = set_for(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000db"],
        );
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
        let members = [
            (a, "00000000-0000-4000-8000-0000000000da"),
            (b, "00000000-0000-4000-8000-0000000000db"),
        ];
        let (shared, gate) = shared_gate_for(set_for(&root, 1, &members, &[]));
        gate.on_connect(&request_for(a)).await;
        let b_req = request_for(b);
        gate.on_connect(&b_req).await;

        // The epoch-2 revocation installs; b was disconnect-attempted by the
        // install-driven sweep but (no real relay) stays in the live map.
        *shared.write().unwrap() = set_for(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000db"],
        );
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
        let members = [
            (a, "00000000-0000-4000-8000-0000000000da"),
            (b, "00000000-0000-4000-8000-0000000000db"),
        ];
        let shared = Arc::new(RwLock::new(set_for(&root, 1, &members, &[])));
        let gate = MeshAccessControl::new(shared.clone(), None);

        assert!(matches!(
            gate.on_connect(&request_for(b)).await,
            Access::Allow
        ));

        // Another holder of the Arc installs the epoch-2 revocation of b.
        *shared.write().unwrap() = set_for(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000db"],
        );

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

    /// A mesh at its ceiling refuses a member that has no connection there, in
    /// words the seat does not read as a matter of its voucher, and does not count
    /// it as an arrival. Another mesh is seated meanwhile, and the refused member
    /// as soon as a place is free. The journal gets one line for many refusals,
    /// without a name.
    #[test]
    fn a_member_without_a_connection_is_refused_by_a_full_mesh() {
        #[derive(Clone, Default)]
        struct Journal(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Journal {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let journal = Journal::default();
        let sink = journal.clone();
        let subscriber = crate::logging::subscriber(None, move || sink.clone());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let _guard = tracing::subscriber::set_default(subscriber);
        runtime.block_on(async {
            let iss = issuer();
            let (reg, gate) = hosted_gate(&[iss.public_sec1()]);
            let idv = test_ids(3);
            let now = crate::boot::now_unix();
            let mut meshes = Vec::new();
            for _ in 0..2 {
                let root = MeshRoot::generate();
                let members = [
                    (idv[0], "00000000-0000-4000-8000-0000000000d1"),
                    (idv[1], "00000000-0000-4000-8000-0000000000d2"),
                ];
                let list = snapshot_bytes(&root, 1, &members);
                reg.seed_boot_slot(&root.root_public_sec1(), &list, now);
                meshes.push((token_for(&iss, &root, now, 3600), root));
            }
            let (token, root) = &meshes[0];
            let slot = reg.resolve_by_authority(&root.root_public_sec1()).unwrap();
            let there = request_with_token(idv[0], Some(token));
            assert!(matches!(gate.on_connect(&there).await, Access::Allow));
            let others: Vec<_> = (1..crate::slots::MESH_MAX_CONNS)
                .map(|n| {
                    let mut endpoint = [0; 32];
                    endpoint[..8].copy_from_slice(&(n as u64).to_be_bytes());
                    let cid = request_for(idv[2]).connection_id();
                    assert!(reg.record_live(&slot, endpoint, cid));
                    cid
                })
                .collect();

            for _ in 0..3 {
                let newcomer = request_with_token(idv[1], Some(token));
                assert_eq!(
                    deny_reason(gate.on_connect(&newcomer).await),
                    "unauthorized: mesh at capacity"
                );
            }
            assert_eq!(gate.arrivals().admitted(), 1, "a refused one is no arrival");
            let elsewhere = request_with_token(idv[1], Some(&meshes[1].0));
            assert!(matches!(gate.on_connect(&elsewhere).await, Access::Allow));
            let again = request_with_token(idv[0], Some(token));
            assert!(matches!(gate.on_connect(&again).await, Access::Allow));
            assert_eq!(gate.arrivals().admitted(), 3);

            for cid in &others[..2] {
                reg.remove_live(*cid);
            }
            let newcomer = request_with_token(idv[1], Some(token));
            assert!(matches!(gate.on_connect(&newcomer).await, Access::Allow));
        });
        let journal = String::from_utf8(journal.0.lock().unwrap().clone()).unwrap();
        let lines: Vec<_> = journal
            .lines()
            .filter(|l| l.contains("mesh_at_capacity"))
            .collect();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("count=1"), "{lines:?}");
    }
}
