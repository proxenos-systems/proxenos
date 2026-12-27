// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Local SSH-agent socket driver. Attribution comes from the sandbox's
//! listener; the client never supplies a sandbox identity.
//!
//! gortyn/4.3: a mount that names another seat is served by the FORWARDING
//! door ([`forward`]) instead. It shares three things with this one and no
//! more: the capability site (`check_request_capabilities`, the ONE producer
//! of `capability_denied`), the accept loop (`open_door`) and the row writer.
//! Everything below describes the local door.
//!
//! Audit shape, and the one gap in it. A signing request produces up to two
//! rows in order: the grant verdict (`grant.allowed` / `grant.denied`, with
//! the ledger spend) is committed by `signing_verdict_asking` in a detached
//! task so that dropping this connection can never lose a consumed use; the request
//! row (`agent.request`) is written by `record_request` only after the
//! upstream reply, because the row reports the outcome. `serve` races the
//! sandbox's stop token (`biased`) against `drive`, so teardown that lands
//! between the two — while `round_trip` awaits the upstream — drops the
//! forward: the use is spent and `grant.allowed` exists, no signature was
//! returned, and no `agent.request` row is ever written for it. The
//! correlating record is that connection's `agent.connection_closed` with
//! reason `sandbox_closed`. Pinned by
//! `cancellation_after_a_counted_spend_keeps_its_audit_without_signing`
//! (the grant row lands, the upstream never sees the sign); the absent
//! request row is the documented consequence, not a defect to close.
//!
//! gortyn/6.4c: the door is live for runtime approval. A request only an
//! allowance covers, from a sandbox whose tag-28 axis is `prompt`, on a seat
//! with an enrolled factor, is ASKED (the ask's lifecycle is
//! `grants::signing::ask`). The same gap then covers a sandbox stop mid-ask:
//! the dropped `drive` withdraws the detached ask through its drop guard, the
//! ask's `grant.denied approval_withdrawn` lands with the sandbox as its
//! actor, the close row reads `sandbox_closed` — and no `agent.request` row
//! is written for that request, so a stop joins its withdrawn ask by SANDBOX,
//! not by `connection_id` (pinned as an absence by
//! `a_sandbox_stop_mid_sheet_withdraws_the_ask_and_closes_sandbox_closed`).
//! Daemon shutdown is the same shape. A caller that leaves mid-ask is
//! different: the door's EOF watch withdraws the ask, `drive` writes the
//! request row, and the close row reads `eof` — joined by `connection_id`.
//!
//! Backpressure, and the recorded non-goal (gortyn/3.2 S9). `serve` drives
//! at most 32 connections per sandbox and `open`'s queue holds 32 more, so
//! a sandbox holding 64 idle connections wedges its OWN door: the listener
//! refuses further connects (dropped at accept — the guest reads EOF — and
//! WARNed once per listener by the backend). That budget bounds BROKER
//! admission; what sits in front of it is bounded by the transport (the
//! IPC descriptor reserve on the Unix listeners, the `proxenos-avf`
//! backlog on the AVF port — gortyn/3.3), and what sits behind the guest's
//! socket (its relay threads and dials) is the guest's own, one root trust
//! domain. No idle
//! read deadline is applied on purpose: OpenSSH's own agent has none, and
//! a library client that opens `SSH_AUTH_SOCK` early and signs late
//! (paramiko's `Agent`, for one) would see EOF on its next request — a
//! real-client break bought for a self-DoS. Revisit at the 3.4 dogfood if
//! a wedged door is ever observed.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use proxenos_audit::{AuditLog, AuditLogExt as _};
use proxenos_capabilities::{AgentApproval, CapabilityEngine, CapabilityGrant, CheckContext};
use proxenos_grants::Requester;
use proxenos_kernel::{EnforcePosture, GrantPlane};
use proxenos_proto::audit::AgentRequestPayload;
use proxenos_sandbox::agent::{
    AGENT_DRIVEN_LIMIT, AGENT_QUEUE_DEPTH, AgentChannelHandle, AgentForwardScope, AgentScope,
    BoxedAgentStream, RefusalLine, RefusalNotice,
};
use proxenos_ssh_agent_broker::connection::{Outcome, Record, Step};
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::framing::{Frame, FrameDecoder};
use proxenos_ssh_agent_broker::identities::{ApprovalKeys, ApprovalPointer, Coverage};
use proxenos_ssh_agent_broker::message::kind;
use proxenos_ssh_agent_broker::session_bind::BindOutcome;
use proxenos_ssh_agent_broker::verdict::SignKindTag;
use proxenos_types::{CapabilityId, SandboxId, UserId};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use zeroize::Zeroizing;

// gortyn/8.1 (P8-6): the per-sandbox LOCAL door's driving half (`serve`,
// `drive`, `open`) stays Unix-only. It drives gortyn/phase-6's ask, whose
// modules (`grants::signing::ask`, `approval::sheet`) are Unix-only, and no
// Windows tier has a sandbox agent socket to feed it (HCS refuses the
// directive typed). Everything else here compiles on every platform.
#[cfg(unix)]
use crate::approval::sheet::SheetSources;
#[cfg(unix)]
use crate::grants::signing::ask::{
    Approvals, Client, ForwardedRequest, SandboxLine, SheetSource, watch_client,
};
#[cfg(unix)]
use crate::grants::signing::{AskInputs, SigningRequest, SigningVerdict, signing_verdict_asking};
#[cfg(unix)]
use proxenos_proto::audit::AgentConnectionClosedPayload;
#[cfg(unix)]
use proxenos_ssh_agent_broker::connection::{Connection, UpstreamFailure};
#[cfg(unix)]
use proxenos_ssh_agent_broker::session_bind::BindRefusal;
#[cfg(unix)]
use tokio::io::AsyncWrite;

// gortyn/4.3: the forwarding door. Mesh-crate-free, so it and its tests build
// on the mesh-less lane; the mesh adapter behind its seam is the gated half.
pub(crate) mod forward;
// gortyn/4.4: the HOST door's authority — the owner-armed pair's selector.
// No cfg gate of its own: since gortyn/8.1 it is compiled and table-tested on
// every lane, Windows included. Its listeners are gated inside it: the Unix
// socket beside the IPC socket, and since gortyn/8.3 the Windows pipe twin.
pub(crate) mod host_door;
// The forwarding door's mesh half. Every platform with the mesh since
// gortyn/8.3: the Windows host pipe door dials through it.
#[cfg(feature = "mesh")]
pub(crate) mod mesh_forward;
// gortyn/6.2: the refusal notice's line (P6-8); the door publishes it before
// answering any refusal. Wholly the per-sandbox local door's (see the note on
// `AgentBroker`), so unread on Windows.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) mod notice;
// gortyn/8.1 (P8-7, P8-7a, P8-8): the upstream agent client's one dial — a
// Unix socket, or on Windows a named pipe with a bounded busy retry and a
// server check before the first frame.
pub(crate) mod upstream;

// gortyn/8.3: the items marked `cfg_attr(windows, allow(dead_code))` in this
// module and its submodules belong to the per-sandbox LOCAL door and the
// sandbox FORWARDING mount, which have no Windows caller — no Windows tier has
// a sandbox agent socket yet (HCS refuses the directive typed; the successor
// phase's door). They stay compiled there, one verdict path (P8-6); the
// Windows host pipe door and the serving seat use the rest, which is why the
// module-wide allowance `main.rs` carried until 8.3 is gone.
#[derive(Clone)]
pub(crate) struct AgentBroker {
    pub capabilities: Arc<dyn CapabilityEngine>,
    #[cfg_attr(windows, allow(dead_code))]
    pub shutdown: CancellationToken,
    /// Doors and their detached durable work drain before the store closes.
    pub work: TaskTracker,
    #[cfg_attr(windows, allow(dead_code))]
    pub upstream: Option<PathBuf>,
    /// gortyn/4.3: whether this seat has a mesh at all — the create-time
    /// answer for a FORWARDING mount, as `upstream` is for a local one.
    /// Known at launch and never re-read: a configured mesh that is
    /// unreachable is a per-request refusal, never a create refusal.
    #[cfg_attr(windows, allow(dead_code))]
    pub mesh_configured: bool,
    pub plane: Arc<GrantPlane>,
    pub audit: Arc<dyn AuditLog>,
    pub pins: Arc<proxenos_kernel::ssh::SshPinStore>,
    /// gortyn/6.4c: the daemon-wide approval state — THE sheet permit, the
    /// helper resolved once at startup, where the factors are enrolled, and
    /// the effective timeout. ONE per daemon.
    #[cfg(unix)]
    pub approvals: Arc<Approvals>,
    /// gortyn/6.4c (P6-24): where a sheet's names come from — the daemon's
    /// own records, read per ask.
    #[cfg(unix)]
    pub sheets: Arc<SheetSources>,
}

/// WHO is asking, for the one capability site and the one driver.
///
/// gortyn/4.4: the host door is a second ASKER, not a second driver and not a
/// dummy scope. The three differ in exactly what this enum spells — where the
/// two capability ids come from, what the rows are attributed to, and whether
/// there is an attestation slot to send — and in nothing else. A host asker
/// with a fabricated [`AgentScope`] would have had to invent a nil sandbox
/// and a nil session; the nil session would then have SATISFIED a
/// session-bound capability's binding, which is the bug this shape cannot
/// express.
pub(crate) enum Ask<'a> {
    /// gortyn/phase-3's LOCAL door: one capability, this seat's own agent upstream.
    #[cfg_attr(windows, allow(dead_code))]
    Local(AgentScope),
    /// gortyn/4.3: a sandbox's forwarding mount, both capabilities pre-issued
    /// at create from the recipe's declared grants.
    #[cfg_attr(windows, allow(dead_code))]
    Sandbox {
        scope: AgentScope,
        forward: &'a AgentForwardScope,
    },
    /// gortyn/4.4: the seat's own host-side door. No sandbox, no session, no
    /// slot; the pair is the owner's, selected per request.
    Host { door: &'a host_door::HostDoor },
}

impl Ask<'_> {
    /// The sandbox this request is attributed to, for the check context.
    pub(crate) fn sandbox(&self) -> Option<SandboxId> {
        match self {
            Self::Local(scope) | Self::Sandbox { scope, .. } => Some(scope.sandbox),
            Self::Host { .. } => None,
        }
    }

    /// The rows' `sandbox_id`. EMPTY on the host door — never a nil uuid,
    /// which would read as a sandbox that exists, and which decision 9 relies
    /// on being absent to mean "host-side".
    pub(crate) fn sandbox_id(&self) -> String {
        self.sandbox()
            .map(|sandbox| sandbox.0.to_string())
            .unwrap_or_default()
    }

    /// The key-holding seat, on a forwarding ask.
    pub(crate) fn target(&self) -> Option<&str> {
        match self {
            Self::Local(_) => None,
            Self::Sandbox { forward, .. } => Some(forward.target_device_uuid.as_str()),
            Self::Host { door } => Some(door.target_device_uuid.as_str()),
        }
    }

    /// The attestation slot the open frame carries. `None` on the host door:
    /// an absent slot is decision 9's detection property for a host-side
    /// request, so the host door sends nothing rather than something empty.
    pub(crate) fn slot(&self) -> Option<forward::ForwardSlot> {
        match self {
            Self::Local(_) | Self::Host { .. } => None,
            Self::Sandbox { scope, forward } => Some(forward::ForwardSlot {
                sandbox_id: scope.sandbox.0.to_string(),
                recipe_content_hash: forward.recipe_content_hash.clone(),
            }),
        }
    }

    /// The `agent.connection_closed` reason when the door's LISTENER is shut
    /// under an open connection.
    pub(crate) fn closed(&self) -> &'static str {
        match self {
            Self::Local(_) | Self::Sandbox { .. } => "sandbox_closed",
            Self::Host { .. } => host_door::DOOR_CLOSED,
        }
    }

    /// The `capability.checked` payload's `operation_summary`.
    fn operation(&self) -> &'static str {
        match self {
            Self::Local(_) | Self::Sandbox { .. } => "agent_request",
            Self::Host { .. } => host_door::HOST_DOOR_OPERATION,
        }
    }

    /// What this door's rows name as their actor. `owner` is the value the
    /// selector READ for this request, threaded rather than re-read.
    pub(crate) fn row_actor(&self, owner: Option<UserId>) -> RowActor {
        match self {
            Self::Local(scope) | Self::Sandbox { scope, .. } => RowActor::Sandbox(scope.sandbox),
            Self::Host { .. } => RowActor::Owner(owner),
        }
    }
}

/// The actor columns one door's rows carry.
///
/// A sandbox door names its sandbox and no user; the host door names the
/// seat's OWNER and no sandbox. Never both, and never a nil uuid standing in
/// for the absent one — an all-`None` row is the tree's kernel-initiated
/// idiom and reads correctly, a nil uuid does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowActor {
    Sandbox(SandboxId),
    /// `None` on a seat whose owner row does not exist yet.
    Owner(Option<UserId>),
}

impl RowActor {
    /// The audit entry's `(user, session, task, sandbox)` tuple.
    fn actors(
        self,
    ) -> (
        Option<UserId>,
        Option<proxenos_types::SessionId>,
        Option<proxenos_types::TaskId>,
        Option<SandboxId>,
    ) {
        match self {
            Self::Sandbox(sandbox) => (None, None, None, Some(sandbox)),
            Self::Owner(owner) => (owner, None, None, None),
        }
    }
}

/// The pair one request was judged under, for its row.
pub(crate) struct Checked {
    pub(crate) presence: CapabilityId,
    /// `None` on the local door, which crosses nothing.
    pub(crate) forward: Option<CapabilityId>,
    /// The host door's owner, for the rows this request writes.
    pub(crate) owner: Option<UserId>,
    /// gortyn/6.4c (O2): the tag-28 rung the presence check JUDGED — the held
    /// grant's, read from the one check's pass, never by a second check or a
    /// later read. Only the local door reads it (whether its sandbox may ask).
    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) approval: AgentApproval,
}

/// A capability id as a row field; empty when there was none to name.
fn render(id: Option<CapabilityId>) -> String {
    id.map(|id| id.0.to_string()).unwrap_or_default()
}

impl AgentBroker {
    /// The caller owns connection lifetime, including sandbox teardown. The
    /// verifier separately owns its spend/audit task if this future is dropped.
    /// `notice` is this sandbox's refusal notice (gortyn/6.2), which `drive`
    /// publishes before it answers any refusal; `line` is its approval line
    /// and backoff (gortyn/6.4c, H1/H2), shared by its connections.
    #[cfg(unix)]
    pub async fn serve<S>(
        &self,
        scope: AgentScope,
        notice: RefusalNotice,
        line: Arc<SandboxLine>,
        socket: S,
        stop: CancellationToken,
    ) where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        self.serve_since(SystemTime::now(), scope, notice, line, socket, stop)
            .await;
    }

    /// [`Self::serve`], with the moment that serving the connection started.
    #[cfg(unix)]
    async fn serve_since<S>(
        &self,
        started_at: SystemTime,
        scope: AgentScope,
        notice: RefusalNotice,
        line: Arc<SandboxLine>,
        mut socket: S,
        stop: CancellationToken,
    ) where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let sandbox = scope.sandbox;
        let connection = uuid::Uuid::new_v4().to_string();
        let mut requests = 0;
        let reason = tokio::select! {
            biased;
            () = stop.cancelled() => "sandbox_closed",
            reason = self.drive(scope, &line, &notice, &connection, &mut socket, &mut requests) => reason,
        };
        // Drop the stream before the final audit await so teardown promptly
        // revokes access even if the audit store is busy.
        drop(socket);
        self.audit
            .append_or_log(proxenos_audit::build_event(
                AgentConnectionClosedPayload {
                    sandbox_id: sandbox.0.to_string(),
                    connection_id: connection,
                    reason: reason.to_owned(),
                    requests,
                    duration_us: wall_micros(started_at),
                    // A LOCAL connection: the gortyn/4.2 appends describe the
                    // other seat, and there is none. Empty, never a default
                    // that could read as one.
                    peer_device_uuid: String::new(),
                    direction: String::new(),
                    // The local door has no mesh peer to name.
                    presenting_endpoint_id: String::new(),
                    correlation_id: String::new(),
                },
                None,
                None,
                None,
                Some(sandbox),
            ))
            .await;
    }

    /// The door's coverage for one read (P6-22). At `off` nothing is read:
    /// every plain upstream key is listed unevaluated, as always — an empty
    /// set here is not an empty answer. At `audit` and `on`, the keys a
    /// STANDING record covers and the keys an ALLOWANCE covers, from one read
    /// of the installed set; at `audit` the broker neither orders nor
    /// decorates (advisory), so the listing is today's while the rows'
    /// `key_covered` says what `on` would do.
    #[cfg_attr(windows, allow(dead_code))]
    fn coverage(&self) -> DoorCoverage {
        let posture = self.plane.posture();
        if !posture.evaluates() {
            return DoorCoverage {
                standing: Vec::new(),
                allowance: Vec::new(),
                advisory: true,
            };
        }
        let read = self
            .plane
            .signing_key_coverage(Requester::SelfSeat, now_unix());
        let parse = |keys: Vec<String>| -> Vec<Fingerprint> {
            keys.into_iter()
                .filter_map(|key| Fingerprint::parse(&key).ok())
                .collect()
        };
        DoorCoverage {
            standing: parse(read.standing),
            allowance: parse(read.allowance),
            advisory: posture != EnforcePosture::On,
        }
    }

    /// P6-7's pointer for THIS sandbox (O6, Q06): askable iff its axis — the
    /// rung the one capability check judged (O2) — is `prompt` AND this seat
    /// can ask (a helper, a factor enrolled: the ask's own read). Read per
    /// request, and only where a comment will carry it.
    #[cfg(unix)]
    async fn pointer(&self, coverage: &DoorCoverage, axis: AgentApproval) -> ApprovalPointer {
        let decorated = !coverage.advisory && !coverage.allowance.is_empty();
        let prompt = axis == AgentApproval::Prompt;
        ApprovalPointer::for_sandbox(
            prompt,
            decorated && prompt && self.approvals.can_ask(axis).await,
        )
    }

    #[cfg(unix)]
    async fn drive<S>(
        &self,
        scope: AgentScope,
        sandbox_line: &Arc<SandboxLine>,
        notice: &RefusalNotice,
        connection: &str,
        socket: &mut S,
        requests: &mut u64,
    ) -> &'static str
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let sandbox = scope.sandbox;
        let mut driver = Connection::new();
        let mut upstream = None;
        let mut bind_attempt = None;
        let mut tainted = false;
        let mut buffer = Zeroizing::new([0u8; 8192]);
        // gortyn/6.4c: set once the door's EOF watch saw the caller leave (or
        // its socket fail) while a verdict was pending. From then on the
        // socket is never read again: what the watch buffered is served in
        // order, every later sign is withdrawn before it can ask, and the
        // connection ends.
        let mut left: Option<Client> = None;
        // What the watch read while a verdict was pending, owed to the driver
        // after that request's reply and before its next frame.
        let mut replay: Option<Zeroizing<Vec<u8>>> = None;
        loop {
            // Drain complete frames before reading again: this also handles a
            // client that pipelines several requests in one socket write.
            loop {
                // The watched bytes go in after the previous request's reply,
                // before anything read later, so replies stay in request order
                // (6.4b's call G).
                if let Some(bytes) = replay.take()
                    && driver.push(&bytes).is_err()
                {
                    return "framing";
                }
                // The pre-check reads membership only (`covers`: standing ∪
                // allowance, so an explicit request for a key an allowance
                // covers reaches the verdict, never `key_not_covered` — the
                // pure driver's boolean still bypasses coverage at `off` and
                // `audit`; the row keeps the three-valued posture). The
                // pointer is the identities answer's, computed per request.
                let coverage = self.coverage();
                let step = match driver.next(&coverage.view(ApprovalPointer::Unavailable)) {
                    Ok(Some(step)) => step,
                    Ok(None) => break,
                    Err(_) => return "framing",
                };
                *requests += 1;
                let started = Instant::now();
                let checked = match self
                    .check_request_capabilities(
                        &Ask::Local(scope),
                        connection,
                        &step,
                        tainted,
                        started,
                    )
                    .await
                {
                    Ok(checked) => checked,
                    Err(denied) => {
                        drop(step); // Any unresolved effect poisons the connection; close below.
                        // gortyn/6.2: the capability site's refusal is a refusal
                        // like any other, so its notice lands before the FAILURE
                        // byte and the close; it carries the row's own reason.
                        let line = notice::notice_for_row(
                            time::OffsetDateTime::now_utc(),
                            &denied.row,
                            None,
                            |key| coverage.covers(key),
                        );
                        self.record_request(denied.actor, denied.row, started).await;
                        publish_notice(notice, sandbox, line).await;
                        let _ = socket.write_all(&[0, 0, 0, 1, 5]).await;
                        return denied.close_reason;
                    }
                };
                let mut grant_id = None;
                let mut advisory_denial = None;
                let mut timeout_secs = None;
                let mut close_after_reply = None;
                let (reply, record) = match step {
                    Step::Reply { frame, record } => (frame, record),
                    Step::Identities(pending) => {
                        match self.round_trip(&mut upstream, &[0, 0, 0, 1, 11]).await {
                            Ok(frame) => {
                                let fresh = self.coverage();
                                let pointer = self.pointer(&fresh, checked.approval).await;
                                pending.answer(&frame, &fresh.view(pointer))
                            }
                            Err(error) => {
                                close_after_reply = error.close_reason();
                                match error {
                                    UpstreamError::Unavailable | UpstreamError::Io => {
                                        pending.unavailable()
                                    }
                                    UpstreamError::Framing => {
                                        pending.failed(UpstreamFailure::ReplyNotFramed)
                                    }
                                }
                            }
                        }
                    }
                    Step::Sign(pending) => {
                        let context = pending.context();
                        let signed = pending.request();
                        // O1's withdrawal, for this sign: a child of the
                        // daemon's shutdown; the EOF watch cancels it when the
                        // caller leaves; its guard cancels it if this future
                        // is dropped (a sandbox stop), so the DETACHED ask
                        // still ends and writes its row. A caller already
                        // gone: withdrawn before it can take a place.
                        let withdraw = self.shutdown.child_token();
                        if left.is_some() {
                            withdraw.cancel();
                        }
                        let _withdrawn_if_dropped = withdraw.clone().drop_guard();
                        let ask = AskInputs::new(
                            self.approvals.clone(),
                            sandbox_line.clone(),
                            // O2: the rung the one presence check judged.
                            checked.approval,
                            SheetSource::Records(self.sheets.clone()),
                            withdraw.clone(),
                            // The approved frame IS the forwarded frame (P6-2).
                            ForwardedRequest {
                                key_blob: signed.key_blob.to_vec(),
                                data: Zeroizing::new(signed.data.to_vec()),
                                flags: signed.flags,
                            },
                        );
                        let verdict = signing_verdict_asking(
                            &self.plane,
                            &self.audit,
                            &self.work,
                            SigningRequest {
                                key_fp: context.key_fp.as_str(),
                                requester: Requester::SelfSeat,
                                kind: context.sign_kind(),
                                now: now_unix(),
                                // The local door's two `None`s, each a
                                // property of being local: no per-request
                                // snapshot (the live handle is the only set
                                // there is) and no presented endpoint.
                                set: None,
                                presenting_endpoint_id: String::new(),
                                budget: None,
                                denial_request: None,
                                // gortyn/5.3 P5-4 (future/0150's signing
                                // half): the LISTENER's sandbox, fixed at
                                // create — the verdict rows' actor_sandbox.
                                sandbox: Some(sandbox),
                            },
                            ask,
                        );
                        // The caller is watched for the verdict's whole wait
                        // (P6-21, Q3): its EOF withdraws the ask, and what it
                        // pipelines meanwhile is kept for the driver.
                        let decision = if left.is_some() {
                            verdict.await
                        } else {
                            let (decision, bytes, client) =
                                watch_client(socket, &withdraw, verdict).await;
                            replay = Some(bytes);
                            if client != Client::Open {
                                left = Some(client);
                            }
                            decision
                        };
                        grant_id = decision.grant_id;
                        advisory_denial = decision.advisory_denial;
                        timeout_secs = decision.approval_timeout_secs;
                        match decision.verdict {
                            SigningVerdict::Refuse { reason } => pending.deny(reason),
                            SigningVerdict::Sign => {
                                let forward = pending.allow();
                                match self
                                    .round_trip(&mut upstream, &forward.upstream_frame)
                                    .await
                                {
                                    Ok(frame) => forward.relay(&frame),
                                    Err(error) => {
                                        close_after_reply = error.close_reason();
                                        match error {
                                            UpstreamError::Unavailable | UpstreamError::Io => {
                                                forward.unavailable()
                                            }
                                            UpstreamError::Framing => {
                                                forward.failed(UpstreamFailure::ReplyNotFramed)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                };
                let reply = Zeroizing::new(reply);
                let current_bind = record.bind;
                if let Some(bind) = current_bind {
                    bind_attempt = Some(bind);
                    tainted |= bind == BindOutcome::Refused(BindRefusal::Forwarding);
                }
                let posture = self.plane.posture();
                let mut row = request_row(
                    &sandbox.0.to_string(),
                    connection,
                    record,
                    posture,
                    CoverageCheck::at(posture),
                    grant_id,
                    advisory_denial,
                    micros(started),
                );
                row.presence_capability = scope.capability.0.to_string();
                stamp_connection(&mut row, bind_attempt, tainted);
                // gortyn/6.2 (P6-8, P6-9; the flow's step 9, Q07): a refusal's
                // notice is where the guest reads it BEFORE the refusal is
                // answered — the container's file renamed into place, a VM
                // tier's slot set. `None` for a served request (an `audit`
                // advisory collapse included), so nothing is written. An ask's
                // refusal carries the timeout its row records (gortyn/6.4c).
                let line = notice::notice_for_row(
                    time::OffsetDateTime::now_utc(),
                    &row,
                    timeout_secs,
                    |key| coverage.covers(key),
                );
                self.record_request(RowActor::Sandbox(sandbox), row, started)
                    .await;
                publish_notice(notice, sandbox, line).await;
                if socket.write_all(&reply).await.is_err() {
                    // A caller the watch saw leave is the actor of this
                    // failure too (O1's close-row meaning), not the socket.
                    return if left == Some(Client::Gone) {
                        "eof"
                    } else {
                        "io"
                    };
                }
                if let Some(reason) = close_after_reply {
                    return reason;
                }
            }
            match left {
                Some(Client::Gone) => {
                    return if driver.finish().is_ok() {
                        "eof"
                    } else {
                        "framing"
                    };
                }
                Some(Client::Failed) => return "io",
                Some(Client::Open) | None => {}
            }
            match socket.read(&mut buffer[..]).await {
                Ok(0) => {
                    return if driver.finish().is_ok() {
                        "eof"
                    } else {
                        "framing"
                    };
                }
                Ok(n) => {
                    if driver.push(&buffer[..n]).is_err() {
                        return "framing";
                    }
                }
                Err(_) => return "io",
            }
        }
    }

    /// THE capability site, for every door: the presence capability (tag 28)
    /// and then — for a forwarding door only — `AgentForward{[its target]}`
    /// (tag 29), per REQUEST, after the pure driver has classified the frame
    /// and before any upstream or mesh contact, whatever the seat's
    /// enforcement mode. The engine re-validates kind, holder binding,
    /// revocation and coverage on every call, so a capability revoked under
    /// an open connection refuses its next request.
    ///
    /// The requested forward value is EXACTLY `{the target}` and never the
    /// empty set: that is the lattice bottom, which every held forward
    /// capability covers, so an empty request would pass a capability minted
    /// for any other seat.
    ///
    /// The HOST door (gortyn/4.4) differs in WHERE its two ids come from and
    /// in nothing else: it has no create-time scope, so it selects the
    /// owner's live User-bound pair here, per request, and then runs the same
    /// two checks with NO calling session. Selection finds candidates; the
    /// engine stays the judge, and a half revoked between the two fails the
    /// check rather than falling through to another candidate.
    ///
    /// This fn is the ONLY producer of the denial, on both payloads — the
    /// refusal row AND the connection's close reason leave here together. The
    /// row names WHICH check failed: `presence_capability` always, and
    /// `forward_capability` iff tag 29 was the one that refused. An UNARMED
    /// host door leaves BOTH empty and writes no `capability.denied` engine
    /// row at all: the engine judged nothing, and a fabricated row would
    /// claim it had.
    async fn check_request_capabilities(
        &self,
        ask: &Ask<'_>,
        connection: &str,
        step: &Step<'_>,
        tainted: bool,
        started: Instant,
    ) -> Result<Checked, Box<CapabilityDenied>> {
        let reason = "capability_denied";
        let refuse =
            |presence: Option<CapabilityId>, forward: Option<CapabilityId>, actor: RowActor| {
                let request = match step {
                    Step::Reply { record, .. } => record.request,
                    Step::Identities(_) => kind::REQUEST_IDENTITIES,
                    Step::Sign(_) => kind::SIGN_REQUEST,
                };
                Box::new(CapabilityDenied {
                    row: AgentRequestPayload {
                        sandbox_id: ask.sandbox_id(),
                        connection_id: connection.to_owned(),
                        message_type: request.into(),
                        outcome: "refused".into(),
                        reason: reason.into(),
                        // A forwarding door reports no enforcement mode: no local
                        // grant verdict runs there, so it does not read one.
                        posture: match ask {
                            Ask::Local(_) => self.plane.posture().as_str().into(),
                            Ask::Sandbox { .. } | Ask::Host { .. } => String::new(),
                        },
                        presence_capability: render(presence),
                        forward_capability: render(forward),
                        duration_us: micros(started),
                        tainted,
                        ..Default::default()
                    },
                    close_reason: reason,
                    actor,
                })
            };

        // The host door's authority is found first, and an unarmed door never
        // reaches the engine.
        let (presence, forward, owner) = match ask {
            Ask::Local(scope) => (scope.capability, None, None),
            Ask::Sandbox { scope, forward } => (
                scope.capability,
                Some((forward.capability, forward.target_device_uuid.as_str())),
                None,
            ),
            Ask::Host { door } => match door.armed_pair(&*self.capabilities, &self.plane).await {
                Ok(pair) => (
                    pair.presence,
                    Some((pair.forward, door.target_device_uuid.as_str())),
                    Some(pair.owner),
                ),
                Err(unarmed) => {
                    return Err(refuse(None, None, RowActor::Owner(unarmed.owner)));
                }
            },
        };
        let actor = ask.row_actor(owner);
        let context = || CheckContext {
            calling_task: None,
            calling_session: match ask {
                Ask::Local(scope) | Ask::Sandbox { scope, .. } => Some(scope.session),
                // The host door established ownership itself, over a
                // uid-checked socket; there is no session to name, and a
                // session-bound capability therefore answers
                // `binding_mismatch` rather than passing.
                Ask::Host { .. } => None,
            },
            calling_sandbox: ask.sandbox(),
            operation_summary: ask.operation().into(),
        };
        let Ok(presence_pass) = self
            .capabilities
            .check(
                presence,
                &CapabilityGrant::agent_brokering_presence(),
                context(),
            )
            .await
        else {
            return Err(refuse(Some(presence), None, actor));
        };
        // O2 (gortyn/6.4c): the rung THIS check judged — the held grant's —
        // never a probe with `prompt` and never a later `get()`, so
        // `capability_denied` keeps its one producer. A pass reporting none
        // cannot come from a tag-28 check; read as `deny`, fail-closed.
        let approval = presence_pass
            .agent_approval()
            .unwrap_or(AgentApproval::Deny);
        let Some((forward, target)) = forward else {
            return Ok(Checked {
                presence,
                forward: None,
                owner,
                approval,
            });
        };
        if self
            .capabilities
            .check(
                forward,
                &CapabilityGrant::AgentForward {
                    target_device_uuids: vec![target.to_owned()],
                },
                context(),
            )
            .await
            .is_err()
        {
            return Err(refuse(Some(presence), Some(forward), actor));
        }
        Ok(Checked {
            presence,
            forward: Some(forward),
            owner,
            approval,
        })
    }

    // Once a request is judged, its audit owns its lifetime. Sandbox teardown
    // may close the client while storage is busy, but must not discard the row.
    async fn record_request(
        &self,
        actor: RowActor,
        mut row: AgentRequestPayload,
        started: Instant,
    ) {
        let audit = self.audit.clone();
        let pins = self.pins.clone();
        if let Err(error) = self
            .work
            .spawn(async move {
                // Optional pin decoration must share the audit's lifetime too:
                // waiting for the pin file must not make a judged row cancellable.
                crate::grants::signing::decorate_request(&pins, &mut row).await;
                row.duration_us = micros(started);
                let (user, session, task, sandbox) = actor.actors();
                let event = proxenos_audit::build_event(row, user, session, task, sandbox);
                audit.append_or_log(event).await;
            })
            .await
        {
            tracing::error!(%error, "agent request audit task failed");
        }
    }

    #[cfg_attr(windows, allow(dead_code))]
    async fn round_trip(
        &self,
        stream: &mut Option<upstream::Upstream>,
        request: &[u8],
    ) -> Result<Frame, UpstreamError> {
        if stream.is_none() {
            let path = self.upstream.as_ref().ok_or(UpstreamError::Unavailable)?;
            // Counts nothing: the local door's bound is its driven limit, and
            // this dial has no Windows caller (Unix's `connect` is async, so a
            // dropped request cancels it).
            *stream = Some(
                upstream::dial(path, ())
                    .await
                    .map_err(|_| UpstreamError::Unavailable)?,
            );
        }
        let agent = stream.as_mut().expect("connected above");
        // Once connected, any broken exchange is terminal for this client.
        // Resetting the stream would silently reopen it for a pipelined
        // request after a possibly successful signature write.
        agent
            .write_all(request)
            .await
            .map_err(|_| UpstreamError::Io)?;
        read_frame(agent).await
    }
}

/// Startup-only reachability probe of the configured upstream agent socket
/// (gortyn/3.4 P3-10). LOG-ONLY by contract: `available()` means "an
/// upstream is configured", never "reachable", and an unreachable upstream
/// stays a per-request `upstream_unavailable` refusal — this probe feeds
/// nothing but the startup line. It only connects: a macOS privacy (TCC)
/// denial surfaces at `connect(2)`, and sending nothing means no upstream
/// prompt is raised on the operator's behalf. The stream is dropped
/// unread, so a strict agent sees an empty connection, which every agent
/// tolerates. On Windows the same dial the doors use (gortyn/8.1): a busy
/// pipe is retried to the same deadline, and a server outside the admitted
/// set is refused before the connection is handed back.
///
/// The bound, per platform (gortyn/8.1 review F4, D5). Unix: this timeout
/// around `connect(2)`, unchanged — `connect` is async, so the timer bounds
/// it. Windows: no timer here; the dial carries its own. Its busy retry stops
/// at the deadline, and since gortyn/phase-8 review W52 the synchronous pipe
/// open (`CreateFileW`) and owner read (`GetSecurityInfo`) run off the
/// runtime under the dial's outer timer, one busy pause past the deadline
/// (`upstream::open_checked`), so a stalled open answers `TimedOut` too. A
/// second timer here, at the deadline, could only race the retry and mask
/// its "the pipe stayed busy" wording.
pub(crate) async fn probe_upstream(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    let dialed = {
        use upstream::UPSTREAM_PROBE_DEADLINE;
        tokio::time::timeout(UPSTREAM_PROBE_DEADLINE, upstream::dial(path, ()))
            .await
            .map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("no answer within {UPSTREAM_PROBE_DEADLINE:?}"),
                )
            })?
    };
    #[cfg(windows)]
    let dialed = upstream::dial(path, ()).await;
    dialed.map(drop)
}

/// The remedy the probe's WARN names, per OS (gortyn/8.1 review F5, D2): the
/// macOS privacy (TCC) hint on macOS only, the agent service on Windows, and
/// none elsewhere — a Linux seat has no System Settings to check.
const PROBE_FAILURE_HINT: &str = if cfg!(target_os = "macos") {
    " (macOS: check System Settings › Privacy & Security for proxd)"
} else if cfg!(windows) {
    " (Windows: is the OpenSSH ssh-agent service running? Get-Service ssh-agent)"
} else {
    ""
};

/// The startup diagnostic, kept with the probe so both outcomes use one renderer.
pub(crate) async fn report_upstream_probe(path: Option<&std::path::Path>, source: &str) {
    match path {
        None => tracing::info!(
            target: "agent",
            source = source,
            "upstream agent socket"
        ),
        Some(path) => match probe_upstream(path).await {
            Ok(()) => tracing::info!(
                target: "agent",
                source = source,
                path = %upstream_path_for_log(path),
                probe = "ok",
                "upstream agent socket"
            ),
            Err(error) => tracing::warn!(
                target: "agent",
                source = source,
                path = %upstream_path_for_log(path),
                probe = "failed",
                %error,
                "upstream agent socket unreachable — the door will answer \
                 upstream_unavailable{PROBE_FAILURE_HINT}"
            ),
        },
    }
}

/// Escape controls and non-ASCII bytes without allocating an unbounded copy of
/// an environment/config path. The actual connect still uses the original path.
///
/// gortyn/8.1 (P8-9): a named-pipe path keeps its backslashes literal, so it
/// reads as the operator typed it (`\\.\pipe\openssh-ssh-agent`, not
/// `\\\\.\\pipe\\…`); every other byte is escaped exactly as for a
/// socket path, whose rendering is unchanged.
fn upstream_path_for_log(path: &std::path::Path) -> String {
    const MAX_PATH_BYTES: usize = 256;
    let pipe = proxenos_ipc::is_local_pipe_path(path);
    let bytes = path.as_os_str().as_encoded_bytes();
    let mut rendered = String::new();
    for &byte in &bytes[..bytes.len().min(MAX_PATH_BYTES)] {
        if pipe && byte == b'\\' {
            rendered.push('\\');
        } else {
            rendered.extend(byte.escape_ascii().map(char::from));
        }
    }
    if bytes.len() > MAX_PATH_BYTES {
        rendered.push_str("...[truncated]");
    }
    rendered
}

impl AgentBroker {
    /// The create-time gate (P4-33), target-aware and decided HERE so that no
    /// backend carries forwarding policy.
    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) fn available(&self, forward_target: Option<&str>) -> bool {
        match forward_target {
            // Unchanged for every local mount, on every tier: a seat with no
            // upstream refuses a local create exactly as it did in phase 3.
            None => self.upstream.is_some(),
            // A forwarding mount needs no local upstream — the keys are the
            // TARGET seat's. What it needs is a mesh.
            Some(_) => self.mesh_configured,
        }
    }

    /// The LOCAL door. The forwarding door is [`forward::AgentDoors`], which
    /// is also the sink the daemon installs. Every connection of the sandbox
    /// shares its one `notice` (gortyn/6.2) and its one approval line and
    /// backoff (gortyn/6.4c, H1/H2): created HERE, once per sandbox, and
    /// dropped with the door — no daemon-wide map to grow (Q1).
    #[cfg(unix)]
    pub(crate) fn open(&self, scope: AgentScope, notice: RefusalNotice) -> AgentChannelHandle {
        let broker = self.clone();
        let sandbox_line = Arc::new(SandboxLine::new());
        open_door(&self.shutdown, &self.work, move |socket, stop| {
            let broker = broker.clone();
            let notice = notice.clone();
            let sandbox_line = sandbox_line.clone();
            async move {
                broker
                    .serve(scope, notice, sandbox_line, socket, stop)
                    .await
            }
        })
    }
}

/// One sandbox door's accept loop, shared by the local and the forwarding
/// door: `serve_one` drives a single accepted connection to its end. At most
/// [`AGENT_DRIVEN_LIMIT`] connections are driven at once and
/// [`AGENT_QUEUE_DEPTH`] more wait unserved. For a forwarding door that bound
/// is also its cap on concurrent mesh streams (P4-45): a stream exists only
/// for a DRIVEN connection, one each.
pub(crate) fn open_door<F, Fut>(
    shutdown: &CancellationToken,
    work: &TaskTracker,
    serve_one: F,
) -> AgentChannelHandle
where
    F: Fn(BoxedAgentStream, CancellationToken) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let (sender, mut receiver) = tokio::sync::mpsc::channel::<BoxedAgentStream>(AGENT_QUEUE_DEPTH);
    let stop = shutdown.child_token();
    let serving_stop = stop.clone();
    // Track the producer itself, not only the append it may spawn later.
    // Otherwise shutdown can observe no writers just before a door starts
    // its final close-row append. This task drains every connection below.
    work.spawn(async move {
        let mut tasks = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                biased;
                () = serving_stop.cancelled() => break,
                Some(done) = tasks.join_next() => {
                    if let Err(error) = done { tracing::error!(%error, "agent connection task failed"); }
                }
                next = receiver.recv(), if tasks.len() < AGENT_DRIVEN_LIMIT => {
                    let Some(socket) = next else { break; };
                    tasks.spawn(serve_one(socket, serving_stop.clone()));
                }
            }
        }
        serving_stop.cancel();
        // Queued sockets have no serve task to close them. Release them
        // before waiting for active tasks' final audit writes.
        drop(receiver);
        // Each serve closes its stream before its final audit await.
        while let Some(done) = tasks.join_next().await {
            if let Err(error) = done {
                tracing::error!(%error, "agent connection shutdown failed");
            }
        }
    });
    AgentChannelHandle::new(sender, stop)
}

/// Publish one refusal's notice (gortyn/6.2) where the sandbox reads it,
/// returning once it is there. The notice is legibility, never a control: a
/// failed write is a WARN, the previous notice stays, and the refusal is
/// answered regardless.
#[cfg_attr(windows, allow(dead_code))]
async fn publish_notice(notice: &RefusalNotice, sandbox: SandboxId, line: Option<RefusalLine>) {
    let Some(line) = line else {
        return;
    };
    if let Err(error) = notice.publish(line).await {
        tracing::warn!(
            target: "agent",
            %sandbox,
            %error,
            "agent refusal notice not written; the refusal is answered regardless"
        );
    }
}

/// The capability site's refusal, whole: the row, the close reason, and who
/// the row names.
///
/// The actor is resolved at the SITE rather than by the caller because the
/// host door's owner is only known once the selector has read it, and a
/// re-read at row time could name an owner this verdict never saw.
struct CapabilityDenied {
    row: AgentRequestPayload,
    close_reason: &'static str,
    actor: RowActor,
}

#[derive(Debug)]
pub(crate) enum UpstreamError {
    Unavailable,
    Io,
    Framing,
}

impl UpstreamError {
    pub(crate) fn close_reason(&self) -> Option<&'static str> {
        match self {
            Self::Unavailable => None,
            Self::Io => Some("io"),
            Self::Framing => Some("framing"),
        }
    }

    fn from_read(error: std::io::Error) -> Self {
        if error.kind() == std::io::ErrorKind::UnexpectedEof {
            Self::Framing
        } else {
            Self::Io
        }
    }
}

pub(crate) async fn read_frame<S: AsyncRead + Unpin>(
    stream: &mut S,
) -> Result<Frame, UpstreamError> {
    let mut header = [0u8; 4];
    stream
        .read_exact(&mut header)
        .await
        .map_err(UpstreamError::from_read)?;
    let mut decoder = FrameDecoder::new();
    decoder.push(&header).map_err(|_| UpstreamError::Framing)?;
    // Validate the announced length BEFORE allocating its body.
    let mut body = Zeroizing::new(vec![0; u32::from_be_bytes(header) as usize]);
    stream
        .read_exact(&mut body)
        .await
        .map_err(UpstreamError::from_read)?;
    decoder.push(&body).map_err(|_| UpstreamError::Framing)?;
    decoder
        .next_frame()
        .map_err(|_| UpstreamError::Framing)?
        .ok_or(UpstreamError::Framing)
}

/// The local door's coverage for one read (gortyn/6.4c, P6-22): the keys a
/// standing record covers, the keys an allowance covers (empty at `off`,
/// where nothing is read), and whether the
/// posture is advisory (`off` or `audit`: the broker then neither refuses
/// for coverage nor orders the listing, and a comment carries only the
/// `Unavailable` pointer).
#[cfg_attr(windows, allow(dead_code))]
struct DoorCoverage {
    standing: Vec<Fingerprint>,
    allowance: Vec<Fingerprint>,
    advisory: bool,
}

impl DoorCoverage {
    /// Whether a standing record or an allowance covers `key`: the keys that
    /// get lines of their own in the sandbox's refusal notice. None at `off`.
    #[cfg_attr(windows, allow(dead_code))]
    fn covers(&self, key: &Fingerprint) -> bool {
        self.standing.contains(key) || self.allowance.contains(key)
    }

    /// The broker's view, with the pointer a human-in-loop key's comment
    /// carries for this sandbox. The hook is ALWAYS filled — that is how the
    /// broker tells the local door from the tenant and the forwarding door
    /// (`None`): only the local door's listed keys carry a notice pointer,
    /// at every posture (`future/0214`).
    #[cfg_attr(windows, allow(dead_code))]
    fn view(&self, pointer: ApprovalPointer) -> Coverage<'_> {
        Coverage {
            keys: &self.standing,
            advisory: self.advisory,
            approval: Some(ApprovalKeys {
                keys: &self.allowance,
                pointer,
            }),
        }
    }
}

/// Whether a row's key-coverage check RAN — what the presence of
/// `key_covered` records (absent = no check ran). The seat's posture is the
/// answer only on the local door: a PEER's coverage is enforced at every
/// posture (decision 4), so a key-holding seat at `off` still ran it, and the
/// dialing door ran none of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoverageCheck {
    Ran,
    NotRun,
}

impl CoverageCheck {
    /// The local door's rule: the check runs iff the posture evaluates.
    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) fn at(posture: EnforcePosture) -> Self {
        if posture.evaluates() {
            Self::Ran
        } else {
            Self::NotRun
        }
    }
}

/// The ONE `Record` -> `AgentRequestPayload` mapping, shared by the local
/// door and the `proxenos/ssh-agent/1` key-holding seat (gortyn/4.2). `sandbox_id`
/// is a string rather than a [`SandboxId`] because a SERVED mesh row has no
/// local sandbox: its attribution is the peer, in-payload. The two callers
/// must not grow separate mappings — a row that said `destination_bound` on
/// one door and nothing on the other would be a silent reporting split.
#[allow(clippy::too_many_arguments)]
pub(crate) fn request_row(
    sandbox_id: &str,
    connection: &str,
    record: Record,
    posture: EnforcePosture,
    coverage: CoverageCheck,
    grant_id: Option<String>,
    advisory_denial: Option<proxenos_grants::DenyReason>,
    duration_us: u64,
) -> AgentRequestPayload {
    let (outcome, reason, detail) = match record.outcome {
        Outcome::Served => ("served", "", ""),
        Outcome::Refused { reason, detail } => ("refused", reason, detail.unwrap_or_default()),
    };
    let mut row = AgentRequestPayload {
        sandbox_id: sandbox_id.to_owned(),
        connection_id: connection.to_owned(),
        message_type: record.request.into(),
        outcome: outcome.to_owned(),
        reason: reason.to_owned(),
        detail: detail.to_owned(),
        key_fingerprint: record.key_fp.map(|fp| fp.to_string()).unwrap_or_default(),
        posture: posture.as_str().to_owned(),
        grant_id: grant_id.unwrap_or_default(),
        advisory_denial: advisory_denial
            .map(|r| r.as_str().to_owned())
            .unwrap_or_default(),
        duration_us,
        tainted: reason == "tainted",
        is_forwarding: record.is_forwarding,
        ..Default::default()
    };
    if let Some(fingerprint) = record.bind_hostkey_fp {
        row.destination_fingerprint = fingerprint.to_string();
        row.bound_by = "session_bind".into();
    }
    if let Some(counts) = record.identities {
        row.identities_answered = Some(counts.listed);
        row.identities_withheld = Some(counts.withheld);
    }
    if let Some(context) = record.context {
        // This describes the observed authentication request, not a guessed
        // software version. SSHSIG has no destination capability to classify.
        if context.kind == SignKindTag::Userauth {
            row.client_capability = if context.dest_hostkey_fp.is_some() {
                "destination_bound"
            } else {
                "destination_unbound"
            }
            .into();
        }
        row.sign_kind = match context.kind {
            SignKindTag::Userauth => "userauth",
            SignKindTag::Sshsig => "sshsig",
        }
        .to_owned();
        row.service = if context.kind == SignKindTag::Userauth {
            "ssh-connection"
        } else {
            ""
        }
        .to_owned();
        row.user = context.user.unwrap_or_default();
        row.namespace = context.namespace.unwrap_or_default();
        row.destination_fingerprint = context
            .dest_hostkey_fp
            .map(|fp| fp.to_string())
            .unwrap_or_default();
        row.bound_by = context
            .bound_by
            .map(|b| b.as_str().to_owned())
            .unwrap_or_default();
        row.key_covered = (coverage == CoverageCheck::Ran).then_some(context.key_covered);
        row.tainted |= context.tainted;
    }
    row
}

/// What a CONNECTION carries into each of its request rows: the bind it
/// attempted and whether it is tainted. The ONE mapping for the four doors'
/// rows (the local door, the forwarding door, and the key-holding seat's
/// request and denial rows), so the `bind_attempt` vocabulary cannot drift
/// between them (gortyn/4.6 review F-97). The forwarding door overrides only
/// its own case — a verified bind the key-holding seat refused to record.
pub(crate) fn stamp_connection(
    row: &mut AgentRequestPayload,
    bind_attempt: Option<BindOutcome>,
    tainted: bool,
) {
    row.tainted |= tainted;
    row.bind_attempt = match bind_attempt {
        None => "",
        Some(BindOutcome::Verified) => "verified",
        Some(BindOutcome::Refused(_)) => "refused",
    }
    .into();
}

pub(crate) fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Microseconds on the wall clock since `started_at`: what `duration_us` of
/// `agent.connection_closed` means at every seat. Not `Instant`, which leaves
/// out the time the host slept on Linux and macOS and counts it on Windows
/// (owed/release-readiness/t13/207). A clock set back past the start gives 0.
pub(crate) fn wall_micros(started_at: SystemTime) -> u64 {
    started_at
        .elapsed()
        .map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX))
}

/// How long one request took: `duration_us` of `agent.request`.
pub(crate) fn micros(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX)
}

#[cfg(all(test, unix))]
mod tests;

#[cfg(test)]
mod notice_tests;

// gortyn/6.4c: the door goes live — P6-22's coverage table, P6-24 through the
// door, and the door-level pins 6.4b owed.
#[cfg(all(test, unix))]
mod approval_tests;

// gortyn/8.3: every lane — the host door's authority tests are P8-18's pin
// on Windows; the Unix-only local-door and sink tests are gated inside.
#[cfg(test)]
mod forward_tests;

// gortyn/4.4: the host door's SELECTOR twins. No `unix` gate of their own:
// since gortyn/8.1 they run on the Windows lane too; the bind's tests inside
// are gated beside the bind.
#[cfg(test)]
mod host_door_tests;
