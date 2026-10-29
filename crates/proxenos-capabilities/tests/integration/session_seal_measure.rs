// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `owed/release-readiness/t13/11`: what the seal's one daemon-wide lock
//! costs. A mint holds the read side across its store insert and audit row
//! (`attenuate` from its parent load); both revoke paths hold the write side
//! across their walk and rows, the close from its seal on. `tokio::sync::
//! RwLock` is write-preferring, so while a revoke runs or waits, every NEW
//! mint, in every session, queues behind it: a close waits for the longest
//! mint in flight, and a mint waits for the close's whole walk.
//!
//! A measurement, not a pin: it asserts nothing and is `#[ignore]`d. Run
//!
//! ```text
//! cargo nextest run -p proxenos-capabilities --cargo-profile release \
//!     --run-ignored only --no-capture -E 'test(=session_seal_measure::seal_lock_costs)'
//! ```
//!
//! (`=` matches the full test name exactly, module path included, since the
//! crate's integration tests build as one binary; a bare
//! `test(seal_lock_costs)` is a substring filter and also runs
//! [`seal_lock_costs_of_a_large_close`], whose own doc names its filter.)
//!
//! Three phases on one file-backed store in a tempdir (the daemon's own
//! store shape): one minter alone (the uncontended hold), a control
//! (`MINTERS` concurrent minters, no closes), then the same mints with a
//! session closing every `CLOSE_EVERY`. It prints each mint's wall time
//! (the read-side hold plus any wait for it), split by whether a close was
//! pending, and each close's wall time (its wait for the write side, the
//! seal, the revoke). The lock's own share is read by running the same test
//! with the lock spliced out of the engine and comparing.

use crate::engine::{open_engine, seed_user_session};
use proxenos_capabilities::engine::{CapabilityEngine, CapabilityEngineImpl};
use proxenos_capabilities::{CapabilityBinding, CapabilityGrant};
use proxenos_types::{SessionId, UserId};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Concurrent minting tasks.
const MINTERS: usize = 8;
/// Mints per task.
const MINTS_EACH: usize = 250;
/// Sessions closed while the minters run, one at a time.
const CLOSES: usize = 40;
/// The gap before each close.
const CLOSE_EVERY: Duration = Duration::from_millis(20);
/// Live grants each closing session holds when it closes (the owner
/// template count at open).
const GRANTS_PER_CLOSE: usize = 7;

fn summary(label: &str, mut v: Vec<Duration>) {
    if v.is_empty() {
        eprintln!("{label}: no samples");
        return;
    }
    v.sort();
    let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
    eprintln!(
        "{label}: n={} p50={:?} p99={:?} max={:?}",
        v.len(),
        at(0.50),
        at(0.99),
        v[v.len() - 1]
    );
}

/// One phase: one task per minting session mints `MINTS_EACH`; when `closes` is
/// non-empty, one session closes every `CLOSE_EVERY` while they run. Returns
/// (mints started while a close was pending, the other mints, the closes).
async fn phase(
    engine: Arc<CapabilityEngineImpl>,
    user: UserId,
    minting_sessions: Vec<SessionId>,
    closes: Vec<SessionId>,
) -> (Vec<Duration>, Vec<Duration>, Vec<Duration>) {
    let closing = Arc::new(AtomicBool::new(false));
    let running = Arc::new(AtomicUsize::new(minting_sessions.len()));
    let mut minters = Vec::new();
    for s in minting_sessions {
        let (engine, closing, running) = (engine.clone(), closing.clone(), running.clone());
        minters.push(tokio::spawn(async move {
            let mut during = Vec::new();
            let mut other = Vec::new();
            for _ in 0..MINTS_EACH {
                let pending = closing.load(Ordering::SeqCst);
                let t = Instant::now();
                engine
                    .issue(
                        CapabilityGrant::SystemMetadata,
                        CapabilityBinding::Session(s),
                        user,
                        s,
                        None,
                        "measure.mint".into(),
                    )
                    .await
                    .unwrap();
                let took = t.elapsed();
                if pending || closing.load(Ordering::SeqCst) {
                    during.push(took);
                } else {
                    other.push(took);
                }
            }
            running.fetch_sub(1, Ordering::SeqCst);
            (during, other)
        }));
    }
    let mut close_times = Vec::new();
    for s in closes {
        tokio::time::sleep(CLOSE_EVERY).await;
        if running.load(Ordering::SeqCst) == 0 {
            break;
        }
        closing.store(true, Ordering::SeqCst);
        let t = Instant::now();
        engine
            .revoke_session_capabilities(s, "client_disconnect")
            .await
            .unwrap();
        close_times.push(t.elapsed());
        closing.store(false, Ordering::SeqCst);
    }
    let (mut during, mut other) = (Vec::new(), Vec::new());
    for m in minters {
        let (d, o) = m.await.unwrap();
        during.extend(d);
        other.extend(o);
    }
    (during, other, close_times)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a measurement; run by hand (module doc)"]
async fn seal_lock_costs() {
    let (_tmp, store, engine) = open_engine().await;
    let engine = Arc::new(engine);
    let (user, _) = seed_user_session(store.pool()).await;
    let sessions = || async {
        let mut v = Vec::new();
        for _ in 0..MINTERS {
            v.push(seed_user_session(store.pool()).await.1);
        }
        v
    };
    let alone = vec![seed_user_session(store.pool()).await.1];
    let control = sessions().await;
    let loaded = sessions().await;
    let mut closing_sessions = Vec::new();
    for _ in 0..CLOSES {
        let (_, s) = seed_user_session(store.pool()).await;
        for _ in 0..GRANTS_PER_CLOSE {
            engine
                .issue(
                    CapabilityGrant::SystemMetadata,
                    CapabilityBinding::Session(s),
                    user,
                    s,
                    None,
                    "measure.held".into(),
                )
                .await
                .unwrap();
        }
        closing_sessions.push(s);
    }

    let (_, alone_mints, _) = phase(engine.clone(), user, alone, Vec::new()).await;
    let (_, control_mints, _) = phase(engine.clone(), user, control, Vec::new()).await;
    let (during, other, close_times) = phase(engine.clone(), user, loaded, closing_sessions).await;
    eprintln!(
        "seal_lock_costs: {MINTERS} minters x {MINTS_EACH} mints per phase; \
         {} closes of {GRANTS_PER_CLOSE} grants, one per {CLOSE_EVERY:?}",
        close_times.len()
    );
    summary("alone: one minter, no closes", alone_mints);
    summary("control: mints, no closes", control_mints);
    summary("loaded: mints started while a close was pending", during);
    summary("loaded: mints with no close pending", other);
    summary("loaded: close (seal + revoke of its grants)", close_times);
}

/// Grant counts for [`seal_lock_costs_of_a_large_close`]: a long-lived session
/// (the app keeps one) gains a launch's pre-issues per launch, roughly 5 to 8
/// each, and its close revokes them all under the write side.
const LARGE_CLOSES: [usize; 3] = [50, 200, 400];

/// One close of a session holding `LARGE_CLOSES[i]` grants while `MINTERS`
/// minters run: how long the close takes and how long a mint that started
/// during it waited. Run as the module doc says, with
/// `-E 'test(seal_lock_costs_of_a_large_close)'`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a measurement; run by hand (module doc)"]
async fn seal_lock_costs_of_a_large_close() {
    for grants in LARGE_CLOSES {
        let (_tmp, store, engine) = open_engine().await;
        let engine = Arc::new(engine);
        let (user, big) = seed_user_session(store.pool()).await;
        for _ in 0..grants {
            engine
                .issue(
                    CapabilityGrant::SystemMetadata,
                    CapabilityBinding::Session(big),
                    user,
                    big,
                    None,
                    "measure.held".into(),
                )
                .await
                .unwrap();
        }
        let mut minting = Vec::new();
        for _ in 0..MINTERS {
            minting.push(seed_user_session(store.pool()).await.1);
        }
        let (during, _, close_times) = phase(engine.clone(), user, minting, vec![big]).await;
        eprintln!(
            "seal_lock_costs_of_a_large_close: one close of {grants} grants, {MINTERS} minters"
        );
        summary("  the close (seal + revoke)", close_times);
        summary("  mints started while it was pending", during);
    }
}
