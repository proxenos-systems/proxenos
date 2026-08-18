// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `proxenos/ssh/1` admission plane (gortyn/1.1, ADR 0029) — **BOUND**.
//!
//! PR-1 reserved the ALPN name and the serving-side seam and stopped there.
//! This module now carries the wire: the open/decision frames, the serving
//! loop, and the two-method [`SshHandler`] the daemon injects. Binding is
//! still FAIL-CLOSED and opt-in — the supervisor offers `proxenos/ssh/1` iff
//! `[mesh].serve_ssh` resolved a handler, and `register()`'s `None` leg is the
//! unconditional refusal PR-1 shipped.
//!
//! Like the a2a and inference modules, this crate carries the WIRE only and
//! stays audit-free and grant-blind: the injected handler (the daemon) runs
//! the whole gate and writes the seat's audit chain.
//!
//! **What an admitted stream does: nothing, deliberately.** There is no byte
//! bridge here — that is gortyn/phase-2's stream bridge, and there is no
//! dialer until then either, so this plane serves openers that do not yet
//! exist. An accepted stream is PARKED open (read to EOF; any inbound byte is
//! a protocol violation and closes it). Parking is not a placeholder: it gives
//! the Chunk D spike a live stream to measure teardown latency against, and it
//! gives the sweep something real to kill. A stream that closed immediately
//! would make both unmeasurable.
//!
//! ## The two predicates, and why they are one trait
//!
//! [`SshHandler::admit`] asks `proxenos_grants::verify` — a NEW operation:
//! staleness enforced, counted budget spent. [`SshHandler::retains`] asks
//! `proxenos_grants::covered` — may an ALREADY-ADMITTED stream stay up:
//! ledger and staleness deliberately skipped, because an exhausted budget is
//! not a withdrawal of authorization and tearing down the very stream a
//! count-of-1 grant just admitted is absurd. Swapping them is a fail-open in
//! one direction and a torn-down live stream in the other.
//!
//! They are two methods on ONE trait rather than two independently-`Option`
//! `MeshConfig` fields for a structural reason: two fields can disagree.
//! Handler set and retention unset is "admitted but unsweepable" — a
//! fail-open that no test of either field alone would notice. One trait keeps
//! the alignment a compile-time property.
//!
//! > **The `sweep()` landmine, discharged — and NOT where the plan expected.**
//! > The hazard is real: a grant-coverage clause that applied `ssh-admission`
//! > policy to every connection kind would close presence, a2a, coord and
//! > inference connections, which are not grant-covered in the general case.
//! > The blast radius is the whole mesh.
//! >
//! > The clause IS scoped `c.kind == ConnKind::Ssh` — but that conjunct is
//! > **not the load-bearing control**, and saying otherwise would point a
//! > future reader at the wrong line. The clause only fires on a connection
//! > with a non-empty `admitted_services`, so what actually protects the other
//! > kinds is that their lists stay EMPTY. That guard lives at the one place
//! > the list is written, `Event::SshAdmitted`'s arm, which refuses to record
//! > against a non-`Ssh` entry. Splicing the sweep's kind conjunct out alone
//! > SURVIVES the discriminating test; splicing the record-site guard out
//! > kills it. Both are kept — the sweep conjunct is honest belt-and-braces
//! > and becomes load-bearing the moment any other kind gains an admissions
//! > list — but only one of them is checkable today, and it is not the one
//! > the obvious reading suggests.
//! >
//! > The discriminating test is COMPLEMENTARY to the
//! > `register_routes_*_fail_closed_and_the_sweep_covers_it` family, whose
//! > shape does not help here: every assertion in it concerns the kind under
//! > test, so an ssh clone passes either way. The assertion that catches this
//! > is that a live NON-ssh connection on the SAME peer — one an
//! > `Event::SshAdmitted` was even aimed at — is still REGISTERED after the
//! > sweep
//! > (`the_grant_sweep_kills_a_coverage_lost_ssh_conn_and_spares_every_other_kind`).
//! > No earlier test in this tree asserted anything of the kind.
//!
//! Retention re-checks the RECORDED admissions rather than walking grants
//! peer-wide, and that granularity is a consequence, not a preference:
//! `covered()`'s `SshAdmission` operation requires a concrete
//! `target_service`, `binding_covers` is exact membership, and no wildcard
//! exists. Inventing one would fork the predicate the whole design exists to
//! keep singular. A connection with zero admissions therefore SURVIVES —
//! nothing has been consumed on it, and a new stream re-admits from scratch.

use std::sync::{Arc, PoisonError, RwLock};

use prost::Message;
use proxenos_ipc::{MeshConn, MeshId};
use proxenos_mesh_cert::AuthorizedSet;
use tokio::sync::mpsc;

use crate::coord::{read_frame, write_frame};
use crate::supervisor::{ConnKey, Event, hex};

// =============================================================================
// The wire (tags append-only from birth)
// =============================================================================

/// The dialer's open frame: the ONE frame it sends before the decision.
#[derive(Clone, PartialEq, Message)]
pub struct SshOpenFrame {
    /// The service the dialer wants to reach on the accepting seat.
    #[prost(string, tag = "1")]
    pub target_service: String,
}

/// The accepting seat's decision frame — one per stream, always written.
#[derive(Clone, PartialEq, Message)]
pub struct SshDecision {
    /// The decision (absent = protocol error on the serving side).
    #[prost(oneof = "ssh_decision::Body", tags = "1, 2")]
    pub body: Option<ssh_decision::Body>,
}

/// The [`SshDecision`] arms. Tags append-only.
pub mod ssh_decision {
    /// One decision kind.
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        /// Admitted; the stream parks open.
        #[prost(message, tag = "1")]
        Accepted(super::SshAccepted),
        /// Refused; the STREAM finishes and the connection stands.
        #[prost(message, tag = "2")]
        Refused(super::SshRefused),
    }
}

/// An admission. Deliberately empty: everything an admitted stream needs is
/// already established by the ALPN version and the open it answers.
#[derive(Clone, PartialEq, Message)]
pub struct SshAccepted {}

/// A refusal. `reason` is the daemon's append-only `DenyReason::as_str`
/// vocabulary, carried verbatim (the [`crate::a2a::A2aRefused`] discipline).
#[derive(Clone, PartialEq, Message)]
pub struct SshRefused {
    /// Why (append-only vocabulary).
    #[prost(string, tag = "1")]
    pub reason: String,
}

// =============================================================================
// The seam
// =============================================================================

/// What a dialing seat asks for when it opens an ssh stream: the target
/// service on the accepting seat, matched against the `ssh-admission` grant's
/// binding by the handler. The DECODED form of [`SshOpenFrame`] — the seam
/// type the handler sees, kept distinct so the handler never touches prost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshOpen {
    /// The service the dialer wants to reach on the accepting seat.
    pub target_service: String,
}

/// The accepting seat's admission verdict for one ssh stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshAdmission {
    /// Admitted — the stream parks open (see the module docs).
    Accepted,
    /// Refused with an append-only reason string.
    Refused {
        /// Why (append-only vocabulary).
        reason: String,
    },
}

/// The serving-side admission seam: injected via
/// [`MeshConfig::ssh_handler`](crate::MeshConfig) by the daemon (which wraps
/// its `GrantPlane`), keeping the dependency direction intact — this crate
/// never depends on the kernel and never learns what a grant is.
/// **Fail-closed binding** (the [`crate::a2a::A2aHandler`] precedent): the
/// supervisor offers `proxenos/ssh/1` iff a handler is configured, so no
/// handler means no ALPN and therefore no `ConnKind::Ssh` connection can
/// exist — which is also what makes the sweep clause below unreachable rather
/// than merely unused on a seat that does not serve ssh.
#[async_trait::async_trait]
pub trait SshHandler: Send + Sync {
    /// Admit or refuse one stream from the TLS-verified `peer`. `set` is the
    /// seat's CURRENT installed [`AuthorizedSet`], snapshotted per stream —
    /// every stream re-checks against it (authority is never cached).
    ///
    /// Admitting a stream is a NEW operation, so the daemon's implementor
    /// evaluates `ClassOperation::SshAdmission` through the grant plane's
    /// `verify_against` — the path that spends the counted budget and enforces
    /// set staleness. It must NOT use `covered_against`: see
    /// [`Self::retains`].
    ///
    /// The handler owns all auditing.
    async fn admit(&self, peer: MeshId, set: AuthorizedSet, open: SshOpen) -> SshAdmission;

    /// May a live connection that was admitted for `target_service` STAY up?
    ///
    /// **Sync, and deliberately so**: this runs inside `sweep()`, on the
    /// supervisor loop, once per admitted service per tick. An async predicate
    /// here would put an await on the teardown path and invite exactly the
    /// I/O this answer must not do — the daemon's implementor consults the
    /// installed set and nothing else.
    ///
    /// Asks `covered_against`, NOT `verify_against`: the ledger and staleness
    /// are skipped by design. Budgets gate NEW operations, so an exhausted
    /// count is not a withdrawal of authorization, and consulting it here
    /// would tear down the very stream a count-of-1 grant just admitted. The
    /// teardown triggers are revocation-by-omission, TTL expiry, and
    /// membership loss.
    fn retains(&self, peer: MeshId, set: &AuthorizedSet, target_service: &str) -> bool;
}

// =============================================================================
// The serving loop
// =============================================================================

/// Serve admission streams on one accepted ssh connection until it closes.
///
/// Diverges from [`crate::a2a::serve_conn`]'s shape in exactly one way, and
/// for one reason: **each stream runs in its own task.** An admitted stream
/// PARKS (see the module docs), so a sequential loop would let the first
/// admitted stream block every later one on the same connection. a2a and
/// inference stay sequential because their streams are short by protocol;
/// this one's are long-lived by design.
///
/// The child tasks live in a local [`tokio::task::JoinSet`], so returning
/// from this function aborts every parked stream — the connection is going
/// away anyway, and leaking a park past its connection would keep a
/// registry-less stream alive.
///
/// `key` + `tx` are the second divergence: an accepted stream must reach the
/// supervisor loop so the connection records what it admitted (the sweep's
/// input). Holding a send handle in a spawned serve task is the
/// `CoordInstallSink` precedent.
pub(crate) async fn serve_ssh_conn(
    conn: Arc<dyn MeshConn>,
    handler: Arc<dyn SshHandler>,
    authorized: Arc<RwLock<AuthorizedSet>>,
    key: ConnKey,
    tx: mpsc::Sender<Event>,
) {
    let peer = conn.peer_id();
    let mut streams = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            accepted = conn.accept_stream() => {
                let Ok(stream) = accepted else {
                    // Connection closing/closed — the watcher attributes the
                    // cause; dropping `streams` aborts every park.
                    return;
                };
                let handler = handler.clone();
                let authorized = authorized.clone();
                let tx = tx.clone();
                streams.spawn(async move {
                    serve_one_ssh_stream(stream, peer, key, handler, authorized, tx).await;
                });
            }
            // Reap finished streams so a long-lived connection does not
            // accumulate completed join handles.
            Some(_) = streams.join_next() => {}
        }
    }
}

/// One admission stream: open → decision → (park | finish).
async fn serve_one_ssh_stream(
    stream: Box<dyn proxenos_ipc::MeshStream>,
    peer: MeshId,
    key: ConnKey,
    handler: Arc<dyn SshHandler>,
    authorized: Arc<RwLock<AuthorizedSet>>,
    tx: mpsc::Sender<Event>,
) {
    let (mut rd, mut wr) = tokio::io::split(stream);
    let open: SshOpenFrame = match read_frame(&mut rd).await {
        Ok(f) => f,
        Err(e) => {
            tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "ssh open frame error");
            return;
        }
    };
    // The set is snapshotted PER STREAM: authority is never cached across
    // streams, so a revocation that lands between two opens refuses the
    // second (the a2a/inference discipline).
    let set = authorized
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let target_service = open.target_service.clone();
    let decision = handler
        .admit(
            peer,
            set,
            SshOpen {
                target_service: target_service.clone(),
            },
        )
        .await;

    match decision {
        SshAdmission::Refused { reason } => {
            // The decision is written, then the STREAM finishes and the
            // CONNECTION stands. The inference plane's "a broken stream is not
            // a broken connection" discipline applies a fortiori to a policy
            // refusal: teardown authority belongs to the sweep, and closing
            // the connection here would also hand any peer a way to drop its
            // own live admitted streams by opening one it knows will refuse.
            let frame = SshDecision {
                body: Some(ssh_decision::Body::Refused(SshRefused { reason })),
            };
            if let Err(e) = write_frame(&mut wr, &frame).await {
                tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "ssh refusal write error");
            }
        }
        SshAdmission::Accepted => {
            let frame = SshDecision {
                body: Some(ssh_decision::Body::Accepted(SshAccepted {})),
            };
            if let Err(e) = write_frame(&mut wr, &frame).await {
                tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "ssh acceptance write error");
                return;
            }
            // Queue the admission BEFORE parking. A full channel backpressures
            // this task until the loop makes room; a closed channel means the
            // supervisor is gone and refuses the park. When the loop processes
            // the event it records the service and immediately rechecks the
            // current grant set, so an install wake that overtook this send
            // cannot leave the parked stream unsweepable.
            if tx
                .send(Event::SshAdmitted {
                    key,
                    target_service,
                })
                .await
                .is_err()
            {
                return;
            }
            park(rd, peer).await;
        }
    }
}

/// Hold an admitted stream open until EOF.
///
/// There is no byte bridge in gortyn/1.1 — phase-2's stream bridge owns that —
/// so an admitted stream carries no payload, and any inbound byte is a
/// protocol violation by a peer that has nothing legitimate to say. The park
/// ends on EOF, on the peer's reset, on the sweep closing the connection
/// underneath it, or on this task being aborted with its connection.
async fn park(mut rd: tokio::io::ReadHalf<Box<dyn proxenos_ipc::MeshStream>>, peer: MeshId) {
    use tokio::io::AsyncReadExt as _;
    let mut byte = [0u8; 1];
    match rd.read(&mut byte).await {
        Ok(0) | Err(_) => {}
        Ok(_) => {
            tracing::debug!(
                target: "mesh",
                peer = %hex(&peer),
                "ssh stream sent data on an admission-only plane; closing the stream"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Stub;

    #[async_trait::async_trait]
    impl SshHandler for Stub {
        async fn admit(&self, _peer: MeshId, _set: AuthorizedSet, open: SshOpen) -> SshAdmission {
            // `proxenos_grants::binding::TARGET_SERVICES` is the frozen
            // vocabulary and holds exactly `["ssh"]`.
            if open.target_service == "ssh" {
                SshAdmission::Accepted
            } else {
                SshAdmission::Refused {
                    reason: "unknown_service".into(),
                }
            }
        }

        fn retains(&self, _peer: MeshId, _set: &AuthorizedSet, target_service: &str) -> bool {
            target_service == "ssh"
        }
    }

    /// The seam has no production implementor in this PR, so the ONE property worth
    /// pinning is that it can be held exactly as the supervisor will hold it:
    /// `Arc<dyn SshHandler>`, `Send + Sync`. That makes the enforcement
    /// increment's wiring a compile-time certainty rather than an inspection
    /// — dyn-compatibility is easy to lose to a signature change and
    /// expensive to discover in the PR that depends on it.
    #[tokio::test]
    async fn the_seam_is_dyn_compatible_and_round_trips() {
        fn assert_send_sync<T: Send + Sync>(_: &T) {}

        let handler: Arc<dyn SshHandler> = Arc::new(Stub);
        assert_send_sync(&handler);

        let admitted = handler
            .admit(
                [0u8; 32],
                AuthorizedSet::default(),
                SshOpen {
                    target_service: "ssh".into(),
                },
            )
            .await;
        assert_eq!(admitted, SshAdmission::Accepted);

        let refused = handler
            .admit(
                [0u8; 32],
                AuthorizedSet::default(),
                SshOpen {
                    target_service: "telnet".into(),
                },
            )
            .await;
        assert_eq!(
            refused,
            SshAdmission::Refused {
                reason: "unknown_service".into()
            }
        );
    }
}

#[cfg(test)]
mod wire_tests {
    use std::sync::{Arc, Mutex};

    use proxenos_ipc::{CloseCause, MeshConn, MeshError, MeshId, MeshStream, PathMetrics};
    use tokio::sync::mpsc;

    use super::*;
    use crate::supervisor::ConnKey;

    const PEER: MeshId = [9u8; 32];

    /// The supervisor's `CloseRecord` shape, restated locally.
    type Closes = Arc<Mutex<Vec<(u32, Vec<u8>)>>>;

    /// A connection that hands out pre-seeded in-memory streams, then pends.
    /// Records closes like the supervisor's own `StubConn`.
    struct DuplexConn {
        streams: Mutex<Vec<Box<dyn MeshStream>>>,
        closes: Closes,
    }

    #[async_trait::async_trait]
    impl MeshConn for DuplexConn {
        fn peer_id(&self) -> MeshId {
            PEER
        }
        fn alpn(&self) -> Vec<u8> {
            crate::SSH_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            Err(MeshError::Stream("stub".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            // The guard is dropped BEFORE the await: holding a std Mutex
            // across a suspension point makes the future `!Send`, which the
            // supervisor's `spawn` rejects.
            let next = self.streams.lock().unwrap().pop();
            match next {
                Some(s) => Ok(s),
                // Every seeded stream consumed: behave like a live connection
                // with no further opens rather than ending the serve loop, so
                // the park under test is not raced by a loop exit.
                None => std::future::pending().await,
            }
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// A handler with a fixed admission answer.
    struct Fixed(bool);

    #[async_trait::async_trait]
    impl SshHandler for Fixed {
        async fn admit(&self, _: MeshId, _: AuthorizedSet, _: SshOpen) -> SshAdmission {
            if self.0 {
                SshAdmission::Accepted
            } else {
                SshAdmission::Refused {
                    reason: "budget_exhausted".into(),
                }
            }
        }
        fn retains(&self, _: MeshId, _: &AuthorizedSet, _: &str) -> bool {
            true
        }
    }

    /// Drive one stream through `serve_ssh_conn` and return the peer's half
    /// plus the events the loop was sent.
    async fn drive(
        admit: bool,
    ) -> (
        tokio::io::DuplexStream,
        mpsc::Receiver<Event>,
        Closes,
        tokio::task::JoinHandle<()>,
    ) {
        let (theirs, ours) = tokio::io::duplex(64 * 1024);
        let closes = Arc::new(Mutex::new(Vec::new()));
        let conn = Arc::new(DuplexConn {
            streams: Mutex::new(vec![Box::new(ours) as Box<dyn MeshStream>]),
            closes: closes.clone(),
        });
        let (tx, rx) = mpsc::channel(8);
        let key = ConnKey { peer: PEER, id: 1 };
        let task = tokio::spawn(serve_ssh_conn(
            conn,
            Arc::new(Fixed(admit)),
            Arc::new(RwLock::new(AuthorizedSet::default())),
            key,
            tx,
        ));
        (theirs, rx, closes, task)
    }

    /// A REFUSAL finishes the stream and leaves the connection standing. The
    /// inference plane's "a broken stream is not a broken connection"
    /// discipline applies a fortiori to a policy refusal: teardown authority
    /// belongs to the sweep, and closing here would also hand any peer a way
    /// to drop its own live admitted streams by opening one it knows refuses.
    #[tokio::test]
    async fn a_refusal_answers_on_the_stream_and_leaves_the_connection_up() {
        let (mut theirs, mut rx, closes, task) = drive(false).await;
        write_frame(
            &mut theirs,
            &SshOpenFrame {
                target_service: "ssh".into(),
            },
        )
        .await
        .unwrap();
        let decision: SshDecision = read_frame(&mut theirs).await.unwrap();
        assert_eq!(
            decision.body,
            Some(ssh_decision::Body::Refused(SshRefused {
                reason: "budget_exhausted".into()
            })),
            "the append-only denial reason crosses verbatim"
        );
        assert!(
            closes.lock().unwrap().is_empty(),
            "a refused STREAM must not close the CONNECTION"
        );
        assert!(
            rx.try_recv().is_err(),
            "a refusal records no admission, so the sweep has nothing to \
             re-check and the connection survives it"
        );
        task.abort();
    }

    /// An ACCEPTANCE answers, queues the admission for the supervisor BEFORE
    /// parking, and then holds the stream open. The supervisor-side test pins
    /// processing and the immediate retention recheck.
    #[tokio::test]
    async fn an_acceptance_queues_the_admission_then_parks_the_stream() {
        let (mut theirs, mut rx, closes, task) = drive(true).await;
        write_frame(
            &mut theirs,
            &SshOpenFrame {
                target_service: "ssh".into(),
            },
        )
        .await
        .unwrap();
        let decision: SshDecision = read_frame(&mut theirs).await.unwrap();
        assert_eq!(
            decision.body,
            Some(ssh_decision::Body::Accepted(SshAccepted {}))
        );
        let event = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
            .await
            .expect("the admission reaches the loop")
            .expect("channel open");
        match event {
            Event::SshAdmitted {
                key,
                target_service,
            } => {
                assert_eq!(key, ConnKey { peer: PEER, id: 1 });
                assert_eq!(target_service, "ssh");
            }
            _ => panic!("the loop must be sent SshAdmitted, not another event"),
        }
        assert!(closes.lock().unwrap().is_empty());
        // The stream is PARKED: nothing more arrives, and it does not close on
        // its own. Reading with a short deadline must TIME OUT, not EOF —
        // a stream that closed itself would give the Chunk D spike nothing to
        // measure teardown latency against and the sweep nothing to kill.
        let mut buf = [0u8; 1];
        let read = tokio::time::timeout(
            std::time::Duration::from_millis(200),
            tokio::io::AsyncReadExt::read(&mut theirs, &mut buf),
        )
        .await;
        assert!(read.is_err(), "the admitted stream stays open");
        task.abort();
    }
}
