// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The coordinator half: serving `proxenos/coord/1` (byzantion/2.1; the
//! shared implementation since byzantion/5.4, ADR 0020).
//!
//! Agora joins the mesh as an ORDINARY MEMBER — its own deployment-injected
//! transport key and phone-signed cert, admission-gated symmetrically like
//! every endpoint (the mandatory `AdmissionHook` over the ONE shared set).
//! It serves: membership fetch with bidirectional epoch reconciliation,
//! any-member publish, push-notify on install, and the advisory NodeAddr
//! directory. Every ingest routes through the ONE install gate
//! ([`AgoraState::install`], via the `CoordInstallSink` seam); every trust
//! decision belongs to consumers (H9 — they re-verify under their own
//! pinned root and policy).
//!
//! Since byzantion/5.4 this file is only the standalone persona's accept
//! loop: per-connection serving lives in
//! [`proxenos_mesh::coord_server::serve_conn`] — the SAME implementation
//! the daemon supervisor composes when `serve_coordinator` is set. Each
//! serve task owns its connection's epoch-watch arm (membership recheck →
//! `Notify` a survivor, `(CLOSE_REVOKED, b"revoked")` a departed peer, with
//! the subscribe-then-recheck at entry closing the admit-vs-register race
//! the byzantion/2.1 central tick sweep existed for).
//!
//! **Freshness contract (normative for this half):** the boot file is a
//! SIGHUP-only intake — steady-state freshness is THIS protocol's job.
//! Members poll fetch at their own cadence, push-notify shortcuts the poll
//! (never replaces it), and a coordinator behind a client's claimed epoch
//! answers `send-me-yours` so any member re-feeds it (the ZDR stale-restart
//! recovery). The recorded freshness bound (~one poll interval) rides these
//! channels, never file polling.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use proxenos_ipc::{
    Arrival, ConnSide, ExemptTransport, KeylessAnswer, MembershipView, MeshId,
    RegistrationExemption, SourceCap,
};
use proxenos_mesh::coord_server::{
    self, CarrierPolicy, CoordInstallSink, CoordSlotResolver, ExchangeRoom, ResolvedSlot,
};
use proxenos_mesh::{CLOSE_SHUTDOWN, MeshStartError, TransportKey};
use proxenos_mesh_cert::{AuthorizedSet, root_pub_hash};
use proxenos_types::hex;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::door::{ENDPOINT_CLOSE_BOUND, close_within};
use crate::sessions::Session;
use crate::slots::SlotRegistry;
use crate::store::AgoraState;

/// The single-mesh coordinator endpoint's admission: membership of the one
/// installed set, as a seat's, and the keyless rule's named exemption
/// (coordinator-roles part 1). The rule is the seat's; agora's coordinator
/// keeps its existing membership condition and adds no keyless restriction.
#[derive(Debug)]
pub struct SingleMeshAdmission(pub Arc<RwLock<AuthorizedSet>>);

impl MembershipView for SingleMeshAdmission {
    /// The set's own answer ([`MembershipView`] over the lock), not a second
    /// copy of it: a cert that lapsed since the install is refused here as on
    /// a seat (`future/0120`).
    fn admits(&self, id: &MeshId) -> bool {
        self.0.admits(id)
    }

    fn is_member(&self, id: &MeshId) -> bool {
        self.0.is_member(id)
    }

    /// One mesh: there is nothing to share out between meshes.
    fn relayed_meshes(&self, _: &MeshId) -> Vec<[u8; 32]> {
        Vec::new()
    }

    fn has_room(&self, _: Option<&MeshId>) -> bool {
        true
    }

    fn keyless_answer(&self, _: &MeshId, _: &[u8], _: ConnSide, _: &MeshId) -> KeylessAnswer {
        KeylessAnswer::Exempt
    }
}

/// Bind the single-mesh coordinator endpoint over `shared` with
/// [`SingleMeshAdmission`]: the run loop's bind, and the tests', so both carry
/// the same exemption. `loopback_only` and an empty `relay_urls` with no LAN
/// discovery give the hermetic test posture.
pub async fn bind_single_mesh(
    key: &TransportKey,
    relay_urls: &[String],
    shared: Arc<RwLock<AuthorizedSet>>,
    loopback_only: bool,
    lan_discovery: bool,
) -> Result<ExemptTransport, MeshStartError> {
    // A coordinator holds no entitlement voucher: this half dials the relay as
    // an ordinary client, and in hosted mode the relay self-admits its OWN
    // colocated coordinator structurally (hardening H2), never by credential.
    // The view bind carries no relay auth.
    proxenos_mesh::endpoint::bind_endpoint_view(
        RegistrationExemption::SingleMeshCoordinator,
        key,
        relay_urls,
        Arc::new(SingleMeshAdmission(shared)),
        loopback_only,
        lan_discovery,
        SourceCap::off(),
    )
    .await
}

/// Serve the coordination protocol on an already-bound endpoint until
/// `shutdown` cancels, or until its endpoint closes. The caller binds the
/// endpoint (the run loop and the tests via [`bind_single_mesh`])
/// so this function is transport-posture-agnostic. One shared
/// [`coord_server::serve_conn`] task per accepted connection, under a child
/// token — shutdown closes every live connection `(0, b"shutdown")` through
/// the tasks themselves. On return the endpoint's close has started and has
/// had up to `ENDPOINT_CLOSE_BOUND` to reach the peers, as the door's.
pub async fn serve(
    state: Arc<AgoraState>,
    transport: ExemptTransport,
    shutdown: CancellationToken,
) {
    let mut tasks: JoinSet<()> = JoinSet::new();
    loop {
        // Reap finished per-conn tasks (non-blocking).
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
                    let sink: Arc<dyn CoordInstallSink> = state.clone();
                    tasks.spawn(coord_server::serve_conn(
                        state.coord_state(),
                        sink,
                        conn,
                        shutdown.child_token(),
                        CarrierPolicy::Agora,
                    ));
                }
                // accept() only errs when the endpoint closed.
                Err(_) => break,
            },
        }
    }

    // Shutdown: the child tokens close every live connection from inside
    // their serve tasks; drain briefly, then abort stragglers.
    let drained = tokio::time::timeout(Duration::from_secs(5), async {
        while tasks.join_next().await.is_some() {}
    })
    .await;
    if drained.is_err() {
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
    }
    // Closed, not left to drop: a dropped endpoint is aborted, and the
    // shutdown closes the tasks just queued can be lost with it (owed t9/109).
    close_within(ENDPOINT_CLOSE_BOUND, transport.transport().close()).await;
    tracing::debug!(target: "agora", "coord serving stopped");
}

/// The HOSTED (multi-slot) accept loop (byzantion/10.2) — mirrors [`serve`] but
/// resolves each connection's slot on its first fetch, via the slot registry
/// ([`coord_server::serve_conn_routed`]). Used only in `[relay.entitlement]`
/// mode; the single-mesh persona (seats, non-hosted agora) stays on [`serve`].
///
/// It serves a bounded number of sessions (`crate::sessions`). One that has to make
/// room is dropped wherever it stands: a publish that waits for its turn stays in
/// its slot's queue without it.
pub async fn serve_hosted(
    registry: Arc<SlotRegistry>,
    transport: ExemptTransport,
    shutdown: CancellationToken,
) {
    let mut tasks: JoinSet<()> = JoinSet::new();
    loop {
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
            res = transport.accept_with_arrival() => match res {
                Ok((conn, arrival)) => {
                    let peer = conn.peer_id();
                    let (remains, let_in) =
                        arrival.map(|Arrival { remains, let_in }| (remains, let_in)).unzip();
                    let still_there = move || remains.as_ref().is_some_and(|r| r.still_there());
                    let session = registry.sessions().enter(
                        peer,
                        registry.relayed_meshes(&peer),
                        let_in.flatten(),
                        Arc::new(still_there),
                    );
                    let ended = session.ended.clone();
                    let resolver = Arc::new(SessionResolver {
                        registry: registry.clone(),
                        session,
                    });
                    let serving = coord_server::serve_conn_routed(
                        resolver,
                        conn.clone(),
                        shutdown.child_token(),
                    );
                    tasks.spawn(async move {
                        tokio::select! {
                            biased;
                            () = ended.cancelled() => {
                                conn.close(CLOSE_SHUTDOWN, b"shutdown");
                                tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_closed");
                            }
                            () = serving => {}
                        }
                    });
                }
                Err(_) => break,
            },
        }
    }
    let drained = tokio::time::timeout(Duration::from_secs(5), async {
        while tasks.join_next().await.is_some() {}
    })
    .await;
    if drained.is_err() {
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
    }
    // As in [`serve`].
    close_within(ENDPOINT_CLOSE_BOUND, transport.transport().close()).await;
    tracing::debug!(target: "agora", "coord serving stopped (hosted)");
}

/// Bridges the [`SlotRegistry`] to the shared coord router for one session: resolve a fetch
/// authority claim to its slot (NEVER creating one — creation is the
/// voucher-verified relay path's), exposing the slot's serving state, its
/// install sink, and the session admission predicate.
struct SessionResolver {
    registry: Arc<SlotRegistry>,
    /// Its place in the count, for as long as it is served.
    session: Session,
}

impl CoordSlotResolver for SessionResolver {
    fn resolve(&self, authority_claim: &[u8]) -> Option<ResolvedSlot> {
        let slot = self.registry.resolve_by_authority(authority_claim)?;
        let warming_secs = self.registry.warming_secs();
        let slack_secs = self.registry.sweep_slack_secs();
        let (admits_slot, large_slot) = (slot.clone(), slot.clone());
        Some(ResolvedSlot {
            state: slot.coord_state(),
            sink: slot.clone(), // MeshSlot: CoordInstallSink
            // The SAME predicate `any_admits` and the sweep read — including
            // the entitlement horizon, which this closure used to omit
            // entirely. The clock is read per call, never captured, so the
            // Phase-2 recheck is a fresh evaluation rather than a replay of
            // the bind-time answer.
            admits: Arc::new(move |peer: &[u8; 32]| {
                admits_slot.admits_session(peer, crate::boot::now_unix(), warming_secs, slack_secs)
            }),
            room: ExchangeRoom {
                machine: self.session.large.clone(),
                mesh: slot.exchanges(),
                all: self.registry.exchanges(),
            },
            list_too_large: Arc::new(move || large_slot.list_too_large(crate::boot::now_unix())),
        })
    }

    fn bound(&self, authority_claim: &[u8]) {
        self.session.bound(root_pub_hash(authority_claim));
    }
}
