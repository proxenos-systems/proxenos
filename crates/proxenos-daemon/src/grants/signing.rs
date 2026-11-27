// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The shared local and mesh SSH signing enforcement point. The protocol
//! broker supplies parsed, verified context; this module owns grant evaluation.
//!
//! # One point, two listeners (gortyn/4.2)
//!
//! `ssh_signing` stays ONE enforcement point with two callers, and they differ
//! in three ways the [`SigningRequest`] carries explicitly:
//!
//! | | the local door | the `proxenos/ssh-agent/1` tenant |
//! |---|---|---|
//! | requester | `SelfSeat` | `Peer(uuid)`, resolved per request from the connection |
//! | membership set | the LIVE handle | the request's own snapshot (`verify_against`) |
//! | verdict | the approval entry, through `signing_verdict_asking` (gortyn/6.4c): a standing record signs with `verify`'s own walk, and an allowance-only request is ASKED (`ask`, gortyn/6.4b) | `verify_against`: never the entry, never a prompt |
//! | posture | `off` signs unevaluated, `audit` signs advisory | ENFORCED at every posture |
//!
//! **Enforcement is a property of the requester TYPE, not a posture read**
//! (decision 4). A key-holding seat at `off` or `audit` reached from the mesh
//! would hand every fleet member a signature from every upstream key — which
//! is `ForwardAgent yes` to the whole fleet, and `off` is the fleet's default
//! posture. An advisory ssh ADMISSION is still backstopped by sshd's own
//! authentication; an advisory signature has no second layer. So for
//! `Requester::Peer(_)` both posture short-circuits below are unreachable.

// The production callers are the per-sandbox agent door (`crate::agent`'s
// asking path, `cfg(unix)`) and the mesh key-holding seat
// (`crate::mesh_ssh_agent`, `feature = "mesh"`, every platform since gortyn/8.2
// P8-13; gortyn/phase-4 decision 13 kept it Unix-only before that). So the
// module is dead only on a non-Unix build WITHOUT the mesh feature, where it
// is reached only by `ssh.rs`'s tests; silencing dead-code there alone keeps
// the ssh.rs intra-doc links resolving on that build and leaves the lint live
// on a mesh Windows build.
#![cfg_attr(
    not(any(unix, feature = "mesh")),
    allow(
        dead_code,
        reason = "off Unix the only production caller is the mesh key-holding seat"
    )
)]

use proxenos_audit::{AuditLog, AuditLogExt as _};
use proxenos_grants::approval::{EnrolledFactor, FactorFailure};
use proxenos_grants::{
    ClassOperation, DenyReason, GrantClass, Requester, SelfSeatSign, SelfSeatVerdict, SignKind,
    Verdict,
};
use proxenos_kernel::{EnforcePosture, GrantPlane};
use proxenos_mesh_cert::AuthorizedSet;
use proxenos_proto::audit as audit_proto;
use proxenos_types::SandboxId;
use std::sync::Arc;

use super::refusal_budget::{PeerRefusalGate, RowVerdict};

const SIGNING_POINT: &str = "ssh_signing";

/// The local door's enrolled-factor set: EMPTY (gortyn/6.4a, P6-15).
///
/// "Off" is STRUCTURAL, not a flag (review F14). The door's verdict is the
/// approval-aware entry, and with no enrolled factor that entry answers
/// exactly what `verify` answers — an allowance-only request is
/// `prompt_unavailable`, as it always was — because no enrollment reader is
/// wired here and no ask path exists to serve one. The ask's lifecycle
/// (gortyn/6.4b) and the live door (6.4c) replace this with the set read from
/// `<state_dir>/approval/factors/`; nothing else changes then.
const NO_ENROLLED_FACTORS: &[EnrolledFactor] = &[];

// gortyn/6.4b: the ask's lifecycle — the sandbox's line, its backoff, THE
// sheet permit, readiness, the spend, the sheet and the post-answer check
// (P6-20, P6-21, P6-23). Unix-only like its one caller, the sandbox agent
// door, which reaches it through `signing_verdict_asking` (gortyn/6.4c).
#[cfg(unix)]
pub(crate) mod ask;
#[cfg(unix)]
pub(crate) use ask::AskInputs;

/// No ask exists off Unix: the ask's one caller is the per-sandbox LOCAL
/// door's driving half, which stays Unix-only (gortyn/8.1 P8-6: no Windows
/// tier has a sandbox agent socket; HCS refuses the directive typed). Windows
/// has an agent transport since gortyn/8.1–8.3 (the upstream pipe, the host
/// door, the key-holding seat), but none of it asks, so the verdict task's ask
/// arm is uninhabited there — it compiles, and nothing can reach it.
#[cfg(not(unix))]
pub(crate) enum AskInputs {}

/// gortyn/phase-6's approval fields for ONE row (PRD decision 3; the appends
/// at `GrantAllowedPayload` 7–13 and `GrantDeniedPayload` 8–19). Built only by
/// the ask's lifecycle (the Unix-only `ask` module); every other row passes
/// `None` and stays byte-identical to its pre-phase-6 self.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct ApprovalFields {
    /// The deciding candidate was an allowance (a `human_in_loop` record).
    pub human_in_loop: Option<bool>,
    /// The factor, once its readiness was read: ENGAGED (and, on
    /// `grant.allowed`, the human approved).
    pub factor: Option<EnrolledFactor>,
    /// Enqueue to the decision, in milliseconds.
    pub wait_ms: Option<u64>,
    /// The effective `[approval] timeout_secs`.
    pub timeout_secs: Option<u32>,
    /// `grant.denied` only: the allowance spent, or the record whose spend
    /// produced the reason.
    pub grant_id: Option<String>,
    /// `grant.denied` only: a finite use was spent; ABSENT on a ledger error
    /// (Q01). The allowed row's `counted` is the verdict's spend bit.
    pub counted: Option<bool>,
    /// `grant.denied` only: the backoff in force at a queued timeout (H2).
    pub backoff_secs: Option<u32>,
    /// `grant.denied` only: a human approved, and the recheck refused.
    pub approved: Option<bool>,
    /// `grant.denied` only: which way the factor failed.
    pub factor_failure: Option<FactorFailure>,
}

/// The four factor fields' strings, each through its ONE mapping — never
/// `{:?}` (the `path_kind_str` rule). Empty: the factor was not engaged.
fn factor_strings(factor: Option<&EnrolledFactor>) -> [String; 4] {
    factor.map_or_else(Default::default, |factor| {
        [
            factor.kind.as_str().to_owned(),
            factor.policy.as_str().to_owned(),
            factor.public_key.fingerprint(),
            factor.registration.as_str().to_owned(),
        ]
    })
}

/// What the seat decided about one signing request — the `ssh-signing` twin of
/// the admission door and `proxenos_endpoint::EgressVerdict`.
///
/// A domain type rather than the raw [`Verdict`] for one load-bearing reason:
/// only a domain type can carry the ADVISORY collapse. Under
/// [`EnforcePosture::Audit`] a denial is recorded and the operation proceeds
/// anyway, and `Verdict::Allow` cannot express that — it names a `grant_id`,
/// and an advisory denial has no authorizing grant to name. Returning the raw
/// verdict would push the collapse out to gortyn/phase-3's agent, and until it
/// arrived there `audit` posture would REFUSE signatures while egress and
/// admission allowed them — falsifying the arming runbook's audit-mode-first
/// step for exactly one of the three points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SigningVerdict {
    /// Sign it.
    Sign,
    /// Refuse, carrying the append-only audit reason string.
    Refuse {
        /// The `DenyReason` discriminant, verbatim.
        reason: DenyReason,
    },
}

/// Authorization reference and advisory decision retained for the broker row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SigningDecision {
    pub verdict: SigningVerdict,
    pub grant_id: Option<String>,
    pub advisory_denial: Option<DenyReason>,
    /// True only when the authorizing verdict consumed a counted use.
    pub spent: bool,
    /// The effective `[approval] timeout_secs` an ASK ran under — the value
    /// its grant row records as `approval_timeout_secs`, from the same field
    /// — and `None` for every verdict that was not an ask. The door's refusal
    /// notice carries it (gortyn/6.4c; 6.2's `timeout_secs=<n or ->`), so the
    /// notice never says what the row does not.
    pub approval_timeout_secs: Option<u32>,
}

/// Metadata retained when a peer cancels after its verdict has been computed.
#[derive(Clone)]
pub(crate) struct DenialRequest {
    pub row: audit_proto::AgentRequestPayload,
    pub started: std::time::Instant,
    /// Decorating the row is deferred to THIS task rather than done by the
    /// caller before the verdict: the lookup is blocking and only a denial
    /// ever writes the row, so doing it up front charged every ALLOWED
    /// signature for work it then discarded.
    pub pins: Arc<proxenos_kernel::ssh::SshPinStore>,
}

/// Decorate an agent request row with the device its destination hostkey pins
/// to. Audit metadata only; it never grants authority.
///
/// It lives HERE rather than in the tenant because both callers need it (the
/// agent door in `crate::agent` and the tenant in `crate::mesh_ssh_agent`) and
/// this module compiles on every platform. It was put here while the tenant
/// was `cfg(unix)` (gortyn/phase-4 decision 13; the tenant is
/// `feature = "mesh"` on every platform since gortyn/8.2). The Windows lane is
/// what found that: a `cfg(unix)` item called from a shared file compiles on
/// macOS AND Linux and fails only there.
///
/// The verdict seam runs it inside its DETACHED task. Running it before the
/// verdict — where the denial row is built — charged a blocking pin-store
/// lookup to the critical path of every sign INCLUDING the allowed ones,
/// where the result was discarded and then recomputed by `record_request`.
pub(crate) async fn decorate_request(
    pins: &Arc<proxenos_kernel::ssh::SshPinStore>,
    row: &mut audit_proto::AgentRequestPayload,
) {
    let pins = pins.clone();
    if let Ok(fingerprint) =
        proxenos_ssh_agent_broker::fingerprint::Fingerprint::parse(&row.destination_fingerprint)
    {
        row.derived_device_uuid =
            tokio::task::spawn_blocking(move || pins.device_for_hostkey(&fingerprint))
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .unwrap_or_default();
    }
}

/// One signing question, as its caller assembled it.
///
/// A struct rather than five more positional parameters: the mesh tenant adds
/// three inputs the local door has no answer for, and a caller that got their
/// ORDER wrong would silently judge the wrong set or attribute the wrong
/// endpoint.
pub(crate) struct SigningRequest<'a> {
    /// The key the request names, already parsed and fingerprinted.
    pub key_fp: &'a str,
    /// Who is asking. `Peer(_)` makes both posture short-circuits unreachable
    /// (decision 4) — see the module doc's table.
    pub requester: Requester<'a>,
    /// The proved signing context.
    pub kind: SignKind<'a>,
    pub now: u64,
    /// The membership snapshot to judge against, when the caller HAS one.
    ///
    /// `Some`: the mesh tenant's per-REQUEST snapshot, the same read its
    /// requester was resolved from and its identities filtered by, so the
    /// verdict cannot answer against a set the requester was not resolved in
    /// (`verify_against`). `None`: the local door, where a SIGN_REQUEST
    /// arrives on an agent socket, there is no per-request snapshot, and the
    /// live handle is the only set there is (`verify`).
    pub set: Option<AuthorizedSet>,
    /// The TLS-verified connection peer, hex — the `ssh/1` admission
    /// precedent, so a denial is attributable even when the name did not
    /// resolve. Empty off the mesh plane, where there is no presented
    /// endpoint to record beside the name.
    pub presenting_endpoint_id: String,
    /// The per-(peer, reason) refusal-row budget, bound to this request's
    /// peer. `None` off the mesh plane: the budget exists because a REMOTE
    /// member controls the refusal rate, which is not true of the local door.
    pub budget: Option<PeerRefusalGate>,
    /// Owned metadata for the mesh denial's second row. No protocol bytes.
    /// This travels into the detached verdict task so cancellation cannot
    /// split a denial event. Absent for the local door.
    pub denial_request: Option<DenialRequest>,
    /// The sandbox whose agent listener carried the request — the verdict
    /// rows' `actor_sandbox` (gortyn/5.3 P5-4, `future/0150`'s signing half).
    /// The listener attributes it at create, never a byte of the request.
    /// `None` on the mesh tenant, whose requester is a peer seat.
    pub sandbox: Option<SandboxId>,
}

/// The operation's strings, owned — what crosses into the spawned task.
///
/// The `grants::egress` `OwnedEgressOp` mould: [`Requester`] and
/// [`SignKind`] both borrow, and a spawned task needs `'static`. The two
/// requester states stay an explicit enum rather than an `Option<String>`
/// because `binding_covers` treats them as different authorizations — a peer
/// naming this seat's own `device_uuid` routes to `allow_self_requester`
/// instead of borrowing the peer list's authority — and an `Option` whose
/// `None` silently means "self" is the wrong shape to carry that on.
struct OwnedSignOp {
    key_fp: String,
    requester: OwnedRequester,
    kind: OwnedSignKind,
}

enum OwnedRequester {
    SelfSeat,
    Peer(String),
}

enum OwnedSignKind {
    Userauth {
        user: String,
        dest_hostkey_fp: Option<String>,
    },
    Sshsig {
        namespace: String,
    },
}

impl OwnedSignOp {
    /// Re-borrow into the grants vocabulary, inside the spawned task.
    fn as_op(&self) -> ClassOperation<'_> {
        ClassOperation::SshSigning {
            key_fp: &self.key_fp,
            requester: match &self.requester {
                OwnedRequester::SelfSeat => Requester::SelfSeat,
                OwnedRequester::Peer(uuid) => Requester::Peer(uuid),
            },
            kind: self.kind(),
        }
    }

    /// The same request, as the SEAT's own — the approval entry's input,
    /// which has no requester to get wrong. Only the `SelfSeat` arm of the
    /// verdict task builds one.
    fn as_self_seat(&self) -> SelfSeatSign<'_> {
        SelfSeatSign {
            key_fp: &self.key_fp,
            kind: self.kind(),
        }
    }

    fn kind(&self) -> SignKind<'_> {
        match &self.kind {
            OwnedSignKind::Userauth {
                user,
                dest_hostkey_fp,
            } => SignKind::Userauth {
                user,
                dest_hostkey_fp: dest_hostkey_fp.as_deref(),
            },
            OwnedSignKind::Sshsig { namespace } => SignKind::Sshsig { namespace },
        }
    }
}

/// The local door's verdict through the approval entry (gortyn/6.4a, P6-15),
/// reached through the plane — the daemon never assembles a `VerifyCtx` —
/// with the EMPTY factor set, and mapped back to the `(Verdict, spent)` pair
/// [`record_signing`] writes. With no factor, the entry's answer is `verify`'s
/// exactly, so the rows are byte-identical to before.
///
/// `NeedsApproval` cannot arise from an empty set; were it ever returned, it
/// is refused as what it would then be — this door cannot prompt yet — never
/// served.
async fn self_seat_verdict(plane: &GrantPlane, op: &OwnedSignOp, now: u64) -> (Verdict, bool) {
    match plane
        .self_seat_verify(&op.as_self_seat(), NO_ENROLLED_FACTORS, now)
        .await
    {
        SelfSeatVerdict::Standing { grant_id, counted } => (Verdict::Allow { grant_id }, counted),
        SelfSeatVerdict::Deny(denial) => (Verdict::Deny(denial.reason), false),
        SelfSeatVerdict::NeedsApproval => (Verdict::Deny(DenyReason::PromptUnavailable), false),
    }
}

/// The seat's `ssh-signing` enforcement point — the third of spike gate G1's
/// three call sites, and the demonstration that all three reach one shared
/// verify path.
///
/// A free function because the ssh-agent
/// is not a mesh handler and holds
/// no admission state, so hanging the signing verdict off that type would make
/// phase-3 construct an admission gate in order to ask a signing question.
///
/// Which membership set is judged is the CALLER's, through
/// [`SigningRequest::set`]: `None` reads the live handle
/// ([`GrantPlane::verify`]) because a SIGN_REQUEST on an agent socket has no
/// per-request snapshot, and `Some` answers against the snapshot the mesh
/// tenant resolved its requester from ([`GrantPlane::verify_against`]).
/// Re-reading the live handle for a peer would judge a set the requester was
/// not resolved in, which is the whole regression decision 3 forbids.
///
/// **No ssh blob parsing happens here, by design.** `key_fp`, `requester` and
/// `kind` arrive already parsed and already PROVED. In particular
/// [`SignKind::Userauth::dest_hostkey_fp`] is treated by the binding as
/// cryptographic proof of destination, so the strict to-be-signed validator
/// that establishes it is gortyn/phase-3 increment 1's ship gate and must not
/// be pre-empted by a lenient parser standing in for it here.
///
/// Spawn-isolated because `verify`
/// commits its ledger spend inside `try_spend`, and a dropped `JoinHandle`
/// does not cancel a task.
///
/// The local door calls `signing_verdict_asking` since gortyn/6.4c; this
/// entry, which brings no ask, is kept for the admission door's tables
/// (`ssh.rs`), where it is the one-point-three-callers demonstration. Those
/// tables are its only callers, so it is mesh-gated as they are.
#[cfg(feature = "mesh")]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) async fn signing_verdict(
    plane: &Arc<GrantPlane>,
    audit: &Arc<dyn AuditLog>,
    work: &tokio_util::task::TaskTracker,
    request: SigningRequest<'_>,
) -> SigningDecision {
    signing_verdict_holding(plane, audit, work, request, None)
        .await
        .0
}

/// [`signing_verdict`], with a pending-sign `permit` that rides INTO the
/// detached verdict task and comes back out with its answer.
///
/// The mesh tenant's daemon-wide sign cap is what this is for (gortyn/4.6
/// review F-21). A FIN, reset or second frame cancels the tenant's `request()`
/// while the detached verdict keeps running — its ledger await can last up to
/// 10 s — and a permit held by the CANCELLED future was dropped with it, so
/// detached verdicts were bounded by neither the per-peer turn nor the cap.
/// Moved into the task, the permit is released only once the verdict has
/// finished, whether or not anyone is still waiting for it; a caller that is
/// still there gets it back and holds it across its upstream exchange.
///
/// A verdict task that did not complete returns no permit: its refusal
/// contacts no upstream, so there is nothing left for it to bound. Mesh-gated
/// as its two callers are: the tenant and [`signing_verdict`].
#[cfg(feature = "mesh")]
pub(crate) async fn signing_verdict_holding(
    plane: &Arc<GrantPlane>,
    audit: &Arc<dyn AuditLog>,
    work: &tokio_util::task::TaskTracker,
    request: SigningRequest<'_>,
    permit: Option<tokio::sync::OwnedSemaphorePermit>,
) -> (SigningDecision, Option<tokio::sync::OwnedSemaphorePermit>) {
    verdict_task(plane, audit, work, request, permit, None).await
}

/// `signing_verdict` for the local door's seat request WITH what an ask
/// needs (gortyn/6.4b; the entry gortyn/6.4c's door calls): the held axis,
/// the sheet text, the withdrawal watch, the sandbox's line and the sign as
/// forwarded ([`AskInputs`]). A request only an allowance covers is then
/// ASKED ([`ask`]) at `on`, or recorded as the advisory would-be ask at
/// `audit`; `off` still signs unevaluated.
///
/// Routed on the requester TYPE like every verdict here: a `Peer`, or a
/// request carrying its own snapshot, never reaches the ask — its inputs are
/// dropped unread and it is judged by `verify` exactly as before (P6-19).
#[cfg(unix)]
pub(crate) async fn signing_verdict_asking(
    plane: &Arc<GrantPlane>,
    audit: &Arc<dyn AuditLog>,
    work: &tokio_util::task::TaskTracker,
    request: SigningRequest<'_>,
    ask: AskInputs,
) -> SigningDecision {
    verdict_task(plane, audit, work, request, None, Some(ask))
        .await
        .0
}

/// The one verdict body every entry shares.
async fn verdict_task(
    plane: &Arc<GrantPlane>,
    audit: &Arc<dyn AuditLog>,
    work: &tokio_util::task::TaskTracker,
    request: SigningRequest<'_>,
    permit: Option<tokio::sync::OwnedSemaphorePermit>,
    ask: Option<AskInputs>,
) -> (SigningDecision, Option<tokio::sync::OwnedSemaphorePermit>) {
    // Decision 4, at its two sites. `enforced` is a property of the requester
    // TYPE: a peer's verdict is computed and honoured at every posture, and
    // for it the two short-circuits below do not exist. Restoring either
    // `!enforced &&` is the splice P4-16 has to turn red.
    let enforced = matches!(request.requester, Requester::Peer(_));
    if !enforced && !plane.posture().evaluates() {
        return (
            SigningDecision {
                verdict: SigningVerdict::Sign,
                grant_id: None,
                advisory_denial: None,
                spent: false,
                approval_timeout_secs: None,
            },
            permit,
        );
    }
    let advisory = !enforced && plane.posture() == EnforcePosture::Audit;
    // Attribution is per-point: a peer's resolved uuid, or empty for the seat
    // asking on its own behalf. The caller resolved it from the authenticated
    // connection, exactly as `admit` does — never from anything the requester
    // asserts.
    let peer_device_uuid = match request.requester {
        Requester::SelfSeat => String::new(),
        Requester::Peer(uuid) => uuid.to_owned(),
    };
    let op = OwnedSignOp {
        key_fp: request.key_fp.to_owned(),
        requester: match request.requester {
            Requester::SelfSeat => OwnedRequester::SelfSeat,
            Requester::Peer(uuid) => OwnedRequester::Peer(uuid.to_owned()),
        },
        kind: match request.kind {
            SignKind::Userauth {
                user,
                dest_hostkey_fp,
            } => OwnedSignKind::Userauth {
                user: user.to_owned(),
                dest_hostkey_fp: dest_hostkey_fp.map(str::to_owned),
            },
            SignKind::Sshsig { namespace } => OwnedSignKind::Sshsig {
                namespace: namespace.to_owned(),
            },
        },
    };

    let attribution = Attribution {
        peer_device_uuid,
        presenting_endpoint_id: request.presenting_endpoint_id,
        advisory,
        budget: request.budget,
        denial_request: request.denial_request,
        sandbox: request.sandbox,
    };
    let now = request.now;
    let set = request.set;
    let spawned = plane.clone();
    let spawned_audit = audit.clone();
    // Keep the ledger spend AND its audit in the detached task. Cancellation
    // of the socket handler must not lose the record of a consumed use. The
    // snapshot and the peer-bound budget ride in OWNED, for the same reason
    // the strings do — and the budget must reach this task, because the reason
    // it debits under is only known once the verdict has answered.
    let spawned_attribution = attribution.clone();
    // The daemon drains this worker before closing the shared pool, even if
    // its request has already ended and dropped the join handle.
    match work
        .spawn(async move {
            // Routed on the requester TYPE, never on whether a snapshot came
            // with the request (gortyn/6.4a; the arbiter's condition on P6-15's
            // wiring). A PEER is always judged by `verify` — against its
            // request's snapshot when the caller has one (the tenant), else the
            // live handle — and never reaches the approval entry, which has no
            // requester field and would judge it as the seat (P6-19). Only the
            // seat's OWN request, on the local door with no snapshot, takes the
            // entry. A seat request that arrives WITH a snapshot has no
            // producer; it keeps `verify_against`, the judgment it always had.
            //
            // gortyn/6.4b: only that same arm can reach an ask, and only when
            // the caller brought one; every other arm drops the ask unread.
            let (verdict, spent, approval) = match (&op.requester, &set) {
                (OwnedRequester::SelfSeat, None) => match ask {
                    None => {
                        let (verdict, spent) = self_seat_verdict(&spawned, &op, now).await;
                        (verdict, spent, None)
                    }
                    #[cfg(unix)]
                    Some(ask) => {
                        let asked = ask::decide(
                            &spawned,
                            op.as_self_seat(),
                            now,
                            spawned_attribution.advisory,
                            spawned_attribution.sandbox,
                            ask,
                        )
                        .await;
                        (asked.verdict, asked.spent, asked.fields)
                    }
                    #[cfg(not(unix))]
                    Some(never) => match never {},
                },
                (OwnedRequester::Peer(_), None) => {
                    let (verdict, spent) = spawned.verify_with_spend(&op.as_op(), now).await;
                    (verdict, spent, None)
                }
                (OwnedRequester::SelfSeat | OwnedRequester::Peer(_), Some(set)) => {
                    let (verdict, spent) = spawned
                        .verify_against_with_spend(&op.as_op(), set, now)
                        .await;
                    (verdict, spent, None)
                }
            };
            let decision = record_signing(
                &spawned,
                &spawned_audit,
                verdict,
                spent,
                spawned_attribution,
                approval,
            )
            .await;
            // Returned rather than dropped here: a caller still waiting holds
            // it across its upstream exchange, and a caller that is gone
            // drops the task's output — and the permit with it — the moment
            // the task finishes.
            (decision, permit)
        })
        .await
    {
        Ok(answered) => answered,
        Err(e) => {
            tracing::error!(target: "grants", error = %e, "the ssh signing verdict task did not complete; refusing");
            let decision = record_signing(
                plane,
                audit,
                Verdict::Deny(DenyReason::LedgerUnavailable),
                false,
                attribution,
                None,
            )
            .await;
            (decision, None)
        }
    }
}

/// What a verdict row is attributed to, and whether it earns a place on the
/// chain — everything `record_signing` needs that the verdict itself does not
/// carry.
#[derive(Clone)]
struct Attribution {
    /// The requester's resolved uuid; empty for the seat asking on its own
    /// behalf.
    peer_device_uuid: String,
    /// The TLS-verified connection peer, hex; empty off the mesh plane.
    presenting_endpoint_id: String,
    /// Posture `audit` on a LOCAL request — never for a peer (decision 4).
    advisory: bool,
    /// The mesh tenant's per-(peer, reason) refusal-row budget, or `None`.
    budget: Option<PeerRefusalGate>,
    denial_request: Option<DenialRequest>,
    /// [`SigningRequest::sandbox`]: both `grant.*` rows' `actor_sandbox`.
    sandbox: Option<SandboxId>,
}

/// Audit the signing verdict and translate it for the caller.
///
/// `append_or_log` follows the admission door: the
/// verdict is computed and any counted use already spent, so refusing on an
/// audit-write failure would refuse a signature the seat authorized AND still
/// have burned the budget.
///
/// `approval` is an ask's fields (gortyn/6.4b), `None` for every other
/// verdict — whose rows are then byte-identical to before. The stale-denial
/// window never withholds a row that records a SPEND or a human's APPROVAL
/// (`counted` true, `counted` absent on a ledger error — possibly spent — or
/// `approved`): the chain's recorded spends are a lower bound (Q01) and an
/// approval is the human's act (R2-Q05). That is 6.4b's call E, an EXCEPTION
/// to the stale-window rule (one `grant_set_stale` row per class, and per
/// requesting sandbox within it, per window),
/// drafted into the invariants delta 6.5 lands; the "never suppressed … any
/// row for a request whose verdict SPENT a use" clause is the mesh tenant's
/// refusal budget, a separate rule that replaces the window on that path (the
/// security review's S5). Every other `grant_set_stale` keeps its one window,
/// an ask's included. Pinned by
/// `a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval`.
async fn record_signing(
    plane: &Arc<GrantPlane>,
    audit: &Arc<dyn AuditLog>,
    verdict: Verdict,
    spent: bool,
    attribution: Attribution,
    approval: Option<ApprovalFields>,
) -> SigningDecision {
    let records_spend = approval
        .as_ref()
        .is_some_and(|fields| fields.counted != Some(false) || fields.approved == Some(true));
    let fields = approval.unwrap_or_default();
    let [
        factor_kind,
        factor_policy,
        factor_key_fp,
        factor_registration,
    ] = factor_strings(fields.factor.as_ref());
    let Attribution {
        peer_device_uuid,
        presenting_endpoint_id,
        advisory,
        budget,
        denial_request,
        sandbox,
    } = attribution;
    match verdict {
        Verdict::Allow { grant_id } => {
            audit
                .append_or_log(proxenos_audit::build_event(
                    audit_proto::GrantAllowedPayload {
                        grant_id: grant_id.clone(),
                        class: proxenos_grants::GrantClass::SshSigning.as_str().to_owned(),
                        enforcement_point: SIGNING_POINT.to_owned(),
                        counted: spent,
                        advisory,
                        peer_device_uuid,
                        // gortyn/phase-6's approval fields: an ask's (6.4b),
                        // absent on every other verdict.
                        human_in_loop: fields.human_in_loop,
                        factor_kind,
                        factor_policy,
                        factor_key_fp,
                        factor_registration,
                        approval_wait_ms: fields.wait_ms,
                        approval_timeout_secs: fields.timeout_secs,
                    },
                    None,
                    None,
                    None,
                    sandbox,
                ))
                .await;
            SigningDecision {
                verdict: SigningVerdict::Sign,
                grant_id: Some(grant_id),
                advisory_denial: None,
                spent,
                approval_timeout_secs: fields.timeout_secs,
            }
        }
        Verdict::Deny(reason) => {
            if budget.is_some() {
                tracing::warn!(
                    target: "mesh",
                    peer = %presenting_endpoint_id,
                    requester = %peer_device_uuid,
                    reason = reason.as_str(),
                    "agent tenant refused a request"
                );
            }
            // Which suppression rule applies is decided by which caller this
            // is, and the two do NOT stack.
            //
            // Off the mesh plane: `grants::egress::record`'s shared window,
            // the third consumer of one suppression rule, so a stale set
            // cannot be quiet on two enforcement points and deafening on the
            // third. Unchanged.
            //
            // On the mesh plane: the per-(peer, reason) budget REPLACES that
            // window for this denial. Stacking them would break the property
            // decision 8 requires of the PAIR — this detached task writes
            // both rows using ONE decision, even if its caller is cancelled.
            // The budget is also
            // strictly the stronger rule here: it bounds every reason at a
            // remote-controlled rate, where the window bounds `grant_set_stale`
            // alone.
            let row = match &budget {
                Some(gate) => gate.admit(reason.as_str()),
                None if reason != DenyReason::GrantSetStale
                    || records_spend
                    || plane.should_audit_stale_denial(
                        GrantClass::SshSigning,
                        sandbox,
                        now_unix(),
                    ) =>
                {
                    RowVerdict::Write { suppressed: 0 }
                }
                None => RowVerdict::Withhold,
            };
            if let RowVerdict::Write { suppressed } = row {
                audit
                    .append_or_log(proxenos_audit::build_event(
                        audit_proto::GrantDeniedPayload {
                            reason: reason.as_str().to_owned(),
                            class: GrantClass::SshSigning.as_str().to_owned(),
                            enforcement_point: SIGNING_POINT.to_owned(),
                            advisory,
                            peer_device_uuid,
                            // The mesh path fills this (the `ssh/1` admission
                            // precedent: the CLAIMED name beside the
                            // TLS-verified endpoint, so a denial is
                            // attributable even when the name did not
                            // resolve). The local path still carries none — a
                            // signing request reaches it as already-resolved
                            // fields, with no presented endpoint to record.
                            presenting_endpoint_id,
                            // ABSENT off the mesh plane — "not reported" —
                            // and a real count, zero included, when a budget
                            // ran (gortyn/4.2 P4-27).
                            suppressed: budget.as_ref().map(|_| suppressed),
                            // gortyn/phase-6's approval fields: an ask's
                            // (6.4b), absent on every other denial.
                            human_in_loop: fields.human_in_loop,
                            factor_kind,
                            factor_policy,
                            factor_key_fp,
                            factor_registration,
                            approval_wait_ms: fields.wait_ms,
                            approval_timeout_secs: fields.timeout_secs,
                            grant_id: fields.grant_id.unwrap_or_default(),
                            counted: fields.counted,
                            approval_backoff_secs: fields.backoff_secs,
                            approved: fields.approved,
                            factor_failure: fields
                                .factor_failure
                                .map(|failure| failure.as_str().to_owned()),
                        },
                        None,
                        None,
                        None,
                        sandbox,
                    ))
                    .await;
                if let Some(DenialRequest {
                    mut row,
                    started,
                    pins,
                }) = denial_request
                {
                    decorate_request(&pins, &mut row).await;
                    row.duration_us =
                        u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
                    row.outcome = "refused".into();
                    row.reason = reason.as_str().into();
                    row.suppressed = budget.as_ref().map(|_| suppressed);
                    audit
                        .append_or_log(proxenos_audit::build_event(row, None, None, None, None))
                        .await;
                }
            }
            SigningDecision {
                verdict: if advisory {
                    SigningVerdict::Sign
                } else {
                    SigningVerdict::Refuse { reason }
                },
                grant_id: None,
                advisory_denial: advisory.then_some(reason),
                spent: false,
                approval_timeout_secs: fields.timeout_secs,
            }
        }
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
