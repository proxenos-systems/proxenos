// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The local door's approval entry (gortyn/phase-6, P6-15), as tables: the
//! classification, the spend-last call and the post-answer check.
//!
//! The properties, each a row below:
//! - **"Off" is structural.** With no enrolled factor the entry answers
//!   exactly what `verify` answers — an allowance-only request is
//!   `prompt_unavailable` — and spends exactly what `verify` spends.
//! - **Standing first, and the classification never spends an allowance.**
//!   Standing uncounted, then standing counted (spent as `verify` spends; an
//!   exhausted or erring one falls through), then `NeedsApproval` — unspent.
//! - **The spend-last call** takes a standing record first, then spends the
//!   allowances in `verify`'s order (unlimited first, then counted by id),
//!   reporting the spend's own result.
//! - **The post-answer check** is the verifier's full non-spending check of
//!   THIS operation against the SPENT id, with the exact reason for each
//!   failure — and it never selects another record.

use proxenos_grants::approval::{EnrolledFactor, FactorKind, FactorPolicy, FactorRegistration};
use proxenos_grants::ledger::MemoryLedger;
use proxenos_grants::{
    ApprovalSpend, ClassOperation, DenyReason, GrantClass, GrantLedger, LedgerError, Requester,
    SelfSeatDenial, SelfSeatSign, SelfSeatVerdict, SignKind, Verdict, VerifyCtx, self_seat_recheck,
    self_seat_spend, self_seat_verify, verify,
};
use proxenos_mesh_cert::{
    AuthorizedSet, GRANT_SET_PROFILE_V1, GrantRecordPayload, MeshRoot, VerifiedGrantSet,
    verify_grant_set,
};

use crate::approval_table::{public_key, signing_key};
use crate::fixtures::*;

const ALLOW: &str = "a-allowance";

fn ctx<'a>(
    snapshot: &'a AuthorizedSet,
    set: Option<&'a VerifiedGrantSet>,
    now: u64,
) -> VerifyCtx<'a> {
    VerifyCtx {
        snapshot,
        set,
        subject_user: USER,
        local_device_uuid: SEAT,
        // A never-minted sentinel when the snapshot omits the seat, so the
        // VERIFIER observes the missing subject seat (the verify_table idiom).
        local_endpoint_id: snapshot.endpoint_of(SEAT).unwrap_or([u8::MAX; 32]),
        now_unix: now,
        max_set_staleness_secs: proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
    }
}

/// The seat's own detached git signature — the operation every row asks about.
fn sshsig() -> SelfSeatSign<'static> {
    SelfSeatSign {
        key_fp: KEY_FP,
        kind: SignKind::Sshsig { namespace: "git" },
    }
}

/// The same request, as `verify` is asked it.
fn sshsig_op() -> ClassOperation<'static> {
    ClassOperation::SshSigning {
        key_fp: KEY_FP,
        requester: Requester::SelfSeat,
        kind: SignKind::Sshsig { namespace: "git" },
    }
}

fn factor() -> Vec<EnrolledFactor> {
    vec![EnrolledFactor {
        kind: FactorKind::MacosSecureEnclave,
        policy: FactorPolicy::BiometryCurrentSet,
        registration: FactorRegistration::SeatEnrolled,
        public_key: public_key(&signing_key(7)),
    }]
}

/// A standing record covering the request.
fn standing(id: &str, use_count: Option<u32>) -> GrantRecordPayload {
    let mut p = record_payload(
        id,
        GrantClass::SshSigning,
        &signing_binding_sshsig(&["git"]),
    );
    p.use_count = use_count;
    p
}

/// An allowance — a `human_in_loop` record — covering the request.
fn allowance(id: &str, use_count: Option<u32>) -> GrantRecordPayload {
    GrantRecordPayload {
        human_in_loop: true,
        ..standing(id, use_count)
    }
}

fn denial(
    reason: DenyReason,
    grant_id: Option<&str>,
    human_in_loop: Option<bool>,
) -> SelfSeatDenial {
    SelfSeatDenial {
        reason,
        grant_id: grant_id.map(str::to_owned),
        human_in_loop,
    }
}

async fn spend_to(ledger: &MemoryLedger, id: &str, uses: u32) {
    for _ in 0..uses {
        assert!(ledger.try_spend(id, uses, NOW, NOW + 3600).await.unwrap());
    }
}

struct FaultyLedger;
#[async_trait::async_trait]
impl GrantLedger for FaultyLedger {
    async fn try_spend(&self, _: &str, _: u32, _: u64, _: u64) -> Result<bool, LedgerError> {
        Err(LedgerError::Backend("disk on fire".into()))
    }
}

// ---- "off" is structural (review F14) ------------------------------------------

/// **P6-15's splice pin.** With NO enrolled factor, an allowance-only request
/// answers `prompt_unavailable` on every call, exactly as `verify` does, and
/// nothing is spent; the same request with a factor needs approval. A splice
/// that treats the empty set as askable turns this red.
#[tokio::test]
async fn an_empty_factor_set_answers_prompt_unavailable_exactly_as_verify() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(&root, vec![allowance(ALLOW, Some(3))]);
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);

    assert_eq!(
        verify(&sshsig_op(), &c, &ledger).await,
        Verdict::Deny(DenyReason::PromptUnavailable)
    );
    assert_eq!(
        self_seat_verify(&sshsig(), &c, &ledger, &[]).await,
        SelfSeatVerdict::Deny(denial(DenyReason::PromptUnavailable, None, None))
    );
    assert_eq!(
        self_seat_spend(&sshsig(), &c, &ledger, &[]).await,
        ApprovalSpend::Deny(denial(DenyReason::PromptUnavailable, None, None))
    );
    assert_eq!(
        ledger.spent_count(ALLOW),
        0,
        "nothing is spent with no factor"
    );

    assert_eq!(
        self_seat_verify(&sshsig(), &c, &ledger, &factor()).await,
        SelfSeatVerdict::NeedsApproval,
        "the contrast: an enrolled factor makes the same request askable"
    );
}

/// With no factor, a STANDING allow is `verify`'s too — the grant, and the
/// spend.
#[tokio::test]
async fn an_empty_factor_set_spends_a_standing_record_exactly_as_verify() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(&root, vec![standing("s-counted", Some(2))]);
    let c = ctx(&snap, Some(&set), NOW);
    let (entry, reference) = (MemoryLedger::new(), MemoryLedger::new());

    for _ in 0..2 {
        assert_eq!(
            self_seat_verify(&sshsig(), &c, &entry, &[]).await,
            SelfSeatVerdict::Standing {
                grant_id: "s-counted".into(),
                counted: true
            }
        );
        assert!(matches!(
            verify(&sshsig_op(), &c, &reference).await,
            Verdict::Allow { .. }
        ));
    }
    assert_eq!(
        self_seat_verify(&sshsig(), &c, &entry, &[]).await,
        SelfSeatVerdict::Deny(denial(
            DenyReason::BudgetExhausted,
            Some("s-counted"),
            Some(false)
        ))
    );
    assert_eq!(
        verify(&sshsig_op(), &c, &reference).await,
        Verdict::Deny(DenyReason::BudgetExhausted)
    );
    assert_eq!(
        entry.spent_count("s-counted"),
        reference.spent_count("s-counted")
    );
}

// ---- the classification: standing first, the allowance never spent ------------

/// The allowance sorts FIRST (uncounted, `a-…`), and is still not taken: a
/// standing uncounted record wins, and nothing is spent.
#[tokio::test]
async fn standing_uncounted_wins_over_an_allowance_that_sorts_first() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(
        &root,
        vec![
            allowance(ALLOW, None),
            standing("b-counted", Some(1)),
            standing("c-standing", None),
        ],
    );
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);
    assert_eq!(
        self_seat_verify(&sshsig(), &c, &ledger, &factor()).await,
        SelfSeatVerdict::Standing {
            grant_id: "c-standing".into(),
            counted: false
        }
    );
    assert_eq!(
        ledger.spent_count("b-counted"),
        0,
        "uncounted before counted"
    );
}

/// Standing counted next — spent as `verify` spends it — and once it is
/// exhausted the request falls through to the allowance, which is NOT spent.
#[tokio::test]
async fn standing_counted_is_spent_then_exhaustion_falls_through_to_the_allowance() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(
        &root,
        vec![allowance(ALLOW, Some(5)), standing("b-counted", Some(1))],
    );
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);
    assert_eq!(
        self_seat_verify(&sshsig(), &c, &ledger, &factor()).await,
        SelfSeatVerdict::Standing {
            grant_id: "b-counted".into(),
            counted: true
        }
    );
    for _ in 0..3 {
        assert_eq!(
            self_seat_verify(&sshsig(), &c, &ledger, &factor()).await,
            SelfSeatVerdict::NeedsApproval
        );
    }
    assert_eq!(ledger.spent_count("b-counted"), 1);
    assert_eq!(
        ledger.spent_count(ALLOW),
        0,
        "the classification never spends an allowance, however often it runs"
    );
}

/// A standing record whose ledger ERRS falls through to a covering allowance
/// (R3-Q01) — and with no allowance, the error is the answer, naming its
/// grant.
#[tokio::test]
async fn a_standing_ledger_error_falls_through_and_otherwise_names_its_grant() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let with_allowance = signed_set(
        &root,
        vec![allowance(ALLOW, Some(5)), standing("b-counted", Some(1))],
    );
    assert_eq!(
        self_seat_verify(
            &sshsig(),
            &ctx(&snap, Some(&with_allowance), NOW),
            &FaultyLedger,
            &factor()
        )
        .await,
        SelfSeatVerdict::NeedsApproval
    );

    let alone = signed_set(&root, vec![standing("b-counted", Some(1))]);
    let c = ctx(&snap, Some(&alone), NOW);
    assert_eq!(
        self_seat_verify(&sshsig(), &c, &FaultyLedger, &factor()).await,
        SelfSeatVerdict::Deny(denial(
            DenyReason::LedgerUnavailable,
            Some("b-counted"),
            Some(false)
        ))
    );
    assert_eq!(
        verify(&sshsig_op(), &c, &FaultyLedger).await,
        Verdict::Deny(DenyReason::LedgerUnavailable)
    );
    let ledger = MemoryLedger::new();
    spend_to(&ledger, "b-counted", 1).await;
    assert_eq!(
        self_seat_verify(&sshsig(), &c, &ledger, &factor()).await,
        SelfSeatVerdict::Deny(denial(
            DenyReason::BudgetExhausted,
            Some("b-counted"),
            Some(false)
        ))
    );
}

/// The class window is judged BEFORE the mark, as `standing_eligibility`
/// orders it: an over-ceiling allowance is refused by its own reason, never
/// asked about.
#[tokio::test]
async fn an_allowance_over_the_class_ceiling_is_refused_not_asked() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let mut wide = allowance(ALLOW, Some(3));
    wide.expires_at_unix =
        wide.not_before_unix + proxenos_grants::class_max_validity_secs(GrantClass::SshSigning) + 1;
    let set = signed_set(&root, vec![wide]);
    let ledger = MemoryLedger::new();
    assert_eq!(
        self_seat_verify(&sshsig(), &ctx(&snap, Some(&set), NOW), &ledger, &factor()).await,
        SelfSeatVerdict::Deny(denial(DenyReason::ClassWindowExceeded, None, None))
    );
}

/// The entry judges the SEAT's own request: an allowance that names only a
/// peer requester covers nothing here, factor or not.
#[tokio::test]
async fn an_allowance_naming_only_a_peer_is_not_the_seats() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT, PEER]);
    let binding = proxenos_grants::Binding::SshSigningV1(proxenos_grants::SshSigningBindingV1 {
        allow_self_requester: false,
        requester_device_uuids: vec![PEER.into()],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![proxenos_grants::binding::SIGN_KIND_SSHSIG.into()],
        sshsig_namespaces: vec!["git".into()],
        ..Default::default()
    });
    let mut peer_only = record_payload(ALLOW, GrantClass::SshSigning, &binding);
    peer_only.human_in_loop = true;
    let set = signed_set(&root, vec![peer_only]);
    assert_eq!(
        self_seat_verify(
            &sshsig(),
            &ctx(&snap, Some(&set), NOW),
            &MemoryLedger::new(),
            &factor()
        )
        .await,
        SelfSeatVerdict::Deny(denial(DenyReason::NoMatchingGrant, None, None))
    );
}

// ---- the spend-last call ---------------------------------------------------------

/// "Spent, pending approval": each call spends one use of a finite allowance,
/// until the budget answers for itself — `budget_exhausted`, naming it.
#[tokio::test]
async fn the_spend_call_spends_a_finite_allowance_one_use_at_a_time() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(&root, vec![allowance(ALLOW, Some(2))]);
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);
    for spent in 1..=2 {
        assert_eq!(
            self_seat_spend(&sshsig(), &c, &ledger, &factor()).await,
            ApprovalSpend::Pending {
                grant_id: ALLOW.into(),
                counted: true,
                any_user: false,
            }
        );
        assert_eq!(ledger.spent_count(ALLOW), spent);
    }
    assert_eq!(
        self_seat_spend(&sshsig(), &c, &ledger, &factor()).await,
        ApprovalSpend::Deny(denial(DenyReason::BudgetExhausted, Some(ALLOW), Some(true)))
    );
}

/// An unlimited allowance authorizes with NO ledger call: a ledger that would
/// only err is never reached, and `counted` is false (decision 3).
#[tokio::test]
async fn an_unlimited_allowance_is_pending_uncounted_without_a_ledger_call() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(&root, vec![allowance(ALLOW, None)]);
    assert_eq!(
        self_seat_spend(
            &sshsig(),
            &ctx(&snap, Some(&set), NOW),
            &FaultyLedger,
            &factor()
        )
        .await,
        ApprovalSpend::Pending {
            grant_id: ALLOW.into(),
            counted: false,
            any_user: false,
        }
    );
}

/// `verify`'s spend order holds among allowances too: an unlimited one before
/// a counted one, whatever their ids.
#[tokio::test]
async fn the_spend_call_prefers_an_unlimited_allowance_to_a_counted_one() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(
        &root,
        vec![
            allowance("a-counted", Some(5)),
            allowance("z-unlimited", None),
        ],
    );
    let ledger = MemoryLedger::new();
    assert_eq!(
        self_seat_spend(&sshsig(), &ctx(&snap, Some(&set), NOW), &ledger, &factor()).await,
        ApprovalSpend::Pending {
            grant_id: "z-unlimited".into(),
            counted: false,
            any_user: false,
        }
    );
    assert_eq!(ledger.spent_count("a-counted"), 0);
}

/// Standing first under the permit too (R3-Q01): a standing record that now
/// covers ends the ask with no sheet, and the allowance is untouched.
#[tokio::test]
async fn the_spend_call_takes_a_standing_record_first() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(
        &root,
        vec![allowance(ALLOW, Some(5)), standing("s-counted", Some(1))],
    );
    let ledger = MemoryLedger::new();
    let c = ctx(&snap, Some(&set), NOW);
    assert_eq!(
        self_seat_spend(&sshsig(), &c, &ledger, &factor()).await,
        ApprovalSpend::Standing {
            grant_id: "s-counted".into(),
            counted: true
        }
    );
    assert_eq!(ledger.spent_count(ALLOW), 0);
    // Exhausted, the standing record falls through, and THEN the allowance
    // is spent.
    assert_eq!(
        self_seat_spend(&sshsig(), &c, &ledger, &factor()).await,
        ApprovalSpend::Pending {
            grant_id: ALLOW.into(),
            counted: true,
            any_user: false,
        }
    );
}

/// A ledger fault at the ALLOWANCE's spend is `ledger_unavailable`, naming the
/// allowance (Q01: the row carries the grant and no claim about the spend).
#[tokio::test]
async fn a_ledger_error_at_the_allowance_spend_names_the_allowance() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(&root, vec![allowance(ALLOW, Some(5))]);
    assert_eq!(
        self_seat_spend(
            &sshsig(),
            &ctx(&snap, Some(&set), NOW),
            &FaultyLedger,
            &factor()
        )
        .await,
        ApprovalSpend::Deny(denial(
            DenyReason::LedgerUnavailable,
            Some(ALLOW),
            Some(true)
        ))
    );
}

/// Nothing from the classification survives (Q04): the call re-reads the
/// set, so a DIFFERENT allowance that now covers is the one spent.
#[tokio::test]
async fn the_spend_call_spends_whichever_allowance_covers_now() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let ledger = MemoryLedger::new();
    let before = signed_set(&root, vec![allowance("first", Some(5))]);
    assert_eq!(
        self_seat_verify(
            &sshsig(),
            &ctx(&snap, Some(&before), NOW),
            &ledger,
            &factor()
        )
        .await,
        SelfSeatVerdict::NeedsApproval
    );
    let after = signed_set(&root, vec![allowance("second", Some(5))]);
    assert_eq!(
        self_seat_spend(
            &sshsig(),
            &ctx(&snap, Some(&after), NOW),
            &ledger,
            &factor()
        )
        .await,
        ApprovalSpend::Pending {
            grant_id: "second".into(),
            counted: true,
            any_user: false,
        }
    );
    assert_eq!(ledger.spent_count("first"), 0);
}

// ---- the post-answer check (R2-Q02) ---------------------------------------------

fn recheck(
    snap: &AuthorizedSet,
    set: Option<&VerifiedGrantSet>,
    now: u64,
) -> Result<(), DenyReason> {
    self_seat_recheck(&sshsig(), &ctx(snap, set, now), ALLOW)
}

/// Passes while the spent record still covers, whether or not it is still
/// marked `human_in_loop` (the verified factor satisfies the mark). It takes
/// no ledger at all: the budget was spent already, so an exhausted allowance
/// rechecks exactly like a fresh one.
#[test]
fn the_recheck_passes_while_the_spent_record_still_covers() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(&root, vec![allowance(ALLOW, Some(1))]);
    assert_eq!(recheck(&snap, Some(&set), NOW), Ok(()));
    let standing_now = signed_set(&root, vec![standing(ALLOW, None)]);
    assert_eq!(recheck(&snap, Some(&standing_now), NOW), Ok(()));
}

#[test]
fn the_recheck_refuses_a_stale_set() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(&root, vec![allowance(ALLOW, Some(1))]);
    let stale = NOW + proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS + 1;
    assert_eq!(
        recheck(&snap, Some(&set), stale),
        Err(DenyReason::GrantSetStale)
    );
}

/// Wrong LOCAL membership versus a wrong OUTER scope: two different faults,
/// two reasons (the seat's snapshot proof, then the set's addressing).
#[test]
fn the_recheck_tells_a_lost_seat_from_a_misaddressed_set() {
    let root = MeshRoot::generate();
    let set = signed_set(&root, vec![allowance(ALLOW, Some(1))]);
    assert_eq!(
        recheck(&snapshot_with(&root, &[PEER]), Some(&set), NOW),
        Err(DenyReason::SubjectSeatNotMember),
        "the seat's own membership was removed during the sheet"
    );

    let minted = vec![
        root.mint_grant_record(profile(GrantClass::SshSigning), allowance(ALLOW, Some(1)))
            .expect("mint"),
    ];
    let signed = root
        .sign_grant_set(GRANT_SET_PROFILE_V1, 1, NOW, Some(OTHER), None, minted)
        .expect("sign set");
    let elsewhere =
        verify_grant_set(&signed, &root.root_public_sec1(), OTHER).expect("verifies as OTHER's");
    assert_eq!(
        recheck(&snapshot_with(&root, &[SEAT]), Some(&elsewhere), NOW),
        Err(DenyReason::GrantSetScopeMismatch),
        "a set addressed to another seat"
    );
}

#[test]
fn the_recheck_refuses_with_no_set_installed() {
    let root = MeshRoot::generate();
    assert_eq!(
        recheck(&snapshot_with(&root, &[SEAT]), None, NOW),
        Err(DenyReason::NoGrantSet)
    );
}

/// For the SPENT id only: revoked by omission is `no_matching_grant`, even
/// while ANOTHER record covers the same operation — the check never selects
/// a substitute.
#[test]
fn the_recheck_never_substitutes_another_record() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let set = signed_set(
        &root,
        vec![allowance("another", Some(5)), standing("standing", None)],
    );
    assert_eq!(
        recheck(&snap, Some(&set), NOW),
        Err(DenyReason::NoMatchingGrant)
    );
}

/// A changed binding versus an expiry: a same-id narrowing that drops this
/// operation is `no_matching_grant`; an ended window is `grant_expired` only
/// when the record would still have covered it.
#[test]
fn the_recheck_tells_a_narrowed_binding_from_an_expired_window() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let mut narrowed = allowance(ALLOW, Some(5));
    narrowed.binding =
        proxenos_grants::encode_binding(&signing_binding_sshsig(&["release"])).unwrap();
    assert_eq!(
        recheck(&snap, Some(&signed_set(&root, vec![narrowed.clone()])), NOW),
        Err(DenyReason::NoMatchingGrant),
        "a same-id narrowing during the sheet"
    );

    let mut ended = allowance(ALLOW, Some(5));
    ended.not_before_unix = NOW - 7200;
    ended.expires_at_unix = NOW - 60;
    assert_eq!(
        recheck(&snap, Some(&signed_set(&root, vec![ended.clone()])), NOW),
        Err(DenyReason::GrantExpired)
    );
    let ended_and_narrowed = GrantRecordPayload {
        binding: narrowed.binding,
        ..ended
    };
    assert_eq!(
        recheck(
            &snap,
            Some(&signed_set(&root, vec![ended_and_narrowed])),
            NOW
        ),
        Err(DenyReason::NoMatchingGrant),
        "expiry is reported only for a record that would have covered this"
    );
}

/// A window not yet open is simply no grant (F-52), never `grant_expired`.
#[test]
fn the_recheck_refuses_a_scheduled_window_as_no_grant() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let mut scheduled = allowance(ALLOW, Some(5));
    scheduled.not_before_unix = NOW + 60;
    scheduled.expires_at_unix = NOW + 3600;
    assert_eq!(
        recheck(&snap, Some(&signed_set(&root, vec![scheduled])), NOW),
        Err(DenyReason::NoMatchingGrant)
    );
}

#[test]
fn the_recheck_refuses_a_covering_record_over_the_class_ceiling() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let mut wide = allowance(ALLOW, Some(5));
    wide.expires_at_unix =
        wide.not_before_unix + proxenos_grants::class_max_validity_secs(GrantClass::SshSigning) + 1;
    assert_eq!(
        recheck(&snap, Some(&signed_set(&root, vec![wide])), NOW),
        Err(DenyReason::ClassWindowExceeded)
    );
}

/// The same id re-scoped to another subject or seat is not this record.
#[test]
fn the_recheck_refuses_the_id_moved_to_another_subject_or_seat() {
    let root = MeshRoot::generate();
    let snap = snapshot_with(&root, &[SEAT]);
    let mut other_subject = allowance(ALLOW, Some(5));
    other_subject.subject_user = "00000000-0000-4000-8000-0000000000aa".into();
    assert_eq!(
        recheck(&snap, Some(&signed_set(&root, vec![other_subject])), NOW),
        Err(DenyReason::NoMatchingGrant)
    );
    let mut other_seat = allowance(ALLOW, Some(5));
    other_seat.seat_device_uuid = PEER.into();
    assert_eq!(
        recheck(&snap, Some(&signed_set(&root, vec![other_seat])), NOW),
        Err(DenyReason::NoMatchingGrant)
    );
}
