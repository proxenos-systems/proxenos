// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The local door's approval entry (gortyn/phase-6, P6-15) against an
//! INDEPENDENT oracle, over generated grant sets — the proptest twin of
//! `self_seat_table`.
//!
//! The oracle below restates the rule from the PRD, not from the code:
//! standing uncounted, then standing counted (spent; an exhausted or erring
//! one falls through), then — only with a factor enrolled — the allowances,
//! which the classification never spends and the spend-last call spends in
//! `verify`'s order. The denial is the most specific reason reached, first in
//! walk order on a tie, and a spend outcome names its record. Three
//! properties:
//!
//! 1. **"Off" is structural:** with NO factor, `self_seat_verify` and
//!    `self_seat_spend` answer exactly what `verify` answers — reason, grant and
//!    every ledger count.
//! 2. **The classification** matches the oracle, and spends only what the
//!    oracle spends: never an allowance.
//! 3. **The spend-last call** matches the oracle, spends included.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use proptest::prelude::*;
use proxenos_grants::approval::{EnrolledFactor, FactorKind, FactorPolicy, FactorRegistration};
use proxenos_grants::{
    ApprovalSpend, ClassOperation, DenyReason, GrantClass, GrantLedger, LedgerError, Requester,
    SelfSeatSign, SelfSeatVerdict, SignKind, Verdict, VerifyCtx, self_seat_spend, self_seat_verify,
    verify,
};
use proxenos_mesh_cert::{GrantRecordPayload, MeshRoot, VerifiedGrantSet};

use crate::approval_table::{public_key, signing_key};
use crate::fixtures::*;

/// The sibling proptests' count is 1024; a case here mints and signs up to
/// five records and runs four verdicts, so half of it. Override via
/// `PROPTEST_CASES=N`.
const CASES: u32 = 512;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Window {
    /// Open now, inside the class ceiling.
    Current,
    /// Ended before now.
    Expired,
    /// Open now, but longer than the `ssh-signing` class ceiling.
    OverCeiling,
}

#[derive(Debug, Clone)]
struct Spec {
    id: String,
    human: bool,
    limit: Option<u32>,
    covers: bool,
    window: Window,
    /// Uses already spent when the verdict runs.
    spent: u32,
    /// The ledger errs for this record.
    faulty: bool,
}

fn specs() -> impl Strategy<Value = Vec<Spec>> {
    let one = (
        any::<bool>(),
        prop_oneof![Just(None), (1u32..=3).prop_map(Some)],
        prop_oneof![4 => Just(true), 1 => Just(false)],
        prop_oneof![
            4 => Just(Window::Current),
            1 => Just(Window::Expired),
            1 => Just(Window::OverCeiling)
        ],
        0u32..=3,
        prop_oneof![5 => Just(false), 1 => Just(true)],
    );
    proptest::collection::vec(one, 0..=5).prop_map(|rows| {
        rows.into_iter()
            .enumerate()
            .map(|(i, (human, limit, covers, window, spent, faulty))| Spec {
                id: format!("r{i}"),
                human,
                limit,
                covers,
                window,
                spent,
                faulty,
            })
            .collect()
    })
}

fn payload(spec: &Spec) -> GrantRecordPayload {
    let namespace = if spec.covers { "git" } else { "release" };
    let mut p = record_payload(
        &spec.id,
        GrantClass::SshSigning,
        &signing_binding_sshsig(&[namespace]),
    );
    p.human_in_loop = spec.human;
    p.use_count = spec.limit;
    match spec.window {
        Window::Current => {}
        Window::Expired => {
            p.not_before_unix = NOW - 7200;
            p.expires_at_unix = NOW - 60;
        }
        Window::OverCeiling => {
            p.expires_at_unix = p.not_before_unix
                + proxenos_grants::class_max_validity_secs(GrantClass::SshSigning)
                + 1;
        }
    }
    p
}

/// A ledger seeded with prior spends, erring for the faulty records.
struct ScriptedLedger {
    spent: Mutex<BTreeMap<String, u32>>,
    faulty: BTreeSet<String>,
}

impl ScriptedLedger {
    fn seeded(specs: &[Spec]) -> Self {
        Self {
            spent: Mutex::new(specs.iter().map(|s| (s.id.clone(), s.spent)).collect()),
            faulty: specs
                .iter()
                .filter(|s| s.faulty)
                .map(|s| s.id.clone())
                .collect(),
        }
    }

    fn counts(&self) -> BTreeMap<String, u32> {
        self.spent.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl GrantLedger for ScriptedLedger {
    async fn try_spend(
        &self,
        grant_id: &str,
        limit: u32,
        _now_unix: u64,
        _expires_at_unix: u64,
    ) -> Result<bool, LedgerError> {
        if self.faulty.contains(grant_id) {
            return Err(LedgerError::Backend("scripted fault".into()));
        }
        let mut spent = self.spent.lock().unwrap();
        let used = spent.entry(grant_id.to_owned()).or_insert(0);
        if *used >= limit {
            return Ok(false);
        }
        *used += 1;
        Ok(true)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Standing(String, bool),
    NeedsApproval,
    Pending(String, bool),
    Deny(DenyReason, Option<String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Classify,
    Spend,
}

/// The PRD's rule, restated independently of `standing_walk`.
fn oracle(specs: &[Spec], askable: bool, stage: Stage) -> (Outcome, BTreeMap<String, u32>) {
    fn rank(reason: DenyReason) -> u8 {
        match reason {
            DenyReason::NoMatchingGrant => 0,
            DenyReason::GrantExpired => 2,
            DenyReason::ClassWindowExceeded => 3,
            DenyReason::PromptUnavailable => 4,
            DenyReason::BudgetExhausted => 5,
            DenyReason::LedgerUnavailable => 6,
            other => panic!("the oracle never reaches {other:?}"),
        }
    }
    let mut spent: BTreeMap<String, u32> = specs.iter().map(|s| (s.id.clone(), s.spent)).collect();
    let mut worst = if specs
        .iter()
        .any(|s| s.window == Window::Expired && s.covers)
    {
        DenyReason::GrantExpired
    } else {
        DenyReason::NoMatchingGrant
    };
    let mut worst_grant: Option<String> = None;
    let mut reach = |reason: DenyReason, grant: Option<&str>| {
        if rank(reason) > rank(worst) {
            worst = reason;
            worst_grant = grant.map(str::to_owned);
        }
    };

    let mut open: Vec<&Spec> = specs
        .iter()
        .filter(|s| s.window != Window::Expired)
        .collect();
    open.sort_by(|a, b| (a.limit.is_some(), &a.id).cmp(&(b.limit.is_some(), &b.id)));
    let mut allowances = Vec::new();
    for s in open {
        if !s.covers {
            continue;
        }
        if s.window == Window::OverCeiling {
            reach(DenyReason::ClassWindowExceeded, None);
            continue;
        }
        if s.human {
            if askable {
                allowances.push(s);
            } else {
                reach(DenyReason::PromptUnavailable, None);
            }
            continue;
        }
        match s.limit {
            None => return (Outcome::Standing(s.id.clone(), false), spent),
            Some(_) if s.faulty => reach(DenyReason::LedgerUnavailable, Some(&s.id)),
            Some(limit) if spent[&s.id] < limit => {
                *spent.get_mut(&s.id).unwrap() += 1;
                return (Outcome::Standing(s.id.clone(), true), spent);
            }
            Some(_) => reach(DenyReason::BudgetExhausted, Some(&s.id)),
        }
    }
    if stage == Stage::Classify {
        let outcome = if allowances.is_empty() {
            Outcome::Deny(worst, worst_grant)
        } else {
            Outcome::NeedsApproval
        };
        return (outcome, spent);
    }
    for s in allowances {
        match s.limit {
            None => return (Outcome::Pending(s.id.clone(), false), spent),
            Some(_) if s.faulty => reach(DenyReason::LedgerUnavailable, Some(&s.id)),
            Some(limit) if spent[&s.id] < limit => {
                *spent.get_mut(&s.id).unwrap() += 1;
                return (Outcome::Pending(s.id.clone(), true), spent);
            }
            Some(_) => reach(DenyReason::BudgetExhausted, Some(&s.id)),
        }
    }
    (Outcome::Deny(worst, worst_grant), spent)
}

fn sign() -> SelfSeatSign<'static> {
    SelfSeatSign {
        key_fp: KEY_FP,
        kind: SignKind::Sshsig { namespace: "git" },
    }
}

fn factor() -> Vec<EnrolledFactor> {
    vec![EnrolledFactor {
        kind: FactorKind::MacosSecureEnclave,
        policy: FactorPolicy::BiometryCurrentSet,
        registration: FactorRegistration::SeatEnrolled,
        public_key: public_key(&signing_key(9)),
    }]
}

fn classified(v: SelfSeatVerdict) -> Outcome {
    match v {
        SelfSeatVerdict::Standing { grant_id, counted } => Outcome::Standing(grant_id, counted),
        SelfSeatVerdict::NeedsApproval => Outcome::NeedsApproval,
        SelfSeatVerdict::Deny(d) => Outcome::Deny(d.reason, d.grant_id),
    }
}

fn spent_call(v: ApprovalSpend) -> Outcome {
    match v {
        ApprovalSpend::Standing { grant_id, counted } => Outcome::Standing(grant_id, counted),
        ApprovalSpend::Pending {
            grant_id, counted, ..
        } => Outcome::Pending(grant_id, counted),
        ApprovalSpend::Deny(d) => Outcome::Deny(d.reason, d.grant_id),
    }
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a current-thread runtime")
        .block_on(f)
}

fn signed(root: &MeshRoot, specs: &[Spec]) -> VerifiedGrantSet {
    signed_set(root, specs.iter().map(payload).collect())
}

fn ctx<'a>(
    snapshot: &'a proxenos_mesh_cert::AuthorizedSet,
    set: &'a VerifiedGrantSet,
) -> VerifyCtx<'a> {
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

proptest! {
    #![proptest_config(cfg())]

    /// Property 1: with no enrolled factor both calls ARE `verify` — the
    /// reason, the grant and every ledger count (the structural "off").
    #[test]
    fn with_no_factor_the_entry_is_verify(specs in specs()) {
        let root = MeshRoot::generate();
        let snap = snapshot_with(&root, &[SEAT]);
        let set = signed(&root, &specs);
        let c = ctx(&snap, &set);
        let op = ClassOperation::SshSigning {
            key_fp: KEY_FP,
            requester: Requester::SelfSeat,
            kind: SignKind::Sshsig { namespace: "git" },
        };

        let reference = ScriptedLedger::seeded(&specs);
        let want = block_on(verify(&op, &c, &reference));
        for stage in [Stage::Classify, Stage::Spend] {
            let ledger = ScriptedLedger::seeded(&specs);
            let got = match stage {
                Stage::Classify => match block_on(self_seat_verify(&sign(), &c, &ledger, &[])) {
                    SelfSeatVerdict::Standing { grant_id, .. } => Verdict::Allow { grant_id },
                    SelfSeatVerdict::Deny(d) => Verdict::Deny(d.reason),
                    SelfSeatVerdict::NeedsApproval => {
                        return Err(TestCaseError::fail("no factor, yet an ask"));
                    }
                },
                Stage::Spend => match block_on(self_seat_spend(&sign(), &c, &ledger, &[])) {
                    ApprovalSpend::Standing { grant_id, .. } => Verdict::Allow { grant_id },
                    ApprovalSpend::Deny(d) => Verdict::Deny(d.reason),
                    ApprovalSpend::Pending { .. } => {
                        return Err(TestCaseError::fail("no factor, yet an allowance spent"));
                    }
                },
            };
            prop_assert_eq!(&got, &want);
            prop_assert_eq!(ledger.counts(), reference.counts());
        }
    }

    /// Property 2: the classification with a factor enrolled matches the
    /// oracle — and spends only standing records, never an allowance.
    #[test]
    fn the_classification_matches_the_oracle(specs in specs()) {
        let root = MeshRoot::generate();
        let snap = snapshot_with(&root, &[SEAT]);
        let set = signed(&root, &specs);
        let ledger = ScriptedLedger::seeded(&specs);
        let got = classified(block_on(self_seat_verify(
            &sign(),
            &ctx(&snap, &set),
            &ledger,
            &factor(),
        )));
        let (want, spends) = oracle(&specs, true, Stage::Classify);
        prop_assert_eq!(got, want);
        prop_assert_eq!(ledger.counts(), spends);
        for s in specs.iter().filter(|s| s.human) {
            prop_assert_eq!(ledger.counts()[&s.id], s.spent, "an allowance was spent");
        }
    }

    /// Property 3: the spend-last call matches the oracle, spends included.
    #[test]
    fn the_spend_call_matches_the_oracle(specs in specs()) {
        let root = MeshRoot::generate();
        let snap = snapshot_with(&root, &[SEAT]);
        let set = signed(&root, &specs);
        let ledger = ScriptedLedger::seeded(&specs);
        let got = spent_call(block_on(self_seat_spend(
            &sign(),
            &ctx(&snap, &set),
            &ledger,
            &factor(),
        )));
        let (want, spends) = oracle(&specs, true, Stage::Spend);
        prop_assert_eq!(got, want);
        prop_assert_eq!(ledger.counts(), spends);
    }
}
