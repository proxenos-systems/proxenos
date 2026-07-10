// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The coordinator half: serving `proxenos/coord/1` (byzantion/2.1).
//!
//! Agora joins the mesh as an ORDINARY MEMBER — its own deployment-injected
//! transport key and phone-signed cert, admission-gated symmetrically like
//! every endpoint (the mandatory `AdmissionHook` over the ONE shared set).
//! It serves: membership fetch with bidirectional epoch reconciliation,
//! any-member publish, push-notify on install, and the advisory NodeAddr
//! directory. Every ingest routes through the ONE install gate
//! ([`AgoraState::install`]); every trust decision belongs to consumers
//! (H9 — they re-verify under their own pinned root and policy).
//!
//! **Freshness contract (normative for this half):** the boot file is a
//! SIGHUP-only intake — steady-state freshness is THIS protocol's job.
//! Members poll fetch at their own cadence, push-notify shortcuts the poll
//! (never replaces it), and a coordinator behind a client's claimed epoch
//! answers `send-me-yours` so any member re-feeds it (the ZDR stale-restart
//! recovery). The recorded freshness bound (~one poll interval) rides these
//! channels, never file polling.
//!
//! Revoked-live teardown parity: live coord connections are swept on every
//! epoch advance AND on a periodic tick (the admit-vs-register race — the
//! same every-tick discipline as the relay gate and the daemon supervisor),
//! closed `(CLOSE_REVOKED, "revoked")`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use proxenos_ipc::{IrohTransport, MeshConn, MeshId, MeshTransport};
use proxenos_mesh::CLOSE_REVOKED;
use proxenos_mesh::coord::{
    CoordRequest, CoordResponse, DirectoryAck, DirectoryListing, DirectoryRefused, FetchNewer,
    FetchNotNewer, FetchRefused, FetchSendMeYours, Notify, PublishInstalled, PublishRefused,
    coord_request, coord_response, read_frame, write_frame,
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::store::{AgoraState, FetchOutcome, IngestSource, InstallOutcome};

/// Live coord connections (for push-notify and the revocation sweep).
type ConnMap = Arc<Mutex<HashMap<u64, (MeshId, Arc<dyn MeshConn>)>>>;

/// Serve the coordination protocol on an already-bound endpoint until
/// `shutdown` cancels. The caller binds the endpoint (the run loop via
/// `proxenos_mesh::endpoint::bind_endpoint`; tests via `bind_endpoint_local`)
/// so this function is transport-posture-agnostic.
pub async fn serve(
    state: Arc<AgoraState>,
    transport: Arc<IrohTransport>,
    sweep_interval: Duration,
    shutdown: CancellationToken,
) {
    let conns: ConnMap = Arc::new(Mutex::new(HashMap::new()));
    let mut next_id: u64 = 0;
    let mut tasks: JoinSet<()> = JoinSet::new();
    let mut epoch_rx = state.subscribe();
    // Mark the boot-install epoch as seen: push-notify announces CHANGES to
    // live connections, not history.
    let _ = *epoch_rx.borrow_and_update();
    let mut tick = tokio::time::interval(sweep_interval);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        // Reap finished per-conn/notify tasks (non-blocking).
        while let Some(res) = tasks.try_join_next() {
            if let Err(e) = res
                && e.is_panic()
            {
                tracing::warn!(target: "agora", error = %e, "coord task panicked");
            }
        }
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            res = transport.accept() => match res {
                Ok(conn) => {
                    let conn: Arc<dyn MeshConn> = Arc::from(conn);
                    let peer = conn.peer_id();
                    let id = next_id;
                    next_id += 1;
                    conns
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(id, (peer, conn.clone()));
                    tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_opened");
                    tasks.spawn(handle_conn(state.clone(), conns.clone(), id, peer, conn));
                }
                // accept() only errs when the endpoint closed.
                Err(_) => break,
            },
            res = epoch_rx.changed() => {
                if res.is_err() {
                    break; // state dropped — shutting down
                }
                let epoch = *epoch_rx.borrow_and_update();
                // Lockstep teardown FIRST (a revoked member must not get a
                // notify), then push to the survivors.
                sweep(&state, &conns);
                let live: Vec<(MeshId, Arc<dyn MeshConn>)> = conns
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .values()
                    .cloned()
                    .collect();
                let peers = live.len();
                for (_, conn) in live {
                    let authority = state.authority().to_vec();
                    tasks.spawn(async move {
                        if let Ok(mut stream) = conn.open_stream().await {
                            let _ = write_frame(
                                &mut stream,
                                &Notify {
                                    authority_key_sec1: authority,
                                    epoch,
                                },
                            )
                            .await;
                        }
                    });
                }
                tracing::info!(target: "agora", epoch, peers, "notify_pushed");
            },
            _ = tick.tick() => sweep(&state, &conns),
        }
    }

    // Shutdown: close every live coord connection and drain tasks briefly.
    for (_, (_, conn)) in conns.lock().unwrap_or_else(PoisonError::into_inner).drain() {
        conn.close(0, b"shutdown");
    }
    let drained = tokio::time::timeout(Duration::from_secs(5), async {
        while tasks.join_next().await.is_some() {}
    })
    .await;
    if drained.is_err() {
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
    }
    tracing::debug!(target: "agora", "coord serving stopped");
}

/// Close every live coord connection whose peer left the set. Runs on every
/// epoch advance AND every tick (never only on change — the
/// admit-vs-register race; removal from the map happens when the handler
/// observes the close, so this stays idempotent).
fn sweep(state: &AgoraState, conns: &ConnMap) {
    let kill: Vec<(MeshId, Arc<dyn MeshConn>)> = conns
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .values()
        .filter(|(peer, _)| !state.is_member(peer))
        .cloned()
        .collect();
    for (peer, conn) in kill {
        tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_revoked");
        conn.close(CLOSE_REVOKED, b"revoked");
    }
}

/// One connection: streams are request/response pairs; a protocol violation
/// (unreadable frame, absent body) drops the connection.
async fn handle_conn(
    state: Arc<AgoraState>,
    conns: ConnMap,
    id: u64,
    peer: MeshId,
    conn: Arc<dyn MeshConn>,
) {
    loop {
        let mut stream = match conn.accept_stream().await {
            Ok(s) => s,
            Err(_) => break, // connection closed
        };
        let request: CoordRequest = match read_frame(&mut stream).await {
            Ok(r) => r,
            Err(e) => {
                tracing::debug!(target: "agora", peer = %hex(&peer), error = %e, "coord frame error");
                break;
            }
        };
        let Some(response) = handle_request(&state, peer, request) else {
            tracing::debug!(target: "agora", peer = %hex(&peer), "coord request without body");
            break;
        };
        if write_frame(&mut stream, &response).await.is_err() {
            break;
        }
    }
    conns
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&id);
    tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_closed");
}

/// Dispatch one request against the store. Pure with respect to the
/// connection — `peer` is the AUTHENTICATED identity (admission proved
/// membership; about-self checks bind to it).
fn handle_request(
    state: &AgoraState,
    peer: MeshId,
    request: CoordRequest,
) -> Option<CoordResponse> {
    let body = match request.body? {
        coord_request::Body::Fetch(f) => {
            match state.fetch(&f.authority_key_sec1, f.installed_epoch) {
                FetchOutcome::Newer { snapshot } => {
                    coord_response::Body::Newer(FetchNewer { snapshot })
                }
                FetchOutcome::NotNewer => coord_response::Body::NotNewer(FetchNotNewer {}),
                FetchOutcome::SendMeYours => coord_response::Body::SendMeYours(FetchSendMeYours {}),
                FetchOutcome::Refused { reason } => {
                    coord_response::Body::FetchRefused(FetchRefused { reason })
                }
            }
        }
        coord_request::Body::Publish(p) => {
            match state.install(&p.snapshot, IngestSource::Publish) {
                InstallOutcome::Installed { epoch, .. }
                | InstallOutcome::AlreadyCurrent { epoch } => {
                    coord_response::Body::Installed(PublishInstalled { epoch })
                }
                InstallOutcome::RollbackRefused { current, candidate } => {
                    coord_response::Body::PublishRefused(PublishRefused {
                        reason: format!(
                            "rollback_refused: current={current} candidate={candidate}"
                        ),
                    })
                }
                InstallOutcome::Invalid { reason } => {
                    coord_response::Body::PublishRefused(PublishRefused { reason })
                }
            }
        }
        coord_request::Body::DirPublish(d) => match d.entry {
            None => coord_response::Body::DirRefused(DirectoryRefused {
                reason: "missing entry".to_string(),
            }),
            Some(entry) => match state.directory_publish(peer, entry) {
                Ok(()) => coord_response::Body::DirAck(DirectoryAck {}),
                Err(reason) => coord_response::Body::DirRefused(DirectoryRefused { reason }),
            },
        },
        coord_request::Body::DirQuery(_) => coord_response::Body::Listing(DirectoryListing {
            entries: state.directory_list(),
        }),
    };
    Some(CoordResponse { body: Some(body) })
}

fn hex(bytes: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}
