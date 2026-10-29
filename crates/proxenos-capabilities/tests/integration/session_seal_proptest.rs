// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `owed/release-readiness/t13/11`, the race: mints racing session closes
//! (`revoke_session_capabilities`) on a multi-thread runtime. Whatever the
//! interleaving, once the closes return nothing bound to a closed session is
//! live, and a refused mint left no row. The table twin is
//! `session_seal_table.rs`.

use crate::engine::{open_engine, seed_user_session};
use proptest::prelude::*;
use proxenos_capabilities::engine::CapabilityEngine;
use proxenos_capabilities::{CapabilityBinding, CapabilityError, CapabilityGrant};
use std::sync::Arc;

/// Each case opens a fresh store, so the count stays modest. Override via
/// `PROPTEST_CASES=N`.
const CASES: u32 = 64;

const SESSIONS: usize = 3;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// One mint: bound to session `bound` (or to the user when `None`), issued by
/// session `issuer`.
fn mint_strategy() -> impl Strategy<Value = (Option<usize>, usize)> {
    (proptest::option::of(0..SESSIONS), 0..SESSIONS)
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn no_grant_bound_to_a_closed_session_outlives_the_close(
        mints in proptest::collection::vec(mint_strategy(), 1..16),
        closed in proptest::collection::vec(any::<bool>(), SESSIONS),
    ) {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let (_tmp, store, engine) = open_engine().await;
            let engine = Arc::new(engine);
            let mut sessions = Vec::new();
            let mut user = None;
            for _ in 0..SESSIONS {
                let (u, s) = seed_user_session(store.pool()).await;
                user.get_or_insert(u);
                sessions.push(s);
            }
            let user = user.unwrap();

            let mut tasks = Vec::new();
            for &(bound, issuer) in &mints {
                let engine = engine.clone();
                let binding = bound.map_or(CapabilityBinding::User(user), |i| {
                    CapabilityBinding::Session(sessions[i])
                });
                let issued_by = sessions[issuer];
                tasks.push(tokio::spawn(async move {
                    engine
                        .issue(
                            CapabilityGrant::SystemMetadata,
                            binding,
                            user,
                            issued_by,
                            None,
                            "seal.race".into(),
                        )
                        .await
                }));
            }
            let mut closes = Vec::new();
            for (i, &close) in closed.iter().enumerate() {
                if close {
                    let engine = engine.clone();
                    let s = sessions[i];
                    closes.push(tokio::spawn(async move {
                        engine.revoke_session_capabilities(s, "client_disconnect").await
                    }));
                }
            }
            for c in closes {
                c.await.unwrap().unwrap();
            }
            let mut minted = 0i64;
            for t in tasks {
                match t.await.unwrap() {
                    Ok(_) => minted += 1,
                    Err(CapabilityError::NotAuthorized) => {}
                    Err(e) => panic!("unexpected mint error {e:?}"),
                }
            }

            let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM capabilities")
                .fetch_one(store.pool())
                .await
                .unwrap();
            assert_eq!(rows, minted, "a refused mint left no row");
            for (i, &close) in closed.iter().enumerate() {
                if !close {
                    continue;
                }
                let live: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM capabilities \
                     WHERE bound_to_session = ? AND revoked_at IS NULL",
                )
                .bind(sessions[i].0.to_string())
                .fetch_one(store.pool())
                .await
                .unwrap();
                assert_eq!(live, 0, "session {i} closed with a live grant bound to it");
                // And the session stays sealed after its close.
                let late = engine
                    .issue(
                        CapabilityGrant::SystemMetadata,
                        CapabilityBinding::Session(sessions[i]),
                        user,
                        sessions[i],
                        None,
                        "seal.late".into(),
                    )
                    .await;
                assert!(matches!(late, Err(CapabilityError::NotAuthorized)));
                // Issued BY it, bound elsewhere, too: the seal's issuer arm.
                let late_issued = engine
                    .issue(
                        CapabilityGrant::SystemMetadata,
                        CapabilityBinding::User(user),
                        user,
                        sessions[i],
                        None,
                        "seal.late_issued".into(),
                    )
                    .await;
                assert!(matches!(late_issued, Err(CapabilityError::NotAuthorized)));
            }
        });
    }
}
