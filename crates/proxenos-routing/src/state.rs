// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The concurrency interface the scorer weighs headroom against (v1.0/phase-6
//! milestone 6.2; design-notes decision 4).
//!
//! Routing performs **no memory admission** — that stays the backend's job. The
//! one piece of live state the engine does consume is per-backend concurrency:
//! how many requests are in flight against each backend, so the scorer can
//! prefer a backend with headroom under its `concurrency_budget`.
//!
//! [`RouterState`] is that interface, delivered now and fed later: phase-7 wires
//! `increment` / `decrement` into live request dispatch; the 6.2 dry-run path
//! and the scenario tests feed it synthetically with [`RouterState::set_in_flight`].
//! In 6.2 it is read-only from the engine's perspective.

use std::collections::HashMap;

use proxenos_types::BackendInstanceId;

/// Per-backend in-flight request counters.
///
/// A backend with no entry is treated as fully idle (zero in flight). Keyed by
/// a [`HashMap`] because the id newtypes are `Hash` but not `Ord`; the engine
/// only does point lookups, so iteration order is irrelevant.
#[derive(Debug, Clone, Default)]
pub struct RouterState {
    in_flight: HashMap<BackendInstanceId, u32>,
}

impl RouterState {
    /// An empty state — every backend idle.
    pub fn new() -> Self {
        Self::default()
    }

    /// In-flight requests against `backend`; `0` if never recorded.
    pub fn in_flight(&self, backend: &BackendInstanceId) -> u32 {
        self.in_flight.get(backend).copied().unwrap_or(0)
    }

    /// Set the in-flight count for a backend directly — the synthetic-feeding
    /// path for the dry-run tool and the scenario tests. Phase-7 uses
    /// [`RouterState::increment`] / [`RouterState::decrement`] on live traffic
    /// instead.
    pub fn set_in_flight(&mut self, backend: BackendInstanceId, n: u32) {
        self.in_flight.insert(backend, n);
    }

    /// Record a request starting against `backend` (phase-7 live dispatch).
    pub fn increment(&mut self, backend: BackendInstanceId) {
        *self.in_flight.entry(backend).or_insert(0) += 1;
    }

    /// Record a request finishing against `backend` (phase-7 live dispatch).
    /// Saturates at zero; decrementing an idle backend is a no-op.
    pub fn decrement(&mut self, backend: &BackendInstanceId) {
        if let Some(n) = self.in_flight.get_mut(backend) {
            *n = n.saturating_sub(1);
        }
    }
}
