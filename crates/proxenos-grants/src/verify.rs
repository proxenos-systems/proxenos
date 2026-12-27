// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The one shared verify path (ADR 0029 decision 3, spike gate G1).
//!
//! Every enforcement point — the SSH ALPN accept, the ssh-agent sign verdict,
//! the endpoint's hosted-dispatch arm — calls [`verify`]. There are no
//! per-class verifiers and no per-consumer forks, because three
//! independently-written verifiers would be three chances to disagree about
//! what a grant means, and the disagreement would surface as authorization.
//!
//! Everything here is **offline**: the pinned root already verified the set, the
//! snapshot resolves seats, the ledger is seat-local. No network round trip sits
//! on this path; the phone round trip exists only at mint time.

use proxenos_mesh_cert::{AuthorizedSet, CurrentGrantRecord, VerifiedGrantSet};

use crate::approval::EnrolledFactor;
use crate::binding::{Binding, SIGN_KIND_SSHSIG, SIGN_KIND_USERAUTH, decode_binding};
use crate::ledger::GrantLedger;
use crate::{GRANT_SET_FORWARD_SKEW_SECS, GrantClass, class_max_validity_secs};

/// Who asked for a signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requester<'a> {
    /// The enforcing seat itself.
    SelfSeat,
    /// A peer seat, by `device_uuid`, resolved from the mutually-authenticated
    /// mesh connection — never from anything the requester asserts.
    Peer(&'a str),
}

/// What kind of signature, and the context the enforcement point could prove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignKind<'a> {
    /// An SSH userauth signature.
    Userauth {
        /// The remote username from the to-be-signed blob.
        user: &'a str,
        /// The destination host-key fingerprint, **only if cryptographically
        /// established**: either the `publickey-hostbound-v00@openssh.com`
        /// to-be-signed blob's host key, or a `session-bind@openssh.com` whose
        /// host-key signature over the session id verified. `None` when the
        /// client proved no destination (pre-8.9 clients, and any server that
        /// does not negotiate the hostbound method — which includes git hosting
        /// front ends, so this is the common case, not the exotic one).
        ///
        /// An unverified assertion must never be passed here: the binding
        /// treats this as proof.
        dest_hostkey_fp: Option<&'a str>,
    },
    /// An SSHSIG (detached) signature. It opens no session, so it has no
    /// destination on any client version; the namespace is the whole context.
    Sshsig {
        /// The SSHSIG namespace, e.g. `git`.
        namespace: &'a str,
    },
}

/// The operation an enforcement point is asking about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassOperation<'a> {
    /// An inbound SSH stream on the `proxenos/ssh/1` ALPN.
    SshAdmission {
        /// The dialing seat's `device_uuid`, resolved from the authenticated
        /// connection through the installed snapshot.
        dialer: &'a str,
        /// The service being reached on this seat.
        target_service: &'a str,
    },
    /// One ssh-agent SIGN_REQUEST.
    SshSigning {
        /// The signing key's OpenSSH `SHA256:…` fingerprint.
        key_fp: &'a str,
        /// Who asked.
        requester: Requester<'a>,
        /// What was asked for.
        kind: SignKind<'a>,
    },
    /// One dispatched hosted-inference request.
    InferenceEgress {
        /// The backend-kind discriminant of the selected pool's backend.
        provider: &'a str,
        /// The backend's endpoint host (aggregator kinds are distinguished only
        /// by this).
        endpoint_host: &'a str,
        /// The resolved model identifier.
        model: &'a str,
        /// The resolved pool's derived capability class, or `None` when the
        /// model is unclassified. Derived seat-locally from the selected pool
        /// rather than threaded from the request, because the request may name
        /// a concrete model that never passed through a class alias at all.
        request_class: Option<&'a str>,
    },
}

impl ClassOperation<'_> {
    /// The class whose grants can cover this operation.
    pub fn class(&self) -> GrantClass {
        match self {
            ClassOperation::SshAdmission { .. } => GrantClass::SshAdmission,
            ClassOperation::SshSigning { .. } => GrantClass::SshSigning,
            ClassOperation::InferenceEgress { .. } => GrantClass::InferenceEgress,
        }
    }
}

/// The inputs a seat brings to a verdict, all of them local.
pub struct VerifyCtx<'a> {
    /// The installed membership snapshot — resolves seat `device_uuid`s and
    /// answers whether a peer is still a member.
    pub snapshot: &'a AuthorizedSet,
    /// The installed grant set. `None` means **deny everything**: a seat with
    /// no installed set has no human authorization, and defaulting to permissive
    /// would make "never received a grant set" indistinguishable from "was
    /// granted everything".
    pub set: Option<&'a VerifiedGrantSet>,
    /// The seat user this verdict is for, in `UserId`'s canonical lowercase,
    /// hyphenated UUID display form. Enforcement points should render their
    /// typed local `UserId`, never copy this value from the grant record.
    pub subject_user: &'a str,
    /// This seat's own stable `device_uuid`.
    ///
    /// It is accepted only when the snapshot binds it to
    /// [`Self::local_endpoint_id`]. Both values are required because an
    /// `EndpointId` is not a fleet-unique reverse-lookup key.
    pub local_device_uuid: &'a str,
    /// This process's actual transport `EndpointId`, paired with
    /// [`Self::local_device_uuid`] through the installed snapshot before any
    /// grant is considered.
    pub local_endpoint_id: [u8; 32],
    /// Now, in unix seconds.
    pub now_unix: u64,
    /// How stale an installed set may be before every new operation denies.
    /// Install-iff-greater blocks rollback but not *freeze*: a seat holding
    /// seq 7 cannot otherwise distinguish "7 is newest" from "8 revoked me an
    /// hour ago and my courier never delivered it".
    ///
    /// **This is the ALREADY-NARROWED ceiling, not the seat's raw config.** A
    /// set may carry a signer-declared cadence
    /// (`GrantSetPayload::refresh_interval_secs`), and ADR 0029 decision 4
    /// assigns the `min(signer_declared, locally_configured)` narrowing to the
    /// enforcement layer rather than to [`verify`] — which is why this field
    /// is a plain number and reading that declaration is not this function's
    /// job. `proxenos_kernel::GrantPlane` is that layer: its
    /// `effective_staleness_secs` applies the `min`, and its `VerifyCtx`
    /// assembly is the only writer of this field, so no enforcement point can
    /// pass the configured ceiling where the effective one belongs.
    ///
    /// A caller assembling a `VerifyCtx` by hand owes that `min` itself.
    pub max_set_staleness_secs: u64,
}

/// Why an operation was denied. **Append-only from birth** — these strings
/// enter the `grant.denied` audit vocabulary, so a new failure mode adds a
/// variant, never a rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenyReason {
    /// No grant set is installed on this seat.
    NoGrantSet,
    /// The installed set is older than the seat's staleness ceiling.
    GrantSetStale,
    /// No installed grant covers the operation.
    NoMatchingGrant,
    /// A grant matched in every other respect but is outside its validity
    /// window. Distinguished from [`Self::NoMatchingGrant`] because "your grant
    /// expired" and "you never had one" call for different operator actions.
    GrantExpired,
    /// The dialing or requesting peer is not a current member.
    PeerNotMember,
    /// The snapshot does not currently bind this enforcing subject seat's
    /// `device_uuid` to its actual `EndpointId`, or the seat's own cert has
    /// lapsed at the verifier's clock (`future/0120`). Distinct from
    /// [`Self::PeerNotMember`]: losing the local seat and losing the remote
    /// caller require different operator actions.
    SubjectSeatNotMember,
    /// The enforcing seat, or the peer the operation names, is a member whose
    /// certificate holds no capability key in the snapshot. Such a member may
    /// coordinate and do nothing else (coordinator-roles part 1), so no grant
    /// authorizes an operation with it at either end. A grant that also lists
    /// other, keyed peers still covers those.
    ///
    /// A peer can honestly send it, so it is not local-only.
    NoCapabilityKey,
    /// A covering grant's validity window exceeds its class ceiling.
    ClassWindowExceeded,
    /// A covering grant's counted budget is exhausted.
    BudgetExhausted,
    /// The ledger could not be read, so remaining budget is UNKNOWN. Distinct
    /// from [`Self::BudgetExhausted`]: "you are out" and "I cannot tell" call
    /// for different operator responses, and collapsing them would report a
    /// database fault as a policy outcome.
    LedgerUnavailable,
    /// A covering grant is marked human-in-loop, and this request cannot ask
    /// for its human (ADR 0029 decision 6): this seat, door, class or sandbox
    /// cannot prompt (gortyn/phase-6 decision 3's sharpened meaning). [`verify`]
    /// answers it for every such record — a peer through the
    /// `proxenos/ssh-agent/1` tenant never prompts, nor does admission or inference
    /// egress; the local door's [`self_seat_verify`] answers it only when no
    /// factor is enrolled.
    PromptUnavailable,
    /// The installed set's OUTER scope names a different seat than the
    /// snapshot-proved local one. Distinct from
    /// [`Self::SubjectSeatNotMember`]: at this guard the local seat's snapshot
    /// proof has already SUCCEEDED — the set is simply addressed elsewhere,
    /// which calls for installing the right set, not for re-enrolling the
    /// seat.
    GrantSetScopeMismatch,
    /// This seat has no resolvable owner user, so there is no subject for a
    /// grant to name. A grant authorizes a *human* on a seat; a seat with no
    /// human is not a seat with a permissive default.
    ///
    /// **The one variant [`verify`] never returns.** It is raised by the
    /// enforcement layer *before* a [`VerifyCtx`] can be built at all, because
    /// [`VerifyCtx::subject_user`] is a `&str` and cannot express absence — the
    /// alternative, passing an empty subject no minted record can match, is
    /// provably fail-closed but reports [`Self::NoMatchingGrant`] for a seat
    /// that is simply unowned. The vocabulary is shared with the verdict path
    /// on purpose: `grant.denied` has one reason set, not one per layer.
    SubjectUserUnknown,
    /// This seat could not confirm that the service the peer asked for holds
    /// its port, so nothing was connected (`docs/future/0284`; on Windows, that
    /// the running `sshd` service holds the SSH bridge's port).
    ///
    /// Like [`Self::SubjectUserUnknown`], [`verify`] never returns it: the
    /// admission enforcement point raises it, before anything is spent, and at
    /// every posture. A peer honestly sends it, so it is not local-only.
    TargetServiceUnverified,
    /// Nobody approved within the approval timeout: the ask waited in its
    /// line or on the sheet and no answer came (gortyn/phase-6, ADR 0034's
    /// screenless tier).
    ///
    /// **This and the three below are LOCAL-ONLY** (PRD decision 3). Each is
    /// the outcome of an ask on THIS seat's local agent door, decided after
    /// the verdict by the ask's lifecycle — no verdict function in this module
    /// returns one. The `proxenos/ssh-agent/1` tenant never prompts, so no peer can
    /// honestly author one, and every relay of a peer-authored reason refuses
    /// them (`proxenos_audit::LOCAL_ONLY_REASONS`).
    ApprovalTimeout,
    /// The human cancelled the approval sheet.
    ApprovalDeclined,
    /// The approval factor did not approve: its key was invalidated, biometry
    /// was locked out or unavailable, the session was locked, the finger did
    /// not match, or the helper was missing, crashed or answered a signature
    /// that does not verify. WHICH one is the row's `factor_failure`.
    ApprovalFailed,
    /// The ask ended before its answer was read because the CALLER went away
    /// or the SEAT is stopping — never the human. Which actor it was is the
    /// connection's own close row.
    ApprovalWithdrawn,
}

impl DenyReason {
    /// The append-only audit reason string.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SubjectUserUnknown => "subject_user_unknown",
            Self::NoGrantSet => "no_grant_set",
            Self::GrantSetStale => "grant_set_stale",
            Self::NoMatchingGrant => "no_matching_grant",
            Self::GrantExpired => "grant_expired",
            Self::PeerNotMember => "peer_not_member",
            Self::SubjectSeatNotMember => "subject_seat_not_member",
            Self::NoCapabilityKey => "no_capability_key",
            Self::ClassWindowExceeded => "class_window_exceeded",
            Self::BudgetExhausted => "budget_exhausted",
            Self::LedgerUnavailable => "ledger_unavailable",
            Self::PromptUnavailable => "prompt_unavailable",
            Self::GrantSetScopeMismatch => "grant_set_scope_mismatch",
            Self::TargetServiceUnverified => "target_service_unverified",
            Self::ApprovalTimeout => "approval_timeout",
            Self::ApprovalDeclined => "approval_declined",
            Self::ApprovalFailed => "approval_failed",
            Self::ApprovalWithdrawn => "approval_withdrawn",
        }
    }
}

/// The outcome of a verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Authorized by the named grant. When that grant was counted, one use has
    /// already been spent — the spend happens inside [`verify`] so that
    /// exactly-once rides the ledger's atomic step rather than a
    /// check-then-act the caller could interleave.
    Allow {
        /// The grant that authorized it — the audit and revocation reference.
        grant_id: String,
    },
    /// Refused, with the reason nearest to authorization that was reached.
    Deny(DenyReason),
}

/// Rank a denial by how close it came, so the reported reason is the most
/// specific one any candidate reached. An operator debugging a refusal needs
/// "your budget is spent", not "nothing matched".
fn specificity(reason: DenyReason) -> u8 {
    match reason {
        DenyReason::NoMatchingGrant => 0,
        DenyReason::PeerNotMember => 1,
        DenyReason::SubjectSeatNotMember => 1,
        DenyReason::GrantExpired => 2,
        DenyReason::ClassWindowExceeded => 3,
        DenyReason::PromptUnavailable => 4,
        DenyReason::BudgetExhausted => 5,
        // Ranked above an exhausted budget: a fault is strictly nearer the
        // truth than a policy answer we did not actually compute.
        DenyReason::LedgerUnavailable => 6,
        // The set- and seat-level reasons are early returns that never enter
        // the candidate accumulation (SubjectUserUnknown and
        // TargetServiceUnverified never even reach `verify`), and the four approval outcomes are decided by the local
        // door's ask AFTER the verdict (gortyn/phase-6) — whose precedence is
        // by stage, not by this rank. So their rank is cosmetic, but the match
        // stays exhaustive so a new variant cannot ship unranked.
        DenyReason::NoGrantSet
        | DenyReason::NoCapabilityKey
        | DenyReason::GrantSetStale
        | DenyReason::GrantSetScopeMismatch
        | DenyReason::SubjectUserUnknown
        | DenyReason::TargetServiceUnverified
        | DenyReason::ApprovalTimeout
        | DenyReason::ApprovalDeclined
        | DenyReason::ApprovalFailed
        | DenyReason::ApprovalWithdrawn => 7,
    }
}

/// Does `binding` cover `op`? Pure set membership — no clock, no ledger, no
/// snapshot.
fn binding_covers(binding: &Binding, op: &ClassOperation<'_>, local_device_uuid: &str) -> bool {
    match binding {
        Binding::SshAdmissionV1(b) => match op {
            ClassOperation::SshAdmission {
                dialer,
                target_service,
            } => {
                b.dialer_device_uuids.iter().any(|d| d == dialer)
                    && b.target_services.iter().any(|s| s == target_service)
            }
            ClassOperation::SshSigning { .. } | ClassOperation::InferenceEgress { .. } => false,
        },
        Binding::SshSigningV1(b) => match op {
            ClassOperation::SshSigning {
                key_fp,
                requester,
                kind,
            } => {
                let requester_ok = signing_requester_covered(b, *requester, local_device_uuid);
                if !requester_ok || !b.key_fingerprints.iter().any(|k| k == key_fp) {
                    return false;
                }
                match kind {
                    SignKind::Userauth {
                        user,
                        dest_hostkey_fp,
                    } => {
                        if !b.kinds.iter().any(|k| k == SIGN_KIND_USERAUTH) {
                            return false;
                        }
                        let user_ok = b.any_user || b.users.iter().any(|u| u == user);
                        let dest_ok = match dest_hostkey_fp {
                            Some(fp) => {
                                b.any_destination
                                    || b.dest_hostkey_fingerprints.iter().any(|d| d == fp)
                            }
                            // No destination was proved. `any_destination` does NOT
                            // cover this: "any host" and "a host I cannot identify"
                            // are different authorizations, and conflating them
                            // would silently admit every pre-8.9 client under a
                            // grant that meant "anywhere, but I want to know where".
                            None => b.allow_unbound_destination,
                        };
                        user_ok && dest_ok
                    }
                    SignKind::Sshsig { namespace } => {
                        b.kinds.iter().any(|k| k == SIGN_KIND_SSHSIG)
                            && b.sshsig_namespaces.iter().any(|n| n == namespace)
                    }
                }
            }
            ClassOperation::SshAdmission { .. } | ClassOperation::InferenceEgress { .. } => false,
        },
        Binding::InferenceEgressV1(b) => match op {
            ClassOperation::InferenceEgress {
                provider,
                endpoint_host,
                model,
                request_class,
            } => {
                let scope_ok = b.provider_scopes.iter().any(|s| {
                    s.provider == *provider
                        && (s.any_endpoint_host || s.endpoint_host == *endpoint_host)
                        && (s.any_model || s.models.iter().any(|m| m == model))
                });
                // Class semantics are dynamic by ratified decision (phase-1 PRD,
                // 2026-08-10): `request_class` is the seat's CURRENT label for the
                // model, so a relabel re-points class-scoped coverage — bounded by
                // the model dimension above, which a relabel can never widen.
                let class_ok = if b.any_request_class {
                    true
                } else {
                    // An unclassified model cannot satisfy a class-constrained
                    // grant: fail closed rather than treating "unknown" as "fine".
                    match request_class {
                        Some(c) => b.request_classes.iter().any(|rc| rc == c),
                        None => false,
                    }
                };
                scope_ok && class_ok
            }
            ClassOperation::SshAdmission { .. } | ClassOperation::SshSigning { .. } => false,
        },
    }
}

// Both identities enumeration and a concrete signature use this requester
// rule. In particular a peer naming the local seat cannot borrow peer scope.
fn signing_requester_covered(
    binding: &crate::SshSigningBindingV1,
    requester: Requester<'_>,
    local: &str,
) -> bool {
    match requester {
        Requester::SelfSeat => binding.allow_self_requester,
        Requester::Peer(uuid) if uuid == local => binding.allow_self_requester,
        Requester::Peer(uuid) => binding.requester_device_uuids.iter().any(|r| r == uuid),
    }
}

/// Validate the enforcing seat's claimed stable name against its actual
/// transport identity.
///
/// This deliberately performs a forward `device_uuid` → `EndpointId` lookup:
/// the caller supplies the name it claims, and the snapshot either binds that
/// name to this process's actual transport identity or it does not. Reversing —
/// asking the snapshot which name this endpoint has — would let the installed
/// set CHOOSE the seat's identity instead of the seat proving one, so a caller
/// could never be wrong and the check could never fail.
///
/// *The original justification here was narrower and is now stale, kept
/// corrected rather than deleted because the correction changes what a reader
/// may rely on.* It said a reverse lookup would be nondeterministic because two
/// devices might share an endpoint id. At cert/snapshot v3 that cannot happen:
/// `AuthorizedSet::from_snapshot` refuses a snapshot binding one `EndpointId`
/// under two device UUIDs (ADR 0030 decision 8), so the reverse map is
/// injective on any set that installs. Determinism is therefore no longer the
/// reason — the proof obligation is, and it survives any future format change.
/// A seat that needs to *find* its own name reverses through
/// [`AuthorizedSet::sole_device_uuid_of`], which fails closed on a tie; this
/// function is where that name is then *earned*.
///
/// The proof is judged at `now_unix` as well (`future/0120`): a seat whose own
/// cert has lapsed since the snapshot installed is no longer a member, so it
/// authorizes nothing, exactly as its peers already refuse it. This is the
/// promise [`AuthorizedSet::not_after_of`]'s doc makes for the seat's own cert.
/// The seat's own record is read directly: the name is proved bound to this
/// endpoint on the line before, and a set built by `from_snapshot` binds an
/// endpoint under one name only, so this is `contains_at`'s answer without its
/// scan over every member.
fn local_device_uuid<'a>(ctx: &VerifyCtx<'a>) -> Option<&'a str> {
    (ctx.snapshot.endpoint_of(ctx.local_device_uuid) == Some(ctx.local_endpoint_id)
        && ctx
            .snapshot
            .not_after_of(ctx.local_device_uuid)
            .is_some_and(|not_after| ctx.now_unix <= not_after))
    .then_some(ctx.local_device_uuid)
}

/// Does the installed set's OUTER scope (if any) name the snapshot-proved
/// local seat? Vacuously true with no set installed — absence is
/// [`DenyReason::NoGrantSet`]'s to report, downstream.
///
/// This re-check exists because `verify_grant_set` already compared the
/// scope, but against a string its caller supplied — and nothing couples that
/// string to the identity this verifier proves. A set scoped to a look-alike
/// name verifies under an installer that passes the look-alike, then would
/// authorize here because only the inner records are re-examined. The inner
/// half is transitively safe (a record's seat scope is checked against the
/// proved name); the outer half is not, so it is checked rather than trusted.
///
/// Checked immediately after the local-seat proof and BEFORE peer membership:
/// a wrong-seat set is a property of the installed set itself, and reporting
/// a coincidentally removed peer instead would misattribute the fault.
fn set_scope_binds_local(ctx: &VerifyCtx<'_>, local_device_uuid: &str) -> bool {
    ctx.set
        .and_then(|set| set.scope_device_uuid())
        .is_none_or(|scope| scope == local_device_uuid)
}

/// The remote peer this operation names, if it names one.
fn named_peer<'o>(op: &ClassOperation<'o>, local_device_uuid: &str) -> Option<&'o str> {
    match op {
        ClassOperation::SshAdmission { dialer, .. } => Some(*dialer),
        ClassOperation::SshSigning {
            requester: Requester::Peer(uuid),
            ..
        } if *uuid != local_device_uuid => Some(*uuid),
        _ => None,
    }
}

/// Is the peer this operation names still a current member, at `now_unix`?
/// The snapshot judged the peer's cert when it installed; this judges it again
/// at the verifier's clock, so a cert that lapsed since then denies
/// (`future/0120`).
fn peer_is_member(op: &ClassOperation<'_>, ctx: &VerifyCtx<'_>, local_device_uuid: &str) -> bool {
    match named_peer(op, local_device_uuid) {
        Some(uuid) => ctx
            .snapshot
            .endpoint_of(uuid)
            .is_some_and(|id| ctx.snapshot.contains_at(&id, ctx.now_unix)),
        None => true,
    }
}

/// Is `device_uuid` a member whose certificate holds no capability key? Read
/// from the snapshot of this call, so it follows the installed member list and
/// not the grant set: the two install apart, in either order.
fn holds_no_key(ctx: &VerifyCtx<'_>, device_uuid: &str) -> bool {
    ctx.snapshot
        .endpoint_of(device_uuid)
        .is_some_and(|id| ctx.snapshot.is_keyless(&id))
}

/// The seat-level gates that every read and the verdict share, in this order:
/// the enforcing seat's snapshot proof, its capability key, the installed set's
/// outer scope, the operation-named peer's membership, and that peer's
/// capability key. Yields the proved local `device_uuid`, the only seat scope a
/// record may name. One function, so that no path can ask four of the five.
///
/// Membership is asked before the key at both ends: a seat or peer that is not
/// a member is reported as that. Only the peer the operation NAMES is asked,
/// never the other peers a grant lists.
fn seat_gates<'s>(op: &ClassOperation<'_>, ctx: &VerifyCtx<'s>) -> Result<&'s str, DenyReason> {
    let Some(local_device_uuid) = local_device_uuid(ctx) else {
        return Err(DenyReason::SubjectSeatNotMember);
    };
    if holds_no_key(ctx, local_device_uuid) {
        return Err(DenyReason::NoCapabilityKey);
    }
    if !set_scope_binds_local(ctx, local_device_uuid) {
        return Err(DenyReason::GrantSetScopeMismatch);
    }
    if !peer_is_member(op, ctx, local_device_uuid) {
        return Err(DenyReason::PeerNotMember);
    }
    if named_peer(op, local_device_uuid).is_some_and(|peer| holds_no_key(ctx, peer)) {
        return Err(DenyReason::NoCapabilityKey);
    }
    Ok(local_device_uuid)
}

/// The candidates that match this operation on identity and class, paired with
/// their decoded bindings. Shared by [`verify`] and [`covered`] so the two can
/// never disagree about which grants are even eligible.
/// The standing-grant eligibility every read and the verdict share: a grant
/// whose validity window exceeds its class ceiling, or which is marked
/// human-in-loop, authorizes nothing automatically. The order is load-bearing
/// for [`verify`]'s reason — the window is judged before the prompt flag, so
/// an over-long prompt-marked grant reports `ClassWindowExceeded`.
fn standing_eligibility(
    record: &CurrentGrantRecord<'_>,
    class: GrantClass,
) -> Result<(), DenyReason> {
    let window = record
        .expires_at_unix()
        .saturating_sub(record.not_before_unix());
    if window > class_max_validity_secs(class) {
        return Err(DenyReason::ClassWindowExceeded);
    }
    if record.human_in_loop() {
        return Err(DenyReason::PromptUnavailable);
    }
    Ok(())
}

/// What [`candidates`] found: the in-window records with their bindings, and
/// the bindings of the records whose window has CLOSED.
struct Candidates<'s> {
    current: Vec<(CurrentGrantRecord<'s>, Binding)>,
    /// Bindings of records past `expires_at`, beside each record's id — never
    /// of a SCHEDULED record (`now < not_before`). "Your grant expired" is the
    /// right answer only for a window that has ended; one that has not begun
    /// yet is, today, simply no grant (gortyn/4.6 review F-52). The id is for
    /// [`self_seat_recheck`], which asks about ONE record.
    expired: Vec<(&'s str, Binding)>,
}

fn candidates<'s>(
    op: &ClassOperation<'_>,
    ctx: &VerifyCtx<'s>,
    local_device_uuid: &str,
) -> Result<Candidates<'s>, DenyReason> {
    let Some(set) = ctx.set else {
        return Err(DenyReason::NoGrantSet);
    };
    let class = op.class();
    let mut expired = Vec::new();
    let mut out = Vec::new();
    for record in set.records() {
        let profile = record.profile();
        if profile.class() != class.discriminant()
            || record.seat_device_uuid() != local_device_uuid
            || record.subject_user() != ctx.subject_user
        {
            continue;
        }
        // valid_at is the ONLY door to the binding, by construction in
        // mesh-cert: an expired grant's authorizing field is unreachable, so
        // "forgot to check expiry" is a compile error rather than a review
        // catch.
        let Some(current) = record.valid_at(ctx.now_unix) else {
            // Re-open the clock gate at `not_before` (inclusive) purely to read
            // the binding: "your grant expired" is only the right answer when
            // the expired grant would actually have covered this operation,
            // which each caller judges against its own operation. Flagging
            // every out-of-window record of the same class would report expiry
            // for operations no grant ever authorized, and — far worse — the
            // old `out.is_empty()` guard SUPPRESSED it whenever any unrelated
            // grant was live.
            //
            // Only a window that has ENDED is kept. `valid_at` fails on both
            // sides of the window, and a scheduled record read as expired
            // told an operator to renew a grant that had not started yet.
            if ctx.now_unix >= record.expires_at_unix()
                && let Some(at_start) = record.valid_at(record.not_before_unix())
                && let Ok(b) = decode_binding(profile, at_start.binding())
            {
                expired.push((record.grant_id(), b));
            }
            continue;
        };
        let Ok(binding) = decode_binding(profile, current.binding()) else {
            continue;
        };
        out.push((current, binding));
    }
    Ok(Candidates {
        current: out,
        expired,
    })
}

/// How fresh an installed grant set is, at one instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetFreshness {
    /// Seconds since the authority composed the set, **saturating**: a
    /// forward-dated set reports `0` rather than an age that ran backwards.
    ///
    /// A `0` therefore means "composed now" OR "composed at any time in the
    /// future", and [`Self::stale`] does not separate those either — it reports
    /// whether the forward-dating exceeded the skew allowance, never whether
    /// forward-dating happened at all. Nothing in this type distinguishes a
    /// set composed this second from one composed a minute from now, and
    /// nothing needs to: both are inside the tolerance a distributed clock
    /// requires.
    pub age_secs: u64,
    /// Whether the set is past the ceiling, or forward-dated beyond the skew
    /// allowance. [`verify`] denies `grant_set_stale` on exactly this.
    pub stale: bool,
}

/// The staleness rule for an installed grant set — the ONE implementation.
///
/// Extracted so the enforcement path and any read surface cannot disagree about
/// whether a seat's set is current. [`verify`] is this crate's anti-fork control
/// for the verdict, and a second copy of this comparison in a diagnostic path
/// would be a policy fork wearing a diagnostic's clothes: the read would report
/// "fresh" while enforcement denied, or the reverse, and each would look
/// locally correct.
///
/// Three rules, all load-bearing:
///
/// 1. **Age equal to the ceiling is FRESH**; the ceiling plus one second is
///    stale. The comparison is `>`, matching the phase language "past the
///    ceiling" — tightening it to `>=` would be a behavior change to a tested
///    normative-adjacent path for no gain.
/// 2. **Forward-dating past [`GRANT_SET_FORWARD_SKEW_SECS`] is stale.** A set
///    dated in the future would make `now - issued_at` saturate to zero and
///    read as eternally fresh, so a composer bug (JS milliseconds through the
///    JSON ceremony rail) or a hostile signer could switch the staleness gate
///    off permanently. Refused outright, the envelope/voucher skew idiom.
/// 3. Consequently a set forward-dated **beyond** the allowance reports
///    `age_secs = 0` **and** `stale = true`. That pair is not a contradiction;
///    it is the only honest rendering of an artifact whose own timestamp is
///    impossible. A set forward-dated *within* the allowance reports
///    `age_secs = 0` and `stale = false` — indistinguishable, by design, from
///    one composed this second.
///
/// `max_set_staleness_secs` is the caller's **effective** ceiling —
/// `min(signer-declared, locally-configured)`, narrow-only. Passing the
/// configured ceiling alone would ignore a signer asking for a tighter cadence,
/// which is the widening direction.
pub fn set_freshness(
    issued_at_unix: u64,
    now_unix: u64,
    max_set_staleness_secs: u64,
) -> SetFreshness {
    let age_secs = now_unix.saturating_sub(issued_at_unix);
    let forward_dated = issued_at_unix > now_unix.saturating_add(GRANT_SET_FORWARD_SKEW_SECS);
    SetFreshness {
        age_secs,
        stale: forward_dated || age_secs > max_set_staleness_secs,
    }
}

/// Decide whether `op` is authorized, spending a counted budget if one applies.
///
/// Order, and why it is this order:
/// 1. **Staleness first**, over the whole set — a seat that may be missing a
///    revocation should not be reasoning about individual grants at all.
/// 2. Check that the snapshot binds this process's claimed `device_uuid` to its
///    actual `EndpointId`, which proves the subject seat is current and yields
///    the only seat scope the verifier will accept; then that this seat's
///    certificate holds a capability key; then that the installed set's OUTER
///    scope names the proved seat; then any operation-named peer's membership,
///    and that its certificate holds a capability key.
/// 3. Class, seat scope, subject, and validity window.
/// 4. Whether the binding covers the operation, then the class ceiling, then
///    the human-in-loop mark. Coverage comes first deliberately: a reason like
///    `class_window_exceeded` is only meaningful for a candidate that actually
///    covers the operation, so testing it on non-covering candidates would
///    attribute a refusal to the wrong grant.
/// 5. **The ledger last**, because a spend is irreversible: nothing may consume
///    a use until every other condition has already passed.
///
/// **Not cancellation-safe past the ledger await.** A spend commits inside
/// `try_spend`, so a dropped future can consume a use that no caller ever
/// observes as an `Allow`. Enforcement points must not wrap this in a
/// `timeout`/`select!` that abandons it; bound the ledger inside its own
/// implementation instead.
///
/// Candidates are consulted **uncounted first, then counted in `grant_id`
/// order**. Without a fixed order, which budget burned would depend on
/// iteration, and a standing uncounted grant could be shadowed by a counted
/// sibling that silently spent a use to authorize what was already free.
///
/// The walk itself is `standing_walk`, shared with the local door's approval
/// entry ([`self_seat_verify`], [`self_seat_spend`]) so that the two cannot
/// disagree about gates, eligibility, order or spending (gortyn/phase-6). Here
/// nothing is askable: a covering `human_in_loop` record is refused
/// `prompt_unavailable`, as it always has been.
pub async fn verify(
    op: &ClassOperation<'_>,
    ctx: &VerifyCtx<'_>,
    ledger: &dyn GrantLedger,
) -> Verdict {
    match standing_walk(op, ctx, ledger, false).await {
        Err(reason) => Verdict::Deny(reason),
        Ok(Walk {
            allowed: Some(allowed),
            ..
        }) => Verdict::Allow {
            grant_id: allowed.grant_id,
        },
        Ok(walk) => Verdict::Deny(walk.worst),
    }
}

/// The set- and seat-level gates, in [`verify`]'s order (steps 1 and 2 of its
/// doc): staleness, then [`seat_gates`].
fn set_and_seat_gates<'s>(
    op: &ClassOperation<'_>,
    ctx: &VerifyCtx<'s>,
) -> Result<&'s str, DenyReason> {
    if let Some(set) = ctx.set
        && set_freshness(
            set.issued_at_unix(),
            ctx.now_unix,
            ctx.max_set_staleness_secs,
        )
        .stale
    {
        return Err(DenyReason::GrantSetStale);
    }
    seat_gates(op, ctx)
}

/// A standing record's authorization, as [`standing_walk`] found it.
struct StandingAllow {
    grant_id: String,
    /// A counted use was spent for it.
    counted: bool,
}

/// What [`standing_walk`] found.
struct Walk<'s> {
    /// The standing record that authorized the operation; the walk stops there.
    allowed: Option<StandingAllow>,
    /// The most specific reason any candidate reached — [`verify`]'s answer
    /// when nothing authorized.
    worst: DenyReason,
    /// The record whose SPEND produced `worst`, when `worst` is a spend
    /// outcome (`budget_exhausted`, `ledger_unavailable`).
    worst_grant: Option<CurrentGrantRecord<'s>>,
    /// Covering, in-window `human_in_loop` records set aside as ALLOWANCES
    /// instead of refused — only when the walk ran `askable` — in the walk's
    /// own spend order (uncounted first, then counted by id).
    /// Each record retains its binding's any-user display metadata.
    allowances: Vec<(CurrentGrantRecord<'s>, bool)>,
}

impl<'s> Walk<'s> {
    /// Fold a candidate's outcome into `worst`, remembering which record's
    /// spend produced it. [`DenyReason::max_by`] keeps the earlier reason on a
    /// tie, so the grant named is the FIRST in walk order to reach it.
    fn note(&mut self, reason: DenyReason, spent_against: Option<CurrentGrantRecord<'s>>) {
        let worst = self.worst.max_by(reason);
        if worst != self.worst {
            self.worst = worst;
            self.worst_grant = spent_against;
        }
    }

    fn denial(self) -> SelfSeatDenial {
        SelfSeatDenial {
            reason: self.worst,
            grant_id: self.worst_grant.map(|record| record.grant_id().to_owned()),
            human_in_loop: self.worst_grant.map(|record| record.human_in_loop()),
        }
    }
}

/// The ONE candidate walk: [`verify`]'s steps 1–5, standing records only.
///
/// Every covering record is judged in `verify`'s order and a standing one is
/// spent exactly as `verify` spends it; the first that authorizes ends the
/// walk. An exhausted or erring counted record falls through to the next
/// candidate. When `askable`, a covering record whose ONLY bar is its
/// `human_in_loop` mark (it passed the class window) is set aside in
/// [`Walk::allowances`] rather than refused — so it is never spent here, and
/// never contributes `prompt_unavailable`. Not `askable`, it is refused by
/// name, as [`verify`] always has.
///
/// **Not cancellation-safe past the ledger await** (see [`verify`]).
async fn standing_walk<'s>(
    op: &ClassOperation<'_>,
    ctx: &VerifyCtx<'s>,
    ledger: &dyn GrantLedger,
    askable: bool,
) -> Result<Walk<'s>, DenyReason> {
    let local_device_uuid = set_and_seat_gates(op, ctx)?;
    let Candidates {
        current: mut matched,
        expired,
    } = candidates(op, ctx, local_device_uuid)?;
    let expired_covering = expired
        .iter()
        .any(|(_, binding)| binding_covers(binding, op, local_device_uuid));
    let mut walk = Walk {
        allowed: None,
        worst: if expired_covering {
            DenyReason::GrantExpired
        } else {
            DenyReason::NoMatchingGrant
        },
        worst_grant: None,
        allowances: Vec::new(),
    };

    matched.sort_by(|a, b| {
        a.0.use_count()
            .is_some()
            .cmp(&b.0.use_count().is_some())
            .then_with(|| a.0.grant_id().cmp(b.0.grant_id()))
    });

    for (record, binding) in &matched {
        if !binding_covers(binding, op, local_device_uuid) {
            continue;
        }
        match standing_eligibility(record, op.class()) {
            Ok(()) => {}
            Err(DenyReason::PromptUnavailable) if askable => {
                // The sheet's "(any user permitted)", display only. Exhaustive,
                // so a new binding that can cover a sign must decide it here.
                let any_user = match binding {
                    Binding::SshSigningV1(b) => b.any_user,
                    // `binding_covers` never lets these cover a sign; if one
                    // did, overstating the guest's choice is the safe side.
                    Binding::SshAdmissionV1(_) | Binding::InferenceEgressV1(_) => true,
                };
                walk.allowances.push((*record, any_user));
                continue;
            }
            Err(reason) => {
                walk.note(reason, None);
                continue;
            }
        }
        match record.use_count() {
            None => {
                walk.allowed = Some(StandingAllow {
                    grant_id: record.grant_id().to_owned(),
                    counted: false,
                });
                return Ok(walk);
            }
            Some(limit) => match ledger
                .try_spend(
                    record.grant_id(),
                    limit,
                    ctx.now_unix,
                    record.expires_at_unix(),
                )
                .await
            {
                Ok(true) => {
                    walk.allowed = Some(StandingAllow {
                        grant_id: record.grant_id().to_owned(),
                        counted: true,
                    });
                    return Ok(walk);
                }
                Ok(false) => walk.note(DenyReason::BudgetExhausted, Some(*record)),
                // A ledger that cannot be read cannot be known to have uses
                // left, so a storage fault denies — but says so by its own name.
                Err(_) => walk.note(DenyReason::LedgerUnavailable, Some(*record)),
            },
        }
    }
    Ok(walk)
}

/// One `SIGN_REQUEST` on THIS seat's own local agent door, as the approval
/// entry judges it (gortyn/phase-6, P6-15).
///
/// There is no requester field, and that is the point: the entry judges the
/// seat's OWN request by construction ([`Requester::SelfSeat`]), so a peer's
/// request cannot even be expressed to it. The `proxenos/ssh-agent/1` tenant,
/// which never prompts, keeps [`verify`] (PRD decision 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelfSeatSign<'a> {
    /// The signing key's OpenSSH `SHA256:…` fingerprint.
    pub key_fp: &'a str,
    /// What was asked for, with the context the door proved.
    pub kind: SignKind<'a>,
}

impl<'a> SelfSeatSign<'a> {
    fn op(&self) -> ClassOperation<'a> {
        ClassOperation::SshSigning {
            key_fp: self.key_fp,
            requester: Requester::SelfSeat,
            kind: self.kind,
        }
    }
}

/// Why the approval entry refused — and, when the reason is a SPEND outcome,
/// which record's spend produced it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfSeatDenial {
    /// The verifier's reason. With no factor enrolled it is exactly what
    /// [`verify`] answers for the same operation, context and ledger.
    pub reason: DenyReason,
    /// The record whose spend produced `reason`, when `reason` is
    /// `budget_exhausted` or `ledger_unavailable`; `None` otherwise. On
    /// `ledger_unavailable` the use may or may not have been consumed (Q01):
    /// a row names the grant and makes no claim about the spend.
    pub grant_id: Option<String>,
    /// The deciding record's mark, from the SAME set the spend judged (SC-F02).
    /// Present exactly when `grant_id` is; a later install must not change
    /// whether an exhausted or erring spend judged an allowance.
    pub human_in_loop: Option<bool>,
}

/// What [`self_seat_verify`] decided — the local door's classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelfSeatVerdict {
    /// A STANDING record authorized it, exactly as [`verify`] would have: no
    /// ask, no sheet.
    Standing {
        /// The authorizing record — the audit and revocation reference.
        grant_id: String,
        /// Its counted use was spent.
        counted: bool,
    },
    /// Only an allowance covers it, and an enrolled factor could approve:
    /// the request needs a human. NOTHING was spent on any allowance.
    NeedsApproval,
    /// Refused.
    Deny(SelfSeatDenial),
}

/// What [`self_seat_spend`] decided — the fresh spend-last call under the
/// sheet permit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalSpend {
    /// A standing record authorizes it after all: no sheet.
    Standing {
        /// The authorizing record.
        grant_id: String,
        /// Its counted use was spent.
        counted: bool,
    },
    /// "Spent, pending approval": the allowance this ask spends — one use when
    /// `counted` (a finite budget), none for an unlimited one. The ask's sheet
    /// and row name it.
    Pending {
        /// The allowance spent.
        grant_id: String,
        /// A finite budget's use was spent (`false` for an unlimited one).
        counted: bool,
        /// Whether the spent binding permitted any remote user. Sheet context
        /// only; the post-answer recheck still enforces the current binding.
        any_user: bool,
    },
    /// Refused.
    Deny(SelfSeatDenial),
}

/// The local agent door's verdict, approval-aware (gortyn/phase-6, P6-15): the
/// classification an ask starts from, AND the standing-first pass it repeats
/// under the sheet permit before any helper starts (R2-Q01, R3-Q01).
///
/// [`verify`]'s own walk — the same gates, candidates, order and spends — with
/// ONE difference: when `factors` holds an enrolled factor, a covering
/// in-window `human_in_loop` record is set aside as an ALLOWANCE instead of
/// refused `prompt_unavailable`. Then:
/// - a standing record that authorizes (uncounted first, then counted, spent
///   exactly as `verify` spends) → [`SelfSeatVerdict::Standing`]; an
///   exhausted or erring counted record falls through, as in `verify`;
/// - else, if an allowance covers → [`SelfSeatVerdict::NeedsApproval`],
///   NOTHING spent on it. This pass spends counted STANDING records and never
///   an allowance: no non-spending read can admit a counted standing record,
///   whose authority is its spend;
/// - else → `verify`'s reason.
///
/// **"Off" is structural** (review F14): with `factors` empty nothing is
/// askable, and the answer — reason, spends and all — is exactly [`verify`]'s.
/// The local door passes an empty set until the ask's lifecycle lands; there
/// is no flag to forget. Every factor kind today is user-verified at endpoint
/// scope (Touch ID on this seat), which is what satisfies `human_in_loop` for
/// the seat's own request (decision 3); a weaker kind would need an appended
/// loosening field, and would be filtered out here.
///
/// **Not cancellation-safe past the ledger await** (see [`verify`]).
pub async fn self_seat_verify(
    sign: &SelfSeatSign<'_>,
    ctx: &VerifyCtx<'_>,
    ledger: &dyn GrantLedger,
    factors: &[EnrolledFactor],
) -> SelfSeatVerdict {
    let op = sign.op();
    match standing_walk(&op, ctx, ledger, !factors.is_empty()).await {
        Err(reason) => SelfSeatVerdict::Deny(SelfSeatDenial {
            reason,
            grant_id: None,
            human_in_loop: None,
        }),
        Ok(Walk {
            allowed: Some(allowed),
            ..
        }) => SelfSeatVerdict::Standing {
            grant_id: allowed.grant_id,
            counted: allowed.counted,
        },
        Ok(walk) if !walk.allowances.is_empty() => SelfSeatVerdict::NeedsApproval,
        Ok(walk) => SelfSeatVerdict::Deny(walk.denial()),
    }
}

/// The fresh spend-last call (gortyn/phase-6, P6-15; Q04, R2-Q01 to R2-Q03,
/// R3-Q01): run under the sheet permit AFTER the factor reported it can ask,
/// against the LIVE set — nothing from the classification is carried over.
///
/// Standing-first again, exactly as [`self_seat_verify`]: a standing record
/// that authorizes now ends the ask with no sheet
/// ([`ApprovalSpend::Standing`]). Otherwise the allowances, in `verify`'s
/// spend order — unlimited first, then counted by id: an unlimited one
/// authorizes with no ledger call (`counted: false`); a counted one is spent
/// atomically (`counted: true`); an exhausted one reports `budget_exhausted`
/// and an erring one `ledger_unavailable` — the spend's own result, recorded
/// first (R2-Q03) — and the next is tried. A different allowance that now
/// covers is the one spent.
///
/// With `factors` empty nothing is askable, and the answer is [`verify`]'s.
///
/// **Not cancellation-safe past the ledger await** (see [`verify`]): the
/// caller holds a withdrawal or a deadline until this returns.
pub async fn self_seat_spend(
    sign: &SelfSeatSign<'_>,
    ctx: &VerifyCtx<'_>,
    ledger: &dyn GrantLedger,
    factors: &[EnrolledFactor],
) -> ApprovalSpend {
    let op = sign.op();
    let mut walk = match standing_walk(&op, ctx, ledger, !factors.is_empty()).await {
        Err(reason) => {
            return ApprovalSpend::Deny(SelfSeatDenial {
                reason,
                grant_id: None,
                human_in_loop: None,
            });
        }
        Ok(walk) => walk,
    };
    if let Some(allowed) = walk.allowed.take() {
        return ApprovalSpend::Standing {
            grant_id: allowed.grant_id,
            counted: allowed.counted,
        };
    }
    for (record, any_user) in std::mem::take(&mut walk.allowances) {
        let Some(limit) = record.use_count() else {
            return ApprovalSpend::Pending {
                grant_id: record.grant_id().to_owned(),
                counted: false,
                any_user,
            };
        };
        match ledger
            .try_spend(
                record.grant_id(),
                limit,
                ctx.now_unix,
                record.expires_at_unix(),
            )
            .await
        {
            Ok(true) => {
                return ApprovalSpend::Pending {
                    grant_id: record.grant_id().to_owned(),
                    counted: true,
                    any_user,
                };
            }
            Ok(false) => walk.note(DenyReason::BudgetExhausted, Some(record)),
            Err(_) => walk.note(DenyReason::LedgerUnavailable, Some(record)),
        }
    }
    ApprovalSpend::Deny(walk.denial())
}

/// The post-answer check (gortyn/phase-6, P6-15; R2-Q02): after a human
/// approved, does the SPENT record still authorize THIS operation in the live
/// context? Synchronous — no await between the answer and this read —
/// non-spending, and it never selects another record.
///
/// The verifier's full non-spending check, in [`verify`]'s order: a stale set
/// is `grant_set_stale`; a failed snapshot proof of this seat,
/// `subject_seat_not_member` (the seat's own request names no peer to check);
/// this seat with no capability key, `no_capability_key`; a set scoped to
/// another seat, `grant_set_scope_mismatch`; no set, `no_grant_set`. Then for `grant_id` ONLY: missing, another class, seat or
/// subject, a window not yet open, an undecodable binding, or one that no
/// longer covers this operation — `no_matching_grant`; a window that has
/// ended — `grant_expired`, but only when the record otherwise covers this
/// operation; a covering record over its class window ceiling —
/// `class_window_exceeded`. The verified factor is what the record's
/// `human_in_loop` asks for, so it is not judged again; the budget was spent
/// already, so it is not read.
///
/// Not [`covered`]: that read skips staleness, and refuses a `human_in_loop`
/// record outright.
pub fn self_seat_recheck(
    sign: &SelfSeatSign<'_>,
    ctx: &VerifyCtx<'_>,
    grant_id: &str,
) -> Result<(), DenyReason> {
    let op = sign.op();
    let local_device_uuid = set_and_seat_gates(&op, ctx)?;
    let Candidates { current, expired } = candidates(&op, ctx, local_device_uuid)?;
    if let Some((record, binding)) = current
        .iter()
        .find(|(record, _)| record.grant_id() == grant_id)
    {
        if !binding_covers(binding, &op, local_device_uuid) {
            return Err(DenyReason::NoMatchingGrant);
        }
        // Past the class window, the only bar `standing_eligibility` knows is
        // the `human_in_loop` mark — which the verified factor satisfies.
        if standing_eligibility(record, op.class()) == Err(DenyReason::ClassWindowExceeded) {
            return Err(DenyReason::ClassWindowExceeded);
        }
        return Ok(());
    }
    if expired
        .iter()
        .any(|(id, binding)| *id == grant_id && binding_covers(binding, &op, local_device_uuid))
    {
        return Err(DenyReason::GrantExpired);
    }
    Err(DenyReason::NoMatchingGrant)
}

impl DenyReason {
    fn max_by(self, other: DenyReason) -> DenyReason {
        if specificity(other) > specificity(self) {
            other
        } else {
            self
        }
    }
}

/// Is `op` still authorized *right now*, ignoring budgets — the predicate the
/// mesh sweep uses to decide whether a live connection may stay up.
///
/// **The ledger is deliberately skipped.** Budgets gate NEW operations; an
/// exhausted count is not a withdrawal of authorization, and consulting it here
/// would tear down the very stream a count-of-1 admission grant just admitted.
/// Teardown triggers are revocation-by-omission, TTL expiry, membership loss,
/// and a lost capability key.
///
/// Membership, and a capability key, are checked for both the enforcing subject
/// seat and any peer the operation names. This makes the predicate safe for
/// consumers without a separate membership sweep, and keeps subject-seat
/// revocation effective for local-only operations such as inference egress and
/// self-requested signing.
///
/// **Staleness is the other deliberate skip**, alongside the ledger: this
/// function does not read `ctx.max_set_staleness_secs` at all. A sweep that
/// wants a frozen-courier seat to tear down live connections must compare
/// `set.issued_at_unix()` against its own ceiling BEFORE calling. (Whether it
/// should is an open operator decision; the point here is that no value in that
/// field changes this function in either direction.)
pub fn covered(op: &ClassOperation<'_>, ctx: &VerifyCtx<'_>) -> bool {
    let Ok(local_device_uuid) = seat_gates(op, ctx) else {
        return false;
    };
    match candidates(op, ctx, local_device_uuid) {
        Ok(found) => found.current.iter().any(|(record, binding)| {
            standing_eligibility(record, op.class()).is_ok()
                && binding_covers(binding, op, local_device_uuid)
        }),
        Err(_) => false,
    }
}

/// Signing keys covered for this requester, before any signature context is
/// available. The identities filter uses this union; a signature still calls
/// [`verify`] with its actual kind, user, namespace and proved destination.
/// Like [`covered`], this read skips staleness and budgets, and never spends a
/// use. Membership, subject, seat, grant lifetime and requester scope apply.
pub fn covered_signing_keys(requester: Requester<'_>, ctx: &VerifyCtx<'_>) -> Vec<String> {
    signing_records_for(requester, ctx, Eligibility::StandingOnly)
        .map(|found| found.keys)
        .unwrap_or_default()
}

/// The local agent door's two coverage reads (gortyn/phase-6, P6-22), from
/// ONE context — one snapshot of the installed set, so a listing never mixes
/// two installs.
///
/// The door lists keys in three tiers — standing only, then mixed, then
/// allowance only (Q13) — and the union of named keys cannot find the MIXED
/// tier: a key a standing record covers for `sshsig` and an allowance covers
/// for `userauth` is simply "named". So the two memberships are kept apart.
/// Like [`covered_signing_keys`], neither read skips a budget-exhausted record
/// (coverage reads no ledger) and neither spends.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SigningKeyCoverage {
    /// Keys a STANDING record covers — exactly [`covered_signing_keys`].
    pub standing: Vec<String>,
    /// Keys an ALLOWANCE covers: a `human_in_loop` record inside its class
    /// window — exactly the records the approval entry can spend
    /// ([`self_seat_spend`]). An over-window record is neither: the verdict
    /// refuses it `class_window_exceeded`. Sorted and deduplicated.
    pub allowance: Vec<String>,
}

/// [`SigningKeyCoverage`] for this requester (gortyn/phase-6, P6-22): the
/// shared walk behind [`covered_signing_keys`] and
/// [`signing_records_naming`], run for the standing and the allowance
/// records against the same `ctx`.
pub fn signing_key_coverage(requester: Requester<'_>, ctx: &VerifyCtx<'_>) -> SigningKeyCoverage {
    SigningKeyCoverage {
        standing: covered_signing_keys(requester, ctx),
        allowance: signing_records_for(requester, ctx, Eligibility::Allowance)
            .map(|found| found.keys)
            .unwrap_or_default(),
    }
}

/// What the `ssh-signing` records say about a requester, WITHOUT the standing
/// eligibility filter — every record that NAMES it, prompt-marked and
/// over-window ones included (gortyn/4.2, P4-15 and P4-18).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SigningRecordsNaming {
    /// At least one `ssh-signing` record names this requester.
    pub named: bool,
    /// The union of those records' key fingerprints, sorted and deduplicated.
    pub keys: Vec<String>,
    /// At least one `ssh-signing` record whose window has ENDED names this
    /// requester — a scheduled record (not yet valid) never sets it. Read
    /// together with `!named`: a requester named ONLY by lapsed records is
    /// refused `grant_expired`, the reason the seat's local door gives for the
    /// same lapse, rather than `no_matching_grant` ("you never had one"), which
    /// calls for a different operator action (gortyn/4.6 review F-37).
    pub named_by_expired: bool,
}

/// Every `ssh-signing` record that NAMES this requester — the key-holding
/// seat's open gate and its sign pre-check read, in ONE call so the two can
/// never disagree (gortyn/4.2 P4-15 + P4-18).
///
/// **No standing eligibility is applied**, and that is the whole point. This
/// read decides whether the requester gets to REACH the verdict, not what the
/// verdict is: a key covered only by a `human_in_loop` record must pass the
/// core's coverage pre-check so the verdict can answer the named
/// `prompt_unavailable`, and an over-window record must likewise reach
/// [`class_max_validity_secs`]'s own `class_window_exceeded`. Filtering either
/// here would collapse both into the wrong `no_matching_grant` and hide a
/// demand the operator needs to see. It authorizes nothing on its own —
/// [`verify`] still runs, with every gate.
///
/// The `Err` arm carries the seat's OWN faults under their own reasons, so an
/// open-time refusal names what is actually wrong rather than blaming the
/// requester. Like [`covered_signing_keys`] it skips staleness and the ledger
/// and never spends.
pub fn signing_records_naming(
    requester: Requester<'_>,
    ctx: &VerifyCtx<'_>,
) -> Result<SigningRecordsNaming, DenyReason> {
    signing_records_for(requester, ctx, Eligibility::Any)
}

/// Which records the shared walk keeps.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Eligibility {
    /// Only records that authorize automatically today — the identities
    /// filter's rule ([`standing_eligibility`]).
    StandingOnly,
    /// Only records the approval entry can spend as ALLOWANCES: those
    /// [`standing_eligibility`] refuses for exactly one bar, the
    /// `human_in_loop` mark — the window is judged first, so an over-window
    /// record is not one (gortyn/phase-6, P6-22).
    Allowance,
    /// Every record that names the requester, whatever the verdict would then
    /// say about it.
    Any,
}

/// The ONE walk behind [`covered_signing_keys`], [`signing_records_naming`]
/// and [`signing_key_coverage`].
///
/// Sharing it is the construction that makes P4-15's open gate and P4-18's
/// sign pre-check consistent by definition: the two answers differ only in
/// which records the eligibility filter keeps, never in which records exist,
/// which seat they bind, or which requester they name.
fn signing_records_for(
    requester: Requester<'_>,
    ctx: &VerifyCtx<'_>,
    eligibility: Eligibility,
) -> Result<SigningRecordsNaming, DenyReason> {
    // Only the operation's class/requester participate in candidate selection.
    // Empty key/context cannot authorize a signature through this read.
    let op = ClassOperation::SshSigning {
        key_fp: "",
        requester,
        kind: SignKind::Sshsig { namespace: "" },
    };
    let local = seat_gates(&op, ctx)?;
    let Candidates {
        current: matched,
        expired,
    } = candidates(&op, ctx, local)?;
    let mut found = SigningRecordsNaming {
        named_by_expired: expired.iter().any(|(_, binding)| {
            matches!(binding, Binding::SshSigningV1(binding)
                if signing_requester_covered(binding, requester, local))
        }),
        ..SigningRecordsNaming::default()
    };
    let mut keys = std::collections::BTreeSet::new();
    for (record, binding) in matched {
        let Binding::SshSigningV1(binding) = binding else {
            continue;
        };
        let keep = match eligibility {
            Eligibility::StandingOnly => {
                standing_eligibility(&record, GrantClass::SshSigning).is_ok()
            }
            Eligibility::Allowance => {
                standing_eligibility(&record, GrantClass::SshSigning)
                    == Err(DenyReason::PromptUnavailable)
            }
            Eligibility::Any => true,
        };
        if keep && signing_requester_covered(&binding, requester, local) {
            // Set independently of the key union: today a decodable binding
            // always names at least one key (`check_set(.., required = true)`),
            // but that is a validation rule in another module with nothing
            // tying the two together.
            found.named = true;
            keys.extend(binding.key_fingerprints);
        }
    }
    found.keys = keys.into_iter().collect();
    Ok(found)
}

/// The ssh-agent sign-verdict front door. A thin alias so the enforcement point
/// reads as what it is, while sharing one implementation with every other class.
pub async fn sign_verdict(
    key_fp: &str,
    requester: Requester<'_>,
    kind: SignKind<'_>,
    ctx: &VerifyCtx<'_>,
    ledger: &dyn GrantLedger,
) -> Verdict {
    verify(
        &ClassOperation::SshSigning {
            key_fp,
            requester,
            kind,
        },
        ctx,
        ledger,
    )
    .await
}

// Two survivors from the M5 mutation sweep sit on functions private to this
// module (`max_by`, `peer_is_member`) whose behavioral difference is, through
// every real call site in `verify`/`covered`, masked by an invariant those
// call sites already establish (see each test's doc comment). An integration
// test in `tests/integration/` cannot reach a private fn at all, so this is
// the one legal destination for pinning them directly.
#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_mesh_cert::{CertPayload, MeshRoot, VerifierPolicy};

    const NOW: u64 = 1_800_000_000;
    const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";

    fn snapshot_with(root: &MeshRoot, members: &[&str]) -> AuthorizedSet {
        let certs: Vec<_> = members
            .iter()
            .enumerate()
            .map(|(i, dev)| {
                let mut id = [0u8; 32];
                id[0] = (i + 1) as u8;
                root.mint(CertPayload {
                    format_version: 0,
                    endpoint_id: id.to_vec(),
                    device_uuid: (*dev).to_owned(),
                    role: String::new(),
                    allowed_routes: vec![],
                    chain_depth: 1,
                    not_after_unix: NOW + 86_400,
                    capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                        .public_bytes()
                        .to_vec(),
                    transport_key_kind: 0,
                    not_before_unix: NOW - 86_400,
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
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .expect("snapshot")
    }

    #[test]
    fn max_by_keeps_self_on_a_tie_and_only_replaces_on_strictly_greater_specificity() {
        // PeerNotMember and SubjectSeatNotMember share specificity 1 (see
        // `specificity`'s own comment) — the one pair of distinct reasons
        // max_by's real call sites inside `verify` never present, since that
        // accumulation only ever compares strictly increasing tiers. A `>=`
        // here would silently prefer the LATER-checked reason on every tie,
        // which no reachable call site can ever observe — so a direct
        // in-module test is the only place this boundary can be pinned.
        assert_eq!(
            DenyReason::PeerNotMember.max_by(DenyReason::SubjectSeatNotMember),
            DenyReason::PeerNotMember,
            "equal specificity must keep self, not replace it"
        );
        assert_eq!(
            DenyReason::SubjectSeatNotMember.max_by(DenyReason::PeerNotMember),
            DenyReason::SubjectSeatNotMember
        );
    }

    /// future/0120: a dialer the installed snapshot still binds stops being a
    /// member once its cert lapses, at the verifier's clock, inclusive of the
    /// instant (`snapshot_with`'s certs lapse at `NOW + 86_400`).
    #[test]
    fn peer_is_member_ends_a_dialer_at_its_cert_expiry() {
        const DIALER: &str = "00000000-0000-4000-8000-00000000d1a1";
        let root = MeshRoot::generate();
        let snap = snapshot_with(&root, &[SEAT, DIALER]);
        let op = ClassOperation::SshAdmission {
            dialer: DIALER,
            target_service: "ssh",
        };
        for (now, want) in [(NOW, true), (NOW + 86_400, true), (NOW + 86_401, false)] {
            let ctx = VerifyCtx {
                snapshot: &snap,
                set: None,
                subject_user: "unused",
                local_device_uuid: SEAT,
                local_endpoint_id: [1u8; 32],
                now_unix: now,
                max_set_staleness_secs: crate::DEFAULT_MAX_SET_STALENESS_SECS,
            };
            assert_eq!(peer_is_member(&op, &ctx, SEAT), want, "at {now}");
        }
    }

    /// future/0120: the seat's OWN membership is judged at the verifier's
    /// clock too. Seat and dialer lapse together (`snapshot_with`'s certs
    /// lapse at `NOW + 86_400`), and the seat's proof runs first, so past the
    /// instant the gates deny `subject_seat_not_member`, not the peer reason.
    #[test]
    fn the_seats_own_lapse_denies_subject_seat_not_member_at_the_clock() {
        const DIALER: &str = "00000000-0000-4000-8000-00000000d1a1";
        let root = MeshRoot::generate();
        let snap = snapshot_with(&root, &[SEAT, DIALER]);
        let op = ClassOperation::SshAdmission {
            dialer: DIALER,
            target_service: "ssh",
        };
        for (now, want) in [
            (NOW, Ok(SEAT)),
            (NOW + 86_400, Ok(SEAT)),
            (NOW + 86_401, Err(DenyReason::SubjectSeatNotMember)),
        ] {
            let ctx = VerifyCtx {
                snapshot: &snap,
                set: None,
                subject_user: "unused",
                local_device_uuid: SEAT,
                local_endpoint_id: snap.endpoint_of(SEAT).unwrap(),
                now_unix: now,
                max_set_staleness_secs: crate::DEFAULT_MAX_SET_STALENESS_SECS,
            };
            assert_eq!(set_and_seat_gates(&op, &ctx), want, "at {now}");
        }
    }

    #[test]
    fn peer_is_member_treats_a_self_naming_peer_as_no_peer_to_check() {
        // Both of peer_is_member's real callers (`verify`, `covered`) only
        // ever invoke it after `local_device_uuid(ctx)` has already confirmed
        // `local_device_uuid` IS a current snapshot member — so through the
        // public API, the guard's `Some(*uuid)` branch and its `_ => None`
        // fallback are observationally identical whenever uuid ==
        // local_device_uuid (the membership lookup succeeds either way).
        // Calling the private function directly, with a snapshot where
        // local_device_uuid is NOT a member, breaks that coincidence and
        // isolates the guard itself.
        let root = MeshRoot::generate();
        let snap = snapshot_with(&root, &[]); // SEAT is a member of nothing
        let ctx = VerifyCtx {
            snapshot: &snap,
            set: None,
            subject_user: "unused",
            local_device_uuid: SEAT,
            local_endpoint_id: [0u8; 32],
            now_unix: NOW,
            max_set_staleness_secs: crate::DEFAULT_MAX_SET_STALENESS_SECS,
        };
        let op = ClassOperation::SshSigning {
            key_fp: "unused",
            requester: Requester::Peer(SEAT),
            kind: SignKind::Sshsig { namespace: "git" },
        };
        assert!(
            peer_is_member(&op, &ctx, SEAT),
            "a peer naming the local seat's own uuid needs no membership \
             check at all — it must not be looked up in the snapshot"
        );
    }
}
