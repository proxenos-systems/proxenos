// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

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
//! refresh, [`MeshAccessControl::install_and_sweep`] diffs the rebuilt set
//! against the LIVE connection registry (maintained via
//! `on_connect`/`on_disconnect`) and proactively disconnects every connection
//! whose endpoint left the set, via `Clients::disconnect` — the relay-side
//! complement of H9's daemon-side teardown that ADR 0015's Consequences
//! require.
//!
//! The graduation adaptation (the ONE structural change from the spike): the
//! gate no longer owns its `AuthorizedSet` — it holds the process-wide shared
//! `Arc<RwLock<AuthorizedSet>>`, so relay admission and the coordinator half's
//! served snapshot are in lockstep by construction (the PRD's fork-1
//! rationale: ONE verified install gate across both halves).
//!
//! Every decision is appended as JSONL (the deployment-configurable
//! operational event stream — a strict-ZDR deployment ships it off-box or
//! disables it): `allow`, `deny`, `disconnect` (peer-initiated),
//! `revocation_disconnect`, `snapshot_installed`, `snapshot_rollback_refused`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use iroh::EndpointId;
use iroh_relay::server::clients::Clients;
use iroh_relay::server::{Access, AccessControl, ClientRequest, ConnectionId};
use proxenos_mesh_cert::AuthorizedSet;
use serde::Serialize;

/// One relay-side event, one JSONL line.
#[derive(Serialize)]
struct RelayEvent<'a> {
    ts_unix_ms: u128,
    event: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    connection_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

/// Append-only JSONL sink for relay events. Failure to write is logged, never
/// fatal (evidence loss must not take the relay down mid-run).
#[derive(Debug)]
struct EventLog {
    path: Option<PathBuf>,
}

impl EventLog {
    fn emit(
        &self,
        event: &str,
        endpoint_id: Option<[u8; 32]>,
        conn: Option<ConnectionId>,
        detail: Option<String>,
    ) {
        let id_hex = endpoint_id.map(hex);
        tracing::info!(
            event,
            endpoint_id = id_hex.as_deref().unwrap_or("-"),
            connection_id = %conn.map(|c| c.to_string()).unwrap_or_else(|| "-".into()),
            detail = detail.as_deref().unwrap_or(""),
            "relay access event"
        );
        let Some(path) = &self.path else { return };
        let record = RelayEvent {
            ts_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0),
            event,
            endpoint_id: id_hex,
            connection_id: conn.map(|c| c.to_string()),
            detail,
        };
        let line = match serde_json::to_string(&record) {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!(error = %e, "relay event serialize failed");
                return;
            }
        };
        let appended = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, format!("{line}\n").as_bytes()));
        if let Err(e) = appended {
            tracing::warn!(error = %e, path = %path.display(), "relay event append failed");
        }
    }
}

fn hex(bytes: [u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Outcome of [`MeshAccessControl::install_and_sweep`].
#[derive(Debug)]
pub enum SweepOutcome {
    /// The candidate's snapshot epoch did not advance past the installed one
    /// (install-iff-greater, byzantion/1.2) — the untrusted snapshot channel
    /// cannot replay stale state to un-revoke, and a same-epoch different
    /// snapshot is an authority error (publishing a change requires a new
    /// epoch). A byte-identical re-read never reaches here (the caller's
    /// unchanged-bytes check).
    RollbackRefused {
        /// The epoch of the currently installed set.
        current_epoch: u64,
        /// The (not greater) epoch the candidate carried.
        candidate_epoch: u64,
    },
    /// The candidate was installed.
    Installed {
        /// Members in the new set.
        members: usize,
        /// The new set's snapshot epoch.
        epoch: u64,
        /// Live endpoints that left the set, with whether
        /// `Clients::disconnect` found a connection to shut down.
        disconnected: Vec<([u8; 32], bool)>,
    },
}

/// The AuthorizedSet-backed relay gate. See the module docs.
#[derive(Debug)]
pub struct MeshAccessControl {
    /// The process-wide shared set (see the module docs on the graduation
    /// adaptation). Never held across an await.
    authorized: Arc<RwLock<AuthorizedSet>>,
    /// Live relay connections: endpoint → its (possibly several) connection
    /// ids. Maintained by `on_connect`/`on_disconnect`; the sweep diffs
    /// against THIS (only live connections can need disconnecting).
    live: Mutex<HashMap<[u8; 32], HashSet<ConnectionId>>>,
    events: EventLog,
}

impl MeshAccessControl {
    /// Gate against the shared `authorized` set; append events to
    /// `events_path` when given.
    pub fn new(authorized: Arc<RwLock<AuthorizedSet>>, events_path: Option<PathBuf>) -> Self {
        Self {
            authorized,
            live: Mutex::new(HashMap::new()),
            events: EventLog { path: events_path },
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

    /// Install a rebuilt set (install-iff-greater on the snapshot epoch —
    /// the byzantion/1.2 caller-owned rollback check) and proactively
    /// disconnect every live connection whose endpoint is no longer a
    /// member — the ADR 0015 relay-side revocation complement.
    pub fn install_and_sweep(&self, candidate: AuthorizedSet, clients: &Clients) -> SweepOutcome {
        {
            let mut cur = self
                .authorized
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            if candidate.epoch() <= cur.epoch() {
                let outcome = SweepOutcome::RollbackRefused {
                    current_epoch: cur.epoch(),
                    candidate_epoch: candidate.epoch(),
                };
                drop(cur);
                self.events.emit(
                    "snapshot_rollback_refused",
                    None,
                    None,
                    Some(format!("{outcome:?}")),
                );
                return outcome;
            }
            *cur = candidate;
        }

        let (members, epoch) = {
            let set = self
                .authorized
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            (set.len(), set.epoch())
        };
        self.events.emit(
            "snapshot_installed",
            None,
            None,
            Some(format!("members={members} epoch={epoch}")),
        );

        let disconnected = self.sweep(clients);
        SweepOutcome::Installed {
            members,
            epoch,
            disconnected,
        }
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
}

impl AccessControl for MeshAccessControl {
    async fn on_connect(&self, request: &ClientRequest) -> Access {
        let id = *request.endpoint_id().as_bytes();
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
    use proxenos_mesh_cert::{CertPayload, MeshRoot, VerifierPolicy};

    const NOW: u64 = 1_800_000_000;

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
        let gate = gate_for(set_for(&root, 1, &members, &[]));
        gate.on_connect(&request_for(a)).await;
        gate.on_connect(&request_for(b)).await;

        // Revoke device-b at epoch 2 and install: the kill list is exactly B.
        let candidate = set_for(&root, 2, &members, &["dev-b"]);
        let outcome = gate.install_and_sweep(candidate, &Clients::default());
        match outcome {
            SweepOutcome::Installed {
                members,
                epoch,
                disconnected,
            } => {
                assert_eq!(members, 1);
                assert_eq!(epoch, 2);
                // `false`: the default Clients registry holds no real relay
                // connection to shut down — the live end-to-end disconnect is
                // recorded-run territory (M1.1; re-proven at m22).
                assert_eq!(disconnected, vec![(b, false)]);
            }
            other => panic!("expected install, got {other:?}"),
        }

        // A subsequently-connecting revoked endpoint is denied at on_connect.
        assert!(matches!(
            gate.on_connect(&request_for(b)).await,
            Access::Deny { .. }
        ));
    }

    #[tokio::test]
    async fn periodic_sweep_retries_until_the_revoked_endpoint_leaves_the_live_map() {
        // The relay calls sweep() every tick (not only on snapshot change) to
        // close the admit-vs-register race. A connection admitted in that
        // window is still in the live map after the installing sweep ran, so a
        // later sweep must re-target it — idempotently — until on_disconnect
        // removes it.
        let ids = test_ids(2);
        let (a, b) = (ids[0], ids[1]);
        let root = MeshRoot::generate();
        let members = [(a, "dev-a"), (b, "dev-b")];
        let gate = gate_for(set_for(&root, 1, &members, &[]));
        gate.on_connect(&request_for(a)).await;
        let b_req = request_for(b);
        gate.on_connect(&b_req).await;

        // Install the epoch-2 revocation; b was disconnected-attempted but
        // (no real relay) stays in the live map.
        gate.install_and_sweep(set_for(&root, 2, &members, &["dev-b"]), &Clients::default());
        assert!(gate.live_endpoints().contains(&b));

        // A no-change tick still re-sweeps b (the race-closing property).
        assert_eq!(gate.sweep(&Clients::default()), vec![(b, false)]);
        // a is unaffected across sweeps.
        assert!(gate.live_endpoints().contains(&a));

        // Once b's connection ends, the steady-state sweep is a no-op.
        gate.on_disconnect(EndpointId::from_bytes(&b).unwrap(), b_req.connection_id());
        assert!(gate.sweep(&Clients::default()).is_empty());
    }

    #[tokio::test]
    async fn stale_snapshot_cannot_roll_back_a_revocation() {
        let ids = test_ids(1);
        let a = ids[0];
        let root = MeshRoot::generate();
        let members = [(a, "dev-a")];
        let gate = gate_for(set_for(&root, 2, &members, &["dev-x"]));

        // A stale (lower-epoch) snapshot is refused…
        let stale = set_for(&root, 1, &members, &[]);
        assert!(matches!(
            gate.install_and_sweep(stale, &Clients::default()),
            SweepOutcome::RollbackRefused {
                current_epoch: 2,
                candidate_epoch: 1,
            }
        ));
        // …and so is a SAME-epoch different snapshot (install-iff-greater:
        // publishing a change requires advancing the epoch).
        let same_epoch = set_for(&root, 2, &members, &[]);
        assert!(matches!(
            gate.install_and_sweep(same_epoch, &Clients::default()),
            SweepOutcome::RollbackRefused {
                current_epoch: 2,
                candidate_epoch: 2,
            }
        ));
        assert_eq!(gate.epoch(), 2);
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
