// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `SqliteGrantLedger` over a real store: spike gate G4's two clauses
//! (exactly-one-allow under concurrency; no re-arm across reopen) plus the
//! budget, stamp, and prune contracts of migration 0007.

use proxenos_grants::{GrantLedger, LedgerError};
use proxenos_kernel::SqliteGrantLedger;
use proxenos_kernel::grant_ledger::GRANT_LEDGER_ACCOUNTING_TAIL_SECS;
use proxenos_store::Store;
use std::sync::Arc;
use tempfile::TempDir;

const NOW: u64 = 1_755_000_000;
const EXP: u64 = NOW + 3_600;

/// The incident-review window is exactly 30 days of seconds — pinned as a
/// value, so a slip in the `30 * 24 * 60 * 60` arithmetic (any one factor
/// mis-combined) reads as a changed retention policy, not a silent drift.
#[test]
fn the_accounting_tail_is_thirty_days_of_seconds() {
    assert_eq!(GRANT_LEDGER_ACCOUNTING_TAIL_SECS, 2_592_000);
}

/// A fresh store in a fresh TempDir, so migration 0007 runs on every open.
async fn open_ledger() -> (TempDir, Store, SqliteGrantLedger) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let ledger = SqliteGrantLedger::new(store.pool().clone());
    (tmp, store, ledger)
}

async fn spent_of(store: &Store, grant_id: &str) -> i64 {
    sqlx::query_scalar("SELECT spent FROM grant_use_ledger WHERE grant_id = ?1")
        .bind(grant_id)
        .fetch_one(store.pool())
        .await
        .unwrap()
}

async fn row_count(store: &Store, grant_id: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM grant_use_ledger WHERE grant_id = ?1")
        .bind(grant_id)
        .fetch_one(store.pool())
        .await
        .unwrap()
}

// G4 clause 1: the obvious read-compare-write decomposition lets N racers all
// observe the same last use; the single conditional upsert must not.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn g4_concurrency_a_count_of_one_yields_exactly_one_allow() {
    let (_tmp, _store, ledger) = open_ledger().await;
    let ledger = Arc::new(ledger);
    let barrier = Arc::new(tokio::sync::Barrier::new(32));
    let mut handles = Vec::with_capacity(32);
    for _ in 0..32 {
        let ledger = Arc::clone(&ledger);
        let barrier = Arc::clone(&barrier);
        handles.push(tokio::spawn(async move {
            barrier.wait().await;
            ledger.try_spend("g-race", 1, NOW, EXP).await.unwrap()
        }));
    }
    let mut allows = 0;
    for handle in handles {
        if handle.await.unwrap() {
            allows += 1;
        }
    }
    assert_eq!(
        allows, 1,
        "a budget of 1 under 32 concurrent spenders must admit exactly one"
    );
}

// G4 clause 2: a restart must not re-arm a spent budget (the ADR 0029
// decision-9 defect class a memory ledger exhibits by construction).
#[tokio::test]
async fn g4_persistence_reopen_does_not_rearm_a_spent_count() {
    let tmp = TempDir::new().unwrap();
    {
        let store = Store::open(tmp.path()).await.unwrap();
        let ledger = SqliteGrantLedger::new(store.pool().clone());
        assert!(ledger.try_spend("g-1", 1, NOW, EXP).await.unwrap());
        assert!(!ledger.try_spend("g-1", 1, NOW, EXP).await.unwrap());
        store.close().await;
    }
    let store = Store::open(tmp.path()).await.unwrap();
    let ledger = SqliteGrantLedger::new(store.pool().clone());
    assert!(
        !ledger.try_spend("g-1", 1, NOW, EXP).await.unwrap(),
        "a spent budget must stay spent across a reopen"
    );
    store.close().await;
}

#[tokio::test]
async fn a_budget_of_n_allows_exactly_n_spends() {
    let (_tmp, store, ledger) = open_ledger().await;
    for i in 0..3 {
        assert!(
            ledger.try_spend("g-n", 3, NOW + i, EXP).await.unwrap(),
            "spend {i} of 3 must be admitted"
        );
    }
    assert!(!ledger.try_spend("g-n", 3, NOW + 3, EXP).await.unwrap());
    assert_eq!(
        spent_of(&store, "g-n").await,
        3,
        "the refused fourth spend must not have bumped the count"
    );
}

#[tokio::test]
async fn first_and_last_use_stamps_bracket_the_draws() {
    let (_tmp, store, ledger) = open_ledger().await;
    assert!(ledger.try_spend("g-t", 5, NOW, EXP).await.unwrap());
    assert!(ledger.try_spend("g-t", 5, NOW + 50, EXP).await.unwrap());
    let (first, last): (i64, i64) = sqlx::query_as(
        "SELECT first_used_unix, last_used_unix FROM grant_use_ledger WHERE grant_id = ?1",
    )
    .bind("g-t")
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(first as u64, NOW, "first_used_unix is never updated");
    assert_eq!(
        last as u64,
        NOW + 50,
        "last_used_unix tracks the latest draw"
    );
}

// The format refuses use_count = Some(0) upstream, but the counter must not
// inherit a parse invariant: the INSERT arm would admit the first spend.
#[tokio::test]
async fn a_zero_limit_never_spends_and_writes_no_row() {
    let (_tmp, store, ledger) = open_ledger().await;
    assert!(!ledger.try_spend("g-z", 0, NOW, EXP).await.unwrap());
    assert_eq!(row_count(&store, "g-z").await, 0);
}

#[tokio::test]
async fn budgets_are_independent_per_grant_id() {
    let (_tmp, _store, ledger) = open_ledger().await;
    assert!(ledger.try_spend("g-a", 1, NOW, EXP).await.unwrap());
    assert!(!ledger.try_spend("g-a", 1, NOW, EXP).await.unwrap());
    assert!(
        ledger.try_spend("g-b", 1, NOW, EXP).await.unwrap(),
        "exhausting g-a must not touch g-b's budget"
    );
}

// The Ok(false)-vs-Err distinction verify relies on: "out of budget" and
// "could not read the budget" call for different operator responses.
#[tokio::test]
async fn a_closed_pool_reports_backend_not_refusal() {
    let (_tmp, store, ledger) = open_ledger().await;
    store.pool().close().await;
    assert!(matches!(
        ledger.try_spend("g-x", 1, NOW, EXP).await,
        Err(LedgerError::Backend(_))
    ));
}

#[tokio::test]
async fn prune_removes_rows_only_past_expiry_plus_tail() {
    let (_tmp, store, ledger) = open_ledger().await;
    // Two rows one second apart in expiry; the prune instant lands exactly on
    // the first one's expiry + tail, so <= removes it and spares the second.
    assert!(ledger.try_spend("g-old", 2, 900, 1_000).await.unwrap());
    assert!(ledger.try_spend("g-fresh", 2, 900, 1_001).await.unwrap());
    let removed = ledger
        .prune_expired(1_000 + GRANT_LEDGER_ACCOUNTING_TAIL_SECS)
        .await
        .unwrap();
    assert_eq!(removed, 1);
    assert_eq!(row_count(&store, "g-old").await, 0);
    assert_eq!(row_count(&store, "g-fresh").await, 1);
}

// =============================================================================
// G4 through the VERDICT path (gortyn/1.1 Chunk D): the two ledger clauses
// re-proved where enforcement actually asks — `GrantPlane::verify` over a
// SIGNED count-of-1 grant, with the real SQLite ledger underneath. The
// fixture pins NOW (the kernel rule: `verify` takes the clock as a
// parameter) and is duplicated from the daemon rigs per the house
// convention.
// =============================================================================

const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
const DIALER: &str = "00000000-0000-4000-8000-00000000bee2";
const USER: &str = "123e4567-e89b-12d3-a456-426614174000";
const COUNTED_GRANT: &str = "g-counted";

fn endpoint(n: u8) -> [u8; 32] {
    let mut id = [0u8; 32];
    id[0] = n;
    id
}

/// One `ssh-admission` record (DIALER → "ssh" on SEAT) with the given budget.
fn admission_record(
    root: &proxenos_mesh_cert::MeshRoot,
    grant_id: &str,
    use_count: Option<u32>,
) -> proxenos_mesh_cert::GrantRecord {
    use proxenos_grants::binding::SshAdmissionBindingV1;
    use proxenos_grants::{Binding, GrantClass, encode_binding};
    use proxenos_mesh_cert::{GRANT_SSH_ADMISSION_PROFILE_V1, GrantRecordPayload};

    let binding = encode_binding(&Binding::SshAdmissionV1(SshAdmissionBindingV1 {
        dialer_device_uuids: vec![DIALER.into()],
        target_services: vec!["ssh".into()],
    }))
    .expect("fixture binding");
    root.mint_grant_record(
        GRANT_SSH_ADMISSION_PROFILE_V1,
        GrantRecordPayload {
            format_version: GRANT_SSH_ADMISSION_PROFILE_V1.format_version(),
            grant_id: grant_id.to_owned(),
            subject_user: USER.into(),
            seat_device_uuid: SEAT.into(),
            class: GrantClass::SshAdmission.discriminant(),
            binding,
            not_before_unix: NOW - 60,
            expires_at_unix: EXP,
            use_count,
            human_in_loop: false,
        },
    )
    .expect("mint record")
}

fn signed_set(
    root: &proxenos_mesh_cert::MeshRoot,
    seq: u64,
    records: Vec<proxenos_mesh_cert::GrantRecord>,
) -> proxenos_mesh_cert::GrantSet {
    root.sign_grant_set(
        proxenos_mesh_cert::GRANT_SET_PROFILE_V1,
        seq,
        NOW,
        None,
        None,
        records,
    )
    .expect("sign set")
}

/// One root signing BOTH artifacts: the two-member snapshot and a seq-1 set
/// carrying a count-of-1 `ssh-admission` grant (DIALER → "ssh" on SEAT).
fn counted_fixture() -> (proxenos_mesh_cert::MeshRoot, proxenos_mesh_cert::GrantSet) {
    let root = proxenos_mesh_cert::MeshRoot::generate();
    let signed = signed_set(
        &root,
        1,
        vec![admission_record(&root, COUNTED_GRANT, Some(1))],
    );
    (root, signed)
}

/// A "daemon boot" over `store`: the plane rebuilt from scratch and the SAME
/// signed artifacts redelivered — what the poller does after a restart. Only
/// the ledger underneath persists.
fn plane_over(
    root: &proxenos_mesh_cert::MeshRoot,
    signed: &proxenos_mesh_cert::GrantSet,
    store: &Store,
) -> Arc<proxenos_kernel::GrantPlane> {
    use proxenos_mesh_cert::{AuthorizedSet, CertPayload, VerifierPolicy, verify_grant_set};

    let certs: Vec<_> = [(endpoint(1), SEAT), (endpoint(2), DIALER)]
        .iter()
        .map(|(ep, dev)| {
            root.mint(CertPayload {
                format_version: 0,
                endpoint_id: ep.to_vec(),
                device_uuid: (*dev).to_owned(),
                role: String::new(),
                allowed_routes: vec![],
                chain_depth: 1,
                not_after_unix: EXP,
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
    let set = AuthorizedSet::from_snapshot(
        &root.sign_snapshot(1, &certs, &[]).expect("sign snapshot"),
        &root.root_public_sec1(),
        NOW,
        VerifierPolicy::AllowDevSoftware,
    )
    .expect("snapshot");
    let plane = Arc::new(proxenos_kernel::GrantPlane::new(
        Arc::new(SqliteGrantLedger::new(store.pool().clone())),
        Arc::new(std::sync::RwLock::new(set)),
        endpoint(1),
        Some(proxenos_types::UserId(USER.parse().expect("fixture uuid"))),
        proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
        proxenos_kernel::EnforcePosture::On,
    ));
    plane.install_if_greater(
        verify_grant_set(signed, &root.root_public_sec1(), SEAT).expect("verify set"),
    );
    plane
}

fn admission_op() -> proxenos_grants::ClassOperation<'static> {
    proxenos_grants::ClassOperation::SshAdmission {
        dialer: DIALER,
        target_service: "ssh",
    }
}

// G4 clause 1 at the verdict layer: 32 racers through `GrantPlane::verify`
// against ONE signed count-of-1 grant — exactly one `Allow` naming the grant,
// every other racer the `budget_exhausted` denial (never some other reason,
// which would mean the race was refused by accident rather than counted).
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn g4_verdict_path_a_signed_count_of_one_admits_exactly_one_of_32() {
    use proxenos_grants::{DenyReason, Verdict};

    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let (root, signed) = counted_fixture();
    let plane = plane_over(&root, &signed, &store);

    let barrier = Arc::new(tokio::sync::Barrier::new(32));
    let mut handles = Vec::with_capacity(32);
    for _ in 0..32 {
        let plane = Arc::clone(&plane);
        let barrier = Arc::clone(&barrier);
        handles.push(tokio::spawn(async move {
            barrier.wait().await;
            plane.verify(&admission_op(), NOW).await
        }));
    }
    let mut allows = 0;
    for handle in handles {
        match handle.await.unwrap() {
            Verdict::Allow { grant_id } => {
                assert_eq!(grant_id, COUNTED_GRANT);
                allows += 1;
            }
            Verdict::Deny(reason) => assert_eq!(
                reason,
                DenyReason::BudgetExhausted,
                "every loser must lose on the BUDGET, not some accidental gate"
            ),
        }
    }
    assert_eq!(
        allows, 1,
        "a signed budget of 1 under 32 concurrent verifies must admit exactly one"
    );
    store.close().await;
}

// G4 clause 2 at the verdict layer: the "daemon restart" is the store
// lifecycle — `Store::open` is the only lock/migration path, so close +
// reopen of the same state dir IS what a proxd restart exercises underneath
// the plane (the verdict doors are not reachable over IPC without an armed
// [mesh] rig, so a full-process restart would add plumbing and no claim).
// The plane is rebuilt from scratch and the SAME signed set redelivered;
// only the ledger persists — and the spent count must come back spent.
#[tokio::test]
async fn g4_verdict_path_a_restart_does_not_rearm_the_spent_count() {
    use proxenos_grants::{DenyReason, Verdict};

    let tmp = TempDir::new().unwrap();
    let (root, signed) = counted_fixture();
    {
        let store = Store::open(tmp.path()).await.unwrap();
        let plane = plane_over(&root, &signed, &store);
        assert_eq!(
            plane.verify(&admission_op(), NOW).await,
            Verdict::Allow {
                grant_id: COUNTED_GRANT.to_owned()
            }
        );
        assert_eq!(
            plane.verify(&admission_op(), NOW).await,
            Verdict::Deny(DenyReason::BudgetExhausted)
        );
        store.close().await;
    }
    let store = Store::open(tmp.path()).await.unwrap();
    let plane = plane_over(&root, &signed, &store);
    assert_eq!(
        plane.verify(&admission_op(), NOW).await,
        Verdict::Deny(DenyReason::BudgetExhausted),
        "a rebuilt plane over the reopened store must find the budget spent"
    );
    store.close().await;
}

// G2 (gortyn/1.1 Chunk D): the offline invariant demonstrated as a
// LIFECYCLE, not asserted — grant → allow → revocation-by-omission → deny,
// with every input local by construction: the pinned root and both signed
// artifacts are in-process bytes, the snapshot resolution is the in-RAM
// `AuthorizedSet`, and the ledger is a tempdir SQLite file. The spike's
// evidence run executes this very test (with the G4 twins) inside an EMPTY
// network namespace (`unshare -rn`) on a Linux seat, where any hidden
// network dependency anywhere in the chain would fail loudly — that run,
// not this comment, is the demonstration.
#[tokio::test]
async fn g2_the_verify_chain_answers_and_revokes_with_seat_networking_disabled() {
    use proxenos_grants::{DenyReason, Verdict};
    use proxenos_mesh_cert::verify_grant_set;

    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let root = proxenos_mesh_cert::MeshRoot::generate();
    let standing = signed_set(&root, 1, vec![admission_record(&root, "g-standing", None)]);
    let plane = plane_over(&root, &standing, &store);
    assert_eq!(
        plane.verify(&admission_op(), NOW).await,
        Verdict::Allow {
            grant_id: "g-standing".to_owned()
        },
        "a standing signed grant authorizes with no I/O beyond the tempdir"
    );

    // The revocation lands the same way: bytes in, verified against the
    // pinned root, installed under iff-greater — still nothing but memory
    // and the local disk.
    let revoking = signed_set(&root, 2, vec![]);
    plane.install_if_greater(
        verify_grant_set(&revoking, &root.root_public_sec1(), SEAT).expect("verify set"),
    );
    assert_eq!(
        plane.verify(&admission_op(), NOW).await,
        Verdict::Deny(DenyReason::NoMatchingGrant),
        "the seq-2 omission revokes, offline end to end"
    );
    store.close().await;
}

// The decision-9 regression: pruning must never delete the row of a
// still-valid grant — that would silently re-arm a spent budget.
#[tokio::test]
async fn prune_never_rearms_an_unexpired_budget() {
    let (_tmp, store, ledger) = open_ledger().await;
    assert!(
        ledger
            .try_spend("g-live", 1, NOW, NOW + 10_000)
            .await
            .unwrap()
    );
    assert!(
        !ledger
            .try_spend("g-live", 1, NOW, NOW + 10_000)
            .await
            .unwrap()
    );
    assert_eq!(ledger.prune_expired(NOW).await.unwrap(), 0);
    assert_eq!(row_count(&store, "g-live").await, 1);
    assert!(
        !ledger
            .try_spend("g-live", 1, NOW, NOW + 10_000)
            .await
            .unwrap(),
        "a pruned-over unexpired budget must stay spent"
    );
}
