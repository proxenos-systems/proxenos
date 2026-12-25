// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The concurrency interface the scorer weighs headroom against (v1.0/phase-6
//! milestone 6.2; design-notes decision 4) — fed live in v1.0/7.2.
//!
//! Routing performs **no memory admission** — that stays the backend's job. The
//! one piece of live state the engine does consume is per-backend concurrency:
//! how many requests are in flight against each backend, so the scorer can
//! prefer a backend with headroom under its `concurrency_budget`.
//!
//! [`RouterState`] is that interface, delivered in 6.2 and fed in 7.2. The
//! daemon holds it as a shared `Arc<RouterState>`, so the mutating methods take
//! `&self` over a [`Mutex`] (interior mutability) rather than `&mut self`: live
//! dispatch increments on entry and decrements on every exit path. The
//! [`RouterState::enter`] RAII guard makes that balance structural — a dropped
//! guard decrements, so an early return, a failover hop, or a cancelled stream
//! all balance without a manual `decrement` at each exit (design-notes
//! decision 8). The 6.2 scenario tests still feed it synthetically with
//! [`RouterState::set_in_flight`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use proxenos_types::BackendInstanceId;

/// Per-backend in-flight request counters.
///
/// A backend with no entry is treated as fully idle (zero in flight). Keyed by a
/// [`HashMap`] because the id newtypes are `Hash` but not `Ord`; the engine only
/// does point lookups, so iteration order is irrelevant. Interior-mutable (a
/// [`Mutex`]) so the shared `Arc<RouterState>` can be fed from concurrent live
/// dispatch (7.2). Not `Clone` — it is always shared by `Arc`, never copied.
#[derive(Debug, Default)]
pub struct RouterState {
    in_flight: Mutex<HashMap<BackendInstanceId, u32>>,
}

impl RouterState {
    /// An empty state — every backend idle.
    pub fn new() -> Self {
        Self::default()
    }

    /// In-flight requests against `backend`; `0` if never recorded.
    pub fn in_flight(&self, backend: &BackendInstanceId) -> u32 {
        self.lock().get(backend).copied().unwrap_or(0)
    }

    /// Set the in-flight count for a backend directly — the synthetic-feeding
    /// path for the dry-run tool and the scenario tests. Live dispatch (7.2)
    /// uses [`RouterState::enter`] (or [`increment`](RouterState::increment) /
    /// [`decrement`](RouterState::decrement)) instead.
    pub fn set_in_flight(&self, backend: BackendInstanceId, n: u32) {
        self.lock().insert(backend, n);
    }

    /// Record a request starting against `backend` (live dispatch).
    pub fn increment(&self, backend: BackendInstanceId) {
        *self.lock().entry(backend).or_insert(0) += 1;
    }

    /// Record a request finishing against `backend` (live dispatch). Saturates
    /// at zero; decrementing an idle backend is a no-op.
    pub fn decrement(&self, backend: &BackendInstanceId) {
        if let Some(n) = self.lock().get_mut(backend) {
            *n = n.saturating_sub(1);
        }
    }

    /// Increment `backend`'s in-flight count and return an RAII guard that
    /// decrements it on drop — the structural balance primitive for live
    /// dispatch (7.2). One guard per forward attempt: a failover hop drops the
    /// previous attempt's guard (decrementing the abandoned backend) before
    /// `enter`-ing the next, and a held guard keeps the count raised for a
    /// streaming response's lifetime (7.3).
    pub fn enter(self: &Arc<Self>, backend: BackendInstanceId) -> InFlightGuard {
        self.increment(backend);
        InFlightGuard {
            state: Arc::clone(self),
            backend,
        }
    }

    /// [`enter`](Self::enter), or `None` if `budget` requests are in flight
    /// already. The look and the count are one step, so of several requests for the
    /// last place one gets it. A budget of 0 is no limit.
    pub fn try_enter(
        self: &Arc<Self>,
        backend: BackendInstanceId,
        budget: u32,
    ) -> Option<InFlightGuard> {
        let mut in_flight = self.lock();
        let n = in_flight.entry(backend).or_insert(0);
        if budget > 0 && *n >= budget {
            return None;
        }
        *n += 1;
        Some(InFlightGuard {
            state: Arc::clone(self),
            backend,
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<BackendInstanceId, u32>> {
        // The critical sections are a single HashMap op with no panic path, so
        // poisoning cannot originate here; recover the inner map if a *caller's*
        // panic poisoned it rather than propagating.
        self.in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// An RAII in-flight guard: holds a backend's counter raised for as long as it
/// lives, decrementing on drop ([`RouterState::enter`]). Guarantees the
/// "balanced on every exit path" invariant without a manual decrement at each
/// `return` / failover hop / stream end.
#[must_use = "dropping the guard immediately decrements the in-flight count"]
pub struct InFlightGuard {
    state: Arc<RouterState>,
    backend: BackendInstanceId,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.state.decrement(&self.backend);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn bid(n: u128) -> BackendInstanceId {
        BackendInstanceId(Uuid::from_u128(n))
    }

    #[test]
    fn enter_raises_and_drop_balances() {
        let state = Arc::new(RouterState::new());
        let b = bid(1);
        assert_eq!(state.in_flight(&b), 0);
        {
            let _g = state.enter(b);
            assert_eq!(state.in_flight(&b), 1);
            // A second concurrent request against the same backend.
            let _g2 = state.enter(b);
            assert_eq!(state.in_flight(&b), 2);
        }
        // Both guards dropped → fully drained.
        assert_eq!(state.in_flight(&b), 0);
    }

    #[test]
    fn try_enter_stops_at_the_budget() {
        let state = Arc::new(RouterState::new());
        let b = bid(1);
        let first = state.try_enter(b, 2).unwrap();
        let _second = state.try_enter(b, 2).unwrap();
        assert!(state.try_enter(b, 2).is_none());
        assert_eq!(state.in_flight(&b), 2, "a refusal counts nothing");
        drop(first);
        assert!(state.try_enter(b, 2).is_some());
        // The guard of the line above is gone again.
        assert_eq!(state.in_flight(&b), 1);
        assert!(state.try_enter(b, 0).is_some(), "0 is no limit");
    }

    #[test]
    fn failover_hop_balances_the_abandoned_backend() {
        let state = Arc::new(RouterState::new());
        let (a, b) = (bid(1), bid(2));
        // Attempt A, then "fail over" by dropping A's guard and entering B.
        let g_a = state.enter(a);
        assert_eq!(state.in_flight(&a), 1);
        drop(g_a);
        let _g_b = state.enter(b);
        assert_eq!(state.in_flight(&a), 0, "abandoned backend drained");
        assert_eq!(state.in_flight(&b), 1, "next backend raised");
    }

    #[test]
    fn decrement_saturates_at_zero() {
        let state = RouterState::new();
        let b = bid(1);
        state.decrement(&b); // idle → no-op, no underflow
        assert_eq!(state.in_flight(&b), 0);
    }
}
