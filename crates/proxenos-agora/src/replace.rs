// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The hosted coordinator's endpoint is replaced from time to time. The
//! replacement bounds what an endpoint keeps for the arrivals it has seen
//! (owed release-readiness/t9/66).
//!
//! [`serve_hosted`] serves the hosted coordinator as
//! [`crate::coord::serve_hosted`] does. When [`due`] says so it ends that
//! serving, which closes the endpoint, waits until the box's relay has let go
//! of the old endpoint's connection, binds a new endpoint under the same key
//! and serves again. The slot registry, the relay server and its gate are not
//! touched, so slots, revocations and the members' relay connections stay as
//! they are; a member's coordinator connection ends with the close and its
//! next dial reaches the new endpoint.
//!
//! An endpoint that closes by itself is replaced the same way, whatever the
//! count says, and at most once in [`Policy::own_close_gap`].
//!
//! When it is due: after a count of arrivals, and at most once per gap. What
//! arrives is the relay connections that were open at the last replacement, the
//! relay connections the gate has admitted since, and the handshakes that ended
//! by themselves on the current endpoint. The first two come from the gate, the
//! third from the transport, each with the key it finished under, if it finished.
//! Under a proven key the first counts one and each further one a 64th; one that
//! did not finish, because it was refused or failed, counts one each time
//! ([`crate::arrivals::Count`]).
//!
//! The wait for the old endpoint to be out reads the gate of this box's own
//! relay, so it sees only that relay.
//!
//! For each endpoint the log says when it has not reached the box's own
//! relay ([`report_until_on_own_relay`]). That only writes lines: it ends no
//! serving and sets off no replacement.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use iroh::EndpointId;
use iroh_relay::server::clients::Clients;
use proxenos_ipc::{ExemptTransport, MeshTransport as _};
use proxenos_mesh::MeshStartError;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::access::MeshAccessControl;
use crate::arrivals::Arrivals;
use crate::door::{ENDPOINT_CLOSE_BOUND, close_within};
use crate::slots::SlotRegistry;

/// Replace the endpoint once this many arrivals are counted. A choice.
pub const REPLACE_AFTER_ARRIVALS: u64 = 450_000;
/// At most one replacement in this time. A choice.
pub const REPLACE_MIN_GAP: Duration = Duration::from_secs(120);
/// After an endpoint that closed by itself, no new one is bound sooner than
/// this after the last bind: one that closes at once would otherwise be bound
/// again and again. A choice; it is the longest pause between two failed binds.
pub const OWN_CLOSE_GAP: Duration = Duration::from_secs(30);
/// How long each of the two waits for the old endpoint to be out of the
/// relay lasts. A choice.
pub const OLD_ENDPOINT_OUT_BOUND: Duration = Duration::from_secs(5);
/// Once the relay was asked to drop the old endpoint's connections, how long
/// it must hold none before the old endpoint counts as out. A choice: long
/// enough for an endpoint that connects again at once.
const OLD_ENDPOINT_STAYS_OUT: Duration = Duration::from_secs(1);
/// How often the count is read.
const CHECK_EVERY: Duration = Duration::from_secs(1);
/// The pause after a new endpoint's first failed bind; it doubles with each
/// further failure, up to [`BIND_RETRY_PAUSE_MAX`].
pub const BIND_RETRY_PAUSE_FIRST: Duration = Duration::from_secs(1);
/// The longest pause between two tries of a failed bind.
pub const BIND_RETRY_PAUSE_MAX: Duration = Duration::from_secs(30);
/// How long after its bind the coordinator's endpoint may take to reach the
/// box's own relay before [`report_until_on_own_relay`] says so. A choice.
pub const ON_OWN_RELAY_WITHIN: Duration = Duration::from_secs(30);
/// How often that line is repeated while it stays true.
pub const ON_OWN_RELAY_REPEAT: Duration = Duration::from_secs(300);

/// The bounds of the check that an endpoint reaches the box's own relay
/// ([`report_until_on_own_relay`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnOwnRelay {
    /// How long an endpoint may take before the log says so.
    pub within: Duration,
    /// How often that line is repeated while it stays true.
    pub repeat: Duration,
}

/// When the endpoint is replaced, how long a replacement waits for the old
/// endpoint to be out, and the check that each endpoint reaches the box's
/// own relay. [`Policy::hosted`] is what agora runs with; the tests pass
/// smaller values.
#[derive(Debug, Clone, Copy)]
pub struct Policy {
    /// Replace once this many arrivals are counted.
    pub after_arrivals: u64,
    /// At most one replacement in this time.
    pub min_gap: Duration,
    /// The same for an endpoint that closed by itself, whatever the two above
    /// say.
    pub own_close_gap: Duration,
    /// How long each of the two waits for the old endpoint to be out lasts.
    pub old_endpoint_out: Duration,
    /// The check that each endpoint reaches the box's own relay. `None`
    /// when the coordinator is given no relay address: it is then on no
    /// relay, and nothing is checked or written.
    pub on_own_relay: Option<OnOwnRelay>,
}

impl Policy {
    /// The values a hosted relay runs with when its coordinator is given a
    /// relay address.
    pub const HOSTED: Self = Self {
        after_arrivals: REPLACE_AFTER_ARRIVALS,
        min_gap: REPLACE_MIN_GAP,
        own_close_gap: OWN_CLOSE_GAP,
        old_endpoint_out: OLD_ENDPOINT_OUT_BOUND,
        on_own_relay: Some(OnOwnRelay {
            within: ON_OWN_RELAY_WITHIN,
            repeat: ON_OWN_RELAY_REPEAT,
        }),
    };

    /// The values a hosted relay runs with, for a coordinator that
    /// `[coordinator] relay_urls` gives `relays_named` addresses: with none,
    /// [`Policy::HOSTED`] without the check.
    pub const fn hosted(relays_named: usize) -> Self {
        if relays_named == 0 {
            Self {
                on_own_relay: None,
                ..Self::HOSTED
            }
        } else {
            Self::HOSTED
        }
    }
}

/// Whether a replacement is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// The count is not reached.
    No,
    /// The count is reached, but the last replacement is less than the gap
    /// ago: the replacement waits for the gap's end.
    Waits,
    /// The count is reached and the gap has passed.
    Yes,
}

/// Whether a replacement is due at `arrivals` counted, `since_last` after the
/// last replacement (or after the start).
pub fn due(arrivals: u64, since_last: Duration, policy: &Policy) -> Due {
    if arrivals < policy.after_arrivals {
        Due::No
    } else if since_last < policy.min_gap {
        Due::Waits
    } else {
        Due::Yes
    }
}

/// The pause after a failed bind whose own pause was `pause`.
pub fn next_bind_retry_pause(pause: Duration) -> Duration {
    (pause * 2).min(BIND_RETRY_PAUSE_MAX)
}

/// Serve the hosted coordinator on `first` until `shutdown` cancels,
/// replacing its endpoint as the module docs say. `bind` binds a new
/// endpoint as the caller bound `first`; `clients` is the box's relay, asked
/// to drop the old endpoint's connections when they outlast the first wait.
///
/// It returns at the stop alone. An endpoint that closes by itself is
/// replaced too, with one error line.
pub async fn serve_hosted<B, F>(
    registry: Arc<SlotRegistry>,
    gate: Arc<MeshAccessControl>,
    clients: Clients,
    first: ExemptTransport,
    bind: B,
    policy: Policy,
    shutdown: CancellationToken,
) where
    B: Fn() -> F,
    F: Future<Output = Result<ExemptTransport, MeshStartError>>,
{
    let serve = |transport, stop| crate::coord::serve_hosted(registry.clone(), transport, stop);
    serve_and_replace(gate, clients, first, bind, serve, policy, shutdown).await;
}

/// [`serve_hosted`], with what serves one endpoint as an argument, so that a
/// test can pass one that panics.
async fn serve_and_replace<B, F, S, T>(
    gate: Arc<MeshAccessControl>,
    clients: Clients,
    first: ExemptTransport,
    bind: B,
    serve: S,
    policy: Policy,
    shutdown: CancellationToken,
) where
    B: Fn() -> F,
    F: Future<Output = Result<ExemptTransport, MeshStartError>>,
    S: Fn(ExemptTransport, CancellationToken) -> T,
    T: Future<Output = ()> + Send + 'static,
{
    let arrivals = gate.arrivals();
    let mut transport = first;
    // The coordinator's own admissions counted before the current endpoint's
    // bind was tried: a later one is this endpoint's, or that of an old one
    // that the relay still held then.
    let mut own_before_bind = 0u64;
    let mut bound_at = Instant::now();
    loop {
        let counted = transport.transport().clone();
        // Before anything accepts on this endpoint, so none is missed.
        let told = gate.clone();
        counted.tell_ended_handshakes(move |proven| {
            told.arrivals().count().handshake_ended(proven);
        });
        let serving = shutdown.child_token();
        // In a task of its own, so that a panic there is an end like any other.
        let mut served = AbortOnDropHandle::new(tokio::spawn(serve(transport, serving.clone())));
        // Polled beside the serving and dropped with it: each endpoint gets
        // a check of its own, which only writes lines.
        let on_relay = report_until_on_own_relay(
            gate.clone(),
            policy.on_own_relay,
            own_before_bind,
            serving.clone(),
        );
        tokio::pin!(on_relay);
        let mut on_relay_ended = false;
        let mut check = tokio::time::interval(CHECK_EVERY);
        check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut said_it_waits = false;
        let closed_by_itself = loop {
            tokio::select! {
                biased;
                _ = &mut served => break true,
                () = &mut on_relay, if !on_relay_ended => on_relay_ended = true,
                _ = check.tick() => {
                    let count = arrivals.count().arrivals();
                    match due(count, bound_at.elapsed(), &policy) {
                        Due::Yes => break false,
                        Due::Waits if !said_it_waits => {
                            said_it_waits = true;
                            // Counts only: no machine and no mesh.
                            tracing::warn!(
                                target: "agora",
                                count,
                                "the coordinator's endpoint is due for replacement before the gap has passed; it waits for the gap's end"
                            );
                        }
                        Due::Waits | Due::No => {}
                    }
                }
            }
        };
        let own = counted.local_id();
        serving.cancel();
        if !closed_by_itself {
            let _ = served.await;
        }
        // The serving has closed its endpoint, unless it panicked. A second close
        // returns at once.
        close_within(ENDPOINT_CLOSE_BOUND, counted.close()).await;
        // The serving ends at the stop too.
        if shutdown.is_cancelled() {
            return;
        }
        if closed_by_itself {
            tracing::error!(
                target: "agora",
                "the coordinator's endpoint closed by itself; binding a new one"
            );
            tokio::select! {
                biased;
                () = shutdown.cancelled() => return,
                () = tokio::time::sleep_until(bound_at + policy.own_close_gap) => {}
            }
        }
        drop(counted);

        // The old endpoint out first: no new bind while the relay still holds
        // a connection under the coordinator's id.
        match old_endpoint_out(arrivals, &clients, own, policy.old_endpoint_out, &shutdown).await {
            Out::Stopped => return,
            Out::Yes => {}
            Out::StillHeld => tracing::warn!(
                target: "agora",
                count = arrivals.own_coordinator_open(),
                "the relay still holds a connection of the coordinator's old endpoint; binding the new one"
            ),
        }

        let mut pause = BIND_RETRY_PAUSE_FIRST;
        let mut failed = 0u64;
        transport = loop {
            // Both before each try, not after it. A connection that has
            // ended by now cannot reach the endpoint this try binds, also one
            // that came and went while earlier tries failed; and the new
            // endpoint's own connection can be admitted before its bind
            // returns.
            arrivals.count().start_anew();
            let own_before = arrivals.own_coordinator_admitted();
            let tried = tokio::select! {
                biased;
                () = shutdown.cancelled() => return,
                tried = bind() => tried,
            };
            match tried {
                Ok(transport) => {
                    own_before_bind = own_before;
                    break transport;
                }
                Err(e) => {
                    failed += 1;
                    // `count` is how many tries have failed in a row.
                    tracing::warn!(
                        target: "agora",
                        error = %e,
                        count = failed,
                        "the coordinator's new endpoint did not bind; trying again"
                    );
                    tokio::select! {
                        biased;
                        () = shutdown.cancelled() => return,
                        () = tokio::time::sleep(pause) => {}
                    }
                    pause = next_bind_retry_pause(pause);
                }
            }
        };
        bound_at = Instant::now();
        tracing::info!(target: "agora", "the coordinator's endpoint was replaced");
    }
}

/// How the wait for the old endpoint ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Out {
    /// The relay holds no connection under the coordinator's id.
    Yes,
    /// It still holds one after both waits.
    StillHeld,
    /// The stop came first.
    Stopped,
}

/// Wait until the relay holds no connection under the coordinator's id `own`:
/// `bound` for it to happen by itself, then the relay is asked to drop every
/// such connection, then `bound` again. After that ask it must hold none for
/// [`OLD_ENDPOINT_STAYS_OUT`]: an old endpoint whose close has not ended
/// connects again. When the last wait ends, only a connection that is held
/// then counts.
///
/// The serving cuts that close off at `ENDPOINT_CLOSE_BOUND`, and iroh then
/// leaves no way to end the endpoint. It ends by itself once its connections
/// have drained, after at most 60 s, however a peer delays its answers (read
/// in iroh and noq-proto 1.7.0). Two binds are at least [`OWN_CLOSE_GAP`]
/// apart, so at most three old endpoints live beside the new one, and nothing
/// adds up.
async fn old_endpoint_out(
    arrivals: &Arrivals,
    clients: &Clients,
    own: [u8; 32],
    bound: Duration,
    shutdown: &CancellationToken,
) -> Out {
    for asked in [false, true] {
        let closed = async {
            if asked {
                arrivals
                    .own_coordinator_stays_closed(OLD_ENDPOINT_STAYS_OUT)
                    .await;
            } else {
                arrivals.own_coordinator_closed().await;
            }
        };
        tokio::select! {
            biased;
            () = shutdown.cancelled() => return Out::Stopped,
            out = tokio::time::timeout(bound, closed) => {
                if out.is_ok() {
                    return Out::Yes;
                }
            }
        }
        if !asked && let Ok(endpoint) = EndpointId::from_bytes(&own) {
            clients.disconnect(endpoint, None);
        }
    }
    // The bound can pass while none is held, but not yet for long enough.
    if arrivals.own_coordinator_open() == 0 {
        Out::Yes
    } else {
        Out::StillHeld
    }
}

/// Say in the log when a coordinator endpoint has not reached the box's own
/// relay: one error line once `check.within` has passed with no connection
/// admitted under the coordinator's id, repeated every `check.repeat`, and
/// one line when it is admitted after all. It only writes lines. An
/// admission counts when the gate's total of them
/// ([`Arrivals::own_coordinator_admitted`]) has passed `admitted_before`,
/// its value before this endpoint's bind was tried: one that an earlier
/// endpoint got before that does not count. With no `check` nothing is
/// checked or written.
pub async fn report_until_on_own_relay(
    gate: Arc<MeshAccessControl>,
    check: Option<OnOwnRelay>,
    admitted_before: u64,
    shutdown: CancellationToken,
) {
    let Some(OnOwnRelay { within, repeat }) = check else {
        return;
    };
    let started = Instant::now();
    let mut next_line = within;
    let mut said = false;
    loop {
        if gate.arrivals().own_coordinator_admitted() > admitted_before {
            if said {
                tracing::info!(
                    target: "agora",
                    "the coordinator's endpoint has reached this box's relay"
                );
            }
            return;
        }
        if started.elapsed() >= next_line {
            said = true;
            next_line += repeat;
            tracing::error!(
                target: "agora",
                "the coordinator's endpoint has not reached this box's relay: check that `[coordinator] relay_urls` names this box's own relay and that the relay answers there"
            );
        }
        tokio::select! {
            biased;
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(CHECK_EVERY) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use iroh_relay::server::{ClientRequest, ConnectionId};

    /// A serving that panics is an endpoint that closed by itself: it is closed,
    /// and a new one is bound and served until the stop. One that panics at the
    /// stop is closed too.
    #[tokio::test]
    async fn a_serving_that_panics_is_replaced_and_its_endpoint_closed() {
        let own = iroh::SecretKey::from_bytes(&[7; 32]);
        let bound = Arc::new(std::sync::Mutex::new(
            Vec::<Arc<proxenos_ipc::IrohTransport>>::new(),
        ));
        let bind = || async {
            let earlier = bound.lock().unwrap().last().cloned();
            if let Some(earlier) = earlier {
                assert!(earlier.is_closed(), "the old endpoint is still open");
            }
            let endpoint = proxenos_ipc::IrohTransport::bind_exempt(
                proxenos_ipc::RegistrationExemption::HostedCoordinator,
                own.clone(),
                iroh::RelayMode::Disabled,
                Arc::new(crate::door::AdmitAny),
                proxenos_ipc::BindAddr::LoopbackOnly,
                None,
                proxenos_ipc::SourceCap::off(),
            )
            .await?;
            bound.lock().unwrap().push(endpoint.transport().clone());
            Ok(endpoint)
        };
        let events = Arc::new(crate::events::EventLog::new(None));
        let policy = proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware;
        let registry = Arc::new(SlotRegistry::new(policy, 120, 86_400, events.clone()));
        let id = *own.public().as_bytes();
        let gate = MeshAccessControl::with_entitlement(events, registry, vec![], 120, id);
        let (second_serves, stop) = (CancellationToken::new(), CancellationToken::new());
        let serve = |transport: ExemptTransport, stop: CancellationToken| {
            let first = bound.lock().unwrap().len() == 1;
            let second_serves = second_serves.clone();
            async move {
                let _held = transport;
                assert!(!first, "the first serving panics on purpose");
                second_serves.cancel();
                stop.cancelled().await;
                panic!("the second serving panics at the stop on purpose");
            }
        };
        let first = bind().await.unwrap();
        let replacing = serve_and_replace(
            Arc::new(gate),
            Clients::default(),
            first,
            bind,
            serve,
            Policy {
                own_close_gap: Duration::ZERO,
                ..Policy::hosted(0)
            },
            stop.clone(),
        );
        let stops = async {
            second_serves.cancelled().await;
            stop.cancel();
        };
        let both = async { tokio::join!(replacing, stops) };
        tokio::time::timeout(Duration::from_secs(20), both)
            .await
            .expect("a new endpoint is served, and the stop ends it");
        let bound = bound.lock().unwrap();
        assert_eq!(bound.len(), 2);
        assert!(bound[1].is_closed(), "the stop left the endpoint open");
    }

    fn a_connection(own: EndpointId) -> ConnectionId {
        let (parts, ()) = http::Request::new(()).into_parts();
        ClientRequest::new(own, iroh_relay::http::ProtocolVersion::default(), parts).connection_id()
    }

    /// The wait for the old endpoint, for one connection that is open at its
    /// start and for one that comes back: how it ends, and when.
    #[tokio::test(start_paused = true)]
    async fn the_old_endpoint_is_out_when_its_connection_stays_away() {
        const BOUND: Duration = Duration::from_secs(5);
        let own = iroh::SecretKey::from_bytes(&[7; 32]).public();
        let at = Duration::from_millis;
        for (ends, comes_back, want, after) in [
            // By itself, in the first wait.
            (Some(3000), None, Out::Yes, 3000),
            // After the ask: once it has stayed away for a second.
            (Some(5500), None, Out::Yes, 6500),
            // Too late to stay away for a second, but none is held.
            (Some(9500), None, Out::Yes, 10_000),
            (None, None, Out::StillHeld, 10_000),
            // Back at once after the ask, to stay or for a while.
            (Some(5100), Some((5200, None)), Out::StillHeld, 10_000),
            (Some(5100), Some((5200, Some(7000))), Out::Yes, 8000),
            // Back and gone again within the second: the second starts anew.
            (Some(5100), Some((5200, Some(5300))), Out::Yes, 7100),
        ] {
            let arrivals = Arrivals::default();
            let (first, second) = (a_connection(own), a_connection(own));
            arrivals.admitted_one(*own.as_bytes(), first, true);
            let start = Instant::now();
            let relay = async {
                if let Some(ends) = ends {
                    tokio::time::sleep_until(start + at(ends)).await;
                    arrivals.ended_one(*own.as_bytes(), first);
                }
                if let Some((back, ends)) = comes_back {
                    tokio::time::sleep_until(start + at(back)).await;
                    arrivals.admitted_one(*own.as_bytes(), second, true);
                    if let Some(ends) = ends {
                        tokio::time::sleep_until(start + at(ends)).await;
                        arrivals.ended_one(*own.as_bytes(), second);
                    }
                }
                std::future::pending::<()>().await
            };
            let (clients, stop) = (Clients::default(), CancellationToken::new());
            let out = tokio::select! {
                out = old_endpoint_out(&arrivals, &clients, *own.as_bytes(), BOUND, &stop) => out,
                () = relay => unreachable!("the relay's side never ends"),
            };
            let case = format!("ends {ends:?}, comes back {comes_back:?}");
            assert_eq!(out, want, "{case}");
            let waited = start.elapsed();
            assert!(
                waited >= at(after) && waited < at(after + 100),
                "{case}: {waited:?}"
            );
        }
    }
}
