// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The shared verify path: candidate gates, deny-reason precedence, spend
//! ordering, `covered()`'s deliberate exclusions, and the mint gate.

use proxenos_grants::ledger::MemoryLedger;
use proxenos_grants::{
    ALL_GRANT_CLASSES, ClassOperation, DenyReason, GrantClass, MintCompareError, Requester,
    SignKind, Verdict, VerifyCtx, class_max_validity_secs, covered, mint_compare, verify,
};
use proxenos_mesh_cert::{AuthorizedSet, CertPayload, MeshRoot, VerifierPolicy};

use crate::fixtures::*;

fn ctx<'a>(
    snapshot: &'a proxenos_mesh_cert::AuthorizedSet,
    set: Option<&'a proxenos_mesh_cert::VerifiedGrantSet>,
    now: u64,
) -> VerifyCtx<'a> {
    VerifyCtx {
        snapshot,
        set,
        subject_user: USER,
        local_device_uuid: SEAT,
        // The normal fixture names SEAT first, but omission tests deliberately
        // have no mapping for its real endpoint. Use a never-minted sentinel in
        // that case so the verifier, rather than the test helper, observes the
        // missing subject seat.
        local_endpoint_id: snapshot.endpoint_of(SEAT).unwrap_or([u8::MAX; 32]),
        now_unix: now,
        max_set_staleness_secs: proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
    }
}

/// Build a snapshot binding one `EndpointId` under every member in
/// `members`, and attempt to install it. Since format v3 (ADR 0030 decision
/// 8) this REFUSES — the returned `Result` is the point.
fn install_snapshot_with_shared_endpoint(
    root: &MeshRoot,
    members: &[&str],
    endpoint_id: [u8; 32],
) -> Result<AuthorizedSet, proxenos_mesh_cert::CertError> {
    let certs: Vec<_> = members
        .iter()
        .map(|device_uuid| {
            root.mint(CertPayload {
                format_version: 0,
                endpoint_id: endpoint_id.to_vec(),
                device_uuid: (*device_uuid).to_owned(),
                role: String::new(),
                allowed_routes: vec![],
                chain_depth: 1,
                not_after_unix: NOW + 86_400,
                capability_pubkey: vec![],
                transport_key_kind: 0,
                not_before_unix: NOW - 86_400,
                key_provenance: 0,
                issuer_key_sec1: vec![],
                user_id: String::new(),
            })
            .expect("mint shared-endpoint cert")
        })
        .collect();
    AuthorizedSet::from_snapshot(
        &root.sign_snapshot(1, &certs, &[]).expect("sign snapshot"),
        &root.root_public_sec1(),
        NOW,
        VerifierPolicy::AllowDevSoftware,
    )
}

fn admission_op<'a>(dialer: &'a str) -> ClassOperation<'a> {
    ClassOperation::SshAdmission {
        dialer,
        target_service: "ssh",
    }
}

#[tokio::test]
async fn a_covering_grant_allows_and_names_itself() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::SshAdmission,
            &admission_binding(&[PEER]),
        )],
    );
    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Allow {
            grant_id: "g-1".into()
        }
    );
}

#[tokio::test]
async fn no_installed_set_denies_everything() {
    // Fail-closed: "never received a grant set" must not be indistinguishable
    // from "was granted everything".
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&snap, None, NOW), &ledger).await,
        Verdict::Deny(DenyReason::NoGrantSet)
    );
}

#[tokio::test]
async fn a_stale_set_denies_before_any_grant_is_considered() {
    // G6: `seq` orders sets but cannot date them, so a seat behind a frozen
    // courier cannot tell "newest" from "a revocation never reached me".
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::SshAdmission,
            &admission_binding(&[PEER]),
        )],
    );
    let ledger = MemoryLedger::new();
    let stale = NOW + proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS + 1;
    let mut c = ctx(&snap, Some(&set), stale);
    c.now_unix = stale;
    assert_eq!(
        verify(&admission_op(PEER), &c, &ledger).await,
        Verdict::Deny(DenyReason::GrantSetStale)
    );
}

/// The staleness predicate as a pure function, exhaustively at its boundaries —
/// so the read surface that renders it and the verdict that enforces it are
/// pinned to the same three rules rather than to two implementations that
/// happen to agree today (gortyn/1.1).
#[test]
fn set_freshness_pins_the_boundary_the_skew_and_their_interaction() {
    const CEILING: u64 = 1_000;
    const ISSUED: u64 = 1_800_000_000;
    let at = |now: u64| proxenos_grants::set_freshness(ISSUED, now, CEILING);

    // Rule 1: equal to the ceiling is FRESH; one second past it is stale.
    assert_eq!(at(ISSUED).age_secs, 0);
    assert!(!at(ISSUED).stale, "a set composed now is fresh");
    assert!(!at(ISSUED + CEILING).stale, "AT the ceiling is still fresh");
    assert_eq!(at(ISSUED + CEILING).age_secs, CEILING);
    assert!(at(ISSUED + CEILING + 1).stale, "one second past it is not");

    // Rule 2: forward-dating inside the skew allowance is tolerated (clock
    // drift between the phone and the seat is ordinary), past it is not.
    let skew = proxenos_grants::GRANT_SET_FORWARD_SKEW_SECS;
    assert_eq!(
        at(ISSUED - skew),
        proxenos_grants::SetFreshness {
            age_secs: 0,
            stale: false
        },
        "a set dated {skew}s ahead is within the skew allowance, and is \
         indistinguishable from one composed this second — age saturates to 0 \
         and `stale` reports the ALLOWANCE, never the fact of forward-dating"
    );
    assert!(
        at(ISSUED - skew - 1).stale,
        "a set dated further ahead than the allowance is refused outright: \
         otherwise a composer bug that multiplies by 1000 switches the \
         staleness gate off permanently"
    );

    // Rule 3: the pair a forward-dated set produces. `age_secs` saturates to 0,
    // so age ALONE reads as maximally fresh — which is exactly why the verdict
    // must come from `stale` and not from a client's own subtraction.
    let ahead = at(ISSUED - skew - 1);
    assert_eq!(ahead.age_secs, 0);
    assert!(ahead.stale);
}

#[tokio::test]
async fn a_non_member_dialer_is_refused_by_name() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]); // PEER is not a member
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::SshAdmission,
            &admission_binding(&[PEER]),
        )],
    );
    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Deny(DenyReason::PeerNotMember)
    );
}

#[tokio::test]
async fn a_removed_subject_seat_cannot_dispatch_inference_or_remain_covered() {
    let root = MeshRoot::generate();
    // The peer remains current, but this enforcing seat's endpoint does not.
    let snap = snapshot_with(&root, &[PEER]);
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::InferenceEgress,
            &egress_binding("anthropic", &["claude-x"], &["large"]),
        )],
    );
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);
    let op = ClassOperation::InferenceEgress {
        provider: "anthropic",
        endpoint_host: "api.anthropic.com",
        model: "claude-x",
        request_class: Some("large"),
    };

    assert_eq!(
        verify(&op, &c, &ledger).await,
        Verdict::Deny(DenyReason::SubjectSeatNotMember)
    );
    assert!(
        !covered(&op, &c),
        "covered must apply subject-seat membership even for a local-only operation"
    );
}

#[tokio::test]
async fn a_removed_subject_seat_cannot_self_request_a_signature() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[PEER]);
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::SshSigning,
            &signing_binding_userauth(&["git"], &[HOST_FP]),
        )],
    );
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);
    let op = ClassOperation::SshSigning {
        key_fp: KEY_FP,
        requester: Requester::SelfSeat,
        kind: SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: Some(HOST_FP),
        },
    };

    assert_eq!(
        verify(&op, &c, &ledger).await,
        Verdict::Deny(DenyReason::SubjectSeatNotMember)
    );
    assert!(!covered(&op, &c));
}

#[tokio::test]
async fn the_local_endpoint_cannot_borrow_another_current_seats_grant_scope() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, OTHER]);
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::InferenceEgress,
            &egress_binding("anthropic", &["claude-x"], &["large"]),
        )],
    );
    let ledger = MemoryLedger::new();
    let mut c = ctx(&snap, Some(&set), NOW);
    // Simulate this process actually holding OTHER's transport identity. The
    // old string API let a caller still claim SEAT here and borrow its grants.
    c.local_endpoint_id = snap.endpoint_of(OTHER).expect("OTHER is current");
    let op = ClassOperation::InferenceEgress {
        provider: "anthropic",
        endpoint_host: "api.anthropic.com",
        model: "claude-x",
        request_class: Some("large"),
    };

    assert_eq!(
        verify(&op, &c, &ledger).await,
        Verdict::Deny(DenyReason::SubjectSeatNotMember),
        "SEAT's name is not current for OTHER's actual endpoint"
    );
    assert!(!covered(&op, &c));
}

#[tokio::test]
async fn a_shared_endpoint_id_refuses_at_install_so_grant_scope_cannot_see_one() {
    // Pre-v3 this test proved the explicit local UUID kept grant scope
    // deterministic even when two members shared one EndpointId. Since v3
    // (ADR 0030 decision 8) the property moved upstream: the snapshot
    // REFUSES at install, so the ambiguous membership grants would have had
    // to disambiguate can never exist — the forward device_uuid → EndpointId
    // lookup design (never the reverse) remains why this crate is safe even
    // against a hypothetical future relaxation.
    let root = MeshRoot::generate();
    let shared_endpoint = [0x5a; 32];
    assert_eq!(
        install_snapshot_with_shared_endpoint(&root, &[SEAT, OTHER], shared_endpoint).err(),
        Some(proxenos_mesh_cert::CertError::DuplicateEndpointBinding),
        "a shared-endpoint snapshot must refuse whole at install"
    );
}

#[tokio::test]
async fn membership_denial_precedence_is_stale_then_subject_then_peer() {
    let root = MeshRoot::generate();
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::SshAdmission,
            &admission_binding(&[PEER]),
        )],
    );
    let ledger = MemoryLedger::new();
    let nobody = snapshot_with(&root, &[]);

    let stale_now = NOW + proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS + 1;
    assert_eq!(
        verify(
            &admission_op(PEER),
            &ctx(&nobody, Some(&set), stale_now),
            &ledger
        )
        .await,
        Verdict::Deny(DenyReason::GrantSetStale),
        "whole-set freshness remains the outermost gate"
    );
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&nobody, Some(&set), NOW), &ledger).await,
        Verdict::Deny(DenyReason::SubjectSeatNotMember),
        "the local seat is diagnosed before an operation-named peer"
    );

    let only_local = snapshot_with(&root, &[SEAT]);
    assert_eq!(
        verify(
            &admission_op(PEER),
            &ctx(&only_local, Some(&set), NOW),
            &ledger
        )
        .await,
        Verdict::Deny(DenyReason::PeerNotMember)
    );
}

#[tokio::test]
async fn a_grant_for_another_seat_or_subject_never_matches() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);

    let mut other_seat = record_payload(
        "g-seat",
        GrantClass::SshAdmission,
        &admission_binding(&[PEER]),
    );
    other_seat.seat_device_uuid = OTHER.into();
    let mut other_user = record_payload(
        "g-user",
        GrantClass::SshAdmission,
        &admission_binding(&[PEER]),
    );
    other_user.subject_user = "00000000-0000-0000-0000-000000000002".into();

    let set = signed_set(&root, vec![other_seat, other_user]);
    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Deny(DenyReason::NoMatchingGrant)
    );
}

#[tokio::test]
async fn an_expired_grant_denies_with_its_own_reason() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::SshAdmission,
            &admission_binding(&[PEER]),
        )],
    );
    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(
            &admission_op(PEER),
            &ctx(&snap, Some(&set), NOW + 7200),
            &ledger
        )
        .await,
        Verdict::Deny(DenyReason::GrantExpired)
    );
}

#[tokio::test]
async fn a_human_in_loop_grant_denies_prompt_unavailable() {
    // The mark has no live factor channel to satisfy it at launch, so it
    // denies BY NAME rather than silently behaving like an ordinary grant.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let mut marked = record_payload("g-1", GrantClass::SshAdmission, &admission_binding(&[PEER]));
    marked.human_in_loop = true;
    let set = signed_set(&root, vec![marked]);
    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Deny(DenyReason::PromptUnavailable)
    );
}

#[tokio::test]
async fn a_window_over_the_class_ceiling_is_refused() {
    // Legal to MINT (the format ceiling is 365 days) but not honoured: the
    // policy ceiling is deliberately tighter than the format one.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let mut wide = record_payload("g-1", GrantClass::SshAdmission, &admission_binding(&[PEER]));
    wide.expires_at_unix = wide.not_before_unix
        + proxenos_grants::class_max_validity_secs(GrantClass::SshAdmission)
        + 1;
    let set = signed_set(&root, vec![wide]);
    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Deny(DenyReason::ClassWindowExceeded)
    );
}

#[tokio::test]
async fn a_counted_grant_spends_exactly_its_budget() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let mut counted = record_payload("g-1", GrantClass::SshAdmission, &admission_binding(&[PEER]));
    counted.use_count = Some(2);
    let set = signed_set(&root, vec![counted]);
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);

    for _ in 0..2 {
        assert!(matches!(
            verify(&admission_op(PEER), &c, &ledger).await,
            Verdict::Allow { .. }
        ));
    }
    assert_eq!(
        verify(&admission_op(PEER), &c, &ledger).await,
        Verdict::Deny(DenyReason::BudgetExhausted)
    );
    assert_eq!(ledger.spent_count("g-1"), 2);
}

#[tokio::test]
async fn an_uncounted_grant_never_burns_a_counted_sibling() {
    // Candidate ordering is specified precisely so this cannot depend on
    // iteration order: a free authorization must not silently consume a budget.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let mut counted = record_payload(
        "g-counted",
        GrantClass::SshAdmission,
        &admission_binding(&[PEER]),
    );
    counted.use_count = Some(1);
    let uncounted = record_payload(
        "g-standing",
        GrantClass::SshAdmission,
        &admission_binding(&[PEER]),
    );
    let set = signed_set(&root, vec![counted, uncounted]);
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);

    for _ in 0..3 {
        assert_eq!(
            verify(&admission_op(PEER), &c, &ledger).await,
            Verdict::Allow {
                grant_id: "g-standing".into()
            }
        );
    }
    assert_eq!(
        ledger.spent_count("g-counted"),
        0,
        "the counted budget must be untouched"
    );
}

#[tokio::test]
async fn covered_skips_the_ledger_so_a_spent_budget_never_tears_down_a_live_stream() {
    // The ratified semantic: budgets gate NEW operations. A count-of-1
    // admission grant would otherwise kill the very stream it just admitted.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let mut counted = record_payload("g-1", GrantClass::SshAdmission, &admission_binding(&[PEER]));
    counted.use_count = Some(1);
    let set = signed_set(&root, vec![counted]);
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);

    assert!(matches!(
        verify(&admission_op(PEER), &c, &ledger).await,
        Verdict::Allow { .. }
    ));
    assert_eq!(
        verify(&admission_op(PEER), &c, &ledger).await,
        Verdict::Deny(DenyReason::BudgetExhausted),
        "a NEW operation is refused"
    );
    assert!(
        covered(&admission_op(PEER), &c),
        "but the live stream stays up"
    );
}

#[tokio::test]
async fn covered_follows_revocation_by_omission_and_ttl() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::SshAdmission,
            &admission_binding(&[PEER]),
        )],
    );
    assert!(covered(&admission_op(PEER), &ctx(&snap, Some(&set), NOW)));
    // TTL expiry.
    assert!(!covered(
        &admission_op(PEER),
        &ctx(&snap, Some(&set), NOW + 7200)
    ));
    // Revocation by omission: the next set simply does not carry it.
    let empty = signed_set(&root, vec![]);
    assert!(!covered(
        &admission_op(PEER),
        &ctx(&snap, Some(&empty), NOW)
    ));
    // Peer membership is part of coverage too. Consumers may still perform a
    // transport-level sweep, but covered() is safe when used without one.
    let peer_removed = snapshot_with(&root, &[SEAT]);
    assert!(!covered(
        &admission_op(PEER),
        &ctx(&peer_removed, Some(&set), NOW)
    ));
}

#[tokio::test]
async fn an_unproved_destination_needs_the_unbound_bit_not_any_destination() {
    // The survey's finding, enforced: a modern client against a server that
    // does not negotiate the hostbound method sends session-bind to the agent
    // and classic publickey on the wire, so the enforcement point may have no
    // proof at all. "Any host" must not silently cover "a host I cannot name".
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let mut any_dest = signing_binding_userauth(&[], &[HOST_FP]);
    if let proxenos_grants::Binding::SshSigningV1(ref mut b) = any_dest {
        b.any_destination = true;
        b.dest_hostkey_fingerprints = vec![];
    }
    let set = signed_set(
        &root,
        vec![record_payload("g-1", GrantClass::SshSigning, &any_dest)],
    );
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);

    let proved = ClassOperation::SshSigning {
        key_fp: KEY_FP,
        requester: Requester::SelfSeat,
        kind: SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: Some(HOST_FP),
        },
    };
    let unproved = ClassOperation::SshSigning {
        key_fp: KEY_FP,
        requester: Requester::SelfSeat,
        kind: SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: None,
        },
    };
    assert!(matches!(
        verify(&proved, &c, &ledger).await,
        Verdict::Allow { .. }
    ));
    assert_eq!(
        verify(&unproved, &c, &ledger).await,
        Verdict::Deny(DenyReason::NoMatchingGrant)
    );
}

#[tokio::test]
async fn an_unclassified_model_cannot_satisfy_a_class_constrained_grant() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::InferenceEgress,
            &egress_binding("anthropic", &["claude-x"], &["large"]),
        )],
    );
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);

    let classified = ClassOperation::InferenceEgress {
        provider: "anthropic",
        endpoint_host: "api.anthropic.com",
        model: "claude-x",
        request_class: Some("large"),
    };
    let unclassified = ClassOperation::InferenceEgress {
        provider: "anthropic",
        endpoint_host: "api.anthropic.com",
        model: "claude-x",
        request_class: None,
    };
    assert!(matches!(
        verify(&classified, &c, &ledger).await,
        Verdict::Allow { .. }
    ));
    assert_eq!(
        verify(&unclassified, &c, &ledger).await,
        Verdict::Deny(DenyReason::NoMatchingGrant),
        "unknown class must fail closed"
    );
}

#[test]
fn the_staleness_constants_are_pinned() {
    // The literal-value pin its siblings already carry
    // (`ENVELOPE_FORWARD_SKEW_SECS` = 120 and `VOUCHER_FORWARD_SKEW_SECS` = 300
    // in mesh-cert's freeze table). Behavioural coverage exists —
    // `a_future_dated_set_is_refused_rather_than_read_as_eternally_fresh` uses
    // its own literal — but nothing pinned the value, so a widened skew would
    // silently enlarge the window in which a forward-dated set reads as fresh.
    assert_eq!(proxenos_grants::GRANT_SET_FORWARD_SKEW_SECS, 300);
    assert_eq!(
        proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
        90 * 24 * 3600
    );
}

#[test]
fn deny_reason_strings_are_the_frozen_vocabulary() {
    for reason in [
        DenyReason::NoGrantSet,
        DenyReason::GrantSetStale,
        DenyReason::NoMatchingGrant,
        DenyReason::GrantExpired,
        DenyReason::PeerNotMember,
        DenyReason::SubjectSeatNotMember,
        DenyReason::NoCapabilityKey,
        DenyReason::ClassWindowExceeded,
        DenyReason::BudgetExhausted,
        DenyReason::LedgerUnavailable,
        DenyReason::PromptUnavailable,
        DenyReason::GrantSetScopeMismatch,
        DenyReason::SubjectUserUnknown,
        DenyReason::TargetServiceUnverified,
        DenyReason::ApprovalTimeout,
        DenyReason::ApprovalDeclined,
        DenyReason::ApprovalFailed,
        DenyReason::ApprovalWithdrawn,
    ] {
        // Exhaustive by construction: a new variant fails to compile until it
        // is pinned here — the previous pair-list shape let one ship unpinned.
        let expected = match reason {
            DenyReason::NoGrantSet => "no_grant_set",
            DenyReason::GrantSetStale => "grant_set_stale",
            DenyReason::NoMatchingGrant => "no_matching_grant",
            DenyReason::GrantExpired => "grant_expired",
            DenyReason::PeerNotMember => "peer_not_member",
            DenyReason::SubjectSeatNotMember => "subject_seat_not_member",
            DenyReason::NoCapabilityKey => "no_capability_key",
            DenyReason::ClassWindowExceeded => "class_window_exceeded",
            DenyReason::BudgetExhausted => "budget_exhausted",
            DenyReason::LedgerUnavailable => "ledger_unavailable",
            DenyReason::PromptUnavailable => "prompt_unavailable",
            DenyReason::GrantSetScopeMismatch => "grant_set_scope_mismatch",
            DenyReason::SubjectUserUnknown => "subject_user_unknown",
            DenyReason::TargetServiceUnverified => "target_service_unverified",
            // gortyn/phase-6: the four approval outcomes (local-only).
            DenyReason::ApprovalTimeout => "approval_timeout",
            DenyReason::ApprovalDeclined => "approval_declined",
            DenyReason::ApprovalFailed => "approval_failed",
            DenyReason::ApprovalWithdrawn => "approval_withdrawn",
        };
        assert_eq!(reason.as_str(), expected);
    }
}

#[test]
fn mint_compare_refuses_every_widening_axis() {
    let admission_profile = profile(GrantClass::SshAdmission);
    let parent = record_payload("p", GrantClass::SshAdmission, &admission_binding(&[PEER]));

    // A legal narrowing first, so the refusals below mean something.
    let mut narrower = parent.clone();
    narrower.expires_at_unix = parent.expires_at_unix - 60;
    narrower.use_count = Some(3);
    mint_compare(admission_profile, &narrower, admission_profile, &parent)
        .expect("a narrowing must pass");

    let mut wider_binding = parent.clone();
    wider_binding.binding =
        proxenos_grants::encode_binding(&admission_binding(&[PEER, OTHER])).expect("legal");
    assert_eq!(
        mint_compare(
            admission_profile,
            &wider_binding,
            admission_profile,
            &parent
        ),
        Err(MintCompareError::BindingWiden)
    );

    // The cross-seat move the binding order alone cannot see.
    let mut other_seat = parent.clone();
    other_seat.seat_device_uuid = OTHER.into();
    assert_eq!(
        mint_compare(admission_profile, &other_seat, admission_profile, &parent),
        Err(MintCompareError::IdentityMismatch)
    );

    let mut other_subject = parent.clone();
    other_subject.subject_user = "00000000-0000-0000-0000-000000000002".into();
    assert_eq!(
        mint_compare(
            admission_profile,
            &other_subject,
            admission_profile,
            &parent
        ),
        Err(MintCompareError::IdentityMismatch)
    );

    let mut longer = parent.clone();
    longer.expires_at_unix = parent.expires_at_unix + 1;
    assert_eq!(
        mint_compare(admission_profile, &longer, admission_profile, &parent),
        Err(MintCompareError::WindowWiden)
    );

    let mut counted_parent = parent.clone();
    counted_parent.use_count = Some(2);
    let mut unbounded_child = parent.clone();
    unbounded_child.use_count = None;
    assert_eq!(
        mint_compare(
            admission_profile,
            &unbounded_child,
            admission_profile,
            &counted_parent,
        ),
        Err(MintCompareError::BudgetWiden)
    );
    let mut bigger = parent.clone();
    bigger.use_count = Some(3);
    assert_eq!(
        mint_compare(
            admission_profile,
            &bigger,
            admission_profile,
            &counted_parent
        ),
        Err(MintCompareError::BudgetWiden)
    );

    let mut earlier = parent.clone();
    earlier.not_before_unix = parent.not_before_unix - 1;
    assert_eq!(
        mint_compare(admission_profile, &earlier, admission_profile, &parent),
        Err(MintCompareError::WindowWiden),
        "starting earlier widens the window too"
    );

    let mut cross_class = parent.clone();
    cross_class.class = GrantClass::SshSigning.discriminant();
    assert_eq!(
        mint_compare(admission_profile, &cross_class, admission_profile, &parent),
        Err(MintCompareError::ProfileMismatch),
        "a profile/payload mismatch is a caller error, not attenuation"
    );
    let signing_profile = profile(GrantClass::SshSigning);
    cross_class.format_version = signing_profile.format_version();
    assert_eq!(
        mint_compare(signing_profile, &cross_class, admission_profile, &parent),
        Err(MintCompareError::IncomparableProfiles),
        "well-described records from different profiles have no shared order"
    );

    let mut marked_parent = parent.clone();
    marked_parent.human_in_loop = true;
    assert_eq!(
        mint_compare(
            admission_profile,
            &parent,
            admission_profile,
            &marked_parent
        ),
        Err(MintCompareError::PromptWiden),
        "dropping a review requirement is a widening"
    );
}

#[tokio::test]
async fn an_endpoint_pinned_scope_denies_a_different_endpoint() {
    // The coverage half of the endpoint dimension. The review found that
    // deleting BOTH this clause and its order-side twin left the whole suite
    // green, which meant a grant scoped to one aggregator authorized every
    // aggregator the seat could reach.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::InferenceEgress,
            &egress_binding_scoped("openai_compatible", Some("api.groq.com"), &["gpt-oss"], &[]),
        )],
    );
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);

    let op = |host| ClassOperation::InferenceEgress {
        provider: "openai_compatible",
        endpoint_host: host,
        model: "gpt-oss",
        request_class: Some("large"),
    };
    assert!(matches!(
        verify(&op("api.groq.com"), &c, &ledger).await,
        Verdict::Allow { .. }
    ));
    assert_eq!(
        verify(&op("api.together.xyz"), &c, &ledger).await,
        Verdict::Deny(DenyReason::NoMatchingGrant),
        "a scope pinned to one aggregator must not authorize another"
    );
}

#[tokio::test]
async fn a_peer_requester_must_be_a_current_member() {
    // The review found NOTHING anywhere constructed Requester::Peer, leaving
    // both the peer-membership gate and the self-borrow guard unobserved:
    // deleting the SshSigning arm of peer_is_member survived the whole suite.
    let root = MeshRoot::generate();
    let mut binding = signing_binding_userauth(&["git"], &[HOST_FP]);
    if let proxenos_grants::Binding::SshSigningV1(ref mut b) = binding {
        b.allow_self_requester = false;
        b.requester_device_uuids = vec![PEER.into()];
    }
    let set = signed_set(
        &root,
        vec![record_payload("g-1", GrantClass::SshSigning, &binding)],
    );
    let ledger = MemoryLedger::new();
    let op = ClassOperation::SshSigning {
        key_fp: KEY_FP,
        requester: Requester::Peer(PEER),
        kind: SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: Some(HOST_FP),
        },
    };

    // Member: allowed.
    let member = snapshot_with(&root, &[SEAT, PEER]);
    assert!(matches!(
        verify(&op, &ctx(&member, Some(&set), NOW), &ledger).await,
        Verdict::Allow { .. }
    ));

    // Revoked from membership — the grant still names it, but the snapshot no
    // longer does, and membership is the outer gate.
    let revoked = snapshot_with(&root, &[SEAT]);
    assert_eq!(
        verify(&op, &ctx(&revoked, Some(&set), NOW), &ledger).await,
        Verdict::Deny(DenyReason::PeerNotMember)
    );
}

#[tokio::test]
async fn a_peer_naming_this_seat_does_not_borrow_the_peer_lists_authority() {
    // The self-borrow guard: a peer arriving over the wire and naming the
    // enforcing seat's own device_uuid must be judged by allow_self_requester,
    // never by membership in requester_device_uuids.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let mut binding = signing_binding_userauth(&["git"], &[HOST_FP]);
    if let proxenos_grants::Binding::SshSigningV1(ref mut b) = binding {
        b.allow_self_requester = false;
        b.requester_device_uuids = sorted(&[SEAT, PEER]);
    }
    let set = signed_set(
        &root,
        vec![record_payload("g-1", GrantClass::SshSigning, &binding)],
    );
    let ledger = MemoryLedger::new();
    let op = ClassOperation::SshSigning {
        key_fp: KEY_FP,
        requester: Requester::Peer(SEAT),
        kind: SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: Some(HOST_FP),
        },
    };
    assert_eq!(
        verify(&op, &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Deny(DenyReason::NoMatchingGrant),
        "self-scope is allow_self_requester's to grant, not the peer list's"
    );
}

#[tokio::test]
async fn a_peer_outside_the_grants_requester_set_is_refused() {
    // The membership test above proves the OUTER gate; this proves the grant's
    // own requester scope. The fix review found that replacing the non-self
    // branch of the Requester::Peer arm with `true` — so any current fleet
    // member could drive this seat's agent to sign, regardless of what the
    // human approved — survived the whole suite.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER, OTHER]);
    let mut binding = signing_binding_userauth(&["git"], &[HOST_FP]);
    if let proxenos_grants::Binding::SshSigningV1(ref mut b) = binding {
        b.allow_self_requester = false;
        b.requester_device_uuids = vec![PEER.into()];
    }
    let set = signed_set(
        &root,
        vec![record_payload("g-1", GrantClass::SshSigning, &binding)],
    );
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);
    let op = |who| ClassOperation::SshSigning {
        key_fp: KEY_FP,
        requester: Requester::Peer(who),
        kind: SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: Some(HOST_FP),
        },
    };

    assert!(matches!(
        verify(&op(PEER), &c, &ledger).await,
        Verdict::Allow { .. }
    ));
    assert_eq!(
        verify(&op(OTHER), &c, &ledger).await,
        Verdict::Deny(DenyReason::NoMatchingGrant),
        "a member the grant never named must not be authorized by membership alone"
    );
}

/// A ledger that always faults — the storage-fault arm had no double at all.
struct FaultyLedger;
#[async_trait::async_trait]
impl proxenos_grants::GrantLedger for FaultyLedger {
    async fn try_spend(
        &self,
        _grant_id: &str,
        _limit: u32,
        _now_unix: u64,
        _expires_at_unix: u64,
    ) -> Result<bool, proxenos_grants::LedgerError> {
        Err(proxenos_grants::LedgerError::Backend("disk on fire".into()))
    }
}

#[tokio::test]
async fn a_ledger_fault_is_not_reported_as_an_exhausted_budget() {
    // "You are out of budget" and "I could not read the budget" call for
    // different operator responses; collapsing them reports a database fault as
    // a policy outcome, and it outranked every other reason while doing so.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let mut counted = record_payload("g-1", GrantClass::SshAdmission, &admission_binding(&[PEER]));
    counted.use_count = Some(5);
    let set = signed_set(&root, vec![counted]);
    assert_eq!(
        verify(
            &admission_op(PEER),
            &ctx(&snap, Some(&set), NOW),
            &FaultyLedger
        )
        .await,
        Verdict::Deny(DenyReason::LedgerUnavailable)
    );
}

#[tokio::test]
async fn a_future_dated_set_is_refused_rather_than_read_as_eternally_fresh() {
    // saturating_sub made a forward-dated set look zero seconds old, which
    // switched the staleness gate off permanently — reachable from an ordinary
    // composer bug (JS milliseconds through the JSON ceremony rail).
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let records = vec![record_payload(
        "g-1",
        GrantClass::SshAdmission,
        &admission_binding(&[PEER]),
    )];
    let set = signed_set_at(&root, records, NOW + 86_400);
    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Deny(DenyReason::GrantSetStale)
    );
}

#[tokio::test]
async fn grant_expired_means_a_grant_that_would_have_covered_this() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER, OTHER]);

    // An expired grant that DOES cover the operation, alongside a live grant
    // that does not. The old logic suppressed expiry whenever any candidate was
    // live, so this reported "no matching grant" and hid the real cause.
    let mut expired = record_payload(
        "g-old",
        GrantClass::SshAdmission,
        &admission_binding(&[PEER]),
    );
    expired.not_before_unix = NOW - 7200;
    expired.expires_at_unix = NOW - 3600;
    let live_elsewhere = record_payload(
        "g-other",
        GrantClass::SshAdmission,
        &admission_binding(&[OTHER]),
    );
    let set = signed_set(&root, vec![expired, live_elsewhere]);
    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Deny(DenyReason::GrantExpired)
    );

    // An expired grant that never covered this operation must NOT claim expiry —
    // the old logic flagged any out-of-window record of the same class.
    let mut expired_elsewhere = record_payload(
        "g-x",
        GrantClass::SshAdmission,
        &admission_binding(&[OTHER]),
    );
    expired_elsewhere.not_before_unix = NOW - 7200;
    expired_elsewhere.expires_at_unix = NOW - 3600;
    let set2 = signed_set(&root, vec![expired_elsewhere]);
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&snap, Some(&set2), NOW), &ledger).await,
        Verdict::Deny(DenyReason::NoMatchingGrant)
    );
}

/// **gortyn/4.6 review F-52.** A SCHEDULED record — covering, but whose window
/// has not begun — is not an expired one. `valid_at` fails on both sides of
/// the window, and reading "before" as "after" told an operator to renew a
/// grant that had not started yet.
#[tokio::test]
async fn a_scheduled_grant_is_no_matching_grant_never_grant_expired() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let mut scheduled = record_payload(
        "g-soon",
        GrantClass::SshAdmission,
        &admission_binding(&[PEER]),
    );
    scheduled.not_before_unix = NOW + 3600;
    scheduled.expires_at_unix = NOW + 7200;
    let set = signed_set(&root, vec![scheduled]);
    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Deny(DenyReason::NoMatchingGrant),
        "a grant that has not started yet is no grant, not an expired one"
    );
    // The same record, once its window has passed, IS expired — so the row
    // above cannot pass by expiry having stopped being reported at all.
    assert_eq!(
        verify(
            &admission_op(PEER),
            &ctx(&snap, Some(&set), NOW + 7200),
            &ledger
        )
        .await,
        Verdict::Deny(DenyReason::GrantExpired)
    );
    // And inside its window it allows: the boundary is the window's, not an
    // artefact of the fixture.
    assert!(matches!(
        verify(
            &admission_op(PEER),
            &ctx(&snap, Some(&set), NOW + 3600),
            &ledger
        )
        .await,
        Verdict::Allow { .. }
    ));
}

#[tokio::test]
async fn covered_also_answers_no_for_prompt_marked_and_over_ceiling_grants() {
    // covered() has four conjuncts; the existing test observed only two.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);

    let mut marked = record_payload("g-1", GrantClass::SshAdmission, &admission_binding(&[PEER]));
    marked.human_in_loop = true;
    let marked_set = signed_set(&root, vec![marked]);
    assert!(!covered(
        &admission_op(PEER),
        &ctx(&snap, Some(&marked_set), NOW)
    ));

    let mut wide = record_payload("g-2", GrantClass::SshAdmission, &admission_binding(&[PEER]));
    wide.expires_at_unix = wide.not_before_unix
        + proxenos_grants::class_max_validity_secs(GrantClass::SshAdmission)
        + 1;
    let wide_set = signed_set(&root, vec![wide]);
    assert!(!covered(
        &admission_op(PEER),
        &ctx(&snap, Some(&wide_set), NOW)
    ));
}

/// Mint one SEAT-scoped admission record and sign it into a set whose OUTER
/// scope is `scope`, verified the way an installer would (passing the scope's
/// own name) — the shape the verify-time re-check exists to catch.
fn set_scoped_to(root: &MeshRoot, scope: &str) -> proxenos_mesh_cert::VerifiedGrantSet {
    let minted = vec![
        root.mint_grant_record(
            profile(GrantClass::SshAdmission),
            record_payload("g-1", GrantClass::SshAdmission, &admission_binding(&[PEER])),
        )
        .expect("mint"),
    ];
    let set = root
        .sign_grant_set(
            proxenos_mesh_cert::GRANT_SET_PROFILE_V1,
            1,
            NOW,
            Some(scope),
            None,
            minted,
        )
        .expect("sign set");
    let verified = proxenos_mesh_cert::verify_grant_set(&set, &root.root_public_sec1(), scope)
        .expect("verifies under the name it was scoped to");
    assert_eq!(verified.scope_device_uuid(), Some(scope));
    verified
}

#[tokio::test]
async fn a_set_scoped_to_another_name_never_authorizes_here() {
    // verify_grant_set compares the scope against a string its CALLER supplies,
    // and nothing couples that string to the identity this verifier proves from
    // the snapshot. So a set scoped to a look-alike name can be verified by an
    // installer that passes the look-alike, and would previously authorize —
    // because only the inner records were re-examined here.
    //
    // The other seat is a CURRENT MEMBER of the snapshot: a set addressed to a
    // legitimately enrolled sibling is the realistic misdelivery, and an
    // absent-name fixture would only prove rejection of a name that could
    // never have resolved anyway.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER, OTHER]);
    let verified = set_scoped_to(&root, OTHER);

    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(
            &admission_op(PEER),
            &ctx(&snap, Some(&verified), NOW),
            &ledger
        )
        .await,
        Verdict::Deny(DenyReason::GrantSetScopeMismatch),
        "a set complete for another seat must not authorize on this one — and \
         must say so by the set's own name, not the local seat's"
    );
    assert!(!covered(
        &admission_op(PEER),
        &ctx(&snap, Some(&verified), NOW)
    ));
}

#[tokio::test]
async fn a_set_scoped_exactly_to_this_seat_authorizes() {
    // The positive half of the scope guard: without it, a guard that rejected
    // EVERY Some(scope) would survive the suite — per-seat scoping is a legal
    // shape and must keep working.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let verified = set_scoped_to(&root, SEAT);

    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(
            &admission_op(PEER),
            &ctx(&snap, Some(&verified), NOW),
            &ledger
        )
        .await,
        Verdict::Allow {
            grant_id: "g-1".into()
        },
        "a set scoped exactly to the local seat must authorize"
    );
    assert!(covered(
        &admission_op(PEER),
        &ctx(&snap, Some(&verified), NOW)
    ));
}

#[tokio::test]
async fn a_wrong_seat_set_reports_its_own_fault_before_peer_membership() {
    // Wrong-scope set AND removed peer at once: the scope mismatch is a
    // property of the installed set itself, so it must win. Before the guard
    // was hoisted above the peer check this misreported PeerNotMember —
    // pointing the operator at the peer's enrollment when the actual fault is
    // the set installed on this seat.
    let root = MeshRoot::generate();
    // PEER is NOT in this snapshot; the set is scoped to OTHER (which is).
    let snap = snapshot_with(&root, &[SEAT, OTHER]);
    let verified = set_scoped_to(&root, OTHER);

    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(
            &admission_op(PEER),
            &ctx(&snap, Some(&verified), NOW),
            &ledger
        )
        .await,
        Verdict::Deny(DenyReason::GrantSetScopeMismatch),
        "the set's own fault must be reported, not the peer's"
    );
}

#[tokio::test]
async fn an_sshsig_signature_matches_by_kind_and_namespace() {
    // No existing test ever drives `SignKind::Sshsig` through `verify` at
    // all, so `binding_covers`'s SSHSIG arm — kind membership AND namespace
    // membership — was entirely unexercised. Singleton kinds/namespaces lists
    // isolate the two equality checks from the `&&` that joins them.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::SshSigning,
            &signing_binding_sshsig(&["git"]),
        )],
    );
    let ledger = MemoryLedger::new();
    let op = ClassOperation::SshSigning {
        key_fp: KEY_FP,
        requester: Requester::SelfSeat,
        kind: SignKind::Sshsig { namespace: "git" },
    };
    assert!(matches!(
        verify(&op, &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Allow { .. }
    ));
}

#[tokio::test]
async fn an_sshsig_signature_in_the_wrong_namespace_never_matches_on_kind_alone() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(
        &root,
        vec![record_payload(
            "g-1",
            GrantClass::SshSigning,
            &signing_binding_sshsig(&["git"]),
        )],
    );
    let ledger = MemoryLedger::new();
    let op = ClassOperation::SshSigning {
        key_fp: KEY_FP,
        requester: Requester::SelfSeat,
        kind: SignKind::Sshsig {
            namespace: "deploy",
        },
    };
    assert_eq!(
        verify(&op, &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Deny(DenyReason::NoMatchingGrant),
        "a matching kind alone must not authorize a different namespace"
    );
}

#[tokio::test]
async fn a_window_exactly_at_the_class_ceiling_is_allowed() {
    // `a_window_over_the_class_ceiling_is_refused` only exercises
    // ceiling+1; the boundary itself — legal per `class_max_validity_secs`'s
    // own doc ("equal to the ceiling is FRESH" is `set_freshness`'s rule, and
    // `verify`'s window check uses the same `>` convention) — had no case.
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let mut at_ceiling =
        record_payload("g-1", GrantClass::SshAdmission, &admission_binding(&[PEER]));
    at_ceiling.expires_at_unix =
        at_ceiling.not_before_unix + class_max_validity_secs(GrantClass::SshAdmission);
    let set = signed_set(&root, vec![at_ceiling]);
    let ledger = MemoryLedger::new();
    assert_eq!(
        verify(&admission_op(PEER), &ctx(&snap, Some(&set), NOW), &ledger).await,
        Verdict::Allow {
            grant_id: "g-1".into()
        },
        "a window exactly at the class ceiling must be honoured, not refused"
    );
}

#[test]
fn grant_class_as_str_is_pinned_and_from_discriminant_round_trips_every_class() {
    for (class, expected) in [
        (GrantClass::SshAdmission, "ssh-admission"),
        (GrantClass::SshSigning, "ssh-signing"),
        (GrantClass::InferenceEgress, "inference-egress"),
        (GrantClass::PrivilegedCommand, "privileged-command"),
    ] {
        assert_eq!(class.as_str(), expected);
        assert_eq!(
            GrantClass::from_discriminant(class.discriminant()),
            Ok(class),
            "{expected} must round-trip through its wire discriminant"
        );
    }
    assert_eq!(
        ALL_GRANT_CLASSES.len(),
        4,
        "every class exercised above must be listed here too"
    );
}

#[test]
fn class_max_validity_secs_values_are_pinned() {
    const DAY: u64 = 24 * 3600;
    assert_eq!(class_max_validity_secs(GrantClass::SshAdmission), 180 * DAY);
    assert_eq!(class_max_validity_secs(GrantClass::SshSigning), 90 * DAY);
    assert_eq!(
        class_max_validity_secs(GrantClass::InferenceEgress),
        90 * DAY
    );
    assert_eq!(class_max_validity_secs(GrantClass::PrivilegedCommand), 0);
}

#[test]
fn mint_compare_catches_a_parent_class_or_format_version_mismatch_too() {
    // The existing profile-mismatch coverage only ever corrupts the CHILD
    // side (`child.class != child_profile.class()`). The parent side of the
    // same OR-chain — `parent.class != parent_profile.class()` and
    // `parent.format_version != parent_profile.format_version()` — had no
    // coverage of its own, so isolate each clause with everything else legal.
    let admission_profile = profile(GrantClass::SshAdmission);
    let child = record_payload("c", GrantClass::SshAdmission, &admission_binding(&[PEER]));

    let mut wrong_parent_class = child.clone();
    wrong_parent_class.grant_id = "p".into();
    wrong_parent_class.class = GrantClass::SshSigning.discriminant();
    assert_eq!(
        mint_compare(
            admission_profile,
            &child,
            admission_profile,
            &wrong_parent_class
        ),
        Err(MintCompareError::ProfileMismatch),
        "a parent whose class disagrees with parent_profile must refuse, \
         independent of the child side"
    );

    // Every registered profile today is format_version 1 (`GRANT_FORMAT_VERSION_V1`),
    // so no two real profiles can differ here yet — an out-of-band value is
    // the only way to isolate this clause from the class clause above.
    let mut wrong_parent_format = child.clone();
    wrong_parent_format.grant_id = "p".into();
    wrong_parent_format.format_version = admission_profile.format_version() + 1;
    assert_eq!(
        mint_compare(
            admission_profile,
            &child,
            admission_profile,
            &wrong_parent_format
        ),
        Err(MintCompareError::ProfileMismatch),
        "a parent whose format_version disagrees with parent_profile must \
         refuse, independent of the child side"
    );
}

#[test]
fn mint_compare_admits_an_equal_use_count_as_a_legal_narrowing() {
    // `c > p` refuses a WIDER budget; `c == p` (the same budget) is a legal —
    // if trivial — narrowing. No existing case pairs two COUNTED records with
    // the same use_count, so the guard's `if c > p` versus "always" and the
    // operator's `>` versus `>=` are both unobserved.
    let admission_profile = profile(GrantClass::SshAdmission);
    let mut parent = record_payload("p", GrantClass::SshAdmission, &admission_binding(&[PEER]));
    parent.use_count = Some(2);
    let mut child = parent.clone();
    child.grant_id = "c".into();
    assert!(
        mint_compare(admission_profile, &child, admission_profile, &parent).is_ok(),
        "an equal use_count must not be treated as a widening"
    );
}

/// G5's end-to-end leg (gortyn/1.1 Chunk D): the deliberately widened child
/// is not a hand-built payload but a ROOT-SIGNED record that the set
/// verifier ACCEPTS — a widened mint is well-formed bytes, not malformed
/// ones, which is exactly why the mint comparison and not the wire scan is
/// the control — and `mint_compare`, fed the payloads decoded back OUT of
/// those signed bytes, still refuses it. Every unsigned axis case lives in
/// `mint_compare_refuses_every_widening_axis`; this leg pins that nothing
/// about the mint/sign/verify round trip launders a widening. (Honesty note
/// for the close text: `mint_compare` has no production caller yet — its
/// intended seat is the ceremony-v5 composer, Chunk E.)
#[test]
fn g5_a_root_signed_widened_child_is_refused_at_the_mint_comparison() {
    use prost::Message as _;
    use proxenos_mesh_cert::GrantRecordPayload;

    let root = MeshRoot::generate();
    let admission_profile = profile(GrantClass::SshAdmission);
    let parent = record_payload(
        "g5-parent",
        GrantClass::SshAdmission,
        &admission_binding(&[PEER]),
    );
    let mut child = record_payload(
        "g5-child",
        GrantClass::SshAdmission,
        &admission_binding(&[PEER, OTHER]),
    );
    child.use_count = parent.use_count;

    // The root signs BOTH, and the record verifier accepts both — the
    // widened child exists as real, verifiable signed bytes.
    let verified = signed_set(&root, vec![parent.clone(), child.clone()]);
    assert_eq!(
        verified.records().len(),
        2,
        "a widened mint is well-formed; only the comparison can refuse it"
    );

    // Compare from the SIGNED bytes, not the builder's copies: decode each
    // minted record's payload back out and hand those to the comparison.
    let decode = |id: &str, payload: &GrantRecordPayload| {
        let minted = root
            .mint_grant_record(admission_profile, payload.clone())
            .expect("mint");
        let decoded = GrantRecordPayload::decode(minted.payload.as_slice()).expect("decode");
        assert_eq!(decoded.grant_id, id);
        decoded
    };
    let parent_signed = decode("g5-parent", &parent);
    let child_signed = decode("g5-child", &child);

    mint_compare(
        admission_profile,
        &parent_signed,
        admission_profile,
        &parent_signed,
    )
    .expect("a record is at most as permissive as itself");
    assert_eq!(
        mint_compare(
            admission_profile,
            &child_signed,
            admission_profile,
            &parent_signed
        ),
        Err(MintCompareError::BindingWiden),
        "the signed round trip must not launder a widened dialer set"
    );
}

#[test]
fn signing_key_union_obeys_scope_window_membership_and_requester_without_spending() {
    use proxenos_grants::covered_signing_keys;
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let mut peer_binding = signing_binding_sshsig(&["git"]);
    let proxenos_grants::Binding::SshSigningV1(b) = &mut peer_binding else {
        unreachable!()
    };
    b.allow_self_requester = false;
    b.requester_device_uuids = vec![PEER.into()];
    b.key_fingerprints = vec![HOST_FP.into()];
    let good = record_payload(
        "good",
        GrantClass::SshSigning,
        &signing_binding_userauth(&["git"], &[HOST_FP]),
    );
    let peer = record_payload("peer", GrantClass::SshSigning, &peer_binding);
    let set = signed_set(&root, vec![good.clone(), peer]);
    let context = ctx(&snap, Some(&set), NOW);
    assert_eq!(
        covered_signing_keys(Requester::SelfSeat, &context),
        [KEY_FP]
    );
    assert_eq!(
        covered_signing_keys(Requester::Peer(SEAT), &context),
        [KEY_FP],
        "a peer naming this seat uses the self axis"
    );
    assert_eq!(
        covered_signing_keys(Requester::Peer(PEER), &context),
        [HOST_FP]
    );
    assert!(covered_signing_keys(Requester::Peer(OTHER), &context).is_empty());
    let mut other_subject = context;
    other_subject.subject_user = OTHER;
    assert!(covered_signing_keys(Requester::SelfSeat, &other_subject).is_empty());
    assert!(covered_signing_keys(Requester::SelfSeat, &ctx(&snap, None, NOW)).is_empty());
    for change in 0..4 {
        let mut record = good.clone();
        match change {
            0 => record.expires_at_unix = NOW,
            1 => record.not_before_unix = NOW + 1,
            2 => record.human_in_loop = true,
            3 => record.seat_device_uuid = PEER.into(),
            _ => unreachable!(),
        }
        let set = signed_set(&root, vec![record]);
        assert!(
            covered_signing_keys(Requester::SelfSeat, &ctx(&snap, Some(&set), NOW)).is_empty(),
            "case {change}"
        );
    }
    let mut counted = good;
    counted.use_count = Some(1);
    let set = signed_set(&root, vec![counted]);
    let context = ctx(&snap, Some(&set), NOW);
    assert_eq!(
        covered_signing_keys(Requester::SelfSeat, &context),
        [KEY_FP]
    );
    assert_eq!(
        covered_signing_keys(Requester::SelfSeat, &context),
        [KEY_FP]
    );
}

/// **gortyn/4.2 P4-15 + P4-18.** The key-holding seat's open gate and its sign
/// coverage pre-check are ONE read, and it differs from
/// [`covered_signing_keys`] in exactly one way: no standing eligibility.
///
/// Both halves matter and they pull in opposite directions. A key covered ONLY
/// by a prompt-marked record must be NAMED — otherwise the open refuses
/// `no_matching_grant`, the core's coverage pre-check refuses
/// `key_not_covered`, and the verdict never gets to answer the
/// `prompt_unavailable` this phase's decision 12 exists to deliver. The same
/// key must NOT be in the standing union — otherwise it is offered in the
/// identities answer and a stock client asks to sign with a key no human is
/// present to approve.
#[test]
fn the_naming_read_includes_prompt_marked_and_over_window_records_the_standing_union_excludes() {
    use proxenos_grants::{covered_signing_keys, signing_records_naming};
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);

    let mut binding = signing_binding_userauth(&["git"], &[HOST_FP]);
    let proxenos_grants::Binding::SshSigningV1(b) = &mut binding else {
        unreachable!()
    };
    b.allow_self_requester = false;
    b.requester_device_uuids = vec![PEER.into()];

    // (1) A plain record: named AND standing-covered.
    let plain = record_payload("plain", GrantClass::SshSigning, &binding);
    let set = signed_set(&root, vec![plain.clone()]);
    let context = ctx(&snap, Some(&set), NOW);
    let found = signing_records_naming(Requester::Peer(PEER), &context).expect("named");
    assert!(found.named);
    assert_eq!(found.keys, [KEY_FP]);
    assert_eq!(
        covered_signing_keys(Requester::Peer(PEER), &context),
        [KEY_FP]
    );

    // (2) Prompt-marked: still NAMED, no longer standing-covered.
    let mut prompt = plain.clone();
    prompt.human_in_loop = true;
    let set = signed_set(&root, vec![prompt]);
    let context = ctx(&snap, Some(&set), NOW);
    let found = signing_records_naming(Requester::Peer(PEER), &context).expect("named");
    assert!(
        found.named,
        "a prompt-marked record still NAMES its requester — the open must not \
         refuse no_matching_grant and hide the prompt demand"
    );
    assert_eq!(
        found.keys,
        [KEY_FP],
        "and its key must reach the sign pre-check, or the verdict never \
         answers prompt_unavailable"
    );
    assert!(
        covered_signing_keys(Requester::Peer(PEER), &context).is_empty(),
        "the STANDING union excludes it, so the identities answer withholds it"
    );

    // (3) Over its class window: the same asymmetry, for the same reason —
    // the verdict's own `class_window_exceeded` is the informative answer.
    let mut over = plain.clone();
    over.expires_at_unix =
        over.not_before_unix + class_max_validity_secs(GrantClass::SshSigning) + 2;
    let set = signed_set(&root, vec![over]);
    let context = ctx(&snap, Some(&set), NOW);
    let found = signing_records_naming(Requester::Peer(PEER), &context).expect("named");
    assert!(
        found.named,
        "an over-window record still names its requester"
    );
    assert!(covered_signing_keys(Requester::Peer(PEER), &context).is_empty());

    // (4) A MEMBER no record names: not named, and the gate's whole job. The
    // snapshot must bind it, or `peer_is_member` answers first and the test
    // would be pinning membership instead of naming.
    let wider = snapshot_with(&root, &[SEAT, PEER, OTHER]);
    let set = signed_set(&root, vec![plain.clone()]);
    let context = ctx(&wider, Some(&set), NOW);
    let found = signing_records_naming(Requester::Peer(OTHER), &context).expect("a member");
    assert!(!found.named, "no record names OTHER");
    assert!(found.keys.is_empty());
    // And the requester the record DOES name is still named under the same
    // wider snapshot, so case (4) cannot pass by the read having broken.
    let found = signing_records_naming(Requester::Peer(PEER), &context).expect("a member");
    assert!(found.named);
}

/// **gortyn/phase-6 P6-22.** The local door's listing reads the STANDING and
/// the ALLOWANCE keys apart, from one context: a key only a standing record
/// covers, a key only an allowance covers, and a MIXED key (standing for
/// `sshsig`, an allowance for `userauth`) — which the union of named keys
/// cannot tell from either. A counted standing record stays standing (the
/// read spends nothing and reads no budget); an over-window allowance is in
/// neither set but still named; an expired one and a peer-only one are in
/// neither and not named. `standing` is the pre-phase-6 read exactly.
/// Splices: an over-window allowance classed as one, or the mixed key missing
/// from either set, turn this red.
#[test]
fn the_door_listing_reads_standing_and_allowance_keys_apart() {
    use proxenos_grants::{covered_signing_keys, signing_key_coverage, signing_records_naming};
    const A: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const B: &str = "SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBA";
    const C: &str = "SHA256:CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCA";
    const D: &str = "SHA256:DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDA";
    const E: &str = "SHA256:EEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEA";
    const F: &str = "SHA256:FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFA";
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let keyed = |id: &str, keys: &[&str], binding: proxenos_grants::Binding, human: bool| {
        let proxenos_grants::Binding::SshSigningV1(mut b) = binding else {
            unreachable!()
        };
        b.key_fingerprints = sorted(keys);
        let mut p = record_payload(
            id,
            GrantClass::SshSigning,
            &proxenos_grants::Binding::SshSigningV1(b),
        );
        p.human_in_loop = human;
        p
    };
    let sshsig = || signing_binding_sshsig(&["git"]);
    let userauth = || signing_binding_userauth(&["git"], &[HOST_FP]);
    let mut counted = keyed("counted", &[A], sshsig(), false);
    counted.use_count = Some(1);
    let mut over = keyed("over", &[D], userauth(), true);
    over.expires_at_unix =
        over.not_before_unix + class_max_validity_secs(GrantClass::SshSigning) + 1;
    let mut expired = keyed("expired", &[E], userauth(), true);
    expired.not_before_unix = NOW - 7200;
    expired.expires_at_unix = NOW - 60;
    let peer_only = {
        let proxenos_grants::Binding::SshSigningV1(mut b) = userauth() else {
            unreachable!()
        };
        b.allow_self_requester = false;
        b.requester_device_uuids = vec![PEER.into()];
        keyed(
            "peer",
            &[F],
            proxenos_grants::Binding::SshSigningV1(b),
            true,
        )
    };
    let set = signed_set(
        &root,
        vec![
            counted,
            keyed("allowance-b", &[B], userauth(), true),
            keyed("standing-c", &[C], sshsig(), false),
            keyed("allowance-c", &[C], userauth(), true),
            over,
            expired,
            peer_only,
        ],
    );
    let context = ctx(&snap, Some(&set), NOW);
    let coverage = signing_key_coverage(Requester::SelfSeat, &context);
    assert_eq!(
        coverage.standing,
        [A, C],
        "standing only, and the mixed key"
    );
    assert_eq!(
        coverage.allowance,
        [B, C],
        "allowance only, and the mixed key"
    );
    assert_eq!(
        coverage.standing,
        covered_signing_keys(Requester::SelfSeat, &context),
        "the standing read is the pre-phase-6 read"
    );
    assert_eq!(
        signing_records_naming(Requester::SelfSeat, &context)
            .unwrap()
            .keys,
        [A, B, C, D],
        "the over-window allowance is named, in neither set"
    );
    assert_eq!(
        signing_key_coverage(Requester::SelfSeat, &ctx(&snap, None, NOW)),
        proxenos_grants::SigningKeyCoverage::default(),
        "no set, no coverage"
    );
}

/// The `Err` arm carries the SEAT's own faults under their own reasons, so an
/// open-time refusal names what is actually wrong instead of blaming the
/// requester with `no_matching_grant`.
#[test]
fn the_naming_read_reports_the_seats_own_faults_under_their_own_reasons() {
    use proxenos_grants::signing_records_naming;
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let binding = signing_binding_userauth(&["git"], &[HOST_FP]);
    let record = record_payload("r", GrantClass::SshSigning, &binding);
    let set = signed_set(&root, vec![record]);

    // No set installed at all.
    assert_eq!(
        signing_records_naming(Requester::Peer(PEER), &ctx(&snap, None, NOW)),
        Err(DenyReason::NoGrantSet)
    );

    // A peer the snapshot does not bind. Distinct from "no record names you":
    // the requester is not a member, which is a membership answer.
    let without_peer = snapshot_with(&root, &[SEAT]);
    assert_eq!(
        signing_records_naming(Requester::Peer(PEER), &ctx(&without_peer, Some(&set), NOW)),
        Err(DenyReason::PeerNotMember)
    );

    // The seat's own name unproved by the snapshot.
    let mut wrong_seat = ctx(&snap, Some(&set), NOW);
    wrong_seat.local_device_uuid = OTHER;
    assert_eq!(
        signing_records_naming(Requester::Peer(PEER), &wrong_seat),
        Err(DenyReason::SubjectSeatNotMember)
    );
}

/// **gortyn/4.6 review F-37 (+ F-52).** The naming read reports a requester
/// named ONLY by LAPSED records, so the key-holding seat can refuse it
/// `grant_expired` — the reason its own local door gives for the same lapse —
/// instead of `no_matching_grant`. A scheduled record never sets it, and a
/// live record naming the requester makes the flag moot (`named` wins).
#[test]
fn the_naming_read_reports_a_requester_named_only_by_lapsed_records() {
    use proxenos_grants::signing_records_naming;
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER, OTHER]);

    let mut binding = signing_binding_userauth(&["git"], &[HOST_FP]);
    let proxenos_grants::Binding::SshSigningV1(b) = &mut binding else {
        unreachable!()
    };
    b.allow_self_requester = false;
    b.requester_device_uuids = vec![PEER.into()];

    let mut lapsed = record_payload("lapsed", GrantClass::SshSigning, &binding);
    lapsed.not_before_unix = NOW - 7200;
    lapsed.expires_at_unix = NOW - 3600;
    let set = signed_set(&root, vec![lapsed.clone()]);
    let context = ctx(&snap, Some(&set), NOW);
    let found = signing_records_naming(Requester::Peer(PEER), &context).expect("a member");
    assert!(!found.named, "a lapsed record names no one TODAY");
    assert!(found.keys.is_empty(), "and reaches no key");
    assert!(
        found.named_by_expired,
        "but it did name PEER, and that is what the refusal must say"
    );
    // A requester the lapsed record never named is not "expired": it never
    // had a grant.
    let found = signing_records_naming(Requester::Peer(OTHER), &context).expect("a member");
    assert!(!found.named && !found.named_by_expired);

    // Exactly at `expires_at` the window has ended (the bound is exclusive).
    let mut edge = lapsed.clone();
    edge.not_before_unix = NOW - 60;
    edge.expires_at_unix = NOW;
    let set = signed_set(&root, vec![edge]);
    let found = signing_records_naming(Requester::Peer(PEER), &ctx(&snap, Some(&set), NOW))
        .expect("a member");
    assert!(!found.named && found.named_by_expired);

    // A SCHEDULED record (F-52): not yet valid is not expired.
    let mut scheduled = lapsed.clone();
    scheduled.not_before_unix = NOW + 3600;
    scheduled.expires_at_unix = NOW + 7200;
    let set = signed_set(&root, vec![scheduled]);
    let found = signing_records_naming(Requester::Peer(PEER), &ctx(&snap, Some(&set), NOW))
        .expect("a member");
    assert!(
        !found.named && !found.named_by_expired,
        "a grant that has not started must never read as an expired one"
    );

    // A live record beside the lapsed one: named, whatever the flag says.
    let live = record_payload("live", GrantClass::SshSigning, &binding);
    let set = signed_set(&root, vec![lapsed, live]);
    let found = signing_records_naming(Requester::Peer(PEER), &ctx(&snap, Some(&set), NOW))
        .expect("a member");
    assert!(found.named);
    assert_eq!(found.keys, [KEY_FP]);
}
