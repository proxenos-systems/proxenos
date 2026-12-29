// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Whose turn it is to check a member list on a hosted relay (owed t9/95).
//!
//! A pass over a list verifies every certificate in it, which for the largest
//! lists takes seconds of one core. So a pass runs beside the runtime's workers
//! (`spawn_blocking`), one at a time for a mesh and on at most half of the cores
//! for the box, and it holds its [`Turn`] until it has ended: also when it panics,
//! and when whoever asked for it is gone. The boot file's list alone takes no turn:
//! the run loop's own task verifies it, at start-up and on SIGHUP.
//!
//! A list that waits for its turn is memory that a member can make the box hold,
//! so what waits is bounded in bytes too. Nobody waits here whose list the root
//! has not signed: the callers check that first.

use std::sync::Arc;
use std::time::Duration;

use proxenos_mesh::coord_server::PUBLISH_LIMIT;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, SemaphorePermit};
use tokio::task::JoinError;

/// How long whoever sent a list waits for its turn before the answer is "busy". A
/// published list keeps its place after that ([`crate::waiting`]). With
/// [`LARGEST_PASS`] it keeps to [`PUBLISH_LIMIT`], so the seat still hears the
/// answer.
pub(crate) const TURN_WAIT: Duration = Duration::from_secs(10);

/// One pass over a list of the largest size that was measured (2.6 s on one
/// machine), rounded up. A relay's own machine was not measured.
const LARGEST_PASS: Duration = Duration::from_secs(3);

const _: () = assert!(TURN_WAIT.as_nanos() + LARGEST_PASS.as_nanos() <= PUBLISH_LIMIT.as_nanos());

/// Bytes of lists that may wait for one mesh.
const MESH_ROOM: usize = 16 * 1024 * 1024;

/// Bytes of lists that may wait on the box, over all meshes.
const BOX_ROOM: usize = 64 * 1024 * 1024;

/// The box's turns: half of its cores, at least one.
fn turns_of(cores: usize) -> usize {
    (cores / 2).max(1)
}

/// The box's share of turns and of room, one for a registry.
#[derive(Debug, Clone)]
pub(crate) struct BoxPasses {
    turns: Arc<Semaphore>,
    room: Arc<Semaphore>,
}

impl BoxPasses {
    pub(crate) fn for_this_box() -> Self {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        Self::new(turns_of(cores), BOX_ROOM)
    }

    pub(crate) fn new(turns: usize, room: usize) -> Self {
        Self {
            turns: Arc::new(Semaphore::new(turns)),
            room: Arc::new(Semaphore::new(room)),
        }
    }
}

/// What a pass beside the workers returned. A panic in it goes on here; `None` is
/// a pass that never ran, because the runtime is stopping.
pub(crate) fn ran<T>(joined: Result<T, JoinError>) -> Option<T> {
    match joined.map_err(JoinError::try_into_panic) {
        Ok(returned) => Some(returned),
        Err(Ok(panic)) => std::panic::resume_unwind(panic),
        Err(Err(_cancelled)) => None,
    }
}

/// One mesh's share: one turn, and its room.
#[derive(Debug)]
pub(crate) struct MeshPasses {
    turn: Arc<Semaphore>,
    room: Arc<Semaphore>,
    all: BoxPasses,
}

/// Room for the bytes of a list that waits, given back when it is dropped.
#[derive(Debug)]
pub(crate) struct Room {
    mesh: OwnedSemaphorePermit,
    all: OwnedSemaphorePermit,
}

/// The right to run one pass. It is moved into the pass, so that its places are
/// given back when the pass ends and not when the caller does.
#[derive(Debug)]
pub(crate) struct Turn {
    _mesh: OwnedSemaphorePermit,
    _box: OwnedSemaphorePermit,
}

impl MeshPasses {
    pub(crate) fn new(all: BoxPasses) -> Self {
        Self {
            turn: Arc::new(Semaphore::new(1)),
            room: Arc::new(Semaphore::new(MESH_ROOM)),
            all,
        }
    }

    /// Wait for the [`next`](Self::next) turn with a list of `bytes`. `None` if
    /// there is no room to wait, or no turn within [`TURN_WAIT`].
    pub(crate) async fn wait(&self, bytes: usize) -> Option<Turn> {
        let _room = self.room(bytes)?;
        tokio::time::timeout(TURN_WAIT, self.next()).await.ok()?
    }

    /// Room for a list of `bytes` to wait in, if there is any now.
    pub(crate) fn room(&self, bytes: usize) -> Option<Room> {
        let bytes = u32::try_from(bytes).ok()?;
        Some(Room {
            mesh: self.room.clone().try_acquire_many_owned(bytes).ok()?,
            all: self.all.room.clone().try_acquire_many_owned(bytes).ok()?,
        })
    }

    /// Make `room` fit a list of `bytes`. `false`: there is not that much, and
    /// `room` is as it was.
    pub(crate) fn resize(&self, room: &mut Room, bytes: usize) -> bool {
        let held = room.all.num_permits();
        if bytes <= held {
            drop((room.mesh.split(held - bytes), room.all.split(held - bytes)));
            return true;
        }
        let Some(more) = self.room(bytes - held) else {
            return false;
        };
        room.mesh.merge(more.mesh);
        room.all.merge(more.all);
        true
    }

    /// The next turn, first come first served, however long that takes: the
    /// mesh's own place first, then the box's. So a mesh has one place at most
    /// among those that wait for the box. It asks for no room: a caller whose list
    /// waits has that already.
    pub(crate) async fn next(&self) -> Option<Turn> {
        Some(Turn {
            _mesh: self.turn.clone().acquire_owned().await.ok()?,
            _box: self.all.turns.clone().acquire_owned().await.ok()?,
        })
    }

    /// The mesh's own place, if nobody has it or waits for it. While it is held,
    /// no pass of this mesh starts.
    pub(crate) fn try_own(&self) -> Option<SemaphorePermit<'_>> {
        self.turn.try_acquire().ok()
    }

    /// Whether a list of this mesh waits for its turn.
    #[cfg(test)]
    pub(crate) fn somebody_waits(&self) -> bool {
        self.room.available_permits() < MESH_ROOM
    }

    /// A turn if one is free now.
    #[cfg(test)]
    pub(crate) fn try_now(&self) -> Option<Turn> {
        Some(Turn {
            _mesh: self.turn.clone().try_acquire_owned().ok()?,
            _box: self.all.turns.clone().try_acquire_owned().ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers as literals. Each of them was decided, so a change is a decision.
    #[test]
    fn the_decided_numbers() {
        use crate::slots::{
            ENDPOINT_HARD_CONNS, ENDPOINT_MAX_CONNS, MESH_HARD_CONNS, MESH_MAX_CONNS,
        };
        assert_eq!((MESH_MAX_CONNS, MESH_HARD_CONNS), (512, 640));
        assert_eq!((ENDPOINT_MAX_CONNS, ENDPOINT_HARD_CONNS), (8, 16));
        assert_eq!(
            (MESH_ROOM, BOX_ROOM),
            (16_777_216, 67_108_864),
            "MiB: 16, 64"
        );
        assert_eq!(TURN_WAIT.as_secs(), 10);
        let turns = [1, 2, 3, 4, 7, 32].map(turns_of);
        assert_eq!(turns, [1, 1, 1, 2, 3, 16], "half of the cores");
    }

    /// First come first served in a mesh, and one mesh's queue takes one of the
    /// box's turns at most.
    #[tokio::test(start_paused = true)]
    async fn turns_go_in_the_order_of_asking() {
        let all = BoxPasses::new(2, BOX_ROOM);
        let (mesh, other) = (Arc::new(MeshPasses::new(all.clone())), MeshPasses::new(all));
        let held = mesh.wait(1).await.unwrap();
        let (order_tx, mut order) = tokio::sync::mpsc::unbounded_channel();
        for n in 0..5 {
            let (mesh, order_tx) = (mesh.clone(), order_tx.clone());
            tokio::spawn(async move {
                let _turn = mesh.wait(1).await.unwrap();
                order_tx.send(n).unwrap();
            });
            tokio::task::yield_now().await;
        }
        assert!(mesh.try_now().is_none(), "one at a time for a mesh");
        let of_the_other = other.try_now().expect("another mesh has a turn meanwhile");
        drop(held);
        // The box is not full: the other mesh holds one of its two turns.
        for n in 0..5 {
            assert_eq!(order.recv().await, Some(n));
        }
        drop(of_the_other);
    }

    /// The box's turns bound the meshes together, and a mesh that gets none keeps
    /// nothing of its own.
    #[tokio::test(start_paused = true)]
    async fn the_boxs_turns_are_shared_by_all_meshes() {
        let all = BoxPasses::new(1, BOX_ROOM);
        let (mesh, other) = (MeshPasses::new(all.clone()), MeshPasses::new(all));
        let held = mesh.try_now().unwrap();
        assert!(other.try_now().is_none());
        let asked = tokio::time::Instant::now();
        assert!(other.wait(1).await.is_none());
        assert_eq!(asked.elapsed(), TURN_WAIT);
        drop(held);
        assert!(other.try_now().is_some());
    }

    /// Lists wait within a bound on their bytes, for a mesh and for the box. The
    /// room is free again when a list has its turn or has given up.
    #[tokio::test(start_paused = true)]
    async fn lists_wait_within_a_bound_on_their_bytes() {
        for (box_room, bound) in [(BOX_ROOM, MESH_ROOM), (1000, 1000)] {
            let mesh = Arc::new(MeshPasses::new(BoxPasses::new(1, box_room)));
            let held = mesh.try_now().unwrap();
            let waits = {
                let mesh = mesh.clone();
                tokio::spawn(async move { mesh.wait(bound).await.is_some() })
            };
            tokio::task::yield_now().await;
            let asked = tokio::time::Instant::now();
            assert!(mesh.wait(1).await.is_none(), "no room for one byte more");
            assert_eq!(asked.elapsed(), Duration::ZERO, "refused at once");
            drop(held);
            assert!(waits.await.unwrap());
            assert!(mesh.wait(bound).await.is_some(), "room after a turn");
            let held = mesh.try_now().unwrap();
            assert!(mesh.wait(bound).await.is_none(), "it gives up");
            drop(held);
            assert!(mesh.wait(bound).await.is_some(), "room after giving up");
            let held = mesh.try_now().unwrap();
            let gone = {
                let mesh = mesh.clone();
                tokio::spawn(async move { mesh.wait(bound).await.is_some() })
            };
            tokio::task::yield_now().await;
            assert!(mesh.wait(1).await.is_none(), "it waits with its bytes");
            gone.abort();
            assert!(gone.await.unwrap_err().is_cancelled());
            drop(held);
            assert!(mesh.wait(bound).await.is_some(), "room, its caller gone");
            assert!(mesh.wait(bound + 1).await.is_none(), "never this much");
        }
    }
}
