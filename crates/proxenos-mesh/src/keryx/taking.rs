// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Who takes a signed file from whom on `proxenos/keryx/1`, and what this seat keeps
//! for it: the one place for taking, the places for giving, and for each member its
//! pauses. No network here: the steps are in [`super`].
//!
//! **What holds a place costs.** A member that kept the place for taking longer than
//! [`QUICK`] and brought nothing of use is left alone for a time that doubles, and the
//! same file is given to it again only after such a time. So a member can hold neither
//! kind of place for long, alone or with a few others. Taking and giving have a pause each:
//! with one for both, a member could end what a slow answer cost it by accepting a file.
//!
//! **When this seat asks again is another matter.** That time grows too, and only a new
//! file in force here starts it anew, nothing that a member says: otherwise a member
//! could make this seat ask it for ever.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::atomic::{self, AtomicU64};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use prost::Message as _;
use proxenos_ipc::MeshId;
use proxenos_mesh_cert::{AuthorizedSet, SignedSnapshot, SnapshotHashes};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tokio::time::{Instant, timeout_at};

use super::{Artifact, KeryxHandler, Standing, State};
use crate::carrier::Gated;
use crate::supervisor::{Event, InstalledSnapshot};

/// The largest frame that carries a file.
pub(super) const MAX_GIFT_FRAME_LEN: usize = 8 * 1024 * 1024;

/// The largest file that goes over: the frame's own fields need the rest.
pub const MAX_GIFT_LEN: usize = MAX_GIFT_FRAME_LEN - 64;

/// Files that a seat gives at a time, of all members together: each is in memory twice.
const GIFTS: usize = 4;

/// How long an exchange waits for the seat's one place for taking, for both files
/// together: first come, first served. With two transfers of the longest kind it stays
/// under the time of an exchange.
pub(super) const QUEUE: Duration = Duration::from_secs(15);

/// When to ask a member again whose file could not be taken because the place stayed
/// taken for all of [`QUEUE`].
pub(super) const PLACE_TAKEN: Duration = Duration::from_secs(5);

/// The first pause of each kind. One that grows is twice as long each time, up to
/// [`PAUSE_MAX`].
const PAUSE: Duration = Duration::from_secs(30);
const PAUSE_MAX: Duration = Duration::from_secs(600);

/// An answer within this time costs a member nothing that grows, whatever it is.
const QUICK: Duration = Duration::from_secs(5);

/// How long nothing is taken from a member after its quick `Pass`, whichever side dials.
/// It does not grow: an honest member may pass several times and then have a revocation.
const PASSED: Duration = PAUSE;

/// How long this kind of file is not taken from a member after a quick one that the root
/// signed and that was of no use here. No fault of the member's, so it does not grow and
/// leaves the other kind alone.
const NO_USE: Duration = PAUSE;

/// When to ask a member again that a file could not be given to, because all places for
/// giving were taken.
pub(super) const NO_GIFT_PLACE: Duration = PAUSE;

/// On top of the time until this seat asks again, so that the other side's own pause,
/// which began a moment later, is over.
const MARGIN: Duration = Duration::from_secs(2);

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

/// The same of its set.
fn set_hash(state: &State) -> &[u8] {
    let set = state.set.as_ref();
    set.map_or(&[], |set| set.payload_sha256.as_slice())
}

/// Why a file is not taken now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NoPlace {
    /// The member is left alone for a while.
    Paused,
    /// This seat's one place stayed taken.
    Taken,
}

/// Why a file is not given now.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum NoGift {
    /// All places are taken: it says nothing about the member.
    NoPlace,
    /// Any other cause.
    NotNow,
}

/// A pause that grows while its cause goes on.
#[derive(Clone, Copy)]
struct Pause {
    until: Instant,
    length: Duration,
}

impl Pause {
    /// The next one, from now on.
    fn after(last: Option<Self>) -> Self {
        let length = longer(last.map_or(Duration::ZERO, |last| last.length));
        Self {
            until: Instant::now() + length,
            length,
        }
    }
}

fn longer(length: Duration) -> Duration {
    (length * 2).clamp(PAUSE, PAUSE_MAX)
}

/// A file that a member did not take, and the list it had then.
struct NotTaken {
    file: [u8; 32],
    its_list: Vec<u8>,
    at: Instant,
}

/// The file that was given to a member last, and when it may have the same one again.
struct Given {
    file: [u8; 32],
    pause: Pause,
}

/// When to ask a member again with whom a difference is left.
struct Again {
    /// The list and the set in force here then, by payload hash: others start it anew.
    own: [Vec<u8>; 2],
    length: Duration,
}

/// What this seat remembers of one member. By its endpoint id, so that a new connection
/// changes nothing.
#[derive(Default)]
struct Memory {
    /// After a bad file, a broken transfer, or an answer that was slow and of no use:
    /// nothing is taken from it. Only a good file from this member ends it: one that came
    /// from elsewhere says nothing about this member.
    bad: Option<Pause>,
    /// Until when nothing is taken from it after a quick `Pass`.
    passed: Option<Instant>,
    /// Until when its lists, and its sets, are not taken after a quick one of no use.
    no_use: [Option<Instant>; 2],
    /// The list and the set that it was given last. A new file here ends the pause.
    given: [Option<Given>; 2],
    /// The list and the set that it did not take last.
    not_taken: [Option<NotTaken>; 2],
    again: Option<Again>,
    /// Its one place for a gift, whichever side dialed.
    giving: Option<Arc<Semaphore>>,
}

/// Where [`Memory`] keeps what it knows of `file` alone.
fn slot(file: File) -> usize {
    usize::from(file == File::Set)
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

    /// Whether `file` is not taken from `peer` now.
    fn is_paused(&self, peer: &MeshId, file: File) -> bool {
        let now = Instant::now();
        self.members().get(peer).is_some_and(|member| {
            let bad = member.bad.map(|pause| pause.until);
            [bad, member.passed, member.no_use[slot(file)]]
                .into_iter()
                .flatten()
                .any(|until| now < until)
        })
    }

    /// The seat's one place to take `file` from `peer`, after a wait of at most `queue`,
    /// from which the time waited goes off. Dropped while it waits, it leaves the queue.
    pub(super) async fn place(
        &self,
        peer: &MeshId,
        file: File,
        queue: &mut Duration,
    ) -> Result<OwnedSemaphorePermit, NoPlace> {
        if self.is_paused(peer, file) {
            return Err(NoPlace::Paused);
        }
        let began = Instant::now();
        let place = timeout_at(began + *queue, self.taking.clone().acquire_owned()).await;
        *queue = queue.saturating_sub(began.elapsed());
        match place {
            // Another exchange with the member may have ended meanwhile.
            Ok(Ok(_)) if self.is_paused(peer, file) => Err(NoPlace::Paused),
            Ok(Ok(place)) => Ok(place),
            Ok(Err(_)) | Err(_) => Err(NoPlace::Taken),
        }
    }

    fn bad(&self, peer: MeshId) {
        let mut members = self.members();
        let member = members.entry(peer).or_default();
        member.bad = Some(Pause::after(member.bad));
    }

    fn good(&self, peer: MeshId) {
        if let Some(member) = self.members().get_mut(&peer) {
            member.bad = None;
        }
    }

    fn passed(&self, peer: MeshId) {
        let mut members = self.members();
        members.entry(peer).or_default().passed = Some(Instant::now() + PASSED);
    }

    /// How long until this seat asks `peer` again, with whom a difference is left; `own`
    /// is what this seat has.
    pub(super) fn again(&self, peer: MeshId, own: &State) -> Duration {
        let own = [list_hash(own).to_vec(), set_hash(own).to_vec()];
        let mut members = self.members();
        let member = members.entry(peer).or_default();
        let last = member.again.as_ref().filter(|last| last.own == own);
        let length = longer(last.map_or(Duration::ZERO, |last| last.length));
        member.again = Some(Again { own, length });
        length + MARGIN
    }

    /// A place to give `file` with the payload hash `hash` to `peer`.
    fn gift_place(&self, peer: &MeshId, file: File, hash: [u8; 32]) -> Result<GiftPlace, NoGift> {
        let mut members = self.members();
        let member = members.entry(*peer).or_default();
        let given = member.given[slot(file)].as_ref();
        if given.is_some_and(|last| last.file == hash && Instant::now() < last.pause.until) {
            return Err(NoGift::NotNow);
        }
        let one = || Arc::new(Semaphore::new(1));
        let its_own = member.giving.get_or_insert_with(one).clone();
        let its_own = its_own.try_acquire_owned().map_err(|_| NoGift::NotNow)?;
        let one = self.giving.clone();
        let one = one.try_acquire_owned().map_err(|_| NoGift::NoPlace)?;
        Ok(GiftPlace {
            _places: [its_own, one],
        })
    }

    /// A gift to `peer` has ended, however. It counts even if the member says that it has
    /// the file now: nothing shows that, and it can ask for it again.
    fn gave(&self, peer: MeshId, file: File, hash: [u8; 32]) {
        let mut members = self.members();
        let given = &mut members.entry(peer).or_default().given[slot(file)];
        let last = given.take().filter(|last| last.file == hash);
        *given = Some(Given {
            file: hash,
            pause: Pause::after(last.map(|last| last.pause)),
        });
    }

    fn no_use(&self, peer: MeshId, file: File) {
        let mut members = self.members();
        members.entry(peer).or_default().no_use[slot(file)] = Some(Instant::now() + NO_USE);
    }

    /// `peer` did not take the `file` with the payload hash `hash`, and has `its_list`.
    pub(super) fn not_taken(&self, peer: MeshId, file: File, hash: [u8; 32], its_list: Vec<u8>) {
        let mut members = self.members();
        members.entry(peer).or_default().not_taken[slot(file)] = Some(NotTaken {
            file: hash,
            its_list,
            at: Instant::now(),
        });
    }

    fn is_not_taken(&self, peer: &MeshId, file: File, hash: [u8; 32], its_list: &[u8]) -> bool {
        let members = self.members();
        let last = members.get(peer);
        let last = last.and_then(|member| member.not_taken[slot(file)].as_ref());
        last.is_some_and(|last| {
            last.file == hash && last.its_list == its_list && last.at.elapsed() < NOT_TAKEN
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
    file: File,
    /// The number that the member said the file has.
    said: u64,
    /// When it began to hold the place.
    began: Instant,
    /// Its answer has come, and it took longer than [`QUICK`].
    slow: bool,
    open: bool,
    _place: OwnedSemaphorePermit,
}

/// What the gate says of the member that handed a file over.
pub(crate) enum Verdict {
    /// Installed, or it is what this seat has.
    Good,
    /// The root signed it, and this seat has no use for it: no fault of the member's, so
    /// only this kind of file rests for a while.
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
        file: File,
        said: u64,
    ) -> Self {
        Self {
            handler,
            shares,
            file,
            said,
            began: Instant::now(),
            slow: false,
            open: true,
            _place: place,
        }
    }

    pub(crate) fn peer(&self) -> MeshId {
        self.handler.peer()
    }

    /// Whether the member said a higher number than this.
    pub(crate) fn said_more_than(&self, number: u64) -> bool {
        number < self.said
    }

    /// The member's answer is here. What this seat does with it is not the member's time.
    pub(super) fn answered(&mut self) {
        self.slow = self.began.elapsed() > QUICK;
    }

    /// A list with this payload hash is about to be judged.
    pub(crate) fn handed_over(&self, payload_sha256: [u8; 32]) {
        self.handler.handed_over(payload_sha256);
    }

    /// The gate's word on a file that the root signed with the number `number`; `None` =
    /// nothing shows that the root signed it, or it is not for this seat. `of_use`: it is
    /// in force now.
    ///
    /// An honest member gives what it has in force, whose number never falls. One that
    /// gives less could otherwise keep this seat's one place busy for good.
    pub(crate) fn judged_as(self, number: Option<u64>, of_use: bool) {
        let verdict = match number {
            None => Verdict::Bad,
            Some(number) if self.said_more_than(number) => {
                // At most once in each pause of this member.
                tracing::warn!(
                    target: "mesh",
                    peer = %crate::supervisor::hex(&self.peer()),
                    said = self.said,
                    given = number,
                    "a machine of the mesh gave a {} with a lower number than it had said: \
                     nothing is taken from it for a while",
                    match self.file {
                        File::Set => "grant set",
                        File::List | File::Unspecified => "member list",
                    }
                );
                Verdict::Bad
            }
            Some(_) if of_use => Verdict::Good,
            Some(_) => Verdict::NoUse,
        };
        self.judged(verdict);
    }

    /// The member has nothing to give now.
    pub(super) fn passed(mut self) {
        // Slow, it counts as a broken one: see the drop.
        if !self.slow {
            self.open = false;
            self.shares.passed(self.peer());
        }
    }

    /// It ended for a cause that says nothing about the member.
    pub(crate) fn left(mut self) {
        self.open = false;
    }

    pub(crate) fn judged(mut self, verdict: Verdict) {
        match verdict {
            Verdict::Good => self.shares.good(self.peer()),
            Verdict::NoUse if !self.slow => self.shares.no_use(self.peer(), self.file),
            Verdict::NoUse | Verdict::Bad => return,
        }
        self.open = false;
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        if self.open {
            self.shares.bad(self.peer());
        }
    }
}

/// A grant set that a member handed over, for the daemon's one task that installs such
/// sets. The seat's place for a file goes with it, and the exchange waits for the word;
/// what the task has begun does not end with the exchange.
pub struct HandedSet {
    /// The set as it came: what is around the signed part is the member's.
    pub bytes: Vec<u8>,
    /// SHA-256 of the signed payload that the member said its set has.
    pub said_sha256: Vec<u8>,
    pub(super) transfer: Transfer,
    pub(super) done: oneshot::Sender<()>,
}

impl HandedSet {
    /// Who handed it over.
    pub fn peer(&self) -> MeshId {
        self.transfer.peer()
    }

    /// Whether the member said a higher number than this.
    pub fn said_more_than(&self, number: u64) -> bool {
        self.transfer.said_more_than(number)
    }

    /// The gate's word. `number` is what the root signed it with; `None` = nothing shows
    /// that the root signed it, or it is not for this seat. `of_use`: it is in force now.
    pub fn judged(self, number: Option<u64>, of_use: bool) {
        self.transfer.judged_as(number, of_use);
        // The exchange may have ended meanwhile.
        let _ = self.done.send(());
    }

    /// The root signed it, and it is another one than the member said it had. It may
    /// belong to a member list of which this seat knows nothing, so it counts as nothing
    /// given.
    pub fn not_what_was_said(self) {
        self.transfer.passed();
        let _ = self.done.send(());
    }

    /// It was not judged, for a cause that says nothing about the member.
    pub fn not_judged(self) {
        self.transfer.left();
        let _ = self.done.send(());
    }
}

/// The grant set in force here, for a member that has an older one.
#[derive(Clone, Debug)]
pub struct SetToGive {
    /// The set as the root signed it. Shared: a copy is made only with a place to give it.
    pub bytes: Arc<[u8]>,
    /// Its number.
    pub seq: u64,
    /// SHA-256 of its signed payload.
    pub payload_sha256: [u8; 32],
    /// When it was installed from this machine's own files. `None` = a member handed it
    /// over in this run.
    pub installed_at: Option<Instant>,
}

/// [`Seat::list_was_polled_after`].
pub(crate) fn was_polled_after(
    polled: &Mutex<Option<Instant>>,
    installed_at: Option<Instant>,
) -> bool {
    let polled = *polled.lock().unwrap_or_else(PoisonError::into_inner);
    installed_at.is_none_or(|at| polled.is_some_and(|began| began > at))
}

/// The member's one place for a gift, and one of the seat's.
struct GiftPlace {
    _places: [OwnedSemaphorePermit; 2],
}

/// A file to give, with the places for it. Its end is the end of the gift, however that
/// came about.
pub(super) struct Gift {
    pub(super) bytes: Vec<u8>,
    pub(super) payload_sha256: [u8; 32],
    file: File,
    peer: MeshId,
    shares: Arc<Shares>,
    /// Its end counts as given.
    counts: bool,
    _place: GiftPlace,
}

impl Gift {
    /// This seat gave nothing, for a cause that says nothing about the member.
    pub(super) fn not_given(mut self) {
        self.counts = false;
    }
}

impl Drop for Gift {
    fn drop(&mut self) {
        if self.counts {
            self.shares.gave(self.peer, self.file, self.payload_sha256);
        }
    }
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
    /// When the last poll began that has read the member list's file, or found none.
    pub(crate) list_polled: Arc<Mutex<Option<Instant>>>,
}

impl Seat {
    /// The list in force for `peer`, which has `its_list`. Not now: no place, too large,
    /// the member had it or did not take it a short time ago, or an install is just
    /// changing it.
    pub(super) fn gift(&self, peer: &MeshId, its_list: &[u8]) -> Result<Gift, NoGift> {
        let read = || {
            let hash = self.authorized.read().ok()?.hashes()?.payload;
            let bytes = self.installed.read().ok()?.bytes.clone()?;
            let signed = SignedSnapshot::decode(bytes.as_slice()).ok()?;
            (SnapshotHashes::payload_of(&signed) == hash).then_some((hash, bytes))
        };
        let (hash, bytes) = read().ok_or(NoGift::NotNow)?;
        self.gift_with_place(peer, its_list, File::List, hash, bytes.len(), || bytes)
    }

    /// Whether this seat may give `set`, which is in force here. Not while it may lack a
    /// newer list: who gets the set must not miss a removal that belongs to it.
    pub(super) fn may_give(&self, set: &SetToGive) -> bool {
        !self.behind() && self.list_was_polled_after(set.installed_at)
    }

    /// The same as [`Self::gift`] for `set`, if [`Self::may_give`].
    pub(super) fn gift_of(
        &self,
        peer: &MeshId,
        its_list: &[u8],
        set: &SetToGive,
    ) -> Result<Gift, NoGift> {
        let (hash, len) = (set.payload_sha256, set.bytes.len());
        self.gift_with_place(peer, its_list, File::Set, hash, len, || set.bytes.to_vec())
    }

    /// A set's bytes are copied only with a place to give them.
    fn gift_with_place(
        &self,
        peer: &MeshId,
        its_list: &[u8],
        file: File,
        hash: [u8; 32],
        len: usize,
        bytes: impl FnOnce() -> Vec<u8>,
    ) -> Result<Gift, NoGift> {
        let shares = &self.shares;
        if len > MAX_GIFT_LEN || shares.is_not_taken(peer, file, hash, its_list) {
            return Err(NoGift::NotNow);
        }
        let place = shares.gift_place(peer, file, hash)?;
        Ok(Gift {
            bytes: bytes(),
            payload_sha256: hash,
            file,
            peer: *peer,
            shares: shares.clone(),
            counts: true,
            _place: place,
        })
    }

    /// Whether the list file was read, or found missing, by a poll that began after this
    /// time and has ended: a newer list that was copied together with the set is seen first.
    /// One that is copied after that is not, so the runbooks say: the list first.
    fn list_was_polled_after(&self, installed_at: Option<Instant>) -> bool {
        was_polled_after(&self.list_polled, installed_at)
    }

    /// Whether what this seat knows of the member list is enough to take a set from a
    /// member that said it has `theirs`: that is no newer list than the one in force here,
    /// or this seat's own gate has refused that list, signed by the root, or a higher one.
    ///
    /// There is one format of the list today. Whoever adds a second one must settle that a
    /// build which cannot read it takes no set by hand-over either: nothing shows such a
    /// build that the root signed the list.
    pub(super) fn is_settled(&self, theirs: Option<&Artifact>) -> bool {
        let Some(theirs) = theirs else {
            return true;
        };
        let set = self.authorized.read();
        let in_force = set.unwrap_or_else(PoisonError::into_inner).epoch();
        let refused = self.refused_list.load(atomic::Ordering::SeqCst);
        theirs.seq.is_some_and(|seq| seq <= in_force.max(refused))
    }

    /// Whether the root has signed a newer list than the one in force here, as far as
    /// this seat has seen it itself. A number that a peer only claims never counts: one
    /// false number would stop this seat for good.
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
        let keys = members
            .iter()
            .map(|_| CapabilityKey::generate().public_bytes());
        let keyed: Vec<_> = members
            .iter()
            .copied()
            .zip(keys.map(|k| k.to_vec()))
            .collect();
        list_keyed(epoch, &keyed)
    }

    /// The same with these capability keys.
    pub(crate) fn list_keyed(
        epoch: u64,
        members: &[(MeshId, Vec<u8>)],
    ) -> (Vec<u8>, AuthorizedSet) {
        let root = MeshRoot::generate();
        let certs: Vec<_> = members
            .iter()
            .zip(1..)
            .map(|((peer, key), n): (_, u8)| {
                let payload = CertPayload {
                    endpoint_id: peer.to_vec(),
                    device_uuid: format!("00000000-0000-4000-8000-0000000000{n:02x}"),
                    user_id: "u".into(),
                    role: "member".into(),
                    chain_depth: 1,
                    not_after_unix: crate::supervisor::now_unix() + 86_400,
                    capability_pubkey: key.clone(),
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
            let mut gift = self.gift(peer, &[]).ok()?;
            let bytes = std::mem::take(&mut gift.bytes);
            drop(gift);
            // This was no gift.
            self.shares.members().remove(peer);
            Some(bytes)
        }
    }

    impl Shares {
        /// The seat's place is free.
        pub(crate) fn is_free(&self) -> bool {
            self.taking.available_permits() == 1
        }

        /// The place if it is free, without a wait.
        pub(in crate::keryx) async fn place_now(
            &self,
            peer: &MeshId,
            file: File,
        ) -> Result<OwnedSemaphorePermit, NoPlace> {
            let mut queue = Duration::ZERO;
            self.place(peer, file, &mut queue).await
        }

        /// How long `peer` is still left alone after what counts as bad.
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
                File::List,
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

    const fn secs(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    /// Test 8, without its row on an install from elsewhere, which is in the
    /// supervisor's tests (line B). A pause grows while a member's files are bad, is that
    /// member's alone, and ends with a good one, not with a gift that it says it took.
    /// Giving goes on through it.
    #[tokio::test(start_paused = true)]
    async fn a_pause_grows_until_a_good_file_and_does_not_stop_giving() {
        let (bytes, set) = testing::list(7, &[PEER, OTHER]);
        let seat = seat(bytes, set);
        let shares = &seat.shares;
        for length in [30, 60, 120, 240, 480, 600, 600] {
            shares.bad(PEER);
            assert_eq!(shares.pause_of(&PEER), Some(secs(length)));
            for file in [File::List, File::Set] {
                let place = shares.place_now(&PEER, file).await;
                assert_eq!(place.err(), Some(NoPlace::Paused), "{length}");
            }
            assert!(
                shares.place_now(&OTHER, File::List).await.is_ok(),
                "it is its own"
            );
            tokio::time::sleep(secs(length - 1)).await;
            let place = shares.place_now(&PEER, File::List).await;
            assert_eq!(place.err(), Some(NoPlace::Paused), "{length}");
            shares.members().get_mut(&PEER).unwrap().given = [None, None];
            assert!(seat.gift(&PEER, &[]).is_ok(), "it is still given to");
            tokio::time::sleep(secs(1)).await;
            assert!(
                shares.place_now(&PEER, File::List).await.is_ok(),
                "{length}"
            );
        }
        shares.good(OTHER);
        shares.bad(PEER);
        assert_eq!(shares.pause_of(&PEER), Some(secs(600)), "not by another");
        shares.good(PEER);
        assert!(shares.place_now(&PEER, File::List).await.is_ok());
        shares.bad(PEER);
        assert_eq!(shares.pause_of(&PEER), Some(secs(30)));
    }

    /// Lines A and C. After a quick `Pass` nothing is taken from that member for 30 s,
    /// after a quick file of no use none of that kind; neither grows, neither hides a
    /// pause, and both go with the member.
    #[tokio::test(start_paused = true)]
    async fn a_rest_does_not_grow_and_is_for_one_member() {
        let shares = Shares::default();
        let paused = Some(NoPlace::Paused);
        for _ in 0..8 {
            for (file, other) in [(File::List, File::Set), (File::Set, File::List)] {
                shares.no_use(PEER, file);
                assert_eq!(shares.place_now(&PEER, file).await.err(), paused);
                assert!(
                    shares.place_now(&PEER, other).await.is_ok(),
                    "the other kind"
                );
                assert!(
                    shares.place_now(&OTHER, file).await.is_ok(),
                    "another member"
                );
                tokio::time::sleep(secs(29)).await;
                assert_eq!(shares.place_now(&PEER, file).await.err(), paused);
                tokio::time::sleep(secs(1)).await;
                assert!(
                    shares.place_now(&PEER, file).await.is_ok(),
                    "{file:?}: over"
                );
            }
            shares.passed(PEER);
            for file in [File::List, File::Set] {
                assert_eq!(shares.place_now(&PEER, file).await.err(), paused);
                assert!(
                    shares.place_now(&OTHER, file).await.is_ok(),
                    "another member"
                );
            }
            tokio::time::sleep(secs(29)).await;
            assert_eq!(shares.place_now(&PEER, File::Set).await.err(), paused);
            tokio::time::sleep(secs(1)).await;
            assert!(shares.place_now(&PEER, File::List).await.is_ok(), "over");
        }
        shares.no_use(PEER, File::List);
        shares.bad(PEER);
        assert_eq!(shares.pause_of(&PEER), Some(secs(30)), "a pause of its own");
        shares.good(PEER);
        assert_eq!(shares.place_now(&PEER, File::List).await.err(), paused);
        shares.retain(&AuthorizedSet::default());
        assert!(!shares.remembers(&PEER));
    }

    /// The queue: first come, first served; the time waited goes off the exchange's; and
    /// one that is given up leaves it.
    #[tokio::test(start_paused = true)]
    async fn the_place_for_taking_has_a_queue() {
        let shares = Arc::<Shares>::default();
        let held = shares.place_now(&OTHER, File::List).await.unwrap();
        let order = Arc::<Mutex<Vec<u8>>>::default();
        let mut waiting = Vec::new();
        for n in 1..=4_u8 {
            let (shares, order) = (shares.clone(), order.clone());
            waiting.push(tokio::spawn(async move {
                let mut queue = QUEUE;
                let place = shares.place(&[n; 32], File::List, &mut queue).await;
                if place.is_ok() {
                    order.lock().unwrap().push(n);
                    tokio::time::sleep(secs(4)).await;
                }
                (place.map(drop), queue)
            }));
            tokio::time::sleep(secs(1)).await;
        }
        // The second one's connection ends while it waits.
        waiting[1].abort();
        tokio::time::sleep(secs(2)).await;
        assert!(!shares.is_free());
        drop(held);
        let mut ends = Vec::new();
        for (n, one) in waiting.into_iter().enumerate() {
            ends.push((n, one.await.ok()));
        }
        assert_eq!(
            *order.lock().unwrap(),
            [1, 3, 4],
            "in order, without the second"
        );
        assert_eq!(ends[0].1, Some((Ok(()), secs(15 - 6))));
        assert_eq!(ends[1].1, None);
        assert_eq!(ends[2].1, Some((Ok(()), secs(15 - 8))));
        assert_eq!(ends[3].1, Some((Ok(()), secs(15 - 11))));
        assert!(shares.is_free());

        // For both files of an exchange together 15 s, and not a second more.
        let _held = shares.place_now(&OTHER, File::List).await.unwrap();
        let (began, mut queue) = (Instant::now(), secs(4));
        let place = shares.place(&PEER, File::Set, &mut queue).await;
        assert_eq!((place.err(), queue), (Some(NoPlace::Taken), Duration::ZERO));
        assert_eq!(began.elapsed(), secs(4));
        assert_eq!(QUEUE, secs(15));
    }

    /// A member that waits in two exchanges, one dialed from each side: what the first one
    /// costs it counts for the second one too.
    #[tokio::test(start_paused = true)]
    async fn a_pause_that_began_in_the_queue_counts() {
        let shares = Arc::<Shares>::default();
        let held = shares.place_now(&OTHER, File::List).await.unwrap();
        let waits = shares.clone();
        let waits = tokio::spawn(async move {
            let place = waits.place(&PEER, File::List, &mut secs(15)).await;
            place.map(drop)
        });
        tokio::time::sleep(secs(1)).await;
        shares.bad(PEER);
        drop(held);
        assert_eq!(waits.await.unwrap(), Err(NoPlace::Paused));
        assert!(shares.is_free());
    }

    /// Line F. The time until this seat asks again grows, for each member alone, and only a
    /// new file here starts it anew.
    #[tokio::test]
    async fn the_next_question_comes_later_each_time_until_this_seat_has_a_new_file() {
        let shares = Shares::default();
        let has = |list: &[u8], set: &[u8]| State {
            list: Some(Artifact {
                payload_sha256: list.to_vec(),
                ..Artifact::default()
            }),
            set: Some(Artifact {
                payload_sha256: set.to_vec(),
                ..Artifact::default()
            }),
            ..State::default()
        };
        for own in [has(b"1", b"1"), has(b"1", b"2"), has(b"2", b"2")] {
            for length in [30, 60, 120, 240, 480, 600, 600] {
                assert_eq!(shares.again(PEER, &own), secs(length + 2));
                // What else happens with the member changes nothing.
                shares.good(PEER);
                shares.passed(PEER);
                shares.gave(PEER, File::List, [7; 32]);
            }
            assert_eq!(shares.again(OTHER, &own), secs(32), "each member's own");
        }
    }

    /// Lines D and H. The same file goes to a member again only after a pause that grows,
    /// however the last gift ended; another file goes at once. One gift to a member at a
    /// time, four in all.
    #[tokio::test(start_paused = true)]
    async fn the_same_file_goes_to_a_member_again_only_after_a_pause() {
        let peers: Vec<_> = (1..=6).map(|n| [n; 32]).collect();
        let (bytes, set) = testing::list(7, &peers);
        let seat = seat(bytes, set);
        let not_now = Some(NoGift::NotNow);
        let peer = &peers[0];
        for length in [30, 60, 120, 240, 480, 600, 600] {
            let gift = seat.gift(peer, &[]).unwrap();
            assert_eq!(seat.gift(peer, &[]).err(), not_now, "one at a time");
            tokio::time::sleep(secs(20)).await;
            drop(gift);
            assert_eq!(seat.gift(peer, &[]).err(), not_now);
            assert!(seat.gift(&peers[1], &[]).is_ok_and(|_| true), "its own");
            seat.shares.members().remove(&peers[1]);
            tokio::time::sleep(secs(length - 1)).await;
            assert_eq!(
                seat.gift(peer, &[]).err(),
                not_now,
                "{length}: from the end"
            );
            tokio::time::sleep(secs(1)).await;
        }
        drop(seat.gift(peer, &[]).unwrap());
        let (bytes, set) = testing::list(8, &peers);
        *seat.authorized.write().unwrap() = set;
        seat.installed.write().unwrap().bytes = Some(bytes);
        assert!(seat.gift(peer, &[]).is_ok(), "a new list goes at once");
        assert_eq!(seat.gift(peer, &[]).err(), not_now);
        tokio::time::sleep(secs(30)).await;
        assert!(seat.gift(peer, &[]).is_ok(), "its pause began anew");

        let held: Vec<_> = (1..=GIFTS).map(|n| seat.gift(&peers[n], &[])).collect();
        assert!(held.iter().all(Result::is_ok));
        assert_eq!(
            seat.gift(&peers[5], &[]).err(),
            Some(NoGift::NoPlace),
            "a fifth"
        );
        drop(held);
        assert!(seat.gift(&peers[5], &[]).is_ok(), "that cost it nothing");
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
            list_polled: Arc::default(),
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
        // A question by itself is no gift.
        let gives = |its_list: &[u8]| {
            let given = seat.gift(&PEER, its_list).is_ok();
            for member in seat.shares.members().values_mut() {
                member.given = [None, None];
            }
            given
        };
        assert!(gives(b"its list"));

        seat.shares
            .not_taken(PEER, File::List, hash, b"its list".to_vec());
        assert!(!gives(b"its list"));
        assert!(gives(b"another list"), "its list has changed");
        assert!(gives(b""), "it has none now");
        assert!(seat.gift(&OTHER, b"its list").is_ok());
        tokio::time::sleep(59 * MINUTE).await;
        assert!(!gives(b"its list"), "at 59 minutes");
        tokio::time::sleep(2 * MINUTE).await;
        assert!(gives(b"its list"), "at 61 minutes");

        seat.shares
            .not_taken(PEER, File::List, hash, b"its list".to_vec());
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

    /// No gift is over the limit.
    #[tokio::test]
    async fn a_gift_has_a_limit() {
        let (bytes, set) = testing::list(7, &[PEER]);

        for (len, given) in [(MAX_GIFT_LEN, true), (MAX_GIFT_LEN + 1, false)] {
            let long = testing::padded(&bytes, len);
            assert_eq!(seat(long, set.clone()).gift(&PEER, &[]).is_ok(), given);
        }
    }
}
