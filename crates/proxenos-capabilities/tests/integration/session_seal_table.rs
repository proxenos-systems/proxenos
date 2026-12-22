// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `owed/release-readiness/t13/11`: a closed session mints nothing.
//! `revoke_session_capabilities` seals its session before its snapshot, and
//! every mint path (`issue`, `issue_from_template`, `attenuate`,
//! `instantiate_session_capabilities`) refuses a capability bound to, or
//! issued by, a sealed session, under the same lock hold as its store insert
//! and its audit row. The table pins the refusal per path; the `*_holds_*`
//! tests pin the hold: a seal cannot land while a mint is between its check
//! and its row; `a_close_whose_snapshot_read_fails_still_seals_its_session`
//! pins the seal before the snapshot.

use crate::engine::{open_engine, seed_user_session};
use proxenos_audit::{
    AuditEntry, AuditError, AuditEvent, AuditLog, AuditQuery, ChainVerification, SqliteAuditLog,
};
use proxenos_capabilities::engine::{CapabilityEngine, CapabilityEngineImpl};
use proxenos_capabilities::store::CapabilityStore;
use proxenos_capabilities::{
    BindingKind, CapabilityBinding, CapabilityError, CapabilityGrant, CapabilityTemplate,
};
use proxenos_store::Store;
use proxenos_types::{CapabilityTemplateId, SessionId, UserId};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tempfile::TempDir;
use time::OffsetDateTime;
use tokio::sync::Notify;
use uuid::Uuid;

#[derive(Clone, Copy, Debug)]
enum Path {
    Issue,
    IssueFromTemplate,
    Attenuate,
    Instantiate,
}

/// Which session a mint names: its binding, and its `issued_by`.
#[derive(Clone, Copy, Debug)]
enum Binding {
    Session,
    User,
}

struct Row {
    path: Path,
    /// Only `issue` and `attenuate` take a user binding.
    bound: Binding,
    bound_to_sealed: bool,
    issued_by_sealed: bool,
    refused: bool,
}

const fn row(
    path: Path,
    bound: Binding,
    bound_to_sealed: bool,
    issued_by_sealed: bool,
    refused: bool,
) -> Row {
    Row {
        path,
        bound,
        bound_to_sealed,
        issued_by_sealed,
        refused,
    }
}

const S: Binding = Binding::Session;
const U: Binding = Binding::User;

/// Every mint path × {bound to the sealed session, issued by it, both,
/// neither}. `Instantiate` binds and issues by the one session it is given.
const TABLE: &[Row] = &[
    row(Path::Issue, S, true, false, true),
    row(Path::Issue, S, false, true, true),
    row(Path::Issue, S, true, true, true),
    row(Path::Issue, S, false, false, false),
    row(Path::Issue, U, false, true, true),
    row(Path::Issue, U, false, false, false),
    row(Path::IssueFromTemplate, S, true, false, true),
    row(Path::IssueFromTemplate, S, false, true, true),
    row(Path::IssueFromTemplate, S, true, true, true),
    row(Path::IssueFromTemplate, S, false, false, false),
    row(Path::Attenuate, S, true, false, true),
    row(Path::Attenuate, S, false, true, true),
    row(Path::Attenuate, S, true, true, true),
    row(Path::Attenuate, S, false, false, false),
    row(Path::Attenuate, U, false, true, true),
    row(Path::Attenuate, U, false, false, false),
    row(Path::Instantiate, S, true, true, true),
    row(Path::Instantiate, S, false, false, false),
];

/// A session-bound template on the seeded `owner` role (the role table is
/// foreign-keyed); one per store in the table, two in the failed-snapshot test's one store.
async fn session_template(store: &Store) -> CapabilityTemplateId {
    let tpl = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "owner".into(),
        grant: CapabilityGrant::SystemMetadata,
        binding_kind: BindingKind::SessionBound,
        label_prefix: "seal.".into(),
        introduced_in_version: "0.0.1".into(),
    };
    CapabilityStore::new(store.pool().clone())
        .insert_template(&tpl, OffsetDateTime::now_utc())
        .await
        .unwrap();
    tpl.id
}

/// Run one mint on `path`. Returns the error, if any.
async fn mint(
    engine: &CapabilityEngineImpl,
    store: &Store,
    path: Path,
    binding: CapabilityBinding,
    owner: UserId,
    issued_by: SessionId,
) -> Result<(), CapabilityError> {
    match path {
        Path::Issue => engine
            .issue(
                CapabilityGrant::SystemMetadata,
                binding,
                owner,
                issued_by,
                None,
                "seal.issue".into(),
            )
            .await
            .map(drop),
        Path::IssueFromTemplate => {
            let tpl = session_template(store).await;
            engine
                .issue_from_template(tpl, binding, owner, issued_by)
                .await
                .map(drop)
        }
        Path::Attenuate => {
            // The parent is user-bound and issued by no session under test,
            // so only the child's own binding and issuer can refuse it.
            let (_, parent_issuer) = seed_user_session(store.pool()).await;
            let parent = engine
                .issue(
                    CapabilityGrant::SystemMetadata,
                    CapabilityBinding::User(owner),
                    owner,
                    parent_issuer,
                    None,
                    "seal.parent".into(),
                )
                .await
                .unwrap();
            engine
                .attenuate(
                    parent.id,
                    CapabilityGrant::SystemMetadata,
                    binding,
                    issued_by,
                    None,
                    "seal.child".into(),
                )
                .await
                .map(drop)
        }
        Path::Instantiate => {
            let CapabilityBinding::Session(session) = binding else {
                unreachable!("instantiate binds to its session")
            };
            session_template(store).await;
            engine
                .instantiate_session_capabilities(&["owner".to_string()], owner, session)
                .await
                .map(drop)
        }
    }
}

async fn row_count(store: &Store) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM capabilities")
        .fetch_one(store.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_sealed_session_mints_nothing_on_any_path() {
    // Every row runs and each failing row is named, so a broken path shows
    // every row it opens (`instantiate` mints through `issue_from_template`),
    // not only the table's first.
    let mut failures: Vec<String> = Vec::new();
    for (i, r) in TABLE.iter().enumerate() {
        let (_tmp, store, engine) = open_engine().await;
        let (user, sealed) = seed_user_session(store.pool()).await;
        let (_, live) = seed_user_session(store.pool()).await;
        engine
            .revoke_session_capabilities(sealed, "client_disconnect")
            .await
            .unwrap();

        let pick = |s: bool| if s { sealed } else { live };
        let binding = match r.bound {
            Binding::Session => CapabilityBinding::Session(pick(r.bound_to_sealed)),
            Binding::User => CapabilityBinding::User(user),
        };
        let issued_by = match r.path {
            Path::Instantiate => pick(r.bound_to_sealed),
            _ => pick(r.issued_by_sealed),
        };
        let before = row_count(&store).await;
        let got = mint(&engine, &store, r.path, binding, user, issued_by).await;
        // The attenuate path's own parent is one row.
        let parent_rows = matches!(r.path, Path::Attenuate) as i64;
        let after = row_count(&store).await - parent_rows;
        let failed = if r.refused {
            if !matches!(got, Err(CapabilityError::NotAuthorized)) {
                Some(format!("refused NotAuthorized, got {got:?}"))
            } else if after != before {
                Some(format!("a refusal writes no row, wrote {}", after - before))
            } else {
                None
            }
        } else if got.is_err() {
            Some(format!("minted, got {got:?}"))
        } else if after != before + 1 {
            Some(format!("one row, wrote {}", after - before))
        } else {
            None
        };
        if let Some(why) = failed {
            failures.push(format!("row {i} ({:?}): {why}", r.path));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failing row(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The seal comes before the snapshot. Inside the close's write guard that
/// order shows only when the snapshot read fails: sealed first, the failed
/// close still leaves its session sealed (fails closed); sealed after, the
/// close returns before its seal and the session still mints. The read is
/// failed from the test side, by renaming the `capabilities` table across
/// the close; the name is restored before any mint.
#[tokio::test]
async fn a_close_whose_snapshot_read_fails_still_seals_its_session() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, sealed) = seed_user_session(store.pool()).await;
    let (_, live) = seed_user_session(store.pool()).await;

    sqlx::query("ALTER TABLE capabilities RENAME TO capabilities_aside")
        .execute(store.pool())
        .await
        .unwrap();
    let closed = engine
        .revoke_session_capabilities(sealed, "client_disconnect")
        .await;
    sqlx::query("ALTER TABLE capabilities_aside RENAME TO capabilities")
        .execute(store.pool())
        .await
        .unwrap();

    // The session holds nothing, so the close's one `capabilities` query is
    // its snapshot (`list_live_for_close`): this error is that read's.
    assert!(
        matches!(
            &closed,
            Err(CapabilityError::Storage(e)) if e.to_string().contains("no such table: capabilities")
        ),
        "the close fails at its snapshot read, got {closed:?}"
    );

    // The table answers again: a live session still mints, so each refusal
    // below is the seal's, not the store's.
    let before = row_count(&store).await;
    mint(
        &engine,
        &store,
        Path::Issue,
        CapabilityBinding::Session(live),
        user,
        live,
    )
    .await
    .expect("a live session mints after the restore");
    assert_eq!(row_count(&store).await, before + 1, "the restored table");

    for path in [
        Path::Issue,
        Path::IssueFromTemplate,
        Path::Attenuate,
        Path::Instantiate,
    ] {
        let before = row_count(&store).await;
        let got = mint(
            &engine,
            &store,
            path,
            CapabilityBinding::Session(sealed),
            user,
            sealed,
        )
        .await;
        // The attenuate path's own parent is one row.
        let parent_rows = matches!(path, Path::Attenuate) as i64;
        assert!(
            matches!(got, Err(CapabilityError::NotAuthorized)),
            "{path:?}: the failed close left its session sealed, got {got:?}"
        );
        assert_eq!(
            row_count(&store).await - parent_rows,
            before,
            "{path:?}: a refusal writes no row"
        );
    }
}

/// A seal with nothing to revoke still seals: the job that would mint later
/// is exactly a session that held nothing at its close.
#[tokio::test]
async fn sealing_an_empty_session_still_refuses_its_mints() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    assert_eq!(
        engine
            .revoke_session_capabilities(session, "client_disconnect")
            .await
            .unwrap(),
        0
    );
    let got = mint(
        &engine,
        &store,
        Path::Issue,
        CapabilityBinding::Session(session),
        user,
        session,
    )
    .await;
    assert!(matches!(got, Err(CapabilityError::NotAuthorized)));
}

/// Parks the first append of `kind` until released: the mint is then past
/// its check and its store insert, inside its audit row.
struct ParkingAuditLog {
    inner: Arc<dyn AuditLog>,
    kind: &'static str,
    armed: AtomicBool,
    entered: Notify,
    release: Notify,
}

#[async_trait::async_trait]
impl AuditLog for ParkingAuditLog {
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
        if event.kind == self.kind && self.armed.swap(false, Ordering::SeqCst) {
            self.entered.notify_one();
            self.release.notified().await;
        }
        self.inner.append(event).await
    }

    async fn query(&self, filter: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
        self.inner.query(filter).await
    }

    async fn verify_chain(&self, fast: bool) -> Result<ChainVerification, AuditError> {
        self.inner.verify_chain(fast).await
    }
}

/// A mint parked in its audit row holds the seal off: the session's revoke
/// cannot finish until the row lands, and then it revokes the mint. Were the
/// hold released before the row (or the insert), the revoke would finish
/// while the mint is parked, and its `capability.revoked` would precede the
/// mint's own row in the chain.
async fn assert_mint_holds_the_seal_off(path: Path) {
    let (_tmp, store, audit, engine) = parking_engine(match path {
        Path::Attenuate => "capability.attenuated",
        _ => "capability.issued",
    })
    .await;
    let (user, session) = seed_user_session(store.pool()).await;

    // The attenuate path's parent is minted before the park is armed.
    audit
        .armed
        .store(!matches!(path, Path::Attenuate), Ordering::SeqCst);
    let minting = {
        let (engine, store, audit) = (engine.clone(), store.clone(), audit.clone());
        tokio::spawn(async move {
            if matches!(path, Path::Attenuate) {
                let (_, parent_issuer) = seed_user_session(store.pool()).await;
                let parent = engine
                    .issue(
                        CapabilityGrant::SystemMetadata,
                        CapabilityBinding::User(user),
                        user,
                        parent_issuer,
                        None,
                        "seal.parent".into(),
                    )
                    .await
                    .unwrap();
                audit.armed.store(true, Ordering::SeqCst);
                return engine
                    .attenuate(
                        parent.id,
                        CapabilityGrant::SystemMetadata,
                        CapabilityBinding::Session(session),
                        session,
                        None,
                        "seal.child".into(),
                    )
                    .await
                    .map(drop);
            }
            mint(
                &engine,
                &store,
                path,
                CapabilityBinding::Session(session),
                user,
                session,
            )
            .await
        })
    };
    tokio::time::timeout(Duration::from_secs(5), audit.entered.notified())
        .await
        .expect("the mint reached its audit row");

    let revoking = {
        let engine = engine.clone();
        tokio::spawn(async move {
            engine
                .revoke_session_capabilities(session, "client_disconnect")
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        !revoking.is_finished(),
        "{path:?}: the seal waited for the parked mint"
    );

    audit.release.notify_one();
    minting
        .await
        .unwrap()
        .expect("the mint landed before the seal");
    assert_eq!(
        revoking.await.unwrap().unwrap(),
        1,
        "{path:?}: the snapshot saw the mint and revoked it"
    );
    let live: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM capabilities WHERE bound_to_session = ? AND revoked_at IS NULL",
    )
    .bind(session.0.to_string())
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(
        live, 0,
        "{path:?}: nothing bound to the closed session is live"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn issue_holds_the_seal_off_until_its_row() {
    assert_mint_holds_the_seal_off(Path::Issue).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn issue_from_template_holds_the_seal_off_until_its_row() {
    assert_mint_holds_the_seal_off(Path::IssueFromTemplate).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn attenuate_holds_the_seal_off_until_its_row() {
    assert_mint_holds_the_seal_off(Path::Attenuate).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn instantiate_holds_the_seal_off_until_its_row() {
    assert_mint_holds_the_seal_off(Path::Instantiate).await;
}

/// An engine over a parking audit log that parks the first append of `kind`.
async fn parking_engine(
    kind: &'static str,
) -> (
    TempDir,
    Arc<Store>,
    Arc<ParkingAuditLog>,
    Arc<CapabilityEngineImpl>,
) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit = Arc::new(ParkingAuditLog {
        inner: Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()),
        kind,
        armed: AtomicBool::new(false),
        entered: Notify::new(),
        release: Notify::new(),
    });
    let engine = Arc::new(CapabilityEngineImpl::new(
        store.pool().clone(),
        audit.clone(),
    ));
    (tmp, Arc::new(store), audit, engine)
}

async fn live(store: &Store, id: proxenos_types::CapabilityId) -> bool {
    let revoked: Option<String> =
        sqlx::query_scalar("SELECT revoked_at FROM capabilities WHERE id = ?")
            .bind(id.0.to_string())
            .fetch_one(store.pool())
            .await
            .unwrap();
    revoked.is_none()
}

/// How a revoke reaches the parent.
#[derive(Clone, Copy, Debug)]
enum RevokeBy {
    Id,
    SessionClose,
}

/// An attenuation parked inside its row holds a revoke of its parent off:
/// the revoke (by id, or by the parent's session closing) cannot finish until
/// the child's row lands, and its walk then revokes the child too. Were the
/// revoke's walk outside the lock, it would finish while the attenuation is
/// parked, and the child would land live under a revoked parent.
async fn assert_parked_attenuation_holds_the_revoke_off(by: RevokeBy) {
    let (_tmp, store, audit, engine) = parking_engine("capability.attenuated").await;
    let (user, parent_session) = seed_user_session(store.pool()).await;
    let (_, other) = seed_user_session(store.pool()).await;
    let parent = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(parent_session),
            user,
            parent_session,
            None,
            "seal.parent".into(),
        )
        .await
        .unwrap();
    audit.armed.store(true, Ordering::SeqCst);
    let attenuating = {
        let engine = engine.clone();
        tokio::spawn(async move {
            engine
                .attenuate(
                    parent.id,
                    CapabilityGrant::SystemMetadata,
                    CapabilityBinding::User(user),
                    other,
                    None,
                    "seal.child".into(),
                )
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(5), audit.entered.notified())
        .await
        .expect("the attenuation reached its row");

    let revoking = {
        let engine = engine.clone();
        tokio::spawn(async move {
            match by {
                RevokeBy::Id => engine.revoke(parent.id, "owner".into(), other).await,
                RevokeBy::SessionClose => {
                    engine
                        .revoke_session_capabilities(parent_session, "client_disconnect")
                        .await
                }
            }
        })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        !revoking.is_finished(),
        "{by:?}: the revoke waited for the parked attenuation"
    );
    audit.release.notify_one();
    let child = attenuating.await.unwrap().expect("landed before the walk");
    assert_eq!(
        revoking.await.unwrap().unwrap(),
        2,
        "{by:?}: parent and child"
    );
    assert!(
        !live(&store, child.id).await,
        "{by:?}: the child was revoked with its parent"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_revoke_by_id_waits_for_a_parked_attenuation_then_revokes_its_child() {
    assert_parked_attenuation_holds_the_revoke_off(RevokeBy::Id).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_close_waits_for_a_parked_attenuation_then_revokes_its_child() {
    assert_parked_attenuation_holds_the_revoke_off(RevokeBy::SessionClose).await;
}

/// The other order: a revoke parked inside its walk's rows holds an
/// attenuation under that subtree off; released, the attenuation sees the
/// parent revoked and mints nothing. For the session close the parked row is
/// the FIRST root's and the attenuation targets a SECOND root, not yet
/// walked: a close that released the lock after its seal would let that
/// attenuation through, live.
async fn assert_parked_revoke_holds_the_attenuation_off(by: RevokeBy) {
    let (_tmp, store, audit, engine) = parking_engine("capability.revoked").await;
    let (user, parent_session) = seed_user_session(store.pool()).await;
    let (_, other) = seed_user_session(store.pool()).await;
    let mut roots = Vec::new();
    for label in ["seal.root_a", "seal.root_b"] {
        roots.push(
            engine
                .issue(
                    CapabilityGrant::SystemMetadata,
                    CapabilityBinding::Session(parent_session),
                    user,
                    parent_session,
                    None,
                    label.into(),
                )
                .await
                .unwrap(),
        );
    }
    audit.armed.store(true, Ordering::SeqCst);
    let revoking = {
        let (engine, first) = (engine.clone(), roots[0].id);
        tokio::spawn(async move {
            match by {
                RevokeBy::Id => engine.revoke(first, "owner".into(), other).await,
                RevokeBy::SessionClose => {
                    engine
                        .revoke_session_capabilities(parent_session, "client_disconnect")
                        .await
                }
            }
        })
    };
    tokio::time::timeout(Duration::from_secs(5), audit.entered.notified())
        .await
        .expect("the revoke reached its first row");
    // The root whose row is parked, for a revoke by id; whichever root the
    // close has NOT reached yet, for a close (its snapshot order is the
    // store's, so ask the store which one is still live).
    let target = match by {
        RevokeBy::Id => roots[0].id,
        RevokeBy::SessionClose => {
            let mut target = None;
            for r in &roots {
                if live(&store, r.id).await {
                    target = Some(r.id);
                }
            }
            target.expect("one root not yet walked")
        }
    };
    let before = row_count(&store).await;
    let attenuating = {
        let engine = engine.clone();
        tokio::spawn(async move {
            engine
                .attenuate(
                    target,
                    CapabilityGrant::SystemMetadata,
                    CapabilityBinding::User(user),
                    other,
                    None,
                    "seal.late_child".into(),
                )
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        !attenuating.is_finished(),
        "{by:?}: the attenuation waited for the parked revoke"
    );
    audit.release.notify_one();
    revoking.await.unwrap().unwrap();
    let got = attenuating.await.unwrap();
    assert!(
        matches!(got, Err(CapabilityError::Revoked)),
        "{by:?}: the parent was revoked first, got {got:?}"
    );
    assert_eq!(row_count(&store).await, before, "{by:?}: no child row");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_attenuation_waits_for_a_parked_revoke_by_id_then_is_refused() {
    assert_parked_revoke_holds_the_attenuation_off(RevokeBy::Id).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_attenuation_waits_for_a_parked_session_close_then_is_refused() {
    assert_parked_revoke_holds_the_attenuation_off(RevokeBy::SessionClose).await;
}
