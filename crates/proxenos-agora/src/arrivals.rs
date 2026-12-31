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
//! own connection, so a count taken from it would miss one. Only tests read
//! [`Arrivals::admitted`] and [`Arrivals::ended`].
//!
//! Beside the totals it keeps the [`Count`] that says when the hosted
//! coordinator's endpoint is replaced ([`crate::replace`]). The gate writes it
//! too, and so does the coordinator's transport, for each handshake that ended.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use iroh_relay::server::ConnectionId;
use proxenos_ipc::MeshId;
use tokio::sync::Notify;

/// One arrival, in the parts that [`Count`] adds up.
pub const PARTS: u64 = 64;

/// The arrivals since the last replacement, in 64ths. The first one under a
/// proven key counts whole and each further one a 64th. One that did not finish,
/// because it was refused or failed, counts whole each time.
///
/// It keeps the keys that have come, and how many relay connections each machine
/// has open, which count again after a replacement. A key that is new costs a
/// whole arrival, and once `at_most` have come no further key is kept: a
/// replacement is due then in any case, and it can be a while until one comes. On
/// a one-mesh relay none ever comes: nothing reads the count there, and the keys
/// are those of its members.
#[derive(Debug)]
pub struct Count {
    parts: u64,
    come: HashSet<MeshId>,
    open: HashMap<MeshId, u64>,
    at_most: u64,
}

impl Count {
    /// Keeps new keys until `at_most` arrivals have come.
    pub fn new(at_most: u64) -> Self {
        Self {
            parts: 0,
            come: HashSet::new(),
            open: HashMap::new(),
            at_most,
        }
    }

    /// A relay connection under `machine`'s key was let in.
    pub fn opened(&mut self, machine: MeshId) {
        *self.open.entry(machine).or_default() += 1;
        self.came(machine);
    }

    /// One of `machine`'s relay connections ended.
    pub fn closed(&mut self, machine: MeshId) {
        if let Some(open) = self.open.get_mut(&machine) {
            *open -= 1;
            if *open == 0 {
                self.open.remove(&machine);
            }
        }
    }

    /// A handshake at the coordinator ended by itself: finished under the key
    /// `proven`, or refused or failed.
    pub fn handshake_ended(&mut self, proven: Option<MeshId>) {
        match proven {
            Some(machine) => self.came(machine),
            None => self.parts = self.parts.saturating_add(PARTS),
        }
    }

    fn came(&mut self, machine: MeshId) {
        let parts = if self.come.contains(&machine) {
            1
        } else {
            if self.arrivals() < self.at_most {
                self.come.insert(machine);
            }
            PARTS
        };
        self.parts = self.parts.saturating_add(parts);
    }

    /// Count anew, for a new endpoint: only the relay connections that are open
    /// now have come. What the keys took goes back.
    pub fn start_anew(&mut self) {
        self.parts = 0;
        self.come = HashSet::new();
        for (machine, open) in std::mem::take(&mut self.open) {
            self.came(machine);
            self.parts = self.parts.saturating_add(open - 1);
            self.open.insert(machine, open);
        }
    }

    /// The whole arrivals; a part of one is left out.
    pub fn arrivals(&self) -> u64 {
        self.parts / PARTS
    }

    /// The same in 64ths.
    pub fn parts(&self) -> u64 {
        self.parts
    }

    /// How many keys are kept, and for how many there is room.
    pub fn kept(&self) -> (usize, usize) {
        (self.come.len(), self.come.capacity())
    }
}

/// The gate's arrival totals and the coordinator's own open connections. See
/// the module docs.
#[derive(Debug)]
pub struct Arrivals {
    count: Mutex<Count>,
    admitted: AtomicU64,
    ended: AtomicU64,
    own_admitted: AtomicU64,
    /// Open relay connections admitted under the relay's own coordinator id.
    /// A handful at most (one, or two around a reconnect), never one per
    /// member.
    own: Mutex<HashSet<ConnectionId>>,
    own_changed: Notify,
}

impl Default for Arrivals {
    fn default() -> Self {
        Self {
            count: Mutex::new(Count::new(crate::replace::REPLACE_AFTER_ARRIVALS)),
            admitted: AtomicU64::default(),
            ended: AtomicU64::default(),
            own_admitted: AtomicU64::default(),
            own: Mutex::default(),
            own_changed: Notify::default(),
        }
    }
}

impl Arrivals {
    /// The count for the current endpoint, locked: the caller lets it go at once.
    pub fn count(&self) -> MutexGuard<'_, Count> {
        self.count.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One relay connection under `machine`'s key was admitted. `own_coordinator`
    /// says that this is the relay's own coordinator id; the connection is then
    /// held as open until [`Arrivals::ended_one`] names it.
    pub(crate) fn admitted_one(
        &self,
        machine: MeshId,
        connection: ConnectionId,
        own_coordinator: bool,
    ) {
        self.admitted.fetch_add(1, Ordering::Relaxed);
        self.count().opened(machine);
        if own_coordinator {
            self.own_admitted.fetch_add(1, Ordering::Relaxed);
            self.own
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(connection);
        }
    }

    /// The relay reported one admitted connection of `machine`'s ended.
    pub(crate) fn ended_one(&self, machine: MeshId, connection: ConnectionId) {
        self.ended.fetch_add(1, Ordering::Relaxed);
        self.count().closed(machine);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The number is written out, so that a change of it shows.
    #[test]
    fn the_relays_count_keeps_new_keys_until_a_replacement_is_due() {
        assert_eq!(Arrivals::default().count().at_most, 450_000);
    }
}
