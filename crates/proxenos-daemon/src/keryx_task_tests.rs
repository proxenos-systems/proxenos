// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

use super::*;

use std::sync::RwLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use prost::Message as _;
use proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS;
use proxenos_mesh::KeryxHandler as _;
use proxenos_mesh::keryx::Heard;
use proxenos_mesh_cert::{
    AuthorizedSet, CapabilityKey, GRANT_SET_PROFILE_V1, MeshRoot, VerifiedGrantSet,
    verify_grant_set,
};
use proxenos_proto::ipc::{MemberSignedStateProto, SignedArtifactStateProto};
use tokio::sync::{mpsc, oneshot};

use crate::keryx::tests::{
    DAY, NOW, NeverSpends, audit_log, authorized, cert, endpoint, logged, plane_of,
};
use crate::keryx::{KernelKeryxHandler, Serves};

const EPOCH: u64 = 7;
const SEQ: u64 = 5;
const MARKER: &str = "peer\nMARKER";

fn uuid(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000000{n:02x}")
}

/// The seat `endpoint(this)` of a mesh of `members` seats, `endpoint(1)` and on, each
/// with a key; list [`EPOCH`] and set [`SEQ`] are in force.
struct Fleet {
    root: MeshRoot,
    keys: Vec<Option<Vec<u8>>>,
    membership: Arc<RwLock<AuthorizedSet>>,
    plane: Arc<GrantPlane>,
    states: Arc<SeatStates>,
    asked: Arc<Asked>,
}

impl Fleet {
    fn new(members: u8) -> Self {
        let root = MeshRoot::generate();
        let keys: Vec<_> = (0..members)
            .map(|_| Some(CapabilityKey::generate().public_bytes().to_vec()))
            .collect();
        Self::at(1, root, keys)
    }

    fn at(this: u8, root: MeshRoot, keys: Vec<Option<Vec<u8>>>) -> Self {
        let membership = Arc::new(RwLock::new(list(&root, EPOCH, &keys)));
        let plane = Arc::new(GrantPlane::new(
            Arc::new(NeverSpends),
            membership.clone(),
            endpoint(this),
            None,
            DEFAULT_MAX_SET_STALENESS_SECS,
            EnforcePosture::Off,
        ));
        let states = Arc::<SeatStates>::default();
        let fleet = Self {
            root,
            keys,
            membership,
            plane,
            asked: Arc::new(Asked::new(states.clone())),
            states,
        };
        fleet.install(SEQ);
        fleet
    }

    fn set(&self, seq: u64) -> VerifiedGrantSet {
        let set = self
            .root
            .sign_grant_set(GRANT_SET_PROFILE_V1, seq, NOW, None, None, vec![])
            .unwrap();
        verify_grant_set(&set, &self.root.root_public_sec1(), &uuid(1)).unwrap()
    }

    fn install(&self, seq: u64) {
        self.plane.install_if_greater(self.set(seq));
    }

    /// What a member says that has exactly what this seat has.
    fn state(&self) -> State {
        let list = self.plane.membership();
        let hashes = list.hashes().unwrap();
        let set = self.plane.installed();
        State {
            root_sha256: hashes.root.to_vec(),
            list: Some(artifact(EPOCH, &hashes.payload)),
            set: set.map(|set| artifact(set.seq(), &set.payload_sha256())),
            posture: keryx::Posture::On.into(),
            serves_ssh: Some(true),
            serves_ssh_agent: Some(false),
            serves_signed_state: Some(false),
        }
    }

    fn ended(&self, n: u8, how: Outcome) {
        let key = self.keys[usize::from(n) - 1].as_ref().unwrap();
        self.asked.ended(&self.plane, endpoint(n), key, how);
    }

    fn look(&self, connected: &[u8]) {
        let connected = connected.iter().map(|n| endpoint(*n)).collect();
        self.states
            .look(&self.plane.membership(), &connected, None, [false; 2]);
    }

    fn entry(&self, n: u8) -> MemberSignedStateProto {
        let mut members = self.states.members(&self.plane);
        members.retain(|member| member.device_uuid == uuid(n));
        members.pop().expect("the member has an entry")
    }
}

/// The seats `endpoint(1)` and on, with these keys; `None` is not in the list.
fn list(root: &MeshRoot, epoch: u64, keys: &[Option<Vec<u8>>]) -> AuthorizedSet {
    let certs: Vec<_> = keys
        .iter()
        .zip(1..)
        .filter_map(|(key, n)| Some(cert(root, endpoint(n), &uuid(n), key.clone()?, NOW)))
        .collect();
    let list = root.sign_snapshot(epoch, &certs, &[]).unwrap();
    authorized(&list.encode_to_vec(), root, NOW)
}

fn artifact(seq: u64, payload_sha256: &[u8]) -> Artifact {
    Artifact {
        standing: keryx::Standing::InForce.into(),
        seq: Some(seq),
        payload_sha256: payload_sha256.to_vec(),
        reason: String::new(),
    }
}

fn word(state: &str, seq: Option<u64>, reason: &str) -> Option<SignedArtifactStateProto> {
    Some(SignedArtifactStateProto {
        state: state.into(),
        seq,
        reason: reason.into(),
    })
}

/// Test 1. The word for each thing that a member can say, for its list and for its set.
#[test]
fn a_members_word_against_what_decides_here_table() {
    use keryx::Standing as Said;
    let fleet = Fleet::new(2);
    let same = fleet.state();
    type Slot = fn(&mut State) -> &mut Option<Artifact>;
    let slots: [(Slot, u64); 2] = [(|s| &mut s.list, EPOCH), (|s| &mut s.set, SEQ)];
    for (slot, own) in slots {
        let own_hash = slot(&mut same.clone()).clone().unwrap().payload_sha256;
        let other = vec![9; 32];
        let at = Some;
        for (what, standing, seq, hash, reason, connected, expected) in [
            (
                "the same",
                Said::InForce,
                own,
                &own_hash,
                "",
                true,
                word("in_force", at(own), ""),
            ),
            (
                "the same, away",
                Said::InForce,
                own,
                &own_hash,
                "",
                false,
                word("in_force", at(own), ""),
            ),
            (
                "stale",
                Said::Stale,
                own,
                &own_hash,
                "",
                true,
                word("stale", at(own), ""),
            ),
            (
                "not saved",
                Said::NotSaved,
                own,
                &own_hash,
                "",
                true,
                word("not_saved", at(own), ""),
            ),
            (
                "not saved, away",
                Said::NotSaved,
                own,
                &own_hash,
                "",
                false,
                word("not_confirmed", at(own), ""),
            ),
            (
                "lower",
                Said::InForce,
                own - 1,
                &other,
                "",
                true,
                word("older", at(own - 1), ""),
            ),
            (
                "lower and stale",
                Said::Stale,
                own - 1,
                &other,
                "",
                true,
                word("older", at(own - 1), ""),
            ),
            (
                "higher",
                Said::InForce,
                own + 1,
                &other,
                "",
                true,
                word("newer", at(own + 1), ""),
            ),
            (
                "higher, not saved",
                Said::NotSaved,
                own + 1,
                &other,
                "",
                true,
                word("not_saved", at(own + 1), ""),
            ),
            (
                "higher, not saved, away",
                Said::NotSaved,
                own + 1,
                &other,
                "",
                false,
                word("not_confirmed", at(own + 1), ""),
            ),
            (
                "lower, not saved",
                Said::NotSaved,
                own - 1,
                &other,
                "",
                true,
                word("older", at(own - 1), ""),
            ),
            (
                "the number, another content",
                Said::InForce,
                own,
                &other,
                "",
                true,
                word("conflict", at(own), ""),
            ),
            (
                "refused, a word of ours",
                Said::Refused,
                own,
                &own_hash,
                "zero_refresh_interval",
                true,
                word("refused", at(own), "zero_refresh_interval"),
            ),
            (
                "refused, a word of its own",
                Said::Refused,
                own,
                &own_hash,
                MARKER,
                true,
                word("refused", at(own), ""),
            ),
            (
                "waiting",
                Said::Waiting,
                own + 1,
                &other,
                MARKER,
                true,
                word("waiting", at(own + 1), ""),
            ),
        ] {
            let mut state = same.clone();
            *slot(&mut state) = Some(Artifact {
                standing: standing.into(),
                reason: reason.into(),
                ..artifact(seq, hash)
            });
            fleet.look(if connected { &[2] } else { &[] });
            fleet.ended(2, answered(&state));
            let entry = fleet.entry(2);
            let told = [entry.list, entry.set][usize::from(own == SEQ)].clone();
            assert_eq!(told, expected, "{what}, own number {own}");
        }

        // A number that this build does not know, and no artifact at all.
        for (standing, expected) in [
            (Some(99), word("not_confirmed", None, "")),
            (Some(0), word("not_confirmed", None, "")),
            (None, word("none", None, "")),
        ] {
            let mut state = same.clone();
            *slot(&mut state) = standing.map(|standing| Artifact {
                standing,
                ..artifact(own, &own_hash)
            });
            fleet.ended(2, answered(&state));
            let entry = fleet.entry(2);
            let told = [entry.list, entry.set][usize::from(own == SEQ)].clone();
            assert_eq!(told, expected, "standing {standing:?}, own number {own}");
        }

        // Not well formed is no answer at all.
        for artifact in [
            Artifact {
                seq: None,
                ..artifact(own, &own_hash)
            },
            artifact(own, &own_hash[1..]),
        ] {
            let mut state = same.clone();
            *slot(&mut state) = Some(artifact);
            assert_eq!(answered(&state), Outcome::Failed);
        }
    }
    let mut state = same.clone();
    state.root_sha256.pop();
    assert_eq!(answered(&state), Outcome::Failed);

    let mut state = same;
    state.root_sha256 = vec![9; 32];
    state.posture = 99;
    fleet.ended(2, answered(&state));
    let entry = fleet.entry(2);
    assert_eq!(entry.list, word("other_root", None, ""));
    assert_eq!(entry.set, word("other_root", None, ""));
    assert_eq!(entry.posture, "");
}

/// Test 1, this seat has no set in force: it waits, was refused or never came.
#[test]
fn a_member_against_a_seat_without_a_set() {
    let mut fleet = Fleet::new(2);
    let mut state = fleet.state();
    fleet.plane = plane_of(endpoint(1), fleet.plane.membership());
    fleet.ended(2, answered(&state));
    assert_eq!(fleet.entry(2).set, word("newer", Some(SEQ), ""));
    state.set = None;
    fleet.ended(2, answered(&state));
    assert_eq!(fleet.entry(2).set, None);
}

/// Test 2. The word follows what decides here, without a new answer.
#[test]
fn an_install_here_makes_the_others_older_at_once() {
    let fleet = Fleet::new(2);
    fleet.ended(2, answered(&fleet.state()));
    assert_eq!(fleet.entry(2).set, word("in_force", Some(SEQ), ""));
    fleet.install(SEQ + 1);
    assert_eq!(fleet.entry(2).set, word("older", Some(SEQ), ""));
}

/// The due members of one look, as numbers.
struct Clock {
    due: Due,
    start: Instant,
    own: Own,
    handed_over: [Option<[u8; 32]>; 2],
    connected: Vec<u8>,
    answers: HashMap<u8, u64>,
    again: HashMap<u8, Instant>,
    members: Vec<u8>,
}

impl Clock {
    fn new(this: u8, members: &[u8]) -> Self {
        Self {
            due: Due::new(endpoint(this)),
            start: Instant::now(),
            own: Own {
                files: [Some([1; 32]), None],
                takes_sets: true,
                gives_set: true,
            },
            handed_over: [None; 2],
            connected: vec![],
            answers: HashMap::new(),
            again: HashMap::new(),
            members: members.to_vec(),
        }
    }

    fn look(&mut self, secs: u64) -> Vec<u8> {
        let members: Vec<_> = self
            .members
            .iter()
            .map(|n| Member {
                peer: endpoint(*n),
                connected: self.connected.contains(n),
                answers: self.answers.get(n).copied().unwrap_or(0),
                again: self.again.get(n).copied(),
            })
            .collect();
        let now = self.start + Duration::from_secs(secs);
        let wait = Duration::from_secs(4);
        let due = self
            .due
            .look(now, self.own, &members, self.handed_over, wait);
        let due: Vec<_> = due.into_iter().map(|peer| peer[0]).collect();
        // As `Asked::tried`.
        self.again.retain(|n, at| !(due.contains(n) && *at <= now));
        due
    }

    fn ended(&mut self, secs: u64, n: u8, how: &Outcome) {
        let now = self.start + Duration::from_secs(secs);
        self.due.ended(now, &endpoint(n), Some(how));
    }

    /// The first second from `from` on at which `n` is due. It is under way then.
    fn next(&mut self, from: u64, n: u8) -> u64 {
        (from..from + 5000)
            .find(|secs| self.look(*secs).contains(&n))
            .expect("it is asked again")
    }
}

/// Test 3. Whose time has come.
#[tokio::test(start_paused = true)]
async fn who_is_asked_when() {
    // At once at the start; after a failure 30 s, doubling to ten minutes.
    let mut clock = Clock::new(1, &[2]);
    assert_eq!(clock.look(0), [2]);
    assert_eq!(clock.look(1), [0; 0], "it is under way");
    let mut at = 0;
    for pause in [30, 60, 120, 240, 480, 600, 600] {
        clock.ended(at, 2, &Outcome::Failed);
        let next = clock.next(at, 2);
        assert_eq!(next - at, pause);
        at = next;
    }
    // An install here ends the pause, for a try under way as well.
    clock.ended(at, 2, &Outcome::ProofRefused("expired"));
    clock.own.files[1] = Some([2; 32]);
    assert_eq!(clock.look(at + 1), [2]);
    clock.own.files[0] = Some([3; 32]);
    assert_eq!(clock.look(at + 2), [0; 0]);
    clock.ended(at + 3, 2, &Outcome::Failed);
    assert_eq!(clock.look(at + 4), [2]);
    at += 4;
    clock.ended(at, 2, &Outcome::OwnProofRefused(None));
    assert_eq!(clock.next(at, 2), at + 30, "the pause begins anew");

    // After an answer ten minutes, eleven for the seat with the higher id. One that does
    // not offer the protocol is asked as rarely.
    for (this, member, minutes) in [(1, 2, 10), (2, 1, 11)] {
        let mut clock = Clock::new(this, &[member]);
        assert_eq!(clock.look(0), [member]);
        clock.answers.insert(member, 1);
        clock.due.ended(clock.start, &endpoint(member), None);
        assert_eq!(clock.next(1, member), 1 + minutes * 60);
        clock.ended(1000, member, &Outcome::NotOffered);
        assert_eq!(clock.next(1000, member), 1000 + minutes * 60);
    }

    // A member that becomes connected is asked at once, but not again within 30 s of the
    // last try: one that comes and goes at every look is asked once in that time.
    let mut clock = Clock::new(1, &[2]);
    clock.look(0);
    clock.ended(0, 2, &Outcome::NotOffered);
    clock.connected = vec![2];
    assert_eq!(clock.look(100), [2]);
    let mut asked = 0;
    for secs in 100..400 {
        clock.ended(secs, 2, &Outcome::NotOffered);
        clock.connected = if secs % 2 == 0 { vec![2] } else { vec![] };
        asked += clock.look(secs).len();
    }
    assert_eq!(asked, 9);

    // A member that left is not asked; its try holds its place until it ends.
    let mut clock = Clock::new(1, &[2, 3, 4]);
    assert_eq!(clock.look(0).len(), 2);
    clock.members = vec![4];
    assert_eq!(clock.look(1), [0; 0]);
    clock.ended(1, 2, &Outcome::Failed);
    assert_eq!(clock.look(2), [4]);
}

/// Test 24. After a file that a member handed over the others are asked after one wait: a
/// second such file does not begin another. After any other change they are asked at once,
/// also when this seat can judge sets from now on.
#[tokio::test(start_paused = true)]
async fn a_file_from_a_member_brings_one_wait_before_the_others_are_asked() {
    let answered = |clock: &mut Clock, at: u64| {
        *clock.answers.entry(2).or_default() += 1;
        let now = clock.start + Duration::from_secs(at);
        clock.due.ended(now, &endpoint(2), None);
        assert_eq!(clock.look(at), [0; 0]);
    };
    let asked = || {
        let mut clock = Clock::new(1, &[2]);
        assert_eq!(clock.look(0), [2]);
        answered(&mut clock, 1);
        clock
    };
    // The rig's wait is 4 s.
    for file in [0, 1] {
        let mut clock = asked();
        clock.own.files[file] = Some([5; 32]);
        clock.handed_over[file] = Some([5; 32]);
        assert_eq!(clock.next(10, 2), 14, "file {file}");
        answered(&mut clock, 15);
        assert!(clock.next(16, 2) > 600, "file {file}: once");
    }
    // The list, and the set 2 s after it.
    let mut clock = asked();
    clock.own.files[0] = Some([5; 32]);
    clock.handed_over = [Some([5; 32]), Some([6; 32])];
    assert_eq!(clock.look(10), [0; 0]);
    clock.own.files[1] = Some([6; 32]);
    assert_eq!(clock.next(12, 2), 14, "one wait for both");

    // From this machine's own files, also right after one from a member.
    let mut clock = asked();
    clock.own.files[1] = Some([5; 32]);
    assert_eq!(clock.look(10), [2]);
    let mut clock = asked();
    clock.own.files[0] = Some([5; 32]);
    clock.handed_over[0] = Some([5; 32]);
    assert_eq!(clock.look(10), [0; 0]);
    clock.own.files[1] = Some([6; 32]);
    assert_eq!(clock.look(11), [2]);
    // Both at one look, one of them from a member.
    let mut clock = asked();
    clock.own.files = [Some([5; 32]), Some([6; 32])];
    clock.handed_over[0] = Some([5; 32]);
    assert_eq!(clock.look(10), [2]);

    // This run's first offer has ended.
    let mut clock = Clock::new(1, &[2]);
    clock.own.takes_sets = false;
    assert_eq!(clock.look(0), [2]);
    answered(&mut clock, 1);
    clock.own.takes_sets = true;
    assert_eq!(clock.look(10), [2]);
}

/// Test 23, the word. It stands where this seat's own list or set is the newer one and
/// too large to hand over, and nowhere else.
#[test]
fn too_large_replaces_older_and_none_table() {
    for (its, plain) in [
        (Some(SEQ - 1), "older"),
        (None, "none"),
        (Some(SEQ), "in_force"),
        (Some(SEQ + 1), "newer"),
    ] {
        let fleet = Fleet::new(2);
        let mut state = fleet.state();
        match (its, &mut state.set) {
            (Some(seq), Some(set)) => set.seq = Some(seq),
            _ => state.set = None,
        }
        fleet.ended(2, answered(&state));
        for (too_large, expected) in [
            ([false, false], plain),
            ([true, false], plain),
            (
                [false, true],
                match plain {
                    "older" | "none" => "too_large",
                    other => other,
                },
            ),
        ] {
            let members = &fleet.plane.membership();
            fleet
                .states
                .look(members, &[endpoint(2)].into(), None, too_large);
            let entry = fleet.entry(2);
            assert_eq!(entry.set, word(expected, its, ""), "{plain} {too_large:?}");
            assert_eq!(
                entry.list.unwrap().state,
                "in_force",
                "{plain} {too_large:?}"
            );
        }
    }
}

/// Test 7 of commit 6, the part of this task. A member that has a file which this seat
/// could not take is asked again at the time that the exchange named, once, whichever
/// side dialed; the word of a member that left is forgotten.
#[tokio::test(start_paused = true)]
async fn a_member_whose_file_was_not_taken_is_asked_again_at_its_time() {
    // This seat dialed: the word comes during the try, the answer with its end.
    let mut clock = Clock::new(1, &[2]);
    assert_eq!(clock.look(0), [2]);
    clock.again.insert(2, clock.start + Duration::from_secs(6));
    assert_eq!(clock.look(1), [0; 0]);
    clock.answers.insert(2, 1);
    clock.due.ended(clock.start, &endpoint(2), None);
    assert_eq!(clock.next(2, 2), 6);
    clock.answers.insert(2, 2);
    clock.due.ended(clock.start, &endpoint(2), None);
    assert_eq!(clock.next(7, 2), 7 + 600, "once");

    // The member dialed: its answer and the word come between two looks.
    let mut clock = Clock::new(1, &[2]);
    assert_eq!(clock.look(0), [2]);
    clock.answers.insert(2, 1);
    clock.due.ended(clock.start, &endpoint(2), None);
    assert_eq!(clock.look(1), [0; 0]);
    clock.answers.insert(2, 2);
    clock.again.insert(2, clock.start + Duration::from_secs(35));
    assert_eq!(clock.next(5, 2), 35);

    // An answer that comes before that time does not put it off: the difference is left.
    let mut clock = Clock::new(1, &[2]);
    assert_eq!(clock.look(0), [2]);
    clock.answers.insert(2, 1);
    clock.again.insert(2, clock.start + Duration::from_secs(35));
    clock.due.ended(clock.start, &endpoint(2), None);
    assert_eq!(clock.look(1), [0; 0]);
    clock.answers.insert(2, 2);
    assert_eq!(clock.next(10, 2), 35);
    clock.answers.insert(2, 3);
    clock.due.ended(clock.start, &endpoint(2), None);
    assert_eq!(clock.next(36, 2), 36 + 600, "once");

    // A word for a later time than this seat's own question leaves that as it is.
    let mut clock = Clock::new(1, &[2]);
    assert_eq!(clock.look(0), [2]);
    clock.answers.insert(2, 1);
    clock.due.ended(clock.start, &endpoint(2), None);
    assert_eq!(clock.look(1), [0; 0]);
    clock
        .again
        .insert(2, clock.start + Duration::from_secs(900));
    assert_eq!(clock.next(5, 2), 1 + 600);

    let fleet = Fleet::new(3);
    for n in [2, 3] {
        fleet.asked.ask_again(endpoint(n), Duration::from_secs(5));
    }
    let all = fleet.plane.membership();
    let at = Instant::now() + Duration::from_secs(5);
    assert_eq!(
        fleet.asked.again(&all),
        HashMap::from([(endpoint(2), at), (endpoint(3), at)])
    );
    let two = list(&fleet.root, EPOCH + 1, &fleet.keys[..2]);
    assert_eq!(fleet.asked.again(&two), HashMap::from([(endpoint(2), at)]));
    assert_eq!(fleet.asked.again(&all).len(), 1, "forgotten");
}

/// The times at which this seat asks its one member, from the start on, while `meanwhile`
/// runs; `ends` runs as each exchange ends.
async fn asked_at(
    fleet: &Fleet,
    ends: impl Fn() + Clone + Send + Sync + 'static,
    meanwhile: impl Future<Output = ()>,
) -> Vec<Duration> {
    let start = Instant::now();
    let times = Arc::new(Mutex::new(Vec::new()));
    let (state, seen, stop) = (fleet.state(), times.clone(), CancellationToken::new());
    let task = tokio::spawn(ask_members(
        fleet.plane.clone(),
        fleet.asked.clone(),
        true,
        || async { HashSet::from([endpoint(2)]) },
        || [false; 2],
        || false,
        move |_| {
            seen.lock().unwrap().push(start.elapsed());
            let (state, ends) = (state.clone(), ends.clone());
            async move {
                ends();
                Ok(state)
            }
        },
        stop.clone(),
    ));
    meanwhile.await;
    stop.cancel();
    task.await.unwrap();
    std::mem::take(&mut times.lock().unwrap())
}

/// An answer and the time to ask again come between two looks, after a look has seen that
/// time: the member is asked at the next one, and once.
#[tokio::test(start_paused = true)]
async fn a_time_that_comes_with_an_answer_between_two_looks_is_not_lost() {
    // The looks are at 0 s, 2 s, 4 s and so on.
    for (after, asked) in [(5, 8), (32, 36)] {
        let fleet = Fleet::new(2);
        let times = asked_at(&fleet, || {}, async {
            tokio::time::sleep(Duration::from_millis(2500)).await;
            let after = Duration::from_secs(after);
            fleet.asked.ask_again(endpoint(2), after);
            tokio::time::sleep(after - Duration::from_millis(300)).await;
            fleet.ended(2, answered(&fleet.state()));
            fleet.asked.ask_again(endpoint(2), after);
            tokio::time::sleep(AGAIN * 2).await;
        })
        .await;
        let asked = Duration::from_secs(asked);
        assert_eq!(times[..2], [Duration::ZERO, asked], "after {after} s");
        assert!(times[2] >= asked + AGAIN, "after {after} s: {times:?}");
    }
}

/// A member with whom a difference is always left, and that dials too, just before or just
/// after this seat's time has come: each pause that an exchange of this seat named has
/// passed before it asks the next time.
#[tokio::test(start_paused = true)]
async fn a_difference_that_stays_does_not_shorten_the_pauses() {
    for late in [false, true] {
        let fleet = Fleet::new(2);
        let named = Arc::new(Mutex::new(vec![]));
        // As the exchange's end has it: 32 s, then longer each time.
        let length = Arc::new(Mutex::new(Duration::from_secs(15)));
        let differs = {
            let asked = fleet.asked.clone();
            move || {
                let mut length = length.lock().unwrap();
                *length = (*length * 2).min(AGAIN);
                let after = *length + Duration::from_secs(2);
                asked.ask_again(endpoint(2), after);
                after
            }
        };
        let ends = {
            let (differs, named) = (differs.clone(), named.clone());
            move || named.lock().unwrap().push(differs())
        };
        let times = asked_at(&fleet, ends, async {
            let all = fleet.plane.membership();
            let until = Instant::now() + Duration::from_secs(DAY / 4);
            while Instant::now() < until {
                let at = fleet.asked.again(&all).get(&endpoint(2)).copied();
                let Some(at) = at.filter(|at| *at > Instant::now()) else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let by = Duration::from_millis(300);
                tokio::time::sleep_until(if late { at + by } else { at - by }).await;
                fleet.ended(2, answered(&fleet.state()));
                differs();
                tokio::time::sleep(by * 2).await;
            }
        })
        .await;
        let named = named.lock().unwrap();
        assert!(times.len() > 5, "INSTRUMENT: late {late}: {times:?}");
        for (n, pair) in times.windows(2).enumerate() {
            assert!(
                pair[1] - pair[0] >= named[n],
                "late {late}, try {n}: {times:?}, {named:?}"
            );
        }
    }
}

/// Test 15. A member that becomes connected while a try with it runs: that try may have
/// been a dial to where it no longer was, so its end does not bring the long pause.
#[tokio::test(start_paused = true)]
async fn a_connect_during_a_try_is_not_lost() {
    let connects_during_a_try = || {
        let mut clock = Clock::new(1, &[2]);
        assert_eq!(clock.look(0), [2]);
        for _ in 0..6 {
            clock.ended(0, 2, &Outcome::Failed);
        }
        assert_eq!(
            clock.next(0, 2),
            600,
            "INSTRUMENT: the pause is at its longest"
        );
        clock.connected = vec![2];
        assert_eq!(clock.look(602), [0; 0], "it is under way");
        clock
    };
    for how in [
        Outcome::Failed,
        Outcome::ProofRefused("expired"),
        Outcome::OwnProofRefused(None),
        Outcome::NotOffered,
    ] {
        let mut clock = connects_during_a_try();
        clock.ended(610, 2, &how);
        assert_eq!(clock.next(610, 2), 630, "{how:?}");
        let mut clock = connects_during_a_try();
        clock.ended(690, 2, &how);
        assert_eq!(clock.next(690, 2), 690, "{how:?}, a long try");
    }
    let mut clock = connects_during_a_try();
    clock.answers.insert(2, 1);
    clock.due.ended(clock.start, &endpoint(2), None);
    assert_eq!(clock.next(610, 2), 610 + 600, "it answered");

    // One that comes and goes is still asked once in 30 s.
    let mut clock = Clock::new(1, &[2]);
    let (mut asked, mut ends) = (0, None);
    for secs in 0..300 {
        clock.connected = if secs % 2 == 0 { vec![] } else { vec![2] };
        if ends == Some(secs) {
            clock.ended(secs, 2, &Outcome::Failed);
        }
        if !clock.look(secs).is_empty() {
            asked += 1;
            ends = Some(secs + 5);
        }
    }
    assert_eq!(asked, 10);
}

async fn handler(fleet: &Fleet, dir: &std::path::Path) -> KernelKeryxHandler {
    KernelKeryxHandler::new(
        fleet.plane.clone(),
        crate::grants::SetRecord::default(),
        proxenos_mesh::SavedList::default(),
        fleet.asked.clone(),
        audit_log(dir).await,
        fleet.plane.local_endpoint_id(),
        Serves {
            ssh: true,
            ssh_agent: false,
            signed_state: false,
        },
        mpsc::channel(1).0,
    )
}

/// Test 4. Two seats that ask each other for a day: one exchange in ten minutes serves
/// both, whichever of them dialed.
#[tokio::test]
async fn two_seats_share_their_exchanges() {
    let dirs = [(); 2].map(|()| tempfile::tempdir().unwrap());
    let one = Fleet::new(2);
    let two = Fleet::at(2, MeshRoot::generate(), one.keys.clone());
    *two.membership.write().unwrap() = one.plane.membership();
    let keys = [0, 1].map(|n| one.keys[n].clone().unwrap());
    let fleets = [one, two];
    let mut handlers = Vec::new();
    for (fleet, dir) in fleets.iter().zip(&dirs) {
        handlers.push(Arc::new(handler(fleet, dir.path()).await));
    }
    // Only now: a store does not open under a paused clock.
    tokio::time::pause();
    let count = Arc::new(AtomicUsize::new(0));
    let stop = CancellationToken::new();
    let mut tasks = JoinSet::new();
    for (this, other) in [(0, 1), (1, 0)] {
        let (state, theirs) = (fleets[this].state(), fleets[other].state());
        let (dialed, count, keys) = (handlers[other].clone(), count.clone(), keys.clone());
        tasks.spawn(ask_members(
            fleets[this].plane.clone(),
            fleets[this].asked.clone(),
            true,
            move || async move { HashSet::from([endpoint(other as u8 + 1)]) },
            || [false; 2],
            || false,
            move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                let (dialed, state, theirs) = (dialed.clone(), state.clone(), theirs.clone());
                let key = keys[this].clone();
                async move {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    dialed
                        .heard(endpoint(this as u8 + 1), &key, Heard::State(state))
                        .await;
                    Ok(theirs)
                }
            },
            stop.clone(),
        ));
    }
    tokio::time::sleep(Duration::from_secs(DAY)).await;
    let count = count.load(Ordering::SeqCst);
    assert!((138..=146).contains(&count), "{count} exchanges in a day");
    stop.cancel();
    while tasks.join_next().await.is_some() {}
}

/// Test 5. What a member says on a connection that it dialed counts, and so does what it
/// proves there.
#[tokio::test]
async fn an_exchange_that_the_member_dialed_counts() {
    let dir = tempfile::tempdir().unwrap();
    let fleet = Fleet::new(3);
    let handler = handler(&fleet, dir.path()).await;
    let key = |n: usize| fleet.keys[n - 1].clone().unwrap();
    handler
        .heard(endpoint(2), &key(2), Heard::State(fleet.state()))
        .await;
    assert_eq!(fleet.states.answers(&endpoint(2)), 1);
    let entry = fleet.entry(2);
    assert_eq!(entry.set, word("in_force", Some(SEQ), ""));
    assert!(entry.last_exchange_at_unix.is_some());
    assert_eq!(entry.posture, "on");

    handler
        .heard(endpoint(3), &key(3), Heard::Refused(Some("expired")))
        .await;
    assert_eq!(fleet.entry(3).set, word("not_confirmed", None, "expired"));
    let list = fleet.plane.membership();
    let judged = handler.judge(endpoint(3), list, Default::default()).await;
    let reason = judged.unwrap_err();
    assert_eq!(fleet.entry(3).set, word("proof_refused", None, reason));
}

/// Test 6. An answer counts for the member and the key that gave it.
#[test]
fn an_answer_goes_with_the_member_and_its_key() {
    for look in [false, true] {
        let fleet = Fleet::new(3);
        for n in [2, 3] {
            fleet.ended(n, answered(&fleet.state()));
        }
        let mut keys = fleet.keys.clone();
        keys[1] = Some(CapabilityKey::generate().public_bytes().to_vec());
        keys.pop();
        *fleet.membership.write().unwrap() = list(&fleet.root, EPOCH + 1, &keys);
        if look {
            fleet.look(&[2, 3]);
            assert_eq!(fleet.states.answers(&endpoint(2)), 0);
        }
        let members = fleet.states.members(&fleet.plane);
        let [entry] = &members[..] else {
            panic!("the third seat left: {members:?}");
        };
        assert_eq!(entry.set, word("not_confirmed", None, ""), "look {look}");
        assert_eq!(entry.last_exchange_at_unix, None);
    }
}

/// Test 14. A refused proof hides the member's answer until it answers after a good one.
/// Nothing else that a try can end with proves its key.
#[test]
fn a_refused_proof_lasts_until_the_next_answer() {
    let mut fleet = Fleet::new(2);
    for end in [
        Outcome::Failed,
        Outcome::NotOffered,
        Outcome::OwnProofRefused(Some("not_yet_valid")),
    ] {
        fleet.ended(2, answered(&fleet.state()));
        assert_eq!(fleet.entry(2).set, word("in_force", Some(SEQ), ""));
        fleet.ended(2, Outcome::ProofRefused("expired"));
        for end in [Outcome::ProofRefused("expired"), end] {
            fleet.ended(2, end.clone());
            let entry = fleet.entry(2);
            assert_eq!(
                entry.list,
                word("proof_refused", None, "expired"),
                "{end:?}"
            );
            assert_eq!(entry.set, word("proof_refused", None, "expired"), "{end:?}");
            assert_eq!(entry.posture, "", "{end:?}");
        }
    }
    fleet.ended(2, answered(&fleet.state()));
    assert_eq!(fleet.entry(2).list, word("in_force", Some(EPOCH), ""));
    assert_eq!(fleet.entry(2).set, word("in_force", Some(SEQ), ""));

    fleet.ended(2, Outcome::ProofRefused("expired"));
    fleet.keys[1] = Some(CapabilityKey::generate().public_bytes().to_vec());
    *fleet.membership.write().unwrap() = list(&fleet.root, EPOCH + 1, &fleet.keys);
    fleet.ended(2, Outcome::Failed);
    assert_eq!(fleet.entry(2).set, word("not_confirmed", None, ""));
}

type Answers = Arc<Mutex<HashMap<String, oneshot::Sender<Result<State, KeryxError>>>>>;

/// Test 7. Four at a time of the connected and two of the others, each a count of its
/// own, and a place is free again however a try ends.
#[tokio::test(start_paused = true)]
async fn the_places_are_bounded_and_come_back() {
    let fleet = Fleet::new(15);
    let connected: HashSet<_> = (2..=8).map(endpoint).collect();
    let under_way = Answers::default();
    let stop = CancellationToken::new();
    let task = tokio::spawn(ask_members(
        fleet.plane.clone(),
        fleet.asked.clone(),
        true,
        move || {
            let connected = connected.clone();
            async move { connected }
        },
        || [false; 2],
        || false,
        {
            let under_way = under_way.clone();
            move |peer| {
                let (ends, answer) = oneshot::channel();
                under_way.lock().unwrap().insert(peer, ends);
                async move { answer.await.expect("the test answers") }
            }
        },
        stop.clone(),
    ));
    let names = |under_way: &Answers| {
        let mut names: Vec<_> = under_way.lock().unwrap().keys().cloned().collect();
        names.sort();
        names
    };
    let looks = || tokio::time::sleep(LOOK * 2);
    looks().await;
    let first: Vec<_> = [2, 3, 4, 5, 9, 10].map(uuid).into();
    assert_eq!(names(&under_way), first);
    looks().await;
    assert_eq!(names(&under_way), first, "all places are taken");

    let gone = |text: &str| Err(MeshCallError::Unreachable(text.to_owned()).into());
    let ends: [(u8, Result<State, KeryxError>, u8); 5] = [
        (2, Ok(fleet.state()), 6),
        (3, Err(KeryxError::Refused(None)), 7),
        (9, gone("no route"), 11),
        (10, gone("the exchange timed out"), 12),
        (4, Err(KeryxError::NotAdmitted), 8),
    ];
    for (n, how, next) in ends {
        let ends = under_way.lock().unwrap().remove(&uuid(n)).unwrap();
        ends.send(how).unwrap();
        looks().await;
        let now = names(&under_way);
        assert!(now.contains(&uuid(next)), "after {n}: {now:?}");
        assert_eq!(now.len(), 6, "after {n}: {now:?}");
    }

    stop.cancel();
    task.await.unwrap();
    for (peer, ends) in under_way.lock().unwrap().drain() {
        assert!(ends.is_closed(), "the try with {peer} ended with proxd");
    }
}

/// Test 8. No text of an error or of a state goes on: every variant, those with text
/// filled with a line break and a marker.
#[tokio::test]
async fn no_text_of_an_exchange_goes_anywhere() {
    let text = || MARKER.to_owned();
    let with_text = [
        MeshCallError::NoCapabilityKey {
            path: text().into(),
        },
        MeshCallError::UnknownPeer(text()),
        MeshCallError::Mint("MARKER"),
        MeshCallError::Unreachable(text()),
        MeshCallError::Refused(text()),
        MeshCallError::Protocol(text()),
    ];
    for error in &with_text {
        assert!(error.to_string().contains("MARKER"), "INSTRUMENT: {error}");
    }
    let fleet = Fleet::new(2);
    let mut state = fleet.state();
    for artifact in [&mut state.list, &mut state.set] {
        let artifact = artifact.as_mut().unwrap();
        artifact.standing = keryx::Standing::Refused.into();
        artifact.reason = text();
    }
    let ends: Vec<Result<State, KeryxError>> = with_text
        .into_iter()
        .chain([
            MeshCallError::SelfNotInSet,
            MeshCallError::SupervisorStopped,
        ])
        .map(|error| Err(error.into()))
        .chain([
            Err(KeryxError::NotOffered),
            Err(KeryxError::Refused(None)),
            Err(KeryxError::Refused(Some("expired"))),
            Err(KeryxError::ProofRefused("expired")),
            Err(KeryxError::NotAdmitted),
            Ok(state),
        ])
        .collect();
    let count = ends.len();
    let (log, _guard) = logged();
    for end in ends {
        let what = format!("{end:?}");
        fleet.ended(2, outcome(end));
        let entry = format!("{:?}", fleet.entry(2));
        assert!(!entry.contains("MARKER"), "{what}: {entry}");
    }
    let lines = std::fs::read_to_string(log.path()).unwrap();
    let ours = lines.matches("keryx exchange ended").count();
    assert_eq!(ours, count, "{lines}");
    assert!(!lines.contains("MARKER"), "{lines}");
}

/// Test 10. A refused proof of this seat's own: one WARN for each reason in an hour,
/// however many members refuse it, and it takes no earlier answer away.
#[tokio::test(start_paused = true)]
async fn this_seats_own_refused_proof_is_told_once_an_hour() {
    let fleet = Fleet::new(4);
    let (log, _guard) = logged();
    let warns = || {
        let lines = std::fs::read_to_string(log.path()).unwrap();
        lines.lines().filter(|line| line.contains("WARN")).count()
    };
    let refused = |n, reason| fleet.ended(n, Outcome::OwnProofRefused(reason));
    fleet.ended(4, answered(&fleet.state()));
    let answered_at = fleet.entry(4).last_exchange_at_unix;
    for n in [2, 3, 4] {
        refused(n, Some("expired"));
    }
    assert_eq!(warns(), 1);
    assert_eq!(fleet.entry(2).set, word("not_confirmed", None, "expired"));
    assert_eq!(fleet.entry(2).list, word("not_confirmed", None, "expired"));
    assert_eq!(fleet.entry(4).set, word("in_force", Some(SEQ), ""));
    assert_eq!(fleet.entry(4).last_exchange_at_unix, answered_at);
    // Two reasons in turn, for just under an hour and then past it.
    for _ in 0..59 {
        refused(2, Some("not_yet_valid"));
        refused(2, Some("expired"));
        tokio::time::advance(Duration::from_secs(60)).await;
    }
    assert_eq!(warns(), 2);
    tokio::time::advance(Duration::from_secs(60)).await;
    refused(2, Some("not_yet_valid"));
    refused(2, Some("expired"));
    assert_eq!(warns(), 4);
    refused(2, None);
    assert_eq!(warns(), 5);
    assert_eq!(fleet.entry(2).set, word("not_confirmed", None, ""));
}

/// Test 10, a seat that cannot make a proof asks nobody and says why.
#[tokio::test(start_paused = true)]
async fn a_seat_without_a_proof_asks_nobody() {
    for (has_key, listed, reason) in [
        (false, true, "issuer_has_no_capability_key"),
        (true, false, "unknown_issuer"),
    ] {
        let fleet = Fleet::new(3);
        if !listed {
            let mut keys = fleet.keys.clone();
            keys[0] = None;
            *fleet.membership.write().unwrap() = list(&fleet.root, EPOCH + 1, &keys);
        }
        let stop = CancellationToken::new();
        let task = tokio::spawn(ask_members(
            fleet.plane.clone(),
            fleet.asked.clone(),
            has_key,
            || async { HashSet::new() },
            || [false; 2],
            || false,
            |peer| async move { panic!("asked {peer}") },
            stop.clone(),
        ));
        tokio::time::sleep(Duration::from_secs(DAY / 24)).await;
        assert_eq!(fleet.entry(2).set, word("not_confirmed", None, reason));
        stop.cancel();
        task.await.unwrap();
    }
}

/// A member without a capability key gets no revocation this way, and that is shown. It is
/// never asked.
#[tokio::test(start_paused = true)]
async fn a_keyless_member_is_shown_and_not_asked() {
    let mut keys = Fleet::new(3).keys;
    keys[1] = Some(vec![]);
    let fleet = Fleet::at(1, MeshRoot::generate(), keys);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let stop = CancellationToken::new();
    let task = tokio::spawn(ask_members(
        fleet.plane.clone(),
        fleet.asked.clone(),
        true,
        || async { HashSet::new() },
        || [false; 2],
        || false,
        {
            let asked = asked.clone();
            move |peer| {
                asked.lock().unwrap().push(peer);
                async { Err(KeryxError::NotOffered) }
            }
        },
        stop.clone(),
    ));
    tokio::time::sleep(LOOK * 2).await;
    assert_eq!(*asked.lock().unwrap(), [uuid(3)]);
    let reason = "issuer_has_no_capability_key";
    assert_eq!(fleet.entry(2).set, word("proof_refused", None, reason));
    stop.cancel();
    task.await.unwrap();
}

/// A member that had not saved its new list or set when it answered is asked again after
/// 30 s, once for the same files, whichever side dialed; also if it was to be asked again
/// a moment ago for another cause, and again for the next file.
#[tokio::test(start_paused = true)]
async fn a_member_that_had_not_saved_is_asked_again_once() {
    for of_list in [true, false] {
        let fleet = Fleet::new(2);
        let all = fleet.plane.membership();
        let mut state = fleet.state();
        fleet.ended(2, answered(&state));
        assert_eq!(fleet.asked.again(&all), HashMap::new(), "it has saved both");
        fleet.asked.ask_again(endpoint(2), Duration::from_secs(5));
        tokio::time::advance(Duration::from_secs(6)).await;

        let file = if of_list {
            &mut state.list
        } else {
            &mut state.set
        };
        file.as_mut()
            .unwrap()
            .set_standing(keryx::Standing::NotSaved);
        fleet.ended(2, answered(&state));
        let first = HashMap::from([(endpoint(2), Instant::now() + PAUSE)]);
        assert_eq!(fleet.asked.again(&all), first, "list {of_list}");
        for _ in 0..2 {
            tokio::time::advance(PAUSE).await;
            fleet.ended(2, answered(&state));
            assert_eq!(fleet.asked.again(&all), first, "it lasts: list {of_list}");
        }
        tokio::time::advance(AGAIN).await;
        fleet.ended(2, answered(&state));
        assert_eq!(fleet.asked.again(&all), first, "for hours: list {of_list}");
        // Nothing that the member says begins it anew: not that it has saved the file
        // meanwhile, and not a file that is not in force here.
        let not_saved = |state: &mut State, hash: Option<Vec<u8>>| {
            let file = if of_list {
                &mut state.list
            } else {
                &mut state.set
            };
            let file = file.as_mut().unwrap();
            file.set_standing(keryx::Standing::NotSaved);
            file.payload_sha256 = hash.unwrap_or_else(|| file.payload_sha256.clone());
        };
        fleet.ended(2, answered(&fleet.state()));
        fleet.ended(2, answered(&state));
        assert_eq!(fleet.asked.again(&all), first, "in turn: list {of_list}");
        not_saved(&mut state, Some(vec![9; 32]));
        fleet.ended(2, answered(&state));
        assert_eq!(fleet.asked.again(&all), first, "invented: list {of_list}");
        // A file that comes into force here later counts from then on, also if the member
        // named it before.
        let new_list = list(&fleet.root, EPOCH + 1, &fleet.keys);
        let new_set = fleet.set(SEQ + 1);
        let new = if of_list {
            new_list.hashes().unwrap().payload
        } else {
            new_set.payload_sha256()
        };
        not_saved(&mut state, Some(new.to_vec()));
        fleet.ended(2, answered(&state));
        assert_eq!(
            fleet.asked.again(&all),
            first,
            "not here yet: list {of_list}"
        );
        if of_list {
            *fleet.membership.write().unwrap() = new_list;
        } else {
            fleet.plane.install_if_greater(new_set);
        }
        let mut state = fleet.state();
        not_saved(&mut state, None);
        fleet.ended(2, answered(&state));
        let next = HashMap::from([(endpoint(2), Instant::now() + PAUSE)]);
        assert_eq!(
            fleet.asked.again(&all),
            next,
            "a new file here: list {of_list}"
        );
    }
}

/// The asking task gives the warnings: about machines that have not confirmed, or, on a
/// seat that can prove nothing itself, the one about this seat.
#[tokio::test(start_paused = true)]
async fn the_task_warns_about_who_has_not_confirmed() {
    for has_key in [true, false] {
        let fleet = Fleet::new(4);
        let (log, _guard) = logged();
        let answer = fleet.state();
        let stop = CancellationToken::new();
        let task = tokio::spawn(ask_members(
            fleet.plane.clone(),
            fleet.asked.clone(),
            has_key,
            || async { HashSet::from([endpoint(2), endpoint(4)]) },
            || [false; 2],
            || false,
            move |peer| {
                let answer = answer.clone();
                async move {
                    if peer == uuid(4) {
                        return Ok(answer);
                    }
                    Err(MeshCallError::Unreachable(MARKER.into()).into())
                }
            },
            stop.clone(),
        ));
        let warned = || {
            let lines = std::fs::read_to_string(log.path()).unwrap();
            let warned: Vec<_> = (2..=4)
                .map(|n| {
                    let peer = format!("peer=\"{}\"", uuid(n));
                    let of = |line: &&str| line.contains(" WARN ") && line.contains(&peer);
                    lines.lines().filter(of).count()
                })
                .collect();
            let own = "WARN mesh: this machine cannot ask";
            (warned, lines.matches(own).count())
        };
        let expected = |members: [usize; 3]| match has_key {
            true => (members.to_vec(), 0),
            false => (vec![0, 0, 0], 1),
        };
        tokio::time::sleep(Duration::from_secs(3600 - 60)).await;
        assert_eq!(warned(), (vec![0, 0, 0], 0), "key {has_key}");
        tokio::time::sleep(Duration::from_secs(180)).await;
        // The fourth machine confirmed and is quiet.
        assert_eq!(warned(), expected([2, 0, 0]), "key {has_key}");
        tokio::time::sleep(Duration::from_secs(DAY)).await;
        assert_eq!(warned(), expected([2, 2, 0]), "key {has_key}");
        stop.cancel();
        task.await.unwrap();
    }
}

/// Test 11. An old build is suspected only of a member that is connected.
#[test]
fn an_older_build_is_suspected_only_while_connected() {
    let fleet = Fleet::new(2);
    fleet.ended(2, Outcome::NotOffered);
    for (connected, suspected) in [(&[2][..], true), (&[], false)] {
        fleet.look(connected);
        let entry = fleet.entry(2);
        assert_eq!(
            (entry.connected, entry.older_build_suspected),
            (suspected, suspected)
        );
        assert_eq!(entry.set, word("not_confirmed", None, ""));
    }
    fleet.look(&[2]);
    fleet.ended(2, Outcome::Failed);
    assert!(!fleet.entry(2).older_build_suspected);
}

/// A member that no longer offers the protocol may have gone back to an older build with
/// older files. What it said before confirms nothing from then on, also after another
/// failure and after its connection has ended, until it answers again.
#[test]
fn a_member_that_no_longer_offers_the_protocol_confirms_nothing() {
    for connected in [&[2][..], &[]] {
        for then in [None, Some(Outcome::Failed)] {
            let at = format!("connected {connected:?}, then {then:?}");
            let fleet = Fleet::new(2);
            fleet.look(&[2]);
            fleet.ended(2, answered(&fleet.state()));
            let before = fleet.entry(2);
            assert_eq!(before.set, word("in_force", Some(SEQ), ""), "INSTRUMENT");
            fleet.ended(2, Outcome::NotOffered);
            if let Some(then) = then {
                fleet.ended(2, then);
            }
            fleet.look(connected);
            let entry = fleet.entry(2);
            assert_eq!(entry.list, word("not_confirmed", None, ""), "{at}");
            assert_eq!(entry.set, word("not_confirmed", None, ""), "{at}");
            assert_eq!(entry.posture, "", "{at}");
            let serves = (
                entry.serves_ssh,
                entry.serves_ssh_agent,
                entry.serves_signed_state,
            );
            assert_eq!(serves, (None, None, None), "{at}");
            assert!(entry.last_exchange_at_unix.is_some(), "{at}");
            assert_eq!(entry.last_exchange_at_unix, before.last_exchange_at_unix);

            // The clock of the warnings runs for both files.
            let (start, own) = (Instant::now(), [Some(EPOCH), Some(SEQ)]);
            let mut warnings = Warnings::default();
            let mut look = |after| {
                let members = fleet.states.members(&fleet.plane);
                warnings.look(start + after, own, &members, false).len()
            };
            assert_eq!(look(Duration::ZERO), 0, "{at}");
            assert_eq!(look(Duration::from_secs(DAY + 60)), 2, "{at}");

            fleet.ended(2, answered(&fleet.state()));
            assert_eq!(fleet.entry(2).set, word("in_force", Some(SEQ), ""), "{at}");
            assert_eq!(fleet.entry(2).posture, "on", "{at}");
        }
    }
}

/// What a member had not saved may be gone when it is back: the answer from before does not
/// come back with its connection, only with a new answer.
#[test]
fn what_was_not_saved_does_not_come_back_with_the_connection() {
    let fleet = Fleet::new(2);
    let mut state = fleet.state();
    state
        .set
        .as_mut()
        .unwrap()
        .set_standing(keryx::Standing::NotSaved);
    fleet.look(&[2]);
    fleet.ended(2, answered(&state));
    assert_eq!(fleet.entry(2).set, word("not_saved", Some(SEQ), ""));
    for connected in [&[][..], &[2]] {
        fleet.look(connected);
        let entry = fleet.entry(2);
        assert_eq!(entry.set, word("not_confirmed", None, ""), "{connected:?}");
        assert_eq!(
            entry.list,
            word("in_force", Some(EPOCH), ""),
            "it was saved"
        );
    }
    fleet.ended(2, answered(&state));
    assert_eq!(fleet.entry(2).set, word("not_saved", Some(SEQ), ""));
}

/// The end of a try that began under a member's old key changes nothing of what the member
/// said under its new one, and does not put off the next question.
#[tokio::test(start_paused = true)]
async fn an_end_under_an_old_key_changes_nothing() {
    let fleet = Fleet::new(2);
    let old = fleet.keys[1].clone().unwrap();
    let new = CapabilityKey::generate().public_bytes().to_vec();
    let keys = [fleet.keys[0].clone(), Some(new.clone())];
    *fleet.membership.write().unwrap() = list(&fleet.root, EPOCH + 1, &keys);
    let ends = |key: &[u8], how| fleet.asked.ended(&fleet.plane, endpoint(2), key, how);
    // The first answer under the new key may come before the task's next look.
    for looked in [false, true] {
        if looked {
            fleet.look(&[2]);
        }
        ends(&new, answered(&fleet.state()));
        for how in [
            Outcome::Failed,
            Outcome::ProofRefused("expired"),
            answered(&State::default()),
        ] {
            ends(&old, how);
            let entry = fleet.entry(2);
            assert_eq!(entry.set, word("in_force", Some(SEQ), ""), "{looked}");
        }
    }

    // Fewer answers than before: the member has another key, and is asked, not left alone.
    let mut clock = Clock::new(1, &[2]);
    clock.answers.insert(2, 3);
    assert_eq!(clock.look(0), [2]);
    clock.ended(1, 2, &Outcome::Failed);
    clock.answers.insert(2, 0);
    assert_eq!(clock.next(2, 2), 31, "its own pause, not 600 s");
}

/// P1. While this seat's set waits for a poll of the list's file nobody is asked, for 10 s
/// at most; when it can be given, everybody is, at once.
#[tokio::test(start_paused = true)]
async fn a_new_set_is_asked_about_when_it_can_be_given() {
    let fleet = Fleet::new(3);
    let waits = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let start = Instant::now();
    let stop = CancellationToken::new();
    let task = tokio::spawn(ask_members(
        fleet.plane.clone(),
        fleet.asked.clone(),
        true,
        || async { HashSet::from([endpoint(2), endpoint(3)]) },
        || [false; 2],
        {
            let waits = waits.clone();
            move || waits.load(Ordering::SeqCst)
        },
        {
            let (asked, answer) = (asked.clone(), fleet.state());
            move |_| {
                asked.lock().unwrap().push(start.elapsed().as_secs());
                let answer = answer.clone();
                async move { Ok(answer) }
            }
        },
        stop.clone(),
    ));
    let sleep = |secs| tokio::time::sleep(Duration::from_secs(secs));
    let took = || std::mem::take(&mut *asked.lock().unwrap());
    sleep(1).await;
    assert_eq!(took(), [0, 0]);
    // A list and a set, copied together; the poll comes 5 s later.
    waits.store(true, Ordering::SeqCst);
    fleet.install(SEQ + 1);
    sleep(5).await;
    assert_eq!(took(), [0; 0]);
    waits.store(false, Ordering::SeqCst);
    sleep(2).await;
    assert_eq!(took().len(), 2);
    // The list's file cannot be read: a new list must not wait for it for ever.
    waits.store(true, Ordering::SeqCst);
    fleet.install(SEQ + 2);
    sleep(10).await;
    assert_eq!(took(), [0; 0]);
    sleep(3).await;
    assert_eq!(took().len(), 2, "after 10 s");
    sleep(60).await;
    assert_eq!(took(), [0; 0]);
    waits.store(false, Ordering::SeqCst);
    sleep(2).await;
    assert_eq!(
        took().len(),
        2,
        "it can be read, and that counts as a change"
    );
    stop.cancel();
    task.await.unwrap();
}

/// A set waits until the poll came after its own time, and until that time was told.
#[test]
fn a_set_waits_for_its_time_and_for_a_poll_after_it() {
    let fleet = Fleet::new(2);
    let sets = crate::grants::SetRecord::default();
    let waits = |polled: bool| set_waits(&fleet.plane, &sets, |_| polled);
    assert!(waits(true), "the install has not told it yet");
    let set = fleet.plane.installed().unwrap();
    sets.set_in_force(keryx::SetToGive {
        bytes: Arc::from([0_u8; 1]),
        seq: set.seq(),
        payload_sha256: set.payload_sha256(),
        installed_at: Some(Instant::now()),
    });
    assert!(waits(false) && !waits(true));
    fleet.install(SEQ + 1);
    assert!(waits(true), "what was told is of the set before");
}

/// A certificate that has expired, or a list that names no key for this seat: the cause is
/// here, so this seat is what a person is told to look at, and nobody is asked.
#[tokio::test(start_paused = true)]
async fn a_seat_that_can_prove_nothing_says_so_itself() {
    let now = crate::grants::now_unix();
    let fleet = Fleet::new(2);
    let listed = |issued: u64, own_key: Vec<u8>| {
        let keys = [own_key, fleet.keys[1].clone().unwrap()];
        let certs: Vec<_> = (1..=2)
            .zip(keys)
            .map(|(n, key)| cert(&fleet.root, endpoint(n), &uuid(n), key, issued))
            .collect();
        let list = fleet.root.sign_snapshot(EPOCH + 1, &certs, &[]).unwrap();
        authorized(&list.encode_to_vec(), &fleet.root, issued)
    };
    let own = fleet.keys[0].clone().unwrap();
    for (list, reason) in [
        (listed(now - 31 * DAY, own), "unknown_issuer"),
        (listed(now, vec![]), "issuer_has_no_capability_key"),
    ] {
        *fleet.membership.write().unwrap() = list;
        let stop = CancellationToken::new();
        let task = tokio::spawn(ask_members(
            fleet.plane.clone(),
            fleet.asked.clone(),
            true,
            || async { HashSet::new() },
            || [false; 2],
            || false,
            |peer| async move { panic!("asked {peer}") },
            stop.clone(),
        ));
        tokio::time::sleep(LOOK * 3).await;
        assert_eq!(fleet.entry(2).set, word("not_confirmed", None, reason));
        stop.cancel();
        task.await.unwrap();
    }
}

/// A seat that can take sets from now on asks everybody at once: what it was told before,
/// it could not use.
#[tokio::test(start_paused = true)]
async fn a_seat_asks_again_when_it_can_take_sets() {
    let fleet = Fleet::new(2);
    let asked = Arc::new(AtomicUsize::new(0));
    let stop = CancellationToken::new();
    let task = tokio::spawn(ask_members(
        fleet.plane.clone(),
        fleet.asked.clone(),
        true,
        || async { HashSet::from([endpoint(2)]) },
        || [false; 2],
        || false,
        {
            let (asked, answer) = (asked.clone(), fleet.state());
            move |_| {
                asked.fetch_add(1, Ordering::SeqCst);
                let answer = answer.clone();
                async move { Ok(answer) }
            }
        },
        stop.clone(),
    ));
    tokio::time::sleep(LOOK * 10).await;
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    fleet.plane.open_to_peers(None);
    tokio::time::sleep(LOOK * 2).await;
    assert_eq!(asked.load(Ordering::SeqCst), 2);
    stop.cancel();
    task.await.unwrap();
}
