// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The seat's fleet-SSH enforcement points (gortyn/1.1, ADR 0029) — the second
//! and third of spike gate G1's three call sites, both over the ONE shared
//! verify path.
//!
//! [`KernelSshHandler`] is the `proxenos/ssh/1` admission gate: the
//! `proxenos-mesh` [`SshHandler`] impl the supervisor injects when
//! `[mesh].serve_ssh` is on. The mesh crate carries the wire and stays
//! grant-blind; this file runs the whole gate and writes the seat's audit
//! chain — the [`crate::stoa::KernelStoaHandler`] / [`crate::inference`]
//! division, verbatim. [`crate::grants::signing::signing_verdict`] is the ssh-agent signing gate,
//! whose wires are the per-sandbox `agent.sock` door (`crate::agent`; the
//! door is `cfg(unix)`, gortyn/3.2) and the key-holding seat's tenant
//! (`crate::mesh_ssh_agent`, every platform since gortyn/8.2).
//!
//! The entry points ask DIFFERENT predicates, and the split is the one thing a
//! reviewer should check hardest:
//!
//! | | predicate | membership set | ledger | staleness | audits |
//! |---|---|---|---|---|---|
//! | [`SshHandler::admit`] | `verify_against` | the stream's | SPENT | enforced | yes |
//! | [`SshHandler::retains`] | `covered_against` | the live one, per sweep tick | skipped | skipped | no |
//! | `signing_verdict`, LOCAL door | `self_seat_verify` (`verify`'s walk; no factor enrolled, gortyn/6.4a) | LIVE | SPENT | enforced | yes |
//! | `signing_verdict`, agent TENANT | `verify_against` | the REQUEST's | SPENT | enforced | yes |
//!
//! [`crate::grants::signing::signing_verdict`] takes the LIVE membership
//! handle for the local door because a SIGN_REQUEST arrives on an agent
//! socket rather than on a mesh stream: there is no per-request snapshot it
//! could answer against, so the current set is both the right one and the only
//! one available. The `proxenos/ssh-agent/1` key-holding seat (gortyn/4.2) DOES
//! have one — the same snapshot its requester was resolved from — and hands it
//! in, because re-reading the live handle there would judge a set the
//! requester was not resolved in. Which of the two runs is the caller's
//! choice, carried explicitly by
//! [`crate::grants::signing::SigningRequest::set`].
//! Retention reads the live set too — the sweep
//! passes what it holds at each tick — and for the opposite reason: it
//! re-checks a standing stream against CURRENT authority, and answering
//! against the set the stream was admitted under would let revocation never
//! catch up with it.
//!
//! Admission is a NEW operation. Retention asks whether an ALREADY-ADMITTED
//! stream may stay up — an exhausted budget is not a withdrawal of
//! authorization, and asking `verify` there would tear down the very stream a
//! count-of-1 grant just admitted, spending a use per sweep tick to do it.
//! Swapping them is a fail-open in one direction and a torn-down live stream
//! in the other. (After a failed look at the SSH port, admission asks
//! `covered_against` too, but only to choose the reason of a refusal: it never
//! admits by it.) Retention writes NO audit row: a sweep is not an operation,
//! and one row per live ssh connection per tick would drown the chain.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use proxenos_audit::{AuditLog, AuditLogExt as _};
use proxenos_grants::{ClassOperation, DenyReason, GrantClass, Verdict};
use proxenos_ipc::MeshId;
use proxenos_kernel::{EnforcePosture, GrantPlane};
use proxenos_mesh::AuthorizedSet;
use proxenos_mesh::ssh::{SshAdmission, SshHandler, SshOpen, SshStreamClosed};
use proxenos_proto::audit as audit_proto;

#[cfg(test)]
use crate::grants::signing::{SigningDecision, SigningRequest, SigningVerdict, signing_verdict};
use crate::mesh::hex;
use crate::ssh_listener::{PortCheck, Unverified, check_connection, check_listeners};
#[cfg(test)]
use proxenos_grants::{Requester, SignKind};

/// The `enforcement_point` discriminants for this file's two call sites
/// (append-only; the registered set is
/// `proxenos_audit::GRANT_ENFORCEMENT_POINTS`).
const ADMISSION_POINT: &str = "ssh_admission";
#[cfg(test)]
const SIGNING_POINT: &str = "ssh_signing";

/// `SshStreamClosedPayload.direction` discriminants (append-only, closed
/// two-string vocabulary): the serving seat's row and the dialing seat's.
const STREAM_DIRECTION_SERVED: &str = "served";
const STREAM_DIRECTION_DIALED: &str = "dialed";

/// `SshStreamClosedPayload.dial_kind` discriminants (append-only, closed
/// two-string vocabulary; DIALED rows only, `""` on served rows): the
/// stream rode a connection to the peer that already existed, or a
/// connection was dialed for it (gortyn/2.3 P2-13).
const DIAL_KIND_WARM: &str = "warm";
const DIAL_KIND_COLD: &str = "cold";

/// The seat's `ssh-admission` enforcement point, and — since gortyn/2.1 —
/// the target side of the stream bridge: an admission carries the seat's
/// sshd host public keys (the dialer's pin material) and the seat-local
/// splice destination.
#[derive(Clone)]
pub(crate) struct KernelSshHandler {
    plane: Arc<GrantPlane>,
    audit: Arc<dyn AuditLog>,
    flow_audit: FlowAuditSink,
    /// `[mesh].ssh_host_keys_dir` (default `/etc/ssh`; `C:\ProgramData\ssh`
    /// on Windows): where the sshd host PUBLIC keys are read from, per
    /// admission — never cached, so a host-key rotation is served without a
    /// daemon restart. Public halves only.
    host_keys_dir: PathBuf,
    /// `[mesh].ssh_target_port` (default 22): the loopback port the `"ssh"`
    /// service splices to.
    target_port: u16,
    /// Who holds that port (`docs/future/0284`): Windows' sshd service, asked
    /// before the spend and again on the connection. `None` where the platform
    /// has no such service to ask, and nothing is checked.
    port_owner: Option<PortCheck>,
}

impl KernelSshHandler {
    pub(crate) fn new(
        plane: Arc<GrantPlane>,
        audit: Arc<dyn AuditLog>,
        flow_audit: FlowAuditSink,
        host_keys_dir: PathBuf,
        target_port: u16,
        port_owner: Option<PortCheck>,
    ) -> Self {
        Self {
            plane,
            audit,
            flow_audit,
            host_keys_dir,
            target_port,
            port_owner,
        }
    }

    /// The target-side splice destination, dispatched FROM the admitted
    /// `target_service` — the ADR 0031 devcontainer hook: a second service is
    /// a new arm HERE, never a refactor of the mesh splice. Always loopback:
    /// the bridge only ever reaches a listener on this seat.
    ///
    /// Loopback is not ownership. On Windows `127.0.0.1:22` is claimable by
    /// any local user (gortyn/phase-8 review W7), and proxd's pin checks pass
    /// against such an impostor: they compare the host keys this seat SERVES,
    /// read from the admin-owned `.pub` files. So there `port_owner` is asked
    /// who holds the port (`crate::ssh_listener`, `docs/future/0284`). On
    /// macOS and Linux nothing is asked, and the control is the dialer's ssh
    /// client, which checks the KEX host key against those pins.
    ///
    /// `None` is structurally unreachable — the vocabulary is closed at the
    /// grant layer (`binding_covers` is exact membership over
    /// `TARGET_SERVICES = ["ssh"]`), so an Allow verdict guarantees a known
    /// service — but an unknown one must still refuse, never panic.
    fn destination_for(&self, target_service: &str) -> Option<SocketAddr> {
        match target_service {
            "ssh" => Some(SocketAddr::from(([127, 0, 0, 1], self.target_port))),
            _ => None,
        }
    }

    /// Build the acceptance: pin material read fresh plus the dispatched
    /// destination. `None` iff the service has no destination arm.
    fn accept(&self, target_service: &str) -> Option<SshAdmission> {
        let destination = self.destination_for(target_service)?;
        Some(SshAdmission::Accepted {
            host_keys: read_host_keys(&self.host_keys_dir),
            destination,
        })
    }
}

/// Read the seat's sshd host public keys: every `ssh_host_*_key.pub` in
/// `dir`, sorted by file name, each first line reduced to `"<type> <base64>"`
/// (the trailing comment stripped — pin material only, no hostnames in the
/// wire frame). An unreadable dir or file degrades to fewer (or zero) keys
/// with a WARN: an EMPTY set makes the DIALER refuse pre-splice, which is the
/// honest failure for a mis-pointed dir.
///
/// Small local files, read per admission on an already-spawn-isolated path —
/// a blocking read here is microseconds and buys rotation-without-restart.
fn read_host_keys(dir: &Path) -> Vec<String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            tracing::warn!(
                target: "grants",
                dir = %dir.display(),
                error = %e,
                "ssh host-key dir unreadable; serving no pin material"
            );
            return Vec::new();
        }
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("ssh_host_") && n.ends_with("_key.pub"))
        })
        .collect();
    paths.sort();
    let mut keys = Vec::new();
    for path in paths {
        let line = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(
                    target: "grants",
                    path = %path.display(),
                    error = %e,
                    "ssh host public key unreadable; skipping"
                );
                continue;
            }
        };
        let mut parts = line.split_whitespace();
        match (parts.next(), parts.next()) {
            (Some(kind), Some(base64)) => keys.push(format!("{kind} {base64}")),
            _ => {
                tracing::warn!(
                    target: "grants",
                    path = %path.display(),
                    "ssh host public key malformed; skipping"
                );
            }
        }
    }
    keys
}

#[async_trait::async_trait]
impl SshHandler for KernelSshHandler {
    async fn admit(&self, peer: MeshId, set: AuthorizedSet, open: SshOpen) -> SshAdmission {
        // The dialer's stable name, resolved from the TLS-verified connection
        // through the seat's OWN installed snapshot — never from anything the
        // dialer asserts.
        let dialer = set.sole_device_uuid_of(&peer).map(str::to_owned);

        // Who holds the port is looked at BEFORE the verdict, because the verdict
        // spends the counted use (future/0284), and for every peer: `audit` lets
        // in whom it denies.
        let unverified = match (&self.port_owner, self.destination_for(&open.target_service)) {
            (Some(owner), Some(destination)) => {
                check_listeners(owner, destination.port()).await.err()
            }
            _ => None,
        };
        let verified = unverified.is_none();

        // Spawn-isolated for the reason `GrantEgressAuthorizer::verdict` gives
        // in full: `verify` commits its ledger spend inside `try_spend`, and a
        // dropped `JoinHandle` does not cancel a task. The mesh serve task can
        // be aborted with its connection at any await, so the spend must not
        // ride the caller's future. Every row, including the append await,
        // belongs to that same detached task (SC-Q04).
        let handler = self.clone();
        let (named, target_service) = (dialer.clone(), open.target_service.clone());
        match tokio::spawn(async move {
            handler
                .judge(peer, &set, named, &target_service, unverified)
                .await
        })
        .await
        {
            Ok(answered) => answered,
            Err(e) => {
                tracing::error!(
                    target: "grants",
                    error = %e,
                    "the ssh admission verdict task did not complete; refusing"
                );
                self.record_admission(
                    Verdict::Deny(DenyReason::LedgerUnavailable),
                    false,
                    // Never let in past a failed look, at `audit` either.
                    verified && self.plane.posture() == EnforcePosture::Audit,
                    dialer.unwrap_or_default(),
                    peer,
                    &open.target_service,
                )
                .await
            }
        }
    }

    fn retains(&self, peer: MeshId, set: &AuthorizedSet, target_service: &str, now: u64) -> bool {
        // The ADVISORY collapse, at the fourth surface the posture touches.
        // Without it `audit` is HARSHER than `on` here, an inversion: an
        // uncovered open is admitted advisory (its denial recorded), recorded
        // on the connection, and the next sweep tick would find it uncovered
        // and close the whole CONNECTION — covered streams included, and with
        // no row, since retention audits nothing — where `on` refuses only
        // the STREAM and the connection stands. Audit observes and never
        // enforces, the sweep included; the membership clause (kind-agnostic,
        // and first) still tears down a revoked peer, and posture is
        // startup-only, so nothing transitions mid-run. Collapsing HERE
        // rather than by skipping the `SshAdmitted` record keeps every parked
        // stream recorded and sweepable.
        if self.plane.posture() == EnforcePosture::Audit {
            return true;
        }
        // Posture `off` is NOT collapsed: admission computes the same verdict
        // at `off` and `on`, so a serving `off` seat holds admitted streams
        // and this clause sweeps them like any other. A seat with NO set
        // admits nothing (`covered_against` denies on an absent set) and so
        // has nothing to retain — the fail-closed direction, left as-is
        // rather than special-cased.
        let Some(dialer) = set.sole_device_uuid_of(&peer) else {
            // Membership loss is already the sweep's FIRST clause, so this is
            // belt-and-braces: a peer with no resolvable name retains nothing.
            return false;
        };
        self.plane.covered_against(
            &ClassOperation::SshAdmission {
                dialer,
                target_service,
            },
            set,
            now,
        )
    }

    async fn destination_confirmed(
        &self,
        peer: MeshId,
        destination: SocketAddr,
        ours: SocketAddr,
    ) -> bool {
        let Some(owner) = &self.port_owner else {
            return true;
        };
        match check_connection(owner, destination, ours).await {
            Ok(()) => true,
            Err(why) => {
                self.warn_unverified(&peer, &why, "dropping the connection before any byte");
                false
            }
        }
    }

    fn stream_closed(&self, peer: MeshId, info: SshStreamClosed) {
        self.record_stream_closed(peer, info);
    }
}

/// A verdict after a failed look at the port. A grant set (or the seat's first
/// owner) that lands between the coverage question and the verdict can turn it
/// into an Allow; the stream is refused all the same, and only that ordering
/// spends a use on it.
fn never_allowed(verdict: Verdict) -> Verdict {
    match verdict {
        Verdict::Allow { .. } => Verdict::Deny(DenyReason::TargetServiceUnverified),
        denied => denied,
    }
}

impl KernelSshHandler {
    /// The verdict on one open, and its row. `unverified` is what the look at the
    /// port found wrong.
    async fn judge(
        &self,
        peer: MeshId,
        set: &AuthorizedSet,
        dialer: Option<String>,
        target_service: &str,
        unverified: Option<Unverified>,
    ) -> SshAdmission {
        let advisory = self.plane.posture() == EnforcePosture::Audit;
        // One instant for the coverage question and the verdict: a grant whose
        // window opens between two clock reads would be spent on a refusal.
        let now = now_unix();
        // A failed look refuses at every posture: `audit` observes grant policy,
        // it does not vouch for a listener. Only a peer that a grant covers is
        // told so (at `audit`, everyone, since everyone would be let in); any
        // other goes on to the verdict and gets its reason, and learns nothing
        // about the port. Coverage asks neither the budget nor the set's age, so a
        // peer whose uses are spent reads this reason first, and its own once sshd
        // holds the port again.
        if let Some(why) = &unverified
            && (advisory
                || dialer.as_deref().is_some_and(|dialer| {
                    self.plane.covered_against(
                        &ClassOperation::SshAdmission {
                            dialer,
                            target_service,
                        },
                        set,
                        now,
                    )
                }))
        {
            self.warn_unverified(&peer, why, "refusing the stream; no use is spent");
            return self
                .record_admission(
                    Verdict::Deny(DenyReason::TargetServiceUnverified),
                    false,
                    // Enforced, so never recorded as advisory.
                    false,
                    dialer.unwrap_or_default(),
                    peer,
                    target_service,
                )
                .await;
        }
        // A peer whose endpoint the snapshot no longer binds is not a member,
        // which is a denial with its own reason rather than a missing grant.
        let Some(dialer) = dialer else {
            return self
                .record_admission(
                    Verdict::Deny(DenyReason::PeerNotMember),
                    false,
                    advisory,
                    String::new(),
                    peer,
                    target_service,
                )
                .await;
        };
        let (verdict, spent) = self
            .plane
            .verify_against_with_spend(
                &ClassOperation::SshAdmission {
                    dialer: &dialer,
                    target_service,
                },
                set,
                now,
            )
            .await;
        let verdict = match &unverified {
            Some(why) => {
                if matches!(verdict, Verdict::Allow { .. }) {
                    self.warn_unverified(&peer, why, "refusing a stream just granted");
                }
                never_allowed(verdict)
            }
            None => verdict,
        };
        self.record_admission(verdict, spent, advisory, dialer, peer, target_service)
            .await
    }

    /// Name what the look at the port found. For this seat's log alone: the peer
    /// and the audit chain get the reason, never a process id.
    fn warn_unverified(&self, peer: &MeshId, why: &Unverified, action: &str) {
        tracing::warn!(
            target: "grants",
            peer = %hex(peer),
            port = self.target_port,
            why = %why,
            "the SSH bridge's port is not known to be held by the sshd service; {action}"
        );
    }

    /// Audit the admission verdict and translate it for the mesh.
    ///
    /// `append_or_log` for the `GrantEgressAuthorizer::record` reason: the
    /// verdict is computed and any counted use already spent, so refusing on
    /// an audit-write failure would refuse a stream the seat authorized AND
    /// still have burned the budget.
    ///
    /// `spent` is the verdict's own spend report, from the set it judged —
    /// never a re-read of the live set after the ledger await (gortyn/4.6
    /// review F-38; `GrantEgressAuthorizer::record` has the scenario).
    async fn record_admission(
        &self,
        verdict: Verdict,
        spent: bool,
        advisory: bool,
        dialer: String,
        peer: MeshId,
        target_service: &str,
    ) -> SshAdmission {
        match verdict {
            Verdict::Allow { grant_id } => {
                self.audit
                    .append_or_log(proxenos_audit::build_event(
                        audit_proto::GrantAllowedPayload {
                            grant_id,
                            class: proxenos_grants::GrantClass::SshAdmission
                                .as_str()
                                .to_owned(),
                            enforcement_point: ADMISSION_POINT.to_owned(),
                            counted: spent,
                            advisory,
                            peer_device_uuid: dialer,
                            // gortyn/phase-6's approval fields stay ABSENT:
                            // admission never asks a human (decision 7).
                            ..Default::default()
                        },
                        None,
                        None,
                        None,
                        None,
                    ))
                    .await;
                match self.accept(target_service) {
                    Some(a) => a,
                    None => {
                        // Structurally unreachable: the closed TARGET_SERVICES
                        // vocabulary means verify_against cannot Allow an
                        // unknown service — but an invariant break refuses,
                        // never panics, and "no grant covers it" is the true
                        // statement about a service outside the vocabulary.
                        tracing::error!(
                            target: "grants",
                            target_service,
                            "ssh admission allowed a service with no destination arm; refusing"
                        );
                        SshAdmission::Refused {
                            reason: DenyReason::NoMatchingGrant.as_str().to_owned(),
                        }
                    }
                }
            }
            Verdict::Deny(reason) => {
                // See `grants::egress::record`: the stale-set row is one per
                // class per window here, an admission having no local sandbox;
                // the refusal below is every time.
                if reason != DenyReason::GrantSetStale
                    || self.plane.should_audit_stale_denial(
                        GrantClass::SshAdmission,
                        None,
                        now_unix(),
                    )
                {
                    self.audit
                        .append_or_log(proxenos_audit::build_event(
                            audit_proto::GrantDeniedPayload {
                                reason: reason.as_str().to_owned(),
                                class: GrantClass::SshAdmission.as_str().to_owned(),
                                enforcement_point: ADMISSION_POINT.to_owned(),
                                advisory,
                                peer_device_uuid: dialer,
                                // The `mesh.inference_denied` pair: the CLAIMED
                                // name beside the TLS-verified endpoint, so a
                                // denial is attributable even when the name did
                                // not resolve.
                                presenting_endpoint_id: hex(&peer),
                                // No refusal budget on this path: suppression accounting is the
                                // agent tenant's alone, and ABSENT says "not reported" rather
                                // than "none".
                                suppressed: None,
                                // gortyn/phase-6's approval fields stay ABSENT:
                                // admission never asks a human (decision 7).
                                ..Default::default()
                            },
                            None,
                            None,
                            None,
                            None,
                        ))
                        .await;
                }
                if advisory {
                    // The advisory collapse admits what it can actually
                    // serve: a service with no destination arm (denied above,
                    // recorded) has nowhere to splice — advisory observes
                    // policy, it cannot manufacture a destination.
                    match self.accept(target_service) {
                        Some(a) => a,
                        None => SshAdmission::Refused {
                            reason: reason.as_str().to_owned(),
                        },
                    }
                } else {
                    SshAdmission::Refused {
                        reason: reason.as_str().to_owned(),
                    }
                }
            }
        }
    }

    /// One spliced stream's flow record (gortyn/2.1 P2-5): the
    /// `ssh.stream_closed` row, serving side — direction `"served"`,
    /// all-`None` actors, the dialer attributed IN-PAYLOAD (the
    /// `grant.denied` doctrine: a foreign principal the actor columns
    /// cannot express). Metadata only, structurally: peers, direction,
    /// counts, duration, path — never content (PRD decision 1).
    ///
    /// Called from the mesh serving loop's drop guard — sync, possibly
    /// during task teardown — so it only enqueues onto the daemon-owned
    /// audit pump. Shutdown drains that pump before closing the store pool.
    fn record_stream_closed(&self, peer: MeshId, info: SshStreamClosed) {
        tracing::info!(
            target: "grants",
            peer = %hex(&peer),
            peer_device_uuid = %info.peer_device_uuid,
            target_service = %info.target_service,
            bytes_up = info.bytes_up,
            bytes_down = info.bytes_down,
            duration_ms = info.duration_ms,
            // `path_kind_str`, never `{:?}`: the seat's own `path_report` line
            // and the audit row two lines below both spell this value
            // lowercase, and one mapping is the point of that function.
            path_kind = %proxenos_mesh::path_kind_str(info.path_kind),
            clean = info.clean,
            "ssh_stream_closed"
        );
        let payload = audit_proto::SshStreamClosedPayload {
            peer_device_uuid: info.peer_device_uuid,
            direction: STREAM_DIRECTION_SERVED.to_owned(),
            target_service: info.target_service,
            bytes_up: info.bytes_up,
            bytes_down: info.bytes_down,
            duration_ms: info.duration_ms,
            path_kind: proxenos_mesh::path_kind_str(info.path_kind).to_owned(),
            clean: info.clean,
            // The serving seat never dials: dialed-rows-only by contract.
            dial_kind: String::new(),
        };
        self.flow_audit
            .record(payload, proxenos_kernel::ssh::SshDialActor::default());
    }
}

/// One close row handed from a synchronous drop guard to the daemon-owned
/// audit pump. The serving side passes all-`None` actors (a foreign principal
/// rides in-payload); the dialed side passes the LOCAL principal that drove
/// the dial — the egress branch's sandbox included (gortyn/5.3 P5-4).
struct FlowAuditRow {
    payload: audit_proto::SshStreamClosedPayload,
    actor: proxenos_kernel::ssh::SshDialActor,
}

/// Nonblocking, cloneable producer for SSH close-flow audit rows. Drop guards
/// only enqueue; the daemon owns and drains the one consumer before it closes
/// the shared store pool.
#[derive(Clone)]
pub(crate) struct FlowAuditSink {
    tx: tokio::sync::mpsc::UnboundedSender<FlowAuditRow>,
}

impl FlowAuditSink {
    fn record(
        &self,
        payload: audit_proto::SshStreamClosedPayload,
        actor: proxenos_kernel::ssh::SshDialActor,
    ) {
        if self.tx.send(FlowAuditRow { payload, actor }).is_err() {
            tracing::warn!(
                target: "grants",
                "ssh flow-audit pump stopped before a close row; traced only"
            );
        }
    }
}

/// Start the daemon-owned SSH flow-audit pump. Its unbounded channel is
/// deliberate: [`SshHandler::stream_closed`] is synchronous and runs from
/// `Drop`, where blocking is forbidden. The receiver drains until every
/// handler/guard producer is gone; main awaits that drain before pool close.
pub(crate) fn start_flow_audit(
    audit: Arc<dyn AuditLog>,
) -> (FlowAuditSink, tokio::task::JoinHandle<()>) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<FlowAuditRow>();
    let task = tokio::spawn(async move {
        while let Some(row) = rx.recv().await {
            audit
                .append_or_log(proxenos_audit::build_event(
                    row.payload,
                    row.actor.user,
                    row.actor.session,
                    None,
                    row.actor.sandbox,
                ))
                .await;
        }
        tracing::debug!(target: "grants", "ssh flow-audit pump stopped");
    });
    (FlowAuditSink { tx }, task)
}

/// Close the daemon's last producer and wait until every already-enqueued SSH
/// close row has finished appending. Call only after all connection tasks and
/// producer-owning kernel state have been dropped.
pub(crate) async fn drain_flow_audit(sink: FlowAuditSink, task: tokio::task::JoinHandle<()>) {
    drop(sink);
    if let Err(e) = task.await {
        tracing::error!(target: "grants", error = %e, "ssh flow-audit pump failed");
    }
}

/// Wall-clock unix seconds — the `grants`/`stoa`/`inference` helper.
fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// =============================================================================
// The dial side (gortyn/2.1 P2-2)
// =============================================================================

/// The outbound ssh seam: the kernel's
/// [`SshDialer`](proxenos_kernel::ssh::SshDialer) impl over the mesh
/// supervisor's [`proxenos_mesh::SshClient`], installed into
/// `Kernel::ssh_dialer` after mesh startup — the `MeshPeerAuditDialer`
/// pattern minus everything mint-shaped (no capability key exists anywhere
/// on an ssh dial). Wraps the returned raw stream in the dialed-direction
/// flow-audit close guard before handing it up, so every dialed stream's
/// life lands an `ssh.stream_closed` row (the P2-5 dialer half) no matter
/// how the 2.2 door's pump ends.
pub(crate) struct MeshSshDialer {
    client: proxenos_mesh::SshClient,
    flow_audit: FlowAuditSink,
}

impl MeshSshDialer {
    pub(crate) fn new(client: proxenos_mesh::SshClient, flow_audit: FlowAuditSink) -> Self {
        Self { client, flow_audit }
    }
}

#[async_trait::async_trait]
impl proxenos_kernel::ssh::SshDialer for MeshSshDialer {
    async fn open_ssh(
        &self,
        peer_device_uuid: String,
        target_service: String,
        actor: proxenos_kernel::ssh::SshDialActor,
        slot: Option<proxenos_sandbox::egress::MeshStreamSlot>,
    ) -> Result<proxenos_kernel::ssh::SshDialed, proxenos_kernel::ssh::SshDialError> {
        let client = self.client.clone();
        let dial_peer = peer_device_uuid.clone();
        let dial_service = target_service.clone();
        // The dialer-side dial clock starts BEFORE the enqueue: what the
        // tracing line reports as `dial_us` is the whole cost this seat
        // paid to obtain the admitted stream (queueing, the loop's
        // resolution, a warm open or a cold dial, the handshake).
        let dial_started = std::time::Instant::now();
        enqueue_then_guard_dial(
            async move {
                let enqueued = client.enqueue_open(dial_peer, dial_service).await?;
                Ok(async move { enqueued.wait().await })
            },
            self.flow_audit.clone(),
            peer_device_uuid,
            target_service,
            actor,
            slot,
            dial_started,
        )
        .await
    }
}

async fn enqueue_then_guard_dial<E, R>(
    enqueue: E,
    flow_audit: FlowAuditSink,
    peer_device_uuid: String,
    target_service: String,
    actor: proxenos_kernel::ssh::SshDialActor,
    slot: Option<proxenos_sandbox::egress::MeshStreamSlot>,
    dial_started: std::time::Instant,
) -> Result<proxenos_kernel::ssh::SshDialed, proxenos_kernel::ssh::SshDialError>
where
    E: std::future::Future<Output = Result<R, proxenos_mesh::MeshCallError>> + Send,
    R: std::future::Future<Output = Result<proxenos_mesh::SshDialed, proxenos_mesh::MeshCallError>>
        + Send
        + 'static,
{
    // Keep enqueue in THIS cancellable future. Only after the supervisor owns
    // Event::SshDial does the reply + guard construction move to the
    // detached-on-caller-drop task. This split is intentionally a helper (not
    // two careful statements at one call site) so the pre-enqueue cancellation
    // boundary has a direct discriminating test below. `slot` is a parameter of
    // THIS future until the enqueue lands, so a caller cancelled before it
    // releases its stream slot at once (gortyn/5.3 P5-7).
    let reply = enqueue.await.map_err(map_ssh_dial_error)?;
    guard_enqueued_dial_result(
        reply,
        flow_audit,
        peer_device_uuid,
        target_service,
        actor,
        slot,
        dial_started,
    )
    .await
}

async fn guard_enqueued_dial_result<F>(
    dial: F,
    flow_audit: FlowAuditSink,
    peer_device_uuid: String,
    target_service: String,
    actor: proxenos_kernel::ssh::SshDialActor,
    slot: Option<proxenos_sandbox::egress::MeshStreamSlot>,
    dial_started: std::time::Instant,
) -> Result<proxenos_kernel::ssh::SshDialed, proxenos_kernel::ssh::SshDialError>
where
    F: std::future::Future<Output = Result<proxenos_mesh::SshDialed, proxenos_mesh::MeshCallError>>
        + Send
        + 'static,
{
    // Event::SshDial is already enqueued, so the supervisor owns the mesh
    // operation. Isolate the matching receive + guard construction too:
    // canceling this caller drops the JoinHandle (which DETACHES, never
    // aborts, its task), so a later successful reply is wrapped before the
    // orphaned result is dropped. Without this boundary, cancellation drops
    // the oneshot receiver while the supervisor keeps dialing, and its
    // eventual raw SshDialed can disappear without this END's flow row.
    //
    // The stream slot rides the same task (gortyn/5.3 P5-7, the Codex
    // review's Q1): the dial's WORK holds it, never the caller — a failed
    // dial drops it with the task, an admitted one hands it to the guard, and
    // a cancelled caller's orphaned dial keeps it until its stream drops.
    match tokio::spawn(async move {
        let dialed = dial.await.map_err(map_ssh_dial_error)?;
        // Stamped here, not in Drop: `dial_us` is the dial's cost, not the
        // stream's lifetime (`duration_ms` starts below).
        let dial_us = u64::try_from(dial_started.elapsed().as_micros()).unwrap_or(u64::MAX);
        let dial_kind = if dialed.reused {
            DIAL_KIND_WARM
        } else {
            DIAL_KIND_COLD
        };
        let guard = DialedStreamGuard {
            inner: dialed.stream,
            flow_audit,
            peer_device_uuid,
            target_service,
            path_open: dialed.path_open,
            dial_kind,
            dial_us,
            actor,
            _slot: slot,
            bytes_up: 0,
            bytes_down: 0,
            started_at: std::time::SystemTime::now(),
            eof_seen: false,
            finished: false,
            errored: false,
        };
        Ok(proxenos_kernel::ssh::SshDialed {
            stream: Box::new(guard),
            host_keys: dialed.host_keys,
        })
    })
    .await
    {
        Ok(result) => result,
        Err(e) => {
            tracing::error!(
                target: "grants",
                error = %e,
                "the ssh dial guard task did not complete"
            );
            Err(proxenos_kernel::ssh::SshDialError::Unavailable(format!(
                "ssh dial task did not complete: {e}"
            )))
        }
    }
}

/// Map the mesh-layer call error onto the kernel ssh seam's vocabulary (the
/// `map_call_error` twin in `stoa.rs`). `Refused` carries the target's
/// append-only denial reason VERBATIM (future/0096). The mint-shaped
/// variants are structurally unreachable for an ssh dial — nothing on this
/// path mints — but map defensively rather than panic.
fn map_ssh_dial_error(e: proxenos_mesh::MeshCallError) -> proxenos_kernel::ssh::SshDialError {
    use proxenos_kernel::ssh::SshDialError;
    use proxenos_mesh::MeshCallError;
    match e {
        MeshCallError::UnknownPeer(device) => SshDialError::UnknownPeer(device),
        MeshCallError::Unreachable(_)
        | MeshCallError::SupervisorStopped
        | MeshCallError::SelfNotInSet
        | MeshCallError::NoCapabilityKey { .. } => SshDialError::Unavailable(e.to_string()),
        MeshCallError::Refused(reason) => SshDialError::Refused(reason),
        MeshCallError::Mint(_) | MeshCallError::Protocol(_) => {
            SshDialError::Protocol(e.to_string())
        }
    }
}

/// The dialed-direction flow-audit close guard (gortyn/2.1 P2-5, dialer
/// half): byte counts from the DIALER's point of view — write = `bytes_up`,
/// read = `bytes_down`, the SAME convention the serving side records
/// (`proxenos_mesh::ssh::SshStreamClosed`'s doc) — with the row emitted
/// exactly once on `Drop`, so the 2.2 door's pump ending ANY way (EOF,
/// error, abort) still lands the record.
///
/// `clean` is the dialed HALF of the serving side's meaning: the target's
/// EOF was read and no I/O error was observed. A one-ended wrapper can
/// attest exactly its own half — the serving side's `clean` (both pumps hit
/// EOF error-free) needs the splice loop, which lives on the target.
/// Dropping the stream before EOF is therefore not clean, deliberately.
///
/// `path_kind` is the OPEN-time read only: the conn stays with the mesh
/// registry (returning it here would leak a closeable handle past the
/// sweep), so the serving side's open+close combined read has no dialed
/// twin — a mid-stream path migration shows as `Mixed` only in the served
/// row.
struct DialedStreamGuard {
    inner: Box<dyn proxenos_ipc::MeshStream>,
    flow_audit: FlowAuditSink,
    peer_device_uuid: String,
    target_service: String,
    path_open: proxenos_ipc::PathKind,
    /// How this seat obtained the stream (`DIAL_KIND_WARM` / `_COLD`, from
    /// the mesh leg's `reused`): the row's `dial_kind` (gortyn/2.3 P2-13).
    dial_kind: &'static str,
    /// The dialer-side dial cost in microseconds (enqueue → admitted
    /// stream). Tracing-line telemetry ONLY — deliberately not an audit
    /// field (a performance datum has no place in the hash-chained record;
    /// the rigs time the same span themselves).
    dial_us: u64,
    /// The LOCAL principal that drove the dial, captured at construction —
    /// `Drop` has no context to read it from. The egress branch's sandbox
    /// rides here into the row's `actor_sandbox` (gortyn/5.3 P5-4); the host
    /// door's is `None`.
    actor: proxenos_kernel::ssh::SshDialActor,
    /// The egress branch's stream slot (gortyn/5.3 P5-7, `future/0165`), held
    /// for the stream's whole life and released by its `Drop`; `None` on the
    /// host door.
    _slot: Option<proxenos_sandbox::egress::MeshStreamSlot>,
    bytes_up: u64,
    bytes_down: u64,
    started_at: std::time::SystemTime,
    eof_seen: bool,
    /// Our own half is ended: the FIN went out.
    finished: bool,
    errored: bool,
}

impl tokio::io::AsyncRead for DialedStreamGuard {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        // `Box<dyn MeshStream>` is `Unpin`, so plain field access suffices.
        let this = self.get_mut();
        let pre = buf.filled().len();
        let had_capacity = buf.remaining() > 0;
        match std::pin::Pin::new(&mut this.inner).poll_read(cx, buf) {
            std::task::Poll::Ready(Ok(())) => {
                let n = buf.filled().len() - pre;
                if n == 0 && had_capacity {
                    this.eof_seen = true;
                } else {
                    this.bytes_down += n as u64;
                }
                std::task::Poll::Ready(Ok(()))
            }
            std::task::Poll::Ready(Err(e)) => {
                this.errored = true;
                std::task::Poll::Ready(Err(e))
            }
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }
}

impl tokio::io::AsyncWrite for DialedStreamGuard {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        data: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        match std::pin::Pin::new(&mut this.inner).poll_write(cx, data) {
            std::task::Poll::Ready(Ok(n)) => {
                this.bytes_up += n as u64;
                std::task::Poll::Ready(Ok(n))
            }
            std::task::Poll::Ready(Err(e)) => {
                this.errored = true;
                std::task::Poll::Ready(Err(e))
            }
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let this = self.get_mut();
        match std::pin::Pin::new(&mut this.inner).poll_flush(cx) {
            std::task::Poll::Ready(Err(e)) => {
                this.errored = true;
                std::task::Poll::Ready(Err(e))
            }
            other => other,
        }
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let this = self.get_mut();
        match std::pin::Pin::new(&mut this.inner).poll_shutdown(cx) {
            std::task::Poll::Ready(Err(e)) => {
                this.errored = true;
                std::task::Poll::Ready(Err(e))
            }
            std::task::Poll::Ready(Ok(())) => {
                this.finished = true;
                std::task::Poll::Ready(Ok(()))
            }
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }
}

impl Drop for DialedStreamGuard {
    fn drop(&mut self) {
        let clean = self.eof_seen && !self.errored;
        // A stream whose own half was never ended is cut. The host door's relay ends
        // every stream but the one whose capability is refused. One that is dropped
        // before its relay starts (a refusal, a stop of the daemon, a client or a
        // caller that is gone) is cut too: no byte of the client is on it yet. A
        // sandbox's stream is also cut when only the target's half is missing. A
        // plain drop would end it with a FIN, and what the target has not read
        // would stay in the window that the host's own SSH to it shares, with
        // this stream's slot free again (`future/0165`). Once the target's QUIC has
        // acknowledged our FIN and all bytes before it, only the stop for the other
        // direction still goes out, and the target's splice ends on that. Before
        // the fields drop, so before the slot does.
        if !self.finished || (self.actor.sandbox.is_some() && !clean) {
            self.inner.reset();
        }
        let duration_ms = proxenos_mesh::wall_ms(self.started_at);
        tracing::info!(
            target: "grants",
            peer_device_uuid = %self.peer_device_uuid,
            target_service = %self.target_service,
            bytes_up = self.bytes_up,
            bytes_down = self.bytes_down,
            duration_ms,
            path_kind = %proxenos_mesh::path_kind_str(self.path_open),
            dial_kind = self.dial_kind,
            dial_us = self.dial_us,
            clean,
            "ssh_stream_closed_dialed"
        );
        let payload = audit_proto::SshStreamClosedPayload {
            peer_device_uuid: std::mem::take(&mut self.peer_device_uuid),
            direction: STREAM_DIRECTION_DIALED.to_owned(),
            target_service: std::mem::take(&mut self.target_service),
            bytes_up: self.bytes_up,
            bytes_down: self.bytes_down,
            duration_ms,
            path_kind: proxenos_mesh::path_kind_str(self.path_open).to_owned(),
            clean,
            dial_kind: self.dial_kind.to_owned(),
        };
        self.flow_audit.record(payload, self.actor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh_listener::PortOwner;
    use proxenos_audit::{AuditEntry, AuditError, AuditEvent, AuditQuery, ChainVerification};
    use proxenos_grants::binding::{
        SIGN_KIND_SSHSIG, SIGN_KIND_USERAUTH, SshAdmissionBindingV1, SshSigningBindingV1,
    };
    use proxenos_grants::{Binding, GrantClass, GrantLedger, LedgerError, encode_binding};
    use proxenos_ipc::PlainMeshStream;
    use proxenos_mesh_cert::{
        CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1,
        GRANT_SSH_SIGNING_PROFILE_V1, GrantRecord, GrantRecordPayload, MeshRoot, VerifierPolicy,
        verify_grant_set,
    };
    use std::sync::{Mutex, RwLock};

    const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
    const DIALER: &str = "00000000-0000-4000-8000-00000000bee2";
    const USER: &str = "123e4567-e89b-12d3-a456-426614174000";
    const SERVICE: &str = "ssh";
    /// OpenSSH `SHA256:<43 base64 chars>` fingerprints — the grammar
    /// `check_fingerprint` enforces, down to the final sextet's two unused low
    /// bits being zero (hence the trailing `A`).
    const KEY_FP: &str = "SHA256:kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkA";
    const HOST_FP: &str = "SHA256:hhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhA";

    /// The `grants::egress` double, restated (the repo's
    /// duplicate-over-cross-module-test-deps convention).
    #[derive(Default)]
    struct RecordingAudit(Mutex<Vec<AuditEvent>>);

    #[derive(Debug, PartialEq)]
    enum TraceValue {
        U64(u64),
        Bool(bool),
        Str(String),
        Debug(String),
    }

    #[derive(Debug)]
    struct CapturedTraceEvent {
        target: String,
        level: String,
        fields: std::collections::BTreeMap<String, TraceValue>,
    }

    #[derive(Clone)]
    struct CaptureTraceLayer(Arc<Mutex<Vec<CapturedTraceEvent>>>);

    struct TraceVisitor(std::collections::BTreeMap<String, TraceValue>);

    impl tracing::field::Visit for TraceVisitor {
        fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
            self.0
                .insert(field.name().to_owned(), TraceValue::U64(value));
        }

        fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
            self.0
                .insert(field.name().to_owned(), TraceValue::Bool(value));
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0
                .insert(field.name().to_owned(), TraceValue::Str(value.to_owned()));
        }

        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.insert(
                field.name().to_owned(),
                TraceValue::Debug(format!("{value:?}")),
            );
        }
    }

    impl<S> tracing_subscriber::Layer<S> for CaptureTraceLayer
    where
        S: tracing::Subscriber,
    {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _context: tracing_subscriber::layer::Context<'_, S>,
        ) {
            let mut visitor = TraceVisitor(Default::default());
            event.record(&mut visitor);
            self.0.lock().unwrap().push(CapturedTraceEvent {
                target: event.metadata().target().to_owned(),
                level: event.metadata().level().to_string(),
                fields: visitor.0,
            });
        }
    }

    fn trace_text(value: Option<&TraceValue>) -> Option<&str> {
        match value {
            Some(TraceValue::Str(value) | TraceValue::Debug(value)) => Some(value),
            _ => None,
        }
    }

    impl RecordingAudit {
        fn kinds(&self) -> Vec<String> {
            self.0
                .lock()
                .unwrap()
                .iter()
                .map(|e| e.kind.clone())
                .collect()
        }

        fn sole<P: proxenos_audit::AuditPayload + Default>(&self) -> P {
            let events = self.0.lock().unwrap();
            let [event] = events.as_slice() else {
                // The kinds are read from the guard we already hold, NOT
                // through `self.kinds()`: `std::sync::Mutex` is not
                // reentrant, so the obvious spelling DEADLOCKS on exactly the
                // path this message exists for — a wrong-row-count failure
                // would hang the binary until the runner killed it instead of
                // naming what it found. Found by a gortyn/4.2 splice whose
                // predicted red was a zero-row assertion (the first caller to
                // reach this arm with an EMPTY log).
                let kinds: Vec<_> = events.iter().map(|e| e.kind.clone()).collect();
                panic!("expected exactly one audit row, got {kinds:?}");
            };
            assert_eq!(event.kind, P::KIND, "wrong kind appended");
            assert!(
                event.actor_user.is_none()
                    && event.actor_session.is_none()
                    && event.actor_task.is_none()
                    && event.actor_sandbox.is_none(),
                "verdict rows carry ALL-None actors; attribution is in-payload"
            );
            P::decode(event.payload.as_slice()).expect("decode payload")
        }

        /// The dialed-direction twin of [`sole`]: exactly one row, the
        /// expected kind, and the LOCAL-principal actor columns the dialed
        /// row carries (P2-5's dialer half; the egress branch's sandbox,
        /// gortyn/5.3 P5-4) — `sole`'s all-`None` assertion would reject
        /// exactly the rows this accessor exists for.
        fn sole_with_actors<P: proxenos_audit::AuditPayload + Default>(
            &self,
            actor: proxenos_kernel::ssh::SshDialActor,
        ) -> P {
            let events = self.0.lock().unwrap();
            let [event] = events.as_slice() else {
                // Same non-reentrancy trap as `sole`'s.
                let kinds: Vec<_> = events.iter().map(|e| e.kind.clone()).collect();
                panic!("expected exactly one audit row, got {kinds:?}");
            };
            assert_eq!(event.kind, P::KIND, "wrong kind appended");
            assert_eq!(
                event.actor_user, actor.user,
                "the dialing principal's user rides the actor column"
            );
            assert_eq!(
                event.actor_session, actor.session,
                "the dialing session rides the actor column"
            );
            assert_eq!(
                event.actor_sandbox, actor.sandbox,
                "the dialing sandbox rides the actor column; the host door's is NULL"
            );
            assert!(event.actor_task.is_none(), "no task attribution on a dial");
            P::decode(event.payload.as_slice()).expect("decode payload")
        }
    }

    #[async_trait::async_trait]
    impl AuditLog for RecordingAudit {
        async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
            self.0.lock().unwrap().push(event);
            Err(AuditError::ChainBroken(0)) // never read; `append_or_log` discards it
        }
        async fn query(&self, _: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
            Ok(vec![])
        }
        async fn verify_chain(&self, _: bool) -> Result<ChainVerification, AuditError> {
            unreachable!("the handler never verifies the chain")
        }
    }

    #[derive(Default)]
    struct BudgetLedger(Mutex<std::collections::HashMap<String, u32>>);

    #[async_trait::async_trait]
    impl GrantLedger for BudgetLedger {
        async fn try_spend(
            &self,
            grant_id: &str,
            limit: u32,
            _: u64,
            _: u64,
        ) -> Result<bool, LedgerError> {
            let mut spent = self.0.lock().unwrap();
            let used = spent.entry(grant_id.to_owned()).or_insert(0);
            if *used >= limit {
                return Ok(false);
            }
            *used += 1;
            Ok(true)
        }
    }

    fn endpoint(n: u8) -> [u8; 32] {
        let mut id = [0u8; 32];
        id[0] = n;
        id
    }

    /// A port whose holder is scripted: `Some` is what a look finds wrong.
    #[derive(Default)]
    struct ScriptedPort {
        wrong: Mutex<Option<Unverified>>,
        asked: Mutex<Vec<String>>,
    }

    impl ScriptedPort {
        fn answer(&self, question: String) -> Result<(), Unverified> {
            self.asked.lock().unwrap().push(question);
            self.wrong.lock().unwrap().clone().map_or(Ok(()), Err)
        }
    }

    impl PortOwner for ScriptedPort {
        fn listeners(&self, port: u16) -> Result<(), Unverified> {
            self.answer(format!("listeners {port}"))
        }

        fn connection(&self, destination: SocketAddr, ours: SocketAddr) -> Result<(), Unverified> {
            self.answer(format!("connection {ours} to {destination}"))
        }
    }

    const STRANGER: Unverified = Unverified::OtherOwner { found: 7, sshd: 9 };

    struct Rig {
        handler: KernelSshHandler,
        audit: Arc<RecordingAudit>,
        plane: Arc<GrantPlane>,
        set: AuthorizedSet,
        root: MeshRoot,
        /// The rig's fake `/etc/ssh`: one ed25519 host public key (plus a
        /// decoy the name filter must skip), so every acceptance carries
        /// real-shaped pin material.
        _keys: tempfile::TempDir,
    }

    /// The pin line every rig acceptance serves (comment already stripped
    /// by the reader).
    const RIG_HOST_KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIRigKey";

    /// Unwrap an acceptance into its bridge halves.
    fn accepted(a: SshAdmission) -> (Vec<String>, std::net::SocketAddr) {
        match a {
            SshAdmission::Accepted {
                host_keys,
                destination,
            } => (host_keys, destination),
            other => panic!("expected acceptance, got {other:?}"),
        }
    }

    /// The rig's two members. The dialer has a capability key; `seat_keyed`
    /// says whether this seat has one.
    fn membership(root: &MeshRoot, seat_keyed: bool) -> AuthorizedSet {
        let certs: Vec<_> = [(SEAT, seat_keyed), (DIALER, true)]
            .iter()
            .enumerate()
            .map(|(i, (dev, keyed))| {
                root.mint(CertPayload {
                    format_version: 0,
                    endpoint_id: endpoint((i + 1) as u8).to_vec(),
                    device_uuid: (*dev).to_owned(),
                    role: String::new(),
                    allowed_routes: vec![],
                    chain_depth: 1,
                    not_after_unix: now_unix() + 86_400,
                    capability_pubkey: if *keyed {
                        proxenos_mesh_cert::CapabilityKey::generate()
                            .public_bytes()
                            .to_vec()
                    } else {
                        vec![]
                    },
                    transport_key_kind: 0,
                    not_before_unix: now_unix() - 86_400,
                    key_provenance: 0,
                    issuer_key_sec1: vec![],
                    user_id: String::new(),
                })
                .expect("mint cert")
            })
            .collect();
        AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).expect("sign snapshot"),
            &root.root_public_sec1(),
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .expect("snapshot")
    }

    impl Rig {
        fn new(posture: EnforcePosture) -> Self {
            Self::with_ledger(posture, Arc::new(BudgetLedger::default()))
        }

        fn with_ledger(posture: EnforcePosture, ledger: Arc<dyn GrantLedger>) -> Self {
            let root = MeshRoot::generate();
            let set = membership(&root, true);
            let plane = Arc::new(GrantPlane::new(
                ledger,
                Arc::new(RwLock::new(set.clone())),
                endpoint(1),
                Some(proxenos_types::UserId(USER.parse().expect("fixture uuid"))),
                proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
                posture,
            ));
            let audit = Arc::new(RecordingAudit::default());
            let (flow_audit, _flow_audit_task) = start_flow_audit(audit.clone());
            let keys = tempfile::tempdir().expect("keys dir");
            std::fs::write(
                keys.path().join("ssh_host_ed25519_key.pub"),
                format!("{RIG_HOST_KEY} root@rig\n"),
            )
            .expect("write host key");
            // The decoys: matched files are `ssh_host_*_key.pub` ONLY — a
            // stray private half (`ssh_host_*_key`, no `.pub`) and an
            // unrelated `*_key.pub` are never read. Both carry a line the
            // served-key grammar would ACCEPT, so only the filename filter
            // (both halves of its conjunction) keeps them out of the
            // acceptance — a decoy with junk content proves nothing.
            std::fs::write(
                keys.path().join("ssh_host_ed25519_key"),
                "ssh-ed25519 AAAADecoyPrivateHalf decoy\n",
            )
            .expect("write decoy");
            std::fs::write(
                keys.path().join("spare_key.pub"),
                "ssh-ed25519 AAAADecoySpare decoy\n",
            )
            .expect("write decoy");
            Self {
                handler: KernelSshHandler::new(
                    plane.clone(),
                    audit.clone(),
                    flow_audit,
                    keys.path().to_path_buf(),
                    22,
                    None,
                ),
                audit,
                plane,
                set,
                root,
                _keys: keys,
            }
        }

        /// Put a scripted holder on the port, with `wrong` as what a look finds.
        fn port_held(&mut self, wrong: Option<Unverified>) -> Arc<ScriptedPort> {
            let port = Arc::new(ScriptedPort {
                wrong: Mutex::new(wrong),
                ..Default::default()
            });
            self.handler.port_owner = Some(PortCheck::new(port.clone()));
            port
        }

        /// Install one `ssh-admission` grant admitting DIALER for SERVICE.
        fn grant(&self, use_count: Option<u32>) {
            self.grant_at(1, use_count);
        }

        /// [`Self::grant`], in a set of sequence `seq` — the handle for
        /// replacing the set while a verdict is in flight.
        fn grant_at(&self, seq: u64, use_count: Option<u32>) {
            let binding = encode_binding(&Binding::SshAdmissionV1(SshAdmissionBindingV1 {
                dialer_device_uuids: vec![DIALER.into()],
                target_services: vec![SERVICE.into()],
            }))
            .expect("fixture binding");
            let record = self
                .root
                .mint_grant_record(
                    GRANT_SSH_ADMISSION_PROFILE_V1,
                    GrantRecordPayload {
                        format_version: GRANT_SSH_ADMISSION_PROFILE_V1.format_version(),
                        grant_id: "g-ssh".to_owned(),
                        subject_user: USER.into(),
                        seat_device_uuid: SEAT.into(),
                        class: GrantClass::SshAdmission.discriminant(),
                        binding,
                        not_before_unix: now_unix() - 60,
                        expires_at_unix: now_unix() + 3600,
                        use_count,
                        human_in_loop: false,
                    },
                )
                .expect("mint record");
            self.install_at(seq, record);
        }

        /// Install one uncounted `ssh-signing` grant carrying `binding`.
        fn signing_grant(&self, binding: SshSigningBindingV1) {
            self.signing_grant_counted(binding, None);
        }

        /// Install one `ssh-signing` grant carrying `binding` and `use_count`.
        fn signing_grant_counted(&self, binding: SshSigningBindingV1, use_count: Option<u32>) {
            self.signing_record(binding, use_count, false);
        }

        /// Install one `ssh-signing` ALLOWANCE — a `human_in_loop` record —
        /// carrying `binding` (gortyn/phase-6).
        fn signing_allowance(&self, binding: SshSigningBindingV1, use_count: Option<u32>) {
            self.signing_record(binding, use_count, true);
        }

        fn signing_record(
            &self,
            binding: SshSigningBindingV1,
            use_count: Option<u32>,
            human_in_loop: bool,
        ) {
            let record = self
                .root
                .mint_grant_record(
                    GRANT_SSH_SIGNING_PROFILE_V1,
                    GrantRecordPayload {
                        format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                        grant_id: "g-sign".to_owned(),
                        subject_user: USER.into(),
                        seat_device_uuid: SEAT.into(),
                        class: GrantClass::SshSigning.discriminant(),
                        binding: encode_binding(&Binding::SshSigningV1(binding))
                            .expect("fixture binding"),
                        not_before_unix: now_unix() - 60,
                        expires_at_unix: now_unix() + 3600,
                        use_count,
                        human_in_loop,
                    },
                )
                .expect("mint record");
            self.install(record);
        }

        /// Sign `record` into a seq-1 set and install it.
        fn install(&self, record: GrantRecord) {
            self.install_at(1, record);
        }

        /// Sign `record` into a seq-`seq` set and install it.
        fn install_at(&self, seq: u64, record: GrantRecord) {
            let signed = self
                .root
                .sign_grant_set(
                    GRANT_SET_PROFILE_V1,
                    seq,
                    now_unix(),
                    None,
                    None,
                    vec![record],
                )
                .expect("sign set");
            self.plane.install_if_greater(
                verify_grant_set(&signed, &self.root.root_public_sec1(), SEAT).expect("verify set"),
            );
        }

        async fn admit(&self) -> SshAdmission {
            self.admit_from(endpoint(2)).await
        }

        async fn admit_from(&self, peer: MeshId) -> SshAdmission {
            self.handler
                .admit(
                    peer,
                    self.set.clone(),
                    SshOpen {
                        target_service: SERVICE.into(),
                    },
                )
                .await
        }

        fn retains(&self) -> bool {
            self.handler
                .retains(endpoint(2), &self.set, SERVICE, now_unix())
        }

        /// Ask the signing point about `KEY_FP` as the LOCAL door does: the
        /// live membership handle, no presented endpoint, no refusal budget.
        async fn sign(&self, requester: Requester<'_>, kind: SignKind<'_>) -> SigningVerdict {
            let audit: Arc<dyn AuditLog> = self.audit.clone();
            signing_verdict(
                &self.plane,
                &audit,
                &tokio_util::task::TaskTracker::new(),
                SigningRequest {
                    key_fp: KEY_FP,
                    requester,
                    kind,
                    now: now_unix(),
                    set: None,
                    presenting_endpoint_id: String::new(),
                    budget: None,
                    denial_request: None,
                    sandbox: None,
                },
            )
            .await
            .verdict
        }

        /// Ask the signing point as the `proxenos/ssh-agent/1` KEY-HOLDING SEAT
        /// does: a per-request membership snapshot, the presenting endpoint,
        /// and a peer requester — so the posture short-circuits are
        /// unreachable (gortyn/4.2, decision 4).
        async fn sign_over_the_mesh(
            &self,
            peer: MeshId,
            requester: Requester<'_>,
            kind: SignKind<'_>,
        ) -> SigningDecision {
            let audit: Arc<dyn AuditLog> = self.audit.clone();
            signing_verdict(
                &self.plane,
                &audit,
                &tokio_util::task::TaskTracker::new(),
                SigningRequest {
                    key_fp: KEY_FP,
                    requester,
                    kind,
                    now: now_unix(),
                    set: Some(self.set.clone()),
                    presenting_endpoint_id: hex(&peer),
                    budget: None,
                    denial_request: None,
                    sandbox: None,
                },
            )
            .await
        }
    }

    /// A `userauth` binding covering `KEY_FP` for the named requesters, any
    /// remote user, and any PROVED destination.
    fn userauth_binding(allow_self: bool, peers: Vec<String>) -> SshSigningBindingV1 {
        SshSigningBindingV1 {
            allow_self_requester: allow_self,
            requester_device_uuids: peers,
            key_fingerprints: vec![KEY_FP.into()],
            kinds: vec![SIGN_KIND_USERAUTH.into()],
            any_user: true,
            users: vec![],
            any_destination: true,
            dest_hostkey_fingerprints: vec![],
            allow_unbound_destination: false,
            sshsig_namespaces: vec![],
        }
    }

    /// A userauth request against a destination the client PROVED.
    fn userauth(dest_hostkey_fp: Option<&str>) -> SignKind<'_> {
        SignKind::Userauth {
            user: "git",
            dest_hostkey_fp,
        }
    }

    #[tokio::test]
    async fn an_armed_seat_with_no_set_refuses_admission_and_records_it() {
        let rig = Rig::new(EnforcePosture::On);
        assert_eq!(
            rig.admit().await,
            SshAdmission::Refused {
                reason: "no_grant_set".into()
            }
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.reason, "no_grant_set");
        assert_eq!(row.class, "ssh-admission");
        assert_eq!(row.enforcement_point, ADMISSION_POINT);
        assert!(!row.advisory);
        assert_eq!(
            row.peer_device_uuid, DIALER,
            "the dialer is resolved from the TLS-verified connection through \
             the seat's OWN snapshot, never from anything the dialer asserts"
        );
        assert_eq!(
            row.presenting_endpoint_id,
            hex(&endpoint(2)),
            "the mesh.inference_denied pair: claimed name beside verified endpoint"
        );
    }

    #[tokio::test]
    async fn a_peer_the_snapshot_does_not_bind_refuses_peer_not_member() {
        let rig = Rig::new(EnforcePosture::On);
        rig.grant(None);
        let verdict = rig
            .handler
            .admit(
                // An endpoint no cert in the snapshot binds.
                endpoint(9),
                rig.set.clone(),
                SshOpen {
                    target_service: SERVICE.into(),
                },
            )
            .await;
        assert_eq!(
            verdict,
            SshAdmission::Refused {
                reason: "peer_not_member".into()
            },
            "a non-member is denied by its own reason, not as a missing grant"
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.peer_device_uuid, "", "no name resolved to record");
        assert_eq!(row.presenting_endpoint_id, hex(&endpoint(9)));
    }

    #[tokio::test]
    async fn an_audit_posture_admits_and_records_the_denial_as_advisory() {
        let rig = Rig::new(EnforcePosture::Audit);
        accepted(rig.admit().await);
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert!(row.advisory);
    }

    /// future/0284: a stranger on the port refuses a covered dial with its own
    /// reason BEFORE the counted use is spent, and the log says who holds it. The
    /// one use is still there for the next dial, once sshd is back.
    #[tokio::test]
    async fn a_stranger_on_the_port_refuses_before_the_use_is_spent() {
        use tracing_subscriber::layer::SubscriberExt as _;
        let mut rig = Rig::new(EnforcePosture::On);
        rig.grant(Some(1));
        let port = rig.port_held(Some(STRANGER));
        let traces = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(CaptureTraceLayer(traces.clone()));
        let refused = {
            let _traced = tracing::subscriber::set_default(subscriber);
            rig.admit().await
        };
        assert_eq!(
            refused,
            SshAdmission::Refused {
                reason: "target_service_unverified".into()
            }
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.reason, "target_service_unverified");
        assert_eq!(row.enforcement_point, ADMISSION_POINT);
        assert_eq!(row.peer_device_uuid, DIALER);
        assert!(!row.advisory);
        let warned = traces.lock().unwrap().iter().any(|event| {
            event.level == "WARN"
                && trace_text(event.fields.get("why"))
                    == Some("process 7 holds the port, and the sshd service is process 9")
        });
        assert!(warned, "the log names the holder: {traces:?}");

        rig.audit.0.lock().unwrap().clear();
        *port.wrong.lock().unwrap() = None;
        accepted(rig.admit().await);
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert!(row.counted, "the one use was still there");
        assert_eq!(
            *port.asked.lock().unwrap(),
            ["listeners 22", "listeners 22"]
        );
    }

    /// A peer that no grant covers, or that the snapshot binds to no name, gets
    /// the refusal it gets today: it learns nothing about who holds the port.
    #[tokio::test]
    async fn an_uncovered_peer_is_not_told_about_the_port() {
        for posture in [EnforcePosture::On, EnforcePosture::Off] {
            for (peer, reason) in [
                (endpoint(2), "no_grant_set"),
                (endpoint(9), "peer_not_member"),
            ] {
                let mut rig = Rig::new(posture);
                rig.port_held(Some(STRANGER));
                assert_eq!(
                    rig.admit_from(peer).await,
                    SshAdmission::Refused {
                        reason: reason.into()
                    },
                    "{posture:?}"
                );
                let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
                assert_eq!(row.reason, reason, "{posture:?}");
            }
        }
    }

    /// `audit` observes grant policy; it does not vouch for a listener, also not
    /// for a peer that the snapshot binds to no name. The refusal is enforced, so
    /// its row is not advisory.
    #[tokio::test]
    async fn an_audit_posture_still_refuses_a_stranger_on_the_port() {
        for (peer, name) in [(endpoint(2), DIALER), (endpoint(9), "")] {
            let mut rig = Rig::new(EnforcePosture::Audit);
            rig.port_held(Some(Unverified::NotRunning));
            assert_eq!(
                rig.admit_from(peer).await,
                SshAdmission::Refused {
                    reason: "target_service_unverified".into()
                },
                "{name:?}"
            );
            let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
            assert_eq!(row.reason, "target_service_unverified", "{name:?}");
            assert_eq!(row.peer_device_uuid, name);
            assert!(!row.advisory, "{name:?}: nothing went ahead");
        }
    }

    /// An audit log whose append waits until it is released.
    struct HeldAudit {
        rows: Arc<RecordingAudit>,
        entered: tokio::sync::Notify,
        release: tokio::sync::Notify,
    }

    #[async_trait::async_trait]
    impl AuditLog for HeldAudit {
        async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
            self.entered.notify_one();
            self.release.notified().await;
            self.rows.append(event).await
        }
        async fn query(&self, query: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
            self.rows.query(query).await
        }
        async fn verify_chain(&self, fast: bool) -> Result<ChainVerification, AuditError> {
            self.rows.verify_chain(fast).await
        }
    }

    /// SC-Q04 for the refusal of a port that is not sshd's: the dialer can be gone
    /// while the row is written, and the row is written all the same.
    #[tokio::test]
    async fn a_cancelled_caller_keeps_the_row_of_a_stranger_on_the_port() {
        let mut rig = Rig::new(EnforcePosture::On);
        rig.grant(Some(1));
        rig.port_held(Some(STRANGER));
        let held = Arc::new(HeldAudit {
            rows: rig.audit.clone(),
            entered: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
        });
        rig.handler.audit = held.clone();
        let rig = Arc::new(rig);
        let owners = Arc::strong_count(&rig.plane);
        let asking = rig.clone();
        let caller = tokio::spawn(async move { asking.admit().await });
        let patience = std::time::Duration::from_secs(5);
        tokio::time::timeout(patience, held.entered.notified())
            .await
            .expect("the refusal reaches its row");
        caller.abort();
        assert!(caller.await.unwrap_err().is_cancelled());
        held.release.notify_one();
        tokio::time::timeout(patience, async {
            while Arc::strong_count(&rig.plane) != owners {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the detached refusal completes");
        assert_eq!(rig.audit.kinds(), vec!["grant.denied"]);
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.reason, "target_service_unverified");
    }

    /// After a failed look no verdict lets a stream in, and a denial keeps its
    /// own reason.
    #[test]
    fn a_failed_look_turns_an_allow_into_a_refusal_and_keeps_a_denial() {
        assert_eq!(
            never_allowed(Verdict::Allow {
                grant_id: "g-ssh".into()
            }),
            Verdict::Deny(DenyReason::TargetServiceUnverified)
        );
        assert_eq!(
            never_allowed(Verdict::Deny(DenyReason::NoMatchingGrant)),
            Verdict::Deny(DenyReason::NoMatchingGrant)
        );
    }

    /// The second look is asked about the very connection it is handed, and its
    /// answer is the handler's. Without a service to ask, every connection stands.
    #[tokio::test]
    async fn the_connection_is_confirmed_by_whoever_holds_its_other_end() {
        let mut rig = Rig::new(EnforcePosture::On);
        let (to, from) = (
            SocketAddr::from(([127, 0, 0, 1], 22)),
            SocketAddr::from(([127, 0, 0, 1], 50000)),
        );
        let confirmed = async |rig: &Rig| {
            rig.handler
                .destination_confirmed(endpoint(2), to, from)
                .await
        };
        assert!(confirmed(&rig).await, "nothing to ask on this platform");
        let port = rig.port_held(None);
        assert!(confirmed(&rig).await);
        *port.wrong.lock().unwrap() = Some(STRANGER);
        assert!(!confirmed(&rig).await);
        assert_eq!(
            *port.asked.lock().unwrap(),
            ["connection 127.0.0.1:50000 to 127.0.0.1:22"; 2]
        );
    }

    /// The serving-side flow-audit row (gortyn/2.1 P2-5): `stream_closed`
    /// lands `ssh.stream_closed` with direction "served", every payload
    /// field carried through, the path kind in the `path_report` string
    /// vocabulary, and — the `RecordingAudit::sole` assertion — all-`None`
    /// actor columns with the dialer attributed in-payload (the
    /// `grant.denied` doctrine; the dialing seat's actor-column variant is
    /// P2-2's).
    #[tokio::test]
    async fn a_stream_close_report_lands_the_flow_audit_row() {
        let rig = Rig::new(EnforcePosture::On);
        rig.handler.stream_closed(
            endpoint(2),
            SshStreamClosed {
                target_service: SERVICE.into(),
                peer_device_uuid: DIALER.into(),
                bytes_up: 42,
                bytes_down: 7,
                duration_ms: 1234,
                path_kind: proxenos_ipc::PathKind::Direct,
                clean: true,
            },
        );
        // The append is pumped off the sync drop-guard path; await its
        // arrival rather than asserting immediately.
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while rig.audit.kinds().is_empty() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the flow-audit row arrives");
        let row: audit_proto::SshStreamClosedPayload = rig.audit.sole();
        assert_eq!(row.peer_device_uuid, DIALER);
        assert_eq!(row.direction, "served");
        assert_eq!(row.target_service, SERVICE);
        assert_eq!(row.bytes_up, 42);
        assert_eq!(row.bytes_down, 7);
        assert_eq!(row.duration_ms, 1234);
        assert_eq!(row.path_kind, "direct", "the path_report string vocabulary");
        assert!(row.clean);
        assert_eq!(row.dial_kind, "", "a served row never carries a dial kind");
    }

    /// The advisory collapse admits only what it can actually serve: a
    /// service with no destination arm has nowhere to splice, so even
    /// `audit` posture refuses it (the denial is recorded either way).
    /// Advisory observes policy — it cannot manufacture a destination.
    #[tokio::test]
    async fn an_advisory_admission_of_an_unknown_service_still_refuses() {
        let rig = Rig::new(EnforcePosture::Audit);
        let verdict = rig
            .handler
            .admit(
                endpoint(2),
                rig.set.clone(),
                SshOpen {
                    target_service: "telnet".into(),
                },
            )
            .await;
        assert_eq!(
            verdict,
            SshAdmission::Refused {
                reason: "no_grant_set".into()
            },
            "no destination arm exists for the service, so advisory cannot admit it"
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert!(row.advisory, "the denial is still recorded as advisory");
    }

    #[tokio::test]
    async fn a_covering_grant_admits_and_records_the_grant_id() {
        let rig = Rig::new(EnforcePosture::On);
        rig.grant(None);
        let (host_keys, destination) = accepted(rig.admit().await);
        assert_eq!(
            host_keys,
            vec![RIG_HOST_KEY.to_string()],
            "the acceptance serves the .pub pin material, comment stripped, decoy skipped"
        );
        assert_eq!(
            destination,
            std::net::SocketAddr::from(([127, 0, 0, 1], 22)),
            "the \"ssh\" service dispatches to the loopback sshd"
        );
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert_eq!(row.grant_id, "g-ssh");
        assert_eq!(row.class, "ssh-admission");
        assert_eq!(row.enforcement_point, ADMISSION_POINT);
        assert_eq!(row.peer_device_uuid, DIALER);
        assert!(!row.counted);
    }

    /// `counted` on the allowed row names THIS grant's budget, not any
    /// budget in the set (sweep-driven pin: `==` -> `!=` on the grant-id
    /// match survived with only uncounted fixtures).
    #[tokio::test]
    async fn a_counted_admission_grant_records_counted_true() {
        let rig = Rig::new(EnforcePosture::On);
        rig.grant(Some(1));
        accepted(rig.admit().await);
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert_eq!(row.grant_id, "g-ssh");
        assert!(row.counted, "a count-of-1 grant is recorded as counted");
    }

    /// A ledger that parks every spend until released — the window in which
    /// a newer grant set can land between a verdict and its row.
    #[derive(Default)]
    struct HeldLedger {
        entered: tokio::sync::Notify,
        release: tokio::sync::Notify,
        spent: std::sync::atomic::AtomicUsize,
    }

    #[async_trait::async_trait]
    impl GrantLedger for HeldLedger {
        async fn try_spend(&self, _: &str, _: u32, _: u64, _: u64) -> Result<bool, LedgerError> {
            self.entered.notify_one();
            self.release.notified().await;
            self.spent.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(true)
        }
    }

    /// SC-Q04: the caller may disappear during a committed spend. The row
    /// must outlive it along with the verdict, rather than await a dead caller.
    #[tokio::test]
    async fn a_cancelled_admission_caller_keeps_the_completed_spends_row() {
        let ledger = Arc::new(HeldLedger::default());
        let rig = Arc::new(Rig::with_ledger(EnforcePosture::On, ledger.clone()));
        rig.grant(Some(1));
        let owners = Arc::strong_count(&rig.plane);
        let asking = rig.clone();
        let caller = tokio::spawn(async move { asking.admit().await });
        tokio::time::timeout(std::time::Duration::from_secs(5), ledger.entered.notified())
            .await
            .expect("the verdict reaches its spend");
        assert_eq!(Arc::strong_count(&rig.plane), owners + 1);
        caller.abort();
        assert!(caller.await.unwrap_err().is_cancelled());
        ledger.release.notify_one();
        // Wait for the detached work to finish, not merely for an audit
        // callback to start. This also fails promptly if no row is written.
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while Arc::strong_count(&rig.plane) != owners {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the detached verdict and row complete");
        assert_eq!(ledger.spent.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(rig.audit.kinds(), vec!["grant.allowed"]);
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert_eq!(row.grant_id, "g-ssh");
        assert_eq!(row.enforcement_point, ADMISSION_POINT);
        assert!(row.counted);
        assert!(!row.advisory);
        assert_eq!(row.peer_device_uuid, DIALER);
    }

    /// **gortyn/4.6 review F-38** (pre-existing on main). `counted` is the
    /// VERDICT's spend, from the set it judged. A newer set landing during the
    /// ledger await that re-uses the grant id UNCOUNTED must not turn a
    /// consumed use into `counted: false` — the live-set re-read this replaced
    /// did exactly that (the kernel's
    /// `counted_verdict_keeps_spend_metadata_across_replacement_during_ledger_await`,
    /// ported to the admission point).
    #[tokio::test]
    async fn a_counted_admission_stays_counted_when_a_newer_set_lands_mid_spend() {
        let ledger = Arc::new(HeldLedger::default());
        let rig = Rig::with_ledger(EnforcePosture::On, ledger.clone());
        rig.grant(Some(1));
        let replace = async {
            ledger.entered.notified().await;
            // The same grant id, now uncounted.
            rig.grant_at(2, None);
            ledger.release.notify_one();
        };
        let (admission, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(rig.admit(), replace)
        })
        .await
        .expect("the held spend is released");
        accepted(admission);
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert!(
            row.counted,
            "the use was spent under the counted record; a replacement set \
             installed during the ledger await must not rewrite that"
        );
    }

    /// An admission has no local sandbox (`future/0150`), so a stale seat's
    /// admissions share the class's one row, whoever dials.
    #[tokio::test]
    async fn stale_admissions_share_the_class_row() {
        let rig = Rig::new(EnforcePosture::On);
        let signed = rig
            .root
            .sign_grant_set(
                GRANT_SET_PROFILE_V1,
                1,
                now_unix() - proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS - 1,
                None,
                None,
                vec![],
            )
            .expect("sign set");
        rig.plane.install_if_greater(
            verify_grant_set(&signed, &rig.root.root_public_sec1(), SEAT).expect("verify set"),
        );
        for _ in 0..2 {
            assert!(matches!(rig.admit().await, SshAdmission::Refused { .. }));
        }
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.reason, "grant_set_stale");
    }

    /// The stale-denial window suppresses ONLY `grant_set_stale`: every other
    /// denial is recorded every time (sweep-driven pin — with the suppression
    /// predicate's `!=` or `||` flipped, the second uncovered admission would
    /// consume the class window and go unrecorded).
    #[tokio::test]
    async fn every_non_stale_admission_denial_is_recorded() {
        let rig = Rig::new(EnforcePosture::On);
        for _ in 0..2 {
            assert!(matches!(rig.admit().await, SshAdmission::Refused { .. }));
        }
        assert_eq!(
            rig.audit
                .kinds()
                .iter()
                .filter(|k| k.as_str() == "grant.denied")
                .count(),
            2,
            "two uncovered admissions, two denial rows"
        );
    }

    /// **The predicate split.** `admit` asks `verify_against` — it SPENDS.
    /// `retains` asks `covered_against` — it must NOT, or a count-of-1
    /// admission would be swept away by the very next tick, and every tick
    /// after would burn another use.
    #[tokio::test]
    async fn retains_never_spends_the_budget_that_admit_does() {
        let rig = Rig::new(EnforcePosture::On);
        rig.grant(Some(1));

        // Admission spends the single use.
        accepted(rig.admit().await);
        // The budget is now exhausted for any NEW admission...
        assert_eq!(
            rig.admit().await,
            SshAdmission::Refused {
                reason: "budget_exhausted".into()
            }
        );
        // ...but retention is unaffected, however many times it is asked.
        for _ in 0..5 {
            assert!(
                rig.retains(),
                "an exhausted budget is not a withdrawal of authorization; \
                 asking `verify` here would tear down the stream the \
                 count-of-1 grant just admitted"
            );
        }
        assert_eq!(
            rig.audit.kinds(),
            vec!["grant.allowed".to_string(), "grant.denied".to_string()],
            "retention writes NO audit row — a sweep is not an operation, and \
             one row per live conn per tick would drown the chain"
        );
    }

    /// Retention is coverage, so revocation-by-omission ends it. Installing a
    /// newer set that omits the grant flips `retains` to false, which is what
    /// the sweep clause reads.
    #[tokio::test]
    async fn retains_goes_false_when_a_newer_set_omits_the_grant() {
        let rig = Rig::new(EnforcePosture::On);
        rig.grant(None);
        assert!(rig.retains());

        let signed = rig
            .root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 2, now_unix(), None, None, vec![])
            .expect("sign set");
        rig.plane.install_if_greater(
            verify_grant_set(&signed, &rig.root.root_public_sec1(), SEAT).expect("verify set"),
        );
        assert!(
            !rig.retains(),
            "revocation is BY OMISSION; the sweep's clause reads exactly this"
        );
    }

    /// Retention answers per SERVICE, not per peer: `binding_covers` is exact
    /// membership and no wildcard exists, which is why the supervisor records
    /// admitted services rather than asking a peer-wide question.
    #[tokio::test]
    async fn retains_is_scoped_to_the_admitted_service() {
        let rig = Rig::new(EnforcePosture::On);
        rig.grant(None);
        assert!(rig.retains());
        assert!(
            !rig.handler
                .retains(endpoint(2), &rig.set, "telnet", now_unix()),
            "a service the binding does not name is not retained"
        );
    }

    /// The advisory collapse at the RETENTION predicate — the fourth surface
    /// the posture touches. Without it `audit` is harsher than `on`: an
    /// uncovered open is admitted advisory and recorded on the connection, so
    /// the very next sweep tick would close the whole CONNECTION (covered
    /// streams included, with no audit row) where `on` refuses only the
    /// stream and the connection stands.
    #[tokio::test]
    async fn an_audit_posture_never_sweeps_an_admitted_stream() {
        let rig = Rig::new(EnforcePosture::Audit);
        // No grant set at all — the harshest coverage answer there is.
        accepted(rig.admit().await);
        assert!(
            rig.retains(),
            "audit observes and never enforces, the sweep included — what it \
             admitted advisory it must not tear down a tick later"
        );
    }

    /// This seat's own lost capability key ends retention, with the grant still
    /// installed and the dialer keyed (coordinator-roles part 1). At `audit`
    /// no ssh stream is closed for want of coverage, this cause included.
    #[tokio::test]
    async fn a_seat_that_lost_its_own_key_retains_no_stream_but_at_audit() {
        for (posture, retained) in [
            (EnforcePosture::Off, false),
            (EnforcePosture::Audit, true),
            (EnforcePosture::On, false),
        ] {
            let mut rig = Rig::new(posture);
            rig.grant(None);
            assert!(rig.retains(), "{posture:?}: with its key");
            rig.set = membership(&rig.root, false);
            assert_eq!(rig.retains(), retained, "{posture:?}: without its key");
        }
    }

    /// G1's third call site, on the same shared verify path as the other two.
    #[tokio::test]
    async fn a_covering_signing_grant_signs_and_records_the_grant_id() {
        let rig = Rig::new(EnforcePosture::On);
        rig.signing_grant(userauth_binding(false, vec![DIALER.into()]));
        assert_eq!(
            rig.sign(Requester::Peer(DIALER), userauth(Some(HOST_FP)))
                .await,
            SigningVerdict::Sign
        );
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert_eq!(row.grant_id, "g-sign");
        assert_eq!(row.class, "ssh-signing");
        assert_eq!(row.enforcement_point, SIGNING_POINT);
        assert_eq!(row.peer_device_uuid, DIALER);
        assert!(!row.counted);
    }

    /// The signing twin of the admission pin: `counted` names THIS grant's
    /// budget (sweep-driven).
    #[tokio::test]
    async fn a_counted_signing_grant_records_counted_true() {
        let rig = Rig::new(EnforcePosture::On);
        rig.signing_grant_counted(userauth_binding(false, vec![DIALER.into()]), Some(1));
        assert_eq!(
            rig.sign(Requester::Peer(DIALER), userauth(Some(HOST_FP)))
                .await,
            SigningVerdict::Sign
        );
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert!(
            row.counted,
            "a count-of-1 signing grant is recorded as counted"
        );
    }

    /// The signing twin of the stale-window pin: every non-stale signing
    /// denial is recorded, every time (sweep-driven).
    #[tokio::test]
    async fn every_non_stale_signing_denial_is_recorded() {
        let rig = Rig::new(EnforcePosture::On);
        for _ in 0..2 {
            assert_ne!(
                rig.sign(Requester::Peer(DIALER), userauth(Some(HOST_FP)))
                    .await,
                SigningVerdict::Sign
            );
        }
        assert_eq!(
            rig.audit
                .kinds()
                .iter()
                .filter(|k| k.as_str() == "grant.denied")
                .count(),
            2,
            "two uncovered signings, two denial rows"
        );
    }

    /// **The `allow_unbound_destination` subtlety.** `any_destination` covers
    /// any host the client PROVED; it does not cover a request that proved no
    /// host at all. Conflating the two would silently admit every pre-8.9
    /// client — the common case, not the exotic one — under a grant that meant
    /// "anywhere, but I want to know where".
    #[tokio::test]
    async fn any_destination_does_not_cover_an_unproved_destination() {
        let rig = Rig::new(EnforcePosture::On);
        rig.signing_grant(userauth_binding(false, vec![DIALER.into()]));

        assert_eq!(
            rig.sign(Requester::Peer(DIALER), userauth(Some(HOST_FP)))
                .await,
            SigningVerdict::Sign,
            "a proved destination is covered by `any_destination`"
        );
        assert_eq!(
            rig.sign(Requester::Peer(DIALER), userauth(None)).await,
            SigningVerdict::Refuse {
                reason: DenyReason::NoMatchingGrant
            },
            "the SAME grant refuses when no destination was proved: \"any \
             host\" and \"a host I cannot identify\" are different \
             authorizations"
        );
    }

    /// The other [`SignKind`] arm, which SSHSIG reaches by namespace alone —
    /// it opens no session, so it has no destination to bind on any client
    /// version.
    #[tokio::test]
    async fn an_sshsig_grant_covers_its_namespace_and_no_other() {
        let rig = Rig::new(EnforcePosture::On);
        rig.signing_grant(SshSigningBindingV1 {
            allow_self_requester: false,
            requester_device_uuids: vec![DIALER.into()],
            key_fingerprints: vec![KEY_FP.into()],
            kinds: vec![SIGN_KIND_SSHSIG.into()],
            any_user: false,
            users: vec![],
            any_destination: false,
            dest_hostkey_fingerprints: vec![],
            allow_unbound_destination: false,
            sshsig_namespaces: vec!["git".into()],
        });
        assert_eq!(
            rig.sign(
                Requester::Peer(DIALER),
                SignKind::Sshsig { namespace: "git" }
            )
            .await,
            SigningVerdict::Sign
        );
        assert_eq!(
            rig.sign(
                Requester::Peer(DIALER),
                SignKind::Sshsig {
                    namespace: "sudoers"
                }
            )
            .await,
            SigningVerdict::Refuse {
                reason: DenyReason::NoMatchingGrant
            },
            "a namespace the binding does not name is not covered"
        );
    }

    /// Per-point attribution: the seat asking on its own behalf names no peer.
    #[tokio::test]
    async fn a_self_seat_requester_records_no_peer_uuid() {
        let rig = Rig::new(EnforcePosture::On);
        rig.signing_grant(userauth_binding(true, vec![]));
        assert_eq!(
            rig.sign(Requester::SelfSeat, userauth(Some(HOST_FP))).await,
            SigningVerdict::Sign
        );
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert_eq!(row.peer_device_uuid, "", "no peer requested this signature");
    }

    /// gortyn/6.4a (P6-15, wired): the seat's own request is judged by the
    /// approval entry with NO enrolled factor, so an allowance-only request is
    /// refused `prompt_unavailable` exactly as before, and its row is the
    /// pre-phase-6 row — every approval field absent. At `audit` the same
    /// judgment is advisory and the signature proceeds.
    #[tokio::test]
    async fn the_seats_own_allowance_only_request_is_prompt_unavailable_as_before() {
        for (posture, verdict, advisory) in [
            (
                EnforcePosture::On,
                SigningVerdict::Refuse {
                    reason: DenyReason::PromptUnavailable,
                },
                false,
            ),
            (EnforcePosture::Audit, SigningVerdict::Sign, true),
        ] {
            let rig = Rig::new(posture);
            rig.signing_allowance(userauth_binding(true, vec![]), Some(3));
            assert_eq!(
                rig.sign(Requester::SelfSeat, userauth(Some(HOST_FP))).await,
                verdict,
                "posture {}",
                posture.as_str()
            );
            let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
            assert_eq!(
                row,
                audit_proto::GrantDeniedPayload {
                    reason: "prompt_unavailable".into(),
                    class: "ssh-signing".into(),
                    enforcement_point: SIGNING_POINT.into(),
                    advisory,
                    ..Default::default()
                },
                "no approval field is written while no factor is enrolled"
            );
        }
    }

    /// gortyn/6.4a (P6-19, and the arbiter's condition on the wiring): a PEER
    /// is judged by `verify`, never by the approval entry — with its request's
    /// snapshot (the tenant) or without one (the live handle). The entry has no
    /// requester field and would judge the peer as the SEAT: the same peer-only
    /// grant that signs for the peer names nothing the seat may use.
    #[tokio::test]
    async fn a_peer_is_judged_by_verify_never_by_the_approval_entry() {
        let rig = Rig::new(EnforcePosture::On);
        rig.signing_grant(userauth_binding(false, vec![DIALER.into()]));
        assert_eq!(
            rig.sign(Requester::Peer(DIALER), userauth(Some(HOST_FP)))
                .await,
            SigningVerdict::Sign,
            "a peer with no snapshot still takes the peer path"
        );
        assert_eq!(
            rig.sign_over_the_mesh(
                endpoint(2),
                Requester::Peer(DIALER),
                userauth(Some(HOST_FP))
            )
            .await
            .verdict,
            SigningVerdict::Sign,
            "and so does a peer with one"
        );
        assert_eq!(
            rig.sign(Requester::SelfSeat, userauth(Some(HOST_FP))).await,
            SigningVerdict::Refuse {
                reason: DenyReason::NoMatchingGrant
            },
            "the contrast: judged as the seat, the peer-only grant covers nothing"
        );
    }

    /// The reason [`SigningVerdict`] is a domain type rather than the raw
    /// [`Verdict`]: under `audit` posture the denial is RECORDED and the
    /// signature proceeds. Returning `Verdict` could not express this — an
    /// advisory denial has no authorizing grant for `Verdict::Allow` to name —
    /// so `audit` posture would refuse signatures while egress and admission
    /// allowed them.
    ///
    /// **A LOCAL requester** (gortyn/4.2). The advisory collapse is the local
    /// door's, and its fixture says so: at gortyn/4.1 this test happened to
    /// ask as `Requester::Peer(DIALER)`, which decision 4 now makes a
    /// contradiction — a peer's verdict is ENFORCED at every posture. The
    /// peer's side of the same posture is
    /// `a_peer_requesters_verdict_is_enforced_at_every_posture` below.
    #[tokio::test]
    async fn an_audit_posture_signs_and_records_the_denial_as_advisory() {
        let rig = Rig::new(EnforcePosture::Audit);
        assert_eq!(
            rig.sign(Requester::SelfSeat, userauth(Some(HOST_FP))).await,
            SigningVerdict::Sign,
            "audit posture never refuses a LOCAL request; it records what it \
             would have done"
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.reason, "no_grant_set");
        assert_eq!(row.enforcement_point, SIGNING_POINT);
        assert!(row.advisory);
        assert_eq!(
            row.presenting_endpoint_id, "",
            "the LOCAL path carries no EndpointId; the requester arrives resolved"
        );
        assert_eq!(
            row.suppressed, None,
            "no refusal budget ran, so suppression accounting is NOT REPORTED \
             rather than reported as none"
        );
    }

    /// **gortyn/4.2 P4-16, the two verdict short-circuits.** Enforcement is a
    /// property of the requester TYPE: for `Requester::Peer(_)` neither
    /// posture short-circuit exists. A key-holding seat at `off` or `audit`
    /// reached from the mesh would hand every fleet member a signature from
    /// every upstream key — `ForwardAgent yes` to the whole fleet, and `off`
    /// is the fleet's default.
    ///
    /// The fixture is deliberately a COVERED key with a DISALLOWED context —
    /// `any_destination` with `allow_unbound_destination: false`, asked with
    /// no proved destination (the
    /// `any_destination_does_not_cover_an_unproved_destination` shape). An
    /// UNCOVERED key would never reach the verdict at all: the broker's own
    /// coverage pre-check refuses it first, so such a test would stay red
    /// under either splice and discriminate neither.
    ///
    /// Both postures, in one test, because the two splices are
    /// posture-DISJOINT: restoring `if !plane.posture().evaluates()` bites
    /// only at `off`, and restoring `advisory = posture == Audit` bites only
    /// at `audit`, so a single-posture test lets the other splice through.
    #[tokio::test]
    async fn a_peer_requesters_verdict_is_enforced_at_every_posture() {
        for posture in [
            EnforcePosture::Off,
            EnforcePosture::Audit,
            EnforcePosture::On,
        ] {
            let rig = Rig::new(posture);
            rig.signing_grant(userauth_binding(false, vec![DIALER.into()]));

            let decision = rig
                .sign_over_the_mesh(endpoint(2), Requester::Peer(DIALER), userauth(None))
                .await;
            assert_eq!(
                decision.verdict,
                SigningVerdict::Refuse {
                    reason: DenyReason::NoMatchingGrant
                },
                "a peer's uncovered CONTEXT must be refused at posture {}, \
                 never served unevaluated or advisory",
                posture.as_str()
            );
            assert_eq!(
                decision.advisory_denial,
                None,
                "a peer denial is never advisory at posture {}",
                posture.as_str()
            );

            let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
            assert_eq!(row.reason, "no_matching_grant");
            assert_eq!(row.enforcement_point, SIGNING_POINT);
            assert!(
                !row.advisory,
                "the row must not claim an advisory that did not happen at \
                 posture {}",
                posture.as_str()
            );
            assert_eq!(row.peer_device_uuid, DIALER);
            // The mesh path fills what the local path cannot: the
            // TLS-verified endpoint beside the resolved name (the `admit`
            // precedent), so a denial stays attributable even when the name
            // did not resolve.
            assert_eq!(row.presenting_endpoint_id, hex(&endpoint(2)));
        }
    }

    /// The companion half: a peer whose context IS covered still signs at
    /// every posture. Without it the test above is satisfied by a seam that
    /// refuses every peer, which would be a fail-CLOSED bug rather than the
    /// enforcement the decision asks for.
    #[tokio::test]
    async fn a_covered_peer_request_signs_at_every_posture() {
        for posture in [
            EnforcePosture::Off,
            EnforcePosture::Audit,
            EnforcePosture::On,
        ] {
            let rig = Rig::new(posture);
            rig.signing_grant(userauth_binding(false, vec![DIALER.into()]));

            let decision = rig
                .sign_over_the_mesh(
                    endpoint(2),
                    Requester::Peer(DIALER),
                    userauth(Some(HOST_FP)),
                )
                .await;
            assert_eq!(
                decision.verdict,
                SigningVerdict::Sign,
                "a covered peer request must be SERVED at posture {}",
                posture.as_str()
            );
            // An ALLOW at `off` is the tell that the verdict really RAN: the
            // local door at `off` returns Sign with no row at all, so the row
            // is what separates "evaluated and allowed" from "never asked".
            let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
            assert_eq!(row.enforcement_point, SIGNING_POINT);
            assert_eq!(row.peer_device_uuid, DIALER);
            assert!(
                !row.advisory,
                "a peer's allow is never advisory at posture {}",
                posture.as_str()
            );
        }
    }

    // ---- gortyn/2.1 P2-2: the dialed-direction flow audit ----

    const DIAL_SESSION: &str = "7f000000-aaaa-4bbb-8ccc-000000000001";
    const DIAL_SANDBOX: &str = "5a000000-bbbb-4ccc-8ddd-000000000001";

    /// The host door's actor: the dialing session's user and session, and no
    /// sandbox.
    fn dial_actors() -> proxenos_kernel::ssh::SshDialActor {
        proxenos_kernel::ssh::SshDialActor {
            user: Some(proxenos_types::UserId(USER.parse().expect("fixture uuid"))),
            session: Some(proxenos_types::SessionId(
                DIAL_SESSION.parse().expect("fixture uuid"),
            )),
            sandbox: None,
        }
    }

    fn dialed_guard(
        audit: Arc<RecordingAudit>,
        inner: Box<dyn proxenos_ipc::MeshStream>,
    ) -> DialedStreamGuard {
        let (flow_audit, _flow_audit_task) = start_flow_audit(audit);
        DialedStreamGuard {
            inner,
            flow_audit,
            peer_device_uuid: SEAT.into(),
            target_service: SERVICE.into(),
            path_open: proxenos_ipc::PathKind::Direct,
            dial_kind: DIAL_KIND_COLD,
            dial_us: 0,
            actor: dial_actors(),
            _slot: None,
            bytes_up: 0,
            bytes_down: 0,
            started_at: std::time::SystemTime::now(),
            eof_seen: false,
            finished: false,
            errored: false,
        }
    }

    /// The egress branch's actor (gortyn/5.3 P5-4): the sandbox's owner and
    /// registered session, and the sandbox itself.
    fn branch_actors() -> proxenos_kernel::ssh::SshDialActor {
        proxenos_kernel::ssh::SshDialActor {
            sandbox: Some(proxenos_types::SandboxId(
                DIAL_SANDBOX.parse().expect("fixture uuid"),
            )),
            ..dial_actors()
        }
    }

    /// Await the pumped flow-row append (the drop-guard barrier the served
    /// test uses, restated).
    async fn await_row(audit: &RecordingAudit) {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while audit.kinds().is_empty() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the flow-audit row arrives");
    }

    /// The daemon's PRE-enqueue composition pin: `MeshSshDialer::open_ssh`
    /// routes through this helper, whose enqueue stage must stay caller-owned.
    /// If the whole helper were detached, freeing the full channel after
    /// cancellation would wake the orphan and deliver the second marker — the
    /// same ordering that would create a late `Event::SshDial` in production.
    #[tokio::test]
    async fn a_canceled_backpressured_open_does_not_detach_its_enqueue() {
        let audit = Arc::new(RecordingAudit::default());
        let (flow_audit, _flow_audit_task) = start_flow_audit(audit.clone());
        let (queue_tx, mut queue_rx) = tokio::sync::mpsc::channel(1);
        queue_tx
            .send(())
            .await
            .expect("seed the one-slot synthetic supervisor channel");
        let keep_channel_open = queue_tx.clone();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let caller = tokio::spawn(enqueue_then_guard_dial(
            async move {
                let _ = started_tx.send(());
                queue_tx
                    .send(())
                    .await
                    .map_err(|_| proxenos_mesh::MeshCallError::SupervisorStopped)?;
                Ok(std::future::pending::<
                    Result<proxenos_mesh::SshDialed, proxenos_mesh::MeshCallError>,
                >())
            },
            flow_audit,
            SEAT.into(),
            SERVICE.into(),
            dial_actors(),
            None,
            std::time::Instant::now(),
        ));

        tokio::time::timeout(std::time::Duration::from_secs(5), started_rx)
            .await
            .expect("the enqueue stage starts")
            .expect("the start barrier sender stays live");
        caller.abort();
        let canceled = caller.await;
        assert!(
            matches!(canceled, Err(ref e) if e.is_cancelled()),
            "the caller is canceled while enqueue is backpressured"
        );

        assert_eq!(
            queue_rx.recv().await,
            Some(()),
            "the seed marker occupied the only slot"
        );
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), queue_rx.recv(),)
                .await
                .is_err(),
            "freeing capacity must not wake a detached enqueue"
        );
        assert!(
            audit.kinds().is_empty(),
            "a request that never enqueued has no stream to audit"
        );
        drop(keep_channel_open);
    }

    /// The POST-enqueue cancellation boundary: cancellation at the mesh reply
    /// cannot outrun construction of the dialed close guard. The supervisor
    /// already owns this dial; once it yields an admitted raw stream, dropping
    /// that orphan must still land this END's flow row with the local actors.
    #[tokio::test]
    async fn a_canceled_enqueued_open_still_guards_and_records_the_dialed_row() {
        let audit = Arc::new(RecordingAudit::default());
        let (flow_audit, _flow_audit_task) = start_flow_audit(audit.clone());
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel::<
            Result<proxenos_mesh::SshDialed, proxenos_mesh::MeshCallError>,
        >();
        let caller = tokio::spawn(guard_enqueued_dial_result(
            async move {
                let _ = started_tx.send(());
                reply_rx.await.expect("the synthetic mesh dial replies")
            },
            flow_audit,
            SEAT.into(),
            SERVICE.into(),
            dial_actors(),
            None,
            std::time::Instant::now(),
        ));

        tokio::time::timeout(std::time::Duration::from_secs(5), started_rx)
            .await
            .expect("the dial future starts")
            .expect("the start barrier sender stays live");
        caller.abort();
        let canceled = caller.await;
        assert!(
            matches!(canceled, Err(ref e) if e.is_cancelled()),
            "the cancellation lands while the mesh reply is pending"
        );

        let (_far, near) = tokio::io::duplex(4096);
        assert!(
            reply_tx
                .send(Ok(proxenos_mesh::SshDialed {
                    stream: Box::new(PlainMeshStream::new(near)),
                    host_keys: vec!["ssh-ed25519 AAAACancelBoundary".into()],
                    path_open: proxenos_ipc::PathKind::Direct,
                    reused: false,
                }))
                .is_ok(),
            "guard construction remains independently owned after caller cancellation"
        );

        await_row(&audit).await;
        let row: audit_proto::SshStreamClosedPayload = audit.sole_with_actors(dial_actors());
        assert_eq!(row.direction, "dialed");
        assert_eq!(
            row.dial_kind, "cold",
            "the mesh leg's `reused: false` lands as the row's dial kind"
        );
        assert_eq!(row.peer_device_uuid, SEAT);
        assert_eq!(row.target_service, SERVICE);
        assert_eq!(row.bytes_up, 0);
        assert_eq!(row.bytes_down, 0);
        assert!(!row.clean, "an orphaned stream never observed target EOF");
    }

    /// `duration_ms` of the row for a stream opened at `started_at`.
    async fn dialed_ms(started_at: std::time::SystemTime) -> u64 {
        let audit = Arc::new(RecordingAudit::default());
        let (_far, near) = tokio::io::duplex(64);
        let mut guard = dialed_guard(audit.clone(), Box::new(PlainMeshStream::new(near)));
        guard.started_at = started_at;
        drop(guard);
        await_row(&audit).await;
        let row: audit_proto::SshStreamClosedPayload = audit.sole_with_actors(dial_actors());
        row.duration_ms
    }

    /// A start an hour back that this process did not live through stands for
    /// an hour of host sleep (owed/release-readiness/t13/207).
    #[tokio::test]
    async fn a_dialed_close_counts_wall_time_the_process_did_not_see() {
        let hour = std::time::Duration::from_secs(3600);
        let now = std::time::SystemTime::now;
        let recorded = std::time::Duration::from_millis(dialed_ms(now() - hour).await);
        assert!(
            (hour..hour + std::time::Duration::from_secs(60)).contains(&recorded),
            "{recorded:?}"
        );
        // The clock was set back while the stream was open.
        assert_eq!(dialed_ms(now() + hour).await, 0);
    }

    /// A one-slot cap for the gortyn/5.3 P5-7 pins: the "5th CONNECT" is a
    /// `try_acquire` on the same semaphore while the slot is out.
    fn one_slot() -> (
        Arc<tokio::sync::Semaphore>,
        proxenos_sandbox::egress::MeshStreamSlot,
    ) {
        let cap = Arc::new(tokio::sync::Semaphore::new(1));
        let slot = slot_of(&cap);
        (cap, slot)
    }

    /// `cap`'s one place, beside a place under a target cap of its own.
    fn slot_of(cap: &Arc<tokio::sync::Semaphore>) -> proxenos_sandbox::egress::MeshStreamSlot {
        let take = |cap: &Arc<tokio::sync::Semaphore>| {
            cap.clone().try_acquire_owned().expect("a free slot")
        };
        let target = Arc::new(tokio::sync::Semaphore::new(1));
        proxenos_sandbox::egress::MeshStreamSlot::new(take(cap), take(&target))
    }

    /// Bound a wait for the slot to come back.
    async fn slot_returns(cap: &tokio::sync::Semaphore) {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while cap.available_permits() == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the slot is released");
    }

    /// gortyn/5.3 P5-7, the Codex review's Q1: the stream slot belongs to the
    /// dial's WORK. A caller cancelled AFTER the enqueue leaves the dial
    /// running detached, and that orphan keeps the slot — a further CONNECT
    /// is still refused — until its reply resolves and the orphaned stream
    /// drops. Driven through the whole `enqueue_then_guard_dial` composition,
    /// so a slot held at either level of the split, and dropped with the
    /// caller, turns this red.
    #[tokio::test]
    async fn a_slot_cancelled_after_enqueue_stays_held_until_the_orphaned_stream_drops() {
        let audit = Arc::new(RecordingAudit::default());
        let (flow_audit, _flow_audit_task) = start_flow_audit(audit.clone());
        let (cap, slot) = one_slot();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel::<
            Result<proxenos_mesh::SshDialed, proxenos_mesh::MeshCallError>,
        >();
        let caller = tokio::spawn(enqueue_then_guard_dial(
            async move {
                // The enqueue lands at once; the reply is held open.
                Ok(async move {
                    let _ = started_tx.send(());
                    reply_rx.await.expect("the synthetic mesh dial replies")
                })
            },
            flow_audit,
            SEAT.into(),
            SERVICE.into(),
            branch_actors(),
            Some(slot),
            std::time::Instant::now(),
        ));
        tokio::time::timeout(std::time::Duration::from_secs(5), started_rx)
            .await
            .expect("the post-enqueue dial starts")
            .expect("the start barrier sender stays live");
        caller.abort();
        assert!(
            matches!(caller.await, Err(ref e) if e.is_cancelled()),
            "the caller is cancelled while the dial is in flight"
        );

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(
            cap.clone().try_acquire_owned().is_err(),
            "the orphaned dial still holds the slot: the next CONNECT is refused"
        );

        let (_far, near) = tokio::io::duplex(4096);
        assert!(
            reply_tx
                .send(Ok(proxenos_mesh::SshDialed {
                    stream: Box::new(PlainMeshStream::new(near)),
                    host_keys: vec!["ssh-ed25519 AAAAOrphanedSlot".into()],
                    path_open: proxenos_ipc::PathKind::Direct,
                    reused: false,
                }))
                .is_ok(),
            "the detached dial is still waiting for its reply"
        );
        slot_returns(&cap).await;
        await_row(&audit).await;
        let row: audit_proto::SshStreamClosedPayload = audit.sole_with_actors(branch_actors());
        assert!(!row.clean, "the orphaned stream never observed target EOF");
    }

    /// The other side of Q1: a caller cancelled BEFORE the dial is enqueued
    /// frees its slot at once — nothing is dialing for it, so nothing may
    /// hold it.
    #[tokio::test]
    async fn a_slot_cancelled_before_enqueue_frees_at_once() {
        let audit = Arc::new(RecordingAudit::default());
        let (flow_audit, _flow_audit_task) = start_flow_audit(audit.clone());
        let (cap, slot) = one_slot();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let caller = tokio::spawn(enqueue_then_guard_dial(
            async move {
                let _ = started_tx.send(());
                // The supervisor's channel never takes the event.
                std::future::pending::<
                    Result<
                        std::future::Ready<
                            Result<proxenos_mesh::SshDialed, proxenos_mesh::MeshCallError>,
                        >,
                        proxenos_mesh::MeshCallError,
                    >,
                >()
                .await
            },
            flow_audit,
            SEAT.into(),
            SERVICE.into(),
            branch_actors(),
            Some(slot),
            std::time::Instant::now(),
        ));
        tokio::time::timeout(std::time::Duration::from_secs(5), started_rx)
            .await
            .expect("the enqueue stage starts")
            .expect("the start barrier sender stays live");
        assert_eq!(cap.available_permits(), 0, "the enqueue holds the slot");
        caller.abort();
        assert!(matches!(caller.await, Err(ref e) if e.is_cancelled()));
        assert_eq!(
            cap.available_permits(),
            1,
            "a cancellation before enqueue frees the slot at once"
        );
        assert!(audit.kinds().is_empty(), "no stream, so no flow row");
    }

    /// A dial that FAILS after the enqueue releases its slot with the dial's
    /// work, and an admitted stream holds it until the stream drops.
    #[tokio::test]
    async fn a_failed_dial_releases_its_slot_and_an_admitted_stream_holds_it() {
        let audit = Arc::new(RecordingAudit::default());
        let (flow_audit, _flow_audit_task) = start_flow_audit(audit.clone());
        let (cap, slot) = one_slot();
        let refused = enqueue_then_guard_dial(
            async move {
                Ok(async move {
                    Err(proxenos_mesh::MeshCallError::Refused(
                        "no_matching_grant".into(),
                    ))
                })
            },
            flow_audit.clone(),
            SEAT.into(),
            SERVICE.into(),
            branch_actors(),
            Some(slot),
            std::time::Instant::now(),
        )
        .await;
        assert!(matches!(
            refused,
            Err(proxenos_kernel::ssh::SshDialError::Refused(_))
        ));
        assert_eq!(cap.available_permits(), 1, "a failed dial frees its slot");

        let slot = slot_of(&cap);
        let (_far, near) = tokio::io::duplex(4096);
        let admitted = enqueue_then_guard_dial(
            async move {
                Ok(async move {
                    Ok(proxenos_mesh::SshDialed {
                        stream: Box::new(PlainMeshStream::new(near)),
                        host_keys: vec!["ssh-ed25519 AAAAHeldSlot".into()],
                        path_open: proxenos_ipc::PathKind::Direct,
                        reused: true,
                    })
                })
            },
            flow_audit,
            SEAT.into(),
            SERVICE.into(),
            branch_actors(),
            Some(slot),
            std::time::Instant::now(),
        )
        .await
        .expect("the synthetic dial admits");
        assert_eq!(cap.available_permits(), 0, "the live stream holds the slot");
        drop(admitted);
        assert_eq!(cap.available_permits(), 1, "the stream's drop releases it");
    }

    /// `future/0165`: how a stream has ended is what its drop asks of the transport.
    /// One whose own half is still open asks for a reset, at both doors. With that
    /// ended, only a sandbox's does, until the target's half has ended too.
    #[tokio::test]
    async fn a_stream_that_is_cut_asks_for_a_reset() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Ended {
            Neither,
            Ours,
            Theirs,
            Both,
        }
        for (actor, ended, reset) in [
            (branch_actors(), Ended::Neither, true),
            (branch_actors(), Ended::Ours, true),
            (branch_actors(), Ended::Theirs, true),
            (branch_actors(), Ended::Both, false),
            (dial_actors(), Ended::Neither, true),
            (dial_actors(), Ended::Ours, false),
            (dial_actors(), Ended::Theirs, true),
            (dial_actors(), Ended::Both, false),
        ] {
            let (far, near) = tokio::io::duplex(64);
            let stream = PlainMeshStream::new(near);
            let asked = stream.reset_observer();
            let audit = Arc::new(RecordingAudit::default());
            let mut guard = dialed_guard(audit, Box::new(stream));
            guard.actor = actor;
            guard.write_all(b"up").await.unwrap();
            if matches!(ended, Ended::Ours | Ended::Both) {
                guard.shutdown().await.unwrap();
            }
            if matches!(ended, Ended::Theirs | Ended::Both) {
                drop(far);
                assert_eq!(guard.read(&mut [0u8; 8]).await.unwrap(), 0);
            }
            drop(guard);
            assert_eq!(
                asked.load(std::sync::atomic::Ordering::SeqCst),
                reset,
                "{ended:?}, sandbox: {}",
                actor.sandbox.is_some()
            );
        }
    }

    /// Over two real endpoints: 24 streams of sandboxes, each holding all that one
    /// stream may, are cut while the target has read none of it. The target gets its
    /// window back, so the host's next stream carries 8 MiB. Ended by a FIN
    /// instead, they would hold it for good
    /// (`a_24th_full_stream_holds_up_the_others_until_one_is_read`).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_tunnel_cut_short_resets_its_mesh_stream() {
        use tokio::io::AsyncWriteExt as _;
        const FULL: usize = 1_250_000;
        let limit = std::time::Duration::from_secs(60);
        let key = |seed: u8| iroh::SecretKey::from_bytes(&[seed; 32]);
        let id = |key: &iroh::SecretKey| *key.public().as_bytes();
        let (ours, theirs) = (key(0x61), key(0x62));
        let root = MeshRoot::generate();
        let certs = [(id(&ours), DIALER), (id(&theirs), SEAT)].map(|(endpoint, device)| {
            root.mint(CertPayload {
                format_version: 0,
                endpoint_id: endpoint.to_vec(),
                device_uuid: device.to_owned(),
                role: String::new(),
                allowed_routes: vec![],
                chain_depth: 1,
                not_after_unix: now_unix() + 86_400,
                capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                    .public_bytes()
                    .to_vec(),
                transport_key_kind: 0,
                not_before_unix: now_unix() - 86_400,
                key_provenance: 0,
                issuer_key_sec1: vec![],
                user_id: String::new(),
            })
            .expect("mint cert")
        });
        let members = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).expect("sign snapshot"),
            &root.root_public_sec1(),
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .expect("the set");
        // The target is a raw endpoint with a seat's own limits, so that the test
        // decides what it reads.
        let target = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .secret_key(theirs.clone())
            .alpns(vec![proxenos_mesh::SSH_ALPN.to_vec()])
            .relay_mode(iroh::RelayMode::Disabled)
            .transport_config(proxenos_ipc::mesh_transport_config())
            .bind_addr((std::net::Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .bind()
            .await
            .unwrap();
        let (dialer, _registrar) = proxenos_ipc::IrohTransport::bind_local(
            ours,
            vec![],
            proxenos_ipc::AdmissionHook::new(Arc::new(RwLock::new(members))),
        )
        .await
        .unwrap();
        let hints = target.bound_sockets();
        let (dialed, at_target) = tokio::time::timeout(limit, async {
            tokio::join!(
                dialer.dial_for_test(id(&theirs), &hints, proxenos_mesh::SSH_ALPN),
                async { target.accept().await.unwrap().await.unwrap() }
            )
        })
        .await
        .expect("no connection in time");
        let dialed = dialed.unwrap();

        let audit = Arc::new(RecordingAudit::default());
        let (mut cut, mut unread) = (vec![], vec![]);
        for _ in 0..24 {
            let stream = dialed.open_stream().await.unwrap();
            let mut guard = dialed_guard(audit.clone(), stream);
            guard.actor = branch_actors();
            tokio::time::timeout(limit, guard.write_all(&vec![7u8; FULL]))
                .await
                .expect("one full stream fits")
                .unwrap();
            unread.push(at_target.accept_bi().await.unwrap());
            cut.push(guard);
        }
        drop(cut);

        let ask = vec![5u8; 8 * 1024 * 1024];
        let mut host = dialed.open_stream().await.unwrap();
        let arrived = async {
            let (_, mut last) = at_target.accept_bi().await.unwrap();
            let mut asked = vec![0u8; ask.len()];
            last.read_exact(&mut asked).await.unwrap();
            asked
        };
        let (sent, asked) =
            tokio::time::timeout(limit, async { tokio::join!(host.write_all(&ask), arrived) })
                .await
                .expect("the host's stream stands still behind streams that are gone");
        sent.unwrap();
        assert!(asked == ask, "the bytes changed");
        drop(unread);
    }

    /// gortyn/5.3 P5-4, the dialer's row: a dial the egress branch drives for
    /// a sandbox lands its `ssh.stream_closed` row with that sandbox in
    /// `actor_sandbox`, beside the owner and the registered session — through
    /// the production composition (`enqueue_then_guard_dial` → the guard →
    /// the pump's `build_event`), not a hand-built guard. The host door's
    /// rows keep NULL: every other dialed-row test here uses its actor.
    #[tokio::test]
    async fn a_branch_dial_row_carries_its_sandbox() {
        let audit = Arc::new(RecordingAudit::default());
        let (flow_audit, _flow_audit_task) = start_flow_audit(audit.clone());
        let (_far, near) = tokio::io::duplex(4096);
        let dialed = enqueue_then_guard_dial(
            async move {
                Ok(async move {
                    Ok(proxenos_mesh::SshDialed {
                        stream: Box::new(PlainMeshStream::new(near)),
                        host_keys: vec!["ssh-ed25519 AAAABranchActor".into()],
                        path_open: proxenos_ipc::PathKind::Direct,
                        reused: true,
                    })
                })
            },
            flow_audit,
            SEAT.into(),
            SERVICE.into(),
            branch_actors(),
            None,
            std::time::Instant::now(),
        )
        .await
        .expect("the synthetic dial admits");
        drop(dialed);

        await_row(&audit).await;
        let row: audit_proto::SshStreamClosedPayload = audit.sole_with_actors(branch_actors());
        assert_eq!(row.direction, "dialed");
        assert_eq!(row.peer_device_uuid, SEAT);
        assert_eq!(row.dial_kind, "warm");
    }

    /// The daemon's supported shutdown closes the shared store pool after
    /// connection tasks have drained. A close report emitted by a drop guard
    /// at the tail of that drain must land before the pool is closed; merely
    /// spawning the append gives the scheduler no such ordering guarantee.
    #[tokio::test(flavor = "current_thread")]
    async fn shutdown_drains_the_last_flow_row_before_closing_the_store() {
        let dir = tempfile::tempdir().expect("state dir");
        let store = proxenos_store::Store::open(dir.path())
            .await
            .expect("open store");
        let audit = Arc::new(
            proxenos_audit::SqliteAuditLog::open(store.pool().clone())
                .await
                .expect("open audit"),
        );
        let (flow_audit, flow_audit_task) = start_flow_audit(audit.clone());
        let (_far, near) = tokio::io::duplex(64);
        let guard = DialedStreamGuard {
            inner: Box::new(PlainMeshStream::new(near)),
            flow_audit: flow_audit.clone(),
            peer_device_uuid: SEAT.into(),
            target_service: SERVICE.into(),
            path_open: proxenos_ipc::PathKind::Direct,
            dial_kind: DIAL_KIND_COLD,
            dial_us: 0,
            // This lifecycle fixture has no identity/session rows to satisfy
            // the audit table's actor foreign keys. Attribution is pinned by
            // the dialed-row test below; shutdown ordering is independent.
            actor: proxenos_kernel::ssh::SshDialActor::default(),
            _slot: None,
            bytes_up: 0,
            bytes_down: 0,
            started_at: std::time::SystemTime::now(),
            eof_seen: false,
            finished: false,
            errored: false,
        };
        // Model the serving loop's nested JoinSet: its handle is dropped
        // after abort without an explicit join, so the guard may enqueue only
        // after the outer connection task has already completed.
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let nested = tokio::spawn(async move {
            let _ = started_tx.send(());
            std::future::pending::<()>().await;
            drop(guard);
        });
        started_rx.await.expect("nested task started");
        nested.abort();
        drop(nested);

        // Mirror the production shutdown order: all producers disappear, the
        // pump drains, and only then does pool close mark the shared pool
        // closed. The bound makes a leaked-producer mutant fail rather than
        // turning the test into a hang.
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            drain_flow_audit(flow_audit, flow_audit_task),
        )
        .await
        .expect("the flow-audit pump drains after every producer is gone");
        store.close().await;
        drop(audit);

        let reopened = proxenos_store::Store::open(dir.path())
            .await
            .expect("reopen store");
        let reopened_audit = proxenos_audit::SqliteAuditLog::open(reopened.pool().clone())
            .await
            .expect("reopen audit");
        let rows = reopened_audit
            .query(AuditQuery {
                event_kind: Some("ssh.stream_closed".into()),
                ..AuditQuery::default()
            })
            .await
            .expect("query flow rows");
        assert_eq!(rows.len(), 1, "the final flow row survives shutdown");
        drop(reopened_audit);
        reopened.close().await;
    }

    /// Bound raw-phase I/O: a forwarding or EOF-propagation regression must
    /// fail this test, never hang until the suite-wide slow timeout.
    async fn bounded<T>(fut: impl std::future::Future<Output = T>) -> T {
        tokio::time::timeout(std::time::Duration::from_secs(5), fut)
            .await
            .expect("raw-phase I/O completes within the bound")
    }

    /// The dialed-side flow-audit row (gortyn/2.1 P2-5, dialer half):
    /// direction "dialed", the LOCAL session in the actor columns (the
    /// serving side's foreign-principal doctrine does not apply — the
    /// dialer IS local), dialer-POV byte counts (write = up, read = down),
    /// and `clean` = the target's EOF was read with no I/O error.
    #[tokio::test]
    async fn a_dialed_stream_close_report_lands_the_flow_audit_row_with_local_actors() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let audit = Arc::new(RecordingAudit::default());
        let (mut far, near) = tokio::io::duplex(4096);
        let mut guard = dialed_guard(audit.clone(), Box::new(PlainMeshStream::new(near)));

        bounded(guard.write_all(b"ping")).await.unwrap();
        let mut up = [0u8; 4];
        bounded(far.read_exact(&mut up)).await.unwrap();
        bounded(far.write_all(b"ok")).await.unwrap();
        drop(far); // the target's EOF
        let mut down = [0u8; 2];
        bounded(guard.read_exact(&mut down)).await.unwrap();
        assert_eq!(&down, b"ok");
        let n = bounded(guard.read(&mut [0u8; 8])).await.unwrap();
        assert_eq!(n, 0, "EOF observed");
        drop(guard);

        await_row(&audit).await;
        let row: audit_proto::SshStreamClosedPayload = audit.sole_with_actors(dial_actors());
        assert_eq!(row.direction, "dialed");
        assert_eq!(row.peer_device_uuid, SEAT);
        assert_eq!(row.target_service, SERVICE);
        assert_eq!(row.bytes_up, 4, "write = up (the dialer-POV convention)");
        assert_eq!(row.bytes_down, 2, "read = down");
        assert_eq!(row.path_kind, "direct", "the path_report string vocabulary");
        assert!(row.clean, "EOF read, no error: the dialed half of clean");
        assert_eq!(row.dial_kind, "cold", "the fixture guard's kind, verbatim");
    }

    /// The dialed row carries the dial kind the guard was built with and
    /// nothing else fills it: `warm` in, `warm` out (gortyn/2.3 P2-13; the
    /// served row's `""` is pinned beside the served-side test). The
    /// structured tracing capture pins every operator-facing close field too;
    /// merely assigning `dial_us` on a fixture would not prove it is emitted.
    #[tokio::test]
    async fn a_dialed_guard_records_its_dial_kind_verbatim() {
        use tracing_subscriber::layer::SubscriberExt as _;

        let audit = Arc::new(RecordingAudit::default());
        let (_far, near) = tokio::io::duplex(4096);
        let mut guard = dialed_guard(audit.clone(), Box::new(PlainMeshStream::new(near)));
        guard.dial_kind = DIAL_KIND_WARM;
        guard.dial_us = 1234;
        let traces = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(CaptureTraceLayer(traces.clone()));
        tracing::subscriber::with_default(subscriber, || drop(guard));

        {
            let traces = traces.lock().unwrap();
            // The layer records EVERY event at any level; select the close
            // by its operator-searchable message, so an unrelated debug or
            // warn line on the drop path (the flow-audit pump's, say) can
            // never turn this pin into an opaque count mismatch.
            let closes: Vec<_> = traces
                .iter()
                .filter(|event| {
                    trace_text(event.fields.get("message"))
                        .is_some_and(|value| value.contains("ssh_stream_closed_dialed"))
                })
                .collect();
            let [event] = closes.as_slice() else {
                panic!("expected exactly one ssh_stream_closed_dialed trace, got {traces:?}");
            };
            assert_eq!(event.target, "grants");
            assert_eq!(event.level, "INFO");
            assert_eq!(trace_text(event.fields.get("peer_device_uuid")), Some(SEAT));
            assert_eq!(
                trace_text(event.fields.get("target_service")),
                Some(SERVICE)
            );
            assert_eq!(event.fields.get("bytes_up"), Some(&TraceValue::U64(0)));
            assert_eq!(event.fields.get("bytes_down"), Some(&TraceValue::U64(0)));
            assert!(
                matches!(event.fields.get("duration_ms"), Some(TraceValue::U64(_))),
                "duration_ms remains typed numeric telemetry: {event:?}"
            );
            // The trace and the audit row carry ONE spelling (`path_kind_str`).
            assert_eq!(trace_text(event.fields.get("path_kind")), Some("direct"));
            assert_eq!(
                event.fields.get("dial_kind"),
                Some(&TraceValue::Str(DIAL_KIND_WARM.to_owned()))
            );
            assert_eq!(event.fields.get("dial_us"), Some(&TraceValue::U64(1234)));
            assert_eq!(event.fields.get("clean"), Some(&TraceValue::Bool(false)));
        }

        await_row(&audit).await;
        let row: audit_proto::SshStreamClosedPayload = audit.sole_with_actors(dial_actors());
        assert_eq!(row.direction, "dialed");
        assert_eq!(row.dial_kind, "warm");
    }

    /// The dialed guard's read accounting (sweep-driven pins): only the
    /// bytes THIS poll filled count (`filled - pre`, never `+ pre` — a caller
    /// may hand over a partly filled buffer), and a zero-capacity poll that
    /// copies nothing is not an EOF sighting (`remaining() > 0`, never
    /// `>= 0`) — otherwise a full buffer would read as a clean close.
    #[tokio::test]
    async fn a_dialed_guard_counts_only_this_polls_bytes_and_needs_capacity_to_see_eof() {
        use tokio::io::{AsyncRead as _, AsyncWriteExt as _};
        let audit = Arc::new(RecordingAudit::default());
        let (mut far, near) = tokio::io::duplex(4096);
        let mut guard = dialed_guard(audit.clone(), Box::new(PlainMeshStream::new(near)));
        bounded(far.write_all(b"abc")).await.unwrap();
        // A buffer that already holds two bytes: `pre = 2`.
        let mut backing = [0u8; 8];
        let mut buf = tokio::io::ReadBuf::new(&mut backing);
        buf.put_slice(b"xy");
        bounded(std::future::poll_fn(|cx| {
            std::pin::Pin::new(&mut guard).poll_read(cx, &mut buf)
        }))
        .await
        .unwrap();
        assert_eq!(buf.filled(), b"xyabc");
        // A zero-capacity poll while data waits: nothing copies, no EOF.
        bounded(far.write_all(b"d")).await.unwrap();
        let mut zero: [u8; 0] = [];
        let mut empty = tokio::io::ReadBuf::new(&mut zero);
        bounded(std::future::poll_fn(|cx| {
            std::pin::Pin::new(&mut guard).poll_read(cx, &mut empty)
        }))
        .await
        .unwrap();
        drop(guard);

        await_row(&audit).await;
        let row: audit_proto::SshStreamClosedPayload = audit.sole_with_actors(dial_actors());
        assert_eq!(
            row.bytes_down, 3,
            "only the bytes this poll filled are counted"
        );
        assert!(!row.clean, "a zero-capacity poll is never an EOF sighting");
    }

    /// Dropping the dialed stream BEFORE reading the target's EOF is not a
    /// clean close — a torn-down pump (the 2.2 door aborting, the process
    /// racing shutdown) must never masquerade as one.
    #[tokio::test]
    async fn a_dialed_guard_dropped_before_eof_records_unclean() {
        use tokio::io::AsyncWriteExt as _;
        let audit = Arc::new(RecordingAudit::default());
        let (_far, near) = tokio::io::duplex(4096);
        let mut guard = dialed_guard(audit.clone(), Box::new(PlainMeshStream::new(near)));
        bounded(guard.write_all(b"ping")).await.unwrap();
        drop(guard); // no EOF was ever read

        await_row(&audit).await;
        let row: audit_proto::SshStreamClosedPayload = audit.sole_with_actors(dial_actors());
        assert_eq!(row.direction, "dialed");
        assert_eq!(row.bytes_up, 4);
        assert_eq!(row.bytes_down, 0);
        assert!(!row.clean, "pre-EOF teardown is not clean");
    }

    /// The mesh→kernel error map: `Refused` carries the target's
    /// append-only denial reason VERBATIM (future/0096), and every variant
    /// lands in the seam vocabulary the 2.2 arm maps onto wire codes.
    #[test]
    fn the_dial_error_map_carries_the_refusal_reason_verbatim() {
        use proxenos_kernel::ssh::SshDialError;
        use proxenos_mesh::MeshCallError;
        match map_ssh_dial_error(MeshCallError::Refused("budget_exhausted".into())) {
            SshDialError::Refused(reason) => assert_eq!(reason, "budget_exhausted"),
            other => panic!("expected Refused, got {other:?}"),
        }
        match map_ssh_dial_error(MeshCallError::UnknownPeer("dev-x".into())) {
            SshDialError::UnknownPeer(dev) => assert_eq!(dev, "dev-x"),
            other => panic!("expected UnknownPeer, got {other:?}"),
        }
        assert!(matches!(
            map_ssh_dial_error(MeshCallError::Unreachable("gone".into())),
            SshDialError::Unavailable(_)
        ));
        assert!(matches!(
            map_ssh_dial_error(MeshCallError::SupervisorStopped),
            SshDialError::Unavailable(_)
        ));
        assert!(matches!(
            map_ssh_dial_error(MeshCallError::Protocol("empty ssh decision".into())),
            SshDialError::Protocol(_)
        ));
    }
}
