// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! How many coordinator sessions a hosted relay serves at once, and which one is
//! closed when there are more.
//!
//! A new session is always served. Past a number the oldest one makes room: of the
//! same machine, of the machine with the most in its mesh, or of the mesh with the
//! most on the box. So a machine that comes back is not kept out by sessions of its
//! own that died unseen, and a mesh with many sessions costs no other mesh one.
//!
//! Until a fetch has bound it to a mesh, a session counts in each mesh that its key
//! belongs to, and those whose key belongs to none count together as one mesh.
//!
//! A closed session counts on, apart from the open ones, until the QUIC library has
//! let its connection go. It counts for whom its dial was let in: for the id that the
//! relay named, in each mesh that let it in then, whatever key the handshake finished
//! under and whatever mesh the session was bound to. A session under another key than
//! the relay named counts for the named id in this way from its start: open, it counts
//! toward the limits of its own key, which say nothing about that id. While too many
//! are left, a new dial is left unanswered before its handshake
//! ([`Sessions::have_room`]), and its dialer sends again by itself.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use proxenos_ipc::{LetIn, MeshId};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::slots::line_due;

/// Sessions of one machine in one mesh, as many as its relay connections
/// ([`crate::slots::ENDPOINT_MAX_CONNS`]). A seat holds one, and a few for a moment
/// when it comes back.
pub(crate) const MACHINE_SESSIONS: usize = 8;

/// Sessions of one mesh, as many as its relay connections
/// ([`crate::slots::MESH_MAX_CONNS`]).
pub(crate) const MESH_SESSIONS: usize = 512;

/// Sessions on the box, over all meshes.
pub(crate) const BOX_SESSIONS: usize = 2048;

/// Closed sessions of one machine in one mesh that are left when a new dial of its is
/// no longer answered.
pub(crate) const MACHINE_LEFT: usize = 8;

/// The same for one mesh.
pub(crate) const MESH_LEFT: usize = 64;

/// The same for the box, over all meshes. A mesh that has none left still gets in.
pub(crate) const BOX_LEFT: usize = 256;

/// The library is not asked more often than this what it still has: a look goes
/// through all that is left, and dials may come much faster than sessions.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// Bytes of large requests that one mesh's sessions read, and of directory answers
/// that they send, at the same time.
pub(crate) const MESH_EXCHANGE_ROOM: usize = 4 * 1024 * 1024;

/// The same for the box, over all meshes. It has to grow with the number of meshes
/// that a box serves.
pub(crate) const BOX_EXCHANGE_ROOM: usize = 32 * 1024 * 1024;

/// Whether the library still has a session's connection. Asked once the session is
/// closed or about to be.
pub(crate) type StillThere = Arc<dyn Fn() -> bool + Send + Sync>;

struct Entry {
    machine: MeshId,
    /// The meshes it counts in while it is open, by root key hash; one once it is
    /// bound.
    meshes: Vec<[u8; 32]>,
    /// Whom and where it counts for once it is left; under another key than the relay
    /// named, from its start.
    let_in: LetIn,
    /// One place for the machine's large requests and directory answers, shared by
    /// all its sessions.
    large: Arc<Semaphore>,
    /// Cancelled when a newer session took its place, or when it is over.
    ended: CancellationToken,
    still_there: StillThere,
}

impl Entry {
    /// Its handshake finished under another key than the relay named.
    fn under_another_key(&self) -> bool {
        self.machine != self.let_in.machine
    }
}

/// The open sessions, in the order in which they came, and what is left of others.
#[derive(Default)]
struct InOrder {
    next: u64,
    open: BTreeMap<u64, Entry>,
    left: Left,
}

/// The closed sessions that the library still has.
#[derive(Default)]
struct Left {
    all: BTreeMap<u64, Entry>,
    /// How many count in a mesh, and there for one machine: all of these, and the open
    /// ones under another key than the relay named.
    counts: HashMap<([u8; 32], Option<MeshId>), usize>,
    /// How many sessions `counts` holds.
    counted: usize,
    looked: Option<Instant>,
}

impl Left {
    fn count_one(&mut self, let_in: &LetIn) {
        self.counted += 1;
        for key in counted_as(let_in) {
            *self.counts.entry(key).or_default() += 1;
        }
    }

    fn insert(&mut self, nth: u64, one: Entry) {
        if !one.under_another_key() {
            self.count_one(&one.let_in);
        }
        self.all.insert(nth, one);
    }

    fn remove(&mut self, nth: u64) {
        let Some(one) = self.all.remove(&nth) else {
            return;
        };
        self.counted -= 1;
        for key in counted_as(&one.let_in) {
            if let Some(count) = self.counts.get_mut(&key) {
                *count -= 1;
                if *count == 0 {
                    self.counts.remove(&key);
                }
            }
        }
    }

    fn count(&self, mesh: [u8; 32], machine: Option<MeshId>) -> usize {
        self.counts.get(&(mesh, machine)).copied().unwrap_or(0)
    }

    /// See [`Sessions::have_room`].
    fn has_room(&self, dialer: Option<&LetIn>) -> bool {
        let box_has_room = self.all.len() < BOX_LEFT;
        let Some(LetIn { machine, meshes }) = dialer else {
            return box_has_room;
        };
        meshes.iter().any(|mesh| {
            let of_mesh = self.count(*mesh, None);
            self.count(*mesh, Some(*machine)) < MACHINE_LEFT
                && of_mesh < MESH_LEFT
                && (box_has_room || of_mesh == 0)
        })
    }
}

/// What one session counts as here: in each mesh, for the mesh and for its machine.
fn counted_as(let_in: &LetIn) -> impl Iterator<Item = ([u8; 32], Option<MeshId>)> {
    let machine = let_in.machine;
    let meshes = let_in.meshes.iter();
    meshes.flat_map(move |mesh| [(*mesh, None), (*mesh, Some(machine))])
}

/// The coordinator sessions of one box.
#[derive(Default)]
pub(crate) struct Sessions {
    in_order: Mutex<InOrder>,
    /// When the line on a full box was last written, and how many sessions made room
    /// since.
    full_line: Mutex<(u64, u64)>,
}

/// One session's place in the count. Dropped, it is one of those that are left.
pub(crate) struct Session {
    all: Arc<Sessions>,
    nth: u64,
    /// See [`Entry::large`].
    pub(crate) large: Arc<Semaphore>,
    /// Cancelled when the session has to end for a newer one.
    pub(crate) ended: CancellationToken,
}

impl Sessions {
    fn lock(&self) -> MutexGuard<'_, InOrder> {
        self.in_order.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a new dial may go on to its handshake: one that the relay named an
    /// endpoint for, by what is left of that machine, of its meshes and on the box; a
    /// direct one, which names nobody yet, by the box alone. A dial that several
    /// meshes let in needs room in one of them, so a mesh that lists another's
    /// machine takes nothing from it. What the dial leaves behind counts in each of them.
    pub(crate) fn have_room(
        &self,
        relay_named: Option<&MeshId>,
        meshes: impl FnOnce(&MeshId) -> Vec<[u8; 32]>,
    ) -> bool {
        // Asked for each dial, and mostly answered here: `meshes` walks every slot.
        if self.lock().left.counted < MACHINE_LEFT {
            return true;
        }
        let dialer = relay_named.map(|id| LetIn {
            machine: *id,
            meshes: meshes(id),
        });
        let room = || self.lock().left.has_room(dialer.as_ref());
        room() || (self.forget_gone() && room())
    }

    /// Forget the ones that the library has let go. `false`: it was asked just before.
    fn forget_gone(&self) -> bool {
        let left: Vec<_> = {
            let left = &mut self.lock().left;
            let now = Instant::now();
            if left
                .looked
                .is_some_and(|at| now.duration_since(at) < LOOK_EVERY)
            {
                return false;
            }
            left.looked = Some(now);
            let all = left.all.iter();
            all.map(|(nth, one)| (*nth, one.still_there.clone()))
                .collect()
        };
        // Without the lock: a look can hold a connection's last handle, and close it.
        let gone = left.into_iter().filter(|(_, still_there)| !still_there());
        let gone: Vec<_> = gone.map(|(nth, _)| nth).collect();
        let mut all = self.lock();
        for nth in gone {
            all.left.remove(nth);
        }
        true
    }

    /// Count a new session of `machine` in `meshes`, and end the ones that it is too
    /// many for. A direct dial was let in for nobody: what is left of it counts for the
    /// key that it finished under.
    pub(crate) fn enter(
        self: &Arc<Self>,
        machine: MeshId,
        meshes: Vec<[u8; 32]>,
        let_in: Option<LetIn>,
        still_there: StillThere,
    ) -> Session {
        self.forget_gone();
        let mut all = self.lock();
        let nth = all.next;
        all.next += 1;
        let mut others = all.open.values().chain(all.left.all.values());
        let same = others.find(|other| other.machine == machine);
        let large = same.map_or_else(|| Arc::new(Semaphore::new(1)), |other| other.large.clone());
        let ended = CancellationToken::new();
        let new = Entry {
            machine,
            let_in: let_in.unwrap_or_else(|| LetIn {
                machine,
                meshes: meshes.clone(),
            }),
            meshes,
            large: large.clone(),
            ended: ended.clone(),
            still_there,
        };
        if new.under_another_key() {
            all.left.count_one(&new.let_in);
        }
        all.open.insert(nth, new);
        self.make_room(all, nth);
        Session {
            all: self.clone(),
            nth,
            large,
            ended,
        }
    }

    /// See [`InOrder::make_room`]. The line on a full box is written once `all` is let
    /// go.
    fn make_room(&self, mut all: MutexGuard<'_, InOrder>, nth: u64) {
        let box_is_full = all.make_room(nth);
        drop(all);
        if box_is_full && let Some(count) = line_due(&self.full_line, crate::boot::now_unix()) {
            tracing::warn!(target: "agora", count, "coord_sessions_at_capacity");
        }
    }
}

impl InOrder {
    /// The open sessions that count in `mesh`.
    fn open_in(&self, mesh: &[u8; 32]) -> impl Iterator<Item = (u64, &Entry)> {
        let all = self.open.iter().map(|(nth, one)| (*nth, one));
        all.filter(move |(_, one)| one.meshes.contains(mesh))
    }

    /// Session `nth` is over: from now on it is one of those that are left.
    fn end(&mut self, nth: Option<u64>) {
        if let Some(nth) = nth
            && let Some(one) = self.open.remove(&nth)
        {
            one.ended.cancel();
            self.left.insert(nth, one);
        }
    }

    /// End the sessions that session `nth` is too many for: at most one for each limit
    /// it counts toward, since it came alone. Says whether one of them made room for
    /// the box.
    fn make_room(&mut self, nth: u64) -> bool {
        let Some(new) = self.open.get(&nth) else {
            return false;
        };
        let (machine, meshes) = (new.machine, new.meshes.clone());
        for mesh in &meshes {
            let of = |all: &Self, machine| -> Vec<u64> {
                let own = all.open_in(mesh).filter(|(_, one)| one.machine == machine);
                own.map(|(nth, _)| nth).collect()
            };
            let own = of(self, machine);
            if own.len() > MACHINE_SESSIONS {
                self.end(own.first().copied());
            }
            if self.open_in(mesh).count() > MESH_SESSIONS
                && let Some(busiest) = most_frequent(self.open_in(mesh).map(|(_, one)| one.machine))
            {
                self.end(of(self, busiest).first().copied());
                say_that_a_limit_ended_one("mesh");
            }
        }
        if self.open.len() > BOX_SESSIONS
            && let Some(busiest) = most_frequent(
                self.open
                    .values()
                    .flat_map(|one| one.meshes.iter().copied()),
            )
        {
            let oldest = self.open_in(&busiest).next().map(|(nth, _)| nth);
            self.end(oldest);
            say_that_a_limit_ended_one("box");
            return true;
        }
        false
    }
}

impl Session {
    /// It is bound to `mesh`, and counts there alone while it is open.
    pub(crate) fn bound(&self, mesh: [u8; 32]) {
        let mut all = self.all.lock();
        if let Some(own) = all.open.get_mut(&self.nth) {
            own.meshes = vec![mesh];
        }
        self.all.make_room(all, self.nth);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.all.lock().end(Some(self.nth));
    }
}

/// The key that comes most often; of several, the one that came first.
fn most_frequent<K: Eq + Hash + Copy>(keys: impl Iterator<Item = K>) -> Option<K> {
    let mut seen: HashMap<K, (usize, std::cmp::Reverse<usize>)> = HashMap::new();
    for (at, key) in keys.enumerate() {
        seen.entry(key).or_insert((0, std::cmp::Reverse(at))).0 += 1;
    }
    seen.into_iter()
        .max_by_key(|(_, often)| *often)
        .map(|(key, _)| key)
}

/// No machine and no mesh is named.
fn say_that_a_limit_ended_one(limit: &'static str) {
    tracing::debug!(target: "agora", limit, "coord_session_replaced");
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A machine's id, or a mesh's key.
    fn id(n: usize) -> [u8; 32] {
        let mut id = [0; 32];
        id[..8].copy_from_slice(&n.to_be_bytes());
        id
    }

    /// A session whose connection is gone as soon as it is closed.
    fn enter(all: &Arc<Sessions>, machine: MeshId, meshes: Vec<[u8; 32]>) -> Session {
        all.enter(machine, meshes, None, Arc::new(|| false))
    }

    /// `machines` with one session each in `mesh`, in this order.
    fn one_each(
        all: &Arc<Sessions>,
        mesh: usize,
        machines: std::ops::Range<usize>,
    ) -> Vec<Session> {
        machines
            .map(|machine| enter(all, id(machine), vec![id(mesh)]))
            .collect()
    }

    /// The places of the sessions that had to end.
    fn ended(sessions: &[Session]) -> Vec<usize> {
        let all = sessions.iter().enumerate();
        all.filter(|(_, one)| one.ended.is_cancelled())
            .map(|(at, _)| at)
            .collect()
    }

    /// The numbers as literals. Each of them was decided, so a change is a decision.
    #[test]
    fn the_decided_numbers() {
        use crate::slots::{ENDPOINT_MAX_CONNS, MAX_LIST_BYTES, MESH_MAX_CONNS};
        assert_eq!(
            (MACHINE_SESSIONS, MESH_SESSIONS, BOX_SESSIONS),
            (8, 512, 2048)
        );
        assert_eq!(
            (MACHINE_SESSIONS, MESH_SESSIONS),
            (ENDPOINT_MAX_CONNS, MESH_MAX_CONNS)
        );
        assert_eq!(
            (MESH_EXCHANGE_ROOM, BOX_EXCHANGE_ROOM),
            (4_194_304, 33_554_432),
            "MiB: 4, 32"
        );
        assert_eq!((MACHINE_LEFT, MESH_LEFT, BOX_LEFT), (8, 64, 256));
        const { assert!(MESH_EXCHANGE_ROOM >= 2 * MAX_LIST_BYTES) };
    }

    #[test]
    fn a_machine_s_ninth_session_ends_its_oldest() {
        let all = Arc::new(Sessions::default());
        let mut sessions = one_each(&all, 0, 1..2);
        for _ in 0..MACHINE_SESSIONS {
            sessions.push(enter(&all, id(7), vec![id(0)]));
        }
        assert!(ended(&sessions).is_empty(), "eight of one machine");
        sessions.push(enter(&all, id(7), vec![id(0)]));
        assert_eq!(
            ended(&sessions),
            [1],
            "its first, and not the other machine's"
        );
        // The one that ended counts no more, also before its task is gone.
        sessions.push(enter(&all, id(7), vec![id(0)]));
        assert_eq!(ended(&sessions), [1, 2]);
        // The same machine in another mesh has a count of its own there.
        sessions.push(enter(&all, id(7), vec![id(1)]));
        assert_eq!(ended(&sessions), [1, 2]);
    }

    #[test]
    fn a_full_mesh_makes_room_with_the_machine_that_holds_the_most() {
        let all = Arc::new(Sessions::default());
        let mut sessions = one_each(&all, 0, 0..MESH_SESSIONS - 3);
        sessions.extend((0..3).map(|_| enter(&all, id(9_000), vec![id(0)])));
        let elsewhere = one_each(&all, 1, 0..4);
        assert!(ended(&sessions).is_empty());
        let first_of_three = MESH_SESSIONS - 3;
        sessions.extend(one_each(&all, 0, 10_000..10_001));
        assert_eq!(ended(&sessions), [first_of_three]);
        sessions.extend(one_each(&all, 0, 10_001..10_002));
        assert_eq!(ended(&sessions), [first_of_three, first_of_three + 1]);
        // Now each machine holds one: the oldest goes, never the new one.
        sessions.extend(one_each(&all, 0, 10_002..10_003));
        assert_eq!(ended(&sessions), [0, first_of_three, first_of_three + 1]);
        assert!(ended(&elsewhere).is_empty(), "another mesh pays nothing");
    }

    #[test]
    fn a_full_box_makes_room_with_the_mesh_that_holds_the_most() {
        let all = Arc::new(Sessions::default());
        // Three meshes of 511, one of 512, and three sessions alone in theirs.
        let few = MESH_SESSIONS - 1;
        let mut smaller: Vec<_> = (0..3)
            .flat_map(|mesh| one_each(&all, mesh, 0..few))
            .collect();
        let most = one_each(&all, 3, 0..MESH_SESSIONS);
        smaller.extend((4..7).map(|mesh| enter(&all, id(0), vec![id(mesh)])));
        assert_eq!(all.lock().open.len(), BOX_SESSIONS);
        assert_eq!((ended(&most), ended(&smaller)), (vec![], vec![]));
        let newcomer = one_each(&all, 7, 0..1);
        assert_eq!(ended(&most), [0]);
        assert_eq!((ended(&smaller), ended(&newcomer)), (vec![], vec![]));
    }

    /// The relay's operator hears that the box is full, in one line for many and with
    /// no name. A mesh at its limit is no such line.
    #[test]
    fn a_full_box_is_said_once_in_the_journal() {
        let journal = tempfile::NamedTempFile::new().unwrap();
        let sink = journal.reopen().unwrap();
        let subscriber = crate::logging::subscriber(None, move || sink.try_clone().unwrap());
        let _guard = tracing::subscriber::set_default(subscriber);
        let said = || {
            let journal = std::fs::read_to_string(journal.path()).unwrap();
            journal.lines().map(str::to_string).collect::<Vec<_>>()
        };
        let all = Arc::new(Sessions::default());
        let mut sessions: Vec<_> = (0..3)
            .flat_map(|mesh| one_each(&all, mesh, 0..MESH_SESSIONS))
            .collect();
        sessions.extend(one_each(&all, 0, 9_000..9_001));
        assert_eq!(ended(&sessions).len(), 1, "a full mesh");
        assert_eq!(said(), [""; 0]);
        sessions.extend(one_each(&all, 3, 0..MESH_SESSIONS));
        sessions.extend(one_each(&all, 4, 0..3));
        let lines = said();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].ends_with("coord_sessions_at_capacity count=1"),
            "{lines:?}"
        );
        assert!(lines[0].contains("WARN"), "{lines:?}");
    }

    #[test]
    fn a_session_that_is_gone_gives_its_place_back() {
        let all = Arc::new(Sessions::default());
        let mut sessions: Vec<_> = (0..MACHINE_SESSIONS)
            .map(|_| enter(&all, id(7), vec![id(0)]))
            .collect();
        for _ in 0..3 {
            drop(sessions.remove(0));
            sessions.push(enter(&all, id(7), vec![id(0)]));
            assert!(ended(&sessions).is_empty());
        }
        drop(sessions);
        all.lock().left.looked = None;
        assert!(all.forget_gone());
        assert!(all.lock().is_empty());
    }

    impl InOrder {
        fn is_empty(&self) -> bool {
            let left = &self.left;
            self.open.is_empty() && (left.all.len(), left.counts.len(), left.counted) == (0, 0, 0)
        }
    }

    /// Closed sessions whose connections the library keeps until the test lets it let
    /// go of some.
    struct Kept {
        all: Arc<Sessions>,
        let_go: Arc<AtomicUsize>,
        closed: usize,
    }

    impl Kept {
        fn new() -> Self {
            Self {
                all: Arc::default(),
                let_go: Arc::default(),
                closed: 0,
            }
        }

        fn enter(&mut self, machine: usize, meshes: &[usize]) -> Session {
            self.enter_as((machine, meshes), (machine, meshes))
        }

        /// The relay named one machine, and the handshake finished as another.
        fn enter_as(&mut self, named: (usize, &[usize]), own: (usize, &[usize])) -> Session {
            let (let_go, nth) = (self.let_go.clone(), self.closed);
            self.closed += 1;
            let still_there = Arc::new(move || nth >= let_go.load(Ordering::Relaxed));
            let ids = |meshes: &[usize]| meshes.iter().copied().map(id).collect();
            let let_in = LetIn {
                machine: id(named.0),
                meshes: ids(named.1),
            };
            self.all
                .enter(id(own.0), ids(own.1), Some(let_in), still_there)
        }

        fn close(&mut self, machine: usize, meshes: &[usize]) {
            drop(self.enter(machine, meshes));
        }

        /// The library lets go of the oldest `n`, and is asked again at once.
        fn lets_go(&self, n: usize) {
            self.let_go.fetch_add(n, Ordering::Relaxed);
            self.all.lock().left.looked = None;
        }

        /// Whether a dial by relay from `machine` is answered.
        fn answers(&self, machine: usize, meshes: &[usize]) -> bool {
            let of = |_: &MeshId| meshes.iter().copied().map(id).collect();
            self.all.have_room(Some(&id(machine)), of)
        }

        fn answers_a_direct_dial(&self) -> bool {
            self.all.have_room(None, |_| panic!("it names nobody"))
        }
    }

    #[test]
    fn a_machine_with_eight_closed_sessions_left_waits_for_one_to_go() {
        let mut kept = Kept::new();
        for _ in 0..MACHINE_LEFT - 1 {
            kept.close(7, &[0]);
        }
        // Open ones are not of them, and one that has to end is.
        let mut open: Vec<_> = (0..MACHINE_SESSIONS).map(|_| kept.enter(7, &[0])).collect();
        assert!(kept.answers(7, &[0]));
        open.push(kept.enter(7, &[0]));
        assert_eq!(ended(&open), [0]);
        assert!(!kept.answers(7, &[0]));
        assert!(kept.answers(8, &[0]), "another machine of the mesh");
        assert!(kept.answers(7, &[1]), "the same machine in another mesh");
        assert!(kept.answers_a_direct_dial());
        kept.lets_go(1);
        assert!(kept.answers(7, &[0]));
        drop(open);
        assert!(
            !kept.answers(7, &[0]),
            "the end of an open one counts at once"
        );
    }

    #[test]
    fn a_mesh_that_closes_all_at_once_waits_and_another_does_not() {
        let mut kept = Kept::new();
        let whole_mesh: Vec<_> = (0..MESH_SESSIONS)
            .map(|nth| kept.enter(nth / MACHINE_SESSIONS, &[0]))
            .collect();
        drop(whole_mesh);
        assert!(!kept.answers(9_000, &[0]));
        assert!(!kept.answers_a_direct_dial(), "past the box's number");
        assert!(kept.answers(9_001, &[1]), "a mesh that has none left");
        kept.close(9_001, &[1]);
        assert!(!kept.answers(9_001, &[1]), "it has one left now");
        kept.lets_go(MESH_SESSIONS - MESH_LEFT);
        assert!(!kept.answers(9_000, &[0]));
        assert!(kept.answers(9_001, &[1]), "within the box's number");
        assert!(kept.answers_a_direct_dial());
        kept.lets_go(1);
        assert!(kept.answers(9_000, &[0]));
    }

    #[test]
    fn the_box_holds_every_mesh_that_has_some_left_to_its_number() {
        let mut kept = Kept::new();
        // Each below its own numbers.
        for nth in 0..BOX_LEFT - 1 {
            kept.close(nth, &[nth % 8]);
        }
        assert!(kept.answers(9_000, &[0]) && kept.answers_a_direct_dial());
        kept.close(9_001, &[7]);
        assert!(!kept.answers(9_000, &[0]) && !kept.answers_a_direct_dial());
        assert!(kept.answers(9_000, &[8]));
        kept.lets_go(1);
        assert!(kept.answers(9_000, &[0]) && kept.answers_a_direct_dial());
    }

    /// Binding narrows where an open session counts, not where it counts once it is left.
    #[test]
    fn what_is_left_counts_in_each_mesh_that_let_it_in_also_when_bound_to_one() {
        let mut kept = Kept::new();
        for _ in 0..MACHINE_LEFT {
            assert!(kept.answers(7, &[0, 1]));
            kept.enter(7, &[0, 1]).bound(id(1));
        }
        assert!(!kept.answers(7, &[0, 1]));
        assert!(!kept.answers(7, &[0]) && !kept.answers(7, &[1]));
        assert!(kept.answers(8, &[0, 1]), "another machine of both");
        assert!(kept.answers(7, &[0, 2]), "one of its meshes has room");
    }

    /// The relay names one machine, and the handshake finishes under another key.
    #[test]
    fn what_is_left_counts_for_the_machine_that_the_relay_named() {
        let mut kept = Kept::new();
        for _ in 0..MACHINE_LEFT {
            kept.enter_as((7, &[0]), (8, &[1])).bound(id(1));
        }
        assert!(!kept.answers(7, &[0]));
        assert!(kept.answers(8, &[1]), "whom no dial was let in for");
        // With other machines named, their mesh fills.
        for nth in MACHINE_LEFT..MESH_LEFT {
            assert!(kept.answers(9_000, &[0]));
            kept.enter_as((100 + nth, &[0]), (8, &[1])).bound(id(1));
        }
        assert!(!kept.answers(9_000, &[0]));
        // A direct dial names nobody: there its own key counts.
        let (mut direct, meshes) = (Vec::new(), vec![id(2)]);
        for _ in 0..MACHINE_LEFT {
            let one = kept
                .all
                .enter(id(9), meshes.clone(), None, Arc::new(|| true));
            direct.push(one);
        }
        assert!(kept.answers(9, &[2]));
        drop(direct);
        assert!(!kept.answers(9, &[2]));
    }

    /// Open, a session under another key counts toward no limit of the named machine's.
    /// So it counts as left from its start, and once.
    #[test]
    fn a_session_under_another_key_counts_for_the_named_machine_from_its_start() {
        let mut kept = Kept::new();
        let mut open = Vec::new();
        for nth in 0..MACHINE_LEFT {
            assert!(kept.answers(7, &[0]));
            open.push(kept.enter_as((7, &[0]), (100 + nth, &[1])));
        }
        assert!(ended(&open).is_empty(), "all of them are open");
        assert!(!kept.answers(7, &[0]));
        assert!(kept.answers(8, &[0]) && kept.answers(100, &[1]));
        let counted = || kept.all.lock().left.count(id(0), None);
        assert_eq!(counted(), MACHINE_LEFT);
        drop(open);
        assert_eq!(counted(), MACHINE_LEFT, "closed, each still counts once");
        assert!(!kept.answers(7, &[0]));
        kept.lets_go(MACHINE_LEFT);
        assert!(kept.answers(7, &[0]));
        assert!(kept.all.lock().is_empty());
    }

    /// Whichever of two meshes the dials of one finish in, the named one's number holds,
    /// also while all of them are open.
    #[test]
    fn a_mesh_s_dials_that_finish_in_two_meshes_fill_its_own_number() {
        let mut kept = Kept::new();
        let mut open = Vec::new();
        for nth in 0..MESH_LEFT {
            assert!(kept.answers(9_000, &[0]));
            open.push(kept.enter_as((nth, &[0]), (1_000 + nth, &[nth % 2])));
        }
        assert!(ended(&open).is_empty(), "all of them are open");
        assert!(!kept.answers(9_000, &[0]));
        assert!(kept.answers(9_001, &[1]), "the other mesh let none in");
        assert!(kept.answers_a_direct_dial(), "nothing is closed");
    }

    /// A mesh takes nothing from a machine of another that it lists too.
    #[test]
    fn a_mesh_at_its_number_does_not_keep_another_s_machine_out() {
        let mut kept = Kept::new();
        for nth in 0..BOX_LEFT {
            kept.close(100 + nth, &[1]);
        }
        assert!(!kept.answers(9_000, &[1]) && !kept.answers_a_direct_dial());
        assert!(
            kept.answers(7, &[0, 1]),
            "by its own mesh, also past the box's"
        );
    }

    /// However many dials are turned away, the library is asked once in a while, and a
    /// place that came back is found then.
    #[test]
    fn the_library_is_not_asked_for_each_dial() {
        let all = Arc::new(Sessions::default());
        let (asked, there) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(1)));
        for _ in 0..MACHINE_LEFT {
            let (asked, there) = (asked.clone(), there.clone());
            let still_there = move || {
                asked.fetch_add(1, Ordering::Relaxed);
                there.load(Ordering::Relaxed) == 1
            };
            drop(all.enter(id(7), vec![id(0)], None, Arc::new(still_there)));
        }
        let answers = || all.have_room(Some(&id(7)), |_| vec![id(0)]);
        let before = asked.load(Ordering::Relaxed);
        let began = Instant::now();
        for _ in 0..1_000 {
            assert!(!answers());
        }
        let looks = (asked.load(Ordering::Relaxed) - before) / MACHINE_LEFT;
        let most = began.elapsed().as_millis() / LOOK_EVERY.as_millis() + 1;
        assert!(looks as u128 <= most, "{looks} looks, at most {most}");
        there.store(0, Ordering::Relaxed);
        std::thread::sleep(LOOK_EVERY);
        assert!(answers());
    }

    /// Unbound sessions of keys that belong to no mesh fill one mesh's count
    /// together; bound, each counts in its own and there alone.
    #[test]
    fn a_session_counts_in_each_of_its_meshes_until_it_is_bound() {
        let all = Arc::new(Sessions::default());
        let nowhere = [0; 32];
        let mut strangers: Vec<_> = (0..MESH_SESSIONS)
            .map(|machine| enter(&all, id(machine), vec![nowhere]))
            .collect();
        strangers.push(enter(&all, id(9_000), vec![nowhere]));
        assert_eq!(ended(&strangers), [0]);
        strangers[1].bound(id(1));
        strangers.push(enter(&all, id(9_001), vec![nowhere]));
        assert_eq!(ended(&strangers), [0], "the bound one made room");

        // One machine that belongs to two meshes, with its eight in each.
        let both = || enter(&all, id(20_000), vec![id(2), id(3)]);
        let own: Vec<_> = (0..MACHINE_SESSIONS).map(|_| both()).collect();
        own[1].bound(id(3));
        let in_two = enter(&all, id(20_000), vec![id(2)]);
        assert!(ended(&own).is_empty(), "seven others count in mesh 2");
        let in_three = enter(&all, id(20_000), vec![id(3)]);
        assert_eq!(ended(&own), [0], "eight others count in mesh 3");
        assert!(!in_two.ended.is_cancelled() && !in_three.ended.is_cancelled());

        // Bound to a mesh that is full for its machine: that mesh's rule holds.
        let full: Vec<_> = (0..MACHINE_SESSIONS)
            .map(|_| enter(&all, id(30_000), vec![id(4)]))
            .collect();
        let late = enter(&all, id(30_000), vec![nowhere]);
        assert!(ended(&full).is_empty());
        late.bound(id(4));
        assert_eq!(ended(&full), [0]);
    }

    #[test]
    fn all_sessions_of_a_machine_share_its_one_place() {
        let all = Arc::new(Sessions::default());
        let (one, two) = (
            enter(&all, id(1), vec![id(0)]),
            enter(&all, id(1), vec![id(5)]),
        );
        let other = enter(&all, id(2), vec![id(0)]);
        let _held = one.large.try_acquire().unwrap();
        assert!(two.large.try_acquire().is_err());
        assert!(other.large.try_acquire().is_ok());
    }
}
