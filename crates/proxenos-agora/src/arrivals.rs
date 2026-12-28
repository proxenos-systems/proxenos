// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What the relay gate has seen arrive and leave.
//!
//! [`Arrivals`] holds totals that only grow (relay connections the gate
//! admitted, those of them that came under the relay's own coordinator id,
//! relay connections the relay reported ended) and the open relay
//! connections of the relay's own coordinator endpoint. The gate
//! ([`crate::access::MeshAccessControl`]) is the only writer, at two places:
//! once after every `Allow` that `on_connect` returns, in either mode, and
//! once at the top of every `on_disconnect`. Nothing here reads or writes the
//! slot registry: in hosted mode the registry never sees the coordinator's
//! own connection, so a count taken from it would miss one.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use iroh_relay::server::ConnectionId;
use tokio::sync::Notify;

/// The gate's arrival totals and the coordinator's own open connections. See
/// the module docs.
#[derive(Debug, Default)]
pub struct Arrivals {
    admitted: AtomicU64,
    ended: AtomicU64,
    own_admitted: AtomicU64,
    /// Open relay connections admitted under the relay's own coordinator id.
    /// A handful at most (one, or two around a reconnect), never one per
    /// member.
    own: Mutex<HashSet<ConnectionId>>,
    own_changed: Notify,
}

impl Arrivals {
    /// One relay connection was admitted. `own_coordinator` says that it came
    /// under the relay's own coordinator id; it is then held as open until
    /// [`Arrivals::ended_one`] names it.
    pub(crate) fn admitted_one(&self, connection: ConnectionId, own_coordinator: bool) {
        self.admitted.fetch_add(1, Ordering::Relaxed);
        if own_coordinator {
            self.own_admitted.fetch_add(1, Ordering::Relaxed);
            self.own
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(connection);
        }
    }

    /// The relay reported one admitted connection ended.
    pub(crate) fn ended_one(&self, connection: ConnectionId) {
        self.ended.fetch_add(1, Ordering::Relaxed);
        let removed = self
            .own
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&connection);
        if removed {
            self.own_changed.notify_waiters();
        }
    }

    /// Relay connections admitted since the process started.
    pub fn admitted(&self) -> u64 {
        self.admitted.load(Ordering::Relaxed)
    }

    /// Admitted relay connections that have ended since the process started.
    /// The relay reports an end once, and only for a connection the gate
    /// admitted, so this total never passes the admitted one. The two are
    /// read apart: a reader that compares them reads this one first, since a
    /// connection can be admitted and end between two reads.
    pub fn ended(&self) -> u64 {
        self.ended.load(Ordering::Relaxed)
    }

    /// Relay connections admitted under the relay's own coordinator id since
    /// the process started. A total like [`Arrivals::admitted`]: an end takes
    /// nothing from it, so a reader that asks about one endpoint compares it
    /// with the value it read when that endpoint was bound.
    pub fn own_coordinator_admitted(&self) -> u64 {
        self.own_admitted.load(Ordering::Relaxed)
    }

    /// How many relay connections of the relay's own coordinator are open.
    pub fn own_coordinator_open(&self) -> usize {
        self.own
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Returns once no relay connection of the relay's own coordinator is
    /// open. The relay registers a connection only after the gate admitted it
    /// and reports its end only once it has let go of it, so while the relay
    /// holds such a connection this does not return. It has no bound of its
    /// own and writes no line: the caller sets the bound and says what it
    /// did when the bound passed.
    pub async fn own_coordinator_closed(&self) {
        loop {
            // Made before the check: a waiter made here is woken by an end
            // that lands between the check and the await.
            let changed = self.own_changed.notified();
            if self.own_coordinator_open() == 0 {
                return;
            }
            changed.await;
        }
    }

    /// Like [`Arrivals::own_coordinator_closed`], but returns only once none
    /// has been open for `quiet` on end. An endpoint whose close has not
    /// ended connects again when the relay drops its connection, so one
    /// moment with none open does not say that it is gone.
    pub async fn own_coordinator_stays_closed(&self, quiet: Duration) {
        loop {
            let admitted = self.own_coordinator_admitted();
            self.own_coordinator_closed().await;
            tokio::time::sleep(quiet).await;
            if self.own_coordinator_admitted() == admitted && self.own_coordinator_open() == 0 {
                return;
            }
        }
    }
}
