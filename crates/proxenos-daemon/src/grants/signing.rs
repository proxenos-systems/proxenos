// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The shared local and mesh SSH signing enforcement point. The protocol
//! broker supplies parsed, verified context; this module owns grant evaluation.

// The only production caller is the per-sandbox agent door (`crate::agent`),
// which is `cfg(unix)`: the Windows daemon has no agent listener until the
// HCS transport lands (PRD decision 8), so there this module is reached only
// by `ssh.rs`'s tests. Silencing dead-code on that target keeps the ssh.rs
// intra-doc links to this module resolving on every platform's doc build.
#![cfg_attr(
    not(unix),
    allow(dead_code, reason = "no agent door on Windows until the HCS transport")
)]

use proxenos_audit::{AuditLog, AuditLogExt as _};
use proxenos_grants::{ClassOperation, DenyReason, GrantClass, Requester, SignKind, Verdict};
use proxenos_kernel::{EnforcePosture, GrantPlane};
use proxenos_proto::audit as audit_proto;
use std::sync::Arc;

const SIGNING_POINT: &str = "ssh_signing";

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
            kind: match &self.kind {
                OwnedSignKind::Userauth {
                    user,
                    dest_hostkey_fp,
                } => SignKind::Userauth {
                    user,
                    dest_hostkey_fp: dest_hostkey_fp.as_deref(),
                },
                OwnedSignKind::Sshsig { namespace } => SignKind::Sshsig { namespace },
            },
        }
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
/// [`GrantPlane::verify`], not `verify_against`: a SIGN_REQUEST arrives on an
/// agent socket rather than on a mesh stream, so there is no per-stream
/// snapshot to answer against and the live membership handle is the only set
/// there is.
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
pub(crate) async fn signing_verdict(
    plane: &Arc<GrantPlane>,
    audit: &Arc<dyn AuditLog>,
    key_fp: &str,
    requester: Requester<'_>,
    kind: SignKind<'_>,
    now: u64,
) -> SigningDecision {
    if !plane.posture().evaluates() {
        return SigningDecision {
            verdict: SigningVerdict::Sign,
            grant_id: None,
            advisory_denial: None,
        };
    }
    let advisory = plane.posture() == EnforcePosture::Audit;
    // Attribution is per-point: a peer's resolved uuid, or empty for the seat
    // asking on its own behalf. The caller resolved it from the authenticated
    // connection, exactly as `admit` does — never from anything the requester
    // asserts.
    let peer_device_uuid = match requester {
        Requester::SelfSeat => String::new(),
        Requester::Peer(uuid) => uuid.to_owned(),
    };
    let op = OwnedSignOp {
        key_fp: key_fp.to_owned(),
        requester: match requester {
            Requester::SelfSeat => OwnedRequester::SelfSeat,
            Requester::Peer(uuid) => OwnedRequester::Peer(uuid.to_owned()),
        },
        kind: match kind {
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

    let spawned = plane.clone();
    let spawned_audit = audit.clone();
    // Keep the ledger spend AND its audit in the detached task. Cancellation
    // of the socket handler must not lose the record of a consumed use.
    let spawned_peer = peer_device_uuid.clone();
    match tokio::spawn(async move {
        let verdict = spawned.verify(&op.as_op(), now).await;
        record_signing(&spawned, &spawned_audit, verdict, advisory, spawned_peer).await
    })
    .await
    {
        Ok(decision) => decision,
        Err(e) => {
            tracing::error!(target: "grants", error = %e, "the ssh signing verdict task did not complete; refusing");
            record_signing(
                plane,
                audit,
                Verdict::Deny(DenyReason::LedgerUnavailable),
                advisory,
                peer_device_uuid,
            )
            .await
        }
    }
}

/// Audit the signing verdict and translate it for the caller.
///
/// `append_or_log` follows the admission door: the
/// verdict is computed and any counted use already spent, so refusing on an
/// audit-write failure would refuse a signature the seat authorized AND still
/// have burned the budget.
async fn record_signing(
    plane: &Arc<GrantPlane>,
    audit: &Arc<dyn AuditLog>,
    verdict: Verdict,
    advisory: bool,
    peer_device_uuid: String,
) -> SigningDecision {
    match verdict {
        Verdict::Allow { grant_id } => {
            let counted = plane.installed().is_some_and(|set| {
                set.records()
                    .iter()
                    .any(|r| r.grant_id() == grant_id && r.use_count().is_some())
            });
            audit
                .append_or_log(proxenos_audit::build_event(
                    audit_proto::GrantAllowedPayload {
                        grant_id: grant_id.clone(),
                        class: proxenos_grants::GrantClass::SshSigning.as_str().to_owned(),
                        enforcement_point: SIGNING_POINT.to_owned(),
                        counted,
                        advisory,
                        peer_device_uuid,
                    },
                    None,
                    None,
                    None,
                    None,
                ))
                .await;
            SigningDecision {
                verdict: SigningVerdict::Sign,
                grant_id: Some(grant_id),
                advisory_denial: None,
            }
        }
        Verdict::Deny(reason) => {
            // See `grants::egress::record`. The third consumer of the shared
            // window: three enforcement points, one suppression rule, so a
            // stale set cannot be quiet on two of them and deafening on the
            // third.
            if reason != DenyReason::GrantSetStale
                || plane.should_audit_stale_denial(GrantClass::SshSigning, now_unix())
            {
                audit
                    .append_or_log(proxenos_audit::build_event(
                        audit_proto::GrantDeniedPayload {
                            reason: reason.as_str().to_owned(),
                            class: GrantClass::SshSigning.as_str().to_owned(),
                            enforcement_point: SIGNING_POINT.to_owned(),
                            advisory,
                            peer_device_uuid,
                            // This seam carries no `EndpointId`: a signing
                            // request reaches it as already-resolved fields, so
                            // there is no presented endpoint to record beside
                            // the name.
                            presenting_endpoint_id: String::new(),
                            // No refusal budget on this path: suppression accounting is the
                            // agent tenant's alone, and ABSENT says "not reported" rather
                            // than "none".
                            suppressed: None,
                        },
                        None,
                        None,
                        None,
                        None,
                    ))
                    .await;
            }
            SigningDecision {
                verdict: if advisory {
                    SigningVerdict::Sign
                } else {
                    SigningVerdict::Refuse { reason }
                },
                grant_id: None,
                advisory_denial: advisory.then_some(reason),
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
