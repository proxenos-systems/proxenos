// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The one list of a mesh that waits for its turn on a hosted relay.
//!
//! The relay keeps a list that a member published until its turn comes, whether
//! or not the publisher still waits for the answer: after [`TURN_WAIT`] the
//! publisher hears "busy", and the list stays where it is in the queue. Once its mesh
//! stands in the box's queue, its pass starts after at most one pass of each other
//! mesh, however often those send again. Before that come the passes that its own mesh
//! asked for earlier: a list that has just had its turn, offers at the snapshot door,
//! and a heal.
//!
//! A mesh has one place. A list with a higher epoch takes the place of the one
//! that waits, so a list that removes a machine is never behind an older one of
//! its own mesh. Every other list is told "busy" meanwhile, except further copies
//! of the one that waits: they hear its answer.
//!
//! Beside the place stands the last published list that failed its pass, for
//! [`FAILED_FOR`]: published again, the same list hears the same answer without
//! another pass. The snapshot door neither asks nor fills it.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use proxenos_mesh::coord_server::InstallDisposition;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::passes::{MeshPasses, Room, TURN_WAIT};

/// How long a failed list is answered from memory. Not for good: what fails a
/// whole list can lapse with one of its certificates.
const FAILED_FOR: Duration = Duration::from_secs(10 * 60);

/// A list that the root signed, on its way to its certificate pass.
#[derive(Debug)]
pub(crate) struct Offer {
    /// The hash of what the root signed. The bytes around it can be changed
    /// without the root, so they do not tell one list from another.
    pub(crate) payload: [u8; 32],
    pub(crate) epoch: u64,
    /// Who sent it, and who sent the copies that wait with it, each once. Bounded by
    /// who may publish: at an empty slot a machine that this list names, at a filled
    /// one a member.
    pub(crate) publishers: Vec<[u8; 32]>,
    pub(crate) bytes: Vec<u8>,
}

/// What the publishers of a list are told, once. Dropped with nothing said, they
/// hear "busy".
pub(crate) type Said = watch::Sender<Option<InstallDisposition>>;

#[derive(Debug)]
struct Waiting {
    offer: Offer,
    room: Room,
    said: Said,
}

#[derive(Debug)]
struct Failed {
    payload: [u8; 32],
    reason: String,
    at: Instant,
}

/// One mesh's place in the queue, and its last failed list.
#[derive(Debug, Default)]
pub(crate) struct WaitingList {
    place: Mutex<Option<Waiting>>,
    failed: Mutex<Option<Failed>>,
}

/// A publisher's end of a list that waits.
#[derive(Debug)]
pub(crate) struct Heard {
    said: watch::Receiver<Option<InstallDisposition>>,
    /// Whether this publisher brought the list. The others sent copies.
    pub(crate) first: bool,
}

/// What [`WaitingList::enter`] did with a list that has a place now.
#[derive(Debug)]
pub(crate) struct Entered {
    pub(crate) heard: Heard,
    /// The place was empty, so the caller has to queue for the mesh's turn.
    pub(crate) queue: bool,
}

impl WaitingList {
    fn place(&self) -> MutexGuard<'_, Option<Waiting>> {
        self.place.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Give `offer` the mesh's place. `None`: a list with the same or a higher
    /// epoch has it, or there is no room for the bytes; what waits then stays.
    pub(crate) fn enter(&self, offer: Offer, passes: &MeshPasses) -> Option<Entered> {
        let mut place = self.place();
        let entered = |said: &Said, first, queue| Entered {
            heard: Heard {
                said: said.subscribe(),
                first,
            },
            queue,
        };
        match &mut *place {
            None => {
                let room = passes.room(offer.bytes.len())?;
                let said = Said::new(None);
                let entered = entered(&said, true, true);
                *place = Some(Waiting { offer, room, said });
                Some(entered)
            }
            Some(held) if held.offer.payload == offer.payload => {
                for id in offer.publishers {
                    if !held.offer.publishers.contains(&id) {
                        held.offer.publishers.push(id);
                    }
                }
                Some(entered(&held.said, false, false))
            }
            Some(held) if held.offer.epoch < offer.epoch => {
                if !passes.resize(&mut held.room, offer.bytes.len()) {
                    return None;
                }
                held.offer = offer;
                held.said = Said::new(None);
                Some(entered(&held.said, true, false))
            }
            Some(_) => None,
        }
    }

    /// Take the list out for its pass. Its room is free from here on.
    pub(crate) fn take(&self) -> Option<(Offer, Said)> {
        let held = self.place().take()?;
        Some((held.offer, held.said))
    }

    /// Whether a list waits.
    pub(crate) fn occupied(&self) -> bool {
        self.place().is_some()
    }

    /// What the list's pass decided. `None` is "busy": no pass began within
    /// [`TURN_WAIT`], a newer list took the place, or the pass never ended. A pass
    /// that has begun is waited for.
    pub(crate) async fn answer(&self, mut heard: Heard) -> Option<InstallDisposition> {
        match tokio::time::timeout(TURN_WAIT, told(&mut heard.said)).await {
            Ok(said) => said,
            Err(_) if self.holds(&heard) => None,
            Err(_) => told(&mut heard.said).await,
        }
    }

    /// How many publishers wait for the answer of the list that waits.
    #[cfg(test)]
    pub(crate) fn heard_by(&self) -> usize {
        let place = self.place();
        place.as_ref().map_or(0, |held| held.said.receiver_count())
    }

    fn holds(&self, heard: &Heard) -> bool {
        let place = self.place();
        let held = place.as_ref().map(|waiting| waiting.said.subscribe());
        held.is_some_and(|said| said.same_channel(&heard.said))
    }

    fn failed(&self) -> MutexGuard<'_, Option<Failed>> {
        self.failed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Remember that the pass refused this list whole.
    pub(crate) fn remember_failed(&self, payload: [u8; 32], reason: String) {
        *self.failed() = Some(Failed {
            payload,
            reason,
            at: Instant::now(),
        });
    }

    /// Why this very list failed its pass, if that was within [`FAILED_FOR`].
    pub(crate) fn failed_before(&self, payload: &[u8; 32]) -> Option<String> {
        let mut failed = self.failed();
        if failed.as_ref()?.at.elapsed() >= FAILED_FOR {
            *failed = None;
        }
        let same = failed.as_ref().filter(|f| f.payload == *payload)?;
        Some(same.reason.clone())
    }

    /// Forget the failed list: another one was installed.
    pub(crate) fn forget_failed(&self) {
        *self.failed() = None;
    }
}

async fn told(
    said: &mut watch::Receiver<Option<InstallDisposition>>,
) -> Option<InstallDisposition> {
    said.wait_for(Option::is_some).await.ok()?.clone()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::passes::BoxPasses;

    #[derive(Debug, Clone)]
    enum Step {
        /// A list of this epoch, payload and size comes in for mesh 0 or 1.
        Enter(usize, u64, u8, usize),
        /// The list has its turn, or its queue is dropped.
        Take(usize),
        /// A publisher goes away.
        Leave(usize),
    }

    fn steps() -> impl Strategy<Value = Vec<Step>> {
        let step = prop_oneof![
            4 => (0..2usize, 1..6u64, 0..3u8, 0..60usize)
                .prop_map(|(mesh, epoch, payload, bytes)| Step::Enter(mesh, epoch, payload, bytes)),
            2 => (0..2usize).prop_map(Step::Take),
            1 => (0..8usize).prop_map(Step::Leave),
        ];
        proptest::collection::vec(step, 0..40)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]
        /// Whatever comes in, leaves and has its turn, in any order: the box holds room
        /// for exactly what waits, the place has the newest list that found room, and
        /// one queue stands for each list that waits.
        #[test]
        fn a_place_holds_room_for_what_waits_and_nothing_else(steps in steps()) {
            const ROOM: usize = 100;
            let all = BoxPasses::new(1, ROOM);
            let passes = [MeshPasses::new(all.clone()), MeshPasses::new(all.clone())];
            let lists = [WaitingList::default(), WaitingList::default()];
            // What waits by the rules alone: epoch, payload, bytes.
            let mut model: [Option<(u64, u8, usize)>; 2] = [None, None];
            let mut heard = Vec::new();
            for step in steps {
                match step {
                    Step::Enter(mesh, epoch, payload, bytes) => {
                        let offer = Offer {
                            payload: [epoch as u8 * 16 + payload; 32],
                            epoch,
                            publishers: vec![[0; 32]],
                            bytes: vec![0; bytes],
                        };
                        let held = model[mesh];
                        let others = model[1 - mesh].map_or(0, |(_, _, bytes)| bytes);
                        let fits = others + bytes <= ROOM;
                        let copy = held.is_some_and(|(e, p, _)| (e, p) == (epoch, payload));
                        let first = !copy && fits && held.is_none_or(|(e, ..)| e < epoch);
                        let entered = lists[mesh].enter(offer, &passes[mesh]);
                        prop_assert_eq!(entered.is_some(), copy || first);
                        if let Some(entered) = entered {
                            prop_assert_eq!(entered.heard.first, first);
                            prop_assert_eq!(entered.queue, held.is_none());
                            prop_assert!(lists[mesh].holds(&entered.heard));
                            heard.push(entered.heard);
                        }
                        if first {
                            model[mesh] = Some((epoch, payload, bytes));
                        }
                    }
                    Step::Take(mesh) => {
                        let taken = lists[mesh].take().map(|(offer, _)| {
                            (offer.epoch, offer.bytes.len(), offer.publishers.len())
                        });
                        let held = model[mesh].take();
                        prop_assert_eq!(taken, held.map(|(epoch, _, bytes)| (epoch, bytes, 1)));
                    }
                    Step::Leave(n) => {
                        if n < heard.len() {
                            heard.swap_remove(n);
                        }
                    }
                }
                for mesh in 0..2 {
                    prop_assert_eq!(lists[mesh].occupied(), model[mesh].is_some());
                }
                let waits: usize = model.iter().flatten().map(|(_, _, bytes)| bytes).sum();
                let free = MeshPasses::new(all.clone());
                prop_assert!(free.room(ROOM - waits).is_some(), "room is lost");
                prop_assert!(free.room(ROOM - waits + 1).is_none(), "room is made");
            }
        }
    }
}
