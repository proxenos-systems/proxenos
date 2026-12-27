// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Who takes a signed file from whom on `proxenos/keryx/1`, and what this seat keeps
//! for it: the one place for taking, the places for giving, and for each member the
//! pause after a bad file. No network here: the steps are in [`super`].

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::atomic::{self, AtomicU64};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use prost::Message as _;
use proxenos_ipc::MeshId;
use proxenos_mesh_cert::{AuthorizedSet, SignedSnapshot, SnapshotHashes};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::time::Instant;

use super::{Artifact, KeryxHandler, Standing, State};
use crate::carrier::Gated;
use crate::supervisor::{Event, InstalledSnapshot};

/// The largest frame that carries a file.
pub(super) const MAX_GIFT_FRAME_LEN: usize = 8 * 1024 * 1024;

/// The largest file: the frame's own fields need the rest.
const MAX_GIFT_LEN: usize = MAX_GIFT_FRAME_LEN - 64;

/// Files that a seat gives at a time, of all members together: each is in memory twice.
const GIFTS: usize = 4;

/// When to ask a member again whose file could not be taken because this seat was
/// taking another.
const PLACE_TAKEN: Duration = Duration::from_secs(5);

/// The first pause after a bad file, a broken transfer or a member's `Pass`. Each next
/// one is twice as long, up to [`PAUSE_MAX`].
const PAUSE: Duration = Duration::from_secs(30);
const PAUSE_MAX: Duration = Duration::from_secs(600);

/// How long nothing is taken from a member after its `Pass`, whichever side dials. It
/// does not grow: an honest member may pass several times and then have a revocation.
const PASSED: Duration = PAUSE;

/// How long a file that a member did not take is not given to it again.
const NOT_TAKEN: Duration = Duration::from_secs(3600);

/// What can be handed over. Numbers append-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ::prost::Enumeration)]
#[repr(i32)]
pub(crate) enum File {
    /// A number this build does not know.
    Unspecified = 0,
    /// The member list.
    List = 1,
    /// The grant set.
    Set = 2,
}

/// One end of an exchange, as each seat sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Here,
    There,
}

/// Which side takes `file` from the other, by what the two said and by nothing else:
/// both sides work it out from the same two states, so neither has to guess. `None` =
/// nobody: the numbers are the same, or the side with the higher one does not give.
pub(super) fn taker(file: File, here: &State, there: &State) -> Option<Side> {
    let said = |state: &State| match file {
        File::List => Some(state.list.clone()),
        File::Set => Some(state.set.clone()),
        File::Unspecified => None,
    };
    let (ours, theirs) = (said(here)?, said(there)?);
    let malformed = |said: &Option<Artifact>| said.as_ref().is_some_and(|a| a.seq.is_none());
    if here.root_sha256.is_empty()
        || here.root_sha256 != there.root_sha256
        || malformed(&ours)
        || malformed(&theirs)
    {
        return None;
    }
    let number = |said: &Option<Artifact>| said.as_ref().and_then(|a| a.seq);
    // One that waits or was refused there is no file to hand on.
    let gives = |state: &State, said: &Option<Artifact>| {
        let has = said.as_ref().is_some_and(|a| {
            matches!(
                a.standing(),
                Standing::InForce | Standing::Stale | Standing::NotSaved
            )
        });
        has && state.serves_signed_state == Some(true)
    };
    match number(&ours).cmp(&number(&theirs)) {
        Ordering::Less => gives(there, &theirs).then_some(Side::Here),
        Ordering::Greater => gives(here, &ours).then_some(Side::There),
        Ordering::Equal => None,
    }
}

/// The payload hash of the list a seat says it has; empty = none.
pub(super) fn list_hash(state: &State) -> &[u8] {
    let list = state.list.as_ref();
    list.map_or(&[], |list| list.payload_sha256.as_slice())
}

/// A pause that grows while its cause goes on.
#[derive(Clone, Copy)]
struct Pause {
    until: Instant,
    length: Duration,
}

fn longer(length: Duration) -> Duration {
    (length * 2).clamp(PAUSE, PAUSE_MAX)
}

/// A file that a member did not take, and what it had then.
struct NotTaken {
    file: [u8; 32],
    its_list: Vec<u8>,
    at: Instant,
}

/// What this seat remembers of one member. By its endpoint id, so that a new connection
/// changes nothing.
#[derive(Default)]
struct Memory {
    /// After a bad file or a broken transfer. Only a good file from this member ends it:
    /// one that came from elsewhere says nothing about this member.
    bad: Option<Pause>,
    /// Since it last gave nothing: until this seat asks it again by itself.
    passed: Option<Pause>,
    not_taken: Option<NotTaken>,
}

/// The places and the memory of the hand-over, one for the whole seat.
pub(crate) struct Shares {
    taking: Arc<Semaphore>,
    giving: Arc<Semaphore>,
    members: Mutex<HashMap<MeshId, Memory>>,
}

impl Default for Shares {
    fn default() -> Self {
        Self {
            taking: Arc::new(Semaphore::new(1)),
            giving: Arc::new(Semaphore::new(GIFTS)),
            members: Mutex::default(),
        }
    }
}

impl Shares {
    fn members(&self) -> MutexGuard<'_, HashMap<MeshId, Memory>> {
        self.members.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The seat's one place to take a file, or how long to leave `peer` alone.
    pub(super) fn place(&self, peer: &MeshId) -> Result<OwnedSemaphorePermit, Duration> {
        let now = Instant::now();
        let paused = self.members().get(peer).and_then(|member| {
            let bad = member.bad.filter(|pause| now < pause.until);
            let passed = member.passed;
            bad.or(passed.filter(|pause| now + pause.length < pause.until + PASSED))
        });
        if let Some(pause) = paused {
            return Err(pause.until - now);
        }
        let place = self.taking.clone().try_acquire_owned();
        place.map_err(|_| PLACE_TAKEN)
    }

    fn bad(&self, peer: MeshId) -> Duration {
        let mut members = self.members();
        let member = members.entry(peer).or_default();
        let length = longer(member.bad.map_or(Duration::ZERO, |pause| pause.length));
        let until = Instant::now() + length;
        member.bad = Some(Pause { until, length });
        length
    }

    fn good(&self, peer: MeshId) {
        if let Some(member) = self.members().get_mut(&peer) {
            member.bad = None;
        }
    }

    fn passed(&self, peer: MeshId) -> Duration {
        let mut members = self.members();
        let member = members.entry(peer).or_default();
        let length = longer(member.passed.map_or(Duration::ZERO, |pause| pause.length));
        let until = Instant::now() + length;
        member.passed = Some(Pause { until, length });
        length
    }

    fn gave(&self, peer: MeshId) {
        if let Some(member) = self.members().get_mut(&peer) {
            member.passed = None;
        }
    }

    /// `peer` still had `its_list` after it was given `file`.
    pub(super) fn not_taken(&self, peer: MeshId, file: [u8; 32], its_list: Vec<u8>) {
        self.members().entry(peer).or_default().not_taken = Some(NotTaken {
            file,
            its_list,
            at: Instant::now(),
        });
    }

    fn is_not_taken(&self, peer: &MeshId, file: [u8; 32], its_list: &[u8]) -> bool {
        let members = self.members();
        let last = members.get(peer).and_then(|m| m.not_taken.as_ref());
        last.is_some_and(|last| {
            last.file == file && last.its_list == its_list && last.at.elapsed() < NOT_TAKEN
        })
    }

    /// Forget the members that left.
    pub(crate) fn retain(&self, set: &AuthorizedSet) {
        self.members().retain(|peer, _| set.contains(peer));
    }
}

/// A file under way to this seat, with the seat's one place for it. It goes with the
/// file to the gate, so the place is free only after the verdict. Dropped before that,
/// the transfer broke off, and the member is left alone for a while.
pub(crate) struct Transfer {
    handler: Gated<dyn KeryxHandler>,
    shares: Arc<Shares>,
    /// The number that the member said its list has.
    said: u64,
    open: bool,
    _place: OwnedSemaphorePermit,
}

/// What the gate says of the member that handed a file over.
pub(crate) enum Verdict {
    /// Installed, or it is what this seat has.
    Good,
    /// The root signed it, and this seat has no use for it: no fault of the member's.
    NoUse,
    /// The root did not sign it, it is no list at all, or its number is lower than the
    /// one that the member said.
    Bad,
}

impl Transfer {
    pub(super) fn new(
        place: OwnedSemaphorePermit,
        handler: Gated<dyn KeryxHandler>,
        shares: Arc<Shares>,
        said: u64,
    ) -> Self {
        Self {
            handler,
            shares,
            said,
            open: true,
            _place: place,
        }
    }

    pub(crate) fn peer(&self) -> MeshId {
        self.handler.peer()
    }

    pub(crate) fn said(&self) -> u64 {
        self.said
    }

    /// The member has nothing to give now.
    pub(super) fn passed(mut self) {
        self.open = false;
        self.handler.ask_again(self.shares.passed(self.peer()));
    }

    /// It ended for a cause that says nothing about the member.
    pub(crate) fn left(mut self) {
        self.open = false;
    }

    pub(crate) fn judged(mut self, verdict: Verdict) {
        self.shares.gave(self.peer());
        match verdict {
            Verdict::Good => self.shares.good(self.peer()),
            Verdict::NoUse => {}
            Verdict::Bad => return,
        }
        self.open = false;
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        if self.open {
            self.handler.ask_again(self.shares.bad(self.peer()));
        }
    }
}

/// A file to give, with one of the places for it.
pub(super) struct Gift {
    pub(super) bytes: Vec<u8>,
    pub(super) payload_sha256: [u8; 32],
    pub(super) place: OwnedSemaphorePermit,
}

/// What an exchange needs of the seat that it runs on.
#[derive(Clone)]
pub(crate) struct Seat {
    pub(crate) loop_tx: mpsc::Sender<Event>,
    pub(crate) authorized: Arc<RwLock<AuthorizedSet>>,
    pub(crate) installed: Arc<RwLock<InstalledSnapshot>>,
    pub(crate) shares: Arc<Shares>,
    /// The highest epoch of a list that the root signed and this seat's gate refused.
    pub(crate) refused_list: Arc<AtomicU64>,
}

impl Seat {
    /// The list in force for `peer`, which has `its_list`. `None` = not now: no place,
    /// too large, the member did not take this one a short time ago, or an install is
    /// just changing it.
    pub(super) fn gift(&self, peer: &MeshId, its_list: &[u8]) -> Option<Gift> {
        let place = self.shares.giving.clone().try_acquire_owned().ok()?;
        let set = self.authorized.read();
        let payload_sha256 = set.ok()?.hashes()?.payload;
        if self.shares.is_not_taken(peer, payload_sha256, its_list) {
            return None;
        }
        let bytes = self.installed.read().ok()?.bytes.clone()?;
        let signed = SignedSnapshot::decode(bytes.as_slice()).ok()?;
        let in_force = SnapshotHashes::payload_of(&signed) == payload_sha256;
        (in_force && bytes.len() <= MAX_GIFT_LEN).then_some(Gift {
            bytes,
            payload_sha256,
            place,
        })
    }

    /// Whether the root has signed a newer list than the one in force here, as far as
    /// this seat has seen it itself. A number that a peer only claims never counts: one
    /// false number would stop this seat for good.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the hand-over of the grant set asks it")
    )]
    pub(crate) fn behind(&self) -> bool {
        let set = self.authorized.read();
        let in_force = set.unwrap_or_else(PoisonError::into_inner).epoch();
        self.refused_list.load(atomic::Ordering::SeqCst) > in_force
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use proxenos_mesh_cert::{CapabilityKey, CertPayload, MeshRoot, VerifierPolicy};

    use super::*;

    /// List `epoch` of a new root, whose members are `members`, each with a new
    /// capability key: its bytes, and the set that they install.
    pub(crate) fn list(epoch: u64, members: &[MeshId]) -> (Vec<u8>, AuthorizedSet) {
        let root = MeshRoot::generate();
        let certs: Vec<_> = members
            .iter()
            .zip(1..)
            .map(|(peer, n): (_, u8)| {
                let payload = CertPayload {
                    endpoint_id: peer.to_vec(),
                    device_uuid: format!("00000000-0000-4000-8000-0000000000{n:02x}"),
                    user_id: "u".into(),
                    role: "member".into(),
                    chain_depth: 1,
                    not_after_unix: crate::supervisor::now_unix() + 86_400,
                    capability_pubkey: CapabilityKey::generate().public_bytes().to_vec(),
                    ..Default::default()
                };
                root.mint(payload).unwrap()
            })
            .collect();
        let signed = root.sign_snapshot(epoch, &certs, &[]).unwrap();
        let set = AuthorizedSet::from_snapshot(
            &signed,
            &root.root_public_sec1(),
            crate::supervisor::now_unix(),
            VerifierPolicy::AllowDevSoftware,
        );
        (signed.encode_to_vec(), set.unwrap())
    }

    /// A field that this build's signed list does not have.
    #[derive(Clone, PartialEq, ::prost::Message)]
    struct Unknown {
        #[prost(bytes = "vec", tag = "15")]
        filler: Vec<u8>,
    }

    /// `list`, longer by a field that this build does not know, so that it has `len`
    /// bytes. Its signature is as good as before.
    pub(crate) fn padded(list: &[u8], len: usize) -> Vec<u8> {
        // The field's tag and its length take five bytes.
        let filler = vec![0; len - list.len() - 5];
        let padded = [list, &Unknown { filler }.encode_to_vec()].concat();
        assert_eq!(padded.len(), len, "INSTRUMENT: the file's length");
        padded
    }

    impl Seat {
        /// The bytes of the file that `peer` would be given, if it has no list.
        pub(crate) fn given_to(&self, peer: &MeshId) -> Option<Vec<u8>> {
            self.gift(peer, &[]).map(|gift| gift.bytes)
        }
    }

    impl Shares {
        /// The seat's place is free.
        pub(crate) fn is_free(&self) -> bool {
            self.taking.available_permits() == 1
        }

        /// How long `peer` is still left alone.
        pub(crate) fn pause_of(&self, peer: &MeshId) -> Option<Duration> {
            let pause = self.members().get(peer)?.bad?;
            Some(pause.until.saturating_duration_since(Instant::now()))
        }

        pub(crate) fn remembers(&self, peer: &MeshId) -> bool {
            self.members().contains_key(peer)
        }

        /// A file under way from the peer of `handler`, which said the number `said`, as
        /// an exchange makes it.
        pub(crate) fn transfer(
            self: &Arc<Self>,
            handler: Gated<dyn KeryxHandler>,
            said: u64,
        ) -> Transfer {
            let place = self.taking.clone().try_acquire_owned();
            Transfer::new(
                place.expect("the place is free"),
                handler,
                self.clone(),
                said,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEER: MeshId = [9; 32];
    const OTHER: MeshId = [8; 32];

    /// What a seat has of one file: how it stands there, and its number.
    type Has = Option<(Standing, u64)>;

    fn state(file: File, has: Has) -> State {
        let artifact = has.map(|(standing, seq)| Artifact {
            standing: standing.into(),
            seq: Some(seq),
            payload_sha256: vec![7; 32],
            reason: String::new(),
        });
        let mut state = State {
            root_sha256: vec![6; 32],
            serves_signed_state: Some(true),
            ..Default::default()
        };
        match file {
            File::List => state.list = artifact,
            File::Set => state.set = artifact,
            File::Unspecified => {}
        }
        state
    }

    fn other(side: Option<Side>) -> Option<Side> {
        side.map(|side| match side {
            Side::Here => Side::There,
            Side::There => Side::Here,
        })
    }

    /// Test 1. Whose turn it is, for either file: each row from both sides, which must
    /// name the same one; then every pair of states there is.
    #[test]
    fn both_sides_name_the_same_taker_table() {
        use Standing::*;
        for file in [File::List, File::Set] {
            for (ours, theirs, expected) in [
                (None, None, None),
                (None, Some((InForce, 6)), Some(Side::Here)),
                (Some((InForce, 5)), Some((InForce, 6)), Some(Side::Here)),
                (Some((InForce, 5)), Some((Stale, 6)), Some(Side::Here)),
                (Some((InForce, 5)), Some((NotSaved, 6)), Some(Side::Here)),
                (Some((InForce, 5)), Some((Refused, 6)), None),
                (Some((InForce, 5)), Some((Waiting, 6)), None),
                (Some((InForce, 5)), Some((Unspecified, 6)), None),
                (None, Some((Refused, 6)), None),
                (Some((Stale, 5)), Some((InForce, 6)), Some(Side::Here)),
                (Some((NotSaved, 5)), Some((InForce, 6)), Some(Side::Here)),
                (Some((Refused, 5)), Some((InForce, 6)), Some(Side::Here)),
                (Some((Waiting, 5)), Some((InForce, 6)), Some(Side::Here)),
                // The same number, whatever is in it: a conflict too.
                (Some((InForce, 6)), Some((InForce, 6)), None),
                (Some((Refused, 6)), Some((InForce, 6)), None),
            ] {
                let at = format!("{file:?} {ours:?} {theirs:?}");
                let (here, there) = (state(file, ours), state(file, theirs));
                assert_eq!(taker(file, &here, &there), expected, "{at}");
                assert_eq!(taker(file, &there, &here), other(expected), "{at}, back");
                if expected.is_none() {
                    continue;
                }
                // The setting of the side that would give decides, not the other's.
                for setting in [Some(false), None] {
                    let mut off = there.clone();
                    off.serves_signed_state = setting;
                    assert_eq!(taker(file, &here, &off), None, "{at} {setting:?}");
                    let mut off = here.clone();
                    off.serves_signed_state = setting;
                    assert_eq!(taker(file, &off, &there), expected, "{at} {setting:?}");
                }
                let mut foreign = there.clone();
                foreign.root_sha256 = vec![5; 32];
                assert_eq!(taker(file, &here, &foreign), None, "{at}: another root");
                let (mut a, mut b) = (here.clone(), there.clone());
                (a.root_sha256, b.root_sha256) = (vec![], vec![]);
                assert_eq!(taker(file, &a, &b), None, "{at}: no root");
                let mut unnumbered = there.clone();
                let artifacts = [&mut unnumbered.list, &mut unnumbered.set];
                for artifact in artifacts.into_iter().flatten() {
                    artifact.seq = None;
                }
                assert_eq!(taker(file, &here, &unnumbered), None, "{at}: no number");
                assert_eq!(taker(File::Unspecified, &here, &there), None, "{at}");
            }

            let standings = [Unspecified, InForce, Stale, NotSaved, Refused, Waiting];
            let has: Vec<Has> = standings
                .into_iter()
                .flat_map(|standing| [5, 6].map(|seq| Some((standing, seq))))
                .chain([None])
                .collect();
            let mut states = Vec::new();
            for has in has {
                for setting in [None, Some(false), Some(true)] {
                    for root in [6, 5] {
                        let mut state = state(file, has);
                        state.serves_signed_state = setting;
                        state.root_sha256 = vec![root; 32];
                        states.push(state);
                    }
                }
            }
            for a in &states {
                for b in &states {
                    let named = taker(file, a, b);
                    assert_eq!(taker(file, b, a), other(named), "{a:?} {b:?}");
                }
            }
        }
    }

    /// Test 8, without its row on an install from elsewhere, which is in the
    /// supervisor's tests. A pause grows while a member's files are bad, is that
    /// member's alone, and ends with a good one. Giving goes on through it.
    #[tokio::test(start_paused = true)]
    async fn a_pause_grows_until_a_good_file_and_does_not_stop_giving() {
        let (bytes, set) = testing::list(7, &[PEER, OTHER]);
        let seat = seat(bytes, set);
        let shares = &seat.shares;
        for secs in [30, 60, 120, 240, 480, 600, 600] {
            assert_eq!(shares.bad(PEER), Duration::from_secs(secs));
            assert_eq!(shares.place(&PEER).err(), Some(Duration::from_secs(secs)));
            assert!(shares.place(&OTHER).is_ok(), "another member's is its own");
            tokio::time::sleep(Duration::from_secs(secs - 1)).await;
            assert_eq!(shares.place(&PEER).err(), Some(Duration::from_secs(1)));
            assert!(seat.gift(&PEER, &[]).is_some(), "it is still given to");
            tokio::time::sleep(Duration::from_secs(1)).await;
            assert!(shares.place(&PEER).is_ok(), "{secs}: the pause is over");
        }
        shares.good(OTHER);
        assert_eq!(shares.bad(PEER), Duration::from_secs(600), "not by another");
        shares.good(PEER);
        assert!(shares.place(&PEER).is_ok());
        assert_eq!(shares.bad(PEER), Duration::from_secs(30));
    }

    fn seat(bytes: Vec<u8>, set: AuthorizedSet) -> Seat {
        let epoch = set.epoch();
        let bytes = Some(bytes);
        Seat {
            loop_tx: mpsc::channel(1).0,
            authorized: Arc::new(RwLock::new(set)),
            installed: Arc::new(RwLock::new(InstalledSnapshot { bytes, epoch })),
            shares: Arc::default(),
            refused_list: Arc::default(),
        }
    }

    /// Test 11b. A list that a member did not take is not given to it again for an hour,
    /// unless its list or this seat's has changed.
    #[tokio::test(start_paused = true)]
    async fn a_list_that_a_member_did_not_take_is_withheld_for_an_hour() {
        const MINUTE: Duration = Duration::from_secs(60);
        let (bytes, set) = testing::list(7, &[PEER, OTHER]);
        let hash = set.hashes().unwrap().payload;
        let seat = seat(bytes, set);
        let gives = |its_list: &[u8]| seat.gift(&PEER, its_list).is_some();
        assert!(gives(b"its list"));

        seat.shares.not_taken(PEER, hash, b"its list".to_vec());
        assert!(!gives(b"its list"));
        assert!(gives(b"another list"), "its list has changed");
        assert!(gives(b""), "it has none now");
        assert!(seat.gift(&OTHER, b"its list").is_some());
        tokio::time::sleep(59 * MINUTE).await;
        assert!(!gives(b"its list"), "at 59 minutes");
        tokio::time::sleep(2 * MINUTE).await;
        assert!(gives(b"its list"), "at 61 minutes");

        seat.shares.not_taken(PEER, hash, b"its list".to_vec());
        assert!(!gives(b"its list"));
        let (bytes, set) = testing::list(8, &[PEER, OTHER]);
        *seat.authorized.write().unwrap() = set;
        assert!(
            !gives(b"its list"),
            "the bytes at hand are not those in force"
        );
        seat.installed.write().unwrap().bytes = Some(bytes);
        assert!(gives(b"its list"), "this seat's list has changed");
    }

    /// Four gifts at a time, and none over the limit.
    #[tokio::test]
    async fn a_gift_has_a_place_and_a_limit() {
        let (bytes, set) = testing::list(7, &[PEER]);
        let exact = seat(bytes.clone(), set.clone());
        let held: Vec<_> = (0..GIFTS).map(|_| exact.gift(&PEER, &[])).collect();
        assert!(held.iter().all(Option::is_some));
        assert!(exact.gift(&PEER, &[]).is_none(), "a fifth");
        drop(held);
        assert!(exact.gift(&PEER, &[]).is_some());

        for (len, given) in [(MAX_GIFT_LEN, true), (MAX_GIFT_LEN + 1, false)] {
            let long = testing::padded(&bytes, len);
            assert_eq!(seat(long, set.clone()).gift(&PEER, &[]).is_some(), given);
        }
    }
}
