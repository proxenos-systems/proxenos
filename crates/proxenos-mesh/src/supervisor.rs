// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The mesh connection supervisor: the connection registry (ONE registration
//! point covering both directions), the snapshot poll/install/sweep loop, the
//! static-peer redial machinery, and the daemon-facing [`MeshSupervisor`]
//! API.
//!
//! Concurrency shape: an actor-style single event loop. The registry is a
//! plain `HashMap` owned by the loop task — no lock; leaf tasks (per-conn
//! pinger/attendant/watcher, one-shot dial attempts, the accept loop) only
//! SEND [`Event`]s. The one lock in the crate is the shared
//! `Arc<RwLock<AuthorizedSet>>` — ONE set, two consumers (the
//! [`AdmissionHook`] gating new connections and the sweep killing existing
//! ones), never held across an await.
//!
//! The sweep runs on EVERY poll tick, never only on snapshot change:
//! admission and registry insert are non-atomic, so a connection admitted
//! against the old set in the instant a revoking snapshot lands is invisible
//! to a change-triggered sweep — re-sweeping every tick bounds that exposure
//! to one poll interval (the byzantion/1.1 relay lesson, graduated).
//! Registration also re-checks `contains()` after insert, but the sweep is
//! what is load-bearing.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use prost::Message;
use proxenos_ipc::{CloseCause, IrohTransport, MeshConn, MeshError, MeshId, MeshTransport};
use proxenos_mesh_cert::{AuthorizedSet, CapabilityKey, SignedSnapshot, VerifierPolicy};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::keepalive;
use crate::keyfile::{load_capability_key, load_or_create_transport_key};
use crate::presence::{ConnHealth, ConnMachine, Input, PeerPresence, Thresholds, derive_peer};
use crate::{CLOSE_PROTOCOL_ERROR, PRESENCE_ALPN};

/// Keepalive knobs. The config file speaks integer seconds; this API takes
/// [`Duration`]s so hermetic tests run ms-scale.
#[derive(Debug, Clone, Copy)]
pub struct KeepaliveConfig {
    /// Ping cadence (default 10 s — under the QUIC idle timeout, so keepalive
    /// traffic also keeps the QUIC path alive).
    pub interval: Duration,
    /// Consecutive misses at which a connection degrades (default 2).
    pub degraded_misses: u32,
    /// Consecutive misses at which the keepalive verdict fires (default 4).
    pub gone_misses: u32,
}

impl Default for KeepaliveConfig {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(10),
            degraded_misses: 2,
            gone_misses: 4,
        }
    }
}

/// A statically-configured dial target (`[[mesh.peers]]`). Since
/// byzantion/2.1 the static list is the MANUAL OVERRIDE beside derived
/// dialing (`AuthorizedSet` ∩ the coordinator directory — entries
/// advertising `presence`); a static entry for a peer wins over its derived
/// entry (operator-supplied hints/relay beat directory data). Membership
/// still gates everything: a configured peer outside the set is skipped
/// pre-dial AND refused symmetrically at admission.
#[derive(Debug, Clone)]
pub struct StaticPeer {
    /// The peer's `EndpointId`.
    pub id: MeshId,
    /// The peer's home-relay URL, when it is reachable through a relay.
    pub relay_url: Option<String>,
    /// Direct address hints (LAN / same-host determinism).
    pub hints: Vec<SocketAddr>,
}

/// A configured coordinator (`[[mesh.coordinators]]` — PLURAL from birth;
/// multi-region/sibling agora is designed, deferred). The daemon DIALS
/// coordinators on `proxenos/coord/1` (client-side only — never bound on
/// the daemon endpoint) and feeds fetched snapshots into the ONE install
/// gate beside the file source.
#[derive(Debug, Clone)]
pub struct CoordinatorPeer {
    /// The coordinator's `EndpointId` (an ORDINARY member of the mesh —
    /// admission gates it symmetrically like any peer).
    pub id: MeshId,
    /// The coordinator's home-relay URL, when reached through a relay
    /// (typically agora's own relay half). Absent = LAN coordinator (mDNS
    /// or direct reachability).
    pub relay_url: Option<String>,
    /// Direct address hints (same-host/hermetic determinism — the
    /// StaticPeer precedent). The daemon's `[[mesh.coordinators]]` config
    /// deliberately exposes NO such key: production coordinator addressing
    /// is relay-assisted or LAN-discovered, never operator-listed IPs.
    pub hints: Vec<SocketAddr>,
}

/// The latest successfully-installed snapshot, retained so coordinator
/// clients can answer the `send-me-yours` reconciliation arm (every member
/// is a re-feeder — the ZDR stale-coordinator recovery) and stamp their
/// fetch claims. Bytes are the verified artifact exactly as installed.
#[derive(Default)]
pub(crate) struct InstalledSnapshot {
    pub(crate) bytes: Option<Vec<u8>>,
    pub(crate) epoch: u64,
}

/// Which channel handed bytes to the install gate (log + audit
/// attribution; discriminants append-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SnapshotSource {
    File,
    Coordinator,
}

impl std::fmt::Display for SnapshotSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::File => write!(f, "file"),
            Self::Coordinator => write!(f, "coordinator"),
        }
    }
}

impl SnapshotSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Coordinator => "coordinator",
        }
    }
}

/// Consequential mesh lifecycle facts, surfaced for the daemon's audit pump
/// (byzantion/2.1 — the three `mesh.*` kinds). The supervisor itself stays
/// audit-free (no proxenos-audit edge; agora shares this machinery and must
/// never write a seat's chain): the DAEMON consumes this channel and appends
/// kernel-initiated entries (all-None actors) until `Requestor::FleetPeer`
/// threads real attribution (byzantion/phase-3). Absent sender = the events
/// are log-only (the hermetic-test and agora postures).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeshEvent {
    /// A snapshot passed the ONE install gate.
    SnapshotInstalled {
        /// The installed epoch.
        epoch: u64,
        /// Authorized endpoints in the new set.
        members: usize,
        /// The pinned SEC1 anchor it verified against.
        authority_key_sec1: Vec<u8>,
        /// `"file"` | `"coordinator"` (append-only).
        source: &'static str,
    },
    /// A candidate was refused (verification failure or rollback).
    SnapshotRejected {
        /// Operational text ("decode: …", "verify: …", "rollback_refused: …").
        reason: String,
        /// `"file"` | `"coordinator"` (append-only).
        source: &'static str,
    },
    /// A peer left the set at an epoch advance — ONCE per peer per epoch
    /// (the install-time old ∖ new diff), never per connection.
    PeerRemoved {
        /// The departed `EndpointId`.
        peer: MeshId,
        /// The epoch at which it departed.
        epoch: u64,
    },
}

/// Everything the supervisor needs to start. The daemon builds this from the
/// `[mesh]` config table; tests build it directly with ms-scale knobs.
pub struct MeshConfig {
    /// The pinned SEC1 root public key — REQUIRED readable at startup.
    pub root_pub_path: PathBuf,
    /// The membership snapshot file. May be absent: the supervisor boots
    /// deny-all (empty set, epoch 0) and keeps polling.
    pub snapshot_path: PathBuf,
    /// The transport secret (created 0600 on first startup — see `keyfile`).
    pub transport_key_path: PathBuf,
    /// The seat's OPTIONAL capability signing key (byzantion/3.1 — the
    /// private half of the cert's tag-9 slot; the daemon points this at
    /// `<state_dir>/mesh/capability.key`). Loaded-if-present at startup,
    /// NEVER generated (see `keyfile`); absent = the outbound-refusal
    /// posture — inbound serving and envelope verification are unaffected
    /// (they read cert slots, not this file).
    pub capability_key_path: PathBuf,
    /// Verifier strictness (no default — every caller states its posture).
    pub policy: VerifierPolicy,
    /// Relay URLs → `RelayMode::Custom`; empty → `RelayMode::Disabled`.
    /// Relay names are configuration, never compiled in.
    pub relay_urls: Vec<String>,
    /// Keepalive knobs.
    pub keepalive: KeepaliveConfig,
    /// Snapshot poll cadence — the teardown-latency bound (default 5 s,
    /// clamped ≥ 1 s by the daemon). Also the coordinator fetch cadence
    /// (`snapshot_poll_secs` is ONE knob for both sources).
    pub poll_interval: Duration,
    /// The static dial list (the manual override since byzantion/2.1).
    pub static_peers: Vec<StaticPeer>,
    /// Configured coordinators (`[[mesh.coordinators]]`) — may be empty
    /// (the byzantion/1.x file-only posture).
    pub coordinators: Vec<CoordinatorPeer>,
    /// mDNS LAN address lookup under the registry service name
    /// (`lan_discovery`; the daemon defaults it ON when `[mesh]` is
    /// present). Hermetic tests pass `false` — a broadcasting test is a
    /// polluting test.
    pub lan_discovery: bool,
    /// Bind loopback-only (the hermetic-test posture; the daemon always
    /// passes `false`).
    pub loopback_only: bool,
    /// The consequential-event feed (see [`MeshEvent`]). The daemon wires
    /// its audit pump here; `None` = log-only.
    pub events: Option<mpsc::UnboundedSender<MeshEvent>>,
}

/// Why [`MeshSupervisor::start`] refused to bring the mesh up. All of these
/// fail daemon startup — mesh present in config means the operator wants it.
#[derive(Debug, thiserror::Error)]
pub enum MeshStartError {
    /// Transport-key custody failed (permissions, malformed file, io).
    #[error(transparent)]
    Keyfile(#[from] crate::keyfile::KeyfileError),
    /// The pinned root public key is unreadable.
    #[error("read mesh root public key at {path}: {source}")]
    RootPub {
        /// The configured `root_pub_path`.
        path: String,
        /// The underlying error.
        source: std::io::Error,
    },
    /// A configured relay URL does not parse.
    #[error("invalid mesh relay url: {0}")]
    RelayUrl(String),
    /// Binding the mesh endpoint failed.
    #[error(transparent)]
    Bind(#[from] MeshError),
}

/// Which side initiated a supervised connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    WeDialed,
    TheyDialed,
}

impl std::fmt::Display for Direction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WeDialed => write!(f, "we_dialed"),
            Self::TheyDialed => write!(f, "they_dialed"),
        }
    }
}

/// Stable identity of one supervised connection (`ConnId` is a monotone
/// counter — keys are never reused, which makes late events for torn-down
/// connections naturally droppable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ConnKey {
    pub(crate) peer: MeshId,
    pub(crate) id: u64,
}

/// What the leaf tasks tell the supervisor loop.
pub(crate) enum Event {
    /// The accept loop admitted an inbound connection.
    Accepted(Box<dyn MeshConn>),
    /// A dial attempt succeeded.
    Dialed {
        peer: MeshId,
        conn: Box<dyn MeshConn>,
    },
    /// A dial attempt failed (`attempted: false` = skipped pre-dial because
    /// the peer left the set — no backoff growth).
    DialFailed { peer: MeshId, attempted: bool },
    /// A pong matched an outstanding ping.
    Pong { key: ConnKey, rtt: Duration },
    /// A keepalive interval elapsed — emit the periodic `path_report`
    /// telemetry for this connection (byzantion/1.4). Fired on EVERY tick,
    /// unconditionally: never gated on pong state or presence transitions.
    PathReportTick { key: ConnKey },
    /// A keepalive interval elapsed with the previous ping unanswered.
    MissedPing { key: ConnKey },
    /// The peer violated the keepalive protocol (unknown frame kind, or a
    /// frame kind on the wrong stream).
    KeepaliveViolation { key: ConnKey },
    /// The connection closed; the watcher reports the attributed cause.
    Closed { key: ConnKey, cause: CloseCause },
    /// A coordinator client fetched newer snapshot bytes (byzantion/2.1) —
    /// routed into the ONE install gate beside the file source; the
    /// highest valid epoch wins by the install-iff-greater door, no
    /// precedence machinery.
    CoordinatorSnapshot { bytes: Vec<u8> },
    /// A coordinator client's directory query result (advisory — feeds
    /// derived dialing only; NEVER authorization, admission, or identity).
    DirectoryListing {
        entries: Vec<crate::coord::NodeAddr>,
    },
}

struct SupervisedConn {
    id: u64,
    conn: Arc<dyn MeshConn>,
    direction: Direction,
    machine: ConnMachine,
    /// Advisory only (surfaced in logs beside `PathMetrics`) — never a state
    /// input.
    last_rtt: Option<Duration>,
}

#[derive(Default)]
struct RedialState {
    /// Consecutive failed attempts (drives the backoff; reset on success).
    attempt: u32,
    /// A dial task is currently scheduled or in flight.
    inflight: bool,
}

/// A structured observation the endpoint-pair tests assert on instead of
/// scraping tracing output. Mirrors the log events; test-only.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TapEvent {
    Registered {
        peer: MeshId,
        direction: &'static str,
    },
    Closed {
        peer: MeshId,
        reason: String,
    },
    Presence {
        peer: MeshId,
        from: String,
        to: String,
        reason: String,
    },
    /// Mirrors the `path_report` log line's formatted values exactly (the
    /// Display strings are the parsing contract; absent = `"-"`).
    PathReport {
        peer: MeshId,
        direction: &'static str,
        path_kind: &'static str,
        rtt_ms: String,
        relay_url: String,
    },
    /// Mirrors `snapshot_installed{epoch, source}` (byzantion/2.1 — the
    /// coordinator-source attribution the consumer tests assert on).
    SnapshotInstalled {
        epoch: u64,
        source: &'static str,
    },
    /// The directory listing landed (derived-dialing input).
    Directory {
        ids: Vec<MeshId>,
    },
}

/// The supervisor's single-threaded core. Every handler is a synchronous
/// method — the run loop is deliberately anemic, so the deterministic tests
/// drive these directly (no timers, no run loop).
pub(crate) struct SupervisorCore {
    transport: Arc<IrohTransport>,
    authorized: Arc<RwLock<AuthorizedSet>>,
    root_pub: Vec<u8>,
    policy: VerifierPolicy,
    keepalive: KeepaliveConfig,
    static_peers: Vec<StaticPeer>,
    /// This endpoint's own id — derived dialing must never self-dial.
    local_id: MeshId,
    /// The latest directory listing (advisory; replaced wholesale per
    /// query result). Value = (advertises-presence, relay_url).
    directory: HashMap<MeshId, (bool, Option<String>)>,
    /// Retained for the coordinator clients (fetch claims + the
    /// send-me-yours answer). Written ONLY by `try_install` on success.
    installed: Arc<RwLock<InstalledSnapshot>>,
    /// The consequential-event feed (None = log-only).
    events: Option<mpsc::UnboundedSender<MeshEvent>>,
    registry: HashMap<MeshId, Vec<SupervisedConn>>,
    last_presence: HashMap<MeshId, PeerPresence>,
    redial: HashMap<MeshId, RedialState>,
    last_snapshot_bytes: Option<Vec<u8>>,
    next_conn_id: u64,
    tx: mpsc::Sender<Event>,
    tasks: JoinSet<()>,
    #[cfg(test)]
    tap: Option<mpsc::UnboundedSender<TapEvent>>,
}

impl SupervisorCore {
    fn emit_event(&self, ev: MeshEvent) {
        if let Some(tx) = &self.events {
            // An unbounded send fails only when the daemon-side receiver is
            // gone (shutdown); nothing to do but keep running.
            let _ = tx.send(ev);
        }
    }

    fn thresholds(&self) -> Thresholds {
        Thresholds {
            degraded_misses: self.keepalive.degraded_misses,
            gone_misses: self.keepalive.gone_misses,
        }
    }

    #[cfg(test)]
    fn tap(&self, ev: TapEvent) {
        if let Some(tap) = &self.tap {
            let _ = tap.send(ev);
        }
    }

    /// One poll tick: maybe-install a changed snapshot, then ALWAYS sweep,
    /// then reconcile the static-peer dials. `bytes` is the snapshot file's
    /// current content (`None` = absent/unreadable — keep the installed set
    /// and keep polling).
    pub(crate) fn on_tick(&mut self, bytes: Option<Vec<u8>>) {
        if let Some(bytes) = bytes {
            if self.last_snapshot_bytes.as_deref() != Some(bytes.as_slice()) {
                self.try_install(&bytes, SnapshotSource::File);
                // Remember the bytes regardless of verdict: an unchanged
                // (still-bad) file must not re-log every tick.
                self.last_snapshot_bytes = Some(bytes);
            }
        }
        self.sweep();
        self.reconcile_redials();
    }

    /// Decode + verify + install-iff-greater — the ONE install gate; the
    /// file source and the coordinator source both land here (highest valid
    /// epoch wins by construction; no precedence machinery). A hard
    /// verification `Err` keeps the installed set (fail closed); an
    /// equal-or-lower epoch is refused — the untrusted snapshot channel
    /// cannot replay stale state to un-revoke (the caller-owned
    /// byzantion/1.2 contract). Returns whether the candidate installed.
    fn try_install(&mut self, bytes: &[u8], source: SnapshotSource) -> bool {
        let snapshot = match SignedSnapshot::decode(bytes) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(target: "mesh", error = %format!("decode: {e}"), source = %source, "snapshot_rejected");
                self.emit_event(MeshEvent::SnapshotRejected {
                    reason: format!("decode: {e}"),
                    source: source.as_str(),
                });
                return false;
            }
        };
        let candidate = match AuthorizedSet::from_snapshot(
            &snapshot,
            &self.root_pub,
            now_unix(),
            self.policy,
        ) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(target: "mesh", error = %e, source = %source, "snapshot_rejected");
                self.emit_event(MeshEvent::SnapshotRejected {
                    reason: format!("verify: {e}"),
                    source: source.as_str(),
                });
                return false;
            }
        };
        let (epoch, members, removed) = {
            let mut cur = self
                .authorized
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            if candidate.epoch() <= cur.epoch() {
                let (current, cand) = (cur.epoch(), candidate.epoch());
                drop(cur);
                // Steady-state sources don't spam this: the file path
                // dedups unchanged bytes, and a coordinator only sends when
                // it holds strictly newer than the client's claim — a
                // refusal here is a genuinely stale channel.
                tracing::warn!(target: "mesh", current, candidate = cand, source = %source, "snapshot_rollback_refused");
                self.emit_event(MeshEvent::SnapshotRejected {
                    reason: format!("rollback_refused: current={current} candidate={cand}"),
                    source: source.as_str(),
                });
                return false;
            }
            let removed: Vec<MeshId> = cur
                .member_ids()
                .filter(|id| !candidate.contains(id))
                .copied()
                .collect();
            *cur = candidate;
            (cur.epoch(), cur.len(), removed)
        };
        {
            let mut installed = self
                .installed
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            installed.bytes = Some(bytes.to_vec());
            installed.epoch = epoch;
        }
        tracing::info!(target: "mesh", epoch, members, source = %source, "snapshot_installed");
        self.emit_event(MeshEvent::SnapshotInstalled {
            epoch,
            members,
            authority_key_sec1: self.root_pub.clone(),
            source: source.as_str(),
        });
        for peer in removed {
            self.emit_event(MeshEvent::PeerRemoved { peer, epoch });
        }
        #[cfg(test)]
        self.tap(TapEvent::SnapshotInstalled {
            epoch,
            source: match source {
                SnapshotSource::File => "file",
                SnapshotSource::Coordinator => "coordinator",
            },
        });
        true
    }

    /// Close every registered connection whose peer is not in the installed
    /// set. Runs EVERY tick (see the module docs); idempotent and cheap when
    /// nothing is revoked-live.
    fn sweep(&mut self) {
        let kill: Vec<ConnKey> = {
            let set = self
                .authorized
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            self.registry
                .iter()
                .filter(|(peer, _)| !set.contains(peer))
                .flat_map(|(peer, conns)| {
                    conns.iter().map(|c| ConnKey {
                        peer: *peer,
                        id: c.id,
                    })
                })
                .collect()
        };
        for key in kill {
            self.terminate(key, Input::Revoked, None);
        }
    }

    /// The current dial-target list: the static list (the manual override —
    /// operator hints/relay beat directory data for the same peer), then
    /// derived targets from `AuthorizedSet` ∩ directory entries advertising
    /// `presence` (byzantion/2.1; full-mesh this phase — the recorded
    /// trigger for smarter topology is fleet-scale pain / phase-4 routing).
    /// Never self, never a non-member (membership re-checked per-candidate
    /// in `reconcile_redials`, as always).
    fn dial_targets(&self) -> Vec<StaticPeer> {
        let mut targets = self.static_peers.clone();
        let static_ids: std::collections::HashSet<MeshId> = targets.iter().map(|p| p.id).collect();
        for (id, (presence, relay_url)) in &self.directory {
            if *id == self.local_id || static_ids.contains(id) || !presence {
                continue;
            }
            targets.push(StaticPeer {
                id: *id,
                relay_url: relay_url.clone(),
                hints: vec![],
            });
        }
        targets
    }

    /// Schedule a dial for every target (static + derived) that is
    /// authorized, has no live connection, and has no dial in flight.
    /// Revoked/absent peers are never dialed (checked here AND re-checked
    /// pre-dial inside the task); inbound-only peers are not in this list
    /// and are never redialed.
    fn reconcile_redials(&mut self) {
        let targets = self.dial_targets();
        for target in targets {
            let peer = target.id;
            if self.registry.get(&peer).is_some_and(|v| !v.is_empty()) {
                continue;
            }
            let authorized = self
                .authorized
                .read()
                .map(|s| s.contains(&peer))
                .unwrap_or(false);
            if !authorized {
                continue;
            }
            let state = self.redial.entry(peer).or_default();
            if state.inflight {
                continue;
            }
            state.inflight = true;
            let delay = backoff_delay(state.attempt);
            let transport = self.transport.clone();
            let authorized = self.authorized.clone();
            let tx = self.tx.clone();
            self.tasks.spawn(async move {
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                // Pre-dial re-check: the peer may have been revoked while we
                // backed off.
                let still_member = authorized
                    .read()
                    .map(|s| s.contains(&target.id))
                    .unwrap_or(false);
                if !still_member {
                    let _ = tx
                        .send(Event::DialFailed {
                            peer: target.id,
                            attempted: false,
                        })
                        .await;
                    return;
                }
                let dial = async {
                    match &target.relay_url {
                        Some(url) => {
                            transport
                                .dial_with_relay(target.id, url, &target.hints, PRESENCE_ALPN)
                                .await
                        }
                        None => transport.dial(target.id, &target.hints, PRESENCE_ALPN).await,
                    }
                };
                // Bound the attempt: a wedged dial must not park the redial
                // machinery forever (inflight stays true until we report).
                let res = match tokio::time::timeout(Duration::from_secs(30), dial).await {
                    Ok(r) => r,
                    Err(_) => Err(MeshError::Dial("dial timed out".into())),
                };
                match res {
                    Ok(conn) => {
                        let _ = tx
                            .send(Event::Dialed {
                                peer: target.id,
                                conn,
                            })
                            .await;
                    }
                    Err(e) => {
                        tracing::debug!(target: "mesh", peer = %hex(&target.id), error = %e, "mesh dial failed");
                        let _ = tx
                            .send(Event::DialFailed {
                                peer: target.id,
                                attempted: true,
                            })
                            .await;
                    }
                }
            });
        }
    }

    /// THE one registration point — `Event::Accepted` and `Event::Dialed`
    /// both funnel here, so both directions are supervised identically.
    fn register(&mut self, conn: Box<dyn MeshConn>, direction: Direction) {
        // The endpoint binds only the presence ALPN, so accept() cannot yield
        // another one; this screams when a2a/inference ALPNs are eventually
        // multiplexed onto this endpoint without growing routing here.
        debug_assert_eq!(conn.alpn(), PRESENCE_ALPN);
        let peer = conn.peer_id();
        let id = self.next_conn_id;
        self.next_conn_id += 1;
        let key = ConnKey { peer, id };
        let conn: Arc<dyn MeshConn> = Arc::from(conn);
        let machine = ConnMachine::new(self.thresholds());
        self.registry.entry(peer).or_default().push(SupervisedConn {
            id,
            conn: conn.clone(),
            direction,
            machine,
            last_rtt: None,
        });
        tracing::info!(target: "mesh", peer = %hex(&peer), direction = %direction, "conn_registered");
        #[cfg(test)]
        self.tap(TapEvent::Registered {
            peer,
            direction: match direction {
                Direction::WeDialed => "we_dialed",
                Direction::TheyDialed => "they_dialed",
            },
        });
        self.emit_presence(peer, "connected");
        self.tasks.spawn(keepalive::pinger(
            conn.clone(),
            key,
            self.keepalive.interval,
            self.tx.clone(),
        ));
        self.tasks
            .spawn(keepalive::attendant(conn.clone(), key, self.tx.clone()));
        self.tasks
            .spawn(keepalive::watcher(conn, key, self.tx.clone()));
        // Insert-then-check: a peer revoked between admission and this insert
        // is torn down immediately, by the SAME path the sweep uses. The
        // every-tick sweep remains the load-bearing guarantee.
        let authorized = self
            .authorized
            .read()
            .map(|s| s.contains(&peer))
            .unwrap_or(false);
        if !authorized {
            self.terminate(key, Input::Revoked, None);
        }
    }

    pub(crate) fn on_event(&mut self, ev: Event) {
        match ev {
            Event::Accepted(conn) => self.register(conn, Direction::TheyDialed),
            Event::Dialed { peer, conn } => {
                if let Some(state) = self.redial.get_mut(&peer) {
                    state.attempt = 0;
                    state.inflight = false;
                }
                self.register(conn, Direction::WeDialed);
            }
            Event::DialFailed { peer, attempted } => {
                if let Some(state) = self.redial.get_mut(&peer) {
                    state.inflight = false;
                    if attempted {
                        // Saturate well past the 60 s backoff cap.
                        state.attempt = state.attempt.saturating_add(1).min(16);
                    }
                }
            }
            Event::Pong { key, rtt } => {
                let Some(step) = self.with_entry(key, |e| {
                    e.last_rtt = Some(rtt);
                    e.machine.on_input(Input::Pong)
                }) else {
                    return;
                };
                if step.transition.is_some() {
                    self.emit_presence(key.peer, "pong");
                }
            }
            Event::PathReportTick { key } => self.emit_path_report(key),
            Event::MissedPing { key } => {
                let Some((step, misses)) = self.with_entry(key, |e| {
                    (e.machine.on_input(Input::MissedPing), e.machine.misses())
                }) else {
                    return;
                };
                match step.transition.as_ref().map(|(_, to)| to) {
                    Some(ConnHealth::Gone(_)) => self.remove_and_report(key, step.close),
                    Some(ConnHealth::Degraded) => {
                        self.emit_presence(key.peer, &format!("keepalive_missed({misses})"));
                    }
                    _ => {}
                }
            }
            Event::KeepaliveViolation { key } => {
                self.terminate(
                    key,
                    Input::TransportError("keepalive protocol violation".into()),
                    Some((CLOSE_PROTOCOL_ERROR, b"protocol-error" as &[u8])),
                );
            }
            Event::Closed { key, cause } => {
                // A key no longer registered was torn down locally (the
                // teardown path already reported it); keys are never reused,
                // so dropping is safe and idempotent.
                let input = match cause {
                    CloseCause::Peer { code, reason } => Input::PeerClosed {
                        code,
                        reason: String::from_utf8_lossy(&reason).into_owned(),
                    },
                    CloseCause::Transport(e) => Input::TransportError(e),
                    // We closed it outside a teardown path (endpoint drop):
                    // fold into the local-shutdown shape.
                    CloseCause::Local => Input::LocalShutdown,
                };
                self.terminate(key, input, None);
            }
            Event::CoordinatorSnapshot { bytes } => {
                // The coordinator source into the ONE gate. On install,
                // sweep IMMEDIATELY — a coordinator-delivered revocation
                // must not wait out a poll tick (the every-tick sweep
                // remains the load-bearing backstop).
                if self.try_install(&bytes, SnapshotSource::Coordinator) {
                    self.sweep();
                }
            }
            Event::DirectoryListing { entries } => {
                // Advisory, replaced wholesale; malformed ids are dropped
                // (the directory can never widen anything — membership
                // gates at dial AND admission).
                self.directory = entries
                    .into_iter()
                    .filter_map(|e| {
                        let id: MeshId = e.endpoint_id.as_slice().try_into().ok()?;
                        Some((
                            id,
                            (
                                e.services.iter().any(|s| s == crate::PRESENCE_SERVICE),
                                e.relay_url,
                            ),
                        ))
                    })
                    .collect();
                #[cfg(test)]
                self.tap(TapEvent::Directory {
                    ids: self.directory.keys().copied().collect(),
                });
            }
        }
    }

    /// Daemon shutdown: every supervised connection is closed
    /// `(0, b"shutdown")` and reported.
    pub(crate) fn shutdown(&mut self) {
        let keys: Vec<ConnKey> = self
            .registry
            .iter()
            .flat_map(|(peer, conns)| {
                conns.iter().map(|c| ConnKey {
                    peer: *peer,
                    id: c.id,
                })
            })
            .collect();
        for key in keys {
            self.terminate(key, Input::LocalShutdown, None);
        }
    }

    fn with_entry<T>(
        &mut self,
        key: ConnKey,
        f: impl FnOnce(&mut SupervisedConn) -> T,
    ) -> Option<T> {
        self.registry
            .get_mut(&key.peer)
            .and_then(|conns| conns.iter_mut().find(|c| c.id == key.id))
            .map(f)
    }

    /// Feed a terminal input to the entry's machine, then execute the
    /// resulting teardown. `override_close` replaces the machine's close
    /// directive (the protocol-violation close carries its own code).
    fn terminate(
        &mut self,
        key: ConnKey,
        input: Input,
        override_close: Option<(u32, &'static [u8])>,
    ) {
        let Some(step) = self.with_entry(key, |e| e.machine.on_input(input)) else {
            return;
        };
        self.remove_and_report(key, override_close.or(step.close));
    }

    /// Remove the entry, issue the close (when directed), log `conn_closed`,
    /// and recompute the peer's derived presence.
    fn remove_and_report(&mut self, key: ConnKey, close: Option<(u32, &'static [u8])>) {
        let Some(entry) = self.remove_entry(key) else {
            return;
        };
        if let Some((code, reason)) = close {
            entry.conn.close(code, reason);
        }
        let reason = match entry.machine.health() {
            ConnHealth::Gone(r) => r.to_string(),
            // Unreachable: entries are removed only through terminal inputs.
            _ => "unknown".to_string(),
        };
        tracing::info!(
            target: "mesh",
            peer = %hex(&key.peer),
            direction = %entry.direction,
            reason = %reason,
            "conn_closed"
        );
        #[cfg(test)]
        self.tap(TapEvent::Closed {
            peer: key.peer,
            reason: reason.clone(),
        });
        self.emit_presence(key.peer, &reason);
    }

    fn remove_entry(&mut self, key: ConnKey) -> Option<SupervisedConn> {
        let conns = self.registry.get_mut(&key.peer)?;
        let idx = conns.iter().position(|c| c.id == key.id)?;
        let entry = conns.swap_remove(idx);
        if conns.is_empty() {
            self.registry.remove(&key.peer);
        }
        Some(entry)
    }

    /// The periodic `path_report` telemetry (byzantion/1.4): one per
    /// supervised connection per keepalive interval, values verbatim from
    /// [`MeshConn::path`] read at emission time (`rtt_ms` is the transport's
    /// smoothed RTT; the keepalive RTT stays on `presence_changed`). DEBUG on
    /// target `mesh` — periodic telemetry, per the contract's level split.
    /// Advisory only, never a state or routing input. A key no longer
    /// registered is a late tick for a torn-down connection — dropped.
    fn emit_path_report(&mut self, key: ConnKey) {
        let Some((direction, m)) = self.with_entry(key, |e| (e.direction, e.conn.path())) else {
            return;
        };
        let path_kind = path_kind_str(m.path_kind);
        let rtt_ms = m
            .rtt_ms
            .map(|v| format!("{v:.1}"))
            .unwrap_or_else(|| "-".to_string());
        let relay_url = m.relay_url.unwrap_or_else(|| "-".to_string());
        tracing::debug!(
            target: "mesh",
            peer = %hex(&key.peer),
            direction = %direction,
            path_kind = %path_kind,
            rtt_ms = %rtt_ms,
            relay_url = %relay_url,
            "path_report"
        );
        #[cfg(test)]
        self.tap(TapEvent::PathReport {
            peer: key.peer,
            direction: match direction {
                Direction::WeDialed => "we_dialed",
                Direction::TheyDialed => "they_dialed",
            },
            path_kind,
            rtt_ms,
            relay_url,
        });
    }

    /// Recompute the peer's derived presence and log `presence_changed` if it
    /// moved. `reason` is the observation that triggered the recompute.
    fn emit_presence(&mut self, peer: MeshId, reason: &str) {
        let now = self
            .registry
            .get(&peer)
            .map(|conns| derive_peer(conns.iter().map(|c| c.machine.health())))
            .unwrap_or(PeerPresence::Gone);
        let before = self
            .last_presence
            .get(&peer)
            .copied()
            .unwrap_or(PeerPresence::Gone);
        if now == before {
            return;
        }
        // Advisory context only: the best RTT among the peer's live conns.
        let rtt_ms = self
            .registry
            .get(&peer)
            .and_then(|conns| conns.iter().filter_map(|c| c.last_rtt).min())
            .map(|d| d.as_secs_f64() * 1000.0);
        tracing::info!(
            target: "mesh",
            peer = %hex(&peer),
            from = %before,
            to = %now,
            reason = %reason,
            rtt_ms = rtt_ms.map(|v| format!("{v:.1}")).as_deref().unwrap_or("-"),
            "presence_changed"
        );
        #[cfg(test)]
        self.tap(TapEvent::Presence {
            peer,
            from: before.to_string(),
            to: now.to_string(),
            reason: reason.to_string(),
        });
        self.last_presence.insert(peer, now);
    }
}

/// Exponential redial backoff: attempt 0 dials immediately; failures back off
/// 1 s → 60 s (capped), jittered by up to +25% so a fleet of dialers does not
/// synchronize.
pub(crate) fn backoff_delay(attempt: u32) -> Duration {
    if attempt == 0 {
        return Duration::ZERO;
    }
    let base_secs = (1u64 << (attempt - 1).min(6)).min(60);
    let jitter_ms = rand_core::RngCore::next_u64(&mut rand_core::OsRng) % (base_secs * 250 + 1);
    Duration::from_secs(base_secs) + Duration::from_millis(jitter_ms)
}

/// The `path_report` log value for a [`PathKind`] — lowercase, the parsing
/// contract for the live-run harnesses (exhaustive: a new kind extends this
/// or fails to compile, never logs a guess).
fn path_kind_str(kind: proxenos_ipc::PathKind) -> &'static str {
    use proxenos_ipc::PathKind;
    match kind {
        PathKind::Direct => "direct",
        PathKind::Relay => "relay",
        PathKind::Mixed => "mixed",
        PathKind::Unknown => "unknown",
    }
}

pub(crate) fn hex(bytes: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

pub(crate) fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The daemon-facing supervisor: [`start`](Self::start) is the synchronous
/// startup gate (key custody, pinned root, bind — hard failures fail proxd
/// startup), [`run`](Self::run) is the long-running loop the daemon spawns
/// onto its task `JoinSet`.
pub struct MeshSupervisor {
    core: SupervisorCore,
    rx: mpsc::Receiver<Event>,
    snapshot_path: PathBuf,
    poll_interval: Duration,
    local_id: MeshId,
    /// Configured coordinators — one client task each (spawned by `run`).
    coordinators: Vec<CoordinatorPeer>,
    /// This node's own home-relay URL (the first configured relay) — the
    /// `relay_url` it self-publishes in its NodeAddr directory entry.
    self_relay_url: Option<String>,
    /// The seat's capability signing key, when provisioned (byzantion/3.1).
    capability_key: Option<CapabilityKey>,
}

impl MeshSupervisor {
    /// Bring the mesh endpoint up:
    ///
    /// 1. load/create the transport key (0600 custody — see `keyfile`);
    /// 2. read the pinned root public key (REQUIRED);
    /// 3. attempt the initial snapshot install (absent/invalid file = the
    ///    deny-all empty-set boot posture — logged, NOT fatal; the poll loop
    ///    keeps watching) and schedule the initial static-peer dials;
    /// 4. build the relay posture from config (`RelayMode::Custom` via
    ///    `RelayMap`, or `Disabled` when no relay is configured — never the
    ///    n0 default);
    /// 5. bind the endpoint on [`PRESENCE_ALPN`] only, with the
    ///    [`AdmissionHook`](proxenos_ipc::AdmissionHook) over the ONE shared set;
    /// 6. emit `mesh_started{policy, epoch, members, endpoint_id}` — the
    ///    startup line that names the resolved policy.
    pub async fn start(cfg: MeshConfig) -> Result<Self, MeshStartError> {
        let key = load_or_create_transport_key(&cfg.transport_key_path)?;
        let endpoint_id = key.endpoint_id();
        // byzantion/3.1: custody is enforced from birth (a present-but-open
        // or malformed keyfile fails startup like the transport key), but the
        // key itself is optional — the phase-3 rider's startup posture.
        let capability_key = load_capability_key(&cfg.capability_key_path)?;
        match &capability_key {
            Some(cap) => tracing::info!(
                target: "mesh",
                capability_pub = %hex(&cap.public_bytes()),
                "capability key loaded"
            ),
            None => tracing::info!(
                target: "mesh",
                path = %cfg.capability_key_path.display(),
                "no capability key; outbound a2a (byzantion/3.2) will refuse \
                 until one is provisioned"
            ),
        }
        let root_pub = std::fs::read(&cfg.root_pub_path).map_err(|e| MeshStartError::RootPub {
            path: cfg.root_pub_path.display().to_string(),
            source: e,
        })?;
        if cfg.policy == VerifierPolicy::AllowDevSoftware {
            tracing::warn!(
                target: "mesh",
                "mesh verifier policy is allow-dev-software: software-custody issuer \
                 chains are accepted (a dev/evidence posture, never production)"
            );
        }
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let transport = Arc::new(
            crate::endpoint::bind_endpoint(
                &key,
                vec![PRESENCE_ALPN.to_vec()],
                &cfg.relay_urls,
                authorized.clone(),
                cfg.loopback_only,
                cfg.lan_discovery,
            )
            .await?,
        );
        let (tx, rx) = mpsc::channel(1024);
        let mut core = SupervisorCore {
            transport,
            authorized,
            root_pub,
            policy: cfg.policy,
            keepalive: cfg.keepalive,
            static_peers: cfg.static_peers,
            local_id: endpoint_id,
            directory: HashMap::new(),
            installed: Arc::new(RwLock::new(InstalledSnapshot::default())),
            events: cfg.events,
            registry: HashMap::new(),
            last_presence: HashMap::new(),
            redial: HashMap::new(),
            last_snapshot_bytes: None,
            next_conn_id: 1,
            tx,
            tasks: JoinSet::new(),
            #[cfg(test)]
            tap: None,
        };
        // The immediate-first-tick idiom, run synchronously so mesh_started
        // reports the installed epoch/members (and the initial dials are
        // already scheduled when the loop starts).
        core.on_tick(std::fs::read(&cfg.snapshot_path).ok());
        let (epoch, members) = {
            let set = core
                .authorized
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            (set.epoch(), set.len())
        };
        tracing::info!(
            target: "mesh",
            policy = ?cfg.policy,
            epoch,
            members,
            endpoint_id = %hex(&endpoint_id),
            "mesh_started"
        );
        Ok(Self {
            core,
            rx,
            snapshot_path: cfg.snapshot_path,
            poll_interval: cfg.poll_interval,
            local_id: endpoint_id,
            coordinators: cfg.coordinators,
            self_relay_url: cfg.relay_urls.first().cloned(),
            capability_key,
        })
    }

    /// The seat's capability signing key, when provisioned — the
    /// byzantion/3.2 daemon-internal envelope mint reads this; `None` is the
    /// outbound-refusal posture (the phase-3 rider: the arm errors loudly
    /// naming the keyfile).
    pub fn capability_key(&self) -> Option<&CapabilityKey> {
        self.capability_key.as_ref()
    }

    /// This endpoint's mesh identity (the loggable half of the key).
    pub fn local_id(&self) -> MeshId {
        self.local_id
    }

    /// The locally bound socket addresses (dial hints for same-host/LAN
    /// peers — the hermetic tests' wiring).
    pub fn bound_sockets(&self) -> Vec<SocketAddr> {
        self.core.transport.bound_sockets()
    }

    /// The supervisor loop. Runs until `shutdown` cancels, then closes every
    /// supervised connection `(0, b"shutdown")` and drains its leaf tasks.
    pub async fn run(self, shutdown: CancellationToken) {
        let MeshSupervisor {
            mut core,
            mut rx,
            snapshot_path,
            poll_interval,
            local_id,
            coordinators,
            self_relay_url,
            // Unused by the 3.1 loop — byzantion/3.2's outbound a2a arm is
            // its consumer (the mint's signing key).
            capability_key: _capability_key,
        } = self;

        // One coordinator client per [[mesh.coordinators]] entry
        // (byzantion/2.1): dial-side only, feeding the ONE install gate via
        // Event::CoordinatorSnapshot; NOT supervised presence connections
        // (no keepalive/presence machine — coordinator liveness is fetch
        // success, and the register() PRESENCE_ALPN tripwire stays intact).
        for target in coordinators {
            core.tasks.spawn(crate::coordinator::client(
                core.transport.clone(),
                target,
                core.root_pub.clone(),
                crate::coord::NodeAddr {
                    endpoint_id: local_id.to_vec(),
                    services: vec![crate::PRESENCE_SERVICE.to_string()],
                    relay_url: self_relay_url.clone(),
                    published_at_unix: 0, // stamped per publish
                },
                core.installed.clone(),
                poll_interval,
                core.tx.clone(),
                shutdown.clone(),
            ));
        }

        // The accept loop: every admitted inbound connection funnels to the
        // ONE registration point via Event::Accepted.
        {
            let transport = core.transport.clone();
            let tx = core.tx.clone();
            let token = shutdown.clone();
            core.tasks.spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        _ = token.cancelled() => break,
                        res = transport.accept() => match res {
                            Ok(conn) => {
                                if tx.send(Event::Accepted(conn)).await.is_err() {
                                    break;
                                }
                            }
                            // accept() only errs when the endpoint closed.
                            Err(_) => break,
                        }
                    }
                }
            });
        }

        let mut ticker = tokio::time::interval(poll_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            // Reap finished leaf tasks (non-blocking; events and ticks drive
            // the loop often enough that completion never accumulates).
            while let Some(res) = core.tasks.try_join_next() {
                if let Err(e) = res {
                    if e.is_panic() {
                        tracing::warn!(target: "mesh", error = %e, "mesh task panicked");
                    }
                }
            }
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => break,
                _ = ticker.tick() => {
                    let bytes = tokio::fs::read(&snapshot_path).await.ok();
                    core.on_tick(bytes);
                }
                ev = rx.recv() => match ev {
                    Some(ev) => core.on_event(ev),
                    // Unreachable while core holds a tx clone; treat as stop.
                    None => break,
                },
            }
        }

        core.shutdown();
        rx.close();
        // The closed connections unblock the per-conn tasks; abort stragglers
        // (parked dial backoffs) after a short grace (the daemon JoinSet
        // drain pattern).
        let drained = tokio::time::timeout(Duration::from_secs(5), async {
            while core.tasks.join_next().await.is_some() {}
        })
        .await;
        if drained.is_err() {
            core.tasks.abort_all();
            while core.tasks.join_next().await.is_some() {}
        }
        tracing::debug!(target: "mesh", "mesh supervisor stopped");
    }
}

// The hermetic supervisor matrix: real iroh endpoint pairs over `bind_local`
// (loopback, RelayMode::Disabled, explicit hints — no discovery, no n0
// contact; the H1 test's localhost pattern), plus the DETERMINISTIC
// sweep-race test driven through the core's synchronous step methods with a
// stubbed connection (no timers, no run loop). ms-scale knobs with generous
// timeout multipliers — the known flaky-under-full-suite-load precedent:
// re-run, don't debug, if a timeout fires under load.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::load_or_create_transport_key;
    use proxenos_ipc::{AdmissionHook, MeshStream, PathMetrics};
    use proxenos_mesh_cert::{CertPayload, MeshRoot};
    use std::path::Path;

    const NEVER_EXPIRES: u64 = u64::MAX;
    /// Generous outer bound for every await (the ~20x multiplier discipline).
    const PATIENCE: Duration = Duration::from_secs(15);

    fn random_secret() -> iroh::SecretKey {
        let mut seed = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
        iroh::SecretKey::from_bytes(&seed)
    }

    fn member_payload(id: [u8; 32], device: &str) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: NEVER_EXPIRES,
            format_version: 0, // stamped by mint
            capability_pubkey: vec![],
            transport_key_kind: 0, // stamped by mint
            not_before_unix: 0,
            key_provenance: 0,       // stamped by mint
            issuer_key_sec1: vec![], // stamped by mint
        }
    }

    fn snapshot_bytes(
        root: &MeshRoot,
        epoch: u64,
        members: &[([u8; 32], &str)],
        revoked: &[&str],
    ) -> Vec<u8> {
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| root.mint(member_payload(*id, dev)).unwrap())
            .collect();
        root.sign_snapshot(epoch, &certs, revoked).encode_to_vec()
    }

    fn set_from(bytes: &[u8], root_pub: &[u8]) -> AuthorizedSet {
        AuthorizedSet::from_snapshot(
            &SignedSnapshot::decode(bytes).unwrap(),
            root_pub,
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap()
    }

    /// Start a supervisor with the test tap installed.
    async fn start_tapped(cfg: MeshConfig) -> (mpsc::UnboundedReceiver<TapEvent>, MeshSupervisor) {
        let mut sup = MeshSupervisor::start(cfg).await.unwrap();
        let (tx, rx) = mpsc::unbounded_channel();
        sup.core.tap = Some(tx);
        (rx, sup)
    }

    async fn await_tap(
        rx: &mut mpsc::UnboundedReceiver<TapEvent>,
        what: &str,
        mut pred: impl FnMut(&TapEvent) -> bool,
    ) -> TapEvent {
        tokio::time::timeout(PATIENCE, async {
            loop {
                let ev = rx.recv().await.expect("tap closed");
                if pred(&ev) {
                    return ev;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timeout waiting for tap event: {what}"))
    }

    /// A raw seam peer that accepts inbound connections (driving their
    /// handshakes), holds them, and reports each one's close cause.
    fn spawn_close_reporter(t: Arc<IrohTransport>) -> mpsc::UnboundedReceiver<CloseCause> {
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok(conn) = t.accept().await {
                let tx = tx.clone();
                tokio::spawn(async move {
                    let cause = conn.closed().await;
                    let _ = tx.send(cause);
                });
            }
        });
        rx
    }

    /// Keepalive knobs that never fire within a test (for scenarios about
    /// teardown, not liveness): the first ping goes out immediately, but no
    /// miss can accumulate before the ten-minute second tick.
    fn inert_keepalive() -> KeepaliveConfig {
        KeepaliveConfig {
            interval: Duration::from_secs(600),
            degraded_misses: 2,
            gone_misses: 4,
        }
    }

    struct Paths {
        root_pub: std::path::PathBuf,
        snapshot: std::path::PathBuf,
        key: std::path::PathBuf,
    }

    fn write_paths(dir: &Path, root: &MeshRoot, snapshot_bytes: &[u8]) -> Paths {
        let paths = Paths {
            root_pub: dir.join("root-pub.sec1"),
            snapshot: dir.join("snapshot.bin"),
            key: dir.join("mesh/transport.key"),
        };
        std::fs::write(&paths.root_pub, root.root_public_sec1()).unwrap();
        std::fs::write(&paths.snapshot, snapshot_bytes).unwrap();
        paths
    }

    fn config(
        paths: &Paths,
        keepalive: KeepaliveConfig,
        static_peers: Vec<StaticPeer>,
    ) -> MeshConfig {
        MeshConfig {
            root_pub_path: paths.root_pub.clone(),
            snapshot_path: paths.snapshot.clone(),
            transport_key_path: paths.key.clone(),
            capability_key_path: paths.key.with_file_name("capability.key"),
            policy: VerifierPolicy::AllowDevSoftware,
            relay_urls: vec![],
            keepalive,
            poll_interval: Duration::from_millis(50),
            static_peers,
            coordinators: vec![],
            lan_discovery: false,
            loopback_only: true,
            events: None,
        }
    }

    #[tokio::test]
    async fn capability_key_custody_at_startup() {
        // byzantion/3.1's startup posture: absent = Ok(None) — the
        // outbound-refusal posture, never fatal; provisioned = loaded with
        // the seed's public half; present-but-open = startup FAILS (custody
        // is enforced from birth, the transport-key discipline).
        let dir = tempfile::tempdir().unwrap();
        let root = MeshRoot::generate();
        let paths = write_paths(dir.path(), &root, b"");
        let cap_path = paths.key.with_file_name("capability.key");

        let sup = MeshSupervisor::start(config(&paths, inert_keepalive(), vec![]))
            .await
            .unwrap();
        assert!(sup.capability_key().is_none());
        assert!(!cap_path.exists(), "startup must never generate the key");
        drop(sup);

        let seed = [3u8; 32];
        std::fs::create_dir_all(cap_path.parent().unwrap()).unwrap();
        std::fs::write(&cap_path, hex(&seed)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cap_path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let sup = MeshSupervisor::start(config(&paths, inert_keepalive(), vec![]))
            .await
            .unwrap();
        let expected = proxenos_mesh_cert::CapabilityKey::from_seed(&seed).public_bytes();
        assert_eq!(
            sup.capability_key().map(|k| k.public_bytes()),
            Some(expected)
        );
        drop(sup);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cap_path, std::fs::Permissions::from_mode(0o640)).unwrap();
            let err = MeshSupervisor::start(config(&paths, inert_keepalive(), vec![]))
                .await
                .err()
                .expect("an open capability keyfile must fail startup");
            assert!(matches!(err, MeshStartError::Keyfile(_)));
        }
    }

    #[tokio::test]
    async fn teardown_on_epoch_advance_closes_both_directions_and_spares_unaffected() {
        let dir = tempfile::tempdir().unwrap();
        // The supervisor's key must exist before minting (certs bind the id).
        let key_path = dir.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let (sk_d, sk_b) = (random_secret(), random_secret());
        let (id_d, id_b) = (*sk_d.public().as_bytes(), *sk_b.public().as_bytes());
        let root = MeshRoot::generate();
        let members = [(id_a, "dev-a"), (id_d, "dev-d"), (id_b, "dev-b")];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let snap2 = snapshot_bytes(&root, 2, &members, &["dev-d"]);
        let paths = write_paths(dir.path(), &root, &snap1);

        // d and b are raw seam peers on the epoch-1 set — d deliberately
        // KEEPS it after the revocation (the stale-map dialer).
        let peer_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let d = Arc::new(
            IrohTransport::bind_local(
                sk_d,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set.clone()),
            )
            .await
            .unwrap(),
        );
        let b = Arc::new(
            IrohTransport::bind_local(
                sk_b,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set),
            )
            .await
            .unwrap(),
        );
        let mut d_causes = spawn_close_reporter(d.clone());

        // S static-dials d only; b will dial in (inbound-only).
        let cfg = config(
            &paths,
            inert_keepalive(),
            vec![StaticPeer {
                id: id_d,
                relay_url: None,
                hints: d.bound_sockets(),
            }],
        );
        let (mut tap, sup) = start_tapped(cfg).await;
        assert_eq!(sup.local_id(), id_a);
        let s_hints = sup.bound_sockets();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        // Both directions with d, plus the unaffected inbound b.
        await_tap(
            &mut tap,
            "we_dialed d",
            |e| matches!(e, TapEvent::Registered { peer, direction: "we_dialed" } if *peer == id_d),
        )
        .await;
        let d_conn = d.dial(id_a, &s_hints, PRESENCE_ALPN).await.unwrap();
        await_tap(&mut tap, "they_dialed d", |e| {
            matches!(e, TapEvent::Registered { peer, direction: "they_dialed" } if *peer == id_d)
        })
        .await;
        let b_conn = b.dial(id_a, &s_hints, PRESENCE_ALPN).await.unwrap();
        await_tap(
            &mut tap,
            "they_dialed b",
            |e| matches!(e, TapEvent::Registered { peer, .. } if *peer == id_b),
        )
        .await;

        // THE SWAP: the epoch-2 snapshot (d revoked) lands on S's file.
        std::fs::write(&paths.snapshot, &snap2).unwrap();

        // Both of d's connections close, reason revoked; presence goes gone.
        for i in 0..2 {
            let ev = await_tap(
                &mut tap,
                "conn_closed(revoked) for d",
                |e| matches!(e, TapEvent::Closed { peer, .. } if *peer == id_d),
            )
            .await;
            match ev {
                TapEvent::Closed { reason, .. } => {
                    assert_eq!(reason, "revoked", "close #{i} reason");
                }
                _ => unreachable!(),
            }
        }
        await_tap(&mut tap, "presence gone(revoked) for d", |e| {
            matches!(
                e,
                TapEvent::Presence { peer, to, reason, .. }
                    if *peer == id_d && to == "gone" && reason == "revoked"
            )
        })
        .await;

        // d OBSERVED the application close on both directions: its dialed
        // conn and its accepted conn each carry (2, "revoked").
        let expect = CloseCause::Peer {
            code: 2,
            reason: b"revoked".to_vec(),
        };
        let dialed_cause = tokio::time::timeout(PATIENCE, d_conn.closed())
            .await
            .expect("d's dialed conn close");
        assert_eq!(dialed_cause, expect);
        let accepted_cause = tokio::time::timeout(PATIENCE, d_causes.recv())
            .await
            .expect("d's accepted conn close")
            .unwrap();
        assert_eq!(accepted_cause, expect);

        // The revoked stale-map dialer redials: d's OWN hook (epoch 1) still
        // allows, so the refusal is S's admission. The reject may surface as
        // a dial error OR as an immediate (1, unauthorized) close on a
        // transiently-established connection — the H1 property is that it
        // never reaches S's application layer (the tap-silence check below).
        match d.dial(id_a, &s_hints, PRESENCE_ALPN).await {
            Err(_) => {}
            Ok(conn) => {
                let cause = tokio::time::timeout(PATIENCE, conn.closed())
                    .await
                    .expect("refused redial must die");
                assert_eq!(
                    cause,
                    CloseCause::Peer {
                        code: 1,
                        reason: b"unauthorized: endpoint not in mesh membership".to_vec(),
                    },
                    "the refusal is S's admission reject"
                );
            }
        }

        // S never redials d, and b is unaffected throughout: several poll
        // ticks of tap silence for both.
        tokio::time::sleep(Duration::from_millis(400)).await;
        while let Ok(ev) = tap.try_recv() {
            match &ev {
                TapEvent::Registered { peer, .. } => {
                    assert_ne!(*peer, id_d, "revoked peer must not be redialed: {ev:?}");
                }
                TapEvent::Closed { peer, .. } | TapEvent::Presence { peer, .. } => {
                    assert_ne!(*peer, id_b, "unaffected peer must stay up: {ev:?}");
                }
                TapEvent::PathReport { peer, .. } => {
                    // A report for d after the sweep would mean a supervised
                    // connection survived the revocation.
                    assert_ne!(*peer, id_d, "no telemetry for a torn-down peer: {ev:?}");
                }
                // No coordinator is configured in this scenario; nothing to
                // assert on the 2.1 events.
                TapEvent::SnapshotInstalled { .. } | TapEvent::Directory { .. } => {}
            }
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(100), b_conn.closed())
                .await
                .is_err(),
            "unaffected peer's connection stayed open"
        );

        token.cancel();
        run.await.unwrap();
    }

    #[tokio::test]
    async fn equal_or_lower_epoch_is_refused_and_tears_nothing_down() {
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let sk_d = random_secret();
        let id_d = *sk_d.public().as_bytes();
        let root = MeshRoot::generate();
        let members = [(id_a, "dev-a"), (id_d, "dev-d")];
        // S BOOTS on epoch 2 (nobody revoked); the refusal candidates are a
        // LOWER epoch and a DIFFERENT same-epoch snapshot, both revoking d.
        let snap2 = snapshot_bytes(&root, 2, &members, &[]);
        let snap1_revoking = snapshot_bytes(&root, 1, &members, &["dev-d"]);
        let snap2_revoking = snapshot_bytes(&root, 2, &members, &["dev-d"]);
        let snap3_revoking = snapshot_bytes(&root, 3, &members, &["dev-d"]);
        let paths = write_paths(dir.path(), &root, &snap2);

        let peer_set = Arc::new(RwLock::new(set_from(&snap2, &root.root_public_sec1())));
        let d = Arc::new(
            IrohTransport::bind_local(
                sk_d,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set),
            )
            .await
            .unwrap(),
        );
        let mut d_causes = spawn_close_reporter(d.clone());

        let cfg = config(
            &paths,
            inert_keepalive(),
            vec![StaticPeer {
                id: id_d,
                relay_url: None,
                hints: d.bound_sockets(),
            }],
        );
        let (mut tap, sup) = start_tapped(cfg).await;
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));
        await_tap(
            &mut tap,
            "we_dialed d",
            |e| matches!(e, TapEvent::Registered { peer, .. } if *peer == id_d),
        )
        .await;

        // Lower epoch: refused, NO teardown across several poll ticks.
        std::fs::write(&paths.snapshot, &snap1_revoking).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        // Equal epoch (different bytes): refused, NO teardown.
        std::fs::write(&paths.snapshot, &snap2_revoking).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        while let Ok(ev) = tap.try_recv() {
            assert!(
                !matches!(ev, TapEvent::Closed { .. }),
                "equal/lower epoch must tear nothing down: {ev:?}"
            );
        }

        // A GREATER epoch with the same revocation proves the swap mechanism
        // works — the refusals above were the epoch contract, not breakage.
        std::fs::write(&paths.snapshot, &snap3_revoking).unwrap();
        let ev = await_tap(
            &mut tap,
            "conn_closed(revoked) for d",
            |e| matches!(e, TapEvent::Closed { peer, .. } if *peer == id_d),
        )
        .await;
        assert!(matches!(ev, TapEvent::Closed { reason, .. } if reason == "revoked"));
        let cause = tokio::time::timeout(PATIENCE, d_causes.recv())
            .await
            .expect("d observed the close")
            .unwrap();
        assert_eq!(
            cause,
            CloseCause::Peer {
                code: 2,
                reason: b"revoked".to_vec(),
            }
        );

        token.cancel();
        run.await.unwrap();
    }

    #[tokio::test]
    async fn keepalive_timeout_degrades_then_goes_gone_with_the_close_observed() {
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let sk_p = random_secret();
        let id_p = *sk_p.public().as_bytes();
        let root = MeshRoot::generate();
        let members = [(id_a, "dev-a"), (id_p, "dev-p")];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let paths = write_paths(dir.path(), &root, &snap1);

        // p accepts and holds the connection but never speaks the keepalive
        // protocol (a wedged application over a live transport — exactly the
        // case the keepalive verdict exists for).
        let peer_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let p = Arc::new(
            IrohTransport::bind_local(
                sk_p,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(peer_set),
            )
            .await
            .unwrap(),
        );
        let mut p_causes = spawn_close_reporter(p.clone());

        let cfg = config(
            &paths,
            KeepaliveConfig {
                interval: Duration::from_millis(50),
                degraded_misses: 2,
                gone_misses: 4,
            },
            vec![StaticPeer {
                id: id_p,
                relay_url: None,
                hints: p.bound_sockets(),
            }],
        );
        let (mut tap, sup) = start_tapped(cfg).await;
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        // The full observed presence arc: connected → degraded → gone.
        await_tap(&mut tap, "presence up", |e| {
            matches!(
                e,
                TapEvent::Presence { peer, to, reason, .. }
                    if *peer == id_p && to == "up" && reason == "connected"
            )
        })
        .await;
        let degraded = await_tap(&mut tap, "presence degraded", |e| {
            matches!(
                e,
                TapEvent::Presence { peer, to, .. } if *peer == id_p && to == "degraded"
            )
        })
        .await;
        assert!(
            matches!(&degraded, TapEvent::Presence { reason, .. } if reason.starts_with("keepalive_missed(")),
            "degraded reason names the observed misses: {degraded:?}"
        );
        await_tap(&mut tap, "conn_closed keepalive_timeout", |e| {
            matches!(
                e,
                TapEvent::Closed { peer, reason } if *peer == id_p && reason == "keepalive_timeout"
            )
        })
        .await;
        await_tap(&mut tap, "presence gone(keepalive_timeout)", |e| {
            matches!(
                e,
                TapEvent::Presence { peer, to, reason, .. }
                    if *peer == id_p && to == "gone" && reason == "keepalive_timeout"
            )
        })
        .await;

        // The peer observed OUR verdict close: (3, "keepalive-timeout").
        let cause = tokio::time::timeout(PATIENCE, p_causes.recv())
            .await
            .expect("p observed the close")
            .unwrap();
        assert_eq!(
            cause,
            CloseCause::Peer {
                code: 3,
                reason: b"keepalive-timeout".to_vec(),
            }
        );

        token.cancel();
        run.await.unwrap();
    }

    #[tokio::test]
    async fn two_supervisors_sustain_up_and_graceful_shutdown_carries_the_cause() {
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        let key_a = dir_a.path().join("mesh/transport.key");
        let key_b = dir_b.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_a).unwrap().endpoint_id();
        let id_b = load_or_create_transport_key(&key_b).unwrap().endpoint_id();
        let root = MeshRoot::generate();
        let members = [(id_a, "dev-a"), (id_b, "dev-b")];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let paths_a = write_paths(dir_a.path(), &root, &snap1);
        let paths_b = write_paths(dir_b.path(), &root, &snap1);

        let knobs = KeepaliveConfig {
            interval: Duration::from_millis(50),
            degraded_misses: 2,
            gone_misses: 4,
        };

        // B first (no static peers), then A static-dialing B.
        let (mut tap_b, sup_b) = start_tapped(config(&paths_b, knobs, vec![])).await;
        let b_hints = sup_b.bound_sockets();
        let token_b = CancellationToken::new();
        let run_b = tokio::spawn(sup_b.run(token_b.clone()));

        let (mut tap_a, sup_a) = start_tapped(config(
            &paths_a,
            knobs,
            vec![StaticPeer {
                id: id_b,
                relay_url: None,
                hints: b_hints,
            }],
        ))
        .await;
        let token_a = CancellationToken::new();
        let run_a = tokio::spawn(sup_a.run(token_a.clone()));

        await_tap(
            &mut tap_a,
            "a: presence up for b",
            |e| matches!(e, TapEvent::Presence { peer, to, .. } if *peer == id_b && to == "up"),
        )
        .await;
        await_tap(
            &mut tap_b,
            "b: presence up for a",
            |e| matches!(e, TapEvent::Presence { peer, to, .. } if *peer == id_a && to == "up"),
        )
        .await;

        // Sustained Up across many keepalive intervals proves pings AND pongs
        // flow both ways (a broken keepalive would degrade within 2).
        tokio::time::sleep(Duration::from_millis(400)).await;
        for (tap, name) in [(&mut tap_a, "a"), (&mut tap_b, "b")] {
            while let Ok(ev) = tap.try_recv() {
                assert!(
                    !matches!(&ev, TapEvent::Presence { to, .. } if to != "up"),
                    "{name} lost presence under a healthy keepalive: {ev:?}"
                );
                assert!(
                    !matches!(ev, TapEvent::Closed { .. }),
                    "{name} lost a connection under a healthy keepalive: {ev:?}"
                );
            }
        }

        // Graceful shutdown of B: its side reports local_shutdown; A observes
        // the peer's (0, "shutdown") close — cause carried, fast (H8).
        token_b.cancel();
        run_b.await.unwrap();
        await_tap(&mut tap_b, "b: local_shutdown close", |e| {
            matches!(
                e,
                TapEvent::Closed { peer, reason } if *peer == id_a && reason == "local_shutdown"
            )
        })
        .await;
        let closed_on_a = await_tap(
            &mut tap_a,
            "a: peer_closed(shutdown)",
            |e| matches!(e, TapEvent::Closed { peer, .. } if *peer == id_b),
        )
        .await;
        assert!(
            matches!(
                &closed_on_a,
                TapEvent::Closed { reason, .. }
                    if reason == "peer_closed(code=0, reason=\"shutdown\")"
            ),
            "graceful close carries code AND reason: {closed_on_a:?}"
        );
        await_tap(
            &mut tap_a,
            "a: presence gone for b",
            |e| matches!(e, TapEvent::Presence { peer, to, .. } if *peer == id_b && to == "gone"),
        )
        .await;

        token_a.cancel();
        tokio::time::timeout(PATIENCE, run_a)
            .await
            .unwrap()
            .unwrap();
    }

    type CloseRecord = Vec<(u32, Vec<u8>)>;

    /// A `MeshConn` stub for the deterministic core tests: records `close`
    /// calls; all IO pends or errs (the per-conn tasks exit or park — the
    /// core under test never awaits them). `metrics` is what `path()`
    /// reports (default: `PathMetrics::default()`).
    #[derive(Clone)]
    struct StubConn {
        peer: MeshId,
        closes: Arc<std::sync::Mutex<CloseRecord>>,
        metrics: PathMetrics,
    }

    impl StubConn {
        fn new(peer: MeshId) -> Self {
            Self {
                peer,
                closes: Arc::new(std::sync::Mutex::new(Vec::new())),
                metrics: PathMetrics::default(),
            }
        }
        fn with_metrics(peer: MeshId, metrics: PathMetrics) -> Self {
            Self {
                metrics,
                ..Self::new(peer)
            }
        }
        fn closes(&self) -> Vec<(u32, Vec<u8>)> {
            self.closes.lock().unwrap().clone()
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for StubConn {
        fn peer_id(&self) -> MeshId {
            self.peer
        }
        fn alpn(&self) -> Vec<u8> {
            PRESENCE_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            self.metrics.clone()
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            Err(MeshError::Stream("stub".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            std::future::pending().await
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// The sweep-race property, deterministically (no timers, no run loop):
    /// the production step methods ARE the test surface.
    #[tokio::test]
    async fn sweep_every_tick_closes_conns_the_install_missed() {
        let sk_a = random_secret();
        let (id_a, id_d) = (
            *sk_a.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [(id_a, "dev-a"), (id_d, "dev-d")];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let snap2 = snapshot_bytes(&root, 2, &members, &["dev-d"]);

        let authorized = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk_a,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap(),
        );
        let (tx, _rx) = mpsc::channel(64);
        let mut core = SupervisorCore {
            transport,
            authorized: authorized.clone(),
            root_pub: root.root_public_sec1(),
            policy: VerifierPolicy::AllowDevSoftware,
            keepalive: inert_keepalive(),
            static_peers: vec![],
            local_id: id_a,
            directory: HashMap::new(),
            installed: Arc::new(RwLock::new(InstalledSnapshot::default())),
            events: None,
            registry: HashMap::new(),
            last_presence: HashMap::new(),
            redial: HashMap::new(),
            last_snapshot_bytes: Some(snap1.clone()),
            next_conn_id: 1,
            tx,
            tasks: JoinSet::new(),
            tap: None,
        };

        // Registered while authorized: survives (the re-check passes).
        let before = StubConn::new(id_d);
        core.register(Box::new(before.clone()), Direction::TheyDialed);
        assert!(before.closes().is_empty());

        // The revoking install: the SAME tick's sweep closes it (2, revoked).
        core.on_tick(Some(snap2.clone()));
        assert_eq!(before.closes(), vec![(2, b"revoked".to_vec())]);
        assert!(!core.registry.contains_key(&id_d));

        // The race window made flesh: a connection admitted against the old
        // set lands in the registry AFTER the install (bypassing register's
        // re-check by inserting directly). A change-triggered-only sweep
        // would never see it — the EVERY-TICK sweep on an UNCHANGED file
        // closes it.
        let raced = StubConn::new(id_d);
        let machine = ConnMachine::new(core.thresholds());
        core.registry.entry(id_d).or_default().push(SupervisedConn {
            id: 999,
            conn: Arc::new(raced.clone()),
            direction: Direction::TheyDialed,
            machine,
            last_rtt: None,
        });
        core.on_tick(Some(snap2.clone())); // unchanged bytes: NO install path
        assert_eq!(raced.closes(), vec![(2, b"revoked".to_vec())]);
        assert!(!core.registry.contains_key(&id_d));

        // The register-time re-check also kills a post-revocation insert
        // immediately (defense in depth; the sweep stays load-bearing).
        let after = StubConn::new(id_d);
        core.register(Box::new(after.clone()), Direction::WeDialed);
        assert_eq!(after.closes(), vec![(2, b"revoked".to_vec())]);

        // Rollback refusal: replaying the stale epoch-1 snapshot neither
        // installs nor un-revokes.
        core.on_tick(Some(snap1));
        let epoch = authorized
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .epoch();
        assert_eq!(epoch, 2, "install-iff-greater held");
    }

    /// byzantion/1.4 endpoint-pair half: `path_report`s arrive at the
    /// keepalive cadence with all five fields, `path_kind=direct` on loopback
    /// (`bind_local`, RelayMode::Disabled), no relay_url, and a real smoothed
    /// RTT — on BOTH sides, with each side's registered direction.
    #[tokio::test]
    async fn path_report_at_keepalive_cadence_with_direct_loopback_fields() {
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        let key_a = dir_a.path().join("mesh/transport.key");
        let key_b = dir_b.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_a).unwrap().endpoint_id();
        let id_b = load_or_create_transport_key(&key_b).unwrap().endpoint_id();
        let root = MeshRoot::generate();
        let members = [(id_a, "dev-a"), (id_b, "dev-b")];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let paths_a = write_paths(dir_a.path(), &root, &snap1);
        let paths_b = write_paths(dir_b.path(), &root, &snap1);
        let knobs = KeepaliveConfig {
            interval: Duration::from_millis(50),
            degraded_misses: 2,
            gone_misses: 4,
        };

        let (mut tap_b, sup_b) = start_tapped(config(&paths_b, knobs, vec![])).await;
        let b_hints = sup_b.bound_sockets();
        let token_b = CancellationToken::new();
        let run_b = tokio::spawn(sup_b.run(token_b.clone()));
        let (mut tap_a, sup_a) = start_tapped(config(
            &paths_a,
            knobs,
            vec![StaticPeer {
                id: id_b,
                relay_url: None,
                hints: b_hints,
            }],
        ))
        .await;
        let token_a = CancellationToken::new();
        let run_a = tokio::spawn(sup_a.run(token_a.clone()));

        // Four reports per side = four keepalive ticks each — the cadence
        // property is that they KEEP arriving, one per tick, while the pair
        // just sits there Up (no transition ever fires between them).
        for (tap, peer, direction, name) in [
            (&mut tap_a, id_b, "we_dialed", "a"),
            (&mut tap_b, id_a, "they_dialed", "b"),
        ] {
            for i in 0..4 {
                let ev = await_tap(
                    tap,
                    "path_report",
                    |e| matches!(e, TapEvent::PathReport { peer: p, .. } if *p == peer),
                )
                .await;
                let TapEvent::PathReport {
                    direction: d,
                    path_kind,
                    rtt_ms,
                    relay_url,
                    ..
                } = ev
                else {
                    unreachable!()
                };
                assert_eq!(d, direction, "{name} report #{i} direction");
                assert_eq!(
                    path_kind, "direct",
                    "{name} report #{i}: loopback is direct"
                );
                assert_eq!(relay_url, "-", "{name} report #{i}: no relay on loopback");
                assert!(
                    rtt_ms.parse::<f64>().is_ok_and(|v| v >= 0.0),
                    "{name} report #{i}: selected-path RTT populated, got {rtt_ms:?}"
                );
            }
        }

        token_a.cancel();
        run_a.await.unwrap();
        token_b.cancel();
        run_b.await.unwrap();
    }

    /// byzantion/1.4 step-method half (the sweep-race idiom): emission is
    /// UNCONDITIONAL — with NO pong ever flowing, and even once the machine
    /// has degraded, every `PathReportTick` still emits, with the values
    /// verbatim from `path()`; a tick for a torn-down key emits nothing.
    #[tokio::test]
    async fn path_report_unconditional_without_pongs_and_verbatim_from_path() {
        let sk_a = random_secret();
        let (id_a, id_p) = (
            *sk_a.public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let root = MeshRoot::generate();
        let members = [(id_a, "dev-a"), (id_p, "dev-p")];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let authorized = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let transport = Arc::new(
            IrohTransport::bind_local(
                sk_a,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap(),
        );
        let (tx, _rx) = mpsc::channel(64);
        let (tap_tx, mut tap) = mpsc::unbounded_channel();
        let mut core = SupervisorCore {
            transport,
            authorized,
            root_pub: root.root_public_sec1(),
            policy: VerifierPolicy::AllowDevSoftware,
            keepalive: inert_keepalive(),
            static_peers: vec![],
            local_id: id_a,
            directory: HashMap::new(),
            installed: Arc::new(RwLock::new(InstalledSnapshot::default())),
            events: None,
            registry: HashMap::new(),
            last_presence: HashMap::new(),
            redial: HashMap::new(),
            last_snapshot_bytes: Some(snap1),
            next_conn_id: 1,
            tx,
            tasks: JoinSet::new(),
            tap: Some(tap_tx),
        };

        let stub = StubConn::with_metrics(
            id_p,
            PathMetrics {
                path_kind: proxenos_ipc::PathKind::Relay,
                rtt_ms: Some(12.34),
                relay_url: Some("https://fsn1.relay.example".to_string()),
                path_changes: 0,
            },
        );
        core.register(Box::new(stub), Direction::WeDialed);
        let key = ConnKey { peer: id_p, id: 1 };
        while tap.try_recv().is_ok() {} // drain register's own tap events

        let expected = TapEvent::PathReport {
            peer: id_p,
            direction: "we_dialed",
            path_kind: "relay",
            rtt_ms: "12.3".to_string(),
            relay_url: "https://fsn1.relay.example".to_string(),
        };
        // Healthy, degraded after misses, still degrading — the tick emits
        // identically at every point; no pong is ever fed.
        for phase in ["fresh", "after_miss_1", "after_miss_2_degraded"] {
            core.on_event(Event::PathReportTick { key });
            assert_eq!(
                tap.try_recv().ok().as_ref(),
                Some(&expected),
                "path_report emitted unconditionally ({phase})"
            );
            core.on_event(Event::MissedPing { key });
            while tap.try_recv().is_ok() {} // presence transitions are not under test
        }

        // A late tick for a key that no longer exists (torn down / never
        // registered) is dropped silently.
        core.on_event(Event::PathReportTick {
            key: ConnKey {
                peer: id_p,
                id: 999,
            },
        });
        assert!(tap.try_recv().is_err(), "no report for an unknown key");
    }

    // ---- byzantion/2.1: the coordinator source, reconciliation, derived
    // dialing, and the one-gate source arbitration ----

    use crate::coord::{self, CoordRequest, CoordResponse, coord_request, coord_response};
    use std::sync::Mutex as StdMutex;

    /// A minimal in-test coordinator serving `proxenos/coord/1` from mutable
    /// stub state. The code under test is the DAEMON-SIDE client; the real
    /// server has its own matrix in proxenos-agora (right dependency
    /// direction — agora depends on this crate, never the reverse).
    #[derive(Default)]
    struct StubState {
        snapshot: Vec<u8>,
        epoch: u64,
        listing: Vec<coord::NodeAddr>,
        received_publishes: Vec<Vec<u8>>,
        received_dir_entries: Vec<coord::NodeAddr>,
    }

    fn stub_response(
        state: &Arc<StdMutex<StubState>>,
        authority: &[u8],
        req: CoordRequest,
    ) -> Option<CoordResponse> {
        let body = match req.body? {
            coord_request::Body::Fetch(f) => {
                if f.authority_key_sec1 != authority {
                    coord_response::Body::FetchRefused(coord::FetchRefused {
                        reason: "unknown authority".into(),
                    })
                } else {
                    let st = state.lock().unwrap();
                    match f.installed_epoch.cmp(&st.epoch) {
                        std::cmp::Ordering::Less => {
                            coord_response::Body::Newer(coord::FetchNewer {
                                snapshot: st.snapshot.clone(),
                            })
                        }
                        std::cmp::Ordering::Equal => {
                            coord_response::Body::NotNewer(coord::FetchNotNewer {})
                        }
                        std::cmp::Ordering::Greater => {
                            coord_response::Body::SendMeYours(coord::FetchSendMeYours {})
                        }
                    }
                }
            }
            coord_request::Body::Publish(pb) => {
                state.lock().unwrap().received_publishes.push(pb.snapshot);
                coord_response::Body::Installed(coord::PublishInstalled { epoch: 0 })
            }
            coord_request::Body::DirPublish(d) => {
                if let Some(entry) = d.entry {
                    state.lock().unwrap().received_dir_entries.push(entry);
                }
                coord_response::Body::DirAck(coord::DirectoryAck {})
            }
            coord_request::Body::DirQuery(_) => {
                coord_response::Body::Listing(coord::DirectoryListing {
                    entries: state.lock().unwrap().listing.clone(),
                })
            }
        };
        Some(CoordResponse { body: Some(body) })
    }

    /// Serve stub coordination on `transport`; a watch send pushes Notify to
    /// every live connection (the push path under test).
    fn spawn_stub_coord(
        transport: Arc<IrohTransport>,
        authority: Vec<u8>,
        state: Arc<StdMutex<StubState>>,
        notify_rx: tokio::sync::watch::Receiver<u64>,
    ) {
        tokio::spawn(async move {
            loop {
                let Ok(conn) = transport.accept().await else {
                    return;
                };
                let conn: Arc<dyn MeshConn> = Arc::from(conn);
                let state = state.clone();
                let authority = authority.clone();
                let mut rx = notify_rx.clone();
                tokio::spawn(async move {
                    loop {
                        tokio::select! {
                            res = conn.accept_stream() => {
                                let Ok(mut stream) = res else { return };
                                let Ok(req) = coord::read_frame::<_, CoordRequest>(&mut stream).await else {
                                    return;
                                };
                                let Some(resp) = stub_response(&state, &authority, req) else {
                                    return;
                                };
                                if coord::write_frame(&mut stream, &resp).await.is_err() {
                                    return;
                                }
                            }
                            res = rx.changed() => {
                                if res.is_err() { return; }
                                let epoch = *rx.borrow_and_update();
                                let Ok(mut stream) = conn.open_stream().await else { return };
                                let _ = coord::write_frame(&mut stream, &coord::Notify {
                                    authority_key_sec1: authority.clone(),
                                    epoch,
                                }).await;
                            }
                        }
                    }
                });
            }
        });
    }

    #[tokio::test]
    async fn coordinator_source_installs_via_push_and_tears_down_files_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("mesh/transport.key");
        let id_s = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let (sk_d, sk_c) = (random_secret(), random_secret());
        let (id_d, id_c) = (*sk_d.public().as_bytes(), *sk_c.public().as_bytes());
        let root = MeshRoot::generate();
        let members = [(id_s, "dev-s"), (id_d, "dev-d"), (id_c, "coordinator")];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let snap2 = snapshot_bytes(&root, 2, &members, &["dev-d"]);
        let paths = write_paths(dir.path(), &root, &snap1);

        // The stub coordinator + the raw presence peer d.
        let coord_set = Arc::new(RwLock::new(set_from(&snap1, &root.root_public_sec1())));
        let coord_transport = Arc::new(
            IrohTransport::bind_local(
                sk_c,
                vec![crate::COORD_ALPN.to_vec()],
                AdmissionHook::new(coord_set.clone()),
            )
            .await
            .unwrap(),
        );
        let state = Arc::new(StdMutex::new(StubState {
            snapshot: snap1.clone(),
            epoch: 1,
            ..Default::default()
        }));
        let (notify_tx, notify_rx) = tokio::sync::watch::channel(0u64);
        spawn_stub_coord(
            coord_transport.clone(),
            root.root_public_sec1(),
            state.clone(),
            notify_rx,
        );
        let d = Arc::new(
            IrohTransport::bind_local(
                sk_d,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(coord_set),
            )
            .await
            .unwrap(),
        );
        let mut d_causes = spawn_close_reporter(d.clone());

        // Poll deliberately way past PATIENCE: only the PUSH path can
        // deliver the update in time — this test pins push, the poll
        // backstop is the arbitration tests' territory.
        let mut cfg = config(
            &paths,
            inert_keepalive(),
            vec![StaticPeer {
                id: id_d,
                relay_url: None,
                hints: d.bound_sockets(),
            }],
        );
        cfg.poll_interval = Duration::from_secs(300);
        cfg.coordinators = vec![CoordinatorPeer {
            id: id_c,
            relay_url: None,
            hints: coord_transport.bound_sockets(),
        }];
        let (mut tap, sup) = start_tapped(cfg).await;
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));
        await_tap(
            &mut tap,
            "we_dialed d",
            |e| matches!(e, TapEvent::Registered { peer, .. } if *peer == id_d),
        )
        .await;

        // The coordinator advances to epoch 2 (d revoked) and pushes.
        {
            let mut st = state.lock().unwrap();
            st.snapshot = snap2.clone();
            st.epoch = 2;
        }
        notify_tx.send(2).unwrap();

        // Push → fetch → the ONE gate (source attributed) → immediate sweep.
        let ev = await_tap(&mut tap, "snapshot_installed(coordinator)", |e| {
            matches!(e, TapEvent::SnapshotInstalled { .. })
        })
        .await;
        assert!(
            matches!(
                ev,
                TapEvent::SnapshotInstalled {
                    epoch: 2,
                    source: "coordinator"
                }
            ),
            "the install attributes to the coordinator source: {ev:?}"
        );
        let ev = await_tap(
            &mut tap,
            "conn_closed(revoked) for d",
            |e| matches!(e, TapEvent::Closed { peer, .. } if *peer == id_d),
        )
        .await;
        assert!(matches!(ev, TapEvent::Closed { reason, .. } if reason == "revoked"));
        let cause = tokio::time::timeout(PATIENCE, d_causes.recv())
            .await
            .expect("d observed the close")
            .unwrap();
        assert_eq!(
            cause,
            CloseCause::Peer {
                code: 2,
                reason: b"revoked".to_vec(),
            }
        );

        // Zero consumer file touches: the snapshot file still holds epoch 1.
        assert_eq!(
            std::fs::read(&paths.snapshot).unwrap(),
            snap1,
            "the coordinator channel must never rewrite the consumer's file"
        );

        token.cancel();
        run.await.unwrap();
    }

    #[tokio::test]
    async fn client_refeeds_a_stale_coordinator_and_republishes_on_reconnect() {
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("mesh/transport.key");
        let id_s = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let sk_c = random_secret();
        let id_c = *sk_c.public().as_bytes();
        let root = MeshRoot::generate();
        let members = [(id_s, "dev-s"), (id_c, "coordinator")];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let snap2 = snapshot_bytes(&root, 2, &members, &[]);
        // The supervisor boots on epoch 2; the coordinator is STALE at 1.
        let paths = write_paths(dir.path(), &root, &snap2);

        let coord_set = Arc::new(RwLock::new(set_from(&snap2, &root.root_public_sec1())));
        let coord_transport = Arc::new(
            IrohTransport::bind_local(
                sk_c,
                vec![crate::COORD_ALPN.to_vec()],
                AdmissionHook::new(coord_set),
            )
            .await
            .unwrap(),
        );
        let state = Arc::new(StdMutex::new(StubState {
            snapshot: snap1,
            epoch: 1,
            listing: vec![coord::NodeAddr {
                endpoint_id: vec![0xee; 32],
                services: vec![crate::PRESENCE_SERVICE.into()],
                relay_url: None,
                published_at_unix: 1,
            }],
            ..Default::default()
        }));
        let (_notify_tx, notify_rx) = tokio::sync::watch::channel(0u64);
        spawn_stub_coord(
            coord_transport.clone(),
            root.root_public_sec1(),
            state.clone(),
            notify_rx,
        );

        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        cfg.poll_interval = Duration::from_millis(100);
        cfg.coordinators = vec![CoordinatorPeer {
            id: id_c,
            relay_url: None,
            hints: coord_transport.bound_sockets(),
        }];
        let (mut tap, sup) = start_tapped(cfg).await;
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        // The first poll: claim 2 > stub 1 → send-me-yours → the client
        // re-feeds the coordinator (every member is a re-feeder) — and its
        // self-published NodeAddr landed on connect, presence only.
        tokio::time::timeout(PATIENCE, async {
            loop {
                {
                    let st = state.lock().unwrap();
                    if st.received_publishes.contains(&snap2) && !st.received_dir_entries.is_empty()
                    {
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("reconciliation publish + self-publish");
        {
            let st = state.lock().unwrap();
            let entry = &st.received_dir_entries[0];
            assert_eq!(entry.endpoint_id, id_s.to_vec(), "about-self");
            assert_eq!(
                entry.services,
                vec![crate::PRESENCE_SERVICE.to_string()],
                "presence ONLY — no other service string is published this phase"
            );
            assert!(entry.published_at_unix > 0, "publisher-stamped");
        }

        // The directory listing flowed into the derived-dialing input.
        await_tap(
            &mut tap,
            "directory listing",
            |e| matches!(e, TapEvent::Directory { ids } if ids.contains(&[0xee; 32])),
        )
        .await;

        token.cancel();
        run.await.unwrap();
    }

    #[tokio::test]
    async fn derived_dial_targets_respect_presence_self_override_and_membership() {
        // Deterministic, driven through the core's step methods.
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("mesh/transport.key");
        let id_self = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let (id_m, id_n, id_s, id_x) = ([1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]);
        let root = MeshRoot::generate();
        // Membership: self, M (presence), N (no presence), S (static too).
        // X advertises presence but is NOT a member.
        let members = [
            (id_self, "dev-self"),
            (id_m, "dev-m"),
            (id_n, "dev-n"),
            (id_s, "dev-s"),
        ];
        let snap1 = snapshot_bytes(&root, 1, &members, &[]);
        let paths = write_paths(dir.path(), &root, &snap1);
        let static_hint: SocketAddr = "127.0.0.1:52400".parse().unwrap();
        let cfg = config(
            &paths,
            inert_keepalive(),
            vec![StaticPeer {
                id: id_s,
                relay_url: Some("https://static.example".into()),
                hints: vec![static_hint],
            }],
        );
        let (_tap, mut sup) = start_tapped(cfg).await;

        let entry = |id: [u8; 32], services: Vec<&str>, relay: Option<&str>| coord::NodeAddr {
            endpoint_id: id.to_vec(),
            services: services.into_iter().map(String::from).collect(),
            relay_url: relay.map(String::from),
            published_at_unix: 1,
        };
        sup.core.on_event(Event::DirectoryListing {
            entries: vec![
                entry(id_self, vec!["presence"], None),
                entry(id_m, vec!["presence"], Some("https://dir.example")),
                entry(id_n, vec!["future-service"], None),
                entry(id_s, vec!["presence"], Some("https://dir-s.example")),
                entry(id_x, vec!["presence"], None),
            ],
        });

        let targets = sup.core.dial_targets();
        let find = |id: MeshId| targets.iter().find(|t| t.id == id);
        // The static entry wins for S: operator hints + relay, exactly once.
        let s = find(id_s).expect("static target present");
        assert_eq!(s.relay_url.as_deref(), Some("https://static.example"));
        assert_eq!(s.hints, vec![static_hint]);
        assert_eq!(targets.iter().filter(|t| t.id == id_s).count(), 1);
        // M derives with the directory relay; never self; no presence = no
        // target.
        let m = find(id_m).expect("derived member target");
        assert_eq!(m.relay_url.as_deref(), Some("https://dir.example"));
        assert!(m.hints.is_empty(), "the directory carries NO addresses");
        assert!(find(id_self).is_none(), "never self-dial");
        assert!(find(id_n).is_none(), "no presence advertised = no dial");
        // X is a candidate at the target layer but MEMBERSHIP gates the
        // dial: after a reconcile pass, no dial state exists for X (and one
        // does for M).
        sup.core.reconcile_redials();
        assert!(
            !sup.core.redial.contains_key(&id_x),
            "a non-member is never dialed, presence or not"
        );
        assert!(sup.core.redial.contains_key(&id_m));
    }

    /// The one-gate arbitration table: exact sequences, exact outcomes,
    /// exact source attribution — asserted on the MeshEvent feed exactly as
    /// the daemon's audit pump consumes it (the proptest sibling below
    /// covers breadth).
    #[tokio::test]
    async fn one_gate_arbitrates_both_sources_and_feeds_the_audit_events() {
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("mesh/transport.key");
        let id_a = load_or_create_transport_key(&key_path)
            .unwrap()
            .endpoint_id();
        let root = MeshRoot::generate();
        let members = [(id_a, "dev-a")];
        let snap = |e: u64, revoke: bool| {
            let revoked: &[&str] = if revoke { &["dev-a"] } else { &[] };
            snapshot_bytes(&root, e, &members, revoked)
        };
        let paths = write_paths(dir.path(), &root, &snap(1, false));
        let mut cfg = config(&paths, inert_keepalive(), vec![]);
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        cfg.events = Some(ev_tx);
        let (mut tap, mut sup) = start_tapped(cfg).await;
        // start() installed epoch 1 from the file — the feed carries it
        // (the tap does not; it attaches after start).
        assert!(matches!(
            ev_rx.try_recv(),
            Ok(MeshEvent::SnapshotInstalled {
                epoch: 1,
                members: 1,
                source: "file",
                ..
            })
        ));

        // Coordinator delivers 3: installs. File rewrites to 2: refused
        // (rollback), set kept. Coordinator replays 3: refused. File jumps
        // to 5: installs — the gate is source-blind, the epoch decides.
        // Then the coordinator delivers 6 REVOKING dev-a (peer_removed,
        // once) and 7 with dev-a still revoked (NO second peer_removed —
        // once per peer per epoch means once per DEPARTURE, not per epoch
        // it stays gone).
        sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: snap(3, false),
        });
        sup.core.on_tick(Some(snap(2, false)));
        sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: snap(3, false),
        });
        sup.core.on_tick(Some(snap(5, false)));
        sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: snap(6, true),
        });
        sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: snap(7, true),
        });

        let mut installs = Vec::new();
        while let Ok(ev) = tap.try_recv() {
            if let TapEvent::SnapshotInstalled { epoch, source } = ev {
                installs.push((epoch, source));
            }
        }
        assert_eq!(
            installs,
            vec![
                (3, "coordinator"),
                (5, "file"),
                (6, "coordinator"),
                (7, "coordinator")
            ]
        );

        // The audit feed, in order: installs, rejections (reasons the pump
        // records verbatim), and EXACTLY ONE removal for dev-a.
        let mut feed = Vec::new();
        while let Ok(ev) = ev_rx.try_recv() {
            feed.push(ev);
        }
        let authority = root.root_public_sec1();
        assert_eq!(
            feed,
            vec![
                MeshEvent::SnapshotInstalled {
                    epoch: 3,
                    members: 1,
                    authority_key_sec1: authority.clone(),
                    source: "coordinator",
                },
                MeshEvent::SnapshotRejected {
                    reason: "rollback_refused: current=3 candidate=2".into(),
                    source: "file",
                },
                MeshEvent::SnapshotRejected {
                    reason: "rollback_refused: current=3 candidate=3".into(),
                    source: "coordinator",
                },
                MeshEvent::SnapshotInstalled {
                    epoch: 5,
                    members: 1,
                    authority_key_sec1: authority.clone(),
                    source: "file",
                },
                MeshEvent::SnapshotInstalled {
                    epoch: 6,
                    members: 0,
                    authority_key_sec1: authority.clone(),
                    source: "coordinator",
                },
                MeshEvent::PeerRemoved {
                    peer: id_a,
                    epoch: 6,
                },
                MeshEvent::SnapshotInstalled {
                    epoch: 7,
                    members: 0,
                    authority_key_sec1: authority,
                    source: "coordinator",
                },
            ],
            "exact feed incl. ONCE-per-departure peer_removed"
        );
        assert_eq!(
            sup.core
                .installed
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .epoch,
            7,
            "the retained snapshot tracks the gate"
        );

        // A garbage candidate feeds a decode rejection.
        sup.core.on_event(Event::CoordinatorSnapshot {
            bytes: b"garbage".to_vec(),
        });
        assert!(matches!(
            ev_rx.try_recv(),
            Ok(MeshEvent::SnapshotRejected {
                source: "coordinator",
                ref reason,
            }) if reason.starts_with("decode: ")
        ));
    }

    mod source_arbitration_proptest {
        use super::*;
        use proptest::prelude::*;
        use std::collections::HashMap as StdHashMap;
        use std::sync::OnceLock;

        /// Root pub + pre-signed snapshots per epoch + a shared transport
        /// (bound once on a leaked runtime — the core's step methods are
        /// sync; only the bind needs tokio).
        struct Corpus {
            root_pub: Vec<u8>,
            snaps: StdHashMap<u64, Vec<u8>>,
            transport: Arc<IrohTransport>,
            local_id: MeshId,
        }

        fn corpus() -> &'static Corpus {
            static C: OnceLock<Corpus> = OnceLock::new();
            C.get_or_init(|| {
                let rt = tokio::runtime::Runtime::new().unwrap();
                let root = MeshRoot::generate();
                let id = [1u8; 32];
                let members = [(id, "dev-a")];
                let snaps = (1..10u64)
                    .map(|e| (e, snapshot_bytes(&root, e, &members, &[])))
                    .collect();
                let secret = random_secret();
                let local_id = *secret.public().as_bytes();
                let transport = rt.block_on(async {
                    Arc::new(
                        IrohTransport::bind_local(
                            secret,
                            vec![PRESENCE_ALPN.to_vec()],
                            AdmissionHook::new(Arc::new(RwLock::new(AuthorizedSet::default()))),
                        )
                        .await
                        .unwrap(),
                    )
                });
                // Keep the endpoint's background tasks alive for the whole
                // test process.
                std::mem::forget(rt);
                Corpus {
                    root_pub: root.root_public_sec1(),
                    snaps,
                    transport,
                    local_id,
                }
            })
        }

        fn bare_core(c: &Corpus) -> SupervisorCore {
            let (tx, rx) = mpsc::channel(4);
            drop(rx); // leaf sends are `let _` — nothing under test sends
            SupervisorCore {
                transport: c.transport.clone(),
                authorized: Arc::new(RwLock::new(AuthorizedSet::default())),
                root_pub: c.root_pub.clone(),
                policy: VerifierPolicy::AllowDevSoftware,
                keepalive: KeepaliveConfig::default(),
                static_peers: vec![],
                local_id: c.local_id,
                directory: HashMap::new(),
                installed: Arc::new(RwLock::new(InstalledSnapshot::default())),
                registry: HashMap::new(),
                last_presence: HashMap::new(),
                redial: HashMap::new(),
                events: None,
                last_snapshot_bytes: None,
                next_conn_id: 1,
                tx,
                tasks: JoinSet::new(),
                tap: None,
            }
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(1024))]
            #[test]
            fn any_interleaving_resolves_to_the_highest_valid_epoch(
                seq in proptest::collection::vec(
                    (any::<bool>(), 1u64..10, any::<bool>()),
                    1..16
                )
            ) {
                let c = corpus();
                let mut core = bare_core(c);
                let mut model_epoch = 0u64;
                let mut last_file: Option<Vec<u8>> = None;
                for (i, (via_coordinator, epoch, garbage)) in seq.into_iter().enumerate() {
                    let bytes = if garbage {
                        // Unique per step so the file channel's
                        // unchanged-bytes dedup never hides it.
                        format!("garbage-{i}").into_bytes()
                    } else {
                        c.snaps[&epoch].clone()
                    };
                    if via_coordinator {
                        core.on_event(Event::CoordinatorSnapshot { bytes: bytes.clone() });
                        if !garbage && epoch > model_epoch {
                            model_epoch = epoch;
                        }
                    } else {
                        // The file channel: identical consecutive bytes are
                        // skipped (the unchanged-file dedup), otherwise the
                        // gate sees them.
                        let seen = last_file.as_deref() == Some(bytes.as_slice());
                        core.on_tick(Some(bytes.clone()));
                        last_file = Some(bytes);
                        if !seen && !garbage && epoch > model_epoch {
                            model_epoch = epoch;
                        }
                    }
                    let set_epoch = core
                        .authorized
                        .read()
                        .unwrap_or_else(PoisonError::into_inner)
                        .epoch();
                    prop_assert_eq!(set_epoch, model_epoch);
                    prop_assert_eq!(
                        core.installed
                            .read()
                            .unwrap_or_else(PoisonError::into_inner)
                            .epoch,
                        model_epoch
                    );
                }
            }
        }
    }
}
