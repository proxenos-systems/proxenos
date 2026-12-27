// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Coordinator-roles part 1, pin 7 (choice G1): an operation is denied while its
//! enforcing seat, or the peer it names, is a member with no capability key in
//! the snapshot the verifier is handed, on every path that reads coverage. The
//! rule is per operation and not per grant: a grant that also lists a member
//! with no key still covers its other, keyed peers.
//!
//! Direct calls, with no transport: on a seat the admission hook and the check
//! at each served request refuse such a peer first and would hide a missing gate.

use proxenos_grants::approval::{EnrolledFactor, FactorKind, FactorPolicy, FactorRegistration};
use proxenos_grants::ledger::MemoryLedger;
use proxenos_grants::{
    ApprovalSpend, Binding, ClassOperation, DenyReason, GrantClass, Requester, SelfSeatDenial,
    SelfSeatSign, SelfSeatVerdict, SignKind, SigningKeyCoverage, SshSigningBindingV1, Verdict,
    VerifyCtx, covered, covered_signing_keys, self_seat_recheck, self_seat_spend, self_seat_verify,
    signing_key_coverage, signing_records_naming, verify,
};
use proxenos_mesh_cert::{AuthorizedSet, MeshRoot, VerifiedGrantSet};

use crate::approval_table::{public_key, signing_key};
use crate::fixtures::*;

const KIND: SignKind<'static> = SignKind::Sshsig { namespace: "git" };

fn ctx<'a>(snapshot: &'a AuthorizedSet, set: &'a VerifiedGrantSet) -> VerifyCtx<'a> {
    VerifyCtx {
        snapshot,
        set: Some(set),
        subject_user: USER,
        local_device_uuid: SEAT,
        local_endpoint_id: snapshot.endpoint_of(SEAT).expect("the seat is a member"),
        now_unix: NOW,
        max_set_staleness_secs: proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
    }
}

/// One grant of each class, each naming PEER and OTHER where it names peers,
/// and an allowance beside the standing signing grant.
fn grants(root: &MeshRoot) -> VerifiedGrantSet {
    let Binding::SshSigningV1(own) = signing_binding_sshsig(&["git"]) else {
        unreachable!("the fixture's class")
    };
    let signing = Binding::SshSigningV1(SshSigningBindingV1 {
        requester_device_uuids: sorted(&[PEER, OTHER]),
        ..own
    });
    let mut allowance = record_payload("d-allowance", GrantClass::SshSigning, &signing);
    allowance.human_in_loop = true;
    signed_set(
        root,
        vec![
            record_payload(
                "a-admission",
                GrantClass::SshAdmission,
                &admission_binding(&[PEER, OTHER]),
            ),
            record_payload(
                "b-egress",
                GrantClass::InferenceEgress,
                &egress_binding("anthropic", &[], &[]),
            ),
            record_payload("c-signing", GrantClass::SshSigning, &signing),
            allowance,
        ],
    )
}

fn admission(dialer: &str) -> ClassOperation<'_> {
    ClassOperation::SshAdmission {
        dialer,
        target_service: "ssh",
    }
}

fn signature(requester: Requester<'_>) -> ClassOperation<'_> {
    ClassOperation::SshSigning {
        key_fp: KEY_FP,
        requester,
        kind: KIND,
    }
}

const EGRESS: ClassOperation<'static> = ClassOperation::InferenceEgress {
    provider: "anthropic",
    endpoint_host: "api.anthropic.com",
    model: "claude-x",
    request_class: None,
};

/// The verdict and the sweep's retention read, for one operation.
async fn judged(op: &ClassOperation<'_>, ctx: &VerifyCtx<'_>) -> (Verdict, bool) {
    (
        verify(op, ctx, &MemoryLedger::new()).await,
        covered(op, ctx),
    )
}

fn denied() -> (Verdict, bool) {
    (Verdict::Deny(DenyReason::NoCapabilityKey), false)
}

fn allowed(grant_id: &str) -> (Verdict, bool) {
    let grant_id = grant_id.into();
    (Verdict::Allow { grant_id }, true)
}

/// A peer with no key is covered by nothing, in any class that names a peer. The
/// other peer on the very same grants, and the seat's own operations, are.
#[tokio::test]
async fn a_peer_with_no_key_is_denied_and_the_grants_other_peer_is_not() {
    let root = MeshRoot::generate();
    let set = grants(&root);
    let snapshot = snapshot_keyless(&root, &[SEAT, PEER, OTHER], &[PEER]);
    let ctx = ctx(&snapshot, &set);

    assert_eq!(judged(&admission(PEER), &ctx).await, denied());
    let requester = Requester::Peer(PEER);
    assert_eq!(judged(&signature(requester), &ctx).await, denied());
    assert!(covered_signing_keys(requester, &ctx).is_empty());
    assert_eq!(
        signing_key_coverage(requester, &ctx),
        SigningKeyCoverage::default()
    );
    assert_eq!(
        signing_records_naming(requester, &ctx),
        Err(DenyReason::NoCapabilityKey)
    );

    assert_eq!(
        judged(&admission(OTHER), &ctx).await,
        allowed("a-admission")
    );
    for requester in [Requester::Peer(OTHER), Requester::SelfSeat] {
        assert_eq!(
            judged(&signature(requester), &ctx).await,
            allowed("c-signing"),
            "{requester:?}"
        );
        assert_eq!(covered_signing_keys(requester, &ctx), [KEY_FP]);
        assert_eq!(signing_key_coverage(requester, &ctx).allowance, [KEY_FP]);
        assert!(signing_records_naming(requester, &ctx).unwrap().named);
    }
    assert_eq!(judged(&EGRESS, &ctx).await, allowed("b-egress"));
}

/// An enforcing seat with no key authorizes nothing: not a keyed peer, not its
/// own signature or model request, and not through an approval either. The same
/// grants on the same seat with its key are the control.
#[tokio::test]
async fn a_seat_with_no_key_authorizes_nothing() {
    let root = MeshRoot::generate();
    let set = grants(&root);
    let members = [SEAT, PEER, OTHER];
    let factors = [EnrolledFactor {
        kind: FactorKind::MacosSecureEnclave,
        policy: FactorPolicy::BiometryCurrentSet,
        registration: FactorRegistration::SeatEnrolled,
        public_key: public_key(&signing_key(7)),
    }];
    let sign = SelfSeatSign {
        key_fp: KEY_FP,
        kind: KIND,
    };
    let refusal = SelfSeatDenial {
        reason: DenyReason::NoCapabilityKey,
        grant_id: None,
        human_in_loop: None,
    };
    for keyed in [false, true] {
        let without: &[&str] = if keyed { &[] } else { &[SEAT] };
        let snapshot = snapshot_keyless(&root, &members, without);
        let ctx = ctx(&snapshot, &set);
        for (op, grant) in [
            (admission(PEER), "a-admission"),
            (EGRESS, "b-egress"),
            (signature(Requester::Peer(PEER)), "c-signing"),
            (signature(Requester::SelfSeat), "c-signing"),
        ] {
            let expected = if keyed { allowed(grant) } else { denied() };
            assert_eq!(judged(&op, &ctx).await, expected, "keyed {keyed}: {grant}");
        }
        for requester in [Requester::Peer(PEER), Requester::SelfSeat] {
            let at = format!("keyed {keyed}: {requester:?}");
            assert_eq!(
                covered_signing_keys(requester, &ctx).len(),
                usize::from(keyed)
            );
            assert_eq!(
                signing_key_coverage(requester, &ctx).allowance.len(),
                usize::from(keyed),
                "{at}"
            );
            assert_eq!(
                signing_records_naming(requester, &ctx).err(),
                (!keyed).then_some(DenyReason::NoCapabilityKey),
                "{at}"
            );
        }

        let ledger = MemoryLedger::new();
        let asked = self_seat_verify(&sign, &ctx, &ledger, &factors).await;
        let spent = self_seat_spend(&sign, &ctx, &ledger, &factors).await;
        let after = self_seat_recheck(&sign, &ctx, "d-allowance");
        if keyed {
            assert!(!matches!(asked, SelfSeatVerdict::Deny(_)), "{asked:?}");
            assert!(!matches!(spent, ApprovalSpend::Deny(_)), "{spent:?}");
            assert_eq!(after, Ok(()));
        } else {
            assert_eq!(asked, SelfSeatVerdict::Deny(refusal.clone()));
            assert_eq!(spent, ApprovalSpend::Deny(refusal.clone()));
            assert_eq!(after, Err(DenyReason::NoCapabilityKey));
        }
    }
}

/// Where the key is asked in the order: after membership at the same end, and
/// this seat's before the peer's anything.
#[tokio::test]
async fn membership_is_reported_before_a_missing_key() {
    let root = MeshRoot::generate();
    let set = grants(&root);
    for (row, members, keyless, expected) in [
        (
            "the peer is no member",
            &[SEAT, OTHER][..],
            &[][..],
            DenyReason::PeerNotMember,
        ),
        (
            "nor has this seat a key",
            &[SEAT, OTHER],
            &[SEAT],
            DenyReason::NoCapabilityKey,
        ),
        (
            "neither end has a key",
            &[SEAT, PEER],
            &[SEAT, PEER],
            DenyReason::NoCapabilityKey,
        ),
    ] {
        let snapshot = snapshot_keyless(&root, members, keyless);
        let mut ctx = ctx(&snapshot, &set);
        assert_eq!(
            verify(&admission(PEER), &ctx, &MemoryLedger::new()).await,
            Verdict::Deny(expected),
            "{row}"
        );
        // A lapsed seat is no member, whatever its slot holds.
        ctx.now_unix = NOW + 86_401;
        ctx.max_set_staleness_secs = 90 * 86_400;
        assert_eq!(
            verify(&admission(PEER), &ctx, &MemoryLedger::new()).await,
            Verdict::Deny(DenyReason::SubjectSeatNotMember),
            "{row}, lapsed"
        );
    }

    // The peer's own two questions, on one peer that fails both: it has no key,
    // and its certificate ends before this seat's.
    let peer_ends = NOW + 60;
    let snapshot = snapshot_of(
        &root,
        &[(SEAT, true, NOW + 86_400), (PEER, false, peer_ends)],
    );
    let mut ctx = ctx(&snapshot, &set);
    for (now, expected) in [
        (peer_ends, DenyReason::NoCapabilityKey),
        (peer_ends + 1, DenyReason::PeerNotMember),
    ] {
        ctx.now_unix = now;
        assert_eq!(
            verify(&admission(PEER), &ctx, &MemoryLedger::new()).await,
            Verdict::Deny(expected),
            "a peer with no key, {now}"
        );
    }
}
