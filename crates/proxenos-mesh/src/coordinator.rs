// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon-side coordinator client (byzantion/2.1): one task per
//! coordinator — static `[[mesh.coordinators]]` entries (spawned at `run()`
//! start; bootstrap + manual override) and, since byzantion/5.4,
//! directory-derived targets (membership ∩ directory-`coord`, reconciled on
//! the tick) — dialing `proxenos/coord/1` CLIENT-side on the daemon's own
//! endpoint. The daemon endpoint also SERVES that ALPN when
//! `serve_coordinator` is set (byzantion/5.4, ADR 0020 — the shared
//! `coord_server` implementation; the phase-2 inbound tripwire is retired).
//!
//! Per session: NodeAddr self-publish (`presence` only), then fetch at the
//! poll cadence + on every server-initiated [`Notify`] — push shortcuts the
//! poll, NEVER replaces it — with the directory query riding each poll for
//! derived dialing. Fetched snapshots go to the supervisor loop as
//! [`Event::CoordinatorSnapshot`]: the ONE install gate arbitrates (highest
//! valid epoch wins; the client never installs anything itself, and the
//! artifact is re-verified there against the daemon's OWN pinned root and
//! policy — H9). A `send-me-yours` answer re-feeds the coordinator from the
//! retained installed snapshot (every member is a re-feeder; the ZDR
//! stale-coordinator recovery).
//!
//! These connections are deliberately NOT supervised presence connections:
//! no keepalive, no presence machine, no registry entry — coordinator
//! liveness is fetch success, and a lost connection redials with the
//! standard backoff. Steady-state fleet operation does not depend on the
//! coordinator at all (members keep installed sets and keep meshing).

use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use proxenos_ipc::{IrohTransport, MeshConn, MeshId, MeshTransport};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::COORD_ALPN;
use crate::coord::{
    CoordRequest, CoordResponse, DirectoryPublish, DirectoryQuery, FetchRequest, NodeAddr, Notify,
    PublishRequest, coord_request, coord_response, read_frame, write_frame,
};
use crate::relays::RelayCeiling;
use crate::supervisor::{CoordinatorPeer, Event, InstalledSnapshot, backoff_delay, hex, now_unix};

/// The long-running client for one configured coordinator. Dial → session →
/// (on loss) backoff → redial, until shutdown.
///
/// The configured `relay_url` passes the ceiling chokepoint per attempt
/// (byzantion/5.3 — a discovered third dial site beyond the PRD's two
/// composition sites, covered for the same reason: post-install, seat
/// traffic to the coordinator must not transit a de-authorized relay).
/// Strip-not-refuse, and inert during the epoch-0 bootstrap window — the
/// window in which a fresh seat reaches its coordinator OVER a relay stays
/// open.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn client(
    transport: Arc<IrohTransport>,
    target: CoordinatorPeer,
    authority: Vec<u8>,
    self_addr: NodeAddr,
    installed: Arc<RwLock<InstalledSnapshot>>,
    ceiling: Arc<RwLock<RelayCeiling>>,
    poll: Duration,
    tx: mpsc::Sender<Event>,
    shutdown: CancellationToken,
) {
    let mut attempt: u32 = 0;
    // The relay_hint_stripped dedup — once per epoch (this task's local
    // slice of the supervisor's once-per-(peer, epoch) contract).
    let mut stripped_at_epoch: Option<u64> = None;
    loop {
        if shutdown.is_cancelled() {
            return;
        }
        let delay = backoff_delay(attempt);
        if !delay.is_zero() {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => return,
                _ = tokio::time::sleep(delay) => {}
            }
        }
        let relay_hint: Option<&str> = match &target.relay_url {
            Some(url) => {
                let (permitted, epoch) = {
                    let c = ceiling.read().unwrap_or_else(PoisonError::into_inner);
                    (c.permits(url), c.epoch)
                };
                if permitted {
                    Some(url)
                } else {
                    if stripped_at_epoch != Some(epoch) {
                        stripped_at_epoch = Some(epoch);
                        tracing::warn!(target: "mesh", peer = %hex(&target.id), url = %url, "relay_hint_stripped");
                    }
                    None
                }
            }
            None => None,
        };
        let dial = async {
            match relay_hint {
                Some(url) => {
                    transport
                        .dial_with_relay(target.id, url, &target.hints, COORD_ALPN)
                        .await
                }
                None => transport.dial(target.id, &target.hints, COORD_ALPN).await,
            }
        };
        let conn = tokio::select! {
            biased;
            _ = shutdown.cancelled() => return,
            res = dial => match res {
                Ok(c) => Arc::<dyn MeshConn>::from(c),
                Err(e) => {
                    tracing::debug!(target: "mesh", coordinator = %hex(&target.id), error = %e, "coordinator dial failed");
                    attempt = attempt.saturating_add(1).min(16);
                    continue;
                }
            }
        };
        tracing::info!(target: "mesh", coordinator = %hex(&target.id), "coordinator_connected");
        // The byzantion/6.1 session edges: advisory connectedness for the
        // status report (coordinator connections have no registry entry, so
        // this is their one signal into the loop). Best-effort — a stopped
        // loop has no report to serve.
        let _ = tx
            .send(Event::CoordinatorSession {
                id: target.id,
                connected: true,
            })
            .await;
        session(
            &conn, target.id, &authority, &self_addr, &installed, &ceiling, poll, &tx, &shutdown,
        )
        .await;
        let _ = tx
            .send(Event::CoordinatorSession {
                id: target.id,
                connected: false,
            })
            .await;
        if shutdown.is_cancelled() {
            conn.close(crate::CLOSE_SHUTDOWN, b"shutdown");
            return;
        }
        tracing::info!(target: "mesh", coordinator = %hex(&target.id), "coordinator_disconnected");
        // Reconnect after loss with backoff (never a tight loop).
        attempt = 1;
    }
}

/// One connected session: poll + notify until the connection dies or shutdown
/// cancels, self-publishing once the first fetch has bound the session.
#[allow(clippy::too_many_arguments)]
async fn session(
    conn: &Arc<dyn MeshConn>,
    coordinator: MeshId,
    authority: &[u8],
    self_addr: &NodeAddr,
    installed: &Arc<RwLock<InstalledSnapshot>>,
    ceiling: &Arc<RwLock<RelayCeiling>>,
    poll: Duration,
    tx: &mpsc::Sender<Event>,
    shutdown: &CancellationToken,
) {
    // The self-publish follows the FIRST successful fetch, never precedes it:
    // the hosted router (byzantion/10.2) refuses every directory op until a
    // fetch binds the session's slot, and this publish is issued once per
    // session with no retry — so publishing first left every seat permanently
    // absent from a hosted coordinator's directory, which is where derived
    // dial targets come from. A directory nobody is in means no seat ever
    // redials another, so seat-to-seat presence cannot re-form after any
    // disruption. Single-mesh accepts the publish in either order.
    let mut published = false;

    // The first tick fires immediately (the startup fetch).
    let mut tick = tokio::time::interval(poll);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => return,
            _ = tick.tick() => {
                if poll_once(conn, coordinator, authority, installed, tx)
                    .await
                    .is_err()
                {
                    return;
                }
                if !published {
                    if publish_self(conn, self_addr, ceiling).await.is_err() {
                        return;
                    }
                    published = true;
                }
            }
            res = conn.accept_stream() => {
                // The one server-initiated stream: Notify. The client
                // answers by running the SAME fetch path it polls on.
                let Ok(mut stream) = res else { return };
                match read_frame::<_, Notify>(&mut stream).await {
                    Ok(n) => {
                        tracing::debug!(target: "mesh", epoch = n.epoch, "coordinator_notify");
                        if poll_once(conn, coordinator, authority, installed, tx)
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                    // A malformed server-initiated stream: drop the
                    // connection (protocol error), redial fresh.
                    Err(_) => return,
                }
            }
        }
    }
}

/// The NodeAddr self-publish — "presence" only; a refusal is advisory-layer
/// noise, never fatal to the membership channel. The published relay_url
/// derives LIVE from the ceiling (byzantion/5.3): the effective set's first
/// entry once installed (LAN-only publishes none), the bootstrap config relay
/// before. `Err(())` = the connection is unusable; the caller redials.
async fn publish_self(
    conn: &Arc<dyn MeshConn>,
    self_addr: &NodeAddr,
    ceiling: &Arc<RwLock<RelayCeiling>>,
) -> Result<(), ()> {
    let entry = NodeAddr {
        published_at_unix: now_unix(),
        relay_url: ceiling
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .self_relay_url(),
        ..self_addr.clone()
    };
    let resp = request(
        conn,
        CoordRequest {
            body: Some(coord_request::Body::DirPublish(DirectoryPublish {
                entry: Some(entry),
            })),
        },
    )
    .await?;
    if let Some(coord_response::Body::DirRefused(r)) = resp.body {
        tracing::debug!(target: "mesh", reason = %r.reason, "node_addr publish refused");
    }
    Ok(())
}

/// One poll pass: fetch (+ the reconciliation answer) and the directory
/// query. `Err(())` = the connection is unusable; the caller redials.
async fn poll_once(
    conn: &Arc<dyn MeshConn>,
    coordinator: MeshId,
    authority: &[u8],
    installed: &Arc<RwLock<InstalledSnapshot>>,
    tx: &mpsc::Sender<Event>,
) -> Result<(), ()> {
    let claimed_epoch = installed
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .epoch;
    let resp = request(
        conn,
        CoordRequest {
            body: Some(coord_request::Body::Fetch(FetchRequest {
                authority_key_sec1: authority.to_vec(),
                installed_epoch: claimed_epoch,
            })),
        },
    )
    .await?;
    match resp.body {
        Some(coord_response::Body::Newer(n)) => {
            // Into the ONE gate — verification and the epoch door happen
            // there, never here.
            if tx
                .send(Event::CoordinatorSnapshot { bytes: n.snapshot })
                .await
                .is_err()
            {
                return Err(());
            }
        }
        Some(coord_response::Body::SendMeYours(_)) => {
            // The coordinator is behind us — re-feed it (the artifact is
            // self-authenticating; the coordinator re-verifies on ingest).
            let bytes = installed
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .bytes
                .clone();
            if let Some(snapshot) = bytes {
                let resp = request(
                    conn,
                    CoordRequest {
                        body: Some(coord_request::Body::Publish(PublishRequest { snapshot })),
                    },
                )
                .await?;
                if let Some(coord_response::Body::PublishRefused(r)) = resp.body {
                    tracing::warn!(target: "mesh", reason = %r.reason, "reconciliation publish refused");
                }
            }
        }
        Some(coord_response::Body::NotNewer(_)) => {}
        Some(coord_response::Body::FetchRefused(r)) => {
            tracing::warn!(target: "mesh", reason = %r.reason, "coordinator fetch refused");
        }
        _ => return Err(()), // protocol error — drop the connection
    }

    // The directory ride-along (advisory; feeds derived dialing).
    let resp = request(
        conn,
        CoordRequest {
            body: Some(coord_request::Body::DirQuery(DirectoryQuery {})),
        },
    )
    .await?;
    if let Some(coord_response::Body::Listing(l)) = resp.body
        && tx
            .send(Event::DirectoryListing {
                source: coordinator,
                entries: l.entries,
            })
            .await
            .is_err()
    {
        return Err(());
    }
    Ok(())
}

/// One request/response round-trip on a fresh stream. `Err(())` = the
/// connection is unusable.
async fn request(conn: &Arc<dyn MeshConn>, req: CoordRequest) -> Result<CoordResponse, ()> {
    let mut stream = conn.open_stream().await.map_err(|_| ())?;
    write_frame(&mut stream, &req).await.map_err(|_| ())?;
    read_frame(&mut stream).await.map_err(|_| ())
}
